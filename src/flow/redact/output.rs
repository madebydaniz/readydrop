use super::*;
use crate::archive::Partial;
use std::fs;
use tempfile::NamedTempFile;

fn journal(results: &Path) -> PathBuf {
    results.with_file_name(".redaction-pending")
}
pub(in crate::flow) fn recover(results: &Path) {
    let directory = journal(results);
    if !directory
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_dir())
    {
        return;
    }
    let Ok(files) = fs::read_dir(directory) else {
        return;
    };
    for f in files.flatten() {
        if !f.file_name().to_string_lossy().starts_with("pending-")
            || !f.file_type().is_ok_and(|t| t.is_file())
        {
            continue;
        }
        if let Ok(file) = fs::File::open(f.path())
            && let Ok(part) = serde_json::from_reader::<_, Partial>(file)
        {
            part.clean()
        }
        let _ = fs::remove_file(f.path());
    }
}

fn staged(dir: &Path, results: &Path) -> std::io::Result<(NamedTempFile, NamedTempFile)> {
    let folder = journal(results);
    fs::create_dir_all(&folder)?;
    if !folder.symlink_metadata()?.file_type().is_dir() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let tmp = tempfile::Builder::new()
        .prefix(".readydrop-")
        .suffix(".part")
        .tempfile_in(dir)?;
    let note = tempfile::Builder::new()
        .prefix("pending-")
        .tempfile_in(folder)?;
    serde_json::to_writer(note.as_file(), &Partial::track(&tmp)?)?;
    note.as_file().sync_all()?;
    Ok((tmp, note))
}

fn mask(pixels: &mut image::RgbaImage, doc: &Review, p: &Progress) -> Result<()> {
    let [w, h] = doc.picture.as_ref().ok_or(INVALID)?.size;
    if pixels.dimensions() != (w, h) {
        return Err(CHANGED);
    }
    if doc.hits.iter().any(|h| h.selected && h.boxes.is_empty()) {
        return Err(INVALID);
    }
    for [x, y, right, bottom] in doc.selected_boxes() {
        if x >= right || y >= bottom || right > w || bottom > h {
            return Err(INVALID);
        }
        for row in y..bottom {
            p.check()?;
            for col in x..right {
                pixels.put_pixel(col, row, image::Rgba([0, 0, 0, 255]))
            }
        }
    }
    Ok(())
}

pub(super) fn save(
    file: &Entry,
    marker: &str,
    destination: &Delivery,
    results: &Path,
    p: &Progress,
) -> Result<(PathBuf, u64)> {
    if !matches!(destination, Delivery::Results(_) | Delivery::Folder(_)) {
        return Err(INVALID);
    }
    if !file.ready() {
        return Err(INVALID);
    }
    let path = &file.source.path;
    let doc = file.pages[0].as_ref().ok_or(INVALID)?;
    let _guard = p.acquire(false)?;
    let data = doc.stamp.checked(path).map_err(|_| CHANGED)?;
    let (dir, error) = destination.location(path)?;
    p.pages.store(file.pages.len(), Relaxed);
    p.page.store(1, Relaxed);
    let (bytes, kind, ext) = if file.pdf {
        let count = file.pages.len();
        let mut source = ocr::Document::for_redaction(&data, count)?;
        let mut book = pdf::Book::new();
        for (n, d) in file.pages.iter().enumerate() {
            p.page.store(n + 1, Relaxed);
            let d = d.as_ref().ok_or(INVALID)?;
            if d.stamp != doc.stamp {
                return Err(CHANGED);
            }
            let spec = d.picture.as_ref().and_then(|pic| pic.page).ok_or(INVALID)?;
            let mut pixels = spec.render(&mut source, n, p)?;
            mask(&mut pixels, d, p)?;
            book.raster(pixels, spec.points, p)?;
        }
        (book.finish()?, Kind::Pdf(count), "pdf")
    } else if let Some(book) = &doc.book {
        (book.export(doc, marker, p)?, Kind::Xlsx, "xlsx")
    } else if let Some(word) = &doc.word {
        (word.export(&data, doc, marker, p)?, Kind::Docx, "docx")
    } else if let Some(pic) = &doc.picture {
        let mut pixels = pixels::decode(&data)?.pixels.into_rgba8();
        mask(&mut pixels, doc, p)?;
        let [w, h] = pic.size;
        (
            pixels::clean_png(pixels)?,
            Kind::Image(Format::Png, w, h),
            "png",
        )
    } else if doc.plain {
        (doc.after(marker).into_bytes(), Kind::Text, "txt")
    } else {
        (doc.after(marker).into_bytes(), Kind::Markdown, "md")
    };
    drop(data);
    p.check()?;
    let size = bytes.len() as u64;
    let mut name = path.file_stem().ok_or(INVALID)?.to_owned();
    name.push(format!(" - Redacted.{ext}"));
    let (tmp, _journal) = staged(dir, results).map_err(|_| error)?;
    let (tmp, _) = if let Some(book) = &doc.book {
        job::write_checked(tmp, bytes, None, error, |data| {
            let (copy, text) = xlsx::read(data, p)?;
            Ok(book.verifies(&copy, &text, doc, marker))
        })?
    } else if doc.word.is_some() {
        job::write_checked(tmp, bytes, None, error, |data| {
            let (_, text) = docx::read(data, p, true)?;
            Ok(text == doc.after(marker))
        })?
    } else {
        job::write_staged(tmp, bytes, kind, None, error)?
    };
    let out = job::publish_new(
        tmp,
        &dir.join(name),
        || {
            p.check()?;
            doc.stamp.checked(path).map_err(|_| CHANGED)?;
            p.check()
        },
        error,
    )?;
    Ok((out, size))
}
#[test]
fn crash_recovery_only_removes_owned_partials() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let results = dir.join("Results");
    let (file, note) = staged(dir, &results).unwrap();
    let (_, path) = file.keep().unwrap();
    note.keep().unwrap();
    let (other, receipt) = staged(dir, &results).unwrap();
    let (handle, changed) = other.keep().unwrap();
    drop(handle);
    receipt.keep().unwrap();
    fs::rename(&changed, dir.join("original")).unwrap();
    fs::write(&changed, b"external").unwrap();
    recover(&results);
    assert!(!path.exists());
    assert_eq!(fs::read(&changed).unwrap(), b"external");
}
