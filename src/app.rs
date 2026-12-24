#[cfg(target_os = "macos")]
mod clipboard;
#[cfg(target_os = "macos")]
pub(crate) mod commands;
#[cfg(target_os = "macos")]
pub(crate) use clipboard::paste;
pub(crate) mod recovery;
#[cfg(target_os = "macos")]
use crate::macos;
use crate::{ShelfWindow, archive, i18n, panel_size};
use gpui::{
    App, AppContext, ExternalPaths, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, prelude::*, px,
};
#[cfg(not(target_os = "macos"))]
use gpui::{Bounds, Window};
#[cfg(target_os = "macos")]
pub(crate) use macos::close as close_panel;
use std::{
    fs::{self, File, TryLockError},
    io,
    path::Path,
};

#[cfg(not(target_os = "macos"))]
pub(crate) fn close_panel(window: &mut Window, _: &App) {
    window.remove_window();
}

pub(crate) fn open_shelf(cx: &mut App) {
    open_window(cx, None, None, false);
}

pub(crate) fn open_window(
    cx: &mut App,
    saved: Option<crate::history::SavedShelf>,
    files: Option<ExternalPaths>,
    during_drag: bool,
) {
    build_window(cx, saved, files, during_drag, None).detach_and_log_err(cx);
}

pub(crate) fn open_results(cx: &mut App, id: uuid::Uuid, paths: Vec<std::path::PathBuf>) {
    build_window(cx, None, None, false, Some((id, paths))).detach_and_log_err(cx);
}

fn build_window(
    cx: &mut App,
    saved: Option<crate::history::SavedShelf>,
    files: Option<ExternalPaths>,
    during_drag: bool,
    results: Option<(uuid::Uuid, Vec<std::path::PathBuf>)>,
) -> gpui::Task<gpui::Result<gpui::WindowHandle<ShelfWindow>>> {
    let size = panel_size(false);
    let count = cx
        .windows()
        .iter()
        .filter(|w| w.downcast::<ShelfWindow>().is_some())
        .count();
    let offset = px(16. + (count % 6) as f32 * 28.);
    #[cfg(target_os = "macos")]
    let (display_id, bounds) = macos::activation::placement(cx, size, offset, during_drag);
    #[cfg(not(target_os = "macos"))]
    let (display_id, bounds) =
        if let Some(display) = cx.active_display().or_else(|| cx.primary_display()) {
            let screen = display.visible_bounds();
            (
                Some(display.id()),
                crate::platform::shelf::initial(
                    Bounds::new(
                        gpui::point(screen.right() - size.width - offset, screen.top() + offset),
                        size,
                    ),
                    screen,
                ),
            )
        } else {
            (None, Bounds::centered(None, size, cx))
        };
    let options = WindowOptions {
        display_id,
        focus: !during_drag,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        kind: WindowKind::PopUp,
        titlebar: None,
        app_owns_titlebar_drag: true,
        window_background: if cfg!(target_os = "macos") {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Transparent
        },
        is_resizable: false,
        is_minimizable: false,
        app_id: Some("com.madebydaniz.readydrop".into()),
        ..Default::default()
    };

    cx.open_window(options, |window, cx| {
        window.set_window_title("ReadyDrop");
        #[cfg(target_os = "macos")]
        macos::prepare(window, cx);
        cx.new(|cx| {
            let mut view = ShelfWindow::new(window, cx);
            #[cfg(not(target_os = "macos"))]
            if let Some(profile) = cx.try_global::<crate::settings::profile::Profile>() {
                view.shelf.sort = profile.options.sort;
            }
            #[cfg(target_os = "macos")]
            if saved.is_none()
                && let Some(prefs) = crate::settings::interaction::Interaction::get(cx).cloned()
            {
                prefs.apply_defaults(&mut view, window, cx);
            }
            if let Some(saved) = saved {
                view.restore(saved, window, cx);
                if option_env!("RD_UPDATER_TEST_PROFILE").is_some()
                    && std::env::args_os().any(|arg| arg == "--qa-markdown")
                {
                    crate::flow::ui::open(&view, Some(crate::flow::Tool::Markdown), window, cx);
                } else if option_env!("RD_UPDATER_TEST_PROFILE").is_some()
                    && std::env::args_os().any(|arg| arg == "--qa-redaction")
                {
                    crate::flow::ui::redaction::open(&view, window, cx);
                }
            }
            if let Some(files) = files {
                view.collect(files.paths(), window, cx);
            }
            if let Some((id, paths)) = results {
                view.history_id = id;
                view.collect_results(&paths, &paths, window, cx);
            }
            view
        })
    })
}

pub(crate) fn install_profile(dir: &Path, locale: &str, cx: &mut App) {
    archive::install(cx, dir.join("archives.json"));
    crate::settings::profile::install(dir, locale, cx);
    crate::flow::video::auto::install(cx);
    recovery::install(cx, dir.join("history.json"));
}

pub(crate) fn lock_instance(dir: &Path) -> io::Result<Option<File>> {
    fs::create_dir_all(dir)?;
    // Keep the file in place. Only the OS lock, released on exit, signals a running app.
    let file = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join("readydrop.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

pub fn run() -> io::Result<()> {
    let dir = if let Some(test) = option_env!("RD_UPDATER_TEST_PROFILE") {
        std::path::PathBuf::from(test)
    } else {
        dirs::data_local_dir()
            .ok_or_else(|| io::Error::other("no local data directory"))?
            .join("ReadyDrop")
    };
    let Some(_lock) = lock_instance(&dir)? else {
        return Ok(());
    };
    i18n::init();
    let platform = gpui_platform::current_platform(false);
    #[cfg(target_os = "macos")]
    platform.set_activation_policy(gpui::ActivationPolicy::Accessory);
    let app = gpui::Application::with_platform(platform);
    #[cfg(not(target_os = "macos"))]
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_shelf(cx);
        }
    });
    app.run(move |cx| {
        install_profile(
            &dir,
            sys_locale::get_locale().as_deref().unwrap_or("en"),
            cx,
        );
        #[cfg(target_os = "macos")]
        commands::install(cx);
        let _recovered = recovery::recover(cx);
        crate::updates::install(cx);
        #[cfg(not(target_os = "macos"))]
        {
            if !_recovered {
                open_shelf(cx);
            }
            cx.activate(true);
        }
    });
    Ok(())
}
