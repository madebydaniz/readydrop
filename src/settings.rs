#[cfg(target_os = "macos")]
pub(crate) mod about;
#[cfg(target_os = "macos")]
pub(crate) mod activation;
#[cfg(target_os = "macos")]
pub(crate) mod interaction;
#[cfg(target_os = "macos")]
pub(crate) mod preferences;
use crate::{
    BLUE, INK, MUTED, ShelfWindow,
    i18n::{self, tr},
    icon, motion, target,
    ui::input::{Editor, FieldKey, Fields, TextForm},
};
use gpui::{AnimationExt, App, Context, MouseButton, Window, div, prelude::*, px, rgb, rgba};

pub const COLOR_NAMES: [&str; 10] = [
    "default", "orange", "yellow", "green", "mint", "blue", "purple", "coral", "olive", "sage",
];
pub const COLORS: [u32; 10] = [
    0x838385, 0xff794f, 0xffc715, 0x7dce3a, 0x42e6d5, 0x519fff, 0x834aff, 0xfa8176, 0xa19100,
    0x608e57,
];

#[derive(Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub name: String,
    pub color: usize,
    pub pinned: bool,
    #[cfg(target_os = "macos")]
    pub own_space: bool,
}

impl Settings {
    pub fn accent(&self) -> Option<u32> {
        (self.color != 0).then(|| COLORS[self.color])
    }
}

#[cfg(any(local_model, target_os = "macos"))]
pub(super) fn smart_names(_cx: &App) -> bool {
    #[cfg(target_os = "macos")]
    return _cx
        .try_global::<activation::Activation>()
        .is_none_or(|p| p.interaction.smart_names);
    #[cfg(not(target_os = "macos"))]
    true
}

impl ShelfWindow {
    pub(super) fn pinned_shelves(&self, cx: &Context<Self>) -> Vec<impl IntoElement> {
        cx.windows()
            .into_iter()
            .filter_map(|handle| {
                let other = handle.downcast::<Self>()?.read(cx).ok()?;
                if !other.settings.pinned {
                    return None;
                }
                let title = other.title.clone();
                Some((handle, title))
            })
            .enumerate()
            .map(|(index, (handle, title))| {
                target(("pin", index))
                    .cursor_pointer()
                    .flex()
                    .gap_1()
                    .items_center()
                    .h(px(30.))
                    .px_2()
                    .rounded(px(8.))
                    .hover(|s| s.bg(rgba(0x00000012)))
                    .child(icon(crate::PIN, 14., MUTED))
                    .child(div().min_w_0().truncate().child(title))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.menu_open = false;
                        let _ = handle.update(cx, |_, window, _| window.activate_window());
                        cx.notify();
                    }))
            })
            .collect()
    }

    pub(crate) fn dismiss_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub(super) fn refresh_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.title_task = None;
        if self.shelf.items.is_empty() {
            self.scan_task = None;
            if let Some(job) = &self.running {
                job.cancel();
            }
            self.retry = None;
        }
        self.title = if self.settings.name.is_empty() {
            #[cfg(local_model)]
            if !self.shelf.items.is_empty() && !cfg!(test) && smart_names(cx) {
                self.title_task = Some(crate::naming::request(&self.shelf, window, cx));
            }
            self.shelf.default_name()
        } else {
            self.settings.name.clone()
        };
        self.sync_title(window, cx);
    }

    pub(super) fn sync_title(&mut self, window: &mut Window, _cx: &App) {
        window.set_window_title(&self.title);
        #[cfg(target_os = "macos")]
        crate::macos::menu::sync_pin(
            &mut self.pin,
            self.settings.pinned,
            &self.title,
            window,
            _cx,
        );
    }

    pub(crate) fn apply_settings(
        &mut self,
        mut settings: Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Changing only color or pin must not turn a suggested title into a manual name.
        if self.settings.name.is_empty() && settings.name == self.title {
            settings.name.clear();
        }
        settings.name = settings.name.trim().to_owned();
        #[cfg(target_os = "macos")]
        {
            self.overrides.color |= settings.color != self.settings.color;
            self.overrides.space |= settings.own_space != self.settings.own_space;
        }
        self.set_settings(settings, window, cx);
    }

    pub(super) fn set_settings(
        &mut self,
        settings: Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings == settings {
            return;
        }

        #[cfg(target_os = "macos")]
        {
            if self.settings.own_space != settings.own_space {
                crate::macos::settings::keep_in_space(window, settings.own_space);
            }
        }
        let renamed = self.settings.name != settings.name;
        self.settings = settings;
        if renamed {
            self.refresh_title(window, cx);
        } else {
            self.sync_title(window, cx);
        }
        cx.notify();
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Name;
impl FieldKey for Name {}

pub(crate) struct ShelfDraft {
    name: Editor,
    color: usize,
    pinned: bool,
}

pub(crate) type ShelfForm = TextForm<ShelfDraft, Name>;

impl ShelfForm {
    pub(crate) fn open(settings: Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut form = Self::new(
            ShelfDraft {
                name: settings.name.into(),
                color: settings.color,
                pinned: settings.pinned,
            },
            cx,
        );
        form.focus_field(Name, window, cx);
        form
    }

    fn finish(&mut self, apply: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shelf) = window.root::<ShelfWindow>().flatten() else {
            return;
        };
        let form = cx.entity();
        shelf.update(cx, |view, cx| {
            if view.editor.as_ref() != Some(&form) {
                return;
            }
            view.dismiss_editor(window, cx);
            if apply {
                let mut settings = view.settings.clone();
                settings.name = self.name.to_string();
                settings.color = self.color;
                settings.pinned = self.pinned;
                view.apply_settings(settings, window, cx);
            }
        });
    }
}

