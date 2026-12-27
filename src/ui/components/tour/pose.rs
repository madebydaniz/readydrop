//! All positions are in the 600 × 280 illustration, independent of layout direction.
pub(super) const END: u64 = 2880;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Layer {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub opacity: f32,
}

impl Layer {
    fn new(x: f32, y: f32, scale: f32, opacity: f32) -> Self {
        Self {
            x,
            y,
            scale,
            opacity,
        }
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct Pose {
    pub shelf: Layer,
    pub guide: Layer,
    pub title: Layer,
    pub paper: Layer,
    pub count: Layer,
    pub hand: Layer,
    pub badge: Layer,
    pub tap: Layer,
    pub release: Layer,
    pub outline: Layer,
}

pub(super) fn pose(ms: u64, shake: bool, still: bool) -> Pose {
    let t = if still { 1850. } else { ms.min(END) as f32 };
    let unit = |start: f32, end: f32| ((t - start) / (end - start)).clamp(0., 1.);
    let ease = |start, end| {
        let u = unit(start, end);
        u * u * (3. - 2. * u)
    };
    let approach = ease(80., 485.);
    let lift = ease(595., 890.);
    let drop = ease(2100., 2350.);
    let away = ease(2370., 2850.);
    let (origin, x, shelf, show, guide) = if shake {
        (
            249.,
            249. + 102. * (ease(900., 1080.) - ease(1080., 1260.) + ease(1260., 1440.))
                - 51. * ease(1440., 1690.),
            300.,
            ease(1420., 1680.),
            if still {
                1.
            } else {
                ease(710., 880.) * (1. - ease(1430., 1630.))
            },
        )
    } else {
        (142., 142. + 194. * ease(700., 1730.), 352., 1., 0.)
    };
    let y = 116. - 20. * lift + 26. * ease(1430., 1690.);
    let px = x + 17. + 123. * (1. - approach) + 132. * away;
    let py = y + 18. + 58. * (1. - approach) + 41. * away;
    let plus = ease(if shake { 1570. } else { 1550. }, 1710.);
    let ring = |start, end, alpha: f32| {
        let u = unit(start, end);
        Layer::new(
            px,
            py,
            0.1 + u,
            if still || t < start {
                0.
            } else {
                alpha * (1. - u)
            },
        )
    };
    Pose {
        shelf: Layer::new(shelf, 140., 0.82 + 0.18 * show, show),
        guide: Layer::new(300., 106., 1., guide),
        title: Layer::new(origin, 214., 1., 1. - ease(550., 745.)),
        paper: Layer::new(
            x + (shelf - x) * drop,
            y + (115. - y) * drop,
            1.19 - 0.045 * ease(485., 580.) + 0.108 * lift - 0.432 * drop,
            1.,
        ),
        count: Layer::new(shelf, 216., 1., ease(2200., 2390.)),
        hand: Layer::new(
            px,
            py,
            0.9 - 0.1 * ease(465., 590.) + 0.1 * drop,
            1. - ease(2660., 2880.),
        ),
        badge: Layer::new(
            px + 29.,
            py + 29.,
            0.8 * plus,
            plus * (1. - ease(2100., 2220.)),
        ),
        tap: ring(465., 795., 0.8),
        release: ring(2090., 2420., 0.82),
        outline: Layer::new(
            shelf,
            140.,
            1.,
            show * ease(1550., 1710.) * (1. - ease(2180., 2440.)),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tour_pointer_picks_up_reverses_reveals_and_releases() {
        let at = |ms| pose(ms, true, false);
        assert_eq!(at(0).title.opacity, 1.);
        assert!(at(0).hand.x > at(485).hand.x);
        assert_eq!(at(464).tap.opacity, 0.);
        assert_eq!(at(465).tap.opacity, 0.8);
        assert_eq!(at(595).paper.y, 116.);
        for (ms, x) in [
            (900, 249.),
            (1080, 351.),
            (1260, 249.),
            (1440, 351.),
            (1690, 300.),
        ] {
            let frame = at(ms);
            assert_eq!(frame.paper.x, x);
            assert_eq!(frame.hand.x, x + 17.);
            assert_eq!(frame.hand.y, frame.paper.y + 18.);
        }
        assert_eq!(at(1420).shelf.opacity, 0.);
        assert_eq!(at(1550).shelf.opacity, 0.5);
        assert_eq!(at(1680).shelf.opacity, 1.);
        assert_eq!(at(1850).badge.opacity, 1.);
        assert_eq!(at(2090).release.opacity, 0.82);
        assert!(at(2350).paper.scale < at(2100).paper.scale);
        assert_eq!(at(2390).count.opacity, 1.);
        assert_eq!(at(END).hand.opacity, 0.);
        assert_eq!(at(END), at(u64::MAX));
    }

    #[test]
    fn tour_posters_hold_and_direct_drag_has_no_reversals_or_arrows() {
        for shake in [true, false] {
            let still = pose(0, shake, true);
            assert_eq!(still, pose(END, shake, true));
            assert_eq!(still.badge.opacity, 1.);
            assert_eq!(still.outline.opacity, 1.);
            assert_eq!(still.guide.opacity, if shake { 1. } else { 0. });
            assert_eq!(still.count.opacity, 0.);
            let end = pose(END, shake, false);
            assert_eq!(end.paper.x, end.shelf.x);
            assert_eq!(end.count.opacity, 1.);
        }
        let mut last = 0.;
        for ms in 0..=END {
            let p = pose(ms, false, false);
            assert!(p.paper.x >= last);
            assert_eq!(p.guide.opacity, 0.);
            assert_eq!(p.shelf.opacity, 1.);
            last = p.paper.x;
        }
    }
}
