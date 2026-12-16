use super::*;
use crate::ShelfAction;
use std::fs;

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
            assert!(v.quick_resize() && v.copy && v.show == Show::Current);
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
            let pdf = v.plan.files[2].key;
            v.step_mut().inputs.push(pdf);
            v.fields[4] = "Book".to_string().into();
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
        assert!(p.quick_resize() && !p.copy && p.show == Show::New);
        assert!(p.step().options.axis == Axis::Width);
        assert_eq!(p.step().inputs.len(), 1);
        assert_eq!(p.step().options.limit, 1280);
        assert!(matches!(
            p.job().destination,
            job::Destination::QuickResize { copy: false }
        ));
    });
    form::click(w, "quick-add");
    form::click(w, "flow-images");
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
            assert!(!v.quick_resize());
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
            assert!(p.quick_resize() && p.screen == Screen::Scan && !p.valid());
            assert!(p.plan.steps.is_empty() && p.plan.files.is_empty());
            let size = p.size(cx);
            assert_eq!(size, gpui::size(px(440.), px(356.)));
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
            assert!(p.quick_resize() && p.screen == Screen::Edit && p.valid());
            assert_eq!(p.size(cx), initial);
            assert_eq!(owner.read(cx).action_panel.is_none(), close);
            assert_eq!(window.bounds().size, expected);
        });
    }
}
