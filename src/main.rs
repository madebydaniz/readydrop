mod preview;
mod shelf;
#[cfg(test)]
mod tests;
mod transfer;

use std::path::PathBuf;

use gpui::{
    App, Bounds, Context, CursorStyle, Div, ExternalPaths, FontWeight, MouseButton,
    PathPromptOptions, Pixels, PromptLevel, Size, Stateful, Window, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, div, prelude::*, px, rgb, rgba, size,
};
use preview::{icon, preview};
use shelf::{Item, Shelf};
use transfer::{Batch, draggable};

const BLUE: u32 = 0x2068d9;
const MUTED: u32 = 0x52647b;
const PANEL: u32 = 0xecf2f9f2;
const CHEVRON: &str = "m9 6 6 6-6 6";
const PLUS: &str = "M5 12h14M12 5v14";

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
        size(px(428.), px(338.))
    } else {
        size(px(196.), px(196.))
    }
}

fn control(label: &'static str, path: &str, active: bool) -> Stateful<Div> {
    div()
        .id(label)
        .aria_label(label)
        .size(px(26.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(rgba(0x243b5611))
        .when(active, |s| s.bg(rgb(BLUE)))
        .when(!active, |s| s.hover(|s| s.bg(rgba(0x243b5625))))
        .child(icon(path, 15., if active { 0xffffff } else { 0x304966 }))
}

fn grip() -> impl IntoElement {
    div()
        .flex_1()
        .h(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::OpenHand)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
        .child(
            div()
                .w(px(32.))
                .h(px(4.))
                .rounded_full()
                .bg(rgba(0x31496240)),
        )
}

#[derive(Default)]
struct ShelfWindow {
    shelf: Shelf,
    expanded: bool,
    grid: bool,
}

impl ShelfWindow {
    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.expanded = !self.expanded;
        for item in &mut self.shelf.items {
            item.selected = false;
        }
        window.resize(panel_size(self.expanded));
        cx.notify();
    }

    fn collect(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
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

    fn add_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        control("Add files", PLUS, false)
            .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx)))
    }

    fn compact(&self, cx: &Context<Self>) -> Div {
        let items = &self.shelf.items;
        let mut panel = div().size_full().flex().flex_col().items_center().child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    control("Close shelf", "M6 6l12 12M6 18 18 6", false)
                        .on_click(|_, _, cx| cx.quit()),
                )
                .child(grip())
                .child(self.add_button(cx)),
        );
        if let Some(item) = items.last() {
            let stack = div()
                .id("stack")
                .flex_1()
                .w_full()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .when(items.len() > 1, |s| {
                    s.child(
                        div()
                            .absolute()
                            .rounded(px(9.))
                            .w(px(65.))
                            .h(px(80.))
                            .ml(px(-16.))
                            .mt(px(-10.))
                            .bg(rgb(0xb2c9e8))
                            .shadow_sm(),
                    )
                })
                .child(preview(item, 82.))
                .when(items.len() > 1, |s| {
                    s.child(
                        div()
                            .absolute()
                            .top(px(7.))
                            .right(px(35.))
                            .min_w(px(25.))
                            .px_1()
                            .h(px(25.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(rgb(BLUE))
                            .border_2()
                            .border_color(rgb(0xffffff))
                            .text_color(rgb(0xffffff))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .child(items.len().to_string()),
                    )
                })
                .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx)));
            panel = panel
                .child(draggable(stack, Batch::new(self.shelf.batch())))
                .child(
                    div()
                        .id("review")
                        .aria_label("Review items")
                        .cursor_pointer()
                        .max_w_full()
                        .flex()
                        .items_center()
                        .gap_1()
                        .rounded_full()
                        .px_3()
                        .py_1()
                        .bg(rgba(0x30496614))
                        .hover(|s| s.bg(rgba(0x30496625)))
                        .child(div().min_w_0().truncate().child(if items.len() == 1 {
                            item.name()
                        } else {
                            count_label(items.len())
                        }))
                        .child(icon(CHEVRON, 13., MUTED))
                        .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx))),
                );
        } else {
            panel = panel.child(div().id("browse").w_full().flex_1().cursor_pointer()
                .flex().flex_col().items_center().justify_center().gap_1()
                .child(div().size(px(66.)).rounded(px(19.)).bg(rgba(0x3381ef15)).mb_1()
                    .flex().items_center().justify_center()
                    .child(icon("M12 3v11m-4-4 4 4 4-4M7 6H5L2 15v4a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-4l-3-9h-2M2 15h5l2 3h6l2-3h5", 36., BLUE)))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(15.)).child("Drop files here"))
                .child(div().text_color(rgb(MUTED)).child("or click to browse"))
                .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx))));
        }
        panel
    }

    fn entry(&self, index: usize, item: &Item, batch: &Batch, cx: &Context<Self>) -> Stateful<Div> {
        let row = div()
            .id(("item", index))
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(10.))
            .p_2()
            .when(self.grid, |s| {
                s.flex_col().w(px(98.)).h(px(96.)).justify_center()
            })
            .when(!self.grid, |s| s.w_full().h(px(54.)))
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
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                control("Collapse", "m15 6-6 6 6 6", false)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx))),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(15.))
                    .child(count_label(count)),
            )
            .child(grip())
            .child(self.add_button(cx))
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
                    control(label, path, self.grid == grid).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.grid = grid;
                            cx.notify();
                        },
                    ))
                }),
            );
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
        let export = div()
            .id("export")
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .rounded_full()
            .bg(rgb(BLUE))
            .hover(|s| s.bg(rgb(0x155abd)))
            .text_color(rgb(0xffffff))
            .child(icon(
                "M14 5h5v5M19 5 9 15M10 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-4",
                15.,
                0xffffff,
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
                div()
                    .id("remove")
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
            .child(header)
            .child(entries)
            .child(footer)
    }
}

impl Render for ShelfWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("shelf")
            .size_full()
            .rounded(px(24.))
            .overflow_hidden()
            .bg(rgba(PANEL))
            .border_2()
            .border_color(rgba(0xffffffab))
            .text_color(rgb(0x172b43))
            .text_size(px(13.))
            .p(px(12.))
            .drag_over::<ExternalPaths>(|s, _, _, _| s.bg(rgb(0xdcecff)).border_color(rgb(BLUE)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.collect(paths.paths(), window, cx)
            }))
            .child(if self.expanded {
                self.expanded(cx)
            } else {
                self.compact(cx)
            })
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
            window_background: WindowBackgroundAppearance::Transparent,
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("com.madebydaniz.readydrop".into()),
            ..Default::default()
        };
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(options, |window, cx| {
            window.set_window_title("ReadyDrop");
            cx.new(|_| ShelfWindow::default())
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
