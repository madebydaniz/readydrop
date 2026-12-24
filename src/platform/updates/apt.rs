use super::*;
use std::process::{Command, Stdio};
pub(crate) const MANUAL: &str = "sudo apt update && sudo apt install --only-upgrade readydrop";
pub(crate) struct Driver(Sender<Event>);

fn pk(args: &[&str]) -> bool {
    Command::new("/usr/bin/pkcon")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
fn packagekit() -> bool {
    std::path::Path::new("/usr/bin/pkcon").is_file() && pk(&["backend-details"])
}
fn candidate() -> Option<String> {
    let out = Command::new("/usr/bin/apt-cache")
        .env("LC_ALL", "C")
        .args(["policy", "readydrop:amd64"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let field = |key: &str| text.lines().find_map(|s| s.trim().strip_prefix(key));
    let installed = field("Installed: ")?;
    let next = field("Candidate: ")?;
    if installed == "(none)" || next == "(none)" {
        return None;
    }
    Some(
        if Command::new("/usr/bin/dpkg")
            .args(["--compare-versions", next, "gt", installed])
            .status()
            .ok()?
            .success()
        {
            next.into()
        } else {
            String::new()
        },
    )
}
impl Driver {
    pub(crate) fn new(release: Option<&Release>, tx: Sender<Event>) -> Option<Self> {
        release.map(|_| Self(tx))
    }
    pub(crate) fn initial(&self) -> Stage {
        Stage::Idle
    }
    pub(crate) fn check(&self, automatic: bool) -> Stage {
        let tx = self.0.clone();
        std::thread::spawn(move || {
            let available = packagekit();
            let state = if !available {
                Stage::Manual
            } else if !automatic && !pk(&["--noninteractive", "refresh", "force"]) {
                Stage::Failed
            } else {
                match candidate() {
                    None => Stage::Manual,
                    Some(v) if v.is_empty() => Stage::Current,
                    Some(v) => {
                        let _ = tx.send(Event::Candidate(v));
                        return;
                    }
                }
            };
            let _ = tx.send(Event::State(state));
        });
        Stage::Checking
    }
    pub(crate) fn apply(&self, allowed: bool, candidate: &str) {
        if allowed {
            transfer(self.0.clone(), candidate.into(), false)
        }
    }
}

pub(crate) fn download(tx: Sender<Event>, version: String) {
    transfer(tx, version, true)
}
fn transfer(tx: Sender<Event>, version: String, download: bool) {
    std::thread::spawn(move || {
        let result = if !packagekit() {
            Stage::Manual
        } else if version.is_empty() || candidate().as_ref() != Some(&version) {
            Stage::Failed
        } else if download {
            if pk(&["--noninteractive", "--only-download", "update", "readydrop"]) {
                Stage::Downloaded
            } else {
                Stage::Failed
            }
        } else if pk(&["--noninteractive", "update", "readydrop"])
            && Command::new("/usr/bin/dpkg-query")
                .args(["--show", "--showformat=${Version}", "readydrop"])
                .output()
                .is_ok_and(|o| o.status.success() && o.stdout == version.as_bytes())
        {
            Stage::Restart
        } else {
            Stage::Failed
        };
        let _ = tx.send(Event::State(result));
    });
}
