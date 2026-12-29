use super::*;
use crate::ShelfAction;
use std::fs;

#[cfg(debug_assertions)]
mod bulk;
#[cfg(debug_assertions)]
mod clipboard;

#[cfg(debug_assertions)]
#[gpui::test]
fn retry_guard_quick_delivers_rebuilt_once(cx: &mut gpui::TestAppContext) {
    let d = tempfile::tempdir().unwrap();
    let paths = ["A.png", "B.png", "C.png"].map(|n| d.path().join(n));
    for path in &paths {
        fs::write(path, include_bytes!("../../../tests/ocr/en.png")).unwrap();
    }
    cx.update(|cx| install(cx, d.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&paths);
            v.perform(ShelfAction::Flow(Some(Compress)), w, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    panel.update(w, |p, cx| {
        p.set_show(Show::New);
        p.copy = true;
        cx.notify();
    });
    w.run_until_parked();
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(&paths[2])
        .unwrap();
    lock.lock().unwrap();
    form::click(w, "quick-apply");
    drop(lock);
    let (id, first, retained) = panel.read_with(w, |p, _| {
        assert_eq!((p.report.files.len(), p.report.errors.len()), (2, 1));
        (
            p.result_id,
            p.report.files[0].clone(),
            p.report.files[1].clone(),
        )
    });
    let moved = d.path().join("moved.png");
    let original = first.stamp.checked(&first.path).unwrap();
    fs::rename(&first.path, &moved).unwrap();
    form::click(w, "flow-retry");
    w.update(|_, cx| {
        let p = panel.read(cx);
        assert_eq!(p.result_id, id);
        assert_eq!((p.report.files.len(), p.report.errors.len()), (3, 0));
        let mut shelves = cx
            .windows()
            .into_iter()
            .filter_map(|h| h.downcast::<ShelfWindow>())
            .filter_map(|h| h.read(cx).ok())
            .filter(|s| s.history_id == id);
        let shelf = &shelves.next().unwrap().shelf;
        assert!(shelves.next().is_none());
        assert_eq!(shelf.selection_count(), 3);
        for file in &p.report.files {
            file.stamp.checked(&file.path).unwrap();
            assert_ne!(file.path, first.path);
            assert_eq!(
                shelf
                    .items
                    .iter()
                    .filter(|i| i.path == file.path && i.selected && i.available())
                    .count(),
                1
            );
        }
        assert!(p.report.files.iter().any(|f| f.key == first.key));
        assert!(p.report.files.iter().any(|f| f.path == retained.path));
        retained.stamp.checked(&retained.path).unwrap();
    });
    assert_eq!(fs::read(moved).unwrap(), original);
}

#[gpui::test]
fn explicit_selection_and_replacement_keep_original_and_skip_late_files(
    cx: &mut gpui::TestAppContext,
) {
    let d = tempfile::tempdir().unwrap();
    let paths: Vec<_> = super::super::tests::setup(d.path())
        .files
        .into_iter()
        .map(|f| f.path)
        .collect();
    let original = fs::read(&paths[0]).unwrap();
    cx.update(|cx| install(cx, d.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&paths);
            v.shelf.items[0].selected = true;
            v.shelf.items[2].selected = true;
            v.perform(ShelfAction::Flow(Some(Resize)), w, cx);
        })
    });
    w.run_until_parked();
    let extra = d.path().join("extra.png");
    fs::write(&extra, &original).unwrap();
    w.update(|w, cx| {
        let panel = owner.read(cx).panel::<Panel>();
        owner.update(cx, |v, _| {
            v.shelf.add(std::slice::from_ref(&extra));
        });
        panel.update(cx, |v, cx| {
            assert_eq!(v.plan.files.len(), 2);
            assert_eq!(v.step().inputs.len(), 1);
            assert!(v.is_quick() && v.copy && v.show == Show::Current);
            v.start(false, w, cx)
        });
    });
    w.run_until_parked();
    w.update(|_, cx| {
        let shelf = &owner.read(cx).shelf;
        assert_eq!(shelf.items.len(), 5);
        assert!(shelf.items.iter().any(|i| i.path == extra));
        let output = shelf.items.iter().find(|i| i.selected).unwrap();
        assert_eq!(output.path, d.path().join("A - Resized.png"));
        assert_eq!(output.source().resolve().as_ref(), Some(&output.path));
        assert_eq!(
            output.source().checked_metadata().unwrap().len(),
            original.len() as u64
        );
        assert_eq!(fs::read(&output.path).unwrap(), original);
        assert!(!shelf.items.iter().any(|i| i.path == paths[0]));
        assert_eq!(fs::read(&paths[0]).unwrap(), original);
    });
}

