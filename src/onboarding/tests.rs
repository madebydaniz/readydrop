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
                "setup-later",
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

#[cfg(target_os = "linux")]
#[gpui::test]
fn first_run_language_is_the_saved_settings_choice(cx: &mut TestAppContext) {
    use crate::settings::{preferences, profile};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| profile::install(dir, "de", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    click(w, "setup-app-system");
    for tag in ["de", "en"] {
        let index = preferences::LANGUAGES
            .iter()
            .position(|row| row.0 == tag)
            .unwrap();
        w.simulate_keystrokes("home");
        for _ in 0..index {
            w.simulate_keystrokes("down");
        }
        w.update(|_, cx| assert_eq!(preferences::app_language(cx).0, tag));
    }
    click(w, "setup-next");
    let stored: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("appearance.json")).unwrap()).unwrap();
    assert_eq!(stored["language"], "en");
    cx.update(|cx| {
        profile::install(dir, "de", cx);
        assert_eq!(preferences::app_language(cx), ("en", "@English"));
    });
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
    click(w, "setup-back");
    assert!(matches!(
        FirstRun::resume(dir),
        Some(FirstRun::InProgress(_))
    ));
    click(w, "setup-skip");
    assert!(w.debug_bounds("setup-download").is_some());
    assert!(!dir.join("OCR/models-v1/kor.traineddata").exists());
}

#[gpui::test]
fn first_run_skip_all_remembers_each_origin_until_explicit_done(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| crate::settings::profile::install(dir, "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    let panel = owner.read_with(w, |v, _| v.onboarding().unwrap());
    for screen in ["setup-app-system", "pref-system", "setup-start"] {
        assert!(w.debug_bounds(screen).is_some());
        click(w, "setup-all");
        assert!(w.debug_bounds("setup-done").is_some());
        assert!(w.debug_bounds("setup-all").is_none());
        assert!(w.debug_bounds("setup-shelf").is_none());
        w.executor()
            .advance_clock(std::time::Duration::from_secs(30));
        w.run_until_parked();
        let marker = FirstRun::resume(dir);
        assert!(matches!(marker,Some(FirstRun::InProgress(ref p)) if p.step()==Route::Completion));
        w.update(|_, cx| {
            assert_eq!(
                marker,
                Some(FirstRun::InProgress(Progress::start(Entry::Resume, cx)))
            )
        });
        click(w, "setup-back");
        assert!(w.debug_bounds(screen).is_some());
        if screen != "setup-start" {
            click(w, "setup-next");
        }
    }
    click(w, "setup-back");
    assert!(w.debug_bounds("pref-dark").is_some());
    click(w, "setup-back");
    assert!(w.debug_bounds("setup-app-system").is_some());
    click(w, "setup-all");
    click(w, "setup-done");
    panel.update_in(w, |v, w, cx| v.done(w, cx));
    assert_eq!(FirstRun::resume(dir), Some(FirstRun::Completed));
    w.update(|win, cx| {
        assert_eq!(cx.windows().len(), 1);
        assert!(owner.read(cx).onboarding().is_none() && owner.read(cx).focus.is_focused(win))
    });
}

#[gpui::test]
fn first_run_skip_every_lesson_or_finish_without_samples(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| crate::settings::profile::install(dir, "en", cx));
    let flows = fs::read(dir.join("flows.json")).unwrap();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    for position in [0, 3, 6, 7, 36] {
        if position != 0 {
            assert_eq!(FirstRun::resume(dir), Some(FirstRun::Completed));
            fs::remove_file(dir.join("first-run-v1.json")).unwrap();
        }
        owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
        w.run_until_parked();
        for action in [
            "setup-next",
            "setup-next",
            "setup-start",
            "tour-prev",
            "setup-start",
        ] {
            click(w, action);
        }
        let full = position == 36;
        if full {
            click(w, "tour-list");
            click(w, "tour-full");
        }
        let panel = owner.read_with(w, |v, _| v.onboarding().unwrap());
        let index = position.min(panel.read_with(w, |p, _| p.book.len() - 1));
        for _ in 0..index {
            click(w, "tour-next");
        }
        let advance = if position >= 7 {
            "setup-next"
        } else {
            "setup-skip"
        };
        click(w, advance);
        assert!(w.debug_bounds("setup-shelf").is_none());
        assert!(w.debug_bounds("setup-later").is_some());
        click(w, "setup-back");
        panel.read_with(w, |v, _| {
            assert_eq!(
                (v.progress.step(), v.book.short, v.book.pos),
                (Route::Touring, !full, index)
            )
        });
        click(w, advance);
        click(w, "setup-later");
        let available = w.update(|_, cx| Progress::needs_permissions(cx));
        if available {
            click(w, "setup-back");
            assert!(w.debug_bounds("setup-languages").is_some());
            click(w, "setup-later");
            click(w, "setup-next");
        }
        click(w, "setup-back");
        panel.read_with(w, |v, _| {
            assert_eq!(
                v.progress.step(),
                if available {
                    Route::Permissions
                } else {
                    Route::Languages
                }
            )
        });
        click(w, "setup-later");
        click(w, "setup-done");
        assert_eq!(fs::read(dir.join("flows.json")).unwrap(), flows);
        owner.read_with(w, |v, _| {
            assert!(v.onboarding().is_none() && v.shelf.items.is_empty())
        });
    }
}

