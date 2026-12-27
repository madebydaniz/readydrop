use super::*;
use redact::pattern::Counts;

fn enter(w: &mut VisualTestContext, key: &'static str, text: &str) {
    form::click(w, key);
    shortcut(w, "a");
    w.simulate_input(text);
    w.run_until_parked();
}

fn pause(w: &mut VisualTestContext, panel: &gpui::Entity<Panel>) -> async_channel::Sender<()> {
    let (release, gate) = async_channel::bounded(1);
    panel.update(w, |p, _| p.matches.gate = Some(gate));
    form::click(w, "red-find");
    assert!(panel.read_with(w, |p, _| p.matches.pending() && p.matches.gate.is_none()));
    release
}

fn resume(w: &mut VisualTestContext, release: async_channel::Sender<()>) {
    release.try_send(()).unwrap();
    w.run_until_parked();
}

fn assert_counts(
    w: &mut VisualTestContext,
    panel: &gpui::Entity<Panel>,
    matched: usize,
    added: usize,
) {
    panel.read_with(w, |p, _| {
        assert!(!p.matches.pending());
        assert_eq!(
            p.matches.feedback,
            Some(Ok(Counts {
                matched,
                added,
                duplicates: matched - added
            }))
        );
    });
}

#[gpui::test]
fn redaction_regex_barrier_blocks_both_handlers_and_exports_current_decisions(
    cx: &mut gpui::TestAppContext,
) {
    review_text(
        cx,
        "qa@demo.org\nCASE-1234\nCASE-5678",
        |w, panel, _, path| {
            form::click(w, "red-confirm");
            form::click(w, "red-confirm");
            form::click(w, "red-prev");
            form::click(w, "red-regex");
            form::click(w, "red-after");
            enter(w, "red-regex-pattern", r"CASE-(\d{4})|qa@demo\.org");
            let release = pause(w, &panel);
            w.update(|w, cx| {
                panel.update(cx, |p, cx| {
                    assert!(p.batch.as_ref().unwrap().can_apply());
                    p.run(true, w, cx);
                    assert!(!p.applying && p.task.is_none());
                    assert!(
                        p.batch
                            .as_ref()
                            .unwrap()
                            .files
                            .iter()
                            .all(|f| f.output.is_none())
                    );
                })
            });
            form::click(w, "check-match-0");
            form::click(w, "red-confirm");
            panel.update(w, |p, cx| {
                p.confirm(cx);
                assert!(!p.document().unwrap().reviewed);
            });
            resume(w, release);
            assert_counts(w, &panel, 3, 2);
            panel.read_with(w, |p, _| {
                let doc = p.document().unwrap();
                assert!(!doc.reviewed && !doc.hits[0].selected);
                assert_eq!(doc.selected(), 2);
                assert_eq!(&*p.query, r"CASE-(\d{4})|qa@demo\.org");
            });
            assert!(w.debug_bounds("source-row-12").is_some());
            form::click(w, "bulk-clear");
            form::click(w, "bulk-select");
            form::click(w, "check-match-2");
            form::click(w, "red-confirm");
            form::click(w, "red-find");
            assert_counts(w, &panel, 3, 0);
            assert!(panel.read_with(w, |p, _| p.document().unwrap().reviewed
                && !p.document().unwrap().hits[2].selected));
            form::click(w, "red-batch");
            panel.read_with(w, |p, _| {
                let output = &p.batch.as_ref().unwrap().files[0]
                    .output
                    .as_ref()
                    .unwrap()
                    .0;
                assert_eq!(
                    std::fs::read_to_string(output).unwrap(),
                    "[REDACTED]\n[REDACTED]\nCASE-5678"
                );
                assert_eq!(
                    std::fs::read_to_string(path).unwrap(),
                    "qa@demo.org\nCASE-1234\nCASE-5678"
                );
            });
        },
    );
}

