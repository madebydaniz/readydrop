pub(crate) use super::button::{
    Button, ButtonSize, ButtonState, ButtonStyle, Control, action, button, submit,
};
pub(crate) use super::selection::Selection;
pub(crate) use super::theme::dark;
use super::theme::{self, Palette};
use super::{button::control, paragraph};
use crate::i18n::{rtl, tr};
use gpui::{
    Context, Div, FocusHandle, FontWeight, Stateful, Window, div, prelude::*, px, rgb, rgba,
};
mod popover;
pub(crate) use popover::help_popover;

#[derive(IntoElement)]
pub(crate) struct ControlGroup(pub(super) Div);

impl RenderOnce for ControlGroup {
    fn render(self, _: &mut Window, _: &mut gpui::App) -> impl IntoElement {
        self.0
    }
}

const INSET: f32 = 12.;
const ROW_GAP: f32 = 6.;
const FIELD_HEIGHT: f32 = 40.;
pub(crate) const LINE_HEIGHT: f32 = 18.;
const SECTION_GAP: f32 = 10.;
const HEADER_HEIGHT: f32 = 36.;

// Inline shelves have a one-point border around the padded form.
pub(crate) const INLINE_CHROME: f32 = 2. * (INSET + 1.) + HEADER_HEIGHT + SECTION_GAP;
pub(crate) fn shell(focus: &FocusHandle, dark: bool) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(SECTION_GAP))
        .text_size(px(13.))
        .line_height(px(LINE_HEIGHT))
        .track_focus(focus)
        .text_color(rgb(Palette::new(dark).text))
}
pub(crate) fn line() -> Div {
    div()
        .flex()
        .items_center()
        .when(rtl(), |s| s.flex_row_reverse())
}

pub(crate) fn row() -> Div {
    line().gap(px(ROW_GAP))
}
#[derive(PartialEq)]
pub(crate) enum SwitchStyle {
    Form,
    Preference,
}
pub(crate) fn switch(label: &'static str, checked: bool, style: SwitchStyle) -> Control {
    let content = control(label)
        .debug_selector(move || label.to_owned())
        .role(gpui::Role::CheckBox)
        .aria_toggled(if checked {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .aria_label(tr(label))
        .w(px(36.))
        .h(px(17.))
        .flex()
        .items_center()
        .px(px(2.))
        .cursor_pointer()
        .bg(rgba(0x88888855))
        .rounded_full()
        .when(checked, |s| s.bg(rgb(theme::PRIMARY)))
        .when(checked != (style == SwitchStyle::Form && rtl()), |s| {
            s.justify_end()
        })
        .child(
            div()
                .rounded_full()
                .h(px(13.))
                .w(px(20.))
                .bg(rgb(theme::ON_PRIMARY))
                .when(style == SwitchStyle::Form, |s| s.shadow_sm()),
        );
    Control::plain(content)
}
pub(crate) fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(9.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(rgba(theme::CARD))
}
pub(crate) fn heading(text: impl Into<String>) -> Div {
    label(text).font_weight(FontWeight::SEMIBOLD).truncate()
}

pub(crate) fn summary(text: String) -> ControlGroup {
    ControlGroup(
        div().flex_1().min_w_0().child(
            small(text.clone())
                .truncate()
                .id("summary")
                .aria_label(text.clone())
                .tooltip(move |_, cx| cx.new(|_| Tip(text.clone())).into()),
        ),
    )
}

pub(super) struct Tip(pub String);
impl gpui::Render for Tip {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        bubble(&Palette::window(w))
            .max_w(px(280.))
            .child(self.0.clone())
    }
}

fn bubble(colors: &Palette) -> Div {
    card()
        .p(px(9.))
        .shadow_lg()
        .border_1()
        .border_color(rgba(colors.border))
        .text_color(rgb(colors.text))
        .bg(rgb(colors.surface))
        .text_size(px(12.))
        .line_height(px(17.))
        .when(rtl(), |s| s.text_right())
}

pub(crate) fn help(
    summary: &'static str,
    details: &'static str,
    open: bool,
    dark: bool,
    toggle: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> ControlGroup {
    let info = super::button::info_button(details).on_click(toggle);
    ControlGroup(
        row()
            .relative()
            .flex_none()
            .child(small(tr(summary)).min_w_0().flex_1().truncate())
            .child(info)
            .when(open, |r| {
                r.child(
                    bubble(&Palette::new(dark))
                        .absolute()
                        .bottom(px(26.))
                        .w(px(288.))
                        .when(rtl(), |s| s.right_0())
                        .when(!rtl(), |s| s.left_0())
                        .debug_selector(|| "help-details".into())
                        .child(tr(details)),
                )
            }),
    )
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
pub(crate) fn toggle<T: 'static>(
    key: &'static str,
    checked: bool,
    cx: &Context<T>,
    f: impl Fn(&mut T, &mut Context<T>) + 'static,
) -> Div {
    row().child(label(tr(key))).child(
        switch(key, checked, SwitchStyle::Form).on_click(cx.listener(move |s, _, _, cx| f(s, cx))),
    )
}
fn back_button<T: 'static>(
    close: fn(&mut T, &mut Window, &mut Context<T>),
    dark: bool,
    cx: &Context<T>,
) -> Stateful<Div> {
    let colors = Palette::new(dark);
    let arrow = super::navigation::chevron(false);
    control("arc-return")
        .debug_selector(|| "arc-return".into())
        .aria_label(tr("arc-return"))
        .size(px(32.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(rgba(colors.control))
        .hover(|s| s.bg(rgba(colors.hover)))
        .child(crate::icon(arrow, 16., colors.secondary))
        .on_click(cx.listener(move |s, _, w, cx| close(s, w, cx)))
}
pub(crate) fn header<T: 'static>(
    subtitle: impl IntoElement,
    close: fn(&mut T, &mut Window, &mut Context<T>),
    title: &'static str,
    submit: Option<Button>,
    dark: bool,
    cx: &Context<T>,
) -> ControlGroup {
    let content = row()
        .flex_none()
        .h(px(HEADER_HEIGHT))
        .gap(px(8.))
        .child(back_button(close, dark, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(rtl(), |s| s.text_right())
                .child(div().font_weight(FontWeight::SEMIBOLD).child(tr(title)))
                .child(subtitle),
        )
        .when_some(submit, |row, button| {
            row.child(button.size(ButtonSize::Header))
        });
    ControlGroup(content)
}

#[cfg(all(test, debug_assertions))]
pub(crate) fn click(w: &mut gpui::VisualTestContext, key: &'static str) {
    let bounds = w
        .debug_bounds(key)
        .unwrap_or_else(|| panic!("missing {key}"));
    w.simulate_click(bounds.center(), Default::default());
    w.run_until_parked();
}

#[cfg(all(test, debug_assertions))]
pub(crate) fn activate_key(w: &mut gpui::VisualTestContext, key: &'static str) {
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
}

pub(crate) fn inline(focus: &FocusHandle, dark: bool) -> Div {
    surface(shell(focus, dark), dark)
}
pub(crate) fn surface(content: Div, dark: bool) -> Div {
    content
        .size_full()
        .p(px(INSET))
        .bg(rgb(Palette::new(dark).surface))
}

pub(crate) fn loading(key: &'static str) -> Div {
    use gpui::{Animation, AnimationExt, Transformation, percentage, svg};
    use std::time::Duration;
    let spinner = svg()
        .size(px(22.))
        .text_color(rgb(0x87878c))
        .data(
            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                <circle cx="12" cy="12" r="9" stroke="black" stroke-width="2.5"
                    stroke-dasharray="42 16" stroke-linecap="round" fill="none"/>
            </svg>"#,
        )
        .with_animation(
            key,
            Animation::new(Duration::from_millis(850)).repeat(),
            |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta))),
        );
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(spinner)
        .child(div().text_size(px(12.)).opacity(0.65).child(tr(key)))
}

