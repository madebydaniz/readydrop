use super::*;
use std::fs;

impl Batch {
    fn scan(&mut self, p: &Progress, models: Result<Option<&Path>>) {
        self.resume(p, models, None)
    }
    fn resume(&mut self, p: &Progress, models: Result<Option<&Path>>, only: Option<usize>) {
        self.scanner(only).run(p, models, |i, result| match result {
            ScanEvent::Pages(count) => self.files[i].set_count(count),
            ScanEvent::Complete(n, file) => self.files[i].scanned(n, file),
            _ => (),
        })
    }
}

fn batch(dir: &Path, names: &[&str], enabled: Flags) -> Batch {
    let results = dir.join("Results");
    Batch::new(
        names
            .iter()
            .map(|name| Source {
                path: dir.join(name),
                content: Default::default(),
                directory: false,
                reference: Default::default(),
            })
            .collect(),
        Preferences {
            enabled,
            ..Default::default()
        },
        Default::default(),
        String::new(),
        results.clone(),
        Delivery::Results(results),
    )
}
fn evidence(input: &Path, out: &Path) {
    if let Some(dir) = std::env::var_os("RD_REVIEW") {
        for path in [input, out] {
            fs::copy(path, Path::new(&dir).join(path.file_name().unwrap())).unwrap();
        }
    }
}

