use super::*;
use job::{Delivery, Destination, Job};
use std::fs;

fn setup(dir: &Path, names: &[&str]) -> Job {
    let mut plan = Plan {
        files: vec![],
        steps: vec![],
    };
    for name in names {
        let path = dir.join(Path::new(name).file_name().unwrap());
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join(name),
            &path,
        )
        .unwrap();
        plan.files.push(Original::scan(crate::shelf::Source {
            path,
            directory: false,
            content: Default::default(),
            reference: Default::default(),
        }));
    }
    plan.add(Word, Options::default());
    Job {
        plan,
        destination: Destination::Quick(Delivery::Results(dir.into())),
    }
}

fn content(path: &Path) -> String {
    let bytes = fs::read(path).unwrap();
    assert!(validate(&bytes).unwrap());
    let mut pkg = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut xml = String::new();
    pkg.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml
}

#[test]
fn editable_word_batch_structure_and_retry() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let job = setup(
        dir,
        &[
            "word/Report.pdf",
            "markdown/Columns.pdf",
            "ocr/mixed.pdf",
            "ocr/searchable/blank.pdf",
        ],
    );
    let conflict = dir.join("Report.docx");
    fs::write(&conflict, b"existing").unwrap();
    let p = Progress::default();
    let result = job.run(&p, &[]);
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    assert_eq!(result.errors[0].2, "word-empty");
    assert_eq!(result.files.len(), 3);
    let doc = content(&result.files[0].path);
    for marker in [
        "Heading1",
        "<w:b/>",
        "<w:i/>",
        "<w:numPr>",
        "<w:tbl>",
        "<w:drawing>",
        "München",
        "00042",
        "12,40",
        "&amp;",
    ] {
        assert!(doc.contains(marker), "{marker}");
    }
    assert_eq!(doc.matches("<w:tr>").count(), 3);
    assert_eq!(doc.matches("<w:br ").count(), 1);
    let columns = content(&result.files[1].path);
    assert!(columns.rfind("Left").unwrap() < columns.find("Right").unwrap());
    let mixed = content(&result.files[2].path);
    assert_eq!(mixed.matches("<w:br ").count(), 3);
    assert_eq!(mixed.matches("4827").count(), 2);
    assert!(mixed.contains("Reference"));
    assert!(!mixed.contains("<w:drawing>"));
    let retry = job.run(&Progress::default(), &result.files);
    assert_eq!(retry.files.len(), 3);
    for (a, b) in retry.files.iter().zip(&result.files) {
        assert_eq!(a.path, b.path);
    }
    assert_eq!(fs::read(conflict).unwrap(), b"existing");
    assert_eq!(
        fs::read(dir.join("Report.pdf")).unwrap(),
        include_bytes!("../../../tests/word/Report.pdf")
    );
}

#[test]
fn editable_word_saved_flow_to_markdown() {
    let tmp = tempfile::tempdir().unwrap();
    let mut job = setup(tmp.path(), &["markdown/Table.pdf"]);
    job.plan.add(Markdown, Options::default());
    let recipe = job.plan.recipe();
    job.plan.load(&recipe);
    assert_eq!(job.plan.preview()[0].as_ref().unwrap()[0].kind, Kind::Docx);
    assert_eq!(
        job.plan.steps[1].inputs[0].producer(),
        Some(job.plan.steps[0].id)
    );
    job.destination = Destination::Flow {
        dir: tmp.path().into(),
        keep: false,
        replace: false,
    };
    let result = job.run(&Progress::default(), &[]);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert!(
        fs::read_to_string(&result.files[0].path)
            .unwrap()
            .contains("Pine")
    );
}

#[test]
fn editable_word_rtl_and_invalid_input() {
    let tmp = tempfile::tempdir().unwrap();
    let job = setup(tmp.path(), &["ocr/rtl-mixed-id.pdf"]);
    let result = job.run(&Progress::default(), &[]);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let xml = content(&result.files[0].path);
    assert!(xml.contains("<w:bidi/>") && xml.contains("سند") && xml.contains("RD-۴۱-۵۹"));
    assert!(
        !xml.contains("<w:jc "),
        "do not override bidi-relative alignment"
    );
    assert!(validate(b"not a package").is_err());
    assert!(Page::read(&mut u32::MAX.to_le_bytes().as_slice()).is_err());
    assert!(Page::read(&mut &[1, 0, 0, 0][..]).is_err());
}

