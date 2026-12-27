use super::*;
use gpui::TestAppContext;
use gpui::{ClipboardItem, EntityInputHandler, MouseButton, point};
#[gpui::test]
fn drag_selects_part_of_a_pattern(cx: &mut TestAppContext) {
    let (panel, cx) = cx.add_window_view(|_, cx| {
        let mut p = Panel::defaults(cx);
        p.pattern = "*.bak".to_owned().into();
        p
    });
    cx.run_until_parked();
    let [a, b] = cx.update(|_, c| {
        let e = &panel.read(c).pattern;
        [2, 5].map(|i| e.layout().rects(i..i)[0].center())
    });
    cx.simulate_mouse_down(a, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(b, MouseButton::Left, Default::default());
    cx.simulate_mouse_up(b, MouseButton::Left, Default::default());
    cx.update(|_, c| assert_eq!(panel.read(c).pattern.selection(), 2..5));
    cx.simulate_keystrokes("l o g");
    cx.update(|_, c| assert_eq!(&*panel.read(c).pattern, "*.log"));
}

#[gpui::test]
fn drag_stays_with_its_field_until_release(cx: &mut TestAppContext) {
    let (panel, cx) = cx.add_window_view(|_, cx| {
        let mut p = Panel::defaults(cx);
        p.mode = Mode::Create;
        p.expanded = true;
        p.name = "Atlas Export".to_owned().into();
        p.pattern = "*.bak".to_owned().into();
        p
    });
    cx.run_until_parked();
    let (start, outside, other) = cx.update(|_, c| {
        let p = panel.read(c);
        let start = p.name.layout().rects(2..2)[0].center();
        let end = p.name.layout().rects(7..7)[0].center();
        let other = p.pattern.layout().rects(3..3)[0].center();
        (start, point(end.x, other.y), other)
    });
    let left = MouseButton::Left;
    cx.simulate_mouse_down(start, left, Default::default());
    cx.simulate_mouse_move(outside, left, Default::default());
    cx.update(|_, c| {
        let p = panel.read(c);
        assert_eq!(p.name.selection(), 2..7);
        assert_eq!(p.pattern.selection(), 5..5);
    });
    cx.simulate_mouse_up(outside, left, Default::default());
    cx.simulate_mouse_move(start, left, Default::default());
    cx.update(|_, c| assert_eq!(panel.read(c).name.selection(), 2..7));
    cx.simulate_mouse_down(other, left, Default::default());
    cx.simulate_mouse_move(start, left, Default::default());
    cx.simulate_mouse_up(start, left, Default::default());
    cx.update(|_, c| assert_eq!(panel.read(c).name.selection(), 2..7));

    cx.simulate_mouse_down(start, left, Default::default());
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_move(outside, left, Default::default());
    cx.update(|_, c| {
        assert!(panel.read(c).drag_state().is_none());
        assert_eq!(panel.read(c).name.selection(), 2..2);
    });
}

#[gpui::test]
fn drag_started_outside_does_not_extend_a_focused_selection(cx: &mut TestAppContext) {
    let (panel, cx) = cx.add_window_view(|w, cx| {
        let mut p = Panel::defaults(cx);
        p.pattern = "*.bak".to_owned().into();
        p.focus_field(Field::Pattern, w, cx);
        p
    });
    cx.run_until_parked();
    let inside = cx.update(|_, c| panel.read(c).pattern.layout().rects(2..2)[0].center());
    let outside = point(inside.x, inside.y - px(36.));
    cx.simulate_mouse_down(outside, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(inside, MouseButton::Left, Default::default());
    cx.simulate_mouse_up(inside, MouseButton::Left, Default::default());
    cx.update(|_, c| assert_eq!(panel.read(c).pattern.selection(), 0..5));
}

#[gpui::test]
fn stationary_drag_scrolls_both_ways_and_stops_on_release_or_blur(cx: &mut TestAppContext) {
    let (panel, cx) = cx.add_window_view(|_, cx| {
        let mut p = Panel::defaults(cx);
        p.pattern = "abcdef".repeat(150).into();
        p
    });
    cx.run_until_parked();
    let bounds = cx.update(|_, c| panel.read(c).pattern.layout().viewport);
    let start = bounds.center();
    let left = point(bounds.left() - px(36.), start.y);
    let right = point(bounds.right() + px(36.), start.y);
    let state = |c: &App| {
        let p = panel.read(c);
        (p.pattern.head(), p.pattern.layout().scroll)
    };
    let button = MouseButton::Left;
    cx.simulate_mouse_down(start, button, Default::default());
    cx.simulate_mouse_move(left, button, Default::default());
    let initial = cx.update(|_, c| state(c));
    cx.executor().advance_clock(Duration::from_millis(160));
    cx.run_until_parked();
    let after = cx.update(|_, c| state(c));
    assert!(after.0 < initial.0 && after.1 < initial.1);
    cx.simulate_mouse_up(left, button, Default::default());
    cx.executor().advance_clock(Duration::from_millis(120));
    cx.run_until_parked();
    cx.update(|_, c| {
        assert_eq!(state(c), after);
        assert!(panel.read(c).drag_state().is_none());
    });

    cx.simulate_mouse_down(start, button, Default::default());
    cx.simulate_mouse_move(right, button, Default::default());
    let initial = cx.update(|_, c| state(c));
    cx.executor().advance_clock(Duration::from_millis(64));
    cx.run_until_parked();
    let after = cx.update(|_, c| state(c));
    assert!(after.0 > initial.0 && after.1 > initial.1);
    cx.simulate_mouse_move(
        point(start.x, start.y - px(60.)),
        button,
        Default::default(),
    );
    let vertical = cx.update(|_, c| state(c));
    cx.executor().advance_clock(Duration::from_millis(64));
    cx.run_until_parked();
    cx.update(|_, c| {
        assert_eq!(state(c), vertical);
        assert_eq!(after.1, vertical.1);
    });
    cx.simulate_mouse_move(right, button, Default::default());
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    cx.update(|_, c| {
        let p = panel.read(c);
        assert_eq!(state(c), (p.pattern.len(), p.pattern.layout().max_scroll));
        assert_eq!(p.drag_state(), Some(false));
    });
    cx.simulate_mouse_move(left, button, Default::default());
    cx.update(|w, c| w.blur(c));
    cx.run_until_parked();
    let at_blur = cx.update(|_, c| state(c));
    cx.executor().advance_clock(Duration::from_millis(80));
    cx.run_until_parked();
    cx.update(|_, c| {
        assert_eq!(state(c), at_blur);
        assert!(panel.read(c).drag_state().is_none());
    });
}

#[gpui::test]
fn native_editing_and_shortcuts(cx: &mut TestAppContext) {
    let (panel, cx) = cx.add_window_view(|w, cx| {
        let mut p = Panel::defaults(cx);
        p.mode = Mode::Create;
        p.expanded = true;
        p.name = "Atlos".to_owned().into();
        p.pattern = "*.bak".to_owned().into();
        p.patch.protection = Some(Protection::Ask);
        p.focus_field(Field::Name, w, cx);
        p
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("end left backspace a");
    cx.update(|_, c| assert_eq!(&*panel.read(c).name, "Atlas"));
    cx.simulate_keystrokes("home right shift-right");
    let primary = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    cx.simulate_keystrokes(&format!("{primary}-c end {primary}-v"));
    cx.update(|_, c| assert_eq!(&*panel.read(c).name, "Atlast"));
    cx.simulate_keystrokes(&format!("{primary}-z {primary}-shift-z"));
    cx.update(|_, c| assert_eq!(&*panel.read(c).name, "Atlast"));
    cx.simulate_keystrokes(&format!("shift-left {primary}-x"));
    cx.update(|_, c| assert_eq!(&*panel.read(c).name, "Atlas"));
    cx.simulate_keystrokes("shift-tab home right right shift-end l o g");
    cx.update(|_, c| assert_eq!(&*panel.read(c).pattern, "*.log"));
    cx.simulate_keystrokes("tab end");
    cx.update(|w, c| {
        panel.update(c, |p, c| {
            p.replace_text_in_range(None, " فارسی ", w, c);
            p.replace_and_mark_text_in_range(None, "e", Some(1..1), w, c);
            assert_eq!(p.marked_text_range(w, c), Some(12..13));
            p.replace_text_in_range(None, "é", w, c);
            assert_eq!(&*p.name, "Atlas فارسی é");
            assert!(p.marked_text_range(w, c).is_none());
        })
    });
    cx.simulate_keystrokes("tab");
    cx.update(|w, c| {
        panel.update(c, |p, c| {
            p.replace_text_in_range(None, "a🧑‍💻b", w, c);
            p.set_selected_text_range(1..6, w, c);
            assert_eq!(p.selected_text_range(false, w, c).unwrap().range, 1..6);
            p.form.visible = true;
            c.notify();
        })
    });
    cx.run_until_parked();
    cx.update(|w, c| {
        panel.update(c, |p, c| {
            p.form.visible = false;
            assert_eq!(p.selected_text_range(false, w, c).unwrap().range, 1..6);
            assert_eq!(&*p.form.password, "a🧑‍💻b");
        })
    });
    cx.update(|_, c| c.write_to_clipboard(ClipboardItem::new_string("unchanged".into())));
    cx.simulate_keystrokes(&format!("{primary}-c {primary}-x"));
    cx.update(|_, c| {
        assert_eq!(
            c.read_from_clipboard().unwrap().text().as_deref(),
            Some("unchanged")
        );
        assert_eq!(panel.read(c).form.password.selection(), 1.."a🧑‍💻".len());
    });
    cx.simulate_keystrokes("delete end backspace");
    cx.update(|_, c| assert_eq!(&*panel.read(c).form.password, "a"));
}

#[gpui::test]
fn selection_does_not_invalidate_form_feedback(cx: &mut TestAppContext) {
    let (panel, w) = cx.add_window_view(|w, cx| {
        let mut p = Panel::defaults(cx);
        p.pattern = "*.bak".to_owned().into();
        p.focus_field(Field::Pattern, w, cx);
        p.message = Some("feedback".into());
        p
    });
    w.simulate_keystrokes("end shift-left");
    w.update(|_, c| assert_eq!(panel.read(c).message.as_deref(), Some("feedback")));
    w.simulate_keystrokes("r");
    w.update(|_, c| assert!(panel.read(c).message.is_none()));
}
