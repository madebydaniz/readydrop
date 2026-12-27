use super::*;
use crate::{
    archive::{Format, Protection},
    shelf::window::RevealRequests,
    ui::components::form::{activate_key, click},
};
use gpui::{ExternalPaths, TestAppContext, px, size};
use std::fs;

#[gpui::test]
fn practice_picker_retry_reveal_finish_and_replay(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let normal = temp.path().join("normal.txt");
    fs::write(&normal, b"real").unwrap();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    let focus = w.update(|win, cx| {
        cx.set_global(RevealRequests::default());
        let focus = win.focused(cx).unwrap();
        owner.update(cx, |v, cx| {
            v.shelf
                .add_results(std::slice::from_ref(&normal), std::slice::from_ref(&normal));
            v.archive.format = Some(Format::SevenZip);
            v.archive.protection = Some(Protection::Saved);
            v.open_tour(Entry::Zip, win, cx);
        });
        focus
    });
    w.run_until_parked();
    w.simulate_resize(size(px(400.), px(264.)));
    w.run_until_parked();
    click(w, "tour-add");
    let samples = owner.read_with(w, |v, cx| {
        v.practice()
            .unwrap()
            .read(cx)
            .samples
            .as_ref()
            .unwrap()
            .paths()
    });
    assert_eq!(samples.len(), 2);
    click(w, "tour-first");
    click(w, "arc-create-zip");
    assert!(!w.did_prompt_for_paths());
    click(w, "tour-second");
    let result = temp.path().join("ReadyDrop Demo.zip");
    click(w, "arc-create-zip");
    assert!(w.did_prompt_for_paths());
    w.simulate_path_prompt_response(|opts| {
        assert!(opts.directories && !opts.files);
        None
    });
    w.run_until_parked();
    assert!(!result.exists());
    owner.read_with(w, |v, cx| {
        let view = v.practice().unwrap();
        let p = view.read(cx);
        assert!(matches!(p.notice, Some(Notice::Cancelled)));
        assert_eq!(p.shelf.selection_count(), 2);
    });
    fs::write(&result, b"existing").unwrap();
    let save = |w: &mut gpui::VisualTestContext| {
        click(w, "arc-retry");
        w.simulate_path_prompt_response(|_| Some(vec![temp.path().into()]));
        w.run_until_parked();
    };
    save(w);
    owner.read_with(w, |v, cx| {
        let view = v.practice().unwrap();
        let p = view.read(cx);
        assert!(matches!(p.notice, Some(Notice::Error(_))));
        assert_eq!(p.shelf.selection_count(), 2);
    });
    assert_eq!(fs::read(&result).unwrap(), b"existing");
    fs::remove_file(&result).unwrap();
    save(w);
    assert!(samples.iter().all(|p| p.is_file()));
    assert_eq!(
        zip::ZipArchive::new(fs::File::open(&result).unwrap())
            .unwrap()
            .len(),
        2
    );
    click(w, "video-reveal");
    w.update(|_, cx| {
        assert_eq!(
            cx.global::<RevealRequests>().0,
            std::slice::from_ref(&result)
        )
    });
    fs::remove_file(&result).unwrap();
    click(w, "video-reveal");
    assert!(w.debug_bounds("tour-finish").is_none());
    save(w);
    click(w, "tour-finish");
    w.update(|win, cx| {
        assert!(focus.is_focused(win));
        let v = owner.read(cx);
        assert!(v.action_panel.is_none());
        assert_eq!(v.archive.format, Some(Format::SevenZip));
        assert_eq!(v.archive.protection, Some(Protection::Saved));
        assert_eq!(v.shelf.selection_count(), 1);
        assert_eq!(v.shelf.items[0].path, normal);
    });
    assert!(result.is_file());
    assert!(samples.iter().all(|p| !p.exists()));
    assert_eq!(fs::read(normal).unwrap(), b"real");
}

