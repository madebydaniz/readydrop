pub mod activation;
pub(crate) mod apps;
pub(crate) mod bundle;
pub(crate) mod clipboard;
pub mod file_reference;
pub(crate) mod hint;
mod incoming;
pub(crate) use incoming::start_drag;
pub mod interaction;
pub(crate) mod login;
pub mod menu;
#[cfg(local_model)]
pub(super) mod naming;
pub(super) mod properties;

pub mod settings;
pub(crate) mod shortcuts;
pub(crate) mod transfer;

use gpui::{
    App, AppContext, Bounds, Context, Pixels, Render, Size, TitlebarOptions, Window, WindowBounds,
    WindowOptions, prelude::*,
};
use objc2_app_kit::{NSView, NSVisualEffectView, NSWindowStyleMask};

use objc2_quartz_core::CATransaction;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub fn view(window: &Window) -> Option<&NSView> {
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    // GPUI owns the NSView for the window's lifetime and runs UI callbacks on the main thread.
    Some(unsafe { handle.ns_view.cast::<NSView>().as_ref() })
}

pub(crate) fn open_panel<T: Render>(
    cx: &mut App,
    size: Size<Pixels>,
    build: impl FnOnce(&mut Window, &mut Context<T>) -> T + 'static,
) {
    cx.activate(true);
    if let Some(window) = cx
        .windows()
        .into_iter()
        .find(|w| w.downcast::<T>().is_some())
    {
        let _ = window.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
        titlebar: Some(TitlebarOptions {
            title: Some("ReadyDrop".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        crate::ui::theme::follow_system(window);
        handle_close(window, cx);
        cx.new(|cx| build(window, cx))
    })
    .detach_and_log_err(cx);
}

fn handle_close(window: &Window, cx: &App) {
    window.on_window_should_close(cx, |window, cx| {
        close(window, cx);
        false
    });
}

pub fn prepare(window: &Window, cx: &App) {
    let Some(view) = view(window) else {
        return;
    };
    let Some(native) = view.window() else {
        return;
    };
    handle_close(window, cx);
    // GPUI's titlebar-less panel still has a native title frame with a second corner radius.
    native.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
    // GPUI PopUp defaults to a menu-level, transient window.
    native.setLevel(objc2_app_kit::NSFloatingWindowLevel);
    settings::keep_in_space(window, false);
    if let Some(content) = native.contentView() {
        incoming::install(view, &content, window.to_async(cx));
        content.setWantsLayer(true);
        if let Some(layer) = content.layer() {
            layer.setCornerRadius(crate::ui::RADIUS.into());
            layer.setMasksToBounds(true);
        }
        // Keep a little direct backdrop visible even when the blur material is nearly opaque.
        for child in content.subviews().iter() {
            if let Some(blur) = child.downcast_ref::<NSVisualEffectView>() {
                blur.setAlphaValue(0.78);
            }
        }
        native.setHasShadow(true);
    }
}

pub fn close(window: &mut Window, cx: &App) {
    let Some(panel) = view(window).and_then(NSView::window) else {
        window.remove_window();
        return;
    };
    let mut handle = window.to_async(cx);
    // Let AppKit detach its nextResponder observers before GPUI tears down
    // the content view's AccessKit subclass. Hiding can re-enter GPUI.
    cx.foreground_executor()
        .spawn(async move {
            panel.makeFirstResponder(None);
            panel.orderOut(None);
            CATransaction::flush();
            let _ = handle.update(|window, _| window.remove_window());
        })
        .detach();
}

pub(crate) fn visible(window: &Window) -> bool {
    view(window).and_then(|view| view.window()).map_or_else(
        || window.is_visible(),
        |w| w.isVisible() && w.isOnActiveSpace(),
    )
}

pub(crate) fn primary_button_down() -> bool {
    objc2_app_kit::NSEvent::pressedMouseButtons() & 1 != 0
}

pub(crate) fn bundled() -> bool {
    objc2_foundation::NSBundle::mainBundle()
        .bundleIdentifier()
        .is_some()
}
