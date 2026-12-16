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
    #[cfg(target_os = "macos")]
    pending: std::collections::HashMap<uuid::Uuid, Vec<PathBuf>>,
}
impl Global for Session {}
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
            #[cfg(target_os = "macos")]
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
    let history = History::load(file).unwrap_or_else(|err| {
        report(cx, err);
        History::default()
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
        let history = cx.global_mut::<Session>();
        history.quitting = true;
        let history = &mut history.store;
        if history.file.is_some() && (!open.is_empty() || history.has_changes()) {
            for shelf in open {
                history.finish(shelf);
            }
            if let Err(err) = history.next_snapshot().save() {
                eprintln!("Cannot save shelf history: {err}");
            }
        }
        async {}
    })
    .detach();
}

#[cfg(target_os = "macos")]
pub fn refresh_language(cx: &mut App) {
    if cx.has_global::<Session>() {
        for entry in &mut cx.global_mut::<Session>().store.entries {
            if entry.counted {
                Arc::make_mut(entry).localize_count();
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub fn file(cx: &App) -> Option<&std::path::Path> {
    cx.try_global::<Session>()?.store.file.as_deref()
}

pub fn entries(cx: &App) -> &[Arc<SavedShelf>] {
    cx.try_global::<Session>()
        .map_or(&[], |history| &history.store.entries)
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
            if let Err(err) = write.await {
                cx.update(|cx| report(cx, err));
            }
        })
        .detach();
    }
    #[cfg(target_os = "macos")]
    super::commands::refresh_history(cx);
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
    for saved in shelves {
        crate::open_window(cx, Some((*saved).clone()), None, false);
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
    if view.shelf.items.is_empty() {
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
    if history.quitting || history.store.file.is_none() || view.shelf.items.is_empty() {
        return None;
    }
    let history = &mut history.store;
    let snapshot = history.checkpoint(SavedShelf::capture(view));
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
    #[cfg(target_os = "macos")]
    cx.global_mut::<Session>().pending.clear();
    update(cx, |history| history.entries.clear());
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
    let Some(saved) = entries(cx).get(index) else {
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
                window.activate_window();
            });
            return;
        }
    }
    #[cfg(not(target_os = "macos"))]
    crate::open_window(cx, Some((*saved).clone()), files, false);

    #[cfg(target_os = "macos")]
    {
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
        let lookup = cx.background_spawn(async move { (*saved).clone().locate_files() });
        cx.spawn(async move |cx| {
            let saved = lookup.await;
            let Some(incoming) = cx.update(|cx| {
                let history = cx.global_mut::<Session>();
                history.pending.remove(&id).filter(|_| !history.quitting)
            }) else {
                return;
            };
            if saved.paths.is_empty() && incoming.is_empty() {
                crate::macos::activation::show_alert(
                    "restore-failed",
                    &crate::i18n::tr("restore-missing"),
                );
                cx.update(|cx| {
                    update(cx, |history| history.entries.retain(|entry| entry.id != id));
                });
                return;
            }
            let files =
                (!incoming.is_empty()).then(|| gpui::ExternalPaths(incoming.into_iter().collect()));
            cx.update(|cx| crate::open_window(cx, Some(saved), files, false));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
