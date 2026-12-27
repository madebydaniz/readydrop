use super::*;
mod setup;
#[gpui::test]
fn redaction_quick_uses_selection_review_delivery_and_snapshot(cx: &mut gpui::TestAppContext) {
    use std::fs;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let input = dir.join("Review.md");
    let other = dir.join("Other.md");
    fs::write(&input, "one@example.org\npassword: demo\n").unwrap();
    fs::write(&other, "two@example.org").unwrap();
    cx.update(|cx| install(cx, dir.join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[input.clone(), other.clone()]);
            v.shelf.items[0].selected = true;
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    w.simulate_keystrokes("tab");
    w.run_until_parked();
    assert!(panel.read_with(w, |v, _| v.field == Some(Field::Search)));
    form::click(w, "bulk-clear");
    form::click(w, "red-email");
    w.update(|_, cx| {
        cx.global_mut::<Store>()
            .update(|l| {
                l.privacy.enabled = [false; 7];
                l.privacy.marker = "[MASK]".into()
            })
            .unwrap()
    });
    w.run_until_parked();
    form::click(w, "red-scan");
    let host = panel.read_with(w, |p, _| p.host.unwrap());
    let w = &mut gpui::VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    panel.read_with(w, |v, _| {
        let batch = v.batch.as_ref().unwrap();
        assert_eq!(batch.files.len(), 1);
        assert_eq!(v.document().unwrap().selected(), 1);
        assert!(!batch.can_apply());
        assert_eq!(
            labels::ReviewSummary::new(batch, false).blocked,
            Some("red-check-files")
        );
    });
    w.update(|_, cx| {
        cx.global_mut::<Store>()
            .update(|l| l.privacy = Default::default())
            .unwrap()
    });
    w.run_until_parked();
    form::click(w, "red-confirm");
    form::click(w, "red-batch");
    w.update(|_, cx| {
        let shelf = &owner.read(cx).shelf;
        assert_eq!(shelf.items.len(), 2);
        let output = shelf.items.iter().find(|i| i.selected).unwrap();
        assert_eq!(
            fs::read_to_string(&output.path).unwrap(),
            "[MASK]\npassword: demo\n"
        );
        assert_eq!(
            fs::read_to_string(input).unwrap(),
            "one@example.org\npassword: demo\n"
        );
        assert!(shelf.items.iter().any(|i| i.path == other));
    });
}
#[gpui::test]
fn redaction_draw_move_delete_zoom_and_publish_new_shelf(cx: &mut gpui::TestAppContext) {
    use gpui::{MouseButton, point};
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("Source.png");
    let bytes = include_bytes!("../../../../tests/ocr/en.png");
    std::fs::write(&path, bytes).unwrap();
    cx.update(|cx| {
        install(cx, d.path().join("flows.json"));
        cx.set_global(crate::content::Store::new(d.path()));
    });
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|win, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(std::slice::from_ref(&path));
            v.perform(crate::ShelfAction::Redact, win, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    form::click(w, "bulk-clear");
    panel.update(w, |p, cx| {
        p.show = Show::Manager;
        assert!(!p.ready());
        p.show = Show::New;
        cx.notify();
    });
    form::click(w, "red-scan");
    let host = panel.read_with(w, |p, _| p.host.unwrap());
    let w = &mut gpui::VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    for zoom in [1, 2, 4] {
        form::click(
            w,
            match zoom {
                1 => "@100%",
                2 => "@200%",
                _ => "@400%",
            },
        );
        w.run_until_parked();
        let bounds = w.debug_bounds("region-editor").unwrap();
        let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
        for (a, b) in [((45., 24.), (90., 40.)), ((60., 30.), (83., 33.))] {
            w.simulate_mouse_down(at(a.0, a.1), MouseButton::Left, Default::default());
            w.simulate_mouse_move(at(b.0, b.1), MouseButton::Left, Default::default());
            w.simulate_mouse_up(at(b.0, b.1), MouseButton::Left, Default::default());
            w.run_until_parked();
        }
        let rect = panel.read_with(w, |p, _| {
            let doc = p.document().unwrap();
            assert_eq!(doc.hits.len(), 1);
            doc.hits[0].boxes[0]
        });
        eprintln!("zoom {zoom}x manual rectangle {rect:?}");
        assert!((rect[0] as i32 * zoom - 68).abs() < 6);
        if zoom != 4 {
            form::click(w, "red-delete");
            assert!(panel.read_with(w, |p, _| p.document().unwrap().hits.is_empty()));
        }
    }
    form::click(w, "red-after");
    form::click(w, "red-confirm");
    form::click(w, "red-batch");
    cx.update(|cx| {
        let shelves: Vec<_> = cx
            .windows()
            .into_iter()
            .filter_map(|h| h.downcast::<ShelfWindow>())
            .filter_map(|h| h.read(cx).ok())
            .collect();
        assert_eq!(shelves.len(), 2);
        let target = shelves
            .iter()
            .find(|s| s.history_id != owner.read(cx).history_id)
            .unwrap();
        assert_eq!(target.shelf.selection_count(), 1);
        let output = &target.shelf.items[0].path;
        assert!(output.exists());
        let img = image::open(output).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(20, 9).0, [0, 0, 0, 255]);
        assert_eq!(&std::fs::read(path).unwrap()[..], bytes);
    })
}
#[gpui::test]
fn redaction_occurrences_and_views_survive_navigation(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("notes.md");
    let quiet = dir.path().join("quiet.md");
    let source = format!(
        "---\r\nemail: qa@example.org\r\n---\n{}[qa@example.org](https://example.org/qa@example.org)\n",
        "می‌روم ۱۲\n".repeat(300)
    );
    std::fs::write(&notes, &source).unwrap();
    std::fs::write(&quiet, "No findings").unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[notes, quiet]);
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    form::click(w, "red-scan");
    let host = panel.read_with(w, |p, _| p.host.unwrap());
    let w = &mut gpui::VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    w.simulate_keystrokes("tab");
    w.run_until_parked();
    assert!(panel.read_with(w, |p, _| p.field == Some(Field::AddMatches)));
    form::click(w, "match-2");
    let text = panel.read_with(w, |p, _| p.locations[0].text.clone().unwrap());
    let idx = source.rfind("qa@example.org").unwrap();
    text.read_with(w, |t, _| {
        let (s, page, range) = t.source_state();
        assert_eq!(s, source);
        assert!(page > 0);
        assert_eq!(range, Some(idx..idx + 14));
    });
    form::click(w, "check-match-1");
    panel.read_with(w, |v, _| {
        assert_eq!(v.document().unwrap().selected(), 2);
        assert_eq!(v.locations[0].active, Some(2));
        assert_eq!(v.locations[0].text.as_ref(), Some(&text));
    });
    form::click(w, "red-after");
    text.read_with(w, |t, _| {
        assert_eq!(t.source_state().0.matches("qa@example.org").count(), 1)
    });
    form::click(w, "bulk-clear");
    text.read_with(w, |t, _| assert_eq!(t.source_state().0, source));
    form::click(w, "check-match-0");
    form::click(w, "red-confirm");
    panel.read_with(w, |v, _| {
        assert_eq!(v.active, 1);
        assert!(v.document().unwrap().hits.is_empty());
    });
    form::click(w, "red-prev");
    for (q, retained, note) in [
        ("", "", None),
        ("not present", "not present", Some("red-not-found")),
        ("qa@example.org", "", Some("red-duplicate")),
    ] {
        panel.update(w, |p, cx| {
            p.query = q.to_string().into();
            cx.notify()
        });
        form::click(w, "red-find");
        panel.read_with(w, |v, _| {
            assert_eq!(&*v.query, retained);
            assert_eq!(v.note, note);
            assert!(v.after && v.document().unwrap().reviewed);
            assert_eq!(v.document().unwrap().selected(), 1);
        });
    }
    form::click(w, "check-match-1");
    assert!(!panel.read_with(w, |v, _| v.document().unwrap().reviewed));
    form::click(w, "red-add-file");
    w.simulate_input("https");
    w.simulate_keystrokes("enter");
    w.run_until_parked();
    panel.read_with(w, |v, _| {
        assert_eq!(v.document().unwrap().hits.len(), 4);
        assert!(v.query.is_empty() && v.note.is_none());
    });
    form::click(w, "red-close");
    assert!(panel.read_with(w, |p, _| p.host.is_none() && p.page == Page::Setup));
}
#[gpui::test]
fn redaction_full_resolution_only_for_the_active_zoomed_image(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.png");
    image::RgbaImage::new(1200, 128).save(&path).unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[path]);
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    form::click(w, "bulk-clear");
    form::click(w, "red-scan");
    let host = panel.read_with(w, |v, _| v.host.unwrap());
    let w = &mut gpui::VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    form::click(w, "@100%");
    panel.read_with(w, |p, _| {
        assert!(p.note.is_none() && p.detail.is_none());
        let img = p.image.as_ref().unwrap();
        assert_eq!(img.position.zoom, 1);
        assert!(!img.needs_detail());
    })
}
#[gpui::test]
fn edit_individual_ocr_boxes_and_manual_regions(cx: &mut gpui::TestAppContext) {
    use gpui::{MouseButton, point};
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("card.png");
    image::RgbaImage::new(280, 160).save(&path).unwrap();
    cx.update(|cx| install(cx, d.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[path]);
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    form::click(w, "bulk-clear");
    form::click(w, "red-scan");
    let host = panel.read_with(w, |v, _| v.host.unwrap());
    let w = &mut gpui::VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    form::click(w, "@100%");
    panel.update(w, |p, cx| {
        let doc = p.batch.as_mut().unwrap().files[0].pages[0]
            .as_mut()
            .unwrap();
        doc.text = "sample label".to_string();
        doc.hits.push(redact::Finding {
            category: 0,
            range: 0..12,
            boxes: vec![[20, 20, 60, 44], [70, 20, 110, 44]],
            selected: true,
        });
        doc.reviewed = true;
        cx.notify();
    });
    w.run_until_parked();
    let drag = |w: &mut gpui::VisualTestContext, from: (f32, f32), to: (f32, f32)| {
        let bounds = w.debug_bounds("region-editor").unwrap();
        let at = |(x, y)| bounds.origin + point(px(x), px(y));
        w.simulate_mouse_down(at(from), MouseButton::Left, Default::default());
        w.simulate_mouse_move(at(to), MouseButton::Left, Default::default());
        w.simulate_mouse_up(at(to), MouseButton::Left, Default::default());
        w.run_until_parked();
    };
    drag(w, (85., 30.), (85., 30.));
    assert!(panel.read_with(w, |v, _| v.document().unwrap().reviewed));
    drag(w, (110., 44.), (135., 58.));
    drag(w, (90., 40.), (99., 46.));
    panel.read_with(w, |p, _| {
        let doc = p.document().unwrap();
        assert!(!doc.reviewed);
        assert_eq!(doc.hits[0].boxes, [[20, 20, 60, 44], [79, 26, 144, 64]]);
    });
    w.simulate_keystrokes("backspace");
    w.run_until_parked();
    panel.read_with(w, |p, _| {
        assert_eq!(p.document().unwrap().hits[0].boxes, [[20, 20, 60, 44]])
    });
    form::click(w, "match-0");
    form::click(w, "red-delete");
    drag(w, (80., 80.), (140., 120.));
    drag(w, (80., 80.), (52., 70.));
    form::click(w, "red-after");
    w.simulate_keystrokes("backspace");
    w.run_until_parked();
    panel.read_with(w, |p, _| {
        let doc = p.document().unwrap();
        assert_eq!(doc.hits.len(), 1);
        assert_eq!(doc.hits[0].category, MANUAL);
        assert_eq!(doc.hits[0].boxes, [[52, 70, 140, 120]]);
    });
}

#[gpui::test]
fn redaction_later_page_keeps_first_page_edits_and_zoom(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let files = ["a.png", "b.png"].map(|name| dir.path().join(name));
    image::RgbaImage::new(300, 200).save(&files[0]).unwrap();
    image::RgbaImage::new(200, 300).save(&files[1]).unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&files);
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    // Deliver preview and scan events separately, including one for an inactive page.
    let mut pages = vec![];
    w.update(|w, cx| {
        panel.update(cx, |v, cx| {
            let batch = Batch::new(
                v.sources.clone(),
                redact::Preferences {
                    enabled: [false; 7],
                    ..Default::default()
                },
                Default::default(),
                String::new(),
                dir.path().to_owned(),
                job::Delivery::Results(dir.path().to_owned()),
            );
            batch
                .scanner(None)
                .run(&Progress::default(), Ok(None), |_, item| {
                    pages.push(preview_frame(item))
                });
            v.batch = Some(batch);
            v.locations.resize_with(2, FileView::default);
            v.task = Some(cx.spawn(async |_, _| std::future::pending().await));
            v.begin_review(0, w, cx);
        })
    });
    w.run_until_parked();
    let host = panel.read_with(w, |v, _| v.host.unwrap());
    let w = &mut gpui::VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    let bounds = |w: &mut gpui::VisualTestContext| {
        [
            "red-preview-pane",
            "red-preview-area",
            "red-findings-pane",
            "red-fit",
            "red-batch",
        ]
        .map(|id| w.debug_bounds(id).unwrap_or_else(|| panic!("missing {id}")))
    };
    let initial = bounds(w);
    let loaders = |w: &mut gpui::VisualTestContext| {
        ["red-preview-busy", "red-findings-busy"].map(|id| w.debug_bounds(id).is_some())
    };
    assert_eq!(loaders(w), [true, true]);
    form::click(w, "red-confirm");
    panel.read_with(w, |v, _| assert_eq!(v.active, 0));
    form::click(w, "red-next");
    assert_eq!(bounds(w), initial);
    assert_eq!(loaders(w), [true, true]);
    panel.update(w, |v, cx| v.scanned(0, pages.remove(0), cx));
    w.run_until_parked();
    assert_eq!(loaders(w), [true, true]);
    form::click(w, "red-prev");
    assert_eq!(bounds(w), initial);
    assert_eq!(loaders(w), [false, true]);
    w.update(|win, cx| win.simulate_next_frame(cx));
    w.run_until_parked();
    let first = w.debug_bounds("region-pending").unwrap();
    assert!(w.debug_bounds("region-editor").is_none());
    form::click(w, "@200%");
    form::click(w, "red-after");
    assert_eq!(first, w.debug_bounds("region-pending").unwrap());
    panel.read_with(w, |v, _| assert!(!v.after));
    panel.update(w, |v, cx| {
        v.scanned(0, pages.remove(0), cx);
        v.scanned(1, pages.remove(0), cx);
    });
    w.run_until_parked();
    assert_eq!(bounds(w), initial);
    assert_eq!(loaders(w), [false, false]);
    assert_eq!(first, w.debug_bounds("region-editor").unwrap());
    form::click(w, "@100%");
    let origin = w.debug_bounds("region-editor").unwrap().origin;
    w.simulate_mouse_down(
        origin + gpui::point(px(10.), px(10.)),
        gpui::MouseButton::Left,
        Default::default(),
    );
    w.simulate_mouse_move(
        origin + gpui::point(px(90.), px(50.)),
        gpui::MouseButton::Left,
        Default::default(),
    );
    w.simulate_mouse_up(
        origin + gpui::point(px(90.), px(50.)),
        gpui::MouseButton::Left,
        Default::default(),
    );
    w.run_until_parked();
    form::click(w, "red-next");
    let last = w.debug_bounds("region-pending").unwrap();
    assert_eq!(bounds(w), initial);
    assert_eq!(loaders(w), [false, true]);
    assert!(last.size.height > last.size.width);
    assert!(w.debug_bounds("region-editor").is_none());
    form::click(w, "red-prev");
    w.update(|_, cx| {
        panel.update(cx, |v, cx| {
            assert!(v.task.is_some());
            assert_eq!(v.document().unwrap().selected(), 1);
            assert!(v.batch.as_ref().unwrap().files[1].pages[0].is_none());
            v.scanned(1, pages.remove(0), cx);
            v.task = None;
            assert_eq!(v.active, 0);
            assert_eq!(v.image.as_ref().unwrap().position.zoom, 1);
            assert!(!v.batch.as_ref().unwrap().can_apply());
        })
    });
    form::click(w, "red-next");
    assert_eq!(last, w.debug_bounds("region-editor").unwrap());
    assert_eq!(bounds(w), initial);
    assert_eq!(loaders(w), [false, false]);
    panel.read_with(w, |v, _| assert_eq!(v.document().unwrap().selected(), 0));
    form::click(w, "red-prev");
    panel.read_with(w, |v, _| {
        assert_eq!(v.document().unwrap().selected(), 1);
        assert_eq!(v.image.as_ref().unwrap().position.zoom, 1);
    });
}

