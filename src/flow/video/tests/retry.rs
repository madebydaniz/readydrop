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
    assert_eq!(publication.prior, vec![(good.clone(), Some(id.clone()))]);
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

#[test]
fn retry_guard_video_uses_one_source_version() {
    let Some(rt) = rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let src = fixture(rt, d.path());
    let plan = chain(std::slice::from_ref(&src));
    let p = Progress::default();
    let prior = batch::execute(rt, plan.tasks().unwrap(), &p, vec![], |s, item, n| {
        if n == 1 {
            return Err("flow-write".into());
        }
        batch::save(s, item, n, &p, &Delivery::Beside)
    });
    assert_eq!(prior.len(), 1);
    assert_eq!(prior[0].error.as_deref(), Some("flow-write"));
    assert_eq!(prior[0].files.len(), 1);
    let old = prior[0].files[0].path.clone();
    let kept = fs::read(&old).unwrap();
    assert_eq!(rt.probe(&old, &p).unwrap().tags["title"], "Demo");

    // Change the fixture's retained title without changing the file identity or length.
    let mut edit = fs::read(&src).unwrap();
    let at = edit.windows(4).rposition(|b| b == b"Demo").unwrap();
    edit[at..at + 4].copy_from_slice(b"Edit");
    let identity = crate::identity::Identity::at(&src).unwrap().0;
    let modified = fs::metadata(&src).unwrap().modified().unwrap();
    fs::write(&src, &edit).unwrap();
    fs::File::options()
        .write(true)
        .open(&src)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert_eq!(crate::identity::Identity::at(&src).unwrap().0, identity);
    assert_eq!(rt.probe(&src, &p).unwrap().tags["title"], "Edit");

    let result = batch::run(rt, plan.tasks().unwrap(), &Delivery::Beside, &p, prior);
    assert_eq!(result.len(), 1);
    assert_eq!(fs::read(&src).unwrap(), edit);
    assert_eq!(fs::read(&old).unwrap(), kept);
    assert_eq!(result[0].error.as_deref(), Some("transfer-changed"));
    assert!(result[0].files.is_empty());
    assert_eq!(result[0].missing, vec![0, 1]);
    assert!(ui::publications(&result, false).files.is_empty());
    let again = batch::run(rt, plan.tasks().unwrap(), &Delivery::Beside, &p, result);
    assert_eq!(again[0].error.as_deref(), Some("transfer-changed"));
    assert!(again[0].files.is_empty());
    assert_eq!(fs::read(old).unwrap(), kept);
}

#[gpui::test]
fn retry_reopens_new_shelf_with_the_retained_and_new_product(cx: &mut gpui::TestAppContext) {
    use crate::{ShelfWindow, flow::ui::quick::Show};
    let Some(rt) = rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let path = fixture(rt, d.path());
    let plan = chain(std::slice::from_ref(&path));
    let p = Progress::default();
    let prior = batch::execute(rt, plan.tasks().unwrap(), &p, vec![], |s, item, n| {
        if n == 1 {
            return Err("flow-write".into());
        }
        batch::save(s, item, n, &p, &Delivery::Beside)
    });
    let old = prior[0].files[0].path.clone();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    let id = uuid::Uuid::new_v4();
    let publish = |reports: &[batch::Report], w: &mut gpui::Window, cx: &mut gpui::App| {
        let mut results = ui::publications(reports, false);
        results.new_shelf = Some(id);
        owner.update(cx, |v, cx| results.publish(Show::New, v, w, cx))
    };
    let destination = |cx: &gpui::App| {
        cx.windows()
            .into_iter()
            .filter_map(|h| h.downcast::<ShelfWindow>())
            .filter(|h| h.read(cx).is_ok_and(|s| s.history_id == id))
            .collect::<Vec<_>>()
    };
    w.update(|win, cx| publish(&prior, win, cx));
    w.run_until_parked();
    w.update(|_, cx| {
        let dest = destination(cx);
        assert_eq!(dest.len(), 1);
        assert_eq!(dest[0].read(cx).unwrap().shelf.items[0].path, old);
        dest[0].update(cx, |_, win, _| win.remove_window()).unwrap();
    });
    w.run_until_parked();
    w.update(|_, cx| assert!(destination(cx).is_empty()));
    let retried = batch::run(rt, plan.tasks().unwrap(), &Delivery::Beside, &p, prior);
    verify(rt, &plan, &retried);
    assert_eq!(retried[0].files[0].path, old);
    assert_eq!(ui::publications(&retried, false).files.len(), 1);
    w.update(|win, cx| publish(&retried, win, cx));
    w.run_until_parked();
    w.update(|_, cx| {
        let dest = destination(cx);
        assert_eq!(dest.len(), 1);
        let shelf = &dest[0].read(cx).unwrap().shelf;
        assert_eq!(
            shelf.items.len(),
            2,
            "reopened shelf lost the retained Strip"
        );
        for product in &retried[0].files {
            assert_eq!(
                shelf
                    .items
                    .iter()
                    .filter(|i| i.path == product.path && i.selected && i.available())
                    .count(),
                1
            );
        }
        dest[0].update(cx, |_, win, _| win.remove_window()).unwrap();
    });
    w.run_until_parked();
    let reused = batch::run(rt, plan.tasks().unwrap(), &Delivery::Beside, &p, retried);
    verify(rt, &plan, &reused);
    assert!(reused[0].files.iter().all(|f| f.reused));
    w.update(|win, cx| {
        let mut results = ui::publications(&reused, false);
        results.new_shelf = Some(id);
        owner.update(cx, |v, cx| {
            results.publish_after(Some(vec![]), Show::New, v, win, cx)
        })
    });
    w.run_until_parked();
    w.update(|_, cx| assert!(destination(cx).is_empty()));
}

