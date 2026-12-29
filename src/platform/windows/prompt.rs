use gpui::{App, AppContext, PromptButton, PromptLevel, Task, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{Controls::*, WindowsAndMessaging::IDCANCEL},
    },
    core::{BOOL, HSTRING, PCWSTR, w},
};

// GPUI's Windows prompt does not expose TaskDialog's verification checkbox.
pub(crate) fn present(
    window: &Window,
    cx: &mut App,
    _level: PromptLevel,
    title: &str,
    detail: Option<&str>,
    answers: &[PromptButton],
    apply_all: Option<&str>,
) -> Option<Task<Option<(usize, bool)>>> {
    if cx.is_test() {
        return None;
    }
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    let owner = handle.hwnd.get();
    let instruction = HSTRING::from(title);
    let body = HSTRING::from(detail.unwrap_or_default());
    let verification = HSTRING::from(apply_all?);
    let labels: Vec<_> = answers
        .iter()
        .map(|b| HSTRING::from(b.label().as_ref()))
        .collect();
    let cancel = answers.iter().position(PromptButton::is_cancel)?;
    let rtl = crate::i18n::rtl();
    Some(cx.background_spawn(async move {
        let buttons: Vec<_> = labels
            .iter()
            .enumerate()
            .map(|(i, label)| TASKDIALOG_BUTTON {
                nButtonID: if i == cancel {
                    IDCANCEL.0
                } else {
                    100 + i as i32
                },
                pszButtonText: PCWSTR(label.as_ptr()),
            })
            .collect();
        let config = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            hwndParent: HWND(owner as *mut _),
            dwFlags: TDF_POSITION_RELATIVE_TO_WINDOW
                | if rtl {
                    TDF_RTL_LAYOUT
                } else {
                    TASKDIALOG_FLAGS::default()
                },
            pszWindowTitle: w!("ReadyDrop"),
            pszMainInstruction: PCWSTR(instruction.as_ptr()),
            pszContent: PCWSTR(body.as_ptr()),
            pszVerificationText: PCWSTR(verification.as_ptr()),
            nDefaultButton: IDCANCEL.0,
            cButtons: buttons.len() as u32,
            pButtons: buttons.as_ptr(),
            ..Default::default()
        };
        let mut action = 0;
        let mut checked = BOOL::default();
        // All UTF-16 buffers and the button array live through this synchronous call.
        unsafe { TaskDialogIndirect(&config, Some(&mut action), None, Some(&mut checked)) }.ok()?;
        let i = buttons.iter().position(|b| b.nButtonID == action)?;
        Some((i, checked.as_bool()))
    }))
}
