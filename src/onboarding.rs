mod browse;
mod navigation;
mod setup;
use crate::{
    ShelfWindow,
    flow::{ocr::models::Languages, ui::setup::LanguagesForm},
    platform::clipboard,
    settings::profile::{FirstRun, Profile, SetupIssue},
    shelf::window::ShelfAction,
    ui::components::{
        form,
        tour::{Demo, Labels, Layout, scenes},
    },
};
pub(crate) use browse::Entry;
use browse::{Browse, View};
use gpui::{Context, FocusHandle, Window, prelude::*, px, rgb};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Route {
    Language,
    Theme,
    Welcome,
    Touring,
    Languages,
    Permissions,
    Completion,
}

impl Route {
    fn allows(self, next: Self) -> bool {
        use Route::*;
        matches!(
            (self, next),
            (Language, Theme | Completion)
                | (Theme, Welcome | Completion)
                | (Welcome, Touring | Languages | Completion)
                | (Touring, Languages)
                | (Languages, Permissions | Completion)
                | (Permissions, Completion)
        )
    }
}

// Store only visited screens and choices. Never resume a job or cache an OS grant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Progress {
    path: Vec<Route>,
    short: bool,
    lesson: String,
    topic: Option<usize>,
    selected: Option<Languages>,
}
impl Progress {
    pub(crate) fn valid(&self) -> bool {
        self.path.first() == Some(&Route::Language)
            && self.path.windows(2).all(|s| s[0].allows(s[1]))
    }

    fn start(entry: Entry, cx: &gpui::App) -> Self {
        use Route::*;
        let mut path = vec![match entry {
            Entry::Quick => Touring,
            Entry::Setup => Languages,
            _ => Language,
        }];
        if entry == Entry::Resume
            && let Some(marker) = cx
                .try_global::<Profile>()
                .and_then(|p| FirstRun::resume(&p.dir))
        {
            match marker {
                FirstRun::Languages => path.extend([Theme, Welcome, Languages]),
                FirstRun::InProgress(saved) => return saved,
                _ => {}
            }
        }
        Self {
            path,
            short: true,
            lesson: String::new(),
            topic: None,
            selected: None,
        }
    }

    fn needs_permissions(cx: &gpui::App) -> bool {
        matches!(
            clipboard::access(cx),
            Some(
                clipboard::Access::Default | clipboard::Access::Ask | clipboard::Access::AlwaysDeny
            )
        )
    }

    fn prune_permissions(&mut self, cx: &gpui::App) -> bool {
        if !self.path.contains(&Route::Permissions) || Self::needs_permissions(cx) {
            return false;
        }
        self.path.retain(|step| *step != Route::Permissions);
        true
    }

    fn step(&self) -> Route {
        *self.path.last().expect("a setup path has an initial step")
    }
}

pub(crate) struct Onboarding {
    initial: bool,
    progress: Progress,
    form: Option<gpui::Entity<LanguagesForm>>,
    closed: bool,
    write_failed: bool,
    recovery: Option<SetupIssue>,
    success_art: bool,
    language_scroll: gpui::ScrollHandle,
    focus: FocusHandle,
    list_focus: FocusHandle,
    book: Browse,
    play: bool,
    labels: Labels,
    demo: Option<gpui::Entity<Demo>>,
    _activation: gpui::Subscription,
    #[cfg(target_os = "macos")]
    _preferences: gpui::Subscription,
}

impl Onboarding {
    pub(crate) fn new(entry: Entry, dock: bool, w: &mut Window, cx: &mut Context<Self>) -> Self {
        #[cfg(target_os = "linux")]
        let drag = crate::platform::x11_drag(cx);
        #[cfg(not(target_os = "linux"))]
        let drag = true;
        let progress = Progress::start(entry, cx);
        let mut book = Browse::new(|id| match id {
            "dock" => dock,
            "drag" => drag,
            _ => true,
        });
        book.restore(&progress);
        let mut panel = Self {
            initial: matches!(entry, Entry::Welcome | Entry::Resume | Entry::Recovery),
            recovery: (entry == Entry::Recovery).then(|| {
                FirstRun::read(&cx.global::<Profile>().dir)
                    .err()
                    .unwrap_or(SetupIssue::Access)
            }),
            success_art: false,
            progress,
            book,
            closed: false,
            write_failed: false,
            form: None,
            language_scroll: gpui::ScrollHandle::new(),
            list_focus: cx.focus_handle().tab_stop(true),
            play: true,
            focus: cx.focus_handle(),
            labels: Labels::new(),
            demo: None,
            _activation: cx.observe_window_activation(w, |v, w, cx| {
                if w.is_window_active() && v.progress.step() == Route::Permissions {
                    w.focus(&v.focus, cx);
                    cx.notify();
                }
            }),
            #[cfg(target_os = "macos")]
            _preferences: cx
                .observe_global::<crate::settings::activation::Activation>(|_, cx| cx.notify()),
        };
        panel.restore_step(w, cx);
        panel
    }

