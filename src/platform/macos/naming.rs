use objc2_foundation::{NSLocale, NSString};
use std::ffi::{CString, c_char};

unsafe extern "C" {
    fn readydrop_suggest_title(
        language: *const c_char,
        instructions: *const c_char,
        input: *const c_char,
        output: *mut u8,
        capacity: usize,
    ) -> usize;
}

pub fn generate(prompt: &str, locale: &str, instructions: fn(&str) -> String) -> Option<String> {
    let name = NSLocale::localeWithLocaleIdentifier(&NSString::from_str("en"))
        .localizedStringForLocaleIdentifier(&NSString::from_str(locale));
    let instructions = CString::new(instructions(&name.to_string())).ok()?;
    let language = CString::new(locale).ok()?;
    let input = CString::new(prompt).ok()?;
    let mut output = [0; 128];
    // Swift copies the strings before launching the task and writes only before returning.
    let len = unsafe {
        readydrop_suggest_title(
            language.as_ptr(),
            instructions.as_ptr(),
            input.as_ptr(),
            output.as_mut_ptr(),
            output.len(),
        )
    };
    std::str::from_utf8(output.get(..len)?)
        .ok()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}
