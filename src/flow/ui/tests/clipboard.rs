use super::*;
use crate::content::{Kind as Content, Offer, Store as ContentStore};
use gpui::{ClipboardItem, Image, ImageFormat, TestAppContext};

const PNG: &[u8] = include_bytes!("../../../../tests/ocr/en.png");

fn profile(cx: &mut TestAppContext) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        install(cx, dir.path().join("flows.json"));
        cx.set_global(ContentStore::new(dir.path()));
    });
    dir
}

fn paste_png(w: &mut gpui::VisualTestContext) {
    w.update(|_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
            ImageFormat::Png,
            PNG.to_vec(),
        )))
    });
    w.simulate_keystrokes("ctrl-v");
    w.run_until_parked();
}

fn apply_image(cx: &mut TestAppContext, tool: Tool, show: Show) {
    let dir = profile(cx);
    let sibling = cx.add_window_view(ShelfWindow::new).0;
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    paste_png(w);
    let backing = owner.read_with(w, |v, _| {
        let i = &v.shelf.items[0];
        assert_eq!(i.content, Content::Image);
        i.path.clone()
    });
    let bytes = fs::read(&backing).unwrap();
    sibling.update(w, |v, _| {
        v.shelf.add(std::slice::from_ref(&backing));
        v.shelf.apply_scan(v.shelf.scan()());
    });
    w.update(|win, cx| {
        owner.update(cx, |v, cx| {
            v.media.set(
                tool,
                Some(Options {
                    limit: 240,
                    ..Default::default()
                }),
            );
            v.perform(ShelfAction::Flow(Some(tool)), win, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    panel.update(w, |p, cx| {
        p.set_show(show);
        assert!(p.is_quick() && p.valid() && p.folder.is_none());
        assert_eq!(
            p.delivery(),
            job::Delivery::Results(dir.path().join("Results"))
        );
        cx.notify();
    });
    w.run_until_parked();
    assert!(w.debug_bounds("arc-destination").is_none());
    assert!(w.debug_bounds("quick-copy").is_none());
    form::click(w, "quick-apply");
    if tool == Compress {
        panel.read_with(w, |p, _| {
            assert!(p.screen == Screen::Done);
            let file = &p.report.files[0];
            assert_eq!(file.before, bytes.len() as u64);
            assert_eq!(file.after, file.before.min(file.attempted.unwrap()));
            assert_eq!(
                file.stamp.checked(&file.path).unwrap().len() as u64,
                file.after
            );
            if file.unchanged {
                assert_eq!(fs::read(&file.path).unwrap(), bytes);
                assert!(p.result_text(&p.report).contains(&tr("flow-no-win")));
            }
        });
        form::click(w, "flow-return");
    }
    cx.update(|cx| {
        let source = owner.read(cx);
        assert!(
            source.action_panel.is_none(),
            "{tool:?} failed: {:?}",
            panel.read(cx).report.errors
        );
        let shelves: Vec<_> = cx
            .windows()
            .into_iter()
            .filter_map(|h| h.downcast::<ShelfWindow>())
            .filter_map(|h| h.read(cx).ok())
            .collect();
        assert_eq!(shelves.len(), if show == Show::Current { 2 } else { 3 });
        let target = shelves
            .iter()
            .find(|s| s.shelf.selection_count() == 1)
            .unwrap();
        assert_eq!(
            target.history_id == source.history_id,
            show == Show::Current
        );
        assert_eq!(target.shelf.items.len(), 1);
        let out = &target.shelf.items[0];
        assert_eq!(out.path.parent().unwrap(), dir.path().join("Results"));
        assert_ne!(out.path, backing);
        assert_eq!(out.content, Content::External);
        assert_eq!(out.source().resolve().as_ref(), Some(&out.path));
        let result = inspect(&fs::read(&out.path).unwrap()).unwrap();
        match tool {
            Resize => assert!(matches!(result, Kind::Image(Format::Png, 240, _))),
            Convert => assert_eq!(result, Kind::Image(Format::Webp, 824, 222)),
            Compress | Strip => assert_eq!(result, Kind::Image(Format::Png, 824, 222)),
            _ => unreachable!(),
        }
        let other = &sibling.read(cx).shelf.items[0];
        assert_eq!(other.source().resolve().as_ref(), Some(&backing));
        assert_eq!(other.content, Content::Image);
        if show == Show::New {
            assert_eq!(source.shelf.items[0].path, backing);
        }
        assert_eq!(fs::read(&backing).unwrap(), bytes);
        eprintln!(
            "Quick {tool:?} current={} selected={} {result:?} original unchanged",
            show == Show::Current,
            target.shelf.selection_count()
        );
    });
}

macro_rules! check_apply {
    ($name:ident,$tool:ident,$show:ident) => {
        #[gpui::test]
        fn $name(cx: &mut TestAppContext) {
            apply_image(cx, $tool, Show::$show);
        }
    };
}
check_apply!(resize_current, Resize, Current);
check_apply!(resize_new, Resize, New);
check_apply!(convert_current, Convert, Current);
check_apply!(convert_new, Convert, New);
check_apply!(compress_current, Compress, Current);
check_apply!(compress_new, Compress, New);
check_apply!(strip_current, Strip, Current);
check_apply!(strip_new, Strip, New);

#[gpui::test]
fn manager_requires_save_in_and_preserves_input(cx: &mut TestAppContext) {
    use crate::shelf::window::RevealRequests;
    let dir = profile(cx);
    cx.set_global(RevealRequests::default());
    let folder = dir.path().join("export");
    fs::create_dir(&folder).unwrap();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    paste_png(w);
    let path = owner.read_with(w, |v, _| v.shelf.items[0].path.clone());
    let bytes = fs::read(&path).unwrap();
    w.update(|win, cx| {
        owner.update(cx, |v, cx| {
            v.perform(ShelfAction::Flow(Some(Resize)), win, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    panel.update(w, |p, cx| {
        p.set_show(Show::Manager);
        assert!(!p.valid() && p.needs_folder());
        cx.notify();
    });
    w.run_until_parked();
    form::click(w, "arc-destination");
    w.simulate_path_prompt_response(|_| Some(vec![folder.clone()]));
    w.run_until_parked();
    let job = panel.read_with(w, |p, _| {
        assert!(p.valid());
        assert_eq!(p.delivery(), job::Delivery::Folder(folder.clone()));
        p.job()
    });
    let report = job.run(&Progress::default(), &[]);
    assert!(report.errors.is_empty());
    assert_eq!(report.files[0].path.parent(), Some(folder.as_path()));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    panel.update(w, |p, cx| {
        p.mode = Mode::Quick(Compress);
        p.step_mut().tool = Compress;
        p.edit(0, cx);
        assert_eq!(p.delivery(), job::Delivery::Folder(folder.clone()));
    });
    w.run_until_parked();
    form::click(w, "quick-apply");
    panel.read_with(w, |p, cx| {
        assert!(p.screen == Screen::Done && p.report.errors.is_empty());
        let file = &p.report.files[0];
        assert_eq!(file.path.parent(), Some(folder.as_path()));
        assert_eq!(
            cx.global::<RevealRequests>().0,
            std::slice::from_ref(&file.path)
        );
        assert_eq!(file.after, file.before.min(file.attempted.unwrap()));
        assert_eq!(
            file.stamp.checked(&file.path).unwrap().len() as u64,
            file.after
        );
    });
    assert_eq!(fs::read(path).unwrap(), bytes);
}
fn text(s: &str) -> Offer {
    Offer {
        text: Some(s.into()),
        ..Default::default()
    }
}

#[gpui::test]
fn resize_loading_matches_only_effective_inputs(cx: &mut TestAppContext) {
    let dir = profile(cx);
    let jpeg = dir.path().join("photo.jpg");
    fs::write(&jpeg, metadata::tests::sample()).unwrap();
    let paths = ContentStore::new(dir.path())
        .import(vec![
            text("%PDF-1.6 notes"),
            text("https://example.org/a.jpg"),
            Offer {
                image: Some(PNG.to_vec()),
                ..Default::default()
            },
        ])
        .unwrap();
    let [note, link, image] = paths.as_slice() else {
        unreachable!()
    };
    let mut jumps = vec![];
    for (name, inputs, selection, copy) in [
        ("image", vec![image], None, false),
        ("selected image", vec![&jpeg, image], Some(1), false),
        ("selected jpeg", vec![&jpeg, image], Some(0), true),
        ("jpeg + text", vec![&jpeg, note], None, true),
        ("jpeg + link", vec![&jpeg, link], None, true),
    ] {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|win, cx| {
            owner.update(cx, |v, cx| {
                v.shelf
                    .add(&inputs.into_iter().cloned().collect::<Vec<_>>());
                v.shelf.apply_scan(v.shelf.scan()());
                if let Some(i) = selection {
                    v.shelf.items[i].selected = true;
                }
                v.perform(ShelfAction::Flow(Some(Resize)), win, cx);
            })
        });
        let (panel, initial) = w.update(|win, cx| {
            let p = owner.read(cx).panel::<Panel>();
            assert!(p.read(cx).screen == Screen::Scan);
            win.simulate_next_frame(cx);
            (p, win.bounds().size)
        });
        w.run_until_parked();
        let body = w.debug_bounds("inline-body").unwrap();
        panel.read_with(w, |p, cx| {
            assert!(p.screen == Screen::Edit && p.valid());
            assert_eq!(p.step().inputs.len(), 1);
            let final_size = p.size(cx);
            eprintln!(
                "{name}: scan={initial:?} measured={final_size:?} bottom={:?}",
                final_size.height - body.bottom()
            );
            assert_eq!(p.content_height, Some(if copy { 313. } else { 272. }));
            assert_eq!(final_size.height - body.bottom(), px(13.));
            assert_eq!(initial.width, px(408.));
            if initial != final_size {
                jumps.push(name);
            }
        });
        assert_eq!(w.debug_bounds("quick-copy").is_some(), copy);
    }
    assert!(jumps.is_empty(), "height changed for {jumps:?}");
}

#[gpui::test]
fn menu_uses_scanned_media_for_extensionless_files(cx: &mut TestAppContext) {
    let dir = profile(cx);
    let mut paths = ContentStore::new(dir.path())
        .import(vec![
            text("%PDF-1.7 notes"),
            text("https://example.org/img.png"),
        ])
        .unwrap();
    let img = dir.path().join("picture");
    let pdf = dir.path().join("document");
    fs::write(&img, PNG).unwrap();
    fs::write(&pdf, include_bytes!("../../../../tests/ocr/native.pdf")).unwrap();
    let invalid = dir.path().join("not-photo.jpg");
    fs::write(&invalid, b"plain text").unwrap();
    paths.extend([img, pdf, invalid]);
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|win, cx| owner.update(cx, |v, cx| v.collect(&paths, win, cx)));
    w.run_until_parked();
    owner.update(w, |v, _| {
        for (i, item) in v.shelf.items.iter().enumerate() {
            let scan = Original::scan(item.source());
            assert_eq!(scan.info.is_ok(), matches!(i, 2 | 3));
        }
        let mut mismatches = vec![];
        for (index, image, pdf) in [
            (0, false, false),
            (1, false, false),
            (2, true, false),
            (3, false, true),
            (4, false, false),
        ] {
            for (i, item) in v.shelf.items.iter_mut().enumerate() {
                item.selected = i == index;
            }
            let mut groups = ShelfAction::all_actions(true, false, true, vec![]);
            v.media_types().filter(&mut groups);
            let has = |tool| {
                groups
                    .iter()
                    .flat_map(|g| &g.items)
                    .any(|(a, _)| matches!(a,ShelfAction::Flow(Some(t)) if *t==tool))
            };
            assert_eq!(has(Markdown), pdf);
            let found = (has(Resize), has(Searchable), has(Extract));
            if found != (image, pdf, image || pdf) {
                mismatches.push((index, found));
            }
        }
        assert!(
            mismatches.is_empty(),
            "missing or unexpected tools {mismatches:?}"
        );
    });
}
