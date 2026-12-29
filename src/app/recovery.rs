use crate::{
    ShelfWindow,
    history::{History, SaveOutcome, SavedShelf},
};
use gpui::{App, AppContext, Global};
use std::{
    io,
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
pub(crate) const RECENT: usize = 3;

#[derive(Default)]
struct Session {
    store: History,
    quitting: bool,
    pending: std::collections::HashMap<uuid::Uuid, Vec<PathBuf>>,
}
impl Global for Session {}
pub(crate) struct HistoryWritten;
impl Global for HistoryWritten {}
impl SavedShelf {
    fn capture(view: &ShelfWindow) -> Self {
        let items = view.shelf.in_added_order();
        Self {
            id: view.history_id,
            open: false,
            title: view.title.clone(),
            counted: view.settings.name.is_empty() && view.title == view.shelf.default_name(),
            folders: items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| item.directory.then_some(i))
                .collect(),
            references: items.iter().map(|item| item.reference.clone()).collect(),
            paths: items.into_iter().map(|item| item.path.clone()).collect(),
            overrides: Some(view.overrides),
            settings: view.settings.clone(),
            archive: view.archive.clone(),
            media: view.media.clone(),
            retry: view.retry.clone(),
            sort: view.shelf.sort,
            grid: view.grid,
            closed_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        }
    }
}
fn report(cx: &mut App, error: io::Error) {
    eprintln!("Shelf history: {error}");
    #[cfg(target_os = "macos")]
    crate::macos::activation::alert(cx, "history-error", error.to_string());
    #[cfg(not(target_os = "macos"))]
    cx.defer(move |cx| {
        if let Some(handle) = cx.windows().first() {
            let _ = handle.update(cx, |_, window, cx| {
                crate::warn(window, cx, "history-error", &error.to_string());
            });
        }
    });
}

pub fn install(cx: &mut App, file: PathBuf) {
    if let Some(dir) = file.parent() {
        cx.set_global(crate::content::Store::new(dir));
    }
    let history = History::load(file.clone()).unwrap_or_else(|err| {
        let damaged = matches!(
            err.kind(),
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
        );
        report(cx, err);
        if damaged {
            History::recover(file).unwrap_or_default()
        } else {
            History::default()
        }
    });
    let partials: Vec<_> = history
        .open
        .values()
        .chain(&history.entries)
        .filter_map(|s| s.retry.as_ref().map(|r| r.partial.clone()))
        .collect();
    if !partials.is_empty() {
        cx.background_spawn(async move {
            for p in partials {
                p.clean();
            }
        })
        .detach();
    }
    cx.set_global(Session {
        store: history,
        ..Default::default()
    });
    cx.on_app_quit(|cx| {
        let open: Vec<_> = cx
            .windows()
            .into_iter()
            .filter_map(|w| {
                let view = w.downcast::<ShelfWindow>()?.read(cx).ok()?;
                if let Some(progress) = &view.running {
                    progress.cancel();
                }
                Some(SavedShelf::capture(view))
            })
            .collect();
        let restarting = crate::updates::installing(cx);
        let history = cx.global_mut::<Session>();
        history.quitting = true;
        let history = &mut history.store;
        if history.file.is_some() && (!open.is_empty() || history.has_changes()) {
            for shelf in open {
                if restarting && (!shelf.paths.is_empty() || shelf.settings.pinned) {
                    history.checkpoint(shelf);
                } else {
                    history.finish(shelf);
                }
            }
            if let Err(err) = history.next_snapshot().save() {
                eprintln!("Cannot save shelf history: {err}");
            }
        }
        async {}
    })
    .detach();
}

pub(crate) fn prepare_restart(cx: &mut App) -> bool {
    let open: Vec<_> = cx
        .windows()
        .into_iter()
        .filter_map(|h| {
            let view = h.downcast::<ShelfWindow>()?.read(cx).ok()?;
            (!view.shelf.items.is_empty() || view.settings.pinned)
                .then(|| SavedShelf::capture(view))
        })
        .collect();
    let session = cx.global_mut::<Session>();
    if !session.pending.is_empty() || session.store.file.is_none() {
        return false;
    }
    for shelf in open {
        session.store.checkpoint(shelf);
    }
    matches!(
        session.store.next_snapshot().save(),
        Ok(SaveOutcome::Committed)
    )
}

pub fn refresh_language(cx: &mut App) {
    if cx.has_global::<Session>() {
        let h = &mut cx.global_mut::<Session>().store;
        for entry in h.entries.iter_mut().chain(h.open.values_mut()) {
            if entry.counted {
                Arc::make_mut(entry).localize_count();
            }
        }
        #[cfg(target_os = "linux")]
        crate::platform::indicator::refresh(cx);
    }
}

