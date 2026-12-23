mod geometry;
#[cfg(target_os = "linux")]
#[path = "shelf/linux.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "shelf/macos.rs"]
mod native;
#[cfg(windows)]
#[path = "shelf/windows.rs"]
mod native;
#[cfg(test)]
mod tests;

use geometry::{Area, Grab, Rect};
use gpui::{App, Bounds, Pixels, Size, Task, Window, point, px, size};
use native::Host;
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};
type Dimensions = (f64, f64);

fn dimensions(s: Size<Pixels>) -> Dimensions {
    (s.width.as_f32().into(), s.height.as_f32().into())
}

pub(crate) fn initial(bounds: Bounds<Pixels>, screen: Bounds<Pixels>) -> Bounds<Pixels> {
    let rect = |r: Bounds<Pixels>| Rect {
        x: r.origin.x.as_f32().into(),
        y: r.origin.y.as_f32().into(),
        w: r.size.width.as_f32().into(),
        h: r.size.height.as_f32().into(),
    };
    let area = Area {
        bounds: rect(screen),
        units: 1.,
        grid: 1.,
    };
    let r = area.fit(rect(bounds));
    Bounds::new(
        point(px(r.x as f32), px(r.y as f32)),
        size(px(r.w as f32), px(r.h as f32)),
    )
}

#[derive(Clone, Copy)]
struct Transition {
    from: Rect,
    to: Rect,
    start: Instant,
    opening: bool,
    reduced: bool,
    fade_previous: bool,
}
impl Transition {
    fn new(from: Rect, to: Rect, opening: bool, reduced: bool) -> Self {
        Self {
            from,
            to,
            opening,
            reduced,
            start: Instant::now(),
            fade_previous: false,
        }
    }
    fn sample(self, area: Area, elapsed: f64) -> (Rect, f64, f64) {
        let duration = if self.opening { 0.32 } else { 0.19 };
        let t = if self.reduced || self.from == self.to {
            1.
        } else {
            (elapsed / duration).min(1.)
        };
        let progress = if self.opening {
            1. + 4. * (t - 1.).powi(3) + 3. * (t - 1.).powi(2)
        } else {
            t * t * (3. - 2. * t)
        };
        let alpha = if self.opening { (t * 3.).min(1.) } else { 1. };
        (area.interpolate(self.from, self.to, progress), alpha, t)
    }
}

#[derive(Clone, Copy)]
enum Activity {
    Idle,
    Resize(Transition),
    Drag {
        grab: Grab,
        #[cfg(target_os = "macos")]
        align_from: Option<Rect>,
    },
}

// Only the current task writes native frames. All writes happen outside
// GPUI updates because a native resize can synchronously re-enter GPUI.
pub(crate) struct Motion {
    host: Rc<Host>,
    requested: Rc<Cell<Dimensions>>,
    activity: Rc<Cell<Activity>>,
    task: Option<Task<()>>,
}
impl Motion {
    pub fn new(window: &Window, cx: &App, size: Size<Pixels>) -> Option<Self> {
        if cfg!(test) {
            return None;
        }
        let host = Rc::new(Host::new(window)?);
        let (r, area) = host.current()?;
        let requested = dimensions(size);
        let to = area.target(r, requested);
        let opening = cfg!(target_os = "macos") && !cx.reduce_motion();
        let from = if opening {
            area.fit(Rect {
                x: to.x + to.w * 0.2,
                y: to.y + to.h * 0.2,
                w: to.w * 0.6,
                h: to.h * 0.6,
            })
        } else {
            area.fit(r)
        };
        let mut motion = Self {
            host,
            requested: Rc::new(Cell::new(requested)),
            activity: Rc::new(Cell::new(Activity::Idle)),
            task: None,
        };
        motion.run(
            Activity::Resize(Transition::new(from, to, opening, !opening)),
            cx,
        );
        Some(motion)
    }

