use super::*;
use crate::flow::{MediaKind, Tool};

#[derive(Clone, Copy)]
pub(crate) enum ShelfAction {
    Transfer(Transfer),
    Copy,
    CopyText,
    GetInfo,
    Trash,
    RenameFiles,
    Redact,
    Flow(Option<Tool>),
    Video(crate::flow::video::Tool),
    Archive,
    #[cfg(not(target_os = "macos"))]
    AppSettings,
    #[cfg(not(target_os = "macos"))]
    Updates,
    Review,
    Paste,
    #[cfg(not(target_os = "macos"))]
    FromClipboard,
    Clear,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Reveal,
    #[cfg(target_os = "macos")]
    Preview,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    CopyPaths,
    Sort(Sort),
}

pub(crate) struct ActionGroup {
    pub title: &'static str,
    pub items: Vec<(ShelfAction, &'static str)>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Media {
    image: bool,
    pdf: bool,
    office: bool,
    redact: bool,
}

impl Media {
    pub(crate) fn filter(self, groups: &mut Vec<ActionGroup>) {
        groups.retain_mut(|group| {
            group.items.retain(|(action, _)| match action {
                ShelfAction::Redact => self.redact,
                ShelfAction::Flow(Some(tool)) => {
                    self.office && *tool == Tool::Markdown
                        || self.image && tool.accepts_media(MediaKind::Image)
                        || self.pdf && tool.accepts_media(MediaKind::Pdf)
                }
                _ => true,
            });
            !group.items.is_empty()
        });
    }
}
impl ShelfWindow {
    pub(crate) fn media_types(&self) -> Media {
        let mut media = Media::default();
        for item in self
            .shelf
            .batch_items()
            .filter(|i| !i.directory && !i.content.textual())
        {
            media.redact |= item.redactable();
            media.office |= crate::flow::markdown::office(&item.path);
            match item.media.and_then(|m| m.kind) {
                Some(MediaKind::Image) => media.image = true,
                Some(MediaKind::Pdf) => media.pdf = true,
                None => {}
            }
        }
        media
    }
    pub(crate) fn copy_label(&self) -> String {
        let n = self.shelf.batch_items().count();
        counted(if n == 1 { "menu-copy-one" } else { "menu-copy" }, n)
    }
}

impl ShelfAction {
    pub(crate) fn all_actions(
        nonempty: bool,
        has_video: bool,
        nested_text: bool,
        mut general: Vec<(Self, &'static str)>,
    ) -> Vec<ActionGroup> {
        let mut groups = Vec::new();
        if nonempty {
            for (title, tools) in ["menu-image-actions", "menu-pdf-actions"]
                .into_iter()
                .zip(Tool::GROUPS)
            {
                groups.push(ActionGroup {
                    title,
                    items: tools
                        .iter()
                        .copied()
                        .map(|tool| (Self::Flow(Some(tool)), tool.label()))
                        .collect(),
                });
            }
            if has_video {
                groups.push(ActionGroup {
                    title: "video-tools",
                    items: crate::flow::video::Tool::ALL
                        .into_iter()
                        .map(|t| (Self::Video(t), t.label()))
                        .collect(),
                });
            }
            groups.push(ActionGroup {
                title: "md-documents",
                items: vec![(Self::Flow(Some(Tool::Markdown)), Tool::Markdown.label())],
            });
            general.insert(0, (Self::Redact, "red-title"));
            general.insert(0, (Self::Flow(None), "flow-library"));
        }
        if nested_text || nonempty {
            let mut items = Vec::new();
            if nonempty {
                items.push((Self::Flow(Some(Tool::Extract)), Tool::Extract.label()));
            }
            if nested_text {
                items.push((Self::CopyText, "menu-text"));
            }
            groups.push(ActionGroup {
                title: "menu-text-actions",
                items,
            });
        }
        if !general.is_empty() {
            groups.push(ActionGroup {
                title: "menu-general",
                items: general,
            });
        }
        groups
    }

    pub(crate) const TRANSFERS: [(Self, &'static str); 2] = [
        (Self::Transfer(Transfer::Copy), "menu-copy-to"),
        (Self::Transfer(Transfer::Move), "menu-move-to"),
    ];

    pub(crate) fn icon_path(self) -> &'static str {
        match self {
            Self::Redact => "M12 2l8 3v6q0 7-8 11Q4 18 4 11V5zM8 11h8m-8 2h8",
            Self::Video(t) => {
                use crate::flow::video::Tool::*;
                match t {
                    Convert => "M3 8h17l-5-5M21 16H4l5 5",
                    Compress => "M12 2v7m-4-4 4 4 4-4M3 12h18M12 22v-7m-4 4 4-4 4 4",
                    Resize => "M4 10V4h6M4 4l7 7M20 14v6h-6m6 0-7-7",
                    Crop => "M6 2v16h16M2 6h16v16",
                    Strip => "M3 3l18 18M6 9v11h10M10 4h8v9",
                    Watermark => "M4 18h16M6 14h12l-4-6V3h-4v5z",
                    Speed => "M3 18V9l9-5 9 5v9M12 15l5-6",
                    Mute => "M3 9h4l5-5v16l-5-5H3zM16 9l6 6M22 9l-6 6",
                    Gif => "M3 4h18v16H3zM10 8l6 4-6 4z",
                    Sdr => "M3 12h18M12 3v18M6 6l12 12M6 18 18 6",
                    Fit => "M4 5h16v14H4zM8 8v4m4-4v2m4-2v4",
                }
            }
            Self::Flow(Some(tool)) => match tool {
                Tool::Resize => "M3 3l7 7M4 10h6V4M21 21l-7-7m6 0h-6v6",
                Tool::Convert => {
                    "M5 18V4l-4 4m4-4 4 4M19 6v14l-4-4m4 4 4-4M5 18q0 2 2 2h4M19 6q0-2-2-2h-4"
                }
                Tool::Compress => "M12 1v6m-3-3 3 3 3-3M4 10h16v4H4zM12 23v-6m-3 3 3-3 3 3",
                Tool::Strip => "M3 3l18 18M8 3h7l6 6-4 4M3 8v7l6 6 4-4M11 6h.1",
                Tool::Images => {
                    "M5 10V2h9l5 5v15h-6M14 2v6h5M2 17a5 5 0 1 0 10 0 5 5 0 1 0-10 0M5 17h4m-2-2v4"
                }
                Tool::Merge => "M4 21q8-4 8-11V3m-4 4 4-4 4 4M20 21q-8-4-8-11",
                Tool::Combine => "M7 6V3h14v14h-2M2 9h15v12H2zM2 19l5-5 4 4 2-2 4 4M13 12h.1",
                Tool::Extract => "M3 9V3h6m6 0h6v6M3 15v6h6m6 0h6v-6M7 8h10M7 12h10M7 16h6",
                Tool::Markdown => "M2 5h20v14H2zM5 15V9l3 3 3-3v6m6-6v6m-3-3 3 3 3-3",
                Tool::Word => "M5 2h10l4 4v16H5zM14 2v5h5M8 11l2 7 2-5 2 5 2-7",
                Tool::Searchable => {
                    "M13 21H4V3h10l5 5v4M14 3v5h5M7 11h5M7 15h3M20 17a4 4 0 1 1-8 0 4 4 0 1 1 8 0M19 20l3 3"
                }
                Tool::Optimize => "M5 22V2h9l5 5v15zM14 2v6h5M8 12h8m-6-1.5v3M8 17h8m-2-1.5v3",
            },
            Self::Flow(None) => "M4 20l-1-2L15 6l3 3L6 21zM12 9l3 3M5 3v6M2 6h6M19 13v6M16 16h6",
            Self::Archive => "M3 4h18v5H3zM5 9v11h14V9M10 13h4",
            #[cfg(not(target_os = "macos"))]
            Self::AppSettings => SLIDERS,
            #[cfg(not(target_os = "macos"))]
            Self::Updates => HISTORY,
            Self::Transfer(Transfer::Copy) => "M9 9h12v12H9zM5 15H3V3h12v2",
            Self::Transfer(Transfer::Move) => "M3 12h16m-6-6 6 6-6 6M22 4v16",
            Self::Copy => "M8 8h13v13H8zM4 16H2V2h14v2",
            Self::CopyText => "M5 2h9l5 5v15H5zM14 2v5h5M8 11h8m-8 4h8m-8 4h5",
            Self::GetInfo => INFO,
            Self::Trash => TRASH,
            Self::RenameFiles => "M4 16L16 4l4 4L8 20H4zM13 7l4 4",
            Self::Review => GRID,
            #[cfg(not(target_os = "macos"))]
            Self::FromClipboard => Self::Paste.icon_path(),
            Self::Paste => "M9 5H5v16h14V5h-4M9 3h6v4H9zM9 12h6m-6 4h5",
            Self::Clear => "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M9 9l6 6m0-6-6 6",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Reveal => "M2 6h8l2 3h10v11H2z",
            #[cfg(target_os = "macos")]
            Self::Preview => "M2 12Q12 -3 22 12Q12 27 2 12M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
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

    pub(super) fn checked(self, current: Sort) -> bool {
        matches!(self, Self::Sort(sort) if sort == current)
    }

    pub(crate) fn sort_options() -> impl Iterator<Item = (Self, &'static str)> {
        Sort::OPTIONS
            .into_iter()
            .map(|(sort, label)| (Self::Sort(sort), label))
    }

    pub(crate) fn menu(empty: bool, expanded: bool) -> Vec<(Self, &'static str)> {
        let mut actions = Vec::new();
        if !expanded {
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
            actions.push((Self::Copy, "menu-copy"));
            actions.push((Self::GetInfo, "menu-info"));
            actions.push((Self::RenameFiles, "menu-rename-files"));
            actions.push((Self::Archive, "arc-create"));
        }
        if !empty {
            actions.push((Self::Trash, "menu-trash"));
        }
        #[cfg(not(target_os = "macos"))]
        if !expanded {
            actions.push((Self::FromClipboard, "clipboard-shelf"));
            actions.push((Self::AppSettings, "app-settings"));
            actions.push((Self::Updates, "upd-check"));
        }
        actions
    }
}

impl ShelfWindow {
    pub(crate) fn receive(
        &mut self,
        task: crate::platform::clipboard::Import,
        drop: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |view, window, cx| match result {
                Ok(Some(files)) if drop => view.dropped(files.paths(), window, cx),
                Ok(Some(files)) => view.collect(files.paths(), window, cx),
                Ok(None) => {
                    crate::ui::components::prompt::inform(cx, "clipboard-empty", "copy-first")
                }
                Err(error) => warn(window, cx, "add-failed", &error.to_string()),
            });
        })
        .detach();
    }