#[gpui::test]
fn redaction_fit_on_first_visit_does_not_need_pointer_input(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let files = ["portrait.png", "landscape.png"].map(|name| dir.path().join(name));
    image::RgbaImage::new(160, 320).save(&files[0]).unwrap();
    image::RgbaImage::new(320, 160).save(&files[1]).unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&files);
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    form::click(w, "bulk-clear");
    form::click(w, "red-scan");
    let host = panel.read_with(w, |v, _| v.host.unwrap());
    let w = &mut gpui::VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    w.update(|win, cx| win.simulate_next_frame(cx));
    w.run_until_parked();
    let portrait = w.debug_bounds("region-editor").unwrap().size;
    assert!(
        portrait.width > px(10.) && portrait.height > portrait.width,
        "{portrait:?}"
    );
    panel.update(w, |v, cx| v.visit(1, cx));
    w.run_until_parked();
    let landscape = w.debug_bounds("region-editor").unwrap().size;
    assert!(
        landscape.height > px(10.) && landscape.width > landscape.height,
        "{landscape:?}"
    );
    panel.update(w, |v, cx| v.visit(0, cx));
    w.run_until_parked();
    assert_eq!(w.debug_bounds("region-editor").unwrap().size, portrait);
}
#[gpui::test]
fn redaction_pdf_quick_review_and_delivery(cx: &mut gpui::TestAppContext) {
    use crate::shelf::window::RevealRequests;
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let pdf = dir.join("Studio.pdf");
    let source = include_bytes!("../../../../tests/ocr/redaction.pdf");
    std::fs::write(&pdf, source).unwrap();
    let excluded = dir.join("Other.pdf");
    std::fs::write(&excluded, b"broken").unwrap();
    cx.update(|cx| {
        install(cx, dir.join("flows.json"));
        cx.set_global(RevealRequests::default());
        cx.set_global(crate::content::Store::new(dir));
    });
    for show in [Show::Current, Show::New, Show::Manager] {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|w, cx| {
            owner.update(cx, |v, cx| {
                v.shelf.add(&[pdf.clone(), excluded.clone()]);
                v.shelf.items[0].selected = true;
                v.perform(crate::ShelfAction::Redact, w, cx)
            })
        });
        w.run_until_parked();
        let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
        form::click(w, "bulk-clear");
        panel.update(w, |p, cx| {
            assert!(p.has_pdf && p.sources.len() == 1);
            p.show = show;
            if show == Show::Manager {
                assert!(!p.ready());
                p.folder = Some(dir.to_owned());
            }
            cx.notify()
        });
        w.run_until_parked();
        form::click(w, "red-scan");
        let host = panel.read_with(w, |p, _| p.host.unwrap());
        let w = &mut gpui::VisualTestContext::from_window(*host, cx);
        w.run_until_parked();
        let get_page =
            |w: &mut gpui::VisualTestContext| panel.read_with(w, |v, _| v.locations[0].page);
        assert_eq!(get_page(w), 0);
        assert!(w.debug_bounds("red-pdf-summary").is_some());
        form::click(w, "red-page-next");
        assert_eq!(get_page(w), 1);
        let bounds = w.debug_bounds("region-editor").unwrap();
        let at = |x, y| bounds.origin + gpui::point(px(x), px(y));
        w.simulate_mouse_down(at(30., 40.), gpui::MouseButton::Left, Default::default());
        w.simulate_mouse_move(at(90., 65.), gpui::MouseButton::Left, Default::default());
        w.simulate_mouse_up(at(90., 65.), gpui::MouseButton::Left, Default::default());
        w.run_until_parked();
        assert_eq!(
            panel.read_with(w, |p, _| p.document().unwrap().selected()),
            1
        );
        let actions = |w: &mut gpui::VisualTestContext| {
            ["red-confirm-page", "red-batch"].map(|key| w.debug_bounds(key).unwrap())
        };
        let initial = actions(w);
        assert!(w.debug_bounds("red-confirm").is_none());
        for n in [1, 2, 3, 0] {
            assert_eq!(get_page(w), n);
            panel.read_with(w, |v, _| {
                let summary = labels::ReviewSummary::new(v.batch.as_ref().unwrap(), false);
                assert_eq!(
                    (summary.ready, summary.blocked),
                    (0, Some("red-check-pages"))
                );
            });
            assert_eq!(initial, actions(w));
            form::click(w, "red-confirm-page");
        }
        panel.read_with(w, |v, _| {
            let summary = labels::ReviewSummary::new(v.batch.as_ref().unwrap(), false);
            assert_eq!((summary.ready, summary.blocked), (1, None));
        });
        assert_eq!(initial, actions(w));
        form::click(w, "red-batch");
        w.update(|_, cx| {
            let p = panel.read(cx);
            let f = &p.batch.as_ref().unwrap().files[0];
            assert_eq!(f.error, None);
            let file = &f.output.as_ref().unwrap().0;
            assert_eq!(pdf::raster::count(&std::fs::read(file).unwrap()), Ok(4));
            assert_eq!(std::fs::read(&pdf).unwrap(), source);
            assert_delivery(cx, &owner, show, dir, &excluded, file);
        });
    }
}

