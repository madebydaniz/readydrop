use ::windows::{
    ApplicationModel::Package,
    Win32::{
        Globalization::{GetLocaleInfoEx, LOCALE_SENGLISHLANGUAGENAME},
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    },
    core::{HSTRING, Interface},
};

use std::time::{Duration, Instant};
use windows_future::{AsyncStatus, IAsyncInfo};

#[allow(
    non_snake_case,
    non_camel_case_types,
    non_upper_case_globals,
    dead_code,
    clippy::all
)]
mod ai {
    include!(concat!(env!("OUT_DIR"), "/windows_ai.rs"));
}

pub fn generate(names: &str, locale: &str, instructions: fn(&str) -> String) -> Option<String> {
    // All WinRT objects must be dropped on the worker before balancing RoInitialize.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
    let result = generate_in_apartment(names, locale, instructions);
    unsafe { RoUninitialize() };
    result
}

fn generate_in_apartment(
    names: &str,
    locale: &str,
    instructions: fn(&str) -> String,
) -> Option<String> {
    Package::Current().ok()?;
    if ai::LanguageModel::GetReadyState().ok()? != ai::AIFeatureReadyState::Ready {
        return None;
    }
    let mut buffer = [0; 128];
    let len = unsafe {
        GetLocaleInfoEx(
            &HSTRING::from(locale),
            LOCALE_SENGLISHLANGUAGENAME,
            Some(&mut buffer),
        )
    };
    if len <= 1 {
        return None;
    }
    let language = String::from_utf16(&buffer[..len as usize - 1]).ok()?;
    let prompt = format!("{}\n{names}", instructions(&language));
    let deadline = Instant::now() + Duration::from_secs(6);
    let load = ai::LanguageModel::CreateAsync().ok()?;
    wait_for(&load, deadline)?;
    let model = load.GetResults().ok()?;
    let result = model
        .GenerateResponseAsync(&HSTRING::from(prompt))
        .ok()
        .and_then(|op| {
            wait_for(&op, deadline)?;
            op.GetResults().ok()
        });
    let _ = model.Close();
    let result = result?;
    if result.Status().ok()? != ai::LanguageModelResponseStatus::Complete {
        return None;
    }
    Some(result.Text().ok()?.to_string())
}

// A stalled OS request must not keep a background worker indefinitely.
fn wait_for(operation: &impl Interface, deadline: Instant) -> Option<()> {
    let info = operation.cast::<IAsyncInfo>().ok()?;
    while info.Status().ok()? == AsyncStatus::Started {
        if Instant::now() >= deadline {
            let _ = info.Cancel();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Some(())
}
