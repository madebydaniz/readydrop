use super::*;
use std::{fs, io::Read};

fn pause_mark(w: &mut VisualTestContext, panel: &gpui::Entity<Panel>) -> async_channel::Sender<()> {
    let (release, gate) = async_channel::bounded(1);
    panel.update(w, |p, _| p.mark_gate = Some(gate));
    release
}

fn create(w: &mut VisualTestContext, panel: &gpui::Entity<Panel>) {
    w.update(|w, cx| panel.update(cx, |p, cx| p.run(true, w, cx)));
    w.run_until_parked();
}

fn mark_before_create(cx: &mut gpui::TestAppContext, docx: bool) {
    let root = tempfile::tempdir().unwrap();
    let input = root
        .path()
        .join(if docx { "Letter.docx" } else { "Letter.md" });
    let original: &[u8] = if docx {
        include_bytes!("../../../../../../tests/redaction/Letter.docx")
    } else {
        b"Studio brief\nTo   team@example.org\nKeep this line\n"
    };
    fs::write(&input, original).unwrap();
    cx.update(|cx| install(cx, root.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(std::slice::from_ref(&input));
            v.perform(crate::ShelfAction::Redact, w, cx)
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    form::click(w, "bulk-clear");
    form::click(w, "red-email");
    form::click(w, "red-scan");
    let host = panel.read_with(w, |p, _| p.host.unwrap());
    let w = &mut VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    form::click(w, "red-confirm");
    panel.read_with(w, |p, _| {
        assert!(p.batch.as_ref().unwrap().can_apply());
        assert_eq!(p.document().unwrap().selected(), 1);
    });
    drag_line(w, "source-row-0");
    let release = pause_mark(w, &panel);
    if docx {
        secondary(w, "source-row-0", false);
        form::click(w, "context-red-word-mark");
    } else {
        form::click(w, "red-word-mark");
    }
    panel.read_with(w, |p, cx| {
        assert!(p.mark_gate.is_none());
        assert_eq!(
            p.locations[0].text.as_ref().unwrap().read(cx).selection(),
            0..12
        );
    });
    create(w, &panel);
    let unpublished = |w: &mut VisualTestContext| {
        w.update(|_, cx| {
            let p = panel.read(cx);
            assert!(!p.applying && p.task.is_none());
            assert!(
                p.batch.as_ref().unwrap().files[0].output.is_none(),
                "Create published the old approval before Mark was confirmed"
            );
            let items = &owner.read(cx).shelf.items;
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].path, input);
        });
    };
    unpublished(w);
    release.try_send(()).unwrap();
    w.run_until_parked();
    panel.read_with(w, |p, _| {
        let doc = p.document().unwrap();
        assert_eq!(doc.selected(), 2);
        assert!(!doc.reviewed);
    });
    create(w, &panel);
    unpublished(w);
    form::click(w, "red-confirm");
    form::click(w, "red-batch");
    w.update(|_, cx| {
        let p = panel.read(cx);
        let file = &p.batch.as_ref().unwrap().files[0]
            .output
            .as_ref()
            .unwrap()
            .0;
        assert!(
            owner
                .read(cx)
                .shelf
                .items
                .iter()
                .any(|i| i.path == *file && i.selected)
        );
        let content = if docx {
            let mut archive = zip::ZipArchive::new(fs::File::open(file).unwrap()).unwrap();
            let mut xml = String::new();
            archive
                .by_name("word/document.xml")
                .unwrap()
                .read_to_string(&mut xml)
                .unwrap();
            xml
        } else {
            fs::read_to_string(file).unwrap()
        };
        assert_eq!(content.matches("[REDACTED]").count(), 2);
        assert!(!content.contains("Studio brief") && !content.contains("team@example.org"));
        assert!(content.contains("Keep"));
        assert_eq!(fs::read(input).unwrap(), original);
    });
}

#[gpui::test]
fn redaction_text_mark_blocks_create_docx(cx: &mut gpui::TestAppContext) {
    mark_before_create(cx, true);
}

#[gpui::test]
fn redaction_text_mark_blocks_create_markdown(cx: &mut gpui::TestAppContext) {
    mark_before_create(cx, false);
}

fn paused_button(
    w: &mut VisualTestContext,
    panel: &gpui::Entity<Panel>,
) -> async_channel::Sender<()> {
    let release = pause_mark(w, panel);
    form::click(w, "red-word-mark");
    assert!(panel.read_with(w, |p, _| p.pending_mark.is_some() && p.mark_gate.is_none()));
    release
}

