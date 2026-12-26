mod browse;
mod files;
mod navigation;
mod setup;
pub(crate) use browse::Entry;
use browse::{Browse, Nav, View};

use super::Progress;
use crate::{
    Shelf, ShelfWindow,
    i18n::tr,
    shelf::window::ShelfAction,
    ui::components::{
        form,
        tour::{Action, Demo, Labels, Layout},
    },
};
use files::Samples;
use gpui::{Context, FocusHandle, Window, div, prelude::*, px, rgb};
use std::sync::Arc;

enum Notice {
    Cancelled,
    Error(String),
}

use crate::{flow::ui::setup::LanguagesForm, settings::profile::FirstRun};

enum Route {
    Standalone,
    Language,
    Theme,
    Welcome,
    Touring,
    Languages {
        initial: bool,
        form: gpui::Entity<LanguagesForm>,
    },
}

impl Route {
    fn initial(&self) -> bool {
        !matches!(
            self,
            Self::Standalone | Self::Languages { initial: false, .. }
        )
    }
}

pub(crate) struct Practice {
    route: Route,
    language_scroll: gpui::ScrollHandle,
    focus: FocusHandle,
    list_focus: FocusHandle,
    more_focus: FocusHandle,
    more_focused: bool,
    book: Browse,
    play: bool,
    labels: Labels,
    demo: Option<gpui::Entity<Demo>>,
    shelf: Shelf,
    samples: Option<Arc<Samples>>,
    result: Option<Shelf>,
    picking: bool,
    job: Option<Progress>,
    notice: Option<Notice>,
    _subscriptions: [gpui::Subscription; 2],
    #[cfg(target_os = "macos")]
    _preferences: gpui::Subscription,
}

impl Practice {
    pub(crate) fn new(entry: Entry, dock: bool, w: &mut Window, cx: &mut Context<Self>) -> Self {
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
        #[cfg(target_os = "linux")]
        let drag = crate::platform::x11_drag(cx);
        #[cfg(not(target_os = "linux"))]
        let drag = true;
        let route = match entry {
            Entry::Welcome => Route::Language,
            Entry::Resume | Entry::Setup => Self::languages(entry == Entry::Resume, cx),
            _ => Route::Standalone,
        };
        if let Route::Languages { form, .. } = &route {
            w.focus(&form.read(cx).focus.clone(), cx);
        }
        let language_scroll = gpui::ScrollHandle::new();
        if matches!(route, Route::Language) {
            language_scroll.scroll_to_item(Self::language_index(cx));
        }
        Self {
            route,
            language_scroll,
            book: Browse::new(entry, |id| match id {
                "dock" => dock,
                "drag" => drag,
                _ => true,
            }),
            list_focus: cx.focus_handle().tab_stop(true),
            more_focus: cx.focus_handle().tab_stop(true),
            more_focused: false,
            play: true,
            focus,
            labels: Labels::new(),
            demo: None,
            shelf: Shelf::default(),
            samples: None,
            result: None,
            picking: false,
            job: None,
            notice: None,
            _subscriptions: [activation, quit],
            #[cfg(target_os = "macos")]
            _preferences: cx
                .observe_global::<crate::settings::activation::Activation>(|_, cx| cx.notify()),
        }
    }

    fn languages(initial: bool, cx: &mut Context<Self>) -> Route {
        let owner = cx.weak_entity();
        Route::Languages {
            initial,
            form: cx.new(|cx| LanguagesForm::open(owner, cx)),
        }
    }

    fn configure(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picking || matches!(self.route, Route::Languages { .. }) {
            return;
        }
        let initial = self.route.initial();
        if initial {
            FirstRun::Languages.record(cx);
        }
        self.stop();
        self.shelf = Shelf::default();
        self.notice = None;
        self.result = None;
        self.route = Self::languages(initial, cx);
        if let Route::Languages { form, .. } = &self.route {
            w.focus(&form.read(cx).focus.clone(), cx);
        }
        cx.notify();
    }

    fn finish_tour(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.route.initial() {
            self.configure(w, cx);
        } else {
            self.exit(w, cx);
        }
    }

    pub(crate) fn owns_setup(&self, id: gpui::EntityId) -> bool {
        matches!(&self.route, Route::Languages{form,..} if form.entity_id()==id)
    }

