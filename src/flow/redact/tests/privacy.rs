use super::*;

fn scan(dir: &Path, name: &str) -> Batch {
    fs::copy(Path::new("tests/ocr").join(name), dir.join(name)).unwrap();
    let mut b = batch(dir, &[name], [false; 7]);
    b.settings.languages = [true, true, true].into();
    b.preferences.enabled[0] = true;
    b.scan(&Progress::default(), Ok(None));
    assert_eq!(b.files[0].error, None);
    b
}

#[test]
fn logical_native_words_keep_their_own_boxes() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    for (name, pages) in [
        ("rtl-swift.pdf", &[0][..]),
        ("rtl-cairo.pdf", &[0, 3, 4, 7][..]),
    ] {
        let root = tempfile::tempdir().unwrap();
        let mut b = scan(root.path(), name);
        for &n in pages {
            let d = b.files[0].pages[n].as_mut().unwrap();
            assert!(d.text.contains("سلام دنیا"), "{name} {n} {:?}", d.text);
            assert_eq!(d.search("سلام").unwrap(), 1);
            let area = &d.hits.last().unwrap().boxes;
            assert_eq!(area.len(), 1);
            let [x, _, r, _] = area[0];
            let center = if name == "rtl-swift.pdf" { 360 } else { 900 };
            assert!(x < center && center < r && r - x < 155);
            assert_eq!(d.search("سالم").unwrap(), usize::from(n == 7));
        }
    }
}

#[test]
fn recognition_alone_cannot_authorize_a_digit_mask() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let mut b = scan(root.path(), "rtl-scan.pdf");
    let d = b.files[0].pages[0].as_mut().unwrap();
    d.search("۱۲۳").unwrap();
    d.search("۱۳۳").unwrap();
    assert_eq!(d.selected(), 0, "visually unchecked OCR numbers");
    d.manual([96, 420, 200, 488]).unwrap();
    d.reviewed = true;
    b.apply(&Progress::default());
    assert!(b.files[0].output.is_none());
    let d = b.files[0].pages[0].as_mut().unwrap();
    assert!(d.text.contains("۱۲۳"), "{}", d.text);
    assert!(!d.confirm(false));
    assert!(d.confirm(true));
    assert!(d.confirmed());
    d.hits.last_mut().unwrap().boxes[0][0] += 1;
    assert!(!d.confirmed());
    d.invalidate_review();
    assert!(d.confirm(true));
    b.apply(&Progress::default());
    assert!(b.files[0].output.is_some());
}

#[test]
fn ambiguous_digits_do_not_authorize_suggestions_or_unseen_pages() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let mut b = scan(root.path(), "rtl-digits.pdf");
    for d in b.files[0].pages.iter_mut().flatten() {
        assert!(d.needs_inspection());
        d.search("۱۲۳").unwrap();
        d.search("۱۳۳").unwrap();
        assert_eq!(d.selected(), 0);
        let counts = super::patterns::search(d, "[۰-۹]+").unwrap();
        assert!(counts.matched > 0);
        assert!(d.hits.iter().all(|h| !h.selected));
        assert!(!d.confirm(false));
        d.manual([12, 12, 50, 50]).unwrap();
        assert!(d.confirm(true));
        assert_eq!(d.search("۱۲۳").unwrap(), 0);
        assert_eq!(d.search("no such text").unwrap(), 0);
        assert!(d.confirmed());
    }
    assert!(b.can_apply());
    b.files[0].pages[1].as_mut().unwrap().invalidate_review();
    assert!(!b.can_apply());
    b.apply(&Progress::default());
    assert!(b.files[0].output.is_none());
}

#[test]
fn malformed_word_geometry_cannot_be_clamped_into_a_mask() {
    for (x, w) in [(16, 0), (91, 10), (u32::MAX, 1)] {
        let map = ocr::Placement {
            matrix: [100., 0., 0., 100., 0., 0.],
            rows: vec![vec![ocr::Word {
                x,
                y: 3,
                w,
                h: 10,
                word: "test".into(),
                native: false,
            }]],
        };
        assert_eq!(
            transcribe(map, [200, 200], &mut String::new()),
            Err("ocr-layout")
        );
    }
}

#[test]
fn shared_origin_mark_belongs_to_its_base_without_inventing_joiners() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let mut batch = scan(root.path(), "rtl-marks.pdf");
    let d = batch.files[0].pages[0].as_mut().unwrap();
    assert_eq!(d.search("کِتاب").unwrap(), 2);
    assert_ne!(d.hits[0].boxes, d.hits[1].boxes);
    assert_eq!(d.selected(), 0);
}