#[gpui::test]
fn practice_invite_keyboard_and_incoming_work(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Quick, w, cx));
    w.run_until_parked();
    click(w, "tour-try");
    w.simulate_resize(size(px(400.), px(264.)));
    w.run_until_parked();
    w.simulate_keystrokes("tab tab");
    activate_key(w, "enter");
    w.simulate_keystrokes("tab tab");
    activate_key(w, "space");
    w.simulate_keystrokes("tab");
    activate_key(w, "space");
    owner.read_with(w, |v, cx| {
        assert_eq!(v.practice().unwrap().read(cx).shelf.selection_count(), 2)
    });
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    assert!(w.debug_bounds("setup-start").is_none());
    for (i, dropped) in [true, false].into_iter().enumerate() {
        let path = temp.path().join(format!("personal-{i}"));
        fs::write(&path, "private").unwrap();
        w.update(|win, cx| owner.update(cx, |v, cx| v.open_tour(Entry::Zip, win, cx)));
        w.run_until_parked();
        click(w, "tour-add");
        let paths = ExternalPaths(vec![path.clone()].into());
        if dropped {
            w.update(|win, cx| {
                owner.update(cx, |v, cx| {
                    v.receive(gpui::Task::ready(Ok(Some(paths))), true, win, cx)
                })
            });
        } else {
            w.update(|_, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem {
                    entries: vec![gpui::ClipboardEntry::ExternalPaths(paths)],
                })
            });
            w.simulate_keystrokes("ctrl-v ctrl-v");
        }
        w.run_until_parked();
        w.update(|win, cx| {
            let v = owner.read(cx);
            assert!(v.action_panel.is_none());
            assert!(v.focus.is_focused(win));
            assert_eq!(v.shelf.items.len(), i + 1);
            assert!(v.shelf.items.iter().any(|item| item.path == path));
        });
    }
}

#[gpui::test]
fn practice_exit_ignores_old_picker_and_cancels_worker(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    let enter = |w: &mut gpui::VisualTestContext| {
        w.update(|win, cx| owner.update(cx, |v, cx| v.open_tour(Entry::Zip, win, cx)));
        w.run_until_parked();
        w.simulate_resize(size(px(400.), px(304.)));
        w.run_until_parked();
        click(w, "tour-add");
        w.update(|win, cx| {
            let panel = owner.read(cx).practice().unwrap();
            panel.update(cx, |v, cx| {
                let paths = v.samples.as_ref().unwrap().paths();
                v.add(win, cx);
                assert_eq!(paths, v.samples.as_ref().unwrap().paths());
                assert_eq!(v.shelf.items.len(), 2);
                v.shelf.set_selection(true);
                cx.notify();
            });
            panel
        })
    };
    let old = enter(w);
    w.run_until_parked();
    click(w, "arc-create-zip");
    assert!(w.did_prompt_for_paths());
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    let current = enter(w);
    w.simulate_path_prompt_response(|_| Some(vec![temp.path().into()]));
    w.run_until_parked();
    w.update(|win, cx| {
        assert!(old.read(cx).samples.is_none());
        assert!(current.read(cx).result.is_none());
        current.update(cx, |v, cx| {
            let path = v.samples.as_ref().unwrap().paths()[0].clone();
            v.create(temp.path().into(), cx);
            let progress = v.job.clone().unwrap();
            v.exit(win, cx);
            assert!(progress.check().is_err());
            assert!(path.exists(), "worker still holds samples");
        });
        owner.update(cx, |v, cx| v.open_tour(Entry::Zip, win, cx));
    });
    w.run_until_parked();
    owner.read_with(w, |v, cx| {
        let p = v.practice().unwrap();
        assert_ne!(p, current);
        assert!(p.read(cx).shelf.items.is_empty() && !p.read(cx).busy());
    });
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}

