use super::*;
use theme::Theme;

fn radio(mut row: gpui::Stateful<Div>, label: String, on: bool, colors: Palette) -> Control {
    row = row
        .role(Role::RadioButton)
        .aria_label(label)
        .aria_toggled(if on {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .cursor_pointer()
        .flex()
        .items_center()
        .flex_none()
        .border_1()
        .border_color(if on {
            rgb(colors.focus)
        } else {
            rgba(colors.border)
        })
        .when(on, |s| s.bg(rgba(colors.selected)))
        .when(!on, |s| s.hover(|s| s.bg(rgba(colors.hover))))
        .focus_visible(|s| s.border_2().border_color(rgb(colors.text)));
    Control::plain(row)
}

fn settings_picture(k: f32) -> Div {
    let p = |v| px(v * k);
    let half = |dark| {
        let c = Palette::new(dark);
        let mut side = div()
            .relative()
            .w(p(118.))
            .h_full()
            .bg(rgb(c.surface))
            .when(dark, |s| s.rounded_r(p(14.)))
            .when(!dark, |s| s.rounded_l(p(14.)));
        for (i, len) in [46., 64., 37., 52.].into_iter().enumerate() {
            let y = 41. + i as f32 * 25.;
            let block = |x, w, h, fill| {
                div()
                    .absolute()
                    .left(p(x))
                    .top(p(y - h / 2.))
                    .w(p(w))
                    .h(p(h))
                    .rounded(p(4.))
                    .bg(rgb(fill))
            };
            if dark {
                let on = i % 2 == 0;
                side = side
                    .child(block(0., len * 0.52, 6., c.disabled).rounded_l(px(0.)))
                    .child(
                        block(74., 28., 16., if on { theme::PRIMARY } else { c.disabled })
                            .rounded_full(),
                    )
                    .child(
                        block(if on { 88. } else { 76. }, 12., 12., theme::ON_PRIMARY)
                            .rounded_full(),
                    );
            } else {
                side = side
                    .child(block(
                        17.,
                        15.,
                        15.,
                        [0x4284ee, 0x33b989, 0x9367e7, 0xf5a041][i],
                    ))
                    .child(
                        block(41., 77., 6., c.disabled)
                            .rounded_l(p(4.))
                            .rounded_r(px(0.)),
                    );
            }
        }
        side
    };
    let mut bar = div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(p(25.))
        .flex()
        .items_center()
        .pl(p(12.))
        .gap(p(5.))
        .rounded_t(p(14.))
        .bg(rgba(theme::CARD));
    for color in [0xff6058, 0xffbd2e, 0x28c840] {
        bar = bar.child(div().size(p(7.)).rounded_full().bg(rgb(color)));
    }
    div()
        .relative()
        .flex()
        .w(p(236.))
        .h(p(137.))
        .rounded(p(14.))
        .overflow_hidden()
        .shadow_md()
        .child(half(false))
        .child(half(true))
        .child(bar)
}

fn translation_picture(k: f32) -> Div {
    let tile = |x, y, dark, glyph| {
        div()
            .absolute()
            .left(px(x * k))
            .top(px(y * k))
            .size(px(86. * k))
            .rounded(px(20. * k))
            .shadow_md()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(if dark { 0x105cd6 } else { theme::ON_PRIMARY }))
            .border_1()
            .border_color(rgba(0xffffff99))
            .child(crate::icon(
                glyph,
                54. * k,
                if dark { theme::ON_PRIMARY } else { 0x164697 },
            ))
    };
    div()
        .relative()
        .w(px(150. * k))
        .h(px(124. * k))
        .child(tile(
            0.,
            0.,
            false,
            "M4 6h16M12 3v3M16 6Q14 16 4 20M7 10Q11 18 20 20",
        ))
        .child(tile(64., 38., true, "M5 20L11 4H13L19 20M8 14H16"))
}

impl Layout<'_> {
    pub fn app_language(self, colors: Palette, tag: &str, name: &str, on: bool) -> Control {
        let key = format!("setup-app-{}", if tag.is_empty() { "system" } else { tag });
        let label = crate::ui::components::picker::choice_label(name);
        let row = crate::ui::target(key.clone())
            .debug_selector(move || key.clone())
            .when(rtl(), |s| s.flex_row_reverse())
            .justify_between()
            .px(px(15.))
            .w_full()
            .h(px(self.pick(34., if self.short { 28. } else { 26. })))
            .mb(px(4.))
            .rounded(px(10.))
            .text_size(px(self.pick(15., 13.)))
            .text_color(rgb(colors.text))
            .child(label.clone())
            .when(on, |s| {
                s.font_weight(FontWeight::SEMIBOLD).child(crate::icon(
                    "M4 12l5 5 11-11",
                    18.,
                    colors.focus,
                ))
            });
        radio(row, label, on, colors)
    }

    pub fn language_list(
        self,
        colors: Palette,
        scroll: &gpui::ScrollHandle,
        focus: &gpui::FocusHandle,
        rows: impl IntoIterator<Item = Control>,
    ) -> form::ControlGroup {
        form::ControlGroup(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .w(px(self.pick(390., 300.)))
                .child(
                    form::scroll("setup-language", scroll)
                        .track_focus(focus)
                        .aria_label(tr("language"))
                        .rounded(px(14.))
                        .p(px(3.))
                        .border_1()
                        .border_color(rgba(0))
                        .focus_visible(|s| s.border_color(rgb(colors.focus)))
                        .flex()
                        .flex_col()
                        .children(rows),
                ),
        )
    }

    pub fn language_page(
        self,
        colors: Palette,
        all: Control,
        list: form::ControlGroup,
        next: Button,
    ) -> Div {
        let h = self.pick(148., if self.short { 51. } else { 69. });
        div()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .child(
                self.backdrop(colors, h)
                    .child(translation_picture(h / 148.))
                    .child(self.top_link(all)),
            )
            .child(
                div()
                    .my(px(self.pick(12., 4.)))
                    .child(self.heading(colors, "setup-choose-language")),
            )
            .child(list)
            .child(
                div()
                    .mt(px(self.pick(12., 6.)))
                    .mb(px(self.pick(26., 10.)))
                    .child(next),
            )
    }

    pub fn theme_card(self, colors: Palette, key: &'static str, theme: Theme, on: bool) -> Control {
        let label = tr(key);
        let icon = match theme {
            Theme::Light => {
                "M12 7a5 5 0 1 1 0 10 5 5 0 1 1 0-10M12 2v1M12 21v1M2 12h1M21 12h1M5 5l1 1M18 18l1 1M5 19l1-1M18 6l1-1"
            }
            Theme::Dark => "M21 13A9 9 0 0 1 11 3a9 9 0 1 0 10 10Z",
            Theme::System => {
                "M5 4H19Q21 4 21 6V15Q21 17 19 17H5Q3 17 3 15V6Q3 4 5 4M12 17v4M8 21h8"
            }
        };
        let row = control(key)
            .debug_selector(move || key.into())
            .relative()
            .flex_col()
            .justify_center()
            .gap(px(self.pick(11., 5.)))
            .size(px(self.pick(124., 82.)))
            .mx(px(self.pick(8., 5.)))
            .rounded(px(self.pick(17., 12.)))
            .text_color(rgb(colors.text))
            .text_size(px(self.pick(15., 12.)))
            .font_weight(FontWeight::SEMIBOLD)
            .child(crate::icon(
                icon,
                self.pick(35., 23.),
                if on { colors.focus } else { colors.secondary },
            ))
            .child(label.clone())
            .when(on, |s| {
                s.child(
                    div()
                        .absolute()
                        .top(px(self.pick(9., 6.)))
                        .right(px(self.pick(9., 6.)))
                        .child(form::check(true)),
                )
            });
        radio(row, label, on, colors)
    }

    pub fn theme_page(
        self,
        colors: Palette,
        all: Control,
        cards: Div,
        back: Button,
        next: Button,
    ) -> Div {
        let h = self.pick(211., if self.short { 80. } else { 103. });
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                self.backdrop(colors, h)
                    .child(settings_picture(h / 211.))
                    .child(self.top_link(all)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .flex_1()
                    .gap(px(self.pick(22., 8.)))
                    .child(self.heading(colors, "setup-choose-theme"))
                    .child(cards),
            )
            .child(self.setup_footer(back, next))
    }
}
