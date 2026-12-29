#[cfg(target_os = "macos")]
use crate::macos::{
    self, apps, hint, menu,
    shortcuts::{self, Binding, Shortcuts},
};
#[cfg(target_os = "macos")]
mod pages;

use gpui::{
    App, Context, Div, Entity, FocusHandle, FontWeight, Image, KeyDownEvent, Stateful, Window, div,
    img, prelude::*, px, rgb, rgba, size,
};
use std::sync::Arc;
#[cfg(all(test, debug_assertions, target_os = "macos"))]
use std::time::Duration;

use super::about::{self, About};
#[cfg(target_os = "macos")]
use super::activation::{Activation, Destination, Modifier, Position, Sensitivity};
use crate::{
    i18n::{rtl, tr},
    icon, target,
};

#[cfg(target_os = "macos")]
const CURSOR: &str = "M3 3l14 10-7 1-4 6zM10 14l4 7M14 4h5m-3 4h6";
#[cfg(target_os = "macos")]
const SHIFT: &str = "M3 13L12 4l9 9h-5v7H8v-7z";
#[cfg(target_os = "macos")]
const KEYBOARD: &str = "M2 5h20v14H2zM5 9h1m3 0h1m3 0h1m3 0h1M5 12h1m3 0h1m3 0h1m3 0h1M8 16h8";
#[cfg(target_os = "macos")]
const POSITION: &str = "M3 4h18v16H3zM13 7h5v4h-5z";
#[cfg(target_os = "macos")]
const CLIPBOARD: &str = "M9 5H5v16h14V5h-4M9 3h6v4H9zM9 14h6m-3-3v6";
#[cfg(target_os = "macos")]
const IGNORED: &str = "M3 3l18 18M9 4h11v11M4 9v11h11";

use super::profile::Profile;
use crate::flow::ui::preferences::Tools;
use crate::ui::theme::Theme;
#[cfg(target_os = "macos")]
use gpui::{PathPromptOptions, Task};
pub(crate) const THEMES: &[(Theme, &str)] = &[
    (Theme::System, "pref-system"),
    (Theme::Light, "pref-light"),
    (Theme::Dark, "pref-dark"),
];

pub(crate) const LANGUAGES: &[(&str, &str)] = &[
    ("", "system-language"),
    ("ar", "@العربية"),
    ("bn", "@বাংলা"),
    ("cs", "@Čeština"),
    ("da", "@Dansk"),
    ("de", "@Deutsch"),
    ("el", "@Ελληνικά"),
    ("en", "@English"),
    ("es", "@Español"),
    ("fa", "@فارسی"),
    ("fi", "@Suomi"),
    ("fr", "@Français"),
    ("he", "@עברית"),
    ("hi", "@हिन्दी"),
    ("hu", "@Magyar"),
    ("id", "@Bahasa Indonesia"),
    ("it", "@Italiano"),
    ("ja", "@日本語"),
    ("ko", "@한국어"),
    ("ms", "@Bahasa Melayu"),
    ("nb", "@Norsk bokmål"),
    ("nl", "@Nederlands"),
    ("pl", "@Polski"),
    ("pt", "@Português (Brasil)"),
    ("pt-PT", "@Português (Portugal)"),
    ("ro", "@Română"),
    ("ru", "@Русский"),
    ("sv", "@Svenska"),
    ("th", "@ไทย"),
    ("tr", "@Türkçe"),
    ("uk", "@Українська"),
    ("ur", "@اردو"),
    ("vi", "@Tiếng Việt"),
    ("zh", "@简体中文"),
    ("zh-TW", "@繁體中文"),
];
pub(crate) fn app_language(cx: &App) -> (&'static str, &'static str) {
    #[cfg(target_os = "macos")]
    let tag = cx
        .try_global::<Activation>()
        .map(|prefs| prefs.language.as_str());
    #[cfg(not(target_os = "macos"))]
    let tag = cx
        .try_global::<Profile>()
        .map(|p| p.options.language.as_str());
    LANGUAGES
        .iter()
        .copied()
        .find(|&(key, _)| Some(key) == tag)
        .unwrap_or(LANGUAGES[0])
}

pub(crate) fn set_language(tag: &str, cx: &mut App) {
    #[cfg(target_os = "macos")]
    Activation::edit(cx, |p| p.language = tag.into());
    #[cfg(not(target_os = "macos"))]
    Profile::edit(cx, |p| p.language = tag.into());
}

