use crate::macos::{
    self, apps, hint, menu,
    shortcuts::{self, Binding, Shortcuts},
};
mod pages;

use gpui::{
    Animation, AnimationExt, App, Context, Div, Entity, FocusHandle, FontWeight, Image,
    KeyDownEvent, PathPromptOptions, Stateful, Task, Transformation, Window, WindowAppearance, div,
    img, percentage, prelude::*, px, rgb, rgba, size, svg,
};
use std::{sync::Arc, time::Duration};

use super::{
    about::{self, About},
    activation::{Activation, Destination, Modifier, Position, Sensitivity},
};
use crate::{
    i18n::{rtl, tr},
    icon, target,
};

const CURSOR: &str = "M3 3l14 10-7 1-4 6zM10 14l4 7M14 4h5m-3 4h6";
const SHIFT: &str = "M3 13L12 4l9 9h-5v7H8v-7z";
const KEYBOARD: &str = "M2 5h20v14H2zM5 9h1m3 0h1m3 0h1m3 0h1M5 12h1m3 0h1m3 0h1m3 0h1M8 16h8";
const POSITION: &str = "M3 4h18v16H3zM13 7h5v4h-5z";
const CLIPBOARD: &str = "M9 5H5v16h14V5h-4M9 3h6v4H9zM9 14h6m-3-3v6";
const IGNORED: &str = "M3 3l18 18M9 4h11v11M4 9v11h11";

pub fn open(cx: &mut App) {
    macos::open_panel(cx, size(px(700.), px(600.)), Preferences::new);
}

// Registered shortcuts reach the system handler before the focused GPUI view.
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
    Activation,
    Interaction,
    General,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Activation => "activation",
            Self::Interaction => "interactions",
            Self::General => "general",
            Self::Archives => "archives",
        }
    }
}

struct Preferences {
    _activation: gpui::Subscription,
    page: Page,
    archives: Option<Entity<crate::archive::ui::Panel>>,
    hint: Option<hint::Hint>,
    login: Option<bool>,
    focus: FocusHandle,
    logo: Arc<Image>,
    sheet: Option<Sheet>,
}

enum Sheet {
    Actions,
    Advanced,
    Data,
    About(Entity<About>),
    Shortcuts {
        recording: Option<usize>,
        error: bool,
    },
    LoadingApps {
        _task: Task<()>,
    },
    Ignored(Vec<apps::Application>),
}

use crate::ui::form::line as row;
fn pill(id: &'static str, label: &'static str) -> Stateful<Div> {
    target(id)
        .aria_label(tr(label))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(rgba(0x88888828))
        .h(px(24.))
        .px(px(12.))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0x88888845)))
        .child(tr(label))
}

fn check(checked: bool) -> Div {
    div()
        .size(px(16.))
        .flex_none()
        .rounded(px(5.))
        .bg(rgba(0x88888832))
        .when(checked, |s| {
            s.bg(rgb(0x087aff))
                .child(icon("M5 12l5 5L19 6", 16., 0xffffff))
        })
}

fn picker<T: Copy + PartialEq + 'static>(
    id: &'static str,
    selected: T,
    choices: &'static [(T, &'static str)],
    apply: impl Fn(&mut Activation, T) + Copy + 'static,
) -> Stateful<Div> {
    let label = choices
        .iter()
        .find(|(value, _)| *value == selected)
        .unwrap()
        .1;
    target(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .cursor_pointer()
        .rounded_full()
        .pl(px(8.))
        .pr(px(3.))
        .h(px(26.))
        .hover(|s| s.bg(rgba(0x88888822)))
        .aria_label(menu::choice_label(label))
        .child(menu::choice_label(label))
        .child(
            row()
                .justify_center()
                .rounded_full()
                .size(px(20.))
                .bg(rgba(0x88888828))
                .child(icon("M7 10l5-5 5 5M7 14l5 5 5-5", 15., 0x85858a)),
        )
        .on_click(move |_, window, cx| choose(choices, selected, apply, window, cx))
}

fn setting(
    path: &str,
    label: &'static str,
    help: Option<&'static str>,
    control: impl IntoElement,
) -> Div {
    row()
        .py(px(10.))
        .gap(px(10.))
        .min_h(px(44.))
        .child(div().flex_none().child(icon(path, 16., 0x8c8c91)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(rtl(), |s| s.text_right())
                .child(menu::choice_label(label))
                .when_some(help, |s, text| {
                    s.child(
                        div()
                            .mt(px(3.))
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .opacity(0.65)
                            .child(tr(text)),
                    )
                }),
        )
        .child(div().flex_none().child(control))
}

fn loading_apps() -> Div {
    let spinner = svg()
        .size(px(22.))
        .text_color(rgb(0x87878c))
        .data(
            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                <circle cx="12" cy="12" r="9" stroke="black" stroke-width="2.5"
                    stroke-dasharray="42 16" stroke-linecap="round" fill="none"/>
            </svg>"#,
        )
        .with_animation(
            "apps-spinner",
            Animation::new(Duration::from_millis(850)).repeat(),
            |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta))),
        );
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(spinner)
        .child(
            div()
                .text_size(px(12.))
                .opacity(0.65)
                .child(tr("loading-apps")),
        )
}

