use super::{COLORS, Settings};
use crate::{ShelfWindow, Sort, settings::activation::Activation};
use gpui::{App, Context, Window};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum FileClick {
    #[default]
    Reveal,
    Open,
    Preview,
    None,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum BorderClick {
    #[default]
    Edge,
    Corner,
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Interaction {
    pub file: FileClick,
    pub border: BorderClick,
    pub sort: Sort,
    pub smart_names: bool,
    pub align: bool,
    pub move_aside: bool,
    pub auto_color: bool,
    pub own_space: bool,
    pub collapse: bool,
    pub submenu: BTreeMap<String, bool>,
}

impl Default for Interaction {
    fn default() -> Self {
        Self {
            file: FileClick::Reveal,
            border: BorderClick::Edge,
            sort: Sort::Added,
            smart_names: true,
            align: false,
            move_aside: false,
            auto_color: false,
            own_space: false,
            collapse: false,
            submenu: BTreeMap::new(),
        }
    }
}

impl Interaction {
    pub fn get(cx: &App) -> Option<&Self> {
        cx.try_global::<Activation>().map(|a| &a.interaction)
    }

    pub fn in_submenu(&self, key: &str) -> bool {
        self.submenu.get(key).copied().unwrap_or(matches!(
            key,
            "arc-create"
                | "arc-shelf"
                | "review"
                | "copy-paths"
                | "menu-text"
                | "menu-rename-files"
                | "menu-info"
                | "menu-trash"
        ))
    }

    pub fn apply_defaults(
        &self,
        shelf: &mut ShelfWindow,
        window: &mut Window,
        cx: &mut Context<ShelfWindow>,
    ) {
        shelf.shelf.sort = self.sort;
        shelf.set_settings(
            Settings {
                color: self.color(cx),
                own_space: self.own_space,
                ..Default::default()
            },
            window,
            cx,
        );
    }

    fn color(&self, cx: &App) -> usize {
        if !self.auto_color {
            return 0;
        }
        let mut used = [0; COLORS.len()];
        for handle in cx.windows() {
            if let Some(other) = handle
                .downcast::<ShelfWindow>()
                .and_then(|h| h.read(cx).ok())
            {
                used[other.settings.color] += 1;
            }
        }
        (1..COLORS.len())
            .min_by_key(|&i| used[i])
            .unwrap_or_default()
    }

    pub(crate) fn refresh_open(&self, previous: &Self, language_changed: bool, cx: &mut App) {
        let titles = language_changed || self.smart_names != previous.smart_names;
        let sort = self.sort != previous.sort;
        let color = self.auto_color != previous.auto_color;
        let space = self.own_space != previous.own_space;
        let collapse = self.collapse && !previous.collapse;
        if !(titles || sort || color || space || collapse) {
            return;
        }
        for handle in cx
            .windows()
            .into_iter()
            .filter_map(|w| w.downcast::<ShelfWindow>())
        {
            let _ = handle.update(cx, |shelf, window, cx| {
                if sort && !shelf.overrides.sort {
                    shelf.shelf.sort_by(self.sort);
                }
                let mut settings = shelf.settings.clone();
                if color && !shelf.overrides.color {
                    settings.color = self.color(cx);
                }
                if space && !shelf.overrides.space {
                    settings.own_space = self.own_space;
                }
                shelf.set_settings(settings, window, cx);
                if titles && shelf.settings.name.is_empty() {
                    shelf.refresh_title(window, cx);
                }
                if collapse
                    && !window.is_window_active()
                    && shelf.action_panel.is_none()
                    && shelf.expanded
                    && shelf.outgoing.is_none()
                {
                    shelf.toggle(window, cx);
                }
                cx.notify();
            });
        }
    }
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Overrides {
    pub color: bool,
    pub space: bool,
    pub sort: bool,
}

#[cfg(test)]
mod tests;