#[gpui::test]
fn first_run_catalog_restores_and_expired_ocr_cannot_advance(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    cx.update(|cx| crate::settings::profile::install(temp.path(), "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    for key in [
        "setup-next",
        "setup-next",
        "setup-start",
        "tour-list",
        "tour-topic-3",
        "setup-skip",
        "setup-fra",
    ] {
        click(w, key);
    }
    let panel = owner.read_with(w, |v, _| v.onboarding().unwrap());
    let old = panel.read_with(w, |p, _| p.form.clone().unwrap());
    click(w, "model-search");
    w.simulate_input("한국어");
    w.run_until_parked();
    assert!(w.debug_bounds("setup-fra").is_none());
    old.update_in(w, |f, w, cx| f.check_immediate_retry(w, cx));
    w.run_until_parked();
    assert!(w.debug_bounds("setup-fra").is_some());
    assert!(w.debug_bounds("setup-retry").is_some());
    click(w, "setup-back");
    panel.read_with(w, |p, _| assert_eq!(p.book.view, View::Catalog(3)));
    click(w, "setup-skip");
    let before = FirstRun::resume(temp.path());
    panel.update_in(w, |v, w, cx| {
        v.leave_ocr(old.entity_id(), Languages::default(), false, w, cx)
    });
    assert_eq!(before, FirstRun::resume(temp.path()));
    assert!(w.debug_bounds("setup-download").is_some());
    owner.update_in(w, |v, w, cx| v.interrupt_onboarding(w, cx));
    assert_eq!(before, FirstRun::resume(temp.path()));
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Resume, w, cx));
    w.run_until_parked();
    assert!(w.debug_bounds("setup-download").is_some());
    click(w, "setup-back");
    assert!(w.debug_bounds("tour-return").is_some());
    assert!(!temp.path().join("OCR/models-v1/fra.traineddata").exists());
}

#[gpui::test]
fn first_run_standalone_setup_and_skip_all_never_install(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        crate::settings::profile::install(temp.path(), "en", cx);
        FirstRun::Skipped.record(cx);
    });
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    for entry in [Entry::Setup, Entry::Quick] {
        owner.update_in(w, |v, w, cx| v.open_tour(entry, w, cx));
        w.run_until_parked();
        if entry == Entry::Setup {
            assert!(w.debug_bounds("setup-shelf").is_some());
            click(w, "setup-fra");
        }
        w.simulate_keystrokes("escape");
        w.run_until_parked();
        assert_eq!(FirstRun::resume(temp.path()), Some(FirstRun::Skipped));
        assert!(!temp.path().join("OCR/models-v1/fra.traineddata").exists());
        owner.read_with(w, |v, _| assert!(v.onboarding().is_none()));
    }
}