#[gpui::test]
fn add_steps_before_running_and_reload_a_recipe_without_shelf_paths(cx: &mut gpui::TestAppContext) {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("flows.json");
    cx.update(|cx| install(cx, path.clone()));
    let initial = super::super::tests::setup(d.path());
    let paths: Vec<_> = initial.files.iter().map(|f| f.path.clone()).collect();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&paths);
            v.perform(ShelfAction::Flow(Some(Images)), w, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    w.update(|w, cx| {
        panel.update(cx, |v, cx| {
            v.dir = d.path().to_owned();
            v.add(Merge, cx);
            assert_eq!(v.step().inputs.len(), 1);
            assert!(!v.valid());
            let pdf = v.plan.files[2].key;
            v.step_mut().inputs.push(pdf);
            v.fields[Field::Title as usize] = "Book".to_string().into();
            v.save(cx);
            assert!(!d.path().join("Images.pdf").exists());
            v.start(false, w, cx)
        })
    });
    w.run_until_parked();
    let recipe = Store::open(path.clone());
    assert!(!fs::read_to_string(path).unwrap().contains("Three.pdf"));
    assert!(recipe.library.recipes.contains_key("Book"));
    w.update(|_, cx| {
        let shelf = &owner.read(cx).shelf;
        assert_eq!(shelf.items.len(), 5);
        let output = shelf.items.iter().find(|i| i.selected).unwrap();
        assert_eq!(inspect(&fs::read(&output.path).unwrap()), Ok(Kind::Pdf(5)));
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
fn jpeg_quality_uses_one_live_slider_and_survives_other_edits(cx: &mut gpui::TestAppContext) {
    use gpui::{MouseButton, point};
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("photo.jpg");
    image::RgbImage::new(4, 4).save(&path).unwrap();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[path]);
            v.perform(ShelfAction::Flow(Some(Resize)), w, cx);
        });
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    assert!(w.debug_bounds("flow-quality").is_none());
    form::click(w, "quick-more");
    let track = w.debug_bounds("flow-quality").unwrap();
    let mid = track.center();
    let read =
        |w: &mut gpui::VisualTestContext| panel.read_with(w, |v, _| v.step().options.quality);
    assert_eq!(read(w), 85);
    w.simulate_mouse_down(mid, MouseButton::Left, Default::default());
    assert_eq!(read(w), 51);
    for (x, expected) in [(track.left() - px(12.), 1), (track.right() + px(12.), 100)] {
        w.simulate_mouse_move(point(x, mid.y), MouseButton::Left, Default::default());
        w.run_until_parked();
        assert_eq!(read(w), expected);
    }
    w.simulate_mouse_up(
        point(track.right() + px(12.), mid.y),
        MouseButton::Left,
        Default::default(),
    );
    w.simulate_keystrokes("left");
    assert_eq!(read(w), 99);
    form::click(w, "quick-size");
    w.simulate_keystrokes("backspace");
    assert_eq!(read(w), 99);
    form::click(w, "quick-more");
    form::click(w, "quick-more");
    assert_eq!(read(w), 99);
    for tool in [Compress, Convert, Strip, Resize] {
        panel.update(w, |v, cx| {
            v.mode = Mode::Flow;
            v.step_mut().tool = tool;
            v.step_mut().options.format = Format::Jpeg;
            v.more = true;
            v.edit(0, cx);
        });
        w.run_until_parked();
        assert_eq!(w.debug_bounds("flow-quality").is_some(), tool != Strip);
    }
}

#[cfg(debug_assertions)]
#[gpui::test]
fn compact_tools_keep_add_step_in_workflows(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = super::super::tests::setup(dir.path()).files[0].path.clone();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[path]);
            v.perform(ShelfAction::Flow(None), w, cx);
        });
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    let check_tools = |w: &mut gpui::VisualTestContext| {
        assert!(w.debug_bounds("flow-wide").is_none() && w.debug_bounds("flow-compact").is_none());
        assert_eq!(
            panel.read_with(w, |p, cx| p.size(cx)),
            gpui::size(px(408.), px(526.))
        );
    };
    check_tools(w);
    form::click(w, "flow-resize");
    form::click(w, "flow-add");
    check_tools(w);
    form::click(w, "flow-images");
    panel.read_with(w, |p, _| {
        assert_eq!(p.plan.steps.len(), 2);
        assert!(p.mode == Mode::Flow);
        assert_eq!(p.step().inputs[0].producer(), Some(p.plan.steps[0].id));
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
fn quick_controls_keep_selection_settings_and_promote_without_replacing(
    cx: &mut gpui::TestAppContext,
) {
    let d = tempfile::tempdir().unwrap();
    let plan = super::super::tests::setup(d.path());
    let paths: Vec<_> = plan.files.into_iter().map(|f| f.path).collect();
    cx.update(|cx| install(cx, d.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&paths);
            v.perform(ShelfAction::Flow(Some(Resize)), w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    let step = w.update(|_, cx| panel.read(cx).step().id);
    assert!(w.debug_bounds("flow-name").is_none());
    assert!(w.debug_bounds("arc-destination").is_none());
    assert!(w.debug_bounds("flow-upscale").is_none());
    #[cfg(target_os = "macos")]
    {
        assert!(w.debug_bounds("quick-axis").is_some() && w.debug_bounds("quick-show").is_some());
        // AppKit menus require an NSView. Exercise the same selection callbacks here.
        w.update(|_, cx| {
            panel.update(cx, |v, cx| {
                v.set_axis(Axis::Width);
                v.set_show(Show::New);
                cx.notify();
            })
        });
    }
    #[cfg(target_os = "linux")]
    {
        assert!(w.debug_bounds("quick-axis").is_some() && w.debug_bounds("quick-show").is_some());
        // The driver cannot map GTK popups. Exercise fallback and dispatch through real controls.
        form::click(w, "quick-axis");
    }
    #[cfg(not(target_os = "macos"))]
    for key in ["flow-width", "quick-new"] {
        form::click(w, key);
    }
    for key in ["quick-copy", "quick-more", "quick-more", "quick-change"] {
        form::click(w, key);
    }
    w.update(|_, cx| {
        panel.update(cx, |p, _| {
            p.step_mut().inputs.pop();
        })
    });
    form::click(w, "flow-done");
    w.update(|_, cx| {
        let p = panel.read(cx);
        assert!(p.is_quick() && !p.copy && p.show == Show::New);
        assert!(p.step().options.axis == Axis::Width);
        assert_eq!(p.step().inputs.len(), 1);
        assert_eq!(p.step().options.limit, 1280);
        assert!(matches!(
            p.job().destination,
            job::Destination::Quick(job::Delivery::InPlace)
        ));
    });
    assert!(w.debug_bounds("quick-add").is_none());
    assert!(w.debug_bounds("flow-add").is_none());
    panel.update(w, |v, cx| v.add(Images, cx));
    w.update(|_, cx| {
        panel.update(cx, |v, cx| {
            assert_eq!(v.plan.steps[0].id, step);
            assert_eq!(v.plan.steps[0].inputs.len(), 1);
            assert_eq!(v.step().inputs[0].producer(), Some(step));
            assert!(v.plan.steps[0].options.axis == Axis::Width);
            assert!(matches!(
                v.job().destination,
                job::Destination::Flow { replace: false, .. }
            ));
            v.plan.steps.pop();
            v.edit(0, cx);
            assert!(!v.is_quick());
        })
    });
}

#[gpui::test]
fn update_original_refreshes_both_shelves_and_drag(cx: &mut gpui::TestAppContext) {
    let d = tempfile::tempdir().unwrap();
    let path = super::super::tests::setup(d.path()).files[1].path.clone();
    let (other, second) = cx.add_window_view(ShelfWindow::new);
    second.update(|_, cx| {
        other.update(cx, |v, _| {
            v.shelf.add(std::slice::from_ref(&path));
            v.shelf.items[0].reference.remember(&path);
            v.shelf.items[0].selected = true;
        })
    });
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(std::slice::from_ref(&path));
            v.perform(ShelfAction::Flow(Some(Resize)), w, cx)
        })
    });
    w.run_until_parked();
    w.update(|w, cx| {
        owner.read(cx).panel::<Panel>().update(cx, |v, cx| {
            v.copy = false;
            v.step_mut().options.limit = 4;
            v.start(false, w, cx)
        })
    });
    w.run_until_parked();
    w.update(|_, cx| {
        assert_eq!(
            inspect(&fs::read(&path).unwrap()),
            Ok(Kind::Image(Format::Png, 4, 3))
        );
        for shelf in [owner, other] {
            let view = shelf.read(cx);
            let item = &view.shelf.items[0];
            assert!(item.selected && item.available());
            assert_eq!(item.bytes, Some(fs::metadata(&path).unwrap().len()));
            assert_eq!(view.shelf.batch()[0].resolve().as_ref(), Some(&path));
            assert!(item.source().checked_metadata().is_ok());
            assert!(view.action_panel.is_none());
        }
    })
}

