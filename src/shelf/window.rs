#[cfg(target_os = "macos")]
pub(crate) mod menu;
mod render;
pub(crate) use render::MissingTooltip;
mod actions;
#[cfg(target_os = "macos")]
use crate::macos;
use crate::{
    Shelf, Sort,
    app::recovery,
    archive, close_panel,
    grip::Grip,
    i18n::{counted, tr},
    preview::{blurred, stack},
    properties, settings,
    settings::Settings,
    shelf::{Item, file_size},
    text_copy, transfer,
    transfer::{Batch, Transfer, draggable},
    ui::*,
};
pub(crate) use actions::ShelfAction;
use gpui::{
    AnimationExt, Bounds, Context, Div, ExternalPaths, FocusHandle, FontWeight, MouseButton,
    Pixels, Size, Window, div, prelude::*, px, rgb, rgba, size,
};
use std::{path::PathBuf, time::Duration};

#[cfg(test)]
#[derive(Default)]
pub(crate) struct RevealRequests(pub Vec<PathBuf>);
#[cfg(test)]
impl gpui::Global for RevealRequests {}
pub(crate) fn panel_size(expanded: bool) -> Size<Pixels> {
    if expanded {
        size(px(400.), px(304.))
    } else {
        size(px(198.), px(207.))
    }
}

pub(crate) struct InlinePanel {
    view: gpui::AnyView,
    scrolls_body: bool,
    previous: Option<FocusHandle>,
    home: Option<crate::platform::shelf::ReturnFrame>,
    _resize: Option<gpui::Subscription>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShelfMenu {
    Actions,
    AllActions,
    Sort,
}

pub(crate) struct ShelfWindow {
    _subscriptions: [gpui::Subscription; 3],
    pub(crate) shelf: Shelf,
    pub(crate) history_id: uuid::Uuid,
    pub(crate) archive: archive::Overrides,
    pub(crate) media: crate::flow::Defaults,
    pub(crate) action_panel: Option<InlinePanel>,
    #[cfg(test)]
    pub(crate) move_requests: usize,
    pub(crate) retry: Option<archive::Retry>,
    pub(crate) running: Option<archive::Progress>,
    pub(crate) autosave: Option<gpui::Task<()>>,
    pub(crate) feedback: Option<(String, gpui::Task<()>)>,
    pub(crate) scan_task: Option<gpui::Task<()>>,
    pub(crate) settings: Settings,
    pub(crate) title: String,
    pub(crate) title_task: Option<gpui::Task<()>>,
    pub(crate) editor: Option<gpui::Entity<settings::ShelfForm>>,
    pub(crate) overrides: crate::settings::profile::Overrides,
    #[cfg(target_os = "macos")]
    options: Option<macos::settings::Popover>,
    pub(crate) expanded: bool,
    pub(crate) grid: bool,
    pub(crate) popup: Option<(ShelfMenu, Bounds<Pixels>)>,
    #[cfg(target_os = "macos")]
    menu_dismissal: Option<macos::menu::Dismissal>,
    all_shelves: bool,
    pub(crate) outgoing: Option<Batch>,
    pub(crate) drag_release: Option<gpui::Subscription>,
    pub(crate) transferring: bool,
    pub(crate) transfer_dialog: Option<transfer::Dialog>,
    grip: gpui::Entity<Grip>,
    pub(crate) focus: FocusHandle,
    review_focus: FocusHandle,
    return_to_review: bool,
    item_focus: Vec<FocusHandle>,
    item_scroll: gpui::ScrollHandle,
    pub(crate) dock: crate::platform::shelf::Dock,
    motion: Option<crate::platform::shelf::Motion>,
    requested: Size<Pixels>,
}

impl ShelfWindow {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_size(window, cx, panel_size(false))
    }

