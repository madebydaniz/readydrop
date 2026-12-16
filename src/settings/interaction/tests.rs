use super::*;
use gpui::TestAppContext;
#[test]
fn preferences_upgrade_and_menu_defaults_round_trip() {
    let mut prefs: Activation =
        serde_json::from_str(r#"{"shake":false,"interaction":{"align":true}}"#).unwrap();
    assert!(!prefs.shake);
    assert!(prefs.interaction.align && prefs.interaction.smart_names);
    assert!(!prefs.interaction.in_submenu("paste"));
    assert!(prefs.interaction.in_submenu("copy-paths"));
    assert!(prefs.interaction.in_submenu("menu-text"));
    assert!(prefs.interaction.in_submenu("arc-create"));
    assert!(prefs.interaction.in_submenu("menu-rename-files"));
    assert!(prefs.interaction.in_submenu("menu-info"));
    assert!(prefs.interaction.in_submenu("menu-trash"));
    assert!(!prefs.interaction.in_submenu("reveal"));
    assert!(!prefs.interaction.in_submenu("quick-look"));
    prefs.interaction.submenu.insert("paste".into(), true);
    prefs.interaction.sort = Sort::Largest;
    prefs.language = "de".into();
    let other: Activation = serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
    assert_eq!(other, prefs);
    assert!(other.interaction.in_submenu("paste"));
}

#[gpui::test]
fn live_defaults_update_open_shelves_except_manual_choices(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        crate::app::recovery::install(cx, dir.path().join("history.json"));
        cx.set_global(Activation::default());
        crate::open_shelf(cx);
        crate::open_shelf(cx);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let handles = cx.windows();
        let a = handles[0].downcast::<ShelfWindow>().unwrap();
        let b = handles[1].downcast::<ShelfWindow>().unwrap();
        a.update(cx, |v, w, cx| {
            v.collect(&[dir.path().join("z"), dir.path().join("a")], w, cx);
        })
        .unwrap();
        b.update(cx, |v, w, cx| {
            v.perform(crate::ShelfAction::Sort(Sort::Largest), w, cx);
            v.apply_settings(
                Settings {
                    name: "Mine".to_owned(),
                    color: 2,
                    own_space: true,
                    ..Default::default()
                },
                w,
                cx,
            );
        })
        .unwrap();
        Activation::edit(cx, |p| {
            p.interaction.sort = Sort::Name;
            p.interaction.auto_color = true;
            p.interaction.own_space = true;
            p.interaction.smart_names = false;
        });
        let shelf = a.read(cx).unwrap();
        assert_eq!(shelf.shelf.items[0].name(), "a");
        assert!(shelf.settings.own_space);
        assert!(![0, 2].contains(&shelf.settings.color));
        assert_eq!(b.read(cx).unwrap().shelf.sort, Sort::Largest);
        Activation::edit(cx, |p| p.interaction = Interaction::default());
        let shelf = a.read(cx).unwrap();
        assert_eq!(shelf.shelf.items[0].name(), "z");
        assert_eq!(shelf.settings.color, 0);
        assert!(!shelf.settings.own_space);
        let custom = b.read(cx).unwrap();
        assert_eq!(custom.title, "Mine");
        assert_eq!(custom.shelf.sort, Sort::Largest);
        assert_eq!(custom.settings.color, 2);
        assert!(custom.settings.own_space);
    });
}

#[gpui::test]
#[ignore = "Changes the process language. Run serially."]
fn language_changes_update_open_and_recent_shelves(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        crate::app::recovery::install(cx, dir.path().join("history.json"));
        cx.set_global(Activation::default());
        crate::open_shelf(cx);
        crate::open_shelf(cx);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        for (i, handle) in cx.windows().into_iter().enumerate() {
            handle
                .downcast::<ShelfWindow>()
                .unwrap()
                .update(cx, |shelf, window, cx| {
                    shelf.collect(&[dir.path().join(i.to_string())], window, cx);
                    if i == 0 {
                        window.remove_window();
                    }
                })
                .unwrap();
        }
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let handle = cx.windows()[0].downcast::<ShelfWindow>().unwrap();
        for (tag, label) in [("de", "Allgemein"), ("ar", "عام"), ("en", "General")] {
            Activation::edit(cx, |p| p.language = tag.into());
            assert_eq!(crate::i18n::tr("general"), label);
            assert_eq!(crate::i18n::rtl(), tag == "ar");
            let title = crate::i18n::counted("file-count", 1);
            assert_eq!(handle.read(cx).unwrap().title, title);
            assert_eq!(crate::app::recovery::entries(cx)[0].title, title);
        }
    });
}

#[gpui::test]
fn defaults_do_not_replace_restored_sort_color_space_or_manual_title(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        crate::app::recovery::install(cx, dir.path().join("history.json"));
        cx.set_global(Activation {
            interaction: Interaction {
                sort: Sort::Name,
                auto_color: true,
                own_space: true,
                ..Default::default()
            },
            ..Default::default()
        });
        crate::open_shelf(cx);
        crate::open_shelf(cx);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let handles = cx.windows();
        let a = handles[0].downcast::<ShelfWindow>().unwrap();
        let b = handles[1].downcast::<ShelfWindow>().unwrap();
        assert_ne!(
            a.read(cx).unwrap().settings.color,
            b.read(cx).unwrap().settings.color
        );
        assert!(a.read(cx).unwrap().settings.own_space);
        assert_eq!(a.read(cx).unwrap().shelf.sort, Sort::Name);
        a.update(cx, |v, window, cx| {
            v.collect(&[dir.path().join("offline")], window, cx);
            v.apply_settings(
                Settings {
                    name: "Mine".to_owned(),
                    ..Default::default()
                },
                window,
                cx,
            );
            window.remove_window();
        })
        .unwrap();
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let prefs = &mut cx.global_mut::<Activation>().interaction;
        prefs.sort = Sort::Largest;
        crate::app::recovery::reopen(0, cx);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        Activation::edit(cx, |p| p.interaction.smart_names = false);
        let restored = cx
            .windows()
            .into_iter()
            .find_map(|h| {
                let v = h.downcast::<ShelfWindow>()?.read(cx).ok()?;
                (!v.shelf.items.is_empty()).then_some(v)
            })
            .unwrap();
        assert_eq!(restored.title, "Mine");
        assert_eq!(restored.shelf.sort, Sort::Name);
        assert_eq!(restored.settings.color, 0);
        assert!(!restored.settings.own_space);
    });
}