pub(crate) fn validation(text: impl Into<String>) -> Div {
    small(text).text_color(rgb(0xd24739)).opacity(1.)
}

pub(crate) fn section() -> Div {
    card().gap_0().py(px(2.))
}

// A wide inline picker gets a dedicated line for the same controls on every font.
pub(crate) const WIDE_PICKER_EXTRA: f32 = if cfg!(target_os = "macos") {
    0.
} else {
    LINE_HEIGHT + ROW_GAP + super::button::REGULAR_HEIGHT - FIELD_HEIGHT
};

pub(crate) fn wide_picker(key: &'static str, picker: ControlGroup) -> Div {
    if cfg!(target_os = "macos") {
        field_row(key).child(picker)
    } else {
        div()
            .flex()
            .flex_col()
            .gap(px(ROW_GAP))
            .child(label(tr(key)).flex_none())
            .child(picker)
    }
}

pub(crate) fn field_row(key: &'static str) -> Div {
    row()
        .min_h(px(FIELD_HEIGHT))
        .flex_wrap()
        .child(label(tr(key)).min_w(px(84.)))
}

pub(crate) fn divider() -> Div {
    div().h(px(1.)).flex_none().bg(rgba(0x8888882b))
}
pub(crate) fn radio(key: &'static str, checked: bool) -> Control {
    let content = control(key)
        .debug_selector(move || key.into())
        .aria_label(tr(key))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(5.))
        .when(rtl(), |s| s.flex_row_reverse())
        .child(
            div()
                .size(px(16.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(if checked {
                    rgba((theme::PRIMARY << 8) | 0xff)
                } else {
                    rgba(0x88888832)
                })
                .when(checked, |s| {
                    s.child(div().rounded_full().size(px(5.)).bg(rgb(theme::ON_PRIMARY)))
                }),
        )
        .child(tr(key));
    Control::plain(content)
}

pub(crate) fn tab(backwards: bool, w: &mut Window, cx: &mut gpui::App) {
    if backwards {
        w.focus_prev(cx)
    } else {
        w.focus_next(cx)
    }
    cx.stop_propagation();
}

pub(crate) fn subtitle_action<T: 'static>(
    count: String,
    key: &'static str,
    cx: &Context<T>,
    f: impl Fn(&mut T, &mut Context<T>) + 'static,
) -> ControlGroup {
    let content = row()
        .text_size(px(11.5))
        .line_height(px(16.))
        .child(small(count))
        .child(small("·"))
        .child(Control::link(
            control(key)
                .debug_selector(move || key.into())
                .aria_label(tr(key))
                .cursor_pointer()
                .child(tr(key))
                .on_click(cx.listener(move |v, _, _, cx| f(v, cx))),
        ));
    ControlGroup(content)
}

