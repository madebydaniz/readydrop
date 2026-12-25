use super::*;
use crate::app::lock_instance;
use gpui::{ClipboardEntry, ExternalPaths, px};
use gpui::{FileDropEvent, TestAppContext, point};
use std::time::Duration;

#[test]
fn another_launch_is_ignored_until_the_running_instance_exits() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("ReadyDrop");
    let first = lock_instance(&dir).unwrap().unwrap();
    assert!(lock_instance(&dir).unwrap().is_none());
    drop(first);
    assert!(lock_instance(&dir).unwrap().is_some());
}

#[gpui::test]
fn closing_an_empty_shelf_leaves_the_other_window_open(cx: &mut TestAppContext) {
    let (other, _) = cx.add_window_view(ShelfWindow::new);
    let (empty, window_cx) = cx.add_window_view(ShelfWindow::new);
    window_cx.simulate_resize(panel_size(false));
    drop(empty);
    window_cx.simulate_click(point(px(22.), px(22.)), Default::default());
    cx.run_until_parked();
    cx.update(|cx| {
        let windows = cx.windows();
        assert_eq!(windows.len(), 1);
        assert_eq!(
            windows[0]
                .read(cx, |shelf: gpui::Entity<ShelfWindow>, _| shelf)
                .unwrap(),
            other
        );
    });
}

#[gpui::test]
fn accepts_separate_drops_and_reviews_the_batch(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    cx.simulate_resize(panel_size(false));
    let position = point(px(95.), px(90.));
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let file = first.path().join("test.txt");
    std::fs::write(&file, "first").unwrap();
    for path in [file.clone(), second.path().to_owned()] {
        let before = view.read_with(cx, |view, _| view.shelf.batch_paths());
        cx.simulate_event(FileDropEvent::Entered {
            position,
            paths: ExternalPaths([path.clone()].into_iter().collect()),
        });
        cx.simulate_event(FileDropEvent::Pending { position });
        assert_eq!(
            view.read_with(cx, |view, _| view.shelf.batch_paths()),
            before
        );
        cx.simulate_event(FileDropEvent::Exited);
        assert_eq!(
            view.read_with(cx, |view, _| view.shelf.batch_paths()),
            before
        );

        cx.simulate_event(FileDropEvent::Entered {
            position,
            paths: ExternalPaths([path].into_iter().collect()),
        });
        cx.simulate_event(FileDropEvent::Pending { position });
        cx.simulate_event(FileDropEvent::Submit { position });
        cx.run_until_parked();
    }
    assert_eq!(
        view.read_with(cx, |view, _| view.shelf.batch_paths()),
        [(file.clone(), false), (second.path().to_owned(), true)]
    );

    cx.simulate_click(point(px(99.), px(182.)), Default::default());
    assert!(view.read_with(cx, |view, _| view.expanded));
    cx.simulate_resize(panel_size(true));
    cx.simulate_click(point(px(298.), px(26.)), Default::default());
    assert!(view.read_with(cx, |view, _| view.popup.is_some()));
    cx.simulate_click(point(px(295.), px(127.)), Default::default());
    assert!(
        view.read_with(cx, |view, _| view.shelf.sort == Sort::NameDescending
            && view.popup.is_none())
    );
    cx.simulate_click(point(px(298.), px(26.)), Default::default());
    cx.simulate_click(point(px(295.), px(67.)), Default::default());
    assert!(view.read_with(cx, |view, _| view.shelf.sort == Sort::Added));
    #[cfg(debug_assertions)]
    let first = cx.debug_bounds("shelf-item-0").unwrap().center();
    #[cfg(not(debug_assertions))]
    let first = point(px(78.), px(111.));
    cx.simulate_click(first, Default::default());
    cx.simulate_click(point(px(340.), px(27.)), Default::default());
    assert!(view.read_with(cx, |view, _| view.grid));
    assert_eq!(
        view.read_with(cx, |view, _| view.shelf.batch_paths()),
        [(file, false)]
    );
    cx.simulate_click(point(px(26.), px(27.)), Default::default());
    assert!(!view.read_with(cx, |view, _| view.expanded));
    assert_eq!(
        view.read_with(cx, |view, _| view.shelf.batch_paths().len()),
        2
    );
}

