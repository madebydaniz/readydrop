mod dock;

pub(crate) fn window_kind(_cx: &gpui::App) -> gpui::WindowKind {
    // An override-redirect popup cannot receive ordinary keyboard focus on Mutter.
    #[cfg(target_os = "linux")]
    if crate::platform::x11_drag(_cx) {
        return gpui::WindowKind::Normal;
    }
    gpui::WindowKind::PopUp
}
pub(crate) use dock::{Dock, Edge, Placement};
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

#[cfg(not(target_os = "macos"))]
use geometry::Grab as Drag;
use geometry::{Area, Rect};
use gpui::{App, Bounds, Pixels, Size, Task, Window, point, px, size};
#[cfg(target_os = "macos")]
use native::Drag;
use native::Host;
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};
type Dimensions = (f64, f64);

// AppKit provides a blurred backing. Other hosts need a more opaque fill.
pub(crate) fn surface_alpha(dark: bool) -> u32 {
    if cfg!(target_os = "macos") {
        if dark { 0xcd } else { 0xab }
    } else {
        0xed
    }
}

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
    progress: f32,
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
            progress: 0.,
        }
    }
    fn previous_opacity(self) -> f32 {
        let p = self.progress;
        1. - p * p * (3. - 2. * p)
    }

    fn advance(&mut self, area: Area, elapsed: f64) -> (Rect, f64, bool) {
        let (frame, alpha, p) = self.sample(area, elapsed);
        self.progress = p as f32;
        (frame, alpha, p >= 1.)
    }

    fn sample(self, area: Area, elapsed: f64) -> (Rect, f64, f64) {
        let duration = if self.opening {
            0.32
        } else if cfg!(target_os = "macos") {
            0.27
        } else {
            0.19
        };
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
    Drag(Drag, Rect, Option<Placement>),
}

// Only the current task writes native frames. All writes happen outside
// GPUI updates because a native resize can synchronously re-enter GPUI.
pub(crate) struct Motion {
    host: Rc<Host>,
    dock: Dock,
    requested: Rc<Cell<Dimensions>>,
    activity: Rc<Cell<Activity>>,
    task: Option<Task<()>>,
}
#[derive(Clone, Copy)]
pub(crate) struct ReturnFrame(Rect, Area);

pub(crate) enum ResizeStyle {
    Immediate,
    Animated,
    Crossfade,
}

impl Motion {
    pub fn return_frame(&self) -> Option<ReturnFrame> {
        let (r, area) = self.host.current()?;
        let frame = match self.activity.get() {
            Activity::Resize(t) => t.to,
            _ => r,
        };
        Some(ReturnFrame(frame, area))
    }

    pub fn new(
        window: &Window,
        cx: &App,
        size: Size<Pixels>,
        dock: Dock,
        animate: bool,
    ) -> Option<Self> {
        if cfg!(test) {
            return None;
        }
        let host = Rc::new(Host::new(window)?);
        #[cfg(target_os = "linux")]
        {
            // Mutter may only manage the XWayland surface after the first buffer arrives.
            let mapped = host.clone();
            window.on_next_frame(move |_, _| {
                let _ = mapped.keep_above();
            });
        }
        let (r, area) = host.current()?;
        let requested = dimensions(size);
        let to = area.target(r, requested);
        let opening = animate && cfg!(target_os = "macos") && !cx.reduce_motion();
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
            dock,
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

    pub fn resize(
        &mut self,
        size: Size<Pixels>,
        style: ResizeStyle,
        restore: Option<ReturnFrame>,
        cx: &App,
    ) {
        let size = dimensions(size);
        if self.requested.replace(size) == size && restore.is_none() {
            return;
        }
        if self.dock.edge().is_some() || matches!(self.activity.get(), Activity::Drag(..)) {
            return;
        }
        let Some((r, area)) = self.host.current() else {
            return;
        };
        let to = match restore {
            Some(ReturnFrame(saved, original)) if original == area => area.fit(saved),
            _ => area.target(r, size),
        };
        if matches!(self.activity.get(), Activity::Resize(t) if t.to == to) {
            return;
        }
        let immediate = matches!(style, ResizeStyle::Immediate) || cx.reduce_motion();
        let mut transition = Transition::new(area.fit(r), to, false, immediate);
        transition.fade_previous = matches!(style, ResizeStyle::Crossfade);
        self.run(Activity::Resize(transition), cx);
    }

    pub fn drag(&mut self, _align: bool, _window: &Window, cx: &App) {
        #[cfg(target_os = "macos")]
        {
            let Some((origin, _)) = self.host.current() else {
                return;
            };
            // Invalidate even the idle writer before handing off this mouse-down.
            self.run(
                Activity::Drag(Drag::new(_align.then_some(origin)), origin, None),
                cx,
            );
            self.host.begin_drag(_window);
        }
        #[cfg(not(target_os = "macos"))]
        if let Some((origin, area)) = self.host.current()
            && let Some((point, _)) = self.host.pointer()
        {
            self.run(
                Activity::Drag(Drag::new(origin, area, point), origin, None),
                cx,
            );
        }
    }

    pub fn place(&mut self, action: Placement, cx: &App) {
        if let Activity::Drag(drag, start, _) = self.activity.get() {
            self.activity.set(Activity::Drag(drag, start, Some(action)));
            return;
        }
        let Some((r, area)) = self.host.current() else {
            return;
        };
        #[cfg(target_os = "macos")]
        let work = self.host.work(area, action);
        #[cfg(not(target_os = "macos"))]
        let work = area;
        let to = self.dock.place(action, work, r, self.requested.get());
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
            return Some(t.previous_opacity());
        }
        None
    }

