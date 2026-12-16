use super::{paragraph, target};
use crate::i18n::{rtl, tr};
use gpui::{
    Context, Div, FocusHandle, FontWeight, Stateful, Window, WindowAppearance, div, prelude::*, px,
    rgb, rgba,
};

pub(crate) fn dark(window: &Window) -> bool {
    matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}
pub(crate) fn shell(focus: &FocusHandle, dark: bool) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .text_size(px(13.))
        .line_height(px(18.))
        .track_focus(focus)
        .text_color(rgb(if dark { 0xf6f6f7 } else { 0x262628 }))
}
pub(crate) fn line() -> Div {
    div()
        .flex()
        .items_center()
        .when(rtl(), |s| s.flex_row_reverse())
}

pub(crate) fn row() -> Div {
    line().gap(px(6.))
}
#[derive(PartialEq)]
pub(crate) enum SwitchStyle {
    Form,
    #[cfg(target_os = "macos")]
    Preference,
}
pub(crate) fn switch(label: &'static str, checked: bool, style: SwitchStyle) -> Stateful<Div> {
    target(label)
        .aria_label(tr(label))
        .w(px(36.))
        .h(px(17.))
        .flex()
        .items_center()
        .px(px(2.))
        .cursor_pointer()
        .bg(rgba(0x88888855))
        .rounded_full()
        .when(checked, |s| s.bg(rgb(0x087aff)))
        .when(checked != (style == SwitchStyle::Form && rtl()), |s| {
            s.justify_end()
        })
        .child(
            div()
                .rounded_full()
                .h(px(13.))
                .w(px(20.))
                .bg(rgb(0xffffff))
                .when(style == SwitchStyle::Form, |s| s.shadow_sm()),
        )
}
pub(crate) fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(9.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(rgba(0x88889013))
}
pub(crate) fn label(text: impl Into<String>) -> Div {
    div()
        .min_w_0()
        .flex_1()
        .when(rtl(), |s| s.text_right())
        .child(text.into())
}
pub(crate) fn ltr(text: String) -> String {
    if rtl() {
        format!("\u{2066}{text}\u{2069}")
    } else {
        text
    }
}

pub(crate) fn small(text: impl Into<String>) -> Div {
    div()
        .text_size(px(11.5))
        .line_height(px(16.))
        .opacity(0.75)
        .when(rtl(), |s| s.text_right())
        .child(text.into())
}
pub(crate) fn hint(text: String) -> gpui::AnyElement {
    if !rtl() {
        return small(text).into_any_element();
    }
    div()
        .text_size(px(11.5))
        .line_height(px(16.))
        .opacity(0.75)
        .id(gpui::SharedString::from(text.clone()))
        .aria_label(text.clone())
        .child(paragraph::Paragraph(text))
        .into_any_element()
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ButtonStyle {
    Normal,
    Primary,
    Destructive,
}

pub(crate) fn button(
    id: impl Into<gpui::ElementId>,
    key: &'static str,
    style: ButtonStyle,
) -> Stateful<Div> {
    let title = if matches!(key, "ZIP" | "7z" | "×" | "+" | "‹" | "›") {
        key.into()
    } else {
        tr(key)
    };
    target(id)
        .debug_selector(move || key.to_owned())
        .aria_label(title.clone())
        .cursor_pointer()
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
                .hover(|s| s.bg(rgb(hover)))
        })
        .when(style == ButtonStyle::Normal, |s| {
            s.bg(rgba(0x88888826)).hover(|s| s.bg(rgba(0x88888847)))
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
pub(crate) fn toggle<T: 'static>(
    key: &'static str,
    checked: bool,
    cx: &Context<T>,
    f: impl Fn(&mut T, &mut Context<T>) + 'static,
) -> Div {
    row().child(label(tr(key))).child(
        switch(key, checked, SwitchStyle::Form)
            .debug_selector(move || key.to_owned())
            .on_click(cx.listener(move |s, _, _, cx| f(s, cx))),
    )
}
pub(crate) fn back_button<T: 'static>(
    close: fn(&mut T, &mut Window, &mut Context<T>),
    dark: bool,
    cx: &Context<T>,
) -> Stateful<Div> {
    let arrow = if rtl() {
        "M9 5l7 7-7 7"
    } else {
        "M15 5l-7 7 7 7"
    };
    target("arc-return")
        .debug_selector(|| "arc-return".into())
        .aria_label(tr("arc-return"))
        .size(px(32.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(rgba(0x88888826))
        .hover(|s| s.bg(rgba(0x88888847)))
        .child(crate::icon(
            arrow,
            16.,
            if dark { 0xf6f6f7 } else { 0x555558 },
        ))
        .on_click(cx.listener(move |s, _, w, cx| close(s, w, cx)))
}
pub(crate) fn header<T: 'static>(
    subtitle: String,
    close: fn(&mut T, &mut Window, &mut Context<T>),
    title: &'static str,
    submit: Stateful<Div>,
    dark: bool,
    cx: &Context<T>,
) -> Div {
    row()
        .flex_none()
        .h(px(36.))
        .gap(px(8.))
        .child(back_button(close, dark, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(rtl(), |s| s.text_right())
                .child(div().font_weight(FontWeight::SEMIBOLD).child(tr(title)))
                .child(small(subtitle)),
        )
        .child(submit.h(px(29.)).px(px(14.)).text_size(px(13.)))
}

#[cfg(all(test, debug_assertions))]
pub(crate) fn click(w: &mut gpui::VisualTestContext, key: &'static str) {
    let bounds = w
        .debug_bounds(key)
        .unwrap_or_else(|| panic!("missing {key}"));
    w.simulate_click(bounds.center(), Default::default());
    w.run_until_parked();
}

pub(crate) fn inline(focus: &FocusHandle, dark: bool) -> Div {
    shell(focus, dark)
        .size_full()
        .p(px(12.))
        .bg(rgb(if dark { 0x29292c } else { 0xfafafa }))
}
