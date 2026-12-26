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