#[gpui::test]
fn shelf_actions_clear_only_references(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    cx.simulate_resize(panel_size(false));
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_owned();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.collect(std::slice::from_ref(&path), window, cx)
        });
    });
    let menu = point(px(175.), px(23.));
    cx.simulate_click(menu, Default::default());
    assert!(view.read_with(cx, |v, _| v.popup.is_some()));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |v, _| v.popup.is_none()));
    cx.simulate_click(menu, Default::default());
    cx.simulate_event(gpui::ScrollEvent {
        position: point(px(90.), px(100.)),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-30.))),
        ..Default::default()
    });
    cx.run_until_parked();
    cx.simulate_click(point(px(90.), px(180.)), Default::default());
    assert!(view.read_with(cx, |v, _| v.shelf.items.is_empty() && v.popup.is_none()));
    assert!(path.exists());
}

#[cfg(debug_assertions)]
#[gpui::test]
fn expanded_selection_replaces_or_toggles_in_list_and_grid(cx: &mut TestAppContext) {
    use gpui::Modifiers;
    let dir = tempfile::tempdir().unwrap();
    let paths = ["a.txt", "b.txt", "c.txt"].map(|name| dir.path().join(name));
    for path in &paths {
        std::fs::write(path, "fixture").unwrap();
    }
    for grid in [false, true] {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.simulate_resize(panel_size(true));
        owner.update(w, |view, cx| {
            view.shelf.add(&paths);
            view.shelf.apply_scan(view.shelf.scan()());
            view.expanded = true;
            view.grid = grid;
            cx.notify();
        });
        w.run_until_parked();
        let mut click = |index: usize, keys: Modifiers, selected: &[usize]| {
            let id = ["shelf-item-0", "shelf-item-1", "shelf-item-2"][index];
            let center = w.debug_bounds(id).unwrap().center();
            w.simulate_click(center, keys);
            w.run_until_parked();
            owner.read_with(w, |view, _| {
                assert_eq!(view.shelf.selection_count(), selected.len());
                let expected = selected
                    .iter()
                    .map(|&i| (paths[i].clone(), false))
                    .collect::<Vec<_>>();
                assert_eq!(view.shelf.batch_paths(), expected);
            });
        };
        let plain = Modifiers::default();
        let shift = Modifiers {
            shift: true,
            ..plain
        };
        let ctrl = Modifiers {
            control: true,
            ..plain
        };
        let cmd = Modifiers {
            platform: true,
            ..plain
        };
        click(1, plain, &[1]);
        click(0, plain, &[0]);
        click(0, plain, &[0]);
        click(2, shift, &[0, 2]);
        click(0, ctrl, &[2]);
        click(1, cmd, &[1, 2]);
        click(0, plain, &[0]);
        click(0, shift, &[]);
        click(2, plain, &[2]);
    }
}