#[test]
fn practice_cleanup_preserves_changes_even_when_replaced_with_identical_bytes() {
    let samples = Samples::create().unwrap();
    let paths = samples.paths();
    let dir = paths[0].parent().unwrap();
    let extra = dir.join("extra");
    let moved = dir.join("moved");
    fs::write(&extra, "other").unwrap();
    fs::rename(&paths[0], &moved).unwrap();
    fs::copy(&moved, &paths[0]).unwrap();
    fs::write(&paths[1], "modified").unwrap();
    let mut shelf = Shelf::default();
    shelf.add_results(&paths, &paths);
    let out = tempfile::tempdir().unwrap();
    assert!(
        samples
            .archive(shelf.batch(), out.path(), Progress::default())
            .is_err()
    );
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
    drop(samples);
    assert_eq!(fs::read(&paths[0]).unwrap(), fs::read(&moved).unwrap());
    assert_eq!(fs::read(&paths[1]).unwrap(), b"modified");
    assert_eq!(fs::read(&extra).unwrap(), b"other");
    for p in [&paths[0], &paths[1], &extra, &moved] {
        fs::remove_file(p).unwrap();
    }
    fs::remove_dir(dir).unwrap();
    fs::remove_dir(dir.parent().unwrap()).unwrap();
}

#[cfg(unix)]
#[test]
fn practice_never_follows_a_redirected_folder() {
    let samples = Samples::create().unwrap();
    let paths = samples.paths();
    let dir = paths[0].parent().unwrap();
    let moved = dir.with_file_name("relocated");
    fs::rename(dir, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, dir).unwrap();
    drop(samples);
    assert!(dir.is_symlink() && paths.iter().all(|p| p.is_file()));
    fs::remove_file(dir).unwrap();
    for p in &paths {
        fs::remove_file(moved.join(p.file_name().unwrap())).unwrap();
    }
    fs::remove_dir(moved).unwrap();
    fs::remove_dir(dir.parent().unwrap()).unwrap();
}

#[gpui::test]
fn practice_tiles_follow_viewport_and_selection_in_both_directions(cx: &mut TestAppContext) {
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Quick, w, cx));
    w.run_until_parked();
    click(w, "tour-try");
    click(w, "tour-add");
    for (width, height, tw, th) in [
        (600., 520., 143., 174.),
        (400., 304., 117., 92.),
        (400., 264., 117., 71.),
    ] {
        let viewport = size(px(width), px(height));
        w.simulate_resize(viewport);
        w.run_until_parked();
        let tile = w.debug_bounds("tour-first").unwrap();
        let other = w.debug_bounds("tour-second").unwrap();
        assert_eq!(tile.size, size(px(tw), px(th)));
        assert_eq!(tile.size, other.size);
        let art = w.debug_bounds("tour-art").unwrap();
        assert!(art.top() <= tile.top() && tile.bottom() <= art.bottom());
        assert!(tile.right() <= other.left() || other.right() <= tile.left());
        let action = w.debug_bounds("arc-create-zip").unwrap();
        assert!(tile.bottom() < action.top() && action.bottom() <= viewport.height);
        let check = |w: &mut gpui::VisualTestContext, expected| {
            owner.read_with(w, |v, cx| {
                let view = v.practice().unwrap();
                let p = view.read(cx);
                assert_eq!(p.task(Layout::new(viewport, &p.labels), false).0, expected);
                assert_eq!(
                    p.shelf.items[0].path,
                    p.samples.as_ref().unwrap().paths()[0]
                );
            });
            assert_eq!(w.debug_bounds("arc-create-zip").unwrap(), action);
        };
        check(w, "tour-pick");
        click(w, "tour-second");
        check(w, "tour-one");
        w.simulate_keystrokes("ctrl-a");
        w.run_until_parked();
        check(w, "tour-both");
        click(w, "tour-first");
        check(w, "tour-one");
        click(w, "tour-second");
        check(w, "tour-pick");
    }
}

