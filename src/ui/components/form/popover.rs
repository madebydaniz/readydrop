use super::*;
use gpui::{MouseButton, ScrollHandle};

/// Keep the overlay outside the measured body and bound its scroll area to the panel.
pub(crate) fn help_popover<T: 'static>(
    root: Div,
    [title, dismiss]: [&'static str; 2],
    content: Div,
    scroll: &ScrollHandle,
    w: &Window,
    cx: &Context<T>,
    close: fn(&mut T, &mut Window, &mut Context<T>),
) -> ControlGroup {
    let keys = scroll.clone();
    let top = (w.viewport_size().height - px(HEADER_HEIGHT + INSET * 3. + LINE_HEIGHT))
        .clamp(px(INSET), px(INLINE_CHROME + LINE_HEIGHT));
    let popup = bubble(&Palette::window(w))
        .id("help-popover")
        .debug_selector(|| "help-popover".into())
        .occlude()
        .min_h_0()
        .flex_shrink(1.)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            row()
                .flex_none()
                .child(heading(tr(title)))
                .child(action(dismiss, false, cx, close)),
        )
        .child(
            div()
                .id("help-scroll")
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(content.flex_none()),
        );
    ControlGroup(
        root.relative()
            .capture_key_down(cx.listener(move |view, event: &gpui::KeyDownEvent, w, cx| {
                cx.stop_propagation();
                w.prevent_default();
                let step = match event.keystroke.key.as_str() {
                    "escape" | "f1" | "enter" | "space" => return close(view, w, cx),
                    "up" => LINE_HEIGHT,
                    "down" => -LINE_HEIGHT,
                    "pageup" => f32::from(keys.bounds().size.height) * 0.8,
                    "pagedown" => -f32::from(keys.bounds().size.height) * 0.8,
                    _ => return,
                };
                let mut offset = keys.offset();
                offset.y += px(step);
                keys.set_offset(offset);
                cx.notify();
            }))
            .child(
                div()
                    .id("help-backdrop")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .flex()
                    .flex_col()
                    .p(px(INSET))
                    .pt(top)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, _, w, cx| {
                            cx.stop_propagation();
                            w.prevent_default();
                            close(view, w, cx)
                        }),
                    )
                    .child(popup),
            ),
    )
}