#[test]
fn positive_and_negative_cases_preserve_source_ranges() {
    for (id, source, value, negative) in [
        (
            0,
            "<demo+1@example.org>",
            "demo+1@example.org",
            "a@localhost",
        ),
        (
            1,
            "شماره +۹۸ ۹۱۲ ۱۲۳ ۴۵۶۷",
            "+۹۸ ۹۱۲ ۱۲۳ ۴۵۶۷",
            "2025-11-22",
        ),
        (
            2,
            "کارت ۴۱۱۱ ۱۱۱۱ ۱۱۱۱ ۱۱۱۱",
            "۴۱۱۱ ۱۱۱۱ ۱۱۱۱ ۱۱۱۱",
            "4111111111111112",
        ),
        (
            3,
            "DE89 3704 0044 0532 0130 00 end",
            "DE89 3704 0044 0532 0130 00",
            "DE89370400440532013001",
        ),
        (4, "Peer 192.0.2.1", "192.0.2.1", "999.999.999.1"),
        (4, "[2001:db8::1]", "2001:db8::1", "1234:xyz::7x"),
        (5, "Bearer abcdef0123456", "abcdef0123456", "Bearer short"),
        (
            5,
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "a_random_identifier",
        ),
        (6, "رمز عبور: 'متن ۳'", "متن ۳", "password policy"),
        (6, "Passwort=test", "test", "Passwort: "),
    ] {
        let mut flags = [false; 7];
        flags[id] = true;
        let p = Progress::default();
        let hits = detect::find(source, flags, &p).unwrap();
        assert_eq!(hits.len(), 1, "category {id}");
        assert_eq!(&source[hits[0].1.clone()], value);
        assert!(
            detect::find(negative, flags, &p).unwrap().is_empty(),
            "category {id}"
        );
    }
}
#[test]
fn markdown_source_review_output_and_exact_search() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("notes.md");
    let source = "---\r\nemail: qa@example.org\r\n---\r\n# Project\n- می‌روم ۱۲\n|qa@example.org|\n```\npassword: FAKE_VALUE\n```\n[qa@example.org](https://example.org/qa@example.org)\n![qa@example.org](asset.png)\n<!-- qa@example.org -->\nمی‌روم ۱۲\n";
    fs::write(&path, source).unwrap();
    let mut b = batch(root.path(), &["notes.md"], [true; 7]);
    let p = Progress::default();
    b.scan(&p, Ok(None));
    assert!(!b.can_apply());
    let doc = b.files[0].pages[0].as_mut().unwrap();
    assert_eq!(doc.selected(), 7);
    assert_eq!(doc.search("می‌روم ۱۲").unwrap(), 2);
    doc.reviewed = true;
    for phrase in ["می‌روم ۱۲", "", "not present"] {
        assert_eq!(doc.search(phrase).unwrap(), 0);
        assert!(doc.reviewed);
    }
    assert_eq!(doc.selected(), 9);
    for hit in &mut doc.hits {
        hit.selected = false;
    }
    assert_eq!(doc.after("[REDACTED]"), source);
    for hit in &mut doc.hits {
        hit.selected = true;
    }
    doc.hits.last_mut().unwrap().selected = false;
    doc.reviewed = true;
    b.apply(&p);
    let out = &b.files[0].output.as_ref().unwrap().0;
    let s = fs::read_to_string(out).unwrap();
    assert!(s.starts_with("---\r\nemail: \"[REDACTED]\"\r\n---\r\n# Project"));
    assert!(s.contains("password: [REDACTED]") && s.contains("<!-- [REDACTED] -->"));
    assert!(!s.contains("qa@example.org") && !s.contains("FAKE_VALUE"));
    assert!(s.contains("https://example.org/%5BREDACTED%5D") && s.contains("](asset.png)"));
    assert_eq!(s.matches("می‌روم ۱۲").count(), 1);
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    evidence(&path, out);
}
#[test]
fn transparent_image_and_ocr_coordinate_mapping() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("alpha.png");
    let color = image::Rgba([92u8, 120, 88, 10]);
    image::RgbaImage::from_pixel(100, 50, color)
        .save(&path)
        .unwrap();
    let mut b = batch(root.path(), &["alpha.png"], [false; 7]);
    let p = Progress::default();
    b.scan(&p, Ok(None));
    let doc = b.files[0].pages[0].as_mut().unwrap();
    doc.manual([20, 5, 50, 45]).unwrap();
    doc.reviewed = true;
    b.apply(&p);
    let out = &b.files[0].output.as_ref().unwrap().0;
    let image = image::open(out).unwrap().into_rgba8();
    for (x, y, c) in image.enumerate_pixels() {
        assert_eq!(
            *c,
            if (20..50).contains(&x) && (5..45).contains(&y) {
                image::Rgba([0, 0, 0, 255])
            } else {
                color
            }
        );
    }
    evidence(&path, out);
    let mut text = String::new();
    let words = transcribe(
        ocr::Placement {
            matrix: [200., 0., 0., 100., 0., 0.],
            rows: vec![vec![ocr::Word {
                word: "code".into(),
                x: 44,
                y: 14,
                w: 52,
                h: 72,
                native: false,
            }]],
        },
        [100, 50],
        &mut text,
    )
    .unwrap();
    assert_eq!(words[0], (0..4, [20, 5, 50, 45]));
}
#[test]
fn oriented_jpeg_removes_private_chunks_and_keeps_source() {
    use image::ImageEncoder;
    let root = tempfile::tempdir().unwrap();
    let mut bytes = vec![];
    let mut enc = image::codecs::jpeg::JpegEncoder::new(&mut bytes);
    let mut exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
    exif.extend(b"THUMBNAIL_PRIVATE");
    enc.set_exif_metadata(exif).unwrap();
    enc.write_image(
        &vec![176; 60 * 40 * 3],
        60,
        40,
        image::ExtendedColorType::Rgb8,
    )
    .unwrap();
    let path = root.path().join("rotated.jpg");
    fs::write(&path, &bytes).unwrap();
    let mut b = batch(root.path(), &["rotated.jpg"], [false; 7]);
    let p = Progress::default();
    b.scan(&p, Ok(None));
    let doc = b.files[0].pages[0].as_mut().unwrap();
    assert_eq!(doc.picture.as_ref().unwrap().size, [40, 60]);
    doc.manual([0, 40, 40, 60]).unwrap();
    doc.reviewed = true;
    b.apply(&p);
    let out = &b.files[0].output.as_ref().unwrap().0;
    let pixels = image::open(out).unwrap().into_rgba8();
    assert_eq!(pixels.dimensions(), (40, 60));
    assert_eq!(pixels.get_pixel(30, 50).0, [0, 0, 0, 255]);
    assert!(pixels.get_pixel(30, 30).0[0] > 100);
    let png = fs::read(out).unwrap();
    for tag in ["eXIf", "iTXt", "tEXt", "THUMBNAIL_PRIVATE", "iCCP"] {
        assert!(!png.windows(tag.len()).any(|s| s == tag.as_bytes()))
    }
    assert_eq!(fs::read(&path).unwrap(), bytes);
    evidence(&path, out);
}
#[test]
fn cancel_change_partial_publication_rescan_and_retry() {
    let root = tempfile::tempdir().unwrap();
    let names = ["one.md", "two.md"];
    for name in names {
        fs::write(root.path().join(name), "password: demo").unwrap()
    }
    let mut b = batch(root.path(), &names, [true; 7]);
    let p = Progress::default();
    b.scan(&p, Ok(None));
    for e in &mut b.files {
        e.pages[0].as_mut().unwrap().reviewed = true
    }
    p.cancel.store(true, Relaxed);
    b.apply(&p);
    assert!(!b.results.exists());
    p.cancel.store(false, Relaxed);
    fs::create_dir(&b.results).unwrap();
    fs::write(b.results.join("one - Redacted.md"), "prior").unwrap();
    fs::write(root.path().join("two.md"), "password: changed").unwrap();
    b.apply(&p);
    let first = b.files[0].output.clone().unwrap();
    assert_eq!(b.files[1].error, Some(CHANGED));
    assert!(b.files[1].pages[0].is_none());
    assert_eq!(
        fs::read_to_string(b.results.join("one - Redacted.md")).unwrap(),
        "prior"
    );
    b.scan(&p, Ok(None));
    assert!(b.files[1].pages[0].is_none());
    b.resume(&p, Ok(None), Some(1));
    assert!(!b.can_apply());
    b.files[1].pages[0].as_mut().unwrap().reviewed = true;
    b.apply(&p);
    b.apply(&p);
    assert!(b.files[1].output.is_some());
    assert_eq!(b.files[0].output, Some(first));
    assert_eq!(fs::read_dir(&b.results).unwrap().count(), 3);
}
#[test]
fn local_ocr_real_image_to_review_to_png() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("receipt.png");
    fs::copy("tests/ocr/en.png", &path).unwrap();
    let mut b = batch(root.path(), &["receipt.png"], [true; 7]);
    b.query = "4827".into();
    let p = Progress::default();
    b.scan(&p, Ok(None));
    assert_eq!(b.files[0].error, None);
    let doc = b.files[0].pages[0].as_mut().unwrap();
    let id = doc.hits.iter().position(|h| h.category == CUSTOM).unwrap();
    let rect = doc.hits[id].boxes[0];
    assert!(doc.partial_word(&doc.hits[id]));
    assert!(!doc.hits[id].selected);
    doc.hits[id].selected = true;
    assert!(doc.confirm(true));
    b.apply(&p);
    let out = &b.files[0].output.as_ref().unwrap().0;
    let pixels = image::open(out).unwrap().into_rgba8();
    for y in rect[1]..rect[3] {
        for x in rect[0]..rect[2] {
            assert_eq!(pixels.get_pixel(x, y).0, [0, 0, 0, 255])
        }
    }
    evidence(&path, out);
}
#[test]
fn webp_manual_only_folder_failure_then_retry() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("manual.webp");
    fs::copy("tests/ocr/alpha.webp", &input).unwrap();
    let bytes = fs::read(&input).unwrap();
    let mut batch = batch(dir.path(), &["manual.webp"], [false; 7]);
    let folder = dir.path().join("chosen");
    batch.destination = Delivery::Folder(folder.clone());
    let p = Progress::default();
    batch.scan(&p, Err("ocr-language-missing"));
    let doc = batch.files[0].pages[0].as_mut().unwrap();
    assert!(doc.hits.is_empty());
    doc.manual([0, 0, 1, 1]).unwrap();
    doc.reviewed = true;
    batch.apply(&p);
    assert_eq!(batch.files[0].error, Some("flow-write"));
    fs::create_dir(&folder).unwrap();
    batch.apply(&p);
    batch.apply(&p);
    let output = folder.join("manual - Redacted.png");
    assert_eq!(
        image::open(&output).unwrap().to_rgba8().get_pixel(0, 0).0,
        [0, 0, 0, 255]
    );
    assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
    assert_eq!(fs::read(&input).unwrap(), bytes);
    evidence(&input, &output);
}

