use super::query::query;
use super::*;
const QUERY_LIMIT: std::time::Duration = std::time::Duration::from_secs(15);
use std::process::{Command, Stdio};
pub(crate) const MANUAL: &str =
    "sudo apt-get update && sudo apt-get install --only-upgrade readydrop";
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
    std::path::Path::new("/usr/bin/pkcon").is_file()
        && query(
            Command::new("/usr/bin/pkcon").arg("backend-details"),
            QUERY_LIMIT,
        )
        .is_ok_and(|o| o.status.success())
}
fn candidate() -> Option<String> {
    let out = query(
        Command::new("/usr/bin/apt-cache")
            .env("LC_ALL", "C")
            .args(["policy", "readydrop"]),
        QUERY_LIMIT,
    )
    .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    policy(&text)
}
fn policy(text: &str) -> Option<String> {
    // An installed DEB alone also has a Candidate entry in the dpkg status file.
    if !text
        .lines()
        .any(|line| line.trim_end().ends_with(" Packages"))
    {
        return None;
    }
    let field = |key: &str| text.lines().find_map(|s| s.trim().strip_prefix(key));
    let installed = field("Installed: ")?;
    let next = field("Candidate: ")?;
    if installed == "(none)" || next == "(none)" {
        return None;
    }
    let status = query(
        Command::new("/usr/bin/dpkg").args(["--compare-versions", next, "gt", installed]),
        QUERY_LIMIT,
    )
    .ok()?
    .status;
    comparison(next, status.code())
}
fn comparison(next: &str, code: Option<i32>) -> Option<String> {
    match code {
        Some(0) => Some(next.into()),
        Some(1) => Some(String::new()),
        _ => None,
    }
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
    pub(crate) fn apply(&self, allowed: bool, candidate: &str, request: usize) {
        if allowed {
            transfer(self.0.clone(), candidate.into(), false, request)
        }
    }
}

pub(crate) fn download(tx: Sender<Event>, version: String, request: usize) {
    transfer(tx, version, true, request)
}
fn update_args(download: bool) -> &'static [&'static str] {
    if download {
        &["--noninteractive", "--only-download", "update", "readydrop"]
    } else {
        // pkcon -y also suppresses the desktop PolicyKit challenge on Ubuntu.
        &["update", "readydrop"]
    }
}

fn transfer(tx: Sender<Event>, version: String, download: bool, request: usize) {
    std::thread::spawn(move || {
        let result = if !packagekit() {
            Stage::Manual
        } else if version.is_empty() || candidate().as_ref() != Some(&version) {
            Stage::Failed
        } else if download {
            if pk(update_args(true)) {
                Stage::Downloaded
            } else {
                Stage::Failed
            }
        } else if pk(update_args(false))
            && query(
                Command::new("/usr/bin/dpkg-query").args([
                    "--show",
                    "--showformat=${Version}",
                    "readydrop",
                ]),
                QUERY_LIMIT,
            )
            .is_ok_and(|o| o.status.success() && o.stdout == version.as_bytes())
        {
            Stage::Restart
        } else {
            Stage::Failed
        };
        let _ = tx.send(Event::Transfer(request, result));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a disposable Ubuntu installation and an enrolled QA repository"]
    fn installed_apt_check() {
        let expected = std::env::var("RD_EXPECT_APT").unwrap();
        assert_eq!(candidate().as_deref(), Some(expected.as_str()));
        let (tx, rx) = std::sync::mpsc::channel();
        assert_eq!(Driver(tx).check(true), Stage::Checking);
        match rx.recv_timeout(QUERY_LIMIT * 3).unwrap() {
            Event::Candidate(v) if !expected.is_empty() => assert_eq!(v, expected),
            Event::State(Stage::Current) if expected.is_empty() => {}
            _ => panic!("PackageKit update check disagrees with expected APT state"),
        }
    }

    #[test]
    fn only_a_confirmed_install_may_request_desktop_authorization() {
        let download = update_args(true);
        assert!(download.contains(&"--only-download") && download.contains(&"--noninteractive"));
        assert_eq!(update_args(false), ["update", "readydrop"]);
        let (tx, rx) = std::sync::mpsc::channel();
        Driver(tx).apply(false, "0.1.0-203", 1);
        assert!(matches!(
            rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn failed_or_interrupted_comparison_cannot_mean_current() {
        let next = "0.1.0-203";
        assert_eq!(comparison(next, Some(0)).as_deref(), Some(next));
        assert_eq!(comparison(next, Some(1)).as_deref(), Some(""));
        assert_eq!(comparison(next, Some(2)), None);
        assert_eq!(comparison(next, None), None);
    }

    #[test]
    fn local_deb_needs_a_repository_and_restart_survives_another_check() {
        let local = "readydrop:\n  Installed: 0.1.0-202\n  Candidate: 0.1.0-202\n  Version table:\n *** 0.1.0-202 100\n        100 /var/lib/dpkg/status\n";
        let repo = "        500 https://example.org/apt ./ Packages\n";
        assert_eq!(policy(local), None);
        let current = format!("{local}{repo}");
        assert_eq!(policy(&current).as_deref(), Some(""));
        let newer = current.replace("Candidate: 0.1.0-202", "Candidate: 0.1.0-203");
        assert_eq!(policy(&newer).as_deref(), Some("0.1.0-203"));
        assert!(!Stage::Restart.can_check());
        assert!(Stage::Failed.can_check());
    }
}
