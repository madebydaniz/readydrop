use super::*;
use crate::{Settings, Sort};
use gpui::TestAppContext;
use std::fs;
#[gpui::test]
fn newer_save_and_failed_clear_both_fence_older_records(cx: &mut TestAppContext) {
    let (dir, db, paths) = setup(cx);
    add(cx, &paths[..1]);
    let older = cx.update(|cx| cx.global::<Session>().store.clone());
    add(cx, &paths[1..]);
    let before_clear = cx.update(|cx| cx.global::<Session>().store.clone());
    assert_eq!(older.save().unwrap(), SaveOutcome::Superseded);
    assert_eq!(History::load(db.clone()).unwrap().entries.len(), 2);

    // Fail persist, then remove the obstruction before the delayed write runs.
    fs::rename(&db, dir.path().join("previous.json")).unwrap();
    fs::create_dir(&db).unwrap();
    let mut cleared = before_clear.clone();
    cleared.entries.clear();
    assert!(cleared.next_snapshot().save().is_err());
    fs::remove_dir(&db).unwrap();
    assert_eq!(before_clear.save().unwrap(), SaveOutcome::Superseded);
    assert!(!db.exists());
    assert_eq!(
        cleared.next_snapshot().save().unwrap(),
        SaveOutcome::Committed
    );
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
    let delayed = panel.update(|_, c| c.global::<Session>().store.clone());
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
    cx.set_global(Session {
        store: History::load(file.clone()).unwrap(),
        ..Default::default()
    });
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
    cx.set_global(Session {
        store: History::default(),
        ..Default::default()
    });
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
    cx.read_global::<Session, _>(|session, _| {
        let history = &session.store;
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
    let [first, second, extra] = ["first.png", "second.png", "extra.pdf"].map(|f| desktop.join(f));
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
    cx.set_global(Session {
        store: history,
        ..Default::default()
    });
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
        assert!(cx.global::<Session>().pending.is_empty());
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

fn pin_view(cx: &mut TestAppContext, files: &[PathBuf]) -> uuid::Uuid {
    let (view, panel) = cx.add_window_view(ShelfWindow::new);
    panel.update(|w, c| {
        view.update(c, |v, c| {
            v.collect(files, w, c);
            v.grid = true;
            v.apply_settings(
                Settings {
                    name: "Pinned atlas".into(),
                    color: 2,
                    pinned: true,
                    #[cfg(target_os = "macos")]
                    own_space: false,
                },
                w,
                c,
            );
            v.history_id
        })
    })
}

#[gpui::test]
fn pin_subtitle_uses_the_saved_close_time_only_while_closed(cx: &mut TestAppContext) {
    let (_dir, db, files) = setup(cx);
    let id = pin_view(cx, &files);
    #[cfg(target_os = "linux")]
    let check_tray = |c: &gpui::App, suffix: &str| {
        use crate::platform::indicator::{Action, entries};
        let menu = entries(c);
        let mut rows = menu.iter().filter(|(_, a)| *a == Some(Action::Pin(id)));
        assert!(rows.next().unwrap().0.ends_with(suffix));
        assert!(rows.next().is_none());
        assert!(!menu.iter().any(|(_, a)| *a == Some(Action::Recent(id))));
    };
    let check_open = |c: &mut gpui::App| {
        #[cfg(target_os = "linux")]
        check_tray(c, &crate::i18n::tr("pin-open"));
        assert_eq!(
            pins(c)[0].pin_subtitle(|_| panic!("open pin formatted a date")),
            crate::i18n::tr("pin-open")
        );
    };
    cx.update(check_open);
    close_first(cx);
    let saved = History::load(db).unwrap();
    let date = saved.entries[0].closed_at;
    assert!(date > 0);
    cx.update(|c| {
        assert_eq!(pins(c)[0].pin_subtitle(|s| s.to_string()), date.to_string());
        #[cfg(target_os = "linux")]
        check_tray(c, &crate::history::history_date(date));
        open_pin(id, c);
    });
    cx.run_until_parked();
    cx.update(check_open);
}

#[gpui::test]
fn pin_survives_close_clear_and_pending_restore_without_duplicates(cx: &mut TestAppContext) {
    let (_dir, db, files) = setup(cx);
    let id = pin_view(cx, &files);
    cx.update(|c| assert!(pins(c)[0].open));
    close_first(cx);
    cx.update(|c| {
        assert_eq!(pins(c).len(), 1);
        assert!(!pins(c)[0].open);
        assert_eq!(pins(c)[0].id, id);
        open_pin(id, c);
        clear(c);
        open_pin(id, c);
    });
    cx.run_until_parked();
    cx.update(|c| {
        open_pin(id, c);
        assert_eq!(c.windows().len(), 1);
        assert_eq!(pins(c).len(), 1);
        assert!(pins(c)[0].open);
        let win = c.windows()[0].downcast::<ShelfWindow>().unwrap();
        win.update(c, |v, w, c| {
            assert_eq!(v.history_id, id);
            assert_eq!(v.title, "Pinned atlas");
            assert!(v.grid && v.settings.pinned);
            assert_eq!(v.shelf.batch_paths(), files.clone().map(|p| (p, false)));
            let mut s = v.settings.clone();
            s.pinned = false;
            v.apply_settings(s, w, c);
        })
        .unwrap();
        assert!(pins(c).is_empty());
    });
    close_first(cx);
    let store = History::load(db).unwrap();
    assert_eq!(store.entries.len(), 1);
    assert_eq!(store.entries[0].id, id);
    assert!(!store.entries[0].settings.pinned);
    for f in files {
        assert_eq!(fs::read(f).unwrap(), b"ok");
    }
}

#[gpui::test]
fn pin_survives_normal_quit_and_reopens_from_a_fresh_app(cx: &mut TestAppContext) {
    let (_dir, db, files) = setup(cx);
    let next = cx.new_app();
    let id = pin_view(cx, &files);
    cx.update(|c| c.shutdown());
    next.update(|c| {
        install(c, db);
        assert!(!recover(c));
        assert!(c.windows().is_empty());
        assert_eq!(pins(c).len(), 1);
        assert_eq!(pins(c)[0].id, id);
        assert!(!pins(c)[0].open);
        open_pin(id, c);
    });
    next.run_until_parked();
    next.update(|c| {
        assert_eq!(c.windows().len(), 1);
        let v = c.windows()[0]
            .downcast::<ShelfWindow>()
            .unwrap()
            .read(c)
            .unwrap();
        assert_eq!(v.history_id, id);
        assert_eq!(v.title, "Pinned atlas");
        assert_eq!(v.shelf.items.len(), 2);
        assert!(v.settings.pinned);
        c.shutdown();
    });
}

#[gpui::test]
fn closed_pin_is_outside_recent_limit_even_after_reload_and_clear(cx: &mut TestAppContext) {
    let (_dir, db, files) = setup(cx);
    let id = pin_view(cx, &files);
    close_first(cx);
    cx.update(|c| {
        update(c, |h| {
            let mut item = (*h.entries[0]).clone();
            item.settings.pinned = false;
            for _ in 0..55 {
                item.id = uuid::Uuid::new_v4();
                h.finish(item.clone());
            }
        })
    });
    cx.run_until_parked();
    let history = History::load(db.clone()).unwrap();
    assert_eq!(history.entries.len(), 51);
    assert_eq!(history.entries.last().unwrap().id, id);
    cx.update(|c| {
        assert_eq!(recent(c).count(), 50);
        clear(c);
        assert_eq!(recent(c).count(), 0);
        assert_eq!(pins(c)[0].id, id);
    });
    cx.run_until_parked();
    let history = History::load(db).unwrap();
    assert_eq!(history.entries.len(), 1);
    assert_eq!(history.entries[0].id, id);
}

#[gpui::test]
fn pin_during_gpui_window_creation_reuses_the_reserved_id(cx: &mut TestAppContext) {
    let (_dir, _db, files) = setup(cx);
    let id = pin_view(cx, &files[..1]);
    close_first(cx);
    cx.update(|c| {
        let saved = entries(c)[0].clone();
        c.global_mut::<Session>().pending.insert(id, Vec::new());
        launch((*saved).clone(), c);
        assert!(c.windows().is_empty());
        open_pin(id, c);
        present(
            saved,
            Some(gpui::ExternalPaths(files[1..].iter().cloned().collect())),
            c,
        );
    });
    cx.run_until_parked();
    cx.update(|c| {
        assert!(c.global::<Session>().pending.is_empty());
        assert_eq!(c.windows().len(), 1);
        let win = c.windows()[0].downcast::<ShelfWindow>().unwrap();
        let v = win.read(c).unwrap();
        assert_eq!(v.history_id, id);
        assert_eq!(v.shelf.batch_paths(), files.map(|p| (p, false)));
    });
}
#[gpui::test]
fn clipboard_pin_keeps_payloads_through_close_clear_and_restart(cx: &mut TestAppContext) {
    use crate::content::{Kind, Offer, Store};
    let (dir, db, _) = setup(cx);
    let next = cx.new_app();
    let paths = Store::new(dir.path())
        .import(vec![
            Offer {
                text: Some("۱۲۳ می\u{200c}نویسم\nTest".into()),
                ..Default::default()
            },
            Offer {
                text: Some("https://example.org".into()),
                ..Default::default()
            },
            Offer {
                image: Some(include_bytes!("../../../tests/ocr/en.png").to_vec()),
                ..Default::default()
            },
        ])
        .unwrap();
    let id = pin_view(cx, &paths);
    cx.update(|c| {
        let w = c.windows()[0];
        w.update(c, |_, w, _| w.remove_window()).unwrap();
    });
    cx.run_until_parked();
    cx.update(|c| {
        assert!(!pins(c)[0].open);
        clear(c);
        c.shutdown();
    });
    next.update(|c| {
        install(c, db);
        open_pin(id, c);
    });
    next.run_until_parked();
    next.update(|c| {
        let v = c.windows()[0]
            .downcast::<ShelfWindow>()
            .unwrap()
            .read(c)
            .unwrap();
        assert_eq!(v.history_id, id);
        assert!(v.settings.pinned);
        assert_eq!(
            v.shelf.items.iter().map(|i| i.content).collect::<Vec<_>>(),
            [Kind::Text, Kind::Link, Kind::Image]
        );
        assert_eq!(
            fs::read_to_string(&v.shelf.items[0].path).unwrap(),
            "۱۲۳ می\u{200c}نویسم\nTest"
        );
        assert_eq!(
            v.shelf.items.iter().map(|i| &i.path).collect::<Vec<_>>(),
            paths.iter().collect::<Vec<_>>()
        );
        c.shutdown();
    });
}
#[gpui::test]
fn preview_launch_does_not_follow_the_pin_into_history(cx: &mut TestAppContext) {
    let (dir, _, _) = setup(cx);
    let path = dir.path().join("note.md");
    fs::write(&path, "demo").unwrap();
    cx.update(|c| crate::flow::ui::install(c, dir.path().join("flows.json")));
    let id = pin_view(cx, &[path]);
    close_first(cx);
    cx.update(|c| {
        let saved = entries(c)[0].clone();
        c.global_mut::<Session>().pending.insert(id, Vec::new());
        launch_with_preview((*saved).clone(), Some("--qa-redaction".into()), c);
    });
    cx.run_until_parked();
    cx.update(|c| {
        let win = c.windows()[0].downcast::<ShelfWindow>().unwrap();
        assert!(win.read(c).unwrap().action_panel.is_some());
    });
    close_first(cx);
    cx.update(|c| open_pin(id, c));
    cx.run_until_parked();
    cx.update(|c| {
        let win = c.windows()[0].downcast::<ShelfWindow>().unwrap();
        let shelf = win.read(c).unwrap();
        assert_eq!(shelf.history_id, id);
        assert!(shelf.action_panel.is_none());
    });
}
