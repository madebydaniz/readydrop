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
};
use gpui::{
    AnimationExt, App, Context, Keystroke, MouseButton, Window, div, prelude::*, px, rgb, rgba,
};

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

    pub(super) fn edit_settings(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key.key.as_str() {
            "escape" => self.editor = None,
            "enter" => self.save_settings(window, cx),
            _ => {
                if let Some(editor) = &mut self.editor {
                    editor.input(key, cx);
                }
            }
        }
        cx.notify();
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor.take() {
            self.apply_settings(editor.draft, window, cx);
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

pub struct Editor {
    draft: Settings,
    selected: bool,
}

impl Editor {
    pub fn new(settings: &Settings) -> Self {
        Self {
            draft: settings.clone(),
            selected: true,
        }
    }

    fn input(&mut self, key: &Keystroke, cx: &App) {
        let shortcut = key.modifiers.control || key.modifiers.platform;
        let name = &mut self.draft.name;
        let text = match key.key.as_str() {
            "a" if shortcut => {
                self.selected = true;
                return;
            }
            "v" if shortcut => cx.read_from_clipboard().and_then(|item| item.text()),
            "backspace" | "delete" => {
                if self.selected {
                    name.clear();
                } else {
                    name.pop();
                }
                self.selected = false;
                return;
            }
            "space" => Some(" ".into()),
            _ if !shortcut => key.key_char.clone(),
            _ => None,
        };
        if let Some(text) = text {
            if self.selected {
                name.clear();
            }
            self.selected = false;
            name.extend(text.chars().filter(|ch| !ch.is_control()));
        }
    }

    pub fn panel(&self, cx: &Context<ShelfWindow>) -> impl IntoElement {
        let field = target("name")
            .aria_label(tr("shelf-name"))
            .flex_1()
            .min_w_0()
            .px_2()
            .py_1()
            .rounded(px(7.))
            .border_2()
            .border_color(rgb(BLUE))
            .bg(rgb(0xffffff))
            .cursor_text()
            .child(
                div()
                    .truncate()
                    .text_ellipsis_start()
                    .when(self.selected && !self.draft.name.is_empty(), |s| {
                        s.bg(rgba(0x197afa35))
                    })
                    .when(self.draft.name.is_empty(), |s| s.text_color(rgb(MUTED)))
                    .child(if self.draft.name.is_empty() {
                        tr("shelf-name")
                    } else {
                        self.draft.name.clone()
                    }),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(editor) = &mut this.editor {
                    editor.selected = true;
                }
                cx.notify();
            }));
        let swatches = COLORS.into_iter().enumerate().map(|(i, color)| {
            target(("color", i))
                .aria_label(tr(COLOR_NAMES[i]))
                .size(px(27.))
                .rounded_full()
                .border_2()
                .border_color(if self.draft.color == i {
                    rgb(BLUE)
                } else {
                    rgb(0xffffff)
                })
                .bg(rgb(color))
                .cursor_pointer()
                .hover(|s| s.opacity(0.75))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(editor) = &mut this.editor {
                        editor.draft.color = i;
                    }
                    cx.notify();
                }))
        });
        let pinned = self.draft.pinned;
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
                if let Some(editor) = &mut this.editor {
                    editor.draft.pinned = !editor.draft.pinned;
                }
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
                                cx.listener(|this, _, window, cx| this.save_settings(window, cx)),
                            ),
                    ),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x0000000c))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.save_settings(window, cx);
                }),
            )
            .child(card.with_animation("settings", motion(120), |el, t| el.opacity(t)))
    }
}
