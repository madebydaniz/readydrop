use std::{collections::BTreeMap, path::Path, sync::Arc};

use gpui::{Image, ImageFormat};
use objc2::AnyThread;
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace,
};
use objc2_foundation::{NSBundle, NSDictionary, NSPoint, NSRect, NSSize, NSString};

pub struct Application {
    pub id: String,
    pub name: String,
    pub icon: Option<Arc<Image>>,
}

fn icon(id: &str) -> Option<Arc<Image>> {
    let workspace = NSWorkspace::sharedWorkspace();
    let path = workspace
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?
        .path()?;
    let image = workspace.iconForFile(&path);
    // Request just the list icon. TIFFRepresentation encodes every resolution.
    let mut bounds = NSRect::new(NSPoint::default(), NSSize::new(16., 16.));
    let icon = unsafe { image.CGImageForProposedRect_context_hints(&mut bounds, None, None) }?;
    let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &icon);
    // PNG needs no format-specific properties.
    let png = unsafe {
        bitmap
            .representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())?
    };
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec())))
}

pub fn choices(apps: BTreeMap<String, String>) -> Vec<Application> {
    objc2::rc::autoreleasepool(|_| running_apps(apps))
}
fn running_apps(mut apps: BTreeMap<String, String>) -> Vec<Application> {
    for app in NSWorkspace::sharedWorkspace().runningApplications().iter() {
        if app.activationPolicy() == NSApplicationActivationPolicy::Regular
            && let (Some(id), Some(name)) = (app.bundleIdentifier(), app.localizedName())
        {
            apps.insert(id.to_string(), name.to_string());
        }
    }
    let mut rows: Vec<_> = apps
        .into_iter()
        .map(|(id, name)| Application {
            icon: icon(&id),
            id,
            name,
        })
        .collect();
    rows.sort_by_cached_key(|row| row.name.to_lowercase());
    rows
}

pub fn bundle(path: &Path) -> Option<(String, String)> {
    if path.extension()? != "app" {
        return None;
    }
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(path.to_str()?))?;
    Some((
        bundle.bundleIdentifier()?.to_string(),
        path.file_stem()?.to_string_lossy().into_owned(),
    ))
}