impl Fields<Name> for ShelfForm {
    const ESCAPE_BLURS_FIELD: bool = false;

    fn editor(&self, _: Name) -> &Editor {
        &self.name
    }
    fn editor_mut(&mut self, _: Name) -> &mut Editor {
        &mut self.name
    }
    fn on_edit(&mut self, _: &mut Context<Self>) {}
    fn focus_order(&self, _: &App) -> Vec<Name> {
        vec![Name]
    }
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish(false, window, cx);
        cx.stop_propagation();
    }
    fn submit(&mut self, _: Name, window: &mut Window, cx: &mut Context<Self>) {
        self.finish(true, window, cx);
    }
    fn editing_disabled(&self) -> bool {
        false
    }
}

impl Render for ShelfForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = self
            .input("shelf-name", Name, cx)
            .border_2()
            .bg(rgb(0xffffff));
        let swatches = COLORS.into_iter().enumerate().map(|(i, color)| {
            target(("color", i))
                .aria_label(tr(COLOR_NAMES[i]))
                .size(px(27.))
                .rounded_full()
                .border_2()
                .border_color(if self.color == i {
                    rgb(BLUE)
                } else {
                    rgb(0xffffff)
                })
                .bg(rgb(color))
                .cursor_pointer()
                .hover(|s| s.opacity(0.75))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.color = i;
                    cx.notify();
                }))
        });
        let pinned = self.pinned;
        let pin = target("pin")
            .flex()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .when(i18n::rtl(), |row| row.flex_row_reverse())
            .child(tr("pin"))
            .child(
                div()
                    .w(px(36.))
                    .h(px(21.))
                    .p(px(2.))
                    .rounded_full()
                    .flex()
                    .bg(rgb(if pinned { BLUE } else { 0xc9c9cd }))
                    .when(pinned, |s| s.justify_end())
                    .child(
                        div()
                            .size(px(17.))
                            .rounded_full()
                            .bg(rgb(0xffffff))
                            .shadow_sm(),
                    ),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.pinned = !this.pinned;
                cx.notify();
            }));
        let card = target("settings-card")
            .w(px(294.))
            .p_4()
            .rounded(px(19.))
            .bg(rgb(0xfafafc))
            .shadow_lg()
            .border_1()
            .border_color(rgba(0x00000021))
            .flex()
            .flex_col()
            .gap_3()
            .text_color(rgb(INK))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .when(i18n::rtl(), |row| row.flex_row_reverse())
                    .child(
                        div()
                            .w(px(70.))
                            .when(i18n::rtl(), |s| s.text_right())
                            .child(tr("name")),
                    )
                    .child(field),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .when(i18n::rtl(), |row| row.flex_row_reverse())
                    .child(tr("color"))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(9.))
                            .w(px(171.))
                            .children(swatches),
                    ),
            )
            .child(pin)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(MUTED))
                            .child(tr("shelf-only")),
                    )
                    .child(
                        target("save-settings")
                            .rounded_full()
                            .bg(rgb(BLUE))
                            .text_color(rgb(0xffffff))
                            .px_3()
                            .py_1()
                            .cursor_pointer()
                            .child(tr("done"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.submit(Name, window, cx)),
                            ),
                    ),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x0000000c))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.submit(Name, window, cx);
                }),
            )
            .child(card.with_animation("settings", motion(120), |el, t| el.opacity(t)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        ClipboardEntry, ClipboardItem, Entity, EntityInputHandler, ExternalPaths, TestAppContext,
        VisualTestContext, point,
    };

    fn open_name(
        cx: &mut TestAppContext,
    ) -> (
        Entity<ShelfWindow>,
        Entity<ShelfForm>,
        &mut VisualTestContext,
    ) {
        let (shelf, w) = cx.add_window_view(ShelfWindow::new);
        w.update(|window, cx| {
            shelf.update(cx, |s, cx| {
                s.apply_settings(
                    Settings {
                        name: "Atlas Export".into(),
                        color: 2,
                        ..Default::default()
                    },
                    window,
                    cx,
                );
                s.toggle(window, cx);
            });
        });
        w.simulate_resize(crate::panel_size(true));
        w.simulate_click(point(px(258.), px(30.)), Default::default());
        w.run_until_parked();
        let form = shelf.read_with(w, |s, _| s.editor.clone().unwrap());
        (shelf, form, w)
    }

    #[gpui::test]
    fn shelf_name_edits_a_selection_and_commits_only_on_apply(cx: &mut TestAppContext) {
        let (shelf, form, w) = open_name(cx);
        let [a, b] = form.read_with(w, |f, _| {
            [6, 8].map(|i| f.name.layout().rects(i..i)[0].center())
        });
        w.simulate_click(a, Default::default());
        form.read_with(w, |f, _| assert_eq!(f.name.selection(), 6..6));
        w.simulate_mouse_down(a, MouseButton::Left, Default::default());
        w.simulate_mouse_move(b, MouseButton::Left, Default::default());
        w.simulate_mouse_up(b, MouseButton::Left, Default::default());
        w.update(|_, cx| shelf.update(cx, |_, cx| cx.notify()));
        w.run_until_parked();
        form.read_with(w, |f, _| assert_eq!(f.name.selection(), 6..8));
        w.simulate_keystrokes("i m");
        w.update(|window, cx| {
            assert_eq!(&*form.read(cx).name, "Atlas import");
            assert!(form.read(cx).focus.is_focused(window));
            assert_eq!(shelf.read(cx).settings.name, "Atlas Export");
            assert_eq!(shelf.read(cx).title, "Atlas Export");
        });
        w.simulate_keystrokes("enter");
        w.update(|window, cx| {
            let s = shelf.read(cx);
            assert_eq!(s.settings.name, "Atlas import");
            assert_eq!(s.title, "Atlas import");
            assert_eq!(s.settings.color, 2);
            assert!(!s.settings.pinned);
            assert!(s.editor.is_none() && s.focus.is_focused(window));
        });
    }

    #[gpui::test]
    fn shelf_name_owns_shortcuts_until_escape_discards_the_draft(cx: &mut TestAppContext) {
        let (shelf, form, w) = open_name(cx);
        let file = tempfile::NamedTempFile::new().unwrap();
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        w.simulate_keystrokes(&format!("home shift-right {primary}-c end {primary}-v"));
        form.read_with(w, |f, _| assert_eq!(&*f.name, "Atlas ExportA"));
        w.simulate_keystrokes(&format!("shift-left {primary}-x {primary}-z"));
        form.read_with(w, |f, _| assert_eq!(&*f.name, "Atlas ExportA"));
        w.simulate_keystrokes(&format!("{primary}-shift-z"));
        form.read_with(w, |f, _| assert_eq!(&*f.name, "Atlas Export"));
        w.simulate_keystrokes(&format!("{primary}-a x"));
        w.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem {
                entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(
                    [file.path().to_owned()].into_iter().collect(),
                ))],
            })
        });
        w.simulate_keystrokes(&format!("{primary}-v"));
        w.simulate_click(point(px(208.), px(119.)), Default::default());
        w.simulate_click(point(px(306.), px(190.)), Default::default());
        form.read_with(w, |f, _| {
            assert_eq!(&*f.name, format!("x{}", file.path().display()));
            assert_eq!(f.color, 1);
            assert!(f.pinned);
        });
        w.simulate_keystrokes("escape");
        w.update(|window, cx| {
            let s = shelf.read(cx);
            assert!(s.editor.is_none() && s.focus.is_focused(window));
            assert!(s.expanded && s.shelf.items.is_empty());
            assert_eq!(s.settings.name, "Atlas Export");
            assert_eq!(s.settings.color, 2);
            assert!(!s.settings.pinned);
        });
        w.simulate_keystrokes("escape");
        assert!(!shelf.read_with(w, |s, _| s.expanded));
    }

    #[gpui::test]
    fn shelf_name_waits_for_composition_before_enter_or_escape(cx: &mut TestAppContext) {
        let (shelf, form, w) = open_name(cx);
        w.simulate_keystrokes("end");
        w.update(|window, cx| {
            form.update(cx, |f, cx| {
                f.replace_and_mark_text_in_range(None, " فایل", Some(5..5), window, cx);
            })
        });
        // simulate_keystrokes also inserts a newline for Enter, replacing the marked text.
        for key in ["enter", "escape"] {
            w.simulate_event(gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse(key).unwrap(),
                is_held: false,
                prefer_character_input: false,
            });
        }
        w.update(|window, cx| {
            let s = shelf.read(cx);
            assert_eq!(s.settings.name, "Atlas Export");
            assert!(s.editor.as_ref() == Some(&form));
            form.update(cx, |f, cx| {
                assert!(f.name.composing());
                f.replace_text_in_range(None, " فارسی ", window, cx);
                assert!(!f.name.composing());
            });
        });
        w.simulate_keystrokes("enter");
        shelf.read_with(w, |s, _| assert_eq!(s.settings.name, "Atlas Export فارسی"));
    }
}