#[gpui::test]
fn quick_resize_has_its_final_geometry_before_scan_and_ignores_late_completion(
    cx: &mut gpui::TestAppContext,
) {
    let d = tempfile::tempdir().unwrap();
    let path = super::super::tests::setup(d.path()).files[0].path.clone();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    for close in [true, false] {
        w.update(|window, cx| {
            owner.update(cx, |v, cx| {
                if v.shelf.items.is_empty() {
                    v.shelf.add(std::slice::from_ref(&path));
                }
                v.perform(ShelfAction::Flow(Some(Resize)), window, cx);
            })
        });
        // The inline view is installed by defer, before the queued scan can run.
        let (panel, initial) = w.update(|window, cx| {
            let panel = owner.read(cx).panel::<Panel>();
            let p = panel.read(cx);
            assert!(p.is_quick() && p.screen == Screen::Scan && !p.valid());
            assert!(p.plan.steps.is_empty() && p.plan.files.is_empty());
            let size = p.size(cx);
            assert_eq!(size, gpui::size(px(408.), px(313.)));
            assert_eq!(window.bounds().size, size);
            window.simulate_next_frame(cx);
            (panel, size)
        });
        #[cfg(debug_assertions)]
        {
            assert!(w.debug_bounds("quick-apply").is_some());
            assert!(w.debug_bounds("quick-size").is_none());
        }
        let expected = w.update(|window, cx| {
            if close {
                panel.update(cx, |v, cx| v.back(window, cx));
                assert!(owner.read(cx).action_panel.is_none());
            } else {
                // A second resize, even to the same target, would undo this user adjustment.
                window.resize(gpui::size(initial.width + px(1.), initial.height));
            }
            window.bounds().size
        });
        // Keep the entity alive so even a late notification exercises the detached observer.
        w.run_until_parked();
        w.update(|window, cx| {
            let p = panel.read(cx);
            assert!(p.is_quick() && p.screen == Screen::Edit && p.valid());
            assert_eq!(p.size(cx), initial);
            assert_eq!(owner.read(cx).action_panel.is_none(), close);
            assert_eq!(window.bounds().size, expected);
        });
    }
}

#[test]
fn shelf_tools_are_unique_and_only_in_all_actions() {
    for expanded in [false, true] {
        let root = ShelfAction::menu(false, expanded);
        assert!(
            root.iter()
                .all(|(a, k)| !matches!(a, ShelfAction::Flow(_)) && *k != "flow-tools")
        );
    }
    assert!(ShelfAction::all_actions(false, false, false, vec![]).is_empty());
    for nested in [
        vec![],
        vec![
            (ShelfAction::RenameFiles, "menu-rename-files"),
            (ShelfAction::Archive, "arc-create"),
        ],
    ] {
        let groups = ShelfAction::all_actions(true, true, !nested.is_empty(), nested);
        assert_eq!(groups[0].title, "menu-image-actions");
        assert_eq!(groups[1].title, "menu-pdf-actions");
        assert_eq!(groups[2].title, "video-tools");
        assert_eq!(groups[2].items.len(), crate::flow::video::Tool::ALL.len());
        let actions: Vec<_> = groups
            .iter()
            .flat_map(|g| &g.items)
            .filter_map(|(action, label)| {
                if let ShelfAction::Flow(tool) = action {
                    Some((*tool, *label))
                } else {
                    None
                }
            })
            .collect();
        let tools = [
            Resize, Convert, Compress, Strip, Images, Merge, Combine, Optimize, Searchable, Word,
            Markdown, Extract,
        ];
        let expected: Vec<_> = tools
            .into_iter()
            .map(|t| (Some(t), t.label()))
            .chain([(None, "flow-library")])
            .collect();
        assert_eq!(actions, expected);
    }
}

