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

#[test]
fn docking_uses_the_released_display_and_keeps_only_the_handle_in_bounds() {
    let a = screen(2.);
    let start = Rect {
        x: 50.,
        y: 310.,
        w: 198.,
        h: 207.,
    };
    let end = Rect { x: -1440., ..start };
    let dock = Dock::default();
    let size = (198., 207.);
    // The pointer is inside the display, even if the body is clamped.
    assert!(dock.release(start, end, a, (-1390., 350.)).is_none());
    assert!(dock.release(end, end, a, (-1440., 350.)).is_none());
    let action = dock.release(start, end, a, (-1440., 350.)).unwrap();
    let handle = dock.place(action, a, end, size);
    assert_eq!(dock.edge(), Some(Edge::Left));
    assert_eq!(handle, Rect { w: 32., ..end });
    assert_eq!(dock.resting(a, handle, size), handle);
    let b = Area {
        bounds: Rect { x: 0., ..a.bounds },
        units: 1.5,
        grid: 1.,
    };
    let changed = dock.resting(b, handle, size);
    inside(b, changed);
    assert_eq!((changed.x, changed.w), (0., 48.));
    let released = Rect { x: 560., ..changed };
    let restore = dock
        .release(changed, released, b, released.center())
        .unwrap();
    let body = dock.place(restore, b, released, size);
    assert_eq!(dock.edge(), None);
    assert_eq!(body.w, 297.);
    inside(b, body);
    assert!((body.center().0 - released.center().0).abs() <= 0.5);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let corner = dock.place(Placement::Corner, a, end, size);
        assert_eq!((corner.w, corner.h), size);
        assert_eq!(dock.edge(), None);
    }
}

#[test]
fn dock_handle_always_matches_the_compact_shelf() {
    let compact = dimensions(crate::panel_size(false));
    let list = dimensions(crate::panel_size(true));
    for (units, grid) in [(1., 2.), (1.25, 1.), (1.5, 1.)] {
        let area = Area {
            units,
            ..screen(grid)
        };
        let center = Rect {
            x: -720.,
            y: 422.,
            w: 0.,
            h: 0.,
        };
        let reference = area.target(center, compact);
        for edge in [Edge::Left, Edge::Right, Edge::MinY, Edge::MaxY] {
            for size in [list, compact, (408., 526.)] {
                let body = area.target(center, size);
                let dock = Dock::default();
                let resize = Transition::new(reference, body, false, false);
                let midway = resize.sample(area, 0.1).0;
                let handle = dock.place(Placement::At(edge), area, midway, size);
                inside(area, handle);
                match edge {
                    Edge::Left | Edge::Right => assert_eq!(handle.h, reference.h),
                    Edge::MinY | Edge::MaxY => assert_eq!(handle.w, reference.w),
                }
                assert_eq!(dock.resting(area, handle, list), handle);
                let revealed = dock.place(Placement::Reveal, area, handle, size);
                assert_eq!((revealed.w, revealed.h), (body.w, body.h));
            }
        }
    }
}

#[gpui::test]
fn docked_shelf_reveals_same_view_name_files_and_selection(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::ShelfWindow::new);
    let path = tempfile::NamedTempFile::new().unwrap();
    let size = (400., 304.);
    let a = screen(2.);
    let r = Rect {
        x: -401.,
        y: 250.,
        w: 400.,
        h: 304.,
    };
    let (id, handle) = view.update(cx, |v, cx| {
        v.title = "Atlas".into();
        v.expanded = true;
        v.grid = true;
        v.shelf.add(&[path.path().to_owned()]);
        v.shelf.items[0].selected = true;
        let handle = v.dock.place(Placement::Dock, a, r, size);
        cx.notify();
        (v.history_id, handle)
    });
    assert_eq!((handle.w, handle.h), (32., 207.));
    cx.simulate_resize(gpui::size(px(handle.w as f32), px(handle.h as f32)));
    let (window, bounds) = cx.update(|w, _| (w.window_handle(), w.bounds()));
    cx.simulate_window_decorations_change(window, gpui::Decorations::Server);
    cx.run_until_parked();
    cx.update(|w, _| assert_eq!(w.bounds(), bounds));
    view.update(cx, |v, cx| {
        assert_eq!(v.dock.edge(), Some(Edge::Right));
        let click = v.dock.release(handle, handle, a, handle.center()).unwrap();
        let body = v.dock.place(click, a, handle, size);
        assert_eq!((body.w, body.h), size);
        cx.notify();
    });
    cx.simulate_resize(crate::shelf::window::panel_size(true));
    view.read_with(cx, |v, _| {
        assert_eq!(v.dock.edge(), None);
        assert_eq!(v.history_id, id);
        assert_eq!(v.title, "Atlas");
        assert!(v.expanded && v.grid);
        assert_eq!(v.shelf.selection_count(), 1);
        assert_eq!(v.shelf.items[0].path, path.path());
    });
}

#[gpui::test]
fn pin_and_unpin_are_independent_of_docking_and_space_policy(cx: &mut gpui::TestAppContext) {
    use crate::app::recovery;
    let profile = tempfile::tempdir().unwrap();
    let file = tempfile::NamedTempFile::new().unwrap();
    cx.update(|c| recovery::install(c, profile.path().join("history.json")));
    let (view, panel) = cx.add_window_view(crate::ShelfWindow::new);
    let a = screen(2.);
    let body = Rect {
        x: -200.,
        y: 250.,
        w: 198.,
        h: 207.,
    };
    let size = (198., 207.);
    panel.update(|w, c| {
        view.update(c, |v, c| {
            v.collect(&[file.path().to_owned()], w, c);
            let id = v.history_id;
            let old = v.settings.clone();
            let handle = v.dock.place(Placement::Dock, a, body, size);
            let mut pinned = old.clone();
            pinned.pinned = true;
            v.apply_settings(pinned, w, c);
            assert_eq!(v.dock.edge(), Some(Edge::Right));
            assert_eq!(recovery::pins(c)[0].id, id);
            v.dock.place(Placement::Reveal, a, handle, size);
            assert!(v.settings.pinned);
            v.dock.place(Placement::Dock, a, body, size);
            v.apply_settings(old.clone(), w, c);
            assert!(recovery::pins(c).is_empty());
            assert!(v.settings == old);
            assert_eq!(v.dock.edge(), Some(Edge::Right));
            assert_eq!(v.history_id, id);
        })
    });
    assert!(file.path().exists());
}
