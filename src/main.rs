mod archive;
mod grip;
mod history;
mod i18n;
mod identity;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(local_model, test))]
mod naming;
mod path_serde;
mod preview;
mod properties;
mod settings;
mod shelf;
#[cfg(test)]
mod tests;
mod text_copy;
mod transfer;

use std::{
    fs::{self, File, TryLockError},
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{
    Animation, AnimationExt, App, Bounds, ClipboardEntry, Context, Div, ElementId, ExternalPaths,
    FocusHandle, FontWeight, MouseButton, Pixels, PromptLevel, Size, Stateful, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, prelude::*, px, rgb,
    rgba, size,
};
use grip::Grip;
use i18n::{counted, tr};
use preview::{blurred, icon, stack};
use settings::Settings;
use shelf::{Item, Shelf, Sort, file_size};
use transfer::{Batch, Transfer, draggable};

const RADIUS: f32 = 23.;
const BLUE: u32 = 0x1675e5;
const MUTED: u32 = 0x47474b;
const INK: u32 = 0x202023;
const PANEL: u32 = if cfg!(target_os = "macos") {
    0xf6f6f866
} else {
    0xfafafac9
};
const GRID: &str = "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z";
const HISTORY: &str = "M9 7V4Q9 2 11 2H16L21 7V15Q21 17 19 17H15M16 2V7H21\
    M5 7H10L15 12V20Q15 22 13 22H5Q3 22 3 20V9Q3 7 5 7ZM10 7V12H15";
const STACK: &str = "M3 5h18v10H3zM6 19h12";
const TRASH: &str = "M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7";
const INFO: &str = "M2 12a10 10 0 1 1 20 0a10 10 0 1 1-20 0M12 7v1m-2 3h2v6m-2 0h4";
const PIN: &str = "M8 3h8m-7 0v7l-4 4v1h14v-1l-4-4V3m-3 12v6";
const SLIDERS: &str = "M3 5h9m4 0h5M3 12h4m4 0h10M3 19h8m4 0h6\
    M12 5a2 2 0 1 0 4 0a2 2 0 1 0-4 0M7 12a2 2 0 1 0 4 0a2 2 0 1 0-4 0\
    M11 19a2 2 0 1 0 4 0a2 2 0 1 0-4 0";
const RIGHT: &str = "m9 6 6 6-6 6";
const LEFT: &str = "m15 6-6 6 6 6";

fn warn(window: &mut Window, cx: &mut App, title: &str, detail: &str) {
    drop(window.prompt(
        PromptLevel::Warning,
        &tr(title),
        Some(detail),
        &[tr("ok").as_str()],
        cx,
    ));
}

fn clipboard_files(cx: &App) -> Option<ExternalPaths> {
    #[cfg(target_os = "linux")]
    if matches!(cx.compositor_name(), "X11" | "Wayland")
        && let Some(paths) = linux::x11_clipboard()
    {
        return Some(paths);
    }
    cx.read_from_clipboard()?
        .into_entries()
        .find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) if !paths.paths().is_empty() => Some(paths),
            #[cfg(target_os = "linux")]
            ClipboardEntry::String(value) => linux::file_uris(value.text.lines()),
            _ => None,
        })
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

