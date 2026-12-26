use super::theme::{self, Palette};
use crate::{
    i18n::tr,
    ui::{INFO, icon, target},
};
use gpui::{Context, Div, MouseButton, Stateful, Window, prelude::*, px, rgb, rgba};

pub(super) const REGULAR_HEIGHT: f32 = 25.;

pub(super) fn control(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    focusable(target(id)).on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
}

fn focusable(element: Stateful<Div>) -> Stateful<Div> {
    element
        .role(gpui::Role::Button)
        .tab_index(0)
        .focus_visible(|s| s.border_1().border_color(rgb(theme::FOCUS)))
}

#[derive(IntoElement)]
pub(crate) struct Control(Stateful<Div>, Face);

enum Face {
    Plain,
    Link,
    CheckRow,
    Icon(&'static str),
    Info,
    #[cfg(target_os = "macos")]
    Picker,
    Input {
        focused: bool,
    },
}

impl Control {
    pub(crate) fn action(element: Stateful<Div>) -> Self {
        Self::plain(focusable(element))
    }

    pub(super) fn link(element: Stateful<Div>) -> Self {
        Self(element, Face::Link)
    }

    pub(super) fn check_row(element: Stateful<Div>) -> Self {
        Self(element, Face::CheckRow)
    }

    pub(super) fn plain(element: Stateful<Div>) -> Self {
        Self(element, Face::Plain)
    }

    #[cfg(target_os = "macos")]
    pub(super) fn picker(element: Stateful<Div>) -> Self {
        Self(element, Face::Picker)
    }

