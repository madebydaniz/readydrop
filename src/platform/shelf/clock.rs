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
    #[ivars = Sender<f64>]
    struct ReadyDropFrameTarget;

    impl ReadyDropFrameTarget {
        #[unsafe(method(readyDropFrame:))]
        fn frame(&self, link: &CADisplayLink) {
            let _ = self.ivars().force_send(link.targetTimestamp());
        }
    }
);

// Only signal the motion task. A display callback must never own a frame writer.
pub(in crate::platform::shelf) struct FrameClock {
    link: Retained<CADisplayLink>,
    ticks: Receiver<f64>,
    time: FrameTime,
}

impl FrameClock {
    pub fn new(panel: &NSWindow) -> Option<Self> {
        if objc2::available!(macos = 14.0) {
            let (send, ticks) = async_channel::bounded(1);
            let target = ReadyDropFrameTarget::alloc(MainThreadMarker::new()?).set_ivars(send);
            // NSObject init preserves our target. The link retains it and sends
            // the one-argument selector on the main run loop.
            let link = unsafe {
                let target: Retained<ReadyDropFrameTarget> = msg_send![super(target), init];
                let link = panel.displayLinkWithTarget_selector(&target, sel!(readyDropFrame:));
                link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes);
                link
            };
            Some(Self {
                link,
                ticks,
                time: FrameTime::default(),
            })
        } else {
            None
        }
    }

    pub async fn tick(&mut self, executor: &BackgroundExecutor) -> bool {
        // AppKit suspends callbacks while the window has no display.
        let mut timer = pin!(executor.timer(Duration::from_millis(80)));
        let mut tick = pin!(self.ticks.recv());
        let Some(now) = poll_fn(|cx| match tick.as_mut().poll(cx) {
            Poll::Ready(value) => Poll::Ready(value.ok()),
            Poll::Pending => timer.as_mut().poll(cx).map(|_| None),
        })
        .await
        else {
            return false;
        };
        self.time.advance(now, self.link.duration());
        true
    }

    pub fn elapsed(&self) -> f64 {
        self.time.elapsed
    }
}

impl Drop for FrameClock {
    fn drop(&mut self) {
        self.link.invalidate();
    }
}

#[derive(Default)]
struct FrameTime {
    last: Option<f64>,
    elapsed: f64,
}

impl FrameTime {
    fn advance(&mut self, now: f64, interval: f64) {
        let dt = self.last.map_or(interval, |last| now - last);
        if dt > 0. {
            // Do not turn missed refreshes into a single jump of the moving header.
            self.elapsed += dt.min(1. / 60.);
            self.last = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::shelf::{Area, Rect, Transition};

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