#[cfg(debug_assertions)]
#[gpui::test]
fn portable_all_actions_opens_resize_for_both_images_in_a_mixed_shelf(
    cx: &mut gpui::TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<_> = super::super::tests::setup(dir.path())
        .files
        .into_iter()
        .map(|f| f.path)
        .collect();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.simulate_resize(crate::panel_size(false));
    owner.update(w, |view, cx| {
        view.shelf.add(&paths);
        view.shelf.apply_scan(view.shelf.scan()());
        cx.notify();
    });
    w.run_until_parked();
    form::click(w, "shelf-actions");
    for key in ["menu-all", "menu-all", "menu-all", "flow-resize"] {
        let nested = w.debug_bounds("flow-library").is_some();
        assert_eq!(w.debug_bounds("arc-create").is_some(), !nested);
        assert!(w.debug_bounds("flow-tools").is_none());
        for tool in Tool::GROUPS.into_iter().flatten() {
            assert_eq!(w.debug_bounds(tool.label()).is_some(), nested);
        }
        form::click(w, key);
    }
    w.update(|_, cx| {
        let panel = owner.read(cx).panel::<Panel>();
        let panel = panel.read(cx);
        assert!(panel.is_quick() && panel.valid());
        assert_eq!(panel.step().inputs.len(), 2);
    });
}

#[gpui::test]
fn all_actions_dispatch_uses_eligible_inputs_and_keeps_workflows(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<_> = super::super::tests::setup(dir.path())
        .files
        .into_iter()
        .map(|f| f.path)
        .collect();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    for (action, _) in ShelfAction::all_actions(true, false, false, vec![])
        .into_iter()
        .flat_map(|group| group.items)
    {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|window, cx| {
            owner.update(cx, |view, cx| {
                view.shelf.add(&paths);
                view.perform(action, window, cx);
            })
        });
        w.run_until_parked();
        w.update(|_, cx| {
            if matches!(action, ShelfAction::Redact) {
                redaction::check_inputs(owner.read(cx), cx, 4);
                return;
            }
            let ShelfAction::Flow(tool) = action else {
                panic!("unexpected tool action")
            };
            let panel = owner.read(cx).panel::<Panel>();
            let panel = panel.read(cx);
            if let Some(tool) = tool {
                assert_eq!(panel.step().tool, tool);
                let count = match tool {
                    Merge | Optimize | Searchable | Word | Markdown => 1,
                    Combine | Extract => 3,
                    _ => 2,
                };
                assert_eq!(panel.step().inputs.len(), count);
                assert_eq!(panel.valid(), tool != Merge);
            } else {
                assert!(panel.screen == Screen::Tools);
            }
        });
    }
}

