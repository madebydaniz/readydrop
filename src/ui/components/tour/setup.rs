use super::*;
mod appearance;

impl Layout<'_> {
    pub fn setup_link(self, id: &'static str) -> Control {
        let label = self.labels.text(id);
        let face = div()
            .px(px(self.pick(15., 9.)))
            .text_size(px(self.pick(13., 11.5)))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .child(label.clone());
        Control::plain(self.glass(id, label, face))
    }

    pub fn top_link(self, link: Control) -> Div {
        let pad = px(self.pick(15., 9.));
        form::line()
            .absolute()
            .top(pad)
            .left(pad)
            .right(pad)
            .justify_end()
            .child(link)
    }

    pub fn setup_action(self, id: &'static str, primary: bool, enabled: bool) -> Button {
        let width = match id {
            "setup-start" | "setup-next" | "setup-done" | "setup-retry" | "setup-retry-save" => {
                self.pick(162., 132.)
            }
            "setup-back" | "cancel" => self.pick(144., 98.),
            "setup-later" => self.pick(195., 155.),
            "setup-cancel" => self.pick(175., 135.),
            _ => self.pick(246., 203.),
        };
        button::titled(
            id,
            id,
            self.labels.text(id),
            if primary {
                ButtonStyle::Primary
            } else {
                ButtonStyle::Normal
            },
            enabled.into(),
        )
        .size(ButtonSize::Tour {
            width,
            height: self.pick(38., 29.),
            font: self.pick(14., 11.6),
            quiet: false,
        })
    }

    pub fn setup_footer(self, leading: Button, trailing: Button) -> Div {
        self.footer_row().child(leading).child(trailing)
    }

    fn footer_row(self) -> Div {
        form::line()
            .flex_none()
            .w_full()
            .justify_between()
            .px(px(self.pick(24., 12.)))
            .pb(px(self.pick(26., 10.)))
    }

    fn heading(self, colors: Palette, id: &'static str) -> impl IntoElement + use<> {
        let title = self.labels.text(id);
        div()
            .id(id)
            .debug_selector(move || id.into())
            .w_full()
            .whitespace_nowrap()
            .role(Role::Heading)
            .aria_label(title.clone())
            .text_center()
            .text_color(rgb(colors.text))
            .font_weight(FontWeight::BOLD)
            .text_size(px(
                self.pick(if id == "setup-title" { 27. } else { 23. }, 17.)
            ))
            .line_height(px(self.pick(35., 23.)))
            .child(title)
    }

    pub fn skip_tour(self) -> Control {
        let text = self.labels.text("setup-skip");
        Control::link(
            control("setup-skip")
                .debug_selector(|| "setup-skip".into())
                .aria_label(text.clone())
                .text_size(px(self.pick(13.5, 11.6)))
                .cursor_pointer()
                .child(text),
        )
    }

    pub fn welcome(
        self,
        colors: Palette,
        all: Control,
        back: Button,
        skip: Control,
        start: Button,
    ) -> Div {
        let k = self.scene / 271.;
        let mut hero = div().relative().w(px(600. * k)).h(px(self.scene));
        for (art, x, y, width) in [
            (art!("explore/lake-ccw12"), 129., 73., 177.),
            (art!("explore/plan-cw11"), 333., 51., 135.),
            (crate::settings::about::logo(), 216., 59., 168.),
        ] {
            hero = hero.child(
                img(art)
                    .absolute()
                    .left(px(x * k))
                    .top(px(y * k))
                    .size(px(width * k))
                    .object_fit(ObjectFit::Contain),
            );
        }
        let body = div()
            .flex()
            .flex_col()
            .items_center()
            .flex_1()
            .min_h_0()
            .justify_center()
            .pb(px(self.pick(16., 5.)))
            .px(px(self.pick(76., 24.)))
            .child(self.heading(colors, "setup-title"))
            .child(
                div()
                    .text_size(px(self.pick(15., 12.)))
                    .mt(px(self.pick(13., 4.)))
                    .line_height(px(self.pick(21., 15.)))
                    .text_center()
                    .text_color(rgb(colors.secondary))
                    .child(self.labels.text("setup-intro")),
            )
            .when(!self.compact, |s| {
                s.child(
                    div()
                        .text_size(px(14.))
                        .mt(px(3.))
                        .text_center()
                        .text_color(rgb(colors.secondary))
                        .child(self.labels.text("setup-intro-config")),
                )
            });
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.hero(colors, hero).child(self.top_link(all)))
            .child(body)
            .child(self.footer_row().child(back).child(skip).child(start))
    }

    pub fn permissions(
        self,
        colors: Palette,
        demo: gpui::Entity<Demo>,
        skip: Control,
        access: Option<crate::platform::clipboard::Access>,
        footer: Div,
    ) -> Div {
        use crate::ui::components::preferences::{ClipboardContext, clipboard_access, group};
        let body = div()
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .id("access-body")
            .overflow_y_scroll()
            .pt(px(self.pick(22., 4.)))
            .px(px(self.pick(30., 12.)))
            .child(self.heading(colors, "setup-access"))
            .when(!self.short, |s| {
                s.child(
                    div()
                        .flex_none()
                        .text_center()
                        .text_color(rgb(colors.secondary))
                        .text_size(px(self.pick(14., 12.)))
                        .mt(px(self.pick(6., 2.)))
                        .line_height(px(self.pick(19., 15.)))
                        .child(self.labels.text("setup-access-note")),
                )
            })
            .when(access.is_none(), |s| {
                s.child(
                    div()
                        .text_center()
                        .mt(px(6.))
                        .text_color(rgb(colors.secondary))
                        .child(self.labels.text("setup-unavailable")),
                )
            })
            .when_some(access, |s, access| {
                s.child(
                    group(colors.dark)
                        .mt(px(self.pick(16., 4.)))
                        .mb_0()
                        .flex_none()
                        .child(clipboard_access(access, ClipboardContext::Setup)),
                )
            });
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.hero(colors, demo).child(self.top_link(skip)))
            .child(body)
            .child(footer)
    }

    pub fn setup_status(
        self,
        colors: Palette,
        demo: gpui::Entity<Demo>,
        issue: Option<(&'static str, &'static str)>,
        footer: Div,
    ) -> Div {
        let (title, note) = issue.unwrap_or(("setup-ready", "setup-ready-note"));
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.hero(colors, demo))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .id("ready-body")
                    .overflow_y_scroll()
                    .child(self.message(colors, title, self.labels.text(note), issue.is_some())),
            )
            .child(footer)
    }

    pub fn languages_header(self, colors: Palette, open: Control) -> Div {
        let h = self.scene * 0.88;
        let k = h / 148.;
        let mut scene = div().relative().w(px(224. * k)).h(px(h)).child(
            img(art!("explore/scan-ccw3"))
                .absolute()
                .left(px(30. * k))
                .top(px(13. * k))
                .size(px(120. * k))
                .object_fit(ObjectFit::Contain),
        );
        for (title, x, y, selected) in [
            ("Aa", 123., 36., false),
            ("فارسی", 42., 79., true),
            ("Ä Ö", 131., 87., false),
        ] {
            scene = scene.child(
                div()
                    .absolute()
                    .left(px(x * k))
                    .top(px(y * k))
                    .w(px(79. * k))
                    .h(px(35. * k))
                    .rounded(px(11. * k))
                    .shadow_sm()
                    .flex()
                    .justify_center()
                    .items_center()
                    .text_size(px(17. * k))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(if selected {
                        theme::ON_PRIMARY
                    } else {
                        0x163467
                    }))
                    .bg(rgb(if selected {
                        theme::PRIMARY
                    } else {
                        theme::ON_PRIMARY
                    }))
                    .child(title),
            )
        }
        self.hero(colors, scene).child(self.top_link(open))
    }

    pub fn languages_heading(self, colors: Palette) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .mt(px(self.pick(8., 3.)))
            .child(self.heading(colors, "setup-languages"))
            .when(!self.compact, |s| {
                s.child(
                    div()
                        .text_center()
                        .text_color(rgb(colors.secondary))
                        .text_size(px(14.))
                        .line_height(px(18.))
                        .child(self.labels.text("setup-hint")),
                )
            })
    }

    pub fn language(
        self,
        colors: Palette,
        id: &'static str,
        name: &str,
        status: String,
        on: bool,
        focus: &gpui::FocusHandle,
    ) -> Control {
        let accent = if colors.dark {
            colors.focus
        } else {
            theme::PRIMARY
        };
        let text = form::line()
            .min_w_0()
            .flex_1()
            .justify_between()
            .child(
                div()
                    .text_size(px(self.pick(15., 12.5)))
                    .line_height(px(self.pick(20., 15.)))
                    .text_color(rgb(colors.text))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name.to_owned()),
            )
            .child(
                div()
                    .text_size(px(self.pick(12.5, 11.)))
                    .line_height(px(self.pick(17., 14.)))
                    .text_color(rgb(colors.secondary))
                    .child(status.clone()),
            );
        let key = format!("setup-{id}");
        Control::plain(
            control(key.clone())
                .track_focus(focus)
                .debug_selector(move || key.clone())
                .role(Role::CheckBox)
                .aria_label(format!("{name} · {status}"))
                .aria_toggled(if on {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                })
                .cursor_pointer()
                .flex()
                .flex_none()
                .w_full()
                .items_center()
                .min_w_0()
                .when(rtl(), |s| s.flex_row_reverse())
                .gap(px(self.pick(12., 7.)))
                .px(px(self.pick(15., 9.)))
                .h(px(self.pick(36., 31.)))
                .mb(px(self.pick(4., 3.)))
                .rounded(px(self.pick(11., 8.)))
                .border_1()
                .border_color(if on { rgb(accent) } else { rgba(colors.border) })
                .when(on, |s| {
                    s.bg(rgba(if colors.dark {
                        colors.selected
                    } else {
                        0x096adc12
                    }))
                })
                .hover(|s| s.bg(rgba(colors.hover)))
                .focus_visible(|s| s.border_2().border_color(rgb(colors.text)))
                .child(form::check(on))
                .child(text),
        )
    }

    pub fn language_note(self, colors: Palette, text: String, error: bool) -> Div {
        div()
            .text_center()
            .text_color(rgb(if error {
                colors.danger
            } else {
                colors.secondary
            }))
            .text_size(px(self.pick(12.5, 11.)))
            .line_height(px(self.pick(17., 14.)))
            .child(text)
    }
}

