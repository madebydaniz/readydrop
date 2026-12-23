use crate::ui::{LEFT, MUTED, PANEL, RIGHT, icon};
use gpui::{App, MouseButton, MouseDownEvent, Window, div, prelude::*, px, rgb, rgba};

pub(crate) const RADIUS: f32 = 14.;

pub(crate) enum Direction {
    Left,
    Right,
    Up,
    Down,
}

pub(crate) fn handle(
    direction: Direction,
    title: String,
    accent: Option<u32>,
    press: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let path = match direction {
        Direction::Left => LEFT,
        Direction::Right => RIGHT,
        Direction::Up => "m6 15 6-6 6 6",
        Direction::Down => "m6 9 6 6 6-6",
    };
    let surface = div().id("edge-handle");
    let radius = px(RADIUS);
    let surface = match direction {
        Direction::Left => surface.rounded_l(radius),
        Direction::Right => surface.rounded_r(radius),
        Direction::Up => surface.rounded_t(radius),
        Direction::Down => surface.rounded_b(radius),
    };
    surface
        .aria_label(title)
        .cursor_pointer()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(rgba(0x0000002a))
        .bg(rgba(PANEL))
        .when_some(accent, |el, color| {
            el.border_color(rgb(color)).bg(rgba((color << 8) | 0x40))
        })
        .on_mouse_down(MouseButton::Left, press)
        .child(icon(path, 20., MUTED))
}