    fn remember(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.initial && !self.closed {
            let failed = !FirstRun::InProgress(self.progress.clone()).record(cx);
            if failed && !self.write_failed && self.progress.step() != Route::Completion {
                crate::warn(w, cx, "pref-save-failed", &crate::i18n::tr("setup-state"));
            }
            self.write_failed = failed;
        }
    }

    fn restore_step(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let pending = self.progress.step() == Route::Permissions;
        if self.progress.prune_permissions(cx) {
            if pending {
                self.progress.path.push(Route::Completion);
            }
            self.remember(w, cx);
        }
        self.enter(w, cx);
    }

    fn enter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.demo = None;
        self.form = None;
        self.play = true;
        if self.recovery.is_some() {
            w.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        match self.progress.step() {
            Route::Languages => {
                let owner = cx.weak_entity();
                let form = cx
                    .new(|cx| LanguagesForm::open(owner, self.initial, self.progress.selected, cx));
                w.focus(&form.read(cx).focus.clone(), cx);
                self.form = Some(form);
            }
            Route::Language => {
                self.language_scroll
                    .scroll_to_item(Self::language_index(cx));
                w.focus(&self.list_focus, cx);
            }
            _ => w.focus(&self.focus, cx),
        }
        cx.notify();
    }

    fn next(&mut self, step: Route, w: &mut Window, cx: &mut Context<Self>) {
        if self.closed || !self.initial || !self.progress.step().allows(step) {
            return;
        }
        if step == Route::Completion {
            self.progress.prune_permissions(cx);
        }
        self.progress.path.push(step);
        self.remember(w, cx);
        self.enter(w, cx);
    }

    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.closed && self.progress.path.len() > 1 {
            self.progress.path.pop();
            self.progress.prune_permissions(cx);
            self.remember(w, cx);
            self.enter(w, cx);
        }
    }

    pub(crate) fn owns_setup(&self, id: gpui::EntityId) -> bool {
        !self.closed
            && self
                .form
                .as_ref()
                .is_some_and(|form| form.entity_id() == id)
    }

    pub(crate) fn selection(
        &mut self,
        id: gpui::EntityId,
        selected: Languages,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.owns_setup(id) {
            self.progress.selected = Some(selected);
            self.remember(w, cx);
        }
    }

    pub(crate) fn leave_ocr(
        &mut self,
        id: gpui::EntityId,
        selected: Languages,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.owns_setup(id) {
            return;
        }
        self.progress.selected = Some(selected);
        if !self.initial {
            self.exit(w, cx);
        } else if back {
            self.back(w, cx);
        } else if Progress::needs_permissions(cx) {
            self.next(Route::Permissions, w, cx);
        } else {
            self.next(Route::Completion, w, cx);
        }
    }

    pub(crate) fn dismiss(&mut self) {
        self.closed = true;
        self.form = None;
        self.demo = None;
    }

    fn recover(&mut self, restart: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.closed || self.recovery.is_none() {
            return;
        }
        let dir = &cx.global::<Profile>().dir;
        let result = if restart {
            let Some(SetupIssue::Corrupt(bytes)) = &self.recovery else {
                return;
            };
            FirstRun::restart(dir, bytes).map(|_| Some(FirstRun::Welcome))
        } else {
            crate::app::retry_setup(dir)
        };
        match result {
            Err(issue) => self.recovery = Some(issue),
            Ok(None | Some(FirstRun::Completed | FirstRun::Skipped)) => {
                self.initial = false;
                self.exit(w, cx);
                return;
            }
            Ok(Some(_)) => {
                self.recovery = None;
                self.progress = Progress::start(Entry::Resume, cx);
                self.book.restore(&self.progress);
            }
        }
        self.restore_step(w, cx);
    }

    fn done(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.closed || !self.initial || self.progress.step() != Route::Completion {
            return;
        }
        if !FirstRun::Completed.record(cx) {
            self.write_failed = true;
            cx.notify();
            return;
        }
        self.initial = false;
        self.exit(w, cx);
    }

    fn exit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        self.dismiss();
        if self.initial {
            crate::close_panel(w, cx);
        } else if let Some(owner) = w.root::<ShelfWindow>().flatten() {
            owner.update(cx, |v, cx| v.restore_shelf(w, cx));
        }
    }

    fn key(&mut self, event: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let step = self.progress.step();
        let command = key.modifiers.platform || key.modifiers.control;
        if (self.recovery.is_none() && step == Route::Language && self.language_key(key, w, cx))
            || (step == Route::Touring
                && !command
                && !key.modifiers.alt
                && !key.modifiers.shift
                && self.browse_key(&key.key, w, cx))
        {
            cx.stop_propagation();
            return;
        }
        match key.key.as_str() {
            "tab" => form::tab(key.modifiers.shift, w, cx),
            "escape" if self.initial && step != Route::Language => self.back(w, cx),
            "escape" => self.exit(w, cx),
            "w" if command => self.exit(w, cx),
            "n" | "v" if command && self.initial => {}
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
        if let Some(issue) = &self.recovery {
            let (title, hint) = match issue {
                SetupIssue::Corrupt(_) => ("setup-corrupt", "setup-backup-note"),
                SetupIssue::Access => ("setup-unreadable", "setup-state"),
                SetupIssue::Unsupported => ("setup-unsupported", "setup-version-note"),
                SetupIssue::Backup => ("setup-backup-error", "setup-state"),
            };
            let demo = self
                .demo
                .get_or_insert_with(|| cx.new(|cx| Demo::new(w, cx, scenes::NEUTRAL, true)))
                .clone();
            let leading = if matches!(issue, SetupIssue::Corrupt(_)) {
                layout
                    .setup_action("setup-restart", false, true)
                    .on_click(cx.listener(|v, _, w, cx| v.recover(true, w, cx)))
            } else {
                layout
                    .setup_action("cancel", false, true)
                    .on_click(cx.listener(|v, _, w, cx| v.exit(w, cx)))
            };
            let retry = layout
                .setup_action("setup-retry", true, true)
                .on_click(cx.listener(|v, _, w, cx| v.recover(false, w, cx)));
            return shell.child(layout.setup_status(
                colors,
                demo,
                Some((title, hint)),
                layout.setup_footer(leading, retry),
            ));
        }
        match self.progress.step() {
            Route::Language | Route::Theme | Route::Welcome => {
                shell.child(self.intro(layout, colors, cx))
            }
            Route::Languages => shell.children(self.form.clone()),
            Route::Touring => match self.book.view {
                View::Guide => shell.child(self.guide(colors, w, cx)),
                View::Catalog(topic) => shell.child(self.catalog(topic, layout, colors, cx)),
            },
            Route::Permissions | Route::Completion => {
                let permissions = self.progress.step() == Route::Permissions;
                let access = permissions.then(|| clipboard::access(cx)).flatten();
                let success = if permissions {
                    access == Some(clipboard::Access::AlwaysAllow)
                } else {
                    !self.write_failed
                };
                if self.success_art != success {
                    self.success_art = success;
                    self.demo = None;
                }
                let scene = match (permissions, success) {
                    (true, false) => scenes::PERMISSIONS,
                    (true, true) => scenes::ALLOWED,
                    (false, false) => scenes::NEUTRAL,
                    (false, true) => scenes::READY,
                };
                let demo = self
                    .demo
                    .get_or_insert_with(|| cx.new(|cx| Demo::new(w, cx, scene, true)))
                    .clone();
                let back = layout
                    .setup_action("setup-back", false, true)
                    .on_click(cx.listener(|v, _, w, cx| v.back(w, cx)));
                if permissions {
                    let proceed = cx.listener(|v, _, w, cx| v.next(Route::Completion, w, cx));
                    let skip = layout
                        .setup_link("setup-later")
                        .on_click(cx.listener(|v, _, w, cx| v.next(Route::Completion, w, cx)));
                    let next = layout
                        .setup_action("setup-next", true, true)
                        .on_click(proceed);
                    shell.child(layout.permissions(
                        colors,
                        demo,
                        skip,
                        access,
                        layout.setup_footer(back, next),
                    ))
                } else {
                    let done = layout
                        .setup_action(
                            if self.write_failed {
                                "setup-retry-save"
                            } else {
                                "setup-done"
                            },
                            true,
                            true,
                        )
                        .on_click(cx.listener(|v, _, w, cx| v.done(w, cx)));
                    shell.child(
                        layout.setup_status(
                            colors,
                            demo,
                            self.write_failed
                                .then_some(("setup-save-error", "setup-state")),
                            layout.setup_footer(back, done),
                        ),
                    )
                }
            }
        }
    }
}

#[cfg(all(test, debug_assertions))]
mod tests;
