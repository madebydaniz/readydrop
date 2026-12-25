use super::{
    button::{ButtonSize, ButtonStyle, with_state},
    form::{self, ControlGroup},
};
use crate::i18n;
use gpui::{Context, ElementId, prelude::*, px};

pub(crate) const HEIGHT: f32 = 33.;

pub(crate) struct Selection {
    selected: usize,
    total: usize,
    filtered: Option<bool>,
    clearable: bool,
}

impl Selection {
    pub(crate) fn new(selected: usize, total: usize) -> Self {
        Self {
            selected,
            total,
            filtered: None,
            clearable: selected > 0,
        }
    }

    pub(crate) fn filtered(mut self, has_unselected: Option<bool>) -> Self {
        self.filtered = has_unselected;
        self
    }

    // Selected keys may no longer be present in the visible/available set.
    pub(crate) fn with_hidden(mut self, hidden: bool) -> Self {
        self.clearable |= hidden;
        self
    }

    pub(crate) fn controls<T: 'static>(
        self,
        id: impl Into<ElementId>,
        cx: &Context<T>,
        set: impl Fn(&mut T, bool, &mut Context<T>) + 'static,
    ) -> ControlGroup {
        let set = std::rc::Rc::new(set);
        let button = |label, all, enabled: bool| {
            let set = set.clone();
            with_state(label, label, ButtonStyle::Normal, enabled.into())
                .size(ButtonSize::Compact)
                .on_click(cx.listener(move |v, _, _, cx| {
                    set(v, all, cx);
                    cx.notify()
                }))
        };
        let select = if self.filtered.is_some() {
            "bulk-results"
        } else {
            "bulk-select"
        };
        let count = i18n::selection_count(self.selected, self.total);
        let bar = form::row()
            .id(id)
            .min_h(px(HEIGHT))
            .flex_none()
            .child(button(
                select,
                true,
                self.filtered.unwrap_or(self.selected < self.total),
            ))
            .child(button("bulk-clear", false, self.clearable))
            .child(form::row().flex_1().justify_end().child(form::small(count)));
        ControlGroup(gpui::div().child(bar))
    }
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn bulk_actions_can_be_focused_and_activated(cx: &mut gpui::TestAppContext) {
    struct View(usize);
    impl gpui::Render for View {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            cx: &mut Context<Self>,
        ) -> impl gpui::IntoElement {
            Selection::new(self.0, 100)
                .controls("items", cx, |v, all, _| v.0 = if all { 100 } else { 0 })
        }
    }
    let (view, w) = cx.add_window_view(|_, _| View(2));
    w.run_until_parked();
    for (key, expected) in [("enter", 100), ("space", 0)] {
        w.update(|win, cx| win.focus_next(cx));
        w.run_until_parked();
        w.update(|win, cx| win.simulate_next_frame(cx));
        w.simulate_keystrokes(key);
        w.update(|win, cx| {
            let keystroke = gpui::Keystroke::parse_with_os(key, cx.platform_info().os).unwrap();
            win.dispatch_event(
                gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
                cx,
            );
        });
        w.run_until_parked();
        assert_eq!(view.read_with(w, |v, _| v.0), expected);
    }
}
