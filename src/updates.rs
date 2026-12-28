//! Coordinate native update requests with the application event loop.
use crate::{
    app::recovery, flow::video::auto, platform::updates as native, settings::profile::Profile,
};
use gpui::{App, Global};
use serde::Deserialize;
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[derive(Deserialize)]
pub(crate) struct Release {
    pub build: u32,
    pub notes: String,
    pub feed: String,
    #[cfg(windows)]
    pub key: String,
    channel: String,
    target: String,
    version: String,
    lab: bool,
}

impl Release {
    fn parse(raw: &str, lab: bool) -> Option<Self> {
        let r: Self = serde_json::from_str(raw).ok()?;
        let target = match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => "macos-arm64",
            ("linux", "aarch64") => "linux-arm64",
            ("linux", "x86_64") => "linux-x64",
            ("windows", "x86_64") => "windows-x64",
            _ => return None,
        };
        if !(1..=65535).contains(&r.build)
            || r.target != target
            || r.version != env!("CARGO_PKG_VERSION")
            || r.lab != lab
            || !(r.channel == "internal" || !lab && r.channel == "stable")
        {
            return None;
        }
        let notes = url::Url::parse(&r.notes).ok()?;
        let feed = url::Url::parse(&r.feed).ok()?;
        let tail = if cfg!(target_os = "linux") {
            "apt/"
        } else {
            "appcast.xml"
        };
        let channel = &r.channel;
        let base = notes
            .path()
            .strip_suffix(&format!("/notes/{channel}/index.html"))?;
        if notes.origin() != feed.origin()
            || feed.path() != format!("{base}/updates/{channel}/{target}/{tail}")
        {
            return None;
        }
        for u in [&notes, &feed] {
            let local = lab && u.scheme() == "http" && u.host_str() == Some("127.0.0.1");
            if !(local || u.scheme() == "https")
                || !u.has_host()
                || !u.username().is_empty()
                || u.password().is_some()
                || u.query().is_some()
                || u.fragment().is_some()
            {
                return None;
            }
        }
        Some(r)
    }
}

pub(crate) fn release() -> Option<&'static Release> {
    static INFO: OnceLock<Option<Release>> = OnceLock::new();
    INFO.get_or_init(|| {
        Release::parse(
            option_env!("RD_RELEASE_JSON")?,
            option_env!("RD_UPDATER_TEST_PROFILE").is_some(),
        )
    })
    .as_ref()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Stage {
    Idle,
    Checking,
    Current,
    Available,
    #[cfg_attr(windows, allow(dead_code))]
    Downloading,
    Waiting,
    Installing,
    Failed,
    Unavailable,
    #[cfg(windows)]
    Store,
    #[cfg(target_os = "linux")]
    Manual,
    #[cfg(target_os = "linux")]
    Downloaded,
    #[cfg(any(test, target_os = "linux"))]
    Restart,
    #[cfg(any(test, target_os = "linux"))]
    RestartFailed,
}
impl Stage {
    pub fn can_check(self) -> bool {
        #[cfg(any(test, target_os = "linux"))]
        if matches!(self, Self::Restart | Self::RestartFailed) {
            return false;
        }
        !matches!(
            self,
            Self::Installing | Self::Waiting | Self::Checking | Self::Downloading
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "upd-idle",
            Self::Checking => "upd-checking",
            Self::Current => "upd-current",
            Self::Available => "upd-found",
            Self::Downloading => "upd-downloading",
            Self::Waiting => "upd-waiting",
            Self::Installing => "upd-installing",
            Self::Failed => "upd-failed",
            Self::Unavailable => "upd-unavailable",
            #[cfg(windows)]
            Self::Store => "upd-store",
            #[cfg(target_os = "linux")]
            Self::Manual => "upd-manual",
            #[cfg(target_os = "linux")]
            Self::Downloaded => "upd-downloaded",
            #[cfg(any(test, target_os = "linux"))]
            Self::Restart => "upd-restart",
            #[cfg(any(test, target_os = "linux"))]
            Self::RestartFailed => "upd-restart-failed",
        }
    }
}

