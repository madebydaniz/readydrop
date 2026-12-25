use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[cfg(not(target_os = "macos"))]
use super::portable::execute;
#[cfg(target_os = "macos")]
use crate::macos::transfer::execute;
use gpui::{AppContext, Context, Window};

use super::conflict::{Choice, Conflict, Decisions, Requests, available_name};
use crate::{
    ShelfWindow,
    i18n::tr,
    identity::Reference,
    shelf::{Shelf, Source},
    transfer::choose_folder,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Transfer {
    Copy,
    Move,
}

#[derive(Default)]
pub(crate) struct Outcome {
    moved: HashMap<PathBuf, (Reference, PathBuf, Reference)>,
    pub(crate) errors: Vec<String>,
}

impl Transfer {
    fn for_source(self, source: &Source) -> Self {
        // Moving a managed item detaches this shelf to a new external file.
        // Another shelf or an active drag may still own the original payload.
        if source.content.managed() {
            Self::Copy
        } else {
            self
        }
    }

    pub(crate) fn choose(
        self,
        shelf: &mut ShelfWindow,
        window: &Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        let sources = shelf.shelf.batch();
        if shelf.transferring || sources.is_empty() {
            return;
        }
        let prompt = match self {
            Self::Copy => "copy",
            Self::Move => "move",
        };
        let Some(work_guard) = crate::updates::work(cx) else {
            return;
        };
        shelf.transferring = true;
        let folder = choose_folder(window, cx, prompt);
        cx.spawn_in(window, async move |this, cx| {
            let _guard = work_guard;
            let result = match folder.await {
                Ok(Some(dir)) if this.upgrade().is_some() => {
                    let (requests, questions) = async_channel::bounded(1);
                    let worker = cx
                        .background_spawn(async move { self.run(&sources, &dir, requests).await });
                    while let Ok((question, reply)) = questions.recv().await {
                        let Some(choice) = question.present(&this, cx).await else {
                            break;
                        };
                        if reply.try_send(choice).is_err() {
                            break;
                        }
                    }
                    drop(questions);
                    worker.await
                }
                Ok(_) => Outcome::default(),
                Err(error) => Outcome {
                    errors: vec![error],
                    ..Default::default()
                },
            };
            let _ = this.update_in(cx, |shelf, window, cx| {
                shelf.transferring = false;
                result.apply(shelf, window, cx);
                cx.notify();
                if !result.errors.is_empty() {
                    crate::warn(window, cx, "transfer-failed", &result.errors.join("\n"));
                }
            });
        })
        .detach();
    }

    async fn run(self, sources: &[Source], folder: &Path, requests: Requests) -> Outcome {
        let mut result = Outcome::default();
        let folder = match folder.canonicalize() {
            Ok(dir) => dir,
            Err(e) => {
                result.errors.push(e.to_string());
                return result;
            }
        };
        let mut planned = Vec::new();
        let mut decisions = Decisions::new(requests);
        for source in super::top_level(sources) {
            match self
                .for_source(source)
                .prepare(source, &folder, &mut decisions)
            {
                Ok(Some(item)) => planned.push(item),
                Ok(None) => {}
                Err(error) => result
                    .errors
                    .push(format!("{} — {error}", source.path.display())),
            }
        }
        for item in planned {
            if decisions.closed() {
                break;
            }
            let source = item.source;
            match item
                .execute(self.for_source(source), &mut decisions, &mut result.errors)
                .await
            {
                Ok(Some(path)) if self == Self::Move => {
                    result.record(source, path);
                }
                Ok(_) => {}
                Err(error) => result
                    .errors
                    .push(format!("{} — {error}", source.path.display())),
            }
        }
        result
    }

    fn prepare<'a>(
        self,
        source: &'a Source,
        folder: &Path,
        decisions: &mut Decisions,
    ) -> Result<Option<Planned<'a>>, String> {
        let path = source.resolve().ok_or_else(|| tr("missing"))?;
        if source.directory && folder.starts_with(path.canonicalize().map_err(|e| e.to_string())?) {
            return Err(tr("transfer-inside"));
        }
        if self == Self::Move
            && path.parent().and_then(|p| p.canonicalize().ok()).as_deref() == Some(folder)
        {
            return Ok(None);
        }
        let dest = folder.join(path.file_name().ok_or_else(|| tr("missing"))?);
        let conflict_expected = decisions.register(&dest).map_err(|e| e.to_string())?;
        Ok(Some(Planned {
            source,
            path,
            dest,
            conflict_expected,
        }))
    }
}

