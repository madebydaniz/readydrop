use super::*;
use crate::ui::components::form::click;
use gpui::{TestAppContext, px, size};
use std::fs;

#[gpui::test]
fn replay_starts_at_one_and_returns_focus_without_files(cx: &mut TestAppContext) {
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    for full in [false, true] {
        owner.update_in(w, |v, w, cx| v.open_tour(Entry::Quick, w, cx));
        w.run_until_parked();
        assert!(w.debug_bounds("tour-prev").is_none());
        let panel = owner.read_with(w, |v, _| v.onboarding().unwrap());
        if full {
            click(w, "tour-list");
            click(w, "tour-full");
        }
        let count = panel.read_with(w, |v, _| v.book.len());
        for _ in 1..count {
            click(w, "tour-next");
        }
        click(w, "tour-done");
        w.update(|win, cx| {
            let v = owner.read(cx);
            assert!(
                v.onboarding().is_none() && v.focus.is_focused(win) && v.shelf.items.is_empty()
            );
        });
    }
}
#[gpui::test]
fn first_run_keeps_the_illustration_boundary_across_steps(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| crate::settings::profile::install(dir.path(), "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    let mut baseline = [None; 3];
    for step in [
        None,
        Some("setup-next"),
        Some("setup-next"),
        Some("setup-start"),
        Some("tour-next"),
        Some("setup-skip"),
    ] {
        if let Some(key) = step {
            click(w, key);
        }
        for (i, (width, height, edge, inset)) in [
            (400., 264., 100., 45.),
            (400., 304., 120., 45.),
            (600., 520., 256., 60.),
        ]
        .into_iter()
        .enumerate()
        {
            w.simulate_resize(size(px(width), px(height)));
            w.run_until_parked();
            let art = w.debug_bounds("tour-art").unwrap();
            let stage = w.debug_bounds("tour-art-stage").unwrap();
            assert_eq!(*baseline[i].get_or_insert(art), art, "{step:?}");
            assert_eq!(art.bottom(), px(edge), "{step:?}");
            assert_eq!(stage.top(), art.top() + px(inset));
            assert_eq!(stage.bottom(), art.bottom());
            if step == Some("setup-skip") {
                let title = w.debug_bounds("setup-languages").unwrap();
                assert!(title.top() > art.bottom());
                assert!(title.bottom() <= w.debug_bounds("setup-deu").unwrap().top());
            }
            let mut found = false;
            for id in [
                "setup-all",
                "setup-shelf",
                "tour-list",
                "setup-skip",
                "tour-demo-play",
                "tour-close",
            ] {
                if let Some(control) = w.debug_bounds(id)
                    && control.top() < art.bottom()
                {
                    assert!(control.bottom() + px(6.) <= stage.top(), "{step:?} {id}");
                    found = true;
                }
            }
            assert!(found, "{step:?}");
        }
    }
}

#[gpui::test]
fn first_run_theme_cards_use_the_live_profile_and_survive_back(cx: &mut TestAppContext) {
    use crate::{settings::profile::Profile, ui::theme::Theme};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| crate::settings::profile::install(dir, "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    click(w, "setup-next");
    let path = dir.join("appearance.json");
    assert!(!path.exists());
    w.update(|_, cx| assert_eq!(cx.global::<Profile>().options.theme, Theme::System));
    for (key, theme) in [
        ("pref-dark", Theme::Dark),
        ("pref-light", Theme::Light),
        ("pref-system", Theme::System),
    ] {
        let bounds = w.debug_bounds(key).unwrap();
        assert_eq!(bounds.size.width, bounds.size.height);
        click(w, key);
        click(w, "setup-back");
        click(w, "setup-next");
        w.update(|_, cx| assert_eq!(cx.global::<Profile>().options.theme, theme));
        let stored: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["theme"], serde_json::to_value(theme).unwrap());
    }
}

#[gpui::test]
fn first_run_search_selects_last_model_and_preserves_filters_on_toggle(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| crate::settings::profile::install(dir, "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    click(w, "setup-next");
    click(w, "setup-back");
    click(w, "setup-next");
    click(w, "setup-next");
    click(w, "setup-skip");
    click(w, "model-search");
    w.simulate_input("한국어");
    w.run_until_parked();
    assert!(w.debug_bounds("setup-eng").is_none());
    click(w, "setup-kor");
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    assert!(w.debug_bounds("setup-eng").is_some());
    assert!(w.debug_bounds("setup-download").is_some());
    click(w, "setup-shelf");
    assert_eq!(FirstRun::resume(dir), Some(FirstRun::Skipped));
    assert!(!dir.join("OCR/models-v1/kor.traineddata").exists());
}
