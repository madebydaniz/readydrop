use super::{open_shelf, open_window, paste, recovery};
use crate::{
    macos::{
        activation,
        menu::{self, StatusAction},
        shortcuts,
    },
    settings::{about, activation::Activation, preferences},
};
use gpui::App;

pub(super) fn install(cx: &mut App) {
    let mut prefs = Activation::load();
    shortcuts::install(&mut prefs.shortcuts, cx, |index, binding, cx| {
        if preferences::capture(binding, cx) {
            return;
        }
        match index {
            0 => dispatch(StatusAction::New, cx),
            1 => dispatch(StatusAction::Paste, cx),
            2 => dispatch(StatusAction::Reopen(0), cx),
            _ => {}
        }
    });
    cx.set_global(prefs);
    activation::install(cx, |cx| open_window(cx, None, None, true));
    menu::install(cx, dispatch);
    refresh_history(cx);
    menu::refresh_shortcuts(cx);
}

fn dispatch(action: StatusAction, cx: &mut App) {
    match action {
        StatusAction::New => open_shelf(cx),
        StatusAction::Paste => paste(cx),
        StatusAction::About => about::open(cx),
        StatusAction::Preferences => preferences::open(cx),
        StatusAction::Updates => preferences::check_updates(cx),
        StatusAction::Onboarding(entry) => super::replay(entry, cx),
        StatusAction::Quit => cx.quit(),
        StatusAction::Clear => recovery::clear(cx),
        StatusAction::Reopen(index) => recovery::reopen(index, cx),
    }
}

pub(super) fn refresh_history(cx: &App) {
    let entries = recovery::recent(cx).map(|s| (s.title.as_str(), s.closed_at));
    menu::refresh_history(
        cx,
        entries,
        recovery::RECENT,
        recovery::pins(cx),
        recovery::open_pin,
    );
}

pub(crate) fn refresh_language(cx: &mut App) {
    crate::i18n::set_language(&cx.global::<Activation>().language);
    menu::refresh_language(cx);
    recovery::refresh_language(cx);
    refresh_history(cx);
    cx.refresh_windows();
}
