use crate::ui::form::{self, ButtonStyle, action, button, card, label, ltr, row, small, toggle};
use crate::{
    ShelfWindow,
    app::recovery,
    i18n::tr,
    shelf::Source,
    ui::input::{Editor, FieldKey, Fields, TextForm},
};
use crate::{
    i18n::{counted, locale, rtl},
    target,
    transfer::{
        batch_rename::{self, Rule, Variable},
        choose_folder,
    },
};
use gpui::{App, Context, Window, WindowHandle, prelude::*, px, size};
use gpui::{Div, EntityInputHandler, FontWeight, Stateful, div, rgb, rgba};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq)]
enum Input {
    Format,
    Start,
    Find,
    With,
}

#[derive(Clone, Copy, PartialEq)]
enum Detail {
    Counter,
    Preview,
}

struct State {
    fields: [Editor; 4],
    replace: bool,
    close: bool,
    date: String,
    language: &'static str,
    case_sensitive: bool,
    #[cfg(target_os = "macos")]
    hint: Option<crate::macos::hint::Hint>,
    preview: Result<Vec<PathBuf>, String>,
    duplicate: bool,
    blocked: Vec<PathBuf>,
    busy: bool,
}

type Panel = TextForm<RenameForm, Input>;
struct RenameForm {
    owner: WindowHandle<ShelfWindow>,
    sources: Vec<Source>,
    error: Option<String>,
    rename: State,
    task: Option<gpui::Task<()>>,
}
pub(crate) fn open(sources: Vec<Source>, window: &Window, cx: &mut Context<ShelfWindow>) {
    let Some(owner) = window.window_handle().downcast::<ShelfWindow>() else {
        return;
    };
    ShelfWindow::inline(window, cx, Panel::size, move |w, cx| {
        let mut state = State {
            fields: [
                tr("rename-default").into(),
                "1".to_owned().into(),
                Editor::default(),
                Editor::default(),
            ],
            date: jiff::Timestamp::now()
                .strftime("%Y-%m-%d %H-%M-%S +0000")
                .to_string(),
            replace: false,
            close: true,
            language: locale(),
            case_sensitive: false,
            #[cfg(target_os = "macos")]
            hint: None,
            preview: Ok(vec![]),
            duplicate: false,
            blocked: vec![],
            busy: false,
        };

        state.refresh(&sources);
        let mut panel = Panel::new(
            RenameForm {
                owner,
                sources,
                error: None,
                rename: state,
                task: None,
            },
            cx,
        );
        panel.check_access(cx);
        w.focus(&panel.focus, cx);
        panel
    });
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.model.rename.sync_language(&self.model.sources);
        let dark = form::dark(w);
        let content = form::inline(&self.focus, dark).on_key_down(cx.listener(Self::key));
        self.rename.render(self, content, dark, w, cx)
    }
}
impl FieldKey for Input {
    fn left_aligned(self) -> bool {
        true
    }
    fn tokens(self, text: &str) -> Vec<std::ops::Range<usize>> {
        if self == Input::Format {
            batch_rename::variables(text)
                .map(|(range, _)| range)
                .collect()
        } else {
            Vec::new()
        }
    }
}
impl Fields<Input> for Panel {
    fn editor(&self, field: Input) -> &Editor {
        &self.rename.fields[field as usize]
    }
    fn editor_mut(&mut self, field: Input) -> &mut Editor {
        &mut self.rename.fields[field as usize]
    }
    fn on_edit(&mut self, _: &mut Context<Self>) {
        self.error = None;
        self.model.rename.refresh(&self.model.sources);
    }
    fn focus_order(&self, _: &App) -> Vec<Input> {
        self.rename.inputs().to_vec()
    }
    fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.close(w, cx);
    }
    fn submit(&mut self, _: Input, _: &mut Window, cx: &mut Context<Self>) {
        self.field = None;
        cx.notify();
    }
    fn editing_disabled(&self) -> bool {
        self.rename.busy
    }
}
impl Panel {
    fn size(&self, _: &App) -> gpui::Size<gpui::Pixels> {
        self.rename.size(self.error.is_some())
    }
    fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.editing_disabled()
            && let Some(shelf) = w.root::<ShelfWindow>().flatten()
        {
            shelf.update(cx, |v, cx| v.restore_shelf(w, cx));
        }
    }
    fn check_access(&mut self, cx: &mut Context<Self>) {
        let sources = self.sources.clone();
        let check = cx.background_spawn(async move { batch_rename::inaccessible(&sources) });
        self.task = Some(cx.spawn(async move |this, cx| {
            let blocked = check.await;
            let _ = this.update(cx, |panel, cx| {
                panel.model.rename.blocked = blocked;
                cx.notify();
            });
        }));
    }

    fn authorize(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(folder) = self.rename.blocked.first().cloned() else {
            return;
        };
        let choice = choose_folder(w, cx, "rename-access");
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = choice.await;
            let _ = this.update(cx, |panel, cx| {
                panel.error = match result {
                    Err(e) => Some(e),
                    Ok(Some(dir)) if dir != folder => Some(tr("rename-wrong-folder")),
                    _ => None,
                };
                panel.check_access(cx);
                cx.notify();
            });
        }));
    }

    fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = self.owner;
        let state = &mut self.model.rename;
        if !state.ready(&self.model.sources) {
            return;
        }
        let Ok(targets) = state.preview.clone() else {
            return;
        };
        let close = state.close;
        state.busy = true;
        self.field = None;
        self.cancel_drag();
        self.error = None;
        let sources = self.sources.clone();
        let task = cx.background_spawn(async move { batch_rename::run(&sources, &targets) });
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = owner.update(cx, |view, w, cx| {
                result.apply(view, w, cx);
                if result.errors.is_empty() {
                    view.refresh_title(w, cx);
                    if close {
                        crate::close_panel(w, cx);
                    } else {
                        view.restore_shelf(w, cx);
                    }
                }
                recovery::checkpoint(view, cx);
                cx.notify();
            });
            if !result.errors.is_empty() {
                let _ = this.update(cx, |p, cx| {
                    p.model.rename.busy = false;
                    p.error = Some(result.errors.join("\n"));
                    p.check_access(cx);
                    cx.notify();
                });
            }
        }));
        cx.notify();
    }
}