#[cfg(debug_assertions)]
fn assert_quick_scan_height(
    cx: &mut gpui::TestAppContext,
    paths: &[PathBuf],
    tool: Tool,
    shelf_format: Option<Format>,
    expected: f32,
) {
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|window, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(paths);
            if let Some(format) = shelf_format {
                v.media.set(
                    Convert,
                    Some(Options {
                        format,
                        ..Default::default()
                    }),
                );
            }
            v.perform(ShelfAction::Flow(Some(tool)), window, cx);
        })
    });
    let (panel, initial) = w.update(|window, cx| {
        let panel = owner.read(cx).panel::<Panel>();
        assert!(panel.read(cx).screen == Screen::Scan);
        window.simulate_next_frame(cx);
        (panel, window.bounds().size)
    });
    w.run_until_parked();
    let body = w.debug_bounds("inline-body").unwrap();
    panel.read_with(w, |p, cx| {
        assert!(p.screen == Screen::Edit && p.valid());
        assert_eq!(p.content_height, Some(expected));
        assert_eq!(p.size(cx).height - body.bottom(), px(13.));
        assert_eq!(initial, p.size(cx), "{tool:?} scan vs measured");
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
fn quick_scan_combine_pdf_only_matches_measured_form(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let files = super::super::tests::setup(dir.path()).files;
    let second = dir.path().join("More.PDF");
    fs::copy(&files[2].path, &second).unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    assert_quick_scan_height(cx, &[files[2].path.clone(), second], Combine, None, 170.);
}

#[cfg(debug_assertions)]
#[gpui::test]
fn quick_scan_convert_uses_app_and_shelf_defaults(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let files = super::super::tests::setup(dir.path()).files;
    let png = std::slice::from_ref(&files[1].path);
    let mut store = Store::open(dir.path().join("flows.json"));
    store.library.defaults.set(
        Convert,
        Some(Options {
            format: Format::Jpeg,
            ..Default::default()
        }),
    );
    cx.update(|cx| cx.set_global(store));
    assert_quick_scan_height(cx, png, Convert, None, 246.);
    assert_quick_scan_height(cx, png, Convert, Some(Format::Png), 211.);
    assert_quick_scan_height(cx, png, Convert, Some(Format::Webp), 211.);
    let jpeg = dir.path().join("Opaque.jpg");
    fs::write(&jpeg, metadata::tests::sample()).unwrap();
    assert_quick_scan_height(cx, &[jpeg], Convert, None, 211.);
}

#[cfg(debug_assertions)]
#[gpui::test]
fn quick_tools_share_loading_shell_and_condition_delivery(cx: &mut gpui::TestAppContext) {
    let d = tempfile::tempdir().unwrap();
    let mut paths: Vec<_> = super::super::tests::setup(d.path())
        .files
        .into_iter()
        .map(|f| f.path)
        .collect();
    paths.push(d.path().join("More.pdf"));
    fs::copy(&paths[2], &paths[4]).unwrap();
    cx.update(|cx| install(cx, d.path().join("flows.json")));
    for tool in Tool::GROUPS
        .into_iter()
        .flatten()
        .copied()
        .chain([Extract, Markdown])
    {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|window, cx| {
            owner.update(cx, |v, cx| {
                v.shelf.add(&paths);
                for item in &mut v.shelf.items {
                    item.selected = item.path != paths[1];
                }
                v.perform(ShelfAction::Flow(Some(tool)), window, cx);
            })
        });
        let (panel, initial) = w.update(|window, cx| {
            let p = owner.read(cx).panel::<Panel>();
            assert!(p.read(cx).screen == Screen::Scan);
            window.simulate_next_frame(cx);
            (p, window.bounds().size)
        });
        assert!(w.debug_bounds("quick-apply").is_some());
        w.run_until_parked();
        let assert_inset = |w: &mut gpui::VisualTestContext| {
            let body = w.debug_bounds("inline-body").expect("measured quick form");
            let height = panel.read_with(w, |p, cx| p.size(cx).height);
            assert_eq!(height - body.bottom(), px(13.), "{tool:?} bottom inset");
        };
        assert_inset(w);
        panel.read_with(w, |p, cx| {
            assert_eq!(initial.width, px(408.));
            if tool == Optimize {
                // A short translation can use one line in the test font.
                assert!([initial.height, initial.height - px(16.)].contains(&p.size(cx).height));
            } else {
                assert_eq!(p.size(cx), initial);
            }
            assert!(p.valid() && p.is_quick() && p.selected);
            assert_eq!(
                p.step().inputs.len(),
                match tool {
                    Combine | Extract => 3,
                    Merge | Optimize | Searchable | Word | Markdown => 2,
                    _ => 1,
                }
            );
            assert_eq!(
                p.delivery(),
                if tool.uses_results() {
                    job::Delivery::Results(d.path().join("Results"))
                } else {
                    job::Delivery::Beside
                }
            );
        });
        for k in [
            "flow-change",
            "flow-add",
            "flow-save-as",
            "flow-defaults",
            "flow-name",
            "arc-destination",
            "flow-run",
        ] {
            assert!(w.debug_bounds(k).is_none(), "{tool:?} exposed {k}");
        }
        assert_eq!(w.debug_bounds("quick-copy").is_some(), tool.can_update());
        assert!(
            w.debug_bounds(if tool.combined() {
                "quick-order"
            } else {
                "quick-change"
            })
            .is_some()
        );
        panel.update(w, |p, cx| {
            p.set_show(Show::Manager);
            cx.notify()
        });
        w.run_until_parked();
        assert_inset(w);
        assert!(w.debug_bounds("arc-destination").is_some());
        panel.update(w, |p, cx| {
            assert_eq!(p.valid(), !tool.uses_results());
            p.folder = Some(d.path().to_owned());
            assert!(p.valid() && matches!(p.delivery(), job::Delivery::Folder(_)));
            p.copy = false;
            assert_eq!(p.in_place(), tool.can_update());
            cx.notify()
        });
        w.run_until_parked();
        assert_eq!(
            w.debug_bounds("arc-destination").is_none(),
            tool.can_update()
        );
        panel.update(w, |p, _| {
            p.set_show(Show::New);
            assert!(!p.save_row() && !matches!(p.delivery(), job::Delivery::Folder(_)));
        });
    }
}
#[gpui::test]
fn current_shelf_selects_new_pdf_and_keeps_all_inputs(cx: &mut gpui::TestAppContext) {
    let d = tempfile::tempdir().unwrap();
    let paths: Vec<_> = super::super::tests::setup(d.path())
        .files
        .into_iter()
        .map(|f| f.path)
        .collect();
    cx.update(|cx| {
        cx.set_app_identity(crate::platform::APP_ID, "ReadyDrop");
        install(cx, d.path().join("flows.json"));
    });
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&paths);
            v.perform(ShelfAction::Flow(Some(Combine)), w, cx);
        })
    });
    w.run_until_parked();
    w.update(|w, cx| {
        owner
            .read(cx)
            .panel::<Panel>()
            .update(cx, |p, cx| p.start(false, w, cx))
    });
    w.run_until_parked();
    owner.read_with(w, |v, _| {
        assert_eq!(v.shelf.items.len(), paths.len() + 1);
        assert_eq!(v.shelf.selection_count(), 1);
        for path in paths {
            assert!(v.shelf.items.iter().any(|i| i.path == path));
        }
        let result = v.shelf.items.iter().find(|i| i.selected).unwrap();
        assert_eq!(result.path, d.path().join("Results/Document.pdf"));
        assert_eq!(inspect(&fs::read(&result.path).unwrap()), Ok(Kind::Pdf(5)));
    });
    let notices = w.shown_system_notifications();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].tag.as_ref(), Combine.label());
    assert!(!notices[0].body.contains("Document.pdf"));
    assert!(!notices[0].body.contains(d.path().to_str().unwrap()));
}

#[cfg(debug_assertions)]
#[gpui::test]
fn ocr_quick_preview_copy_and_selected_delivery(cx: &mut gpui::TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocr");
    let history = dir.join("history.json");
    let paths = ["en.png", "native.pdf", "en.txt"].map(|s| fixtures.join(s));
    cx.update(|cx| {
        install(cx, dir.join("flows.json"));
        crate::app::recovery::install(cx, history.clone());
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("unchanged".into()));
    });
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&paths);
            v.perform(ShelfAction::Flow(Some(Extract)), w, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    w.update(|_, cx| {
        panel.update(cx, |v, cx| {
            assert_eq!(v.size(cx).width, px(408.));
            assert_eq!(v.step().inputs.len(), 2);
            assert!(v.valid() && !v.save_row());
            v.show = Show::Manager;
            assert!(v.save_row() && v.needs_folder() && !v.valid());
            v.show = Show::New;
            assert!(v.valid() && !v.save_row());
            v.show = Show::Current;
        })
    });
    assert!(w.debug_bounds("quick-order").is_some() && w.debug_bounds("flow-add").is_none());
    form::click(w, "quick-more");
    assert!(w.debug_bounds("ocr-force").is_some());
    form::click(w, "quick-apply");
    let content = w.update(|_, cx| {
        let p = panel.read(cx);
        assert!(p.report.errors.is_empty(), "{:?}", p.report.errors);
        assert!(p.screen == Screen::Done && p.preview.is_some());
        let shelf = &owner.read(cx).shelf;
        assert_eq!(shelf.items.len(), 4);
        assert!(
            paths
                .iter()
                .all(|p| shelf.items.iter().any(|i| i.path == *p))
        );
        assert_eq!(shelf.selection_count(), 1);
        let item = shelf.items.iter().find(|i| i.selected).unwrap();
        assert!(item.available());
        assert_eq!(item.path, dir.join("Results/Extracted Text.txt"));
        let batch = shelf.batch();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].resolve().as_ref(), Some(&item.path));
        let bytes = fs::read_to_string(&item.path).unwrap();
        assert!(bytes.contains("ReadyDrop") && bytes.contains("native PDF"));
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            "unchanged"
        );
        bytes
    });
    form::click(w, "ocr-copy");
    w.update(|_, cx| assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), content));
    w.update(|_, cx| {
        owner.update(cx, |v, cx| {
            crate::app::recovery::snapshot(v, cx).unwrap().detach()
        });
    });
    w.run_until_parked();
    let saved = crate::history::History::load(history).unwrap();
    assert!(saved.open.values().any(|entry| {
        entry
            .paths
            .contains(&dir.join("Results/Extracted Text.txt"))
    }));
}

