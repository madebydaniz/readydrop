use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use gpui::{App, AppContext, Global};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Settings, ShelfWindow, Sort, settings::COLORS};

pub const RECENT: usize = 3;
const LIMIT: usize = 50;

// Keep ordinary paths readable, but preserve native filenames that are not UTF-8.
pub(crate) mod paths {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::{
        ffi::OsString,
        path::{Path, PathBuf},
    };

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Text(String),
        Native(OsString),
    }
    impl Stored {
        fn path(self) -> PathBuf {
            match self {
                Self::Text(text) => text.into(),
                Self::Native(name) => name.into(),
            }
        }
    }

    pub mod single {
        use super::*;
        pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
            match path.to_str() {
                Some(text) => serializer.serialize_str(text),
                None => path.as_os_str().serialize(serializer),
            }
        }
        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<PathBuf, D::Error> {
            Stored::deserialize(d).map(Stored::path)
        }
    }

    #[derive(Serialize)]
    struct NativePath<'a>(#[serde(serialize_with = "single::serialize")] &'a Path);

    pub fn serialize<'a, S: Serializer>(
        paths: impl IntoIterator<Item = &'a PathBuf>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(paths.into_iter().map(|p| NativePath(p)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: FromIterator<PathBuf>>(
        d: D,
    ) -> Result<T, D::Error> {
        Ok(Vec::<Stored>::deserialize(d)?
            .into_iter()
            .map(Stored::path)
            .collect())
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedShelf {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    open: bool,
    pub title: String,
    #[serde(default)]
    pub counted: bool,
    #[serde(with = "paths")]
    pub paths: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<crate::identity::Reference>,
    #[serde(default)]
    pub folders: Vec<usize>,
    #[cfg(target_os = "macos")]
    #[serde(default)]
    pub overrides: Option<crate::macos::interaction::Overrides>,
    pub settings: Settings,
    #[serde(default)]
    pub archive: crate::archive::Overrides,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<crate::archive::Retry>,
    pub sort: Sort,
    pub grid: bool,
    pub closed_at: u64,
}

impl SavedShelf {
    fn localize_count(&mut self) {
        if self.counted && self.settings.name.is_empty() {
            let key = if self.folders.is_empty() {
                "file-count"
            } else {
                "item-count"
            };
            self.title = crate::i18n::counted(key, self.paths.len());
        }
    }

    #[cfg(target_os = "macos")]
    fn locate_files(mut self) -> Self {
        let paths = std::mem::take(&mut self.paths);
        let folders: std::collections::HashSet<_> =
            std::mem::take(&mut self.folders).into_iter().collect();
        let mut seen = std::collections::HashSet::new();
        let mut references = std::mem::take(&mut self.references).into_iter();
        for (index, path) in paths.into_iter().enumerate() {
            let reference = references.next().unwrap_or_default();
            if let Some(path) = reference.locate(path).filter(|p| seen.insert(p.clone())) {
                if folders.contains(&index) {
                    self.folders.push(self.paths.len());
                }
                self.paths.push(path);
                self.references.push(reference.for_scan());
            } else if self.settings.name.is_empty() {
                self.counted = true;
            }
        }
        self.localize_count();
        self
    }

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

#[derive(Clone, Default)]
pub struct History {
    file: Option<PathBuf>,
    entries: Vec<Arc<SavedShelf>>,
    open: std::collections::BTreeMap<Uuid, Arc<SavedShelf>>,
    revision: u64,
    latest_attempt: Arc<Mutex<u64>>,
    quitting: bool,
    #[cfg(target_os = "macos")]
    pending: std::collections::HashMap<Uuid, Vec<PathBuf>>,
}

impl Global for History {}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SaveOutcome {
    Committed,
    Superseded,
}

impl History {
    fn load(file: PathBuf) -> io::Result<Self> {
        let mut history = Self {
            file: Some(file.clone()),
            ..Self::default()
        };
        let bytes = match fs::read(&file) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(history),
            Err(err) => return Err(err),
        };
        let mut migrate = false;
        let rows = serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).unwrap_or_else(|_| {
            migrate = true;
            Vec::new()
        });
        for row in rows {
            migrate |= row.get("folders").is_none() || row.get("id").is_none();
            let Ok(mut entry) = serde_json::from_value::<SavedShelf>(row) else {
                migrate = true;
                continue;
            };
            if entry.paths.is_empty() || entry.paths.iter().any(|p| !p.is_absolute()) {
                migrate = true;
                continue;
            }
            if entry.id.is_nil() || history.entries.iter().any(|old| old.id == entry.id) {
                entry.id = Uuid::new_v4();
                migrate = true;
            }
            if entry.settings.color >= COLORS.len() {
                entry.settings.color = 0;
            }
            if entry.settings.name.is_empty() {
                if let [path] = entry.paths.as_slice()
                    && path
                        .file_name()
                        .is_some_and(|name| name == entry.title.as_str())
                {
                    entry.counted = true;
                }
                entry.localize_count();
            }
            if entry.open {
                history.open.insert(entry.id, Arc::new(entry));
            } else if history.entries.len() < LIMIT {
                history.entries.push(Arc::new(entry));
            } else {
                migrate = true;
            }
        }
        history
            .entries
            .retain(|entry| !history.open.contains_key(&entry.id));
        if migrate {
            let backup = file.with_file_name(format!("history-{}.backup.json", Uuid::new_v4()));
            let mut temp =
                tempfile::NamedTempFile::new_in(file.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
            temp.write_all(&bytes)?;
            temp.as_file_mut().sync_all()?;
            temp.persist_noclobber(backup)?;
            history.save()?;
        }
        Ok(history)
    }

    fn save(&self) -> io::Result<SaveOutcome> {
        let path = self.file.as_ref().ok_or(io::ErrorKind::NotConnected)?;
        let rows: Vec<_> = self
            .open
            .values()
            .chain(
                self.entries
                    .iter()
                    .filter(|e| !self.open.contains_key(&e.id)),
            )
            .collect();
        for entry in &rows {
            for (reference, path) in entry.references.iter().zip(&entry.paths) {
                reference.remember(path);
            }
        }
        // Even a failed Clear fences older snapshots. The same revision can retry.
        let mut latest = self
            .latest_attempt
            .lock()
            .map_err(|_| io::Error::other("history lock"))?;
        if *latest > self.revision {
            return Ok(SaveOutcome::Superseded);
        }
        *latest = self.revision;
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&serde_json::to_vec(&rows)?)?;
        temp.as_file_mut().sync_all()?;
        temp.persist(path)?;
        Ok(SaveOutcome::Committed)
    }

    fn finish(&mut self, shelf: SavedShelf) {
        if shelf.paths.is_empty() {
            self.open.remove(&shelf.id);
            self.entries.retain(|old| old.id != shelf.id);
        } else {
            self.remember(shelf);
        }
    }

    fn remember(&mut self, shelf: SavedShelf) {
        self.open.remove(&shelf.id);
        self.entries.retain(|old| old.id != shelf.id);
        self.entries.insert(0, Arc::new(shelf));
        self.entries.truncate(LIMIT);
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
    cx.set_global(history);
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
        let history = cx.global_mut::<History>();
        history.quitting = true;
        if history.file.is_some() && (!open.is_empty() || history.revision > 0) {
            for shelf in open {
                history.finish(shelf);
            }
            history.revision += 1;
            if let Err(err) = history.save() {
                eprintln!("Cannot save shelf history: {err}");
            }
        }
        async {}
    })
    .detach();
}

