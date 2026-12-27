use super::*;
use job::{Delivery, Destination, Job};
use std::fs;

const WORD: &[u8] = include_bytes!("../../../tests/markdown/Notes.docx");
const EXCEL: &[u8] = include_bytes!("../../../tests/markdown/Budget.xlsx");
const PDF: &[u8] = include_bytes!("../../../tests/ocr/native.pdf");
const SCAN: &[u8] = include_bytes!("../../../tests/ocr/scan.pdf");

fn source(dir: &Path, name: &str, data: &[u8]) -> Original {
    let path = dir.join(name);
    fs::write(&path, data).unwrap();
    Original::scan(crate::shelf::Source {
        path,
        directory: false,
        content: Default::default(),
        reference: Default::default(),
    })
}
fn quick(dir: &Path, files: Vec<Original>) -> Job {
    let mut plan = Plan {
        files,
        steps: vec![],
    };
    plan.add(Markdown, Options::default());
    Job {
        plan,
        destination: Destination::Quick(Delivery::Results(dir.into())),
    }
}

#[test]
fn markdown_installed_documents() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let samples: [(&str, &[u8]); 7] = [
        ("Notes.docx", WORD),
        ("Budget.xlsx", EXCEL),
        ("Native.pdf", PDF),
        ("Scan.pdf", SCAN),
        ("Mixed.pdf", include_bytes!("../../../tests/ocr/mixed.pdf")),
        (
            "Columns.pdf",
            include_bytes!("../../../tests/markdown/Columns.pdf"),
        ),
        (
            "Table.pdf",
            include_bytes!("../../../tests/markdown/Table.pdf"),
        ),
    ];
    let job = quick(
        dir,
        samples
            .iter()
            .map(|(name, data)| source(dir, name, data))
            .collect(),
    );
    let p = Progress::default();
    let report = job.run(&p, &[]);
    for f in &report.files {
        println!(
            "{} {:?}\n{}",
            f.path.file_name().unwrap().to_string_lossy(),
            f.markdown,
            f.preview_markdown().unwrap()
        );
    }
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.files.len(), samples.len());
    for (name, data) in samples {
        assert_eq!(fs::read(dir.join(name)).unwrap(), data)
    }
    let references = [
        include_str!("../../../tests/markdown/expected/Notes.md"),
        include_str!("../../../tests/markdown/expected/Budget.md"),
        include_str!("../../../tests/markdown/expected/Native.md"),
        include_str!("../../../tests/markdown/expected/Scan.md"),
        include_str!("../../../tests/markdown/expected/Mixed.md"),
        include_str!("../../../tests/markdown/expected/Columns.md"),
        include_str!("../../../tests/markdown/expected/Table.md"),
    ];
    for (f, reference) in report.files.iter().zip(references) {
        assert_eq!(
            f.preview_markdown().unwrap(),
            reference.replace("\r\n", "\n"),
            "{}",
            f.path.display()
        );
    }
    assert!(report.files[0].markdown.as_ref().unwrap().contains(&OMIT));
    assert!(
        report.files[1]
            .markdown
            .as_ref()
            .unwrap()
            .contains(&"md-formula")
    );
    assert!(
        !report.files[6]
            .markdown
            .as_ref()
            .unwrap()
            .contains(&"md-recognized")
    );
}

#[test]
fn markdown_cancel_retry_and_sheet_recipe() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut job = quick(
        d,
        vec![
            source(d, "Notes.docx", WORD),
            source(d, "Budget.xlsx", EXCEL),
        ],
    );
    let key = job.plan.files[1].key;
    job.plan.steps[0]
        .sheets
        .insert(key, vec!["Totals".into(), "Internal".into()]);
    let recipe = serde_json::to_string(&job.plan.recipe()).unwrap();
    job.plan.load(&serde_json::from_str(&recipe).unwrap());
    fs::write(d.join("Notes.md"), "existing").unwrap();
    let p = Progress::default();
    p.cancel.store(true, Relaxed);
    let stopped = job.run(&p, &[]);
    assert!(stopped.cancelled && stopped.files.is_empty());
    let p = Progress::default();
    let workbook = d.join("Budget.xlsx");
    let missing = d.join("removed.xlsx");
    fs::rename(&workbook, &missing).unwrap();
    let r = job.run(&p, &[]);
    assert_eq!(r.files.len(), 1);
    assert_eq!(r.errors[0].2, READ);
    fs::rename(missing, workbook).unwrap();
    let retry = job.run(&p, &r.files);
    assert_eq!(retry.files.len(), 2);
    assert_eq!(retry.files[0].path, r.files[0].path);
    assert_eq!(fs::read_to_string(d.join("Notes.md")).unwrap(), "existing");
    let text = retry.files[1].preview_markdown().unwrap();
    assert!(
        text.starts_with("## Internal") && text.contains("## Totals") && !text.contains("Orders")
    );
    assert_eq!(fs::read_dir(d).unwrap().count(), 5);
}