    pub(crate) fn with_size(
        window: &mut Window,
        cx: &mut Context<Self>,
        initial: Size<Pixels>,
    ) -> Self {
        theme::follow_system(window);
        let release = cx.on_release(recovery::closed);
        let changes = cx.observe_self(recovery::changed);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            #[cfg(target_os = "macos")]
            if !window.is_window_active()
                && this.action_panel.is_none()
                && !this.transferring
                && this.dock.edge().is_none()
                && this.expanded
                && this.outgoing.is_none()
                && !this
                    .options
                    .as_ref()
                    .is_some_and(macos::settings::Popover::is_shown)
                && crate::settings::interaction::Interaction::get(cx).is_some_and(|p| p.collapse)
            {
                this.toggle(window, cx);
            }
            if !window.is_window_active() && (this.popup.is_some() || this.editor.is_some()) {
                this.dismiss_editor(window, cx);
                this.popup = None;
                cx.notify();
            }
        });
        let dock = crate::platform::shelf::Dock::default();
        Self {
            _subscriptions: [release, changes, activation],
            shelf: Shelf::with_store(cx),
            history_id: uuid::Uuid::new_v4(),
            archive: Default::default(),
            media: Default::default(),
            action_panel: None,
            #[cfg(test)]
            move_requests: 0,
            retry: None,
            running: None,
            autosave: None,
            scan_task: None,
            feedback: None,
            settings: Settings::default(),
            title: "ReadyDrop".into(),
            title_task: None,
            editor: None,
            overrides: Default::default(),
            #[cfg(target_os = "macos")]
            options: None,
            expanded: false,
            grid: false,
            popup: None,
            #[cfg(target_os = "macos")]
            menu_dismissal: None,
            all_shelves: false,
            outgoing: None,
            drag_release: None,
            transferring: false,
            transfer_dialog: None,
            grip: cx.new(|cx| Grip::new(window, cx)),
            focus,
            review_focus: cx.focus_handle().tab_stop(true),
            return_to_review: false,
            item_focus: Vec::new(),
            item_scroll: gpui::ScrollHandle::new(),
            motion: crate::platform::shelf::Motion::new(
                window,
                cx,
                initial,
                dock.clone(),
                initial == panel_size(false),
            ),
            dock,
            requested: initial,
        }
    }

    pub(crate) fn reveal_docked(&mut self, cx: &mut Context<Self>) {
        if self.dock.edge().is_some()
            && let Some(motion) = &mut self.motion
        {
            motion.place(crate::platform::shelf::Placement::Reveal, cx);
            cx.notify();
        }
    }

    pub(crate) fn restore(
        &mut self,
        saved: crate::history::SavedShelf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history_id = saved.id;
        self.archive = saved.archive;
        self.media = saved.media;
        self.retry = saved.retry;
        self.grid = saved.grid;
        self.shelf.add(&saved.paths);
        for (item, reference) in self.shelf.items.iter_mut().zip(saved.references) {
            item.reference = reference;
        }
        for index in saved.folders {
            if let Some(item) = self.shelf.items.get_mut(index) {
                item.directory = true;
            }
        }
        {
            self.overrides = saved
                .overrides
                .unwrap_or(crate::settings::profile::Overrides {
                    color: saved.settings.color != 0,
                    #[cfg(target_os = "macos")]
                    space: saved.settings.own_space,
                    #[cfg(not(target_os = "macos"))]
                    space: false,
                    sort: saved.sort != Sort::Added,
                });
        }
        self.shelf.sort_by(saved.sort);
        self.title = saved.title;
        self.set_settings(saved.settings, window, cx);
        #[cfg(target_os = "macos")]
        let use_count = !settings::smart_names(cx) && self.settings.name.is_empty();
        #[cfg(not(target_os = "macos"))]
        let use_count = false;
        if saved.counted || use_count {
            self.refresh_title(window, cx);
        } else {
            self.sync_title(window, cx);
        }
        self.watch_files(window, cx);
    }

    pub(crate) fn notify_result(&mut self, text: String, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |v, cx| {
                v.feedback = None;
                cx.notify()
            });
        });
        self.feedback = Some((text, task));
        cx.notify();
    }

    pub(crate) fn show_new(paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        cx.defer(move |cx| {
            crate::open_window(
                cx,
                None,
                Some(ExternalPaths(paths.into_iter().collect())),
                false,
            )
        })
    }

    pub(crate) fn show_files(paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        // GPUI's test platform has no file manager.
        #[cfg(test)]
        if cx.has_global::<RevealRequests>() {
            cx.global_mut::<RevealRequests>().0.extend(paths);
            return;
        }
        #[cfg(target_os = "macos")]
        macos::interaction::reveal(paths, cx);
        #[cfg(not(target_os = "macos"))]
        cx.defer(move |cx| {
            for path in paths {
                cx.reveal_path(&path)
            }
        });
    }

    pub(crate) fn watch_files(&mut self, window: &Window, cx: &Context<Self>) {
        let mut scan = self.shelf.scan();
        self.scan_task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let results = cx.background_spawn(async move { scan() }).await;
                let Ok(true) = this.update_in(cx, |view, window, cx| {
                    let old_count = view.shelf.default_name();
                    if view.shelf.apply_scan(results) {
                        if view.settings.name.is_empty() && view.title == old_count {
                            view.title = view.shelf.default_name();
                            view.sync_title(window, cx);
                        }
                        cx.notify();
                    }
                    !view.shelf.items.is_empty()
                }) else {
                    break;
                };
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let Ok(next) = this.read_with(cx, |v, _| v.shelf.scan()) else {
                    break;
                };
                scan = next;
            }
        }));
    }

    pub(crate) fn inline<T: Render>(
        window: &Window,
        cx: &mut Context<Self>,
        measure: fn(&T, &gpui::App) -> Size<Pixels>,
        build: impl FnOnce(&mut Window, &mut Context<T>) -> T + 'static,
    ) {
        Self::inline_panel(window, cx, measure, build, false, None)
    }

    pub(crate) fn inline_scrolling_body<T: Render>(
        window: &Window,
        cx: &mut Context<Self>,
        measure: fn(&T, &gpui::App) -> Size<Pixels>,
        build: impl FnOnce(&mut Window, &mut Context<T>) -> T + 'static,
    ) {
        Self::inline_panel(window, cx, measure, build, true, None)
    }

    fn inline_panel<T: Render>(
        window: &Window,
        cx: &mut Context<Self>,
        measure: fn(&T, &gpui::App) -> Size<Pixels>,
        build: impl FnOnce(&mut Window, &mut Context<T>) -> T + 'static,
        scrolls_body: bool,
        home: Option<crate::platform::shelf::ReturnFrame>,
    ) {
        let shelf = cx.weak_entity();
        window.defer(cx, move |w, cx| {
            let Some(shelf) = shelf.upgrade() else { return };
            if shelf.read(cx).action_panel.is_some() || shelf.read(cx).running.is_some() {
                return;
            }
            let previous = w.focused(cx);
            let panel = cx.new(|cx| build(w, cx));
            shelf.update(cx, |view, cx| {
                let mut size = measure(panel.read(cx), cx);
                let resize = cx.observe_in(&panel, w, move |view, panel, w, cx| {
                    if !view
                        .action_panel
                        .as_ref()
                        .is_some_and(|active| active.view.entity_id() == panel.entity_id())
                    {
                        return;
                    }
                    let next = measure(panel.read(cx), cx);
                    if size != next {
                        size = next;
                        view.resize_panel(next, w, cx);
                    }
                });
                view.action_panel = Some(InlinePanel {
                    view: panel.into(),
                    scrolls_body,
                    previous,
                    home,
                    _resize: Some(resize),
                });
                view.resize_panel(size, w, cx);
            })
        })
    }

    #[cfg(test)]
    pub(crate) fn panel<T: Render>(&self) -> gpui::Entity<T> {
        self.action_panel
            .as_ref()
            .unwrap()
            .view
            .clone()
            .downcast::<T>()
            .ok()
            .unwrap()
    }

    pub(crate) fn can_practice(&self) -> bool {
        self.action_panel.is_none()
            && self.running.is_none()
            && self.retry.is_none()
            && self.transfer_dialog.is_none()
            && !self.transferring
            && self.outgoing.is_none()
            && self.dock.edge().is_none()
            && self.editor.is_none()
    }

    pub(crate) fn practice(&self) -> Option<gpui::Entity<archive::practice::Practice>> {
        self.action_panel.as_ref()?.view.clone().downcast().ok()
    }

    pub(crate) fn start_practice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_tour(archive::practice::Entry::Zip, w, cx);
    }

    pub(crate) fn open_tour(
        &mut self,
        entry: archive::practice::Entry,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = self.practice() {
            panel.update(cx, |v, cx| v.reopen(entry, w, cx));
            return;
        }
        if !self.can_practice() {
            return;
        }
        if self.popup.is_some() {
            w.focus(&self.focus, cx);
        }
        self.popup = None;
        self.mount_tour(entry, w, cx);
        self.resize_panel(crate::ui::components::tour::preferred_size(), w, cx);
    }

    pub(crate) fn mount_tour(
        &mut self,
        entry: archive::practice::Entry,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = w.focused(cx);
        let dock = self.motion.is_some();
        let panel = cx.new(|cx| archive::practice::Practice::new(entry, dock, w, cx));
        self.action_panel = Some(InlinePanel {
            view: panel.into(),
            scrolls_body: true,
            previous,
            home: self
                .motion
                .as_ref()
                .filter(|_| self.requested != crate::ui::components::tour::preferred_size())
                .and_then(|motion| motion.return_frame()),
            _resize: None,
        });
        cx.notify();
    }

    pub(crate) fn interrupt_practice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.practice() {
            panel.update(cx, |v, cx| v.dismiss(cx));
            self.restore_shelf(w, cx);
        }
    }

    pub(crate) fn restore_shelf(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let previous = self
            .practice()
            .and_then(|_| self.action_panel.as_ref()?.previous.clone());
        let home = self.action_panel.take().and_then(|panel| panel.home);
        w.focus(previous.as_ref().unwrap_or(&self.focus), cx);
        self.resize_to(panel_size(self.expanded), home, w, cx);
    }

    pub(crate) fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup = None;
        self.expanded = !self.expanded;
        self.shelf.set_selection(false);
        self.shelf.cleared = false;
        if self.expanded {
            self.return_to_review = self.review_focus.is_focused(window);
        }
        if !self.expanded
            && self.return_to_review
            && !self.shelf.items.is_empty()
            && self.outgoing.is_none()
        {
            window.focus(&self.review_focus, cx);
        } else {
            window.focus(&self.focus, cx);
        }
        self.resize_panel(panel_size(self.expanded), window, cx);
    }

    pub(crate) fn resize_panel(
        &mut self,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.resize_to(size, None, window, cx);
    }

    fn resize_to(
        &mut self,
        size: Size<Pixels>,
        home: Option<crate::platform::shelf::ReturnFrame>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::platform::shelf::ResizeStyle;
        let style = if self.practice().is_some() || home.is_some() {
            ResizeStyle::Immediate
        } else if self.requested == panel_size(!self.expanded) && size == panel_size(self.expanded)
        {
            ResizeStyle::Crossfade
        } else {
            ResizeStyle::Animated
        };
        self.requested = size;
        if let Some(motion) = &mut self.motion {
            motion.resize(size, style, home, cx);
        } else {
            let size = window.display(cx).map_or(size, |display| {
                let limit = display.visible_bounds().size;
                gpui::size(size.width.min(limit.width), size.height.min(limit.height))
            });
            window.resize(size);
        }
        cx.notify();
    }

    pub(crate) fn collect_results(
        &mut self,
        paths: &[PathBuf],
        selected: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.interrupt_practice(window, cx);
        self.shelf.add_results(paths, selected);
        self.watch_files(window, cx);
        self.refresh_title(window, cx);
        cx.notify();
    }

    pub(crate) fn collect(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.interrupt_practice(window, cx);
        self.popup = None;
        self.dismiss_editor(window, cx);
        let before = self.shelf.items.len();
        let incoming = crate::flow::video::auto::incoming(paths, &self.shelf, cx);
        let skipped = self.shelf.add(paths);
        if !incoming.is_empty() {
            crate::flow::video::auto::collect(self.history_id, &self.shelf, incoming, cx);
        }
        if self.shelf.items.len() != before {
            self.refresh_title(window, cx);
            self.watch_files(window, cx);
        }
        if skipped > 0 {
            warn(window, cx, "add-failed", &counted("skipped", skipped));
        }
        cx.notify();
    }

    pub(crate) fn show_settings(
        &mut self,
        _button: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.popup = None;
        // Keep the title stable while the name field is being edited.
        self.title_task = None;
        let mut displayed = self.settings.clone();
        displayed.name = self.title.clone();
        #[cfg(target_os = "macos")]
        {
            self.options =
                macos::settings::show(&displayed, _button, window, cx, Self::apply_settings);
            if self.options.is_some() {
                return;
            }
        }
        self.editor = Some(cx.new(|cx| settings::ShelfForm::open(displayed, window, cx)));
        cx.notify();
    }
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn shelf_keyboard_opens_selects_cancels_and_restores_focus(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["A.txt", "B.txt"].map(|name| dir.path().join(name));
    for path in &paths {
        std::fs::write(path, "QA").unwrap();
    }
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update(w, |v, cx| {
        v.shelf.add(&paths);
        v.shelf.apply_scan(v.shelf.scan()());
        cx.notify();
    });
    w.run_until_parked();
    w.simulate_keystrokes("tab");
    w.update(|win, cx| {
        assert!(
            !owner.read(cx).focus.is_focused(win),
            "Tab stayed on the Shelf root"
        )
    });
    use crate::ui::components::form::activate_key;
    w.simulate_keystrokes("tab shift-tab tab tab");
    activate_key(w, "enter");
    w.run_until_parked();
    owner.read_with(w, |v, _| {
        assert!(v.expanded, "keyboard did not open Review")
    });
    w.simulate_keystrokes("tab tab tab tab tab tab tab tab");
    activate_key(w, "space");
    w.run_until_parked();
    owner.read_with(w, |v, _| {
        assert_eq!(v.shelf.selection_count(), 1);
        assert!(v.shelf.items[0].selected);
    });
    w.simulate_keystrokes("escape");
    w.run_until_parked();
    w.update(|win, cx| {
        assert!(!owner.read(cx).expanded);
        assert!(
            owner.read(cx).review_focus.is_focused(win),
            "focus lost on collapse"
        );
    });
    activate_key(w, "enter");
    owner.read_with(w, |v, _| assert!(v.expanded));
    owner.update(w, |v, cx| {
        v.popup = Some((ShelfMenu::AllActions, Bounds::default()));
        cx.notify();
    });
    w.simulate_keystrokes("escape");
    owner.read_with(w, |v, _| {
        assert!(matches!(v.popup, Some((ShelfMenu::Actions, _))) && v.expanded)
    });
    w.simulate_keystrokes("escape");
    owner.read_with(w, |v, _| assert!(v.popup.is_none() && v.expanded));
    w.simulate_keystrokes("escape shift-tab shift-tab");
    activate_key(w, "enter");
    cx.run_until_parked();
    cx.update(|cx| assert!(cx.windows().is_empty(), "keyboard did not close Shelf"));
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn shelf_keyboard_falls_back_when_review_disappears(cx: &mut gpui::TestAppContext) {
    let file = tempfile::NamedTempFile::new().unwrap();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update(w, |v, cx| {
        v.shelf.add(&[file.path().to_owned()]);
        v.shelf.apply_scan(v.shelf.scan()());
        cx.notify();
    });
    w.run_until_parked();
    w.simulate_keystrokes("tab tab tab");
    crate::ui::components::form::activate_key(w, "enter");
    owner.update(w, |v, _| {
        assert!(v.expanded && v.return_to_review);
        v.shelf.items.clear();
    });
    w.simulate_keystrokes("escape");
    w.update(|win, cx| assert!(owner.read(cx).focus.is_focused(win)));
    w.simulate_keystrokes("tab");
    crate::ui::components::form::activate_key(w, "enter");
    cx.update(|cx| assert!(cx.windows().is_empty()));
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn shelf_keyboard_keeps_focused_items_visible(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths = (0..6)
        .map(|i| dir.path().join(i.to_string()))
        .collect::<Vec<_>>();
    for path in &paths {
        std::fs::write(path, "QA").unwrap();
    }
    for grid in [false, true] {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|window, cx| {
            owner.update(cx, |v, cx| {
                v.shelf.add(&paths);
                v.shelf.apply_scan(v.shelf.scan()());
                v.grid = grid;
                v.toggle(window, cx);
            })
        });
        w.simulate_resize(size(px(400.), px(264.)));
        w.run_until_parked();
        for (index, selector, keys) in [
            (
                5,
                "shelf-item-5",
                "tab tab tab tab tab tab tab tab tab tab tab tab tab",
            ),
            (
                0,
                "shelf-item-0",
                "shift-tab shift-tab shift-tab shift-tab shift-tab",
            ),
        ] {
            w.simulate_keystrokes(keys);
            crate::ui::components::form::activate_key(w, "space");
            owner.read_with(w, |v, _| {
                assert!(v.shelf.items[index].selected, "grid={grid} index={index}")
            });
            let viewport = w.debug_bounds("shelf-entries").unwrap();
            let item = w.debug_bounds(selector).unwrap();
            let actual = w.update(|win, cx| {
                assert_eq!(owner.read(cx).requested, size(px(400.), px(304.)));
                win.viewport_size()
            });
            assert_eq!(actual, size(px(400.), px(264.)));
            assert!(viewport.top() >= px(0.) && viewport.bottom() <= actual.height);
            assert!(
                item.top() >= viewport.top() && item.bottom() <= viewport.bottom(),
                "grid={grid} index={index} item={item:?} viewport={viewport:?}"
            );
            if index == 5 {
                w.simulate_keystrokes("tab");
                w.run_until_parked();
                let remove = w.debug_bounds("qa-footer-remove").unwrap();
                assert!(remove.left() >= px(0.) && remove.right() <= actual.width);
                assert!(remove.top() >= viewport.bottom() && remove.bottom() <= actual.height);
                w.simulate_keystrokes("shift-tab");
            }
        }
        w.simulate_keystrokes("tab tab tab tab tab tab");
        crate::ui::components::form::activate_key(w, "enter");
        owner.read_with(w, |v, _| {
            assert_eq!(v.shelf.items.len(), 5);
            assert!(v.shelf.items.iter().all(|i| i.path != paths[0]));
        });
        assert!(paths.iter().all(|p| p.is_file()));
        w.update(|win, _| win.remove_window());
    }
}