mod shared;
pub(crate) fn check_updates(cx: &mut App) {
    open_at(Some(Page::General), cx);
    crate::updates::check(cx);
}
pub fn open(cx: &mut App) {
    open_at(None, cx);
}
pub(crate) fn open_ocr(cx: &mut App) {
    cx.defer(|cx| open_at(Some(Page::Ocr), cx));
}
#[cfg(all(test, not(target_os = "macos")))]
pub(crate) fn open_archive_settings(cx: &mut App) {
    open_at(Some(Page::Archives), cx);
}
#[cfg(all(test, not(target_os = "macos")))]
pub(crate) fn archive_settings(cx: &App) -> Vec<Entity<crate::archive::ui::Panel>> {
    cx.windows()
        .into_iter()
        .filter_map(|h| h.downcast::<Preferences>())
        .filter_map(|h| h.read(cx).ok()?.archives.clone())
        .collect()
}
#[cfg(target_os = "linux")]
pub(crate) fn open_about(cx: &mut App) {
    open_with(cx, Preferences::show_about);
}

fn open_at(page: Option<Page>, cx: &mut App) {
    open_with(cx, move |v, cx| {
        if let Some(page) = page {
            v.sheet = None;
            v.navigate(page, cx);
        }
    });
}

fn open_with(
    cx: &mut App,
    show: impl FnOnce(&mut Preferences, &mut Context<Preferences>) + 'static,
) {
    if let Some(h) = cx
        .windows()
        .into_iter()
        .find_map(|h| h.downcast::<Preferences>())
    {
        cx.activate(true);
        let _ = h.update(cx, |v, w, cx| {
            show(v, cx);
            w.activate_window();
        });
        return;
    }
    let build = move |w: &mut Window, cx: &mut Context<Preferences>| {
        let mut v = Preferences::new(w, cx);
        show(&mut v, cx);
        v
    };
    let extent = size(px(700.), px(600.));
    #[cfg(target_os = "macos")]
    macos::open_panel(cx, extent, build);
    #[cfg(not(target_os = "macos"))]
    {
        cx.activate(true);
        let bounds = gpui::Bounds::centered(None, extent, cx);
        cx.open_window(
            gpui::WindowOptions {
                #[cfg(target_os = "linux")]
                app_id: Some(crate::platform::APP_ID.into()),
                #[cfg(target_os = "linux")]
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("ReadyDrop".into()),
                    ..Default::default()
                }),
                window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                is_resizable: false,
                is_minimizable: false,
                ..Default::default()
            },
            move |w, cx| {
                crate::ui::theme::follow_system(w);
                cx.new(|cx| build(w, cx))
            },
        )
        .detach_and_log_err(cx);
    }
}

// Registered shortcuts reach the system handler before the focused GPUI view.
#[cfg(target_os = "macos")]
pub(crate) fn capture(binding: Binding, cx: &mut App) -> bool {
    let Some(handle) = cx.active_window().and_then(|w| w.downcast::<Preferences>()) else {
        return false;
    };
    handle
        .update(cx, |this, _, cx| this.record(|| Some(binding), cx))
        .unwrap_or(false)
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Archives,
    Pictures,
    Documents,
    Markdown,
    Video,
    Ocr,
    Privacy,
    Storage,
    #[cfg(target_os = "macos")]
    Activation,
    Interaction,
    General,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            #[cfg(target_os = "macos")]
            Self::Activation => "activation",
            Self::Interaction => "interactions",
            Self::General => "general",
            Self::Archives => "archives",
            Self::Pictures => "flow-photo",
            Self::Documents => "flow-pdf",
            Self::Markdown => "md-documents",
            Self::Video => "pref-video",
            Self::Ocr => "pref-ocr",
            Self::Privacy => "red-settings",
            Self::Storage => "pref-storage",
        }
    }
}

struct Preferences {
    pickers: crate::ui::components::picker::Pickers,
    #[cfg(target_os = "macos")]
    _activation: gpui::Subscription,
    page: Page,
    tools: Option<Entity<Tools>>,
    usage: Option<[Option<u64>; 4]>,
    measurement: u64,
    _history: gpui::Subscription,
    archives: Option<Entity<crate::archive::ui::Panel>>,
    #[cfg(target_os = "macos")]
    hint: Option<hint::Hint>,
    #[cfg(target_os = "macos")]
    login: Option<bool>,
    focus: FocusHandle,
    #[cfg(target_os = "linux")]
    sheet_focus: FocusHandle,
    logo: Arc<Image>,
    sheet: Option<Sheet>,
}

