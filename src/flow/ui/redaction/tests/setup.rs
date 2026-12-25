use super::*;
use gpui::{VisualTestContext, size};

fn setup_form<'a>(
    cx: &'a mut gpui::TestAppContext,
    dir: &Path,
    select_pdf: bool,
) -> (gpui::Entity<Panel>, &'a mut VisualTestContext) {
    let files = ["a.pdf", "b.docx", "c.xlsx", "d.png", "e.md", "f.txt"].map(|name| {
        let path = dir.join(name);
        std::fs::write(&path, "fixture").unwrap();
        path
    });
    cx.update(|cx| install(cx, dir.join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&files);
            if select_pdf {
                v.shelf
                    .items
                    .iter_mut()
                    .find(|i| i.path == files[0])
                    .unwrap()
                    .selected = true;
            }
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    (w.update(|_, cx| owner.read(cx).panel::<Panel>()), w)
}

fn height(w: &mut VisualTestContext, panel: &gpui::Entity<Panel>) -> gpui::Pixels {
    // The test backend records requests separately. Applying the width can
    // wrap the inline picker and request one further height adjustment.
    for _ in 0..2 {
        let requested = w.update(|w, _| w.bounds().size);
        w.simulate_resize(requested);
        w.run_until_parked();
    }
    let body = w.debug_bounds("inline-body").unwrap();
    let actual = w.update(|w, _| w.viewport_size());
    panel.read_with(w, |p, cx| {
        assert_eq!(p.size(cx), actual);
        assert_eq!(actual.width, px(408.));
        assert_eq!(actual.height - body.bottom(), px(13.));
        assert_eq!(p.setup_height, Some(actual.height.into()));
        actual.height
    })
}

#[gpui::test]
fn redaction_setup_measures_visible_rows_and_filters_details(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut baseline = None;
    for single in [true, false] {
        let (panel, w) = setup_form(cx, dir.path(), single);
        let initial = height(w, &panel);
        let one_row = px(515. + form::WIDE_PICKER_EXTRA);
        if cfg!(target_os = "macos") {
            assert_eq!(initial, one_row);
        } else {
            assert!([one_row, one_row + px(31.)].contains(&initial));
        }
        assert_eq!(*baseline.get_or_insert(initial), initial);
        assert!(w.debug_bounds("help-popover").is_none());
        assert!(w.debug_bounds("red-pdf-policy").is_none());
        form::click(w, "red-output-details");
        assert_eq!(height(w, &panel), initial);
        assert!(w.debug_bounds("help-popover").unwrap().bottom() <= initial);
        assert!(w.debug_bounds("red-pdf-policy").is_some());
        for key in [
            "red-sheet-policy",
            "red-word-policy",
            "red-policy",
            "red-text-policy",
            "red-assets",
        ] {
            assert_eq!(w.debug_bounds(key).is_some(), !single, "{key}");
        }
        w.simulate_keystrokes("escape");
        assert!(w.debug_bounds("help-popover").is_none());
        w.simulate_keystrokes("f1");
        assert!(w.debug_bounds("help-popover").is_some());
        form::click(w, "red-close");
        assert_eq!(height(w, &panel), initial);
        form::click(w, "red-regex");
        form::click(w, "red-regex-help");
        assert!(w.debug_bounds("help-popover").is_some());
        assert_eq!(height(w, &panel), initial);
        w.simulate_keystrokes("escape");
        form::click(w, "red-regex-optional");
        w.simulate_input("(");
        form::click(w, "red-scan");
        let invalid = height(w, &panel);
        assert!(invalid > initial);
        let error = w.debug_bounds("red-regex-error").unwrap();
        assert!(error.top() >= w.debug_bounds("red-regex-optional").unwrap().bottom());
        panel.update(w, |p, cx| {
            p.show = Show::Manager;
            p.folder = Some(dir.path().into());
            cx.notify();
        });
        w.run_until_parked();
        assert_eq!(height(w, &panel), invalid + px(41.));
        assert!(w.debug_bounds("arc-destination").is_some());
        form::click(w, "red-plain");
        assert_eq!(height(w, &panel), initial + px(41.));
        panel.update(w, |p, cx| {
            p.show = Show::Current;
            cx.notify();
        });
        w.run_until_parked();
        assert_eq!(height(w, &panel), initial);
    }
}

#[gpui::test]
fn redaction_setup_short_viewport_scrolls_only_body(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (panel, w) = setup_form(cx, dir.path(), false);
    let initial = height(w, &panel);
    panel.update(w, |p, cx| {
        p.show = Show::Manager;
        p.folder = Some(dir.path().into());
        cx.notify();
    });
    w.run_until_parked();
    w.simulate_resize(size(px(408.), px(310.)));
    w.run_until_parked();
    let scan = w.debug_bounds("red-scan").unwrap();
    assert!(scan.bottom() < px(60.));
    w.simulate_keystrokes("f1");
    let help = w.debug_bounds("help-popover").unwrap();
    assert!(help.top() > scan.bottom() && help.bottom() <= px(310.));
    w.simulate_keystrokes("pagedown");
    panel.read_with(w, |p, _| {
        assert!(p.matches.help_scroll.offset().y < px(0.));
        assert_eq!(p.scroll.offset().y, px(0.));
    });
    w.simulate_keystrokes("escape");
    panel.update(w, |p, cx| {
        p.scroll.set_offset(gpui::point(px(0.), -initial));
        cx.notify();
    });
    w.run_until_parked();
    assert_eq!(w.debug_bounds("red-scan").unwrap(), scan);
    let save = w.debug_bounds("arc-destination").unwrap();
    assert!(save.top() > scan.bottom() && save.bottom() <= px(310. - 13.));
    assert_eq!(
        w.debug_bounds("inline-body").unwrap().bottom(),
        px(310. - 13.)
    );
    form::click(w, "red-regex");
    form::click(w, "red-regex-optional");
    w.simulate_input("(");
    panel.update(w, |p, cx| {
        p.scroll.set_offset(Default::default());
        cx.notify();
    });
    w.run_until_parked();
    form::click(w, "red-scan");
    let error = w.debug_bounds("red-regex-error").unwrap();
    assert!(error.top() > scan.bottom() && error.bottom() < px(310.));
    assert_eq!(w.debug_bounds("red-scan").unwrap(), scan);
}
