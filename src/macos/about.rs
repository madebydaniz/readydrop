use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    App, Bounds, ClipboardItem, Context, Entity, FocusHandle, FontWeight, Image, ImageFormat,
    KeyDownEvent, Pixels, Point, Task, TitlebarOptions, Window, WindowAppearance, WindowBounds,
    WindowOptions, div, img, prelude::*, px, rgb, rgba, size, svg,
};
use objc2_foundation::{NSBundle, NSString, NSUserDefaults, ns_string};
use uuid::Uuid;

use crate::{
    LEFT, RIGHT,
    i18n::{rtl, tr},
    icon, target,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const LINKS: [&str; 5] = ["website", "tips", "terms", "privacy", "acknowledgements"];

pub fn open(cx: &mut App) {
    cx.activate(true);
    if let Some(window) = cx
        .windows()
        .into_iter()
        .find(|w| w.downcast::<About>().is_some())
    {
        let _ = window.update(cx, |_, window, _| window.activate_window());
        return;
    }

    let bounds = Bounds::centered(None, size(px(400.), px(606.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("ReadyDrop".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        super::handle_close(window, cx);
        cx.new(|cx| About::new(instance_id(), window, cx))
    })
    .detach_and_log_err(cx);
}

fn instance_id() -> String {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = ns_string!("ReadyDropInstanceID");
    if let Some(id) = defaults.stringForKey(key) {
        return id.to_string();
    }

    let id = Uuid::new_v4().simple().to_string()[..12].to_ascii_uppercase();
    // NSString is a property list value supported by NSUserDefaults.
    unsafe { defaults.setObject_forKey(Some(&NSString::from_str(&id)), key) };
    id
}

const SHINE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48">
    <defs><radialGradient id="light">
        <stop stop-color="white" stop-opacity=".48"/>
        <stop offset=".55" stop-color="white" stop-opacity=".18"/>
        <stop offset="1" stop-color="white" stop-opacity="0"/>
    </radialGradient></defs>
    <circle cx="24" cy="24" r="24" fill="url(#light)"/>
</svg>"##;

struct Logo {
    image: Arc<Image>,
    center: Rc<Cell<Point<Pixels>>>,
    hovered: bool,
    light: Point<Pixels>,
    progress: f32,
    last_frame: Option<Instant>,
}

impl Logo {
    fn new() -> Self {
        Self {
            image: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../assets/readydrop.png").to_vec(),
            )),
            center: Default::default(),
            hovered: false,
            light: Point::default(),
            progress: 0.,
            last_frame: None,
        }
    }

    fn advance(&mut self, now: Instant, reduced: bool) {
        let target = if self.hovered && !reduced { 1. } else { 0. };
        let dt = self
            .last_frame
            .map_or(0., |last| (now - last).as_secs_f32());
        self.progress = target + (self.progress - target) * (-dt / 0.055).exp();
        if reduced || (self.progress - target).abs() < 0.005 {
            self.progress = target;
            self.last_frame = None;
        } else {
            self.last_frame = Some(now);
        }
    }
}

impl Render for Logo {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.advance(Instant::now(), cx.reduce_motion());
        if self.last_frame.is_some() {
            window.request_animation_frame();
        }
        if self.hovered {
            let delta = window.mouse_position() - self.center.get();
            self.light = delta.map(|v| (v * 0.55).clamp(px(-19.), px(19.)));
        }
        let center = self.center.clone();
        let extra = px(2.5 * self.progress);
        div()
            .relative()
            .size(px(100.))
            .on_children_prepainted(move |bounds, _, _| center.set(bounds[0].center()))
            .id("about-logo")
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.hovered = *hovered;
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|_, _, _, cx| {
                if !cx.reduce_motion() {
                    cx.notify();
                }
            }))
            .child(
                img(self.image.clone())
                    .absolute()
                    .top(-extra)
                    .left(-extra)
                    .size(px(100.) + extra * 2.),
            )
            .when(self.progress > 0., |s| {
                s.child(
                    svg()
                        .data(SHINE)
                        .absolute()
                        .size(px(48.))
                        .left(px(26.) + self.light.x)
                        .top(px(26.) + self.light.y)
                        .text_color(rgb(0xffffff))
                        .opacity(self.progress),
                )
            })
    }
}

struct About {
    focus: FocusHandle,
    logo: Entity<Logo>,
    version: String,
    id: String,
    copied: Option<Task<()>>,
}

impl About {
    fn new(id: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let build =
            NSBundle::mainBundle().objectForInfoDictionaryKey(ns_string!("CFBundleVersion"));
        let version = build
            .as_deref()
            .and_then(|b| b.downcast_ref::<NSString>())
            .map_or_else(|| VERSION.to_string(), |b| format!("{VERSION} ({b})"));
        Self {
            focus,
            logo: cx.new(|_| Logo::new()),
            version,
            id,
            copied: None,
        }
    }