#[cfg(debug_assertions)]
#[gpui::test]
fn expanded_sort_button_only_offers_sorting(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["z.txt", "a.txt"].map(|name| dir.path().join(name));
    for path in &paths {
        std::fs::write(path, "fixture").unwrap();
    }
    let (other, _) = cx.add_window_view(ShelfWindow::new);
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.simulate_resize(panel_size(true));
    owner.update(w, |view, cx| {
        view.shelf.add(&paths);
        view.shelf.apply_scan(view.shelf.scan()());
        view.expanded = true;
        cx.notify();
    });
    w.run_until_parked();
    let first = w.debug_bounds("shelf-item-0").unwrap().center();
    w.simulate_click(first, Default::default());
    let sort_button = w.debug_bounds("sort-by").unwrap().center();
    for (grid, current, next) in [
        (false, Sort::Added, Sort::Name),
        (true, Sort::Name, Sort::NameDescending),
    ] {
        if grid {
            w.simulate_click(point(px(340.), px(27.)), Default::default());
        }
        w.simulate_click(sort_button, Default::default());
        for (_, key) in ShelfAction::menu(false, false) {
            assert!(w.debug_bounds(key).is_none(), "unexpected action {key}");
        }
        let check = w.debug_bounds("sort-check").unwrap().center();
        for (sort, key) in Sort::OPTIONS {
            let row = w.debug_bounds(key).unwrap();
            assert_eq!(row.contains(&check), sort == current);
            assert!(row.top() > sort_button.y && row.bottom() < panel_size(true).height);
            assert!(row.left() < sort_button.x && row.right() > sort_button.x);
        }
        w.simulate_keystrokes("escape");
        assert!(w.debug_bounds("name-az").is_none());
        assert!(owner.read_with(w, |v, _| v.expanded
            && v.grid == grid
            && v.shelf.sort == current));
        w.simulate_click(sort_button, Default::default());
        w.simulate_click(point(px(25.), px(75.)), Default::default());
        assert!(w.debug_bounds("name-az").is_none());
        w.simulate_click(sort_button, Default::default());
        let (_, key) = Sort::OPTIONS.into_iter().find(|(s, _)| *s == next).unwrap();
        let pos = w.debug_bounds(key).unwrap().center();
        w.simulate_click(pos, Default::default());
        assert!(w.debug_bounds(key).is_none());
        owner.read_with(w, |v, _| {
            assert_eq!(v.shelf.sort, next);
            assert_eq!(
                v.shelf.items[0].path,
                paths[usize::from(next == Sort::Name)]
            );
            assert_eq!(v.shelf.batch_paths(), [(paths[0].clone(), false)]);
            #[cfg(target_os = "macos")]
            assert!(v.overrides.sort);
        });
        assert_eq!(other.read_with(w, |v, _| v.shelf.sort), Sort::Added);
    }
    owner.update(w, |v, _| {
        let added = dir.path().join("m.txt");
        v.shelf.add(std::slice::from_ref(&added));
        assert_eq!(v.shelf.items[1].path, added);
    });
    w.simulate_keystrokes("escape");
    w.simulate_resize(panel_size(false));
    let actions = w.debug_bounds("shelf-actions").unwrap().center();
    w.simulate_click(actions, Default::default());
    assert!(w.debug_bounds("menu-copy-to").is_some());
    assert!(w.debug_bounds("arc-create").is_some());
}

#[cfg(not(windows))]
#[gpui::test]
fn dragging_the_icon_does_not_open_or_clear_the_shelf(cx: &mut TestAppContext) {
    use gpui::MouseButton;

    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    cx.simulate_resize(panel_size(false));
    let dir = tempfile::tempdir().unwrap();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.collect(&[dir.path().to_owned()], window, cx)
        });
    });
    cx.run_until_parked();
    let icon = point(px(98.), px(94.));
    cx.simulate_mouse_down(icon, MouseButton::Left, Default::default());
    let moved = point(px(80.), px(98.));
    cx.simulate_mouse_move(moved, MouseButton::Left, Default::default());
    assert!(cx.update(|_, cx| cx.has_active_drag()));
    assert!(view.read_with(cx, |v, _| {
        v.outgoing
            .as_ref()
            .is_some_and(|batch| batch.contains(dir.path()))
    }));
    cx.simulate_mouse_up(moved, MouseButton::Left, Default::default());
    assert!(view.read_with(cx, |v, _| v.outgoing.is_none()));

    cx.simulate_mouse_down(icon, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(moved, MouseButton::Left, Default::default());
    assert!(cx.update(|window, cx| cx.stop_active_drag(window)));
    cx.run_until_parked();
    assert!(view.read_with(cx, |v, _| !v.expanded
        && v.outgoing.is_none()
        && v.shelf.items.len() == 1));
}

