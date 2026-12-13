use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Settings, ShelfWindow, Sort, settings::COLORS};

pub const RECENT: usize = 3;

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedShelf {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub title: String,
    #[serde(default)]
    pub counted: bool,
    pub paths: Vec<PathBuf>,
    pub settings: Settings,
    pub sort: Sort,
    pub grid: bool,
    pub closed_at: u64,
}

impl SavedShelf {
    fn capture(view: &ShelfWindow) -> Self {
        Self {
            id: view.history_id.unwrap_or_else(Uuid::new_v4),
            title: view.title.clone(),
            counted: view.settings.name.is_empty() && view.title == view.shelf.default_name(),
            paths: view.shelf.paths_in_added_order(),
            settings: view.settings.clone(),
            sort: view.shelf.sort,
            grid: view.grid,
            closed_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        }
    }
}

#[derive(Default)]
pub struct History {
    file: Option<PathBuf>,
    entries: Vec<SavedShelf>,
}

impl Global for History {}

impl History {
    fn load(file: PathBuf) -> io::Result<Self> {
        let mut entries: Vec<SavedShelf> = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(err) if err.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(err) => return Err(err),
        };
        entries.retain(|entry| !entry.paths.is_empty());
        for entry in &mut entries {
            // Earlier versions used the full filename as the automatic title.
            if entry.settings.name.is_empty()
                && let [path] = entry.paths.as_slice()
                && path
                    .file_name()
                    .is_some_and(|name| name == entry.title.as_str())
            {
                entry.title = crate::i18n::counted("file-count", 1);
                entry.counted = true;
            }
            if entry.settings.color >= COLORS.len() {
                entry.settings.color = 0;
            }
        }
        Ok(Self {
            file: Some(file),
            entries,
        })
    }

    fn save(&self) -> io::Result<()> {
        let Some(path) = self.file.as_ref() else {
            return Ok(());
        };
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&serde_json::to_vec(&self.entries)?)?;
        temp.as_file_mut().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }

    fn remember(&mut self, mut shelf: SavedShelf) {
        let previous = self
            .entries
            .iter()
            .position(|old| old.id == shelf.id)
            .or_else(|| {
                self.entries.iter().position(|old| {
                    old.paths == shelf.paths
                        && (old.title == shelf.title
                            || (old.settings.name.is_empty() && shelf.settings.name.is_empty()))
                })
            });
        if let Some(index) = previous {
            shelf.id = self.entries.remove(index).id;
        }
        self.entries.insert(0, shelf);
    }
}

pub fn install(cx: &mut App, file: PathBuf) {
    let history = History::load(file).unwrap_or_else(|err| {
        eprintln!("Cannot read shelf history: {err}");
        History::default()
    });
    cx.set_global(history);
}

pub fn entries(cx: &App) -> &[SavedShelf] {
    cx.try_global::<History>()
        .map_or(&[], |history| &history.entries)
}

fn update(cx: &mut App, change: impl FnOnce(&mut History)) {
    let history = cx.global_mut::<History>();
    change(history);
    if let Err(err) = history.save() {
        eprintln!("Cannot save shelf history: {err}");
    }
    #[cfg(target_os = "macos")]
    crate::macos::menu::refresh_history(cx);
}

pub fn closed(view: &mut ShelfWindow, cx: &mut App) {
    if !view.shelf.items.is_empty() && cx.has_global::<History>() {
        update(cx, |history| history.remember(SavedShelf::capture(view)));
    }
}

pub fn clear(cx: &mut App) {
    update(cx, |history| history.entries.clear());
}

pub fn reopen(index: usize, cx: &mut App) {
    let Some(saved) = entries(cx).get(index) else {
        return;
    };
    present(saved.clone(), None, cx);
}

pub fn present(saved: SavedShelf, files: Option<gpui::ExternalPaths>, cx: &mut App) {
    for window in cx.windows() {
        if let Some(handle) = window.downcast::<ShelfWindow>()
            && handle
                .read(cx)
                .is_ok_and(|view| view.history_id == Some(saved.id))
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
    crate::open_window(cx, Some(saved), files, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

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
            view.update(cx, |view, cx| view.restore(saved, window, cx));
            clear(cx);
        });
        view.read_with(window_cx, |view, _| {
            assert_eq!(view.shelf.items.len(), 1);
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
    fn recent_shelves_are_unique_newest_first_and_empty_shelves_are_ignored(
        cx: &mut TestAppContext,
    ) {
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
            let paths: Vec<_> = history.entries.iter().map(|s| s.paths[0].clone()).collect();
            assert_eq!(
                paths,
                ["two", "four", "three", "one"].map(|name| dir.path().join(name))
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
}
