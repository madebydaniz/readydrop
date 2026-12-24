use super::{
    button::{Control, control},
    form,
    text_preview::isolate,
    theme::Palette,
};
use gpui::{FontWeight, prelude::*, px, rgb, rgba};

pub(crate) struct FindingRow {
    pub index: usize,
    pub value: String,
    pub category: String,
    pub location: String,
    pub context: String,
    pub checked: bool,
    pub current: bool,
}

impl FindingRow {
    pub fn render(
        self,
        dark: bool,
        locate: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
        toggle: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
        extra: Option<super::button::Button>,
    ) -> impl IntoElement {
        let p = Palette::new(dark);
        let id = self.index;
        let check = control(("check-match", id))
            .debug_selector(move || format!("check-match-{id}"))
            .role(gpui::Role::CheckBox)
            .aria_label(format!("{} {}", self.category, id + 1))
            .aria_toggled(if self.checked {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .cursor_pointer()
            .flex()
            .justify_center()
            .items_center()
            .size(px(26.))
            .rounded(px(6.))
            .hover(|s| s.bg(rgba(p.hover)))
            .child(form::check(self.checked))
            .on_click(toggle);
        let body = control(("match", id))
            .debug_selector(move || format!("match-{id}"))
            .aria_label(format!("{} {}", self.category, self.location))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .rounded(px(6.))
            .px(px(4.))
            .py(px(3.))
            .child(
                form::line()
                    .gap(px(5.))
                    .child(form::small((id + 1).to_string()).text_color(rgb(p.secondary)))
                    .child(
                        form::label(isolate(&self.value))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    ),
            )
            .child(
                form::row()
                    .justify_between()
                    .child(form::small(self.category).min_w_0().truncate())
                    .child(form::small(isolate(&self.location)).flex_none()),
            )
            .when(!self.context.is_empty(), |r| {
                r.child(form::small(isolate(&self.context)).truncate())
            })
            .on_click(locate);
        form::line()
            .flex_none()
            .h(px(68.))
            .w_full()
            .p(px(4.))
            .rounded(px(9.))
            .when(self.current, |el| el.bg(rgba(p.selected)))
            .when(!self.current, |el| el.hover(|s| s.bg(rgba(p.hover))))
            .child(Control::plain(check))
            .child(Control::plain(body))
            .when_some(extra, |r, b| r.child(b))
    }
}