#[gpui::test]
fn practice_replaying_is_visual_only_and_never_owns_the_next_step(cx: &mut TestAppContext) {
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    for skip in [true, false] {
        w.update(|win, cx| owner.update(cx, |v, cx| v.open_tour(Entry::Quick, win, cx)));
        w.run_until_parked();
        let practice = owner.read_with(w, |v, _| v.practice().unwrap());
        let demo = practice.read_with(w, |p, _| p.demo.as_ref().unwrap().downgrade());
        for _ in 0..3 {
            click(w, "tour-demo-play");
            practice.read_with(w, |p, _| {
                assert_eq!(p.demo.as_ref().unwrap().entity_id(), demo.entity_id());
                assert!(p.samples.is_none() && !p.busy() && p.shelf.items.is_empty());
            });
        }
        let size = w.update(|win, _| win.viewport_size());
        if !skip {
            click(w, "tour-try");
            click(w, "tour-add");
            assert_eq!(w.update(|win, _| win.viewport_size()), size);
            practice.read_with(w, |p, _| assert_eq!(p.shelf.items.len(), 2));
            assert!(w.debug_bounds("tour-demo-play").is_none());
        }
        w.simulate_keystrokes("escape");
        w.run_until_parked();
        assert!(owner.read_with(w, |v, _| v.practice().is_none()));
        assert!(demo.upgrade().is_none());
    }
}

#[gpui::test]
fn practice_browse_reopens_without_losing_notes_or_picker(cx: &mut TestAppContext) {
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|win, cx| owner.update(cx, |v, cx| v.open_tour(Entry::Quick, win, cx)));
    w.run_until_parked();
    let panel = owner.read_with(w, |v, _| v.practice().unwrap());
    let bounds = w.update(|win, _| win.viewport_size());
    click(w, "tour-next");
    assert!(w.debug_bounds("tour-more").is_none());
    click(w, "tour-list");
    panel.read_with(w, |v, _| assert_eq!(v.book.view, View::Catalog(1)));
    w.simulate_keystrokes("down escape");
    w.run_until_parked();
    w.update(|win, cx| assert!(panel.read(cx).list_focus.is_focused(win)));
    panel.read_with(w, |v, _| {
        assert_eq!(v.book.current().unwrap().1.id, "rename");
        assert!(!v.play);
        assert!(v.samples.is_none() && !v.busy());
    });
    click(w, "tour-list");
    click(w, "tour-topic-6");
    click(w, "tour-try");
    click(w, "tour-back");
    panel.read_with(w, |v, _| assert_eq!(v.book.view, View::Catalog(6)));
    click(w, "tour-full");
    click(w, "tour-next");
    assert!(w.debug_bounds("tour-more").is_none());
    click(w, "tour-list");
    click(w, "tour-return");
    w.update(|win, cx| assert!(panel.read(cx).list_focus.is_focused(win)));
    click(w, "tour-list");
    click(w, "tour-try");
    assert_eq!(bounds, w.update(|win, _| win.viewport_size()));
    click(w, "tour-add");
    w.update(|win, cx| owner.update(cx, |v, cx| v.open_tour(Entry::Catalog, win, cx)));
    panel.read_with(w, |v, _| {
        assert_eq!(v.book.view, View::Exercise);
        assert!(v.samples.is_some() && v.shelf.selection_count() == 0);
    });
    click(w, "tour-first");
    w.update(|win, cx| owner.update(cx, |v, cx| v.open_tour(Entry::Quick, win, cx)));
    panel.read_with(w, |v, _| assert_eq!(v.shelf.selection_count(), 1));
    click(w, "tour-second");
    click(w, "arc-create-zip");
    assert!(w.did_prompt_for_paths());
    for entry in [Entry::Catalog, Entry::Quick, Entry::Zip] {
        w.update(|win, cx| owner.update(cx, |v, cx| v.open_tour(entry, win, cx)));
        panel.read_with(w, |v, _| {
            assert_eq!(v.book.view, View::Exercise);
            assert_eq!(v.shelf.selection_count(), 2);
            assert!(v.picking);
        });
    }
    w.simulate_path_prompt_response(|_| None);
    w.run_until_parked();
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    owner.read_with(w, |v, _| {
        assert!(v.practice().is_none() && v.shelf.items.is_empty())
    });
}

#[gpui::test]
fn practice_close_while_browsing_never_creates_samples(cx: &mut TestAppContext) {
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    for entry in [Entry::Quick, Entry::Catalog] {
        w.update(|win, cx| owner.update(cx, |v, cx| v.open_tour(entry, win, cx)));
        w.run_until_parked();
        if entry == Entry::Catalog {
            click(w, "tour-return");
        }
        let view = owner.read_with(w, |v, _| v.practice().unwrap());
        w.update(|win, cx| view.update(cx, |v, cx| v.add(win, cx)));
        view.read_with(w, |v, _| assert!(v.samples.is_none() && !v.busy()));
        click(w, "tour-close");
        assert!(owner.read_with(w, |v, _| v.practice().is_none()));
    }
}

