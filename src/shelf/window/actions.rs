use super::*;
#[derive(Clone, Copy)]
pub(crate) enum ShelfAction {
    Transfer(Transfer),
    CopyText,
    GetInfo,
    Trash,
    RenameFiles,
    Flow(Option<crate::flow::Tool>),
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

pub(crate) struct ActionGroup {
    pub title: &'static str,
    pub items: Vec<(ShelfAction, &'static str)>,
}

impl ShelfAction {
    pub(crate) fn all_actions(
        nonempty: bool,
        nested_text: bool,
        mut general: Vec<(Self, &'static str)>,
    ) -> Vec<ActionGroup> {
        let mut groups = Vec::new();
        if nonempty {
            for (title, tools) in ["menu-image-actions", "menu-pdf-actions"]
                .into_iter()
                .zip(crate::flow::Tool::GROUPS)
            {
                groups.push(ActionGroup {
                    title,
                    items: tools
                        .into_iter()
                        .map(|tool| (Self::Flow(Some(tool)), tool.label()))
                        .collect(),
                });
            }
            general.insert(0, (Self::Flow(None), "flow-library"));
        }
        if nested_text {
            groups.push(ActionGroup {
                title: "menu-text-actions",
                items: vec![(Self::CopyText, "menu-text")],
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
            Self::Flow(_) => "M4 20l-1-2L15 6l3 3L6 21zM12 9l3 3M5 3v6M2 6h6M19 13v6M16 16h6",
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

impl ShelfWindow {
    pub(crate) fn paste(
        &mut self,
        files: Option<ExternalPaths>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(paths) = files.or_else(|| clipboard_files(cx)) {
            self.collect(paths.paths(), window, cx);
        } else {
            warn(window, cx, "clipboard-empty", &tr("copy-first"));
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
            ShelfAction::CopyText => text_copy::copy(&self.shelf, window, cx),
            ShelfAction::GetInfo => properties::show(self.available_paths(), window, cx),
            ShelfAction::RenameFiles | ShelfAction::Trash => {
                if self.can_transfer() {
                    let sources = self.shelf.batch();
                    if matches!(action, ShelfAction::Trash) {
                        transfer::trash::open(sources, window, cx);
                    } else {
                        crate::transfer::rename_panel::open(sources, window, cx);
                    }
                }
            }
            ShelfAction::Flow(tool) => crate::flow::ui::open(self, tool, window, cx),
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
                if let Some(files) = crate::platform::clipboard_request(cx) {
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

    pub(crate) fn available_paths(&self) -> Vec<PathBuf> {
        self.shelf
            .items
            .iter()
            .filter(|i| i.available())
            .map(|i| i.path.clone())
            .collect()
    }

    pub(crate) fn can_transfer(&self) -> bool {
        !self.transferring && self.shelf.batch_items().next().is_some()
    }
}
