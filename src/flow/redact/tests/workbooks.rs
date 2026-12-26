use super::super::xlsx;
use super::docx::altered;
use super::*;
use patterns::search;

const SOURCE: &[u8] = include_bytes!("../../../../tests/redaction/Cases.xlsx");

#[test]
fn redaction_xlsx_cells_have_separate_addresses_and_no_stale_strings() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Cases.xlsx");
    fs::write(&input, SOURCE).unwrap();
    let mut b = batch(dir.path(), &["Cases.xlsx"], [false; 7]);
    let p = Progress::default();
    b.scan(&p, Ok(None));
    let doc = b.files[0].pages[0].as_mut().unwrap();
    let pattern = r"^CASE-(\d{4})$";
    assert_eq!(search(doc, r"(?s)CASE-.*4444").unwrap().matched, 0);
    assert_eq!(doc.search("Cases & notes").unwrap(), 0);
    assert_eq!(doc.search("CASE-1001").unwrap(), 2);
    assert_eq!(search(doc, pattern).unwrap().added, 2);
    let locations: Vec<_> = doc
        .hits
        .iter()
        .map(|h| doc.book.as_ref().unwrap().location(h.range.start))
        .collect();
    for (i, key) in [
        "Cases & notes · A1",
        "Cases & notes · A2",
        "Cases & notes · D1",
        "Archive · A1",
    ]
    .iter()
    .enumerate()
    {
        assert!(locations[i].starts_with(key));
        assert_eq!(locations[i].len() > key.len(), i > 0);
    }
    assert!(doc.mark_selection(0..14).is_err());
    let multi = doc.text.find("first").unwrap();
    assert_eq!(search(doc, r"first\nsecond").unwrap().added, 1);
    let after = doc.book.as_ref().unwrap().labels(doc, true);
    assert_eq!(after[9].0, 9);
    assert_eq!(doc.mark_selection(multi..multi + 12).unwrap(), 4);
    doc.hits[1].selected = false;
    doc.reviewed = true;
    assert_eq!(search(doc, pattern).unwrap().duplicates, 4);
    assert_eq!(doc.search("CASE-1001").unwrap(), 0);
    assert!(doc.reviewed && !doc.hits[1].selected);
    b.apply(&p);
    let out = &b.files[0].output.as_ref().unwrap().0;
    let data = fs::read(out).unwrap();
    let (_, text) = xlsx::read(&data, &p).unwrap();
    assert_eq!(
        text,
        "[REDACTED]\nKeep & check\n42.5\n[REDACTED]\nCASE-1001\n1\nCASE-\n4444\n[REDACTED]\n[REDACTED]\n=literal"
    );
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
    assert!(archive.by_name("xl/sharedStrings.xml").is_err());
    assert_eq!(fs::read(&input).unwrap(), SOURCE);
}

#[test]
fn redaction_xlsx_rejects_formula_cache_links_objects_and_ambiguous_cells() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Cases.xlsx");
    for (old, new, error) in [
        (
            "<v>42.5</v>",
            "<f>1+41.5</f><v>42.5</v>",
            "red-sheet-formula",
        ),
        ("<v>42.5</v>", "<f>SUM(A1)</f>", "red-sheet-formula"),
        ("r=\"C1\"", "r=\"C1\" t=\"str\"", "red-sheet-formula"),
        ("r=\"C1\"", "r=\"B1\"", "red-sheet-invalid"),
        ("r=\"B3\"", "r=\"B4\"", "red-sheet-invalid"),
        (
            "<v>1</v></c><c r=\"B1\"",
            "<v>9</v></c><c r=\"B1\"",
            "red-sheet-invalid",
        ),
        (
            "Target=\"xl/workbook.xml\"",
            "TargetMode=\"External\" Target=\"xl/workbook.xml\"",
            "red-sheet-unsupported",
        ),
        (
            "</sheetData>",
            "</sheetData><drawing/>",
            "red-sheet-unsupported",
        ),
        ("<t>CASE-</t>", "<t>_x000A_</t>", "red-sheet-unsupported"),
    ] {
        let data = altered(SOURCE, |parts| {
            for (_, s) in parts {
                *s = s.replace(old, new)
            }
        });
        fs::write(&input, &data).unwrap();
        let mut b = batch(dir.path(), &["Cases.xlsx"], [true; 7]);
        let p = Progress::default();
        b.scan(&p, Ok(None));
        assert_eq!(b.files[0].error, Some(error), "{old} -> {new}");
        b.apply(&p);
        assert!(b.files[0].output.is_none());
        assert_eq!(fs::read(&input).unwrap(), data);
    }
    for name in [
        "xl/vbaProject.bin",
        "xl/comments1.xml",
        "xl/externalLinks/externalLink1.xml",
    ] {
        let data = altered(SOURCE, |parts| parts.push((name.into(), "data".into())));
        assert!(xlsx::read(&data, &Progress::default()).is_err());
    }
}