pub(crate) enum Event {
    State(Stage),
    #[cfg(any(test, not(target_os = "linux")))]
    Permit(usize),
    #[cfg(any(test, not(windows)))]
    Transfer(usize, Stage),
    #[cfg(windows)]
    Shutdown,
    #[cfg(target_os = "linux")]
    Candidate(String),
}

// Admission is serialized by the GPUI thread. A job may finish on a worker even
// after its window disappeared, so the count lives until the last owner drops.
#[derive(Default)]
struct Gate {
    active: Arc<AtomicUsize>,
    installing: bool,
}
pub(crate) struct Work(Arc<AtomicUsize>);
impl Drop for Work {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}
impl Gate {
    fn enter(&self) -> Option<Arc<Work>> {
        if self.installing {
            return None;
        }
        self.active.fetch_add(1, Ordering::Relaxed);
        Some(Arc::new(Work(self.active.clone())))
    }
    fn reserve(&mut self, queued: bool) -> bool {
        if self.installing || queued || self.active.load(Ordering::Acquire) != 0 {
            return false;
        }
        self.installing = true;
        true
    }
}
pub(crate) fn work(cx: &App) -> Option<Arc<Work>> {
    match cx.try_global::<Client>() {
        Some(c) => c.gate.enter(),
        None => Gate::default().enter(),
    }
}
#[cfg(test)]
pub(crate) fn active_workers(cx: &App) -> usize {
    cx.global::<Client>().gate.active.load(Ordering::Acquire)
}
pub(crate) fn installing(cx: &App) -> bool {
    cx.try_global::<Client>().is_some_and(|c| c.gate.installing)
}
pub(crate) struct Client {
    gate: Gate,
    pub stage: Stage,
    pub unconfirmed: bool,
    pub candidate: String,
    driver: Option<native::Driver>,
    #[cfg(target_os = "linux")]
    sender: mpsc::Sender<Event>,
    #[cfg(any(test, target_os = "linux"))]
    restarting: bool,
    #[cfg(test)]
    restarts: usize,
    transaction: usize,
    next: Instant,
}
impl Global for Client {}
pub(crate) fn check(cx: &mut App) {
    request(cx, false)
}
fn request(cx: &mut App, automatic: bool) {
    if !cx.has_global::<Client>() {
        return;
    }
    let c = cx.global_mut::<Client>();
    if !c.stage.can_check() {
        return;
    }
    c.next = Instant::now() + Duration::from_secs(86400);
    if let Some(driver) = &c.driver {
        c.stage = driver.check(automatic);
    }
    cx.refresh_windows();
}
pub(crate) fn auto_changed(cx: &mut App) {
    if cx.has_global::<Client>() {
        cx.global_mut::<Client>().next = Instant::now();
    }
}
#[cfg(any(test, target_os = "linux"))]
pub(crate) fn linux_action(cx: &mut App) {
    let c = cx.global_mut::<Client>();
    match c.stage {
        #[cfg(target_os = "linux")]
        Stage::Available => {
            c.stage = Stage::Downloading;
            c.transaction += 1;
            native::download(c.sender.clone(), c.candidate.clone(), c.transaction);
        }
        #[cfg(target_os = "linux")]
        Stage::Downloaded => c.stage = Stage::Waiting,
        Stage::Restart | Stage::RestartFailed => {
            c.restarting = true;
            c.stage = Stage::Waiting;
        }
        #[cfg(target_os = "linux")]
        Stage::Manual | Stage::Failed => {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(native::MANUAL.into()))
        }
        _ => return,
    }
    cx.refresh_windows();
}
fn handle(event: Event, cx: &mut App) {
    let c = cx.global_mut::<Client>();
    let stage = match event {
        Event::State(state) => {
            // Desktop status callbacks have no request ID. A status message
            // alone cannot prove a pending permit or installer has ended.
            if matches!(c.stage, Stage::Waiting | Stage::Installing) {
                if c.stage == Stage::Installing
                    && matches!(state, Stage::Idle | Stage::Failed)
                    && !c.unconfirmed
                {
                    c.unconfirmed = true;
                    cx.refresh_windows();
                }
                return;
            }
            #[cfg(any(test, target_os = "linux"))]
            if matches!(c.stage, Stage::Restart | Stage::RestartFailed) {
                return;
            }
            #[cfg(target_os = "linux")]
            if c.stage == Stage::Downloading {
                return;
            }
            state
        }
        #[cfg(any(test, not(target_os = "linux")))]
        Event::Permit(id) => {
            if id <= c.transaction {
                return;
            }
            if matches!(c.stage, Stage::Waiting | Stage::Installing) {
                if let Some(driver) = &c.driver {
                    driver.apply(false, "", id);
                }
                return;
            }
            c.transaction = id;
            Stage::Waiting
        }
        #[cfg(any(test, not(windows)))]
        Event::Transfer(id, result) => {
            if id == 0
                || c.transaction != id
                || !(matches!(c.stage, Stage::Installing | Stage::Downloading)
                    || (cfg!(not(target_os = "linux"))
                        && c.stage == Stage::Waiting
                        && matches!(result, Stage::Idle | Stage::Failed)))
            {
                return;
            }
            c.gate.installing = false;
            result
        }
        #[cfg(windows)]
        Event::Shutdown => {
            if c.gate.installing {
                cx.quit()
            }
            return;
        }
        #[cfg(target_os = "linux")]
        Event::Candidate(version) => {
            if c.stage != Stage::Checking {
                return;
            }
            c.candidate = version;
            Stage::Available
        }
    };
    if let Some(dir) = option_env!("RD_UPDATER_TEST_PROFILE") {
        let _ = std::fs::write(std::path::Path::new(dir).join("phase"), stage.label());
    }
    c.unconfirmed = false;
    c.stage = stage;
    cx.refresh_windows();
}
fn tick(cx: &mut App) {
    let c = cx.global::<Client>();
    if c.stage == Stage::Waiting {
        let queued = auto::outstanding(cx)
            || cx.windows().into_iter().any(|handle| {
                handle.downcast::<crate::ShelfWindow>().is_some_and(|h| {
                    h.read(cx).ok().is_none_or(|s| {
                        s.action_panel.is_some()
                            || s.editor.is_some()
                            || s.transfer_dialog.is_some()
                    })
                })
            });
        if !cx.global_mut::<Client>().gate.reserve(queued) {
            // WinSparkle cannot process dismissals while can_shutdown is blocked.
            // Decline before handing over control and let its dialog offer retry.
            #[cfg(windows)]
            if let Some(driver) = &cx.global::<Client>().driver {
                driver.apply(false, "", cx.global::<Client>().transaction);
                cx.global_mut::<Client>().stage = Stage::Failed;
                cx.refresh_windows();
            }
            return;
        }
        let saved = recovery::prepare_restart(cx);
        let c = cx.global_mut::<Client>();
        c.stage = if saved {
            Stage::Installing
        } else {
            Stage::Failed
        };
        c.gate.installing = saved;
        #[cfg(any(test, target_os = "linux"))]
        if c.restarting {
            c.restarting = false;
            if saved {
                c.transaction += 1;
                #[cfg(test)]
                {
                    c.restarts += 1;
                }
                #[cfg(not(test))]
                {
                    cx.set_restart_path("/opt/readydrop/readydrop".into());
                    cx.restart();
                }
            } else {
                c.stage = Stage::RestartFailed;
            }
            cx.refresh_windows();
            return;
        }
        #[cfg(target_os = "linux")]
        {
            c.transaction += 1;
        }
        if let Some(d) = &c.driver {
            d.apply(saved, &c.candidate, c.transaction);
        }
        cx.refresh_windows();
    } else if cx.global::<Profile>().options.check_updates
        && matches!(c.stage, Stage::Idle | Stage::Current | Stage::Failed)
        && c.next <= Instant::now()
    {
        request(cx, true);
    }
}
pub(crate) fn install(cx: &mut App) {
    let (tx, rx) = mpsc::channel();
    let driver = native::Driver::new(release(), tx.clone());
    let stage = driver
        .as_ref()
        .map_or(Stage::Unavailable, native::Driver::initial);
    cx.set_global(Client {
        gate: Gate::default(),
        stage,
        unconfirmed: false,
        driver,
        candidate: String::new(),
        next: Instant::now(),
        #[cfg(target_os = "linux")]
        sender: tx,
        #[cfg(any(test, target_os = "linux"))]
        restarting: false,
        #[cfg(test)]
        restarts: 0,
        transaction: 0,
    });
    if option_env!("RD_UPDATER_TEST_PROFILE").is_some() {
        #[cfg(target_os = "macos")]
        if std::env::args_os().any(|arg| arg == "--qa-about") {
            cx.defer(crate::settings::about::open);
        }
        if std::env::args_os().any(|arg| arg == "--qa-settings") {
            cx.defer(crate::settings::preferences::open);
        }
    }
    if option_env!("RD_UPDATER_TEST_PROFILE").is_some()
        && std::env::args_os().any(|arg| arg == "--qa-update")
    {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            cx.update(check);
        })
        .detach();
    }
    #[cfg(not(target_os = "linux"))]
    cx.on_app_quit(|cx| {
        if let Some(driver) = &cx.global::<Client>().driver {
            driver.close()
        }
        async {}
    })
    .detach();
    if stage == Stage::Unavailable {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            cx.update(|cx| {
                for event in rx.try_iter() {
                    handle(event, cx);
                }
                tick(cx)
            });
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(debug_assertions)]
    #[gpui::test]
    fn waiting_update_respects_an_open_shelf_editor(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            crate::flow::ui::install(cx, dir.path().join("flows.json"));
            recovery::install(cx, dir.path().join("history.json"));
            install(cx);
        });
        let (shelf, w) = cx.add_window_view(crate::ShelfWindow::new);
        let src = dir.path().join("Draft.md");
        std::fs::write(&src, "private").unwrap();
        w.update(|w, cx| {
            shelf.update(cx, |v, cx| {
                v.shelf.add(&[src]);
                v.perform(crate::ShelfAction::Redact, w, cx)
            })
        });
        w.run_until_parked();
        crate::ui::components::form::click(w, "red-phrase");
        w.simulate_input("private");
        w.run_until_parked();
        cx.update(|cx| {
            assert!(shelf.read(cx).action_panel.is_some());
            handle(Event::Permit(cx.global::<Client>().transaction + 1), cx);
            tick(cx);
            assert_eq!(cx.global::<Client>().stage, Stage::Waiting);
        });
    }
    #[gpui::test]
    fn restart_retries_snapshot_without_a_second_install(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("history.json");
        let file = dir.path().join("work.txt");
        std::fs::write(&file, b"work").unwrap();
        cx.update(|cx| {
            recovery::install(cx, db.clone());
            install(cx);
        });
        let (shelf, _w) = cx.add_window_view(crate::ShelfWindow::new);
        cx.update(|cx| {
            shelf.update(cx, |v, _| v.shelf.add(std::slice::from_ref(&file)));
            let client = cx.global_mut::<Client>();
            client.stage = Stage::Restart;
            client.transaction = 2;
            std::fs::create_dir(&db).unwrap();
            linux_action(cx);
            let held = work(cx).unwrap();
            tick(cx);
            assert_eq!(cx.global::<Client>().stage, Stage::Waiting);
            drop(held);
            tick(cx);
            assert_eq!(cx.global::<Client>().stage, Stage::RestartFailed);
            assert!(!installing(cx));
            std::fs::remove_dir(&db).unwrap();
            handle(Event::State(Stage::Idle), cx);
            linux_action(cx);
            tick(cx);
            handle(Event::Transfer(2, Stage::Failed), cx);
            linux_action(cx);
            assert_eq!(cx.global::<Client>().restarts, 1);
            assert_eq!(cx.global::<Client>().transaction, 3);
            assert!(installing(cx));
            let h = crate::history::History::load(db.clone()).unwrap();
            assert_eq!(h.open[&shelf.read(cx).history_id].paths, [file]);
        });
    }

    #[gpui::test]
    fn old_terminal_notifications_never_release_current_install(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            recovery::install(cx, dir.path().join("history.json"));
            install(cx);
            handle(Event::Permit(cx.global::<Client>().transaction + 1), cx);
            for phase in [Stage::Waiting, Stage::Installing] {
                for event in [Stage::Idle, Stage::Failed] {
                    handle(Event::State(event), cx);
                    assert_eq!(cx.global::<Client>().stage, phase);
                    assert_eq!(installing(cx), phase == Stage::Installing);
                }
                if phase == Stage::Waiting {
                    tick(cx);
                }
            }
        });
    }
    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn native_session_end_before_and_after_handoff(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            crate::settings::profile::install(dir.path(), "en", cx);
            recovery::install(cx, dir.path().join("history.json"));
            install(cx);
            let send = |cx: &mut App, code, id| {
                handle(native::sparkle_event(code, id), cx);
                let c = cx.global::<Client>();
                eprintln!(
                    "native {code} session={id} stage={:?} work={} retry={}",
                    c.stage,
                    !c.gate.installing,
                    c.stage.can_check()
                );
            };
            send(cx, 5, 1);
            send(cx, 0, 1);
            assert!(work(cx).is_some() && cx.global::<Client>().stage.can_check());
            send(cx, 5, 2);
            send(cx, 6, 1);
            assert_eq!(cx.global::<Client>().stage, Stage::Waiting);
            tick(cx);
            send(cx, 6, 0);
            send(cx, 6, 1);
            assert!(work(cx).is_none());
            send(cx, 6, 2);
            send(cx, 6, 2);
            assert!(work(cx).is_some() && cx.global::<Client>().stage.can_check());
            send(cx, 5, 2);
            assert_eq!(cx.global::<Client>().stage, Stage::Failed);
        });
    }

    #[gpui::test]
    fn only_a_matching_install_completion_releases_the_permit(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            crate::settings::profile::install(dir.path(), "en", cx);
            recovery::install(cx, dir.path().join("history.json"));
            install(cx);
            let mut last = 0;
            for end in [Stage::Failed, Stage::Idle] {
                handle(Event::Permit(cx.global::<Client>().transaction + 1), cx);
                tick(cx);
                let current = cx.global::<Client>().transaction;
                assert_ne!(last, current);
                let (tx, rx) = mpsc::channel();
                for _ in 0..100 {
                    tick(cx);
                    assert!(rx.try_recv().is_err());
                    assert!(work(cx).is_none());
                }
                handle(Event::State(Stage::Idle), cx);
                assert!(cx.global::<Client>().unconfirmed);
                handle(Event::Transfer(last, Stage::Failed), cx);
                assert!(installing(cx));
                tx.send(Event::Transfer(current, end)).unwrap();
                handle(rx.recv().unwrap(), cx);
                assert_eq!(cx.global::<Client>().stage, end);
                assert!(!cx.global::<Client>().unconfirmed);
                assert!(work(cx).is_some());
                last = current;
            }
        });
    }

    #[gpui::test]
    fn late_check_events_cannot_unlock_an_accepted_install(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            recovery::install(cx, dir.path().join("history.json"));
            install(cx);
            handle(Event::Permit(cx.global::<Client>().transaction + 1), cx);
            tick(cx);
            for late in [
                Stage::Checking,
                Stage::Available,
                Stage::Current,
                Stage::Waiting,
            ] {
                handle(Event::State(late), cx);
                assert_eq!(cx.global::<Client>().stage, Stage::Installing);
                assert!(work(cx).is_none());
            }
            handle(
                Event::Transfer(cx.global::<Client>().transaction, Stage::Failed),
                cx,
            );
            assert!(work(cx).is_some());
        });
    }

    #[test]
    fn malformed_build_metadata_disables_updates_without_panicking() {
        let target = match std::env::consts::OS {
            "macos" => "macos-arm64",
            "linux" if cfg!(target_arch = "aarch64") => "linux-arm64",
            "linux" => "linux-x64",
            "windows" => "windows-x64",
            _ => unreachable!(),
        };
        let tail = if cfg!(target_os = "linux") {
            "apt/"
        } else {
            "appcast.xml"
        };
        let valid = serde_json::json!({"build":203,"version":env!("CARGO_PKG_VERSION"),"target":target,
            "channel":"internal","lab":false,"key":"fixture","notes":"https://example.org/a/notes/internal/index.html",
            "feed":format!("https://example.org/a/updates/internal/{target}/{tail}")});
        let data = valid.to_string();
        assert_eq!(Release::parse(&data, false).unwrap().build, 203);
        assert!(Release::parse("{broken", false).is_none());
        for (field, wrong) in [
            ("target", "other".into()),
            ("channel", "stable".into()),
            ("version", "0".into()),
            ("build", 0.into()),
            ("build", 65536.into()),
            ("lab", true.into()),
            ("notes", "file:///notes/internal/index.html".into()),
            ("feed", "https://example.org/other".into()),
        ] {
            let mut item = valid.clone();
            item[field] = wrong;
            assert!(
                Release::parse(&item.to_string(), false).is_none(),
                "{field}"
            );
        }
        let local = data.replace("https://example.org", "http://127.0.0.1:8080");
        assert!(Release::parse(&local, false).is_none());
        let local = local.replace("false", "true");
        assert!(Release::parse(&local, true).is_some());
        assert!(Release::parse(&local, false).is_none());
    }

    #[gpui::test]
    fn disabled_auto_check_and_cancellation_keep_manual_retry(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            crate::settings::profile::install(dir.path(), "en", cx);
            install(cx);
            let c = cx.global_mut::<Client>();
            c.driver = None;
            c.stage = Stage::Idle;
            let due = c.next;
            tick(cx);
            assert_eq!(cx.global::<Client>().next, due);
            cx.global_mut::<Profile>().options.check_updates = true;
            tick(cx);
            assert!(cx.global::<Client>().next > due);
            for end in [Stage::Failed, Stage::Idle, Stage::Current] {
                handle(Event::State(Stage::Checking), cx);
                assert!(!cx.global::<Client>().stage.can_check());
                handle(Event::State(end), cx);
                assert!(cx.global::<Client>().stage.can_check());
                assert!(work(cx).is_some());
            }
        });
    }

    #[test]
    fn completion_and_pending_queue_fence_apply() {
        let mut gate = Gate::default();
        let video = gate.enter().unwrap();
        let worker = video.clone();
        let ocr = gate.enter().unwrap();
        drop(video);
        assert!(!gate.reserve(false));
        drop(ocr);
        assert!(!gate.reserve(false));
        drop(worker);
        assert!(!gate.reserve(true));
        assert!(gate.reserve(false));
        assert!(gate.enter().is_none());
        assert!(!gate.reserve(false));
        gate.installing = false;
        assert!(gate.enter().is_some());
    }

    #[gpui::test]
    fn install_waits_for_workers_and_fails_closed_if_snapshot_cannot_be_saved(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("history.json");
        cx.update(|cx| {
            recovery::install(cx, file.clone());
            install(cx);
            let held = work(cx).unwrap();
            handle(Event::Permit(cx.global::<Client>().transaction + 1), cx);
            tick(cx);
            assert_eq!(cx.global::<Client>().stage, Stage::Waiting);
            assert!(!installing(cx));
            drop(held);
            std::fs::create_dir(&file).unwrap();
            tick(cx);
            assert_eq!(cx.global::<Client>().stage, Stage::Failed);
            assert!(work(cx).is_some());
            std::fs::remove_dir(&file).unwrap();
            handle(Event::Permit(cx.global::<Client>().transaction + 1), cx);
            tick(cx);
            assert_eq!(cx.global::<Client>().stage, Stage::Installing);
            assert!(file.is_file());
            assert!(work(cx).is_none());
            handle(
                Event::Transfer(cx.global::<Client>().transaction, Stage::Failed),
                cx,
            );
            assert!(work(cx).is_some());
        });
    }
}
