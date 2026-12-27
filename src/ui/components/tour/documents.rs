//! Decorative document details in the tour's 600 × 280 coordinate space.
use super::{form, scene::progress};
use gpui::{Div, FontWeight, Image, ImageFormat, ObjectFit, div, img, prelude::*, px, rgb};
use std::sync::{Arc, LazyLock};

const INK: u32 = 0x173568;
const BLUE: u32 = 0x116fe8;

pub(super) fn search(k: f32, ms: u64) -> Div {
    let y = 44. + 182. * progress(ms, 60, 930);
    div()
        .absolute()
        .left(px(196. * k))
        .top(px((y - 19.) * k))
        .w(px(224. * k))
        .h(px(39. * k))
        .opacity(1. - progress(ms, 770, 970))
        .child(
            img(art!("explore/beam"))
                .size_full()
                .object_fit(ObjectFit::Contain),
        )
}

pub(super) fn query(k: f32, ms: u64) -> Div {
    const TERM: &str = "A-0428";
    let enter = progress(ms, 820, 1140);
    let chars = (ms.saturating_sub(1080) / 90).min(TERM.len() as u64) as usize;
    div()
        .absolute()
        .left(px(306. * k))
        .top(px((174. - 10. * enter) * k))
        .w(px(189. * k))
        .h(px(57. * k))
        .opacity(enter)
        .rounded(px(18. * k))
        .bg(rgb(0xf9fcff))
        .border_color(rgb(0x418cff))
        .border(px(3. * k))
        .shadow_lg()
        .child(
            div()
                .absolute()
                .left(px(12. * k))
                .top(px(10. * k))
                .child(crate::icon(
                    "M16 16l5 5M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0",
                    31. * k,
                    BLUE,
                )),
        )
        .child(
            div()
                .absolute()
                .left(px(52. * k))
                .top(px(8. * k))
                .text_color(rgb(INK))
                .text_size(px(27. * k))
                .line_height(px(35. * k))
                .font_weight(FontWeight::SEMIBOLD)
                .child(form::ltr(TERM[..chars].to_string())),
        )
}

pub(super) fn review(k: f32, ms: u64) -> Div {
    let rect = |x: f32, y: f32, w: f32, h: f32| {
        div()
            .absolute()
            .left(px(x * k))
            .top(px(y * k))
            .w(px(w * k))
            .h(px(h * k))
    };
    let mut sheet = rect(152., 38., 296., 204.)
        .rounded(px(22. * k))
        .shadow_lg()
        .bg(rgb(0xf1f6ff))
        .border(px(2. * k))
        .border_color(rgb(0xffffff))
        .child(
            rect(22., 16., 44., 44.)
                .rounded_full()
                .bg(rgb(0xd6e8ff))
                .flex()
                .items_center()
                .justify_center()
                .child(crate::icon(
                    "M5 20v-1a7 5 0 0 1 14 0v1M16 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0",
                    31. * k,
                    BLUE,
                )),
        )
        .child(rect(79., 23., 105., 12.).rounded_full().bg(rgb(INK)))
        .child(rect(79., 43., 164., 6.).rounded_full().bg(rgb(0x9bb7dc)))
        .child(rect(22., 71., 248., 1.5).bg(rgb(0xc3d4ed)));
    for (i, label) in ["Alex Morgan", "a@example.org"].into_iter().enumerate() {
        let y = 87. + 54. * i as f32;
        let width = if i == 0 { 157. } else { 200. };
        let detected = progress(ms, 260 + 300 * i as u64, 550 + 300 * i as u64);
        let selected = i == 0 && ms >= 1510;
        let preview = if selected {
            progress(ms, 1710, 2020)
        } else {
            0.
        };
        sheet = sheet
            .child(
                rect(66., y, width, 40.)
                    .rounded(px(9. * k))
                    .opacity(detected)
                    .bg(rgb(0xffe6a3))
                    .border(px(2. * k))
                    .border_color(rgb(0xf5ab2e)),
            )
            .child(
                rect(76., y + 4., width - 16., 32.)
                    .whitespace_nowrap()
                    .text_color(rgb(INK))
                    .text_size(px(20. * k))
                    .line_height(px(32. * k))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(form::ltr(label.to_owned())),
            )
            .child(
                rect(18., y + 4., 32., 32.)
                    .rounded(px(9. * k))
                    .opacity(detected)
                    .border(px(2.5 * k))
                    .border_color(rgb(if selected { BLUE } else { 0x7796c4 }))
                    .bg(rgb(if selected { BLUE } else { 0xffffff }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(selected, |s| {
                        s.child(crate::icon("M4 12l5 5 11-11", 25. * k, 0xffffff))
                    }),
            )
            .when(selected, |s| {
                s.child(
                    rect(66., y, width, 40.)
                        .rounded(px(8. * k))
                        .opacity(preview)
                        .bg(rgb(0x0b1629)),
                )
            });
    }
    sheet
}

/// The example removes location and author while retaining the timestamp.
pub(super) fn metadata(k: f32, ms: u64) -> Div {
    let rect = |x: f32, y: f32, w: f32, h: f32| {
        div()
            .absolute()
            .left(px(x * k))
            .top(px(y * k))
            .w(px(w * k))
            .h(px(h * k))
    };
    let mut card = rect(294., 51., 208., 178.)
        .rounded(px(22. * k))
        .shadow_lg()
        .bg(rgb(0xf1f6ff))
        .border(px(2. * k))
        .border_color(rgb(0xffffff));
    let fields = [
        (
            "M20 10c0 6-8 12-8 12S4 16 4 10a8 8 0 1 1 16 0M15 10a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
            false,
        ),
        (
            "M5 20v-1a7 5 0 0 1 14 0v1M16 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0",
            false,
        ),
        ("M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 6v6l4 2", true),
    ];
    for (i, (icon, keep)) in fields.into_iter().enumerate() {
        let start = 280 + 400 * i as u64;
        let done = progress(ms, start, start + 340);
        let y = 35. + 52. * i as f32;
        let (mark, tint) = if keep {
            ("M4 12l5 5 11-11", 0x07845b)
        } else {
            ("M6 6l12 12M6 18L18 6", 0xd6314d)
        };
        let value = if keep { 1. } else { 1. - done };
        card = card
            .child(rect(18., y - 16., 32., 32.).child(crate::icon(icon, 32. * k, BLUE)))
            .child(
                rect(62., y - 10., 78. * value, 8.)
                    .rounded_full()
                    .bg(rgb(INK)),
            )
            .child(
                rect(62., y + 5., 52. * value, 6.)
                    .rounded_full()
                    .bg(rgb(0x9bb7dc)),
            )
            .child(
                rect(154., y - 17., 34., 34.)
                    .rounded_full()
                    .opacity(done)
                    .bg(rgb(tint))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(crate::icon(mark, 24. * k, 0xffffff)),
            );
    }
    card
}
