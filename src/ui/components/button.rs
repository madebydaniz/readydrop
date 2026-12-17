use crate::{
    i18n::tr,
    ui::{INFO, INK, icon, target},
};
use gpui::{Context, Div, MouseButton, Stateful, Window, prelude::*, px, rgb, rgba};

pub(super) fn control(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    target(id)
        .role(gpui::Role::Button)
        .tab_index(0)
        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
        .focus_visible(|s| s.border_1().border_color(rgb(0x087aff)))
}

#[derive(IntoElement)]
pub(crate) struct Control(pub(super) Stateful<Div>);

impl Control {
    pub(crate) fn on_click(
        mut self,
        listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Self {
        self.0 = self.0.on_click(listener);
        self
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn on_hover(
        mut self,
        listener: impl Fn(&bool, &mut Window, &mut gpui::App) + 'static,
    ) -> Self {
        self.0 = self.0.on_hover(listener);
        self
    }

    pub(crate) fn tooltip(
        mut self,
        build: impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView + 'static,
    ) -> Self {
        self.0 = self
            .0
            .tooltip_show_delay(std::time::Duration::from_millis(150))
            .hoverable_tooltip(build);
        self
    }
}

impl RenderOnce for Control {
    fn render(self, _: &mut Window, _: &mut gpui::App) -> impl IntoElement {
        self.0
    }
}

pub(crate) fn info_button(key: &'static str) -> Control {
    let element = target(key)
        .debug_selector(|| key.to_owned())
        .aria_label(tr(key))
        .size(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(icon(INFO, 14., 0x87878b));
    Control(element)
}

pub(crate) fn icon_button(label: &'static str, path: &str) -> Control {
    let element = target(label)
        .debug_selector(move || label.to_owned())
        .aria_label(tr(label))
        .size(px(32.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(rgba(0x00000015))
        .hover(|s| s.bg(rgba(0x00000025)))
        .active(|s| s.bg(rgba(0x00000033)))
        .child(icon(path, 17., INK));
    Control(element)
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ButtonStyle {
    Normal,
    Primary,
    Destructive,
}

pub(crate) enum ButtonSize {
    Regular,
    Compact,
    Dialog,
    Header,
    #[cfg(target_os = "macos")]
    Wide,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ButtonState {
    Enabled,
    Disabled,
    Loading,
}

impl From<bool> for ButtonState {
    fn from(enabled: bool) -> Self {
        if enabled {
            Self::Enabled
        } else {
            Self::Disabled
        }
    }
}

#[derive(IntoElement)]
pub(crate) struct Button {
    element: Stateful<Div>,
    size: ButtonSize,
    enabled: bool,
}

impl Button {
    pub(crate) fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn accessible_label(mut self, key: &'static str) -> Self {
        self.element = self.element.aria_label(tr(key));
        self
    }

    #[cfg(any(not(target_os = "macos"), all(test, debug_assertions)))]
    pub(super) fn radio_choice(mut self, selected: bool) -> Self {
        self.element = self
            .element
            .role(gpui::Role::RadioButton)
            .aria_toggled(if selected {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            });
        self
    }

    pub(crate) fn on_click(
        mut self,
        listener: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Self {
        if self.enabled {
            self.element = self.element.on_click(listener);
        }
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, _: &mut gpui::App) -> impl IntoElement {
        let el = self.element;
        match self.size {
            ButtonSize::Regular => el,
            ButtonSize::Compact => el.px(px(7.)),
            ButtonSize::Dialog => el.flex_1().h(px(30.)),
            ButtonSize::Header => el.flex_none().h(px(29.)).px(px(14.)).text_size(px(13.)),
            #[cfg(target_os = "macos")]
            ButtonSize::Wide => el.min_w(px(76.)),
        }
    }
}

pub(crate) fn secondary(id: impl Into<gpui::ElementId>, key: &'static str) -> Button {
    button(id, key, ButtonStyle::Normal)
}

pub(crate) fn button(
    id: impl Into<gpui::ElementId>,
    key: &'static str,
    style: ButtonStyle,
) -> Button {
    with_state(id, key, style, ButtonState::Enabled)
}

pub(crate) fn dialog(key: &'static str, primary: bool) -> Button {
    button(
        key,
        key,
        if primary {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Normal
        },
    )
    .size(ButtonSize::Dialog)
}

pub(crate) fn submit<T: 'static>(
    id: &'static str,
    key: &'static str,
    state: impl Into<ButtonState>,
    cx: &Context<T>,
    f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Button {
    with_state(id, key, ButtonStyle::Primary, state.into())
        .on_click(cx.listener(move |v, _, w, cx| f(v, w, cx)))
}

pub(crate) fn with_state(
    id: impl Into<gpui::ElementId>,
    key: &'static str,
    style: ButtonStyle,
    state: ButtonState,
) -> Button {
    let title = if matches!(key, "ZIP" | "7z" | "×" | "+" | "‹" | "›" | "✓") {
        key.into()
    } else {
        tr(key)
    };
    let enabled = state == ButtonState::Enabled;
    let id = id.into();
    let el = if enabled {
        control(id).cursor_pointer()
    } else {
        target(id)
            .role(gpui::Role::Button)
            .opacity(0.45)
            .cursor_default()
    };
    let element = el
        .debug_selector(move || key.to_owned())
        .aria_label(title.clone())
        .flex()
        .justify_center()
        .items_center()
        .rounded_full()
        .min_h(px(25.))
        .px(px(10.))
        .text_size(px(12.))
        .when(style != ButtonStyle::Normal, |s| {
            let (base, hover) = match style {
                ButtonStyle::Destructive => (0xd73530, 0xb72d28),
                _ => (0x087aff, 0x006be2),
            };
            s.bg(rgb(base))
                .text_color(rgb(0xffffff))
                .when(enabled, |s| s.hover(|s| s.bg(rgb(hover))))
        })
        .when(style == ButtonStyle::Normal, |s| {
            s.bg(rgba(0x88888826))
                .when(enabled, |s| s.hover(|s| s.bg(rgba(0x88888847))))
        })
        .child(title);
    Button {
        element,
        enabled,
        size: ButtonSize::Regular,
    }
}

pub(crate) fn action<T: 'static>(
    key: &'static str,
    active: bool,
    cx: &Context<T>,
    f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Button {
    button(
        key,
        key,
        if active {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Normal
        },
    )
    .on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn header_owns_action_size_and_only_enabled_submits_fire(cx: &mut gpui::TestAppContext) {
    use super::form;
    struct Panel(ButtonState, usize);
    impl Render for Panel {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let send = submit("probe", "done", self.0, cx, |view, _, _| view.1 += 1)
                .size(ButtonSize::Compact);
            form::header(
                gpui::div(),
                |_, _, _| {},
                "arc-create",
                Some(send),
                false,
                cx,
            )
        }
    }

    let (panel, w) = cx.add_window_view(|_, _| Panel(ButtonState::Loading, 0));
    for state in [
        ButtonState::Loading,
        ButtonState::Disabled,
        ButtonState::Enabled,
    ] {
        panel.update(w, |view, cx| {
            view.0 = state;
            cx.notify();
        });
        w.run_until_parked();
        assert_eq!(w.debug_bounds("done").unwrap().size.height, px(29.));
        form::click(w, "done");
        assert_eq!(
            panel.read_with(w, |view, _| view.1),
            usize::from(state == ButtonState::Enabled)
        );
    }
}
