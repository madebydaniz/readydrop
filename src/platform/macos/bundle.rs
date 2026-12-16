use objc2_foundation::{NSBundle, NSString, NSUserDefaults, ns_string};
use uuid::Uuid;
pub(crate) fn instance_id() -> String {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = ns_string!("ReadyDropInstanceID");
    if let Some(id) = defaults.stringForKey(key) {
        return id.to_string();
    }

    let id = Uuid::new_v4().simple().to_string()[..12].to_ascii_uppercase();
    // NSString is a property list value supported by NSUserDefaults.
    unsafe { defaults.setObject_forKey(Some(&NSString::from_str(&id)), key) };
    id
}

pub(crate) fn build_number() -> Option<String> {
    let build = NSBundle::mainBundle().objectForInfoDictionaryKey(ns_string!("CFBundleVersion"));
    build
        .as_deref()?
        .downcast_ref::<NSString>()
        .map(|b| b.to_string())
}
