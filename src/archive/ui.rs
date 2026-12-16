mod fields;
#[cfg(test)]
mod input_tests;
mod render;
#[cfg(test)]
mod tests;
use super::{
    plan::{self, Plan},
    writer::{Job, Staging},
    *,
};
use crate::{ShelfWindow, app::recovery, shelf::Source};

use crate::ui::input::{Editor, FieldKey, Fields, TextForm};
use gpui::{
    Bounds, Context, Window, WindowBounds, WindowHandle, WindowOptions, prelude::*, px, size,
};
use std::{collections::HashSet, path::Path, time::Duration};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Create,
    Shelf,
    App,
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Field {
    Name,
    Pattern,
    Password,
    Confirm,
}
#[derive(Default)]
struct Form {
    password: Editor,
    confirm: Editor,
    visible: bool,
    editing: bool,
}
impl Form {
    fn take(&mut self) -> Result<Secret, String> {
        let value = confirmed(&self.password, &self.confirm)?;
        *self = Self::default();
        Ok(value)
    }
}
#[derive(Clone, Copy, PartialEq, Default)]
enum ShowIn {
    #[default]
    FileManager,
    Current,
    New,
}

impl ShowIn {
    const CHOICES: [(Self, &'static str); 3] = [
        (
            Self::FileManager,
            if cfg!(target_os = "macos") {
                "arc-finder"
            } else {
                "arc-file-manager"
            },
        ),
        (Self::Current, "arc-current"),
        (Self::New, "arc-new"),
    ];

    fn present(
        self,
        output: PathBuf,
        view: &mut ShelfWindow,
        window: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        match self {
            #[cfg(target_os = "macos")]
            Self::FileManager => crate::macos::interaction::reveal(vec![output], cx),
            #[cfg(not(target_os = "macos"))]
            Self::FileManager => cx.defer(move |cx| cx.reveal_path(&output)),
            Self::Current => view.collect(&[output], window, cx),
            Self::New => cx.defer(move |cx| {
                crate::open_window(
                    cx,
                    None,
                    Some(gpui::ExternalPaths([output].into_iter().collect())),
                    false,
                )
            }),
        }
    }
}

enum Phase {
    Idle,
    Preparing,
    Writing(PathBuf),
    Failed,
}
pub(crate) type Panel = TextForm<ArchiveForm, Field>;
pub(crate) struct ArchiveForm {
    owner: Option<WindowHandle<ShelfWindow>>,
    mode: Mode,
    shelf: Overrides,
    use_app_defaults: bool,
    patch: Overrides,
    name: Editor,
    folder: PathBuf,
    sources: Vec<Source>,
    include: HashSet<PathBuf>,
    form: Form,
    pattern: Editor,
    edit_rule: Option<String>,
    expanded: bool,
    message: Option<String>,
    error: Option<String>,
    plan: Option<Arc<Plan>>,
    progress: Progress,
    phase: Phase,
    version: u64,
    detail: usize,
    show_in: ShowIn,
    contents: bool,
    vault_busy: bool,
    scan: Option<gpui::Task<()>>,
    picker: Option<gpui::Task<()>>,
    subscriptions: Vec<gpui::Subscription>,
}

pub fn open(window: &Window, settings: bool, retry: bool, cx: &mut Context<ShelfWindow>) {
    let Some(owner) = window.window_handle().downcast::<ShelfWindow>() else {
        return;
    };
    if settings {
        open_panel(Mode::Shelf, Some(owner), cx);
        return;
    }
    ShelfWindow::inline(window, cx, Panel::size, move |w, cx| {
        Panel::for_shelf(owner, Mode::Create, retry, w, cx)
    });
}

#[cfg(not(target_os = "macos"))]
pub fn open_settings(cx: &mut App) {
    open_panel(Mode::App, None, cx);
}

fn open_panel(mode: Mode, owner: Option<WindowHandle<ShelfWindow>>, cx: &mut App) {
    cx.defer(move |cx| {
        if let Some(active) = cx
            .windows()
            .into_iter()
            .filter_map(|w| w.downcast::<Panel>())
            .find(|w| w.read(cx).is_ok_and(|panel| panel.mode == mode))
        {
            let _ = active.update(cx, |panel, window, cx| {
                window.activate_window();
                if panel.owner != owner {
                    crate::warn(window, cx, "archives", &tr("arc-other-shelf"));
                }
            });
            return;
        }
        let bounds = Bounds::centered(None, size(px(520.), px(606.)), cx);
        cx.activate(true);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                is_resizable: false,
                is_minimizable: false,
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| match owner {
                    Some(owner) => Panel::for_shelf(owner, mode, false, window, cx),
                    None => {
                        let panel = Panel::defaults(cx);
                        window.set_window_title(&format!("ReadyDrop — {}", tr("arc-app-title")));
                        window.focus(&panel.focus, cx);
                        panel
                    }
                })
            },
        )
        .detach_and_log_err(cx);
    });
}