fn info_button(key: &'static str) -> Stateful<Div> {
    target(key)
        .debug_selector(|| key.to_owned())
        .aria_label(tr(key))
        .size(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(icon(INFO, 14., 0x87878b))
}

fn control(label: &'static str, path: &str) -> Stateful<Div> {
    target(label)
        .aria_label(tr(label))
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

fn popup_control(
    label: &'static str,
    path: &str,
    cx: &Context<ShelfWindow>,
    open: fn(&mut ShelfWindow, Bounds<Pixels>, &Window, &mut Context<ShelfWindow>),
) -> Div {
    let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
    let anchor = bounds.clone();
    div()
        .flex_none()
        .on_children_prepainted(move |children, _, _| anchor.set(children[0]))
        .child(
            control(label, path).on_click(
                cx.listener(move |this, _, window, cx| open(this, bounds.get(), window, cx)),
            ),
        )
}

fn motion(ms: u64) -> Animation {
    Animation::new(Duration::from_millis(ms)).with_easing(|t| 1. - (1. - t).powi(3))
}

#[derive(Clone, Copy)]
enum ShelfAction {
    Transfer(Transfer),
    CopyText,
    GetInfo,
    Trash,
    RenameFiles,
    Archive,
    ArchiveSettings,
    #[cfg(not(target_os = "macos"))]
    AppSettings,
    Review,
    Paste,
    Clear,
    #[cfg(target_os = "macos")]
    Reveal,
    #[cfg(target_os = "macos")]
    Preview,
    #[cfg(target_os = "macos")]
    CopyPaths,
    Sort(Sort),
}

impl ShelfAction {
    const TRANSFERS: [(Self, &'static str); 2] = [
        (Self::Transfer(Transfer::Copy), "menu-copy-to"),
        (Self::Transfer(Transfer::Move), "menu-move-to"),
    ];

    fn icon_path(self) -> &'static str {
        match self {
            Self::Archive | Self::ArchiveSettings => "M3 4h18v5H3zM5 9v11h14V9M10 13h4",
            #[cfg(not(target_os = "macos"))]
            Self::AppSettings => SLIDERS,
            Self::Transfer(Transfer::Copy) => "M9 9h12v12H9zM5 15H3V3h12v2",
            Self::Transfer(Transfer::Move) => "M3 12h16m-6-6 6 6-6 6M22 4v16",
            Self::CopyText => "M5 2h9l5 5v15H5zM14 2v5h5M8 11h8m-8 4h8m-8 4h5",
            Self::GetInfo => INFO,
            Self::Trash => TRASH,
            Self::RenameFiles => "M4 16L16 4l4 4L8 20H4zM13 7l4 4",
            Self::Review => GRID,
            Self::Paste => "M9 5H5v16h14V5h-4M9 3h6v4H9zM9 12h6m-6 4h5",
            Self::Clear => "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M9 9l6 6m0-6-6 6",
            #[cfg(target_os = "macos")]
            Self::Reveal => "M2 6h8l2 3h10v11H2z",
            #[cfg(target_os = "macos")]
            Self::Preview => "M2 12Q12 -3 22 12Q12 27 2 12M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0",
            #[cfg(target_os = "macos")]
            Self::CopyPaths => HISTORY,
            Self::Sort(Sort::Added) => "M4 5h16v16H4zM8 3v4m8-4v4M4 10h16",
            Self::Sort(Sort::Name) => "M12 20V4m-6 6 6-6 6 6",
            Self::Sort(Sort::NameDescending) => "M12 4v16m-6-6 6 6 6-6",
            Self::Sort(Sort::Kind) => {
                "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM19 17a2 2 0 1 1-4 0a2 2 0 1 1 4 0"
            }
            Self::Sort(Sort::Largest) => "M4 20v-6h3v6zM11 20V9h3v11zM18 20V4h3v16z",
        }
    }

    fn menu(empty: bool, expanded: bool) -> Vec<(Self, &'static str)> {
        let mut actions = Vec::new();
        if expanded {
            actions.extend(
                Sort::OPTIONS
                    .into_iter()
                    .map(|(sort, label)| (Self::Sort(sort), label)),
            );
        } else {
            if !empty {
                actions.push((Self::Review, "review"));
            }
            actions.push((Self::Paste, "paste"));
        }
        if !empty {
            actions.extend(Self::TRANSFERS);
            if !expanded {
                actions.push((Self::Clear, "clear"));
            }
            actions.push((Self::CopyText, "menu-text"));
            actions.push((Self::GetInfo, "menu-info"));
            actions.push((Self::RenameFiles, "menu-rename-files"));
            actions.push((Self::Archive, "arc-create"));
        }
        actions.push((Self::ArchiveSettings, "arc-shelf"));
        if !empty {
            actions.push((Self::Trash, "menu-trash"));
        }
        #[cfg(not(target_os = "macos"))]
        if !expanded {
            actions.push((Self::AppSettings, "app-settings"));
        }
        actions
    }
}

struct MissingTooltip;

impl Render for MissingTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded(px(7.))
            .shadow_md()
            .px_2()
            .py_1()
            .bg(rgb(INK))
            .text_color(rgb(0xffffff))
            .text_size(px(12.))
            .child(tr("missing"))
    }
}

struct ShelfWindow {
    shelf: Shelf,
    history_id: uuid::Uuid,
    archive: archive::Overrides,
    action_panel: Option<gpui::Entity<archive::ui::Panel>>,
    #[cfg(test)]
    move_requests: usize,
    retry: Option<archive::Retry>,
    running: Option<archive::Progress>,
    autosave: Option<gpui::Task<()>>,
    scan_task: Option<gpui::Task<()>>,
    settings: Settings,
    title: String,
    title_task: Option<gpui::Task<()>>,
    editor: Option<settings::Editor>,
    #[cfg(target_os = "macos")]
    overrides: macos::interaction::Overrides,
    #[cfg(target_os = "macos")]
    options: Option<macos::settings::Popover>,
    #[cfg(target_os = "macos")]
    pin: Option<macos::menu::Pin>,
    expanded: bool,
    grid: bool,
    menu_open: bool,
    all_shelves: bool,
    outgoing: Option<Batch>,
    transferring: bool,
    transfer_dialog: Option<transfer::Dialog>,
    grip: gpui::Entity<Grip>,
    focus: FocusHandle,
    #[cfg(target_os = "macos")]
    transition: Option<macos::Transition>,
}

