//! Illustrated tour surfaces. Text, controls and hit targets remain native.
use super::{
    button::{self, Button, ButtonSize, ButtonStyle, Control, control},
    form,
    theme::{self, Palette},
};
use crate::i18n::{locale, rtl, tr};
use gpui::{
    Div, FontWeight, Image, ImageFormat, ObjectFit, Pixels, Role, Size, div, img, prelude::*, px,
    rgb, rgba, size,
};
use std::sync::{Arc, LazyLock};

pub(crate) fn preferred_size() -> Size<Pixels> {
    size(px(600.), px(520.))
}

// Stable sources let GPUI reuse its decoded image cache between frames.
macro_rules! art {
    ($name:literal) => {{
        static IMAGE: LazyLock<Arc<Image>> = LazyLock::new(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/assets/tour/",
                    $name,
                    "@2x.png"
                ))
                .to_vec(),
            ))
        });
        IMAGE.clone()
    }};
}

fn plan() -> Arc<Image> {
    art!("plan")
}
mod browse;
pub(crate) use browse::RouteButton;
mod documents;
mod scene;
pub(crate) mod scenes;
pub(crate) use scene::Scene;
mod demo;
mod pose;
pub(crate) use demo::Demo;

fn coast(colors: Palette) -> impl IntoElement {
    img(if colors.dark {
        art!("coast-night")
    } else {
        art!("coast-day")
    })
    .absolute()
    .inset_0()
    .size_full()
    .rounded_t(px(crate::ui::RADIUS - 1.))
    .object_fit(ObjectFit::Fill)
}

mod setup;
// Parent views can also be painted during a gesture frame. Resolve Fluent
// messages once per tour and language, including accessibility strings.
pub(crate) struct Labels {
    lang: &'static str,
    messages: std::cell::RefCell<std::collections::HashMap<&'static str, String>>,
}

impl Labels {
    pub fn new() -> Self {
        Self {
            lang: locale(),
            messages: Default::default(),
        }
    }

    pub fn refresh(&mut self) {
        if self.lang != locale() {
            *self = Self::new();
        }
    }

    fn text(&self, key: &'static str) -> String {
        self.messages
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| tr(key))
            .clone()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Layout<'a> {
    labels: &'a Labels,
    compact: bool,
    short: bool,
    art: f32,
    scene: f32,
    width: f32,
}

impl<'a> Layout<'a> {
    pub fn new(size: Size<Pixels>, labels: &'a Labels) -> Self {
        Self {
            labels,
            compact: Self::compact(size),
            short: size.height < px(300.),
            art: Self::art_height(size),
            scene: Self::scene_height(size),
            width: size.width.as_f32(),
        }
    }

    pub(crate) fn compact(size: Size<Pixels>) -> bool {
        size.width < px(560.) || size.height < px(500.)
    }

    fn art_height(size: Size<Pixels>) -> f32 {
        if !Self::compact(size) {
            256.
        } else if size.height < px(300.) {
            100.
        } else {
            120.
        }
    }

    // Reserve the toolbar even when Replay or Skip is absent. Changing
    // motion preferences must never move the illustration.
    fn scene_height(size: Size<Pixels>) -> f32 {
        let toolbar = if Self::compact(size) { 45. } else { 60. };
        Self::art_height(size) - 1. - toolbar
    }

    fn pick(self, regular: f32, compact: f32) -> f32 {
        if self.compact { compact } else { regular }
    }

    pub fn hero(self, colors: Palette, content: impl IntoElement) -> Div {
        self.banner(colors, content, self.scene)
    }

    fn banner(self, colors: Palette, content: impl IntoElement, height: f32) -> Div {
        div()
            .debug_selector(|| "tour-art".into())
            .relative()
            .flex_none()
            .w_full()
            .h(px(self.art - 1.))
            .overflow_hidden()
            .child(coast(colors))
            .child(
                div()
                    .debug_selector(|| "tour-art-stage".into())
                    .absolute()
                    .h(px(height))
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .overflow_hidden()
                    .flex()
                    .justify_center()
                    .items_center()
                    .child(content),
            )
    }

    pub fn message(self, colors: Palette, title: &'static str, hint: String, error: bool) -> Div {
        let heading = self.pick(
            if rtl() { 27. } else { 27.5 },
            if rtl() { 18.8 } else { 18. },
        );
        let font = self.pick(
            if rtl() { 15.7 } else { 15. },
            if rtl() { 12.8 } else { 12.4 },
        );
        div()
            .w_full()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .px(px(self.pick(26., 10.)))
            .pt(px(self.pick(48., if self.short { 18. } else { 26. })))
            .gap(px(self.pick(10., 6.)))
            .text_center()
            .child(
                div()
                    .id("tour-heading")
                    .role(Role::Heading)
                    .aria_label(self.labels.text(title))
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(heading))
                    .line_height(px(self.pick(36., 24.)))
                    .child(self.labels.text(title)),
            )
            .child(
                div()
                    .id("tour-message")
                    .role(Role::Status)
                    .aria_label(hint.clone())
                    .text_size(px(font))
                    .line_height(px(self.pick(23., 17.)))
                    .text_color(rgb(if error {
                        colors.danger
                    } else {
                        colors.secondary
                    }))
                    .child(hint),
            )
    }
}
