use super::{
    render::{button, card, label, ltr, row, small},
    *,
};
use crate::{ShelfAction, history, i18n::rtl, shelf::file_size, transfer::recycling};
use gpui::{Div, FontWeight, div, rgb, rgba};
use std::fs::Metadata;

pub(super) enum Sheet {
    Info(Vec<Result<Metadata, String>>),
    ConfirmTrash,
    Trashing,
    Failed(Vec<String>),
}

pub(crate) fn open_batch(
    action: ShelfAction,
    sources: Vec<Source>,
    window: &Window,
    cx: &mut Context<ShelfWindow>,
) {
    let Some(owner) = window.window_handle().downcast::<ShelfWindow>() else {
        return;
    };
    inline(window, cx, move |w, cx| {
        let mut panel = Panel::defaults(cx);
        panel.owner = Some(owner);
        panel.sources = sources;
        match action {
            ShelfAction::RenameFiles => panel.begin_rename(cx),
            ShelfAction::GetInfo => {
                panel.files = Some(Sheet::Info(vec![]));
                let sources = panel.sources.clone();
                let task = cx.background_spawn(async move {
                    sources.iter().map(Source::checked_metadata).collect()
                });
                cx.spawn(async move |this, cx| {
                    let info = task.await;
                    let _ = this.update(cx, |panel, cx| {
                        panel.files = Some(Sheet::Info(info));
                        cx.notify();
                    });
                })
                .detach();
            }
            ShelfAction::Trash => panel.files = Some(Sheet::ConfirmTrash),
            _ => unreachable!(),
        }
        w.focus(&panel.focus, cx);
        panel
    });
}

