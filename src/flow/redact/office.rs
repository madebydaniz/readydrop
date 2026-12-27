use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use zip::ZipArchive;

pub(super) const TYPES: &str = "[Content_Types].xml";
pub(super) const PACKAGE: usize = 32 << 20;
const UNPACKED: u64 = 48 << 20;
pub(super) const PART: u64 = 12 << 20;
const ENTRIES: usize = 512;

pub(super) type Files = BTreeMap<String, Vec<u8>>;

pub(super) fn path(name: &str) -> std::result::Result<(), ()> {
    if name.len() > 512
        || !name.split('/').all(|s| {
            !s.is_empty()
                && !s.ends_with('.')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
    {
        return Err(());
    }
    Ok(())
}

pub(super) struct Errors {
    pub invalid: &'static str,
    pub locked: &'static str,
    pub signed: &'static str,
    pub custom_xml: &'static str,
    pub macros: &'static str,
}

pub(super) fn unpack(data: &[u8], p: &Progress, errors: Errors) -> Result<Files> {
    if data.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") {
        return Err(errors.locked);
    }
    if data.len() > PACKAGE {
        return Err(LIMIT);
    }
    let mut zip = ZipArchive::new(Cursor::new(data)).map_err(|_| errors.invalid)?;
    if zip.len() > ENTRIES {
        return Err(LIMIT);
    }
    if zip.offset() != 0 || zip.has_duplicate_names() {
        return Err(errors.invalid);
    }
    let mut left = UNPACKED;
    let mut files = Files::new();
    let mut seen = BTreeSet::new();
    for i in 0..zip.len() {
        p.check()?;
        let meta = zip.by_index_data(i).map_err(|_| errors.invalid)?;
        if meta.encrypted() {
            return Err(errors.locked);
        }
        if meta.size() > PART || meta.size() > left {
            return Err(LIMIT);
        }
        let decoded = meta.name().map_err(|_| errors.invalid)?;
        if meta.name_raw() != decoded.as_bytes() || meta.is_symlink() {
            return Err(errors.invalid);
        }
        let name = decoded.trim_end_matches('/').to_owned();
        if name != TYPES {
            path(&name).map_err(|_| errors.invalid)?;
        }
        let key = name.to_ascii_lowercase();
        if key.starts_with("_xmlsignatures/") {
            return Err(errors.signed);
        }
        if key.starts_with("customxml/") {
            return Err(errors.custom_xml);
        }
        if key.contains("vbaproject") {
            return Err(errors.macros);
        }
        if !seen.insert(key) {
            return Err(errors.invalid);
        }
        if meta.is_dir() {
            if meta.size() != 0 || decoded.ends_with("//") {
                return Err(errors.invalid);
            }
            continue;
        }
        let size = meta.size();
        let file = zip.by_index(i).map_err(|_| errors.invalid)?;
        let mut bytes = Vec::new();
        file.take(size + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| errors.invalid)?;
        if bytes.len() as u64 != size {
            return Err(errors.invalid);
        }
        left -= size;
        files.insert(name, bytes);
    }
    zip.validate_header_consistency()
        .map_err(|_| errors.invalid)?;
    Ok(files)
}
