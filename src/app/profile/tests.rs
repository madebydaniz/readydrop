use super::*;
use crate::{app::first_entry, onboarding::Entry};
use tempfile::{TempDir, tempdir};

fn legacy() -> TempDir {
    let dir = tempdir().unwrap();
    let stores: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(include_str!("../../../tests/profile/legacy.json")).unwrap();
    for (name, value) in stores {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
    }
    fs::write(dir.path().join("installation-id"), "01JABC4567\n").unwrap();
    fs::create_dir(dir.path().join("Content")).unwrap();
    fs::write(dir.path().join("Content/آزمایش Ä.txt"), "keep").unwrap();
    dir
}

#[test]
fn first_owner_initializes_once_even_with_pending_intent() {
    for interrupted in [true, false] {
        let d = tempdir().unwrap();
        let dir = d.path();
        if interrupted {
            fs::write(dir.join("readydrop.lock"), PENDING).unwrap();
        }
        let (owner, fresh, failed) = acquire(dir).unwrap().unwrap();
        assert_eq!(fresh, !interrupted);
        assert!(!failed);
        assert!(acquire(dir).unwrap().is_none());
        assert_eq!(schema(dir, STEPS).unwrap(), 1);
        assert_eq!(first_entry(dir, false), Some(Entry::Welcome));
        FirstRun::Completed.persist(dir).unwrap();
        drop(owner);
        let (_owner, fresh, failed) = acquire(dir).unwrap().unwrap();
        assert!(!failed && !fresh);
        assert_eq!(first_entry(dir, false), None);
    }
}

#[test]
fn adoption_keeps_identity_unknown_fields_and_progress() {
    let d = legacy();
    let dir = d.path();
    let before = inspect(dir).unwrap();
    let raw = fs::read(dir.join(HISTORY)).unwrap();
    for marker in [
        Some(FirstRun::Languages),
        Some(FirstRun::Completed),
        Some(FirstRun::Skipped),
        None,
    ] {
        let file = dir.join("first-run-v1.json");
        if let Some(value) = &marker {
            fs::write(file, serde_json::to_vec(value).unwrap()).unwrap();
        } else {
            fs::remove_file(file).unwrap();
        }
        let (_owner, fresh, failed) = acquire(dir).unwrap().unwrap();
        assert!(!fresh && !failed);
        assert_eq!(FirstRun::read(dir).unwrap(), marker);
        assert_eq!(
            first_entry(dir, false),
            (marker == Some(FirstRun::Languages)).then_some(Entry::Resume)
        );
        assert_eq!(
            fs::read_to_string(dir.join("installation-id")).unwrap(),
            "01JABC4567\n"
        );
        assert_eq!(fs::read(dir.join("Content/آزمایش Ä.txt")).unwrap(), b"keep");
        assert_eq!(
            fs::read(dir.join("OCR/models-v1/removed.json")).unwrap(),
            br#"["deu"]"#
        );
        for (name, data) in before.iter().filter(|(n, _)| n.as_str() != HISTORY) {
            assert_eq!(fs::read(dir.join(name)).unwrap(), *data);
        }
    }
    let h = fs::read(dir.join(HISTORY)).unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&h).unwrap();
    assert_eq!(parsed[0]["extension"]["retain"], true);
    let history = crate::history::History::load(dir.join(HISTORY)).unwrap();
    assert!(history.entries[0].settings.pinned);
    assert_eq!(history.entries[0].id.to_string(), parsed[0]["id"]);
    acquire(dir).unwrap().unwrap();
    assert_eq!(h, fs::read(dir.join(HISTORY)).unwrap());
    let backups: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|s| s == "bak"))
        .collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(fs::read(&backups[0]).unwrap(), raw);
}

fn second(stores: &mut Stores) -> io::Result<()> {
    let bytes = stores.get_mut("appearance.json").unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(bytes)?;
    json["test-only"] = true.into();
    *bytes = serde_json::to_vec(&json)?;
    Ok(())
}

