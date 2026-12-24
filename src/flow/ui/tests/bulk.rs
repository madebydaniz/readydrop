use super::*;

fn start<'a>(
    paths: &[PathBuf],
    tool: Tool,
    cx: &'a mut gpui::TestAppContext,
) -> (
    gpui::Entity<ShelfWindow>,
    gpui::Entity<Panel>,
    &'a mut gpui::VisualTestContext,
) {
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(paths);
            v.perform(ShelfAction::Flow(Some(tool)), w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    (owner, panel, w)
}

#[gpui::test]
fn quick_hundred_to_zero_to_two(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    cx.update(|cx| install(cx, d.join("flows.json")));
    let paths: Vec<_> = (0..100)
        .map(|i| {
            let p = d.join(format!("Photo{i:03}.png"));
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocr/en.png"),
                &p,
            )
            .unwrap();
            p
        })
        .collect();
    let (owner, panel, w) = start(&paths, Resize, cx);
    assert_eq!(panel.read_with(w, |v, _| v.step().inputs.len()), 100);
    form::click(w, "quick-change");
    form::click(w, "bulk-clear");
    form::click(w, "flow-done");
    w.update(|_, cx| {
        cx.global_mut::<Store>()
            .update(|l| {
                l.defaults.set(
                    Resize,
                    Some(Options {
                        limit: 240,
                        ..Default::default()
                    }),
                )
            })
            .unwrap();
    });
    w.run_until_parked();
    form::click(w, "quick-apply");
    panel.read_with(w, |v, _| {
        assert!(v.step().inputs.is_empty() && !v.valid() && v.screen == Screen::Edit);
        assert_eq!(v.step().options.limit, 240);
    });
    form::click(w, "quick-change");
    form::click(w, "bulk-select");
    panel.read_with(w, |v, _| {
        assert_eq!(
            v.step().inputs,
            v.plan.files.iter().map(|f| f.key).collect::<Vec<_>>()
        )
    });
    form::click(w, "bulk-clear");
    form::click(w, "choose-input-0");
    form::click(w, "choose-input-2");
    form::click(w, "flow-done");
    panel.read_with(w, |v, _| {
        assert_eq!(v.step().inputs, [v.plan.files[0].key, v.plan.files[2].key])
    });
    form::click(w, "quick-apply");
    let mut files = fs::read_dir(d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|s| s.contains("Resized"))
        .collect::<Vec<_>>();
    files.sort();
    println!(
        "100 -> 0 (Done, changed defaults, disabled Apply) -> 100 -> 0 -> 2. Current Shelf: {files:?}"
    );
    assert_eq!(files, ["Photo000 - Resized.png", "Photo002 - Resized.png"]);
    owner.read_with(w, |v, _| assert_eq!(v.shelf.selection_count(), 2));
}

#[gpui::test]
fn sheets_are_per_workbook_and_stay_empty(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let paths = ["A.xlsx", "B.xlsx"].map(|name| {
        let p = dir.path().join(name);
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/markdown/Budget.xlsx"),
            &p,
        )
        .unwrap();
        p
    });
    let (_owner, panel, w) = start(&paths, Markdown, cx);
    form::click(w, "quick-more");
    panel.update(w, |v, cx| {
        let [a, b] = [v.plan.files[0].key, v.plan.files[1].key];
        v.select_sheets(b, true);
        v.select_sheets(a, false);
        v.sync_inherited(cx);
        assert_eq!(v.step().sheets[&a], Vec::<String>::new());
        assert_eq!(v.step().sheets[&b], ["Orders", "Internal", "Totals"]);
        assert!(!v.valid());
        v.toggle_sheet(a, 2);
        v.select_sheets(b, false);
        assert_eq!(v.step().sheets[&a], ["Totals"]);
        assert!(v.step().sheets[&b].is_empty() && !v.valid());
        v.toggle_sheet(b, 0);
        let r = v.job().run(&Progress::default(), &[]);
        assert!(r.errors.is_empty());
        let docs = r
            .files
            .iter()
            .map(|f| f.preview_markdown().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(docs.len(), 2);
        assert!(docs[0].contains("Totals") && !docs[0].contains("Orders"));
        assert!(docs[1].contains("Orders") && !docs[1].contains("Totals"));
    });
}

#[gpui::test]
fn metadata_and_ocr_allow_empty_without_running(cx: &mut gpui::TestAppContext) {
    let d = tempfile::tempdir().unwrap();
    cx.update(|cx| install(cx, d.path().join("flows.json")));
    let paths = [Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocr/en.png")];
    for tool in [Strip, Extract] {
        let (_owner, panel, w) = start(&paths, tool, cx);
        form::click(w, "bulk-clear");
        panel.read_with(w, |v, _| {
            assert!(!v.valid() && v.screen == Screen::Edit);
            let o = v.step().options;
            assert!(if tool == Strip {
                o.metadata.empty()
            } else {
                o.ocr.languages.empty()
            });
        });
        form::click(w, "bulk-select");
        panel.read_with(w, |v, _| {
            assert!(v.valid() && v.screen == Screen::Edit);
            let o = v.step().options;
            if tool == Strip {
                assert!(o.metadata.0.into_iter().all(|v| v));
            } else {
                assert_eq!(o.ocr.languages.ids().count(), 3);
            }
        });
    }
}

#[gpui::test]
fn list_and_grid_clear_the_batch(cx: &mut gpui::TestAppContext) {
    let d = tempfile::tempdir().unwrap();
    let paths = super::super::super::tests::setup(d.path())
        .files
        .into_iter()
        .map(|f| f.path)
        .collect::<Vec<_>>();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|win, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&paths);
            v.shelf.apply_scan(v.shelf.scan()());
            v.toggle(win, cx);
        })
    });
    w.run_until_parked();
    for grid in [false, true] {
        owner.update(w, |v, cx| {
            v.grid = grid;
            cx.notify()
        });
        w.run_until_parked();
        form::click(w, "bulk-select");
        owner.read_with(w, |v, _| assert_eq!(v.shelf.selection_count(), paths.len()));
        form::click(w, "bulk-clear");
        owner.read_with(w, |v, _| {
            assert_eq!(v.shelf.selection_count(), 0);
            assert!(v.shelf.batch().is_empty());
            assert_eq!(crate::transfer::Batch::for_drag(&v.shelf).len(), 0);
            assert_eq!(v.shelf.items.len(), paths.len());
        });
    }
}

