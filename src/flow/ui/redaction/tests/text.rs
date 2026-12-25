use super::*;
use gpui::{MouseButton, VisualTestContext};
mod patterns;
mod pending;

fn review_text(
    cx: &mut gpui::TestAppContext,
    source: &str,
    run: impl FnOnce(&mut VisualTestContext, gpui::Entity<Panel>, gpui::Entity<TextPreview>, &Path),
) {
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("notes.md");
    let other = dir.path().join("other.md");
    std::fs::write(&notes, source).unwrap();
    std::fs::write(&other, source).unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&[notes.clone(), other]);
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    form::click(w, "red-scan");
    let host = panel.read_with(w, |p, _| p.host.unwrap());
    let w = &mut VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    let text = panel.read_with(w, |p, _| p.locations[0].text.clone().unwrap());
    run(w, panel, text, &notes);
}

fn drag_line(w: &mut VisualTestContext, row: &'static str) {
    let bounds = w.debug_bounds(row).unwrap();
    let pos = |x| bounds.origin + gpui::point(px(x), px(8.));
    w.simulate_mouse_down(pos(0.), MouseButton::Left, Default::default());
    w.simulate_mouse_move(pos(126.), MouseButton::Left, Default::default());
    w.simulate_mouse_up(pos(126.), MouseButton::Left, Default::default());
    w.run_until_parked();
}

fn secondary(w: &mut VisualTestContext, row: &'static str, control: bool) {
    let point = w.debug_bounds(row).unwrap().origin + gpui::point(px(7.), px(8.));
    let button = if control {
        MouseButton::Left
    } else {
        MouseButton::Right
    };
    let mods = gpui::Modifiers {
        control,
        ..Default::default()
    };
    w.simulate_mouse_down(point, button, mods);
    w.simulate_mouse_up(point, button, mods);
    w.run_until_parked();
    assert!(w.debug_bounds("context-actions").is_some());
}

fn clipboard(w: &mut VisualTestContext) -> String {
    w.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap())
}

fn shortcut(w: &mut VisualTestContext, letter: &str) {
    let prefix = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    w.simulate_keystrokes(&format!("{prefix}-{letter}"));
    w.run_until_parked();
}

#[gpui::test]
fn redaction_text_menu_preserves_range_and_copies_only_displayed_text(
    cx: &mut gpui::TestAppContext,
) {
    review_text(cx, "same\nsame", |w, panel, text, _| {
        drag_line(w, "source-row-5");
        assert_eq!(text.read_with(w, |v, _| v.selection()), 5..9);
        secondary(w, "source-row-5", false);
        assert_eq!(text.read_with(w, |v, _| v.selection()), 5..9);
        form::click(w, "context-copy");
        assert_eq!(clipboard(w), "same");
        secondary(w, "source-row-5", cfg!(target_os = "macos"));
        form::click(w, "context-red-word-mark");
        panel.read_with(w, |v, _| {
            let doc = v.document().unwrap();
            assert_eq!(doc.hits.len(), 1);
            assert_eq!(doc.hits[0].range, 5..9);
            assert_eq!(v.locations[0].active, Some(0));
        });
        form::click(w, "red-after");
        drag_line(w, "source-row-5");
        secondary(w, "source-row-5", false);
        assert!(w.debug_bounds("context-red-word-mark").is_none());
        assert!(w.debug_bounds("context-red-use-phrase").is_none());
        form::click(w, "context-copy");
        assert_eq!(clipboard(w), "[REDACTED]");
        shortcut(w, "a");
        shortcut(w, "c");
        assert_eq!(clipboard(w), "same\n[REDACTED]");
        assert!(w.debug_bounds("red-word-mark").is_none());
    });
}

#[gpui::test]
fn redaction_text_keyboard_phrase_and_clipboard_follow_focus(cx: &mut gpui::TestAppContext) {
    let source = "ReadyDrop می‌روم ۱۲";
    review_text(cx, source, |w, panel, text, _| {
        w.update(|_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("untouched".into()))
        });
        panel.update(w, |p, _| {
            p.batch.as_mut().unwrap().files[0].pages[0]
                .as_mut()
                .unwrap()
                .reviewed = true
        });
        drag_line(w, "source-row-0");
        shortcut(w, "a");
        shortcut(w, "v");
        shortcut(w, "x");
        assert_eq!(text.read_with(w, |v, _| v.selection()), 0..source.len());
        w.simulate_keystrokes("shift-f10 end enter");
        w.run_until_parked();
        assert_eq!(clipboard(w), "untouched");
        w.update(|w, cx| {
            let v = panel.read(cx);
            assert_eq!(&*v.query, source);
            assert!(v.focus.is_focused(w) && v.field == Some(Field::AddMatches));
            assert!(v.document().unwrap().reviewed);
            assert!(v.document().unwrap().hits.is_empty());
        });
        shortcut(w, "v");
        panel.read_with(w, |p, _| {
            assert_eq!(&*p.query, "untouched");
            assert!(p.document().unwrap().hits.is_empty() && p.document().unwrap().reviewed);
        });
        shortcut(w, "a");
        shortcut(w, "x");
        assert!(panel.read_with(w, |p, _| p.query.is_empty()));
        assert_eq!(clipboard(w), "untouched");
        drag_line(w, "source-row-0");
        shortcut(w, "a");
        form::click(w, "red-word-mark");
        panel.read_with(w, |p, _| {
            let doc = p.document().unwrap();
            assert_eq!(doc.hits[0].range, 0..source.len());
            assert!(!doc.reviewed);
        });
    });
}