#[test]
fn markdown_rejects_bad_inputs() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, data, key) in [
        ("old.doc", &b"doc"[..], "md-legacy"),
        ("old.XLS", b"x", "md-legacy"),
        ("bad.xlsx", b"PK", "md-invalid"),
        (
            "private.docx",
            b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1",
            "md-locked",
        ),
        (
            "private.pdf",
            include_bytes!("../../../tests/ocr/locked.pdf").as_slice(),
            "flow-locked",
        ),
    ] {
        assert_eq!(source(tmp.path(), name, data).info.unwrap_err(), key);
    }
    assert_eq!(sheets::column("ZZZ"), Err(LIMIT));
    assert!(xml("<!DOCTYPE x [<!ENTITY x 'private'>]><p>&x;</p>").is_err());
    assert!(link("blocked", "file:///tmp/file").is_none());
    assert!(link("blocked", "javascript:alert(1)").is_none());
}

#[test]
fn markdown_pdf_preceding_step_and_ocr_modes() {
    let d = tempfile::tempdir().unwrap();
    let d = d.path();
    let mut plan = Plan {
        files: vec![source(
            d,
            "en.png",
            include_bytes!("../../../tests/ocr/en.png"),
        )],
        steps: vec![],
    };
    plan.add(Images, Options::default());
    plan.add(Markdown, Options::default());
    let job = Job {
        plan,
        destination: Destination::Flow {
            dir: d.into(),
            keep: false,
            replace: false,
        },
    };
    let r = job.run(&Progress::default(), &[]);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.files.len(), 1);
    assert!(r.files[0].preview_markdown().unwrap().contains("4827"));
    let mut job = quick(
        d,
        vec![source(d, "Native.pdf", PDF), source(d, "Scan.pdf", SCAN)],
    );
    job.plan.steps[0].options.markdown.mode = Mode::Off;
    let r = job.run(&Progress::default(), &[]);
    assert_eq!(r.files.len(), 1);
    assert_eq!(r.errors[0].2, "md-empty");
    job.plan.steps[0].options.markdown.mode = Mode::Force;
    let r = job.run(&Progress::default(), &[]);
    assert_eq!(r.files.len(), 2);
    assert!(
        r.files[0]
            .markdown
            .as_ref()
            .unwrap()
            .contains(&"md-recognized")
    );
}

#[test]
fn markdown_rotation_languages_and_selected_sheets() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut job = quick(
        d,
        vec![
            source(
                d,
                "Rotated.pdf",
                include_bytes!("../../../tests/ocr/searchable/rotated.pdf"),
            ),
            source(
                d,
                "Languages.pdf",
                include_bytes!("../../../tests/ocr/searchable/languages.pdf"),
            ),
            source(d, "Budget.xlsx", EXCEL),
        ],
    );
    let s = &mut job.plan.steps[0];
    s.options.ocr.languages = [true, true, true].into();
    s.options.markdown.all = true;
    let r = job.run(&Progress::default(), &[]);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let get = |i: usize| r.files[i].preview_markdown().unwrap();
    assert_eq!(get(0).matches("4827").count(), 4);
    let mixed = get(1);
    println!("Languages.md\n{mixed}");
    assert!(mixed.contains("ReadyDrop") && mixed.contains("2026") && mixed.contains("فارسی"));
    let all = get(2);
    assert!(
        all.find("Orders").unwrap() < all.find("Internal").unwrap()
            && all.find("Internal").unwrap() < all.find("Totals").unwrap()
    );
}

fn package(parts: &[(&str, &str)]) -> Vec<u8> {
    use std::io::Write;
    let mut pkg = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for &(path, body) in parts {
        pkg.start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        pkg.write_all(body.as_bytes()).unwrap();
    }
    pkg.finish().unwrap().into_inner()
}

#[test]
fn markdown_omits_comments_and_hidden_link_targets() {
    let doc = package(&[
        (
            "word/styles.xml",
            r#"<styles>
          <style styleId="secret"><rPr><vanish/></rPr></style>
          <style styleId="derived"><basedOn val="secret"/></style>
        </styles>"#,
        ),
        (
            "word/document.xml",
            r#"<document><body><p>
          <r><t>Visible</t></r><r><commentReference id="0"/></r>
          <hyperlink id="link"><r><rPr><rStyle val="derived"/></rPr><t>Private</t></r></hyperlink>
        </p></body></document>"#,
        ),
        (
            "word/comments.xml",
            "<comments><comment><t>Private</t></comment></comments>",
        ),
        (
            "word/_rels/document.xml.rels",
            r#"<Relationships>
          <Relationship Id="link" TargetMode="External" Target="https://example.org/private"/>
        </Relationships>"#,
        ),
    ]);
    let (text, _) = convert(
        &doc,
        Kind::Docx,
        Options::default(),
        None,
        None,
        &Progress::default(),
    )
    .unwrap();
    assert_eq!(text, b"Visible\n");
}

