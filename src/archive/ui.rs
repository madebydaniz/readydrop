use super::{
    plan::{self, Plan},
    writer::{Job, Staging},
    *,
};
use crate::{
    ShelfWindow, history,
    i18n::rtl,
    shelf::{Source, file_size},
    target,
};
use gpui::{
    Bounds, Context, Div, FocusHandle, FontWeight, KeyDownEvent, PathPromptOptions, Stateful,
    Window, WindowAppearance, WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, rgb,
    rgba, size,
};
use std::{collections::HashSet, path::Path, time::Duration};
use zeroize::Zeroize;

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
    password: Secret,
    confirm: Secret,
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
    Writing,
    Cancelling,
    Done(u64),
    Failed,
}
pub struct Panel {
    owner: Option<WindowHandle<ShelfWindow>>,
    focus: FocusHandle,
    mode: Mode,
    shelf: Overrides,
    patch: Overrides,
    name: String,
    folder: PathBuf,
    sources: Vec<Source>,
    include: HashSet<PathBuf>,
    form: Form,
    pattern: String,
    edit_rule: Option<usize>,
    field: Option<Field>,
    selected: bool,
    message: Option<String>,
    error: Option<String>,
    plan: Option<Arc<Plan>>,
    progress: Progress,
    phase: Phase,
    version: u64,
    detail: usize,
    vault_busy: bool,
}