#[gpui::test]
fn redaction_regex_stale_queries_modes_navigation_and_close(cx: &mut gpui::TestAppContext) {
    review_text(cx, "one\ntwo", |w, panel, _, _| {
        form::click(w, "red-regex");
        enter(w, "red-regex-pattern", "one");
        let old = pause(w, &panel);
        enter(w, "red-regex-pattern", "two");
        assert!(panel.read_with(w, |p, _| !p.matches.pending()));
        let current = pause(w, &panel);
        resume(w, old);
        assert!(panel.read_with(w, |p, _| p.matches.pending()));
        form::click(w, "red-plain");
        form::click(w, "red-regex");
        resume(w, current);
        assert!(panel.read_with(w, |p, _| !p.matches.pending()
            && p.document().unwrap().hits.is_empty()));
        let stale = pause(w, &panel);
        form::click(w, "red-next");
        form::click(w, "red-prev");
        resume(w, stale);
        assert!(panel.read_with(w, |p, _| !p.matches.pending()
            && p.document().unwrap().hits.is_empty()));
        let closed = pause(w, &panel);
        form::click(w, "red-close");
        resume(w, closed);
        assert!(panel.read_with(w, |p, _| !p.mutation_pending()
            && p.page == Page::Setup
            && p.query.is_empty()));
    });
}

#[gpui::test]
fn redaction_regex_error_zero_and_phrase_preserve_approval(cx: &mut gpui::TestAppContext) {
    review_text(cx, ".+(\nword", |w, panel, _, _| {
        form::click(w, "red-confirm");
        form::click(w, "red-prev");
        form::click(w, "red-regex");
        form::click(w, "red-regex-help");
        assert!(panel.read_with(w, |p, _| p.matches.help));
        form::click(w, "red-regex-help");
        w.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("(".into())));
        form::click(w, "red-regex-pattern");
        shortcut(w, "v");
        assert!(panel.read_with(w, |p, _| p.matches.feedback.is_none()
            && !p.matches.pending()));
        form::click(w, "red-find");
        assert!(w.debug_bounds("red-regex-error").is_some());
        assert!(panel.read_with(w, |p, _| &*p.query == "(" && p.document().unwrap().reviewed));
        for q in ["^", "unmatched"] {
            enter(w, "red-regex-pattern", q);
            form::click(w, "red-find");
            assert_counts(w, &panel, 0, 0);
            assert!(panel.read_with(w, |p, _| p.document().unwrap().reviewed));
        }
        drag_line(w, "source-row-0");
        secondary(w, "source-row-0", false);
        form::click(w, "context-red-use-phrase");
        assert_eq!(clipboard(w), "(");
        panel.read_with(w, |p, _| {
            assert!(p.matches.mode == SearchMode::Plain && p.document().unwrap().reviewed);
            assert_eq!(&*p.query, ".+(");
        });
        form::click(w, "red-find");
        assert_counts(w, &panel, 1, 1);
        assert!(panel.read_with(w, |p, _| p.query.is_empty()
            && p.document().unwrap().hits[0].range == (0..3)));
    });
}

#[gpui::test]
fn redaction_regex_and_mark_retire_independently(cx: &mut gpui::TestAppContext) {
    review_text(cx, "one\ntwo", |w, panel, _, _| {
        form::click(w, "red-regex");
        enter(w, "red-regex-pattern", "two");
        let regex = pause(w, &panel);
        drag_line(w, "source-row-0");
        let (mark, gate) = async_channel::bounded(1);
        panel.update(w, |p, _| p.mark_gate = Some(gate));
        form::click(w, "red-word-mark");
        resume(w, regex);
        assert!(panel.read_with(w, |p, _| p.pending_mark.is_some()
            && p.document().unwrap().selected() == 1));
        resume(w, mark);
        assert!(panel.read_with(w, |p, _| !p.mutation_pending()
            && p.document().unwrap().selected() == 2));
    });
}

#[gpui::test]
fn redaction_regex_source_change_requires_rescan(cx: &mut gpui::TestAppContext) {
    review_text(cx, "one\ntwo", |w, panel, _, path| {
        form::click(w, "red-regex");
        enter(w, "red-regex-pattern", "two");
        let regex = pause(w, &panel);
        std::fs::write(path, "new input").unwrap();
        resume(w, regex);
        panel.read_with(w, |p, _| {
            assert!(!p.mutation_pending() && p.document().is_none());
            assert_eq!(p.batch.as_ref().unwrap().files[0].error, Some(CHANGED));
        });
    });
}