impl State {
    fn sync_language(&mut self, sources: &[Source]) {
        let next = locale();
        if self.language != next
            && self.fields[Input::Format as usize].rewrite_tokens(|text| {
                batch_rename::variables(text)
                    .map(|(range, var)| (range, var.localized(next)))
                    .filter(|(range, name)| &text[range.clone()] != *name)
                    .collect()
            })
        {
            self.language = next;
            self.refresh(sources);
        }
    }

    fn inputs(&self) -> [Input; 2] {
        if self.replace {
            [Input::Find, Input::With]
        } else {
            [Input::Format, Input::Start]
        }
    }

    fn refresh(&mut self, sources: &[Source]) {
        #[cfg(target_os = "macos")]
        {
            self.hint = None;
        }
        let [pattern, counter, find, with] = &self.fields;
        let rule = if self.replace {
            Rule::replace(find, with, self.case_sensitive)
        } else {
            counter
                .parse()
                .map(|start| Rule::Format {
                    pattern,
                    start,
                    date: &self.date,
                })
                .map_err(|_| tr("rename-invalid-start"))
        };
        self.preview = rule.and_then(|rule| rule.preview(sources));
        self.duplicate = self
            .preview
            .as_ref()
            .is_ok_and(|paths| batch_rename::duplicate(paths));
    }

    fn ready(&self, sources: &[Source]) -> bool {
        !self.busy
            && !self.duplicate
            && self.blocked.is_empty()
            && self
                .preview
                .as_ref()
                .is_ok_and(|targets| sources.iter().zip(targets).any(|(s, t)| s.path != *t))
    }

    fn size(&self, error: bool) -> gpui::Size<gpui::Pixels> {
        let mut height = if self.replace { 336. } else { 320. };
        if error {
            height += 48.;
        }
        if !self.blocked.is_empty() {
            height += 90.;
        }
        size(px(410.), px(height))
    }

