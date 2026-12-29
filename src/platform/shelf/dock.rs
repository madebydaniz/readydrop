use super::{Area, Dimensions, Rect};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Edge {
    Left,
    Right,
    MinY,
    MaxY,
}

#[derive(Clone, Copy)]
pub(crate) enum Placement {
    Dock,
    At(Edge),
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Corner,
    Reveal,
}

#[derive(Clone, Default)]
pub(crate) struct Dock(Rc<Cell<Option<Edge>>>);

impl Dock {
    pub fn edge(&self) -> Option<Edge> {
        self.0.get()
    }

    pub(super) fn resting(&self, area: Area, r: Rect, size: Dimensions) -> Rect {
        match self.edge() {
            Some(edge) => edge.handle(area, r),
            None => area.target(r, size),
        }
    }

    pub(super) fn place(&self, action: Placement, area: Area, r: Rect, size: Dimensions) -> Rect {
        let body = area.target(r, size);
        match action {
            Placement::Dock | Placement::At(_) => {
                let edge = match action {
                    Placement::At(e) => e,
                    _ => Edge::nearest(area, body),
                };
                self.0.set(Some(edge));
                edge.handle(area, body)
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Placement::Corner => {
                let b = area.bounds;
                let (x, y) = body.center();
                let (cx, cy) = b.center();
                area.fit(Rect {
                    x: if x <= cx { b.x } else { b.x + b.w - body.w },
                    y: if y <= cy { b.y } else { b.y + b.h - body.h },
                    ..body
                })
            }
            Placement::Reveal => {
                self.0.set(None);
                let (x, y) = r.center();
                area.fit(Rect {
                    x: x - body.w / 2.,
                    y: y - body.h / 2.,
                    ..body
                })
            }
        }
    }

    pub(super) fn release(
        &self,
        start: Rect,
        r: Rect,
        area: Area,
        point: (f64, f64),
    ) -> Option<Placement> {
        if self.edge().is_some() {
            return Some(Placement::Reveal);
        }
        let (x, y) = point;
        let b = area.bounds;
        let margin = 3. * area.units;
        // A clamped window touching the boundary isn't itself a dock gesture.
        let moved = (start.x - r.x).abs().max((start.y - r.y).abs()) > margin;
        let edge = (x - b.x).abs() <= margin
            || (x - b.x - b.w).abs() <= margin
            || (y - b.y).abs() <= margin
            || (y - b.y - b.h).abs() <= margin;
        (moved && edge && x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h)
            .then(|| Placement::At(Edge::nearest(area, Rect { x, y, w: 0., h: 0. })))
    }
}

impl Edge {
    fn nearest(a: Area, r: Rect) -> Self {
        let b = a.bounds;
        [
            (Self::Left, r.x - b.x),
            (Self::Right, b.x + b.w - r.x - r.w),
            (Self::MinY, r.y - b.y),
            (Self::MaxY, b.y + b.h - r.y - r.h),
        ]
        .into_iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap()
        .0
    }

    fn handle(self, area: Area, r: Rect) -> Rect {
        // Collapse the native window itself. No hidden body can leak onto an
        // adjacent monitor or get pushed back by the normal work-area clamp.
        let b = area.bounds;
        let (x, y) = r.center();
        let compact = area.target(r, super::dimensions(crate::panel_size(false)));
        let thickness = 32. * area.units;
        let mut handle = match self {
            Self::Left | Self::Right => Rect {
                x: b.x,
                y: y - compact.h / 2.,
                w: thickness,
                h: compact.h,
            },
            Self::MinY | Self::MaxY => Rect {
                x: x - compact.w / 2.,
                y: b.y,
                w: compact.w,
                h: thickness,
            },
        };
        match self {
            Self::Right => handle.x += b.w - thickness,
            Self::MaxY => handle.y += b.h - thickness,
            _ => {}
        }
        area.fit(handle)
    }
}