struct Planned<'a> {
    source: &'a Source,
    path: PathBuf,
    dest: PathBuf,
    conflict_expected: bool,
}

impl Planned<'_> {
    async fn execute(
        self,
        action: Transfer,
        decisions: &mut Decisions,
        warnings: &mut Vec<String>,
    ) -> Result<Option<PathBuf>, String> {
        let Self {
            source,
            path,
            mut dest,
            conflict_expected,
        } = self;
        decisions.begin(&dest, conflict_expected);
        let mut replace = None;
        if let Some(conflict) = Conflict::at(&dest).map_err(|e| e.to_string())? {
            let choice = decisions
                .choose(&conflict, &path, &dest)
                .await
                .map_err(|e| e.to_string())?;
            match choice {
                Choice::Skip => return Ok(None),
                Choice::KeepBoth => {
                    dest = available_name(&dest, source.directory).map_err(|e| e.to_string())?
                }
                Choice::Replace => replace = Some(conflict),
            }
        }
        if source.resolve().as_ref() != Some(&path) {
            return Err(tr("transfer-changed"));
        }
        let publish = || execute(action, &path, &dest);
        if let Some(conflict) = replace {
            conflict.replace(&dest, publish, warnings)?;
        } else {
            publish()?;
        }
        decisions.published(&dest);
        Ok(Some(dest))
    }
}

impl Outcome {
    pub(super) fn record(&mut self, source: &Source, path: PathBuf) {
        let reference = Reference::default();
        reference.remember(&path);
        self.moved.insert(
            source.path.clone(),
            (source.reference.clone(), path, reference),
        );
    }

    pub(crate) fn apply(
        &self,
        shelf: &mut ShelfWindow,
        window: &Window,
        cx: &Context<ShelfWindow>,
    ) {
        if !self.moved.is_empty() {
            self.update(&mut shelf.shelf);
            shelf.watch_files(window, cx);
        }
    }

    pub(super) fn relocated(&self, path: &Path) -> Option<PathBuf> {
        path.ancestors().skip(1).find_map(|parent| {
            let (_, dest, _) = self.moved.get(parent)?;
            Some(dest.join(path.strip_prefix(parent).ok()?))
        })
    }

