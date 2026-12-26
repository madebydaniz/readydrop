use super::super::pattern::{Counts, Input, Mode, Query, REGEX};
use super::*;
use std::sync::atomic::AtomicBool;

pub(super) fn search(doc: &mut Review, pattern: &str) -> Result<Counts> {
    Input::snapshot(doc)?
        .find(
            &Query::compile(Mode::Regex, pattern)?,
            &AtomicBool::new(false),
        )?
        .append(doc)
}

fn markdown(source: &str) -> Review {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("cases.md"), source).unwrap();
    let mut b = batch(dir.path(), &["cases.md"], [false; 7]);
    b.scan(&Progress::default(), Ok(None));
    b.files[0].pages[0].take().unwrap()
}

#[test]
fn redaction_regex_utf8_captures_literals_and_decision_counts() {
    let mut doc =
        markdown("می‌روم ۱۲۳ و می‌روم 456\n.+( sample\nA+tag@example.org b@example.org c@other.org");
    assert_eq!(doc.search(".+("), Ok(1));
    assert_eq!(&doc.text[doc.hits[0].range.clone()], ".+(");
    let query = r"می\x{200C}روم (\d+)";
    assert_eq!(search(&mut doc, query).unwrap().added, 2);
    for (hit, expected) in doc.hits[1..].iter().zip(["می‌روم ۱۲۳", "می‌روم 456"]) {
        assert_eq!(&doc.text[hit.range.clone()], expected);
        assert!(hit.selected && hit.category == REGEX);
    }
    doc.hits[1].selected = false;
    doc.reviewed = true;
    assert_eq!(
        search(&mut doc, query),
        Ok(Counts {
            matched: 2,
            added: 0,
            duplicates: 2
        })
    );
    assert!(doc.reviewed && !doc.hits[1].selected);
    assert_eq!(doc.search("b@example.org"), Ok(1));
    doc.reviewed = true;
    let counts = search(&mut doc, r"([\w.+-]+)@example\.org\b").unwrap();
    assert_eq!(
        counts,
        Counts {
            matched: 2,
            added: 1,
            duplicates: 1
        }
    );
    assert!(!doc.reviewed);
    assert_eq!(
        &doc.text[doc.hits.last().unwrap().range.clone()],
        "A+tag@example.org"
    );
}

#[test]
fn redaction_regex_empty_syntax_cancel_and_limits_are_atomic() {
    let mut doc = markdown("alpha abc");
    doc.reviewed = true;
    for q in ["^|$", r"\b", "absent"] {
        assert_eq!(
            search(&mut doc, q),
            Ok(Counts {
                matched: 0,
                added: 0,
                duplicates: 0
            })
        );
    }
    for q in ["(", "(?=abc)", r"(abc)\1", r"(?-u:.)"] {
        assert_eq!(search(&mut doc, q), Err("red-regex-syntax"));
    }
    assert_eq!(search(&mut doc, &"آ".repeat(513)), Err("red-regex-length"));
    assert_eq!(search(&mut doc, r"\w{10000}"), Err("red-regex-program"));
    assert!(matches!(
        Input::snapshot(&doc)
            .unwrap()
            .find(&Query::from("a"), &AtomicBool::new(true)),
        Err("flow-stopped")
    ));
    for (source, query, reason) in [
        ("a".repeat(MAX_TEXT + 1), "a", "red-regex-limit"),
        ("a".repeat(MAX_FINDINGS + 1), "a", "red-regex-cap"),
        ("a".repeat(9000), "z?", "red-regex-limit"),
        (
            format!("{}{}", "a".repeat(200), "b".repeat(1 << 20)),
            "a",
            "red-regex-limit",
        ),
    ] {
        doc.text = source;
        assert_eq!(search(&mut doc, query), Err(reason));
        assert!(doc.reviewed && doc.hits.is_empty());
    }
    doc.text = format!("x{}", "a".repeat(MAX_FINDINGS));
    doc.mark_selection(0..1).unwrap();
    doc.reviewed = true;
    assert_eq!(search(&mut doc, "a"), Err("red-regex-cap"));
    assert!(doc.reviewed && doc.hits.len() == 1);
    doc.text.pop();
    assert_eq!(search(&mut doc, "a").unwrap().added, MAX_FINDINGS - 1);
    assert_eq!(search(&mut doc, "a").unwrap().duplicates, MAX_FINDINGS - 1);
}

#[test]
fn redaction_regex_docx_runs_and_selected_only_export() {
    let root = tempfile::tempdir().unwrap();
    let input = root.path().join("Contacts.docx");
    let source = include_bytes!("../../../../tests/redaction/Contacts.docx");
    fs::write(&input, source).unwrap();
    let mut b = batch(root.path(), &["Contacts.docx"], [false; 7]);
    let progress = Progress::default();
    b.scan(&progress, Ok(None));
    let doc = b.files[0].pages[0].as_mut().unwrap();
    for q in [
        r"(?s)confirmed.*Private",
        r"(?s)Billing.*one@",
        r"(?s)one@.*nested@",
        r"(?s)hidden@.*shared@",
    ] {
        assert_eq!(search(doc, q).unwrap().matched, 0);
    }
    let pattern = r"([\w.+-]+)@example\.org\b";
    assert_eq!(search(doc, pattern).unwrap().added, 3);
    assert_eq!(
        &doc.text[doc.hits[0].range.clone()],
        "splitSecret@example.org"
    );
    doc.hits[1].selected = false;
    doc.reviewed = true;
    assert_eq!(search(doc, pattern).unwrap().duplicates, 3);
    assert!(doc.reviewed && !doc.hits[1].selected);
    b.apply(&progress);
    let output = &b.files[0].output.as_ref().unwrap().0;
    let (_, text) = super::super::docx::read(&fs::read(output).unwrap(), &progress, true).unwrap();
    assert!(!text.contains("splitSecret") && text.contains("Private   same@example.org"));
    assert!(text.contains("Public   [REDACTED]"));
    assert_eq!(text.matches("[REDACTED]").count(), 2);
    assert_eq!(fs::read(input).unwrap(), source);
}

#[test]
fn redaction_regex_pdf_and_image_word_boxes_are_page_local() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fs::copy("tests/ocr/en.png", dir.path().join("Receipt.png")).unwrap();
    fs::write(dir.path().join("Studio.pdf"), PDF).unwrap();
    let mut b = batch(dir.path(), &["Receipt.png", "Studio.pdf"], [false; 7]);
    b.query = "unmatched-phrase-to-enable-ocr".into();
    b.scan(&Progress::default(), Ok(None));
    for (file, page, pattern, word) in [(0, 0, "82[0-9]", "4827"), (1, 1, "c[a-z]+", "Scanned")] {
        let doc = b.files[file].pages[page].as_mut().unwrap();
        let expected = doc
            .picture
            .as_ref()
            .unwrap()
            .words()
            .iter()
            .find(|(r, _)| doc.text[r.clone()].contains(word))
            .unwrap()
            .1;
        assert!(search(doc, pattern).unwrap().added > 0);
        let hit = doc.hits.iter().find(|h| h.boxes == [expected]).unwrap();
        assert_eq!(hit.category, REGEX);
        assert!(doc.partial_word(hit) && !hit.selected && doc.needs_inspection());
        assert!(!doc.confirm(true));
        doc.hits
            .iter_mut()
            .find(|h| h.boxes == [expected])
            .unwrap()
            .selected = true;
        assert!(doc.confirm(true));
        assert!(doc.selected_boxes().any(|b| b == expected));
    }
    assert!(b.files[1].pages[0].as_ref().unwrap().hits.is_empty());
}