pub fn file(cx: &App) -> Option<&std::path::Path> {
    cx.try_global::<Session>()?.store.file.as_deref()
}

pub fn entries(cx: &App) -> &[Arc<SavedShelf>] {
    cx.try_global::<Session>()
        .map_or(&[], |history| &history.store.entries)
}

pub fn recent(cx: &App) -> impl Iterator<Item = &Arc<SavedShelf>> {
    entries(cx).iter().filter(|s| !s.settings.pinned)
}

pub fn pins(cx: &App) -> Vec<&SavedShelf> {
    let Some(session) = cx.try_global::<Session>() else {
        return Vec::new();
    };
    let store = &session.store;
    let mut pins: Vec<_> = store
        .open
        .values()
        .chain(&store.entries)
        .filter(|s| s.settings.pinned)
        .map(Arc::as_ref)
        .collect();
    pins.sort_by_key(|s| s.id);
    pins
}

pub fn open_pin(id: uuid::Uuid, cx: &mut App) {
    let Some(session) = cx.try_global::<Session>() else {
        return;
    };
    let store = &session.store;
    if let Some(saved) = store
        .open
        .get(&id)
        .or_else(|| store.entries.iter().find(|s| s.id == id))
        && saved.settings.pinned
    {
        present(saved.clone(), None, cx);
    }
}

fn update(cx: &mut App, change: impl FnOnce(&mut History)) {
    let history = cx.global_mut::<Session>();
    if history.quitting {
        return;
    }
    let history = &mut history.store;
    change(history);
    if history.file.is_some() {
        let snapshot = history.next_snapshot();
        let write = cx.background_spawn(async move { snapshot.save() });
        cx.spawn(async move |cx| {
            let result = write.await;
            cx.update(|cx| match result {
                Ok(_) => cx.set_global(HistoryWritten),
                Err(err) => report(cx, err),
            })
        })
        .detach();
    }
    refresh_menu(cx);
}

fn refresh_menu(cx: &mut App) {
    #[cfg(target_os = "macos")]
    super::commands::refresh_history(cx);
    #[cfg(target_os = "linux")]
    crate::platform::indicator::refresh(cx);
    #[cfg(not(target_os = "macos"))]
    cx.refresh_windows();
}

pub fn recover(cx: &mut App) -> bool {
    let shelves: Vec<_> = cx
        .global::<Session>()
        .store
        .open
        .values()
        .cloned()
        .collect();
    let recovered = !shelves.is_empty();
    let mut preview = option_env!("RD_UPDATER_TEST_PROFILE")
        .and_then(|_| std::env::args_os().find(|a| a == "--qa-markdown" || a == "--qa-redaction"));
    for saved in shelves {
        cx.global_mut::<Session>()
            .pending
            .entry(saved.id)
            .or_default();
        launch_with_preview((*saved).clone(), preview.take(), cx);
    }
    recovered
}

pub fn changed(view: &mut ShelfWindow, cx: &mut gpui::Context<ShelfWindow>) {
    if !cx
        .try_global::<Session>()
        .is_some_and(|h| h.store.file.is_some() && !h.quitting)
    {
        return;
    }
    view.autosave = Some(cx.spawn(async move |this, cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(300))
            .await;
        let _ = this.update(cx, |view, cx| checkpoint(view, cx));
    }));
}

pub fn checkpoint(view: &ShelfWindow, cx: &mut App) {
    let Some(history) = cx.try_global::<Session>() else {
        return;
    };
    let history = &history.store;
    if view.shelf.items.is_empty() && !view.settings.pinned {
        if history.open.contains_key(&view.history_id)
            || history.entries.iter().any(|e| e.id == view.history_id)
        {
            update(cx, |h| h.finish(SavedShelf::capture(view)));
        }
        return;
    }
    if let Some(write) = snapshot(view, cx) {
        cx.spawn(async move |cx| {
            if let Err(e) = write.await {
                cx.update(|cx| report(cx, e));
            }
        })
        .detach();
    }
}

pub(crate) fn snapshot(
    view: &ShelfWindow,
    cx: &mut App,
) -> Option<gpui::Task<io::Result<SaveOutcome>>> {
    let history = cx.global_mut::<Session>();
    if history.quitting
        || history.store.file.is_none()
        || (view.shelf.items.is_empty() && !view.settings.pinned)
    {
        return None;
    }
    let history = &mut history.store;
    let id = view.history_id;
    let refresh = history.open.get(&id).map_or(view.settings.pinned, |old| {
        old.settings.pinned != view.settings.pinned
            || (old.settings.pinned && old.title != view.title)
    });
    let snapshot = history.checkpoint(SavedShelf::capture(view));
    if refresh {
        refresh_menu(cx);
    }
    Some(cx.background_spawn(async move { snapshot.save() }))
}

