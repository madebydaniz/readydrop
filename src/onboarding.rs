mod browse;
mod navigation;
mod setup;
pub(crate) use browse::Entry;
use browse::{Browse, View};

use crate::{
    ShelfWindow,
    shelf::window::ShelfAction,
    ui::components::{
        form,
        tour::{Demo, Labels, Layout},
    },
};
use crate::{flow::ui::setup::LanguagesForm, settings::profile::FirstRun};
use gpui::{Context, FocusHandle, Window, prelude::*, px, rgb};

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

pub(crate) struct Onboarding {
    route: Route,
    language_scroll: gpui::ScrollHandle,
    focus: FocusHandle,
    list_focus: FocusHandle,
    book: Browse,
    play: bool,
    labels: Labels,
    demo: Option<gpui::Entity<Demo>>,
    #[cfg(target_os = "macos")]
    _preferences: gpui::Subscription,
}

impl Onboarding {
    pub(crate) fn new(entry: Entry, dock: bool, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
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
            book: Browse::new(|id| match id {
                "dock" => dock,
                "drag" => drag,
                _ => true,
            }),
            list_focus: cx.focus_handle().tab_stop(true),
            play: true,
            focus,
            labels: Labels::new(),
            demo: None,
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
        if matches!(self.route, Route::Languages { .. }) {
            return;
        }
        let initial = self.route.initial();
        if initial {
            FirstRun::Languages.record(cx);
        }
        self.stop();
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
    }

    pub(crate) fn exit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss(cx);
        if let Some(owner) = w.root::<ShelfWindow>().flatten() {
            owner.update(cx, |v, cx| v.restore_shelf(w, cx));
        }
    }

    fn key(&mut self, event: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if matches!(self.route, Route::Language) && self.language_key(key, w, cx) {
            cx.stop_propagation();
            return;
        }
        let command = key.modifiers.platform || key.modifiers.control;
        if key.key == "escape" && self.route.initial() && matches!(self.route, Route::Touring) {
            self.finish_tour(w, cx);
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

impl Render for Onboarding {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = crate::ui::Palette::window(w);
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
            View::Guide => shell.child(self.guide(colors, w, cx)),
            View::Catalog(topic) => shell.child(self.catalog(topic, layout, colors, cx)),
        }
    }
}

#[cfg(all(test, debug_assertions))]
mod tests;
