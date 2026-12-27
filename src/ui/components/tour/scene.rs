use super::{form, pose::END, theme};
use gpui::{Div, FontWeight, Image, div, img, prelude::*, px, rgb, rgba};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(crate) enum Scene {
    Gesture(bool),
    Layers(&'static [Actor]),
}

impl Scene {
    pub fn duration(self) -> u64 {
        match self {
            Self::Gesture(_) => END,
            Self::Layers(layers) => layers.iter().map(|a| a.end).max().unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy)]
enum Content {
    Picture(fn(bool) -> Arc<Image>),
    Tag(&'static str),
    Drawing(fn(f32, u64) -> Div),
}

#[derive(Clone, Copy)]
pub(crate) struct Actor {
    content: Content,
    center: [f32; 2],
    size: [f32; 2],
    delta: [f32; 2],
    zoom: f32,
    start: u64,
    end: u64,
    fade: bool,
    wipe: bool,
}

pub(super) const fn pic(
    image: fn(bool) -> Arc<Image>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Actor {
    Actor::new(Content::Picture(image), x, y, width, height)
}

pub(super) const fn tag(text: &'static str, x: f32, y: f32, width: f32) -> Actor {
    Actor::new(Content::Tag(text), x, y, width, 30.)
}

pub(super) const fn drawing(draw: fn(f32, u64) -> Div, end: u64) -> Actor {
    Actor {
        end,
        ..Actor::new(Content::Drawing(draw), 300., 140., 600., 280.)
    }
}

pub(super) fn progress(ms: u64, start: u64, end: u64) -> f32 {
    if ms >= end {
        return 1.;
    }
    let t = ms.saturating_sub(start) as f32 / (end - start) as f32;
    t * t * (3. - 2. * t)
}

impl Actor {
    const fn new(content: Content, x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            content,
            center: [x, y],
            size: [width, height],
            delta: [0.; 2],
            zoom: 1.,
            start: 0,
            end: 0,
            fade: false,
            wipe: false,
        }
    }

    pub(super) const fn move_by(
        self,
        delta: [f32; 2],
        zoom: f32,
        start: u64,
        end: u64,
        fade: bool,
    ) -> Self {
        Self {
            delta,
            zoom,
            start,
            end,
            fade,
            ..self
        }
    }

    pub(super) const fn pop(self, start: u64) -> Self {
        self.move_by([0., 6.], 0.86, start, start + 310, true)
    }

    pub(super) const fn wipe(self) -> Self {
        Self {
            start: 170,
            end: 1170,
            wipe: true,
            ..self
        }
    }

    fn draw(&self, ms: u64, scale: f32, dark: bool) -> Div {
        let u = progress(ms, self.start, self.end);
        let k = scale * (1. + (self.zoom - 1.) * (1. - u));
        let [w, h] = self.size.map(|v| v * k);
        let center = |i: usize| (self.center[i] + self.delta[i] * (1. - u)) * scale;
        let base = div()
            .absolute()
            .left(px(center(0) - w / 2.))
            .top(px(center(1) - h / 2.))
            .w(px(if self.wipe { w * u } else { w }))
            .h(px(h))
            .opacity(if self.fade { u } else { 1. });
        match self.content {
            Content::Drawing(draw) => base.child(draw(scale, ms)),
            Content::Picture(source) => base.when(self.wipe, |el| el.overflow_hidden()).child(
                img(source(dark))
                    .absolute()
                    .left_0()
                    .top_0()
                    .w(px(w))
                    .h(px(h)),
            ),
            Content::Tag(label) => base
                .rounded_full()
                .bg(rgba(0x102b58e6))
                .border(px(k))
                .border_color(rgba(0xffffff70))
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(theme::ON_PRIMARY))
                .text_size(px(15. * k))
                .line_height(px(h))
                .font_weight(FontWeight::SEMIBOLD)
                .child(form::ltr(label.to_owned())),
        }
    }
}

pub(super) fn stage(scale: f32) -> Div {
    div()
        .relative()
        .flex_none()
        .w(px(600. * scale))
        .h(px(280. * scale))
}

pub(super) fn illustration(layers: &[Actor], ms: u64, scale: f32, dark: bool) -> Div {
    stage(scale).children(layers.iter().map(|a| a.draw(ms, scale, dark)))
}
