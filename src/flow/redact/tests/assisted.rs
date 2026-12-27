use super::*;

fn inspected(name: &str, languages: [bool; 3]) -> Batch {
    let dir = tempfile::tempdir().unwrap();
    fs::copy(Path::new("tests/ocr").join(name), dir.path().join(name)).unwrap();
    let mut b = batch(dir.path(), &[name], [false; 7]);
    b.settings.languages = languages.into();
    b.preferences.enabled[0] = true;
    b.scan(&Progress::default(), Ok(None));
    assert_eq!(b.files[0].error, None);
    b
}

#[test]
fn punctuation_preserves_lexical_identity_and_direction() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let mut errors = Vec::new();
    for file in ["rtl-dejavu.pdf", "rtl-naskh.pdf"] {
        let mut b = inspected(file, [true; 3]);
        for (i, p) in b.files[0].pages.iter_mut().enumerate() {
            let d = p.as_mut().unwrap();
            let (yes, no) = match i {
                8..=11 => ("شماره", "هرامش"),
                12 => ("۱۲۳-۴۵۶", "۴۵۶-۱۲۳"),
                13 => ("۴۵۶-۱۲۳", "۱۲۳-۴۵۶"),
                _ if i % 2 == 0 => ("سلام", "سالم"),
                _ => ("سالم", "سلام"),
            };
            let pos = d.search(yes).unwrap();
            let neg = d.search(no).unwrap();
            let repeat = super::patterns::search(d, &regex::escape(yes)).unwrap();
            if (pos, neg, repeat.matched, repeat.duplicates) != (1, 0, 1, 1) {
                errors.push((file, i + 1, d.text.clone()));
            }
        }
    }
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn latin_only_recognition_needs_visual_review() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let b = inspected("rtl-scan.pdf", [true, false, false]);
    let d = b.files[0].pages[0].as_ref().unwrap();
    assert!(!d.text.is_empty());
    assert!(d.needs_inspection());
}

#[test]
fn no_mask_requires_deliberate_choice() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let mut b = inspected("rtl-digits.pdf", [true; 3]);
    let d = b.files[0].pages[0].as_mut().unwrap();
    assert!(d.search("۱۳۳").unwrap() > 0);
    assert!(!d.confirm(true));
    assert!(!d.confirmed());
    d.reviewed = true;
    assert!(!d.confirmed());
    assert!(d.leave_unchanged() && d.confirmed());
    assert_eq!(d.search("۱۳۳"), Ok(0));
    assert!(d.confirmed());
    d.manual([1, 1, 6, 6]).unwrap();
    assert!(!d.confirmed() && !d.leave_unchanged());
    assert!(d.confirm(true));
    assert!(!b.can_apply());
}

#[test]
fn conflicting_decisions_cannot_authorize_one_region() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let mut b = inspected("rtl-digits.pdf", [true; 3]);
    let d = b.files[0].pages[0].as_mut().unwrap();
    assert_eq!(d.search("۱۳۳").unwrap(), 4);
    assert_eq!(d.hits[0].boxes, d.hits[1].boxes);
    d.hits[0].selected = true;
    assert!(!d.confirm(true));
    assert_eq!(super::patterns::search(d, "۱۳۳").unwrap().duplicates, 4);
    assert!(d.conflict() && !d.hits[1].selected);
    for h in &mut d.hits {
        h.selected = true;
    }
    assert!(!d.conflict() && d.confirm(true));
    d.hits[1].selected = false;
    assert!(!d.confirmed());
    d.invalidate_review();
    let [l, t, r, b] = d.hits[1].boxes[0];
    d.hits[0].boxes[0] = [l - 2, t, l + 1, b];
    assert!(d.conflict() && !d.confirm(true));
    d.hits[0].boxes[0][2] = l;
    assert!(!d.conflict() && d.confirm(true));
    d.invalidate_review();
    for h in &mut d.hits {
        h.selected = false;
    }
    d.manual([l + 1, t, r - 2, b]).unwrap();
    assert!(d.overlaps_rejected(true) && !d.conflict() && d.confirm(true));
}

#[test]
fn partial_native_id_requires_inspection() {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let mut b = inspected("rtl-cairo.pdf", [true; 3]);
    let d = b.files[0].pages[1].as_mut().unwrap();
    assert!(d.search("Dro").unwrap() > 0);
    assert_eq!(d.selected(), 0);
    assert!(d.needs_inspection());
    assert!(d.partial_word(&d.hits[0]));
    assert_eq!(d.search("ReadyDrop").unwrap(), 1);
    assert_eq!(d.hits[0].boxes, d.hits[1].boxes);
    assert!(d.conflict() && !d.confirm(true));
}

fn native_rows(file: &str, target: &str, alternate: &str) {
    if std::env::var_os("RD_OCR_TEST").is_none() {
        return;
    }
    let mut batch = inspected(file, [true; 3]);
    let review = batch.files[0].pages[0].as_mut().unwrap();
    assert_eq!(review.text, format!("{target}\n{target}\n{alternate}"));
    assert_eq!(review.search(target), Ok(2));
    assert_eq!(review.search(alternate), Ok(1));
    let repeated = super::patterns::search(review, &regex::escape(target)).unwrap();
    assert_eq!((repeated.matched, repeated.duplicates), (2, 2));
    assert_eq!(review.selected(), 0);
    assert_eq!(review.hits.len(), 3);
    for pair in review.hits.windows(2) {
        assert!(pair[0].boxes[0][3] < pair[1].boxes[0][1]);
    }
    assert!(review.needs_inspection() && !review.confirm(true));
}

#[test]
fn native_separate_number_runs_follow_the_rtl_label() {
    native_rows("rtl-invoice.pdf", "فاکتور ۸۷۶-۵۴۳", "فاکتور ۵۴۳-۸۷۶");
}

#[test]
fn native_latin_prefix_keeps_id_order() {
    native_rows("rtl-mixed-id.pdf", "سند RD-۴۱-۵۹", "سند RD-۵۹-۴۱");
}

#[test]
fn native_detached_mark_keeps_its_base() {
    native_rows("rtl-vowels.pdf", "عَلَم، روز", "عالم، روز");
}

#[test]
fn native_contrasting_vowels_are_not_interchangeable() {
    native_rows("rtl-vowel-contrast.pdf", "كُتُب، نسخ", "كَتَب، نسخ");
}