#[test]
fn rollback_then_retry_every_commit_boundary_and_low_space() {
    let steps: &[Step] = &[adopt, second];
    for failure in [
        "backup",
        JOURNAL,
        "appearance.json",
        HISTORY,
        "commit",
        SCHEMA,
    ] {
        let d = legacy();
        let dir = d.path();
        let before = inspect(dir).unwrap();
        let err = migrate(dir, steps, |at| {
            if at == failure {
                Err(ErrorKind::StorageFull.into())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::StorageFull);
        let v = schema(dir, steps).unwrap();
        assert_eq!(v, if failure == SCHEMA { 2 } else { 0 });
        recover(dir, v, 2).unwrap();
        if v == 0 {
            assert_eq!(inspect(dir).unwrap(), before);
        }
        migrate(dir, steps, |_| Ok(())).unwrap();
        let after = inspect(dir).unwrap();
        assert_ne!(before[HISTORY], after[HISTORY]);
        assert_ne!(before["appearance.json"], after["appearance.json"]);
        migrate(dir, steps, |_| panic!("reapplied")).unwrap();
        assert_eq!(after, inspect(dir).unwrap());
        assert!(!dir.join(JOURNAL).exists());
        assert_eq!(acquire(dir).unwrap_err().kind(), ErrorKind::Unsupported);
        assert_eq!(schema(dir, steps).unwrap(), 2);
    }
}

#[test]
fn refuse_unknown_or_damaged_stores_without_repair_writes() {
    for name in [
        SCHEMA,
        JOURNAL,
        "appearance.json",
        HISTORY,
        "installation-id",
        "archives.json",
        "flows.json",
        "OCR/models-v1/removed.json",
    ] {
        let d = legacy();
        let dir = d.path();
        let file = dir.join(name);
        fs::write(&file, b"{bad").unwrap();
        assert!(acquire(dir).is_err(), "{name}");
        assert_eq!(fs::read(file).unwrap(), b"{bad");
        if name != SCHEMA {
            assert!(!dir.join(SCHEMA).exists());
        }
        assert_eq!(FirstRun::read(dir).unwrap(), Some(FirstRun::Languages));
    }
    let d = tempdir().unwrap();
    let dir = d.path();
    fs::write(dir.join(SCHEMA), "999").unwrap();
    assert_eq!(acquire(dir).unwrap_err().kind(), ErrorKind::Unsupported);
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    fs::write(dir.join(SCHEMA), "1").unwrap();
    fs::write(dir.join(HISTORY), "[]").unwrap();
    acquire(dir).unwrap().unwrap();
    fs::write(dir.join(HISTORY), "[{}]").unwrap();
    assert!(acquire(dir).is_err());
    assert_eq!(fs::read(dir.join(HISTORY)).unwrap(), b"[{}]");
}

#[test]
fn backup_collision_or_intervening_edit_is_not_overwritten() {
    let d = legacy();
    let dir = d.path();
    let path = dir.join(HISTORY);
    let old = fs::read(&path).unwrap();
    let backup = dir.join(format!(".migration-history.json-{}.bak", digest(&old)));
    fs::write(&backup, b"prior").unwrap();
    assert!(acquire(dir).is_err());
    assert_eq!(fs::read(&backup).unwrap(), b"prior");
    assert_eq!(fs::read(&path).unwrap(), old);
    fs::remove_file(&backup).unwrap();
    migrate(dir, STEPS, |at| {
        if at == HISTORY {
            Err(ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    })
    .unwrap_err();
    fs::write(&path, "[]").unwrap();
    assert!(acquire(dir).is_err());
    assert_eq!(fs::read(path).unwrap(), b"[]");
    assert_eq!(fs::read(backup).unwrap(), old);
}

#[cfg(unix)]
#[test]
fn rejects_read_only_migration_and_linked_stores() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let d = legacy();
    let path = d.path().join(HISTORY);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
    assert_eq!(
        acquire(d.path()).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    for name in ["readydrop.lock", HISTORY, "OCR", "Content", SCHEMA] {
        let other = tempdir().unwrap();
        symlink(&path, other.path().join(name)).unwrap();
        assert!(acquire(other.path()).is_err());
    }
}