impl Panel {
    fn confirm_trash(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = self.owner else { return };
        if !matches!(self.files, Some(Sheet::ConfirmTrash)) {
            return;
        }
        // Don't let a bookmark scan rebind a moved item to its Trash path mid-operation.
        let Some(shelf) = w.root::<ShelfWindow>().flatten() else {
            return;
        };
        shelf.update(cx, |view, _| view.scan_task = None);
        self.files = Some(Sheet::Trashing);
        let sources = self.sources.clone();
        let task = cx.background_spawn(async move { recycling::run(&sources) });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = owner.update(cx, |view, window, cx| {
                result.apply(&mut view.shelf);
                if view.shelf.items.is_empty() {
                    view.expanded = false;
                } else {
                    view.watch_files(window, cx);
                }
                view.refresh_title(window, cx);
                history::checkpoint(view, cx);
                if result.errors.is_empty() {
                    Self::restore_shelf(view, window, cx);
                }
                cx.notify();
            });
            if !result.errors.is_empty() {
                let _ = this.update(cx, |panel, cx| {
                    panel.files = Some(Sheet::Failed(result.errors));
                    panel.scroll.set_offset(Default::default());
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }
}

impl Sheet {
    pub fn size(&self, count: usize) -> gpui::Size<gpui::Pixels> {
        let height = match self {
            Self::Info(_) => {
                if count > 1 {
                    410.
                } else {
                    246.
                }
            }
            Self::ConfirmTrash | Self::Trashing => 146. + 68. * count.min(3) as f32,
            Self::Failed(_) => 250.,
        };
        size(px(410.), px(height))
    }

    pub fn render(&self, panel: &Panel, content: Div, dark: bool, cx: &Context<Panel>) -> Div {
        if matches!(self, Self::Trashing) {
            return content
                .justify_center()
                .items_center()
                .child(tr("trash-busy"));
        }
        let title = if matches!(self, Self::Info(_)) {
            "menu-info"
        } else {
            "menu-trash"
        };
        let submit = if matches!(self, Self::ConfirmTrash) {
            button("confirm-trash", "trash-confirm", true)
                .on_click(cx.listener(|p, _, w, cx| p.confirm_trash(w, cx)))
        } else {
            button("files-done", "done", true).on_click(cx.listener(|p, _, w, cx| p.close(w, cx)))
        };
        let mut list = div()
            .id("batch-items")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&panel.scroll);
        match self {
            Self::Info(meta) if meta.is_empty() => list = list.child(small(tr("info-loading"))),
            Self::Failed(errors) => {
                list = list
                    .child(label(tr("trash-failed")).text_color(rgb(0xd73530)))
                    .children(
                        errors
                            .iter()
                            .map(|message| small(message.clone()).py(px(6.))),
                    );
            }
            _ => {
                let zone = jiff::tz::TimeZone::system();
                for (i, source) in panel.sources.iter().enumerate() {
                    let path = &source.path;
                    let name = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy();
                    let mut item = card()
                        .gap(px(5.))
                        .mb(px(8.))
                        .child(
                            label(ltr(name.into_owned()))
                                .flex_none()
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(small(ltr(path.display().to_string())));
                    if let Self::Info(meta) = self {
                        item = match &meta[i] {
                            Ok(meta) => item.children(properties(path, meta, &zone)),
                            Err(message) => {
                                item.child(small(message.clone()).text_color(rgb(0xd73530)))
                            }
                        };
                    }
                    list = list.child(item);
                }
            }
        }
        content
            .child(panel.action_header(title, submit, dark, cx))
            .when(matches!(self, Self::ConfirmTrash), |s| {
                s.child(small(tr("trash-question")).px(px(8.)))
            })
            .child(list)
    }
}

fn properties(
    path: &Path,
    meta: &Metadata,
    zone: &jiff::tz::TimeZone,
) -> impl Iterator<Item = Div> {
    let kind = if meta.is_symlink() {
        tr("info-link")
    } else if meta.is_dir() {
        tr("folder")
    } else {
        path.extension()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(str::to_uppercase)
            .unwrap_or_else(|| tr("file"))
    };
    let date = |time: std::io::Result<std::time::SystemTime>| {
        let stamp = jiff::Timestamp::try_from(time.ok()?).ok()?;
        Some(
            stamp
                .to_zoned(zone.clone())
                .strftime("%Y-%m-%d %H:%M:%S")
                .to_string(),
        )
    };
    [
        ("kind", Some(kind)),
        ("info-size", meta.is_file().then(|| file_size(meta.len()))),
        ("info-created", date(meta.created())),
        ("info-modified", date(meta.modified())),
    ]
    .into_iter()
    .filter_map(|(key, value)| {
        Some(
            row()
                .border_t_1()
                .border_color(rgba(0x88888826))
                .pt(px(5.))
                .child(small(tr(key)).flex_1())
                .child(div().when(rtl(), |s| s.text_right()).child(ltr(value?))),
        )
    })
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use std::fs;

    fn show(
        owner: &gpui::Entity<ShelfWindow>,
        w: &mut gpui::VisualTestContext,
        action: ShelfAction,
    ) -> gpui::Entity<Panel> {
        w.update(|window, cx| owner.update(cx, |s, cx| s.perform(action, window, cx)));
        w.run_until_parked();
        let panel = owner.read_with(w, |v, _| v.action_panel.clone().unwrap());
        w.simulate_resize(
            panel.read_with(w, |p, _| p.files.as_ref().unwrap().size(p.sources.len())),
        );
        panel
    }

    #[gpui::test]
    fn file_info_shows_selected_metadata_and_trash_can_be_cancelled(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        fs::write(&path, "sample").unwrap();
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        owner.update(w, |s, _| {
            s.shelf.add(&[path.clone(), dir.path().to_owned()]);
            s.shelf.apply_scan(s.shelf.scan()());
            s.shelf.items[0].selected = true;
        });
        let panel = show(&owner, w, ShelfAction::GetInfo);
        panel.read_with(w, |p, _| {
            assert_eq!(p.sources.len(), 1);
            let Some(Sheet::Info(rows)) = &p.files else {
                panic!()
            };
            assert_eq!(rows[0].as_ref().unwrap().len(), 6);
        });
        click(w, "done");
        owner.update(w, |s, _| {
            assert!(s.action_panel.is_none());
            s.shelf.items[0].selected = false;
        });
        let panel = show(&owner, w, ShelfAction::Trash);
        panel.read_with(w, |p, _| {
            assert_eq!(p.sources.len(), 2);
            assert!(matches!(p.files, Some(Sheet::ConfirmTrash)));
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
        let panel = show(&owner, w, ShelfAction::Trash);
        file.close().unwrap();
        click(w, "trash-confirm");
        panel.read_with(w, |p, _| {
            assert!(matches!(&p.files, Some(Sheet::Failed(errors)) if errors.len() == 1));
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
        let panel = show(&owner, w, ShelfAction::Trash);
        panel.read_with(w, |p, _| {
            assert_eq!(p.sources.len(), 1);
            assert_eq!(p.sources[0].path, selected);
        });
        click(w, "trash-confirm");
        panel.read_with(w, |p, _| {
            if let Some(Sheet::Failed(errors)) = &p.files {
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
