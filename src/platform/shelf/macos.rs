#[path = "clock.rs"]
mod clock;
use super::{Area, Edge, Rect};
use crate::macos::{self, interaction};
use clock::FrameClock;
use gpui::{App, Window, WindowId};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSEvent, NSEventModifierFlags, NSScreen, NSViewLayerContentsPlacement, NSWindow,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize};
use objc2_quartz_core::CACornerMask;
use std::time::{Duration, Instant};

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

fn movement_area(mut frame: Rect, visible: Rect, inset: f64, grid: f64) -> Area {
    // The Dock only occupies part of its edge. Keep the entire edge usable.
    let top = (visible.y + visible.h).min(frame.y + frame.h - inset);
    frame.h = top - frame.y;
    Area {
        bounds: frame,
        units: 1.,
        grid,
    }
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    align_from: Option<Rect>,
    pointer: (f64, f64),
    released: Option<(Rect, Area, Instant)>,
}

impl Drag {
    pub fn new(align_from: Option<Rect>) -> Self {
        Self {
            align_from,
            pointer: (0., 0.),
            released: None,
        }
    }

    pub fn pointer(self) -> (f64, f64) {
        self.pointer
    }

    // Window Server can finish the move after button-up. Require a quiet
    // interval on the destination display before resuming frame writes.
    fn settled(&mut self, busy: bool, frame: Rect, area: Area, now: Instant) -> bool {
        if busy {
            self.released = None;
        } else if let Some((r, a, since)) = self.released
            && r == frame
            && a == area
        {
            return now.duration_since(since) >= Duration::from_millis(50);
        } else {
            self.released = Some((frame, area, now));
        }
        false
    }
}

fn rounded_corners(edge: Option<Edge>, flipped: bool) -> CACornerMask {
    use CACornerMask as Mask;
    let left = Mask::LayerMinXMaxYCorner | Mask::LayerMinXMinYCorner;
    let right = Mask::LayerMaxXMaxYCorner | Mask::LayerMaxXMinYCorner;
    let min_y = Mask::LayerMinXMinYCorner | Mask::LayerMaxXMinYCorner;
    let max_y = Mask::LayerMinXMaxYCorner | Mask::LayerMaxXMaxYCorner;
    match edge {
        None => left | right,
        Some(Edge::Left) => right,
        Some(Edge::Right) => left,
        Some(Edge::MinY) => {
            if flipped {
                min_y
            } else {
                max_y
            }
        }
        Some(Edge::MaxY) => {
            if flipped {
                max_y
            } else {
                min_y
            }
        }
    }
}