    pub fn resize(&mut self, size: Size<Pixels>, fade_previous: bool, cx: &App) {
        let size = dimensions(size);
        if self.requested.replace(size) == size {
            return;
        }
        if matches!(self.activity.get(), Activity::Drag { .. }) {
            return;
        }
        let Some((r, area)) = self.host.current() else {
            return;
        };
        let to = area.target(r, size);
        if matches!(self.activity.get(), Activity::Resize(t) if t.to == to) {
            return;
        }
        let mut transition = Transition::new(area.fit(r), to, false, cx.reduce_motion());
        transition.fade_previous = fade_previous;
        self.run(Activity::Resize(transition), cx);
    }

    pub fn drag(&mut self, _align: bool, cx: &App) {
        let Some((origin, area)) = self.host.current() else {
            return;
        };
        let Some((point, _)) = self.host.pointer() else {
            return;
        };
        self.run(
            Activity::Drag {
                grab: Grab::new(origin, area, point),
                #[cfg(target_os = "macos")]
                align_from: _align.then_some(origin),
            },
            cx,
        );
    }

    #[cfg(target_os = "macos")]
    pub fn dock(&mut self, action: crate::settings::interaction::BorderClick, cx: &App) {
        use crate::settings::interaction::BorderClick;
        if action == BorderClick::None {
            return;
        }
        let Some((r, area)) = self.host.current() else {
            return;
        };
        let to = native::dock(area.target(r, self.requested.get()), area, action);
        self.run(
            Activity::Resize(Transition::new(area.fit(r), to, false, cx.reduce_motion())),
            cx,
        );
    }

    pub fn resizing(&self) -> bool {
        matches!(self.activity.get(), Activity::Resize(_))
    }

    pub fn previous_opacity(&self, window: &Window) -> Option<f32> {
        if let Activity::Resize(t) = self.activity.get()
            && t.fade_previous
            && !t.reduced
            && t.from != t.to
        {
            window.request_animation_frame();
            let p = (t.start.elapsed().as_secs_f32() / 0.19).min(1.);
            return Some(1. - p * p * (3. - 2. * p));
        }
        None
    }

    fn run(&mut self, next: Activity, cx: &App) {
        self.task = None;
        self.activity = Rc::new(Cell::new(next));
        let host = self.host.clone();
        let requested = self.requested.clone();
        let current = Rc::downgrade(&self.activity);
        self.task = Some(cx.spawn(async move |cx| {
            loop {
                let Some((r, area)) = host.current() else {
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await;
                    continue;
                };
                let Some(state) = current.upgrade() else {
                    break;
                };
                let active = !matches!(state.get(), Activity::Idle);
                let (frame, alpha) = match state.get() {
                    Activity::Idle => (area.target(r, requested.get()), 1.),
                    Activity::Resize(t) => {
                        let (frame, alpha, p) = t.sample(area, t.start.elapsed().as_secs_f64());
                        if p >= 1. {
                            state.set(Activity::Idle);
                        }
                        (frame, alpha)
                    }
                    Activity::Drag {
                        grab,
                        #[cfg(target_os = "macos")]
                        align_from,
                    } => {
                        let (pointer, down) = host.pointer().unwrap_or((r.center(), false));
                        let work = host.at(pointer).unwrap_or(area);
                        let frame = grab.frame(work, pointer);
                        #[cfg(target_os = "macos")]
                        let mut frame = frame;
                        if !down {
                            #[cfg(target_os = "macos")]
                            if align_from.is_some_and(|origin| frame != origin) {
                                frame = cx.update(|cx| host.snap(frame, work, cx));
                            }
                            let to = work.target(frame, requested.get());
                            state.set(if frame == to {
                                Activity::Idle
                            } else {
                                Activity::Resize(Transition::new(
                                    frame,
                                    to,
                                    false,
                                    cx.update(|cx| cx.reduce_motion()),
                                ))
                            });
                        }
                        (work.fit(frame), 1.)
                    }
                };
                let idle = matches!(state.get(), Activity::Idle);
                drop(state);
                if current.upgrade().is_none() {
                    break;
                }
                if r != frame || (cfg!(target_os = "macos") && active) {
                    host.apply(frame, alpha);
                }
                let wait = if idle { 600 } else { 8 };
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
            }
        }));
    }
}
