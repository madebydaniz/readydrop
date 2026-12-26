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
