use super::{
    render::{action, button, card, hint, label, ltr, row, small, toggle},
    *,
};
use crate::{
    i18n::{counted, rtl},
    target,
    transfer::{
        batch_rename::{self, Rule},
        choose_folder,
    },
};
use gpui::{Div, FontWeight, Stateful, div, rgb, rgba};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Input {
    Format,
    Start,
    Find,
    With,
}

#[derive(Clone, Copy, PartialEq)]
enum Detail {
    Counter,
    Preview,
}

pub(super) struct State {
    pub fields: [Editor; 4],
    replace: bool,
    close: bool,
    date: String,
    detail: Option<Detail>,
    preview: Result<Vec<PathBuf>, String>,
    duplicate: bool,
    blocked: Vec<PathBuf>,
    pub busy: bool,
}

pub(crate) fn open_rename(sources: Vec<Source>, window: &Window, cx: &mut Context<ShelfWindow>) {
    let Some(owner) = window.window_handle().downcast::<ShelfWindow>() else {
        return;
    };
    inline(window, cx, move |w, cx| {
        let mut panel = Panel::defaults(cx);
        panel.owner = Some(owner);
        panel.sources = sources;
        let mut state = State {
            fields: [
                tr("rename-default").into(),
                "1".to_owned().into(),
                Editor::default(),
                Editor::default(),
            ],
            date: jiff::Timestamp::now()
                .strftime("%Y-%m-%d %H-%M-%S +0000")
                .to_string(),
            replace: false,
            close: true,
            detail: None,
            preview: Ok(vec![]),
            duplicate: false,
            blocked: vec![],
            busy: false,
        };
        state.refresh(&panel.sources);
        panel.rename = Some(Box::new(state));
        panel.check_access(cx);
        w.focus(&panel.focus, cx);
        panel
    });
}

impl Panel {
    fn check_access(&self, cx: &mut Context<Self>) {
        let sources = self.sources.clone();
        let check = cx.background_spawn(async move { batch_rename::inaccessible(&sources) });
        cx.spawn(async move |this, cx| {
            let blocked = check.await;
            let _ = this.update(cx, |panel, cx| {
                panel.rename.as_mut().unwrap().blocked = blocked;
                cx.notify();
            });
        })
        .detach();
    }

