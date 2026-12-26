use super::*;
use gpui::{Entity, FocusHandle};

#[derive(Clone, Copy)]
pub(crate) enum RouteButton {
    Continue,
    Previous,
    Next,
    Try,
    Quick,
    Full,
}

impl Layout<'_> {
    pub(super) fn glass(
        self,
        id: &'static str,
        label: String,
        face: impl IntoElement,
    ) -> gpui::Stateful<Div> {
        let h = self.pick(35., 29.);
        control(id)
            .debug_selector(move || id.into())
            .aria_label(label.clone())
            .tooltip(move |_, cx| cx.new(|_| form::Tip(label.clone())).into())
            .cursor_pointer()
            .flex_none()
            .min_w(px(h))
            .h(px(h))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(theme::ON_PRIMARY))
            .bg(rgba(0x092658bf))
            .border_1()
            .border_color(rgba(0xffffff44))
            .hover(|s| s.bg(rgba(0x09234ce0)))
            .active(|s| s.bg(rgb(theme::PRIMARY)))
            .focus_visible(|s| {
                s.border_2()
                    .border_color(rgb(theme::ON_PRIMARY))
                    .shadow_sm()
            })
            .child(face)
    }

    pub fn catalog_button(self, count: String, focus: &FocusHandle) -> Control {
        let face = form::line()
            .px(px(self.pick(13., 10.)))
            .gap(px(5.))
            .text_size(px(self.pick(13., 11.2)))
            .font_weight(FontWeight::SEMIBOLD)
            .child(crate::icon(
                "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z",
                16.,
                theme::ON_PRIMARY,
            ))
            .child(count.clone());
        Control::plain(self.glass("tour-list", count, face).track_focus(focus))
    }

    pub fn close(self) -> Control {
        Control::plain(self.glass(
            "tour-close",
            self.labels.text("tour-explore-ui-close"),
            crate::icon(
                "M7 7l10 10M17 7L7 17",
                self.pick(24., 20.),
                theme::ON_PRIMARY,
            ),
        ))
    }

    pub fn browse_header(
        self,
        list: Control,
        close: Control,
        replay: Option<&Entity<Demo>>,
        skip: Option<Control>,
    ) -> Div {
        let mut actions = form::line().gap(px(7.)).children(skip);
        if let Some(demo) = replay {
            let target = demo.downgrade();
            let button = self
                .glass(
                    "tour-demo-play",
                    self.labels.text("tour-explore-ui-again"),
                    crate::icon(
                        "M4 5v6h6M4 11a8 8 0 1 1 1.8 6",
                        self.pick(19., 16.),
                        theme::ON_PRIMARY,
                    ),
                )
                .on_click(move |_, w, cx| {
                    let _ = target.update(cx, |v, cx| v.replay(w, cx));
                });
            actions = actions.child(button);
        }
        let pad = px(self.pick(15., 10.));
        form::line()
            .absolute()
            .top(pad)
            .left(pad)
            .right(pad)
            .justify_between()
            .child(list)
            .child(actions.child(close))
    }

    pub fn more(self, label: String, focus: &FocusHandle) -> Option<Control> {
        (!self.compact).then(|| {
            Control::link(
                control("tour-more")
                    .mt(px(7.))
                    .track_focus(focus)
                    .debug_selector(|| "tour-more".into())
                    .aria_label(label.clone())
                    .cursor_pointer()
                    .flex()
                    .justify_center()
                    .items_center()
                    .h(px(33.))
                    .rounded(px(8.))
                    .px(px(8.))
                    .text_size(px(13.3))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label),
            )
        })
    }

    pub fn route(self, action: RouteButton, catalog: bool, primary: bool) -> Button {
        use RouteButton::*;
        let (id, key) = match action {
            Continue => ("setup-next", "setup-next"),
            Previous => ("tour-prev", "tour-explore-ui-prev"),
            Next => ("tour-next", "tour-explore-ui-next"),
            Try => ("tour-try", "tour-explore-ui-practice"),
            Quick => ("tour-quick", "tour-explore-ui-quick"),
            Full => ("tour-full", "tour-explore-ui-full"),
        };
        let width = if catalog {
            (self.width - 4. * self.pick(17., 9.)) / 3.
        } else {
            self.pick(124., 94.).min(self.width * 0.28)
        };
        button::titled(
            id,
            id,
            self.labels.text(key),
            if primary {
                ButtonStyle::Primary
            } else {
                ButtonStyle::Normal
            },
            true.into(),
        )
        .size(ButtonSize::Tour {
            width,
            height: self.pick(36., if catalog { 27. } else { 29. }),
            font: self.pick(13.8, if catalog { 11.5 } else { 12.3 }),
            quiet: false,
        })
    }

    pub fn browse_footer(
        self,
        colors: Palette,
        progress: (String, usize, usize),
        leading: Button,
        trailing: Button,
    ) -> Div {
        let (label, n, count) = progress;
        let width = self.pick(139., 116.).min(self.width * 0.32);
        let bar = form::line()
            .w(px(width))
            .h(px(3.))
            .rounded_full()
            .bg(rgba(colors.border))
            .child(
                div()
                    .rounded_full()
                    .h_full()
                    .bg(rgb(colors.focus))
                    .w(px(width * n as f32 / count.max(1) as f32)),
            );
        let position = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(3.))
            .id("tour-progress")
            .role(Role::ProgressIndicator)
            .aria_label(label.clone())
            .aria_min_numeric_value(1.)
            .aria_max_numeric_value(count as f64)
            .aria_numeric_value(n as f64)
            .text_color(rgb(colors.secondary))
            .text_size(px(self.pick(12.4, 10.7)))
            .line_height(px(15.))
            .child(label)
            .child(bar);
        let pad = px(self.pick(23., 11.));
        form::line()
            .relative()
            .flex_none()
            .justify_between()
            .w_full()
            .px(pad)
            .mb(pad)
            .child(leading)
            .child(position)
            .child(trailing)
    }

    pub fn catalog_back(self) -> Control {
        let text = self.labels.text("tour-explore-ui-back");
        Control::plain(
            self.glass(
                "tour-return",
                text.clone(),
                div()
                    .text_size(px(self.pick(14., 12.)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text),
            )
            .w(px(self.pick(88., 76.))),
        )
    }

    pub fn catalog_header(self, colors: Palette, back: Control, skip: Option<Control>) -> Div {
        let title = self.labels.text("tour-explore-ui-all");
        form::line()
            .relative()
            .w_full()
            .h(px(self.pick(81., 44.)))
            .flex_none()
            .justify_between()
            .px(px(self.pick(17., 9.)))
            .child(coast(colors))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_t(px(crate::ui::RADIUS - 1.))
                    .bg(rgba(0x051c528c)),
            )
            .child(
                div()
                    .id("tour-index-heading")
                    .role(Role::Heading)
                    .aria_label(title.clone())
                    .text_color(rgb(theme::ON_PRIMARY))
                    .text_size(px(self.pick(21., 16.)))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(form::line().gap(px(6.)).children(skip).child(back))
    }

    pub fn topic(self, colors: Palette, n: usize, label: String, selected: bool) -> Control {
        let h = self.pick(49., if self.short { 23. } else { 27. });
        let german = locale() == "de";
        let target = control(("tour-topic", n))
            .debug_selector(move || format!("tour-topic-{n}"))
            .aria_label(label.clone())
            .aria_toggled(if selected {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .cursor_pointer()
            .flex_none()
            .h(px(h - 1.))
            .mb(px(1.))
            .w_full()
            .rounded(px(self.pick(11., 7.)))
            .text_color(rgb(if selected { colors.focus } else { colors.text }))
            .when(selected, |s| {
                s.bg(rgba(colors.selected))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!selected, |s| s.hover(|s| s.bg(rgba(colors.hover))))
            .child(
                form::line()
                    .h_full()
                    .px(px(self.pick(9., 3.)))
                    .gap(px(self.pick(7., 3.)))
                    .child(
                        img(scenes::topic_icon(n))
                            .size(px(self.pick(34., 20.)))
                            .object_fit(ObjectFit::Contain),
                    )
                    .text_size(px(if german {
                        self.pick(13.5, 9.8)
                    } else {
                        self.pick(14., 10.5)
                    }))
                    .child(label),
            );
        Control::plain(target)
    }

    pub fn lesson(self, colors: Palette, index: usize, number: String, label: String) -> Control {
        let h = self.pick(62., if self.short { 30. } else { 37. });
        let target = control(("tour-item", index))
            .debug_selector(move || format!("tour-item-{index}"))
            .cursor_pointer()
            .h(px(h))
            .w_full()
            .flex_none()
            .aria_label(format!("{number} · {label}"))
            .border_b_1()
            .border_color(rgba(colors.border))
            .hover(|s| s.bg(rgba(colors.hover)))
            .child(
                form::line()
                    .size_full()
                    .child(
                        div()
                            .flex_none()
                            .w(px(self.pick(40., 24.)))
                            .text_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(colors.focus))
                            .text_size(px(self.pick(13., 10.)))
                            .child(number),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(self.pick(15., 11.2)))
                            .font_weight(FontWeight::MEDIUM)
                            .when(rtl(), |s| s.text_right())
                            .child(label),
                    )
                    .child(crate::icon(
                        if rtl() {
                            "M15 5l-7 7 7 7"
                        } else {
                            "M9 5l7 7-7 7"
                        },
                        self.pick(17., 14.),
                        colors.secondary,
                    )),
            );
        Control::plain(target)
    }

    pub fn catalog(
        self,
        colors: Palette,
        topics: Vec<Control>,
        items: Vec<Control>,
        actions: [Button; 3],
    ) -> Div {
        let pad = px(self.pick(17., 8.));
        let top = px(self.pick(14., 5.));
        let index = form::line()
            .w_full()
            .min_h_0()
            .flex_1()
            .items_stretch()
            .child(
                div()
                    .id("tour-topics")
                    .overflow_y_scroll()
                    .flex_none()
                    .w(px(self.pick(219., 144.)))
                    .pt(top)
                    .px(px(7.))
                    .bg(rgb(colors.surface))
                    .children(topics),
            )
            .child(
                div()
                    .id("tour-lessons")
                    .overflow_y_scroll()
                    .flex_1()
                    .px(pad)
                    .pt(top)
                    .children(items),
            );
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .child(index)
            .child(
                form::line()
                    .justify_between()
                    .flex_none()
                    .w_full()
                    .px(pad)
                    .py(px(self.pick(14., 5.)))
                    .children(actions),
            )
    }
}
