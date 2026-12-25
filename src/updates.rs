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
    #[cfg(windows)]
    pub feed: String,
    #[cfg(windows)]
    pub key: String,
}

pub(crate) fn release() -> Option<&'static Release> {
    static INFO: OnceLock<Option<Release>> = OnceLock::new();
    INFO.get_or_init(|| {
        option_env!("RD_RELEASE_JSON").map(|s| serde_json::from_str(s).expect("package metadata"))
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
    #[cfg(target_os = "linux")]
    Restart,
}
impl Stage {
    pub fn can_check(self) -> bool {
        #[cfg(target_os = "linux")]
        if self == Self::Restart {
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
            #[cfg(target_os = "linux")]
            Self::Restart => "upd-restart",
        }
    }
}

pub(crate) enum Event {
    State(Stage),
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
    pub candidate: String,
    driver: Option<native::Driver>,
    #[cfg(target_os = "linux")]
    sender: mpsc::Sender<Event>,
    #[cfg(target_os = "linux")]
    restarting: bool,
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
#[cfg(target_os = "linux")]
pub(crate) fn linux_action(cx: &mut App) {
    let c = cx.global_mut::<Client>();
    match c.stage {
        Stage::Available => {
            c.stage = Stage::Downloading;
            native::download(c.sender.clone(), c.candidate.clone());
        }
        Stage::Downloaded => c.stage = Stage::Waiting,
        Stage::Restart => {
            c.restarting = true;
            c.stage = Stage::Waiting;
        }
        Stage::Manual | Stage::Failed => {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(native::MANUAL.into()))
        }
        _ => return,
    }
    cx.refresh_windows();
}
fn handle(event: Event, cx: &mut App) {
    let c = cx.global_mut::<Client>();
    #[cfg(target_os = "macos")]
    let Event::State(stage) = event;
    #[cfg(not(target_os = "macos"))]
    let stage = match event {
        Event::State(state) => state,
        #[cfg(windows)]
        Event::Shutdown => {
            if c.gate.installing {
                cx.quit()
            }
            return;
        }
        #[cfg(target_os = "linux")]
        Event::Candidate(version) => {
            c.candidate = version;
            Stage::Available
        }
    };
    if matches!(stage, Stage::Failed | Stage::Idle | Stage::Current) {
        c.gate.installing = false;
    }
    #[cfg(target_os = "linux")]
    if matches!(stage, Stage::Restart | Stage::Manual) {
        c.gate.installing = false;
    }
    if let Some(dir) = option_env!("RD_UPDATER_TEST_PROFILE") {
        let _ = std::fs::write(std::path::Path::new(dir).join("phase"), stage.label());
    }
    c.stage = stage;
    cx.refresh_windows();
}
fn tick(cx: &mut App) {
    let c = cx.global::<Client>();
    if c.stage == Stage::Waiting {
        let queued = auto::outstanding(cx);
        if !cx.global_mut::<Client>().gate.reserve(queued) {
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
        #[cfg(target_os = "linux")]
        if c.restarting {
            c.restarting = false;
            if saved {
                cx.set_restart_path("/opt/readydrop/readydrop".into());
                cx.restart();
            }
            return;
        }
        if let Some(d) = &c.driver {
            d.apply(saved, &c.candidate)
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
        driver,
        candidate: String::new(),
        next: Instant::now(),
        #[cfg(target_os = "linux")]
        sender: tx,
        #[cfg(target_os = "linux")]
        restarting: false,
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
    #[cfg(windows)]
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
            handle(Event::State(Stage::Waiting), cx);
            tick(cx);
            assert_eq!(cx.global::<Client>().stage, Stage::Waiting);
            assert!(!installing(cx));
            drop(held);
            std::fs::create_dir(&file).unwrap();
            tick(cx);
            assert_eq!(cx.global::<Client>().stage, Stage::Failed);
            assert!(work(cx).is_some());
            std::fs::remove_dir(&file).unwrap();
            handle(Event::State(Stage::Waiting), cx);
            tick(cx);
            assert_eq!(cx.global::<Client>().stage, Stage::Installing);
            assert!(file.is_file());
            assert!(work(cx).is_none());
            handle(Event::State(Stage::Failed), cx);
            assert!(work(cx).is_some());
        });
    }
}
