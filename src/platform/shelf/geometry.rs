// Native desktop coordinates. Both axes use the same policy, including
// AppKit's upward Y axis. Never scale the origin of another display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn center(self) -> (f64, f64) {
        (self.x + self.w / 2., self.y + self.h / 2.)
    }
    #[cfg(any(target_os = "linux", test))]
    pub fn intersection(self, b: Self) -> Option<Self> {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        let w = (self.x + self.w).min(b.x + b.w) - x;
        let h = (self.y + self.h).min(b.y + b.h) - y;
        (w > 0. && h > 0.).then_some(Self { x, y, w, h })
    }
    #[cfg(not(windows))]
    pub fn distance(self, (x, y): (f64, f64)) -> f64 {
        (x - x.clamp(self.x, self.x + self.w)).powi(2)
            + (y - y.clamp(self.y, self.y + self.h)).powi(2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub bounds: Rect,
    // Native units per GPUI point, then backing pixels per native unit.
    pub units: f64,
    pub grid: f64,
}

impl Area {
    pub fn fit(self, r: Rect) -> Rect {
        let grid = self.grid;
        let axis = |p: f64, n: f64, origin: f64, span: f64| {
            let lo = (origin * grid).ceil();
            let hi = ((origin + span) * grid).floor().max(lo + 1.);
            let size = (n * grid).round().clamp(1., hi - lo);
            ((p * grid).round().clamp(lo, hi - size) / grid, size / grid)
        };
        let b = self.bounds;
        let (x, w) = axis(r.x, r.w, b.x, b.w);
        let (y, h) = axis(r.y, r.h, b.y, b.h);
        Rect { x, y, w, h }
    }

    pub fn target(self, frame: Rect, (w, h): (f64, f64)) -> Rect {
        let from = self.fit(frame);
        let b = self.bounds;
        let sized = self.fit(Rect {
            w: w * self.units,
            h: h * self.units,
            ..from
        });
        let axis = |p: f64, old: f64, new: f64, origin: f64, span: f64| {
            let near = p - origin;
            let far = origin + span - p - old;
            let edge = (20. * self.units).max((new - old).abs() / 2.);
            if near.min(far) <= edge {
                if near <= far { p } else { p + old - new }
            } else {
                p + ((old - new) * self.grid / 2.).trunc() / self.grid
            }
        };
        self.fit(Rect {
            x: axis(from.x, from.w, sized.w, b.x, b.w),
            y: axis(from.y, from.h, sized.h, b.y, b.h),
            ..sized
        })
    }

    pub fn interpolate(self, a: Rect, b: Rect, t: f64) -> Rect {
        let mix = |x: f64, y: f64| ((x + (y - x) * t) * self.grid).round() / self.grid;
        let x = mix(a.x, b.x);
        let y = mix(a.y, b.y);
        self.fit(Rect {
            x,
            y,
            w: mix(a.x + a.w, b.x + b.w) - x,
            h: mix(a.y + a.h, b.y + b.h) - y,
        })
    }
}

#[cfg(any(not(target_os = "macos"), test))]
#[derive(Clone, Copy)]
pub(super) struct Grab {
    offset: (f64, f64),
    size: (f64, f64),
}
#[cfg(any(not(target_os = "macos"), test))]
impl Grab {
    pub fn new(r: Rect, area: Area, (x, y): (f64, f64)) -> Self {
        Self {
            offset: ((x - r.x) / area.units, (y - r.y) / area.units),
            size: (r.w / area.units, r.h / area.units),
        }
    }
    pub fn frame(self, area: Area, (x, y): (f64, f64)) -> Rect {
        area.fit(Rect {
            x: x - self.offset.0 * area.units,
            y: y - self.offset.1 * area.units,
            w: self.size.0 * area.units,
            h: self.size.1 * area.units,
        })
    }
}
