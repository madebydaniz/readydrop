//! Round-trip extensions without carrying a second copy of profile contents.
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
};
use tempfile::NamedTempFile;

#[derive(Default)]
pub(crate) struct Snapshot {
    digest: Option<[u8; 32]>,
    extra: Extensions,
}

#[derive(Default)]
struct Extensions {
    fields: BTreeMap<String, Value>,
    children: BTreeMap<String, Extensions>,
}

impl Extensions {
    fn collect(raw: Value, known: &Value) -> Self {
        let mut extra = Self::default();
        match (raw, known) {
            (Value::Object(fields), Value::Object(typed)) => {
                for (key, value) in fields {
                    if let Some(old) = typed.get(&key) {
                        extra.child(key, value, old);
                    } else {
                        extra.fields.insert(key, value);
                    }
                }
            }
            (Value::Array(items), Value::Array(typed)) => {
                // Only join list members by a persistent ID, never by position.
                let by_id: BTreeMap<_, _> = typed
                    .iter()
                    .filter_map(|v| Some((v.get("id")?.as_str()?, v)))
                    .collect();
                for item in items {
                    if let Some(id) = item.get("id").and_then(Value::as_str)
                        && let Some(old) = by_id.get(id)
                    {
                        extra.child(id.to_owned(), item, old);
                    }
                }
            }
            _ => (),
        }
        extra
    }
    fn child(&mut self, key: String, raw: Value, known: &Value) {
        let ext = Self::collect(raw, known);
        if !ext.fields.is_empty() || !ext.children.is_empty() {
            self.children.insert(key, ext);
        }
    }
    fn apply(&self, value: &mut Value) {
        match value {
            Value::Object(map) => {
                for (key, child) in &self.children {
                    if let Some(v) = map.get_mut(key) {
                        child.apply(v);
                    }
                }
                for (k, v) in &self.fields {
                    map.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            Value::Array(items) => {
                for item in items {
                    if let Some(ext) = item
                        .get("id")
                        .and_then(Value::as_str)
                        .and_then(|id| self.children.get(id))
                    {
                        ext.apply(item);
                    }
                }
            }
            _ => (),
        }
    }
}
impl Snapshot {
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            digest: Some(Sha256::digest(bytes).into()),
            ..Self::default()
        }
    }
    pub fn capture(&mut self, raw: Value, known: &impl Serialize) -> io::Result<()> {
        self.extra = Extensions::collect(raw, &serde_json::to_value(known)?);
        Ok(())
    }
    pub fn read<T: Serialize>(
        bytes: &[u8],
        decode: impl FnOnce(&[u8]) -> Option<T>,
    ) -> Option<(Self, T)> {
        let value = decode(bytes)?;
        let mut snapshot = Self::from_bytes(bytes);
        snapshot
            .capture(serde_json::from_slice(bytes).ok()?, &value)
            .ok()?;
        Some((snapshot, value))
    }
    pub fn save(&mut self, path: &Path, record: &impl Serialize) -> io::Result<()> {
        if self.extra.fields.is_empty() && self.extra.children.is_empty() {
            return self.replace(path, &serde_json::to_vec(record)?);
        }
        let mut value = serde_json::to_value(record)?;
        self.extra.apply(&mut value);
        let mut next = Self::default();
        next.capture(value.clone(), record)?;
        self.replace(path, &serde_json::to_vec(&value)?)?;
        self.extra = next.extra;
        Ok(())
    }
    pub fn replace(&mut self, path: &Path, data: &[u8]) -> io::Result<()> {
        let mut tmp = NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        tmp.write_all(data)?;
        tmp.as_file().sync_all()?;
        if let Some(expected) = self.digest {
            let meta = fs::symlink_metadata(path)?;
            if !meta.is_file()
                || meta.permissions().readonly()
                || Some(expected) != Self::from_bytes(&fs::read(path)?).digest
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            tmp.persist(path)?;
        } else {
            tmp.persist_noclobber(path)?;
        }
        self.digest = Some(Sha256::digest(data).into());
        Ok(())
    }
}