    pub(super) fn update(&self, shelf: &mut Shelf) {
        for item in &mut shelf.items {
            if let Some((original, path, reference)) = self.moved.get(&item.path) {
                if item.reference.identity() == original.identity() {
                    item.path = path.clone();
                    item.reference = reference.clone();
                    item.content = Default::default();
                }
            } else if let Some(path) = self.relocated(&item.path) {
                // A folder move also relocates children listed separately on the shelf.
                item.path = path;
                item.reference = Reference::default();
            }
        }
        if shelf.sort != crate::shelf::Sort::Added {
            shelf.sort_by(shelf.sort);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn shelf(paths: &[PathBuf]) -> Shelf {
        let mut shelf = Shelf::default();
        shelf.add(paths);
        shelf.apply_scan(shelf.scan()());
        shelf
    }

    #[gpui::test]
    fn picker_cancels_then_transfers_only_the_selection(cx: &mut gpui::TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let first = base.join("test file.txt");
        let other = base.join("other.txt");
        fs::write(&first, "one").unwrap();
        fs::write(&other, "two").unwrap();
        let (owner, window) = cx.add_window_view(ShelfWindow::new);
        window.update(|_, cx| {
            owner.update(cx, |v, _| {
                v.shelf = shelf(&[first.clone(), other.clone()]);
                v.shelf.items[0].selected = true;
            })
        });

        for (action, name) in [
            (Transfer::Move, None),
            (Transfer::Copy, Some("copy")),
            (Transfer::Move, Some("move")),
        ] {
            let folder = name.map(|n| base.join(n));
            window.update(|w, cx| {
                owner.update(cx, |v, cx| {
                    v.perform(crate::ShelfAction::Transfer(action), w, cx)
                })
            });
            window.simulate_path_prompt_response(|options| {
                assert!(options.directories && !options.files && !options.multiple);
                folder.as_ref().map(|dir| {
                    fs::create_dir(dir).unwrap();
                    vec![dir.clone()]
                })
            });
            window.run_until_parked();
            let moved = name == Some("move");
            assert_eq!(first.exists(), !moved);
            assert!(other.exists());
            if let Some(dir) = folder {
                assert_eq!(fs::read(dir.join("test file.txt")).unwrap(), b"one");
                assert!(!dir.join("other.txt").exists());
            }
            window.update(|_, cx| {
                let v = owner.read(cx);
                assert!(!v.transferring);
                let batch = v.shelf.batch();
                assert_eq!(batch.len(), 1);
                let expected = if moved {
                    base.join("move/test file.txt")
                } else {
                    first.clone()
                };
                assert_eq!(batch[0].path, expected);
                assert_eq!(batch[0].resolve(), Some(expected));
            });
        }
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn both_shelf_menus_open_a_single_folder_picker(cx: &mut gpui::TestAppContext) {
        let file = tempfile::NamedTempFile::new().unwrap();
        let (owner, window) = cx.add_window_view(ShelfWindow::new);
        for expanded in [false, true] {
            window.simulate_resize(crate::panel_size(expanded));
            for key in ["menu-copy-to", "menu-move-to"] {
                window.update(|_, cx| {
                    owner.update(cx, |v, cx| {
                        v.shelf = shelf(&[file.path().to_owned()]);
                        v.expanded = expanded;
                        v.popup =
                            Some((crate::shelf::window::ShelfMenu::Actions, Default::default()));
                        cx.notify();
                    })
                });
                window.run_until_parked();
                let button = window.debug_bounds(key).unwrap();
                assert!(button.bottom() < crate::panel_size(expanded).height);
                window.simulate_click(button.center(), Default::default());
                assert!(window.did_prompt_for_paths());
                window.simulate_path_prompt_response(|_| None);
                window.run_until_parked();
                assert!(!window.did_prompt_for_paths());
                window.update(|_, cx| {
                    let v = owner.read(cx);
                    assert!(v.popup.is_none() && !v.transferring);
                });
            }
        }
        assert!(file.path().exists());
    }

    fn begin<'a>(
        cx: &'a mut gpui::TestAppContext,
        action: Transfer,
        paths: &[PathBuf],
        dest: &Path,
    ) -> (gpui::Entity<ShelfWindow>, &'a mut gpui::VisualTestContext) {
        let (owner, window) = cx.add_window_view(ShelfWindow::new);
        window.update(|w, cx| {
            owner.update(cx, |v, cx| {
                v.shelf = shelf(paths);
                v.perform(crate::ShelfAction::Transfer(action), w, cx);
            });
        });
        window.simulate_path_prompt_response(|_| Some(vec![dest.to_owned()]));
        window.run_until_parked();
        (owner, window)
    }

    #[gpui::test]
    fn rechecks_the_source_after_waiting_for_replace(cx: &mut gpui::TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let dest = base.join("out");
        fs::create_dir(&dest).unwrap();
        let source = base.join("note");
        fs::write(&source, "first").unwrap();
        fs::write(dest.join("note"), "existing").unwrap();
        let (_, window) = begin(cx, Transfer::Move, std::slice::from_ref(&source), &dest);
        fs::rename(&source, base.join("renamed")).unwrap();
        fs::write(&source, "other").unwrap();
        window.simulate_prompt_answer(&tr("transfer-replace"));
        window.run_until_parked();
        assert_eq!(window.pending_prompt().unwrap().0, tr("transfer-failed"));
        window.simulate_prompt_answer(&tr("ok"));
        assert_eq!(fs::read(dest.join("note")).unwrap(), b"existing");
        assert_eq!(fs::read(&source).unwrap(), b"other");
        assert_eq!(fs::read(base.join("renamed")).unwrap(), b"first");
    }

    #[gpui::test]
    fn same_folder_move_is_a_noop_and_copy_can_duplicate(cx: &mut gpui::TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let paths = [base.join("file")];
        fs::write(&paths[0], "original").unwrap();
        let (owner, window) = begin(cx, Transfer::Move, &paths, &base);
        assert!(!window.has_pending_prompt());
        window.update(|_, cx| assert!(!owner.read(cx).transferring));
        let (_, window) = begin(cx, Transfer::Copy, &paths, &base);
        assert_eq!(window.pending_prompt().unwrap().0, tr("transfer-same"));
        window.simulate_prompt_answer(&tr("transfer-keep-both"));
        window.run_until_parked();
        assert_eq!(fs::read(&paths[0]).unwrap(), b"original");
        assert_eq!(fs::read(base.join("file (2)")).unwrap(), b"original");
    }

    #[cfg(debug_assertions)]
    fn click(window: &mut gpui::VisualTestContext, key: &'static str) {
        let size = crate::transfer::dialog::dialog_size();
        window.simulate_resize(size);
        window.run_until_parked();
        let bounds = window
            .debug_bounds(key)
            .unwrap_or_else(|| panic!("missing {key}"));
        assert!(
            bounds.bottom() <= size.height && bounds.right() <= size.width,
            "{key}: {bounds:?}"
        );
        window.simulate_click(bounds.center(), Default::default());
        window.run_until_parked();
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn applies_only_the_checked_choice_to_remaining_conflicts(cx: &mut gpui::TestAppContext) {
        for action in [Transfer::Copy, Transfer::Move] {
            for choice in [Choice::Skip, Choice::KeepBoth, Choice::Replace] {
                let temp = tempfile::tempdir().unwrap();
                let base = temp.path().canonicalize().unwrap();
                let dest = base.join("out");
                fs::create_dir(&dest).unwrap();
                let paths = ["first", "normal", "second", "third"].map(|name| base.join(name));
                for path in &paths {
                    fs::write(path, "incoming").unwrap();
                    if path != &paths[1] {
                        fs::write(dest.join(path.file_name().unwrap()), "existing").unwrap();
                    }
                }
                let (owner, window) = begin(cx, action, &paths, &dest);
                click(window, "transfer-apply-all");
                click(window, choice.key());
                assert!(!window.has_pending_prompt());
                window.update(|_, cx| {
                    let view = owner.read(cx);
                    assert!(!view.transferring && view.transfer_dialog.is_none());
                });
                assert_eq!(fs::read(dest.join("normal")).unwrap(), b"incoming");
                for name in ["first", "second", "third"] {
                    let expected = if choice == Choice::Replace {
                        "incoming"
                    } else {
                        "existing"
                    };
                    assert_eq!(fs::read_to_string(dest.join(name)).unwrap(), expected);
                    assert_eq!(
                        base.join(name).exists(),
                        action == Transfer::Copy || choice == Choice::Skip
                    );
                    assert_eq!(
                        dest.join(format!("{name} (2)")).exists(),
                        choice == Choice::KeepBoth
                    );
                }
                // The next command on the same shelf must always ask again.
                window.update(|w, cx| {
                    owner.update(cx, |v, cx| {
                        v.perform(crate::ShelfAction::Transfer(Transfer::Copy), w, cx)
                    });
                });
                window.simulate_path_prompt_response(|_| Some(vec![dest.clone()]));
                window.run_until_parked();
                assert!(window.debug_bounds("transfer-apply-all").is_some());
                click(window, "transfer-apply-all");
                click(window, "transfer-skip");
                window.update(|_, cx| assert!(!owner.read(cx).transferring));
            }
        }
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn apply_all_handles_same_names_from_multiple_folders(cx: &mut gpui::TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let dest = base.join("out");
        fs::create_dir(&dest).unwrap();
        let paths = ["A", "B", "C", "D"].map(|folder| {
            let dir = base.join(folder);
            fs::create_dir(&dir).unwrap();
            let file = dir.join("test.txt");
            fs::write(&file, folder).unwrap();
            file
        });
        let (owner, window) = begin(cx, Transfer::Copy, &paths, &dest);
        window.simulate_keystrokes("escape");
        window.run_until_parked();
        assert_eq!(fs::read(dest.join("test.txt")).unwrap(), b"A");
        click(window, "transfer-apply-all");
        click(window, "transfer-replace");
        assert!(!window.has_pending_prompt());
        window.update(|_, cx| assert!(!owner.read(cx).transferring));
        assert_eq!(fs::read(dest.join("test.txt")).unwrap(), b"D");
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn replace_all_rechecks_later_destinations(cx: &mut gpui::TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let dest = base.join("out");
        fs::create_dir(&dest).unwrap();
        let paths = ["a", "b", "c"].map(|name| {
            fs::write(base.join(name), "incoming").unwrap();
            fs::write(dest.join(name), "original").unwrap();
            base.join(name)
        });
        let (owner, window) = begin(cx, Transfer::Move, &paths, &dest);
        fs::write(dest.join("c"), "changed while waiting").unwrap();
        click(window, "transfer-apply-all");
        click(window, "transfer-replace");
        assert_eq!(fs::read(dest.join("a")).unwrap(), b"incoming");
        assert_eq!(fs::read(dest.join("b")).unwrap(), b"incoming");
        assert_eq!(window.pending_prompt().unwrap().0, tr("transfer-conflict"));
        window.simulate_prompt_answer(&tr("transfer-skip"));
        window.run_until_parked();
        assert_eq!(fs::read(dest.join("c")).unwrap(), b"changed while waiting");
        assert!(paths[2].exists());
        window.update(|_, cx| assert!(!owner.read(cx).transferring));
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn resolves_each_conflict_and_continues_the_batch(cx: &mut gpui::TestAppContext) {
        for action in [Transfer::Copy, Transfer::Move] {
            let temp = tempfile::tempdir().unwrap();
            let base = temp.path().canonicalize().unwrap();
            let dest = base.join("out");
            fs::create_dir(&dest).unwrap();
            let names = ["skip.txt", "both.txt", "replace.txt", "new.txt"];
            let paths = names.map(|n| base.join(n));
            for path in &paths {
                fs::write(path, "incoming").unwrap();
            }
            for name in names[..3].iter().chain(["both (2).txt"].iter()) {
                fs::write(dest.join(name), "existing").unwrap();
            }
            let (owner, window) = begin(cx, action, &paths, &dest);
            for (name, key) in
                names
                    .iter()
                    .zip(["transfer-skip", "transfer-keep-both", "transfer-replace"])
            {
                window.run_until_parked();
                assert_eq!(fs::read(dest.join(name)).unwrap(), b"existing");
                assert!(base.join(name).exists());
                if key == "transfer-replace" {
                    let (message, detail) = window.pending_prompt().unwrap();
                    assert_eq!(message, tr("transfer-conflict"));
                    assert!(detail.contains(name));
                    window.simulate_prompt_answer(&tr(key));
                } else {
                    window.update(|_, cx| {
                        assert!(owner.read(cx).transfer_dialog.is_some());
                    });
                    if key == "transfer-skip" {
                        click(window, "transfer-apply-all");
                        click(window, "transfer-apply-all");
                    }
                    click(window, key);
                }
            }
            window.run_until_parked();
            assert!(!window.has_pending_prompt());
            for name in ["skip.txt", "both.txt", "both (2).txt"] {
                assert_eq!(fs::read(dest.join(name)).unwrap(), b"existing");
            }
            let mut expected = paths.clone();
            for (i, name) in ["both (3).txt", "replace.txt", "new.txt"]
                .iter()
                .enumerate()
            {
                assert_eq!(fs::read(dest.join(name)).unwrap(), b"incoming");
                if action == Transfer::Move {
                    assert!(!paths[i + 1].exists());
                    expected[i + 1] = dest.join(name);
                }
            }
            assert_eq!(fs::read_dir(&dest).unwrap().count(), 6);
            window.update(|_, cx| {
                let v = owner.read(cx);
                assert!(!v.transferring);
                assert_eq!(v.shelf.batch().len(), expected.len());
                for (item, path) in v.shelf.batch().iter().zip(expected) {
                    assert_eq!(item.resolve(), Some(path));
                }
            });
        }
    }

    #[gpui::test]
    fn folder_conflicts_keep_or_replace_whole_trees(cx: &mut gpui::TestAppContext) {
        for action in [Transfer::Copy, Transfer::Move] {
            for keep in [false, true] {
                let temp = tempfile::tempdir().unwrap();
                let base = temp.path().canonicalize().unwrap();
                let source = base.join("project.v1");
                let dest = base.join("out");
                let existing = dest.join("project.v1");
                fs::create_dir(&source).unwrap();
                fs::create_dir_all(&existing).unwrap();
                fs::write(source.join("new"), "new").unwrap();
                fs::write(existing.join("old"), "old").unwrap();
                let (owner, window) =
                    begin(cx, action, &[source.join("new"), source.clone()], &dest);
                assert_eq!(
                    window.pending_prompt().unwrap().0,
                    tr("transfer-folder-conflict")
                );
                let (key, name) = if keep {
                    ("transfer-keep-both", "project.v1 (2)")
                } else {
                    ("transfer-replace", "project.v1")
                };
                window.simulate_prompt_answer(&tr(key));
                window.run_until_parked();
                assert!(!window.has_pending_prompt());
                assert_eq!(existing.join("old").exists(), keep);
                assert_eq!(fs::read(dest.join(name).join("new")).unwrap(), b"new");
                assert_eq!(source.exists(), action == Transfer::Copy);
                let expected = if action == Transfer::Copy {
                    source
                } else {
                    dest.join(name)
                };
                window.update(|_, cx| {
                    let items = &owner.read(cx).shelf.items;
                    assert_eq!(items[0].source().resolve(), Some(expected.join("new")));
                    assert_eq!(items[1].source().resolve(), Some(expected));
                });
            }
        }
    }

    #[gpui::test]
    async fn folder_carries_children_once_and_rejects_recursive_destinations() {
        let (tx, rx) = async_channel::bounded(1);
        for action in [Transfer::Copy, Transfer::Move] {
            let temp = tempfile::tempdir().unwrap();
            let base = temp.path().canonicalize().unwrap();
            let dest = base.join("out");
            fs::create_dir(&dest).unwrap();
            let dir = base.join("source");
            fs::create_dir_all(dir.join("inner")).unwrap();
            fs::write(dir.join("child"), "nested").unwrap();

            let mut s = shelf(&[dir.join("child"), dir.clone()]);
            let sources = s.batch();
            assert_eq!(
                action
                    .run(&sources, &dir.join("inner"), tx.clone())
                    .await
                    .errors
                    .len(),
                1
            );
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(dir.join("inner"), base.join("alias")).unwrap();
                assert_eq!(
                    action
                        .run(&sources, &base.join("alias"), tx.clone())
                        .await
                        .errors
                        .len(),
                    1
                );
            }
            assert!(!dir.join("inner/source").exists());
            let result = action.run(&sources, &dest, tx.clone()).await;
            assert!(rx.is_empty());
            assert!(result.errors.is_empty());
            result.update(&mut s);
            let expected = if action == Transfer::Move {
                dest.join("source")
            } else {
                dir.clone()
            };
            assert_eq!(s.items[0].source().resolve(), Some(expected.join("child")));
            assert!(!dest.join("child").exists());
            assert_eq!(fs::read(dest.join("source/child")).unwrap(), b"nested");
            assert_eq!(dir.exists(), action == Transfer::Copy);
        }
    }
}
