use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui::{App, Global};
use serde::{Deserialize, Serialize};

use crate::{Settings, ShelfWindow, Sort, settings::COLORS};

pub const RECENT: usize = 3;

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedShelf {
    pub title: String,
    pub paths: Vec<PathBuf>,
    pub settings: Settings,
    pub sort: Sort,
    pub grid: bool,
    pub closed_at: u64,
}

impl SavedShelf {
    fn capture(view: &ShelfWindow) -> Self {
        Self {
            title: view.title.clone(),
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

    fn remember(&mut self, shelf: SavedShelf) {
        self.entries.retain(|other| {
            other.paths != shelf.paths || other.settings.name != shelf.settings.name
        });
        self.entries.insert(0, shelf);
    }
}

pub fn install(cx: &mut App) {
    let history = dirs::data_local_dir()
        .ok_or_else(|| io::Error::other("no local data directory"))
        .and_then(|dir| History::load(dir.join("ReadyDrop").join("history.json")))
        .unwrap_or_else(|err| {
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
    if let Some(saved) = entries(cx).get(index).cloned() {
        crate::open_window(cx, Some(saved));
    }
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
            let titles: Vec<_> = history.entries.iter().map(|s| s.title.as_str()).collect();
            assert_eq!(&titles[..RECENT], ["two", "four", "three"]);
            assert_eq!(titles[RECENT..], ["one"]);
        });
    }
}