#[test]
fn malformed_utf8_and_invalid_markers_do_not_publish() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("bad.md"), [0xff, 0xbe]).unwrap();
    let mut b = batch(dir.path(), &["bad.md"], [true; 7]);
    b.scan(&Progress::default(), Ok(None));
    assert_eq!(b.files[0].error, Some(INVALID));
    assert!(!b.can_apply());
    for marker in ["", "  ", "<!--", "a\nb", "[click](url)"] {
        b.preferences.marker = marker.into();
        assert!(!b.preferences.valid());
    }
}

#[test]
fn cancelled_scan_keeps_decisions_and_only_scans_pending_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = batch(dir.path(), &["first.md", "next.md", "broken.md"], [true; 7]);
    for e in &b.files[..2] {
        fs::write(&e.source.path, "qa@example.org").unwrap();
    }
    let p = Progress::default();
    b.scanner(None).run(&p, Ok(None), |i, item| {
        assert_eq!(i, 0);
        let ScanEvent::Complete(0, item) = item else {
            panic!("unexpected preview for text")
        };
        let mut first = item.unwrap();
        first.reviewed = true;
        b.files[i].scanned(0, Ok(first));
        assert!(!b.can_apply(), "remaining inputs still need a scan");
        b.files[i].pages[0].as_mut().unwrap().hits[0].selected = false;
        p.cancel.store(true, Relaxed);
    });
    assert_eq!(p.done.load(Relaxed), 1);
    b.scan(&p, Ok(None));
    assert!(b.files[1].pages[0].is_none());
    p.cancel.store(false, Relaxed);
    b.scan(&p, Ok(None));
    assert_eq!(b.files[1].pages[0].as_ref().unwrap().selected(), 1);
    assert!(b.files[2].error.is_some());
    fs::write(&b.files[2].source.path, "new").unwrap();
    b.resume(&p, Ok(None), Some(2));
    assert!(b.files[2].pages[0].is_some());
    let first = b.files[0].pages[0].as_ref().unwrap();
    assert!(first.reviewed);
    assert_eq!(first.selected(), 0);
}
const PDF: &[u8] = include_bytes!("../../../tests/ocr/redaction.pdf");

