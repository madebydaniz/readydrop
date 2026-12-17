use super::*;

pub(crate) struct MenuState<'a> {
    pub count: usize,
    pub can_transfer: bool,
    pub expanded: bool,
    pub nonempty: bool,
    pub has_files: bool,
    pub has_video: bool,
    pub sort: Sort,
    pub settings: &'a Settings,
}

impl ShelfWindow {
    pub(super) fn menu_state(&self) -> MenuState<'_> {
        MenuState {
            count: self.shelf.items.iter().filter(|i| i.available()).count(),
            can_transfer: self.can_transfer(),
            expanded: self.expanded,
            nonempty: !self.shelf.items.is_empty(),
            has_video: self.has_video(),
            has_files: self.shelf.available_files().next().is_some(),
            sort: self.shelf.sort,
            settings: &self.settings,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Shelf(ShelfAction),
    Copy,
    Dock,
    Rename,
    Color(usize),
    Pin,
    Space,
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
            Self::Copy => {
                macos::menu::copy_files(&shelf.available_paths());
            }
            Self::Dock => macos::interaction::move_to(
                window,
                cx,
                crate::settings::interaction::BorderClick::Edge,
                &mut shelf.transition,
            ),
            Self::Rename => shelf.show_settings(button, window, cx),
            Self::Preferences => cx.defer(settings::preferences::open),
            Self::Color(_) | Self::Pin | Self::Space => {
                let mut options = shelf.settings.clone();
                match self {
                    Self::Color(index) => options.color = index,
                    Self::Pin => options.pinned = !options.pinned,
                    Self::Space => options.own_space = !options.own_space,
                    _ => unreachable!(),
                }
                shelf.apply_settings(options, window, cx);
            }
        }
    }
}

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
