use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(PartialEq)]
struct Stamp {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
    #[cfg(unix)]
    change: (u64, i64, i64),
    digest: String,
}

fn stamp(path: &Path, digest: &str, executable: bool) -> Option<Stamp> {
    let m = fs::symlink_metadata(path).ok()?;
    if !m.is_file() || m.len() == 0 {
        return None;
    }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    #[cfg(unix)]
    if executable && m.mode() & 0o111 == 0 {
        return None;
    }
    #[cfg(not(unix))]
    let _ = executable;
    Some(Stamp {
        path: path.into(),
        size: m.len(),
        modified: m.modified().ok()?,
        #[cfg(unix)]
        change: (m.ino(), m.ctime(), m.ctime_nsec()),
        digest: digest.into(),
    })
}

pub(crate) fn matches_hash(bytes: &[u8], hex: &str) -> bool {
    hex.len() == 2 * bytes.len()
        && bytes
            .iter()
            .zip(hex.as_bytes().as_chunks::<2>().0)
            .all(|(byte, h)| u8::from_str_radix(&String::from_utf8_lossy(h), 16) == Ok(*byte))
}

pub(crate) fn matches_digest(path: &Path, digest: &str, executable: bool) -> bool {
    // Without inode and change time, a same-size rewrite can reuse the entire stamp.
    #[cfg(unix)]
    static CHECKS: std::sync::Mutex<Vec<(Stamp, bool)>> = std::sync::Mutex::new(Vec::new());
    let Some(key) = stamp(path, digest, executable) else {
        return false;
    };
    #[cfg(unix)]
    if let Some((_, valid)) = CHECKS.lock().unwrap().iter().find(|(s, _)| *s == key) {
        return *valid;
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut sha = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => sha.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    let valid = matches_hash(&sha.finalize(), digest);
    if stamp(path, digest, executable).as_ref() != Some(&key) {
        return false;
    }
    #[cfg(unix)]
    {
        let mut cache = CHECKS.lock().unwrap();
        cache.retain(|(entry, _)| entry.path != path);
        if cache.len() >= 32 {
            cache.remove(0);
        }
        cache.push((key, valid));
    }
    valid
}

pub(crate) fn checked(dir: &Path, files: &[(&str, bool)]) -> bool {
    let Some(parent) = dir.parent() else {
        return false;
    };
    let Some(folder) = dir.file_name().and_then(|v| v.to_str()) else {
        return false;
    };
    let installed = parent.join("runtime.json");
    // Only development builds may use prepare-ocr's pre-signing manifest.
    #[cfg(test)]
    let dev = !super::installed_test();
    #[cfg(not(test))]
    let dev = cfg!(debug_assertions);
    let local = dev && matches!(installed.try_exists(), Ok(false));
    let manifest = if local {
        dir.join("manifest.json")
    } else {
        installed
    };
    let Some(data) = fs::read(manifest)
        .ok()
        .and_then(|v| serde_json::from_slice::<serde_json::Value>(&v).ok())
    else {
        return false;
    };
    let (os, arch) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => ("darwin", "arm64"),
        ("windows", "x86_64") => ("win32", "AMD64"),
        ("linux", arch @ ("x86_64" | "aarch64")) => ("linux", arch),
        _ => return false,
    };
    if !local
        && (data["os"] != os
            || data["arch"] != arch
            || data["version"] != env!("CARGO_PKG_VERSION"))
    {
        return false;
    }
    files.iter().all(|&(name, exe)| {
        let hash = if local {
            data.as_array()
                .and_then(|items| items.iter().find(|f| f["name"] == name))
                .and_then(|item| item["sha256"].as_str())
        } else {
            data["files"][format!("{folder}/{name}")].as_str()
        };
        hash.is_some_and(|sha| matches_digest(&dir.join(name), sha, exe))
    })
}

#[test]
fn runtime_rejects_wrong_target_bad_assets_and_missing_entries() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("ocr-runtime");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("helper");
    fs::write(&path, b"abc").unwrap();
    let record = d.path().join("runtime.json");
    let (os, arch) = if cfg!(windows) {
        ("win32", "AMD64")
    } else if cfg!(target_os = "macos") {
        ("darwin", "arm64")
    } else {
        ("linux", std::env::consts::ARCH)
    };
    let mut manifest = serde_json::json!({"os":os,"arch":arch,"version":env!("CARGO_PKG_VERSION"),"files":{"ocr-runtime/helper":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}});
    let valid = || checked(&dir, &[("helper", false)]);
    fs::write(&record, manifest.to_string()).unwrap();
    assert!(valid());
    let modified = path.metadata().unwrap().modified().unwrap();
    for (bytes, expected) in [(b"abd", false), (b"abc", true)] {
        fs::write(&path, bytes).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        assert_eq!(path.metadata().unwrap().modified().unwrap(), modified);
        assert_eq!(valid(), expected);
    }
    assert!(!checked(&dir, &[("other", false)]));
    fs::remove_file(&path).unwrap();
    assert!(!valid());
    fs::write(&path, b"abd").unwrap();
    assert!(!valid());
    fs::write(&path, b"abc").unwrap();
    assert!(valid());
    #[cfg(unix)]
    assert!(!checked(&dir, &[("helper", true)]));
    if cfg!(target_os = "linux") {
        manifest["arch"] = if arch == "aarch64" {
            "x86_64"
        } else {
            "aarch64"
        }
        .into();
        fs::write(&record, manifest.to_string()).unwrap();
        assert!(!valid());
    }
    manifest["arch"] = "wrong".into();
    fs::write(&record, manifest.to_string()).unwrap();
    assert!(!valid());
    fs::write(&record, b"{").unwrap();
    assert!(!valid());
}