    fn option(&self, replace: bool, key: &'static str, cx: &Context<Panel>) -> Stateful<Div> {
        let checked = replace == self.replace;
        target(key)
            .debug_selector(move || key.into())
            .aria_label(tr(key))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(5.))
            .when(rtl(), |s| s.flex_row_reverse())
            .child(
                div()
                    .size(px(16.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if checked {
                        rgba(0x087affff)
                    } else {
                        rgba(0x88888832)
                    })
                    .when(checked, |s| {
                        s.child(div().rounded_full().size(px(5.)).bg(rgb(0xffffff)))
                    }),
            )
            .child(tr(key))
            .on_click(cx.listener(move |panel, _, w, cx| {
                let state = &mut panel.model.rename;
                state.replace = replace;
                state.refresh(&panel.model.sources);
                panel.error = None;
                if replace {
                    panel.focus_field(Input::Find, w, cx);
                } else {
                    panel.unmark_text(w, cx);
                    panel.cancel_drag();
                    panel.field = None;
                    cx.notify();
                }
            }))
    }

    fn variable_buttons(&self, dark: bool, cx: &Context<Panel>) -> Stateful<Div> {
        row()
            .id("rename-variables")
            .debug_selector(|| "rename-variables".into())
            .px(px(10.))
            .child(small(tr("rename-variables")))
            .children(Variable::ALL.map(|var| {
                let token = var.localized(self.language);
                target(token)
                    .debug_selector(move || token.into())
                    .aria_label(token)
                    .cursor_pointer()
                    .rounded(px(7.))
                    .px(px(6.))
                    .py(px(2.))
                    .text_size(px(11.5))
                    .line_height(px(16.))
                    .text_color(rgb(if dark { 0x85bcff } else { 0x065db3 }))
                    .bg(rgba(0x087aff1a))
                    .hover(|s| s.bg(rgba(0x087aff33)))
                    .active(|s| s.bg(rgba(0x087aff50)))
                    .child(token)
                    .on_click(cx.listener(move |panel, _, w, cx| {
                        panel.insert_at_caret(Input::Format, token, w, cx)
                    }))
            }))
    }

    fn info(&self, detail: Detail, _window: &Window, cx: &Context<Panel>) -> Div {
        let key = if detail == Detail::Counter {
            "rename-example"
        } else {
            "rename-preview"
        };
        #[cfg(target_os = "macos")]
        if crate::macos::view(_window).is_some() {
            return crate::macos::hint::button(
                key,
                |p| &mut p.model.rename.hint,
                move |p| detail.rows(p),
                cx,
            );
        }
        let panel = cx.weak_entity();
        div().flex_none().child(
            crate::info_button(key)
                .tooltip_show_delay(Duration::from_millis(150))
                .hoverable_tooltip(move |_, cx| {
                    let rows = panel.upgrade().and_then(|p| detail.rows(p.read(cx)));
                    cx.new(|_| Tooltip(rows)).into()
                }),
        )
    }