#[gpui::test]
fn practice_idle_zip_menu_reuses_same_panel_and_restores_focus(cx: &mut TestAppContext) {
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|win, cx| {
        owner.update(cx, |v, cx| {
            win.focus(&v.focus, cx);
            v.open_tour(Entry::Zip, win, cx);
        })
    });
    w.run_until_parked();
    let initial = owner.read_with(w, |v, _| v.practice().unwrap());
    let bounds = w.update(|win, _| win.viewport_size());
    for (entry, expected) in [
        (Entry::Zip, View::Exercise),
        (Entry::Catalog, View::Catalog(0)),
        (Entry::Zip, View::Exercise),
        (Entry::Quick, View::Guide),
        (Entry::Zip, View::Exercise),
        (Entry::Quick, View::Guide),
    ] {
        w.update(|win, cx| owner.update(cx, |v, cx| v.open_tour(entry, win, cx)));
        w.run_until_parked();
        w.update(|win, cx| {
            let view = owner.read(cx).practice().unwrap();
            assert_eq!(view.entity_id(), initial.entity_id());
            assert_eq!(win.viewport_size(), bounds);
            let p = view.read(cx);
            assert_eq!(p.book.view, expected);
            assert!(p.book.short && p.shelf.items.is_empty() && p.samples.is_none() && !p.busy());
            assert!(p.focus.is_focused(win));
        });
    }
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    w.update(|win, cx| {
        let v = owner.read(cx);
        assert!(v.practice().is_none() && v.focus.is_focused(win));
    });
}

#[gpui::test]
fn practice_idle_zip_menu_quick_opens_first_lesson(cx: &mut TestAppContext) {
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    for entry in [Entry::Zip, Entry::Quick] {
        w.update(|win, cx| owner.update(cx, |v, cx| v.open_tour(entry, win, cx)));
        w.run_until_parked();
    }
    assert!(w.debug_bounds("tour-list").is_some());
    click(w, "tour-try");
    click(w, "tour-back");
    assert!(w.debug_bounds("tour-list").is_some());
}

#[gpui::test]
fn first_run_skip_every_lesson_or_finish_without_samples(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| crate::settings::profile::install(dir, "en", cx));
    let flows = fs::read(dir.join("flows.json")).unwrap();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    for position in [0, 3, 6, 7] {
        owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
        w.run_until_parked();
        assert!(w.debug_bounds("setup-app-system").is_some());
        assert!(w.debug_bounds("pref-dark").is_none());
        click(w, "setup-next");
        assert!(w.debug_bounds("pref-system").is_some());
        assert!(w.debug_bounds("setup-start").is_none());
        click(w, "setup-next");
        click(w, "setup-start");
        for _ in 0..position.min(6) {
            click(w, "tour-next");
        }
        click(
            w,
            if position == 7 {
                "setup-next"
            } else {
                "setup-skip"
            },
        );
        assert_eq!(FirstRun::resume(dir), Some(FirstRun::Languages));
        assert!(w.debug_bounds("setup-later").is_some());
        assert!(w.debug_bounds("tour-add").is_none());
        click(w, "setup-later");
        assert_eq!(FirstRun::resume(dir), Some(FirstRun::Skipped));
        assert_eq!(fs::read(dir.join("flows.json")).unwrap(), flows);
        owner.read_with(w, |v, _| {
            assert!(v.practice().is_none() && v.shelf.items.is_empty())
        });
    }
}

