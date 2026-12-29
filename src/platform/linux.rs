pub(crate) mod indicator;
pub(crate) mod menu;
pub(crate) mod prompt;
pub(super) mod properties;

fn init_desktop() -> Result<(), glib::BoolError> {
    if local_display(std::env::var("DISPLAY").ok().as_deref()) {
        init_x11()
    } else {
        gtk::init()
    }
}

fn pump() {
    let context = glib::MainContext::default();
    for _ in 0..32 {
        if !context.iteration(false) {
            break;
        }
    }
}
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

use crate::content::{Offer, Output, Value};

fn preferred(mut get: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<Offer> {
    let uris = get("text/uri-list").and_then(|b| String::from_utf8(b).ok());
    if let Some(paths) = uris.as_deref().and_then(|s| file_uris(s.lines())) {
        return Some(Offer {
            files: paths.0.into_iter().collect(),
            ..Default::default()
        });
    }
    if let Some(image) = [
        "image/png",
        "image/jpeg",
        "image/webp",
        "image/bmp",
        "image/tiff",
    ]
    .into_iter()
    .find_map(&mut get)
    {
        return Some(Offer {
            image: Some(image),
            ..Default::default()
        });
    }
    let text = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"]
        .into_iter()
        .find_map(get)
        .and_then(|b| String::from_utf8(b).ok())
        .or(uris)?;
    Some(Offer {
        text: Some(text),
        ..Default::default()
    })
}

// An xdg-toplevel has no keep-above request. XWayland supports managed
// floating windows and drag-out without changing the session environment.
pub(super) fn prefer_xwayland(
    display: Option<&str>,
    wayland: Option<&str>,
    backend: Option<&str>,
    headless: bool,
) -> bool {
    !headless
        && local_display(display)
        && wayland.is_some_and(|s| !s.is_empty())
        && !backend.is_some_and(|s| s.split(',').next() == Some("wayland"))
}

fn local_display(display: Option<&str>) -> bool {
    display.is_some_and(|s| {
        s.starts_with(':') && s.len() > 1 && s[1..].bytes().all(|b| b.is_ascii_digit() || b == b'.')
    })
}

pub fn wayland_clipboard() -> Result<Option<Offer>, wl_clipboard_rs::paste::Error> {
    use std::io::Read;
    use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat, get_contents, get_mime_types};
    let targets = get_mime_types(ClipboardType::Regular, Seat::Unspecified)?;
    Ok(preferred(|mime| {
        if !targets.contains(mime) {
            return None;
        }
        let (pipe, _) = get_contents(
            ClipboardType::Regular,
            Seat::Unspecified,
            MimeType::Specific(mime),
        )
        .ok()?;
        let mut bytes = Vec::new();
        const LIMIT: u64 = 128 << 20;
        let n = pipe.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        (n as u64 <= LIMIT).then_some(bytes)
    }))
}

// Mutter can mirror URI lists to XWayland even when it lacks data-control.
// GTK access must stay on the main thread.
pub fn resolve_wayland(
    result: Result<Option<Offer>, wl_clipboard_rs::paste::Error>,
    display: Option<&str>,
    bridge: impl FnOnce() -> Option<Offer>,
) -> Option<Offer> {
    match result {
        Ok(offer) => offer,
        Err(wl_clipboard_rs::paste::Error::MissingProtocol { .. }) if local_display(display) => {
            bridge()
        }
        Err(_) => None,
    }
}

pub fn x11_clipboard() -> Option<Offer> {
    std::env::var_os("DISPLAY")?;
    init_x11().ok()?;
    let board = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
    let targets = board.wait_for_targets()?;
    preferred(|mime| {
        let target = gdk::Atom::intern(mime);
        if !targets.contains(&target) {
            return None;
        }
        Some(board.wait_for_contents(&target)?.data())
    })
}

