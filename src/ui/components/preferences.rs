use super::form::{line as row, small};
use crate::{
    i18n::{rtl, tr},
    icon,
    ui::components::picker::choice_label,
};
use gpui::{Div, div, prelude::*, px, rgb, rgba};

pub(crate) fn group(dark: bool) -> Div {
    div()
        .bg(rgb(super::theme::Palette::new(dark).group))
        .rounded(px(12.))
        .px(px(10.))
        .mb(px(10.))
}

pub(crate) fn divider() -> Div {
    div().border_t_1().border_color(rgba(0x88888825))
}

pub(crate) fn setting(
    path: &str,
    label: &'static str,
    help: Option<&'static str>,
    control: impl IntoElement,
) -> Div {
    row()
        .py(px(10.))
        .gap(px(10.))
        .min_h(px(44.))
        .child(div().flex_none().child(icon(path, 16., 0x8c8c91)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(rtl(), |s| s.text_right())
                .child(choice_label(label))
                .when_some(help, |s, text| s.child(small(tr(text)).mt(px(3.)))),
        )
        .child(div().min_w_0().child(control))
}

pub(crate) fn clipboard_access(access: crate::platform::clipboard::Access) -> Div {
    let status = tr(access.status);
    let actions = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.))
        .child(
            small(status.clone())
                .id("clipboard-access")
                .role(gpui::Role::Status)
                .aria_label(status),
        )
        .child(
            super::button::secondary("clipboard-settings", "setup-system")
                .on_click(move |_, _, cx| cx.open_url(access.settings_url)),
        );
    setting(
        crate::ShelfAction::Paste.icon_path(),
        "clipboard-shelf",
        Some("setup-access-note"),
        actions,
    )
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::ui::components::form;
    #[gpui::test]
    fn preferences_use_the_shared_switch_in_both_themes(cx: &mut gpui::TestAppContext) {
        struct Panel(bool);
        impl gpui::Render for Panel {
            fn render(
                &mut self,
                _: &mut gpui::Window,
                cx: &mut gpui::Context<Self>,
            ) -> impl IntoElement {
                let toggle = form::switch("align", self.0, form::SwitchStyle::Preference).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.0 = !v.0;
                        cx.notify()
                    }),
                );
                group(self.0)
                    .child(setting(crate::ui::SLIDERS, "align", None, toggle))
                    .child(divider())
            }
        }
        let (p, w) = cx.add_window_view(|_, _| Panel(false));
        w.run_until_parked();
        for checked in [true, false] {
            form::click(w, "align");
            assert_eq!(p.read_with(w, |p, _| p.0), checked);
        }
    }
}
