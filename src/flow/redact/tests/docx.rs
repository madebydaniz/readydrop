use super::*;
use crate::flow::redact::docx::read;
use std::io::{Cursor, Read, Write};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const LETTER: &[u8] = include_bytes!("../../../../tests/redaction/Letter.docx");
const CONTACTS: &[u8] = include_bytes!("../../../../tests/redaction/Contacts.docx");
const PERSIAN: &[u8] = include_bytes!("../../../../tests/redaction/Persian.docx");

pub(super) fn altered(input: &[u8], edit: impl FnOnce(&mut Vec<(String, String)>)) -> Vec<u8> {
    let mut archive = ZipArchive::new(Cursor::new(input)).unwrap();
    let mut parts: Vec<_> = (0..archive.len())
        .map(|i| {
            let mut f = archive.by_index(i).unwrap();
            let name = f.name().unwrap().to_string();
            let mut body = String::new();
            f.read_to_string(&mut body).unwrap();
            (name, body)
        })
        .collect();
    edit(&mut parts);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in parts {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
fn replace_part(from: &str, to: &str) -> Vec<u8> {
    altered(LETTER, |parts| {
        for (_, s) in parts {
            *s = s.replace(from, to);
        }
    })
}
#[test]
fn redaction_regex_docx_anchors_are_per_text_unit() {
    let dir = tempfile::tempdir().unwrap();
    let data = replace_part(
        "Studio brief",
        "one</w:t><w:tab/><w:t>two</w:t><w:br/><w:t>three",
    );
    fs::write(dir.path().join("Letter.docx"), data).unwrap();
    let mut b = batch(dir.path(), &["Letter.docx"], [false; 7]);
    b.scan(&Progress::default(), Ok(None));
    let doc = b.files[0].pages[0].as_mut().unwrap();
    assert_eq!(
        super::patterns::search(doc, r"(?s)one.*two|two.*three|three.*To")
            .unwrap()
            .matched,
        0
    );
    assert_eq!(
        super::patterns::search(doc, r"^(one|two|three)$")
            .unwrap()
            .added,
        3
    );
    assert_eq!(&doc.text[doc.hits[1].range.clone()], "two");
}
#[test]
fn redaction_docx_run_mapping_independent_hits_and_clean_export() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let path = dir.join("Contacts.docx");
    fs::write(&path, CONTACTS).unwrap();
    let mut b = batch(dir, &["Contacts.docx"], [true; 7]);
    let p = Progress::default();
    b.scan(&p, Err("no-ocr"));
    assert_eq!(b.files[0].error, None);
    let doc = b.files[0].pages[0].as_mut().unwrap();
    let hits = doc
        .hits
        .iter()
        .map(|h| &doc.text[h.range.clone()])
        .collect::<Vec<_>>();
    assert_eq!(hits.iter().filter(|v| **v == "same@example.org").count(), 2);
    for expected in [
        "splitSecret@example.org",
        "one@table.example",
        "nested@table.example",
        "shared@header.example",
        "first@header.example",
        "contact@footer.example",
        "check@footnote.example",
        "final@endnote.example",
        "hidden@demo.example",
    ] {
        assert_eq!(
            hits.iter().filter(|v| **v == expected).count(),
            1,
            "{expected}"
        );
    }
    let public = hits.iter().rposition(|v| *v == "same@example.org").unwrap();
    doc.hits[public].selected = false;
    doc.reviewed = true;
    assert_eq!(doc.search("same@example.org"), Ok(0));
    assert!(doc.reviewed && !doc.hits[public].selected);
    assert_eq!(doc.search("Secret@example"), Ok(1));
    assert!(!doc.reviewed);
    assert_eq!(doc.search("Billing\none"), Ok(0));
    doc.reviewed = true;
    let expected = doc.after("[REDACTED]");
    assert!(expected.contains("Contact   [REDACTED]   confirmed"));
    assert!(expected.contains("Private   [REDACTED]\nPublic   same@example.org"));
    assert!(
        expected.contains("Keep this comment anchor")
            && expected.contains("Open directory")
            && expected.contains("KeepHidden")
    );
    b.apply(&p);
    assert_eq!(b.files[0].error, None);
    let out = &b.files[0].output.as_ref().unwrap().0;
    evidence(&path, out);
    let data = fs::read(out).unwrap();
    assert_eq!(read(&data, &p, true).unwrap().1, expected);
    assert_eq!(fs::read(path).unwrap(), CONTACTS);
    let mut archive = ZipArchive::new(Cursor::new(data)).unwrap();
    let mut root = String::new();
    archive
        .by_name("_rels/.rels")
        .unwrap()
        .read_to_string(&mut root)
        .unwrap();
    assert!(root.contains(r#"Target="word/document.xml""#));
    for i in 0..archive.len() {
        let mut part = archive.by_index(i).unwrap();
        let mut xml = String::new();
        part.read_to_string(&mut xml).unwrap();
        for bad in [
            "Canary",
            "docProps",
            "comments",
            "thumbnail",
            "commentRange",
            "commentReference",
            "splitSecret",
            "@table.example",
            "hidden@demo",
            "@header.example",
            "@footer.example",
            "@footnote.example",
            "@endnote.example",
            "hyperlink",
        ] {
            assert!(!xml.contains(bad), "{bad}");
        }
    }
}

#[test]
fn redaction_docx_snapshot_cancel_source_change_retry_and_collision() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let names = ["Persian.docx", "Letter.docx", "Unselected.docx"];
    for (name, data) in names.into_iter().zip([PERSIAN, LETTER, LETTER]) {
        fs::write(dir.join(name), data).unwrap();
    }
    let mut b = batch(dir, &names, [true; 7]);
    b.preferences.marker = "[MASK]".into();
    let p = Progress::default();
    b.scanner(None).run(&p, Ok(None), |i, event| {
        if let ScanEvent::Complete(n, d) = event {
            b.files[i].scanned(n, d);
            p.cancel.store(true, Relaxed)
        }
    });
    let d = b.files[0].pages[0].as_mut().unwrap();
    assert!(
        d.hits
            .iter()
            .any(|h| &d.text[h.range.clone()] == "۰۱۲۳۴۵۶۷۸۹")
    );
    assert_eq!(d.search("می‌روم"), Ok(1));
    d.reviewed = true;
    assert!(b.files[1].pending());
    p.cancel.store(false, Relaxed);
    b.scan(&p, Ok(None));
    assert!(b.files[0].reviewed());
    for f in &mut b.files[1..] {
        f.pages[0].as_mut().unwrap().reviewed = true;
    }
    b.files[2].pages[0].as_mut().unwrap().hits[0].selected = false;
    fs::create_dir_all(&b.results).unwrap();
    let collision = b.results.join("Persian - Redacted.docx");
    fs::write(&collision, b"keep").unwrap();
    fs::write(dir.join(names[1]), PERSIAN).unwrap();
    p.cancel.store(true, Relaxed);
    b.apply(&p);
    assert!(b.files.iter().all(|e| e.output.is_none()));
    p.cancel.store(false, Relaxed);
    b.apply(&p);
    let out = b.files[0].output.as_ref().unwrap().0.clone();
    assert_eq!(fs::read(collision).unwrap(), b"keep");
    let text = read(&fs::read(&out).unwrap(), &p, true).unwrap().1;
    assert!(text.contains("سند آزمایشی   [MASK] ۱۲۳ و Latin 2026"));
    assert!(text.contains("تماس [MASK]"));
    evidence(&dir.join(names[0]), &out);
    assert_eq!(b.files[1].error, Some(CHANGED));
    assert!(b.files[1].pending() && !b.files[1].reviewed());
    assert!(b.files[2].output.is_none());
    fs::write(dir.join(names[1]), LETTER).unwrap();
    b.resume(&p, Ok(None), Some(1));
    b.files[1].pages[0].as_mut().unwrap().reviewed = true;
    b.apply(&p);
    assert_eq!(b.files[0].output.as_ref().unwrap().0, out);
    assert_eq!(fs::read_dir(&b.results).unwrap().count(), 3);
    evidence(&dir.join(names[1]), &b.files[1].output.as_ref().unwrap().0);
}

#[test]
fn redaction_docx_rejects_unsupported_content_without_publishing() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    for (tag, err) in [
        ("drawing", "drawing"),
        ("pict", "drawing"),
        ("txbxContent", "drawing"),
        ("chart", "drawing"),
        ("diagram", "drawing"),
        ("object", "embed"),
        ("altChunk", "embed"),
        ("OLEObject", "embed"),
        ("ins", "revisions"),
        ("del", "revisions"),
        ("trackRevisions", "revisions"),
        ("rPrChange", "revisions"),
        ("fldSimple", "field"),
        ("fldChar", "field"),
        ("instrText", "field"),
        ("dataBinding", "field"),
        ("customXml", "xml"),
        ("alien", "unknown"),
    ] {
        let file = replace_part("</w:body>", &format!("<w:{tag}/></w:body>"));
        fs::write(dir.join("Bad.docx"), file).unwrap();
        let mut b = batch(dir, &["Bad.docx", "Letter.docx"], [true; 7]);
        fs::write(dir.join("Letter.docx"), LETTER).unwrap();
        b.scan(&Progress::default(), Ok(None));
        assert_eq!(
            b.files[0].error.unwrap(),
            format!("red-word-{err}"),
            "{tag}"
        );
        assert!(b.files[0].pending() && b.files[0].output.is_none() && !b.files[1].pending());
        assert!(!b.can_apply());
    }
}

#[test]
fn redaction_docx_checks_package_structure_and_limits() {
    let p = Progress::default();
    let error = |data: &[u8]| read(data, &p, false).err().unwrap();
    assert_eq!(
        error(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"),
        "red-word-locked"
    );
    for (from, to, key) in [
        (
            "wordprocessingml.document.main",
            "wordprocessingml.document.macroEnabled.main",
            "red-word-macro",
        ),
        ("word/document.xml", "../document.xml", "red-word-invalid"),
        (
            "<w:document ",
            r#"<!DOCTYPE doc [<!ENTITY x SYSTEM "file:///unread">]><w:document "#,
            "red-word-invalid",
        ),
        ("<w:body>", "<w:body><w:missing>", "red-word-invalid"),
        ("word/document.xml", "word/missing.xml", "red-word-invalid"),
        (
            "relationships/officeDocument",
            "relationships/digital-signature",
            "red-word-signed",
        ),
        (
            "relationships/officeDocument",
            "relationships/unrecognized",
            "red-word-unknown",
        ),
    ] {
        assert_eq!(error(&replace_part(from, to)), key, "{from}");
    }
    for (path, key) in [
        ("word/DOCUMENT.xml", "red-word-invalid"),
        ("customXml/item1.xml", "red-word-xml"),
        ("_xmlsignatures/sig1.xml", "red-word-signed"),
        ("word/vbaProject.bin", "red-word-macro"),
        ("../word.xml", "red-word-invalid"),
    ] {
        assert_eq!(
            error(&altered(LETTER, |v| v.push((path.into(), "".into())))),
            key
        );
    }
    let deep = format!("{}{}", "<w:dir>".repeat(65), "</w:dir>".repeat(65));
    assert_eq!(error(&replace_part("Studio brief", &deep)), LIMIT);
    assert_eq!(
        error(&replace_part("Studio brief", &"a".repeat(MAX_TEXT + 1))),
        LIMIT
    );
    let strict = altered(LETTER, |v| {
        for (_, s) in v {
            *s = s
                .replace(
                    "schemas.openxmlformats.org/wordprocessingml/2006/main",
                    "purl.oclc.org/ooxml/wordprocessingml/main",
                )
                .replace(
                    "schemas.openxmlformats.org/officeDocument/2006/relationships",
                    "purl.oclc.org/ooxml/officeDocument/relationships",
                )
        }
    });
    assert!(read(&strict, &p, false).is_ok());
}

#[test]
fn redaction_docx_mixed_batch_keeps_unselected_hidden_text() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let names = ["Contacts.docx", "Studio.pdf", "Receipt.png", "Notes.md"];
    let input = |i: usize| dir.path().join(names[i]);
    fs::write(input(0), CONTACTS).unwrap();
    fs::write(input(1), PDF).unwrap();
    fs::copy("tests/ocr/en.png", input(2)).unwrap();
    fs::write(input(3), "# Document\nteam@example.org").unwrap();
    let mut b = batch(dir.path(), &names, [false; 7]);
    let p = Progress::default();
    b.scan(&p, Ok(None));
    assert_eq!(b.files[1].pages.len(), 4);
    for (i, f) in b.files.iter_mut().enumerate() {
        assert_eq!(f.error, None);
        let doc = f.pages[0].as_mut().unwrap();
        match i {
            0 => {
                assert_eq!(doc.search("Billingone"), Ok(0));
                assert_eq!(doc.search("splitSecret@example.org"), Ok(1));
            }
            3 => assert_eq!(doc.search("team@example.org"), Ok(1)),
            _ => doc.manual([0, 0, 2, 2]).unwrap(),
        }
        for page in &mut f.pages {
            page.as_mut().unwrap().reviewed = true;
        }
    }
    assert!(b.can_apply());
    b.apply(&p);
    b.apply(&p);
    for (i, f) in b.files.iter().enumerate() {
        assert_eq!(f.error, None);
        let path = &f.output.as_ref().unwrap().0;
        assert_eq!(path.extension(), input(i).extension());
        if i == 0 {
            let text = read(&fs::read(path).unwrap(), &p, true).unwrap().1;
            assert!(text.contains("hidden@demo.example KeepHidden"));
            assert!(!text.contains("splitSecret"));
        }
    }
    assert_eq!(fs::read_dir(&b.results).unwrap().count(), 4);
}

#[test]
fn redaction_docx_ambiguous_names_references_and_boundaries() {
    let p = Progress::default();
    let error = |data: &[u8]| read(data, &p, false).err().unwrap();
    let mut duplicate = altered(LETTER, |v| v.push(("word/Document.xml".into(), "".into())));
    let name = b"word/Document.xml";
    for i in 0..=duplicate.len() - name.len() {
        if duplicate[i..].starts_with(name) {
            duplicate[i + 5] = b'd';
        }
    }
    assert_eq!(error(&duplicate), "red-word-invalid");
    let many = altered(LETTER, |v| {
        for i in 0..512 {
            v.push((format!("extra{i}"), String::new()));
        }
    });
    assert_eq!(error(&many), LIMIT);
    for (from, to) in [
        ("<w:document ", "<!DOCTYPE document><w:document "),
        ("</w:p>", r#"<w:commentReference w:id="99"/></w:p>"#),
        (
            "</w:p>",
            r#"<w:r><w:footnoteReference w:id="99"/></w:r></w:p>"#,
        ),
        (
            "</w:body>",
            r#"<w:sectPr><w:headerReference r:id="broken"/></w:sectPr></w:body>"#,
        ),
    ] {
        assert_eq!(error(&replace_part(from, to)), "red-word-invalid", "{to}");
    }
    let text = replace_part("Studio brief", "hello@");
    let separate = altered(&text, |v| {
        for (_, s) in v {
            *s = s.replace("To   team@example.org", "example.org")
        }
    });
    let text = read(&separate, &p, false).unwrap().1;
    assert!(detect::find(&text, [true; 7], &p).unwrap().is_empty());
}

#[test]
fn redaction_docx_settings_reference_notes_and_structural_extensions() {
    let with_settings = |reference| {
        altered(LETTER, |parts| {
            let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
            let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
            let types = &mut parts
                .iter_mut()
                .find(|(k, _)| k == "[Content_Types].xml")
                .unwrap()
                .1;
            let mut links = String::new();
            for kind in ["settings", "footnotes"] {
                let path = format!("word/{kind}.xml");
                *types=types.replace("</Types>", &format!(r#"<Override PartName="/{path}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml"/></Types>"#));
                links.push_str(&format!(
                    r#"<Relationship Id="{kind}" Type="{rel}/{kind}" Target="{kind}.xml"/>"#
                ));
            }
            parts.push(("word/_rels/document.xml.rels".into(),format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{links}</Relationships>"#)));
            parts.push(("word/settings.xml".into(),format!(r#"<w:settings xmlns:w="{w}" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><w:trackRevisions w:val="false"/><w:footnotePr><w:footnote w:id="{reference}"/></w:footnotePr><m:mathPr><m:mathFont m:val="Cambria Math"/></m:mathPr></w:settings>"#)));
            parts.push(("word/footnotes.xml".into(),format!(r#"<w:footnotes xmlns:w="{w}"><w:footnote w:id="0" w:type="separator"><w:p><w:r><w:separator/></w:r></w:p></w:footnote></w:footnotes>"#)));
        })
    };
    let p = Progress::default();
    assert!(read(&with_settings(0), &p, false).is_ok());
    assert_eq!(
        read(&with_settings(99), &p, false).err(),
        Some("red-word-invalid")
    );
}

#[test]
fn redaction_docx_unicode_boundaries_limits_and_serialized_edits() {
    let dir = tempfile::tempdir().unwrap();
    let p = Progress::default();
    let write = |bytes| fs::write(dir.path().join("Letter.docx"), bytes).unwrap();
    let edited = altered(LETTER, |parts| {
        for (_, xml) in parts {
            *xml = xml
                .replace("<w:p>", r#"<w:p w:rsidR="04434ABC">"#)
                .replace(r#"xml:space="preserve""#, r#"xml:space="default""#);
        }
    });
    write(edited);
    let mut b = batch(dir.path(), &["Letter.docx"], [false; 7]);
    b.scan(&p, Ok(None));
    let doc = b.files[0].pages[0].as_mut().unwrap();
    assert_eq!(doc.search("spaces & this"), Ok(1));
    assert!(doc.mark_selection(1..20).is_err());
    doc.reviewed = true;
    b.apply(&p);
    let file = fs::File::open(&b.files[0].output.as_ref().unwrap().0).unwrap();
    let mut xml = String::new();
    ZipArchive::new(file)
        .unwrap()
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains(r#"xml:space="preserve">Keep  these [REDACTED] line"#));
    assert!(!xml.contains("rsidR"));

    write(replace_part(
        "Studio brief",
        &"one@example.org ".repeat(MAX_FINDINGS + 1),
    ));
    let mut b = batch(dir.path(), &["Letter.docx"], [true; 7]);
    b.scan(&p, Ok(None));
    assert_eq!(b.files[0].error, Some(LIMIT));
    assert!(!b.can_apply() && b.files[0].pending());
}

#[test]
fn redaction_text_mark_crosses_docx_runs_and_reaccepts_only_one_range() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Contacts.docx");
    fs::write(&path, CONTACTS).unwrap();
    let mut b = batch(dir.path(), &["Contacts.docx"], [false; 7]);
    let progress = Progress::default();
    b.scan(&progress, Err("no-ocr"));
    let doc = b.files[0].pages[0].as_mut().unwrap();
    let repeat = "same@example.org";
    let at = doc.text.rfind(repeat).unwrap();
    let selected = at..at + repeat.len();
    doc.reviewed = true;
    assert_eq!(doc.mark_selection(selected.clone()), Ok(0));
    assert!(!doc.reviewed);
    assert_eq!(doc.hits.len(), 1);
    assert_eq!(doc.hits[0].range, selected);
    doc.reviewed = true;
    assert_eq!(doc.mark_selection(selected.clone()), Ok(0));
    assert!(doc.reviewed);
    assert_eq!(doc.search(repeat), Ok(1));
    for hit in &mut doc.hits {
        hit.selected = false;
    }
    doc.reviewed = true;
    assert_eq!(doc.search(repeat), Ok(0));
    assert!(doc.reviewed && doc.selected() == 0);
    assert_eq!(doc.mark_selection(selected), Ok(0));
    assert!(!doc.reviewed && doc.hits[0].selected && !doc.hits[1].selected);
    let at = doc.text.find("Secret@example").unwrap();
    assert_eq!(doc.mark_selection(at..at + "Secret@example".len()), Ok(2));
    assert_eq!(doc.hits.len(), 3);
    doc.reviewed = true;
    b.apply(&progress);
    let bytes = fs::read(&b.files[0].output.as_ref().unwrap().0).unwrap();
    let out = read(&bytes, &progress, true).unwrap().1;
    assert!(out.contains("split[REDACTED].org"));
    assert!(out.contains("Private   same@example.org\nPublic   [REDACTED]"));
    assert_eq!(fs::read(path).unwrap(), CONTACTS);
}
