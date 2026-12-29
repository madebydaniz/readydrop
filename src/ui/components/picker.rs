mod actions;
pub(super) use actions::ActionMenu;
use gpui::{App, Context, Div, prelude::*};

#[cfg(target_os = "macos")]
use {
    crate::macos::menu,
    std::{cell::Cell, rc::Rc},
};

pub(crate) fn choice_label(label: &str) -> String {
    match label {
        "quick-look" => "Quick Look".into(),
        name if name.starts_with('@') => name[1..].into(),
        "shift" => "Shift".into(),
        "command" => "Command".into(),
        "control" => "Control".into(),
        _ => crate::i18n::tr(label),
    }
}

#[derive(Default)]
pub(crate) struct Pickers {
    #[cfg(target_os = "linux")]
    inline_fallback: std::rc::Rc<std::cell::Cell<bool>>,
    #[cfg(target_os = "macos")]
    dismissal: Rc<Cell<Option<menu::Dismissal>>>,
}

impl Pickers {
    pub(crate) fn scope(&self, root: Div) -> Div {
        #[cfg(target_os = "macos")]
        {
            let mouse = self.dismissal.clone();
            let key = self.dismissal.clone();
            root.capture_any_mouse_down(move |_, _, cx| {
                if mouse.take().is_some_and(menu::Dismissal::consumed) {
                    cx.stop_propagation();
                }
            })
            .capture_key_down(move |_, _, cx| {
                if key.take().is_some_and(menu::Dismissal::consumed) {
                    cx.stop_propagation();
                }
            })
        }
        #[cfg(not(target_os = "macos"))]
        root
    }

    pub(crate) fn field<V: 'static, T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        selected: T,
        choices: &'static [(T, &'static str)],
        cx: &Context<V>,
        change: fn(&mut V, T),
    ) -> super::form::ControlGroup {
        let view = cx.weak_entity();
        self.select(id, selected, choices, move |value, cx| {
            let _ = view.update(cx, |v, cx| {
                change(v, value);
                cx.notify();
            });
        })
    }

    pub(crate) fn select<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        selected: T,
        choices: &'static [(T, &'static str)],
        apply: impl Fn(T, &mut App) + Clone + 'static,
    ) -> super::form::ControlGroup {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            use gpui::{div, px};
            #[cfg(target_os = "linux")]
            let fallback = self.inline_fallback.clone();
            #[cfg(target_os = "linux")]
            if fallback.get() {
                return super::form::ControlGroup(inline(id, selected, choices, apply));
            }
            let key = choices
                .iter()
                .find(|(value, _)| *value == selected)
                .unwrap_or(&choices[0])
                .1;
            #[cfg(target_os = "macos")]
            let dismissal = self.dismissal.clone();
            let trigger = super::button::control(id)
                .debug_selector(move || id.to_owned())
                .aria_label(choice_label(key))
                .flex()
                .items_center()
                .gap(px(10.))
                .cursor_pointer()
                .rounded_full()
                .when(crate::i18n::rtl(), |s| s.flex_row_reverse())
                .child(choice_label(key))
                .on_click(move |_event, w, cx| {
                    let apply = apply.clone();
                    #[cfg(target_os = "linux")]
                    if !crate::platform::menu::choose_value(
                        choices,
                        selected,
                        _event,
                        move |value, _, cx| apply(value, cx),
                        w,
                        cx,
                    ) {
                        fallback.set(true);
                        w.refresh();
                    }
                    #[cfg(target_os = "macos")]
                    dismissal.set(menu::choose_value(
                        choices,
                        Some(selected),
                        move |value, _, cx| apply(value, cx),
                        _event.position(),
                        w,
                        cx,
                    ));
                });
            super::form::ControlGroup(div().flex().child(super::button::Control::picker(trigger)))
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        super::form::ControlGroup(inline(id, selected, choices, apply))
    }
}

#[cfg(any(not(target_os = "macos"), all(test, debug_assertions)))]
fn inline<T: Copy + PartialEq + 'static>(
    id: &'static str,
    selected: T,
    choices: &'static [(T, &'static str)],
    apply: impl Fn(T, &mut App) + Clone + 'static,
) -> Div {
    use super::button::{ButtonStyle, button};
    super::form::row()
        .flex_wrap()
        .children(choices.iter().map(|&(value, key)| {
            let set = apply.clone();
            let style = if value == selected {
                ButtonStyle::Primary
            } else {
                ButtonStyle::Normal
            };
            button((gpui::ElementId::from(id), key), key, style)
                .radio_choice(value == selected)
                .on_click(move |_, _, cx| set(value, cx))
        }))
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use gpui::{Render, Window};
    struct Choice(bool);
    impl Render for Choice {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let view = cx.weak_entity();
            inline(
                "quick-axis",
                self.0,
                &[(false, "flow-width"), (true, "flow-height")],
                move |value, cx| {
                    view.update(cx, |v, cx| {
                        v.0 = value;
                        cx.notify()
                    })
                    .unwrap();
                },
            )
        }
    }
    #[gpui::test]
    fn inline_choices_switch_in_place(cx: &mut gpui::TestAppContext) {
        let (panel, w) = cx.add_window_view(|_, _| Choice(false));
        w.run_until_parked();
        for (key, value) in [("flow-height", true), ("flow-width", false)] {
            crate::ui::components::form::click(w, key);
            assert_eq!(panel.read_with(w, |p, _| p.0), value);
        }
    }
}
