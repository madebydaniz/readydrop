use super::{
    Layout, control, form, locale,
    pose::{END, Layer, pose},
    rtl, theme, tr,
};
use gpui::{
    App, Context, Div, Entity, FontWeight, Image, ImageFormat, ObjectFit, Render, Subscription,
    Window, div, img, prelude::*, px, rgb, rgba,
};
use std::{
    sync::{Arc, LazyLock},
    time::Instant,
};

pub(crate) struct Demo {
    start: Option<Instant>,
    shake: bool,
    lang: &'static str,
    count: String,
    _visibility: Subscription,
}

impl Demo {
    pub fn new(w: &mut Window, cx: &mut Context<Self>, shake: bool, play: bool) -> Self {
        let visibility = cx.observe_window_visibility(w, |demo, state, _, cx| {
            if !state.is_visible() {
                demo.settle();
            } else {
                cx.notify();
            }
        });
        Self {
            start: (play && !cx.reduce_motion() && w.is_visible()).then(Instant::now),
            shake,
            lang: locale(),
            count: tr("tour-demo-count-label"),
            _visibility: visibility,
        }
    }

    pub fn settle(&mut self) {
        self.start = None;
    }

    fn frame(&mut self, now: Instant, visible: bool, reduced: bool) -> u64 {
        if visible
            && !reduced
            && let Some(start) = self.start
        {
            let elapsed = now.saturating_duration_since(start).as_millis();
            if elapsed < u128::from(END) {
                return elapsed as u64;
            }
        }
        self.settle();
        END
    }

    fn replay(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if w.is_visible() && !cx.reduce_motion() {
            self.start = Some(Instant::now());
            cx.notify();
        }
    }
}

impl Layout<'_> {
    pub fn demo(self, demo: &Entity<Demo>, shake: bool, busy: bool, cx: &mut App) -> Div {
        if demo.read(cx).shake != shake {
            demo.update(cx, |v, _| v.shake = shake);
        }
        let mut scene = div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_center()
            .child(demo.clone());
        if !busy && !cx.reduce_motion() {
            let inset = px(self.pick(15., 4.));
            let label = self.labels.text("tour-demo-play");
            let target = demo.downgrade();
            let replay = control("tour-demo-play")
                .debug_selector(|| "tour-demo-play".into())
                .aria_label(label.clone())
                .tooltip(move |_, cx| cx.new(|_| form::Tip(label.clone())).into())
                .tab_index(3)
                .cursor_pointer()
                .size(px(36.))
                .rounded_full()
                .flex()
                .justify_center()
                .items_center()
                .bg(rgba(0x09234ca6))
                .hover(|s| s.bg(rgba(0x09234cda)))
                .active(|s| s.bg(rgb(theme::PRIMARY)))
                .focus_visible(|s| {
                    s.border_2()
                        .border_color(rgb(theme::ON_PRIMARY))
                        .shadow_sm()
                })
                .child(crate::icon(
                    "M4 5v6h6M4 11a8 8 0 1 1 1.8 6",
                    19.,
                    theme::ON_PRIMARY,
                ))
                .on_click(move |_, w, cx| {
                    let _ = target.update(cx, |v, cx| v.replay(w, cx));
                });
            scene = scene.child(
                div()
                    .absolute()
                    .top(inset)
                    .when(rtl(), |s| s.left(inset))
                    .when(!rtl(), |s| s.right(inset))
                    .child(replay),
            );
        }
        scene
    }
}

impl Layer {
    fn place(self, scale: f32, origin: [f32; 2], size: [f32; 2]) -> Div {
        let k = self.scale * scale;
        div()
            .absolute()
            .left(px(self.x * scale + origin[0] * k))
            .top(px(self.y * scale + origin[1] * k))
            .w(px(size[0] * k))
            .h(px(size[1] * k))
            .opacity(self.opacity)
    }
    fn ring(self, scale: f32, radius: f32, fill: u32, stroke: u32) -> Div {
        self.place(scale, [-radius, -radius], [2. * radius, 2. * radius])
            .rounded_full()
            .bg(rgba(fill))
            .border(px(3.6 * scale * self.scale))
            .border_color(rgb(stroke))
    }
}