impl ShelfWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.on_release(history::closed).detach();
        cx.observe_self(history::changed).detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe_window_activation(window, |this, window, cx| {
            #[cfg(target_os = "macos")]
            if !window.is_window_active()
                && this.action_panel.is_none()
                && !this.transferring
                && this.expanded
                && this.outgoing.is_none()
                && !this
                    .options
                    .as_ref()
                    .is_some_and(macos::settings::Popover::is_shown)
                && macos::interaction::Interaction::get(cx).is_some_and(|p| p.collapse)
            {
                this.toggle(window, cx);
            }
            if !window.is_window_active() && (this.menu_open || this.editor.is_some()) {
                this.editor = None;
                this.menu_open = false;
                cx.notify();
            }
        })
        .detach();
        Self {
            shelf: Shelf::default(),
            history_id: uuid::Uuid::new_v4(),
            archive: Default::default(),
            action_panel: None,
            #[cfg(test)]
            move_requests: 0,
            retry: None,
            running: None,
            autosave: None,
            scan_task: None,
            settings: Settings::default(),
            title: "ReadyDrop".into(),
            title_task: None,
            editor: None,
            #[cfg(target_os = "macos")]
            overrides: Default::default(),
            #[cfg(target_os = "macos")]
            options: None,
            #[cfg(target_os = "macos")]
            pin: None,
            expanded: false,
            grid: false,
            menu_open: false,
            all_shelves: false,
            outgoing: None,
            transferring: false,
            transfer_dialog: None,
            grip: cx.new(|cx| Grip::new(window, cx)),
            focus,
            #[cfg(target_os = "macos")]
            transition: macos::Transition::new(window, panel_size(false), true),
        }
    }

    fn restore(&mut self, saved: history::SavedShelf, window: &mut Window, cx: &mut Context<Self>) {
        self.history_id = saved.id;
        self.archive = saved.archive;
        self.retry = saved.retry;
        self.grid = saved.grid;
        self.shelf.add(&saved.paths);
        for (item, reference) in self.shelf.items.iter_mut().zip(saved.references) {
            item.reference = reference;
        }
        for index in saved.folders {
            if let Some(item) = self.shelf.items.get_mut(index) {
                item.directory = true;
            }
        }
        #[cfg(target_os = "macos")]
        {
            self.overrides = saved.overrides.unwrap_or(macos::interaction::Overrides {
                color: saved.settings.color != 0,
                space: saved.settings.own_space,
                sort: saved.sort != Sort::Added,
            });
        }
        self.shelf.sort_by(saved.sort);
        self.title = saved.title;
        self.set_settings(saved.settings, window, cx);
        #[cfg(target_os = "macos")]
        let use_count = !settings::smart_names(cx) && self.settings.name.is_empty();
        #[cfg(not(target_os = "macos"))]
        let use_count = false;
        if saved.counted || use_count {
            self.refresh_title(window, cx);
        } else {
            self.sync_title(window, cx);
        }
        self.watch_files(window, cx);
    }

    fn watch_files(&mut self, window: &Window, cx: &Context<Self>) {
        let mut scan = self.shelf.scan();
        self.scan_task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let results = cx.background_spawn(async move { scan() }).await;
                let Ok(true) = this.update_in(cx, |view, window, cx| {
                    let old_count = view.shelf.default_name();
                    if view.shelf.apply_scan(results) {
                        if view.settings.name.is_empty() && view.title == old_count {
                            view.title = view.shelf.default_name();
                            view.sync_title(window, cx);
                        }
                        cx.notify();
                    }
                    !view.shelf.items.is_empty()
                }) else {
                    break;
                };
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let Ok(next) = this.read_with(cx, |v, _| v.shelf.scan()) else {
                    break;
                };
                scan = next;
            }
        }));
    }

    fn paste(&mut self, files: Option<ExternalPaths>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(paths) = files.or_else(|| clipboard_files(cx)) {
            self.collect(paths.paths(), window, cx);
        } else {
            warn(window, cx, "clipboard-empty", &tr("copy-first"));
        }
    }

    fn perform(&mut self, action: ShelfAction, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_open = false;
        match action {
            ShelfAction::Transfer(action) => action.choose(self, window, cx),
            ShelfAction::CopyText => text_copy::copy(&self.shelf, window, cx),
            ShelfAction::GetInfo => properties::show(self.available_paths(), window, cx),
            ShelfAction::RenameFiles | ShelfAction::Trash => {
                if self.can_transfer() {
                    archive::ui::open_batch(action, self.shelf.batch(), window, cx);
                }
            }
            ShelfAction::Sort(sort) => {
                #[cfg(target_os = "macos")]
                {
                    self.overrides.sort = true;
                }
                self.shelf.sort_by(sort);
            }
            ShelfAction::Archive | ShelfAction::ArchiveSettings => archive::ui::open(
                window,
                matches!(action, ShelfAction::ArchiveSettings),
                false,
                cx,
            ),
            ShelfAction::Review => self.toggle(window, cx),
            #[cfg(not(target_os = "macos"))]
            ShelfAction::AppSettings => archive::ui::open_settings(cx),
            ShelfAction::Paste => {
                #[cfg(target_os = "linux")]
                if cx.compositor_name() == "Wayland" {
                    let files = cx.background_spawn(async { linux::wayland_clipboard() });
                    cx.spawn_in(window, async move |this, cx| {
                        let paths = files.await;
                        let _ =
                            this.update_in(cx, |view, window, cx| view.paste(paths, window, cx));
                    })
                    .detach();
                    cx.notify();
                    return;
                }
                self.paste(None, window, cx);
            }
            #[cfg(target_os = "macos")]
            ShelfAction::Reveal => macos::interaction::reveal(self.available_paths(), cx),
            #[cfg(target_os = "macos")]
            ShelfAction::CopyPaths => macos::interaction::copy_paths(&self.available_paths(), cx),
            #[cfg(target_os = "macos")]
            ShelfAction::Preview => macos::interaction::quick_look(self.available_paths(), cx),
            ShelfAction::Clear => {
                self.shelf.items.clear();
                self.refresh_title(window, cx);
                if self.expanded {
                    self.toggle(window, cx);
                }
            }
        }
        cx.notify();
    }

    fn available_paths(&self) -> Vec<PathBuf> {
        self.shelf
            .items
            .iter()
            .filter(|i| i.available())
            .map(|i| i.path.clone())
            .collect()
    }

    fn show_menu(&mut self, _button: Bounds<Pixels>, _window: &Window, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        if macos::menu::popup(self, _button, _window, cx) {
            return;
        }
        self.all_shelves = false;
        self.menu_open = !self.menu_open;
        cx.notify();
    }

    fn can_transfer(&self) -> bool {
        !self.transferring && self.shelf.batch_items().next().is_some()
    }

    fn menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let choices = ShelfAction::menu(self.shelf.items.is_empty(), self.expanded);
        let can_transfer = self.can_transfer();
        let available = self.shelf.items.iter().any(Item::available);
        let has_files = self.shelf.available_files().next().is_some();
        let rows = choices
            .into_iter()
            .filter(move |(action, _)| match action {
                ShelfAction::CopyText => has_files,
                ShelfAction::GetInfo => available,
                ShelfAction::Transfer(_) | ShelfAction::RenameFiles | ShelfAction::Trash => {
                    can_transfer
                }
                _ => true,
            })
            .map(|(action, label)| {
                let checked = matches!(action, ShelfAction::Sort(sort) if sort == self.shelf.sort);
                target(label)
                    .debug_selector(move || label.to_owned())
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .when(i18n::rtl(), |row| row.flex_row_reverse())
                    .h(px(30.))
                    .px_2()
                    .rounded(px(8.))
                    .hover(|s| s.bg(rgba(0x00000012)))
                    .gap_2()
                    .child(icon(action.icon_path(), 15., MUTED))
                    .child(div().min_w_0().flex_1().truncate().child(tr(label)))
                    .when(checked, |s| s.child(icon("M5 12l5 5L20 6", 14., BLUE)))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.perform(action, window, cx)),
                    )
            });
        let menu = target("actions")
            .absolute()
            .when(self.expanded && i18n::rtl(), |s| s.left(px(7.)))
            .when(!self.expanded || !i18n::rtl(), |s| s.right(px(7.)))
            .w(px(if self.expanded { 250. } else { 184. }))
            .p_1()
            .rounded(px(13.))
            .bg(rgb(0xffffff))
            .shadow_lg()
            .border_1()
            .border_color(rgba(0x00000014))
            .when(self.expanded, |el| {
                el.child(
                    div()
                        .px(px(28.))
                        .when(i18n::rtl(), |s| s.text_right())
                        .py_1()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(MUTED))
                        .child(tr("sort-by")),
                )
            })
            .max_h(px(if self.expanded { 254. } else { 150. }))
            .overflow_y_scroll()
            .children(rows)
            .when(!self.expanded, |el| {
                el.children(self.pinned_shelves(cx))
                    .when(!history::entries(cx).is_empty(), |s| {
                        s.child(self.history_menu(cx))
                    })
            });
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

    fn history_menu(&self, cx: &Context<Self>) -> Div {
        let entries = history::entries(cx);
        let limit = if self.all_shelves {
            entries.len()
        } else {
            history::RECENT
        };
        let row = |id: ElementId, label: String, path: &str| {
            target(id)
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .px_2()
                .py_1()
                .rounded(px(8.))
                .hover(|s| s.bg(rgba(0x00000012)))
                .child(icon(path, 15., MUTED))
                .child(div().min_w_0().truncate().child(label))
        };
        div()
            .border_t_1()
            .border_color(rgba(0x00000016))
            .when(i18n::rtl(), |s| s.text_right())
            .child(
                div()
                    .px_2()
                    .py_1()
                    .text_size(px(11.))
                    .text_color(rgb(MUTED))
                    .child(tr(if self.all_shelves {
                        "all-shelves"
                    } else {
                        "recent-shelves"
                    })),
            )
            .children(
                entries
                    .iter()
                    .take(limit)
                    .enumerate()
                    .map(|(index, entry)| {
                        row(("history", index).into(), entry.title.clone(), HISTORY).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.menu_open = false;
                                cx.defer(move |cx| history::reopen(index, cx));
                                cx.notify();
                            }),
                        )
                    }),
            )
            .child(
                row(
                    "history-more".into(),
                    tr(if self.all_shelves {
                        "clear-history"
                    } else {
                        "all-shelves"
                    }),
                    if self.all_shelves { TRASH } else { STACK },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.all_shelves {
                        history::clear(cx);
                        this.menu_open = false;
                    } else {
                        this.all_shelves = true;
                    }
                    cx.notify();
                })),
            )
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_open = false;
        self.expanded = !self.expanded;
        for item in &mut self.shelf.items {
            item.selected = false;
        }
        self.resize_panel(panel_size(self.expanded), window, cx);
    }

    fn resize_panel(&mut self, size: Size<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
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
        self.editor = None;
        let before = self.shelf.items.len();
        let skipped = self.shelf.add(paths);
        if self.shelf.items.len() != before {
            self.refresh_title(window, cx);
            self.watch_files(window, cx);
        }
        if skipped > 0 {
            warn(window, cx, "add-failed", &counted("skipped", skipped));
        }
        cx.notify();
    }

    fn show_settings(&mut self, _button: Bounds<Pixels>, _window: &Window, cx: &mut Context<Self>) {
        self.menu_open = false;
        // Keep the title stable while the name field is being edited.
        self.title_task = None;
        let mut displayed = self.settings.clone();
        displayed.name = self.title.clone();
        #[cfg(target_os = "macos")]
        {
            self.options = macos::settings::show(&displayed, _button, _window, cx);
            if self.options.is_some() {
                return;
            }
        }
        self.editor = Some(settings::Editor::new(&displayed));
        cx.notify();
    }

    fn compact(&self, cx: &Context<Self>) -> Div {
        let items = &self.shelf.items;
        let panel = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(self.grip.clone())
            .when(self.settings.pinned, |s| {
                s.child(div().absolute().top(px(18.)).child(icon(PIN, 14., MUTED)))
            })
            .child(
                control("close-shelf", "M6.5 6.5l11 11M6.5 17.5l11-11")
                    .absolute()
                    .left(px(7.))
                    .top(px(7.))
                    .on_click(|_, window, cx| close_panel(window, cx)),
            );

        if let Some(item) = items
            .iter()
            .rev()
            .find(|i| i.available())
            .or_else(|| items.last())
        {
            let panel = panel
                .when(self.retry.is_some() && self.running.is_none(), |s| {
                    s.child(
                        target("retry-archive")
                            .absolute()
                            .top(px(13.))
                            .px_2()
                            .py_1()
                            .rounded_full()
                            .bg(rgb(BLUE))
                            .text_color(rgb(0xffffff))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .child(tr("arc-retry"))
                            .on_click(cx.listener(|_, _, window, cx| {
                                archive::ui::open(window, false, true, cx)
                            })),
                    )
                })
                .child(
                    popup_control("shelf-actions", "m6 9 6 6 6-6", cx, Self::show_menu)
                        .absolute()
                        .right(px(7.))
                        .top(px(7.)),
                );
            if self.outgoing.is_some() {
                return panel.child(div().absolute().top(px(50.)).child(blurred(item, 86.)));
            }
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

            panel
                .child(stack(item, items.len(), Batch::new(self.shelf.batch())))
                .child(
                    pill.aria_label(tr("review"))
                        .bg(rgba(0x00000016))
                        .gap(px(2.))
                        .text_size(px(12.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_ellipsis_middle()
                                .child(self.title.clone()),
                        )
                        .when(i18n::rtl(), |row| row.flex_row_reverse())
                        .child(icon(if i18n::rtl() { LEFT } else { RIGHT }, 12., MUTED))
                        .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx))),
                )
        } else {
            #[cfg(not(target_os = "macos"))]
            let panel = panel.child(
                popup_control("shelf-actions", "m6 9 6 6 6-6", cx, Self::show_menu)
                    .absolute()
                    .right(px(7.))
                    .top(px(7.)),
            );
            panel.child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(0x2424297a))
                    .max_w(px(174.))
                    .text_center()
                    .line_height(px(19.))
                    .child(tr("drop-files")),
            )
        }
    }

    fn entry(&self, index: usize, item: &Item, batch: &Batch, cx: &Context<Self>) -> Stateful<Div> {
        let dragging = self
            .outgoing
            .as_ref()
            .is_some_and(|paths| paths.contains(&item.path));
        let side = if self.grid { 54. } else { 34. };
        let missing = item.availability == shelf::Availability::Unavailable;
        let row = target(("item", index))
            .when(missing, |row| {
                row.opacity(0.52)
                    .tooltip(|_, cx| cx.new(|_| MissingTooltip).into())
            })
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(10.))
            .p_2()
            .when(self.grid, |s| {
                s.flex_col().w(px(94.)).h(px(96.)).justify_center()
            })
            .when(!self.grid, |s| {
                s.w_full()
                    .h(px(49.))
                    .when(i18n::rtl(), |row| row.flex_row_reverse())
            })
            .when(item.selected, |s| s.bg(rgba(0x297ff62b)))
            .when(!item.selected, |s| s.hover(|s| s.bg(rgba(0x3049660f))))
            .child(
                div()
                    .w(px(side))
                    .flex()
                    .justify_center()
                    .child(if dragging {
                        blurred(item, side)
                    } else {
                        preview::item_preview(item, side)
                    }),
            )
            .child(
                div()
                    .min_w_0()
                    .max_w_full()
                    .when(dragging, |s| s.invisible())
                    .when(!self.grid, |s| {
                        s.flex_1().when(i18n::rtl(), |s| s.text_right())
                    })
                    .child(
                        div()
                            .truncate()
                            .text_ellipsis_middle()
                            .when(missing, |s| s.line_through())
                            .child(item.name()),
                    )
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
            .when(!self.grid && !dragging, |s| {
                s.child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(rgb(MUTED))
                        .child(if item.available() {
                            item.bytes.map(file_size).unwrap_or_else(|| tr("folder"))
                        } else {
                            "—".into()
                        }),
                )
            })
            .when(item.selected && !self.grid, |s| {
                s.child(
                    div()
                        .text_color(rgb(BLUE))
                        .child(icon("m5 12 4 4L19 6", 18., BLUE)),
                )
            })
            .on_click(cx.listener(move |this, _event: &gpui::ClickEvent, _, cx| {
                let Some(item) = this.shelf.items.get_mut(index) else {
                    return;
                };
                item.selected = !item.selected;
                #[cfg(target_os = "macos")]
                if _event.click_count() == 2 && item.available() {
                    macos::interaction::file_click(vec![item.path.clone()], cx);
                }
                cx.notify();
            }));
        if !item.available() {
            return row.cursor_pointer();
        }
        let paths = if item.selected {
            batch.clone()
        } else {
            Batch::new(vec![item.source()])
        };
        draggable(row, paths)
    }

    fn expanded(&self, cx: &Context<Self>) -> Div {
        let selected = self.shelf.selection_count();
        let count = self.shelf.items.len();
        let batch = Batch::new(self.shelf.batch());
        let available = batch.len();
        let modes = div()
            .flex()
            .rounded_full()
            .p(px(2.))
            .bg(rgba(0x00000012))
            .children(
                [
                    (true, "grid", GRID),
                    (false, "list", "M4 6h1m4 0h11M4 12h1m4 0h11M4 18h1m4 0h11"),
                ]
                .map(|(grid, label, path)| {
                    let active = self.grid == grid;
                    target(label)
                        .aria_label(tr(label))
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
        let mut subtitle = Vec::new();
        if self.title != self.shelf.default_name() {
            subtitle.push(counted("item-count", count));
        }
        if let Some(size) = self.shelf.total_size() {
            subtitle.push(file_size(size));
        }
        let header = div()
            .flex()
            .when(i18n::rtl(), |row| row.flex_row_reverse())
            .items_center()
            .gap_2()
            .child(
                control("collapse", if i18n::rtl() { RIGHT } else { LEFT })
                    .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(i18n::rtl(), |s| s.text_right())
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .child(self.title.clone()),
                    )
                    .when(!subtitle.is_empty(), |s| {
                        s.child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(rgb(MUTED))
                                .child(subtitle.join(" · ")),
                        )
                    }),
            )
            .child(popup_control("settings", SLIDERS, cx, Self::show_settings))
            .child(popup_control(
                "sort-by",
                "M7 20V4m-4 4 4-4 4 4M17 4v16m-4-4 4 4 4-4",
                cx,
                Self::show_menu,
            ))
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
            .when(available == 0, |s| s.opacity(0.45))
            .child(if available == 0 {
                tr("missing")
            } else if selected == 0 && available < count {
                format!("{} ({available})", tr("drag-files"))
            } else if selected == 0 {
                tr("drag-all")
            } else {
                counted("drag-selected", available)
            });
        let footer = div()
            .flex()
            .when(i18n::rtl(), |row| row.flex_row_reverse())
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
                    .child(tr(if selected == 0 {
                        "clear"
                    } else {
                        "remove-selected"
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if selected == 0 {
                            this.shelf.items.clear();
                        } else {
                            this.shelf.remove_selection();
                        }
                        this.refresh_title(window, cx);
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

    fn content(&mut self, previous: Option<f32>, cx: &Context<Self>) -> impl IntoElement {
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
        content
            .when_some(previous, |s, _| {
                let size = panel_size(expanded);
                s.flex_none().w(size.width - px(2.)).h(size.height - px(2.))
            })
            .with_animation(
                if expanded { "expand" } else { "compact" },
                motion(170),
                move |el, t| el.opacity(previous.unwrap_or(t)),
            )
    }

    fn begin_move(
        &mut self,
        _event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(target_os = "macos")]
        if let Some(prefs) = macos::interaction::Interaction::get(cx) {
            if self.action_panel.is_none() && _event.click_count == 2 {
                let body = Bounds::new(Default::default(), window.viewport_size()).inset(px(12.));
                if !self.expanded && !self.shelf.items.is_empty() && body.contains(&_event.position)
                {
                    self.perform(ShelfAction::Reveal, window, cx);
                } else {
                    macos::interaction::move_to(window, cx, prefs.border, &mut self.transition);
                }
                return;
            }
            if prefs.align && !_event.modifiers.platform {
                macos::interaction::align_on_release(window, cx);
            }
        }
        if self.action_panel.is_none() && !self.expanded {
            self.grip.update(cx, Grip::press);
        }
        #[cfg(not(test))]
        window.start_window_move();
        #[cfg(test)]
        {
            // GPUI's test window does not implement start_window_move.
            let _ = window;
            self.move_requests += 1;
        }
    }
}

impl Render for ShelfWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "macos")]
        let previous = macos::Transition::previous_opacity(&mut self.transition, _window, cx);
        #[cfg(not(target_os = "macos"))]
        let previous: Option<f32> = None;
        let surface = div()
            .size_full()
            .rounded(px(RADIUS))
            .overflow_hidden()
            .border_1()
            .border_color(rgba(0x0000002a))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::begin_move));
        if let Some(panel) = &self.action_panel {
            return surface.id("action-shelf").child(panel.clone());
        }
        if let Some(dialog) = &self.transfer_dialog {
            return surface
                .id("transfer-shelf")
                .track_focus(&self.focus)
                .on_key_down(cx.listener(transfer::Dialog::key))
                .child(dialog.render(cx));
        }
        surface
            .id("shelf")
            .track_focus(&self.focus)
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(PANEL))
            .when_some(self.settings.accent(), |el, color| {
                el.border_color(rgb(color)).bg(rgba((color << 8) | 0x40))
            })
            .text_color(rgb(INK))
            .text_size(px(13.))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.grip.update(cx, |grip, cx| grip.hover(*hovered, cx));
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.grip.update(cx, Grip::release);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.grip.update(cx, Grip::release);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    if !this.expanded {
                        this.show_menu(Bounds::new(event.position, Size::default()), window, cx);
                    }
                }),
            )
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if this.editor.is_some() {
                    this.edit_settings(key, window, cx);
                    cx.stop_propagation();
                    return;
                }
                if key.key == "escape" {
                    if this.menu_open {
                        this.menu_open = false;
                        cx.notify();
                    } else if this.expanded {
                        this.toggle(window, cx);
                    }
                } else if key.modifiers.number_of_modifiers() == 1
                    && (key.modifiers.platform || key.modifiers.control)
                {
                    #[cfg(target_os = "macos")]
                    if key.modifiers.platform && macos::menu::dispatch_shortcut(&key.key, cx) {
                        cx.stop_propagation();
                        return;
                    }
                    match key.key.as_str() {
                        "v" => this.perform(ShelfAction::Paste, window, cx),
                        "n" => cx.defer(open_shelf),
                        #[cfg(not(target_os = "macos"))]
                        "," => archive::ui::open_settings(cx),
                        "w" => close_panel(window, cx),
                        "q" if key.modifiers.platform => cx.quit(),
                        _ => {}
                    }
                }
            }))
            .drag_over::<ExternalPaths>(|s, _, _, _| s.border_color(rgb(BLUE)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                #[cfg(target_os = "macos")]
                let first = this.shelf.items.is_empty();
                this.collect(paths.paths(), window, cx);
                #[cfg(target_os = "macos")]
                if first
                    && !this.shelf.items.is_empty()
                    && macos::interaction::Interaction::get(cx).is_some_and(|p| p.move_aside)
                {
                    macos::interaction::move_to(
                        window,
                        cx,
                        macos::interaction::BorderClick::Corner,
                        &mut this.transition,
                    );
                }
            }))
            .child(self.content(previous, cx))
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
            .when_some(self.editor.as_ref(), |el, editor| {
                el.child(editor.panel(cx))
            })
    }
}