#[gpui::test]
fn redaction_text_stale_menu_does_not_apply_to_changed_file_or_selection(
    cx: &mut gpui::TestAppContext,
) {
    review_text(cx, "same\nsame", |w, panel, text, path| {
        drag_line(w, "source-row-5");
        secondary(w, "source-row-5", false);
        w.update(|w, cx| {
            text.update(cx, |v, cx| {
                v.dispatch(crate::ui::components::text_preview::TextAction::Mark, w, cx);
                v.update_source(None, None, true, Some(Default::default()), cx);
            });
        });
        w.run_until_parked();
        assert!(text.read_with(w, |v, _| v.selection().is_empty()));
        assert!(panel.read_with(w, |v, _| v.document().unwrap().hits.is_empty()));
        drag_line(w, "source-row-5");
        secondary(w, "source-row-5", false);
        panel.update(w, |v, cx| {
            v.visit(1, cx);
            v.visit(0, cx);
        });
        w.run_until_parked();
        assert!(w.debug_bounds("context-actions").is_none());
        assert_eq!(text.read_with(w, |v, _| v.selection()), 5..9);
        secondary(w, "source-row-5", false);
        w.update(|w, cx| {
            text.update(cx, |v, cx| {
                v.dispatch(crate::ui::components::text_preview::TextAction::Mark, w, cx)
            });
            panel.update(cx, |v, cx| v.visit(1, cx));
        });
        w.run_until_parked();
        panel.read_with(w, |v, _| {
            assert!(
                v.batch.as_ref().unwrap().files.iter().all(|e| e.pages[0]
                    .as_ref()
                    .unwrap()
                    .hits
                    .is_empty())
            )
        });
        form::click(w, "red-prev");
        secondary(w, "source-row-5", false);
        std::fs::write(path, "new!\nsame").unwrap();
        form::click(w, "context-red-word-mark");
        panel.read_with(w, |v, _| {
            assert_eq!(v.batch.as_ref().unwrap().files[0].error, Some(CHANGED));
            assert!(v.document().is_none());
        });
    });
}

#[gpui::test]
fn redaction_text_narrow_keyboard_menu_and_expired_selection(cx: &mut gpui::TestAppContext) {
    review_text(cx, "same\nsame", |w, panel, text, _| {
        w.simulate_resize(gpui::size(px(490.), px(420.)));
        w.run_until_parked();
        form::click(w, "red-word-mark");
        assert!(panel.read_with(w, |v, _| v.document().unwrap().hits.is_empty()));
        drag_line(w, "source-row-5");
        let before = text.read_with(w, |v, _| v.snapshot());
        secondary(w, "source-row-5", false);
        w.simulate_keystrokes("escape shift-left");
        w.run_until_parked();
        assert_eq!(text.read_with(w, |v, _| v.selection()), 5..8);
        assert!(w.debug_bounds("context-actions").is_none());
        w.simulate_keystrokes("shift-right");
        w.run_until_parked();
        assert!(text.read_with(w, |v, _| v.snapshot() != before));
        let area = w.debug_bounds("red-preview-area").unwrap();
        let near_corner = gpui::point(area.right() - px(8.), area.bottom() - px(8.));
        w.simulate_mouse_down(near_corner, MouseButton::Right, Default::default());
        w.simulate_mouse_up(near_corner, MouseButton::Right, Default::default());
        w.run_until_parked();
        let bounds = w.debug_bounds("context-actions").unwrap();
        assert!(bounds.left() >= px(0.) && bounds.top() >= px(0.));
        assert!(bounds.right() <= px(490.) && bounds.bottom() <= px(420.));
        w.simulate_keystrokes("end enter");
        w.run_until_parked();
        assert!(w.debug_bounds("red-findings-pane").is_some());
        w.update(|w, cx| {
            let p = panel.read(cx);
            assert!(p.focus.is_focused(w) && p.field == Some(Field::AddMatches));
            assert_eq!(&*p.query, "same");
            assert!(p.document().unwrap().hits.is_empty());
        });
    });
}

#[gpui::test]
fn redaction_text_every_match_is_visible_before_click_and_after_navigation(
    cx: &mut gpui::TestAppContext,
) {
    let source = "First qa@example.org and again qa@example.org";
    review_text(cx, source, |w, panel, text, _| {
        let visible = |w: &mut VisualTestContext| {
            ["source-row-6", "source-row-31"]
                .into_iter()
                .filter(|key| w.debug_bounds(key).is_some())
                .count()
        };
        assert!(panel.read_with(w, |p, _| p.locations[0].active.is_none()
            && p.document().unwrap().hits.len() == 2));
        assert_eq!(
            visible(w),
            2,
            "all scan matches need individual highlights before a click"
        );
        form::click(w, "match-0");
        assert_eq!(visible(w), 2);
        form::click(w, "check-match-0");
        assert_eq!(visible(w), 2);
        form::click(w, "red-after");
        assert_eq!(visible(w), 0);
        text.read_with(w, |t, _| {
            assert_eq!(t.source_state().0.matches("qa@example.org").count(), 1)
        });
        form::click(w, "red-original");
        form::click(w, "red-next");
        form::click(w, "red-prev");
        assert_eq!(visible(w), 2);
    });
}
