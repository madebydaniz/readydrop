pub(crate) mod identity;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
pub(crate) mod shelf;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
use linux as native;
#[cfg(target_os = "macos")]
use macos as native;
#[cfg(windows)]
use windows as native;
#[cfg(unix)]
mod unix;
#[cfg(local_model)]
pub(crate) use native::naming::generate;
pub(crate) use native::properties::open as properties;
#[cfg(any(windows, target_os = "linux"))]
pub(crate) use native::start_drag;
#[cfg(all(unix, any(not(target_os = "macos"), test)))]
pub(crate) use unix::copy_link;
#[cfg(unix)]
pub(crate) use unix::{archive_attributes, rename_new};
#[cfg(windows)]
pub(crate) use windows::files::{archive_attributes, copy_link, rename_new, reparse_point};
#[cfg(target_os = "linux")]
pub(crate) fn x11_drag(cx: &gpui::App) -> bool {
    cx.compositor_name() == "X11"
}
#[cfg(target_os = "linux")]
pub(crate) fn clipboard_request(cx: &gpui::App) -> Option<gpui::Task<Option<gpui::ExternalPaths>>> {
    use gpui::AppContext;
    (cx.compositor_name() == "Wayland")
        .then(|| cx.background_spawn(async { linux::wayland_clipboard() }))
}

use gpui::{App, ClipboardEntry, ExternalPaths, PathPromptOptions, Window};
use std::path::PathBuf;
pub(crate) fn clipboard_files(cx: &App) -> Option<ExternalPaths> {
    #[cfg(target_os = "linux")]
    if matches!(cx.compositor_name(), "X11" | "Wayland")
        && let Some(paths) = linux::x11_clipboard()
    {
        return Some(paths);
    }
    cx.read_from_clipboard()?
        .into_entries()
        .find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) if !paths.paths().is_empty() => Some(paths),
            #[cfg(target_os = "linux")]
            ClipboardEntry::String(value) => linux::file_uris(value.text.lines()),
            _ => None,
        })
}

pub(crate) fn choose_folder(
    _window: &Window,
    cx: &App,
    prompt: &str,
) -> gpui::Task<Result<Option<PathBuf>, String>> {
    choose_path(_window, cx, prompt, false)
}
pub(crate) fn choose_path(
    _window: &Window,
    cx: &App,
    prompt: &str,
    file: bool,
) -> gpui::Task<Result<Option<PathBuf>, String>> {
    let title = crate::i18n::tr(prompt);
    #[cfg(target_os = "macos")]
    if let Some(parent) = macos::view(_window).and_then(|view| view.window()) {
        return cx
            .foreground_executor()
            .spawn(macos::transfer::choose_path(parent, title, file));
    }

    let response = cx.prompt_for_paths(PathPromptOptions {
        files: file,
        directories: !file,
        multiple: false,
        prompt: Some(title.into()),
    });
    cx.foreground_executor().spawn(async move {
        match response.await {
            Ok(Ok(paths)) => Ok(paths.and_then(|mut paths| paths.pop())),
            _ => Err(crate::i18n::tr("folder-picker-failed")),
        }
    })
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn each_property_request(
    paths: &[PathBuf],
    mut invoke: impl FnMut(&std::path::Path) -> bool,
) -> Result<(), String> {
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

pub(crate) fn trash_context() -> trash::TrashContext {
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut context = trash::TrashContext::new();
        context.set_delete_method(DeleteMethod::NsFileManager);
        context
    }
    #[cfg(not(target_os = "macos"))]
    trash::TrashContext::new()
}