#[cfg(target_os = "macos")]
use macos::close as close_panel;

#[cfg(not(target_os = "macos"))]
fn close_panel(window: &mut Window, _: &App) {
    window.remove_window();
}

fn open_shelf(cx: &mut App) {
    open_window(cx, None, None, false);
}

fn open_window(
    cx: &mut App,
    saved: Option<history::SavedShelf>,
    files: Option<ExternalPaths>,
    during_drag: bool,
) {
    let size = panel_size(false);
    let count = cx
        .windows()
        .iter()
        .filter(|w| w.downcast::<ShelfWindow>().is_some())
        .count();
    let offset = px(16. + (count % 6) as f32 * 28.);
    #[cfg(target_os = "macos")]
    let (display_id, bounds) = macos::activation::placement(cx, size, offset, during_drag);
    #[cfg(not(target_os = "macos"))]
    let (display_id, bounds) =
        if let Some(display) = cx.active_display().or_else(|| cx.primary_display()) {
            let screen = display.visible_bounds();
            (
                Some(display.id()),
                Bounds::new(
                    gpui::point(screen.right() - size.width - offset, screen.top() + offset),
                    size,
                ),
            )
        } else {
            (None, Bounds::centered(None, size, cx))
        };
    let options = WindowOptions {
        display_id,
        focus: !during_drag,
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

    cx.open_window(options, |window, cx| {
        window.set_window_title("ReadyDrop");
        #[cfg(target_os = "macos")]
        macos::prepare(window, cx);
        cx.new(|cx| {
            let mut view = ShelfWindow::new(window, cx);
            #[cfg(target_os = "macos")]
            if saved.is_none()
                && let Some(prefs) = macos::interaction::Interaction::get(cx).cloned()
            {
                prefs.apply_defaults(&mut view, window, cx);
            }
            if let Some(saved) = saved {
                view.restore(saved, window, cx);
            }
            if let Some(files) = files {
                view.collect(files.paths(), window, cx);
            }
            view
        })
    })
    .detach_and_log_err(cx);
}

fn lock_instance(dir: &Path) -> io::Result<Option<File>> {
    fs::create_dir_all(dir)?;
    // Keep the file in place. Only the OS lock, released on exit, signals a running app.
    let file = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join("readydrop.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

fn main() -> io::Result<()> {
    let dir = dirs::data_local_dir()
        .ok_or_else(|| io::Error::other("no local data directory"))?
        .join("ReadyDrop");
    let Some(_lock) = lock_instance(&dir)? else {
        return Ok(());
    };
    i18n::init();
    let platform = gpui_platform::current_platform(false);
    #[cfg(target_os = "macos")]
    platform.set_activation_policy(gpui::ActivationPolicy::Accessory);
    let app = gpui::Application::with_platform(platform);
    #[cfg(not(target_os = "macos"))]
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_shelf(cx);
        }
    });
    app.run(move |cx| {
        archive::install(cx, dir.join("archives.json"));
        history::install(cx, dir.join("history.json"));
        #[cfg(target_os = "macos")]
        macos::menu::install(cx);
        let _recovered = history::recover(cx);
        #[cfg(not(target_os = "macos"))]
        {
            if !_recovered {
                open_shelf(cx);
            }
            cx.activate(true);
        }
    });
    Ok(())
}