    fn copy_id(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.id.clone()));
        let timer = cx.background_executor().timer(Duration::from_millis(1400));
        self.copied = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for About {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let (bg, text, muted, group, hover, pressed) = if dark {
            (
                0x252527, 0xf6f6f7, 0xb5b5bc, 0x323234, 0xffffff13, 0xffffff25,
            )
        } else {
            (
                0xffffff, 0x262628, 0x79797e, 0xf7f7f8, 0x00000010, 0x0000001c,
            )
        };
        let row = || {
            div()
                .flex()
                .items_center()
                .justify_between()
                .when(rtl(), |s| s.flex_row_reverse())
                .h(px(36.))
        };
        let radius = px(11.);
        let card = || div().bg(rgb(group)).rounded(radius);
        let links = |keys: &[&'static str]| {
            card().children(keys.iter().enumerate().map(|(index, &key)| {
                target(key)
                    .when(index == 0, |s| s.rounded_t(radius))
                    .when(index + 1 == keys.len(), |s| s.rounded_b(radius))
                    .aria_label(tr(key))
                    .cursor_pointer()
                    .px(px(10.))
                    .hover(|s| s.bg(rgba(hover)))
                    .active(|s| s.bg(rgba(pressed)))
                    .child(
                        row()
                            .when(index > 0, |s| s.border_t_1().border_color(rgba(hover)))
                            .child(tr(key))
                            .child(icon(if rtl() { LEFT } else { RIGHT }, 15., muted)),
                    )
                    .on_click(|_, _, cx| cx.open_url(env!("CARGO_PKG_REPOSITORY")))
            }))
        };
        let copy = target("copy")
            .aria_label(tr("copy"))
            .cursor_pointer()
            .flex()
            .justify_center()
            .items_center()
            .min_w(px(76.))
            .h(px(24.))
            .px(px(10.))
            .rounded_full()
            .bg(rgba(hover))
            .hover(|s| s.bg(rgba(pressed)))
            .child(if self.copied.is_some() {
                "✓".into()
            } else {
                tr("copy")
            })
            .on_click(cx.listener(|this, _, _, cx| this.copy_id(cx)));
        let info = card()
            .px(px(10.))
            .child(
                row()
                    .child(tr("version"))
                    .child(div().text_color(rgb(muted)).child(self.version.clone())),
            )
            .child(
                row()
                    .h(px(44.))
                    .border_t_1()
                    .border_color(rgba(hover))
                    .child(tr("instance-id"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .when(rtl(), |s| s.flex_row_reverse())
                            .child(
                                div()
                                    .text_color(rgb(muted))
                                    .font_family("Menlo")
                                    .text_size(px(12.))
                                    .child(self.id.clone()),
                            )
                            .child(copy),
                    ),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .px(px(20.))
            .pt(px(60.))
            .bg(rgb(bg))
            .text_color(rgb(text))
            .text_size(px(13.))
            .line_height(px(18.))
            .track_focus(&self.focus)
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                let command = key.modifiers.platform && key.modifiers.number_of_modifiers() == 1;
                if key.key == "escape" || (command && key.key == "w") {
                    super::close(window, cx);
                } else if command {
                    super::menu::dispatch_shortcut(&key.key, cx);
                }
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(self.logo.clone())
                    .child(
                        div()
                            .flex()
                            .mt(px(12.))
                            .mb(px(25.))
                            .gap(px(6.))
                            .text_size(px(17.))
                            .line_height(px(22.))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("ReadyDrop"))
                            .child(div().text_color(rgb(muted)).child(VERSION)),
                    ),
            )
            .child(info)
            .child(links(&["rate-app"]).mt(px(10.)))
            .child(
                div()
                    .mt(px(30.))
                    .mb(px(10.))
                    .px(px(10.))
                    .when(rtl(), |s| s.text_right())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("links")),
            )
            .child(links(&LINKS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, point};

    #[test]
    fn logo_reverses_smoothly_and_stops_requesting_frames() {
        let mut logo = Logo::new();
        let start = Instant::now();
        logo.hovered = true;
        logo.advance(start, false);
        logo.advance(start + Duration::from_millis(55), false);
        let peak = logo.progress;
        assert!(peak > 0. && peak < 1.);

        logo.hovered = false;
        logo.advance(start + Duration::from_millis(80), false);
        assert!(logo.progress > 0. && logo.progress < peak);
        logo.advance(start + Duration::from_secs(1), false);
        assert_eq!(logo.progress, 0.);
        assert!(logo.last_frame.is_none());

        logo.hovered = true;
        logo.advance(start + Duration::from_secs(2), true);
        assert_eq!(logo.progress, 0.);
        assert!(logo.last_frame.is_none());
    }

    #[gpui::test]
    fn about_copies_only_the_local_id_and_opens_the_project(cx: &mut TestAppContext) {
        let id = "560B91115023";
        let platform = cx.clone();
        let (view, panel) = cx.add_window_view(|window, cx| About::new(id.into(), window, cx));
        panel.simulate_resize(size(px(400.), px(606.)));
        panel.simulate_click(point(px(329.), px(277.)), Default::default());
        assert_eq!(
            platform
                .read_from_clipboard()
                .and_then(|c| c.text())
                .as_deref(),
            Some(id)
        );
        assert!(view.read_with(panel, |view, _| view.copied.is_some()));
        assert!(platform.opened_url().is_none());

        panel.simulate_click(point(px(111.), px(529.)), Default::default());
        assert_eq!(
            platform.opened_url().as_deref(),
            Some(env!("CARGO_PKG_REPOSITORY"))
        );
        panel.simulate_keystrokes("escape");
        cx.update(|cx| assert!(cx.windows().is_empty()));
    }
}
