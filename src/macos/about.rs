use std::{sync::Arc, time::Duration};

use gpui::{
    App, Bounds, ClipboardItem, Context, FocusHandle, FontWeight, Image, ImageFormat, KeyDownEvent,
    Task, TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowOptions, div, img,
    prelude::*, px, rgb, rgba, size,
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

struct About {
    focus: FocusHandle,
    logo: Arc<Image>,
    version: String,
    id: String,
    copied: Option<Task<()>>,
    hovered_link: Option<&'static str>,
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
            logo: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../assets/readydrop.png").to_vec(),
            )),
            version,
            id,
            copied: None,
            hovered_link: None,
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
                // Each divider is drawn once, at the top of the lower row.
                let full = index > 0
                    && self
                        .hovered_link
                        .is_some_and(|active| active == key || active == keys[index - 1]);
                let divider = if full {
                    if dark { 0x515153ff } else { 0xd9d9dbff }
                } else {
                    hover
                };
                target(key)
                    .when(index == 0, |s| s.rounded_t(radius))
                    .when(index + 1 == keys.len(), |s| s.rounded_b(radius))
                    .aria_label(tr(key))
                    .cursor_pointer()
                    .when(!full, |s| s.px(px(10.)))
                    .hover(|s| s.bg(rgba(hover)))
                    .active(|s| s.bg(rgba(pressed)))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if *over || this.hovered_link == Some(key) {
                            this.hovered_link = over.then_some(key);
                            cx.notify();
                        }
                    }))
                    .child(
                        row()
                            .when(full, |s| s.px(px(10.)))
                            .when(index > 0, |s| s.border_t_1().border_color(rgba(divider)))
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
                    .child(img(self.logo.clone()).size(px(100.)))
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