#[gpui::test]
fn redaction_pdf_background_page_keeps_active_view_and_decisions(cx: &mut gpui::TestAppContext) {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Studio.pdf");
    std::fs::copy("tests/ocr/redaction.pdf", &path).unwrap();
    let md = dir.path().join("notes.md");
    std::fs::write(&md, "note").unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[path, md]);
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    let mut events = std::collections::VecDeque::new();
    w.update(|w, cx| {
        panel.update(cx, |v, cx| {
            let batch = Batch::new(
                v.sources.clone(),
                Default::default(),
                Default::default(),
                String::new(),
                dir.path().to_owned(),
                job::Delivery::Results(dir.path().to_owned()),
            );
            batch
                .scanner(None)
                .run(&Progress::default(), Ok(None), |i, e| {
                    events.push_back((i, preview_frame(e)))
                });
            v.batch = Some(batch);
            v.locations.resize_with(2, FileView::default);
            v.task = Some(cx.spawn(async |_, _| std::future::pending().await));
            v.begin_review(0, w, cx)
        })
    });
    w.run_until_parked();
    let host = panel.read_with(w, |p, _| p.host.unwrap());
    let w = &mut gpui::VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    let bounds = |w: &mut gpui::VisualTestContext| {
        [
            "red-preview-pane",
            "red-preview-area",
            "red-findings-pane",
            "red-batch",
        ]
        .map(|id| w.debug_bounds(id).unwrap())
    };
    let before = bounds(w);
    let mut deliver = |w: &mut gpui::VisualTestContext| {
        let (i, e) = events.pop_front().unwrap();
        panel.update(w, |v, cx| v.scanned(i, e, cx));
        w.run_until_parked();
    };
    for _ in 0..3 {
        deliver(w);
        assert_eq!(bounds(w), before)
    }
    form::click(w, "match-0");
    form::click(w, "check-match-1");
    form::click(w, "@200%");
    form::click(w, "red-confirm-page");
    assert!(w.debug_bounds("red-preview-busy").is_some());
    deliver(w);
    assert!(
        w.debug_bounds("red-preview-busy").is_none()
            && w.debug_bounds("red-findings-busy").is_some()
    );
    form::click(w, "red-page-prev");
    deliver(w);
    assert_eq!(before, bounds(w));
    w.simulate_resize(gpui::size(px(950.), px(670.)));
    w.run_until_parked();
    let resized = bounds(w);
    form::click(w, "red-drag");
    assert!(w.debug_bounds("help-details").is_some());
    assert_eq!(bounds(w), resized);
    form::click(w, "red-drag");
    assert!(w.debug_bounds("help-details").is_none());
    form::click(w, "red-next");
    form::click(w, "red-prev");
    assert_eq!(bounds(w), resized);
    panel.read_with(w, |v, _| {
        assert_eq!(v.active, 0);
        assert_eq!(v.locations[0].page, 0);
        assert_eq!(v.locations[0].active, Some(0));
        assert_eq!(v.image.as_ref().unwrap().position.zoom, 2);
        let doc = v.document().unwrap();
        assert!(doc.reviewed && !doc.hits[1].selected);
        assert!(
            !v.batch.as_ref().unwrap().files[0].pages[1]
                .as_ref()
                .unwrap()
                .reviewed
        );
    });

    w.simulate_resize(gpui::size(px(490.), px(420.)));
    w.run_until_parked();
    assert!(w.debug_bounds("red-findings-pane").is_none());
    let footer = w.debug_bounds("red-batch").unwrap();
    let area = w.debug_bounds("red-preview-area").unwrap();
    assert!(area.size.height > px(100.));
    assert!(w.debug_bounds("red-page-next").unwrap().bottom() <= area.top());
    assert!(footer.right() <= px(490.) && footer.bottom() <= px(420.));
    form::click(w, "red-list-button");
    assert!(w.debug_bounds("red-add-page").is_some());
    assert_eq!(w.debug_bounds("red-batch").unwrap(), footer);
    let list = w.debug_bounds("red-findings-pane").unwrap();
    for key in ["bulk-select", "bulk-clear", "red-find", "match-0"] {
        let control = w.debug_bounds(key).unwrap();
        assert!(control.left() >= list.left() && control.right() <= list.right());
        assert!(control.bottom() <= list.bottom());
    }
    form::click(w, "red-preview");
    assert_eq!(w.debug_bounds("red-preview-area").unwrap(), area);
    panel.read_with(w, |v, _| {
        assert_eq!(v.document().unwrap().selected(), 1);
        assert_eq!(
            labels::ReviewSummary::new(v.batch.as_ref().unwrap(), true).blocked,
            Some("red-wait-scan")
        );
    });
    form::click(w, "red-list-button");
    form::click(w, "red-add-page");
    w.simulate_input("copy");
    form::click(w, "red-find");
    panel.read_with(w, |v, _| {
        let doc = v.document().unwrap();
        assert_eq!((doc.hits.len(), doc.selected()), (4, 3));
        assert!(v.query.is_empty() && v.note.is_none());
    });
    form::click(w, "red-list-button");
    form::click(w, "red-add-page");
    w.simulate_input("absent phrase");
    form::click(w, "red-find");
    panel.read_with(w, |v, _| assert_eq!(v.note, Some("red-not-found")));
    let warning = w.debug_bounds("red-pdf-summary").unwrap();
    assert!(warning.left() >= px(0.) && warning.right() <= px(490.));
    form::click(w, "red-preview");
    assert_eq!(w.debug_bounds("red-batch").unwrap(), footer);
    assert_eq!(w.debug_bounds("red-preview-area").unwrap(), area);
}