#[gpui::test]
fn redaction_text_mark_noop_preserves_approval_and_reaccept_requires_confirmation(
    cx: &mut gpui::TestAppContext,
) {
    review_text(cx, "qa@demo.org", |w, panel, _, _| {
        form::click(w, "red-confirm");
        form::click(w, "red-confirm");
        form::click(w, "red-prev");
        drag_line(w, "source-row-0");
        shortcut(w, "a");
        let release = paused_button(w, &panel);
        create(w, &panel);
        assert!(panel.read_with(w, |p, _| p.batch.as_ref().unwrap().can_apply()));
        release.try_send(()).unwrap();
        w.run_until_parked();
        panel.read_with(w, |p, _| {
            assert!(p.pending_mark.is_none());
            assert!(p.document().unwrap().reviewed && p.batch.as_ref().unwrap().can_apply());
            assert_eq!(p.document().unwrap().hits.len(), 1);
            assert_eq!(p.locations[0].active, Some(0));
        });
        form::click(w, "check-match-0");
        form::click(w, "red-confirm");
        panel.update(w, |p, cx| {
            p.query = "qa@demo.org".to_owned().into();
            cx.notify();
        });
        form::click(w, "red-find");
        drag_line(w, "source-row-0");
        shortcut(w, "a");
        let release = paused_button(w, &panel);
        panel.read_with(w, |p, _| {
            let doc = p.document().unwrap();
            assert!(doc.reviewed && !doc.hits[0].selected);
        });
        release.try_send(()).unwrap();
        w.run_until_parked();
        panel.read_with(w, |p, _| {
            let doc = p.document().unwrap();
            assert!(p.pending_mark.is_none());
            assert_eq!(doc.hits.len(), 1);
            assert!(!doc.reviewed && doc.hits[0].selected);
            assert!(p.batch.as_ref().unwrap().files[1].reviewed());
        });
    });
}

#[gpui::test]
fn redaction_text_only_latest_mark_can_release_confirm(cx: &mut gpui::TestAppContext) {
    review_text(cx, "one\ntwo", |w, panel, _, _| {
        drag_line(w, "source-row-0");
        let old = paused_button(w, &panel);
        let latest = paused_button(w, &panel);
        let token = panel.read_with(w, |p, _| p.pending_mark);
        old.try_send(()).unwrap();
        w.run_until_parked();
        form::click(w, "red-confirm");
        panel.read_with(w, |p, _| {
            assert_eq!(p.pending_mark, token);
            assert_eq!(p.active, 0);
            assert!(!p.document().unwrap().reviewed);
            assert!(p.document().unwrap().hits.is_empty());
        });
        latest.try_send(()).unwrap();
        w.run_until_parked();
        assert!(panel.read_with(w, |p, _| p.pending_mark.is_none()
            && p.document().unwrap().selected() == 1));
        form::click(w, "red-confirm");
        assert_eq!(panel.read_with(w, |p, _| p.active), 1);
    });
}

#[gpui::test]
fn redaction_text_expired_mark_releases_without_mutating_another_file(
    cx: &mut gpui::TestAppContext,
) {
    review_text(cx, "one\ntwo", |w, panel, _, path| {
        drag_line(w, "source-row-0");
        let stale = paused_button(w, &panel);
        drag_line(w, "source-row-4");
        stale.try_send(()).unwrap();
        w.run_until_parked();
        assert!(panel.read_with(w, |p, _| p.pending_mark.is_none()
            && p.document().unwrap().hits.is_empty()));
        let previous = paused_button(w, &panel);
        form::click(w, "red-next");
        assert!(panel.read_with(w, |p, _| p.pending_mark.is_none()));
        drag_line(w, "source-row-0");
        let current = paused_button(w, &panel);
        previous.try_send(()).unwrap();
        w.run_until_parked();
        assert!(panel.read_with(w, |p, _| p.pending_mark.is_some()));
        current.try_send(()).unwrap();
        w.run_until_parked();
        assert_eq!(
            panel.read_with(w, |p, _| p.document().unwrap().selected()),
            1
        );
        form::click(w, "red-prev");
        assert!(panel.read_with(w, |p, _| p.document().unwrap().hits.is_empty()));
        let release = paused_button(w, &panel);
        fs::write(path, "changed").unwrap();
        release.try_send(()).unwrap();
        w.run_until_parked();
        panel.read_with(w, |p, _| {
            assert!(p.pending_mark.is_none());
            assert_eq!(p.batch.as_ref().unwrap().files[0].error, Some(CHANGED));
            assert!(p.document().is_none());
        });
    });
}

#[gpui::test]
fn redaction_text_invalid_mark_and_close_release_pending(cx: &mut gpui::TestAppContext) {
    review_text(cx, "   \nend", |w, panel, _, _| {
        form::click(w, "red-word-mark");
        assert!(panel.read_with(w, |p, _| p.pending_mark.is_none()));
        drag_line(w, "source-row-0");
        let invalid = paused_button(w, &panel);
        invalid.try_send(()).unwrap();
        w.run_until_parked();
        panel.read_with(w, |p, _| {
            assert!(p.pending_mark.is_none() && p.document().unwrap().hits.is_empty());
            assert_eq!(p.note, Some("red-word-select"));
        });
        drag_line(w, "source-row-4");
        let release = paused_button(w, &panel);
        form::click(w, "red-close");
        assert!(panel.read_with(w, |p, _| p.pending_mark.is_none() && p.host.is_none()));
        release.try_send(()).unwrap();
        w.run_until_parked();
        assert!(panel.read_with(w, |p, _| p.page == Page::Setup && p.batch.is_none()));
    });
}

#[gpui::test]
fn redaction_text_host_removal_during_mark_releases_the_panel(cx: &mut gpui::TestAppContext) {
    review_text(cx, "one", |w, panel, _, _| {
        drag_line(w, "source-row-0");
        let release = paused_button(w, &panel);
        w.update(|w, _| w.remove_window());
        w.run_until_parked();
        assert!(panel.read_with(w, |p, _| p.pending_mark.is_none()));
        release.try_send(()).unwrap();
        w.run_until_parked();
        assert!(panel.read_with(w, |p, _| p.document().unwrap().hits.is_empty()));
    });
}
