#[cfg(any(test, windows))]
mod permission;
#[cfg(any(target_os = "linux", all(test, unix)))]
mod query;
use crate::updates::{Event, Release, Stage};
use std::sync::mpsc::Sender;
#[cfg(target_os = "linux")]
mod apt;
#[cfg(target_os = "linux")]
pub(crate) use apt::*;

#[cfg(not(target_os = "linux"))]
mod desktop {
    use super::*;
    use libloading::Library;
    use std::sync::OnceLock;
    static SINK: OnceLock<Sender<Event>> = OnceLock::new();
    pub(crate) struct Driver {
        library: Option<&'static Library>,
    }
    fn post(event: Event) {
        if let Some(tx) = SINK.get() {
            let _ = tx.send(event);
        }
    }
    #[cfg(target_os = "macos")]
    extern "C" fn notify(code: i32, id: usize) {
        post(sparkle_event(code, id));
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn sparkle_event(code: i32, id: usize) -> Event {
        let stage = match code {
            0 => Stage::Idle,
            1 => Stage::Checking,
            2 => Stage::Current,
            3 => Stage::Available,
            4 => Stage::Downloading,
            5 if id != 0 => return Event::Permit(id),
            _ => Stage::Failed,
        };
        if id != 0 && matches!(stage, Stage::Idle | Stage::Failed) {
            Event::Transfer(id, stage)
        } else {
            Event::State(stage)
        }
    }
    // Both libraries retain callbacks (and Sparkle registers ObjC classes).
    // Only load the named library from the application, once per process.
    impl Driver {
        pub(crate) fn new(release: Option<&Release>, tx: Sender<Event>) -> Option<Self> {
            #[cfg(windows)]
            if win::packaged() {
                return Some(Self { library: None });
            }
            let release = release?;
            let root = crate::platform::resources::root()?;
            #[cfg(target_os = "macos")]
            let file = root.parent()?.join("Frameworks/ReadyDropUpdates.dylib");
            #[cfg(windows)]
            let file = root.join("WinSparkle.dll");
            if !file.is_absolute() {
                return None;
            }
            SINK.set(tx).ok()?;
            // SAFETY: exports and C signatures are pinned by the package build.
            let lib = Box::leak(Box::new(unsafe { Library::new(file) }.ok()?));
            #[cfg(target_os = "macos")]
            {
                let _ = release;
                let start = unsafe {
                    lib.get::<extern "C" fn(extern "C" fn(i32, usize)) -> bool>(b"rd_start_v2")
                }
                .ok()?;
                unsafe { lib.get::<extern "C" fn(bool, usize)>(b"rd_resume_v2") }.ok()?;
                unsafe { lib.get::<extern "C" fn()>(b"rd_close_v2") }.ok()?;
                if !start(notify) {
                    return None;
                }
            }
            #[cfg(windows)]
            win::start(lib, release)?;
            Some(Self { library: Some(lib) })
        }
        pub(crate) fn close(&self) {
            if let Some(lib) = self.library {
                #[cfg(windows)]
                win::cleanup(lib);
                #[cfg(target_os = "macos")]
                if let Ok(close) = unsafe { lib.get::<extern "C" fn()>(b"rd_close_v2") } {
                    close();
                }
            }
        }
        pub(crate) fn initial(&self) -> Stage {
            #[cfg(windows)]
            if self.library.is_none() {
                return Stage::Store;
            }
            Stage::Idle
        }
        pub(crate) fn check(&self, automatic: bool) -> Stage {
            #[cfg(windows)]
            {
                let Some(lib) = self.library else {
                    return Stage::Store;
                };
                win::check(lib, automatic)
            }
            #[cfg(target_os = "macos")]
            {
                let Some(lib) = self.library else {
                    return Stage::Unavailable;
                };
                if let Ok(check) = unsafe { lib.get::<extern "C" fn(bool) -> bool>(b"rd_check") }
                    && check(automatic)
                {
                    Stage::Checking
                } else {
                    Stage::Failed
                }
            }
        }
        pub(crate) fn apply(&self, allowed: bool, _candidate: &str, request: usize) {
            #[cfg(target_os = "macos")]
            if let Some(lib) = self.library
                && let Ok(resume) =
                    unsafe { lib.get::<extern "C" fn(bool, usize)>(b"rd_resume_v2") }
            {
                resume(allowed, request)
            }
            #[cfg(windows)]
            win::resume(allowed, request)
        }
    }

    #[cfg(windows)]
    mod win {
        use super::super::permission::Permissions;
        use super::*;
        use std::{
            ffi::{CString, c_char},
            sync::Mutex,
        };
        static PERMIT: Mutex<Permissions> = Mutex::new(Permissions::new());
        pub(super) fn cleanup(lib: &Library) {
            if let Ok(mut queue) = PERMIT.lock() {
                queue.close();
            }
            if let Ok(close) = unsafe { lib.get::<extern "C" fn()>(b"win_sparkle_cleanup") } {
                close();
            }
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentPackageFullName(size: *mut u32, name: *mut u16) -> i32;
        }
        pub(super) fn packaged() -> bool {
            // APPMODEL_ERROR_NO_PACKAGE. Fail closed on ambiguous identity.
            unsafe { GetCurrentPackageFullName(&mut 0, std::ptr::null_mut()) != 15700 }
        }
        extern "C" fn can_shutdown() -> i32 {
            i32::from(
                SINK.get()
                    .is_some_and(|sink| Permissions::ask(&PERMIT, sink)),
            )
        }
        pub(super) fn resume(allowed: bool, request: usize) {
            if let Ok(mut queue) = PERMIT.lock() {
                queue.answer(request, allowed);
            }
        }
        extern "C" fn shutdown() {
            post(Event::Shutdown);
        }
        extern "C" fn found() {
            post(Event::State(Stage::Available));
        }
        extern "C" fn current() {
            post(Event::State(Stage::Current));
        }
        extern "C" fn cancel() {
            post(Event::State(Stage::Idle));
        }
        extern "C" fn failed() {
            post(Event::State(Stage::Failed));
        }
        fn wide(s: &str) -> Vec<u16> {
            s.encode_utf16().chain([0]).collect()
        }
        pub(super) fn start(lib: &Library, release: &Release) -> Option<()> {
            macro_rules! api {
                ($name:literal,$ty:ty) => {
                    unsafe { lib.get::<$ty>(concat!("win_sparkle_", $name).as_bytes()) }.ok()?
                };
            }
            let url = CString::new(release.feed.as_str()).ok()?;
            let key = CString::new(release.key.as_str()).ok()?;
            if api!("set_eddsa_public_key", extern "C" fn(*const c_char) -> i32)(key.as_ptr()) == 0
            {
                return None;
            }
            api!("set_appcast_url", extern "C" fn(*const c_char))(url.as_ptr());
            api!(
                "set_app_details",
                extern "C" fn(*const u16, *const u16, *const u16)
            )(
                wide("madebydaniz").as_ptr(),
                wide("ReadyDrop").as_ptr(),
                wide(env!("CARGO_PKG_VERSION")).as_ptr(),
            );
            api!("set_app_build_version", extern "C" fn(*const u16))(
                wide(&release.build.to_string()).as_ptr(),
            );
            api!("set_automatic_check_for_updates", extern "C" fn(i32))(0);
            type Callback = extern "C" fn(extern "C" fn());
            api!(
                "set_can_shutdown_callback",
                extern "C" fn(extern "C" fn() -> i32)
            )(can_shutdown);
            api!("set_shutdown_request_callback", Callback)(shutdown);
            api!("set_error_callback", Callback)(failed);
            api!("set_did_find_update_callback", Callback)(found);
            api!("set_did_not_find_update_callback", Callback)(current);
            api!("set_update_cancelled_callback", Callback)(cancel);
            api!("set_update_skipped_callback", Callback)(cancel);
            api!("set_update_postponed_callback", Callback)(cancel);
            api!("set_update_dismissed_callback", Callback)(cancel);
            api!("init", extern "C" fn())();
            Some(())
        }
        pub(super) fn check(lib: &Library, automatic: bool) -> Stage {
            let name: &[u8] = if automatic {
                b"win_sparkle_check_update_without_ui"
            } else if option_env!("RD_UPDATER_TEST_PROFILE").is_some()
                && std::env::args_os().any(|arg| arg == "--qa-update")
            {
                b"win_sparkle_check_update_with_ui_and_install"
            } else {
                b"win_sparkle_check_update_with_ui"
            };
            match unsafe { lib.get::<extern "C" fn()>(name) } {
                Ok(check) => {
                    check();
                    Stage::Checking
                }
                Err(_) => Stage::Unavailable,
            }
        }
    }
}
#[cfg(not(target_os = "linux"))]
pub(crate) use desktop::Driver;

#[cfg(all(test, target_os = "macos"))]
pub(crate) use desktop::sparkle_event;