    fn run(&mut self, next: Activity, cx: &App) {
        self.task = None;
        self.activity = Rc::new(Cell::new(next));
        let host = self.host.clone();
        let dock = self.dock.clone();
        let requested = self.requested.clone();
        let current = Rc::downgrade(&self.activity);
        self.task = Some(cx.spawn(async move |cx| {
            #[cfg(target_os = "macos")]
            let mut settled_area = None;
            #[cfg(target_os = "macos")]
            let mut clock = host.frame_clock(next);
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
                #[cfg(target_os = "macos")]
                let resting_area = || {
                    if dock.edge().is_some() {
                        host.work(area, Placement::Dock)
                    } else {
                        area
                    }
                };
                let (frame, alpha) = match state.get() {
                    // Mission Control owns temporary placement. Only a changed
                    // work area requires correcting a settled macOS window.
                    #[cfg(target_os = "macos")]
                    Activity::Idle if settled_area == Some(resting_area()) => (r, 1.),
                    Activity::Idle => {
                        #[cfg(target_os = "macos")]
                        let area = resting_area();
                        (dock.resting(area, r, requested.get()), 1.)
                    }
                    Activity::Resize(mut t) => {
                        let elapsed = t.start.elapsed().as_secs_f64();
                        #[cfg(target_os = "macos")]
                        let elapsed = clock.as_ref().map_or(elapsed, |c| c.elapsed());
                        let (frame, alpha, done) = t.advance(area, elapsed);
                        state.set(if done {
                            Activity::Idle
                        } else {
                            Activity::Resize(t)
                        });
                        (frame, alpha)
                    }
                    #[cfg(target_os = "macos")]
                    Activity::Drag(mut drag, start, pending) => {
                        if !host.settled(&mut drag, r, area) {
                            state.set(Activity::Drag(drag, start, pending));
                            drop(state);
                            cx.background_executor()
                                .timer(Duration::from_millis(16))
                                .await;
                        } else {
                            let from = area.fit(r);
                            let action =
                                pending.or_else(|| dock.release(start, r, area, drag.pointer()));
                            let to = cx.update(|cx| {
                                if let Some(action) = action {
                                    let to = dock.place(
                                        action,
                                        host.work(area, action),
                                        r,
                                        requested.get(),
                                    );
                                    cx.refresh_windows();
                                    to
                                } else {
                                    host.destination(drag, r, area, requested.get(), cx)
                                }
                            });
                            let resize = Activity::Resize(Transition::new(
                                from,
                                to,
                                false,
                                cx.update(|cx| cx.reduce_motion()),
                            ));
                            clock = host.frame_clock(resize);
                            state.set(resize);
                        }
                        continue;
                    }
                    #[cfg(not(target_os = "macos"))]
                    Activity::Drag(grab, start, pending) => {
                        let (pointer, down) = host.pointer().unwrap_or((r.center(), false));
                        let work = host.at(pointer).unwrap_or(area);
                        let frame = grab.frame(work, pointer);
                        if !down {
                            let to = if let Some(action) =
                                pending.or_else(|| dock.release(start, frame, work, pointer))
                            {
                                let to = dock.place(action, work, frame, requested.get());
                                cx.update(|cx| cx.refresh_windows());
                                to
                            } else {
                                work.target(frame, requested.get())
                            };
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
                #[cfg(target_os = "macos")]
                if idle {
                    settled_area = (!active
                        || dock.edge().is_some()
                        || area.target(frame, requested.get()) == frame)
                        .then_some(resting_area());
                }
                drop(state);
                if current.upgrade().is_none() {
                    break;
                }
                if r != frame || (cfg!(target_os = "macos") && active) {
                    #[cfg(target_os = "macos")]
                    host.clip(dock.edge());
                    host.apply(frame, alpha);
                }
                #[cfg(target_os = "macos")]
                {
                    if !idle && let Some(link) = &mut clock {
                        link.tick(cx.background_executor()).await;
                        continue;
                    }
                    clock = None;
                }
                let wait = if idle { 600 } else { 8 };
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
            }
        }));
    }
}
