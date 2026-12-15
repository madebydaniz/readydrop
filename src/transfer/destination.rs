use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

#[cfg(not(target_os = "macos"))]
use super::portable::execute;
#[cfg(target_os = "macos")]
use crate::macos::transfer::execute;
use gpui::{AppContext, Context, Window};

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
struct Outcome {
    moved: HashMap<PathBuf, (Reference, PathBuf, Reference)>,
    errors: Vec<String>,
}

impl Transfer {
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
        shelf.transferring = true;
        let folder = choose_folder(window, cx, prompt);
        cx.spawn_in(window, async move |this, cx| {
            let result = match folder.await {
                Ok(Some(dir)) if this.upgrade().is_some() => {
                    cx.background_spawn(async move { self.run(&sources, &dir) })
                        .await
                }
                Ok(_) => Outcome::default(),
                Err(error) => Outcome {
                    errors: vec![error],
                    ..Default::default()
                },
            };
            let _ = this.update_in(cx, |shelf, window, cx| {
                shelf.transferring = false;
                if !result.moved.is_empty() {
                    result.update(&mut shelf.shelf);
                    shelf.watch_files(window, cx);
                }
                cx.notify();
                if !result.errors.is_empty() {
                    crate::warn(window, cx, "transfer-failed", &result.errors.join("\n"));
                }
            });
        })
        .detach();
    }

    fn run(self, sources: &[Source], folder: &Path) -> Outcome {
        let mut result = Outcome::default();
        let folder = match folder.canonicalize() {
            Ok(dir) => dir,
            Err(e) => {
                result.errors.push(e.to_string());
                return result;
            }
        };
        // A selected directory already carries its children, regardless of shelf sort order.
        let roots: HashSet<_> = sources
            .iter()
            .filter(|s| s.directory && !s.path.is_symlink())
            .map(|s| s.path.as_path())
            .collect();
        for source in sources {
            if source.path.ancestors().skip(1).any(|p| roots.contains(p)) {
                continue;
            }
            match self.one(source, &folder) {
                Ok(path) if self == Self::Move => {
                    let reference = Reference::default();
                    reference.remember(&path);
                    result.moved.insert(
                        source.path.clone(),
                        (source.reference.clone(), path, reference),
                    );
                }
                Ok(_) => {}
                Err(error) => result
                    .errors
                    .push(format!("{} — {error}", source.path.display())),
            }
        }
        result
    }

    fn one(self, source: &Source, folder: &Path) -> Result<PathBuf, String> {
        let path = source.resolve().ok_or_else(|| tr("missing"))?;
        if source.directory && folder.starts_with(path.canonicalize().map_err(|e| e.to_string())?) {
            return Err(tr("transfer-inside"));
        }
        let dest = folder.join(path.file_name().ok_or_else(|| tr("missing"))?);
        execute(self, &path, &dest)?;
        Ok(dest)
    }
}

impl Outcome {
    fn update(&self, shelf: &mut Shelf) {
        for item in &mut shelf.items {
            if let Some((original, path, reference)) = self.moved.get(&item.path) {
                if item.reference.identity() == original.identity() {
                    item.path = path.clone();
                    item.reference = reference.clone();
                }
            } else if let Some((parent, (_, dest, _))) = item
                .path
                .ancestors()
                .skip(1)
                .find_map(|p| self.moved.get_key_value(p))
                && let Ok(relative) = item.path.strip_prefix(parent)
            {
                // A folder move also relocates children listed separately on the shelf.
                item.path = dest.join(relative);
                item.reference = Reference::default();
            }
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
                        v.menu_open = true;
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
                    assert!(!v.menu_open && !v.transferring);
                });
            }
        }
        assert!(file.path().exists());
    }

    #[test]
    fn conflicts_preserve_both_files_and_allow_remaining_items() {
        for action in [Transfer::Copy, Transfer::Move] {
            let temp = tempfile::tempdir().unwrap();
            let base = temp.path().canonicalize().unwrap();
            let dest = base.join("out");
            fs::create_dir(&dest).unwrap();
            fs::write(dest.join("a"), "existing").unwrap();
            fs::write(base.join("a"), "original").unwrap();
            fs::write(base.join("b"), "other").unwrap();
            let mut s = shelf(&[base.join("a"), base.join("b")]);
            let result = action.run(&s.batch(), &dest);
            assert_eq!(result.errors.len(), 1);
            result.update(&mut s);
            assert_eq!(fs::read(dest.join("a")).unwrap(), b"existing");
            assert_eq!(fs::read(base.join("a")).unwrap(), b"original");
            assert_eq!(fs::read(dest.join("b")).unwrap(), b"other");
            assert_eq!(s.items[0].path, base.join("a"));
            assert_eq!(
                s.items[1].path,
                if action == Transfer::Copy {
                    base.join("b")
                } else {
                    dest.join("b")
                }
            );
        }
    }

    #[test]
    fn folder_carries_children_once_and_rejects_recursive_destinations() {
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
            assert_eq!(action.run(&sources, &dir.join("inner")).errors.len(), 1);
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(dir.join("inner"), base.join("alias")).unwrap();
                assert_eq!(action.run(&sources, &base.join("alias")).errors.len(), 1);
            }
            assert!(!dir.join("inner/source").exists());
            let result = action.run(&sources, &dest);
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