#[gpui::test]
fn ocr_new_shelf_folder_and_remembered_languages(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("chosen");
    fs::create_dir(&folder).unwrap();
    let store = dir.path().join("flows.json");
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocr/native.pdf");
    cx.update(|cx| {
        Store::open(store.clone())
            .update(|l| l.languages = Some([true, true, true].into()))
            .unwrap();
        install(cx, store);
    });
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(std::slice::from_ref(&file));
            v.perform(ShelfAction::Flow(Some(Extract)), w, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    w.update(|w, cx| {
        panel.update(cx, |v, cx| {
            assert_eq!(v.step().options.ocr.languages, [true; 3].into());
            v.show = Show::Manager;
            v.folder = Some(folder.clone());
            let report = v.job().run(&Progress::default(), &[]);
            assert!(report.errors.is_empty());
            assert_eq!(report.files[0].path.parent(), Some(folder.as_path()));
            v.show = Show::New;
            v.start(false, w, cx);
        })
    });
    w.run_until_parked();
    w.update(|_, cx| {
        let path = &panel.read(cx).report.files[0].path;
        assert_eq!(path, &dir.path().join("Results/Extracted Text.txt"));
        assert_eq!(owner.read(cx).shelf.items.len(), 1);
        assert_eq!(owner.read(cx).shelf.items[0].path, file);
        assert!(
            cx.windows()
                .into_iter()
                .filter_map(|h| h.downcast::<ShelfWindow>())
                .filter_map(|h| h.read(cx).ok())
                .any(|v| v.shelf.items.len() == 1
                    && v.shelf.items[0].selected
                    && v.shelf.items[0].available()
                    && &v.shelf.items[0].path == path)
        );
    });
}

#[gpui::test]
fn ocr_shelf_languages_survive_other_shelves_and_explicit_recipes(cx: &mut gpui::TestAppContext) {
    let en: ocr::models::Languages = [true, false, false].into();
    let fa: ocr::models::Languages = [false, false, true].into();
    let de: ocr::models::Languages = [false, true, false].into();
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("flows.json");
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocr/native.pdf");
    cx.update(|cx| {
        install(cx, store.clone());
        assert_eq!(
            effective_defaults(&Defaults::default(), cx)
                .get(Extract)
                .ocr
                .languages,
            en
        );
    });
    let a = cx.add_window(ShelfWindow::new);
    let b = cx.add_window(ShelfWindow::new);
    let open = |window: gpui::WindowHandle<ShelfWindow>, cx: &mut gpui::TestAppContext| {
        window
            .update(cx, |v, w, cx| {
                if v.shelf.items.is_empty() {
                    v.shelf.add(std::slice::from_ref(&file));
                }
                v.perform(ShelfAction::Flow(Some(Extract)), w, cx);
            })
            .unwrap();
        cx.run_until_parked();
        window.update(cx, |v, _, _| v.panel::<Panel>()).unwrap()
    };
    let mut options = Options::default();
    options.ocr.languages = fa;
    a.update(cx, |v, _, _| v.media.set(Extract, Some(options)))
        .unwrap();
    let first = open(a, cx);
    assert_eq!(
        first.read_with(cx, |v, _| v.step().options.ocr.languages),
        fa
    );
    a.update(cx, |v, w, cx| v.restore_shelf(w, cx)).unwrap();
    options.ocr.languages = de;
    cx.update(|cx| {
        cx.global_mut::<Store>()
            .update(|l| l.defaults.set(Extract, Some(options)))
            .unwrap()
    });
    let recipe = open(b, cx).update(cx, |v, cx| {
        assert_eq!(v.step().options.ocr.languages, de);
        v.toggle_language(0, cx);
        v.toggle_language(1, cx);
        assert_eq!(v.step().options.ocr.languages, en);
        serde_json::to_string(&v.plan.recipe()).unwrap()
    });
    assert_eq!(Store::open(store).library.languages, Some(en));
    open(a, cx).update(cx, |v, cx| {
        assert_eq!(v.step().options.ocr.languages, fa);
        assert_eq!(
            effective_defaults(&Defaults::default(), cx)
                .get(Extract)
                .ocr
                .languages,
            de
        );
        v.plan.load(&serde_json::from_str(&recipe).unwrap());
        assert_eq!(v.step().options.ocr.languages, en);
        assert_eq!(v.defaults(cx).get(Extract).ocr.languages, fa);
    });
}

#[gpui::test]
fn searchable_quick_delivery_and_ocr_defaults(cx: &mut gpui::TestAppContext) {
    pdf_quick_delivery(cx, Searchable);
}

#[gpui::test]
fn editable_word_quick_delivery_and_ocr_defaults(cx: &mut gpui::TestAppContext) {
    pdf_quick_delivery(cx, Word);
}

fn pdf_quick_delivery(cx: &mut gpui::TestAppContext, tool: Tool) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("chosen");
    fs::create_dir(&folder).unwrap();
    let input = dir.path().join("input.pdf");
    let other = dir.path().join("unrelated.png");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocr");
    fs::copy(fixtures.join("scan.pdf"), &input).unwrap();
    fs::copy(fixtures.join("en.png"), &other).unwrap();
    let original = fs::read(&input).unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    for show in [Show::Current, Show::New] {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|w, cx| {
            owner.update(cx, |v, cx| {
                let mut options = Options::default();
                options.ocr.languages = [true, true, false].into();
                v.media.set(Extract, Some(options));
                v.shelf.add(&[input.clone(), other.clone()]);
                v.perform(ShelfAction::Flow(Some(tool)), w, cx);
            })
        });
        w.run_until_parked();
        let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
        assert!(w.debug_bounds("ocr-force").is_none());
        w.update(|w, cx| {
            panel.update(cx, |v, cx| {
                assert_eq!(v.step().options.ocr.languages, [true, true, false].into());
                assert_eq!(v.step().inputs.len(), 1);
                if show == Show::Current {
                    v.show = Show::Manager;
                    v.folder = None;
                    assert!(v.save_row() && !v.valid());
                    v.folder = Some(folder.clone());
                    let report = v.job().run(&Progress::default(), &[]);
                    assert!(report.errors.is_empty());
                    assert_eq!(report.files[0].path.parent(), Some(folder.as_path()));
                }
                v.folder = None;
                v.show = show;
                assert!(v.valid() && !v.save_row() && !v.in_place());
                v.start(false, w, cx);
            })
        });
        w.run_until_parked();
        w.update(|_, cx| {
            let shelf = &owner.read(cx).shelf;
            assert_eq!(shelf.items.len(), 2);
            assert!(shelf.items.iter().any(|i| i.path == other));
            assert_eq!(
                shelf.items.iter().any(|i| i.path == input),
                show == Show::New
            );
            let output = |v: &ShelfWindow| {
                v.shelf.items.iter().any(|i| {
                    i.selected && i.available() && i.path.starts_with(dir.path().join("Results"))
                })
            };
            if show == Show::New {
                assert!(
                    cx.windows()
                        .into_iter()
                        .filter_map(|h| h.downcast::<ShelfWindow>())
                        .filter_map(|h| h.read(cx).ok())
                        .any(|v| v.shelf.items.len() == 1 && output(v))
                );
            } else {
                assert!(output(owner.read(cx)));
            }
        });
        assert_eq!(fs::read(&input).unwrap(), original);
    }
}
#[cfg(debug_assertions)]
#[gpui::test]
fn language_manager_quick_loading_matches_measured_content(cx: &mut gpui::TestAppContext) {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        install(cx, d.path().join("flows.json"));
        install_models(cx, d.path(), true, "en-US");
    });
    let pdf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocr/native.pdf");
    assert_quick_scan_height(
        cx,
        std::slice::from_ref(&pdf),
        Searchable,
        None,
        form::INLINE_CHROME + 4. + 25. + crate::ui::components::selection::HEIGHT + 99. + 10. + 44.,
    );
    assert_quick_scan_height(
        cx,
        &[pdf],
        Word,
        None,
        form::INLINE_CHROME
            + 4.
            + 25.
            + crate::ui::components::selection::HEIGHT
            + 99.
            + 16.
            + 10.
            + 44.,
    );
}