#[test]
fn pdf_rejects_unsafe_structures_before_review() {
    use lopdf::{Document, Object, dictionary};
    assert_eq!(pdf::raster::count(PDF), Ok(4));
    assert_eq!(pdf::raster::count(b"%PDF-corrupt"), Err(INVALID));
    for (name, error) in [("locked", "flow-locked"), ("form", "flow-form")] {
        assert_eq!(
            pdf::raster::count(&fs::read(format!("tests/ocr/{name}.pdf")).unwrap()),
            Err(error)
        );
    }
    for (key, value, reason) in [
        (
            "Annots",
            Object::Array(vec![dictionary! {"Type"=>"Annot","Subtype"=>"Text"}.into()]),
            "red-pdf-annotation",
        ),
        ("UserUnit", Object::Integer(3), "red-pdf-scale"),
        ("Type", Object::Name(b"Sig".to_vec()), "red-pdf-signed"),
    ] {
        let mut d = Document::load_mem(PDF).unwrap();
        let id = d.page_iter().next().unwrap();
        if key == "Type" {
            d.add_object(dictionary! {"Type"=>value});
        } else {
            d.get_dictionary_mut(id).unwrap().set(key, value);
        }
        let mut bytes = vec![];
        d.save_to(&mut bytes).unwrap();
        assert_eq!(pdf::raster::count(&bytes), Err(reason));
    }
}

