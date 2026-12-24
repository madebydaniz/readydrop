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

pub(super) fn save(
    path: &Path,
    doc: &Review,
    marker: &str,
    destination: &Delivery,
    results: &Path,
    p: &Progress,
) -> Result<(PathBuf, u64)> {
    if !matches!(destination, Delivery::Results(_) | Delivery::Folder(_)) {
        return Err(INVALID);
    }
    let _guard = p.acquire(false)?;
    let data = doc.stamp.checked(path).map_err(|_| CHANGED)?;
    let (dir, error) = destination.location(path)?;
    let (bytes, kind, ext) = if let Some(pic) = &doc.picture {
        let mut pixels = pixels::decode(&data)?.pixels.into_rgba8();
        let [w, h] = pic.size;
        if pixels.dimensions() != (w, h) {
            return Err(CHANGED);
        }
        for &[x, y, right, bottom] in doc
            .hits
            .iter()
            .filter(|h| h.selected)
            .flat_map(|h| &h.boxes)
        {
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
        (
            pixels::clean_png(pixels)?,
            Kind::Image(Format::Png, w, h),
            "png",
        )
    } else {
        (doc.after(marker).into_bytes(), Kind::Markdown, "md")
    };
    drop(data);
    p.check()?;
    let size = bytes.len() as u64;
    let mut name = path.file_stem().ok_or(INVALID)?.to_owned();
    name.push(format!(" - Redacted.{ext}"));
    let (tmp, _journal) = staged(dir, results).map_err(|_| error)?;
    let (tmp, _) = job::write_staged(tmp, bytes, kind, None, error)?;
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
