use crate::platform::each_property_request;
use std::path::PathBuf;
pub(crate) fn open(paths: &[PathBuf]) -> Result<(), String> {
    use windows::{
        Win32::{
            System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            UI::Shell::{SHOP_FILEPATH, SHObjectProperties},
        },
        core::{HSTRING, PCWSTR},
    };
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .map_err(|e| e.to_string())?;
    let result = each_property_request(paths, |path| {
        let name = HSTRING::from(path.as_os_str());
        unsafe { SHObjectProperties(None, SHOP_FILEPATH, &name, PCWSTR::null()) }.as_bool()
    });
    unsafe { CoUninitialize() };
    result
}
