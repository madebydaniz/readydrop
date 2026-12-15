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
    use_app_defaults: bool,
    patch: Overrides,
    name: Editor,
    folder: PathBuf,
    sources: Vec<Source>,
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
    shown_path: Option<usize>,
    contents: bool,
    vault_busy: bool,
}

pub fn open(window: &Window, settings: bool, retry: bool, cx: &mut Context<ShelfWindow>) {
    let Some(owner) = window.window_handle().downcast::<ShelfWindow>() else {
        return;
    };
    let mode = if settings { Mode::Shelf } else { Mode::Create };
    open_panel(mode, Some(owner), retry, cx);
}

#[cfg(not(target_os = "macos"))]
pub fn open_settings(cx: &mut App) {
    open_panel(Mode::App, None, false, cx);
}

fn open_panel(mode: Mode, owner: Option<WindowHandle<ShelfWindow>>, retry: bool, cx: &mut App) {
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
                    Some(owner) => Panel::for_shelf(owner, mode, retry, window, cx),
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
        mode: Mode,
        retry: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self::defaults(cx);
        window.focus(&panel.focus, cx);
        window.set_window_title(&tr(if mode == Mode::Shelf {
            "arc-shelf-title"
        } else {
            "arc-create-title"
        }));
        panel.mode = mode;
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
        } else if mode == Mode::Create {
            panel.folder = dirs::desktop_dir()
                .filter(|dir| dir.is_dir())
                .or_else(|| first.and_then(|s| s.path.parent()).map(Path::to_owned))
                .or_else(dirs::download_dir)
                .unwrap_or_default();
        }
        let entity = owner.entity(cx).unwrap();
        if mode == Mode::Create {
            cx.observe(&entity, |this, shelf, cx| {
                let overrides = &shelf.read(cx).archive;
                if !this.use_app_defaults && this.shelf != *overrides && this.can_refresh() {
                    this.shelf.clone_from(overrides);
                    this.refresh_inherited(cx);
                }
            })
            .detach();
        }
        cx.observe_release_in(&entity, window, |this, _, w, cx| {
            this.drag = None;
            this.progress.cancel();
            crate::close_panel(w, cx);
        })
        .detach();
        cx.on_release(|this, _| this.progress.cancel()).detach();
        cx.observe_global::<Defaults>(|this, cx| {
            if this.can_refresh() {
                this.refresh_inherited(cx);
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
    fn can_refresh(&self) -> bool {
        !self.busy() && !matches!(self.phase, Phase::Done(..))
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
#[gpui::test]
fn new_archive_uses_desktop_and_keeps_a_chosen_destination(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("notes.txt");
    std::fs::write(&input, "data").unwrap();
    let owner = cx.add_window(ShelfWindow::new);
    owner.update(cx, |s, _, _| s.shelf.add(&[input])).unwrap();
    let (panel, window) =
        cx.add_window_view(|w, cx| Panel::for_shelf(owner, Mode::Create, false, w, cx));
    window.update(|_, cx| {
        panel.update(cx, |p, cx| {
            let desktop = dirs::desktop_dir().filter(|path| path.is_dir());
            let expected = desktop.as_deref().unwrap_or(dir.path());
            assert_eq!(p.output(&p.options(cx)), expected.join("notes.zip"));
            p.folder = dir.path().join("Chosen");
            p.change(
                Overrides {
                    format: Some(Format::SevenZip),
                    ..Default::default()
                },
                cx,
            );
            assert_eq!(p.output(&p.options(cx)), dir.path().join("Chosen/notes.7z"));
        });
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
        assert_eq!(panels.len(), 2);
        assert!(panels.contains(&(Mode::Create, Some(owner))));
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
        history::install(cx, dir.path().join("history.json"));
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
        assert_eq!(self.output(&self.options(cx)), output);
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