pub(crate) fn stack() -> Div {
    div().flex().flex_col().gap(px(SECTION_GAP))
}
pub(crate) fn scroll(id: &'static str, handle: &gpui::ScrollHandle) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(handle)
}
pub(crate) fn measured_body(body: Div, changed: impl Fn(f32, &mut gpui::App) + 'static) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w_full()
        .on_children_prepainted(move |children, _, cx| {
            if let Some(bounds) = children.first() {
                changed(f32::from(bounds.size.height).ceil() + INLINE_CHROME, cx)
            }
        })
        .child(
            body.flex_none()
                .id("inline-body")
                .debug_selector(|| "inline-body".into()),
        )
}
pub(crate) fn toggle_row<T: 'static>(
    key: &'static str,
    checked: bool,
    cx: &Context<T>,
    f: impl Fn(&mut T, &mut Context<T>) + 'static,
) -> Div {
    toggle(key, checked, cx, f).min_h(px(40.))
}

pub(crate) fn check(checked: bool) -> Div {
    div()
        .size(px(16.))
        .flex_none()
        .rounded(px(5.))
        .bg(rgba(0x88888832))
        .when(checked, |s| {
            s.bg(rgb(theme::PRIMARY))
                .child(crate::icon("M5 12l5 5L19 6", 16., theme::ON_PRIMARY))
        })
}

pub(crate) fn drag_file(
    name: String,
    icon: impl IntoElement,
    size: String,
    batch: crate::transfer::Batch,
) -> Control {
    let source = crate::ui::target("drag-file")
        .debug_selector(|| "drag-file".into())
        .aria_label(name.clone())
        .child(
            row()
                .child(icon)
                .child(heading(ltr(name)))
                .child(small(size)),
        );
    Control::plain(crate::transfer::draggable(source, batch))
}

pub(crate) fn check_row(id: impl Into<gpui::ElementId>, title: String, on: bool) -> Control {
    Control::check_row(
        control(id)
            .flex()
            .items_center()
            .gap(px(ROW_GAP))
            .when(rtl(), |s| s.flex_row_reverse())
            .role(gpui::Role::CheckBox)
            .aria_toggled(if on {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .min_h(px(33.))
            .cursor_pointer()
            .rounded(px(7.))
            .aria_label(title.clone())
            .child(label(title).truncate())
            .child(check(on)),
    )
}

pub(crate) fn checkbox(key: &'static str, checked: bool) -> Control {
    let content = control(key)
        .debug_selector(move || key.into())
        .role(gpui::Role::CheckBox)
        .aria_label(tr(key))
        .aria_toggled(if checked {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .cursor_pointer()
        .flex()
        .gap_2()
        .items_center()
        .when(rtl(), |row| row.flex_row_reverse())
        .child(check(checked))
        .child(tr(key));
    Control::plain(content)
}

pub(crate) const TAG_LABELS: [&str; 8] = [
    "tags-location",
    "tags-time",
    "tags-device",
    "tags-author",
    "tags-description",
    "tags-keywords",
    "tags-software",
    "tags-rights",
];
pub(crate) fn metadata_checklist<T: 'static>(
    values: [bool; 8],
    cx: &Context<T>,
    set: fn(&mut T, [bool; 8], &mut Context<T>),
) -> Div {
    checklist("metadata-bulk", TAG_LABELS, values, cx, set)
}
pub(crate) fn checklist<T: 'static, const N: usize>(
    id: &'static str,
    keys: [&'static str; N],
    values: [bool; N],
    cx: &Context<T>,
    set: fn(&mut T, [bool; N], &mut Context<T>),
) -> Div {
    let count = values.iter().filter(|v| **v).count();
    let mut group = section()
        .child(
            Selection::new(count, values.len())
                .controls(id, cx, move |v, all, cx| set(v, [all; N], cx)),
        )
        .child(divider());
    for (i, key) in keys.into_iter().enumerate() {
        if i > 0 {
            group = group.child(divider())
        }
        let check = checkbox(key, values[i]).on_click(cx.listener(move |v, _, _, cx| {
            let mut next = values;
            next[i] ^= true;
            set(v, next, cx);
            cx.notify()
        }));
        group = group.child(row().min_h(px(33.)).child(check));
    }
    group
}
