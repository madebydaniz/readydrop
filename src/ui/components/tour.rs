//! Illustrated tour surfaces. Text, controls and hit targets remain native.
use super::{
    button::{self, Button, ButtonSize, ButtonStyle, Control, control},
    form,
    theme::{self, Palette},
};
use crate::{
    i18n::{counted, locale, rtl, tr},
    transfer::Batch,
};
use gpui::{
    Context, Div, FontWeight, Image, ImageFormat, ObjectFit, Pixels, Role, Size, Window, div, img,
    prelude::*, px, rgb, rgba, size,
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

pub(crate) fn invitation_art(colors: Palette) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(px(82.))
        .child(coast(colors))
        .child(
            div()
                .absolute()
                .top(px(7.))
                .left(px(7.))
                .size(px(32.))
                .rounded_full()
                .bg(rgba(if colors.dark { 0x091941aa } else { 0xffffffbf })),
        )
}

pub(crate) fn invitation<T: 'static>(
    colors: Palette,
    cx: &Context<T>,
    start: fn(&mut T, &mut Window, &mut Context<T>),
    skip: fn(&mut T, &mut Window, &mut Context<T>),
) -> impl IntoElement {
    let dismissal = button::titled(
        "transfer-skip",
        "transfer-skip",
        tr("tour-dismiss"),
        ButtonStyle::Normal,
        true.into(),
    )
    .size(ButtonSize::Tour {
        width: 96.,
        height: 26.,
        font: 12.,
        quiet: true,
    })
    .on_click(cx.listener(move |v, _, w, cx| skip(v, w, cx)));
    div()
        .absolute()
        .top(px(6.))
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .child(img(crate::settings::about::logo()).size(px(70.)))
        .child(
            div()
                .mt(px(13.))
                .h(px(22.))
                .line_height(px(22.))
                .text_size(px(if locale() == "de" { 14. } else { 15. }))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(colors.text))
                .child(tr("tour-invite")),
        )
        .child(
            div()
                .mt(px(13.))
                .child(
                    form::action("tour-start", true, cx, start).size(ButtonSize::Tour {
                        width: 146.,
                        height: 30.,
                        font: 12.5,
                        quiet: false,
                    }),
                ),
        )
        .child(div().mt(px(7.)).child(dismissal))
}

// Parent views can also be painted during a gesture frame. Resolve Fluent
// messages once per tour and language, including accessibility strings.
pub(crate) struct Labels {
    lang: &'static str,
    messages: std::cell::RefCell<std::collections::HashMap<&'static str, String>>,
    steps: [String; 3],
}

impl Labels {
    pub fn new() -> Self {
        Self {
            lang: locale(),
            messages: Default::default(),
            steps: std::array::from_fn(|i| counted("tour-step", i + 1)),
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
    width: f32,
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Back,
    Skip,
    Add,
    Create,
    PickAgain,
    Retry,
    Cancel,
    Reveal,
    Finish,
}

impl<'a> Layout<'a> {
    pub fn new(size: Size<Pixels>, labels: &'a Labels) -> Self {
        Self {
            labels,
            compact: Self::compact(size),
            short: size.height < px(300.),
            art: Self::art_height(size),
            width: size.width.as_f32(),
        }
    }

    pub(crate) fn compact(size: Size<Pixels>) -> bool {
        size.width < px(560.) || size.height < px(500.)
    }

    fn art_height(size: Size<Pixels>) -> f32 {
        let height = size.height.as_f32();
        let compact = Self::compact(size);
        let short = height < 300.;
        let art: f32 = if compact {
            if short { 120. } else { 143. }
        } else {
            280.
        };
        let reserve = if compact {
            if short { 144. } else { 161. }
        } else {
            240.
        };
        art.min((height - reserve).max(108.))
    }

    fn pick(self, regular: f32, compact: f32) -> f32 {
        if self.compact { compact } else { regular }
    }

    pub fn copy(self, full: &'static str, short: &'static str) -> String {
        self.labels.text(if self.compact { short } else { full })
    }

    pub fn hero(self, colors: Palette, content: impl IntoElement) -> Div {
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(self.art - 1.))
            .overflow_hidden()
            .child(coast(colors))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .items_center()
                    .child(content),
            )
    }