fn assert_delivery(
    cx: &App,
    owner: &gpui::Entity<ShelfWindow>,
    show: Show,
    dir: &std::path::Path,
    excluded: &std::path::Path,
    file: &PathBuf,
) {
    use crate::shelf::window::RevealRequests;
    let shelf = &owner.read(cx).shelf;
    assert!(shelf.items.iter().any(|i| i.path == excluded));
    let requests = &cx.global::<RevealRequests>().0;
    assert_eq!(requests.len(), usize::from(show == Show::Manager));
    match show {
        Show::Manager => {
            assert_eq!(file.parent(), Some(dir));
            assert_eq!(requests.as_slice(), std::slice::from_ref(file));
        }
        Show::Current => assert!(shelf.items.iter().any(|i| i.path == *file && i.selected)),
        Show::New => assert!(
            cx.windows()
                .into_iter()
                .filter_map(|h| h.downcast::<ShelfWindow>())
                .filter_map(|h| h.read(cx).ok())
                .any(|v| v.history_id != owner.read(cx).history_id
                    && v.shelf.items.iter().any(|i| i.path == *file && i.selected))
        ),
    }
}

#[gpui::test]
fn redaction_docx_quick_review_and_delivery(cx: &mut gpui::TestAppContext) {
    use crate::shelf::window::RevealRequests;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let input = dir.join("Letter.docx");
    let source = include_bytes!("../../../../tests/redaction/Letter.docx");
    let excluded = dir.join("Other.docx");
    std::fs::write(&input, source).unwrap();
    std::fs::write(&excluded, b"broken").unwrap();
    cx.update(|cx| {
        install(cx, dir.join("flows.json"));
        cx.set_global(RevealRequests::default());
        cx.set_global(crate::content::Store::new(dir));
    });
    for show in [Show::Current, Show::New, Show::Manager] {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|w, cx| {
            owner.update(cx, |v, cx| {
                v.shelf.add(&[input.clone(), excluded.clone()]);
                v.shelf.items[0].selected = true;
                v.perform(crate::ShelfAction::Redact, w, cx)
            })
        });
        w.run_until_parked();
        let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
        form::click(w, "bulk-clear");
        form::click(w, "red-email");
        w.update(|_, cx| {
            cx.global_mut::<Store>()
                .update(|l| {
                    l.privacy.enabled = [false; 7];
                    l.privacy.marker = "[MASK]".into()
                })
                .unwrap();
            panel.update(cx, |p, cx| {
                assert!(p.has_word && !p.has_pdf && p.sources.len() == 1);
                p.show = show;
                if show == Show::Manager {
                    p.folder = Some(dir.to_owned());
                }
                cx.notify()
            });
        });
        w.run_until_parked();
        form::click(w, "red-scan");
        let host = panel.read_with(w, |p, _| p.host.unwrap());
        let w = &mut gpui::VisualTestContext::from_window(*host, cx);
        w.run_until_parked();
        assert!(w.debug_bounds("red-word-add").is_some());
        assert!(w.debug_bounds("red-page-next").is_none());
        assert!(w.debug_bounds("red-confirm-page").is_none());
        let text = panel.read_with(w, |p, _| p.locations[0].text.clone().unwrap());
        assert!(panel.read_with(w, |v, _| v.locations[0].active.is_none()));
        assert!(
            w.debug_bounds("source-row-18").is_some(),
            "highlight the email after Studio brief and To before locating it"
        );
        form::click(w, "match-0");
        text.read_with(w, |t, _| {
            let (s, _, range) = t.source_state();
            assert_eq!(&s[range.unwrap()], "team@example.org");
        });
        form::click(w, "bulk-clear");
        assert_eq!(
            panel.read_with(w, |v, _| v.document().unwrap().selected()),
            0
        );
        form::click(w, "red-confirm");
        for (phrase, retained, reviewed, selected) in [
            ("absent", "absent", true, 0),
            ("team@example.org", "", true, 0),
            ("Approval", "", false, 1),
        ] {
            panel.update(w, |v, cx| {
                v.query = phrase.to_owned().into();
                cx.notify()
            });
            form::click(w, "red-find");
            panel.read_with(w, |v, _| {
                let d = v.document().unwrap();
                assert_eq!(
                    (&*v.query, d.reviewed, d.selected()),
                    (retained, reviewed, selected)
                );
                assert!(!d.hits[0].selected);
            });
        }
        let area = w.debug_bounds("source-row-0").unwrap();
        let pos = |x| area.origin + gpui::point(px(x), px(9.));
        w.simulate_mouse_down(pos(1.), gpui::MouseButton::Left, Default::default());
        w.simulate_mouse_move(pos(38.), gpui::MouseButton::Left, Default::default());
        w.simulate_mouse_up(pos(38.), gpui::MouseButton::Left, Default::default());
        w.run_until_parked();
        form::click(w, "red-word-mark");
        assert_eq!(
            panel.read_with(w, |v, _| v.document().unwrap().selected()),
            2
        );
        form::click(w, "bulk-select");
        form::click(w, "red-after");
        w.update(|_, cx| {
            cx.global_mut::<Store>()
                .update(|l| l.privacy = Default::default())
                .unwrap()
        });
        text.read_with(w, |t, _| {
            let s = t.source_state().0;
            assert!(s.contains("To   [MASK]") && s.contains("[MASK] code 731"));
        });
        form::click(w, "red-confirm");
        form::click(w, "red-batch");
        w.update(|_, cx| {
            let f = &panel.read(cx).batch.as_ref().unwrap().files[0];
            assert_eq!(f.error, None);
            let file = &f.output.as_ref().unwrap().0;
            assert_eq!(file.extension().unwrap(), "docx");
            assert_eq!(std::fs::read(&input).unwrap(), source);
            assert_delivery(cx, &owner, show, dir, &excluded, file);
        });
    }
}

