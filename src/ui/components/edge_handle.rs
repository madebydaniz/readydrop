use crate::ui::{LEFT, Palette, RIGHT, icon};
use gpui::{App, MouseButton, MouseDownEvent, Window, div, prelude::*, px, rgba};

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
    colors: Palette,
    press: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let path = match direction {
        Direction::Left => LEFT,
        Direction::Right => RIGHT,
        Direction::Up => "m6 15 6-6 6 6",
        Direction::Down => "m6 9 6 6 6-6",
    };
    let panel = colors.shelf(accent);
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
        .border_color(panel.border)
        .bg(panel.fill)
        .hover(|s| s.bg(panel.fill.blend(rgba(colors.control))))
        .on_mouse_down(MouseButton::Left, press)
        .child(icon(path, 20., colors.secondary))
}
