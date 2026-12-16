pub(super) mod properties;
use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{App, ExternalPaths, FileDragPaths, Window};
use gtk::{gdk, glib, prelude::*};
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use x11rb::{protocol::xproto::ConnectionExt, xcb_ffi::XCBConnection};

pub fn file_uris<'a>(lines: impl Iterator<Item = &'a str>) -> Option<ExternalPaths> {
    let mut paths = ExternalPaths(Default::default());
    for line in lines {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.contains('\0') {
            return None;
        }
        let (path, host) = glib::filename_from_uri(line).ok()?;
        if !path.is_absolute()
            || host.is_some_and(|h| !h.is_empty() && !h.eq_ignore_ascii_case("localhost"))
        {
            return None;
        }
        paths.0.push(path);
    }
    (!paths.paths().is_empty()).then_some(paths)
}

fn init_x11() -> Result<(), glib::BoolError> {
    if !gtk::is_initialized() {
        gdk::set_allowed_backends("x11");
    }
    gtk::init()
}

pub fn wayland_clipboard() -> Option<ExternalPaths> {
    use std::io::Read;
    use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat, get_contents};

    let (pipe, _) = get_contents(
        ClipboardType::Regular,
        Seat::Unspecified,
        MimeType::Specific("text/uri-list"),
    )
    .ok()?;
    let mut list = String::new();
    const LIMIT: u64 = 8 * 1024 * 1024;
    if pipe.take(LIMIT + 1).read_to_string(&mut list).ok()? as u64 > LIMIT {
        return None;
    }
    file_uris(list.lines())
}

pub fn x11_clipboard() -> Option<ExternalPaths> {
    // File managers offer text/uri-list independently of the plain text GPUI reads.
    std::env::var_os("DISPLAY")?;
    init_x11().ok()?;
    let uris = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).wait_for_uris();
    file_uris(uris.iter().map(|s| s.as_str()))
}

pub fn start_drag(
    paths: &FileDragPaths,
    window: &Window,
    cx: &mut App,
) -> Result<(), Box<dyn std::error::Error>> {
    let uris = paths
        .entries()
        .iter()
        .map(|(path, _)| glib::filename_to_uri(path, None))
        .collect::<Result<Vec<_>, _>>()?;
    init_x11()?;
    let RawDisplayHandle::Xcb(display) = window.display_handle()?.as_raw() else {
        return Err("Missing X11 display".into());
    };
    let ptr = display.connection.ok_or("Missing X11 connection")?;
    // GPUI owns the live connection. Release its implicit button grab before GTK takes over.
    let connection = unsafe { XCBConnection::from_raw_xcb_connection(ptr.as_ptr(), false)? };
    connection.ungrab_pointer(x11rb::CURRENT_TIME)?.check()?;

    let source = gtk::Invisible::new();
    let targets = gtk::TargetList::new(&[]);
    targets.add_uri_targets(0);
    source.connect_drag_data_get(move |_, _, data, _, _| {
        let refs: Vec<_> = uris.iter().map(|s| s.as_str()).collect();
        data.set_uris(&refs);
    });
    let done = Rc::new(Cell::new(false));
    let finished = done.clone();
    source.connect_drag_end(move |_, _| finished.set(true));
    let drag = source.drag_begin_with_coordinates(&targets, gdk::DragAction::COPY, 1, None, -1, -1);
    let Some(drag) = drag else {
        // No other owner uses this invisible source after a failed grab.
        unsafe { source.destroy() };
        return Err("X11 drag could not start".into());
    };
    drag.drag_set_icon_name("text-x-generic", 12, 12);
    cx.spawn(async move |cx| {
        let context = glib::MainContext::default();
        while !done.get() {
            while context.pending() {
                context.iteration(false);
            }
            cx.background_executor()
                .timer(Duration::from_millis(8))
                .await;
        }
        // GTK owns an extra reference until the invisible widget is destroyed.
        unsafe { source.destroy() };
    })
    .detach();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_file_uris_become_shelf_items() {
        let list = "# files\r\nfile:///tmp/a%20b%23c\r\nfile://localhost/tmp/d\r\n";
        let paths = file_uris(list.lines()).unwrap();
        assert_eq!(
            paths.paths(),
            [
                std::path::Path::new("/tmp/a b#c"),
                std::path::Path::new("/tmp/d")
            ]
        );
        for invalid in [
            "/tmp/test",
            "file://elsewhere/tmp/test",
            "https://example.com",
            "file:///tmp/x\ntext",
            "# empty",
            "file:///tmp/with\0nul",
        ] {
            assert!(file_uris(invalid.lines()).is_none());
        }
    }
}
