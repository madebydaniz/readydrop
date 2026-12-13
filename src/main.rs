#[cfg(target_os = "macos")]
mod macos;
mod preview;
mod shelf;
#[cfg(test)]
mod tests;
mod transfer;

use std::{path::PathBuf, time::Duration};

use gpui::{
    Animation, AnimationExt, App, Bounds, ClipboardEntry, Context, Div, ElementId, ExternalPaths,
    FocusHandle, FontWeight, MouseButton, PathPromptOptions, Pixels, PromptLevel, Size, Stateful,
    Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, prelude::*,
    px, rgb, rgba, size,
};
use preview::{icon, preview, stack};
use shelf::{Item, Shelf};
use transfer::{Batch, draggable};

const RADIUS: f32 = 23.;
const BLUE: u32 = 0x1675e5;
const MUTED: u32 = 0x47474b;
const INK: u32 = 0x202023;
fn panel_color(expanded: bool) -> u32 {
    if !cfg!(target_os = "macos") {
        0xfafafaeb
    } else if expanded {
        0xfafafab8
    } else {
        0xf4f4f67a
    }
}
const CHEVRON: &str = "m9 6 6 6-6 6";

fn warn(window: &mut Window, cx: &mut App, title: &str, detail: &str) {
    drop(window.prompt(PromptLevel::Warning, title, Some(detail), &["OK"], cx));
}

fn count_label(count: usize) -> String {
    if count == 1 {
        "1 item".into()
    } else {
        format!("{count} items")
    }
}

fn panel_size(expanded: bool) -> Size<Pixels> {
    if expanded {
        size(px(400.), px(304.))
    } else {
        size(px(198.), px(207.))
    }
}

