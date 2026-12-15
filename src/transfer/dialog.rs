use super::conflict::{Answer, Choice, Question};
use crate::{
    BLUE, INK, MUTED, ShelfWindow,
    i18n::{rtl, tr},
    icon, panel_size, target,
};
use gpui::{
    AsyncWindowContext, Context, Div, FontWeight, KeyDownEvent, Role, Toggled, WeakEntity, Window,
    div, prelude::*, px, rgb, rgba, size,
};

pub(crate) struct Dialog {
    question: Question,
    checked: bool,
    reply: async_channel::Sender<Answer>,
}

pub(super) fn dialog_size() -> gpui::Size<gpui::Pixels> {
    size(px(400.), px(232.))
}

// GPUI's built-in prompt only supports buttons. Keep the checkbox and its actions
// together in the owning shelf when a native checkbox sheet isn't available.
pub(super) async fn present(
    question: Question,
    shelf: &WeakEntity<ShelfWindow>,
    cx: &mut AsyncWindowContext,
) -> Option<Answer> {
    let (reply, response) = async_channel::bounded(1);
    shelf
        .update_in(cx, |view, window, cx| {
            view.transfer_dialog = Some(Dialog {
                question,
                checked: false,
                reply,
            });
            view.resize_panel(dialog_size(), window, cx);
            window.focus(&view.focus, cx);
        })
        .ok()?;
    response.recv().await.ok()
}

impl Dialog {
    pub(crate) fn key(
        view: &mut ShelfWindow,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        if event.keystroke.key == "escape" {
            Self::finish(view, Choice::Skip, window, cx);
            cx.stop_propagation();
        }
    }

    fn finish(
        view: &mut ShelfWindow,
        choice: Choice,
        window: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        if let Some(dialog) = view.transfer_dialog.take() {
            view.resize_panel(panel_size(view.expanded), window, cx);
            window.focus(&view.focus, cx);
            let _ = dialog.reply.try_send(Answer {
                choice,
                apply_all: dialog.checked,
            });
        }
    }

    pub(crate) fn render(&self, cx: &Context<ShelfWindow>) -> Div {
        let checked = self.checked;
        let checkbox = target("transfer-apply-all")
            .debug_selector(|| "transfer-apply-all".to_owned())
            .tab_index(0)
            .focus_visible(|s| s.bg(rgba(0x1675e51c)))
            .role(Role::CheckBox)
            .aria_label(tr("transfer-apply-all"))
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .cursor_pointer()
            .flex()
            .gap_2()
            .items_center()
            .when(rtl(), |row| row.flex_row_reverse())
            .child(
                div()
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgba(0x00000045))
                    .bg(rgb(if checked { BLUE } else { 0xffffff }))
                    .when(checked, |el| {
                        el.child(icon("M5 12l5 5L19 7", 14., 0xffffff))
                    }),
            )
            .child(tr("transfer-apply-all"))
            .on_click(cx.listener(|view, _, _, cx| {
                if let Some(dialog) = &mut view.transfer_dialog {
                    dialog.checked = !dialog.checked;
                    cx.notify();
                }
            }));
        let actions = self.question.choices.iter().copied().map(|choice| {
            let key = choice.key();
            target(key)
                .debug_selector(move || key.to_owned())
                .tab_index(0)
                .focus_visible(|s| s.border_2().border_color(rgb(INK)))
                .role(Role::Button)
                .aria_label(tr(key))
                .cursor_pointer()
                .flex()
                .flex_1()
                .justify_center()
                .items_center()
                .h(px(30.))
                .rounded_full()
                .bg(rgba(0x00000010))
                .when(choice != Choice::KeepBoth, |s| {
                    s.hover(|s| s.bg(rgba(0x00000020)))
                })
                .when(choice == Choice::KeepBoth, |s| {
                    s.bg(rgb(BLUE))
                        .text_color(rgb(0xffffff))
                        .hover(|s| s.bg(rgb(0x1265cb)))
                })
                .child(tr(key))
                .on_click(
                    cx.listener(move |view, _, window, cx| Self::finish(view, choice, window, cx)),
                )
        });
        div()
            .size_full()
            .p(px(20.))
            .flex()
            .flex_col()
            .justify_between()
            .bg(rgb(0xfafafa))
            .text_color(rgb(INK))
            .text_size(px(13.))
            .line_height(px(18.))
            .when(rtl(), |el| el.text_right())
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr(self.question.message)),
            )
            .child(
                div().text_color(rgb(MUTED)).children(
                    self.question
                        .detail
                        .lines()
                        .map(|line| div().truncate().child(line.to_owned())),
                ),
            )
            .child(checkbox)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(rtl(), |row| row.flex_row_reverse())
                    .children(actions),
            )
    }
}
