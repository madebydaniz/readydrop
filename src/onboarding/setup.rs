use super::*;
use crate::{
    settings::{
        preferences::{self, LANGUAGES, THEMES},
        profile::Profile,
    },
    ui::Palette,
};

impl Onboarding {
    pub(super) fn language_index(cx: &gpui::App) -> usize {
        let current = preferences::app_language(cx);
        LANGUAGES
            .iter()
            .position(|row| *row == current)
            .unwrap_or_default()
    }

    fn choose_language(&self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.list_focus, cx);
        self.language_scroll.scroll_to_item(index);
        let tag = LANGUAGES[index].0;
        if preferences::app_language(cx).0 != tag {
            cx.defer(move |cx| preferences::set_language(tag, cx));
        }
        cx.notify();
    }

    pub(super) fn language_key(
        &self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.list_focus.is_focused(w) || key.modifiers != Default::default() {
            return false;
        }
        let i = Self::language_index(cx);
        let last = LANGUAGES.len() - 1;
        let index = match key.key.as_str() {
            "up" => i.saturating_sub(1),
            "down" => (i + 1).min(last),
            "home" => 0,
            "end" => last,
            _ => return false,
        };
        self.choose_language(index, w, cx);
        true
    }

    pub(super) fn intro(
        &self,
        layout: Layout<'_>,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let all = layout
            .setup_link("setup-all")
            .on_click(cx.listener(|v, _, w, cx| v.exit(w, cx)));
        if matches!(self.route, Route::Welcome) {
            let skip = layout
                .setup_action("setup-skip", false, true)
                .on_click(cx.listener(|v, _, w, cx| v.configure(w, cx)));
            let start = layout
                .setup_action("setup-start", true, true)
                .on_click(cx.listener(|v, _, w, cx| {
                    v.route = Route::Touring;
                    w.focus(&v.focus, cx);
                    cx.notify();
                }));
            return layout.welcome(colors, all, skip, start);
        }
        let next = layout
            .setup_action("setup-next", true, true)
            .on_click(cx.listener(|v, _, w, cx| {
                v.route = if matches!(v.route, Route::Language) {
                    Route::Theme
                } else {
                    Route::Welcome
                };
                w.focus(&v.focus, cx);
                cx.notify();
            }));
        if matches!(self.route, Route::Language) {
            let active = preferences::app_language(cx).0;
            let rows = LANGUAGES.iter().enumerate().map(|(i, &(tag, label))| {
                layout
                    .app_language(colors, tag, label, active == tag)
                    .on_click(cx.listener(move |v, _, w, cx| v.choose_language(i, w, cx)))
            });
            return layout.language_page(
                colors,
                all,
                layout.language_list(colors, &self.language_scroll, &self.list_focus, rows),
                next,
            );
        }
        let back = layout
            .setup_action("setup-back", false, true)
            .on_click(cx.listener(|v, _, w, cx| {
                v.route = Route::Language;
                v.language_scroll.scroll_to_item(Self::language_index(cx));
                w.focus(&v.list_focus, cx);
                cx.notify();
            }));
        let selected = cx
            .try_global::<Profile>()
            .map(|p| p.options.theme)
            .unwrap_or_default();
        let mut cards = form::line().justify_center();
        for &(theme, label) in THEMES {
            cards = cards.child(
                layout
                    .theme_card(colors, label, theme, selected == theme)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if selected != theme {
                            Profile::edit(cx, |p| p.theme = theme);
                            cx.notify();
                        }
                    })),
            );
        }
        layout.theme_page(colors, all, cards, back, next)
    }
}