fn target(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn control(label: &'static str, path: &str) -> Stateful<Div> {
    target(label)
        .aria_label(label)
        .size(px(32.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(rgba(0x00000015))
        .hover(|s| s.bg(rgba(0x00000025)))
        .active(|s| s.bg(rgba(0x00000033)))
        .child(icon(path, 17., INK))
}

fn motion(ms: u64) -> Animation {
    Animation::new(Duration::from_millis(ms)).with_easing(|t| 1. - (1. - t).powi(3))
}

#[derive(Clone, Copy)]
enum ShelfAction {
    Review,
    Browse,
    Paste,
    Clear,
}

impl ShelfAction {
    fn menu(empty: bool) -> impl Iterator<Item = (Self, &'static str)> {
        [
            (Self::Review, "Review items"),
            (Self::Browse, "Add files…"),
            (Self::Paste, "Paste files"),
            (Self::Clear, "Clear shelf"),
        ]
        .into_iter()
        .filter(move |(action, _)| !empty || matches!(action, Self::Browse | Self::Paste))
    }
}

struct ShelfWindow {
    shelf: Shelf,
    expanded: bool,
    grid: bool,
    menu_open: bool,
    hovered: bool,
    focus: FocusHandle,
    #[cfg(target_os = "macos")]
    transition: Option<macos::Transition>,
}

impl ShelfWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() && this.menu_open {
                this.menu_open = false;
                cx.notify();
            }
        })
        .detach();
        Self {
            shelf: Shelf::default(),
            expanded: false,
            grid: false,
            menu_open: false,
            hovered: false,
            focus,
            #[cfg(target_os = "macos")]
            transition: macos::Transition::new(window, panel_size(false), true),
        }
    }

    fn perform(&mut self, action: ShelfAction, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_open = false;
        match action {
            ShelfAction::Review => self.toggle(window, cx),
            ShelfAction::Browse => self.browse(window, cx),
            ShelfAction::Paste => {
                let paths = cx.read_from_clipboard().and_then(|item| {
                    item.into_entries().find_map(|entry| match entry {
                        ClipboardEntry::ExternalPaths(paths) => Some(paths),
                        _ => None,
                    })
                });
                if let Some(paths) = paths {
                    self.collect(paths.paths(), window, cx);
                } else {
                    warn(
                        window,
                        cx,
                        "No files on the clipboard",
                        "Copy files or folders first.",
                    );
                }
            }
            ShelfAction::Clear => {
                self.shelf.items.clear();
                if self.expanded {
                    self.toggle(window, cx);
                }
            }
        }
        cx.notify();
    }

    fn menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let menu =
            target("actions")
                .absolute()
                .right(px(7.))
                .top(px(41.))
                .w(px(166.))
                .p_1()
                .rounded(px(13.))
                .bg(rgb(0xffffff))
                .shadow_lg()
                .border_1()
                .border_color(rgba(0x00000014))
                .children(
                    ShelfAction::menu(self.shelf.items.is_empty()).map(|(action, label)| {
                        target(label)
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .h(px(30.))
                            .px_2()
                            .rounded(px(8.))
                            .hover(|s| s.bg(rgb(BLUE)).text_color(rgb(0xffffff)))
                            .child(label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.perform(action, window, cx)
                            }))
                    }),
                );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.menu_open = false;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(menu.with_animation("menu", motion(120), |el, t| {
                el.opacity(t).top(px(37. + 4. * t))
            }))
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.expanded = !self.expanded;
        for item in &mut self.shelf.items {
            item.selected = false;
        }
        let size = panel_size(self.expanded);
        #[cfg(target_os = "macos")]
        {
            self.transition = macos::Transition::new(window, size, false);
            if self.transition.is_some() {
                cx.notify();
                return;
            }
        }
        window.resize(size);
        cx.notify();
    }

    fn collect(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        self.menu_open = false;
        let skipped = self.shelf.add(paths);
        if skipped > 0 {
            warn(
                window,
                cx,
                "Some items could not be added",
                &format!("{} unavailable or unsupported.", count_label(skipped)),
            );
        }
        cx.notify();
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: cfg!(target_os = "macos"),
            multiple: true,
            prompt: Some("Add to shelf".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = picker.await;
            let _ = cx.update(|window, cx| match result {
                Ok(Ok(Some(paths))) => {
                    let _ = this.update(cx, |view, cx| view.collect(&paths, window, cx));
                }
                Ok(Ok(None)) => {}
                _ => {
                    warn(
                        window,
                        cx,
                        "Could not open file picker",
                        "Drop files or folders onto the shelf instead.",
                    );
                }
            });
        })
        .detach();
    }

    fn compact(&self, cx: &Context<Self>) -> Div {
        let items = &self.shelf.items;
        let hovered = self.hovered;
        let grip = div()
            .absolute()
            .top(px(5.))
            .w(px(36.))
            .h(px(4.))
            .rounded_full()
            .bg(rgba(0x25252999))
            .with_animation(
                if self.hovered {
                    "show-grip"
                } else {
                    "hide-grip"
                },
                motion(155),
                move |el, t| el.opacity(if hovered { t } else { 1. - t }),
            );
        let panel = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(grip)
            .child(
                control("Close shelf", "M6.5 6.5l11 11M6.5 17.5l11-11")
                    .absolute()
                    .left(px(7.))
                    .top(px(7.))
                    .on_click(|_, window, _| window.remove_window()),
            );

        let pill = target("review")
            .absolute()
            .bottom(px(9.))
            .max_w(px(174.))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .px(px(10.))
            .h(px(28.))
            .font_weight(FontWeight::MEDIUM)
            .hover(|s| s.bg(rgba(0x00000022)));

        if let Some(item) = items.last() {
            panel
                .child(
                    control("Shelf actions", "m6 9 6 6 6-6")
                        .absolute()
                        .right(px(7.))
                        .top(px(7.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.menu_open = true;
                            cx.notify();
                        })),
                )
                .child(stack(item, items.len(), Batch::new(self.shelf.batch())))
                .child(
                    pill.aria_label("Review items")
                        .bg(rgba(0x00000016))
                        .gap(px(2.))
                        .text_size(px(12.))
                        .child(div().min_w_0().truncate().text_ellipsis_middle().child(
                            if items.len() == 1 {
                                item.name()
                            } else {
                                count_label(items.len())
                            },
                        ))
                        .child(icon(CHEVRON, 12., MUTED))
                        .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx))),
                )
        } else {
            panel
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(MUTED))
                        .child("Drop files here"),
                )
                .child(
                    pill.aria_label("Add files")
                        .text_color(rgb(MUTED))
                        .text_size(px(12.))
                        .child("Choose files…")
                        .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx)))
                        .with_animation(
                            if hovered {
                                "show-picker"
                            } else {
                                "hide-picker"
                            },
                            motion(155),
                            move |el, t| el.opacity(if hovered { t } else { 1. - t }),
                        ),
                )
        }
    }

    fn entry(&self, index: usize, item: &Item, batch: &Batch, cx: &Context<Self>) -> Stateful<Div> {
        let row = target(("item", index))
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(10.))
            .p_2()
            .when(self.grid, |s| {
                s.flex_col().w(px(94.)).h(px(96.)).justify_center()
            })
            .when(!self.grid, |s| s.w_full().h(px(49.)))
            .when(item.selected, |s| s.bg(rgba(0x297ff62b)))
            .when(!item.selected, |s| s.hover(|s| s.bg(rgba(0x3049660f))))
            .child(
                div()
                    .w(px(if self.grid { 54. } else { 34. }))
                    .flex()
                    .justify_center()
                    .child(preview(item, if self.grid { 54. } else { 34. })),
            )
            .child(
                div()
                    .min_w_0()
                    .max_w_full()
                    .when(!self.grid, |s| s.flex_1())
                    .child(div().truncate().text_ellipsis_middle().child(item.name()))
                    .when(!self.grid, |s| {
                        s.child(
                            div()
                                .truncate()
                                .text_ellipsis_start()
                                .text_size(px(11.))
                                .text_color(rgb(MUTED))
                                .child(
                                    item.path
                                        .parent()
                                        .unwrap_or(&item.path)
                                        .display()
                                        .to_string(),
                                ),
                        )
                    }),
            )
            .when(item.selected && !self.grid, |s| {
                s.child(
                    div()
                        .text_color(rgb(BLUE))
                        .child(icon("m5 12 4 4L19 6", 18., BLUE)),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let item = &mut this.shelf.items[index];
                item.selected = !item.selected;
                cx.notify();
            }));
        let paths = if item.selected {
            batch.clone()
        } else {
            Batch::new([(item.path.clone(), item.directory)])
        };
        draggable(row, paths)
    }

    fn expanded(&self, cx: &Context<Self>) -> Div {
        let selected = self.shelf.selection_count();
        let count = self.shelf.items.len();
        let batch = Batch::new(self.shelf.batch());
        let modes = div()
            .flex()
            .rounded_full()
            .p(px(2.))
            .bg(rgba(0x00000012))
            .children(
                [
                    (
                        true,
                        "Grid",
                        "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z",
                    ),
                    (false, "List", "M4 6h1m4 0h11M4 12h1m4 0h11M4 18h1m4 0h11"),
                ]
                .map(|(grid, label, path)| {
                    let active = self.grid == grid;
                    target(label)
                        .aria_label(label)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(32.))
                        .h(px(26.))
                        .rounded_full()
                        .when(active, |s| s.bg(rgb(0xffffff)).shadow_sm())
                        .when(!active, |s| s.hover(|s| s.bg(rgba(0x0000000e))))
                        .child(icon(path, 15., if active { INK } else { MUTED }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.grid = grid;
                            cx.notify();
                        }))
                }),
            );
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                control("Collapse", "m15 6-6 6 6 6")
                    .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(14.))
                    .child(count_label(count)),
            )
            .child(
                control(
                    "Add files",
                    "M3 7V5a1 1 0 0 1 1-1h5l2 2h9a1 1 0 0 1 1 1v2M3 9h19l-3 11H3z",
                )
                .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx))),
            )
            .child(modes);
        let entries = div()
            .id(if self.grid { "grid" } else { "list" })
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .when(self.grid, |s| s.flex_wrap())
                    .when(!self.grid, |s| s.flex_col())
                    .children(
                        self.shelf
                            .items
                            .iter()
                            .enumerate()
                            .map(|(index, item)| self.entry(index, item, &batch, cx)),
                    ),
            );
        let export = target("export")
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .rounded_full()
            .bg(rgba(0x00000012))
            .hover(|s| s.bg(rgba(0x00000021)))
            .text_color(rgb(INK))
            .child(icon(
                "M14 5h5v5M19 5 9 15M10 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-4",
                15.,
                INK,
            ))
            .child(if selected == 0 {
                String::from("Drag all")
            } else {
                format!("Drag {selected} selected")
            });
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .pt_2()
            .border_t_1()
            .border_color(rgba(0x31496225))
            .child(
                target("remove")
                    .cursor_pointer()
                    .text_color(rgb(MUTED))
                    .hover(|s| s.text_color(rgb(0xc03735)))
                    .child(if selected == 0 {
                        "Clear shelf"
                    } else {
                        "Remove selected"
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if selected == 0 {
                            this.shelf.items.clear();
                        } else {
                            this.shelf.remove_selection();
                        }
                        if this.shelf.items.is_empty() {
                            this.toggle(window, cx);
                        } else {
                            cx.notify();
                        }
                    })),
            )
            .child(draggable(export, batch));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p(px(10.))
            .child(header)
            .child(entries)
            .child(footer)
    }
}