#[test]
fn pdf_review_resume_and_rebuild_visible_pages() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Studio.pdf");
    fs::write(&path, PDF).unwrap();
    let mut b = batch(
        root.path(),
        &["Studio.pdf"],
        [true, false, false, false, false, false, false],
    );
    let p = Progress::default();
    b.scanner(None)
        .run(&p, Err("ocr-language-missing"), |i, event| match event {
            ScanEvent::Pages(count) => {
                assert_eq!(count, 4);
                b.files[i].set_count(count)
            }
            ScanEvent::Complete(n, result) => {
                assert_eq!(n, 0);
                let mut d = result.unwrap();
                assert_eq!(d.hits.len(), 2);
                d.hits[1].selected = false;
                d.reviewed = true;
                b.files[i].scanned(n, Ok(d));
                p.cancel.store(true, Relaxed);
            }
            _ => (),
        });
    assert!(!b.can_apply());
    assert_eq!(b.scanner(None).pending[0].next, 1);
    p.cancel.store(false, Relaxed);
    b.scan(&p, Ok(None));
    let f = &b.files[0];
    assert_eq!(f.error, None);
    assert!(f.pages[0].as_ref().unwrap().reviewed);
    assert_eq!(f.pages[0].as_ref().unwrap().selected(), 1);
    let mut boxes = vec![];
    for (n, item) in b.files[0].pages.iter_mut().enumerate() {
        let d = item.as_mut().unwrap();
        let picture = d.picture.as_ref().unwrap();
        assert_eq!(
            picture.size,
            [[1150, 850], [1300, 940], [775, 1075], [1150, 850]][n]
        );
        if n < 3 {
            assert_eq!(d.selected(), 1, "page {}", n + 1)
        } else {
            for hit in &mut d.hits {
                hit.selected = false
            }
        }
        boxes.push(
            d.hits
                .iter()
                .filter(|h| h.selected)
                .flat_map(|h| h.boxes.iter().copied())
                .collect::<Vec<_>>(),
        );
        if n != 3 {
            assert!(d.confirm(true));
        }
    }
    b.apply(&p);
    assert!(b.files[0].output.is_none());
    assert!(b.files[0].pages[3].as_mut().unwrap().leave_unchanged());
    b.apply(&p);
    assert_eq!(b.files[0].error, None);
    let (out, _) = b.files[0].output.as_ref().unwrap();
    assert_eq!(pdf::raster::count(&fs::read(out).unwrap()), Ok(4));
    assert_eq!(fs::read(&path).unwrap(), PDF);
    assert_eq!(fs::read_dir(&b.results).unwrap().count(), 1);
    evidence(&path, out);
    if let Some(dir) = std::env::var_os("RD_REVIEW") {
        fs::write(
            Path::new(&dir).join("boxes.json"),
            serde_json::to_vec(&boxes).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn pdf_changed_source_invalidates_all_pages_and_retry_skips_successes() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let names = ["one.pdf", "two.pdf"];
    for name in names {
        fs::write(root.path().join(name), PDF).unwrap()
    }
    let mut b = batch(root.path(), &names, [false; 7]);
    let dir = root.path().join("out");
    fs::create_dir(&dir).unwrap();
    b.destination = Delivery::Folder(dir.clone());
    let p = Progress::default();
    b.scan(&p, Ok(None));
    let approve = |e: &mut Entry| {
        assert_eq!(e.error, None);
        e.pages[1]
            .as_mut()
            .unwrap()
            .manual([20, 20, 90, 90])
            .unwrap();
        for d in e.pages.iter_mut().flatten() {
            d.reviewed = true
        }
    };
    for e in &mut b.files {
        approve(e)
    }
    fs::write(root.path().join(names[1]), [PDF, b"\n%changed"].concat()).unwrap();
    b.apply(&p);
    let first = b.files[0].output.clone().unwrap();
    assert_eq!(b.files[1].error, Some(CHANGED));
    assert!(b.files[1].pages.iter().all(Option::is_none));
    b.resume(&p, Ok(None), Some(1));
    approve(&mut b.files[1]);
    b.apply(&p);
    assert_eq!(b.files[0].output, Some(first));
    assert!(b.files[1].output.is_some());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
}
#[test]
fn pdf_invalid_mapping_uses_ocr_and_no_selection_produces_no_copy() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Repair.pdf");
    fs::copy("tests/ocr/searchable/partial-map.pdf", &path).unwrap();
    let mut b = batch(root.path(), &["Repair.pdf"], [true; 7]);
    let p = Progress::default();
    b.scan(&p, Err("ocr-language-missing"));
    assert_eq!(b.files[0].error, Some("ocr-language-missing"));
    b.resume(&p, Ok(None), Some(0));
    let f = &mut b.files[0];
    assert_eq!(f.error, None);
    let doc = f.pages[0].as_mut().unwrap();
    assert!(doc.text.contains("ReadyDrop"));
    assert!(!doc.text.contains('\u{fffd}'));
    doc.reviewed = true;
    assert!(!b.can_apply());
    b.apply(&p);
    assert!(!b.results.exists());
}

#[test]
fn pdf_cancel_during_export_never_publishes_a_prefix() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("Sample.pdf"), PDF).unwrap();
    let mut b = batch(root.path(), &["Sample.pdf"], [false; 7]);
    let p = Progress::default();
    b.scan(&p, Ok(None));
    let f = &mut b.files[0];
    f.pages[0]
        .as_mut()
        .unwrap()
        .manual([30, 40, 160, 80])
        .unwrap();
    for doc in f.pages.iter_mut().flatten() {
        doc.reviewed = true
    }
    let p = Progress::default();
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| b.apply(&p));
        while !worker.is_finished() && p.page.load(Relaxed) < 2 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        p.cancel.store(true, Relaxed);
    });
    assert_eq!(b.files[0].error, Some(job::STOP));
    assert!(b.files[0].output.is_none() && b.files[0].reviewed());
    assert_eq!(fs::read_dir(&b.results).unwrap().count(), 0);
    b.apply(&Progress::default());
    let path = &b.files[0].output.as_ref().unwrap().0;
    assert_eq!(pdf::raster::count(&fs::read(path).unwrap()), Ok(4));
}

mod assisted;
mod docx;
mod patterns;
mod privacy;
mod workbooks;
