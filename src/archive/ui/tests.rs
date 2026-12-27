use super::*;
#[gpui::test]
fn writer_waits_for_a_committed_checkpoint(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes.txt");
    let output = dir.path().join("notes.zip");
    let parent = dir.path().join("state");
    let db = parent.join("history.json");
    fs::write(&input, "data").unwrap();
    cx.update(|cx| recovery::install(cx, db.clone()));
    let (owner, window) = cx.add_window_view(ShelfWindow::new);
    window.update(|w, cx| {
        owner.update(cx, |s, cx| {
            s.shelf.add(&[input]);
            s.perform(crate::ShelfAction::Archive, w, cx);
        });
    });
    window.run_until_parked();
    let panel = window.update(|_, cx| owner.read(cx).panel::<Panel>());
    window.update(|_, cx| {
        panel.update(cx, |p, _| {
            p.folder = dir.path().to_owned();
            p.show_in = ShowIn::Current;
        });
    });
    let attempt = |window: &mut gpui::VisualTestContext| {
        window.executor().advance_clock(Duration::from_millis(150));
        window.run_until_parked();
        let starts = window.update(|w, cx| {
            panel.update(cx, |p, cx| {
                p.start(w, cx);
                assert!(p.busy());
                assert!(owner.read(cx).running.is_some());
                p.progress.writer_starts.clone()
            })
        });
        window.run_until_parked();
        window.update(|_, cx| {
            let shelf = owner.read(cx);
            assert!(shelf.running.is_none() && shelf.retry.is_none());
        });
        assert!(fs::read_dir(dir.path()).unwrap().all(|e| {
            e.unwrap()
                .path()
                .extension()
                .is_none_or(|ext| ext != "part")
        }));
        starts.load(Ordering::SeqCst)
    };

    fs::write(&parent, "not a directory").unwrap();
    for superseded in [false, true] {
        if superseded {
            fs::remove_file(&parent).unwrap();
            window.update(|_, cx| recovery::supersede_next_snapshot(cx));
        }
        assert_eq!(attempt(window), 0);
        assert!(!output.exists());
        window.update(|_, cx| {
            assert_eq!(owner.read(cx).panel::<Panel>(), panel);
            panel.update(cx, |p, cx| {
                assert!(!p.busy() && matches!(p.phase, Phase::Failed));
                assert!(p.error.is_some() && p.plan.is_none());
                if superseded {
                    assert_eq!(p.error, Some(tr("history-error")));
                }
                p.error = None;
                p.prepare(cx);
            });
        });
    }

    assert_eq!(attempt(window), 1);
    let mut zip = zip::ZipArchive::new(fs::File::open(output).unwrap()).unwrap();
    assert_eq!(zip.by_name("notes.txt").unwrap().size(), 4);
    window.update(|_, cx| assert!(owner.read(cx).action_panel.is_none()));
}