fn sheet_body(title: &'static str, content: Div) -> Div {
    div().child(
        div()
            .id("options-scroll")
            .max_h(px(500.))
            .overflow_y_scroll()
            .p(px(20.))
            .child(
                div()
                    .mb(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .when(rtl(), |s| s.text_right())
                    .child(tr(title)),
            )
            .child(content),
    )
}

enum Sheet {
    #[cfg(target_os = "macos")]
    Actions,
    #[cfg(target_os = "macos")]
    Advanced,
    Data,
    About(Entity<About>),
    #[cfg(target_os = "macos")]
    Shortcuts {
        recording: Option<usize>,
        error: bool,
    },
    #[cfg(target_os = "macos")]
    LoadingApps {
        _task: Task<()>,
    },
    #[cfg(target_os = "macos")]
    Ignored(Vec<apps::Application>),
}

#[cfg(target_os = "macos")]
use crate::ui::components::form::check;
use crate::ui::components::form::line as row;
use crate::ui::components::{button::secondary as pill, form};
#[cfg(target_os = "macos")]
impl Preferences {
    fn preference<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        selected: T,
        choices: &'static [(T, &'static str)],
        apply: impl Fn(&mut Activation, T) + Copy + 'static,
    ) -> form::ControlGroup {
        self.pickers.select(id, selected, choices, move |v, cx| {
            Activation::edit(cx, |prefs| apply(prefs, v))
        })
    }
}

use crate::ui::components::preferences::{divider, group, setting};
#[cfg(target_os = "macos")]
fn info(control: impl IntoElement, key: &'static str, cx: &Context<Preferences>) -> Div {
    row()
        .gap(px(4.))
        .child(control)
        .child(hint::button(key, |p| &mut p.hint, |_| None, cx))
}

