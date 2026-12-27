use crate::platform::each_property_request;
use std::path::PathBuf;
pub(crate) fn open(paths: &[PathBuf]) -> Result<(), String> {
    use gtk::{
        gio,
        glib::{self, variant::ToVariant},
    };
    const SERVICE: &str = "org.freedesktop.FileManager1";
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .map_err(|e| e.to_string())?;
    each_property_request(paths, |path| {
        let Ok(uri) = glib::filename_to_uri(path, None) else {
            return false;
        };
        // One URI per call requests individual properties instead of a combined summary.
        bus.call_sync(
            Some(SERVICE),
            "/org/freedesktop/FileManager1",
            SERVICE,
            "ShowItemProperties",
            Some(&(vec![uri.as_str()], "").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            5000,
            gio::Cancellable::NONE,
        )
        .is_ok()
    })
}
