mod files;
mod input;
mod paragraph;
mod rename;
mod render;
use super::{
    plan::{self, Plan},
    writer::{Job, Staging},
    *,
};
use crate::{ShelfWindow, app::recovery, shelf::Source};
pub(crate) use files::open_batch;
use gpui::{
    Bounds, Context, FocusHandle, Window, WindowBounds, WindowHandle, WindowOptions, prelude::*,
    px, size,
};
use input::Editor;
use std::{collections::HashSet, path::Path, time::Duration};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Create,
    Shelf,
    App,
}
#[derive(Clone, Copy, PartialEq)]
enum Field {
    Rename(rename::Input),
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
pub struct Panel {
    owner: Option<WindowHandle<ShelfWindow>>,
    focus: FocusHandle,
    pub(crate) scroll: gpui::ScrollHandle,
    mode: Mode,
    shelf: Overrides,
    use_app_defaults: bool,
    patch: Overrides,
    name: Editor,
    folder: PathBuf,
    sources: Vec<Source>,
    files: Option<files::Sheet>,
    rename: Option<Box<rename::State>>,
    include: HashSet<PathBuf>,
    form: Form,
    pattern: Editor,
    edit_rule: Option<String>,
    field: Option<Field>,
    drag: Option<input::Drag>,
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
}

pub fn open(window: &Window, settings: bool, retry: bool, cx: &mut Context<ShelfWindow>) {
    let Some(owner) = window.window_handle().downcast::<ShelfWindow>() else {
        return;
    };
    if settings {
        open_panel(Mode::Shelf, Some(owner), cx);
        return;
    }
    inline(window, cx, move |w, cx| {
        Panel::for_shelf(owner, Mode::Create, retry, w, cx)
    });
}

fn inline(
    window: &Window,
    cx: &mut Context<ShelfWindow>,
    build: impl FnOnce(&mut Window, &mut Context<Panel>) -> Panel + 'static,
) {
    let shelf = cx.entity();
    window.defer(cx, move |w, cx| {
        if shelf.read(cx).action_panel.is_some() || shelf.read(cx).running.is_some() {
            return;
        }
        let panel = cx.new(|cx| build(w, cx));
        shelf.update(cx, |view, cx| {
            let mut size = panel.read(cx).size(cx);
            view.resize_panel(size, w, cx);
            cx.observe_in(&panel, w, move |view, panel, w, cx| {
                let next = panel.read(cx).size(cx);
                if size != next && view.action_panel.as_ref() == Some(&panel) {
                    size = next;
                    view.resize_panel(next, w, cx);
                }
            })
            .detach();
            view.action_panel = Some(panel);
            cx.notify();
        });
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
        Self {
            owner: None,
            focus: cx.focus_handle(),
            scroll: gpui::ScrollHandle::new(),
            mode: Mode::App,
            shelf: Overrides::default(),
            use_app_defaults: false,
            patch: Overrides::default(),
            name: Editor::default(),
            folder: PathBuf::new(),
            sources: vec![],
            files: None,
            rename: None,
            include: HashSet::new(),
            form: Form::default(),
            pattern: Editor::default(),
            edit_rule: None,
            field: None,
            drag: None,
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
        }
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
            cx.observe(&entity, |this, shelf, cx| {
                let overrides = &shelf.read(cx).archive;
                if !this.use_app_defaults && this.shelf != *overrides && !this.busy() {
                    this.shelf.clone_from(overrides);
                    this.refresh_inherited(cx);
                }
            })
            .detach();
        }
        if mode == Mode::Shelf {
            cx.observe_release_in(&entity, window, |this, _, w, cx| {
                this.drag = None;
                crate::close_panel(w, cx);
            })
            .detach();
            let weak = cx.weak_entity();
            window.on_window_should_close(cx, move |w, cx| {
                let _ = weak.update(cx, |this, cx| this.close(w, cx));
                false
            });
        }
        cx.on_release(|this, _| this.progress.cancel()).detach();
        cx.observe_global::<Defaults>(|this, cx| {
            if !this.busy() {
                this.refresh_inherited(cx);
            }
        })
        .detach();
        panel.prepare(cx);
        panel
    }

    fn busy(&self) -> bool {
        matches!(self.phase, Phase::Writing(_))
            || self.rename.as_ref().is_some_and(|r| r.busy)
            || matches!(self.files, Some(files::Sheet::Trashing))
    }
    fn size(&self, cx: &App) -> gpui::Size<gpui::Pixels> {
        if let Some(sheet) = &self.files {
            return sheet.size(self.sources.len());
        }
        if let Some(state) = &self.rename {
            return state.size(self.error.is_some());
        }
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
                self.drag = None;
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
        self.drag = None;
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
        cx.spawn(async move |this, cx| {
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
        })
        .detach();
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
            self.drag = None;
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
                    Self::restore_shelf(view, w, cx);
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

    fn restore_shelf(view: &mut ShelfWindow, w: &mut Window, cx: &mut Context<ShelfWindow>) {
        view.action_panel = None;
        w.focus(&view.focus, cx);
        view.resize_panel(crate::panel_size(view.expanded), w, cx);
    }

    fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        self.progress.cancel();
        if self.busy() {
            cx.notify();
        } else if let Some(shelf) = w.root::<ShelfWindow>().flatten() {
            shelf.update(cx, |view, cx| Self::restore_shelf(view, w, cx));
        } else {
            crate::close_panel(w, cx);
        }
    }
    fn choose(&mut self, window: &Window, cx: &mut Context<Self>) {
        let response = crate::transfer::choose_folder(window, cx, "arc-destination");
        cx.spawn(async move |this, cx| {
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
        })
        .detach();
    }
}

#[cfg(test)]
#[gpui::test]
fn writer_waits_for_a_committed_checkpoint(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes.txt");
    let output = dir.path().join("notes.zip");
    let parent = dir.path().join("state");
    let db = parent.join("history.json");
    fs::write(&input, "data").unwrap();
    cx.update(|cx| recovery::install(cx, db.clone()));
    let (owner, window) = cx.add_window_view(ShelfWindow::new);
    window.update(|w, cx| {
        owner.update(cx, |s, cx| {
            s.shelf.add(&[input]);
            s.perform(crate::ShelfAction::Archive, w, cx);
        });
    });
    window.run_until_parked();
    let panel = window.update(|_, cx| owner.read(cx).action_panel.clone().unwrap());
    window.update(|_, cx| {
        panel.update(cx, |p, _| {
            p.folder = dir.path().to_owned();
            p.show_in = ShowIn::Current;
        });
    });
    let attempt = |window: &mut gpui::VisualTestContext| {
        window.executor().advance_clock(Duration::from_millis(150));
        window.run_until_parked();
        let starts = window.update(|w, cx| {
            panel.update(cx, |p, cx| {
                p.start(w, cx);
                assert!(p.busy());
                assert!(owner.read(cx).running.is_some());
                p.progress.writer_starts.clone()
            })
        });
        window.run_until_parked();
        window.update(|_, cx| {
            let shelf = owner.read(cx);
            assert!(shelf.running.is_none() && shelf.retry.is_none());
        });
        assert!(fs::read_dir(dir.path()).unwrap().all(|e| {
            e.unwrap()
                .path()
                .extension()
                .is_none_or(|ext| ext != "part")
        }));
        starts.load(Ordering::SeqCst)
    };

    fs::write(&parent, "not a directory").unwrap();
    for superseded in [false, true] {
        if superseded {
            fs::remove_file(&parent).unwrap();
            window.update(|_, cx| recovery::supersede_next_snapshot(cx));
        }
        assert_eq!(attempt(window), 0);
        assert!(!output.exists());
        window.update(|_, cx| {
            assert_eq!(owner.read(cx).action_panel.as_ref(), Some(&panel));
            panel.update(cx, |p, cx| {
                assert!(!p.busy() && matches!(p.phase, Phase::Failed));
                assert!(p.error.is_some() && p.plan.is_none());
                if superseded {
                    assert_eq!(p.error, Some(tr("history-error")));
                }
                p.error = None;
                p.prepare(cx);
            });
        });
    }

    assert_eq!(attempt(window), 1);
    let mut zip = zip::ZipArchive::new(fs::File::open(output).unwrap()).unwrap();
    assert_eq!(zip.by_name("notes.txt").unwrap().size(), 4);
    window.update(|_, cx| assert!(owner.read(cx).action_panel.is_none()));
}

#[cfg(test)]
#[gpui::test]
fn archive_requires_a_folder_and_returns_to_the_same_shelf(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes.txt");
    std::fs::write(&input, "data").unwrap();
    let (owner, window) = cx.add_window_view(ShelfWindow::new);
    window.update(|w, cx| {
        owner.update(cx, |s, cx| {
            s.shelf.add(&[input]);
            s.shelf.items[0].selected = true;
            s.expanded = true;
            s.perform(crate::ShelfAction::Archive, w, cx);
        })
    });
    window.run_until_parked();
    window.executor().advance_clock(Duration::from_millis(150));
    window.run_until_parked();
    window.update(|w, cx| {
        assert_eq!(cx.windows().len(), 1);
        let panel = owner.read(cx).action_panel.clone().unwrap();
        panel.update(cx, |p, cx| {
            assert!(p.plan.is_some());
            assert!(p.output(&p.options(cx)).is_none());
            p.start(w, cx);
            assert!(!p.busy());
            assert!(owner.read(cx).running.is_none());
            p.folder = dir.path().join("Chosen");
            p.change(
                Overrides {
                    format: Some(Format::SevenZip),
                    ..Default::default()
                },
                cx,
            );
            assert_eq!(
                p.output(&p.options(cx)),
                Some(dir.path().join("Chosen/notes.7z"))
            );
            p.close(w, cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let view = owner.read(cx);
        assert!(view.action_panel.is_none());
        assert!(view.expanded && view.shelf.items[0].selected);
    });
}

#[cfg(all(test, debug_assertions))]
fn click(w: &mut gpui::VisualTestContext, key: &'static str) {
    let bounds = w
        .debug_bounds(key)
        .unwrap_or_else(|| panic!("missing {key}"));
    w.simulate_click(bounds.center(), Default::default());
    w.run_until_parked();
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn inline_shelf_drags_from_header_and_form_but_not_controls(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes.txt");
    std::fs::write(&input, "data").unwrap();
    let (owner, window) = cx.add_window_view(ShelfWindow::new);
    window.update(|w, cx| {
        owner.update(cx, |s, cx| {
            s.shelf.add(&[input]);
            s.perform(crate::ShelfAction::Archive, w, cx);
        })
    });
    window.run_until_parked();
    window.simulate_resize(size(px(410.), px(288.)));
    let name = window.debug_bounds("arc-name").unwrap().center();
    let back = window.debug_bounds("arc-return").unwrap().center();
    let drag = |w: &mut gpui::VisualTestContext, start: gpui::Point<gpui::Pixels>| {
        let end = start + gpui::point(px(18.), px(5.));
        w.simulate_mouse_down(start, gpui::MouseButton::Left, Default::default());
        w.simulate_mouse_move(end, gpui::MouseButton::Left, Default::default());
        w.simulate_mouse_up(end, gpui::MouseButton::Left, Default::default());
    };
    drag(window, gpui::point(px(150.), back.y));
    drag(window, gpui::point(px(40.), name.y));
    assert_eq!(owner.read_with(window, |s, _| s.move_requests), 2);
    drag(window, name);
    for key in ["arc-manual", "arc-more", "arc-return"] {
        let button = window.debug_bounds(key).unwrap().center();
        window.simulate_click(button, Default::default());
        window.run_until_parked();
    }
    assert!(owner.read_with(window, |s, _| s.move_requests == 2
        && s.action_panel.is_none()));
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn password_eye_toggles_both_fields_without_moving_the_shelf(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes.txt");
    std::fs::write(&input, "data").unwrap();
    let (owner, window) = cx.add_window_view(ShelfWindow::new);
    window.update(|w, cx| {
        owner.update(cx, |s, cx| {
            s.shelf.add(&[input]);
            s.perform(crate::ShelfAction::Archive, w, cx);
        })
    });
    window.run_until_parked();
    window.simulate_resize(size(px(410.), px(330.)));
    let manual = window.debug_bounds("arc-manual").unwrap();
    window.simulate_click(manual.center(), Default::default());
    window.simulate_keystrokes("a b c tab a b c");
    for (key, visible) in [("arc-show", true), ("arc-hide", false)] {
        let eye = window.debug_bounds(key).unwrap();
        assert_eq!(eye.size.width, px(28.));
        window.simulate_click(eye.center(), Default::default());
        window.update(|_, cx| {
            let shelf = owner.read(cx);
            let panel = shelf.action_panel.as_ref().unwrap().read(cx);
            assert_eq!(shelf.move_requests, 0);
            assert_eq!(panel.form.visible, visible);
            assert!(panel.field == Some(Field::Confirm));
            assert!(&*panel.form.password == "abc" && &*panel.form.confirm == "abc");
        });
    }
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn password_eye_toggles_in_app_settings(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        install(cx, dir.path().join("archives.json"));
        cx.global_mut::<Defaults>().options.protection = Protection::Saved;
    });
    let (panel, window) = cx.add_window_view(|_, cx| Panel::defaults(cx));
    window.simulate_resize(size(px(500.), px(600.)));
    window.run_until_parked();
    let edit = window.debug_bounds("arc-change").unwrap();
    window.simulate_click(edit.center(), Default::default());
    for (key, visible) in [("arc-show", true), ("arc-hide", false)] {
        let eye = window.debug_bounds(key).unwrap();
        window.simulate_click(eye.center(), Default::default());
        window.update(|_, cx| assert_eq!(panel.read(cx).form.visible, visible));
    }
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn inline_manual_password_and_result_shelves(cx: &mut gpui::TestAppContext) {
    use std::{fs, io::Read};
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes.txt");
    let history_path = dir.path().join("history.json");
    let defaults = dir.path().join("archives.json");
    fs::write(&input, "data").unwrap();
    cx.update(|cx| {
        install(cx, defaults.clone());
        recovery::install(cx, history_path.clone());
    });
    let (owner, window) = cx.add_window_view(ShelfWindow::new);
    window.update(|w, cx| {
        owner.update(cx, |s, cx| {
            s.shelf.add(&[input]);
            s.perform(crate::ShelfAction::Archive, w, cx);
        })
    });
    window.run_until_parked();
    window.simulate_resize(size(px(410.), px(288.)));
    assert!(window.debug_bounds("arc-contents").is_none());
    assert!(window.debug_bounds("arc-ask").is_none());
    assert!(window.debug_bounds("arc-use-default").is_none());
    window.update(|_, cx| {
        let options = &mut cx.global_mut::<Defaults>().options;
        options.protection = Protection::Saved;
        options.compression = Compression::Fast;
        options.format = Format::SevenZip;
    });
    window.run_until_parked();
    assert!(window.debug_bounds("arc-use-default").is_some());
    let manual = window.debug_bounds("arc-manual").unwrap();
    window.simulate_click(manual.center(), Default::default());
    let panel = window.update(|_, cx| owner.read(cx).action_panel.clone().unwrap());
    window.update(|_, cx| {
        panel.update(cx, |p, cx| {
            assert_eq!(p.options(cx).protection, Protection::Ask);
            assert_eq!(p.options(cx).compression, Compression::Fast);
            assert_eq!(p.options(cx).format, Format::SevenZip);
            p.folder = dir.path().to_owned();
            p.show_in = ShowIn::Current;
            p.change(
                Overrides {
                    format: Some(Format::Zip),
                    ..Default::default()
                },
                cx,
            );
            p.form.password = "manual-test-only".to_owned().into();
        })
    });
    window.executor().advance_clock(Duration::from_millis(150));
    window.run_until_parked();
    window.update(|w, cx| {
        panel.update(cx, |p, cx| {
            p.start(w, cx);
            assert!(!p.busy());
            assert!(p.error.is_some());
            p.form.confirm = "manual-test-only".to_owned().into();
            p.start(w, cx);
            assert!(p.busy());
            assert!(p.form.password.is_empty() && p.form.confirm.is_empty());
        })
    });
    window.run_until_parked();
    let output = dir.path().join("notes.zip");
    let mut zip = zip::ZipArchive::new(fs::File::open(&output).unwrap()).unwrap();
    assert!(zip.by_name("notes.txt").is_err());
    let mut contents = String::new();
    zip.by_name_decrypt("notes.txt", b"manual-test-only")
        .unwrap()
        .read_to_string(&mut contents)
        .unwrap();
    assert_eq!(contents, "data");
    assert!(
        !fs::read_to_string(history_path)
            .unwrap()
            .contains("manual-test-only")
    );
    assert!(!defaults.exists());
    window.update(|w, cx| {
        assert_eq!(
            cx.global::<Defaults>().options.protection,
            Protection::Saved
        );
        assert_eq!(cx.global::<Defaults>().options.format, Format::SevenZip);
        owner.update(cx, |view, cx| {
            assert!(view.action_panel.is_none() && view.running.is_none());
            assert_eq!(view.shelf.items.len(), 2);
            assert!(view.shelf.items.iter().any(|i| i.path == output));
            ShowIn::New.present(output.clone(), view, w, cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(cx.windows().len(), 2);
        assert!(
            cx.windows()
                .into_iter()
                .filter_map(|w| w.downcast::<ShelfWindow>())
                .filter_map(|w| w.read(cx).ok())
                .any(|v| v.shelf.items.len() == 1 && v.shelf.items[0].path == output)
        );
    });
}

#[cfg(all(test, not(target_os = "macos")))]
#[gpui::test]
fn app_settings_open_independently_of_the_archive_window(cx: &mut gpui::TestAppContext) {
    let owner = cx.add_window(ShelfWindow::new);
    owner
        .update(cx, |_, w, cx| open(w, false, false, cx))
        .unwrap();
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(open_settings);
        cx.run_until_parked();
    }
    cx.update(|cx| {
        let panels = cx
            .windows()
            .into_iter()
            .filter_map(|w| w.downcast::<Panel>())
            .map(|w| {
                let p = w.read(cx).unwrap();
                (p.mode, p.owner)
            })
            .collect::<Vec<_>>();
        assert_eq!(panels.len(), 1);
        assert!(owner.read(cx).unwrap().action_panel.is_some());
        assert!(panels.contains(&(Mode::App, None)));
    });
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn exclusion_tags_add_edit_toggle_remove_and_reset(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archives.json");
    cx.update(|cx| {
        install(cx, path.clone());
        cx.global_mut::<Defaults>().options.exclusions.rules = vec![Rule::new("cache/")];
    });
    let (panel, window) = cx.add_window_view(|w, cx| {
        let mut panel = Panel::defaults(cx);
        panel.focus_field(Field::Pattern, w, cx);
        panel
    });
    window.simulate_resize(size(px(520.), px(606.)));
    window.run_until_parked();
    let saved = || Defaults::load(path.clone()).options.exclusions;
    window.simulate_keystrokes(". g i t enter");
    assert_eq!(saved().rules[1], Rule::new(".git"));
    window.simulate_keystrokes("* . l o g");
    let add = window.debug_bounds("arc-add").unwrap();
    window.simulate_click(add.center(), Default::default());
    assert_eq!(saved().rules[2], Rule::new("*.log"));
    window.simulate_keystrokes(". g i t enter");
    assert_eq!(saved().rules.len(), 3);
    window.update(|_, cx| {
        assert_eq!(panel.read(cx).error, Some(tr("arc-duplicate-rule")));
    });
    let toggle = window.debug_bounds("arc-toggle-0").unwrap();
    window.simulate_click(toggle.center(), Default::default());
    assert!(!saved().rules[0].enabled);
    let edit = window.debug_bounds("arc-edit-2").unwrap();
    window.simulate_click(edit.center(), Default::default());
    let remove = window.debug_bounds("arc-remove-0").unwrap();
    window.simulate_click(remove.center(), Default::default());
    window.simulate_keystrokes("t m p / enter");
    assert_eq!(saved().rules, [Rule::new(".git"), Rule::new("tmp/")]);
    let reset = window.debug_bounds("arc-reset-rules").unwrap();
    window.simulate_click(reset.center(), Default::default());
    assert_eq!(saved(), Exclusions::default());
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn exclusion_tags_wrap_and_edit_the_full_pattern(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let long = format!("{}*.log", "folder/".repeat(34));
    cx.update(|cx| {
        install(cx, dir.path().join("archives.json"));
        cx.global_mut::<Defaults>().options.exclusions.rules = vec![
            Rule::new(&long),
            Rule::new("another-directory/"),
            Rule::new("tmp/"),
        ];
    });
    let (panel, window) = cx.add_window_view(|_, cx| Panel::defaults(cx));
    window.simulate_resize(size(px(460.), px(606.)));
    window.run_until_parked();
    let name = window.debug_bounds("arc-edit-0").unwrap();
    let remove = window.debug_bounds("arc-remove-0").unwrap();
    let next = window.debug_bounds("arc-edit-1").unwrap();
    assert!(remove.right() <= px(460.));
    assert!(name.bottom() <= next.top());
    window.simulate_click(name.center(), Default::default());
    window.update(|_, cx| assert_eq!(&*panel.read(cx).pattern, long.as_str()));
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn shelf_panels_keep_app_defaults_read_only(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archives.json");
    let file = dir.path().join("input.txt");
    std::fs::write(&file, "data").unwrap();
    cx.update(|cx| {
        install(cx, path.clone());
        recovery::install(cx, dir.path().join("history.json"));
    });
    let owner = cx.add_window(ShelfWindow::new);
    owner.update(cx, |s, _, _| s.shelf.add(&[file])).unwrap();
    let mut shelf_cx = cx.clone();
    let (create, window) =
        cx.add_window_view(|w, cx| Panel::for_shelf(owner, Mode::Create, false, w, cx));
    window.simulate_resize(size(px(520.), px(606.)));
    window.run_until_parked();
    let more = window.debug_bounds("arc-more").unwrap();
    window.simulate_click(more.center(), Default::default());
    let format = window.debug_bounds("7z").unwrap();
    window.simulate_click(format.center(), Default::default());
    assert!(window.debug_bounds("archives").is_none());
    assert!(window.debug_bounds("arc-save-app").is_none());
    assert!(window.debug_bounds("arc-save-shelf").is_none());
    assert!(window.debug_bounds("arc-shelf").is_none());
    window.update(|_, cx| {
        assert_eq!(create.read(cx).options(cx).format, Format::SevenZip);
        assert_eq!(owner.read(cx).unwrap().archive, Overrides::default());
    });
    assert!(!path.exists());

    let (shelf, settings) =
        shelf_cx.add_window_view(|w, cx| Panel::for_shelf(owner, Mode::Shelf, false, w, cx));
    assert!(settings.debug_bounds("archives").is_none());
    assert!(settings.debug_bounds("arc-save-app").is_none());
    let fast = settings.debug_bounds("arc-fast").unwrap();
    settings.simulate_click(fast.center(), Default::default());
    settings.update(|_, cx| {
        assert_eq!(shelf.read(cx).options(cx).compression, Compression::Fast);
        assert_eq!(create.read(cx).options(cx).compression, Compression::Fast);
        assert_eq!(create.read(cx).options(cx).format, Format::SevenZip);
    });
    assert!(!path.exists());

    let reset = window.debug_bounds("arc-reset").unwrap();
    window.simulate_click(reset.center(), Default::default());
    window.update(|_, cx| {
        assert_eq!(create.read(cx).options(cx), Options::default());
        assert_eq!(
            owner.read(cx).unwrap().archive.compression,
            Some(Compression::Fast)
        );
    });
    assert!(!path.exists());

    let (_, app) = cx.add_window_view(|_, cx| Panel::defaults(cx));
    let max = app.debug_bounds("arc-max").unwrap();
    app.simulate_click(max.center(), Default::default());
    let saved = std::fs::read(&path).unwrap();
    assert_eq!(
        Defaults::load(path.clone()).options.compression,
        Compression::Maximum
    );
    app.update(|_, cx| {
        assert_eq!(
            create.read(cx).options(cx).compression,
            Compression::Maximum
        );
        assert_eq!(shelf.read(cx).options(cx).compression, Compression::Fast);
    });
    let reset = settings.debug_bounds("arc-reset").unwrap();
    settings.simulate_click(reset.center(), Default::default());
    settings.update(|_, cx| {
        assert_eq!(owner.read(cx).unwrap().archive, Overrides::default());
        assert_eq!(shelf.read(cx).options(cx).compression, Compression::Maximum);
    });
    assert_eq!(std::fs::read(path).unwrap(), saved);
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