    pub(super) fn input(element: Stateful<Div>, focused: bool) -> Self {
        Self(element, Face::Input { focused })
    }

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
    fn render(self, window: &mut Window, _: &mut gpui::App) -> impl IntoElement {
        let colors = Palette::window(window);
        match self.1 {
            Face::Plain => self.0,
            Face::Link => self
                .0
                .text_color(rgb(colors.focus))
                .hover(|s| s.opacity(0.75)),
            Face::CheckRow => self.0.hover(|s| s.bg(rgba(colors.hover))),
            Face::Icon(path) => self
                .0
                .bg(rgba(colors.control))
                .hover(|s| s.bg(rgba(colors.hover)))
                .active(|s| s.bg(rgba(colors.pressed)))
                .child(icon(path, 17., colors.text)),
            #[cfg(target_os = "macos")]
            Face::Picker => self.0.hover(|s| s.bg(rgba(colors.hover))).child(
                gpui::div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .size(px(21.))
                    .bg(rgba(colors.control))
                    .child(icon("M6 9l6-6 6 6M6 15l6 6 6-6", 13., colors.secondary)),
            ),
            Face::Info => self.0.child(icon(INFO, 14., colors.secondary)),
            Face::Input { focused } => self
                .0
                .bg(rgb(colors.group))
                .border_color(rgba(colors.border))
                .when(focused, |s| s.border_color(rgb(colors.focus))),
        }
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
        .cursor_pointer();
    Control(element, Face::Info)
}

pub(crate) fn details_button(key: &'static str) -> Control {
    let element = control(key)
        .debug_selector(move || key.to_owned())
        .aria_label(tr(key))
        .flex_none()
        .flex()
        .items_center()
        .when(crate::i18n::rtl(), |s| s.flex_row_reverse())
        .gap(px(4.))
        .min_h(px(22.))
        .cursor_pointer()
        .hover(|s| s.opacity(0.75))
        .child(super::form::small(tr(key)));
    Control(element, Face::Info)
}

pub(crate) fn icon_button(label: &'static str, path: &'static str) -> Control {
    let element = control(label)
        .debug_selector(move || label.to_owned())
        .aria_label(tr(label))
        .size(px(32.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer();
    Control(element, Face::Icon(path))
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
    Wide,
    Tour {
        width: f32,
        height: f32,
        font: f32,
        quiet: bool,
    },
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
    style: ButtonStyle,
    enabled: bool,
}

impl Button {
    pub(crate) fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub(crate) fn accessible_label(mut self, key: &'static str) -> Self {
        self.element = self.element.aria_label(tr(key));
        self
    }

    pub(super) fn after_content(mut self) -> Self {
        if self.enabled {
            self.element = self.element.tab_index(2);
        }
        self
    }

    pub(super) fn help(mut self, text: String) -> Self {
        self.element = self
            .element
            .aria_description(text.clone())
            .tooltip(move |_, cx| cx.new(|_| super::form::Tip(text.clone())).into());
        self
    }

    pub(crate) fn radio_choice(mut self, selected: bool) -> Self {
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
    fn render(self, window: &mut Window, _: &mut gpui::App) -> impl IntoElement {
        let colors = Palette::window(window);
        if let ButtonSize::Tour {
            width,
            height,
            font,
            quiet,
        } = self.size
        {
            let primary = self.style == ButtonStyle::Primary;
            let el = self
                .element
                .w(px(width))
                .h(px(height))
                .px(px(4.))
                .text_size(px(font))
                .font_weight(if primary {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::MEDIUM
                })
                .whitespace_nowrap()
                .focus_visible(|s| {
                    s.border_2()
                        .border_color(rgb(if primary { colors.text } else { colors.focus }))
                        .shadow_sm()
                });
            return if !self.enabled {
                el.opacity(1.)
                    .bg(rgba(colors.control))
                    .text_color(rgb(colors.secondary))
            } else if primary {
                el.bg(rgb(theme::PRIMARY))
                    .text_color(rgb(theme::ON_PRIMARY))
                    .hover(|s| s.bg(rgb(theme::PRIMARY_HOVER)))
            } else {
                el.when(!quiet, |s| s.bg(rgba(colors.control)))
                    .text_color(rgb(if quiet { colors.secondary } else { colors.text }))
                    .hover(|s| s.bg(rgba(colors.hover)))
                    .active(|s| s.bg(rgba(colors.pressed)))
            };
        }
        let el = match self.style {
            ButtonStyle::Normal => self
                .element
                .bg(rgba(colors.control))
                .when(!self.enabled, |s| s.text_color(rgb(colors.disabled)))
                .when(self.enabled, |s| {
                    s.hover(|s| s.bg(rgba(colors.hover)))
                        .active(|s| s.bg(rgba(colors.pressed)))
                }),
            style => {
                let (base, hover) = if style == ButtonStyle::Destructive {
                    (0xd73530, 0xb72d28)
                } else {
                    (theme::PRIMARY, theme::PRIMARY_HOVER)
                };
                self.element
                    .bg(rgb(base))
                    .text_color(rgb(theme::ON_PRIMARY))
                    .when(self.enabled, |s| s.hover(|s| s.bg(rgb(hover))))
            }
        };
        match self.size {
            ButtonSize::Regular | ButtonSize::Tour { .. } => el,
            ButtonSize::Compact => el.px(px(7.)),
            ButtonSize::Dialog => el.flex_1().h(px(30.)),
            ButtonSize::Header => el.flex_none().h(px(29.)).px(px(14.)).text_size(px(13.)),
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
    titled(id, key, title(key), style, state)
}

pub(super) fn title(key: &'static str) -> String {
    if let Some(label) = key.strip_prefix('@') {
        label.to_owned()
    } else if matches!(key, "ZIP" | "7z" | "×" | "+" | "‹" | "›" | "✓") {
        key.into()
    } else {
        tr(key)
    }
}

pub(crate) fn counted_submit<T: 'static>(
    id: &'static str,
    key: &'static str,
    count: usize,
    blocked: Option<&'static str>,
    cx: &Context<T>,
    f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Button {
    let title = crate::i18n::counted(key, count);
    let mut button = titled(
        id,
        id,
        title.clone(),
        ButtonStyle::Primary,
        blocked.is_none().into(),
    );
    if let Some(reason) = blocked {
        button.element = button
            .element
            .aria_label(format!("{title}. {}", tr(reason)))
            .tooltip(move |_, cx| cx.new(|_| super::form::Tip(tr(reason))).into());
    }
    button.on_click(cx.listener(move |v, _, w, cx| f(v, w, cx)))
}

pub(super) fn titled(
    id: impl Into<gpui::ElementId>,
    key: &'static str,
    title: String,
    style: ButtonStyle,
    state: ButtonState,
) -> Button {
    let enabled = state == ButtonState::Enabled;
    let id = id.into();
    let el = if enabled {
        control(id).cursor_pointer()
    } else {
        target(id)
            .role(gpui::Role::Button)
            .when(style != ButtonStyle::Normal, |s| s.opacity(0.45))
            .cursor_default()
    };
    let element = el
        .debug_selector(move || key.to_owned())
        .aria_label(title.clone())
        .flex()
        .justify_center()
        .items_center()
        .rounded_full()
        .min_h(px(REGULAR_HEIGHT))
        .px(px(10.))
        .text_size(px(12.))
        .child(title);
    Button {
        element,
        enabled,
        style,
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
