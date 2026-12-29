use crate::onboarding;
#[cfg(target_os = "macos")]
mod clipboard;
#[cfg(target_os = "macos")]
pub(crate) mod commands;
#[cfg(target_os = "macos")]
pub(crate) use clipboard::paste;
pub(crate) mod profile;
pub(crate) mod recovery;
#[cfg(target_os = "macos")]
use crate::macos;
use crate::{ShelfWindow, archive, i18n, panel_size};
use gpui::{
    App, AppContext, ExternalPaths, WindowBackgroundAppearance, WindowBounds, WindowOptions,
    prelude::*, px,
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
    build_window(cx, saved, files, during_drag, None, None).detach_and_log_err(cx);
}

pub(crate) fn open_results(cx: &mut App, id: uuid::Uuid, paths: Vec<std::path::PathBuf>) {
    build_window(cx, None, None, false, Some((id, paths)), None).detach_and_log_err(cx);
}

fn build_window(
    cx: &mut App,
    saved: Option<crate::history::SavedShelf>,
    files: Option<ExternalPaths>,
    during_drag: bool,
    results: Option<(uuid::Uuid, Vec<std::path::PathBuf>)>,
    entry: Option<onboarding::Entry>,
) -> gpui::Task<gpui::Result<gpui::WindowHandle<ShelfWindow>>> {
    let size = if entry.is_some() {
        crate::ui::components::tour::preferred_size()
    } else {
        panel_size(false)
    };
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
        kind: crate::platform::shelf::window_kind(cx),
        #[cfg(target_os = "linux")]
        window_decorations: Some(gpui::WindowDecorations::Client),
        titlebar: None,
        app_owns_titlebar_drag: true,
        window_background: if cfg!(target_os = "macos") {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Transparent
        },
        is_resizable: false,
        is_minimizable: false,
        app_id: Some(crate::platform::APP_ID.into()),
        ..Default::default()
    };

    cx.open_window(options, move |window, cx| {
        window.set_window_title("ReadyDrop");
        #[cfg(target_os = "macos")]
        macos::prepare(window, cx);
        cx.new(|cx| {
            let mut view = if entry.is_some() {
                ShelfWindow::with_size(window, cx, size)
            } else {
                ShelfWindow::new(window, cx)
            };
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
            }
            if let Some(files) = files {
                view.collect(files.paths(), window, cx);
            }
            if let Some((id, paths)) = results {
                view.history_id = id;
                view.collect_results(&paths, &paths, window, cx);
            }
            if let Some(entry) = entry {
                view.mount_tour(entry, window, cx);
            }
            view
        })
    })
}

pub(crate) fn install_profile(dir: &Path, locale: &str, cx: &mut App) {
    cx.set_app_identity(crate::platform::APP_ID, "ReadyDrop");
    archive::install(cx, dir.join("archives.json"));
    crate::settings::profile::install(dir, locale, cx);
    crate::flow::video::auto::install(cx);
    recovery::install(cx, dir.join("history.json"));
}

