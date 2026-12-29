use super::*;
use crate::{app::recovery, flow::ui::preferences::Group, shelf::file_size, ui};
use std::path::Path;

fn usage(path: &Path) -> Option<u64> {
    let stat = match path.symlink_metadata() {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(0),
        Err(_) => return None,
    };
    if stat.is_file() {
        return Some(stat.len());
    }
    if !stat.is_dir() {
        return Some(0);
    }
    std::fs::read_dir(path)
        .ok()?
        .map(|e| usage(&e.ok()?.path()))
        .sum()
}

impl Preferences {
    pub(super) fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        {
            self.hint = None;
            if page == Page::General {
                self.login = macos::login::enabled();
            }
        }
        let manage = page == Page::Storage;
        self.page = if manage { Page::General } else { page };
        self.sheet = manage.then_some(Sheet::Data);
        self.archives =
            (page == Page::Archives).then(|| cx.new(crate::archive::ui::Panel::defaults));
        let group = match page {
            Page::Pictures => Some(Group::Images),
            Page::Documents => Some(Group::Pdf),
            Page::Markdown => Some(Group::Documents),
            Page::Privacy => Some(Group::Privacy),
            Page::Ocr => Some(Group::Ocr),
            Page::Video => Some(Group::Video),
            _ => None,
        };
        self.tools = group.map(|group| cx.new(|cx| Tools::settings(group, cx)));
        if manage {
            self.measure(cx)
        }
        cx.notify();
    }

    pub(super) fn general(&self, dark: bool, cx: &Context<Self>) -> Div {
        use crate::ui::components::preferences::{ClipboardContext, clipboard_access};
        let setup = pill("initial-setup", "setup-open").on_click(|_, _, cx| {
            cx.defer(|cx| crate::app::replay(crate::onboarding::Entry::Setup, cx));
        });
        let manage = pill("manage", "manage").on_click(cx.listener(|this, _, _, cx| {
            this.navigate(Page::Storage, cx);
        }));
        div().child(self.general_controls(dark, cx)).child(
            group(dark)
                .child(setting(ui::SLIDERS, "app-data", None, manage))
                .child(divider())
                .child(setting(ui::SLIDERS, "setup-ocr", None, setup))
                .when_some(crate::platform::clipboard::access(cx), |rows, access| {
                    rows.child(divider())
                        .child(clipboard_access(access, ClipboardContext::General))
                }),
        )
    }

    pub(super) fn updates(&self, dark: bool, cx: &Context<Self>) -> Div {
        use crate::updates::{self, Client, Stage};
        let Some(client) = cx.try_global::<Client>() else {
            return div();
        };
        let state = client.stage;
        let mut rows = group(dark);
        let mut status = tr(if client.unconfirmed {
            "upd-unconfirmed"
        } else {
            state.label()
        });
        if !client.candidate.is_empty()
            && matches!(
                state,
                Stage::Available | Stage::Downloading | Stage::Waiting | Stage::Installing
            )
        {
            status.push_str(&format!(" · {}", client.candidate));
        }
        let status = div()
            .py(px(8.))
            .debug_selector(|| "update-padding".into())
            .child(form::small(status).debug_selector(|| "update-status".into()));
        let mut controls = row()
            .flex_wrap()
            .gap(px(6.))
            .pb(px(10.))
            .debug_selector(|| "update-controls".into());
        #[cfg(windows)]
        if state == Stage::Store {
            controls = controls.child(pill("store-updates", "upd-store-open").on_click(
                cx.listener(|_, _, _, cx| cx.open_url("ms-windows-store://downloadsandupdates")),
            ));
        }
        let direct = state != Stage::Unavailable;
        #[cfg(windows)]
        let direct = direct && state != Stage::Store;
        if direct {
            let enabled = cx.global::<Profile>().options.check_updates;
            let toggle = form::switch("upd-auto", enabled, form::SwitchStyle::Preference).on_click(
                cx.listener(move |_, _, _, cx| {
                    Profile::edit(cx, |p| p.check_updates = !enabled);
                    updates::auto_changed(cx);
                }),
            );
            rows = rows
                .child(setting(
                    ui::SLIDERS,
                    "upd-auto",
                    Some("upd-auto-note"),
                    toggle,
                ))
                .child(divider());
            if state.can_check() {
                let label = if state == Stage::Failed {
                    "upd-retry"
                } else {
                    "upd-check"
                };
                controls = controls.child(
                    pill("check-update", label)
                        .on_click(cx.listener(|_, _, _, cx| updates::check(cx))),
                );
            }
            #[cfg(target_os = "linux")]
            if let Some(label) = match state {
                Stage::Manual | Stage::Failed => Some("upd-copy"),
                Stage::Available => Some("upd-download"),
                Stage::Downloaded => Some("upd-apply"),
                Stage::Restart | Stage::RestartFailed => Some("upd-restart-now"),
                _ => None,
            } {
                controls = controls.child(
                    pill("package-action", label)
                        .on_click(cx.listener(|_, _, _, cx| updates::linux_action(cx))),
                );
            }
            if let Some(info) = updates::release() {
                controls = controls.child(
                    pill("release-notes", "upd-notes")
                        .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&info.notes))),
                );
            }
        }
        form::stack().child(form::label(tr("upd-title"))).child(
            rows.child(status)
                .when(state != Stage::Unavailable, |rows| rows.child(controls)),
        )
    }

    pub(super) fn appearance(&self, dark: bool, cx: &Context<Self>) -> Div {
        let selected = cx
            .try_global::<Profile>()
            .map_or(Theme::System, |p| p.options.theme);
        let theme = self
            .pickers
            .select("pref-theme", selected, THEMES, |theme, cx| {
                Profile::edit(cx, |p| p.theme = theme)
            });
        form::stack()
            .child(form::label(tr("pref-appearance")))
            .child(group(dark).child(setting(ui::SLIDERS, "pref-theme", None, theme)))
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn general_controls(&self, dark: bool, cx: &Context<Self>) -> Div {
        let picker = self
            .pickers
            .select("language", app_language(cx).0, LANGUAGES, set_language);
        group(dark).child(setting(ui::SLIDERS, "language", None, picker))
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn interactions(&self, dark: bool, cx: &Context<Self>) -> Div {
        let picker = self.pickers.select(
            "pref-sort",
            cx.global::<Profile>().options.sort,
            &crate::Sort::OPTIONS,
            |v, cx| Profile::edit(cx, |p| p.sort = v),
        );
        let sort = setting(ui::SLIDERS, "pref-sort", None, picker);
        #[cfg(not(target_os = "linux"))]
        return group(dark).child(sort);
        #[cfg(target_os = "linux")]
        {
            use crate::settings::click;
            let prefs = &cx.global::<Profile>().options;
            let file = self
                .pickers
                .select("file-click", prefs.file_click, click::FILE, |v, cx| {
                    Profile::edit(cx, |p| p.file_click = v)
                });
            let edge = self.pickers.select(
                "border-click",
                prefs.border_click,
                click::BORDER,
                |v, cx| Profile::edit(cx, |p| p.border_click = v),
            );
            let aside = form::switch(
                "move-aside",
                prefs.move_aside,
                form::SwitchStyle::Preference,
            )
            .on_click(cx.listener(|_, _, _, cx| {
                Profile::edit(cx, |p| p.move_aside = !p.move_aside);
                cx.notify();
            }));
            div()
                .child(
                    group(dark)
                        .child(setting(ui::SLIDERS, "file-click", None, file))
                        .child(divider().child(setting(ui::STACK, "border-click", None, edge))),
                )
                .child(group(dark).child(sort).child(divider().child(setting(
                    ui::STACK,
                    "move-aside",
                    None,
                    aside,
                ))))
        }
    }

    pub(super) fn measure(&mut self, cx: &mut Context<Self>) {
        self.measurement += 1;
        let generation = self.measurement;
        self.usage = None;
        let Some(dir) = cx.try_global::<Profile>().map(|p| p.dir.clone()) else {
            return;
        };
        let work = cx.background_spawn(async move {
            let [history, clipboard, results] =
                ["history.json", "Content", "Results"].map(|p| usage(&dir.join(p)));
            let models = dir.join("OCR/models-v1");
            let installed = match models.read_dir() {
                Ok(entries) => entries
                    .map(|e| {
                        let p = e.ok()?.path();
                        if p.extension().is_some_and(|s| s == "traineddata") {
                            usage(&p)
                        } else {
                            Some(0)
                        }
                    })
                    .sum(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(0),
                Err(_) => None,
            };
            [history, clipboard, results, installed]
        });
        cx.spawn(async move |weak, cx| {
            let sizes = work.await;
            let _ = weak.update(cx, |v, cx| {
                if v.accept_measurement(generation, sizes) {
                    cx.notify()
                }
            });
        })
        .detach();
    }

    fn accept_measurement(&mut self, generation: u64, sizes: [Option<u64>; 4]) -> bool {
        if self.measurement != generation {
            return false;
        }
        self.usage = Some(sizes);
        true
    }

    pub(super) fn storage(&self, dark: bool, cx: &Context<Self>) -> Div {
        let mut rows = group(dark);
        for (i, key) in [
            "recent-shelves",
            "pref-content",
            "pref-results",
            "pref-models",
        ]
        .into_iter()
        .enumerate()
        {
            let bytes = self.usage.map_or_else(
                || "…".into(),
                |s| s[i].map_or_else(|| "—".into(), file_size),
            );
            if i > 0 {
                rows = rows.child(divider())
            }
            rows = rows.child(form::field_row(key).child(form::small(bytes)));
        }
        let buttons = row()
            .gap(px(6.))
            .flex_wrap()
            .when_some(recovery::file(cx), |s, path| {
                let path = path.to_owned();
                s.child(pill("show-data", crate::platform::REVEAL_LABEL).on_click(
                    move |_, _, cx| {
                        if path.exists() {
                            cx.reveal_path(&path)
                        } else if let Some(dir) = path.parent() {
                            cx.open_with_system(dir)
                        }
                    },
                ))
            })
            .when(recovery::recent(cx).next().is_some(), |s| {
                s.child(pill("clear-data", "clear-history").on_click(cx.listener(
                    |_, _, window, cx| {
                        let answer = crate::ui::components::prompt::ask(
                            window,
                            gpui::PromptLevel::Warning,
                            &tr("clear-history"),
                            Some(&tr("clear-help")),
                            &[tr("cancel").as_str(), tr("clear-history").as_str()],
                            cx,
                        );
                        cx.spawn(async move |weak, cx| {
                            if matches!(answer.await, Ok(1)) {
                                let _ = weak.update(cx, |_, cx| recovery::clear(cx));
                            }
                        })
                        .detach()
                    },
                )))
            })
            .child(
                pill("manage-models", "pref-ocr").on_click(cx.listener(|v, _, _, cx| {
                    v.sheet = None;
                    v.navigate(Page::Ocr, cx)
                })),
            );
        form::stack()
            .child(rows)
            .child(form::small(tr("pref-storage-note")))
            .child(form::small(tr("clear-help")))
            .child(buttons)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(all(target_os = "linux", debug_assertions))]
    #[gpui::test]
    fn about_does_not_activate_the_language_picker_behind_it(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| crate::settings::profile::install(dir.path(), "en", cx));
        let (settings, w) = cx.add_window_view(Preferences::new);
        w.simulate_resize(size(px(700.), px(600.)));
        w.run_until_parked();
        assert!(w.debug_bounds("language").is_some());
        settings.update(w, Preferences::show_about);
        w.run_until_parked();
        for key in ["tab", "shift-tab"] {
            for _ in 0..16 {
                w.simulate_keystrokes(key);
                w.update(|win, cx| {
                    assert!(settings.read(cx).sheet_focus.contains_focused(win, cx))
                });
            }
        }
        w.update(|win, cx| win.focus(&settings.read(cx).sheet_focus.clone(), cx));
        w.simulate_keystrokes("tab");
        crate::ui::components::form::activate_key(w, "enter");
        w.run_until_parked();
        assert!(
            w.debug_bounds("language").is_some(),
            "About activated the covered language picker"
        );
    }

    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn language_picker_is_compact_and_tracks_settings(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            crate::settings::profile::install(dir.path(), "de", cx);
            set_language("en", cx);
        });
        let (settings, w) = cx.add_window_view(Preferences::new);
        w.simulate_resize(size(px(700.), px(600.)));
        settings.update(w, |this, cx| this.navigate(Page::General, cx));
        w.run_until_parked();
        let bounds = w.debug_bounds("language").expect("single language picker");
        assert!(bounds.size.width < px(230.) && bounds.size.height <= px(44.));
        for tag in ["de", "zh-TW", ""] {
            w.update(|_, cx| set_language(tag, cx));
            w.run_until_parked();
            w.update(|_, cx| assert_eq!(app_language(cx).0, tag));
            assert!(w.debug_bounds("language").unwrap().size.height <= px(44.));
        }
    }

    #[gpui::test]
    fn manage_opens_languages_on_first_frame_and_reuses_the_settings_window(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            crate::flow::ui::install(cx, dir.path().join("flows.json"));
            crate::flow::ui::install_models(cx, dir.path(), true, "en");
            open_ocr(cx)
        });
        cx.run_until_parked();
        let window = cx.update(|cx| {
            cx.windows()
                .into_iter()
                .find_map(|h| h.downcast::<Preferences>())
                .unwrap()
        });
        window
            .update(cx, |v, _, cx| {
                assert!(v.page == Page::Ocr && v.tools.is_some());
                v.navigate(Page::Pictures, cx);
            })
            .unwrap();
        cx.update(open_ocr);
        cx.run_until_parked();
        window
            .update(cx, |v, _, cx| {
                assert!(v.page == Page::Ocr && v.tools.is_some());
                assert_eq!(cx.windows().len(), 1);
            })
            .unwrap();
    }

    fn startup(cx: &mut gpui::TestAppContext, dir: &Path) {
        cx.update(|cx| {
            #[cfg(target_os = "macos")]
            cx.set_global(Activation::default());
            crate::app::install_profile(dir, "en", cx);
        });
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn updates_space_status_and_persist_the_live_toggle(cx: &mut gpui::TestAppContext) {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("appearance.json");
        std::fs::write(&path, r#"{"theme":"Dark"}"#).unwrap();
        startup(cx, d.path());
        cx.update(|cx| {
            crate::updates::install(cx);
            cx.global_mut::<crate::updates::Client>().stage = crate::updates::Stage::Current;
            assert!(!cx.global::<Profile>().options.check_updates);
        });
        let (preferences, panel) = cx.add_window_view(Preferences::new);
        panel.simulate_resize(size(px(700.), px(600.)));
        panel.update(|_, cx| {
            preferences.update(cx, |v, cx| {
                v.navigate(Page::General, cx);
                cx.notify();
            })
        });
        panel.run_until_parked();
        let pad = panel.debug_bounds("update-padding").unwrap();
        let status = panel.debug_bounds("update-status").unwrap();
        let actions = panel.debug_bounds("update-controls").unwrap();
        assert_eq!(status.top() - pad.top(), px(8.));
        assert_eq!(actions.top() - status.bottom(), px(8.));
        let button = panel.debug_bounds("upd-auto").unwrap().center();
        for expected in [true, false] {
            panel.simulate_click(button, Default::default());
            assert_eq!(
                panel.read_global::<Profile, _>(|p, _| p.options.check_updates),
                expected
            );
            let saved: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(saved["check_updates"], expected);
            assert_eq!(saved["theme"], "Dark");
        }
    }

    #[gpui::test]
    fn storage_reveal_matches_the_desktop(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        startup(cx, dir.path());
        let (preferences, panel) = cx.add_window_view(Preferences::new);
        panel.simulate_resize(size(px(700.), px(600.)));
        panel.update(|_, cx| {
            preferences.update(cx, |v, cx| v.navigate(Page::Storage, cx));
        });
        panel.run_until_parked();
        assert_eq!(
            panel.debug_bounds("reveal").is_some(),
            cfg!(target_os = "macos")
        );
        assert_eq!(
            panel.debug_bounds("video-reveal").is_some(),
            !cfg!(target_os = "macos")
        );
    }

    #[gpui::test]
    fn clear_history_remeasures_open_storage_after_commit(cx: &mut gpui::TestAppContext) {
        let d = tempfile::tempdir().unwrap();
        let db = d.path().join("history.json");
        let row = serde_json::json!({"id":uuid::Uuid::new_v4(),"title":"Recent","open":false,
          "paths":[d.path().join("file")],"folders":[],"settings":{},"closed_at":10,"sort":"Added","grid":false});
        std::fs::write(&db, serde_json::json!([row]).to_string()).unwrap();
        startup(cx, d.path());
        let w = cx.add_window(Preferences::new);
        w.update(cx, |v, _, cx| v.navigate(Page::Storage, cx))
            .unwrap();
        cx.run_until_parked();
        w.update(cx, |v, _, cx| {
            assert_eq!(recovery::recent(cx).count(), 1);
            assert!(v.usage.unwrap()[0].unwrap() > 2);
            recovery::clear(cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(std::fs::read(&db).unwrap(), b"[]");
        w.update(cx, |v, _, _| {
            assert!(v.page == Page::General && matches!(v.sheet, Some(Sheet::Data)));
            assert!(!v.accept_measurement(v.measurement - 1, [Some(999); 4]));
            assert_eq!(v.usage.unwrap()[0], Some(2));
        })
        .unwrap();
    }

    #[gpui::test]
    fn general_appearance_keeps_saved_theme_and_updates_open_windows(
        cx: &mut gpui::TestAppContext,
    ) {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("appearance.json");
        std::fs::write(&path, r#"{"theme":"Dark"}"#).unwrap();
        startup(cx, d.path());
        let w = cx.add_window(Preferences::new);
        let shelf = cx.add_window(crate::ShelfWindow::new);
        w.update(cx, |v, w, cx| {
            v.navigate(Page::General, cx);
            assert!(crate::ui::theme::dark(w));
        })
        .unwrap();
        cx.run_until_parked();
        let before = shelf
            .update(cx, |_, w, _| {
                assert!(crate::ui::theme::dark(w));
                w.bounds()
            })
            .unwrap();
        cx.update(|cx| Profile::edit(cx, |o| o.theme = Theme::Light));
        cx.run_until_parked();
        w.update(cx, |v, w, _| {
            assert!(v.page == Page::General && !crate::ui::theme::dark(w))
        })
        .unwrap();
        shelf
            .update(cx, |_, w, _| {
                assert!(!crate::ui::theme::dark(w));
                assert_eq!(before, w.bounds());
            })
            .unwrap();
        assert!(std::fs::read_to_string(path).unwrap().contains("Light"));
        cx.update(|cx| Profile::edit(cx, |o| o.theme = Theme::System));
    }
}
