use super::{Area, Rect};
use crate::{
    macos::{self, interaction},
    settings::interaction::BorderClick,
};
use gpui::{App, Window, WindowId};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSEvent, NSEventModifierFlags, NSScreen, NSViewLayerContentsPlacement, NSWindow,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize};

fn rect(r: NSRect) -> Rect {
    Rect {
        x: r.origin.x,
        y: r.origin.y,
        w: r.size.width,
        h: r.size.height,
    }
}
fn native(r: Rect) -> NSRect {
    NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.w, r.h))
}

pub(super) fn dock(r: Rect, area: Area, action: BorderClick) -> Rect {
    let p = interaction::placement(native(r), native(area.bounds), action);
    area.fit(Rect {
        x: p.x,
        y: p.y,
        ..r
    })
}

pub(super) struct Host {
    panel: Retained<NSWindow>,
    id: WindowId,
}
impl Host {
    pub fn new(w: &Window) -> Option<Self> {
        let view = macos::view(w)?;
        // AppKit can resize before GPUI presents the next Metal drawable.
        // Keep the previous pixels anchored instead of stretching the header.
        view.setLayerContentsPlacement(NSViewLayerContentsPlacement::TopLeft);
        Some(Self {
            panel: view.window()?,
            id: w.window_handle().window_id(),
        })
    }
    pub fn current(&self) -> Option<(Rect, Area)> {
        let r = rect(self.panel.frame());
        Some((r, self.at(r.center())?))
    }
    pub fn at(&self, p: (f64, f64)) -> Option<Area> {
        let screens = NSScreen::screens(MainThreadMarker::new()?);
        let screen = screens.iter().min_by(|a, b| {
            rect(a.frame())
                .distance(p)
                .total_cmp(&rect(b.frame()).distance(p))
        })?;
        Some(Area {
            bounds: rect(screen.visibleFrame()),
            units: 1.,
            grid: screen.backingScaleFactor(),
        })
    }
    pub fn pointer(&self) -> Option<((f64, f64), bool)> {
        let p = NSEvent::mouseLocation();
        Some(((p.x, p.y), macos::primary_button_down()))
    }
    pub fn apply(&self, r: Rect, alpha: f64) {
        if self.panel.alphaValue() != alpha {
            self.panel.setAlphaValue(alpha);
        }
        if rect(self.panel.frame()) != r {
            self.panel.setFrame_display(native(r), true);
        }
    }
    pub fn snap(&self, r: Rect, area: Area, cx: &mut App) -> Rect {
        if NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Command) {
            return r;
        }
        for handle in cx.windows() {
            if handle.window_id() == self.id || handle.downcast::<crate::ShelfWindow>().is_none() {
                continue;
            }
            let Some(other) = handle
                .update(cx, |_, window, _| {
                    let other = macos::view(window)?.window()?;
                    (other.isVisible() && other.isOnActiveSpace()).then(|| other.frame())
                })
                .ok()
                .flatten()
            else {
                continue;
            };
            if self.at(rect(other).center()) != Some(area) {
                continue;
            }
            let p = interaction::snap(native(r), other);
            let aligned = Rect {
                x: p.x,
                y: p.y,
                ..r
            };
            if aligned != r && area.fit(aligned) == aligned {
                return aligned;
            }
        }
        r
    }
}