#[test]
fn markdown_oversize_sheet_never_publishes_partial_workbook() {
    let tmp = tempfile::tempdir().unwrap();
    let data = package(&[
        (
            "xl/workbook.xml",
            r#"<workbook><sheets><sheet name="Budget" id="a"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships><Relationship Id="a" Target="sheet.xml"/></Relationships>"#,
        ),
        (
            "xl/sheet.xml",
            r#"<worksheet><sheetData>
            <row r="1"><c r="A1"><v>7</v></c></row>
            <row r="50001"><c r="A50001"><v>8</v></c></row>
        </sheetData></worksheet>"#,
        ),
    ]);
    let d = tmp.path();
    let report = quick(d, vec![source(d, "Sparse.xlsx", &data)]).run(&Progress::default(), &[]);
    assert_eq!(report.errors[0].2, LIMIT);
    assert!(report.files.is_empty());
    assert_eq!(fs::read_dir(d).unwrap().count(), 1);
    assert_eq!(fs::read(d.join("Sparse.xlsx")).unwrap(), data);
}
fn exported(sample: &str) -> (String, Vec<&'static str>) {
    let dir = tempfile::tempdir().unwrap();
    let data = fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/markdown")
            .join(sample),
    )
    .unwrap();
    let result =
        quick(dir.path(), vec![source(dir.path(), sample, &data)]).run(&Progress::default(), &[]);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let file = &result.files[0];
    let md = file.preview_markdown().unwrap();
    println!("{sample} {:?}\n{md}", file.markdown);
    (md, file.markdown.clone().unwrap())
}

#[test]
fn markdown_custom_number_formats() {
    let (md, warnings) = exported("Formats.xlsx");
    assert_eq!(md.matches("123.45").count(), 6);
    assert!(md.contains("2026-12-24") && warnings.contains(&"md-format"));
}

#[test]
fn markdown_adjacent_runs() {
    let (md, _) = exported("Runs.docx");
    assert!(md.starts_with("**ReadyDrop** *hello* ***می‌روم*** [**Home**]"));
}

#[test]
#[ignore = "Requires Pandoc's GFM reader"]
fn markdown_render_runs_with_gfm() {
    let (md, _) = exported("Runs.docx");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runs.md");
    fs::write(&path, md).unwrap();
    let out = std::process::Command::new("pandoc")
        .args(["-f", "gfm", "-t", "html", "--wrap=none"])
        .arg(path)
        .output()
        .unwrap();
    assert!(out.status.success());
    let html = String::from_utf8(out.stdout).unwrap();
    println!("{html}");
    let doc = xml(&html).unwrap();
    let p = doc.root_element();
    assert_eq!(
        p.descendants()
            .filter(Node::is_text)
            .filter_map(|n| n.text())
            .collect::<String>(),
        "ReadyDrop hello می‌روم Home"
    );
    for (word, tags) in [
        ("ReadyDrop", &["strong"][..]),
        ("hello", &["em"]),
        ("می‌روم", &["strong", "em"]),
        ("Home", &["strong", "a"]),
    ] {
        let run = p
            .descendants()
            .find(|n| n.is_text() && n.text() == Some(word))
            .unwrap();
        assert!(tags.iter().all(|t| run.ancestors().any(|a| named(a, t))));
    }
    assert_eq!(
        attr(child(p, "a").unwrap(), "href"),
        Some("https://example.org/")
    );
}

#[test]
fn markdown_native_ocr_coverage() {
    let (full, _) = exported("Full.pdf");
    let (partial, _) = exported("Partial.pdf");
    assert_eq!(full.matches("4827").count(), 1);
    assert_eq!(partial, full);
}

#[test]
fn markdown_ambiguous_overlap_requires_full_ocr() {
    let dir = tempfile::tempdir().unwrap();
    let data = include_bytes!("../../../tests/markdown/Conflict.pdf");
    let mut job = quick(dir.path(), vec![source(dir.path(), "Conflict.pdf", data)]);
    let result = job.run(&Progress::default(), &[]);
    assert!(result.files.is_empty() && result.errors[0].2 == "md-overlap");
    job.plan.steps[0].options.markdown.mode = Mode::Force;
    let result = job.run(&Progress::default(), &[]);
    assert!(result.files[0].preview_markdown().unwrap().contains("4827"));
}

#[test]
fn markdown_slot_preserves_explicit_empty_and_missing_without_crossing_workbooks() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut job = quick(
        d,
        vec![source(d, "One.xlsx", EXCEL), source(d, "Two.xlsx", EXCEL)],
    );
    let a = job.plan.files[0].key;
    let b = job.plan.files[1].key;
    let slot = Input::Slot(None, 0);
    for names in [vec![], vec!["Gone".to_owned()]] {
        let step = &mut job.plan.steps[0];
        step.inputs = vec![slot, b];
        step.sheets.insert(slot, names.clone());
        step.sheets.insert(b, vec!["Orders".into()]);
        step.toggle_input(a);
        assert!(!step.sheets.contains_key(&slot));
        assert_eq!(step.sheets[&b], ["Orders"]);
        assert_eq!(step.sheets[&a], names);
        if names.is_empty() {
            assert_eq!(step.validate_options(), Err("md-no-sheets"));
        } else {
            let r = job.run(&Progress::default(), &[]);
            assert_eq!(r.errors[0].2, "md-sheets-missing");
        }
    }
}
