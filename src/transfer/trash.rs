use crate::ui::components::form::{self, ButtonStyle, button, card, label, ltr, small};
use crate::{ShelfWindow, i18n::tr, shelf::Source};
use crate::{app::recovery, transfer::recycling};
use gpui::{App, Context, FocusHandle, Window, WindowHandle, prelude::*, px, size};
use gpui::{Div, FontWeight, div};

enum Sheet {
    ConfirmTrash,
    Trashing,
    Failed(Vec<String>),
}

struct Panel {
    owner: WindowHandle<ShelfWindow>,
    focus: FocusHandle,
    sources: Vec<Source>,
    phase: Sheet,
    scroll: gpui::ScrollHandle,
    task: Option<gpui::Task<()>>,
}

pub(crate) fn open(sources: Vec<Source>, window: &Window, cx: &mut Context<ShelfWindow>) {
    let Some(owner) = window.window_handle().downcast::<ShelfWindow>() else {
        return;
    };
    ShelfWindow::inline(window, cx, Panel::size, move |w, cx| {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        Panel {
            owner,
            focus,
            sources,
            phase: Sheet::ConfirmTrash,
            scroll: Default::default(),
            task: None,
        }
    })
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = form::dark(w);
        let content = form::inline(&self.focus, dark).on_key_down(cx.listener(
            |p, event: &gpui::KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape" {
                    p.close(w, cx);
                } else if event.keystroke.key == "tab" {
                    form::tab(event.keystroke.modifiers.shift, w, cx);
                }
            },
        ));
        self.phase.render(self, content, dark, cx)
    }
}
impl Panel {
    fn size(&self, _: &App) -> gpui::Size<gpui::Pixels> {
        self.phase.size(self.sources.len())
    }
    fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.phase, Sheet::Trashing)
            && let Some(shelf) = w.root::<ShelfWindow>().flatten()
        {
            shelf.update(cx, |v, cx| v.restore_shelf(w, cx));
        }
    }
    fn confirm_trash(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let owner = self.owner;
        if !matches!(self.phase, Sheet::ConfirmTrash) {
            return;
        }
        // Don't let a bookmark scan rebind a moved item to its Trash path mid-operation.
        let Some(shelf) = w.root::<ShelfWindow>().flatten() else {
            return;
        };
        shelf.update(cx, |view, _| view.scan_task = None);
        let Some(work_guard) = crate::updates::work(cx) else {
            return;
        };
        self.phase = Sheet::Trashing;
        let sources = self.sources.clone();
        let task = cx.background_spawn(async move {
            let result = recycling::run(&sources);
            (result, work_guard)
        });
        self.task = Some(cx.spawn_in(w, async move |this, cx| {
            let (result, _work) = task.await;
            let _ = owner.update(cx, |view, window, cx| {
                result.apply(&mut view.shelf);
                if view.shelf.items.is_empty() {
                    view.expanded = false;
                } else {
                    view.watch_files(window, cx);
                }
                view.refresh_title(window, cx);
                recovery::checkpoint(view, cx);
                if result.errors.is_empty() {
                    view.restore_shelf(window, cx);
                }
                cx.notify();
            });
            if !result.errors.is_empty() {
                let _ = this.update(cx, |panel, cx| {
                    panel.phase = Sheet::Failed(result.errors);
                    panel.scroll.set_offset(Default::default());
                    cx.notify();
                });
            }
        }));
        cx.notify();
    }
}

impl Sheet {
    pub fn size(&self, count: usize) -> gpui::Size<gpui::Pixels> {
        let height = match self {
            Self::ConfirmTrash | Self::Trashing => 146. + 68. * count.min(3) as f32,
            Self::Failed(_) => 250.,
        };
        size(px(410.), px(height))
    }

