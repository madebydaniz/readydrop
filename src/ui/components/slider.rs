use super::form::{ltr, row};
use crate::i18n::{rtl, tr};
use gpui::{
    App, Bounds, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Window, canvas, div, fill,
    point, prelude::*, px, rgb, rgba, size,
};
use std::{cell::Cell, rc::Rc};

type Change = dyn Fn(&u8, &mut Window, &mut App);

struct SliderState {
    focus: gpui::FocusHandle,
    dragging: Cell<bool>,
    bounds: Cell<Bounds<Pixels>>,
}

#[derive(IntoElement)]
pub(crate) struct PercentSlider {
    key: &'static str,
    value: u8,
    change: Rc<Change>,
}

pub(crate) fn percent_slider(
    key: &'static str,
    value: u8,
    change: impl Fn(&u8, &mut Window, &mut App) + 'static,
) -> PercentSlider {
    PercentSlider {
        key,
        value,
        change: Rc::new(change),
    }
}

fn fraction(bounds: Bounds<Pixels>, x: Pixels) -> f32 {
    let fraction = ((x - bounds.left() - px(9.)) / (bounds.size.width - px(18.))).clamp(0., 1.);
    if rtl() { 1. - fraction } else { fraction }
}

impl RenderOnce for PercentSlider {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { key, value, change } = self;
        let value = value.clamp(1, 100);
        let text = format!("{value}%");
        let state = w.use_keyed_state((key, 0usize), cx, |_, cx| SliderState {
            focus: cx.focus_handle().tab_index(0),
            dragging: Cell::new(false),
            bounds: Cell::default(),
        });
        let track = state.clone();
        let held = state.clone();
        let focus = state.read(cx).focus.clone();
        let drag = state.clone();
        let pointer = change.clone();
        let set = move |x, w: &mut Window, cx: &mut App| {
            let percent = 1 + (99. * fraction(track.read(cx).bounds.get(), x)).round() as u8;
            pointer(&percent, w, cx);
        };
        let down = set.clone();
        let colors = super::theme::Palette::window(w);
        let slider = div()
            .id(key)
            .debug_selector(move || key.into())
            .role(gpui::Role::Slider)
            .aria_label(tr(key))
            .aria_numeric_value(value.into())
            .aria_numeric_value_step(1.)
            .aria_min_numeric_value(1.)
            .aria_max_numeric_value(100.)
            .aria_value(text.clone())
            .track_focus(&focus)
            .focus_visible(|s| s.border_1().border_color(rgb(colors.focus)))
            .w(px(144.))
            .h(px(28.))
            .rounded(px(8.))
            .cursor_pointer()
            .on_key_down(move |event, w, cx| {
                let v = match event.keystroke.key.as_str() {
                    "home" => 1,
                    "end" => 100,
                    "up" => value + 1,
                    "down" => value - 1,
                    "right" | "left" => {
                        if (event.keystroke.key == "right") != rtl() {
                            value + 1
                        } else {
                            value - 1
                        }
                    }
                    _ => return,
                };
                change(&v.clamp(1, 100), w, cx);
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Left, move |event, w, cx| {
                w.focus(&focus, cx);
                held.read(cx).dragging.set(true);
                down(event.position.x, w, cx);
                cx.stop_propagation();
            })
            .child(
                canvas(
                    move |bounds, _, cx| state.read(cx).bounds.set(bounds),
                    move |bounds, _, w, _| {
                        let active = drag.clone();
                        w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                            if phase.capture() && active.read(cx).dragging.get() {
                                if e.dragging() {
                                    set(e.position.x, w, cx);
                                    cx.stop_propagation();
                                } else {
                                    active.read(cx).dragging.set(false);
                                }
                            }
                        });
                        w.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                            if phase.capture() && e.button == MouseButton::Left {
                                drag.read(cx).dragging.set(false);
                            }
                        });
                        let start = bounds.left() + px(9.);
                        let width = bounds.size.width - px(18.);
                        let fill_width = width * (f32::from(value - 1) / 99.);
                        let x = if rtl() {
                            start + width - fill_width
                        } else {
                            start + fill_width
                        };
                        let y = bounds.center().y;
                        let bar = |x, width| Bounds::new(point(x, y - px(2.)), size(width, px(4.)));
                        w.paint_quad(
                            fill(bar(start, width), rgba(0x88889055)).corner_radii(px(2.)),
                        );
                        w.paint_quad(
                            fill(
                                bar(if rtl() { x } else { start }, fill_width),
                                rgb(super::theme::PRIMARY),
                            )
                            .corner_radii(px(2.)),
                        );
                        let thumb = |r| Bounds::new(point(x - r, y - r), size(r * 2., r * 2.));
                        w.paint_quad(fill(thumb(px(9.)), rgba(0x00000032)).corner_radii(px(9.)));
                        w.paint_quad(
                            fill(thumb(px(8.)), rgb(super::theme::ON_PRIMARY)).corner_radii(px(8.)),
                        );
                    },
                )
                .size_full(),
            );
        row()
            .flex_none()
            .child(slider)
            .child(div().w(px(40.)).text_right().child(ltr(text)))
    }
}
