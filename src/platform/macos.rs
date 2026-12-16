pub mod activation;
pub(crate) mod apps;
pub(crate) mod bundle;
pub mod file_reference;
pub(crate) mod hint;
mod incoming;
pub mod interaction;
pub(crate) mod login;
pub mod menu;
#[cfg(local_model)]
pub(super) mod naming;
pub(super) mod properties;

pub mod settings;
pub(crate) mod shortcuts;
pub(crate) mod transfer;

use std::time::Instant;

use gpui::{
    App, AppContext, Bounds, Context, Pixels, Render, Size, TitlebarOptions, Window, WindowBounds,
    WindowOptions, prelude::*,
};
use objc2_app_kit::{NSView, NSVisualEffectView, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize};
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

fn centered(frame: NSRect, size: NSSize, screen: NSRect) -> NSRect {
    let axis = |origin: f64, old: f64, new: f64, min: f64, span: f64| {
        (origin + (old - new) / 2.)
            .round()
            .clamp(min, min + (span - new).max(0.))
    };
    let x = axis(
        frame.origin.x,
        frame.size.width,
        size.width,
        screen.origin.x,
        screen.size.width,
    );
    let y = axis(
        frame.origin.y,
        frame.size.height,
        size.height,
        screen.origin.y,
        screen.size.height,
    );
    NSRect::new(NSPoint::new(x, y), size)
}

pub struct Transition {
    start: Instant,
    from: NSRect,
    to: NSRect,
    opening: bool,
}

impl Transition {
    pub fn new(window: &Window, size: Size<Pixels>, opening: bool) -> Option<Self> {
        let native = view(window)?.window()?;
        let frame = native.frame();
        let screen = native.screen()?.visibleFrame();
        let size = NSSize::new(size.width.as_f32().into(), size.height.as_f32().into());
        let to = centered(frame, size, screen);
        let from = if opening {
            centered(
                frame,
                NSSize::new(size.width * 0.6, size.height * 0.6),
                screen,
            )
        } else {
            frame
        };
        Some(Self {
            start: Instant::now(),
            from,
            to,
            opening,
        })
    }

    pub fn previous_opacity(active: &mut Option<Self>, window: &Window, cx: &App) -> Option<f32> {
        let transition = active.as_ref()?;
        let progress = transition.advance(window, cx)?;
        if progress >= 1. {
            *active = None;
            return None;
        }
        window.request_animation_frame();
        (!transition.opening).then_some(1. - progress)
    }

    fn advance(&self, window: &Window, cx: &App) -> Option<f32> {
        let native = view(window)?.window()?;
        let duration = if self.opening { 0.32 } else { 0.19 };
        let t = if cx.reduce_motion() {
            1.
        } else {
            (self.start.elapsed().as_secs_f64() / duration).min(1.)
        };
        let progress = if self.opening {
            1. + 4. * (t - 1.).powi(3) + 3. * (t - 1.).powi(2)
        } else {
            t * t * (3. - 2. * t)
        };
        let mix = |a: f64, b: f64| (a + (b - a) * progress).round();
        let frame = NSRect::new(
            NSPoint::new(
                mix(self.from.origin.x, self.to.origin.x),
                mix(self.from.origin.y, self.to.origin.y),
            ),
            NSSize::new(
                mix(self.from.size.width, self.to.size.width),
                mix(self.from.size.height, self.to.size.height),
            ),
        );
        let alpha = if self.opening { (t * 3.).min(1.) } else { 1. };
        // Changing the frame can synchronously re-enter GPUI through its resize callback.
        cx.foreground_executor()
            .spawn(async move {
                if native.isVisible() {
                    native.setFrame_display(frame, true);
                    native.setAlphaValue(alpha);
                }
            })
            .detach();
        Some(if self.opening { t } else { progress } as f32)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanding_keeps_the_center_unless_the_screen_edge_intervenes() {
        let screen = NSRect::new(NSPoint::new(-1440., 22.), NSSize::new(1440., 800.));
        let shelf = NSRect::new(NSPoint::new(-900., 400.), NSSize::new(198., 207.));
        let size = NSSize::new(400., 304.);
        assert_eq!(
            centered(shelf, size, screen).origin,
            NSPoint::new(-1001., 352.)
        );
        let edge = NSRect::new(NSPoint::new(-200., 22.), shelf.size);
        assert_eq!(
            centered(edge, size, screen).origin,
            NSPoint::new(-400., 22.)
        );
    }
}