type Formats = Vec<(&'static str, Vec<u8>)>;

fn formats(items: &[Output], drag: bool) -> std::io::Result<Formats> {
    let mut formats = Vec::new();
    if let Some(text) = Output::text(items) {
        formats.push(("text/plain;charset=utf-8", text.as_bytes().to_vec()));
        formats.push(("UTF8_STRING", text.as_bytes().to_vec()));
        formats.push(("text/plain", text.into_bytes()));
        if let [
            Output {
                value: Value::Link(url),
                ..
            },
        ] = items
        {
            formats.push(("text/uri-list", format!("{}\r\n", url.trim()).into_bytes()));
            return Ok(formats);
        }
    } else if let [
        Output {
            value: Value::Png(png),
            ..
        },
    ] = items
    {
        formats.push(("image/png", png.clone()));
    }
    if drag || formats.is_empty() {
        let mut paths = String::new();
        for item in items {
            let url = url::Url::from_file_path(&item.path)
                .map_err(|_| std::io::Error::other("Invalid file path"))?;
            paths.push_str(url.as_str());
            paths.push_str("\r\n");
        }
        formats.push(("text/uri-list", paths.into_bytes()));
    }
    Ok(formats)
}

pub fn copy(items: &[Output], cx: &mut App) -> std::io::Result<()> {
    if cx.compositor_name() == "Wayland" {
        use wl_clipboard_rs::copy::{Error, MimeSource, MimeType, Options, Source};
        let sources = formats(items, false)?
            .into_iter()
            .map(|(mime, bytes)| MimeSource {
                mime_type: MimeType::Specific(mime.into()),
                source: Source::Bytes(bytes.into_boxed_slice()),
            })
            .collect();
        match Options::new().copy_multi(sources) {
            Err(Error::MissingProtocol { .. })
                if local_display(std::env::var("DISPLAY").ok().as_deref()) => {}
            result => return result.map_err(std::io::Error::other),
        }
    }
    let data = formats(items, false)?;
    init_x11().map_err(std::io::Error::other)?;
    let clipboard = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
    let targets: Vec<_> = data
        .iter()
        .enumerate()
        .map(|(index, (mime, _))| {
            gtk::TargetEntry::new(mime, gtk::TargetFlags::empty(), index as u32)
        })
        .collect();
    let data = Rc::new(data);
    let owner = Rc::downgrade(&data);
    if !clipboard.set_with_data(&targets, move |_, result, index| {
        result.set(&result.target(), 8, &data[index as usize].1)
    }) {
        return Err(std::io::Error::other("Clipboard ownership denied"));
    }
    // GPUI does not pump GTK while the X11 selection is being served.
    cx.spawn(async move |cx| {
        let context = glib::MainContext::default();
        while owner.strong_count() > 0 {
            while context.pending() {
                context.iteration(false);
            }
            cx.background_executor()
                .timer(Duration::from_millis(32))
                .await;
        }
    })
    .detach();
    Ok(())
}

pub fn start_drag(
    _: &FileDragPaths,
    sources: &[crate::shelf::Source],
    window: &Window,
    cx: &mut App,
) -> Result<(), Box<dyn std::error::Error>> {
    let items = sources
        .iter()
        .map(Output::read)
        .collect::<std::io::Result<Vec<_>>>()?;
    let formats = formats(&items, true)?;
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
    for (i, (mime, _)) in formats.iter().enumerate() {
        targets.add(&gdk::Atom::intern(mime), 0, i as u32);
    }
    source.connect_drag_data_get(move |_, _, data, index, _| {
        data.set(&data.target(), 8, &formats[index as usize].1);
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
    fn use_floating_popups_only_with_a_local_x_display() {
        let local = Some(":0");
        let wayland = Some("wayland-0");
        assert!(prefer_xwayland(local, wayland, None, false));
        assert!(!prefer_xwayland(None, wayland, None, false));
        assert!(!prefer_xwayland(Some("remote:10"), wayland, None, false));
        assert!(!prefer_xwayland(local, None, None, false));
        assert!(!prefer_xwayland(local, wayland, Some("wayland,x11"), false));
        assert!(!prefer_xwayland(local, wayland, None, true));
    }

    #[test]
    fn clipboard_mime_precedence_and_mixed_file_fallback() {
        let o = preferred(|mime| match mime {
            "image/png" => Some(vec![7]),
            "text/uri-list" => Some(b"https://example.org".to_vec()),
            "text/plain" => Some(b"caption".to_vec()),
            _ => None,
        })
        .unwrap();
        assert_eq!(o.image, Some(vec![7]));
        let items = [
            Output {
                path: "/tmp/file a".into(),
                value: Value::File,
            },
            Output {
                path: "/tmp/file b".into(),
                value: Value::Text("b".into()),
            },
        ];
        let formats = formats(&items, false).unwrap();
        assert_eq!(formats.len(), 1);
        assert_eq!(
            formats[0].1,
            b"file:///tmp/file%20a\r\nfile:///tmp/file%20b\r\n"
        );
    }

    #[test]
    fn wayland_missing_data_control_uses_local_bridge_only() {
        use wl_clipboard_rs::paste::Error;
        let missing = || {
            Err(Error::MissingProtocol {
                name: "ext_data_control_manager_v1",
                version: 1,
            })
        };
        let bridge = || {
            preferred(|mime| match mime {
                "text/uri-list" => Some(b"file:///tmp/one%20file.png\r\n".to_vec()),
                "text/plain" => Some(b"/tmp/one file.png".to_vec()),
                _ => None,
            })
        };
        let result = resolve_wayland(missing(), Some(":0"), bridge).unwrap();
        assert_eq!(result.files, [std::path::Path::new("/tmp/one file.png")]);
        assert!(result.text.is_none());
        let unexpected = || panic!("unexpected clipboard access");
        for display in [None, Some(""), Some("remote:0"), Some("localhost:10.0")] {
            assert!(resolve_wayland(missing(), display, unexpected).is_none());
        }
        assert!(resolve_wayland(Err(Error::ClipboardEmpty), Some(":0"), unexpected).is_none());
        assert!(resolve_wayland(Ok(None), Some(":0"), unexpected).is_none());
        let text = preferred(|mime| (mime == "text/plain").then(|| b"/tmp/file".to_vec()));
        let result = resolve_wayland(Ok(text), Some(":0"), unexpected).unwrap();
        assert!(result.files.is_empty());
        assert_eq!(result.text.as_deref(), Some("/tmp/file"));
    }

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
