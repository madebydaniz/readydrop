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

pub(crate) fn info_button(key: &'static str) -> Stateful<Div> {
    target(key)
        .debug_selector(|| key.to_owned())
        .aria_label(tr(key))
        .size(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(icon(INFO, 14., 0x87878b))
}

pub(crate) fn icon_button(label: &'static str, path: &str) -> Stateful<Div> {
    target(label)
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
        .child(icon(path, 17., INK))
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ButtonStyle {
    Normal,
    Primary,
    Destructive,
}

pub(crate) fn secondary(id: impl Into<gpui::ElementId>, key: &'static str) -> Stateful<Div> {
    button(id, key, ButtonStyle::Normal)
}
pub(super) fn header_size(el: Stateful<Div>) -> Stateful<Div> {
    el.flex_none().h(px(29.)).px(px(14.)).text_size(px(13.))
}

pub(crate) fn button(
    id: impl Into<gpui::ElementId>,
    key: &'static str,
    style: ButtonStyle,
) -> Stateful<Div> {
    styled(id, key, style, true)
}

pub(crate) fn compact(
    id: impl Into<gpui::ElementId>,
    key: &'static str,
    enabled: bool,
) -> Stateful<Div> {
    styled(id, key, ButtonStyle::Normal, enabled).px(px(7.))
}

pub(crate) fn dialog(key: &'static str, primary: bool) -> Stateful<Div> {
    button(
        key,
        key,
        if primary {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Normal
        },
    )
    .flex_1()
    .h(px(30.))
}

pub(crate) fn submit<T: 'static>(
    id: &'static str,
    key: &'static str,
    enabled: bool,
    cx: &Context<T>,
    f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Stateful<Div> {
    styled(id, key, ButtonStyle::Primary, enabled).when(enabled, |s| {
        s.on_click(cx.listener(move |v, _, w, cx| f(v, w, cx)))
    })
}

pub(crate) fn styled(
    id: impl Into<gpui::ElementId>,
    key: &'static str,
    style: ButtonStyle,
    enabled: bool,
) -> Stateful<Div> {
    let title = if matches!(key, "ZIP" | "7z" | "×" | "+" | "‹" | "›" | "✓") {
        key.into()
    } else {
        tr(key)
    };
    let id = id.into();
    let el = if enabled {
        control(id).cursor_pointer()
    } else {
        target(id).opacity(0.45).cursor_default()
    };
    el.debug_selector(move || key.to_owned())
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
        .child(title)
}
pub(crate) fn action<T: 'static>(
    key: &'static str,
    active: bool,
    cx: &Context<T>,
    f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Stateful<Div> {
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