pub(crate) fn lock_instance(dir: &Path) -> io::Result<Option<File>> {
    fs::create_dir_all(dir)?;
    match fs::symlink_metadata(dir.join("readydrop.lock")) {
        Ok(meta) if meta.is_file() => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        _ => return Err(io::ErrorKind::InvalidData.into()),
    }
    // Keep the file in place. Only the OS lock, released on exit, signals a running app.
    let file = File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(dir.join("readydrop.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

fn fresh_profile(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

const PENDING: &[u8] = b"readydrop-first-run-v1";

pub(crate) fn retry_setup(
    dir: &Path,
) -> Result<Option<FirstRun>, crate::settings::profile::SetupIssue> {
    use crate::settings::profile::SetupIssue;
    let state = FirstRun::read(dir)?;
    if state.is_none()
        && fs::read(dir.join("readydrop.lock")).map_err(|_| SetupIssue::Access)? == PENDING
    {
        FirstRun::Welcome
            .persist(dir)
            .map_err(|_| SetupIssue::Access)?;
        return Ok(Some(FirstRun::Welcome));
    }
    Ok(state)
}

// A pre-existing empty lock is a legacy profile, not a first-run intent.
fn latch_first_run(dir: &Path, fresh: bool, mut lock: &File) -> io::Result<()> {
    use std::io::{Read, Write};
    if FirstRun::read(dir)
        .map_err(|_| io::ErrorKind::InvalidData)?
        .is_some()
    {
        return Ok(());
    }
    if !fresh {
        let mut marker = [0; PENDING.len()];
        if lock.metadata()?.len() != PENDING.len() as u64
            || lock.read_exact(&mut marker).is_err()
            || marker != PENDING
        {
            return Ok(());
        }
    }
    // Keep an explicit retry signal if atomic marker creation fails.
    if let Err(e) = FirstRun::Welcome.persist(dir) {
        if fresh {
            lock.write_all(PENDING)?;
            lock.sync_all()?;
        }
        return Err(e);
    }
    if !fresh {
        lock.set_len(0)?;
    }
    Ok(())
}

fn open_onboarding(cx: &mut App, entry: onboarding::Entry) {
    build_window(cx, None, None, false, None, Some(entry)).detach_and_log_err(cx);
}

use crate::settings::profile::FirstRun;

fn first_entry(dir: &Path, fresh: bool) -> Option<onboarding::Entry> {
    use onboarding::Entry;
    if fresh {
        return Some(Entry::Welcome);
    }
    let state = match FirstRun::read(dir) {
        Ok(value) => value?,
        Err(_) => return Some(Entry::Recovery),
    };
    match state {
        FirstRun::Welcome => Some(Entry::Welcome),
        FirstRun::Languages | FirstRun::InProgress(_) => Some(Entry::Resume),
        FirstRun::Skipped | FirstRun::Completed => None,
    }
}

pub(crate) fn replay(entry: onboarding::Entry, cx: &mut App) {
    // AppKit's ordered windows can omit floating Shelf panels.
    let active = cx.active_window();
    let target = cx
        .windows()
        .into_iter()
        .filter_map(|h| {
            let window = h.downcast::<ShelfWindow>()?;
            let view = window.read(cx).ok()?;
            let ongoing = view.onboarding().is_some();
            (ongoing || view.can_onboarding()).then_some(((!ongoing, Some(h) != active), window))
        })
        .min_by_key(|(priority, _)| *priority);
    if let Some((_, window)) = target {
        let _ = window.update(cx, |v, w, cx| {
            v.open_tour(entry, w, cx);
            w.activate_window();
        });
    } else {
        open_onboarding(cx, entry);
    }
}

#[cfg(target_os = "linux")]
fn indicator_action(action: crate::platform::indicator::Action, cx: &mut App) {
    use crate::{platform::indicator::Action, settings::preferences};
    match action {
        Action::New => open_shelf(cx),
        Action::Clipboard => {
            if let Some(shelf) = cx
                .windows()
                .into_iter()
                .find_map(|w| w.downcast::<ShelfWindow>())
            {
                let _ = shelf.update(cx, |shelf, w, cx| {
                    shelf.perform(crate::ShelfAction::FromClipboard, w, cx);
                });
            } else {
                let task = build_window(cx, None, None, false, None, None);
                cx.spawn(async move |cx| {
                    if let Ok(handle) = task.await {
                        let _ = handle.update(cx, |shelf, w, cx| {
                            shelf.perform(crate::ShelfAction::Paste, w, cx);
                        });
                    }
                })
                .detach();
            }
        }
        Action::Pin(id) => recovery::open_pin(id, cx),
        Action::History => (),
        Action::ClearHistory => recovery::clear(cx),
        Action::Recent(id) => {
            let saved = recovery::recent(cx).find(|s| s.id == id).cloned();
            if let Some(saved) = saved {
                recovery::present(saved, None, cx);
            }
        }
        Action::Tour => replay(onboarding::Entry::Quick, cx),
        Action::About => preferences::open_about(cx),
        Action::Settings => preferences::open(cx),
        Action::Updates => preferences::check_updates(cx),
        Action::Quit => cx.quit(),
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
    let (_lock, fresh, marker_failed) = match profile::acquire(&dir) {
        Ok(Some(owned)) => owned,
        Ok(None) => return Ok(()),
        Err(error) => {
            profile::explain(&dir, &error);
            return Err(error);
        }
    };
    i18n::init();
    let app = crate::platform::application();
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
        #[cfg(target_os = "linux")]
        crate::platform::indicator::install(cx, indicator_action);
        let _recovered = recovery::recover(cx);
        crate::updates::install(cx);
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let startup: Vec<_> = args
            .iter()
            .take_while(|arg| !arg.to_string_lossy().starts_with('-'))
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute() && p.exists())
            .collect();
        if !startup.is_empty() {
            open_window(cx, None, Some(ExternalPaths(startup.into())), false);
        } else if !_recovered
            && args.is_empty()
            && cx.windows().is_empty()
            && let Some(entry) = if marker_failed {
                Some(onboarding::Entry::Recovery)
            } else {
                first_entry(&dir, fresh)
            }
        {
            open_onboarding(cx, entry);
        } else if !_recovered {
            #[cfg(not(target_os = "macos"))]
            open_shelf(cx);
        }
        #[cfg(not(target_os = "macos"))]
        cx.activate(true);
    });
    Ok(())
}

#[test]
fn onboarding_only_on_an_unused_profile() {
    let dir = tempfile::tempdir().unwrap();
    assert!(fresh_profile(dir.path()));
    assert!(fresh_profile(&dir.path().join("new")));
    let lock = lock_instance(dir.path()).unwrap().unwrap();
    drop(lock);
    assert!(!fresh_profile(dir.path()));
    let legacy = tempfile::tempdir().unwrap();
    fs::write(legacy.path().join("unknown"), "").unwrap();
    assert!(!fresh_profile(legacy.path()));
}

#[gpui::test]
fn first_run_is_versioned_and_never_promotes_a_legacy_lock(cx: &mut gpui::TestAppContext) {
    use onboarding::Entry;
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    assert_eq!(first_entry(dir, fresh_profile(dir)), Some(Entry::Welcome));
    let _lock = lock_instance(dir).unwrap().unwrap();
    assert_eq!(first_entry(dir, fresh_profile(dir)), None);
    cx.update(|cx| {
        crate::settings::profile::install(dir, "en", cx);
        for (marker, entry) in [
            (FirstRun::Welcome, Some(Entry::Welcome)),
            (FirstRun::Languages, Some(Entry::Resume)),
            (FirstRun::Skipped, None),
            (FirstRun::Completed, None),
        ] {
            marker.record(cx);
            assert_eq!(first_entry(dir, false), entry);
        }
        assert!(!dir.join("appearance.json").exists());
    });
}

#[gpui::test]
fn marker_save_requires_a_profile(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| assert!(!FirstRun::Completed.record(cx)));
}

#[gpui::test]
fn marker_does_not_replace_corrupt_or_unreadable_state(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("first-run-v1.json");
    fs::write(&path, b"{bad").unwrap();
    cx.update(|cx| {
        crate::settings::profile::install(dir.path(), "en", cx);
        assert!(!FirstRun::Completed.record(cx));
        assert_eq!(fs::read(&path).unwrap(), b"{bad");
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(!FirstRun::Welcome.record(cx));
        assert!(path.is_dir());
    });
}

#[gpui::test]
fn marker_terminal_state_wins_over_late_writes(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        crate::settings::profile::install(dir.path(), "en", cx);
        assert!(FirstRun::Completed.record(cx));
        assert!(!FirstRun::Languages.record(cx));
        assert_eq!(FirstRun::resume(dir.path()), Some(FirstRun::Completed));
    });
}