    fn render(
        &self,
        panel: &Panel,
        content: Div,
        dark: bool,
        window: &Window,
        cx: &Context<Panel>,
    ) -> Div {
        let enabled = self.ready(&panel.sources);
        let submit = button("rename-start", "arc-continue", ButtonStyle::Primary)
            .when(!enabled, |b| b.opacity(0.45).cursor_default())
            .when(enabled, |b| {
                b.on_click(cx.listener(|p, _, w, cx| p.start_rename(w, cx)))
            });
        let content = content.child(form::header(
            crate::shelf::source_count(&panel.sources),
            Panel::close,
            "rename-title",
            submit,
            dark,
            cx,
        ));
        if self.busy {
            return content.child(small(tr("rename-busy")));
        }
        let mut body = div().flex().flex_col().gap(px(10.));
        if let Some(dir) = self.blocked.first() {
            body = body.child(
                card()
                    .child(
                        row()
                            .child(label(counted("rename-folders", self.blocked.len())))
                            .child(action("rename-access", false, cx, |p, w, cx| {
                                p.authorize(w, cx)
                            })),
                    )
                    .child(
                        small(dir.display().to_string())
                            .truncate()
                            .text_ellipsis_middle(),
                    ),
            );
        }
        let line = || row().h(px(41.)).border_t_1().border_color(rgba(0x88888824));
        let mut form = card().gap(px(0.)).py(px(0.)).child(
            row()
                .h(px(39.))
                .gap(px(14.))
                .child(label(tr("rename-option")))
                .child(self.option(false, "rename-custom", cx))
                .child(self.option(true, "rename-replace", cx)),
        );
        let field = |key, input| {
            panel
                .input(key, input, cx)
                .bg(if dark {
                    rgba(0x00000020)
                } else {
                    rgba(0xffffffbd)
                })
                .h(px(26.))
        };
        let text_row = |key, input| {
            line()
                .child(label(tr(key)))
                .child(div().flex().w(px(177.)).child(field(key, input)))
        };
        if self.replace {
            form = form
                .child(text_row("rename-find", Input::Find))
                .child(text_row("rename-with", Input::With))
                .child(
                    line().child(
                        toggle("rename-case", self.case_sensitive, cx, |p, cx| {
                            let state = &mut p.model.rename;
                            state.case_sensitive = !state.case_sensitive;
                            state.refresh(&p.model.sources);
                            p.error = None;
                            cx.notify();
                        })
                        .w_full(),
                    ),
                );
        } else {
            form = form.child(text_row("rename-format", Input::Format)).child(
                line()
                    .child(label(tr("rename-start-at")))
                    .child(
                        div()
                            .flex()
                            .w(px(68.))
                            .child(field("rename-number", Input::Start)),
                    )
                    .child(self.info(Detail::Counter, window, cx)),
            );
        }
        let mut sample = line().h(px(46.)).child(tr("rename-preview"));
        match &self.preview {
            Ok(_) if self.duplicate => {
                sample = sample
                    .child(
                        label(tr("rename-duplicate"))
                            .text_size(px(11.5))
                            .text_color(rgb(0xd24739)),
                    )
                    .child(self.info(Detail::Preview, window, cx));
            }
            Ok(targets) => {
                let first = targets.first().map(|t| filename(t)).unwrap_or_default();
                sample = sample
                    .child(
                        label(first)
                            .line_clamp(2)
                            .text_size(px(12.))
                            .line_height(px(15.))
                            .opacity(0.65)
                            .when(!rtl(), |s| s.text_right()),
                    )
                    .child(self.info(Detail::Preview, window, cx));
            }
            Err(e) => sample = sample.child(label(e).text_size(px(11.5)).text_color(rgb(0xd24739))),
        }
        body = body.child(form.child(sample));
        if !self.replace {
            body = body.child(self.variable_buttons(dark, cx));
        }
        if let Some(error) = &panel.error {
            body = body.child(small(error).text_color(rgb(0xd24739)));
        }
        content
            .child(
                div()
                    .id("rename-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&panel.scroll)
                    .child(body),
            )
            .child(
                card().child(toggle("rename-close", self.close, cx, |panel, cx| {
                    let state = &mut panel.model.rename;
                    state.close = !state.close;
                    cx.notify();
                })),
            )
    }
}

impl Detail {
    fn rows(self, panel: &Panel) -> Option<Vec<[String; 2]>> {
        if self == Detail::Counter {
            return None;
        }
        let targets = panel.rename.preview.as_ref().ok()?;
        Some(
            panel
                .sources
                .iter()
                .zip(targets)
                .map(|(s, t)| [filename(&s.path), filename(t)])
                .collect(),
        )
    }
}

struct Tooltip(Option<Vec<[String; 2]>>);

impl Render for Tooltip {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let dark = matches!(
            w.appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        );
        let bubble = card()
            .w(px(300.))
            .gap(px(5.))
            .p(px(9.))
            .shadow_lg()
            .border_1()
            .border_color(rgba(0x88888855))
            .text_color(rgb(if dark { 0xf6f6f7 } else { 0x303033 }))
            .bg(rgba(if dark { 0x303034fa } else { 0xfafafcfa }))
            .text_size(px(11.5))
            .line_height(px(15.));
        let Some(rows) = &self.0 else {
            return bubble
                .w(px(270.))
                .text_size(px(13.))
                .line_height(px(17.))
                .child(
                    div()
                        .id("counter-hint")
                        .debug_selector(|| "counter-hint".into())
                        .child(tr("rename-example")),
                );
        };
        let columns = |a: String, b: String| {
            row()
                .child(label(a).opacity(0.75))
                .child(label(b).when(!rtl(), |s| s.text_right()))
        };
        bubble
            .child(
                columns(tr("rename-current"), tr("rename-new")).font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                div()
                    .id("rename-table")
                    .debug_selector(|| "rename-table".into())
                    .max_h(px(156.))
                    .overflow_y_scroll()
                    .children(rows.iter().map(|[a, b]| {
                        columns(a.clone(), b.clone())
                            .py(px(4.))
                            .border_t_1()
                            .border_color(rgba(0x88888838))
                    })),
            )
    }
}