fn basename(name: &str) -> String {
    let name = name.trim().trim_end_matches(['.', ' ']);
    let stem = Path::new(name);
    if stem
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zip") || s.eq_ignore_ascii_case("7z"))
    {
        return stem
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
    }
    name.into()
}

impl Panel {
    pub fn defaults(cx: &mut Context<Self>) -> Self {
        Self::new(
            ArchiveForm {
                owner: None,
                mode: Mode::App,
                shelf: Overrides::default(),
                use_app_defaults: false,
                patch: Overrides::default(),
                name: Editor::default(),
                folder: PathBuf::new(),
                sources: vec![],
                include: HashSet::new(),
                form: Form::default(),
                pattern: Editor::default(),
                edit_rule: None,
                expanded: false,
                message: None,
                error: None,
                plan: None,
                progress: Progress::default(),
                phase: Phase::Idle,
                version: 0,
                detail: 0,
                show_in: ShowIn::default(),
                contents: false,
                vault_busy: false,
                scan: None,
                picker: None,
                subscriptions: Vec::new(),
            },
            cx,
        )
    }
    fn for_shelf(
        owner: WindowHandle<ShelfWindow>,
        mode: Mode,
        retry: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self::defaults(cx);
        window.focus(&panel.focus, cx);
        panel.mode = mode;
        panel.owner = Some(owner);
        let inline = window.root::<ShelfWindow>().flatten();
        if mode == Mode::Shelf {
            window.set_window_title(&tr("arc-shelf-title"));
        }
        let Some(entity) = inline.or_else(|| owner.entity(cx).ok()) else {
            crate::close_panel(window, cx);
            return panel;
        };
        let view = entity.read(cx);
        let selected = view.shelf.selection_count() > 0;
        panel.sources = view
            .shelf
            .items
            .iter()
            .filter(|i| !selected || i.selected)
            .map(|i| i.source())
            .collect();
        panel.shelf = view.archive.clone();
        let first = panel.sources.first();
        let name = if panel.sources.len() == 1 && view.settings.name.is_empty() {
            first
                .and_then(|s| s.path.file_stem())
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_owned()
        } else {
            view.title.clone()
        };
        panel.name = name.replace(['/', ':', '\\'], "-").into();
        if retry && let Some(request) = &view.retry {
            panel.patch = Overrides::from_options(request.options.clone());
            panel.name = request
                .output
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_owned()
                .into();
            match request.restore(&view.shelf) {
                Ok((sources, include)) => {
                    panel.sources = sources;
                    panel.include = include;
                }
                Err(e) => {
                    panel.sources.clear();
                    panel.error = Some(e);
                }
            }
            panel.message = Some(tr("arc-interrupted"));
        }
        if mode == Mode::Create {
            panel
                .subscriptions
                .push(cx.observe(&entity, |this, shelf, cx| {
                    let overrides = &shelf.read(cx).archive;
                    if !this.use_app_defaults && this.shelf != *overrides && !this.busy() {
                        this.shelf.clone_from(overrides);
                        this.refresh_inherited(cx);
                    }
                }));
        }
        if mode == Mode::Shelf {
            panel
                .subscriptions
                .push(cx.observe_release_in(&entity, window, |this, _, w, cx| {
                    this.cancel_drag();
                    crate::close_panel(w, cx);
                }));
            let weak = cx.weak_entity();
            window.on_window_should_close(cx, move |w, cx| {
                let _ = weak.update(cx, |this, cx| this.close(w, cx));
                false
            });
        }
        panel
            .subscriptions
            .push(cx.on_release(|this, _| this.progress.cancel()));
        panel
            .subscriptions
            .push(cx.observe_global::<Defaults>(|this, cx| {
                if !this.busy() {
                    this.refresh_inherited(cx);
                }
            }));
        panel.prepare(cx);
        panel
    }