#[test]
fn intent_survives_first_file_open_and_does_not_promote_legacy_profiles() {
    for fresh in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let lock = lock_instance(path).unwrap().unwrap();
        latch_first_run(path, fresh, &lock).unwrap();
        drop(lock);
        let lock = lock_instance(path).unwrap().unwrap();
        latch_first_run(path, false, &lock).unwrap();
        assert_eq!(
            first_entry(path, false),
            fresh.then_some(onboarding::Entry::Welcome)
        );
    }
}

#[test]
fn intent_does_not_overwrite_unreadable_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let lock = lock_instance(path).unwrap().unwrap();
    fs::create_dir(path.join("first-run-v1.json")).unwrap();
    assert!(latch_first_run(path, true, &lock).is_err());
    assert!(path.join("first-run-v1.json").is_dir());
}

#[test]
fn failed_initial_marker_retries_after_lock_owner_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let lock = lock_instance(path).unwrap().unwrap();
    // Simulate an inaccessible marker directory after acquiring ownership.
    assert!(latch_first_run(&path.join("missing"), true, &lock).is_err());
    drop(lock);
    let lock = lock_instance(path).unwrap().unwrap();
    latch_first_run(path, false, &lock).unwrap();
    assert_eq!(FirstRun::resume(path), Some(FirstRun::Welcome));
    assert_eq!(lock.metadata().unwrap().len(), 0);
}

#[test]
fn corrupt_setup_remains_recoverable_across_launches() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    let path = dir.join("first-run-v1.json");
    let damaged = br#"{"InProgress":"#;
    fs::write(&path, damaged).unwrap();
    for _ in 0..2 {
        let lock = lock_instance(dir).unwrap().unwrap();
        assert!(latch_first_run(dir, false, &lock).is_err());
        assert_eq!(first_entry(dir, false), Some(onboarding::Entry::Recovery));
        assert_eq!(fs::read(&path).unwrap(), damaged);
    }
    FirstRun::restart(dir, damaged).unwrap();
    assert_eq!(first_entry(dir, false), Some(onboarding::Entry::Welcome));
}