#[cfg(debug_assertions)]
#[gpui::test]
fn markdown_quick_geometry_preview_copy_and_delivery(cx: &mut gpui::TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| install(cx, dir.join("flows.json")));
    let paths = ["Notes.docx", "Table.pdf", "Budget.xlsx"].map(|s| {
        let p = dir.join(s);
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/markdown")
                .join(s),
            &p,
        )
        .unwrap();
        p
    });
    let (word, mixed) = if form::NATIVE_PICKERS {
        (142., 246.)
    } else {
        (151., 255.)
    };
    assert_quick_scan_height(cx, &paths[..1], Markdown, None, word);
    assert_quick_scan_height(cx, &paths[1..], Markdown, None, mixed);
    for show in [Show::Current, Show::New, Show::Manager] {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|w, cx| {
            owner.update(cx, |v, cx| {
                v.collect(&paths, w, cx);
            })
        });
        w.run_until_parked();
        w.update(|w, cx| {
            owner.update(cx, |v, cx| {
                let mut groups = ShelfAction::all_actions(true, false, false, vec![]);
                v.media_types().filter(&mut groups);
                assert!(groups.iter().any(|g| g.title == "md-documents"));
                v.perform(ShelfAction::Flow(Some(Markdown)), w, cx);
            })
        });
        w.run_until_parked();
        let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
        assert!(w.debug_bounds("flow-add").is_none());
        form::click(w, "quick-more");
        w.update(|_, cx| {
            panel.update(cx, |v, cx| {
                assert_eq!(v.size(cx).width, px(408.));
                let key = v
                    .plan
                    .files
                    .iter()
                    .find(|f| !f.sheets.is_empty())
                    .unwrap()
                    .key;
                v.toggle_sheet(key, 0);
                v.toggle_sheet(key, 2);
                assert!(!v.valid());
                v.toggle_sheet(key, 1);
                assert_eq!(v.step().sheets[&key], ["Internal"]);
                v.show = show;
                assert_eq!(v.save_row(), show == Show::Manager);
                if show == Show::Manager {
                    assert!(!v.valid());
                    v.folder = Some(dir.to_owned());
                    let r = v.job().run(&Progress::default(), &[]);
                    assert!(
                        r.errors.is_empty()
                            && r.files.len() == 3
                            && r.files.iter().all(|f| f.path.parent() == Some(dir))
                    );
                }
                assert!(v.valid() && !v.in_place());
                cx.notify();
            })
        });
        w.run_until_parked();
        if show == Show::Manager {
            continue;
        }
        form::click(w, "quick-apply");
        w.run_until_parked();
        let expected = w.update(|_, cx| {
            let p = panel.read(cx);
            assert!(p.report.errors.is_empty(), "{:?}", p.report.errors);
            assert!(p.screen == Screen::Done && p.preview.is_some());
            assert_eq!(p.report.files.len(), 3);
            let budget = p
                .report
                .files
                .iter()
                .find(|f| {
                    f.path
                        .file_stem()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("Budget")
                })
                .unwrap()
                .preview_markdown()
                .unwrap();
            assert!(budget.starts_with("## Internal") && !budget.contains("Orders"));
            let destinations = |s: &ShelfWindow| {
                p.report.files.iter().all(|f| {
                    s.shelf
                        .items
                        .iter()
                        .any(|i| i.selected && i.path == f.path && i.available())
                })
            };
            match show {
                Show::Current => assert!(destinations(owner.read(cx))),
                Show::New => assert!(
                    cx.windows()
                        .into_iter()
                        .filter_map(|h| h.downcast::<ShelfWindow>())
                        .filter_map(|h| h.read(cx).ok())
                        .any(destinations)
                ),
                Show::Manager => {
                    assert!(p.report.files.iter().all(|f| f.path.parent() == Some(dir)))
                }
            }
            p.report.files[0].preview_markdown().unwrap()
        });
        form::click(w, "md-copy");
        w.update(|_, cx| assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), expected));
    }
}

