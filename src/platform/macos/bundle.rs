use objc2_foundation::{NSBundle, NSString, NSUserDefaults, ns_string};
pub(crate) fn legacy_id(existing: bool) -> Option<String> {
    if !existing || std::env::var_os("CFFIXED_USER_HOME").is_some() {
        return None;
    }
    NSUserDefaults::standardUserDefaults()
        .stringForKey(ns_string!("ReadyDropInstanceID"))
        .map(|id| id.to_string())
}

pub(crate) fn appearance(theme: crate::ui::theme::Theme) {
    use crate::ui::theme::Theme;
    use objc2_app_kit::{
        NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    };
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    let appearance = match theme {
        Theme::System => None,
        Theme::Light => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }),
        Theme::Dark => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }),
    };
    NSApplication::sharedApplication(mtm).setAppearance(appearance.as_deref());
}

pub(crate) fn build_number() -> Option<String> {
    let build = NSBundle::mainBundle().objectForInfoDictionaryKey(ns_string!("CFBundleVersion"));
    build
        .as_deref()?
        .downcast_ref::<NSString>()
        .map(|b| b.to_string())
}