pub(super) fn shield(k: f32, ms: u64) -> Div {
    let face = |size: f32, color| {
        gpui::svg().absolute().left(px((300.-size/2.)*k)).top(px((134.-size/2.)*k)).size(px(size*k)).text_color(rgb(color)).data(br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><path d="M100 4L184 34V87Q184 159 100 196Q16 159 16 87V34Z"/></svg>"#)
    };
    let u = scene::progress(ms, 240, 760);
    div()
        .size_full()
        .child(face(209., 0xe9f7ff))
        .child(face(195., 0x125bc6))
        .child(
            div()
                .absolute()
                .left(px(246. * k))
                .top(px(76. * k))
                .w(px(108. * k * u))
                .overflow_hidden()
                .child(crate::icon("M4 12l5 5L20 6", 108. * k, theme::ON_PRIMARY)),
        )
}

pub(super) fn celebrate(k: f32, ms: u64) -> Div {
    let mut scene = div().size_full();
    for (x, y, size, color) in [
        (-145., -47., 36., 0xffe185),
        (139., -64., 28., 0xffffff),
        (-121., 68., 19., 0xffffff),
        (169., 15., 17., 0x98fff0),
    ] {
        let u = scene::progress(ms, 260, 970);
        let place = |width: f32, height: f32| {
            div()
                .absolute()
                .rounded_full()
                .left(px((300. + x * (0.78 + 0.22 * u) - width / 2.) * k))
                .top(px((135. + y * (0.78 + 0.22 * u) - height / 2.) * k))
                .w(px(width * k))
                .h(px(height * k))
                .bg(rgb(color))
                .opacity(u)
        };
        scene = scene.child(place(size, 5.)).child(place(5., size));
    }
    scene
}