    pub fn exercise(self, colors: Palette) -> Div {
        let Scene::Layers(layers) = scenes::EXERCISE else {
            unreachable!()
        };
        scene::illustration(layers, 0, (self.art - 1.) / 280., colors.dark)
    }

    pub fn notes(self) -> Div {
        form::line().gap(px(self.pick(24., 14.)))
    }

    pub fn tile(self, first: bool, name: String, selected: bool) -> Control {
        let id = if first { "tour-first" } else { "tour-second" };
        let radius = self.pick(21., 13.);
        let check = self.pick(24., 19.);
        let border = if selected { 2. } else { 1. };
        let inset = self.pick(7., 4.5) - border;
        let front = if selected { 0x0456c7ff } else { 0x082051c0 };
        let note = img(if first { plan() } else { art!("notes") })
            .w(px(self.pick(123., 67.) * 112. / 144.))
            .h(px(self.pick(123., 67.)))
            .object_fit(ObjectFit::Contain);
        let tick = div()
            .absolute()
            .top(px(inset))
            .when(rtl(), |s| s.left(px(inset)))
            .when(!rtl(), |s| s.right(px(inset)))
            .flex()
            .justify_center()
            .items_center()
            .size(px(check))
            .rounded_full()
            .border_2()
            .border_color(rgb(theme::ON_PRIMARY))
            .bg(rgba(if selected { 0x095ad0ff } else { 0x153670aa }))
            .when(selected, |s| {
                s.child(crate::icon(
                    "M5 12l5 5L19 6",
                    self.pick(18., 15.),
                    theme::ON_PRIMARY,
                ))
            });
        let label = div()
            .absolute()
            .bottom(px(self.pick(13., 7.) - border))
            .w(px(self.pick(116., 96.)))
            .h(px(self.pick(27., 21.)))
            .rounded_full()
            .bg(rgba(front))
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(theme::ON_PRIMARY))
            .text_size(px(self.pick(13.2, 11.8)))
            .font_weight(FontWeight::MEDIUM)
            .child(form::ltr(name.clone()));
        let tile = control(id)
            .debug_selector(move || id.into())
            .tab_index(1)
            .role(Role::CheckBox)
            .aria_label(name)
            .aria_toggled(if selected {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .cursor_pointer()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .w(px(self.pick(143., 117.)))
            .h(px(self.pick(179., 101.)))
            .rounded(px(radius))
            .bg(rgba(if selected { 0xffffff52 } else { 0xffffff2b }))
            .border(px(border))
            .border_color(rgba(if selected { 0xffffffff } else { 0xffffffbc }))
            .hover(|s| s.bg(rgba(if selected { 0xffffff69 } else { 0xffffff40 })))
            .focus_visible(|s| s.border(px(3.)).border_color(rgb(0x082353)).shadow_md())
            .child(
                div()
                    .absolute()
                    .top(px(self.pick(14., 5.) - border))
                    .child(note),
            )
            .child(tick)
            .child(label);
        Control::plain(tile)
    }

    pub fn result(self, name: String, size: String, batch: Batch) -> Control {
        let icon_height = self
            .pick(190., if self.short { 86. } else { 107. })
            .min(self.art - self.pick(56., 34.));
        let pill = div()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(self.pick(21., 16.)))
            .h(px(self.pick(31., 23.)))
            .rounded_full()
            .border_1()
            .border_color(rgba(0xffffff52))
            .text_color(rgb(theme::ON_PRIMARY))
            .bg(rgba(0x082353cb))
            .child(
                div()
                    .text_size(px(self.pick(14., 12.)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(form::ltr(name.clone())),
            )
            .child(
                div()
                    .text_size(px(self.pick(13., 11.2)))
                    .child(form::ltr(size.clone())),
            );
        let face = div()
            .w(px(self.pick(266., 218.)))
            .flex()
            .flex_col()
            .items_center()
            .mb(px(self.pick(19., 9.)))
            .gap(px(self.pick(4., 0.)))
            .child(
                img(art!("archive"))
                    .w_full()
                    .h(px(icon_height))
                    .object_fit(ObjectFit::Contain),
            )
            .child(pill);
        form::drag_file(name, face, size, batch)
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
            .pt(px(self.pick(28., if self.short { 11. } else { 17. })))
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

    pub fn footer(self, colors: Palette, step: usize, leading: Button, trailing: Button) -> Div {
        let step = step.clamp(1, self.labels.steps.len());
        let inset = self.pick(24., 14.);
        let mut dots = form::line()
            .justify_center()
            .id("tour-progress")
            .role(Role::ProgressIndicator)
            .aria_label(self.labels.steps[step - 1].clone())
            .aria_min_numeric_value(1.)
            .aria_max_numeric_value(3.)
            .aria_numeric_value(step as f64);
        for n in 1..=3 {
            let diameter = if n == step {
                self.pick(8., 7.)
            } else {
                self.pick(6.6, 6.)
            };
            dots = dots.child(
                div()
                    .flex()
                    .justify_center()
                    .items_center()
                    .size(px(self.pick(14., 12.)))
                    .child(div().size(px(diameter)).rounded_full().bg(if n == step {
                        rgb(colors.focus)
                    } else {
                        rgba(colors.border)
                    })),
            );
        }
        let narrow = self.width < 380.;
        let position = div()
            .absolute()
            .left_0()
            .w_full()
            .flex()
            .justify_center()
            .when(narrow, |s| s.top(px(-18.)))
            .child(dots);
        form::line()
            .relative()
            .w_full()
            .flex_none()
            .justify_between()
            .px(px(inset - 1.))
            .mb(px(inset - 1.))
            .when(narrow, |s| s.mt(px(18.)))
            .child(position)
            .child(leading)
            .child(trailing)
    }

    pub fn action(self, action: Action, enabled: bool) -> Button {
        use Action::*;
        let (id, selector, label) = match action {
            Back => ("tour-back", "tour-back", "tour-explore-ui-back"),
            Skip => ("transfer-skip", "transfer-skip", "tour-skip"),
            Add => (
                "tour-add",
                "tour-add",
                if self.compact {
                    "tour-add-small"
                } else {
                    "tour-add"
                },
            ),
            Create => ("tour-zip", "arc-create-zip", "tour-create"),
            PickAgain => ("tour-zip", "arc-retry", "tour-create"),
            Retry => ("tour-zip", "arc-retry", "tour-retry"),
            Cancel => ("cancel", "cancel", "cancel"),
            Reveal => (
                "video-reveal",
                "video-reveal",
                if cfg!(target_os = "macos") {
                    "tour-show"
                } else {
                    "video-reveal"
                },
            ),
            Finish => ("tour-finish", "tour-finish", "tour-finish"),
        };
        let quiet = matches!(action, Skip);
        let primary = !matches!(action, Skip | Back | Reveal);
        let w = match (action, locale()) {
            (Add, "de") => self.pick(186., 152.),
            (Add, "fa") => self.pick(184., 124.),
            (Add, _) => self.pick(163., 118.),
            (Create | PickAgain | Retry, "de") => self.pick(155., 138.),
            (Create | PickAgain | Retry, "fa") => self.pick(152., 132.),
            (Create | PickAgain | Retry, _) => self.pick(142., 115.),
            (Finish, "fa") => self.pick(138., 114.),
            (Finish, _) => self.pick(100., 82.),
            (Reveal, "de") => self.pick(160., 138.),
            (Reveal, _) => self.pick(147., 125.),
            (_, "de" | "fa") => self.pick(132., 118.),
            _ => self.pick(90., 74.),
        };
        let mut button = button::titled(
            id,
            selector,
            self.labels.text(label),
            if primary {
                ButtonStyle::Primary
            } else {
                ButtonStyle::Normal
            },
            enabled.into(),
        )
        .size(ButtonSize::Tour {
            width: w.min(self.width / 2. - self.pick(48., 15.)),
            height: self.pick(36., 30.),
            font: if rtl() {
                self.pick(14.1, 12.8)
            } else {
                self.pick(13.6, 12.4)
            },
            quiet,
        });
        if primary {
            button = button.after_content();
        }
        match action {
            Add => button.help(self.labels.text("tour-help")),
            Finish => button.help(self.labels.text("tour-life")),
            _ => button,
        }
    }
}