#[gpui::test]
fn redaction_regex_setup_validates_before_scanning_utf8_text(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Notes.txt");
    std::fs::write(&input, "CASE-0012\nCASE-۴۵۶۷\n# unchanged").unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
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
    form::click(w, "red-regex");
    enter(w, "red-regex-optional", "(");
    form::click(w, "red-scan");
    assert!(w.debug_bounds("red-regex-error").is_some());
    assert!(panel.read_with(w, |p, _| p.host.is_none()
        && p.batch.is_none()
        && !p.mutation_pending()));
    enter(w, "red-regex-optional", r"CASE-\d{4}");
    form::click(w, "red-scan");
    let host = panel.read_with(w, |p, _| p.host.unwrap());
    let w = &mut VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    assert_counts(w, &panel, 2, 2);
    form::click(w, "check-match-1");
    form::click(w, "red-confirm");
    form::click(w, "red-batch");
    panel.read_with(w, |p, _| {
        let output = &p.batch.as_ref().unwrap().files[0]
            .output
            .as_ref()
            .unwrap()
            .0;
        assert_eq!(output.extension().unwrap(), "txt");
        assert_eq!(
            std::fs::read_to_string(output).unwrap(),
            "[REDACTED]\nCASE-۴۵۶۷\n# unchanged"
        );
    });
}

#[gpui::test]
fn redaction_xlsx_regex_review_and_delivery(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Cases.xlsx");
    let bytes = std::fs::read("tests/redaction/Cases.xlsx").unwrap();
    std::fs::write(&input, &bytes).unwrap();
    cx.update(|cx| install(cx, dir.path().join("flows.json")));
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
    form::click(w, "red-scan");
    let host = panel.read_with(w, |p, _| p.host.unwrap());
    let w = &mut VisualTestContext::from_window(*host, cx);
    w.run_until_parked();
    assert!(w.debug_bounds("red-sheet-format").is_some());
    enter(w, "red-sheet-add", "CASE-1001");
    form::click(w, "red-find");
    assert_counts(w, &panel, 2, 2);
    enter(w, "red-sheet-add", "CASE-1001");
    form::click(w, "red-find");
    assert_counts(w, &panel, 2, 0);
    assert!(w.debug_bounds("red-sheet-format").is_some());
    form::click(w, "red-regex");
    enter(w, "red-regex-pattern", r"^CASE-(\d{4})$");
    form::click(w, "red-find");
    assert_counts(w, &panel, 4, 2);
    form::click(w, "bulk-clear");
    assert_eq!(
        panel.read_with(w, |p, _| p.document().unwrap().selected()),
        0
    );
    form::click(w, "bulk-select");
    form::click(w, "check-match-1");
    form::click(w, "red-confirm");
    let gate = pause(w, &panel);
    panel.update(w, |p, cx| {
        p.confirm(cx);
        assert!(p.document().unwrap().reviewed);
    });
    w.update(|w, cx| {
        panel.update(cx, |p, cx| {
            p.run(true, w, cx);
            assert!(!p.applying && p.task.is_none());
        })
    });
    resume(w, gate);
    assert_counts(w, &panel, 4, 0);
    panel.read_with(w, |p, _| {
        let doc = p.document().unwrap();
        assert_eq!(doc.selected(), 3);
        assert!(doc.reviewed && !doc.hits[1].selected);
        assert!(doc.after("[REDACTED]").contains("CASE-1001"));
    });
    form::click(w, "red-batch");
    panel.read_with(w, |p, _| {
        let output = &p.batch.as_ref().unwrap().files[0]
            .output
            .as_ref()
            .unwrap()
            .0;
        assert_eq!(output.extension().unwrap(), "xlsx");
        assert_ne!(std::fs::read(output).unwrap(), bytes);
        assert_eq!(std::fs::read(input).unwrap(), bytes);
    });
}