#[test]
fn redaction_xlsx_automatic_and_manual_ranges_stay_in_their_cells() {
    let dir = tempfile::tempdir().unwrap();
    let data = altered(SOURCE, |parts| {
        for (_, s) in parts {
            *s = s.replace("Keep &amp; check", "mail@example.org")
        }
    });
    let path = dir.path().join("Sheet.xlsx");
    fs::write(&path, &data).unwrap();
    let mut b = batch(dir.path(), &["Sheet.xlsx"], [true; 7]);
    let p = Progress::default();
    b.scan(&p, Ok(None));
    let doc = b.files[0].pages[0].as_mut().unwrap();
    assert_eq!(search(doc, r"mail@example\.org").unwrap().duplicates, 1);
    let start = doc.text.find("42.5").unwrap();
    doc.mark_selection(start..start + 2).unwrap();
    doc.reviewed = true;
    fs::write(&path, SOURCE).unwrap();
    b.apply(&p);
    assert_eq!(b.files[0].error, Some(CHANGED));
    assert!(b.files[0].output.is_none());
}

#[test]
fn redaction_xlsx_regex_mixed_batch_per_format_evidence() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let names = [
        "Cases.xlsx",
        "Contacts.docx",
        "Summary.md",
        "Notes.txt",
        "Studio.pdf",
        "Receipt.png",
    ];
    let originals: &[&[u8]] = &[
        SOURCE,
        include_bytes!("../../../../tests/redaction/Contacts.docx"),
        b"# Review\nPrivate CASE-1001\nPublic CASE-1002\n",
        "پرونده CASE-۱۲۳۴\nمی‌روم CASE-5678\n".as_bytes(),
        PDF,
        include_bytes!("../../../../tests/ocr/en.png"),
    ];
    for (name, data) in names.iter().zip(originals) {
        fs::write(dir.path().join(name), data).unwrap();
    }
    let mut b = batch(dir.path(), &names, [false; 7]);
    b.query = "enable recognition".into();
    let p = Progress::default();
    b.scan(&p, Ok(None));
    let mut decisions = vec![];
    for (i, page, expr, literal, count, rejected) in [
        (0, 0, r"^CASE-(\d{4})$", "CASE-1001", 4, 2),
        (1, 0, r"([\w.+-]+)@example\.org\b", "same@example.org", 3, 1),
        (2, 0, r"CASE-\d{4}", "CASE-1001", 2, 1),
        (3, 0, r"CASE-\d{4}", "CASE-۱۲۳۴", 2, 1),
        (4, 0, r"studio@example\.org", "studio@example.org", 2, 1),
        (4, 1, r"Scanned|memo", "Scanned", 2, 1),
        (5, 0, r"Invoice|4827", "4827", 2, 0),
    ] {
        let doc = b.files[i].pages[page].as_mut().unwrap();
        assert_eq!(
            search(doc, expr).unwrap().added,
            count,
            "{} page {}",
            names[i],
            page + 1
        );
        for (index, hit) in doc.hits.iter_mut().enumerate() {
            hit.selected = index != rejected;
        }
        assert_eq!(doc.selected(), count - 1);
        assert!(doc.confirm(true));
        assert_eq!(doc.search(literal).unwrap(), 0);
        assert_eq!(search(doc, expr).unwrap().duplicates, count);
        assert!(doc.reviewed && !doc.hits[rejected].selected);
        decisions.push(serde_json::json!({"input":names[i],"page":page+1,"regex":expr,"plain":literal,
            "size":doc.picture.as_ref().map(|pic|pic.size),
            "decisions": doc.hits.iter().map(|h|serde_json::json!({"decision":h.selected,"value":&doc.text[h.range.clone()],"range":h.range,"boxes":h.boxes,"cell":doc.book.as_ref().map(|b|b.location(h.range.start))})).collect::<Vec<_>>()}));
    }
    assert!(
        b.files[4].pages[2..]
            .iter()
            .flatten()
            .all(|d| d.hits.is_empty())
    );
    for doc in b.files[4].pages[2..].iter_mut().flatten() {
        assert!(doc.leave_unchanged());
    }
    assert!(b.can_apply());
    b.apply(&p);
    for ((file, original), name) in b.files.iter().zip(originals).zip(names) {
        assert_eq!(file.error, None, "{name}");
        let out = &file.output.as_ref().unwrap().0;
        assert_ne!(fs::read(out).unwrap(), *original);
        assert_eq!(fs::read(&file.source.path).unwrap(), *original);
        evidence(&file.source.path, out);
    }
    if let Some(dir) = std::env::var_os("RD_REVIEW") {
        fs::write(
            Path::new(&dir).join("decisions.json"),
            serde_json::to_vec_pretty(&decisions).unwrap(),
        )
        .unwrap();
    }
}