impl Render for ShelfWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "macos")]
        let previous = macos::Transition::previous_opacity(&mut self.transition, _window, cx);
        #[cfg(not(target_os = "macos"))]
        let previous: Option<f32> = None;
        let expanded = if previous.is_some() && !self.shelf.items.is_empty() {
            !self.expanded
        } else {
            self.expanded
        };
        let content = if expanded {
            self.expanded(cx)
        } else {
            self.compact(cx)
        };
        div()
            .id("shelf")
            .track_focus(&self.focus)
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .rounded(px(RADIUS))
            .overflow_hidden()
            .bg(rgba(panel_color(expanded)))
            .border_1()
            .border_color(rgba(0x0000002a))
            .text_color(rgb(INK))
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    if !this.expanded {
                        this.menu_open = !this.menu_open;
                        cx.notify();
                    }
                }),
            )
            .on_hover(cx.listener(|this, hovered, _, cx| {
                this.hovered = *hovered;
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "escape" {
                    if this.menu_open {
                        this.menu_open = false;
                        cx.notify();
                    } else if this.expanded {
                        this.toggle(window, cx);
                    }
                } else if key.modifiers.platform || key.modifiers.control {
                    match key.key.as_str() {
                        "o" => this.perform(ShelfAction::Browse, window, cx),
                        "v" => this.perform(ShelfAction::Paste, window, cx),
                        _ => {}
                    }
                }
            }))
            .drag_over::<ExternalPaths>(|s, _, _, _| s.border_color(rgb(BLUE)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.collect(paths.paths(), window, cx)
            }))
            .child(
                content
                    .when_some(previous, |s, _| {
                        let size = panel_size(expanded);
                        s.flex_none().w(size.width - px(2.)).h(size.height - px(2.))
                    })
                    .drag_over::<Batch>(|s, _, _, _| s.opacity(0.25))
                    .with_animation(
                        if expanded { "expand" } else { "compact" },
                        motion(170),
                        move |el, t| el.opacity(previous.unwrap_or(t)),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(RADIUS - 1.))
                    .drag_over::<ExternalPaths>(|s, _, _, _| s.border_2().border_color(rgb(BLUE))),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(RADIUS - 1.))
                    .border_2()
                    .border_color(rgb(BLUE))
                    .with_animation(
                        "opening",
                        Animation::new(Duration::from_millis(780)),
                        |el, t| el.opacity(0.68 * ((1. - t) * 3.).min(1.)),
                    ),
            )
            .when(self.menu_open, |el| el.child(self.menu(cx)))
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, panel_size(false), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            kind: WindowKind::PopUp,
            titlebar: None,
            app_owns_titlebar_drag: true,
            window_background: if cfg!(target_os = "macos") {
                WindowBackgroundAppearance::Blurred
            } else {
                WindowBackgroundAppearance::Transparent
            },
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("com.madebydaniz.readydrop".into()),
            ..Default::default()
        };
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(options, |window, cx| {
            window.set_window_title("ReadyDrop");
            #[cfg(target_os = "macos")]
            macos::prepare(window);
            cx.new(|cx| ShelfWindow::new(window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
