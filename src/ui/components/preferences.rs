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

#[derive(Clone, Copy)]
pub(crate) enum ClipboardContext {
    Setup,
    General,
}

pub(crate) fn clipboard_access(
    access: crate::platform::clipboard::Access,
    context: ClipboardContext,
) -> Div {
    use crate::platform::clipboard::{self, Access};
    let status = match access {
        Access::Default => "setup-access-new",
        Access::Ask => "setup-access-ask",
        Access::AlwaysAllow => "setup-access-yes",
        Access::AlwaysDeny => "setup-access-no",
    };
    let manage = matches!(
        (context, access),
        (_, Access::AlwaysDeny) | (ClipboardContext::General, Access::Ask)
    );
    let control = row().when(manage, |s| {
        s.child(
            super::button::secondary("clipboard-settings", "setup-system")
                .on_click(move |_, _, cx| clipboard::manage(access, cx)),
        )
    });
    div()
        .child(
            setting(
                crate::ShelfAction::Paste.icon_path(),
                "clipboard-shelf",
                Some(status),
                control,
            )
            .when(manage, |s| s.py(px(6.))),
        )
        .when(manage, |s| s.child(small(tr("setup-guide")).pb(px(6.))))
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::ui::components::form;
    #[gpui::test]
    fn clipboard_management_only_has_a_target_when_actionable(cx: &mut gpui::TestAppContext) {
        use crate::platform::clipboard::Access::{self, *};
        use ClipboardContext::*;
        struct Row(Access, ClipboardContext);
        impl gpui::Render for Row {
            fn render(
                &mut self,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> impl IntoElement {
                clipboard_access(self.0, self.1)
            }
        }
        let (panel, w) = cx.add_window_view(|_, _| Row(AlwaysDeny, Setup));
        for context in [Setup, General] {
            for access in [AlwaysDeny, AlwaysAllow, Ask, Default] {
                panel.update(w, |v, cx| {
                    *v = Row(access, context);
                    cx.notify();
                });
                w.run_until_parked();
                let enabled = access == AlwaysDeny || (access == Ask && matches!(context, General));
                assert_eq!(w.debug_bounds("setup-system").is_some(), enabled);
                w.update(|w, cx| {
                    w.blur(cx);
                    w.focus_next(cx);
                    assert_eq!(w.focused(cx).is_some(), enabled);
                });
            }
        }
    }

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