#[gpui::test]
fn markdown_guard_outlives_the_form(cx: &mut gpui::TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        install(cx, temp.path().join("flows.json"));
        crate::updates::install(cx);
    });
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf
                .add(&[Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocr/scan.pdf")]);
            v.perform(ShelfAction::Flow(Some(Markdown)), w, cx)
        })
    });
    w.run_until_parked();
    w.update(|w, cx| {
        let p = owner.read(cx).panel::<Panel>();
        p.update(cx, |v, cx| v.start(false, w, cx));
        owner.update(cx, |v, cx| v.restore_shelf(w, cx));
        drop(p);
        assert_eq!(crate::updates::active_workers(cx), 1);
    });
    w.run_until_parked();
    w.update(|_, cx| assert_eq!(crate::updates::active_workers(cx), 0));
    assert!(!temp.path().join("Results/scan.md").exists());
}

#[cfg(debug_assertions)]
#[gpui::test]
fn markdown_rebind_workbook_slot(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["A.xlsx", "B.xlsx"].map(|s| {
        let p = dir.path().join(s);
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/markdown/Budget.xlsx"),
            &p,
        )
        .unwrap();
        p
    });
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&paths);
            v.perform(ShelfAction::Flow(Some(Markdown)), w, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    w.update(|_, cx| {
        panel.update(cx, |v, cx| {
            v.mode = Mode::Flow;
            v.dir = dir.path().to_owned();
            let k = v.plan.files[0].key;
            v.step_mut().inputs = vec![k];
            v.step_mut().sheets.insert(k, vec!["Totals".into()]);
            let saved = serde_json::to_string(&v.plan.recipe()).unwrap();
            v.load_recipe(&serde_json::from_str(&saved).unwrap());
            assert!(matches!(v.step().inputs[0], Input::Slot(None, _)));
            v.go(Screen::Pick, cx)
        })
    });
    w.run_until_parked();
    form::click(w, "choose-input-0");
    w.update(|_, cx| {
        let v = panel.read(cx);
        assert_eq!(v.step().inputs, [v.plan.files[0].key]);
        let result = v.job().run(&Progress::default(), &[]);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.files.len(), 1);
        let text = result.files[0].preview_markdown().unwrap();
        println!("rebound workbook\n{text}");
        assert!(text.starts_with("## Totals") && !text.contains("Orders"));
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
fn quick_optimize_reports_each_size_and_no_gain(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = super::super::tests::setup(dir.path()).files[2].path.clone();
    let mut optimized = fs::read(&path).unwrap();
    for _ in 0..3 {
        optimized = super::super::pdf::optimize(&optimized).unwrap();
    }
    fs::write(&path, &optimized).unwrap();
    let mut padded = optimized.clone();
    padded.extend(vec![b' '; 16384]);
    let other = dir.path().join("Ü فارسی.pdf");
    fs::write(&other, &padded).unwrap();
    let form = dir.path().join("Form.pdf");
    let locked = dir.path().join("Locked.pdf");
    fs::write(&form, include_bytes!("../../../tests/ocr/form.pdf")).unwrap();
    fs::write(&locked, include_bytes!("../../../tests/ocr/locked.pdf")).unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[path.clone(), other.clone(), form, locked]);
            v.perform(ShelfAction::Flow(Some(Optimize)), w, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    panel.update(w, |p, cx| {
        p.set_show(Show::New);
        p.copy = true;
        cx.notify();
    });
    w.run_until_parked();
    form::click(w, "quick-apply");
    panel.read_with(w, |p, _| {
        assert!(p.report.errors.is_empty());
        assert!(p.screen == Screen::Done);
        let skipped = p
            .scan_errors()
            .map(|(_, reason)| reason)
            .collect::<Vec<_>>();
        assert!(skipped.contains(&"flow-form") && skipped.contains(&"flow-locked"));
        assert_eq!(p.report.files.len(), 2);
        for f in &p.report.files {
            assert_eq!(f.after, fs::metadata(&f.path).unwrap().len());
            assert!(f.after <= f.before);
            assert_eq!(f.unchanged, f.before == f.after);
        }
        assert_eq!(p.report.files.iter().filter(|f| f.unchanged).count(), 1);
        assert!(p.result_text(&p.report).contains(&tr("flow-no-win")));
    });
    for card in ["file-size-result-0", "file-size-result-1"] {
        assert!(w.debug_bounds(card).is_some());
    }
    assert_eq!(fs::read(path).unwrap(), optimized);
    assert_eq!(fs::read(other).unwrap(), padded);
}