pub fn closed(view: &mut ShelfWindow, cx: &mut App) {
    view.autosave = None;
    if let Some(progress) = view.running.take() {
        progress.cancel();
    }
    if cx.has_global::<Session>() {
        update(cx, |history| history.finish(SavedShelf::capture(view)));
    }
}

pub fn clear(cx: &mut App) {
    let session = cx.global_mut::<Session>();
    session.pending.retain(|id, _| {
        session.store.open.contains_key(id)
            || session
                .store
                .entries
                .iter()
                .any(|e| e.settings.pinned && e.id == *id)
    });
    update(cx, |history| history.entries.retain(|s| s.settings.pinned));
}

#[cfg(test)]
pub(crate) fn supersede_next_snapshot(cx: &App) {
    // Run a newer save without the pending operation's recovery data first.
    let mut newer = cx.global::<Session>().store.clone();
    newer.next_snapshot();
    assert_eq!(
        newer.next_snapshot().save().unwrap(),
        SaveOutcome::Committed
    );
}

pub fn reopen(index: usize, cx: &mut App) {
    let Some(saved) = recent(cx).nth(index) else {
        return;
    };
    present(saved.clone(), None, cx);
}

pub fn present(saved: Arc<SavedShelf>, files: Option<gpui::ExternalPaths>, cx: &mut App) {
    for window in cx.windows() {
        if let Some(handle) = window.downcast::<ShelfWindow>()
            && handle
                .read(cx)
                .is_ok_and(|view| view.history_id == saved.id)
        {
            let _ = handle.update(cx, |view, window, cx| {
                if let Some(files) = files {
                    view.collect(files.paths(), window, cx);
                }
                view.interrupt_onboarding(window, cx);
                view.reveal_docked(cx);
                window.activate_window();
            });
            return;
        }
    }
    use std::collections::hash_map::Entry;
    let id = saved.id;
    let incoming = files.map(|f| f.paths().to_vec()).unwrap_or_default();
    match cx.global_mut::<Session>().pending.entry(id) {
        Entry::Occupied(mut job) => {
            job.get_mut().extend(incoming);
            return;
        }
        Entry::Vacant(slot) => {
            slot.insert(incoming);
        }
    }
    #[cfg(not(target_os = "macos"))]
    launch((*saved).clone(), cx);

    #[cfg(target_os = "macos")]
    {
        let lookup = cx.background_spawn(async move { (*saved).clone().locate_files() });
        cx.spawn(async move |cx| {
            let saved = lookup.await;
            let missing = cx.update(|cx| {
                let history = cx.global_mut::<Session>();
                let incoming = history.pending.get(&id)?;
                if history.quitting {
                    return None;
                }
                if !saved.settings.pinned && saved.paths.is_empty() && incoming.is_empty() {
                    history.pending.remove(&id);
                    return Some(true);
                }
                launch(saved, cx);
                Some(false)
            });
            if missing == Some(true) {
                crate::macos::activation::show_alert(
                    "restore-failed",
                    &crate::i18n::tr("restore-missing"),
                );
                cx.update(|cx| {
                    update(cx, |history| history.entries.retain(|entry| entry.id != id));
                });
            }
        })
        .detach();
    }
}

// GPUI registers the window asynchronously. Keep the reservation through
// registration, including the gap after native file resolution has finished.
fn launch(saved: SavedShelf, cx: &mut App) {
    launch_with_preview(saved, None, cx)
}

// Test-only launch arguments belong to the initial restore, never to History or Pins.
fn launch_with_preview(saved: SavedShelf, preview: Option<std::ffi::OsString>, cx: &mut App) {
    let id = saved.id;
    let task = super::build_window(cx, Some(saved), None, false, None, None);
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            let session = cx.global_mut::<Session>();
            let paths = session.pending.remove(&id).unwrap_or_default();
            if session.quitting {
                return;
            }
            match result {
                Ok(window) if !paths.is_empty() => {
                    let _ = window.update(cx, |view, w, cx| view.collect(&paths, w, cx));
                }
                Ok(window) => {
                    if let Some(arg) = preview {
                        let _ = window.update(cx, |view, w, cx| {
                            if arg == "--qa-markdown" {
                                crate::flow::ui::open(
                                    view,
                                    Some(crate::flow::Tool::Markdown),
                                    w,
                                    cx,
                                );
                            } else {
                                crate::flow::ui::redaction::open(view, w, cx);
                            }
                        });
                    }
                }
                Err(error) => report(cx, io::Error::other(error)),
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod tests;
