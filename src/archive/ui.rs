mod input;
mod paragraph;
mod render;
use super::{
    plan::{self, Plan},
    writer::{Job, Staging},
    *,
};
use crate::{ShelfWindow, history, shelf::Source};
use gpui::{
    Bounds, Context, FocusHandle, PathPromptOptions, Window, WindowBounds, WindowHandle,
    WindowOptions, prelude::*, px, size,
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
enum Phase {
    Idle,
    Preparing,
    Writing(PathBuf),
    Done(u64, PathBuf),
    Failed,
}
pub struct Panel {
    owner: Option<WindowHandle<ShelfWindow>>,
    focus: FocusHandle,
    pub(crate) scroll: gpui::ScrollHandle,
    mode: Mode,
    shelf: Overrides,
    patch: Overrides,
    name: Editor,
    folder: PathBuf,
    sources: Vec<Source>,
    include: HashSet<PathBuf>,
    form: Form,
    pattern: Editor,
    edit_rule: Option<usize>,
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
    shown_path: Option<usize>,
    contents: bool,
    vault_busy: bool,
}

pub fn open(window: &Window, settings: bool, retry: bool, cx: &mut Context<ShelfWindow>) {
    let Some(owner) = window.window_handle().downcast::<ShelfWindow>() else {
        return;
    };
    cx.defer(move |cx| {
        if let Some(active) = cx.windows().into_iter().find_map(|w| w.downcast::<Panel>()) {
            let _ = active.update(cx, |panel, window, cx| {
                window.activate_window();
                if panel.owner != Some(owner) {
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
            move |window, cx| cx.new(|cx| Panel::for_shelf(owner, settings, retry, window, cx)),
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
            patch: Overrides::default(),
            name: Editor::default(),
            folder: PathBuf::new(),
            sources: vec![],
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
            shown_path: None,
            contents: false,
            vault_busy: false,
        }
    }
    fn for_shelf(
        owner: WindowHandle<ShelfWindow>,
        settings: bool,
        retry: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self::defaults(cx);
        window.focus(&panel.focus, cx);
        window.set_window_title(&tr("archives"));
        panel.mode = if settings { Mode::Shelf } else { Mode::Create };
        panel.owner = Some(owner);
        let Ok(view) = owner.read(cx) else {
            crate::close_panel(window, cx);
            return panel;
        };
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
        panel.folder = first
            .and_then(|s| s.path.parent())
            .map(Path::to_owned)
            .or_else(dirs::download_dir)
            .unwrap_or_default();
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
            panel.folder = request.output.parent().unwrap_or(Path::new("")).into();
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
        let entity = owner.entity(cx).unwrap();
        cx.observe_release_in(&entity, window, |this, _, w, cx| {
            this.drag = None;
            this.progress.cancel();
            crate::close_panel(w, cx);
        })
        .detach();
        cx.on_release(|this, _| this.progress.cancel()).detach();
        cx.observe_global::<Defaults>(|this, cx| {
            if !this.busy() && !matches!(this.phase, Phase::Done(..)) {
                this.prepare(cx);
            }
        })
        .detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |w, cx| {
            let _ = weak.update(cx, |this, cx| this.close(w, cx));
            false
        });
        panel.prepare(cx);
        panel
    }

    fn busy(&self) -> bool {
        matches!(self.phase, Phase::Writing(_))
    }
    fn options(&self, cx: &App) -> Options {
        let app = cx
            .try_global::<Defaults>()
            .map(|d| d.options.clone())
            .unwrap_or_default();
        match self.mode {
            Mode::App => app,
            Mode::Shelf => self.shelf.apply(app),
            Mode::Create => self.patch.apply(self.shelf.apply(app)),
        }
    }
    fn output(&self, options: &Options) -> PathBuf {
        self.folder.join(format!(
            "{}.{}",
            basename(&self.name),
            options.format.extension()
        ))
    }
    fn prepare(&mut self, cx: &mut Context<Self>) {
        self.progress.cancel();
        self.version += 1;
        self.plan = None;
        self.detail = 0;
        self.shown_path = None;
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
                        &output,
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
                history::checkpoint(view, cx);
                cx.notify();
            });
        }
    }
    fn save_defaults(&mut self, options: Options, cx: &mut Context<Self>) {
        if let Err(e) = cx.global_mut::<Defaults>().save(options) {
            self.error = Some(e.to_string());
        }
        cx.notify();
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
            Mode::App => self.save_defaults(patch.apply(self.options(cx)), cx),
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
    fn apply_rule(&mut self, cx: &mut Context<Self>) {
        let pattern = self.pattern.trim().to_owned();
        if let Err(e) = plan::validate(&pattern) {
            self.error = Some(e);
            cx.notify();
            return;
        }
        let mut rules = self.options(cx).exclusions;
        if let Some(rule) = self.edit_rule.take().and_then(|i| rules.rules.get_mut(i)) {
            rule.pattern = pattern;
        } else if rules.rules.len() < 128 {
            rules.rules.push(Rule {
                pattern,
                enabled: true,
            });
        } else {
            self.error = Some(tr("arc-limit"));
            cx.notify();
            return;
        }
        self.pattern.clear();
        self.field = None;
        self.set_rules(rules, cx);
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
        if stem.is_empty()
            || stem.contains(['/', '\\', ':'])
            || stem.chars().any(char::is_control)
            || !self.folder.is_absolute()
        {
            return Some(tr("arc-invalid-name"));
        }
        if !self.pattern.trim().is_empty() {
            return Some(tr("arc-apply-rule"));
        }
        self.plan.as_ref().and_then(|p| p.validate(options).err())
    }
    fn start(&mut self, cx: &mut Context<Self>) {
        let options = self.options(cx);
        if !matches!(self.phase, Phase::Idle) || self.invalid(&options, cx).is_some() {
            return;
        }
        let (Some(owner), Some(plan)) = (self.owner, self.plan.clone()) else {
            return;
        };
        let supplied = if options.protection == Protection::Ask {
            match self.form.take() {
                Ok(pw) => Some(pw),
                Err(e) => {
                    self.expanded = true;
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
        let output = self.output(&options);
        self.error = None;
        self.message = None;
        self.field = None;
        self.progress = Progress::default();
        self.phase = Phase::Writing(output.clone());
        let progress = self.progress.clone();
        let _ = owner.update(cx, |v, _, _| v.running = Some(progress.clone()));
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
                        history::snapshot(view, cx)
                    })
                    .ok()
                    .flatten()
                    .ok_or_else(|| tr("history-error"))?;
                save.await.map_err(|e| e.to_string())?;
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
                    view.collect(std::slice::from_ref(&output), w, cx);
                }
                history::checkpoint(view, cx);
                cx.notify();
            });
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(bytes) => this.phase = Phase::Done(bytes, output),
                    Err(e) => {
                        this.expanded = true;
                        this.phase = Phase::Failed;
                        this.plan = None;
                        this.error = Some(if this.progress.check().is_err() {
                            tr("arc-cancelled")
                        } else {
                            e
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        self.progress.cancel();
        if self.busy() {
            cx.notify();
        } else {
            crate::close_panel(w, cx);
        }
    }
    fn choose(&mut self, cx: &mut Context<Self>) {
        let response = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("arc-destination").into()),
        });
        cx.spawn(async move |this, cx| {
            let result = response.await;
            let _ = this.update(cx, |s, cx| {
                if s.busy() || matches!(s.phase, Phase::Done(..)) {
                    return;
                }
                match result {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(dir) = paths.pop() {
                            s.folder = dir;
                            s.error = None;
                            s.prepare(cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => {
                        s.error = Some(tr("arc-destination"));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
impl Panel {
    pub(super) fn check_retry(&self, moved: &Path, cx: &App) {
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
