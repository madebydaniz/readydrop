use gpui::{App, Bounds, Window, WindowBounds, WindowOptions, px, size};

// Quick Look is an external viewer on macOS. A document review needs an
// addressable text layout and source-pixel bounds in the same window.
pub(crate) fn options(parent: &Window, cx: &App) -> WindowOptions {
    let display = parent.display(cx).or_else(|| cx.primary_display());
    let extent = size(px(1080.), px(720.));
    let bounds = display
        .as_ref()
        .map(|d| {
            let work = d.visible_bounds();
            let wanted = size(
                extent.width.min(work.size.width),
                extent.height.min((work.size.height - px(40.)).max(px(1.))),
            );
            super::shelf::initial(Bounds::centered(Some(d.id()), wanted, cx), work)
        })
        .unwrap_or_else(|| Bounds::centered(None, extent, cx));
    WindowOptions {
        #[cfg(target_os = "linux")]
        app_id: Some(crate::platform::APP_ID.into()),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(
            px(490.).min(bounds.size.width),
            px(420.).min(bounds.size.height),
        )),
        is_resizable: true,
        ..Default::default()
    }
}
pub(crate) fn prepare(w: &mut Window, _parent: gpui::AnyWindowHandle, title: &str, cx: &mut App) {
    crate::ui::theme::follow_system(w);
    w.set_window_title(title);
    #[cfg(target_os = "macos")]
    if !cx.is_test()
        && let Some(panel) = super::macos::view(w).and_then(|v| v.window())
    {
        panel.setLevel(objc2_app_kit::NSFloatingWindowLevel);
    }
    #[cfg(target_os = "linux")]
    if !cx.is_test() && super::x11_drag(cx) {
        // Scan can finish after focus moves to another Shelf.
        let _ = _parent.update(cx, |_, owner, _| super::shelf::float_review(w, owner));
    }
    #[cfg(windows)]
    let _ = cx;
}
pub(crate) fn close(w: &mut Window, _cx: &App) {
    #[cfg(target_os = "macos")]
    if !_cx.is_test() {
        super::macos::close(w, _cx);
        return;
    }
    w.remove_window();
}
