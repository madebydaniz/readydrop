//! Only for read-only inspection. PackageKit transactions own their lifetime.
use std::{
    io::{self, Read, Seek},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

pub(super) fn query(command: &mut Command, limit: Duration) -> io::Result<Output> {
    // A pipe can fill before exit or stay open in a descendant.
    let mut file = tempfile::tempfile()?;
    let mut child = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(file.try_clone()?)
        .spawn()?;
    let start = Instant::now();
    loop {
        let error = match child.try_wait() {
            Ok(Some(status)) => {
                file.rewind()?;
                let mut stdout = Vec::new();
                const MAX: u64 = 1024 * 1024;
                file.take(MAX + 1).read_to_end(&mut stdout)?;
                if stdout.len() as u64 > MAX {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                return Ok(Output {
                    status,
                    stdout,
                    stderr: Vec::new(),
                });
            }
            Ok(None) if start.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            Ok(None) => io::ErrorKind::TimedOut.into(),
            Err(error) => error,
        };
        let _ = child.kill();
        child.wait()?;
        return Err(error);
    }
}

#[cfg(test)]
#[test]
fn stalled_query_is_reaped_without_poisoning_the_next_check() {
    let dir = tempfile::tempdir().unwrap();
    let pid = dir.path().join("pid");
    let err = query(
        Command::new("/bin/sh")
            .arg("-c")
            .arg("echo $$ > \"$1\"; exec /bin/sleep 120")
            .arg("probe")
            .arg(&pid),
        Duration::from_secs(1),
    )
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    let id = std::fs::read_to_string(pid).unwrap();
    assert!(
        !Command::new("/bin/kill")
            .arg("-0")
            .arg(id.trim())
            .output()
            .unwrap()
            .status
            .success()
    );
    let out = query(
        Command::new("/bin/echo").arg("retry"),
        Duration::from_secs(5),
    )
    .unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"retry\n");
}