#[gpui::test]
fn first_run_write_failure_keeps_completion_open_for_retry(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    cx.update(|cx| crate::settings::profile::install(temp.path(), "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    let target = temp.path().join("first-run-v1.json");
    fs::create_dir(&target).unwrap();
    click(w, "setup-all");
    for _ in 0..2 {
        assert!(w.debug_bounds("setup-done").is_none());
        assert!(w.debug_bounds("setup-retry-save").is_some());
        click(w, "setup-retry-save");
        assert!(target.is_dir());
    }
    fs::remove_dir(target).unwrap();
    click(w, "setup-retry-save");
    assert_eq!(FirstRun::resume(temp.path()), Some(FirstRun::Completed));
}

#[gpui::test]
fn replay_yields_to_external_paths_and_clipboard(cx: &mut TestAppContext) {
    use gpui::ExternalPaths;
    let temp = tempfile::tempdir().unwrap();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    for (i, dropped) in [true, false].into_iter().enumerate() {
        let path = temp.path().join(format!("personal-{i}"));
        fs::write(&path, "private").unwrap();
        w.update(|win, cx| owner.update(cx, |v, cx| v.open_tour(Entry::Quick, win, cx)));
        w.run_until_parked();
        click(w, "tour-list");
        let paths = ExternalPaths(vec![path.clone()].into());
        if dropped {
            w.update(|win, cx| {
                owner.update(cx, |v, cx| {
                    v.receive(gpui::Task::ready(Ok(Some(paths))), true, win, cx)
                })
            });
        } else {
            w.update(|_, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem {
                    entries: vec![gpui::ClipboardEntry::ExternalPaths(paths)],
                })
            });
            w.simulate_keystrokes("ctrl-v ctrl-v");
        }
        w.run_until_parked();
        w.update(|win, cx| {
            let v = owner.read(cx);
            assert!(v.action_panel.is_none());
            assert!(v.focus.is_focused(win));
            assert_eq!(v.shelf.items.len(), i + 1);
            assert!(v.shelf.items.iter().any(|item| item.path == path));
        });
    }
}

#[gpui::test]
fn first_run_write_recovers_and_conflicting_replay_keeps_the_form(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    cx.update(|cx| crate::settings::profile::install(temp.path(), "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    let panel = owner.read_with(w, |v, _| v.onboarding().unwrap());
    let marker = temp.path().join("first-run-v1.json");
    fs::create_dir(&marker).unwrap();
    click(w, "setup-next");
    assert!(panel.read_with(w, |p, _| p.write_failed));
    w.simulate_prompt_answer(&crate::i18n::tr("ok"));
    fs::remove_dir(&marker).unwrap();
    click(w, "setup-next");
    assert!(!panel.read_with(w, |p, _| p.write_failed));
    assert!(matches!(
        FirstRun::resume(temp.path()),
        Some(FirstRun::InProgress(_))
    ));
    click(w, "setup-skip");
    click(w, "setup-fra");
    let id = panel.read_with(w, |p, _| p.form.as_ref().unwrap().entity_id());
    let saved = fs::read(&marker).unwrap();
    for entry in [Entry::Setup, Entry::Quick] {
        panel.update_in(w, |p, w, cx| p.reopen(entry, w, cx));
        w.run_until_parked();
        if entry == Entry::Quick {
            w.simulate_prompt_answer(&crate::i18n::tr("ok"));
        }
        assert!(w.debug_bounds("setup-download").is_some());
        assert_eq!(
            id,
            panel.read_with(w, |p, _| p.form.as_ref().unwrap().entity_id())
        );
        assert_eq!(fs::read(&marker).unwrap(), saved);
    }
}

#[gpui::test]
fn explicit_repair_only_backs_up_the_damaged_marker(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| crate::settings::profile::install(dir, "en", cx));
    let path = dir.join("first-run-v1.json");
    let broken = br#"{"InProgress":"#;
    fs::write(&path, broken).unwrap();
    let store = fs::read(dir.join("flows.json")).unwrap();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Recovery, w, cx));
    w.run_until_parked();
    click(w, "setup-retry");
    assert_eq!(fs::read(&path).unwrap(), broken);
    click(w, "setup-restart");
    assert!(w.debug_bounds("setup-app-system").is_some());
    assert_eq!(FirstRun::resume(dir), Some(FirstRun::Welcome));
    assert_eq!(fs::read(dir.join("flows.json")).unwrap(), store);
    let backups = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|s| s == "bak"))
        .collect::<Vec<_>>();
    assert_eq!(backups.len(), 1);
    assert_eq!(fs::read(&backups[0]).unwrap(), broken);
}