#[test]
fn scoped_inputs_are_ordered_and_deduplicated() {
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let a = Input::Shelf(Uuid::new_v4());
    let b = Input::Shelf(Uuid::new_v4());
    let x = Input::output(first, 1, Some(a));
    let y = Input::output(first, 1, Some(b));
    let z = Input::output(second, 1, Some(a));
    let choices = [a, b, x, y, x, z];
    let group = InputGroup::new(Some(first), choices.into_iter());
    let mut selected = vec![a, y, z];
    group.apply(&mut selected, true);
    assert_eq!(selected, [a, x, z, y]);
    group.apply(&mut selected, false);
    assert_eq!(selected, [a, z]);
    InputGroup::new(None, choices.into_iter()).apply(&mut selected, false);
    assert_eq!(selected, [z]);
}

#[gpui::test]
fn quick_bulk_only_uses_compatible_rows(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let paths = super::super::super::tests::setup(dir.path())
        .files
        .into_iter()
        .map(|f| f.path)
        .collect::<Vec<_>>();
    for (tool, count) in [
        (Resize, 2),
        (Images, 2),
        (Combine, 3),
        (Markdown, 1),
        (Searchable, 1),
        (Extract, 3),
    ] {
        let (_owner, panel, w) = start(&paths, tool, cx);
        form::click(
            w,
            if tool.combined() {
                "quick-order"
            } else {
                "quick-change"
            },
        );
        form::click(w, "bulk-clear");
        panel.read_with(w, |p, _| assert!(p.step().inputs.is_empty() && !p.valid()));
        form::click(w, "bulk-select");
        panel.read_with(w, |p, _| {
            assert_eq!(p.step().inputs.len(), count, "{tool:?}");
            let expected: Vec<_> = p
                .plan
                .originals()
                .iter()
                .filter(|i| tool.accepts(i.kind))
                .map(|i| i.key)
                .collect();
            assert_eq!(p.step().inputs, expected);
        });
    }
}
#[gpui::test]
fn explicit_zero_survives_incoming_files_and_scan(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let paths = (0..102)
        .map(|i| {
            let path = dir.path().join(format!("{i:03}.png"));
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocr/en.png"),
                &path,
            )
            .unwrap();
            path
        })
        .collect::<Vec<_>>();
    for grid in [false, true] {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|win, cx| {
            owner.update(cx, |v, cx| {
                v.shelf.add(&paths[..100]);
                v.shelf.apply_scan(v.shelf.scan()());
                assert_eq!(v.shelf.batch().len(), 100);
                v.toggle(win, cx);
                v.grid = grid;
                cx.notify();
            })
        });
        w.run_until_parked();
        form::click(w, "bulk-select");
        owner.read_with(w, |v, _| assert_eq!(v.shelf.selection_count(), 100));
        form::click(w, "bulk-clear");
        w.update(|win, cx| {
            owner.update(cx, |v, cx| {
                v.collect(&paths[100..101], win, cx);
                v.shelf.sort_by(crate::shelf::Sort::Name);
                v.shelf.apply_scan(v.shelf.scan()());
                v.perform(ShelfAction::Flow(Some(Resize)), win, cx);
            })
        });
        w.run_until_parked();
        owner.read_with(w, |v, _| {
            assert_eq!(v.shelf.selection_count(), 0);
            assert_eq!(v.shelf.batch().len(), 0);
            assert_eq!(crate::transfer::Batch::for_drag(&v.shelf).len(), 0);
            assert!(v.action_panel.is_none());
        });
        let first = w.debug_bounds("shelf-item-0").unwrap().center();
        let second = w.debug_bounds("shelf-item-1").unwrap().center();
        w.simulate_click(first, Default::default());
        w.simulate_click(
            second,
            gpui::Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        w.update(|win, cx| {
            owner.update(cx, |v, cx| {
                v.collect(&paths[101..], win, cx);
                v.shelf.apply_scan(v.shelf.scan()());
                assert_eq!(v.shelf.selection_count(), 2);
                assert_eq!(crate::transfer::Batch::for_drag(&v.shelf).len(), 2);
                v.perform(ShelfAction::Flow(Some(Resize)), win, cx);
            })
        });
        w.run_until_parked();
        w.update(|win, cx| {
            owner.update(cx, |v, cx| {
                let p = v.panel::<Panel>();
                assert_eq!(p.read(cx).step().inputs.len(), 2);
                assert_eq!(
                    p.read(cx)
                        .plan
                        .files
                        .iter()
                        .map(|f| f.path.clone())
                        .collect::<Vec<_>>(),
                    paths[..2]
                );
                v.restore_shelf(win, cx);
                v.toggle(win, cx);
                assert_eq!(v.shelf.batch().len(), 102);
            })
        });
    }
}