mod text;

#[gpui::test]
fn rtl_pdf_requires_the_visible_mask_preview_before_confirmation(cx: &mut gpui::TestAppContext) {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let pdf = root.path().join("Sample.pdf");
    std::fs::copy("tests/ocr/rtl-swift.pdf", &pdf).unwrap();
    cx.update(|cx| install(cx, root.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[pdf]);
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    panel.update(w, |p, cx| {
        p.query = "سلام".to_owned().into();
        cx.notify();
    });
    w.run_until_parked();
    form::click(w, "red-scan");
    let host = panel.read_with(w, |p, _| p.host.unwrap());
    let w = &mut gpui::VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    panel.read_with(w, |v, _| {
        let doc = v.document().unwrap();
        assert_eq!(doc.hits.len(), 1);
        assert_eq!(doc.selected(), 0);
    });
    let inspect = w.debug_bounds("red-inspect-first").unwrap().center();
    form::click(w, "red-inspect-first");
    w.simulate_click(inspect, Default::default());
    w.run_until_parked();
    panel.read_with(w, |v, _| {
        assert!(v.after && !v.document().unwrap().reviewed);
        assert!(!v.batch.as_ref().unwrap().can_apply());
    });
    assert!(w.debug_bounds("red-confirm-page").is_none());
    panel.update(w, |v, cx| {
        v.confirm(cx);
        assert!(!v.document().unwrap().reviewed);
    });
    form::click(w, "red-leave-page");
    assert!(panel.read_with(w, |v, _| v.batch.as_ref().unwrap().files[0].reviewed()));
    form::click(w, "check-match-0");
    panel.update(w, |v, cx| {
        assert!(!v.document().unwrap().reviewed);
        let d = v.model.batch.as_mut().unwrap().files[0].pages[0]
            .as_mut()
            .unwrap();
        d.hits[0].boxes[0][0] += 1;
        d.invalidate_review();
        v.confirm(cx);
        assert!(!v.document().unwrap().reviewed, "stale painted masks");
        cx.notify();
    });
    w.run_until_parked();
    form::click(w, "red-confirm-page");
    assert!(panel.read_with(w, |v, _| v.batch.as_ref().unwrap().can_apply()));
}

#[gpui::test]
#[ignore = "requires RD_OCR_TEST=1 and the OCR runtime"]
fn mixed_scan_requires_a_whole_page_preview(cx: &mut gpui::TestAppContext) {
    assert_eq!(
        std::env::var("RD_OCR_TEST").as_deref(),
        Ok("1"),
        "required OCR test not enabled"
    );
    let root = tempfile::tempdir().unwrap();
    let pdf = root.path().join("Mixed.pdf");
    std::fs::copy("tests/ocr/mixed-review.pdf", &pdf).unwrap();
    cx.update(|cx| install(cx, root.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            let mut options = Options::default();
            options.ocr.languages = [true; 3].into();
            v.media.set(Extract, Some(options));
            v.shelf.add(std::slice::from_ref(&pdf));
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    form::click(w, "red-scan");
    let host = panel.read_with(w, |p, _| p.host.unwrap());
    let w = &mut gpui::VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    let log = |w: &mut gpui::VisualTestContext, stage: &str| {
        panel.read_with(w, |p,_| {
            let doc = p.document().unwrap();
            let hits = doc.hits.iter().map(|h| serde_json::json!({
                "value": doc.text.get(h.range.clone()), "selected": h.selected,
                "partial": doc.partial_word(h), "category": h.category, "boxes": h.boxes
            })).collect::<Vec<_>>();
            if matches!(stage,"analysis"|"plain"|"regex") {
                assert!(doc.needs_inspection() && !doc.reviewed && !p.batch.as_ref().unwrap().can_apply());
                assert!(doc.hits.iter().filter(|h|doc.partial_word(h)).all(|h| !h.selected));
            }
            eprintln!("SNAP {}", serde_json::json!({
                "size": doc.picture.as_ref().unwrap().size, "query_after": p.query.to_string(),
                "can_confirm": !doc.reviewed && !doc.conflict() && !p.mutation_pending() && !p.inspect_first(),
                "page": 6+p.locations[0].page, "stage": stage, "text": doc.text, "hits": hits,
                "conflict": doc.conflict(), "inspect": doc.needs_inspection(), "after": p.after,
                "reviewed": doc.reviewed, "can_apply": p.batch.as_ref().unwrap().can_apply()
            }));
        })
    };
    let select_all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    for n in 0..2 {
        log(w, "analysis");
        form::click(w, "red-add-page");
        w.simulate_keystrokes(select_all);
        w.simulate_input("۱۲۳");
        w.run_until_parked();
        form::click(w, "red-find");
        log(w, "plain");
        form::click(w, "red-regex");
        form::click(w, "red-regex-pattern");
        w.simulate_keystrokes(select_all);
        w.simulate_input("۱[۲۳]۳");
        w.run_until_parked();
        form::click(w, "red-find");
        log(w, "regex");
        for (button, selected) in [("bulk-select", true), ("bulk-clear", false)] {
            form::click(w, button);
            panel.read_with(w, |p, _| {
                let doc = p.document().unwrap();
                assert!(!doc.hits.is_empty() && doc.hits.iter().all(|h| h.selected == selected));
                assert!(!doc.reviewed && !p.batch.as_ref().unwrap().can_apply());
            });
        }
        if n == 0 {
            form::click(w, "red-plain");
            form::click(w, "red-page-next");
        }
    }
    form::click(w, "@400%");
    form::click(w, "red-after");
    log(w, "zoom");

    form::click(w, "red-batch");
    w.simulate_keystrokes("enter");
    w.run_until_parked();
    form::click(w, "red-inspect-first");
    log(w, "fit");
    panel.read_with(w, |v, _| {
        assert!(!v.document().unwrap().reviewed);
        assert_eq!(v.image.as_ref().unwrap().position.zoom, 0);
        assert!(!v.batch.as_ref().unwrap().can_apply());
    });
    form::click(w, "red-leave-page");
    panel.read_with(w, |p, _| {
        assert!(
            p.batch.as_ref().unwrap().files[0].pages[1]
                .as_ref()
                .unwrap()
                .reviewed
        )
    });
    let mark = |w: &mut gpui::VisualTestContext, left: f32, right: f32| {
        let b = w.debug_bounds("region-editor").unwrap();
        let at = |x: f32, y: f32| b.origin + gpui::point(b.size.width * x, b.size.height * y);
        w.simulate_mouse_down(at(left, 0.12), gpui::MouseButton::Left, Default::default());
        w.simulate_mouse_move(
            at(right, 0.225),
            gpui::MouseButton::Left,
            Default::default(),
        );
        w.simulate_mouse_up(
            at(right, 0.225),
            gpui::MouseButton::Left,
            Default::default(),
        );
        w.run_until_parked();
    };
    form::click(w, "red-original");
    mark(w, 0.665, 0.753);
    mark(w, 0.844, 0.934);
    form::click(w, "red-inspect-first");
    log(w, "manual");
    form::click(w, "red-page-next");
    form::click(w, "red-original");
    form::click(w, "check-match-0");
    log(w, "conflict");
    panel.read_with(w, |p, _| {
        let d = p.document().unwrap();
        assert!(!d.reviewed && d.conflict());
        assert!(d.partial_word(&d.hits[1]) && !d.hits[1].selected);
    });
    form::click(w, "red-batch");
    form::click(w, "check-match-1");
    mark(w, 0.7, 0.791);
    form::click(w, "red-inspect-first");
    log(w, "assisted");
    form::click(w, "red-confirm-page");
    log(w, "return");
    if w.debug_bounds("red-inspect-first").is_some() {
        form::click(w, "red-inspect-first");
    }
    form::click(w, "red-confirm-page");
    form::click(w, "red-page-next");
    form::click(w, "red-original");
    form::click(w, "check-match-0");
    log(w, "edited");
    form::click(w, "red-batch");
    panel.read_with(w, |p, _| assert!(!p.batch.as_ref().unwrap().can_apply()));
    form::click(w, "check-match-0");
    form::click(w, "red-inspect-first");
    form::click(w, "red-confirm-page");
    log(w, "approved");
    panel.read_with(w, |p, _| assert!(p.batch.as_ref().unwrap().can_apply()));
    form::click(w, "red-batch");
    panel.read_with(w, |p, _| {
        let f = &p.batch.as_ref().unwrap().files[0];
        let out = &f.output.as_ref().unwrap().0;
        assert_eq!(pdf::raster::count(&std::fs::read(out).unwrap()), Ok(2));
        assert_eq!(
            std::fs::read(&pdf).unwrap(),
            include_bytes!("../../../../tests/ocr/mixed-review.pdf")
        );
        if let Some(dir) = std::env::var_os("RD_REVIEW") {
            std::fs::copy(out, std::path::PathBuf::from(dir).join("assisted.pdf")).unwrap();
        }
    });
}
