use async_channel::{Receiver, Sender};
use gpui::BackgroundExecutor;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::NSWindow;
use objc2_foundation::{MainThreadMarker, NSObject, NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::CADisplayLink;
use std::{future::poll_fn, pin::pin, task::Poll, time::Duration};

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Sender<(f64, f64)>]
    struct ReadyDropFrameTarget;

    impl ReadyDropFrameTarget {
        #[unsafe(method(readyDropFrame:))]
        fn frame(&self, link: &CADisplayLink) {
            let _ = self.ivars().force_send((link.targetTimestamp(), link.duration()));
        }
    }
);

// Only signal the motion task. A display callback must never own a frame writer.
pub(in crate::platform::shelf) struct FrameClock {
    link: Option<Retained<CADisplayLink>>,
    ticks: Option<Receiver<(f64, f64)>>,
    time: FrameTime,
}

impl FrameClock {
    pub fn new(panel: &NSWindow) -> Self {
        if objc2::available!(macos = 14.0)
            && let Some(mtm) = MainThreadMarker::new()
        {
            let (send, ticks) = async_channel::bounded(1);
            let target = ReadyDropFrameTarget::alloc(mtm).set_ivars(send);
            // NSObject init preserves our target. The link retains it and sends
            // the one-argument selector on the main run loop.
            let link = unsafe {
                let target: Retained<ReadyDropFrameTarget> = msg_send![super(target), init];
                let link = panel.displayLinkWithTarget_selector(&target, sel!(readyDropFrame:));
                link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes);
                link
            };
            Self {
                link: Some(link),
                ticks: Some(ticks),
                time: FrameTime::default(),
            }
        } else {
            Self {
                link: None,
                ticks: None,
                time: FrameTime::default(),
            }
        }
    }

    async fn signal(
        ticks: &Receiver<(f64, f64)>,
        executor: &BackgroundExecutor,
    ) -> Option<(f64, f64)> {
        let mut timer = pin!(executor.timer(Duration::from_millis(80)));
        let mut tick = pin!(ticks.recv());
        poll_fn(|cx| match tick.as_mut().poll(cx) {
            Poll::Ready(value) => Poll::Ready(value.ok()),
            Poll::Pending => timer.as_mut().poll(cx).map(|_| None),
        })
        .await
    }

    pub async fn tick(&mut self, executor: &BackgroundExecutor) {
        if let Some(ticks) = &self.ticks {
            if let Some((now, interval)) = Self::signal(ticks, executor).await {
                self.time.advance(now, interval);
                return;
            }
            self.disconnect();
        }
        // Keep the animation timeline. Neither the timeout nor missed display
        // refreshes belong to the first timer interval.
        let start = executor.now();
        executor.timer(Duration::from_millis(8)).await;
        self.time.add((executor.now() - start).as_secs_f64());
    }

    fn disconnect(&mut self) {
        self.ticks = None;
        if let Some(link) = self.link.take() {
            link.invalidate();
        }
    }

    pub fn elapsed(&self) -> f64 {
        self.time.elapsed
    }
}

impl Drop for FrameClock {
    fn drop(&mut self) {
        self.disconnect();
    }
}

#[derive(Default)]
struct FrameTime {
    last: Option<f64>,
    elapsed: f64,
}

impl FrameTime {
    fn add(&mut self, dt: f64) {
        self.elapsed += dt.min(1. / 60.);
    }

