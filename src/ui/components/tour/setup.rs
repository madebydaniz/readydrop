use super::*;
mod appearance;

impl Layout<'_> {
    pub fn setup_link(self, id: &'static str) -> Control {
        let label = self.labels.text(id);
        let face = div()
            .px(px(self.pick(15., 9.)))
            .text_size(px(self.pick(13., 11.5)))
            .font_weight(FontWeight::SEMIBOLD)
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
            "setup-start" | "setup-skip" | "setup-next" | "setup-back" => self.pick(162., 132.),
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
        form::line()
            .flex_none()
            .w_full()
            .justify_between()
            .px(px(self.pick(24., 12.)))
            .pb(px(self.pick(26., 10.)))
            .child(leading)
            .child(trailing)
    }

    fn backdrop(self, colors: Palette, height: f32) -> Div {
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(height))
            .overflow_hidden()
            .flex()
            .justify_center()
            .items_center()
            .child(coast(colors))
    }

    fn heading(self, colors: Palette, id: &'static str) -> impl IntoElement + use<> {
        let title = self.labels.text(id);
        div()
            .id(id)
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

    pub fn welcome(self, colors: Palette, all: Control, skip: Button, start: Button) -> Div {
        let h = self.pick(271., if self.short { 108. } else { 143. });
        let k = h / 271.;
        let mut hero = self.backdrop(colors, h);
        for (art, x, y, width) in [
            (art!("explore/lake-ccw12"), 129., 73., 177.),
            (art!("explore/plan-cw11"), 333., 51., 135.),
            (crate::settings::about::logo(), 216., 59., 168.),
        ] {
            hero = hero.child(
                img(art)
                    .absolute()
                    .left(px((self.width - 600. * k) / 2. + x * k))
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
            .pt(px(self.pick(24., 10.)))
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
            .child(hero.child(self.top_link(all)))
            .child(body)
            .child(self.setup_footer(skip, start))
    }

    pub fn languages_header(self, colors: Palette, open: Control) -> Div {
        let h = self.pick(98., if self.short { 45. } else { 66. });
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
        let art = self
            .backdrop(colors, h)
            .child(scene)
            .child(self.top_link(open));
        div()
            .w_full()
            .flex_none()
            .child(art)
            .child(
                div()
                    .mt(px(self.pick(15., 3.)))
                    .child(self.heading(colors, "setup-languages")),
            )
            .when(!self.compact, |s| {
                s.child(
                    div()
                        .text_center()
                        .text_color(rgb(colors.secondary))
                        .text_size(px(14.))
                        .mt(px(3.))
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
