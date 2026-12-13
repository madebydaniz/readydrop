use ::windows::{
    ApplicationModel::Package,
    Win32::{
        Globalization::{GetLocaleInfoEx, LOCALE_SENGLISHLANGUAGENAME},
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    },
    core::HSTRING,
};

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

pub fn generate(names: &str, locale: &str) -> Option<String> {
    // All WinRT objects must be dropped on the worker before balancing RoInitialize.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
    let result = generate_in_apartment(names, locale);
    unsafe { RoUninitialize() };
    result
}

fn generate_in_apartment(names: &str, locale: &str) -> Option<String> {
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
    let prompt = format!("{}\n{names}", super::instructions(&language));
    let model = ai::LanguageModel::CreateAsync().ok()?.join().ok()?;
    let response = model
        .GenerateResponseAsync(&HSTRING::from(prompt))
        .and_then(|op| op.join());
    let _ = model.Close();
    let result = response.ok()?;
    if result.Status().ok()? != ai::LanguageModelResponseStatus::Complete {
        return None;
    }
    Some(result.Text().ok()?.to_string())
}