impl Render for Demo {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = cx.reduce_motion();
        let ms = self.frame(Instant::now(), w.is_visible(), reduced);
        if self.start.is_some() {
            w.request_animation_frame();
        }
        if self.lang != locale() {
            self.lang = locale();
            self.count = tr("tour-demo-count-label");
        }
        let colors = theme::Palette::window(w);
        let compact = Layout::compact(w.viewport_size());
        let scale = (Layout::art_height(w.viewport_size()) - 1.) / 280.;
        let p = pose(ms, self.shake, reduced);
        let picture = |source| img(source).size_full().object_fit(ObjectFit::Contain);
        let capsule = |layer: Layer, width: f32, height: f32, font: f32| {
            layer
                .place(scale, [-width / 2., -height / 2.], [width, height])
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .text_size(px(font * scale))
                .line_height(px(height * scale))
                .font_weight(FontWeight::MEDIUM)
        };
        let ink = if colors.dark {
            theme::ON_PRIMARY
        } else {
            0x102444
        };
        // These are inert layers. Only the sibling Replay button receives input.
        div()
            .relative()
            .flex_none()
            .w(px(600. * scale))
            .h(px(280. * scale))
            .child(
                p.shelf
                    .place(scale, [-124., -124.5], [248., 256.])
                    .child(picture(if colors.dark {
                        art!("shelf-night")
                    } else {
                        art!("shelf-day")
                    })),
            )
            .child(
                p.outline
                    .place(scale, [-98., -102.5], [196., 205.])
                    .rounded(px(24. * scale))
                    .border(px(3.5 * scale))
                    .border_color(rgb(colors.focus)),
            )
            .child(
                p.guide
                    .place(scale, [-166., -26.], [332., 52.])
                    .child(picture(art!("direction"))),
            )
            .child(
                capsule(p.title, 110., 30., if compact { 17. } else { 14.5 })
                    .bg(rgba(0x0c285fca))
                    .border(px(scale))
                    .border_color(rgba(0xcde7ff77))
                    .text_color(rgb(theme::ON_PRIMARY))
                    .child("Plan.txt"),
            )
            .child(
                p.paper
                    .place(scale, [-56., -68.], [112., 144.])
                    .child(picture(super::plan())),
            )
            .child(
                capsule(p.count, 90., 28., if compact { 16. } else { 14. })
                    .bg(rgba(if colors.dark { 0xffffff24 } else { 0x1746811c }))
                    .text_color(rgb(ink))
                    .gap(px(6. * scale))
                    .when(rtl(), |s| s.flex_row_reverse())
                    .child(self.count.clone())
                    .child(crate::icon(
                        if rtl() {
                            "M15 5l-7 7 7 7"
                        } else {
                            "M9 5l7 7-7 7"
                        },
                        14. * scale,
                        ink,
                    )),
            )
            .child(p.tap.ring(scale, 26., 0x087bff35, 0x086fe6))
            .child(p.release.ring(scale, 27., 0xffffff26, 0x247fff))
            .child(
                p.hand
                    .place(scale, [-8., -5.], [52., 62.])
                    .child(picture(art!("pointer"))),
            )
            .child(
                p.badge
                    .place(scale, [-19., -19.], [38., 38.])
                    .child(picture(art!("drop"))),
            )
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use gpui::{TestAppContext, WindowVisibility};
    use std::time::Duration;

    #[gpui::test]
    fn tour_demo_has_a_single_finite_clock(cx: &mut TestAppContext) {
        let (demo, w) = cx.add_window_view(|w, cx| Demo::new(w, cx, true, true));
        w.run_until_parked();
        demo.update(w, |d, _| {
            let start = d.start.unwrap();
            let at = |ms| start + Duration::from_millis(ms);
            assert_eq!(d.frame(at(1300), true, false), 1300);
            assert_eq!(d.frame(at(END), true, false), END);
            assert!(d.start.is_none());
            assert_eq!(d.frame(at(END + 1), true, false), END);
        });
        w.update(|win, cx| {
            demo.update(cx, |d, cx| {
                for _ in 0..5 {
                    d.replay(win, cx);
                }
                assert!(d.start.is_some());
            })
        });
        w.simulate_visibility_change(WindowVisibility::Hidden);
        w.run_until_parked();
        assert!(demo.read_with(w, |d, _| d.start.is_none()));
        w.simulate_visibility_change(WindowVisibility::Visible);
        w.run_until_parked();
        w.update(|win, cx| {
            demo.update(cx, |d, cx| {
                assert!(d.start.is_none());
                d.replay(win, cx);
                assert!(d.start.is_some());
                cx.set_reduce_motion(true);
                assert_eq!(d.frame(Instant::now(), true, cx.reduce_motion()), END);
                d.replay(win, cx);
                assert!(d.start.is_none());
            })
        });
    }
}