pub(super) struct Host {
    clipped: std::cell::Cell<Option<Edge>>,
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
            clipped: std::cell::Cell::new(None),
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
        let inset = if objc2::available!(macos = 12.0) {
            screen.safeAreaInsets().top
        } else {
            0.
        };
        Some(movement_area(
            rect(screen.frame()),
            rect(screen.visibleFrame()),
            inset,
            screen.backingScaleFactor(),
        ))
    }
    pub fn work(&self, area: Area, action: super::Placement) -> Area {
        if matches!(action, super::Placement::Dock | super::Placement::At(_))
            && let Some(screen) = self.panel.screen()
            && let Some(bounds) = area.bounds.intersection(rect(screen.visibleFrame()))
        {
            return Area { bounds, ..area };
        }
        area
    }
    pub fn frame_clock(&self, activity: super::Activity) -> Option<FrameClock> {
        match activity {
            super::Activity::Resize(t) if !t.opening && !t.reduced && t.from != t.to => {
                Some(FrameClock::new(&self.panel))
            }
            _ => None,
        }
    }
    pub fn begin_drag(&self, window: &Window) {
        self.panel.setAlphaValue(1.);
        // GPUI passes NSApp.currentEvent to performWindowDragWithEvent:.
        window.start_window_move();
    }
    pub fn settled(&self, drag: &mut Drag, r: Rect, area: Area) -> bool {
        let busy = macos::primary_button_down()
            || !self.panel.isOnActiveSpace()
            || !self.panel.isVisible();
        if !busy && drag.released.is_none() {
            let p = NSEvent::mouseLocation();
            drag.pointer = (p.x, p.y);
        }
        drag.settled(busy, r, area, Instant::now())
    }
    pub fn clip(&self, edge: Option<Edge>) {
        if self.clipped.get() == edge {
            return;
        }
        if let Some(view) = self.panel.contentView()
            && let Some(layer) = view.layer()
        {
            let radius = if edge.is_some() {
                crate::ui::components::edge_handle::RADIUS
            } else {
                crate::ui::RADIUS
            };
            layer.setMaskedCorners(rounded_corners(edge, view.isFlipped()));
            layer.setCornerRadius(radius.into());
            self.clipped.set(edge);
        }
    }

    pub fn apply(&self, r: Rect, alpha: f64) {
        if self.panel.alphaValue() != alpha {
            self.panel.setAlphaValue(alpha);
        }
        if rect(self.panel.frame()) != r {
            self.panel.setFrame_display(native(r), true);
        }
    }
    pub fn destination(
        &self,
        drag: Drag,
        released: Rect,
        area: Area,
        size: super::Dimensions,
        cx: &mut App,
    ) -> Rect {
        let r = area.target(released, size);
        if drag.align_from.is_none_or(|origin| origin == released)
            || NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Command)
        {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::shelf::Transition;

    #[test]
    fn handle_clips_only_the_inward_corners_and_restores_the_panel() {
        use CACornerMask as Mask;
        for flipped in [true, false] {
            let mask = |edge| rounded_corners(Some(edge), flipped);
            let all = rounded_corners(None, flipped);
            assert_eq!(
                mask(Edge::Right),
                Mask::LayerMinXMinYCorner | Mask::LayerMinXMaxYCorner
            );
            for (a, b) in [(Edge::Left, Edge::Right), (Edge::MinY, Edge::MaxY)] {
                assert!(!mask(a).intersects(mask(b)));
                assert_eq!(mask(a) | mask(b), all);
                assert_eq!(mask(a).bits().count_ones(), 2);
            }
        }
    }

    #[test]
    fn dock_side_does_not_reserve_an_entire_strip() {
        let screen = Rect {
            x: -1440.,
            y: -170.,
            w: 1440.,
            h: 900.,
        };
        for visible in [
            Rect {
                y: -118.,
                h: 816.,
                ..screen
            },
            Rect {
                x: -1388.,
                w: 1388.,
                h: 868.,
                ..screen
            },
            Rect {
                w: 1388.,
                h: 868.,
                ..screen
            },
        ] {
            let area = movement_area(screen, visible, 0., 2.);
            assert_eq!(area.bounds, Rect { h: 868., ..screen });
            for left in [true, false] {
                let mut r = Rect {
                    x: if left { -1440. } else { -198. },
                    y: screen.y,
                    w: 198.,
                    h: 207.,
                };
                for size in [(400., 304.), (408., 526.), (400., 304.), (198., 207.)] {
                    let target = area.target(r, size);
                    let transition = Transition::new(r, target, false, false);
                    for i in 0..=40 {
                        let (step, _, _) = transition.sample(area, i as f64 / 200.);
                        assert_eq!(step.y, screen.y);
                        assert_eq!(
                            if left { step.x } else { step.x + step.w },
                            if left { -1440. } else { 0. }
                        );
                    }
                    r = target;
                    assert_eq!(area.target(r, size), r);
                }
            }
        }
    }

    #[test]
    fn notch_and_menu_use_the_lower_top_edge_after_rounding() {
        let screen = Rect {
            x: 400.,
            y: 120.,
            w: 1000.,
            h: 800.,
        };
        let menu = Rect { h: 771., ..screen };
        for (visible, inset, limit) in [
            (menu, 0., 891.),
            (menu, 35.2, 884.5),
            (screen, 37., 883.),
            (screen, 0., 920.),
        ] {
            let area = movement_area(screen, visible, inset, 2.);
            let r = area.fit(Rect {
                y: 900.,
                w: 198.,
                h: 207.,
                ..screen
            });
            assert_eq!(r.y + r.h, limit);
            let expanded = area.target(r, (408., 526.));
            assert_eq!(expanded.y + expanded.h, limit);
        }
    }

    #[test]
    fn native_drag_waits_for_release_and_a_stable_destination() {
        let a = Rect {
            x: 0.,
            y: 0.,
            w: 1200.,
            h: 900.,
        };
        let area = movement_area(a, a, 0., 2.);
        let at = |ms| Duration::from_millis(ms);
        let t = Instant::now();
        let start = Rect {
            x: 10.,
            y: 50.,
            w: 290.,
            h: 250.,
        };
        let end = Rect {
            x: 400.,
            y: 0.,
            ..start
        };
        let mut drag = Drag::new(Some(start));
        assert!(!drag.settled(true, start, area, t));
        assert!(!drag.settled(true, end, area, t + at(500)));
        assert!(!drag.settled(false, start, area, t + at(510)));
        assert!(!drag.settled(false, end, area, t + at(575)));
        let changed = Area { grid: 1., ..area };
        assert!(!drag.settled(false, end, changed, t + at(640)));
        assert!(!drag.settled(true, end, changed, t + at(725)));
        assert!(!drag.settled(false, end, changed, t + at(800)));
        assert!(!drag.settled(false, end, changed, t + at(830)));
        assert!(drag.settled(false, end, changed, t + at(855)));
    }
}