    pub(super) fn dropped(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        let first = self.shelf.items.is_empty();
        self.collect(paths, window, cx);
        #[cfg(target_os = "macos")]
        let aside =
            crate::settings::interaction::Interaction::get(cx).is_some_and(|p| p.move_aside);
        #[cfg(target_os = "linux")]
        let aside = cx
            .try_global::<settings::profile::Profile>()
            .is_some_and(|p| p.options.move_aside);
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if first
            && !self.shelf.items.is_empty()
            && aside
            && let Some(motion) = &mut self.motion
        {
            motion.place(crate::platform::shelf::Placement::Corner, cx);
        }
    }

    pub(crate) fn perform(
        &mut self,
        action: ShelfAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.popup = None;
        match action {
            ShelfAction::Transfer(action) => action.choose(self, window, cx),
            ShelfAction::Copy => {
                let sources = self.shelf.batch();
                let expected = match self.shelf.selection_count() {
                    0 => self.shelf.items.len(),
                    n => n,
                };
                if sources.len() != expected {
                    warn(window, cx, "transfer-failed", &tr("missing"));
                } else {
                    crate::platform::clipboard::copy(sources, window, cx);
                }
            }
            ShelfAction::CopyText => text_copy::copy(&self.shelf, window, cx),
            ShelfAction::GetInfo => properties::show(self.available_paths(), window, cx),
            ShelfAction::RenameFiles | ShelfAction::Trash => {
                if self.can_transfer() && !self.has_managed() {
                    let sources = self.shelf.batch();
                    if matches!(action, ShelfAction::Trash) {
                        transfer::trash::open(sources, window, cx);
                    } else {
                        crate::transfer::rename_panel::open(sources, window, cx);
                    }
                }
            }
            ShelfAction::Video(t) => crate::flow::video::ui::open(self, Some(t), window, cx),
            ShelfAction::Redact => crate::flow::ui::redaction::open(self, window, cx),
            ShelfAction::Flow(tool) => crate::flow::ui::open(self, tool, window, cx),
            ShelfAction::Sort(sort) => {
                self.overrides.sort = true;
                self.shelf.sort_by(sort);
            }
            ShelfAction::Archive => archive::ui::open(window, false, false, cx),
            ShelfAction::Review => self.toggle(window, cx),
            #[cfg(not(target_os = "macos"))]
            ShelfAction::AppSettings => crate::settings::preferences::open(cx),
            #[cfg(not(target_os = "macos"))]
            ShelfAction::Updates => crate::settings::preferences::check_updates(cx),
            #[cfg(not(target_os = "macos"))]
            ShelfAction::FromClipboard => {
                let read = crate::platform::clipboard::read(cx);
                cx.spawn_in(window, async move |owner, cx| {
                    let result = read.await;
                    let _ = owner.update_in(cx, |_, window, cx| match result {
                        Ok(Some(files)) => {
                            cx.defer(move |cx| crate::open_window(cx, None, Some(files), false))
                        }
                        Ok(None) => crate::ui::components::prompt::inform(
                            cx,
                            "clipboard-empty",
                            "copy-first",
                        ),
                        Err(e) => warn(window, cx, "add-failed", &e.to_string()),
                    });
                })
                .detach();
            }
            ShelfAction::Paste => {
                self.receive(crate::platform::clipboard::read(cx), false, window, cx)
            }
            #[cfg(target_os = "macos")]
            ShelfAction::Reveal => macos::interaction::reveal(self.available_paths(), cx),
            #[cfg(target_os = "linux")]
            ShelfAction::Reveal => {
                if !self.has_managed() {
                    let paths = self
                        .shelf
                        .batch_items()
                        .map(|item| item.path.clone())
                        .collect();
                    Self::show_files(paths, cx);
                }
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            ShelfAction::CopyPaths => {
                if !self.has_managed() {
                    let paths = self
                        .shelf
                        .batch_items()
                        .map(|i| i.path.clone())
                        .collect::<Vec<_>>();
                    #[cfg(target_os = "macos")]
                    macos::interaction::copy_paths(&paths, cx);
                    #[cfg(target_os = "linux")]
                    if !paths.is_empty() {
                        let text = paths
                            .iter()
                            .map(|path| path.to_string_lossy())
                            .collect::<Vec<_>>()
                            .join("\n");
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    }
                }
            }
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

    pub(crate) fn available_paths(&self) -> Vec<PathBuf> {
        self.shelf
            .items
            .iter()
            .filter(|i| i.available())
            .map(|i| i.path.clone())
            .collect()
    }

    pub(crate) fn has_video(&self) -> bool {
        self.shelf
            .batch_items()
            .any(|i| crate::flow::video::is_video(&i.path))
    }
    pub(crate) fn has_managed(&self) -> bool {
        self.shelf.batch_items().any(|i| i.content.managed())
    }
    pub(crate) fn can_transfer(&self) -> bool {
        !self.transferring && self.shelf.batch_items().next().is_some()
    }
}

#[test]
fn portable_media_tools_have_distinct_icons() {
    let mut icons = std::collections::HashSet::new();
    for &tool in Tool::GROUPS.into_iter().flatten() {
        let path = ShelfAction::Flow(Some(tool)).icon_path();
        assert!(!path.is_empty() && icons.insert(path), "{}", tool.label());
    }
}

#[test]
fn shelf_menus_offer_archive_creation_without_archive_preferences() {
    for expanded in [false, true] {
        for empty in [false, true] {
            let menu = ShelfAction::menu(empty, expanded);
            assert!(!menu.iter().any(|(_, key)| *key == "arc-shelf"));
            assert_eq!(
                menu.iter()
                    .any(|(a, key)| matches!(a, ShelfAction::Archive) && *key == "arc-create"),
                !empty
            );
        }
    }
    #[cfg(target_os = "macos")]
    assert!(
        !super::menu::file_menu()
            .iter()
            .any(|(_, key)| *key == "arc-shelf")
    );
}
