mod files;

use super::Progress;
use crate::{Shelf, ShelfWindow, i18n::tr, shelf::window::ShelfAction, ui::components::form};
use files::Samples;
use gpui::{Context, FocusHandle, Window, div, prelude::*};
use std::sync::Arc;

pub(crate) struct Practice {
    focus: FocusHandle,
    shelf: Shelf,
    samples: Option<Arc<Samples>>,
    result: Option<Shelf>,
    picking: bool,
    job: Option<Progress>,
    error: Option<String>,
    _subscriptions: [gpui::Subscription; 2],
}

impl Practice {
    pub(crate) fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let activation = cx.observe_window_activation(w, |this, _, cx| {
            if this.result.is_some() {
                cx.notify();
            }
        });
        let quit = cx.on_app_quit(|this, _| {
            this.stop();
            async {}
        });
        Self {
            focus,
            shelf: Shelf::default(),
            samples: None,
            result: None,
            picking: false,
            job: None,
            error: None,
            _subscriptions: [activation, quit],
        }
    }

    pub(crate) fn stop(&mut self) {
        self.picking = false;
        if let Some(job) = self.job.take() {
            job.cancel();
        }
        self.samples = None;
    }

    fn exit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.stop();
        if let Some(owner) = w.root::<ShelfWindow>().flatten() {
            owner.update(cx, |v, cx| v.restore_shelf(w, cx));
        }
    }

    fn busy(&self) -> bool {
        self.picking || self.job.is_some()
    }

    fn add(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.samples.is_some() {
            return;
        }
        self.error = None;
        self.job = Some(Progress::default());
        w.focus(&self.focus, cx);
        cx.notify();
        let task = crate::flow::spawn_job(cx, || {}, Samples::create);
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |v, cx| {
                if v.job.take().is_none() {
                    return;
                }
                match result {
                    Ok(samples) => {
                        v.shelf.add_results(&samples.paths(), &[]);
                        v.samples = Some(Arc::new(samples));
                    }
                    Err(_) => v.error = Some(tr("tour-add-error")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.shelf.selection_count() != 2 || self.result.is_some() {
            return;
        }
        self.error = None;
        self.picking = true;
        w.focus(&self.focus, cx);
        let response = crate::transfer::choose_folder(w, cx, "arc-destination");
        cx.notify();
        cx.spawn(async move |this, cx| {
            let picked = response.await;
            let _ = this.update(cx, |v, cx| {
                if !std::mem::take(&mut v.picking) {
                    return;
                }
                match picked {
                    Ok(Some(folder)) => v.create(folder, cx),
                    Ok(None) => v.error = Some(tr("arc-cancelled")),
                    Err(err) => v.error = Some(err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn create(&mut self, folder: std::path::PathBuf, cx: &mut Context<Self>) {
        let Some(samples) = self.samples.clone() else {
            return;
        };
        let Some(work) = crate::updates::work(cx) else {
            self.error = Some(tr("arc-failed"));
            return;
        };
        let progress = Progress::default();
        self.job = Some(progress.clone());
        let cancel = progress.clone();
        let inputs = self.shelf.batch();
        let task = crate::flow::spawn_job(
            cx,
            move || cancel.cancel(),
            move || {
                let _guard = work;
                samples.archive(inputs, &folder, progress)
            },
        );
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |v, cx| {
                if v.job.take().is_none() {
                    return;
                }
                match result {
                    Ok(result) => v.result = Some(result),
                    Err(err) if err == tr("arc-changed") => {
                        v.stop();
                        v.shelf = Shelf::default();
                        v.error = Some(err);
                    }
                    Err(err) => v.error = Some(err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn available(&mut self) -> bool {
        let Some(result) = &self.result else {
            return false;
        };
        let ok = result.items.first().is_some_and(|item| {
            item.source()
                .checked_metadata()
                .is_ok_and(|m| m.is_file() && Some(m.len()) == item.bytes)
        });
        if !ok {
            self.result = None;
            self.error = Some(tr("tour-missing"));
        }
        ok
    }

    fn reveal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.available()
            && let Some(shelf) = &self.result
            && let Some(owner) = w.root::<ShelfWindow>().flatten()
        {
            owner.update(cx, |_, cx| {
                ShelfWindow::show_files(vec![shelf.items[0].path.clone()], cx)
            });
        }
        cx.notify();
    }

    fn key(&mut self, event: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let command = key.modifiers.platform || key.modifiers.control;
        match key.key.as_str() {
            "tab" => form::tab(key.modifiers.shift, w, cx),
            "escape" => self.exit(w, cx),
            "w" if command => self.exit(w, cx),
            "n" if command => cx.defer(crate::open_shelf),
            "a" if command && !self.busy() && self.result.is_none() => {
                self.shelf.set_selection(true);
                cx.notify();
            }
            "v" if command => {
                self.exit(w, cx);
                if let Some(owner) = w.root::<ShelfWindow>().flatten() {
                    owner.update(cx, |v, cx| v.perform(ShelfAction::Paste, w, cx));
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Drop for Practice {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Render for Practice {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.available();
        let colors = crate::ui::Palette::window(w);
        let step = if ready {
            3
        } else if self.samples.is_some() {
            2
        } else {
            1
        };
        let busy = self.busy();
        let mut body = form::stack()
            .min_h_0()
            .flex_1()
            .id("tour-body")
            .overflow_y_scroll();
        let mut footer = form::row().justify_end();
        if let Some(result) = &self.result {
            let item = &result.items[0];
            body = body
                .child(form::hint(tr("tour-review")))
                .child(form::card().child(form::drag_file(
                    item.name(),
                    crate::icon(ShelfAction::Archive.icon_path(), 18., colors.focus),
                    crate::shelf::file_size(item.bytes.unwrap_or_default()),
                    crate::transfer::Batch::for_drag(result),
                )))
                .child(form::hint(tr("tour-life")));
            footer = footer
                .child(form::action("video-reveal", false, cx, Self::reveal))
                .child(form::action("tour-finish", true, cx, Self::exit));
        } else if let Some(job) = &self.job {
            body = body.child(form::loading(if self.samples.is_some() {
                "tour-saving"
            } else {
                "tour-adding"
            }));
            if self.samples.is_some() {
                let job = job.clone();
                footer = footer.child(form::action("cancel", false, cx, move |_, _, _| {
                    job.cancel()
                }));
            }
        } else if self.samples.is_some() {
            let mut list = form::card();
            for (index, item) in self.shelf.items.iter().enumerate() {
                let id = if index == 0 {
                    "tour-first"
                } else {
                    "tour-second"
                };
                let row =
                    form::check_row(id, super::display_path(item.name().as_ref()), item.selected)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if !v.busy()
                                && let Some(item) = v.shelf.items.get_mut(index)
                            {
                                item.selected = !item.selected;
                                cx.notify();
                            }
                        }));
                list = list.child(div().debug_selector(move || id.into()).child(row));
            }
            body = body.child(form::hint(tr("tour-select"))).child(list);
            footer = footer
                .child(form::summary(tr("tour-plain")))
                .child(form::submit(
                    "tour-zip",
                    if self.error.is_some() {
                        "arc-retry"
                    } else {
                        "arc-create-zip"
                    },
                    !busy && self.shelf.selection_count() == 2,
                    cx,
                    Self::choose,
                ));
        } else {
            let mut notes =
                form::card().child(form::row().child(form::heading(form::ltr(files::DEMO.into()))));
            for (name, _) in files::SAMPLES {
                notes = notes.child(
                    form::row()
                        .child(crate::icon(
                            ShelfAction::CopyText.icon_path(),
                            16.,
                            colors.secondary,
                        ))
                        .child(form::label(super::display_path(name.as_ref()))),
                );
            }
            body = body.child(form::hint(tr("tour-collect"))).child(notes);
            footer = footer.child(form::action("tour-add", true, cx, Self::add));
        }
        form::inline(&self.focus, form::dark(w))
            .on_key_down(cx.listener(Self::key))
            .child(
                form::row()
                    .child(form::heading(tr("tour-title")))
                    .child(form::small(format!("{step} / 3")))
                    .when(!ready, |el| {
                        el.child(form::action("transfer-skip", false, cx, Self::exit))
                    }),
            )
            .child(body.when_some(self.error.as_ref(), |el, err| {
                el.child(form::validation(err.clone()))
            }))
            .child(footer)
    }
}

#[cfg(all(test, debug_assertions))]
mod tests;
