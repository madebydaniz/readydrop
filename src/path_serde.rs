//! Keep ordinary paths readable, but preserve native filenames that are not UTF-8.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Text(String),
    Native(OsString),
}
impl Stored {
    fn path(self) -> PathBuf {
        match self {
            Self::Text(text) => text.into(),
            Self::Native(name) => name.into(),
        }
    }
}

pub(crate) mod single {
    use super::*;
    pub(crate) fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        match path.to_str() {
            Some(text) => serializer.serialize_str(text),
            None => path.as_os_str().serialize(serializer),
        }
    }
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<PathBuf, D::Error> {
        Stored::deserialize(d).map(Stored::path)
    }
}

#[derive(Serialize)]
struct NativePath<'a>(#[serde(serialize_with = "single::serialize")] &'a Path);

pub(crate) fn serialize<'a, S: Serializer>(
    paths: impl IntoIterator<Item = &'a PathBuf>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(paths.into_iter().map(|p| NativePath(p)))
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>, T: FromIterator<PathBuf>>(
    d: D,
) -> Result<T, D::Error> {
    Ok(Vec::<Stored>::deserialize(d)?
        .into_iter()
        .map(Stored::path)
        .collect())
}