    fn advance(&mut self, now: f64, interval: f64) {
        let dt = self.last.map_or(interval, |last| now - last);
        if dt > 0. {
            // Do not turn missed refreshes into a single jump of the moving header.
            self.add(dt);
            self.last = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::shelf::{Area, Rect, Transition};

    #[gpui::test]
    fn resize_continues_through_display_timeout(cx: &mut gpui::TestAppContext) {
        use std::{cell::RefCell, rc::Rc};
        let area = Area {
            bounds: Rect {
                x: 0.,
                y: 0.,
                w: 1440.,
                h: 870.,
            },
            units: 1.,
            grid: 2.,
        };
        let from = Rect {
            x: 0.,
            y: 0.,
            w: 400.,
            h: 304.,
        };
        let to = area.target(from, (408., 526.));
        let (tx, ticks) = async_channel::bounded(1);
        let mut clock = FrameClock {
            link: None,
            ticks: Some(ticks),
            time: FrameTime::default(),
        };
        let mut resize = Transition::new(from, to, false, false);
        resize.fade_previous = true;
        let frames = Rc::new(RefCell::new(Vec::new()));
        let log = frames.clone();
        let exec = cx.executor();
        let _task = cx.foreground_executor().spawn(async move {
            loop {
                clock.tick(&exec).await;
                let (frame, _, done) = resize.advance(area, clock.elapsed());
                let opacity = resize.previous_opacity();
                let expected = 1. - (frame.h - from.h) / (to.h - from.h);
                assert!((opacity as f64 - expected).abs() < 0.002);
                log.borrow_mut().push((frame, done));
                if done {
                    break;
                }
            }
        });
        cx.run_until_parked();
        for n in 1..=3 {
            tx.try_send((n as f64 / 60., 1. / 60.)).unwrap();
            cx.run_until_parked();
        }
        assert_eq!(frames.borrow()[2].0.h, 324.);
        let advance = |ms| {
            cx.executor().advance_clock(Duration::from_millis(ms));
            cx.run_until_parked();
        };
        advance(80);
        assert!(tx.is_closed());
        assert_eq!(frames.borrow().len(), 3);
        advance(8);
        let first = frames.borrow()[3].0;
        assert_eq!(first, resize.sample(area, 0.058).0);
        advance(100);
        for _ in 0..35 {
            advance(8);
        }
        let frames = frames.borrow();
        assert_eq!(frames.last(), Some(&(to, true)));
        for pair in frames.windows(2) {
            let (a, b) = (pair[0].0, pair[1].0);
            assert_eq!(b.y, from.y);
            assert!((0. ..=42.).contains(&((b.h - a.h) * area.grid)));
        }
        eprintln!(
            "after 3 display ticks, 80ms timeout and 8ms timer: 324 -> {} pt ({} px), final {} pt",
            first.h,
            (first.h - 324.) * area.grid,
            to.h
        );
    }

    #[test]
    fn both_edges_resize_at_the_same_pace_after_a_missed_refresh() {
        let screen = Rect {
            x: 0.,
            y: 0.,
            w: 1440.,
            h: 870.,
        };
        let area = Area {
            bounds: screen,
            grid: 2.,
            units: 1.,
        };
        let bottom = Rect {
            x: 878.,
            y: 12.,
            w: 400.,
            h: 304.,
        };
        let top = Rect { y: 566., ..bottom };
        for reverse in [false, true] {
            let [a, b] = [bottom, top].map(|r| {
                let expanded = area.target(r, (408., 526.));
                let (from, to) = if reverse {
                    (expanded, r)
                } else {
                    (r, expanded)
                };
                Transition::new(from, to, false, false)
            });
            let mut time = FrameTime::default();
            let mut height = a.from.h;
            for tick in (1..=30).filter(|i| !(7..=10).contains(i)) {
                let now = tick as f64 / 60.;
                time.advance(now, 1. / 60.);
                let (lower, _, p) = a.sample(area, time.elapsed);
                let (upper, _, q) = b.sample(area, time.elapsed);
                assert_eq!((lower.h, p), (upper.h, q));
                assert_eq!(lower.y, 12.);
                assert_eq!(upper.y + upper.h, 870.);
                let step = (lower.h - height) * if reverse { -1. } else { 1. };
                assert!((0. ..=21.).contains(&step));
                height = lower.h;
            }
            assert_eq!(height, a.to.h);
        }
    }

    #[test]
    fn faster_displays_use_their_own_interval_and_ignore_stale_ticks() {
        let mut time = FrameTime::default();
        for tick in [1., 2., 2., 1., 3.] {
            time.advance(tick / 120., 1. / 120.);
        }
        assert!((time.elapsed - 3. / 120.).abs() < 1e-8);
    }
}
