use super::*;
use std::collections::HashSet;

fn chain(paths: &[PathBuf]) -> Plan {
    let mut strip = Step::new(Tool::Strip);
    strip.keep = true;
    plan_for(
        paths.iter().cloned().map(source).collect(),
        &[strip, Step::new(Tool::Mute)],
    )
}

fn verify(rt: &Runtime, plan: &Plan, reports: &[batch::Report]) {
    let tasks = plan.tasks().unwrap();
    assert_eq!(tasks.len(), reports.len());
    let mut paths = HashSet::new();
    for (task, r) in tasks.iter().zip(reports) {
        assert_eq!(r.source.path, task.source.path);
        assert_eq!(r.error, None);
        assert_eq!(r.files.len(), 2);
        for link in &task.links {
            let f = r.files.iter().find(|f| f.key == link.key).unwrap();
            assert!(paths.insert(&f.path));
            let info = rt.probe(&f.path, &Progress::default()).unwrap();
            assert_eq!(info.bytes, f.after.bytes);
            assert!(!info.tags.contains_key("artist"));
            assert_eq!(info.dims(), (320, 180));
            assert_eq!(info.count("audio"), usize::from(link.stage == 0));
        }
    }
}

#[gpui::test]
fn moved_partial_product_is_rebuilt_and_delivered_once(cx: &mut gpui::TestAppContext) {
    let Some(rt) = rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let src = fixture(rt, d.path());
    let original = fs::read(&src).unwrap();
    let plan = chain(std::slice::from_ref(&src));
    let p = Progress::default();
    let reports = batch::execute(rt, plan.tasks().unwrap(), &p, vec![], |s, item, n| {
        if n == 1 {
            return Err("flow-write".into());
        }
        batch::save(s, item, n, &p, &Delivery::Beside)
    });
    let (owner, w) = cx.add_window_view(crate::ShelfWindow::new);
    let publish = |reports: &[batch::Report], w: &mut gpui::Window, cx: &mut gpui::App| {
        owner.update(cx, |v, cx| {
            ui::publications(reports, false).publish(
                super::super::super::ui::quick::Show::Current,
                v,
                w,
                cx,
            )
        })
    };
    assert_eq!(reports[0].error.as_deref(), Some("flow-write"));
    assert_eq!(reports[0].files.len(), 1);
    w.update(|w, cx| publish(&reports, w, cx));
    let old = &reports[0].files[0].path;
    let moved = d.path().join("moved.mp4");
    fs::rename(old, &moved).unwrap();
    let bytes = fs::read(&moved).unwrap();
    let reports = batch::run(rt, plan.tasks().unwrap(), &Delivery::Beside, &p, reports);
    eprintln!(
        "moved partial: reported={}, live={}, newly delivered={}",
        reports[0].files.len(),
        reports[0].files.iter().filter(|f| f.path.is_file()).count(),
        ui::publications(&reports, false).files.len()
    );
    verify(rt, &plan, &reports);
    assert_eq!(ui::publications(&reports, false).files.len(), 2);
    w.update(|w, cx| {
        publish(&reports, w, cx);
        let shelf = &owner.read(cx).shelf;
        assert_eq!(shelf.selection_count(), 2);
        for f in &reports[0].files {
            assert!(
                shelf.items.iter().any(|i| i.selected
                    && i.path == f.path
                    && i.source().checked_metadata().is_ok())
            );
        }
    });
    let retried = batch::run(rt, plan.tasks().unwrap(), &Delivery::Beside, &p, reports);
    verify(rt, &plan, &retried);
    assert!(ui::publications(&retried, false).files.is_empty());
    assert_eq!(fs::read(moved).unwrap(), bytes);
    assert_eq!(fs::read(src).unwrap(), original);
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 4);
}