#[cfg(debug_assertions)]
#[gpui::test]
fn retry_restores_current_shelf_without_overriding_deselect_all(cx: &mut gpui::TestAppContext) {
    use crate::{ShelfWindow, flow::ui::quick::Show, transfer::Batch, ui::components::form};
    let Some(rt) = rt() else { return };
    let d = tempfile::tempdir().unwrap();
    let src = fixture(rt, d.path());
    let original = fs::read(&src).unwrap();
    let plan = chain(std::slice::from_ref(&src));
    let run = |prior, progress: &Progress| {
        batch::run(
            rt,
            plan.tasks().unwrap(),
            &Delivery::Beside,
            progress,
            prior,
        )
    };
    let p = Progress::default();
    let mut reports = run(vec![], &p);
    verify(rt, &plan, &reports);
    let paths = reports[0]
        .files
        .iter()
        .map(|f| f.path.clone())
        .collect::<Vec<_>>();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    let publish =
        |reports: &[batch::Report], previous, w: &mut gpui::Window, cx: &mut gpui::App| {
            owner.update(cx, |v, cx| {
                ui::publications(reports, false).publish_after(previous, Show::Current, v, w, cx)
            });
        };
    w.update(|win, cx| {
        owner.update(cx, |v, cx| v.toggle(win, cx));
        publish(&reports, None, win, cx);
    });
    w.run_until_parked();
    form::click(w, "bulk-clear");
    owner.read_with(w, |v, _| assert!(v.shelf.batch().is_empty()));
    let mut edited = fs::read(&paths[1]).unwrap();
    edited[0] ^= 1;
    fs::write(&paths[1], &edited).unwrap();

    let cancelled = Progress::default();
    cancelled.stop();
    reports = run(reports, &cancelled);
    assert_eq!(reports[0].error.as_deref(), Some(CANCEL));
    w.update(|win, cx| publish(&reports, Some(paths.clone()), win, cx));
    owner.read_with(w, |v, _| assert!(v.shelf.items.iter().all(|i| i.withdrawn)));
    reports = run(reports, &p);
    verify(rt, &plan, &reports);
    assert!(reports[0].files[0].reused && !reports[0].files[1].reused);
    assert_eq!(reports[0].files[0].path, paths[0]);
    assert_ne!(reports[0].files[1].path, paths[1]);
    w.update(|win, cx| publish(&reports, Some(vec![]), win, cx));
    owner.read_with(w, |v, _| {
        assert_eq!(v.shelf.items.len(), 3);
        assert!(v.shelf.batch().is_empty());
        assert_eq!(Batch::for_drag(&v.shelf).len(), 0);
        for item in &v.shelf.items {
            assert_eq!(item.withdrawn, item.path == paths[1]);
            assert!(!item.selected);
        }
    });
    assert_eq!(fs::read(&src).unwrap(), original);
    assert_eq!(fs::read(&paths[1]).unwrap(), edited);
    w.update(|win, _| win.remove_window());
}