#[gpui::test]
fn final_save_failure_back_resume_and_repeat_done(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| crate::settings::profile::install(dir, "en", cx));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    click(w, "setup-next");
    click(w, "setup-all");
    let path = dir.join("first-run-v1.json");
    let ok = dir.join("success");
    fs::rename(&path, &ok).unwrap();
    fs::create_dir(&path).unwrap();
    click(w, "setup-done");
    assert!(w.debug_bounds("setup-retry-save").is_some());
    fs::remove_dir(&path).unwrap();
    fs::rename(&ok, &path).unwrap();
    click(w, "setup-back");
    assert!(w.debug_bounds("pref-system").is_some());
    let (restored, win) = cx.add_window_view(ShelfWindow::new);
    restored.update_in(win, |v, w, cx| v.open_tour(Entry::Resume, w, cx));
    win.run_until_parked();
    assert!(win.debug_bounds("pref-system").is_some());
    click(win, "setup-all");
    let panel = restored.read_with(win, |v, _| v.onboarding().unwrap());
    click(win, "setup-done");
    panel.update_in(win, |p, w, cx| p.done(w, cx));
    assert!(restored.read_with(win, |v, _| v.onboarding().is_none()));
    assert_eq!(FirstRun::resume(dir), Some(FirstRun::Completed));
}

#[gpui::test]
fn clipboard_permission_is_live_on_exit_back_and_resume(cx: &mut TestAppContext) {
    use clipboard::{Access::*, TestAccess};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    cx.update(|cx| {
        crate::settings::profile::install(dir, "en", cx);
        cx.set_global(TestAccess(Some(AlwaysAllow)));
    });
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |v, w, cx| v.open_tour(Entry::Welcome, w, cx));
    w.run_until_parked();
    for action in [
        "setup-next",
        "setup-next",
        "setup-skip",
        "setup-fra",
        "setup-later",
    ] {
        click(w, action);
    }
    let complete = || {
        let Some(FirstRun::InProgress(saved)) = FirstRun::resume(dir) else {
            panic!("missing progress")
        };
        assert_eq!(saved.step(), Route::Completion);
        assert!(!saved.path.contains(&Route::Permissions));
        assert!(saved.selected.unwrap().contains("fra"));
    };
    complete();
    assert!(w.debug_bounds("setup-done").is_some());
    click(w, "setup-back");
    assert!(w.debug_bounds("setup-download").is_some());

    // A grant can change while away, including while the application is closed.
    for continue_first in [false, true] {
        w.update(|_, cx| cx.set_global(TestAccess(Some(AlwaysDeny))));
        click(w, "setup-later");
        assert!(w.debug_bounds("setup-system").is_some());
        if continue_first {
            click(w, "setup-next");
        }
        assert!(
            matches!(FirstRun::resume(dir),Some(FirstRun::InProgress(p)) if p.path.contains(&Route::Permissions))
        );
        owner.update_in(w, |v, w, cx| {
            v.interrupt_onboarding(w, cx);
            cx.set_global(TestAccess(Some(AlwaysAllow)));
            v.open_tour(Entry::Resume, w, cx);
        });
        w.run_until_parked();
        complete();
        assert!(w.debug_bounds("setup-done").is_some());
        click(w, "setup-back");
        assert!(w.debug_bounds("setup-download").is_some());
    }

    for policy in [Some(Ask), Some(Default), Some(AlwaysDeny)] {
        w.update(|_, cx| cx.set_global(TestAccess(policy)));
        click(w, "setup-later");
        assert!(w.debug_bounds("setup-next").is_some());
        assert_eq!(
            w.debug_bounds("setup-system").is_some(),
            policy == Some(AlwaysDeny)
        );
        click(w, "setup-next");
        w.update(|_, cx| cx.set_global(TestAccess(Some(AlwaysAllow))));
        click(w, "setup-back");
        assert!(w.debug_bounds("setup-download").is_some());
    }

    w.update(|_, cx| cx.set_global(TestAccess(None)));
    click(w, "setup-later");
    complete();
    click(w, "setup-done");
    w.update(|win, cx| {
        assert_eq!(cx.windows().len(), 1);
        assert!(owner.read(cx).onboarding().is_none());
        assert!(owner.read(cx).focus.is_focused(win));
    });
    assert_eq!(FirstRun::resume(dir), Some(FirstRun::Completed));
}
