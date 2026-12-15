use crate::{ShelfWindow, warn};
use gpui::{Context, Window, prelude::*};
use std::path::PathBuf;

pub fn show(paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<ShelfWindow>) {
    if paths.is_empty() {
        return;
    }
    let task = cx.background_spawn(async move { open(&paths) });
    cx.spawn_in(window, async move |this, cx| {
        if let Err(message) = task.await {
            let _ = this.update_in(cx, |_, w, cx| warn(w, cx, "info-failed", &message));
        }
    })
    .detach();
}

#[cfg(target_os = "macos")]
fn open(paths: &[PathBuf]) -> Result<(), String> {
    // Pass paths as arguments, never as AppleScript source.
    let output = std::process::Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(
            r#"on run paths
    set failedPaths to {}
    tell application id "com.apple.finder"
        activate
        repeat with p in paths
            try
                set theItem to POSIX file (contents of p) as alias
                open information window of theItem
            on error messageText number code
                if code is -1743 then error messageText number code
                set end of failedPaths to (contents of p)
            end try
        end repeat
    end tell
    if failedPaths is not {} then
        set AppleScript's text item delimiters to linefeed
        error (failedPaths as text)
    end if
end run"#,
        )
        .args(paths)
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

#[cfg(not(target_os = "macos"))]
fn each(paths: &[PathBuf], mut invoke: impl FnMut(&std::path::Path) -> bool) -> Result<(), String> {
    let failures: Vec<_> = paths
        .iter()
        .filter(|p| !invoke(p))
        .map(|p| p.display().to_string())
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

#[cfg(windows)]
fn open(paths: &[PathBuf]) -> Result<(), String> {
    use windows::{
        Win32::{
            System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            UI::Shell::{SHOP_FILEPATH, SHObjectProperties},
        },
        core::{HSTRING, PCWSTR},
    };
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .map_err(|e| e.to_string())?;
    let result = each(paths, |path| {
        let name = HSTRING::from(path.as_os_str());
        unsafe { SHObjectProperties(None, SHOP_FILEPATH, &name, PCWSTR::null()) }.as_bool()
    });
    unsafe { CoUninitialize() };
    result
}

#[cfg(target_os = "linux")]
fn open(paths: &[PathBuf]) -> Result<(), String> {
    use gtk::{
        gio,
        glib::{self, ToVariant},
    };
    const SERVICE: &str = "org.freedesktop.FileManager1";
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .map_err(|e| e.to_string())?;
    each(paths, |path| {
        let Ok(uri) = glib::filename_to_uri(path, None) else {
            return false;
        };
        // One URI per call requests individual properties instead of a combined summary.
        bus.call_sync(
            Some(SERVICE),
            "/org/freedesktop/FileManager1",
            SERVICE,
            "ShowItemProperties",
            Some(&(vec![uri.as_str()], "").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            5000,
            gio::Cancellable::NONE,
        )
        .is_ok()
    })
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use std::fs;

    #[gpui::test]
    fn properties_use_all_available_objects_even_when_one_is_selected(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("A & B #1.txt");
        fs::write(&file, "test").unwrap();
        let folder = dir.path().join("Test folder");
        fs::create_dir(&folder).unwrap();
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        owner.update(w, |view, _| {
            view.shelf
                .add(&[file.clone(), folder.clone(), dir.path().join("missing")]);
            view.shelf.apply_scan(view.shelf.scan()());
            view.shelf.items[0].selected = true;
            assert_eq!(view.available_paths(), [file, folder]);
            assert_eq!(view.shelf.batch().len(), 1);
        });
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn native_requests_continue_after_one_failure() {
        let paths = ["first", "second"].map(PathBuf::from);
        let mut calls = Vec::new();
        let error = each(&paths, |path| {
            calls.push(path.to_owned());
            path == paths[1]
        });
        assert_eq!(calls, paths);
        assert_eq!(error, Err("first".into()));
    }
}
