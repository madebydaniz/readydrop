use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSBundle, NSError};

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

fn service() -> Option<Retained<AnyObject>> {
    if !objc2::available!(macos = 13.0)
        || !NSBundle::mainBundle()
            .bundlePath()
            .to_string()
            .ends_with(".app")
    {
        return None;
    }
    // SMAppService.mainAppService is a class property on macOS 13 and later.
    Some(unsafe { msg_send![class!(SMAppService), mainAppService] })
}

pub fn enabled() -> Option<bool> {
    let service = service()?;
    // SMAppServiceStatus is an NSInteger. Only Enabled is an active login item.
    let status: isize = unsafe { msg_send![&*service, status] };
    Some(status == 1)
}

pub fn set(enabled: bool) -> Result<(), String> {
    let Some(service) = service() else {
        return Ok(());
    };
    // These synchronous selectors take an NSError** and return BOOL.
    unsafe {
        let status: isize = msg_send![&*service, status];
        let result: Result<(), Retained<NSError>> = match (enabled, status) {
            (true, 2) => Ok(()),
            (true, _) => msg_send![&*service, registerAndReturnError: _],
            (false, _) => msg_send![&*service, unregisterAndReturnError: _],
        };
        result.map_err(|e| e.localizedDescription().to_string())?;
        let status: isize = msg_send![&*service, status];
        if enabled && status == 2 {
            let _: () = msg_send![class!(SMAppService), openSystemSettingsLoginItems];
        }
    }
    Ok(())
}
