use std::path::PathBuf;
pub(crate) fn open(paths: &[PathBuf]) -> Result<(), String> {
    // Pass paths as arguments, never as AppleScript source.
    let output = std::process::Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(
            r#"on run paths
    set failedPaths to {}
    tell application id "com.apple.finder"
        activate
        repeat with p in paths
            try
                set theItem to POSIX file (contents of p) as alias
                open information window of theItem
            on error messageText number code
                if code is -1743 then error messageText number code
                set end of failedPaths to (contents of p)
            end try
        end repeat
    end tell
    if failedPaths is not {} then
        set AppleScript's text item delimiters to linefeed
        error (failedPaths as text)
    end if
end run"#,
        )
        .args(paths)
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}
