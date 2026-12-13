use std::ffi::{CString, c_char};

unsafe extern "C" {
    fn readydrop_suggest_title(
        language: *const c_char,
        input: *const c_char,
        output: *mut u8,
        capacity: usize,
    ) -> usize;
}

pub fn generate(prompt: &str, locale: &str) -> Option<String> {
    let language = CString::new(locale).ok()?;
    let input = CString::new(prompt).ok()?;
    let mut output = [0; 128];
    // Swift copies both strings before launching the task and writes only before returning.
    let len = unsafe {
        readydrop_suggest_title(
            language.as_ptr(),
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