fn filename(path: &Path) -> String {
    ltr(path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned())
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::ui::form::click;
    use std::fs;

    fn hover(w: &mut gpui::VisualTestContext, key: &'static str) {
        let pos = w.debug_bounds(key).unwrap().center();
        w.simulate_mouse_move(pos, None, Default::default());
        w.run_until_parked();
        w.executor().advance_clock(Duration::from_millis(200));
        w.run_until_parked();
    }

    fn open<'a>(
        paths: &[PathBuf],
        cx: &'a mut gpui::TestAppContext,
    ) -> (gpui::Entity<ShelfWindow>, &'a mut gpui::VisualTestContext) {
        let (owner, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|window, cx| {
            owner.update(cx, |s, cx| {
                s.shelf.add(paths);
                s.shelf.apply_scan(s.shelf.scan()());
                s.perform(crate::ShelfAction::RenameFiles, window, cx);
            })
        });
        w.run_until_parked();
        w.simulate_resize(size(px(410.), px(320.)));
        (owner, w)
    }

    #[gpui::test]
    #[ignore = "Changes the process language. Run serially."]
    fn language_changes_update_open_rename_tokens(cx: &mut gpui::TestAppContext) {
        let previous = locale();
        crate::i18n::set_language("de");
        let file = tempfile::NamedTempFile::new().unwrap();
        let (owner, w) = open(&[file.path().to_owned()], cx);
        let panel = owner.read_with(w, |v, _| v.panel::<Panel>());
        let current = |w: &mut gpui::VisualTestContext| {
            panel.read_with(w, |p, _| {
                let state = &p.rename;
                (
                    state.fields[Input::Format as usize].to_string(),
                    state.preview.clone().unwrap(),
                )
            })
        };
        w.simulate_keystrokes("tab");
        w.simulate_input("Reise_#datum_#zahler_#original");
        let targets = current(w).1;
        for language in ["en", "fa", "de", "en"] {
            crate::i18n::set_language(language);
            w.update(|_, cx| cx.refresh_windows());
            w.run_until_parked();
            let (pattern, names) = current(w);
            assert_eq!(batch_rename::variables(&pattern).count(), 3);
            for (range, var) in batch_rename::variables(&pattern) {
                let token = var.localized(language);
                assert_eq!(&pattern[range], token);
                assert!(w.debug_bounds(token).is_some());
            }
            assert_eq!(names, targets);
            assert!(w.debug_bounds("rename-variables").is_some());
        }
        assert_eq!(current(w).0, "Reise_#date_#counter_#original");
        w.simulate_keystrokes("backspace");
        assert_eq!(current(w).0, "Reise_#date_#counter_");
        crate::i18n::set_language(previous);
    }

    #[gpui::test]
    fn rename_variables_stay_visible_and_date_preview_matches_disk(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["a.json", "b.png", "c.png"].map(|p| dir.path().join(p));
        for file in &paths {
            fs::write(file, "test").unwrap();
        }
        let (owner, w) = open(&paths, cx);
        let panel = owner.read_with(w, |v, _| v.panel::<Panel>());
        w.simulate_keystrokes("tab");
        w.simulate_input("neu_");
        w.run_until_parked();
        assert!(panel.read_with(w, |p, _| p.rename.duplicate));
        assert!(w.debug_bounds("rename-variables").is_some());
        w.simulate_input("#datum");
        w.run_until_parked();
        assert!(w.debug_bounds("rename-variables").is_some());
        let targets = panel.read_with(w, |p, _| {
            let state = &p.rename;
            assert!(state.ready(&p.sources));
            state.preview.clone().unwrap()
        });
        for (path, suffix) in targets.iter().zip(["_1.json", "_2.png", "_3.png"]) {
            assert!(path.to_string_lossy().ends_with(suffix), "{path:?}");
        }
        click(w, "arc-continue");
        assert!(targets.iter().all(|path| path.exists()));
    }

    #[gpui::test]
    fn rename_variable_click_uses_format_caret_and_selection(cx: &mut gpui::TestAppContext) {
        let file = tempfile::NamedTempFile::new().unwrap();
        let (owner, w) = open(&[file.path().to_owned()], cx);
        let panel = owner.read_with(w, |v, _| v.panel::<Panel>());
        let format = |w: &mut gpui::VisualTestContext| {
            panel.read_with(w, |p, _| {
                assert!(p.field == Some(Input::Format));
                p.rename.fields[Input::Format as usize].to_string()
            })
        };
        let date = Variable::Date.localized(locale());
        let counter = Variable::Counter.localized(locale());
        let original = Variable::Original.localized(locale());
        click(w, original);
        assert_eq!(format(w), tr("rename-default") + original);
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        w.simulate_keystrokes(&format!("{primary}-a"));
        w.simulate_input("München__x");
        w.simulate_keystrokes("left left tab");
        click(w, date);
        assert_eq!(format(w), format!("München_{date}_x"));
        click(w, counter);
        assert_eq!(format(w), format!("München_{date}{counter}_x"));
        w.simulate_keystrokes(&format!("{primary}-z"));
        assert_eq!(format(w), format!("München_{date}_x"));
        w.simulate_keystrokes(&format!("{primary}-a"));
        click(w, original);
        assert_eq!(format(w), original);
    }

    #[gpui::test]
    fn rename_format_only_focuses_by_click_or_tab(cx: &mut gpui::TestAppContext) {
        let file = tempfile::NamedTempFile::new().unwrap();
        let (owner, w) = open(&[file.path().to_owned()], cx);
        let panel = owner.read_with(w, |v, _| v.panel::<Panel>());
        let field = |w: &mut gpui::VisualTestContext| panel.read_with(w, |p, _| p.field);
        assert!(field(w).is_none());
        click(w, "rename-replace");
        assert!(field(w) == Some(Input::Find));
        click(w, "rename-custom");
        assert!(field(w).is_none());
        w.simulate_keystrokes("tab");
        assert!(field(w) == Some(Input::Format));
        click(w, "rename-custom");
        assert!(field(w).is_none());
        click(w, "rename-format");
        assert!(field(w) == Some(Input::Format));
    }

    #[gpui::test]
    fn rename_token_deletes_as_one_edit_only_in_format(cx: &mut gpui::TestAppContext) {
        let file = tempfile::NamedTempFile::new().unwrap();
        let (owner, w) = open(&[file.path().to_owned()], cx);
        let panel = owner.read_with(w, |v, _| v.panel::<Panel>());
        let text = |w: &mut gpui::VisualTestContext, input: Input| {
            panel.read_with(w, |p, _| p.rename.fields[input as usize].to_string())
        };
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        click(w, "rename-format");
        w.simulate_keystrokes(&format!("{primary}-a"));
        w.simulate_input("neu_#datum");
        w.simulate_keystrokes("backspace");
        assert_eq!(text(w, Input::Format), "neu_");
        w.simulate_keystrokes(&format!("{primary}-z"));
        assert_eq!(text(w, Input::Format), "neu_#datum");
        w.simulate_keystrokes("end");
        w.simulate_input("#original");
        w.simulate_keystrokes("backspace");
        assert_eq!(text(w, Input::Format), "neu_#datum");
        w.simulate_keystrokes("backspace");
        w.simulate_input("#datu");
        w.simulate_keystrokes("backspace");
        assert_eq!(text(w, Input::Format), "neu_#dat");
        click(w, "rename-replace");
        w.simulate_input("#datum");
        w.simulate_keystrokes("backspace");
        assert_eq!(text(w, Input::Find), "#datu");
    }

    #[gpui::test]
    fn rename_replace_aligns_inputs_and_updates_case_matching(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["Photo.txt", "photo.jpg"].map(|p| dir.path().join(p));
        for path in &paths {
            fs::write(path, "test").unwrap();
        }
        let (owner, w) = open(&paths, cx);
        let panel = owner.read_with(w, |v, _| v.panel::<Panel>());
        let names = |w: &mut gpui::VisualTestContext| {
            panel.read_with(w, |p, _| p.rename.preview.clone().unwrap())
        };
        click(w, "rename-replace");
        w.simulate_resize(size(px(410.), px(336.)));
        let find = w.debug_bounds("rename-find").unwrap();
        let with = w.debug_bounds("rename-with").unwrap();
        assert_eq!(find.left(), with.left());
        assert_eq!(find.size, with.size);
        assert_eq!(names(w), paths);
        w.simulate_keystrokes("p h o t o tab x");
        assert_eq!(names(w), ["x.txt", "x.jpg"].map(|p| dir.path().join(p)));
        click(w, "rename-case");
        assert_eq!(names(w), [paths[0].clone(), dir.path().join("x.jpg")]);
        click(w, "rename-close");
        click(w, "arc-continue");
        assert!(paths[0].exists() && dir.path().join("x.jpg").exists());
        assert!(!paths[1].exists());
    }

    #[gpui::test]
    fn rename_in_place_previews_names_and_preserves_shelf(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["photo.jpg", "file.txt"].map(|p| dir.path().join(p));
        for file in &paths {
            fs::write(file, "data").unwrap();
        }
        let (owner, w) = open(&paths, cx);
        let panel = owner.read_with(w, |v, _| v.panel::<Panel>());
        hover(w, "rename-example");
        assert!(w.debug_bounds("counter-hint").is_some());
        click(w, "rename-number");
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        w.simulate_keystrokes(&format!("{primary}-a 5"));
        hover(w, "rename-preview");
        assert_eq!(
            panel.read_with(w, |p, cx| p.size(cx)),
            size(px(410.), px(320.))
        );
        assert!(w.debug_bounds("rename-table").is_some());
        let targets = panel.read_with(w, |p, _| p.rename.preview.clone().unwrap());
        assert!(targets[0].ends_with("new_5.jpg") || targets[0].ends_with("neu_5.jpg"));
        assert!(targets[1].ends_with("new_6.txt") || targets[1].ends_with("neu_6.txt"));
        click(w, "rename-close");
        assert!(!panel.read_with(w, |p, _| p.rename.close));
        click(w, "arc-continue");
        owner.read_with(w, |v, _| {
            assert!(v.action_panel.is_none());
            assert_eq!(v.shelf.items[0].path, targets[0]);
            assert_eq!(v.shelf.items[1].path, targets[1]);
            assert_eq!(v.move_requests, 0);
        });
        assert!(targets.iter().all(|p| p.exists()));
    }

    #[gpui::test]
    fn rename_close_only_after_success(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["one.txt", "two.txt"].map(|p| dir.path().join(p));
        for file in &paths {
            fs::write(file, "data").unwrap();
        }
        let (owner, w) = open(&paths, cx);
        click(w, "rename-format");
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        w.simulate_keystrokes(&format!("{primary}-a x"));
        click(w, "arc-continue");
        assert!(paths.iter().all(|p| p.exists()));
        assert!(owner.read_with(w, |v, cx| { v.panel::<Panel>().read(cx).rename.duplicate }));
        click(w, "rename-replace");
        w.simulate_keystrokes("o n e tab n e w");
        click(w, "arc-continue");
        assert!(!paths[0].exists() && paths[1].exists());
        assert!(dir.path().join("new.txt").exists());
        cx.update(|c| assert!(c.windows().is_empty()));
    }

    #[gpui::test]
    fn rename_replace_errors_stay_open_and_back_is_safe(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["apple.txt", "banana.txt"].map(|p| dir.path().join(p));
        for file in &paths {
            fs::write(file, "data").unwrap();
        }
        fs::write(dir.path().join("pear.txt"), "keep").unwrap();
        let (owner, w) = open(&paths, cx);
        let panel = owner.read_with(w, |v, _| v.panel::<Panel>());
        click(w, "rename-replace");
        w.simulate_keystrokes("a p p l e tab p e a r");
        assert_eq!(
            panel.read_with(w, |p, _| p.rename.preview.as_ref().unwrap()[0].clone()),
            dir.path().join("pear.txt")
        );
        click(w, "arc-continue");
        assert!(panel.read_with(w, |p, _| p.error.is_some() && !p.editing_disabled()));
        click(w, "arc-return");
        assert!(owner.read_with(w, |s, _| s.action_panel.is_none()));
        assert!(paths.iter().all(|p| p.exists()));
        assert_eq!(
            fs::read_to_string(dir.path().join("pear.txt")).unwrap(),
            "keep"
        );
    }
}