#[cfg(target_os = "macos")]
pub fn refresh_language(cx: &mut App) {
    if cx.has_global::<History>() {
        for entry in &mut cx.global_mut::<History>().entries {
            if entry.counted {
                Arc::make_mut(entry).localize_count();
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub fn file(cx: &App) -> Option<&std::path::Path> {
    cx.try_global::<History>()?.file.as_deref()
}

pub fn entries(cx: &App) -> &[Arc<SavedShelf>] {
    cx.try_global::<History>()
        .map_or(&[], |history| &history.entries)
}

fn update(cx: &mut App, change: impl FnOnce(&mut History)) {
    let history = cx.global_mut::<History>();
    if history.quitting {
        return;
    }
    change(history);
    if history.file.is_some() {
        history.revision += 1;
        let snapshot = history.clone();
        let write = cx.background_spawn(async move { snapshot.save() });
        cx.spawn(async move |cx| {
            if let Err(err) = write.await {
                cx.update(|cx| report(cx, err));
            }
        })
        .detach();
    }
    #[cfg(target_os = "macos")]
    crate::macos::menu::refresh_history(cx);
}

pub fn recover(cx: &mut App) -> bool {
    let shelves: Vec<_> = cx.global::<History>().open.values().cloned().collect();
    let recovered = !shelves.is_empty();
    for saved in shelves {
        crate::open_window(cx, Some((*saved).clone()), None, false);
    }
    recovered
}

pub fn changed(view: &mut ShelfWindow, cx: &mut gpui::Context<ShelfWindow>) {
    if !cx
        .try_global::<History>()
        .is_some_and(|h| h.file.is_some() && !h.quitting)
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
    let Some(history) = cx.try_global::<History>() else {
        return;
    };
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
    let history = cx.global_mut::<History>();
    if history.quitting || history.file.is_none() || view.shelf.items.is_empty() {
        return None;
    }
    let mut shelf = SavedShelf::capture(view);
    shelf.open = true;
    history.open.insert(shelf.id, Arc::new(shelf));
    history.revision += 1;
    let snapshot = history.clone();
    Some(cx.background_spawn(async move { snapshot.save() }))
}

pub fn closed(view: &mut ShelfWindow, cx: &mut App) {
    view.autosave = None;
    if let Some(progress) = view.running.take() {
        progress.cancel();
    }
    if cx.has_global::<History>() {
        update(cx, |history| history.finish(SavedShelf::capture(view)));
    }
}

pub fn clear(cx: &mut App) {
    update(cx, |history| {
        history.entries.clear();
        #[cfg(target_os = "macos")]
        history.pending.clear();
    });
}

#[cfg(test)]
pub(crate) fn supersede_next_snapshot(cx: &App) {
    // Run a newer save without the pending operation's recovery data first.
    let mut newer = cx.global::<History>().clone();
    newer.revision += 2;
    assert_eq!(newer.save().unwrap(), SaveOutcome::Committed);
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
        match cx.global_mut::<History>().pending.entry(id) {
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
                let history = cx.global_mut::<History>();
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
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[test]
    fn failed_newer_save_cannot_acknowledge_an_older_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("blocked");
        fs::write(&parent, b"not a directory").unwrap();
        let older = History {
            file: Some(parent.join("history.json")),
            revision: 1,
            ..History::default()
        };
        let mut newer = older.clone();
        newer.revision += 1;

        assert!(newer.save().is_err());
        assert_eq!(older.save().unwrap(), SaveOutcome::Superseded);
        assert!(!parent.join("history.json").exists());
        fs::remove_file(&parent).unwrap();
        assert_eq!(newer.save().unwrap(), SaveOutcome::Committed);
        assert_eq!(fs::read(parent.join("history.json")).unwrap(), b"[]");
    }

    #[gpui::test]
    fn newer_save_and_failed_clear_both_fence_older_records(cx: &mut TestAppContext) {
        let (dir, db, paths) = setup(cx);
        add(cx, &paths[..1]);
        let older = cx.update(|cx| cx.global::<History>().clone());
        add(cx, &paths[1..]);
        let before_clear = cx.update(|cx| cx.global::<History>().clone());
        assert_eq!(older.save().unwrap(), SaveOutcome::Superseded);
        assert_eq!(History::load(db.clone()).unwrap().entries.len(), 2);

        // Fail persist, then remove the obstruction before the delayed write runs.
        fs::rename(&db, dir.path().join("previous.json")).unwrap();
        fs::create_dir(&db).unwrap();
        let mut cleared = before_clear.clone();
        cleared.entries.clear();
        cleared.revision += 1;
        assert!(cleared.save().is_err());
        fs::remove_dir(&db).unwrap();
        assert_eq!(before_clear.save().unwrap(), SaveOutcome::Superseded);
        assert!(!db.exists());
        cleared.revision += 1;
        assert_eq!(cleared.save().unwrap(), SaveOutcome::Committed);
        assert_eq!(fs::read(db).unwrap(), b"[]");
    }

    #[gpui::test]
    fn crash_snapshot_restores_one_live_shelf_and_cannot_undo_clear(cx: &mut TestAppContext) {
        let (dir, db, paths) = setup(cx);
        let (view, panel) = cx.add_window_view(ShelfWindow::new);
        panel.update(|w, c| view.update(c, |s, c| s.collect(&paths[..1], w, c)));
        panel.run_until_parked();
        panel
            .executor()
            .advance_clock(std::time::Duration::from_millis(350));
        panel.run_until_parked();
        let stale = History::load(db.clone()).unwrap();
        let id = view.read_with(panel, |s, _| s.history_id);
        assert_eq!(stale.open[&id].paths, paths[..1]);
        panel.update(|w, c| {
            view.update(c, |s, c| {
                s.collect(&paths[1..], w, c);
                s.apply_settings(
                    Settings {
                        name: "Recovered".into(),
                        ..Default::default()
                    },
                    w,
                    c,
                );
            })
        });
        panel.run_until_parked();
        panel
            .executor()
            .advance_clock(std::time::Duration::from_millis(350));
        panel.run_until_parked();
        // Copy only the on-disk checkpoint, without closing the shelf or running quit handlers.
        let profile = dir.path().join("crash.json");
        fs::copy(&db, &profile).unwrap();
        let delayed = panel.update(|_, c| c.global::<History>().clone());
        drop(view);
        panel.update(|w, _| w.remove_window());
        cx.run_until_parked();
        cx.update(clear);
        cx.run_until_parked();
        assert_eq!(delayed.save().unwrap(), SaveOutcome::Superseded);
        assert!(History::load(db).unwrap().open.is_empty());
        cx.update(|c| {
            install(c, profile.clone());
            recover(c);
        });
        cx.run_until_parked();
        cx.update(|c| {
            assert_eq!(c.windows().len(), 1);
            let handle = c.windows()[0].downcast::<ShelfWindow>().unwrap();
            let s = handle.read(c).unwrap();
            assert_eq!(s.history_id, id);
            assert_eq!(s.title, "Recovered");
            assert_eq!(s.shelf.items.len(), 2);
            assert!(entries(c).is_empty());
            handle
                .update(c, |s, w, c| s.perform(crate::ShelfAction::Clear, w, c))
                .unwrap();
        });
        cx.run_until_parked();
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(350));
        cx.run_until_parked();
        assert!(History::load(profile).unwrap().open.is_empty());
    }

    #[gpui::test]
    fn closing_and_reloading_preserves_all_paths_and_shelf_options(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state/history.json");
        let paths = ["z.txt", "a.txt"].map(|name| dir.path().join(name));
        for path in &paths {
            fs::write(path, "original content").unwrap();
        }
        cx.set_global(History::load(file.clone()).unwrap());
        let (view, window_cx) = cx.add_window_view(ShelfWindow::new);
        window_cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.collect(&paths, window, cx);
                view.shelf.sort_by(Sort::Name);
                view.shelf.items[0].selected = true;
                view.grid = true;
                view.apply_settings(
                    Settings {
                        name: "Inbox".to_owned(),
                        color: 2,
                        pinned: true,
                        #[cfg(target_os = "macos")]
                        own_space: false,
                    },
                    window,
                    cx,
                );
            });
        });
        drop(view);
        window_cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
        let mut history = History::load(file.clone()).unwrap();
        assert_eq!(history.entries.len(), 1);
        assert!(
            !fs::read_to_string(&file)
                .unwrap()
                .contains("original content")
        );
        let saved = history.entries.remove(0);
        assert_eq!(saved.paths, paths);
        assert_eq!(saved.title, "Inbox");
        fs::remove_file(&paths[0]).unwrap();
        let (view, window_cx) = cx.add_window_view(ShelfWindow::new);
        window_cx.update(|window, cx| {
            view.update(cx, |view, cx| view.restore((*saved).clone(), window, cx));
            clear(cx);
        });
        window_cx.run_until_parked();
        view.read_with(window_cx, |view, _| {
            assert_eq!(view.shelf.items.len(), 2);
            assert_eq!(view.shelf.batch_paths(), [(paths[1].clone(), false)]);
            assert_eq!(view.shelf.items[0].path, paths[1]);
            assert_eq!(view.settings.color, 2);
            assert!(view.settings.pinned && view.grid);
            assert_eq!(view.shelf.sort, Sort::Name);
            assert_eq!(view.title, "Inbox");
        });
        assert!(History::load(file).unwrap().entries.is_empty());
        assert_eq!(fs::read_to_string(&paths[1]).unwrap(), "original content");
    }

    #[gpui::test]
    fn independent_shelves_with_identical_files_keep_distinct_ids(cx: &mut TestAppContext) {
        cx.set_global(History::default());
        let dir = tempfile::tempdir().unwrap();
        for name in ["one", "two", "three", "four", "two", ""] {
            let (view, window_cx) = cx.add_window_view(ShelfWindow::new);
            if !name.is_empty() {
                let path = dir.path().join(name);
                fs::write(&path, name).unwrap();
                window_cx.update(|window, cx| {
                    view.update(cx, |view, cx| view.collect(&[path], window, cx));
                });
            }
            drop(view);
            window_cx.update(|window, _| window.remove_window());
        }
        cx.read_global::<History, _>(|history, _| {
            assert_ne!(history.entries[0].id, history.entries[3].id);
            let paths: Vec<_> = history.entries.iter().map(|s| s.paths[0].clone()).collect();
            assert_eq!(
                paths,
                ["two", "four", "three", "two", "one"].map(|name| dir.path().join(name))
            );
        });
    }

    #[gpui::test]
    fn editing_a_legacy_shelf_updates_only_its_own_history_row(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let desktop = dir.path().join("Desktop");
        fs::create_dir(&desktop).unwrap();
        let [first, second, extra] =
            ["first.png", "second.png", "extra.pdf"].map(|f| desktop.join(f));
        for path in [&first, &second, &extra] {
            fs::write(path, []).unwrap();
        }
        let file = dir.path().join("history.json");
        let legacy = [&first, &second].map(|path| {
            serde_json::json!({
                "title": path.file_name().unwrap().to_str().unwrap(), "paths": [path],
                "settings": {}, "sort": "Added", "grid": false, "closed_at": 1
            })
        });
        fs::write(&file, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let history = History::load(file.clone()).unwrap();
        let id = history.entries[1].id;
        assert!(history.entries.iter().all(|e| e.title == "1 file"));
        cx.set_global(history);
        cx.update(|cx| {
            reopen(1, cx);
        });
        cx.run_until_parked();
        cx.update(|cx| reopen(1, cx));
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(cx.windows().len(), 1);
            let handle = cx.windows()[0].downcast::<ShelfWindow>().unwrap();
            handle
                .update(cx, |view, window, cx| {
                    view.collect(std::slice::from_ref(&extra), window, cx);
                    assert_eq!(view.title, "2 files");
                    window.remove_window();
                })
                .unwrap();
        });
        cx.run_until_parked();

        let history = History::load(file).unwrap();
        assert_eq!(history.entries.len(), 2);
        assert_eq!(history.entries[0].id, id);
        assert_eq!(history.entries[0].title, "2 files");
        assert_eq!(history.entries[0].paths, [second, extra]);
        assert_eq!(history.entries[1].paths, [first]);
    }

    fn add(cx: &mut TestAppContext, paths: &[PathBuf]) {
        let (v, panel) = cx.add_window_view(ShelfWindow::new);
        panel.update(|w, c| v.update(c, |s, c| s.collect(paths, w, c)));
        drop(v);
        panel.update(|w, _| w.remove_window());
        cx.run_until_parked();
    }
    fn close_first(cx: &mut TestAppContext) {
        cx.update(|c| {
            c.windows()[0]
                .downcast::<ShelfWindow>()
                .unwrap()
                .update(c, |_, w, _| w.remove_window())
                .unwrap()
        });
        cx.run_until_parked();
    }
    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn pending_restore_keeps_incoming_files_when_originals_are_gone(cx: &mut TestAppContext) {
        let (_dir, _db, files) = setup(cx);
        add(cx, &files[..1]);
        fs::remove_file(&files[0]).unwrap();
        cx.update(|cx| {
            let saved = entries(cx)[0].clone();
            reopen(0, cx);
            present(
                saved,
                Some(gpui::ExternalPaths(files[1..].iter().cloned().collect())),
                cx,
            );
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(cx.windows().len(), 1);
            let handle = cx.windows()[0].downcast::<ShelfWindow>().unwrap();
            assert_eq!(
                handle.read(cx).unwrap().shelf.batch_paths(),
                [(files[1].clone(), false)]
            );
        });
    }

    fn setup(cx: &mut TestAppContext) -> (tempfile::TempDir, PathBuf, [PathBuf; 2]) {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("history.json");
        let files = ["local.txt", "removable.txt"].map(|s| dir.path().join(s));
        for file in &files {
            fs::write(file, b"ok").unwrap();
        }
        cx.update(|c| install(c, db.clone()));
        (dir, db, files)
    }
    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn reopening_tracks_moves_and_prunes_only_deleted_files(cx: &mut TestAppContext) {
        let (dir, db, files) = setup(cx);
        let folder = dir.path().join("folder");
        fs::create_dir(&folder).unwrap();
        add(cx, &[files[0].clone(), files[1].clone(), folder.clone()]);
        let moved = dir.path().join("moved.txt");
        fs::rename(&files[1], &moved).unwrap();
        fs::remove_file(&files[0]).unwrap();
        cx.update(|cx| {
            install(cx, db.clone());
            reopen(0, cx);
            reopen(0, cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(cx.windows().len(), 1);
            let handle = cx.windows()[0].downcast::<ShelfWindow>().unwrap();
            let shelf = handle.read(cx).unwrap();
            let batch = shelf.shelf.batch_paths();
            assert_eq!(batch.len(), 2);
            assert_eq!(
                batch[0].0.canonicalize().unwrap(),
                moved.canonicalize().unwrap()
            );
            assert_eq!(batch[1], (folder.clone(), true));
            assert_eq!(shelf.shelf.items.len(), 2);
            assert_eq!(shelf.title, crate::i18n::counted("item-count", 2));
        });
        close_first(cx);
        let persisted = History::load(db.clone()).unwrap();
        assert_eq!(persisted.entries[0].folders, [1]);
        assert_eq!(persisted.entries[0].references.len(), 2);
        fs::remove_file(&moved).unwrap();
        fs::remove_dir(&folder).unwrap();
        cx.update(|cx| reopen(0, cx));
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(cx.windows().is_empty());
            assert!(cx.global::<History>().pending.is_empty());
            assert!(entries(cx).is_empty());
        });
        assert!(History::load(db).unwrap().entries.is_empty());
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn failed_restore_forgets_only_the_missing_shelf_even_if_titles_match(cx: &mut TestAppContext) {
        let (_dir, db, files) = setup(cx);
        add(cx, &files[..1]);
        add(cx, &files[1..]);
        let keep = cx.update(|cx| {
            assert_eq!(entries(cx)[0].title, entries(cx)[1].title);
            entries(cx)[0].id
        });
        fs::remove_file(&files[0]).unwrap();
        cx.update(|cx| reopen(1, cx));
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(cx.windows().is_empty());
            assert_eq!(entries(cx).len(), 1);
            assert_eq!(entries(cx)[0].id, keep);
        });
        let saved = History::load(db).unwrap();
        assert_eq!(saved.entries.len(), 1);
        assert_eq!(saved.entries[0].id, keep);
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn clearing_history_cancels_pending_restore(cx: &mut TestAppContext) {
        let (_dir, _db, files) = setup(cx);
        add(cx, &files);
        cx.update(|cx| {
            reopen(0, cx);
            clear(cx);
        });
        cx.run_until_parked();
        cx.update(|cx| assert!(cx.windows().is_empty() && entries(cx).is_empty()));
    }

    #[gpui::test]
    fn partial_reopen_without_editing_retains_offline_reference(cx: &mut TestAppContext) {
        let (dir, db, files) = setup(cx);
        add(cx, &files);
        let temp = dir.path().join("detached");
        fs::rename(&files[1], &temp).unwrap();
        cx.update(|c| reopen(0, c));
        cx.run_until_parked();
        close_first(cx);
        fs::rename(&temp, &files[1]).unwrap();
        let h = History::load(db).unwrap();
        assert_eq!(
            h.entries[0].paths.len(),
            2,
            "reconnected, both originals exist"
        );
    }
    #[gpui::test]
    fn repeated_missing_reopen_does_not_spawn_duplicate_windows(cx: &mut TestAppContext) {
        let (dir, _db, files) = setup(cx);
        add(cx, &files[..1]);
        fs::rename(&files[0], dir.path().join("detached")).unwrap();
        for _ in 0..2 {
            cx.update(|c| reopen(0, c));
            cx.run_until_parked();
        }
        cx.update(|c| {
            assert!(
                c.windows().len() == 1,
                "{} windows after two attempts",
                c.windows().len()
            )
        });
    }
    #[gpui::test]
    fn duplicate_collection_does_not_overwrite_reopened_shelf(cx: &mut TestAppContext) {
        let (_dir, db, files) = setup(cx);
        add(cx, &files[..1]);
        cx.update(|c| reopen(0, c));
        cx.run_until_parked();
        cx.update(|c| {
            c.windows()[0]
                .downcast::<ShelfWindow>()
                .unwrap()
                .update(c, |s, w, c| s.collect(&files[1..], w, c))
                .unwrap()
        });
        let (v, panel) = cx.add_window_view(ShelfWindow::new);
        panel.update(|w, c| {
            v.update(c, |s, c| {
                s.collect(&files[..1], w, c);
                s.apply_settings(
                    Settings {
                        color: 3,
                        ..Settings::default()
                    },
                    w,
                    c,
                );
            })
        });
        drop(v);
        panel.update(|w, _| w.remove_window());
        cx.run_until_parked();
        let other = History::load(db.clone()).unwrap();
        assert_eq!(other.entries[0].settings.color, 3);
        close_first(cx);
        let h = History::load(db).unwrap();
        assert_eq!(
            h.entries.len(),
            2,
            "the two shelves have different contents and colors"
        );
        assert_eq!(h.entries[1].settings.color, 3);
    }
    #[gpui::test]
    fn quit_with_open_shelves_saves(cx: &mut TestAppContext) {
        let (_dir, db, files) = setup(cx);
        for f in files {
            cx.update(|c| {
                crate::open_window(
                    c,
                    None,
                    Some(gpui::ExternalPaths([f].into_iter().collect())),
                    false,
                )
            });
        }
        cx.run_until_parked();
        cx.update(|c| c.shutdown());
        assert_eq!(History::load(db).unwrap().entries.len(), 2);
    }

    #[cfg(unix)]
    #[gpui::test]
    fn a_non_unicode_file_does_not_prevent_later_saves(cx: &mut TestAppContext) {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        let (dir, db, files) = setup(cx);
        add(cx, &files[..1]);
        let name = OsString::from_vec(vec![b'f', 0xfe, b'x']);
        let path = dir.path().join(name);
        add(cx, std::slice::from_ref(&path));
        add(cx, &files[1..]);
        let h = History::load(db).unwrap();
        assert_eq!(h.entries[1].paths[0], path);
        assert_eq!(
            h.entries[0].paths[0], files[1],
            "an unrelated subsequent shelf was not persisted"
        );
    }

    #[gpui::test]
    fn automatic_count_matches_current_app_language(cx: &mut TestAppContext) {
        let (_dir, db, files) = setup(cx);
        add(cx, &files);
        let mut h = History::load(db.clone()).unwrap();
        assert!(h.entries[0].counted);
        Arc::make_mut(&mut h.entries[0]).title = "2 Dateien".into();
        h.save().unwrap();
        let reread = History::load(db).unwrap();
        assert_eq!(
            reread.entries[0].title,
            crate::i18n::counted("file-count", 2)
        );
    }

    #[gpui::test]
    fn last_closed_clipboard_cannot_forget_unavailable_files(cx: &mut TestAppContext) {
        let (dir, db, files) = setup(cx);
        add(cx, &files);
        let backup = dir.path().join("offline");
        fs::rename(&files[1], &backup).unwrap();
        let third = dir.path().join("third.txt");
        fs::write(&third, b"third").unwrap();
        cx.update(|c| {
            let item = entries(c)[0].clone();
            present(
                item,
                Some(gpui::ExternalPaths([third].into_iter().collect())),
                c,
            );
        });
        cx.run_until_parked();
        close_first(cx);
        fs::rename(&backup, &files[1]).unwrap();
        let h = History::load(db).unwrap();
        assert_eq!(h.entries[0].paths.len(), 3);
    }

    #[test]
    fn migration_backs_up_before_limiting_and_keeps_newest_valid_shelves() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("history.json");
        let mut rows = (0..55)
            .map(|i| {
                serde_json::json!({
                    "title": format!("Shelf {i}"), "paths": [dir.path().join(i.to_string())],
                    "settings": {}, "sort": "Added", "grid": false, "closed_at": 100 - i
                })
            })
            .collect::<Vec<_>>();
        rows.insert(1, serde_json::json!({"paths": false}));
        let original = serde_json::to_vec(&rows).unwrap();
        fs::write(&db, &original).unwrap();
        let history = History::load(db.clone()).unwrap();
        assert_eq!(history.entries.len(), LIMIT);
        assert_eq!(history.entries[0].title, "Shelf 0");
        assert_eq!(history.entries[LIMIT - 1].title, "Shelf 49");
        let mut again = History::load(db.clone()).unwrap();
        assert_eq!(again.entries[0].id, history.entries[0].id);
        let backups = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p != &db)
            .collect::<Vec<_>>();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0]).unwrap(), original);
        let mut next = (*history.entries[0]).clone();
        next.id = Uuid::new_v4();
        again.remember(next);
        assert_eq!(again.entries.len(), LIMIT);
        assert_eq!(again.entries[LIMIT - 1].title, "Shelf 48");
        let stale = again.clone();
        again.entries.clear();
        again.revision += 1;
        assert_eq!(again.save().unwrap(), SaveOutcome::Committed);
        assert_eq!(stale.save().unwrap(), SaveOutcome::Superseded);
        assert!(History::load(db).unwrap().entries.is_empty());
    }

    #[gpui::test]
    fn corrupt_history_is_preserved_and_subsequent_saves_work(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("history.json");
        fs::write(&db, b"[{").unwrap();
        cx.update(|c| install(c, db.clone()));
        add(cx, &[dir.path().join("new")]);
        assert_eq!(History::load(db).unwrap().entries.len(), 1);
        assert!(
            fs::read_dir(dir.path())
                .unwrap()
                .any(|e| fs::read(e.unwrap().path()).unwrap() == b"[{")
        );
    }
}
