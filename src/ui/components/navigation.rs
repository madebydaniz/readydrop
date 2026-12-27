use super::{
    button::{Control, control, title},
    form::{self, ControlGroup, Tip},
    theme::Palette,
};
use crate::{
    i18n::{rtl, tr},
    ui::{icon, target},
};
use gpui::{Context, Role, Toggled, prelude::*, px, rgb, rgba};

pub(super) fn chevron(forward: bool) -> &'static str {
    if forward != rtl() {
        "M9 5l7 7-7 7"
    } else {
        "M15 5l-7 7 7 7"
    }
}

pub(crate) fn pager<T: 'static>(
    [unit, previous, next]: [&'static str; 3],
    index: usize,
    total: usize,
    dark: bool,
    cx: &Context<T>,
    visit: impl Fn(&mut T, usize, &mut Context<T>) + 'static,
) -> ControlGroup {
    let colors = Palette::new(dark);
    let visit = std::rc::Rc::new(visit);
    let arrow = |key: &'static str, forward: bool, dest: Option<usize>| {
        let visit = visit.clone();
        let el = if let Some(to) = dest {
            control(key)
                .cursor_pointer()
                .hover(|s| s.bg(rgba(colors.hover)))
                .active(|s| s.bg(rgba(colors.pressed)))
                .on_click(cx.listener(move |view, _, _, cx| visit(view, to, cx)))
        } else {
            target(key).role(Role::Button).cursor_default()
        };
        let ink = if dest.is_some() {
            colors.text
        } else {
            colors.disabled
        };
        Control::plain(
            el.debug_selector(move || key.to_owned())
                .aria_label(tr(key))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(26.))
                .rounded_full()
                .bg(rgba(colors.control))
                .child(icon(chevron(forward), 14., ink)),
        )
        .tooltip(move |_, cx| cx.new(|_| Tip(tr(key))).into())
    };
    let number = form::ltr(format!("{} / {total}", index + 1));
    ControlGroup(
        form::row()
            .flex_none()
            .child(arrow(previous, false, index.checked_sub(1)))
            .child(form::small(format!("{} {number}", tr(unit))))
            .child(arrow(next, true, (index + 1 < total).then_some(index + 1))),
    )
}

pub(crate) fn segments<T: 'static, V: Copy + PartialEq + 'static, const N: usize>(
    choices: [(&'static str, V); N],
    selected: V,
    enabled: bool,
    dark: bool,
    cx: &Context<T>,
    change: impl Fn(&mut T, V, &mut Context<T>) + 'static,
) -> ControlGroup {
    let colors = Palette::new(dark);
    let change = std::rc::Rc::new(change);
    let mut bar = form::line()
        .flex_none()
        .p(px(2.))
        .rounded(px(9.))
        .bg(rgba(colors.control));
    for (key, value) in choices {
        let current = value == selected;
        let change = change.clone();
        let entry = if enabled {
            control(key)
                .cursor_pointer()
                .when(!current, |s| s.hover(|s| s.bg(rgba(colors.hover))))
                .on_click(cx.listener(move |v, _, _, cx| change(v, value, cx)))
        } else {
            target(key)
                .cursor_default()
                .text_color(rgb(colors.disabled))
        };
        let label = title(key);
        bar = bar.child(Control::plain(
            entry
                .debug_selector(move || key.to_owned())
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_toggled(if current {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .h(px(23.))
                .px(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .text_size(px(11.5))
                .when(current, |s| s.bg(rgb(colors.segment)).shadow_sm())
                .child(label),
        ));
    }
    ControlGroup(bar)
}