#[gpui::test]
fn pasting_files_and_folders_adds_each_path_once(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    cx.simulate_resize(panel_size(false));
    let file = tempfile::NamedTempFile::new().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let paths = [file.path().to_owned(), dir.path().to_owned()];
    cx.update(|_, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem {
            entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(
                paths.iter().cloned().collect(),
            ))],
        });
    });
    cx.simulate_keystrokes("ctrl-v ctrl-v");
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |v, _| v.shelf.batch_paths()),
        [(paths[0].clone(), false), (paths[1].clone(), true)]
    );
}

#[gpui::test]
fn shelf_settings_apply_only_to_their_owner_and_escape_cancels(cx: &mut TestAppContext) {
    let (other, _) = cx.add_window_view(ShelfWindow::new);
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    let file = tempfile::NamedTempFile::new().unwrap();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.collect(&[file.path().to_owned()], window, cx);
            view.toggle(window, cx);
        });
    });
    cx.simulate_resize(panel_size(true));
    let button = point(px(258.), px(30.));
    cx.simulate_click(button, Default::default());
    assert!(view.read_with(cx, |v, _| v.editor.is_some()));
    cx.simulate_keystrokes("a b c");
    cx.simulate_click(point(px(208.), px(119.)), Default::default());
    cx.simulate_click(point(px(306.), px(190.)), Default::default());
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |v, _| {
        assert_eq!(v.settings.name, "abc");
        assert_eq!(v.settings.color, 1);
        assert!(v.settings.pinned);
        assert!(v.editor.is_none());
    });
    cx.simulate_click(button, Default::default());
    cx.simulate_keystrokes("x escape");
    assert_eq!(view.read_with(cx, |v, _| v.settings.name.clone()), "abc");
    assert!(other.read_with(cx, |v, _| v.settings == Settings::default()));
}

#[gpui::test]
fn pinning_keeps_names_automatic_until_the_user_overrides_them(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Downloads");
    std::fs::create_dir(&folder).unwrap();
    let paths = ["A.pdf", "B.PDF", "C.jpg", "D.png"].map(|file| folder.join(file));
    for path in &paths {
        std::fs::write(path, []).unwrap();
    }
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.collect(&paths[..2], window, cx);
            assert_eq!(view.title, "2 files");
            let mut settings = Settings {
                name: view.title.clone(),
                pinned: true,
                color: 2,
                #[cfg(target_os = "macos")]
                own_space: false,
            };
            view.apply_settings(settings.clone(), window, cx);
            view.collect(&paths[2..3], window, cx);
            assert_eq!(view.title, "3 files");
            settings.name = "Invoices".into();
            view.apply_settings(settings.clone(), window, cx);
            view.collect(&paths[3..], window, cx);
            assert_eq!(view.title, "Invoices");
            settings.name.clear();
            view.apply_settings(settings, window, cx);
            assert_eq!(view.title, "4 files");
            view.perform(ShelfAction::Clear, window, cx);
            assert_eq!(view.title, "ReadyDrop");
        })
    });
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn open_shelf_follows_a_move_and_put_back_without_adopting_a_replacement(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("alpha.txt");
    let other = dir.path().join("beta.txt");
    let moved = dir.path().join("trash").join("zeta.txt");
    std::fs::create_dir(moved.parent().unwrap()).unwrap();
    std::fs::write(&original, b"one").unwrap();
    std::fs::write(&other, b"two").unwrap();
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    cx.simulate_resize(panel_size(false));
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.collect(&[original.clone(), other.clone()], window, cx);
            v.shelf.sort_by(Sort::Name);
            v.shelf.items[0].selected = true;
        });
    });
    cx.run_until_parked();
    std::fs::rename(&original, &moved).unwrap();
    std::fs::write(&original, b"replacement").unwrap();
    cx.executor().advance_clock(Duration::from_secs(6));
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.shelf.batch_paths(),
            [(moved.canonicalize().unwrap(), false)]
        );
        assert_eq!(
            v.available_paths(),
            [other.clone(), moved.canonicalize().unwrap()]
        );
        assert_eq!(v.shelf.items[1].bytes, Some(3));
    });
    std::fs::remove_file(&original).unwrap();
    std::fs::rename(&moved, &original).unwrap();
    cx.executor().advance_clock(Duration::from_secs(6));
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.shelf.batch_paths(),
            [(original.canonicalize().unwrap(), false)]
        );
        assert_eq!(
            v.available_paths(),
            [original.canonicalize().unwrap(), other]
        );
    });
}

