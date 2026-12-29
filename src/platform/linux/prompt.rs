use gpui::{App, PromptButton, PromptLevel, Task, Window};
use gtk::{ButtonsType, DialogFlags, MessageDialog, MessageType, ResponseType, prelude::*};
use std::{cell::Cell, rc::Rc, time::Duration};

struct NativeDialog(MessageDialog);

impl Drop for NativeDialog {
    fn drop(&mut self) {
        // GTK owns top-level references until destruction, even on task cancellation.
        unsafe { self.0.destroy() }
    }
}

fn answer(response: ResponseType, count: usize) -> Option<usize> {
    match response {
        ResponseType::Other(i) if usize::from(i) < count => Some(usize::from(i)),
        _ => None,
    }
}

pub(crate) fn present(
    window: &Window,
    cx: &mut App,
    level: PromptLevel,
    title: &str,
    detail: Option<&str>,
    buttons: &[PromptButton],
    apply_all: Option<&str>,
) -> Option<Task<Option<(usize, bool)>>> {
    if cx.is_test() || buttons.is_empty() || buttons.len() > u16::MAX as usize {
        return None;
    }
    super::init_desktop().ok()?;
    let kind = match level {
        PromptLevel::Info => MessageType::Info,
        PromptLevel::Warning => MessageType::Warning,
        PromptLevel::Critical => MessageType::Error,
    };
    let dialog = MessageDialog::new(
        None::<&gtk::Window>,
        DialogFlags::MODAL,
        kind,
        ButtonsType::None,
        &title.replace('\0', "�"),
    );
    dialog.set_title("ReadyDrop");
    dialog.set_keep_above(true);
    dialog.set_icon_name(Some("readydrop"));
    if crate::i18n::rtl() {
        dialog.set_direction(gtk::TextDirection::Rtl);
    }
    dialog.format_secondary_text(detail.map(|s| s.replace('\0', "�")).as_deref());
    let check = apply_all.map(|label| {
        let control = gtk::CheckButton::with_label(label);
        dialog.content_area().add(&control);
        control
    });
    let count = buttons.len();
    for (i, button) in buttons.iter().enumerate() {
        let id = ResponseType::Other(i as u16);
        dialog.add_button(button.label(), id);
        if count == 1 || button.is_cancel() {
            dialog.set_default_response(id);
        }
    }
    let result = Rc::new(Cell::new(None));
    let reply = result.clone();
    dialog.connect_response(move |_, id| reply.set(Some(id)));
    let owner = window.window_handle();
    let guard = NativeDialog(dialog);
    guard.0.show_all();
    guard.0.present();
    Some(cx.spawn(async move |cx| {
        let _guard = guard;
        loop {
            super::pump();
            if !cx.update(|cx| cx.windows().contains(&owner)) {
                return None;
            }
            if let Some(response) = result.take() {
                let index = answer(response, count)?;
                return Some((index, check.is_some_and(|c| c.is_active())));
            }
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
        }
    }))
}

#[test]
fn closing_or_unknown_response_cannot_confirm_a_destructive_choice() {
    for response in [
        ResponseType::DeleteEvent,
        ResponseType::Cancel,
        ResponseType::None,
        ResponseType::Other(2),
    ] {
        assert_eq!(answer(response, 2), None);
    }
    assert_eq!(answer(ResponseType::Other(0), 2), Some(0));
    assert_eq!(answer(ResponseType::Other(1), 2), Some(1));
}
