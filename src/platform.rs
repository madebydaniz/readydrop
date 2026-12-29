pub(crate) const APP_ID: &str = "com.madebydaniz.readydrop";
pub(crate) const REVEAL_LABEL: &str = if cfg!(target_os = "macos") {
    "reveal"
} else {
    "video-reveal"
};
pub(crate) mod identity;
#[cfg(target_os = "linux")]
pub(crate) use linux::{indicator, menu, prompt};
#[cfg(windows)]
pub(crate) use windows::prompt;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
pub(crate) mod preview;
pub(crate) mod resources;
pub(crate) mod shelf;
pub(crate) mod updates;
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
pub(crate) mod clipboard;
use gpui::{App, PathPromptOptions, Window};
use std::path::PathBuf;

pub(crate) fn application() -> gpui::Application {
    #[cfg(target_os = "linux")]
    if linux::prefer_xwayland(
        std::env::var("DISPLAY").ok().as_deref(),
        std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        std::env::var("GDK_BACKEND").ok().as_deref(),
        std::env::var_os("GPUI_HEADLESS").is_some(),
    ) && x11rb::connect(None).is_ok()
    {
        return gpui_platform::linux(gpui::WindowingModes::X11);
    }
    let platform = gpui_platform::current_platform(false);
    #[cfg(target_os = "macos")]
    platform.set_activation_policy(gpui::ActivationPolicy::Accessory);
    gpui::Application::with_platform(platform)
}

pub(crate) fn shake_available(_cx: &App) -> bool {
    #[cfg(target_os = "macos")]
    return macos::activation::shake_available(_cx);
    #[cfg(not(target_os = "macos"))]
    false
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