    fn busy(&self) -> bool {
        matches!(self.phase, Phase::Writing(_))
    }
    fn size(&self, cx: &App) -> gpui::Size<gpui::Pixels> {
        if self.busy() {
            return size(px(410.), px(234.));
        }
        if self.expanded {
            return size(px(484.), px(576.));
        }
        let options = self.options(cx);
        let manual = options.protection == Protection::Ask;
        let note =
            self.error.is_some() || self.message.is_some() || self.invalid(&options, cx).is_some();
        let height = 288. + if manual { 42. } else { 0. } + if note { 42. } else { 0. };
        size(px(410.), px(height))
    }

    fn refresh_inherited(&mut self, cx: &mut Context<Self>) {
        if self.mode == Mode::Create && self.options(cx).protection != Protection::Ask {
            self.form = Form::default();
            if matches!(self.field, Some(Field::Password | Field::Confirm)) {
                self.field = None;
                self.cancel_drag();
            }
        }
        self.prepare(cx);
    }

    fn embedded(&self) -> bool {
        cfg!(target_os = "macos") && self.owner.is_none()
    }
    fn options(&self, cx: &App) -> Options {
        let app = cx
            .try_global::<Defaults>()
            .map(|d| d.options.clone())
            .unwrap_or_default();
        match self.mode {
            Mode::App => app,
            Mode::Shelf => self.shelf.apply(app),
            Mode::Create if self.use_app_defaults => self.patch.apply(app),
            Mode::Create => self.patch.apply(self.shelf.apply(app)),
        }
    }
    fn use_defaults(&mut self, cx: &mut Context<Self>) {
        match self.mode {
            Mode::Create => {
                self.use_app_defaults = true;
                self.patch = Overrides::default();
            }
            Mode::Shelf => {
                self.shelf = Overrides::default();
                self.save_shelf(cx);
            }
            Mode::App => return,
        }
        self.form = Form::default();
        self.clear_rule_draft();
        self.field = None;
        self.cancel_drag();
        self.prepare(cx);
    }
    fn output(&self, options: &Options) -> Option<PathBuf> {
        self.folder.is_absolute().then(|| {
            self.folder.join(format!(
                "{}.{}",
                basename(&self.name),
                options.format.extension()
            ))
        })
    }
    fn prepare(&mut self, cx: &mut Context<Self>) {
        self.progress.cancel();
        self.scan = None;
        self.version += 1;
        self.plan = None;
        self.detail = 0;
        self.contents = false;
        self.phase = Phase::Idle;
        if self.mode != Mode::Create {
            cx.notify();
            return;
        }
        if self.sources.is_empty() {
            self.error.get_or_insert_with(|| tr("missing"));
            self.phase = Phase::Failed;
            cx.notify();
            return;
        }
        self.progress = Progress::default();
        let progress = self.progress.clone();
        let mut sources = self.sources.clone();
        let options = self.options(cx);

        let mut include = self.include.clone();
        let output = self.output(&options);
        let version = self.version;
        self.phase = Phase::Preparing;
        self.scan = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            if progress.check().is_err() {
                return;
            }
            let scan = cx
                .background_spawn(async move {
                    plan::prepare(
                        &mut sources,
                        &options.exclusions,
                        &mut include,
                        output.as_deref().unwrap_or(Path::new("")),
                        &progress,
                    )
                    .map(|plan| (plan.validate(&options).is_err(), plan, sources, include))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.version != version {
                    return;
                }
                match scan {
                    Ok((invalid, plan, sources, include)) => {
                        this.sources = sources;
                        this.include = include;
                        if invalid {
                            this.expanded = true;
                        }
                        this.plan = Some(Arc::new(plan));
                        this.phase = Phase::Idle;
                    }
                    Err(e) => {
                        this.error = Some(e);
                        this.phase = Phase::Failed;
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn save_shelf(&mut self, cx: &mut Context<Self>) {
        if let Some(owner) = self.owner {
            let _ = owner.update(cx, |view, _, cx| {
                view.archive = self.shelf.clone();
                recovery::checkpoint(view, cx);
                cx.notify();
            });
        }
    }
    fn change(&mut self, patch: Overrides, cx: &mut Context<Self>) {
        if patch.protection.is_some() {
            self.form = Form::default();
            self.field = None;
        }
        self.error = None;
        self.message = None;
        match self.mode {
            Mode::Create => self.patch.merge(&patch),
            Mode::Shelf => {
                self.shelf.merge(&patch);
                self.save_shelf(cx);
            }
            Mode::App => {
                let options = patch.apply(self.options(cx));
                if let Err(e) = cx.global_mut::<Defaults>().save(options) {
                    self.error = Some(e.to_string());
                }
            }
        }
        self.prepare(cx);
    }
    fn set_rules(&mut self, rules: Exclusions, cx: &mut Context<Self>) {
        self.change(
            Overrides {
                exclusions: Some(rules),
                ..Default::default()
            },
            cx,
        );
    }
    fn clear_rule_draft(&mut self) {
        self.pattern.clear();
        self.edit_rule = None;
        if self.field == Some(Field::Pattern) {
            self.field = None;
            self.cancel_drag();
        }
        self.error = None;
    }

    fn apply_rule(&mut self, cx: &mut Context<Self>) {
        let pattern = self.pattern.trim().to_owned();
        if let Err(e) = plan::validate(&pattern) {
            self.error = Some(e);
            cx.notify();
            return;
        }
        let mut rules = self.options(cx).exclusions;
        if self.edit_rule.as_ref() == Some(&pattern) {
            self.clear_rule_draft();
            cx.notify();
            return;
        }
        if rules.rules.iter().any(|r| r.pattern == pattern) {
            self.error = Some(tr("arc-duplicate-rule"));
            cx.notify();
            return;
        }
        if let Some(original) = &self.edit_rule {
            let Some(rule) = rules.rules.iter_mut().find(|r| &r.pattern == original) else {
                self.error = Some(tr("arc-rule-changed"));
                cx.notify();
                return;
            };
            rule.pattern = pattern;
        } else if rules.rules.len() < 128 {
            rules.rules.push(Rule::new(pattern));
        } else {
            self.error = Some(tr("arc-rule-limit"));
            cx.notify();
            return;
        }
        self.set_rules(rules, cx);
        if self.error.is_none() {
            self.clear_rule_draft();
            self.field = Some(Field::Pattern);
        }
    }
    fn vault(&mut self, remove: bool, cx: &mut Context<Self>) {
        let value = if remove {
            None
        } else {
            match self.form.take() {
                Ok(v) => Some(v),
                Err(e) => {
                    self.error = Some(e);
                    cx.notify();
                    return;
                }
            }
        };
        self.vault_busy = true;
        self.error = None;
        self.form = Form::default();
        self.field = None;
        let result = cx.background_spawn(async move {
            let entry = credential()?;
            match value {
                Some(password) => entry.set_password(&password),
                None => entry.delete_credential(),
            }
            .map_err(storage_error)
        });
        // A requested credential change must finish even after Preferences closes.
        cx.spawn(async move |this, cx| {
            let outcome = result.await;
            let _ = this.update(cx, |this, cx| {
                this.vault_busy = false;
                match outcome {
                    Ok(()) => {
                        this.message = Some(tr(if remove { "arc-removed" } else { "arc-saved" }))
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn invalid(&self, options: &Options, cx: &App) -> Option<String> {
        if let Some(message) = cx.try_global::<Defaults>().and_then(|d| d.error.clone()) {
            return Some(message);
        }
        let stem = basename(&self.name);
        if stem.is_empty() || stem.contains(['/', '\\', ':']) || stem.chars().any(char::is_control)
        {
            return Some(tr("arc-invalid-name"));
        }
        if !self.pattern.trim().is_empty() {
            return Some(tr("arc-apply-rule"));
        }
        self.plan.as_ref().and_then(|p| p.validate(options).err())
    }
    fn start(&mut self, window: &Window, cx: &mut Context<Self>) {
        let options = self.options(cx);
        if !matches!(self.phase, Phase::Idle) || self.invalid(&options, cx).is_some() {
            return;
        }
        let (Some(owner), Some(plan), Some(output), Some(shelf)) = (
            self.owner,
            self.plan.clone(),
            self.output(&options),
            window.root::<ShelfWindow>().flatten(),
        ) else {
            return;
        };
        let supplied = if options.protection == Protection::Ask {
            match self.form.take() {
                Ok(pw) => Some(pw),
                Err(e) => {
                    self.field = Some(if self.form.password.is_empty() {
                        Field::Password
                    } else {
                        Field::Confirm
                    });
                    self.scroll.set_offset(Default::default());
                    self.error = Some(e);
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        let show_in = self.show_in;
        self.error = None;
        self.message = None;
        self.field = None;
        self.progress = Progress::default();
        self.phase = Phase::Writing(output.clone());
        let progress = self.progress.clone();
        shelf.update(cx, |v, _| v.running = Some(progress.clone()));
        let sources = self.sources.clone();
        let include = self.include.clone();
        let policy = options.protection;
        let dest = output.clone();
        let init = cx.background_spawn(async move {
            let secret = if policy == Protection::Saved {
                let entry = credential()?;
                resolve_password(policy, None, || entry.get_password())?
            } else {
                resolve_password(policy, supplied, || Err(keyring::Error::NoEntry))?
            };
            progress.check().map_err(|e| e.to_string())?;
            let stage = Staging::new(&dest).map_err(|e| e.to_string())?;
            let retry = Retry {
                options: options.clone(),
                inputs: sources
                    .iter()
                    .map(RetryInput::capture)
                    .collect::<Result<_, _>>()?,
                output: dest.clone(),
                include,
                partial: stage.partial.clone(),
            };
            let task = Job {
                plan,
                options,
                output: dest,
                secret,
                progress,
            };
            Ok::<_, String>((task, stage, retry))
        });
        // Keep staging cleanup alive after the shelf signals cancellation on close.
        cx.spawn(async move |this, cx| {
            let result = async {
                let (task, stage, retry) = init.await?;
                let save = owner
                    .update(cx, |view, _, cx| {
                        view.retry = Some(retry);
                        recovery::snapshot(view, cx)
                    })
                    .ok()
                    .flatten()
                    .ok_or_else(|| tr("history-error"))?;
                // A later snapshot need not contain this job's retry data.
                if save.await.map_err(|e| e.to_string())? != crate::history::SaveOutcome::Committed
                {
                    return Err(tr("history-error"));
                }
                cx.background_spawn(async move {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task.run(stage)))
                        .unwrap_or_else(|_| Err(tr("arc-failed")))
                })
                .await
            }
            .await;
            let _ = owner.update(cx, |view, w, cx| {
                view.running = None;
                view.retry = None;
                if result.is_ok() {
                    view.restore_shelf(w, cx);
                    show_in.present(output, view, w, cx);
                }
                recovery::checkpoint(view, cx);
                cx.notify();
            });
            if let Err(e) = result {
                let _ = this.update(cx, |this, cx| {
                    this.phase = Phase::Failed;
                    this.plan = None;
                    this.error = Some(if this.progress.check().is_err() {
                        tr("arc-cancelled")
                    } else {
                        e
                    });
                    this.scroll.set_offset(Default::default());
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.cancel_drag();
        self.progress.cancel();
        if self.busy() {
            cx.notify();
        } else if let Some(shelf) = w.root::<ShelfWindow>().flatten() {
            shelf.update(cx, |view, cx| view.restore_shelf(w, cx));
        } else {
            crate::close_panel(w, cx);
        }
    }
    fn choose(&mut self, window: &Window, cx: &mut Context<Self>) {
        let response = crate::transfer::choose_folder(window, cx, "arc-destination");
        self.picker = Some(cx.spawn(async move |this, cx| {
            let result = response.await;
            let _ = this.update(cx, |s, cx| {
                if s.busy() {
                    return;
                }
                match result {
                    Ok(Some(dir)) => {
                        s.folder = dir;
                        s.error = None;
                        s.prepare(cx);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        s.error = Some(error);
                        cx.notify();
                    }
                }
            });
        }));
    }
}

#[cfg(test)]
impl Panel {
    pub(super) fn check_retry(&self, moved: &Path, output: &Path, cx: &App) {
        assert!(self.output(&self.options(cx)).is_none());
        assert_eq!(&*self.name, output.file_stem().unwrap().to_str().unwrap());
        assert_eq!(self.sources.len(), 1);
        assert_eq!(self.options(cx).protection, Protection::Ask);
        assert_eq!(self.options(cx).compression, Compression::Balanced);
        assert!(!self.busy());
        #[cfg(target_os = "macos")]
        {
            assert_eq!(
                self.sources[0].path.canonicalize().unwrap(),
                moved.canonicalize().unwrap()
            );
            assert!(self.include.contains(&self.sources[0].path));
            let plan = self.plan.as_ref().expect("retry preview");
            assert_eq!(plan.entries.len(), 1);
            assert_eq!(plan.entries[0].source, self.sources[0].path);
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_ne!(self.sources[0].path, moved);
            assert!(self.plan.is_none());
            assert!(self.error.as_ref().unwrap().contains(&tr("missing")));
        }
    }
}
