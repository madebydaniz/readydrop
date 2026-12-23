use super::geometry::Grab;
use super::*;

fn screen(grid: f64) -> Area {
    Area {
        bounds: Rect {
            x: -1440.,
            y: 22.,
            w: 1440.,
            h: 800.,
        },
        units: 1.,
        grid,
    }
}
fn inside(area: Area, r: Rect) {
    assert_eq!(area.bounds.intersection(r), Some(r));
    assert_eq!(area.fit(r), r);
}

#[test]
fn expand_and_collapse_keep_the_same_edge_after_pixel_rounding() {
    for grid in [1., 2.] {
        let area = screen(grid);
        for x in [-1435., -203.] {
            for y in [27., 610.] {
                let initial = Rect {
                    x,
                    y,
                    w: 198.,
                    h: 207.,
                };
                let mut from = initial;
                for _ in 0..30 {
                    for size in [(400., 304.), (408., 313.), (408., 461.), (198., 207.)] {
                        let to = area.target(from, size);
                        let t = Transition::new(from, to, false, false);
                        for tick in 0..=40 {
                            let (r, _, _) = t.sample(area, tick as f64 / 200.);
                            inside(area, r);
                            if x < -1000. {
                                assert_eq!(r.x, x)
                            } else {
                                assert_eq!(r.x + r.w, -5.)
                            }
                            if y < 100. {
                                assert_eq!(r.y, y)
                            } else {
                                assert_eq!(r.y + r.h, 817.)
                            }
                        }
                        from = to;
                    }
                    assert_eq!(from, initial);
                }
            }
        }
    }
}

#[test]
fn center_away_from_edges_and_constrain_oversized_panels() {
    let area = screen(1.);
    let r = Rect {
        x: -900.,
        y: 400.,
        w: 198.,
        h: 207.,
    };
    let expanded = area.target(r, (400., 304.));
    assert_eq!((expanded.x, expanded.y), (-1001., 352.));
    assert_eq!(area.target(expanded, (198., 207.)), r);
    let huge = area.target(r, (1800., 910.));
    assert_eq!(huge, area.bounds);
    assert_eq!(area.target(huge, (1800., 910.)), huge);
    let display = Bounds::new(point(px(-1400.), px(10.)), size(px(300.), px(180.)));
    assert_eq!(
        initial(
            Bounds::new(point(px(3.), px(-300.)), size(px(408.), px(415.))),
            display
        ),
        display
    );
}

#[test]
fn every_drag_sample_follows_the_pointer_display_in_native_coordinates() {
    let a = screen(2.);
    let b = Area {
        bounds: Rect {
            x: 0.,
            y: -300.,
            w: 1920.,
            h: 1000.,
        },
        units: 1.5,
        grid: 1.,
    };
    let r = Rect {
        x: -400.,
        y: 302.,
        w: 198.,
        h: 208.,
    };
    let grab = Grab::new(r, a, (-350., 352.));
    for area in [a, b, a] {
        for x in [-1900., -5., 0., 1., 1700., 3000.] {
            for y in [-700., -1., 20., 500., 829., 2000.] {
                inside(area, grab.frame(area, (x, y)));
            }
        }
    }
    assert_eq!(
        grab.frame(b, (450., 0.)),
        Rect {
            x: 375.,
            y: -75.,
            w: 297.,
            h: 312.
        }
    );
    assert_eq!(grab.frame(a, (-350., 352.)), r);
}

#[test]
fn invalid_first_frame_overshoot_retarget_drag_and_display_removal() {
    let mut area = screen(2.);
    area.bounds.y = 22.3;
    let first = Rect {
        x: -100.,
        y: 782.,
        w: 112.,
        h: 151.,
    };
    let target = area.target(first, (198., 207.));
    let opening = Transition::new(first, target, true, false);
    for t in 0..=64 {
        inside(area, opening.sample(area, t as f64 / 200.).0);
    }
    let expand = Transition::new(target, area.target(target, (400., 304.)), false, false);
    let midway = expand.sample(area, 0.07).0;
    let collapse = Transition::new(midway, area.target(midway, (198., 207.)), false, false);
    assert_eq!(collapse.sample(area, 0.).0, midway);
    let interrupted = collapse.sample(area, 0.04).0;
    let grab = Grab::new(interrupted, area, interrupted.center());
    assert_eq!(grab.frame(area, interrupted.center()), interrupted);
    let remaining = Area {
        bounds: Rect {
            x: 0.,
            y: 0.,
            w: 900.,
            h: 700.,
        },
        ..area
    };
    inside(remaining, remaining.target(interrupted, (408., 440.)));
    let reduced = Transition::new(first, target, true, true);
    assert_eq!(reduced.sample(area, 0.), (target, 1., 1.));
}