#[test]
fn editable_word_rejects_locked_changed_missing_and_conflicting_sources() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut job = setup(
        dir,
        &["ocr/locked.pdf", "ocr/native.pdf", "markdown/Conflict.pdf"],
    );
    assert_eq!(job.plan.files[0].info, Err("flow-locked"));
    let path = dir.join("native.pdf");
    let data = fs::read(&path).unwrap();
    assert!(matches!(
        ocr::Document::open(&data, Kind::Pdf(1), Default::default(), Some(dir)),
        Err("ocr-language-missing")
    ));
    fs::write(&path, b"%PDF-1.6 broken").unwrap();
    let result = job.run(&Progress::default(), &[]);
    assert!(result.files.is_empty());
    assert!(
        result.errors.iter().any(|e| e.2 == CHANGED),
        "{:?}",
        result.errors
    );
    assert!(
        result.errors.iter().any(|e| e.2 == "word-conflict"),
        "{:?}",
        result.errors
    );
    job.destination = Destination::Quick(Delivery::InPlace);
    let invalid = job.run(&Progress::default(), &[]);
    assert!(invalid.files.is_empty() && invalid.errors[0].2 == INVALID);
}

#[test]
fn editable_word_document_corpus() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let samples = [
        "word/Report.pdf",
        "markdown/Table.pdf",
        "markdown/Columns.pdf",
        "ocr/scan.pdf",
        "ocr/mixed.pdf",
        "ocr/native.pdf",
        "ocr/searchable/rotated.pdf",
        "ocr/rtl-invoice.pdf",
        "ocr/rtl-mixed-id.pdf",
        "ocr/searchable/languages.pdf",
        "ocr/rtl-cairo.pdf",
        "ocr/rtl-scan.pdf",
    ];
    let mut job = setup(dir, &samples);
    job.plan.steps[0].options.ocr.languages = [true, true, true].into();
    let r = job.run(&Progress::default(), &[]);
    for file in &r.files {
        content(&file.path);
    }
    if let Some(path) = std::env::var_os("RD_WORD_EVIDENCE") {
        fs::create_dir(&path).unwrap();
        for entry in fs::read_dir(dir).unwrap() {
            let file = entry.unwrap();
            fs::copy(file.path(), Path::new(&path).join(file.file_name())).unwrap();
        }
    }
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.files.len(), samples.len());
}

#[test]
fn editable_word_scan_preserves_accents_and_persian_context() {
    let dir = tempfile::tempdir().unwrap();
    let mut job = setup(
        dir.path(),
        &["ocr/rtl-scan.pdf", "ocr/searchable/languages.pdf"],
    );
    job.plan.steps[0].options.ocr.languages = [true, true, true].into();
    let r = job.run(&Progress::default(), &[]);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.files.len(), 2);
    let mut paragraphs = Vec::new();
    for file in r.files {
        let xml = content(&file.path);
        let doc = roxmltree::Document::parse(&xml).unwrap();
        for p in doc.descendants().filter(|n| n.has_tag_name("p")) {
            let text = p
                .descendants()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
                .collect::<String>();
            paragraphs.push((text, p.descendants().any(|n| n.has_tag_name("bidi"))));
        }
    }
    assert!(
        paragraphs
            .iter()
            .any(|(s, rtl)| s.contains("Schöne Grüße aus Wien") && !rtl),
        "{paragraphs:?}"
    );
    assert!(
        paragraphs
            .iter()
            .any(|(s, rtl)| s.contains("این یک متن آزمایشی") && *rtl)
    );
    assert!(paragraphs.iter().any(|(s, _)| s.contains("ReadyDrop 2026")));
    // The scan's number is on the left. Its value is OCR, not a reference correction.
    assert!(
        paragraphs.iter().any(|(s, rtl)| {
            *rtl && s.trim_start().starts_with("سلام دنیا ") && s.ends_with(char::is_numeric)
        }),
        "{paragraphs:?}"
    );
}
