pub(crate) mod form;
pub(crate) mod input;
mod paragraph;
use crate::i18n::tr;
use gpui::{
    Animation, App, Div, ElementId, MouseButton, PromptLevel, Stateful, Window, div, prelude::*,
    px, rgb, svg,
};
use std::time::Duration;
pub(crate) const RADIUS: f32 = 23.;
pub(crate) const BLUE: u32 = 0x1675e5;
pub(crate) const MUTED: u32 = 0x47474b;
pub(crate) const INK: u32 = 0x202023;
pub(crate) const PANEL: u32 = if cfg!(target_os = "macos") {
    0xf6f6f866
} else {
    0xfafafac9
};
pub(crate) const GRID: &str = "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z";
pub(crate) const HISTORY: &str = "M9 7V4Q9 2 11 2H16L21 7V15Q21 17 19 17H15M16 2V7H21\
    M5 7H10L15 12V20Q15 22 13 22H5Q3 22 3 20V9Q3 7 5 7ZM10 7V12H15";
pub(crate) const STACK: &str = "M3 5h18v10H3zM6 19h12";
pub(crate) const TRASH: &str = "M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7";
pub(crate) const INFO: &str = "M2 12a10 10 0 1 1 20 0a10 10 0 1 1-20 0M12 7v1m-2 3h2v6m-2 0h4";
pub(crate) const PIN: &str = "M8 3h8m-7 0v7l-4 4v1h14v-1l-4-4V3m-3 12v6";
pub(crate) const SLIDERS: &str = "M3 5h9m4 0h5M3 12h4m4 0h10M3 19h8m4 0h6\
    M12 5a2 2 0 1 0 4 0a2 2 0 1 0-4 0M7 12a2 2 0 1 0 4 0a2 2 0 1 0-4 0\
    M11 19a2 2 0 1 0 4 0a2 2 0 1 0-4 0";
pub(crate) const RIGHT: &str = "m9 6 6 6-6 6";
pub(crate) const LEFT: &str = "m15 6-6 6 6 6";

pub(crate) fn warn(window: &mut Window, cx: &mut App, title: &str, detail: &str) {
    drop(window.prompt(
        PromptLevel::Warning,
        &tr(title),
        Some(detail),
        &[tr("ok").as_str()],
        cx,
    ));
}

pub(crate) fn target(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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

pub(crate) fn motion(ms: u64) -> Animation {
    Animation::new(Duration::from_millis(ms)).with_easing(|t| 1. - (1. - t).powi(3))
}

pub fn icon(path: &str, size: f32, color: u32) -> impl IntoElement {
    let source = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    svg()
        .size(px(size))
        .text_color(rgb(color))
        .data(source.as_bytes())
}
