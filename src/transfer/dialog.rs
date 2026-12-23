use super::conflict::{Answer, Choice, Question};
use crate::{
    ShelfWindow,
    i18n::{rtl, tr},
    panel_size,
    ui::Palette,
};
use gpui::{
    AsyncWindowContext, Context, Div, FontWeight, KeyDownEvent, WeakEntity, Window, div,
    prelude::*, px, rgb, size,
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
        } else if event.keystroke.key == "tab" {
            crate::ui::components::form::tab(event.keystroke.modifiers.shift, window, cx);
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

    pub(crate) fn render(&self, colors: Palette, cx: &Context<ShelfWindow>) -> Div {
        let checked = self.checked;
        let checkbox = crate::ui::components::form::checkbox("transfer-apply-all", checked)
            .on_click(cx.listener(|view, _, _, cx| {
                if let Some(dialog) = &mut view.transfer_dialog {
                    dialog.checked = !dialog.checked;
                    cx.notify();
                }
            }));
        let actions = self.question.choices.iter().copied().map(|choice| {
            let key = choice.key();
            crate::ui::components::button::dialog(key, choice == Choice::KeepBoth).on_click(
                cx.listener(move |view, _, window, cx| Self::finish(view, choice, window, cx)),
            )
        });
        div()
            .size_full()
            .p(px(20.))
            .flex()
            .flex_col()
            .justify_between()
            .bg(rgb(colors.surface))
            .text_color(rgb(colors.text))
            .text_size(px(13.))
            .line_height(px(18.))
            .when(rtl(), |el| el.text_right())
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr(self.question.message)),
            )
            .child(
                div().text_color(rgb(colors.secondary)).children(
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
