use crate::{app::recovery, history::history_date, i18n::tr};
use gpui::{App, Global};
use gtk::{glib, prelude::*};
use libloading::Library;
use std::{
    ffi::{c_char, c_int},
    sync::OnceLock,
    time::Duration,
};

type Object = *mut glib::gobject_ffi::GObject;
type New = unsafe extern "C" fn(*const c_char, *const c_char, c_int) -> Object;
type SetMenu = unsafe extern "C" fn(Object, *mut gtk::ffi::GtkMenu);
type SetStatus = unsafe extern "C" fn(Object, c_int);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    New,
    Clipboard,
    Pin(uuid::Uuid),
    Recent(uuid::Uuid),
    History,
    ClearHistory,
    Tour,
    About,
    Settings,
    Updates,
    Quit,
}

struct Tray {
    connected: bool,
    indicator: glib::Object,
    set_menu: SetMenu,
    sender: async_channel::Sender<Action>,
}
impl Global for Tray {}

pub(super) fn connected(cx: &App) -> bool {
    cx.try_global::<Tray>().is_some_and(|tray| tray.connected)
}

pub(crate) fn entries(cx: &App) -> Vec<(String, Option<Action>)> {
    let mut rows = vec![
        (tr("new-shelf"), Some(Action::New)),
        (tr("clipboard-shelf"), Some(Action::Clipboard)),
    ];
    let pins = recovery::pins(cx);
    if !pins.is_empty() {
        rows.push((tr("pinned-shelves"), None));
        rows.extend(pins.into_iter().map(|s| {
            (
                format!("{}  ·  {}", s.title, s.pin_subtitle(history_date)),
                Some(Action::Pin(s.id)),
            )
        }));
    }
    for (i, s) in recovery::recent(cx).take(recovery::RECENT).enumerate() {
        if i == 0 {
            rows.push((tr("recent-shelves"), None));
        }
        rows.push((
            format!("{}  ·  {}", s.title, history_date(s.closed_at)),
            Some(Action::Recent(s.id)),
        ));
    }
    if recovery::recent(cx).next().is_some() {
        rows.push((tr("all-shelves"), Some(Action::History)));
    }
    rows.extend([
        (String::new(), None),
        (tr("tour-replay"), Some(Action::Tour)),
        (tr("about"), Some(Action::About)),
        (tr("app-settings"), Some(Action::Settings)),
        (tr("upd-check"), Some(Action::Updates)),
        (tr("quit"), Some(Action::Quit)),
    ]);
    rows
}

pub(crate) fn refresh(cx: &App) {
    let Some(tray) = cx.try_global::<Tray>() else {
        return;
    };
    let menu = gtk::Menu::new();
    let add = |item: &gtk::MenuItem, action| {
        let tx = tray.sender.clone();
        item.connect_activate(move |_| {
            let _ = tx.try_send(action);
        });
    };
    for (label, action) in entries(cx) {
        if label.is_empty() && action.is_none() {
            menu.append(&gtk::SeparatorMenuItem::new());
            continue;
        }
        let item = gtk::MenuItem::with_label(&label.replace('\0', ""));
        match action {
            Some(Action::History) => {
                let all = gtk::Menu::new();
                for s in recovery::recent(cx) {
                    let row = gtk::MenuItem::with_label(&format!(
                        "{}  ·  {}",
                        s.title.replace('\0', ""),
                        history_date(s.closed_at)
                    ));
                    add(&row, Action::Recent(s.id));
                    all.append(&row);
                }
                all.append(&gtk::SeparatorMenuItem::new());
                let clear = gtk::MenuItem::with_label(&tr("clear-history"));
                add(&clear, Action::ClearHistory);
                all.append(&clear);
                item.set_submenu(Some(&all));
            }
            Some(action) => add(&item, action),
            None => item.set_sensitive(false),
        }
        menu.append(&item);
    }
    menu.show_all();
    // Ayatana takes a reference to the GTK3 menu. Both objects live on the UI thread.
    unsafe { (tray.set_menu)(tray.indicator.as_ptr(), menu.as_ptr()) };
}

fn create(sender: async_channel::Sender<Action>) -> Option<(Tray, SetStatus)> {
    // The library registers GTypes whose callbacks must outlive the indicator.
    static LIB: OnceLock<Option<Library>> = OnceLock::new();
    let lib = LIB
        .get_or_init(|| unsafe { Library::new("libayatana-appindicator3.so.1").ok() })
        .as_ref()?;
    super::init_desktop().ok()?;
    // Resolve the complete GTK3 ABI before creating any native object.
    unsafe {
        let new = *lib.get::<New>(b"app_indicator_new\0").ok()?;
        let set_menu = *lib.get::<SetMenu>(b"app_indicator_set_menu\0").ok()?;
        let set_status = *lib.get::<SetStatus>(b"app_indicator_set_status\0").ok()?;
        let raw = new(c"readydrop".as_ptr(), c"readydrop-symbolic".as_ptr(), 0);
        if raw.is_null() {
            return None;
        }
        let indicator = glib::translate::from_glib_full(raw);
        Some((
            Tray {
                connected: false,
                indicator,
                set_menu,
                sender,
            },
            set_status,
        ))
    }
}

fn watch_connection(indicator: &glib::Object) -> async_channel::Receiver<bool> {
    let (tx, rx) = async_channel::unbounded();
    indicator.connect_local("connection-changed", false, move |values| {
        if let Some(connected) = values.get(1).and_then(|v| v.get::<bool>().ok()) {
            let _ = tx.try_send(connected);
        }
        None
    });
    rx
}

fn quit_mode(connected: bool) -> gpui::QuitMode {
    if connected {
        gpui::QuitMode::Explicit
    } else {
        gpui::QuitMode::LastWindowClosed
    }
}

pub(crate) fn install(cx: &mut App, dispatch: fn(Action, &mut App)) {
    if cx.is_test() || std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return;
    }
    let (sender, receiver) = async_channel::unbounded();
    let Some((tray, status)) = create(sender) else {
        return;
    };
    let connections = watch_connection(&tray.indicator);
    cx.set_global(tray);
    refresh(cx);
    // APP_INDICATOR_STATUS_ACTIVE, only after the menu is available.
    unsafe { status(cx.global::<Tray>().indicator.as_ptr(), 1) };
    cx.spawn(async move |cx| {
        loop {
            super::pump();
            // Only keep a windowless process alive with a working way back in.
            if let Some(connected) = std::iter::from_fn(|| connections.try_recv().ok()).last() {
                cx.update(|cx| {
                    cx.global_mut::<Tray>().connected = connected;
                    cx.set_quit_mode(quit_mode(connected));
                    if !connected && cx.windows().is_empty() {
                        cx.quit();
                    }
                });
            }
            while let Ok(action) = receiver.try_recv() {
                cx.update(|cx| dispatch(action, cx));
            }
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_connected_panel_can_keep_the_app_running_without_windows() {
        assert!(matches!(quit_mode(true), gpui::QuitMode::Explicit));
        assert!(matches!(quit_mode(false), gpui::QuitMode::LastWindowClosed));
    }

    #[gpui::test]
    fn tray_has_one_tour_and_no_empty_history(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let actions = entries(cx)
                .into_iter()
                .filter_map(|(_, a)| a)
                .collect::<Vec<_>>();
            assert_eq!(
                actions,
                [
                    Action::New,
                    Action::Clipboard,
                    Action::Tour,
                    Action::About,
                    Action::Settings,
                    Action::Updates,
                    Action::Quit
                ]
            );
        });
    }
}
