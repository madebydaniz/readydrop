use std::{sync::Arc, time::Duration};

use super::profile::Profile;
#[cfg(target_os = "macos")]
use crate::macos;
#[cfg(any(target_os = "macos", test))]
use gpui::size;
use gpui::{
    App, ClipboardItem, Context, FocusHandle, FontWeight, Image, ImageFormat, KeyDownEvent, Task,
    Window, div, img, prelude::*, px, rgb, rgba,
};

use crate::{
    i18n::{rtl, tr},
    icon, target,
    ui::{LEFT, RIGHT},
};

pub(super) const VERSION: &str = env!("CARGO_PKG_VERSION");
const LINKS: [&str; 5] = ["website", "tips", "terms", "privacy", "acknowledgements"];

#[cfg(target_os = "macos")]
pub fn open(cx: &mut App) {
    macos::open_panel(cx, size(px(400.), px(606.)), |window, cx| {
        About::new(Profile::id(cx), window, cx)
    });
}

pub(crate) fn logo() -> Arc<Image> {
    static LOGO: std::sync::LazyLock<Arc<Image>> = std::sync::LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../assets/readydrop.png").to_vec(),
        ))
    });
    LOGO.clone()
}

fn version_label(build: Option<u32>) -> String {
    let build = build.map(|n| n.to_string()).unwrap_or_else(|| {
        #[cfg(target_os = "macos")]
        if let Some(number) = crate::macos::bundle::build_number() {
            return number;
        }
        env!("RD_BUILD").into()
    });
    format!("{VERSION} ({build})")
}

pub(super) struct About {
    focus: Option<FocusHandle>,
    logo: Arc<Image>,
    version: String,
    id: String,
    copied: Option<Task<()>>,
    hovered_link: Option<&'static str>,
}

impl About {
    #[cfg(any(target_os = "macos", test))]
    fn new(id: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            focus: Some(focus),
            ..Self::embedded(id, logo())
        }
    }

    pub(super) fn sheet(logo: Arc<Image>, cx: &App) -> Self {
        Self::embedded(Profile::id(cx), logo)
    }

    fn embedded(id: String, logo: Arc<Image>) -> Self {
        let version = version_label(crate::updates::release().map(|r| r.build));
        Self {
            focus: None,
            logo,
            version,
            id,
            copied: None,
            hovered_link: None,
        }
    }

    fn copy_id(&mut self, cx: &mut Context<Self>) {
        if self.id.is_empty() {
            return;
        }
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
        let sheet = self.focus.is_none();
        let crate::ui::Palette {
            background: bg,
            text,
            secondary: muted,
            group,
            hover,
            pressed,
            border,
            ..
        } = crate::ui::Palette::window(window);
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
                let divider = if full { border } else { hover };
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
                    .on_click(move |_, _, cx| {
                        if key == "acknowledgements"
                            && let Some(url) = crate::platform::resources::notices()
                        {
                            cx.open_url(&url);
                        } else {
                            cx.open_url(env!("CARGO_PKG_REPOSITORY"));
                        }
                    })
            }))
        };
        let copy = crate::ui::components::button::secondary(
            "copy",
            if self.copied.is_some() { "✓" } else { "copy" },
        )
        .accessible_label("copy")
        .size(crate::ui::components::button::ButtonSize::Wide)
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
                                    .child(if self.id.is_empty() {
                                        tr("pref-id-failed")
                                    } else {
                                        self.id.clone()
                                    }),
                            )
                            .when(!self.id.is_empty(), |r| r.child(copy)),
                    ),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .px(px(20.))
            .pt(px(if sheet { 20. } else { 60. }))
            .when(!sheet, |s| s.bg(rgb(bg)))
            .text_color(rgb(text))
            .text_size(px(13.))
            .line_height(px(18.))
            .when_some(self.focus.as_ref(), |s, focus| {
                s.track_focus(focus)
                    .on_key_down(|event: &KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        let command =
                            key.modifiers.platform && key.modifiers.number_of_modifiers() == 1;
                        if key.key == "escape" || (command && key.key == "w") {
                            crate::close_panel(window, cx);
                        } else if command {
                            #[cfg(target_os = "macos")]
                            macos::menu::dispatch_shortcut(&key.key, cx);
                        }
                    })
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(img(self.logo.clone()).size(px(if sheet { 82. } else { 100. })))
                    .child(
                        div()
                            .flex()
                            .mt(px(12.))
                            .mb(px(if sheet { 18. } else { 25. }))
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
                    .mt(px(if sheet { 20. } else { 30. }))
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
        let id = "T6SB9115Q4";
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

    #[test]
    fn about_formats_only_the_version_and_build() {
        assert_eq!(version_label(Some(203)), format!("{VERSION} (203)"));
    }

    #[gpui::test]
    fn about_copies_the_stored_installation_id(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| crate::settings::profile::install(dir.path(), "de-AT", cx));
        let stored = std::fs::read_to_string(dir.path().join("installation-id")).unwrap();
        let about = cx.new(|cx| About::sheet(logo(), cx));
        about.update(cx, |v, cx| {
            assert_eq!(v.id, stored.trim());
            v.copy_id(cx);
        });
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            stored.trim()
        );
    }

    #[gpui::test]
    fn about_copies_the_visible_code_and_preserves_the_uuid(cx: &mut TestAppContext) {
        let raw = "091e7f53-4228-4463-b022-0639ac2f167f";
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("installation-id");
        std::fs::write(&file, raw).unwrap();
        cx.update(|cx| crate::settings::profile::install(dir.path(), "de-AT", cx));
        let about = cx.new(|cx| About::sheet(logo(), cx));
        let shown = about.update(cx, |v, cx| {
            v.copy_id(cx);
            v.id.clone()
        });
        assert_eq!(shown, "5B5M0G06SJ");
        assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), shown);
        assert_eq!(std::fs::read_to_string(file).unwrap(), raw);
    }
}