#[test]
fn complete_and_partial_retries_reject_stale_products_in_a_mixed_batch() {
    let Some(rt) = rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let a = fixture(rt, d.path());
    let bytes = fs::read(&a).unwrap();
    let other = d.path().join("other");
    fs::create_dir(&other).unwrap();
    let b = other.join(a.file_name().unwrap());
    fs::write(&b, &bytes).unwrap();
    let plan = chain(&[a.clone(), b.clone()]);
    let dest = Delivery::Folder(d.path().to_owned());
    let p = Progress::default();
    let prior = batch::execute(rt, plan.tasks().unwrap(), &p, vec![], |s, item, n| {
        if s == b && n == 1 {
            return Err("flow-write".into());
        }
        batch::save(s, item, n, &p, &dest)
    });
    assert!(prior[0].error.is_none() && prior[1].error.is_some());
    let good = prior[0].files[1].path.clone();
    let id = crate::identity::Identity::at(&good).unwrap().0;
    let bad = prior[0].files[0].path.clone();
    let modified = fs::metadata(&bad).unwrap().modified().unwrap();
    let mut bogus = fs::read(&bad).unwrap();
    bogus[12] ^= 1;
    fs::write(&bad, &bogus).unwrap();
    fs::File::options()
        .write(true)
        .open(&bad)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    fs::remove_file(&prior[1].files[0].path).unwrap();
    let reports = batch::run(rt, plan.tasks().unwrap(), &dest, &p, prior);
    verify(rt, &plan, &reports);
    let publication = ui::publications(&reports, false);
    assert_eq!(publication.prior, vec![good.clone()]);
    assert_eq!(publication.files.len(), 3);
    assert!(publication.files.iter().all(|f| f.path != bad));
    assert_eq!(fs::read(&bad).unwrap(), bogus);
    assert_eq!(crate::identity::Identity::at(&good).unwrap().0, id);
    let interrupted = Progress::default();
    interrupted.stop();
    let cancelled = batch::run(rt, plan.tasks().unwrap(), &dest, &interrupted, reports);
    for r in &cancelled {
        assert_eq!(r.error.as_deref(), Some(CANCEL));
        assert_eq!(r.missing, vec![0, 1]);
        assert!(r.files.is_empty());
    }
    assert!(ui::publications(&cancelled, false).files.is_empty());
    let reports = batch::run(rt, plan.tasks().unwrap(), &dest, &p, cancelled);
    verify(rt, &plan, &reports);
    assert!(ui::publications(&reports, false).files.is_empty());
    let changed = reports[0].files[0].path.clone();
    let previous = d.path().join("saved");
    fs::rename(&changed, &previous).unwrap();
    fs::copy(&previous, &changed).unwrap();
    let replacement = crate::identity::Identity::at(&changed).unwrap().0;
    let reports = batch::run(rt, plan.tasks().unwrap(), &dest, &p, reports);
    verify(rt, &plan, &reports);
    assert_eq!(ui::publications(&reports, false).files.len(), 1);
    assert!(reports[0].files.iter().all(|f| f.path != changed));
    assert_eq!(
        crate::identity::Identity::at(&changed).unwrap().0,
        replacement
    );
    assert_eq!(fs::read(&changed).unwrap(), fs::read(&previous).unwrap());
    // Both names already belong to shelf entries. A failed rebuild must not
    // make the deleted, suffixed path available to the following retry.
    let deleted = reports[1].files[1].path.clone();
    assert_ne!(deleted, good);
    fs::remove_file(&deleted).unwrap();
    let failed = batch::execute(rt, plan.tasks().unwrap(), &p, reports, |s, _, n| {
        assert_eq!(s, b);
        assert_eq!(n, 1);
        Err("flow-write".into())
    });
    assert_eq!(failed[1].missing, vec![1]);
    let reports = batch::run(rt, plan.tasks().unwrap(), &dest, &p, failed);
    verify(rt, &plan, &reports);
    assert_eq!(ui::publications(&reports, false).files.len(), 1);
    assert_ne!(reports[1].files[1].path, deleted);
    assert_eq!(fs::read(a).unwrap(), bytes);
    assert_eq!(fs::read(b).unwrap(), bytes);
    eprintln!(
        "4 live products, 2 same-named inputs, deletion and same-size/same-time edit recovered, byte-identical foreign replacement untouched"
    );
}

#[test]
fn failed_rebuild_identifies_the_missing_stage_and_can_retry() {
    let Some(rt) = rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let path = fixture(rt, d.path());
    let input = fs::read(&path).unwrap();
    let plan = chain(std::slice::from_ref(&path));
    let p = Progress::default();
    let prior = batch::run(rt, plan.tasks().unwrap(), &Delivery::Beside, &p, vec![]);
    let dir = prior[0].files[0].path.clone();
    fs::remove_file(&dir).unwrap();
    fs::create_dir(&dir).unwrap();
    let sentinel = dir.join("keep.txt");
    fs::write(&sentinel, b"keep").unwrap();
    let failed = batch::execute(rt, plan.tasks().unwrap(), &p, prior, |_, _, n| {
        assert_eq!(n, 0);
        Err("flow-write".into())
    });
    assert_eq!(failed[0].missing, vec![0]);
    assert_eq!(failed[0].error.as_deref(), Some("flow-write"));
    assert_eq!(failed[0].files.len(), 1);
    assert_eq!(failed[0].files[0].after.count("audio"), 0);
    assert!(ui::publications(&failed, false).files.is_empty());
    let recovered = batch::run(rt, plan.tasks().unwrap(), &Delivery::Beside, &p, failed);
    verify(rt, &plan, &recovered);
    assert_eq!(ui::publications(&recovered, false).files.len(), 1);
    assert_eq!(fs::read(sentinel).unwrap(), b"keep");
    assert_eq!(fs::read(path).unwrap(), input);
}

#[cfg(unix)]
#[test]
fn retry_checks_read_access_even_when_product_identity_is_unchanged() {
    use std::os::unix::fs::PermissionsExt;
    let Some(rt) = rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let path = fixture(rt, d.path());
    let plan = chain(std::slice::from_ref(&path));
    let p = Progress::default();
    let prior = batch::run(rt, plan.tasks().unwrap(), &Delivery::Beside, &p, vec![]);
    let blocked = prior[0].files[1].path.clone();
    let metadata = fs::metadata(&blocked).unwrap();
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&blocked).is_ok() {
        fs::set_permissions(&blocked, metadata.permissions()).unwrap();
        eprintln!("Permission test unavailable for a privileged account");
        return;
    }
    let recovered = batch::run(rt, plan.tasks().unwrap(), &Delivery::Beside, &p, prior);
    assert!(fs::File::open(&blocked).is_err());
    fs::set_permissions(&blocked, metadata.permissions()).unwrap();
    verify(rt, &plan, &recovered);
    assert_eq!(ui::publications(&recovered, false).files.len(), 1);
    assert!(recovered[0].files.iter().all(|f| f.path != blocked));
    eprintln!("Permission denied at open verified, one rebuilt product");
}
