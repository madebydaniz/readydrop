use std::path::{Path, PathBuf};

fn beside(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    if cfg!(target_os = "macos") && dir.ends_with("Contents/MacOS") {
        return Some(dir.parent()?.join("Resources"));
    }
    Some(dir.to_owned())
}

pub(crate) fn root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    #[cfg(test)]
    if !installed_test() {
        return Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug"));
    }
    beside(&exe)
}

#[cfg(test)]
pub(crate) fn installed_test() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.file_stem() == Some("rd-package-check".as_ref()))
}

mod integrity;
pub(crate) use integrity::{checked, matches_digest, matches_hash};

pub(crate) fn notices() -> Option<String> {
    let file = root()?.join("THIRD_PARTY_NOTICES.txt");
    if !file.is_file() {
        return None;
    }
    url::Url::from_file_path(file).ok().map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resources_follow_the_executable_after_relocation() {
        let home = tempfile::tempdir().unwrap();
        let base = home.path().join("Ready Drop – آزمایش");
        let (exe, root) = if cfg!(target_os = "macos") {
            (
                base.join("Contents/MacOS/readydrop"),
                base.join("Contents/Resources"),
            )
        } else {
            (base.join("readydrop"), base)
        };
        assert_eq!(beside(&exe), Some(root));
    }
}