impl Preferences {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let handle = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = handle.update(cx, |this, cx| this.dismiss(window, cx));
            false
        });
        #[cfg(target_os = "macos")]
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() && this.page == Page::General {
                this.login = macos::login::enabled();
                if this.sheet.is_none() && window.focused(cx).is_none() {
                    window.focus(&this.focus, cx);
                }
                cx.notify();
            }
        });
        Self {
            pickers: Default::default(),
            #[cfg(target_os = "macos")]
            _activation: activation,
            #[cfg(target_os = "macos")]
            page: Page::Activation,
            #[cfg(not(target_os = "macos"))]
            page: Page::General,
            tools: None,
            usage: None,
            measurement: 0,
            _history: cx.observe_global::<crate::app::recovery::HistoryWritten>(|v, cx| {
                if matches!(v.sheet, Some(Sheet::Data)) {
                    v.measure(cx);
                    cx.notify()
                }
            }),
            archives: None,
            #[cfg(target_os = "macos")]
            hint: None,
            #[cfg(target_os = "macos")]
            login: None,
            focus,
            #[cfg(target_os = "linux")]
            sheet_focus: cx.focus_handle(),
            logo: about::logo(),
            sheet: None,
        }
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        {
            self.hint = None;
        }
        if self.sheet.take().is_none() {
            crate::close_panel(window, cx);
        } else {
            #[cfg(target_os = "linux")]
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    #[cfg(target_os = "macos")]
    fn record(
        &mut self,
        binding: impl FnOnce() -> Option<Binding>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Sheet::Shortcuts {
            recording: Some(index),
            ..
        }) = self.sheet
        else {
            return false;
        };
        let success = binding().is_some_and(|b| shortcuts::change(index, b, cx));
        self.sheet = Some(Sheet::Shortcuts {
            recording: (!success).then_some(index),
            error: !success,
        });
        cx.notify();
        true
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let command = stroke.modifiers.platform && stroke.modifiers.number_of_modifiers() == 1;
        #[cfg(target_os = "macos")]
        if stroke.key != "escape" && self.record(Binding::record, cx) {
            cx.stop_propagation();
            return;
        }
        #[cfg(target_os = "macos")]
        if stroke.key == "escape"
            && matches!(
                self.sheet,
                Some(Sheet::Shortcuts {
                    recording: Some(_),
                    ..
                })
            )
        {
            self.sheet = Some(Sheet::Shortcuts {
                recording: None,
                error: false,
            });
            cx.stop_propagation();
            return;
        }
        if stroke.key == "escape" || (command && stroke.key == "w") {
            self.dismiss(window, cx);
        } else if stroke.key == "tab" {
            form::tab(stroke.modifiers.shift, window, cx);
            #[cfg(target_os = "linux")]
            if self.sheet.is_some() && !self.sheet_focus.contains_focused(window, cx) {
                // The modal is the last tab group. Wrap at either edge without
                // leaving a covered control focused for the next keystroke.
                if stroke.modifiers.shift {
                    window.focus(&self.focus, cx);
                    window.focus_prev(cx);
                } else {
                    window.focus(&self.sheet_focus, cx);
                    window.focus_next(cx);
                }
            }
            return;
        } else if self.sheet.is_some() && stroke.key == "enter" && self.focus.is_focused(window) {
            self.sheet = None;
        } else if command && self.sheet.is_none() {
            #[cfg(target_os = "macos")]
            menu::dispatch_shortcut(&stroke.key, cx);
        } else if (self.tools.is_some() || self.page == Page::Archives) && self.sheet.is_none() {
            // Let the platform input handler deliver text and composition to the editor.
            return;
        }
        cx.stop_propagation();
        cx.notify();
    }

    #[cfg(target_os = "macos")]
    fn toggle_preference(
        label: &'static str,
        checked: bool,
        update: fn(&mut Activation, bool),
        cx: &Context<Self>,
    ) -> form::Control {
        form::switch(label, checked, form::SwitchStyle::Preference).on_click(cx.listener(
            move |_, _, _, cx| {
                Activation::edit(cx, |prefs| update(prefs, !checked));
                cx.notify();
            },
        ))
    }

    #[cfg(target_os = "macos")]
    fn activation(&self, dark: bool, cx: &Context<Self>) -> Div {
        let prefs = cx.global::<Activation>();
        let group = || group(dark);
        let options = |picker| divider().child(row().justify_end().h(px(42.)).child(picker));
        let shake = group()
            .child(setting(
                CURSOR,
                "shake",
                Some("shake-help"),
                Self::toggle_preference("shake", prefs.shake, |p, v| p.shake = v, cx),
            ))
            .when(prefs.shake, |s| {
                s.child(options(self.preference(
                    "sensitivity",
                    prefs.sensitivity,
                    &[
                        (Sensitivity::Standard, "sensitivity-normal"),
                        (Sensitivity::High, "sensitivity-high"),
                        (Sensitivity::Maximum, "sensitivity-max"),
                    ],
                    |p, v| p.sensitivity = v,
                )))
            });
        let modifier = group()
            .child(setting(
                SHIFT,
                "modifier",
                Some("modifier-help"),
                Self::toggle_preference("modifier", prefs.hold, |p, v| p.hold = v, cx),
            ))
            .when(prefs.hold, |s| {
                s.child(options(self.preference(
                    "modifier-key",
                    prefs.modifier,
                    &[
                        (Modifier::Shift, "shift"),
                        (Modifier::Command, "command"),
                        (Modifier::Control, "control"),
                    ],
                    |p, v| p.modifier = v,
                )))
            });
        let keys = group().child(setting(
            KEYBOARD,
            "shortcuts",
            None,
            pill("edit-shortcuts", "edit").on_click(cx.listener(|this, _, _, cx| {
                this.sheet = Some(Sheet::Shortcuts {
                    recording: None,
                    error: false,
                });
                cx.notify();
            })),
        ));
        let position = self.preference(
            "position",
            prefs.position,
            &[
                (Position::TopRight, "top-right"),
                (Position::TopLeft, "top-left"),
                (Position::BottomRight, "bottom-right"),
                (Position::BottomLeft, "bottom-left"),
                (Position::Center, "screen-center"),
                (Position::Pointer, "at-pointer"),
            ],
            |p, v| p.position = v,
        );
        let clipboard = self.preference(
            "clipboard-target",
            prefs.clipboard,
            &[
                (Destination::New, "new-shelf"),
                (Destination::Visible, "visible-shelf"),
                (Destination::LastClosed, "last-closed"),
            ],
            |p, v| p.clipboard = v,
        );
        let ignored = pill("edit-apps", "edit").on_click(cx.listener(|this, _, window, cx| {
            this.load_apps(window, cx);
        }));
        let other = group()
            .child(setting(
                POSITION,
                "position",
                Some("position-help"),
                position,
            ))
            .child(divider().child(setting(
                CLIPBOARD,
                "clipboard-target",
                Some("clipboard-help"),
                clipboard,
            )))
            .child(divider().child(setting(IGNORED, "ignored-apps", None, ignored)));
        div()
            .child(
                div()
                    .text_center()
                    .whitespace_normal()
                    .px(px(45.))
                    .opacity(0.62)
                    .mt(px(7.))
                    .mb(px(22.))
                    .child(tr("activation-help")),
            )
            .child(shake)
            .child(modifier)
            .child(keys)
            .child(other)
    }

    fn content(&self, colors: crate::ui::Palette, cx: &Context<Self>) -> Stateful<Div> {
        let dark = colors.dark;
        div()
            .id(self.page.title())
            .when(cx.try_global::<Profile>().is_some_and(|p| p.error), |s| {
                s.child(form::validation(tr("pref-save-failed")))
            })
            .when_some(self.archives.as_ref(), |el, panel| {
                el.track_scroll(&panel.read(cx).scroll)
            })
            .min_w_0()
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .bg(rgb(colors.surface))
            .px(px(20.))
            .pt(px(31.))
            .pb(px(10.))
            .child(
                div()
                    .text_center()
                    .text_size(px(19.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .when(self.page.title() != "activation", |s| s.mb(px(22.)))
                    .child(tr(self.page.title())),
            )
            .child(match self.page {
                #[cfg(target_os = "macos")]
                Page::Activation => self.activation(dark, cx),
                Page::Interaction => self.interactions(dark, cx),
                Page::General => self
                    .general(dark, cx)
                    .child(self.appearance(dark, cx))
                    .child(self.updates(dark, cx)),
                Page::Archives => div().child(self.archives.clone().unwrap()),
                Page::Storage => unreachable!("storage routes through General"),
                Page::Pictures
                | Page::Documents
                | Page::Markdown
                | Page::Ocr
                | Page::Privacy
                | Page::Video => div().child(self.tools.clone().unwrap()),
            })
    }

    fn show_about(&mut self, cx: &mut Context<Self>) {
        self.sheet = Some(Sheet::About(
            cx.new(|cx| About::sheet(self.logo.clone(), cx)),
        ));
        cx.notify();
    }

    fn sidebar(&self, colors: crate::ui::Palette, active: bool, cx: &Context<Self>) -> Div {
        let about = target("show-about")
            .aria_label(tr("about"))
            .mx(px(6.))
            .mb(px(16.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .h(px(90.))
            .rounded(px(12.))
            .hover(|s| s.bg(rgba(colors.hover)))
            .cursor_pointer()
            .child(img(self.logo.clone()).size(px(34.)))
            .child(
                row()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .child("ReadyDrop")
                    .child(div().opacity(0.6).child(about::VERSION)),
            )
            .on_click(cx.listener(|this, _, _, cx| this.show_about(cx)));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(200.))
            .h_full()
            .px(px(10.))
            .pt(px(42.))
            .justify_between()
            .when(rtl(), |s| s.border_l_1())
            .when(!rtl(), |s| s.border_r_1())
            .border_color(rgba(0x88888844))
            .child(div().children([
#[cfg(target_os = "macos")]
                (Page::Activation, CURSOR, 0x2bbe50),
                (Page::Interaction, "M12 2v20M9 5H3v14h6m6 0h6V5h-6M6 12h2m8-1 2 3",0xb54ce1),
                (Page::General, "M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1",0x96969c),
                (Page::Pictures,"M3 4h18v16H3zM4 16l5-6 5 5 3-3 4 5M16 8h1",0x42ae77),
                (Page::Documents,"M5 2h10l4 4v16H5zM9 10h6m-6 4h6m-6 4h4",0xdd5255),
                (Page::Video,"M3 6h12v12H3zM15 10l6-3v10l-6-3",0x2659a3),
                (Page::Markdown,"M4 3h16v18H4zM7 8h10M7 12h10M7 16h6",0x3872b3),
                (Page::Privacy,"M12 2l8 3v6q0 7-8 11Q4 18 4 11V5zM8 11h8",0x3872b3),
                (Page::Ocr,"M3 8V3h5m8 0h5v5M3 16v5h5m8 0h5v-5M8 8h8m-4 0v8",0x00979d),
                (Page::Archives,"M3 4h18v5H3zM5 9v11h14V9M10 13h4",0xed9727)
            ].into_iter().enumerate().map(|(i,(page,path,color))| {
                row().id(("page",i)).aria_label(tr(page.title()))
                    .gap(px(6.)).px(px(6.)).min_h(px(32.)).rounded(px(8.))
                    .cursor_pointer()
                    .when(page == self.page,|s| s.bg(rgba(colors.selected)).when(active,|s| s.bg(rgb(crate::ui::theme::PRIMARY)).text_color(rgb(crate::ui::theme::ON_PRIMARY)).font_weight(FontWeight::MEDIUM)))
                    .when(page != self.page,|s| s.hover(|s| s.bg(rgba(colors.hover))))
                    .child(row().flex_none().size(px(20.)).rounded(px(5.)).bg(rgb(color))
                       .justify_center().child(icon(path,16.,0xffffff)))
                    .child(div().flex_1().min_w_0().whitespace_normal().when(rtl(), |s| s.text_right()).child(tr(page.title())))
                    .on_click(cx.listener(move |this,_,_,cx| {
                        this.navigate(page,cx);
                    }))
            })))
            .child(about)
    }

    #[cfg(target_os = "macos")]
    fn load_apps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Paint the sheet first. Closing it drops the task and discards late results.
        let (ready, frame) = async_channel::bounded(1);
        window.on_next_frame(move |_, _| {
            let _ = ready.try_send(());
        });
        let ignored = cx.global::<Activation>().ignored.clone();
        let task = cx.spawn(async move |this, cx| {
            if frame.recv().await.is_err() {
                return;
            }
            let rows = cx
                .background_spawn(async move { apps::choices(ignored) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.sheet = Some(Sheet::Ignored(rows));
                cx.notify();
            });
        });
        self.sheet = Some(Sheet::LoadingApps { _task: task });
        cx.notify();
    }

    #[cfg(target_os = "macos")]
    fn applications(rows: Option<&[apps::Application]>, cx: &Context<Self>) -> Div {
        let selected = &cx.global::<Activation>().ignored;
        let list = div()
            .id("apps-scroll")
            .h(px(310.))
            .overflow_y_scroll()
            .border_1()
            .border_color(rgba(0x88888840))
            .rounded(px(10.))
            .p(px(8.))
            .when(rows.is_none(), |s| s.child(form::loading("loading-apps")))
            .children(rows.unwrap_or_default().iter().enumerate().map(|(i, app)| {
                let id = app.id.clone();
                let name = app.name.clone();
                target(("app", i))
                    .aria_label(name.clone())
                    .rounded(px(7.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(6.))
                    .cursor_pointer()
                    .when(i % 2 == 1, |s| s.bg(rgba(0x88888816)))
                    .hover(|s| s.bg(rgba(0x8888882b)))
                    .child(check(selected.contains_key(&id)))
                    .when_some(app.icon.clone(), |s, image| {
                        s.child(img(image).size(px(16.)))
                    })
                    .child(div().truncate().child(name.clone()))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        Activation::edit(cx, |prefs| {
                            if prefs.ignored.remove(&id).is_none() {
                                prefs.ignored.insert(id.clone(), name.clone());
                            }
                        });
                        cx.notify();
                    }))
            }));
        div()
            .p(px(16.))
            .child(div().mb(px(10.)).child(tr("ignore-help")))
            .when_some(rows, |v, apps| {
                let entries: Vec<_> = apps
                    .iter()
                    .map(|a| (a.id.clone(), a.name.clone()))
                    .collect();
                let n = entries
                    .iter()
                    .filter(|(k, _)| selected.contains_key(k))
                    .count();
                v.child(
                    form::Selection::new(n, entries.len())
                        .with_hidden(!selected.is_empty())
                        .controls("bulk-apps", cx, move |_, all, cx| {
                            Activation::edit(cx, |prefs| {
                                if all {
                                    prefs.ignored.extend(entries.iter().cloned())
                                } else {
                                    prefs.ignored.clear()
                                }
                            })
                        }),
                )
            })
            .child(list)
    }

    #[cfg(target_os = "macos")]
    fn add_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(tr("add-app").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    let Some(Sheet::Ignored(_)) = &this.sheet else {
                        return;
                    };
                    Activation::edit(cx, |prefs| {
                        prefs
                            .ignored
                            .extend(paths.iter().filter_map(|path| apps::bundle(path)));
                    });
                    this.load_apps(window, cx);
                });
            }
        })
        .detach();
    }

    #[cfg(target_os = "macos")]
    fn shortcuts(recording: Option<usize>, error: bool, cx: &Context<Self>) -> Div {
        let bindings = cx.global::<Activation>().shortcuts;
        let rows = shortcuts::COMMANDS
            .into_iter()
            .enumerate()
            .map(|(i, label)| {
                let binding = bindings.0[i];
                let toggle = target(("enable", i))
                    .aria_label(tr(label))
                    .cursor_pointer()
                    .child(check(binding.enabled))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut next = binding;
                        next.enabled = !binding.enabled;
                        this.sheet = Some(Sheet::Shortcuts {
                            recording: None,
                            error: !shortcuts::change(i, next, cx),
                        });
                        cx.notify();
                    }));
                let active = recording == Some(i);
                let record = target(("record", i))
                    .aria_label(tr(label))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .w(px(78.))
                    .h(px(24.))
                    .bg(rgba(0x88888827))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0x88888840)))
                    .when(active, |s| {
                        s.border_2().border_color(rgb(crate::ui::theme::PRIMARY))
                    })
                    .child(if active {
                        "…".into()
                    } else {
                        binding.label()
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sheet = Some(Sheet::Shortcuts {
                            recording: Some(i),
                            error: false,
                        });
                        cx.notify();
                    }));
                row()
                    .min_h(px(38.))
                    .px(px(10.))
                    .gap(px(9.))
                    .when(i % 2 == 1, |s| s.bg(rgba(0x88888816)))
                    .child(toggle)
                    .child(div().flex_1().child(tr(label)))
                    .child(record)
            });
        div()
            .p(px(16.))
            .child(div().font_weight(FontWeight::BOLD).child(tr("shortcuts")))
            .child(div().mt(px(6.)).mb(px(14.)).child(tr("shortcut-help")))
            .child(
                form::Selection::new(
                    bindings.0.iter().filter(|b| b.enabled).count(),
                    bindings.0.len(),
                )
                .controls("bulk-shortcuts", cx, move |v, all, cx| {
                    let mut error = false;
                    for (i, mut binding) in bindings.0.into_iter().enumerate() {
                        binding.enabled = all;
                        error |= !shortcuts::change(i, binding, cx);
                    }
                    v.sheet = Some(Sheet::Shortcuts {
                        recording: None,
                        error,
                    });
                }),
            )
            .child(
                div()
                    .border_1()
                    .rounded(px(8.))
                    .border_color(rgba(0x88888840))
                    .children(rows),
            )
            .when(error, |s| {
                s.child(form::validation(tr("shortcut-error")).mt(px(8.)))
            })
    }

    fn modal(&self, sheet: &Sheet, colors: crate::ui::Palette, cx: &Context<Self>) -> Div {
        let dark = colors.dark;
        let (width, content) = match sheet {
            #[cfg(target_os = "macos")]
            Sheet::Actions => (500., self.actions(dark, cx)),
            #[cfg(target_os = "macos")]
            Sheet::Advanced => (500., Self::advanced(dark, cx)),
            Sheet::Data => (460., sheet_body("app-data", self.storage(dark, cx))),
            Sheet::About(about) => (400., div().h(px(520.)).child(about.clone())),
            #[cfg(target_os = "macos")]
            Sheet::LoadingApps { .. } => (430., Self::applications(None, cx)),
            #[cfg(target_os = "macos")]
            Sheet::Ignored(apps) => (430., Self::applications(Some(apps), cx)),
            #[cfg(target_os = "macos")]
            Sheet::Shortcuts { recording, error } => {
                (490., Self::shortcuts(*recording, *error, cx))
            }
        };
        let buttons = row()
            .h(px(54.))
            .px(px(16.))
            .border_t_1()
            .border_color(rgba(0x88888838));
        #[cfg(target_os = "macos")]
        let buttons = buttons
            .when(matches!(sheet, Sheet::Actions), |s| {
                s.child(
                    pill("reset-actions", "restore-defaults").on_click(cx.listener(
                        |_, _, _, cx| {
                            Activation::edit(cx, |p| p.interaction.submenu.clear());
                            cx.notify();
                        },
                    )),
                )
            })
            .when(matches!(sheet, Sheet::Ignored(_)), |s| {
                s.child(
                    pill("add-app", "+")
                        .accessible_label("add-app")
                        .on_click(cx.listener(|this, _, window, cx| this.add_app(window, cx))),
                )
            })
            .when(matches!(sheet, Sheet::Shortcuts { .. }), |s| {
                s.child(
                    pill("reset-shortcuts", "restore-defaults").on_click(cx.listener(
                        |this, _, _, cx| {
                            let mut error = false;
                            for (i, default) in Shortcuts::default().0.into_iter().enumerate() {
                                error |= !shortcuts::change(i, default, cx);
                            }
                            this.sheet = Some(Sheet::Shortcuts {
                                recording: None,
                                error,
                            });
                            cx.notify();
                        },
                    )),
                )
            });
        let buttons = buttons.child(div().flex_1()).child(
            form::button("done", "done", form::ButtonStyle::Primary)
                .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx))),
        );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x00000036))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(width))
                    .rounded(px(16.))
                    .bg(rgb(colors.background))
                    .shadow_xl()
                    .border_1()
                    .border_color(rgba(0x88888855))
                    .child(content)
                    .child(buttons),
            )
    }
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = crate::ui::Palette::window(window);
        #[cfg(target_os = "linux")]
        if self.sheet.is_some() && !self.sheet_focus.contains_focused(window, cx) {
            window.focus(&self.sheet_focus, cx);
        }
        self.pickers
            .scope(row())
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(rgb(colors.text))
            .bg(rgb(colors.background))
            .child(self.sidebar(colors, window.is_window_active(), cx))
            .child(self.content(colors, cx))
            .when_some(self.sheet.as_ref(), |s, sheet| {
                let modal = self.modal(sheet, colors, cx);
                #[cfg(target_os = "linux")]
                let modal = modal
                    .track_focus(&self.sheet_focus)
                    .tab_group()
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" && this.sheet_focus.is_focused(window) {
                            this.dismiss(window, cx);
                            cx.stop_propagation();
                        }
                    }));
                s.child(modal)
            })
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use gpui::{TestAppContext, point};

    #[gpui::test]
    fn sidebar_opens_interactions_and_general_sheets(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(Activation::default()));
        let (preferences, panel) = cx.add_window_view(Preferences::new);
        panel.simulate_resize(size(px(700.), px(600.)));
        panel.simulate_click(point(px(78.), px(90.)), Default::default());
        assert!(preferences.read_with(panel, |v, _| v.page == Page::Interaction));
        panel.simulate_click(point(px(625.), px(218.)), Default::default());
        assert!(preferences.read_with(panel, |v, _| matches!(v.sheet, Some(Sheet::Actions))));
        panel.simulate_keystrokes("escape");
        panel.simulate_click(point(px(630.), px(466.)), Default::default());
        assert!(preferences.read_with(panel, |v, _| matches!(v.sheet, Some(Sheet::Advanced))));
        panel.simulate_keystrokes("escape");
        panel.simulate_click(point(px(86.), px(122.)), Default::default());
        assert!(preferences.read_with(panel, |v, _| v.page == Page::General));
        panel.simulate_click(point(px(630.), px(155.)), Default::default());
        assert!(preferences.read_with(panel, |v, _| matches!(v.sheet, Some(Sheet::Data))));
        panel.simulate_keystrokes("escape");
        assert!(preferences.read_with(panel, |v, _| v.sheet.is_none() && v.page == Page::General));
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn info_cursor_stays_on_the_entire_target_after_hover_delay(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(Activation::default()));
        let (_, panel) = cx.add_window_view(Preferences::new);
        panel.simulate_resize(size(px(700.), px(600.)));
        panel.simulate_click(point(px(78.), px(90.)), Default::default());
        for key in ["manual-first", "smart-help", "align-help", "aside-help"] {
            let bounds = panel.debug_bounds(key).unwrap();
            for offset in [-9., 0., 9.] {
                let position = bounds.center() + point(px(offset), px(0.));
                panel.simulate_mouse_move(position, None, Default::default());
                panel
                    .cx
                    .executor()
                    .advance_clock(Duration::from_millis(600));
                panel.update(|window, cx| window.simulate_next_frame(cx));
                let state = panel.cx.update(|cx| cx.debug_state());
                assert_eq!(state["windows"][0]["cursor_style"], "PointingHand", "{key}");
            }
        }
    }

    #[gpui::test]
    fn closing_the_app_picker_before_the_first_frame_cancels_loading(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(Activation::default()));
        let (preferences, panel) = cx.add_window_view(Preferences::new);
        panel.update(|window, cx| {
            preferences.update(cx, |view, cx| {
                view.load_apps(window, cx);
                assert!(matches!(view.sheet, Some(Sheet::LoadingApps { .. })));
                view.dismiss(window, cx);
            });
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
        assert!(preferences.read_with(cx, |view, _| view.sheet.is_none()));
    }

    #[gpui::test]
    fn about_is_modal_and_dismisses_back_to_preferences(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(Activation::default()));
        let (preferences, panel) = cx.add_window_view(Preferences::new);
        panel.simulate_resize(size(px(700.), px(600.)));
        for key in [None, Some("escape"), Some("cmd-w"), Some("enter")] {
            panel.simulate_click(point(px(98.), px(542.)), Default::default());
            assert!(preferences.read_with(panel, |v, _| matches!(v.sheet, Some(Sheet::About(_)))));
            panel.simulate_click(point(px(655.), px(149.)), Default::default());
            assert!(preferences.read_with(panel, |_, cx| cx.global::<Activation>().shake));
            if let Some(key) = key {
                panel.simulate_keystrokes(key);
            } else {
                panel.simulate_click(point(px(498.), px(557.)), Default::default());
            }
            assert!(preferences.read_with(panel, |v, _| v.sheet.is_none()));
        }
        cx.update(|cx| assert_eq!(cx.windows().len(), 1));
    }
}