pub fn open(window: &Window, settings: bool, retry: bool, cx: &mut Context<ShelfWindow>) {
    let Some(owner) = window.window_handle().downcast::<ShelfWindow>() else {
        return;
    };
    cx.defer(move |cx| {
        if let Some(active) = cx.windows().into_iter().find_map(|w| w.downcast::<Panel>()) {
            let _ = active.update(cx, |_, window, _| window.activate_window());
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
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }
    name.into()
}

impl Panel {
    pub fn defaults(cx: &mut Context<Self>) -> Self {
        Self {
            owner: None,
            focus: cx.focus_handle(),
            mode: Mode::App,
            shelf: Overrides::default(),
            patch: Overrides::default(),
            name: String::new(),
            folder: PathBuf::new(),
            sources: vec![],
            include: HashSet::new(),
            form: Form::default(),
            pattern: String::new(),
            edit_rule: None,
            field: None,
            selected: false,
            message: None,
            error: None,
            plan: None,
            progress: Progress::default(),
            phase: Phase::Idle,
            version: 0,
            detail: 0,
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
            window.remove_window();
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
        panel.name = if panel.sources.len() == 1 && view.settings.name.is_empty() {
            first
                .and_then(|s| s.path.file_stem())
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            view.title.clone()
        };
        panel.name = panel.name.replace(['/', ':', '\\'], "-");
        if retry && let Some(request) = &view.retry {
            panel.patch = Overrides::from_options(request.options.clone());
            panel.name = request
                .output
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            panel.folder = request.output.parent().unwrap_or(Path::new("")).into();
            panel.include = request.include.clone();
            panel.sources = request
                .sources
                .iter()
                .filter_map(|path| {
                    view.shelf
                        .items
                        .iter()
                        .find(|i| i.path == *path)
                        .map(|i| i.source())
                })
                .collect();
            if panel.sources.len() != request.sources.len() {
                panel.sources.clear();
            }
            panel.message = Some(tr("arc-interrupted"));
        }
        let entity = owner.entity(cx).unwrap();
        cx.observe_release_in(&entity, window, |this, _, w, _| {
            this.progress.cancel();
            w.remove_window();
        })
        .detach();
        cx.on_release(|this, _| this.progress.cancel()).detach();
        cx.observe_global::<Defaults>(|this, cx| {
            if !this.busy() && !matches!(this.phase, Phase::Done(_)) {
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
        matches!(self.phase, Phase::Writing | Phase::Cancelling)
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
        self.phase = Phase::Idle;
        if self.mode != Mode::Create {
            cx.notify();
            return;
        }
        self.progress = Progress::default();
        let progress = self.progress.clone();
        let sources = self.sources.clone();
        let options = self.options(cx);
        let include = self.include.clone();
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
                    plan::prepare(&sources, &options.exclusions, &include, &output, &progress)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.version != version {
                    return;
                }
                match scan {
                    Ok(plan) => {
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
        if let Some(plan) = &self.plan {
            if plan.entries.is_empty() {
                return Some(tr("arc-empty"));
            }
            if plan.files == 0
                && options.protection != Protection::Off
                && (options.format == Format::Zip || !options.encrypt_names)
            {
                return Some(tr("arc-no-content"));
            }
        }
        None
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
        self.phase = Phase::Writing;
        let progress = self.progress.clone();
        let _ = owner.update(cx, |v, _, _| v.running = Some(progress.clone()));
        let sources = self
            .sources
            .iter()
            .map(|s| s.path.clone())
            .collect::<Vec<_>>();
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
                sources,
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
                    Ok(bytes) => this.phase = Phase::Done(bytes),
                    Err(e) => {
                        this.phase = Phase::Failed;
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
        self.progress.cancel();
        if self.busy() {
            self.phase = Phase::Cancelling;
            cx.notify();
        } else {
            w.remove_window();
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
                if s.busy() || matches!(s.phase, Phase::Done(_)) {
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

fn row() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .when(rtl(), |s| s.flex_row_reverse())
}
fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(9.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(rgba(0x88889013))
}
fn label(text: impl Into<String>) -> Div {
    div()
        .min_w_0()
        .flex_1()
        .when(rtl(), |s| s.text_right())
        .child(text.into())
}
fn small(text: impl Into<String>) -> Div {
    div()
        .text_size(px(11.5))
        .line_height(px(16.))
        .opacity(0.75)
        .when(rtl(), |s| s.text_right())
        .child(text.into())
}
fn button(id: impl Into<gpui::ElementId>, key: &'static str, active: bool) -> Stateful<Div> {
    let title = if matches!(key, "ZIP" | "7z" | "×" | "+" | "‹" | "›") {
        key.into()
    } else {
        tr(key)
    };
    target(id)
        .aria_label(title.clone())
        .cursor_pointer()
        .flex()
        .justify_center()
        .items_center()
        .rounded_full()
        .min_h(px(25.))
        .px(px(10.))
        .text_size(px(12.))
        .when(active, |s| {
            s.bg(rgb(0x087aff))
                .text_color(rgb(0xffffff))
                .hover(|s| s.bg(rgb(0x006be2)))
        })
        .when(!active, |s| {
            s.bg(rgba(0x88888826)).hover(|s| s.bg(rgba(0x88888847)))
        })
        .child(title)
}
fn action(
    key: &'static str,
    active: bool,
    cx: &Context<Panel>,
    f: impl Fn(&mut Panel, &mut Window, &mut Context<Panel>) + 'static,
) -> Stateful<Div> {
    button(key, key, active).on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
}
fn toggle(
    key: &'static str,
    checked: bool,
    cx: &Context<Panel>,
    f: impl Fn(&mut Panel, &mut Context<Panel>) + 'static,
) -> Div {
    row().child(label(tr(key))).child(
        target(key)
            .aria_label(tr(key))
            .w(px(36.))
            .h(px(17.))
            .flex()
            .items_center()
            .px(px(2.))
            .when(checked != rtl(), |s| s.justify_end())
            .cursor_pointer()
            .rounded_full()
            .bg(if checked {
                rgb(0x087aff)
            } else {
                rgba(0x88888855)
            })
            .child(
                div()
                    .rounded_full()
                    .h(px(13.))
                    .w(px(20.))
                    .bg(rgb(0xffffff))
                    .shadow_sm(),
            )
            .on_click(cx.listener(move |s, _, _, cx| f(s, cx))),
    )
}

impl Panel {
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.key == "escape" {
            if self.field.take().is_some() {
                cx.notify();
                cx.stop_propagation();
            } else if self.owner.is_some() {
                self.close(w, cx);
            }
            return;
        }
        let Some(field) = self.field else {
            return;
        };
        if self.busy() || matches!(self.phase, Phase::Done(_)) {
            return;
        }
        cx.stop_propagation();
        let shortcut = key.modifiers.platform || key.modifiers.control;
        let value: &mut String = match field {
            Field::Password => &mut self.form.password,
            Field::Confirm => &mut self.form.confirm,
            Field::Pattern => &mut self.pattern,
            Field::Name => &mut self.name,
        };
        let text = match key.key.as_str() {
            "a" if shortcut => {
                self.selected = true;
                cx.notify();
                return;
            }
            "v" if shortcut => cx.read_from_clipboard().and_then(|v| v.text()),
            "enter" | "tab" => {
                if field == Field::Pattern && !self.pattern.is_empty() {
                    self.apply_rule(cx);
                } else {
                    self.field = if field == Field::Password {
                        Some(Field::Confirm)
                    } else {
                        None
                    };
                    self.selected = true;
                    cx.notify();
                }
                return;
            }
            "delete" | "backspace" => {
                if self.selected {
                    value.zeroize();
                } else {
                    value.pop();
                }
                Some(String::new())
            }
            "space" => Some(" ".into()),
            _ if !shortcut => key.key_char.clone(),
            _ => None,
        };
        if let Some(text) = text {
            if self.selected {
                value.zeroize();
            }
            self.selected = false;
            value.extend(text.chars().filter(|c| !c.is_control()));
            self.error = None;
            self.message = None;
            if field == Field::Name {
                self.prepare(cx);
            }
            cx.notify();
        }
    }

    fn input(&self, key: &'static str, field: Field, cx: &Context<Self>) -> Stateful<Div> {
        let value: &str = match field {
            Field::Name => &self.name,
            Field::Pattern => &self.pattern,
            Field::Password => &self.form.password,
            Field::Confirm => &self.form.confirm,
        };
        let focused = self.field == Some(field);
        let mut show = if value.is_empty() {
            tr(key)
        } else if !self.form.visible && matches!(field, Field::Password | Field::Confirm) {
            "•".repeat(value.chars().count())
        } else {
            value.to_string()
        };
        if focused && !self.selected {
            show.push('│');
        }
        target(key)
            .aria_label(tr(key))
            .cursor_text()
            .min_w_0()
            .flex_1()
            .flex()
            .items_center()
            .border_1()
            .border_color(if focused {
                rgba(0x087affff)
            } else {
                rgba(0x88888846)
            })
            .bg(if focused && self.selected {
                rgba(0x088aff29)
            } else {
                rgba(0x88888810)
            })
            .h(px(29.))
            .px(px(8.))
            .rounded(px(7.))
            .child(
                label(show)
                    .truncate()
                    .when(value.is_empty(), |s| s.opacity(0.55)),
            )
            .on_click(cx.listener(move |this, _, w, cx| {
                w.focus(&this.focus, cx);
                this.selected = this.field != Some(field);
                this.field = Some(field);
                cx.notify();
            }))
    }

    fn controls(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let format = row().child(label(tr("arc-format"))).children(
            [(Format::Zip, "ZIP"), (Format::SevenZip, "7z")].map(|(v, key)| {
                action(key, opt.format == v, cx, move |s, _, cx| {
                    s.change(
                        Overrides {
                            format: Some(v),
                            ..Default::default()
                        },
                        cx,
                    )
                })
            }),
        );
        let levels = row().flex_wrap().child(label(tr("arc-level"))).children(
            [
                (Compression::Store, "arc-store"),
                (Compression::Fast, "arc-fast"),
                (Compression::Balanced, "arc-balanced"),
                (Compression::Maximum, "arc-max"),
            ]
            .map(|(v, key)| {
                action(key, opt.compression == v, cx, move |s, _, cx| {
                    s.change(
                        Overrides {
                            compression: Some(v),
                            ..Default::default()
                        },
                        cx,
                    )
                })
            }),
        );
        let mut password = card().child(
            row().flex_wrap().child(label(tr("arc-password"))).children(
                [
                    (Protection::Off, "arc-off"),
                    (Protection::Ask, "arc-ask"),
                    (Protection::Saved, "arc-default"),
                ]
                .map(|(v, key)| {
                    action(key, opt.protection == v, cx, move |s, _, cx| {
                        s.change(
                            Overrides {
                                protection: Some(v),
                                ..Default::default()
                            },
                            cx,
                        )
                    })
                }),
            ),
        );
        if opt.protection != Protection::Off {
            if opt.format == Format::SevenZip {
                password = password.child(toggle("arc-names", opt.encrypt_names, cx, |s, cx| {
                    s.change(
                        Overrides {
                            encrypt_names: Some(!s.options(cx).encrypt_names),
                            ..Default::default()
                        },
                        cx,
                    )
                }));
            }
            password = password.child(small(tr(if opt.format == Format::Zip {
                "arc-zip-hint"
            } else {
                "arc-7z-hint"
            })));
        }
        let vault = self.mode == Mode::App && opt.protection == Protection::Saved;
        if vault {
            password = password.child(if self.vault_busy {
                row().child(tr("arc-preparing"))
            } else {
                row()
                    .flex_wrap()
                    .child(action("arc-change", false, cx, |s, w, cx| {
                        s.form = Form {
                            editing: true,
                            ..Default::default()
                        };
                        s.field = Some(Field::Password);
                        w.focus(&s.focus, cx);
                        cx.notify();
                    }))
                    .child(action("arc-delete", false, cx, |s, _, cx| {
                        s.vault(true, cx)
                    }))
            });
        }
        if (vault && self.form.editing)
            || (self.mode == Mode::Create && opt.protection == Protection::Ask)
        {
            password = password
                .child(
                    row()
                        .child(self.input("arc-password", Field::Password, cx))
                        .child(self.input("arc-confirm", Field::Confirm, cx))
                        .child(action(
                            if self.form.visible {
                                "arc-hide"
                            } else {
                                "arc-show"
                            },
                            false,
                            cx,
                            |s, _, cx| {
                                s.form.visible = !s.form.visible;
                                cx.notify();
                            },
                        )),
                )
                .when(vault, |el| {
                    el.child(row().justify_end().child(action(
                        "arc-save-secret",
                        true,
                        cx,
                        |s, _, cx| s.vault(false, cx),
                    )))
                });
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(card().child(format).child(levels))
            .child(password)
    }

    fn rules(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let rules = &opt.exclusions;
        let mut title = row().child(label(tr("arc-rules")).font_weight(FontWeight::SEMIBOLD));
        if self.mode == Mode::Shelf {
            let custom = self.shelf.exclusions.is_some();
            title = title
                .child(action("arc-inherit", !custom, cx, |s, _, cx| {
                    s.shelf.exclusions = None;
                    s.save_shelf(cx);
                    s.pattern.clear();
                    s.edit_rule = None;
                    cx.notify();
                }))
                .child(action("arc-custom", custom, cx, |s, _, cx| {
                    s.set_rules(s.options(cx).exclusions, cx)
                }));
        } else {
            title = title.child(action("arc-reset-rules", false, cx, |s, _, cx| {
                s.pattern.clear();
                s.edit_rule = None;
                s.set_rules(Exclusions::default(), cx);
            }));
        }
        let mut content = card()
            .child(title)
            .child(toggle("arc-mac", rules.mac, cx, |s, cx| {
                let mut r = s.options(cx).exclusions;
                r.mac = !r.mac;
                s.set_rules(r, cx);
            }))
            .child(small(".DS_Store, ._*, __MACOSX/"))
            .child(toggle("arc-git", rules.git, cx, |s, cx| {
                let mut r = s.options(cx).exclusions;
                r.git = !r.git;
                s.set_rules(r, cx);
            }))
            .child(small(tr("arc-globs")));
        for (i, rule) in rules.rules.iter().enumerate() {
            content = content.child(
                row()
                    .child(
                        button(
                            ("enable", i),
                            if rule.enabled { "arc-on" } else { "arc-off" },
                            rule.enabled,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let mut r = s.options(cx).exclusions;
                            if let Some(rule) = r.rules.get_mut(i) {
                                rule.enabled = !rule.enabled;
                                s.set_rules(r, cx);
                            }
                        })),
                    )
                    .child(label(&rule.pattern).truncate())
                    .child(button(("edit", i), "arc-edit", false).on_click(cx.listener(
                        move |s, _, w, cx| {
                            if let Some(rule) = s.options(cx).exclusions.rules.get(i) {
                                s.edit_rule = Some(i);
                                s.pattern = rule.pattern.clone();
                                s.field = Some(Field::Pattern);
                                s.selected = true;
                                w.focus(&s.focus, cx);
                                cx.notify();
                            }
                        },
                    )))
                    .child(button(("remove", i), "×", false).on_click(cx.listener(
                        move |s, _, _, cx| {
                            let mut r = s.options(cx).exclusions;
                            if i < r.rules.len() {
                                r.rules.remove(i);
                                s.edit_rule = None;
                                s.pattern.clear();
                                s.set_rules(r, cx);
                            }
                        },
                    ))),
            );
        }
        content = content.child(
            row()
                .child(self.input("arc-pattern", Field::Pattern, cx))
                .child(action(
                    if self.edit_rule.is_some() {
                        "arc-apply"
                    } else {
                        "arc-add"
                    },
                    false,
                    cx,
                    |s, _, cx| s.apply_rule(cx),
                ))
                .when(!self.pattern.is_empty() || self.edit_rule.is_some(), |el| {
                    el.child(action("×", false, cx, |s, _, cx| {
                        s.pattern.clear();
                        s.edit_rule = None;
                        s.error = None;
                        cx.notify();
                    }))
                }),
        );
        if !self.pattern.is_empty()
            && let Err(e) = plan::validate(self.pattern.trim())
        {
            content = content.child(small(e).text_color(rgb(0xd94a3b)));
        }
        content
    }
}

impl Panel {
    fn preview(&self, cx: &Context<Self>) -> Div {
        let mut pane = card();
        let Some(plan) = &self.plan else {
            if matches!(self.phase, Phase::Preparing) {
                return pane.child(tr("arc-preparing"));
            }
            return pane.child(row().child(label(tr("arc-failed"))).child(action(
                "arc-retry",
                false,
                cx,
                |s, _, cx| {
                    s.error = None;
                    s.prepare(cx);
                },
            )));
        };
        let mut summary = row().child(
            label(format!(
                "{}  ·  {}",
                crate::i18n::counted("file-count", plan.files as usize),
                file_size(plan.bytes)
            ))
            .font_weight(FontWeight::SEMIBOLD),
        );
        if !self.include.is_empty() {
            summary = summary.child(action("arc-undo", false, cx, |s, _, cx| {
                s.include.clear();
                s.prepare(cx);
            }));
        }
        pane = pane.child(summary);
        let count = plan.notices.len();
        if count > 0 {
            let end = (self.detail + 5).min(count);
            let mut line = row().child(
                label(format!(
                    "{}   {}–{} / {count}",
                    tr("arc-notices"),
                    self.detail + 1,
                    end
                ))
                .text_size(px(12.)),
            );
            if self.detail > 0 {
                line = line.child(action("‹", false, cx, |s, _, cx| {
                    s.detail = s.detail.saturating_sub(5);
                    cx.notify();
                }));
            }
            if end < count {
                line = line.child(action("›", false, cx, move |s, _, cx| {
                    s.detail = end;
                    cx.notify();
                }));
            }
            pane = pane.child(line);
            for (i, n) in plan.notices[self.detail..end].iter().enumerate() {
                let path = n.path.clone();
                let mut line = row().child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(
                            label(path.to_string_lossy())
                                .truncate()
                                .text_ellipsis_middle(),
                        )
                        .child(small(n.reason.clone())),
                );
                if n.optional {
                    line = line.child(button(("include", i), "arc-include", false).on_click(
                        cx.listener(move |s, _, _, cx| {
                            s.include.insert(path.clone());
                            s.prepare(cx);
                        }),
                    ));
                }
                pane = pane.child(line);
            }
        }
        pane
    }
    fn body(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap(px(10.)).pb(px(10.));
        if self.mode == Mode::Create {
            body = body
                .child(
                    card()
                        .child(
                            row()
                                .child(self.input("arc-name", Field::Name, cx))
                                .child(small(format!(".{}", opt.format.extension()))),
                        )
                        .child(
                            row()
                                .child(
                                    label(self.folder.to_string_lossy())
                                        .truncate()
                                        .text_ellipsis_middle(),
                                )
                                .child(action("arc-destination", false, cx, |s, _, cx| {
                                    s.choose(cx)
                                })),
                        ),
                )
                .child(self.preview(cx));
        }
        if self.mode == Mode::Shelf {
            body = body.child(
                row()
                    .child(label(tr("arc-shelf-hint")).text_size(px(12.)))
                    .child(action("arc-reset", false, cx, |s, _, cx| {
                        s.shelf = Overrides::default();
                        s.edit_rule = None;
                        s.pattern.clear();
                        s.save_shelf(cx);
                        s.prepare(cx);
                    })),
            );
        }
        body = body
            .child(self.controls(opt, cx))
            .child(self.rules(opt, cx));
        if self.mode == Mode::Create && self.patch != Overrides::default() {
            body = body.child(
                row()
                    .justify_end()
                    .flex_wrap()
                    .child(action("arc-save-shelf", false, cx, |s, _, cx| {
                        s.shelf.merge(&s.patch);
                        s.save_shelf(cx);
                        s.message = Some(tr("arc-saved"));
                        cx.notify();
                    }))
                    .child(action("arc-save-app", false, cx, |s, _, cx| {
                        s.save_defaults(s.patch.apply(cx.global::<Defaults>().options.clone()), cx);
                        s.message = Some(tr("arc-saved"));
                    })),
            );
        }
        body
    }

    fn status(&self, opt: &Options, cx: &Context<Self>) -> Div {
        let output = self.output(opt);
        let mut body = div()
            .flex_1()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap_3();
        let done = matches!(self.phase, Phase::Done(_));
        body = body
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .size(px(56.))
                    .bg(rgba(0x087aff1a))
                    .child(crate::icon(
                        if done {
                            "M5 12l5 5L19 6"
                        } else {
                            "M3 4h18v5H3zM5 9v11h14V9M10 13h4"
                        },
                        28.,
                        0x087aff,
                    )),
            )
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(18.))
                    .child(tr(match self.phase {
                        Phase::Done(_) => "arc-done",
                        Phase::Cancelling => "arc-cancelling",
                        _ => "arc-writing",
                    })),
            )
            .child(small(output.to_string_lossy()));
        if let Phase::Done(bytes) = self.phase {
            let open = output.clone();
            body = body
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(file_size(bytes)),
                )
                .child(
                    row()
                        .child(action("arc-open", false, cx, move |_, _, cx| {
                            let path = open.clone();
                            cx.defer(move |cx| cx.open_with_system(&path));
                        }))
                        .child(action(
                            if cfg!(target_os = "macos") {
                                "reveal"
                            } else {
                                "arc-reveal"
                            },
                            false,
                            cx,
                            move |_, _, cx| {
                                let path = output.clone();
                                cx.defer(move |cx| cx.reveal_path(&path));
                            },
                        )),
                );
        } else if let Some(plan) = &self.plan {
            let bytes = self.progress.bytes.load(Ordering::Relaxed);
            let count = self.progress.files.load(Ordering::Relaxed);
            let (frac, description) = if plan.bytes > 0 {
                (
                    bytes as f32 / plan.bytes as f32,
                    format!("{} / {}", file_size(bytes), file_size(plan.bytes)),
                )
            } else {
                (
                    count as f32 / plan.entries.len() as f32,
                    format!("{count} / {}", plan.entries.len()),
                )
            };
            body = body
                .child(
                    div()
                        .w(px(320.))
                        .h(px(6.))
                        .rounded_full()
                        .bg(rgba(0x88888832))
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .w(px(320. * frac.min(1.)))
                                .bg(rgb(0x087aff)),
                        ),
                )
                .child(small(description));
        }
        body
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let opt = self.options(cx);
        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .text_size(px(13.))
            .line_height(px(18.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .text_color(rgb(if dark { 0xf6f6f7 } else { 0x262628 }));
        let error = self.error.clone().or_else(|| {
            if self.mode == Mode::Create {
                self.invalid(&opt, cx)
            } else {
                cx.try_global::<Defaults>().and_then(|d| d.error.clone())
            }
        });
        let note = if let Some(e) = error {
            small(e).text_color(rgb(0xda463c))
        } else {
            small(self.message.clone().unwrap_or_default())
        };
        if self.owner.is_none() {
            return content.child(self.body(&opt, cx)).child(note);
        }
        content = content
            .size_full()
            .p(px(18.))
            .bg(rgb(if dark { 0x29292c } else { 0xfafafa }));
        let done = matches!(self.phase, Phase::Done(_));
        let busy = self.busy();
        if busy || done {
            if busy {
                window.request_animation_frame();
            }
            content = content.child(self.status(&opt, cx));
        } else {
            let modes = [
                (Mode::Create, "arc-create"),
                (Mode::Shelf, "arc-shelf"),
                (Mode::App, "archives"),
            ];
            let tabs = row()
                .justify_center()
                .flex_wrap()
                .children(modes.map(|(mode, key)| {
                    action(key, self.mode == mode, cx, move |s, _, cx| {
                        if s.mode == mode {
                            return;
                        }
                        s.mode = mode;
                        s.message = None;
                        s.error = None;
                        s.form = Form::default();
                        s.edit_rule = None;
                        s.field = None;
                        s.pattern.clear();
                        s.prepare(cx);
                    })
                }));
            content = content
                .child(tabs)
                .child(
                    div()
                        .id("archive-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(self.body(&opt, cx)),
                )
                .child(note);
        }
        let mut footer = row()
            .justify_end()
            .border_t_1()
            .border_color(rgba(0x88888836))
            .pt(px(12.));
        let create = self.mode == Mode::Create && !done;
        footer = footer.child(action(
            if create { "cancel" } else { "done" },
            !create,
            cx,
            |s, w, cx| s.close(w, cx),
        ));
        if create && !busy {
            let enabled = matches!(self.phase, Phase::Idle)
                && self.plan.is_some()
                && self.invalid(&opt, cx).is_none();
            footer = footer.child(
                button("arc-start", "arc-start", true)
                    .when(!enabled, |el| el.opacity(0.45).cursor_default())
                    .when(enabled, |el| {
                        el.on_click(cx.listener(|s, _, _, cx| s.start(cx)))
                    }),
            );
        }
        content.child(footer)
    }
}
