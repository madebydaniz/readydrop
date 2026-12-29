use gpui::{App, PromptButton, PromptLevel, Task, Window};

pub(crate) fn ask<T: Clone + Into<PromptButton>>(
    window: &mut Window,
    level: PromptLevel,
    title: &str,
    detail: Option<&str>,
    answers: &[T],
    cx: &mut App,
) -> Task<Result<usize, ()>> {
    #[cfg(target_os = "linux")]
    if let Some(reply) = crate::platform::prompt::present(
        window,
        cx,
        level,
        title,
        detail,
        &answers.iter().cloned().map(Into::into).collect::<Vec<_>>(),
        None,
    ) {
        return cx.spawn(async move |_| reply.await.map(|(i, _)| i).ok_or(()));
    }
    // GPUI provides NSAlert and TaskDialog, and drives prompts on the test platform.
    let response = window.prompt(level, title, detail, answers, cx);
    cx.spawn(async move |_| response.await.map_err(|_| ()))
}

pub(crate) fn inform(cx: &App, title: &'static str, detail: &'static str) {
    summary(cx, title, crate::i18n::tr(detail));
}

// Only localized labels and aggregate counts belong on the lock screen.
pub(crate) fn summary(cx: &App, title: &'static str, detail: String) {
    use crate::i18n::tr;
    #[cfg(target_os = "macos")]
    if !cx.is_test() && !crate::macos::bundled() {
        return crate::macos::activation::alert(cx, title, detail);
    }
    cx.show_system_notification(gpui::SystemNotification {
        tag: title.into(),
        title: tr(title).into(),
        body: detail.into(),
        actions: Vec::new(),
    });
}

#[gpui::test]
fn empty_clipboard_uses_a_system_notice_without_user_data(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        crate::app::install_profile(dir.path(), "en", cx);
        inform(cx, "clipboard-empty", "copy-first");
    });
    let notices = cx.shown_system_notifications();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].tag.as_ref(), "clipboard-empty");
    assert_eq!(notices[0].body.as_ref(), crate::i18n::tr("copy-first"));
    assert!(notices[0].actions.is_empty());
}