    pub(crate) fn saved(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.route.initial() {
            FirstRun::Completed.record(cx);
        }
        self.route = Route::Standalone;
        self.exit(w, cx);
    }

    pub(crate) fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.route.initial() {
            FirstRun::Skipped.record(cx);
        }
        self.stop();
    }

    pub(crate) fn stop(&mut self) {
        self.route = Route::Standalone;
        self.demo = None;
        self.picking = false;
        if let Some(job) = self.job.take() {
            job.cancel();
        }
        self.samples = None;
    }

    pub(crate) fn exit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss(cx);
        if let Some(owner) = w.root::<ShelfWindow>().flatten() {
            owner.update(cx, |v, cx| v.restore_shelf(w, cx));
        }
    }

    fn busy(&self) -> bool {
        self.picking || self.job.is_some()
    }

    fn add(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.book.view != View::Exercise || self.busy() || self.samples.is_some() {
            return;
        }
        if let Some(demo) = &self.demo {
            demo.update(cx, |v, _| v.settle());
        }
        self.notice = None;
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
                        let paths = samples.paths();
                        v.shelf.add_results(&paths, &[]);
                        v.shelf.items.sort_by_key(|item| item.path != paths[0]);
                        v.demo = None;
                        v.samples = Some(Arc::new(samples));
                    }
                    Err(_) => v.notice = Some(Notice::Error(tr("tour-add-error"))),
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
        self.notice = None;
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
                    Ok(None) => v.notice = Some(Notice::Cancelled),
                    Err(err) => v.notice = Some(Notice::Error(err)),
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
            self.notice = Some(Notice::Error(tr("arc-failed")));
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
                        v.demo = None;
                        v.samples = None;
                        v.shelf = Shelf::default();
                        v.notice = Some(Notice::Error(err));
                    }
                    Err(err) => v.notice = Some(Notice::Error(err)),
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
            self.notice = Some(Notice::Error(tr("tour-missing")));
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
        if matches!(self.route, Route::Language) && self.language_key(key, w, cx) {
            cx.stop_propagation();
            return;
        }
        let command = key.modifiers.platform || key.modifiers.control;
        if key.key == "escape" && self.route.initial() && matches!(self.route, Route::Touring) {
            if let Some(job) = &self.job {
                job.cancel();
            } else if !self.picking {
                self.finish_tour(w, cx);
            }
            cx.stop_propagation();
            return;
        }
        if matches!(self.route, Route::Standalone | Route::Touring)
            && !command
            && !key.modifiers.alt
            && !key.modifiers.shift
            && self.browse_key(&key.key, w, cx)
        {
            cx.stop_propagation();
            return;
        }
        match key.key.as_str() {
            "tab" => form::tab(key.modifiers.shift, w, cx),
            "escape" => self.exit(w, cx),
            "w" if command => self.exit(w, cx),
            "n" if command => cx.defer(crate::open_shelf),
            "a" if command && self.samples.is_some() && !self.busy() && self.result.is_none() => {
                self.shelf.set_selection(true);
                self.notice = None;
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

impl Practice {
    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.busy()
            && let Some(item) = self.shelf.items.get_mut(index)
        {
            item.selected = !item.selected;
            self.notice = None;
            cx.notify();
        }
    }

    fn task(&self, layout: Layout<'_>, ready: bool) -> (&'static str, String) {
        if ready {
            if cfg!(target_os = "macos") {
                return (
                    "tour-ready",
                    layout.copy("tour-ready-hint", "tour-ready-small"),
                );
            }
            return ("tour-ready", tr("tour-review"));
        }
        if self.samples.is_none() {
            return (
                "tour-explore-ui-lesson",
                layout.copy("tour-explore-ui-caption", "tour-explore-ui-small"),
            );
        }
        match self.shelf.selection_count() {
            0 => (
                "tour-pick",
                layout.copy("tour-none-hint", "tour-none-small"),
            ),
            1 => ("tour-one", layout.copy("tour-one-hint", "tour-one-small")),
            _ => ("tour-both", layout.copy("tour-all-hint", "tour-all-small")),
        }
    }
}

impl Render for Practice {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.available();
        let colors = crate::ui::Palette::window(w);
        let error = matches!(self.notice, Some(Notice::Error(_)));
        self.labels.refresh();
        let layout = Layout::new(w.viewport_size(), &self.labels);
        let shell = form::shell(&self.focus, colors.dark)
            .size_full()
            .gap(px(0.))
            .rounded(px(crate::ui::RADIUS - 1.))
            .bg(rgb(colors.background))
            .on_key_down(cx.listener(Self::key));
        match &self.route {
            Route::Language | Route::Theme | Route::Welcome => {
                return shell.child(self.intro(layout, colors, cx));
            }
            Route::Languages { form, .. } => return shell.child(form.clone()),
            _ => {}
        }
        match self.book.view {
            View::Guide => return shell.child(self.guide(colors, w, cx)),
            View::Catalog(topic) => return shell.child(self.catalog(topic, layout, colors, cx)),
            View::Exercise => {}
        }
        let (title, mut hint) = self.task(layout, ready);
        match &self.notice {
            Some(Notice::Cancelled) => hint = tr("tour-cancel-hint"),
            Some(Notice::Error(message)) => hint = message.clone(),
            None => {}
        }
        let (step, art, leading, trailing) = if let Some(result) = &self.result {
            let item = &result.items[0];
            let drag = layout.result(
                item.name(),
                crate::shelf::file_size(item.bytes.unwrap_or_default()),
                crate::transfer::Batch::for_drag(result),
            );
            (
                3,
                drag.into_any_element(),
                layout
                    .action(Action::Reveal, true)
                    .on_click(cx.listener(|v, _, w, cx| v.reveal(w, cx))),
                layout
                    .action(Action::Finish, true)
                    .on_click(cx.listener(|v, _, w, cx| v.finish_tour(w, cx))),
            )
        } else {
            let skip = layout
                .action(Action::Skip, true)
                .on_click(cx.listener(|v, _, w, cx| v.finish_tour(w, cx)));
            if self.samples.is_some() {
                let mut notes = layout.notes();
                for (index, item) in self.shelf.items.iter().enumerate() {
                    let tile = layout
                        .tile(
                            index == 0,
                            super::display_path(item.name().as_ref()),
                            item.selected,
                        )
                        .on_click(cx.listener(move |v, _, _, cx| v.toggle(index, cx)));
                    notes = notes.child(tile);
                }
                let button = if let Some(job) = self.job.clone() {
                    layout
                        .action(Action::Cancel, true)
                        .on_click(move |_, _, _| job.cancel())
                } else {
                    let action = match self.notice {
                        None => Action::Create,
                        Some(Notice::Cancelled) => Action::PickAgain,
                        Some(Notice::Error(_)) => Action::Retry,
                    };
                    layout
                        .action(action, !self.busy() && self.shelf.selection_count() == 2)
                        .on_click(cx.listener(|v, _, w, cx| v.choose(w, cx)))
                };
                (2, notes.into_any_element(), skip, button)
            } else {
                let back = if self.busy() || !self.book.can_return() {
                    skip
                } else {
                    layout
                        .action(Action::Back, true)
                        .on_click(cx.listener(|v, _, w, cx| v.navigate(Nav::Back, w, cx)))
                };
                (
                    1,
                    layout.exercise(colors).into_any_element(),
                    back,
                    layout
                        .action(Action::Add, !self.busy())
                        .on_click(cx.listener(|v, _, w, cx| v.add(w, cx))),
                )
            }
        };
        let body = div()
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .id("tour-body")
            .overflow_y_scroll()
            .child(layout.hero(colors, art));
        let body = if self.route.initial()
            && self.samples.is_none()
            && !self.busy()
            && self.book.can_return()
        {
            let skip = layout
                .setup_link("setup-skip")
                .on_click(cx.listener(|v, _, w, cx| v.finish_tour(w, cx)));
            body.child(layout.top_link(skip))
        } else {
            body
        };
        if self.job.is_some() {
            hint = tr(if self.samples.is_some() {
                "tour-saving"
            } else {
                "tour-adding"
            });
        }
        let body = body.child(layout.message(colors, title, hint, error));
        shell
            .child(body)
            .child(layout.footer(colors, step, leading, trailing))
    }
}

#[cfg(all(test, debug_assertions))]
mod tests;
