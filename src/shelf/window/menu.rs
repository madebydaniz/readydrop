use super::*;

pub(crate) struct MenuState<'a> {
    pub count: usize,
    pub media: super::actions::Media,
    pub copy_label: String,
    pub can_transfer: bool,
    pub managed: bool,
    pub expanded: bool,
    pub nonempty: bool,
    pub has_files: bool,
    pub has_video: bool,
    pub sort: Sort,
    #[cfg(target_os = "linux")]
    pub tour: bool,
    pub settings: &'a Settings,
}

#[cfg(target_os = "linux")]
impl MenuState<'_> {
    pub(crate) fn groups(&self) -> Vec<super::actions::ActionGroup> {
        use ShelfAction::*;
        let mut general = Vec::new();
        if self.count > 0 {
            general.push((GetInfo, "menu-info"));
            if self.can_transfer && !self.managed {
                general.push((RenameFiles, "menu-rename-files"));
            }
            if !self.expanded {
                general.push((Review, "review"));
            }
            general.push((Archive, "arc-create"));
            if !self.managed {
                general.push((CopyPaths, "copy-paths"));
            }
            if self.can_transfer && !self.managed {
                general.push((Trash, "menu-trash"));
            }
        }
        let mut groups =
            ShelfAction::all_actions(self.nonempty, self.has_video, self.has_files, general);
        self.media.filter(&mut groups);
        groups
    }
}

impl ShelfWindow {
    pub(super) fn menu_state(&self) -> MenuState<'_> {
        MenuState {
            count: self.shelf.batch_items().count(),
            media: self.media_types(),
            copy_label: self.copy_label(),
            can_transfer: self.can_transfer(),
            managed: self.has_managed(),
            expanded: self.expanded,
            nonempty: !self.shelf.items.is_empty(),
            has_video: self.has_video(),
            has_files: self.shelf.available_files().next().is_some(),
            sort: self.shelf.sort,
            #[cfg(target_os = "linux")]
            tour: self.can_onboarding(),
            settings: &self.settings,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Shelf(ShelfAction),
    Dock,
    Rename,
    Color(usize),
    Pin,
    #[cfg(target_os = "macos")]
    Space,
    #[cfg(target_os = "linux")]
    Tour,
    Preferences,
}

impl Command {
    pub(crate) fn sort_items(current: Sort) -> impl Iterator<Item = (Self, &'static str, bool)> {
        ShelfAction::sort_options()
            .map(move |(action, label)| (Self::Shelf(action), label, action.checked(current)))
    }

    pub(super) fn run(
        self,
        shelf: &mut ShelfWindow,
        button: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        match self {
            Self::Shelf(action) => shelf.perform(action, window, cx),
            Self::Dock => shelf.dock_to_edge(cx),
            #[cfg(target_os = "linux")]
            Self::Tour => shelf.open_tour(onboarding::Entry::Quick, window, cx),
            Self::Rename => {
                #[cfg(target_os = "linux")]
                if !shelf.expanded {
                    shelf.toggle(window, cx);
                }
                shelf.show_settings(button, window, cx);
            }
            Self::Preferences => cx.defer(settings::preferences::open),
            #[cfg(target_os = "macos")]
            Self::Space => {
                let mut options = shelf.settings.clone();
                options.own_space = !options.own_space;
                shelf.apply_settings(options, window, cx);
            }
            Self::Color(_) | Self::Pin => {
                let mut options = shelf.settings.clone();
                match self {
                    Self::Color(index) => options.color = index,
                    Self::Pin => options.pinned = !options.pinned,
                    _ => unreachable!(),
                }
                shelf.apply_settings(options, window, cx);
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn file_menu() -> Vec<(ShelfAction, &'static str)> {
    let mut actions = ShelfAction::menu(false, false);
    actions.extend([
        (ShelfAction::Reveal, "reveal"),
        (ShelfAction::Preview, "quick-look"),
        (ShelfAction::CopyPaths, "copy-paths"),
    ]);
    actions
}

#[gpui::test]
fn native_sort_commands_check_and_update_only_their_shelf(cx: &mut gpui::TestAppContext) {
    let (other, _) = cx.add_window_view(ShelfWindow::new);
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    for (next, label) in Sort::OPTIONS {
        let current = owner.read_with(w, |view, _| view.shelf.sort);
        let rows: Vec<_> = Command::sort_items(current).collect();
        assert_eq!(rows.len(), Sort::OPTIONS.len());
        for ((command, key, checked), (sort, expected)) in rows.into_iter().zip(Sort::OPTIONS) {
            assert_eq!(key, expected);
            assert_eq!(checked, sort == current);
            assert!(matches!(command, Command::Shelf(ShelfAction::Sort(value)) if value == sort));
            if key == label {
                w.update(|window, cx| {
                    owner.update(cx, |view, cx| {
                        command.run(view, Bounds::default(), window, cx)
                    });
                });
            }
        }
        owner.read_with(w, |view, _| {
            assert_eq!(view.shelf.sort, next);
            assert!(view.overrides.sort);
        });
        assert!(!other.read_with(w, |view, _| view.overrides.sort));
    }
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn menu_groups_respect_ownership_and_native_commands_target_the_owner(
    cx: &mut gpui::TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sample.txt");
    std::fs::write(&file, "example").unwrap();
    let (other, _) = cx.add_window_view(ShelfWindow::new);
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    owner.update_in(w, |view, window, cx| {
        assert!(view.menu_state().groups().is_empty());
        view.shelf.add(&[file]);
        view.shelf.apply_scan(view.shelf.scan()());
        let keys = |state: &MenuState<'_>| {
            state
                .groups()
                .into_iter()
                .flat_map(|group| group.items)
                .map(|(_, key)| key)
                .collect::<Vec<_>>()
        };
        let mut state = view.menu_state();
        let normal = keys(&state);
        assert!(normal.contains(&"review"));
        state.managed = true;
        let protected = keys(&state);
        for key in ["menu-trash", "copy-paths", "menu-rename-files"] {
            assert!(normal.contains(&key) && !protected.contains(&key));
        }
        assert!(protected.contains(&"menu-info"));
        Command::Pin.run(view, Bounds::default(), window, cx);
        assert!(view.settings.pinned);
        Command::Rename.run(view, Bounds::default(), window, cx);
        assert!(view.expanded && view.editor.is_some());
    });
    assert!(!other.read_with(w, |v, _| v.settings.pinned));
}