#[gpui::test]
fn offline_shelf_recovers_in_place_and_never_drags_missing_files(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("offline.txt");
    let (view, cx) = cx.add_window_view(ShelfWindow::new);
    cx.simulate_resize(panel_size(false));
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.collect(std::slice::from_ref(&path), window, cx)
        });
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.shelf.items[0].availability,
            shelf::Availability::Unavailable
        );
        assert!(v.shelf.batch_paths().is_empty());
    });
    std::fs::write(&path, "back").unwrap();
    cx.executor().advance_clock(Duration::from_secs(6));
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.shelf.batch_paths(), [(path, false)])
    });
}
#[gpui::test]
fn clipboard_types_selection_and_mixed_copy_round_trip(cx: &mut TestAppContext) {
    use crate::content::{Kind, Store};
    use gpui::{ClipboardItem, ClipboardString, Image, ImageFormat};
    let temp = tempfile::tempdir().unwrap();
    cx.update(|c| c.set_global(Store::new(temp.path())));
    let (view, w) = cx.add_window_view(ShelfWindow::new);
    w.simulate_resize(panel_size(false));
    let text = "می\u{200c}نویسم ۱۲۳\nReadyDrop 2026 https://example.org\n";
    let link = "https://example.org/1.png";
    let png = include_bytes!("../tests/ocr/en.png");
    for item in [
        ClipboardItem::new_string(text.into()),
        ClipboardItem::new_string(link.into()),
        ClipboardItem {
            entries: vec![
                ClipboardEntry::String(ClipboardString::new(link.into())),
                ClipboardEntry::Image(Image::from_bytes(ImageFormat::Png, png.to_vec())),
            ],
        },
    ] {
        w.update(|_, c| c.write_to_clipboard(item));
        w.simulate_keystrokes("ctrl-v");
        w.run_until_parked();
    }
    let paths = view.read_with(w, |v, _| {
        assert_eq!(
            v.shelf.items.iter().map(|i| i.content).collect::<Vec<_>>(),
            [Kind::Text, Kind::Link, Kind::Image]
        );
        v.shelf.batch_paths()
    });
    let copy = |indices: &[usize], w: &mut gpui::VisualTestContext| {
        view.update(w, |v, c| {
            for (index, i) in v.shelf.items.iter_mut().enumerate() {
                i.selected = indices.contains(&index);
            }
            c.notify();
        });
        w.simulate_keystrokes("ctrl-c");
        w.run_until_parked();
        w.update(|_, c| c.read_from_clipboard().unwrap())
    };
    assert_eq!(copy(&[0], w).text().unwrap(), text);
    assert_eq!(copy(&[1], w).text().unwrap(), link);
    assert_eq!(
        copy(&[0, 1], w).text().unwrap(),
        format!("{text}\n\n{link}")
    );
    let image = copy(&[2], w);
    let [ClipboardEntry::Image(image)] = image.entries.as_slice() else {
        panic!()
    };
    assert_eq!(
        image::load_from_memory(image.bytes()).unwrap(),
        image::load_from_memory(png).unwrap()
    );
    let mixed = copy(&[0, 2], w);
    let [ClipboardEntry::ExternalPaths(files)] = mixed.entries.as_slice() else {
        panic!()
    };
    assert_eq!(files.paths(), &[paths[0].0.clone(), paths[2].0.clone()]);
    assert_eq!(view.read_with(w, |v, _| v.shelf.selection_count()), 2);
    assert_eq!(copy(&[0], w).text().unwrap(), text);
    std::fs::remove_file(&paths[2].0).unwrap();
    assert_eq!(
        copy(&[0, 2], w).text().unwrap(),
        text,
        "a broken mixed batch must not overwrite the clipboard"
    );
}