    pub fn render(&self, panel: &Panel, content: Div, dark: bool, cx: &Context<Panel>) -> Div {
        if matches!(self, Self::Trashing) {
            return content.child(form::loading("trash-busy"));
        }
        let submit = if matches!(self, Self::ConfirmTrash) {
            button("confirm-trash", "trash-confirm", ButtonStyle::Destructive)
                .on_click(cx.listener(|p, _, w, cx| p.confirm_trash(w, cx)))
        } else {
            button("files-done", "done", ButtonStyle::Primary)
                .on_click(cx.listener(|p, _, w, cx| p.close(w, cx)))
        };
        let mut list = div()
            .id("batch-items")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&panel.scroll);
        match self {
            Self::Failed(errors) => {
                list = list.child(form::validation(tr("trash-failed"))).children(
                    errors
                        .iter()
                        .map(|message| small(message.clone()).py(px(6.))),
                );
            }
            _ => {
                for source in &panel.sources {
                    let path = &source.path;
                    let name = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy();
                    let item = card()
                        .gap(px(5.))
                        .mb(px(8.))
                        .child(
                            label(ltr(name.into_owned()))
                                .flex_none()
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(small(ltr(path.display().to_string())));
                    list = list.child(item);
                }
            }
        }
        content
            .child(form::header(
                small(crate::shelf::source_count(&panel.sources)),
                Panel::close,
                "menu-trash",
                Some(submit),
                dark,
                cx,
            ))
            .when(matches!(self, Self::ConfirmTrash), |s| {
                s.child(small(tr("trash-question")).px(px(8.)))
            })
            .child(list)
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::{ShelfAction, ui::components::form::click};
    use std::fs;

    fn show(
        owner: &gpui::Entity<ShelfWindow>,
        w: &mut gpui::VisualTestContext,
    ) -> gpui::Entity<Panel> {
        w.update(|window, cx| owner.update(cx, |s, cx| s.perform(ShelfAction::Trash, window, cx)));
        w.run_until_parked();
        let panel = owner.read_with(w, |v, _| v.panel::<Panel>());
        w.simulate_resize(panel.read_with(w, |p, _| p.phase.size(p.sources.len())));
        panel
    }

    #[gpui::test]
    fn trash_can_be_cancelled(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        fs::write(&path, "sample").unwrap();
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        owner.update(w, |s, _| {
            s.shelf.add(&[path.clone(), dir.path().to_owned()]);
            s.shelf.apply_scan(s.shelf.scan()());
        });
        let panel = show(&owner, w);
        panel.read_with(w, |p, _| {
            assert_eq!(p.sources.len(), 2);
            assert!(matches!(p.phase, Sheet::ConfirmTrash));
        });
        assert!(w.debug_bounds("trash-confirm").is_some());
        w.simulate_keystrokes("escape");
        w.run_until_parked();
        owner.read_with(w, |s, _| {
            assert!(s.action_panel.is_none());
            assert_eq!(s.shelf.items.len(), 2);
        });
        assert_eq!(fs::read_to_string(path).unwrap(), "sample");
    }

    #[gpui::test]
    fn trash_reports_a_missing_file_and_returns_to_the_shelf(cx: &mut gpui::TestAppContext) {
        let file = tempfile::NamedTempFile::new().unwrap();
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        owner.update(w, |s, _| {
            s.shelf.add(&[file.path().to_owned()]);
            s.shelf.apply_scan(s.shelf.scan()());
        });
        let panel = show(&owner, w);
        file.close().unwrap();
        click(w, "trash-confirm");
        panel.read_with(w, |p, _| {
            assert!(matches!(&p.phase, Sheet::Failed(errors) if errors.len() == 1));
        });
        click(w, "done");
        owner.read_with(w, |s, _| {
            assert!(s.action_panel.is_none());
            assert_eq!(s.shelf.items.len(), 1);
        });
    }

    #[gpui::test]
    #[ignore = "Moves one disposable fixture to the system Trash."]
    fn trash_confirm_recycles_only_the_selected_fixture(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let selected = dir
            .path()
            .join(format!("readydrop-trash-{}.txt", uuid::Uuid::new_v4()));
        let keep = dir.path().join("keep.txt");
        fs::write(&selected, "ReadyDrop disposable trash test").unwrap();
        fs::write(&keep, "keep").unwrap();
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        owner.update(w, |s, _| {
            s.shelf.add(&[selected.clone(), keep.clone()]);
            s.shelf.apply_scan(s.shelf.scan()());
            s.shelf.items[0].selected = true;
        });
        let panel = show(&owner, w);
        panel.read_with(w, |p, _| {
            assert_eq!(p.sources.len(), 1);
            assert_eq!(p.sources[0].path, selected);
        });
        click(w, "trash-confirm");
        panel.read_with(w, |p, _| {
            if let Sheet::Failed(errors) = &p.phase {
                panic!("Recycle failed: {errors:?}");
            }
        });
        assert!(!selected.try_exists().unwrap());
        assert_eq!(fs::read_to_string(&keep).unwrap(), "keep");
        owner.read_with(w, |s, _| {
            assert!(s.action_panel.is_none());
            assert_eq!(s.shelf.batch_paths(), [(keep, false)]);
        });
    }
}