#[gpui::test]
fn archive_requires_a_folder_and_returns_to_the_same_shelf(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes.txt");
    std::fs::write(&input, "data").unwrap();
    let (owner, window) = cx.add_window_view(ShelfWindow::new);
    window.update(|w, cx| {
        owner.update(cx, |s, cx| {
            s.shelf.add(&[input]);
            s.shelf.items[0].selected = true;
            s.expanded = true;
            s.perform(crate::ShelfAction::Archive, w, cx);
        })
    });
    window.run_until_parked();
    window.executor().advance_clock(Duration::from_millis(150));
    window.run_until_parked();
    window.update(|w, cx| {
        assert_eq!(cx.windows().len(), 1);
        let panel = owner.read(cx).panel::<Panel>();
        panel.update(cx, |p, cx| {
            assert!(p.plan.is_some());
            assert!(p.output(&p.options(cx)).is_none());
            p.start(w, cx);
            assert!(!p.busy());
            assert!(owner.read(cx).running.is_none());
            p.folder = dir.path().join("Chosen");
            p.change(
                Overrides {
                    format: Some(Format::SevenZip),
                    ..Default::default()
                },
                cx,
            );
            assert_eq!(
                p.output(&p.options(cx)),
                Some(dir.path().join("Chosen/notes.7z"))
            );
            p.close(w, cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let view = owner.read(cx);
        assert!(view.action_panel.is_none());
        assert!(view.expanded && view.shelf.items[0].selected);
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
fn inline_shelf_drags_from_header_and_form_but_not_controls(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes.txt");
    std::fs::write(&input, "data").unwrap();
    let (owner, window) = cx.add_window_view(ShelfWindow::new);
    window.update(|w, cx| {
        owner.update(cx, |s, cx| {
            s.shelf.add(&[input]);
            s.perform(crate::ShelfAction::Archive, w, cx);
        })
    });
    window.run_until_parked();
    window.simulate_resize(size(px(410.), px(288.)));
    let name = window.debug_bounds("arc-name").unwrap().center();
    let back = window.debug_bounds("arc-return").unwrap().center();
    let drag = |w: &mut gpui::VisualTestContext, start: gpui::Point<gpui::Pixels>| {
        let end = start + gpui::point(px(18.), px(5.));
        w.simulate_mouse_down(start, gpui::MouseButton::Left, Default::default());
        w.simulate_mouse_move(end, gpui::MouseButton::Left, Default::default());
        w.simulate_mouse_up(end, gpui::MouseButton::Left, Default::default());
    };
    drag(window, gpui::point(px(150.), back.y));
    drag(window, gpui::point(px(40.), name.y));
    assert_eq!(owner.read_with(window, |s, _| s.move_requests), 2);
    drag(window, name);
    for key in ["arc-manual", "arc-more", "arc-return"] {
        let button = window.debug_bounds(key).unwrap().center();
        window.simulate_click(button, Default::default());
        window.run_until_parked();
    }
    assert!(owner.read_with(window, |s, _| s.move_requests == 2
        && s.action_panel.is_none()));
}

#[cfg(debug_assertions)]
#[gpui::test]
fn password_eye_toggles_both_fields_without_moving_the_shelf(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes.txt");
    std::fs::write(&input, "data").unwrap();
    let (owner, window) = cx.add_window_view(ShelfWindow::new);
    window.update(|w, cx| {
        owner.update(cx, |s, cx| {
            s.shelf.add(&[input]);
            s.perform(crate::ShelfAction::Archive, w, cx);
        })
    });
    window.run_until_parked();
    window.simulate_resize(size(px(410.), px(330.)));
    let manual = window.debug_bounds("arc-manual").unwrap();
    window.simulate_click(manual.center(), Default::default());
    window.simulate_keystrokes("a b c tab a b c");
    for (key, visible) in [("arc-show", true), ("arc-hide", false)] {
        let eye = window.debug_bounds(key).unwrap();
        assert_eq!(eye.size.width, px(28.));
        window.simulate_click(eye.center(), Default::default());
        window.update(|_, cx| {
            let shelf = owner.read(cx);
            let panel = shelf.panel::<Panel>().read(cx);
            assert_eq!(shelf.move_requests, 0);
            assert_eq!(panel.form.visible, visible);
            assert!(panel.field == Some(Field::Confirm));
            assert!(&*panel.form.password == "abc" && &*panel.form.confirm == "abc");
        });
    }
}

#[cfg(debug_assertions)]
#[gpui::test]
fn password_eye_toggles_in_app_settings(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        install(cx, dir.path().join("archives.json"));
        cx.global_mut::<Defaults>().options.protection = Protection::Saved;
    });
    let (panel, window) = cx.add_window_view(|_, cx| Panel::defaults(cx));
    window.simulate_resize(size(px(500.), px(600.)));
    window.run_until_parked();
    let edit = window.debug_bounds("arc-change").unwrap();
    window.simulate_click(edit.center(), Default::default());
    for (key, visible) in [("arc-show", true), ("arc-hide", false)] {
        let eye = window.debug_bounds(key).unwrap();
        window.simulate_click(eye.center(), Default::default());
        window.update(|_, cx| assert_eq!(panel.read(cx).form.visible, visible));
    }
}

#[cfg(debug_assertions)]
#[gpui::test]
fn inline_manual_password_and_result_shelves(cx: &mut gpui::TestAppContext) {
    use std::{fs, io::Read};
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes.txt");
    let history_path = dir.path().join("history.json");
    let defaults = dir.path().join("archives.json");
    fs::write(&input, "data").unwrap();
    cx.update(|cx| {
        install(cx, defaults.clone());
        recovery::install(cx, history_path.clone());
    });
    let (owner, window) = cx.add_window_view(ShelfWindow::new);
    window.update(|w, cx| {
        owner.update(cx, |s, cx| {
            s.shelf.add(&[input]);
            s.perform(crate::ShelfAction::Archive, w, cx);
        })
    });
    window.run_until_parked();
    window.simulate_resize(size(px(410.), px(288.)));
    assert!(window.debug_bounds("arc-contents").is_none());
    assert!(window.debug_bounds("arc-ask").is_none());
    assert!(window.debug_bounds("arc-use-default").is_none());
    window.update(|_, cx| {
        let options = &mut cx.global_mut::<Defaults>().options;
        options.protection = Protection::Saved;
        options.compression = Compression::Fast;
        options.format = Format::SevenZip;
    });
    window.run_until_parked();
    assert!(window.debug_bounds("arc-use-default").is_some());
    let manual = window.debug_bounds("arc-manual").unwrap();
    window.simulate_click(manual.center(), Default::default());
    let panel = window.update(|_, cx| owner.read(cx).panel::<Panel>());
    window.update(|_, cx| {
        panel.update(cx, |p, cx| {
            assert_eq!(p.options(cx).protection, Protection::Ask);
            assert_eq!(p.options(cx).compression, Compression::Fast);
            assert_eq!(p.options(cx).format, Format::SevenZip);
            p.folder = dir.path().to_owned();
            p.show_in = ShowIn::Current;
            p.change(
                Overrides {
                    format: Some(Format::Zip),
                    ..Default::default()
                },
                cx,
            );
            p.form.password = "manual-test-only".to_owned().into();
        })
    });
    window.executor().advance_clock(Duration::from_millis(150));
    window.run_until_parked();
    window.update(|w, cx| {
        panel.update(cx, |p, cx| {
            p.start(w, cx);
            assert!(!p.busy());
            assert!(p.error.is_some());
            p.form.confirm = "manual-test-only".to_owned().into();
            p.start(w, cx);
            assert!(p.busy());
            assert!(p.form.password.is_empty() && p.form.confirm.is_empty());
        })
    });
    window.run_until_parked();
    let output = dir.path().join("notes.zip");
    let mut zip = zip::ZipArchive::new(fs::File::open(&output).unwrap()).unwrap();
    assert!(zip.by_name("notes.txt").is_err());
    let mut contents = String::new();
    zip.by_name_decrypt("notes.txt", b"manual-test-only")
        .unwrap()
        .read_to_string(&mut contents)
        .unwrap();
    assert_eq!(contents, "data");
    assert!(
        !fs::read_to_string(history_path)
            .unwrap()
            .contains("manual-test-only")
    );
    assert!(!defaults.exists());
    window.update(|w, cx| {
        assert_eq!(
            cx.global::<Defaults>().options.protection,
            Protection::Saved
        );
        assert_eq!(cx.global::<Defaults>().options.format, Format::SevenZip);
        owner.update(cx, |view, cx| {
            assert!(view.action_panel.is_none() && view.running.is_none());
            assert_eq!(view.shelf.items.len(), 2);
            assert!(view.shelf.items.iter().any(|i| i.path == output));
            ShowIn::New.present(output.clone(), view, w, cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(cx.windows().len(), 2);
        assert!(
            cx.windows()
                .into_iter()
                .filter_map(|w| w.downcast::<ShelfWindow>())
                .filter_map(|w| w.read(cx).ok())
                .any(|v| v.shelf.items.len() == 1 && v.shelf.items[0].path == output)
        );
    });
}

#[cfg(all(test, not(target_os = "macos")))]
#[gpui::test]
fn app_settings_open_independently_of_the_archive_window(cx: &mut gpui::TestAppContext) {
    let owner = cx.add_window(ShelfWindow::new);
    owner
        .update(cx, |_, w, cx| open(w, false, false, cx))
        .unwrap();
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(crate::settings::preferences::open_archive_settings);
        cx.run_until_parked();
    }
    cx.update(|cx| {
        assert_eq!(cx.windows().len(), 2);
        let panels = crate::settings::preferences::archive_settings(cx)
            .into_iter()
            .map(|panel| {
                let p = panel.read(cx);
                (p.mode, p.owner)
            })
            .collect::<Vec<_>>();
        assert_eq!(panels.len(), 1);
        assert!(owner.read(cx).unwrap().action_panel.is_some());
        assert!(panels.contains(&(Mode::App, None)));
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
fn exclusion_tags_add_edit_toggle_remove_and_reset(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archives.json");
    cx.update(|cx| {
        install(cx, path.clone());
        cx.global_mut::<Defaults>().options.exclusions.rules = vec![Rule::new("cache/")];
    });
    let (panel, window) = cx.add_window_view(|w, cx| {
        let mut panel = Panel::defaults(cx);
        panel.focus_field(Field::Pattern, w, cx);
        panel
    });
    window.simulate_resize(size(px(520.), px(606.)));
    window.run_until_parked();
    let saved = || Defaults::load(path.clone()).options.exclusions;
    window.simulate_keystrokes(". g i t enter");
    assert_eq!(saved().rules[1], Rule::new(".git"));
    window.simulate_keystrokes("* . l o g");
    let add = window.debug_bounds("arc-add").unwrap();
    window.simulate_click(add.center(), Default::default());
    assert_eq!(saved().rules[2], Rule::new("*.log"));
    window.simulate_keystrokes(". g i t enter");
    assert_eq!(saved().rules.len(), 3);
    window.update(|_, cx| {
        assert_eq!(panel.read(cx).error, Some(tr("arc-duplicate-rule")));
    });
    let toggle = window.debug_bounds("arc-toggle-0").unwrap();
    window.simulate_click(toggle.center(), Default::default());
    assert!(!saved().rules[0].enabled);
    let edit = window.debug_bounds("arc-edit-2").unwrap();
    window.simulate_click(edit.center(), Default::default());
    let remove = window.debug_bounds("arc-remove-0").unwrap();
    window.simulate_click(remove.center(), Default::default());
    window.simulate_keystrokes("t m p / enter");
    assert_eq!(saved().rules, [Rule::new(".git"), Rule::new("tmp/")]);
    let reset = window.debug_bounds("arc-reset-rules").unwrap();
    window.simulate_click(reset.center(), Default::default());
    assert_eq!(saved(), Exclusions::default());
}

#[cfg(debug_assertions)]
#[gpui::test]
fn exclusion_tags_wrap_and_edit_the_full_pattern(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let long = format!("{}*.log", "folder/".repeat(34));
    cx.update(|cx| {
        install(cx, dir.path().join("archives.json"));
        cx.global_mut::<Defaults>().options.exclusions.rules = vec![
            Rule::new(&long),
            Rule::new("another-directory/"),
            Rule::new("tmp/"),
        ];
    });
    let (panel, window) = cx.add_window_view(|_, cx| Panel::defaults(cx));
    window.simulate_resize(size(px(460.), px(606.)));
    window.run_until_parked();
    let name = window.debug_bounds("arc-edit-0").unwrap();
    let remove = window.debug_bounds("arc-remove-0").unwrap();
    let next = window.debug_bounds("arc-edit-1").unwrap();
    assert!(remove.right() <= px(460.));
    assert!(name.bottom() <= next.top());
    window.simulate_click(name.center(), Default::default());
    window.update(|_, cx| assert_eq!(&*panel.read(cx).pattern, long.as_str()));
}

#[cfg(debug_assertions)]
#[gpui::test]
fn shelf_panels_keep_app_defaults_read_only(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archives.json");
    let file = dir.path().join("input.txt");
    std::fs::write(&file, "data").unwrap();
    cx.update(|cx| {
        install(cx, path.clone());
        recovery::install(cx, dir.path().join("history.json"));
    });
    let owner = cx.add_window(ShelfWindow::new);
    owner.update(cx, |s, _, _| s.shelf.add(&[file])).unwrap();
    let mut shelf_cx = cx.clone();
    let (create, window) =
        cx.add_window_view(|w, cx| Panel::for_shelf(owner, Mode::Create, false, w, cx));
    window.simulate_resize(size(px(520.), px(606.)));
    window.run_until_parked();
    let more = window.debug_bounds("arc-more").unwrap();
    window.simulate_click(more.center(), Default::default());
    let format = window.debug_bounds("7z").unwrap();
    window.simulate_click(format.center(), Default::default());
    assert!(window.debug_bounds("archives").is_none());
    assert!(window.debug_bounds("arc-save-app").is_none());
    assert!(window.debug_bounds("arc-save-shelf").is_none());
    assert!(window.debug_bounds("arc-shelf").is_none());
    window.update(|_, cx| {
        assert_eq!(create.read(cx).options(cx).format, Format::SevenZip);
        assert_eq!(owner.read(cx).unwrap().archive, Overrides::default());
    });
    assert!(!path.exists());

    let (shelf, settings) =
        shelf_cx.add_window_view(|w, cx| Panel::for_shelf(owner, Mode::Shelf, false, w, cx));
    assert!(settings.debug_bounds("archives").is_none());
    assert!(settings.debug_bounds("arc-save-app").is_none());
    let fast = settings.debug_bounds("arc-fast").unwrap();
    settings.simulate_click(fast.center(), Default::default());
    settings.update(|_, cx| {
        assert_eq!(shelf.read(cx).options(cx).compression, Compression::Fast);
        assert_eq!(create.read(cx).options(cx).compression, Compression::Fast);
        assert_eq!(create.read(cx).options(cx).format, Format::SevenZip);
    });
    assert!(!path.exists());

    let reset = window.debug_bounds("arc-reset").unwrap();
    window.simulate_click(reset.center(), Default::default());
    window.update(|_, cx| {
        assert_eq!(create.read(cx).options(cx), Options::default());
        assert_eq!(
            owner.read(cx).unwrap().archive.compression,
            Some(Compression::Fast)
        );
    });
    assert!(!path.exists());

    let (_, app) = cx.add_window_view(|_, cx| Panel::defaults(cx));
    let max = app.debug_bounds("arc-max").unwrap();
    app.simulate_click(max.center(), Default::default());
    let saved = std::fs::read(&path).unwrap();
    assert_eq!(
        Defaults::load(path.clone()).options.compression,
        Compression::Maximum
    );
    app.update(|_, cx| {
        assert_eq!(
            create.read(cx).options(cx).compression,
            Compression::Maximum
        );
        assert_eq!(shelf.read(cx).options(cx).compression, Compression::Fast);
    });
    let reset = settings.debug_bounds("arc-reset").unwrap();
    settings.simulate_click(reset.center(), Default::default());
    settings.update(|_, cx| {
        assert_eq!(owner.read(cx).unwrap().archive, Overrides::default());
        assert_eq!(shelf.read(cx).options(cx).compression, Compression::Maximum);
    });
    assert_eq!(std::fs::read(path).unwrap(), saved);
}

#[cfg(debug_assertions)]
#[gpui::test]
fn ordinary_zip_after_practice_keeps_the_selected_input_and_defaults(
    cx: &mut gpui::TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("normal.txt");
    let other = dir.path().join("other.txt");
    let history = dir.path().join("history.json");
    let defaults = dir.path().join("archives.json");
    fs::write(&path, "normal").unwrap();
    fs::write(&other, "unselected").unwrap();
    cx.update(|cx| {
        install(cx, defaults.clone());
        recovery::install(cx, history.clone());
        cx.global_mut::<Defaults>()
            .save(Options {
                compression: Compression::Fast,
                ..Default::default()
            })
            .unwrap();
    });
    let initial = fs::read(&defaults).unwrap();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|win, cx| {
        owner.update(cx, |v, cx| {
            v.shelf
                .add_results(&[path.clone(), other], std::slice::from_ref(&path));
            v.open_tour(crate::archive::practice::Entry::Zip, win, cx);
        })
    });
    w.run_until_parked();
    use crate::ui::components::form::click;
    click(w, "tour-add");
    click(w, "transfer-skip");
    w.update(|win, cx| owner.update(cx, |v, cx| v.perform(crate::ShelfAction::Archive, win, cx)));
    w.run_until_parked();
    w.executor().advance_clock(Duration::from_millis(150));
    w.run_until_parked();
    w.update(|win, cx| {
        let panel = owner.read(cx).panel::<Panel>();
        panel.update(cx, |p, cx| {
            assert_eq!(p.options(cx).compression, Compression::Fast);
            assert_eq!(p.sources.len(), 1);
            assert_eq!(p.sources[0].path, path);
            p.folder = dir.path().into();
            p.show_in = ShowIn::Current;
            p.start(win, cx);
        });
    });
    w.run_until_parked();
    let mut zip =
        zip::ZipArchive::new(fs::File::open(dir.path().join("normal.zip")).unwrap()).unwrap();
    assert_eq!(zip.len(), 1);
    assert_eq!(
        std::io::read_to_string(zip.by_name("normal.txt").unwrap()).unwrap(),
        "normal"
    );
    assert_eq!(fs::read(defaults).unwrap(), initial);
    assert!(
        !fs::read_to_string(history)
            .unwrap()
            .contains("readydrop-practice")
    );
}