#[gpui::test]
fn first_run_standalone_setup_and_skip_all_never_install(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| crate::settings::profile::install(dir, "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    for entry in [Entry::Welcome, Entry::Setup] {
        owner.update_in(w, |v, w, cx| v.open_tour(entry, w, cx));
        w.run_until_parked();
        if entry == Entry::Setup {
            click(w, "setup-fra");
            w.simulate_keystrokes("escape");
            w.run_until_parked();
        } else {
            click(w, "setup-all");
        }
        assert_eq!(FirstRun::resume(dir), Some(FirstRun::Skipped));
        assert!(!dir.join("OCR/models-v1/fra.traineddata").exists());
        owner.read_with(w, |v, _| assert!(v.practice().is_none()));
    }
}

#[gpui::test]
fn first_run_keeps_the_illustration_boundary_across_steps(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| crate::settings::profile::install(dir.path(), "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    let mut baseline = [None; 3];
    for step in [
        None,
        Some("setup-next"),
        Some("setup-next"),
        Some("setup-start"),
        Some("tour-next"),
        Some("setup-skip"),
    ] {
        if let Some(key) = step {
            click(w, key);
        }
        for (i, (width, height, edge, inset)) in [
            (400., 264., 100., 45.),
            (400., 304., 120., 45.),
            (600., 520., 256., 60.),
        ]
        .into_iter()
        .enumerate()
        {
            w.simulate_resize(size(px(width), px(height)));
            w.run_until_parked();
            let art = w.debug_bounds("tour-art").unwrap();
            let stage = w.debug_bounds("tour-art-stage").unwrap();
            assert_eq!(*baseline[i].get_or_insert(art), art, "{step:?}");
            assert_eq!(art.bottom(), px(edge), "{step:?}");
            assert_eq!(stage.top(), art.top() + px(inset));
            assert_eq!(stage.bottom(), art.bottom());
            if step == Some("setup-skip") {
                let title = w.debug_bounds("setup-languages").unwrap();
                assert!(title.top() > art.bottom());
                assert!(title.bottom() <= w.debug_bounds("setup-deu").unwrap().top());
            }
            let mut found = false;
            for id in [
                "setup-all",
                "setup-shelf",
                "tour-list",
                "setup-skip",
                "tour-demo-play",
                "tour-close",
            ] {
                if let Some(control) = w.debug_bounds(id)
                    && control.top() < art.bottom()
                {
                    assert!(control.bottom() + px(6.) <= stage.top(), "{step:?} {id}");
                    found = true;
                }
            }
            assert!(found, "{step:?}");
        }
    }
}

#[gpui::test]
fn first_run_theme_cards_use_the_live_profile_and_survive_back(cx: &mut TestAppContext) {
    use crate::{settings::profile::Profile, ui::theme::Theme};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| crate::settings::profile::install(dir, "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    click(w, "setup-next");
    let path = dir.join("appearance.json");
    assert!(!path.exists());
    w.update(|_, cx| assert_eq!(cx.global::<Profile>().options.theme, Theme::System));
    for (key, theme) in [
        ("pref-dark", Theme::Dark),
        ("pref-light", Theme::Light),
        ("pref-system", Theme::System),
    ] {
        let bounds = w.debug_bounds(key).unwrap();
        assert_eq!(bounds.size.width, bounds.size.height);
        click(w, key);
        click(w, "setup-back");
        click(w, "setup-next");
        w.update(|_, cx| assert_eq!(cx.global::<Profile>().options.theme, theme));
        let stored: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["theme"], serde_json::to_value(theme).unwrap());
    }
}

#[gpui::test]
fn first_run_search_selects_last_model_and_preserves_filters_on_toggle(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| crate::settings::profile::install(dir, "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    click(w, "setup-next");
    click(w, "setup-back");
    click(w, "setup-next");
    click(w, "setup-next");
    click(w, "setup-skip");
    click(w, "model-search");
    w.simulate_input("한국어");
    w.run_until_parked();
    assert!(w.debug_bounds("setup-eng").is_none());
    click(w, "setup-kor");
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    assert!(w.debug_bounds("setup-eng").is_some());
    assert!(w.debug_bounds("setup-download").is_some());
    click(w, "setup-shelf");
    assert_eq!(FirstRun::resume(dir), Some(FirstRun::Skipped));
    assert!(!dir.join("OCR/models-v1/kor.traineddata").exists());
}