fn info(control: impl IntoElement, key: &'static str, cx: &Context<Preferences>) -> Div {
    row()
        .gap(px(4.))
        .child(control)
        .child(hint::button(key, |p| &mut p.hint, |_| None, cx))
}

fn choose<T: Copy + PartialEq + 'static>(
    choices: &'static [(T, &'static str)],
    selected: T,
    apply: impl Fn(&mut Activation, T) + Copy + 'static,
    window: &Window,
    cx: &App,
) {
    menu::choose_value(
        choices,
        selected,
        move |v, cx| {
            Activation::edit(cx, |prefs| apply(prefs, v));
        },
        window,
        cx,
    );
}

fn divider() -> Div {
    div().border_t_1().border_color(rgba(0x88888825))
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
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() && this.page == Page::General {
                this.login = macos::login::enabled();
                cx.notify();
            }
        });
        Self {
            _activation: activation,
            page: Page::Activation,
            archives: None,
            hint: None,
            login: None,
            focus,
            logo: about::logo(),
            sheet: None,
        }
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hint = None;
        if self.sheet.take().is_none() {
            macos::close(window, cx);
        } else {
            cx.notify();
        }
    }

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
        if stroke.key != "escape" && self.record(Binding::record, cx) {
            cx.stop_propagation();
            return;
        }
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
        } else if stroke.key == "escape" || (command && stroke.key == "w") {
            self.dismiss(window, cx);
        } else if self.sheet.is_some() && stroke.key == "enter" {
            self.sheet = None;
        } else if command && self.sheet.is_none() {
            menu::dispatch_shortcut(&stroke.key, cx);
        } else if self.page == Page::Archives && self.sheet.is_none() {
            // Let the platform input handler deliver text and composition to the editor.
            return;
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn toggle(
        label: &'static str,
        checked: bool,
        update: fn(&mut Activation, bool),
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        Self::switch(label, checked).on_click(cx.listener(move |_, _, _, cx| {
            Activation::edit(cx, |prefs| update(prefs, !checked));
            cx.notify();
        }))
    }

    fn switch(label: &'static str, checked: bool) -> Stateful<Div> {
        crate::ui::form::switch(label, checked, crate::ui::form::SwitchStyle::Preference)
    }

    fn group(dark: bool) -> Div {
        div()
            .bg(rgb(if dark { 0x353538 } else { 0xf2f2f3 }))
            .rounded(px(12.))
            .px(px(10.))
            .mb(px(10.))
    }

    fn activation(&self, dark: bool, cx: &Context<Self>) -> Div {
        let prefs = cx.global::<Activation>();
        let group = || Self::group(dark);
        let options = |picker| divider().child(row().justify_end().h(px(42.)).child(picker));
        let shake = group()
            .child(setting(
                CURSOR,
                "shake",
                Some("shake-help"),
                Self::toggle("shake", prefs.shake, |p, v| p.shake = v, cx),
            ))
            .when(prefs.shake, |s| {
                s.child(options(picker(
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
                Self::toggle("modifier", prefs.hold, |p, v| p.hold = v, cx),
            ))
            .when(prefs.hold, |s| {
                s.child(options(picker(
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
        let position = picker(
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
        let clipboard = picker(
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

    fn content(&self, dark: bool, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id(self.page.title())
            .when_some(self.archives.as_ref(), |el, panel| {
                el.track_scroll(&panel.read(cx).scroll)
            })
            .min_w_0()
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .bg(rgb(if dark { 0x29292c } else { 0xfafafa }))
            .px(px(20.))
            .pt(px(31.))
            .pb(px(10.))
            .child(
                div()
                    .text_center()
                    .text_size(px(19.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .when(self.page != Page::Activation, |s| s.mb(px(22.)))
                    .child(tr(self.page.title())),
            )
            .child(match self.page {
                Page::Activation => self.activation(dark, cx),
                Page::Interaction => self.interactions(dark, cx),
                Page::General => self.general(dark, cx),
                Page::Archives => div().child(self.archives.clone().unwrap()),
            })
    }

    fn sidebar(&self, active: bool, cx: &Context<Self>) -> Div {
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
            .hover(|s| s.bg(rgba(0x0000000c)))
            .cursor_pointer()
            .child(img(self.logo.clone()).size(px(34.)))
            .child(
                row()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .child("ReadyDrop")
                    .child(div().opacity(0.6).child(about::VERSION)),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.sheet = Some(Sheet::About(cx.new(|_| About::sheet(this.logo.clone()))));
                cx.notify();
            }));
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
                (Page::Activation, CURSOR, 0x2bbe50),
                (Page::Interaction, "M12 2v20M9 5H3v14h6m6 0h6V5h-6M6 12h2m8-1 2 3",0xb54ce1),
                (Page::General, "M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1",0x96969c),
                (Page::Archives,"M3 4h18v5H3zM5 9v11h14V9M10 13h4",0xed9727)
            ].into_iter().enumerate().map(|(i,(page,path,color))| {
                row().id(("page",i)).aria_label(tr(page.title()))
                    .gap(px(6.)).px(px(6.)).min_h(px(32.)).rounded(px(8.))
                    .cursor_pointer()
                    .when(page == self.page,|s| s.bg(rgba(0x88888830)).when(active,|s| s.bg(rgb(0x087aff)).text_color(rgb(0xffffff)).font_weight(FontWeight::MEDIUM)))
                    .when(page != self.page,|s| s.hover(|s| s.bg(rgba(0x88888818))))
                    .child(row().flex_none().size(px(20.)).rounded(px(5.)).bg(rgb(color))
                       .justify_center().child(icon(path,16.,0xffffff)))
                    .child(div().flex_1().when(rtl(), |s| s.text_right()).child(tr(page.title())))
                    .on_click(cx.listener(move |this,_,_,cx| {
                        this.hint = None;
                        this.page = page;
                        this.archives=(page==Page::Archives).then(||cx.new(crate::archive::ui::Panel::defaults));
                        if page == Page::General { this.login = macos::login::enabled(); }
                        cx.notify();
                    }))
            })))
            .child(about)
    }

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
            .when(rows.is_none(), |s| s.child(loading_apps()))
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
            .child(list)
    }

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
                    .when(active, |s| s.border_2().border_color(rgb(0x087aff)))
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
                div()
                    .border_1()
                    .rounded(px(8.))
                    .border_color(rgba(0x88888840))
                    .children(rows),
            )
            .when(error, |s| {
                s.child(
                    div()
                        .mt(px(8.))
                        .text_color(rgb(0xe35448))
                        .child(tr("shortcut-error")),
                )
            })
    }

    fn modal(sheet: &Sheet, background: u32, cx: &Context<Self>) -> Div {
        let dark = background != 0xffffff;
        let (width, content) = match sheet {
            Sheet::Actions => (500., Self::actions(dark, cx)),
            Sheet::Advanced => (500., Self::advanced(dark, cx)),
            Sheet::Data => (460., Self::data(dark, cx)),
            Sheet::About(about) => (400., div().h(px(520.)).child(about.clone())),
            Sheet::LoadingApps { .. } => (430., Self::applications(None, cx)),
            Sheet::Ignored(apps) => (430., Self::applications(Some(apps), cx)),
            Sheet::Shortcuts { recording, error } => {
                (490., Self::shortcuts(*recording, *error, cx))
            }
        };
        let buttons = row()
            .h(px(54.))
            .px(px(16.))
            .border_t_1()
            .border_color(rgba(0x88888838))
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
                    target("add-app")
                        .aria_label(tr("add-app"))
                        .h(px(24.))
                        .w(px(38.))
                        .rounded_full()
                        .cursor_pointer()
                        .bg(rgba(0x88888828))
                        .hover(|s| s.bg(rgba(0x88888848)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(18.))
                        .child("+")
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
            })
            .child(div().flex_1())
            .child(
                target("done")
                    .aria_label(tr("done"))
                    .cursor_pointer()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(0x087aff))
                    .hover(|s| s.bg(rgb(0x006be3)))
                    .text_color(rgb(0xffffff))
                    .h(px(24.))
                    .px(px(13.))
                    .child(tr("done"))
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
                    .bg(rgb(background))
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
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let (background, text) = if dark {
            (0x252527, 0xf6f6f7)
        } else {
            (0xffffff, 0x262628)
        };
        row()
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(rgb(text))
            .bg(rgb(background))
            .child(self.sidebar(window.is_window_active(), cx))
            .child(self.content(dark, cx))
            .when_some(self.sheet.as_ref(), |s, sheet| {
                s.child(Self::modal(sheet, background, cx))
            })
    }
}

#[cfg(test)]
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
