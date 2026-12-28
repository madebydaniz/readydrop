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
    fs::write(
        dir.path().join("OCR/models-v1/fra.traineddata"),
        b"downloaded",
    )
    .unwrap();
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
        assert_eq!(
            fs::read(dir.join("OCR/models-v1/fra.traineddata")).unwrap(),
            b"downloaded"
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

fn stored(file: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

fn startup_profile() -> TempDir {
    let dir = legacy();
    // Installing a profile sets the process-wide locale on Windows and Linux.
    let path = dir.path().join("appearance.json");
    let mut appearance = stored(&path);
    appearance["language"] = crate::i18n::locale().into();
    fs::write(path, serde_json::to_vec(&appearance).unwrap()).unwrap();
    dir
}

#[gpui::test]
fn startup_edits_preserve_profile_extensions(cx: &mut gpui::TestAppContext) {
    let d = startup_profile();
    let dir = d.path();
    let path = dir.join(HISTORY);
    let initial = fs::read(&path).unwrap();
    let (_owner, _, _) = acquire(dir).unwrap().unwrap();
    cx.update(|cx| {
        crate::app::install_profile(dir, "en", cx);
        crate::settings::profile::Profile::edit(cx, |a| a.theme = crate::ui::theme::Theme::Light);
        crate::flow::save_test_recipe(cx).unwrap();
    });
    let mut h = crate::history::History::load(path.clone()).unwrap();
    std::sync::Arc::make_mut(&mut h.entries[0]).title = "Updated".into();
    h.next_snapshot().save().unwrap();
    drop(_owner);
    for _ in 0..2 {
        let (_owner, _, _) = acquire(dir).unwrap().unwrap();
        let a = stored(&dir.join("appearance.json"));
        let lib = stored(&dir.join("flows.json"));
        let shelves = stored(&path);
        assert_eq!(a["theme"], "Light");
        assert_eq!(a["language"], crate::i18n::locale());
        assert!(lib["recipes"]["Test"].is_array());
        assert_eq!(shelves[0]["title"], "Updated");
        assert_eq!(
            serde_json::json!([
                a["extension"],
                lib["extension"],
                shelves[0]["extension"]["retain"]
            ]),
            serde_json::json!(["keep", 7, true])
        );
    }
    assert!(
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .any(|e| fs::read(e.path()).is_ok_and(|v| v == initial))
    );
}

#[test]
fn startup_two_open_windows_never_replace_each_other() {
    for reverse in [false, true] {
        for id in [Uuid::new_v4(), Uuid::nil()] {
            let d = legacy();
            let dir = d.path();
            let path = dir.join(HISTORY);
            let mut rows = Vec::new();
            for title in ["one", "two"] {
                let target = dir.join(title);
                fs::write(&target, title).unwrap();
                rows.push(serde_json::json!({"title":title,"id":id,"paths":[target],"folders":[],"settings":{"name":title,"pinned":title=="one"},"sort":"Added","grid":true,"closed_at":10,"open":true,"tag":title}));
            }
            if reverse {
                rows.reverse();
            }
            let original = serde_json::to_vec(&rows).unwrap();
            fs::write(&path, &original).unwrap();
            let mut ids = BTreeSet::new();
            for i in 0..3 {
                let (_owner, _, _) = acquire(dir).unwrap().unwrap();
                let mut h = crate::history::History::load(path.clone()).unwrap();
                assert_eq!(h.open.len(), 2);
                for (key, row) in &h.open {
                    assert!(!key.is_nil());
                    assert_eq!(fs::read_to_string(&row.paths[0]).unwrap(), row.title);
                    assert_eq!(row.settings.pinned, row.title == "one");
                    if i == 0 {
                        ids.insert(*key);
                    } else {
                        assert!(ids.contains(key) && !row.grid);
                    }
                }
                if i == 0 {
                    for row in h.open.values_mut() {
                        std::sync::Arc::make_mut(row).grid = false;
                    }
                    h.next_snapshot().save().unwrap();
                }
                for row in stored(&path).as_array().unwrap() {
                    assert_eq!(row["tag"], row["title"]);
                }
            }
            assert!(
                fs::read_dir(dir)
                    .unwrap()
                    .flatten()
                    .any(|e| fs::read(e.path()).is_ok_and(|v| v == original))
            );
        }
    }
}

#[test]
fn startup_mixed_history_requires_recovery() {
    let d = legacy();
    let dir = d.path();
    let path = dir.join(HISTORY);
    let mut rows = stored(&path);
    for i in 0..55 {
        rows.as_array_mut().unwrap().push(serde_json::json!({
          "title":format!("Shelf {i}"),"paths":[dir.join(i.to_string())],"settings":{},"sort":"Added","grid":false,"closed_at":100-i
        }));
    }
    rows.as_array_mut()
        .unwrap()
        .insert(1, serde_json::json!({"paths":false}));
    let original = serde_json::to_vec(&rows).unwrap();
    fs::write(&path, &original).unwrap();
    let offer = MixedHistory::offer(&acquire(dir).unwrap_err()).unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(!dir.join(SCHEMA).exists());
    let backup = dir.join(format!("history-{}.backup.json", digest(&original)));
    fs::write(&backup, b"earlier").unwrap();
    assert!(offer.restore(dir).is_err());
    assert_eq!(fs::read(&backup).unwrap(), b"earlier");
    fs::remove_file(&backup).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(offer.restore(dir).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    fs::write(dir.join(SCHEMA), "99").unwrap();
    assert!(offer.restore(dir).is_err());
    fs::remove_file(dir.join(SCHEMA)).unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::write(&path, b"[]").unwrap();
    assert!(offer.restore(dir).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"[]");
    fs::write(&path, &original).unwrap();
    offer.restore(dir).unwrap();
    assert_eq!(stored(&path).as_array().unwrap().len(), 56);
    for _ in 0..2 {
        let (_owner, _, _) = acquire(dir).unwrap().unwrap();
        let h = crate::history::History::load(path.clone()).unwrap();
        assert_eq!(h.entries.len(), 51);
        assert!(h.entries[0].settings.pinned);
        assert_eq!(h.entries[50].title, "Shelf 49");
        assert_eq!(stored(&path)[0]["extension"]["retain"], true);
        assert_eq!(fs::read(&backup).unwrap(), original);
    }
}

#[test]
fn startup_live_pin_supersedes_closed_bookmark_in_both_orders() {
    for first in [false, true] {
        let d = legacy();
        let dir = d.path();
        let path = dir.join(HISTORY);
        let id = Uuid::new_v4();
        let rows=[first,!first].map(|open|serde_json::json!({
            "title":if open{"active"}else{"closed"},"paths":[],"folders":[],"id":id,
            "settings":{"pinned":true},"sort":"Added","grid":true,"closed_at":1,"open":open,"live":open
        }));
        fs::write(&path, serde_json::to_vec(&rows).unwrap()).unwrap();
        for _ in 0..2 {
            let (_owner, _, _) = acquire(dir).unwrap().unwrap();
            let h = crate::history::History::load(path.clone()).unwrap();
            assert!(h.entries.is_empty());
            assert_eq!(h.open.len(), 1);
            assert_eq!(h.open[&id].title, "active");
            assert_eq!(stored(&path)[0]["live"], true);
        }
    }
}

#[gpui::test]
fn startup_external_changes_fence_all_three_writers(cx: &mut gpui::TestAppContext) {
    let d = startup_profile();
    let dir = d.path();
    let (_owner, _, _) = acquire(dir).unwrap().unwrap();
    cx.update(|cx| {
        crate::app::install_profile(dir, "en", cx);
        let mut h = crate::history::History::load(dir.join(HISTORY)).unwrap();
        let repaired = [
            ("appearance.json", "{}"),
            ("history.json", "[]"),
            (
                "flows.json",
                r#"{"recipes":{},"defaults":{},"extension":100}"#,
            ),
        ];
        for (f, data) in repaired {
            fs::write(dir.join(f), data).unwrap();
        }
        assert!(h.next_snapshot().save().is_err());
        assert!(crate::flow::save_test_recipe(cx).is_err());
        crate::settings::profile::Profile::edit(cx, |a| a.theme = crate::ui::theme::Theme::Light);
        assert!(cx.global::<crate::settings::profile::Profile>().error);
        for (f, data) in repaired {
            assert_eq!(fs::read_to_string(dir.join(f)).unwrap(), data);
        }
    });
}