    fn authorize(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(folder) = self.rename.as_ref().unwrap().blocked.first().cloned() else {
            return;
        };
        let choice = choose_folder(w, cx, "rename-access");
        cx.spawn(async move |this, cx| {
            let result = choice.await;
            let _ = this.update(cx, |panel, cx| {
                panel.error = match result {
                    Err(e) => Some(e),
                    Ok(Some(dir)) if dir != folder => Some(tr("rename-wrong-folder")),
                    _ => None,
                };
                panel.check_access(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = self.owner else { return };
        let state = self.rename.as_mut().unwrap();
        if !state.ready(&self.sources) {
            return;
        }
        let Ok(targets) = state.preview.clone() else {
            return;
        };
        let close = state.close;
        state.busy = true;
        self.field = None;
        self.drag = None;
        self.error = None;
        let sources = self.sources.clone();
        let task = cx.background_spawn(async move { batch_rename::run(&sources, &targets) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = owner.update(cx, |view, w, cx| {
                result.apply(view, w, cx);
                if result.errors.is_empty() {
                    view.refresh_title(w, cx);
                    if close {
                        crate::close_panel(w, cx);
                    } else {
                        Self::restore_shelf(view, w, cx);
                    }
                }
                history::checkpoint(view, cx);
                cx.notify();
            });
            if !result.errors.is_empty() {
                let _ = this.update(cx, |p, cx| {
                    p.rename.as_mut().unwrap().busy = false;
                    p.error = Some(result.errors.join("\n"));
                    p.check_access(cx);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }
}

impl State {
    pub fn inputs(&self) -> [Input; 2] {
        if self.replace {
            [Input::Find, Input::With]
        } else {
            [Input::Format, Input::Start]
        }
    }

    pub fn refresh(&mut self, sources: &[Source]) {
        self.duplicate = false;
        let [pattern, counter, find, with] = &self.fields;
        let rule = if self.replace {
            Rule::Replace { find, with }
        } else if let Ok(start) = counter.parse() {
            Rule::Format {
                pattern,
                start,
                date: &self.date,
            }
        } else {
            self.preview = Err(tr("rename-invalid-start"));
            return;
        };
        self.preview = rule.preview(sources);
        self.duplicate = self
            .preview
            .as_ref()
            .is_ok_and(|paths| batch_rename::duplicate(paths));
    }

    fn ready(&self, sources: &[Source]) -> bool {
        !self.busy
            && !self.duplicate
            && self.blocked.is_empty()
            && self
                .preview
                .as_ref()
                .is_ok_and(|targets| sources.iter().zip(targets).any(|(s, t)| s.path != *t))
    }

    pub fn size(&self, error: bool) -> gpui::Size<gpui::Pixels> {
        let mut height: f32 = 320.;
        if error {
            height += 48.;
        }
        if !self.blocked.is_empty() {
            height += 90.;
        }
        height += match self.detail {
            Some(Detail::Counter) => 70.,
            Some(Detail::Preview) => 218.,
            None => 0.,
        };
        size(px(410.), px(height.min(590.)))
    }

    fn option(&self, replace: bool, key: &'static str, cx: &Context<Panel>) -> Stateful<Div> {
        let checked = replace == self.replace;
        target(key)
            .debug_selector(move || key.into())
            .aria_label(tr(key))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(5.))
            .when(rtl(), |s| s.flex_row_reverse())
            .child(
                div()
                    .size(px(16.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if checked {
                        rgba(0x087affff)
                    } else {
                        rgba(0x88888832)
                    })
                    .when(checked, |s| {
                        s.child(div().rounded_full().size(px(5.)).bg(rgb(0xffffff)))
                    }),
            )
            .child(tr(key))
            .on_click(cx.listener(move |panel, _, w, cx| {
                let state = panel.rename.as_mut().unwrap();
                state.replace = replace;
                state.detail = None;
                state.refresh(&panel.sources);
                let first = state.inputs()[0];
                panel.error = None;
                panel.focus_field(Field::Rename(first), w, cx);
            }))
    }

    fn info(&self, detail: Detail, cx: &Context<Panel>) -> Stateful<Div> {
        let key = if detail == Detail::Counter {
            "rename-help"
        } else {
            "rename-preview"
        };
        target(key)
            .debug_selector(move || key.into())
            .aria_label(tr(key))
            .cursor_pointer()
            .size(px(19.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(|s| s.bg(rgba(0x88888822)))
            .child(crate::icon(
                "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M10 11h2v6m-2 0h4M12 7v1",
                15.,
                if self.detail == Some(detail) {
                    crate::BLUE
                } else {
                    0x85858a
                },
            ))
            .on_click(cx.listener(move |panel, _, _, cx| {
                let state = panel.rename.as_mut().unwrap();
                state.detail = (state.detail != Some(detail)).then_some(detail);
                cx.notify();
            }))
    }

    fn table(&self, sources: &[Source], targets: &[PathBuf]) -> Div {
        let columns = |a: String, b: String| {
            row()
                .child(label(a).opacity(0.75))
                .child(label(b).when(!rtl(), |s| s.text_right()))
        };
        card()
            .gap(px(4.))
            .text_size(px(11.5))
            .line_height(px(16.))
            .child(
                columns(tr("rename-current"), tr("rename-new")).font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                div()
                    .id("rename-table")
                    .debug_selector(|| "rename-table".into())
                    .max_h(px(158.))
                    .overflow_y_scroll()
                    .children(sources.iter().zip(targets).map(|(s, t)| {
                        columns(filename(&s.path), filename(t))
                            .py(px(4.))
                            .border_t_1()
                            .border_color(rgba(0x88888838))
                    })),
            )
    }

    pub fn render(&self, panel: &Panel, content: Div, dark: bool, cx: &Context<Panel>) -> Div {
        let enabled = self.ready(&panel.sources);
        let submit = button("rename-start", "arc-continue", true)
            .when(!enabled, |b| b.opacity(0.45).cursor_default())
            .when(enabled, |b| {
                b.on_click(cx.listener(|p, _, w, cx| p.start_rename(w, cx)))
            });
        let content = content.child(panel.action_header("rename-title", submit, dark, cx));
        if self.busy {
            return content.child(small(tr("rename-busy")));
        }
        let mut body = div().flex().flex_col().gap(px(10.));
        if let Some(dir) = self.blocked.first() {
            body = body.child(
                card()
                    .child(
                        row()
                            .child(label(counted("rename-folders", self.blocked.len())))
                            .child(action("rename-access", false, cx, |p, w, cx| {
                                p.authorize(w, cx)
                            })),
                    )
                    .child(
                        small(dir.display().to_string())
                            .truncate()
                            .text_ellipsis_middle(),
                    ),
            );
        }
        let line = || row().h(px(41.)).border_t_1().border_color(rgba(0x88888824));
        let mut form = card().gap(px(0.)).py(px(0.)).child(
            row()
                .h(px(39.))
                .gap(px(14.))
                .child(label(tr("rename-option")))
                .child(self.option(false, "rename-custom", cx))
                .child(self.option(true, "rename-replace", cx)),
        );
        let field = |key, input| panel.input(key, Field::Rename(input), cx);
        if self.replace {
            form = form
                .child(
                    line()
                        .child(tr("rename-find"))
                        .child(field("rename-find", Input::Find)),
                )
                .child(
                    line()
                        .child(tr("rename-with"))
                        .child(field("rename-with", Input::With)),
                );
        } else {
            form = form
                .child(
                    line()
                        .child(tr("rename-format"))
                        .child(field("rename-format", Input::Format)),
                )
                .child(
                    line()
                        .child(label(tr("rename-start-at")))
                        .child(
                            div()
                                .flex()
                                .w(px(85.))
                                .child(field("rename-number", Input::Start)),
                        )
                        .child(self.info(Detail::Counter, cx)),
                );
        }
        let mut sample = line().child(tr("rename-preview"));
        match &self.preview {
            Ok(targets) => {
                let first = targets.first().map(|t| filename(t)).unwrap_or_default();
                sample = sample
                    .child(
                        label(first)
                            .truncate()
                            .text_ellipsis_middle()
                            .opacity(0.65)
                            .when(!rtl(), |s| s.text_right()),
                    )
                    .child(self.info(Detail::Preview, cx));
            }
            Err(e) => sample = sample.child(label(e).text_size(px(11.5)).text_color(rgb(0xd24739))),
        }
        body = body.child(form.child(sample));
        match self.detail {
            Some(Detail::Counter) => body = body.child(card().child(hint(tr("rename-example")))),
            Some(Detail::Preview) => {
                if let Ok(targets) = &self.preview {
                    body = body.child(self.table(&panel.sources, targets));
                }
            }
            None => {}
        }
        if self.duplicate {
            body = body.child(
                small(tr("rename-conflict"))
                    .px(px(10.))
                    .text_color(rgb(0xd24739)),
            );
        } else if !self.replace {
            body = body.child(div().px(px(10.)).child(hint(tr("rename-variables"))));
        }
        if let Some(error) = &panel.error {
            body = body.child(small(error).text_color(rgb(0xd24739)));
        }
        content
            .child(
                div()
                    .id("rename-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&panel.scroll)
                    .child(body),
            )
            .child(
                card().child(toggle("rename-close", self.close, cx, |panel, cx| {
                    let state = panel.rename.as_mut().unwrap();
                    state.close = !state.close;
                    cx.notify();
                })),
            )
    }
}

fn filename(path: &Path) -> String {
    ltr(path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned())
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use std::fs;

    fn click(w: &mut gpui::VisualTestContext, key: &'static str) {
        let bounds = w
            .debug_bounds(key)
            .unwrap_or_else(|| panic!("missing {key}"));
        w.simulate_click(bounds.center(), Default::default());
        w.run_until_parked();
    }

    fn open<'a>(
        paths: &[PathBuf],
        cx: &'a mut gpui::TestAppContext,
    ) -> (gpui::Entity<ShelfWindow>, &'a mut gpui::VisualTestContext) {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|window, cx| {
            owner.update(cx, |s, cx| {
                s.shelf.add(paths);
                s.shelf.apply_scan(s.shelf.scan()());
                s.perform(crate::ShelfAction::RenameFiles, window, cx);
            })
        });
        w.run_until_parked();
        w.simulate_resize(size(px(410.), px(320.)));
        (owner, w)
    }

    #[gpui::test]
    fn rename_in_place_previews_names_and_preserves_shelf(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["photo.jpg", "file.txt"].map(|p| dir.path().join(p));
        for file in &paths {
            fs::write(file, "data").unwrap();
        }
        let (owner, w) = open(&paths, cx);
        let panel = owner.read_with(w, |v, _| v.action_panel.clone().unwrap());
        click(w, "rename-help");
        assert!(panel.read_with(w, |p, _| p.rename.as_ref().unwrap().detail
            == Some(Detail::Counter)));
        click(w, "rename-help");
        click(w, "rename-number");
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        w.simulate_keystrokes(&format!("{primary}-a 5"));
        click(w, "rename-preview");
        w.simulate_resize(size(px(410.), px(538.)));
        w.run_until_parked();
        assert!(w.debug_bounds("rename-table").is_some());
        let targets = panel.read_with(w, |p, _| {
            p.rename.as_ref().unwrap().preview.clone().unwrap()
        });
        assert!(targets[0].ends_with("new_5.jpg") || targets[0].ends_with("neu_5.jpg"));
        assert!(targets[1].ends_with("new_6.txt") || targets[1].ends_with("neu_6.txt"));
        click(w, "rename-close");
        assert!(!panel.read_with(w, |p, _| p.rename.as_ref().unwrap().close));
        click(w, "arc-continue");
        owner.read_with(w, |v, _| {
            assert!(v.action_panel.is_none());
            assert_eq!(v.shelf.items[0].path, targets[0]);
            assert_eq!(v.shelf.items[1].path, targets[1]);
            assert_eq!(v.move_requests, 0);
        });
        assert!(targets.iter().all(|p| p.exists()));
    }

    #[gpui::test]
    fn rename_close_only_after_success(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["one.txt", "two.txt"].map(|p| dir.path().join(p));
        for file in &paths {
            fs::write(file, "data").unwrap();
        }
        let (owner, w) = open(&paths, cx);
        click(w, "rename-format");
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        w.simulate_keystrokes(&format!("{primary}-a x"));
        click(w, "arc-continue");
        assert!(paths.iter().all(|p| p.exists()));
        assert!(owner.read_with(w, |v, cx| {
            v.action_panel
                .as_ref()
                .unwrap()
                .read(cx)
                .rename
                .as_ref()
                .unwrap()
                .duplicate
        }));
        click(w, "rename-replace");
        w.simulate_keystrokes("o n e tab n e w");
        click(w, "arc-continue");
        assert!(!paths[0].exists() && paths[1].exists());
        assert!(dir.path().join("new.txt").exists());
        cx.update(|c| assert!(c.windows().is_empty()));
    }

    #[gpui::test]
    fn rename_replace_errors_stay_open_and_back_is_safe(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["apple.txt", "banana.txt"].map(|p| dir.path().join(p));
        for file in &paths {
            fs::write(file, "data").unwrap();
        }
        fs::write(dir.path().join("pear.txt"), "keep").unwrap();
        let (owner, w) = open(&paths, cx);
        let panel = owner.read_with(w, |v, _| v.action_panel.clone().unwrap());
        click(w, "rename-replace");
        w.simulate_keystrokes("a p p l e tab p e a r");
        assert_eq!(
            panel.read_with(w, |p, _| p
                .rename
                .as_ref()
                .unwrap()
                .preview
                .as_ref()
                .unwrap()[0]
                .clone()),
            dir.path().join("pear.txt")
        );
        click(w, "arc-continue");
        assert!(panel.read_with(w, |p, _| p.error.is_some() && !p.busy()));
        click(w, "arc-return");
        assert!(owner.read_with(w, |s, _| s.action_panel.is_none()));
        assert!(paths.iter().all(|p| p.exists()));
        assert_eq!(
            fs::read_to_string(dir.path().join("pear.txt")).unwrap(),
            "keep"
        );
    }
}
