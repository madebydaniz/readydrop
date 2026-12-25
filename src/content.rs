use std::{
    fs,
    io::{self, Cursor, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    External,
    Text,
    Link,
    Image,
}

impl Kind {
    pub fn managed(self) -> bool {
        self != Self::External
    }
    pub fn textual(self) -> bool {
        matches!(self, Self::Text | Self::Link)
    }

    fn filename(self, id: &str) -> String {
        let (stem, extension) = match self {
            Self::Text => ("Text", "txt"),
            Self::Link => ("Link", "txt"),
            Self::Image => ("Image", "png"),
            Self::External => unreachable!(),
        };
        format!("{stem}-{}.{extension}", &id[..8])
    }
}

/// One offer per logical item. Formats on that item are alternatives, not siblings.
#[derive(Default)]
pub(crate) struct Offer {
    pub files: Vec<PathBuf>,
    pub image: Option<Vec<u8>>,
    pub text: Option<String>,
    pub url: Option<String>,
}

pub(crate) fn web_url(text: &str) -> bool {
    !text.contains(|c: char| c.is_whitespace() || c.is_control() || c == '\\')
        && text
            .split_once("://")
            .is_some_and(|(_, rest)| !rest.starts_with('/'))
        && url::Url::parse(text)
            .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host().is_some())
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Unsupported clipboard content")
}

impl Offer {
    fn choose(self) -> io::Result<Payload> {
        if !self.files.is_empty() {
            if !self.files.iter().all(|p| p.is_absolute()) {
                return Err(invalid());
            }
            return Ok(Payload::Files(self.files));
        }
        if let Some(bytes) = self.image {
            let mut reader = image::ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(256 * 1024 * 1024);
            reader.limits(limits);
            let bitmap = reader.decode().map_err(io::Error::other)?;
            let mut png = Cursor::new(Vec::new());
            bitmap
                .write_to(&mut png, image::ImageFormat::Png)
                .map_err(io::Error::other)?;
            return Ok(Payload::Owned(Kind::Image, png.into_inner()));
        }
        let text = self
            .text
            .filter(|s| !s.is_empty())
            .or_else(|| self.url.filter(|s| web_url(s)))
            .ok_or_else(invalid)?;
        let kind = if web_url(text.trim()) {
            Kind::Link
        } else {
            Kind::Text
        };
        Ok(Payload::Owned(kind, text.into_bytes()))
    }
}

enum Payload {
    Files(Vec<PathBuf>),
    Owned(Kind, Vec<u8>),
}

/// The versioned profile namespace is the on-disk type tag. Existing history,
/// bookmarks and workflow inputs continue to refer to ordinary stable paths.
#[derive(Clone)]
pub(crate) struct Store(PathBuf);
impl gpui::Global for Store {}

impl Store {
    pub fn new(profile: &Path) -> Self {
        Self(profile.join("Content").join("v1"))
    }

    pub fn kind(&self, path: &Path) -> Kind {
        let Some(dir) = path.parent().filter(|p| p.parent() == Some(&self.0)) else {
            return Kind::External;
        };
        let Some(id) = dir
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| s.len() == 36 && uuid::Uuid::try_parse(s).is_ok())
        else {
            return Kind::External;
        };
        [Kind::Text, Kind::Link, Kind::Image]
            .into_iter()
            .find(|kind| path == dir.join(kind.filename(id)))
            .unwrap_or_default()
    }

    pub fn import(&self, offers: Vec<Offer>) -> io::Result<Vec<PathBuf>> {
        let mut paths = Vec::new();
        let mut pending = Vec::new();
        for offer in offers {
            match offer.choose()? {
                Payload::Files(files) => paths.extend(files),
                Payload::Owned(kind, bytes) => {
                    fs::create_dir_all(&self.0)?;
                    let id = uuid::Uuid::new_v4().to_string();
                    let dir = tempfile::Builder::new()
                        .prefix(&id)
                        .rand_bytes(0)
                        .tempdir_in(&self.0)?;
                    let path = dir.path().join(kind.filename(&id));
                    let mut file = tempfile::NamedTempFile::new_in(dir.path())?;
                    file.write_all(&bytes)?;
                    file.persist_noclobber(&path)?;
                    pending.push(dir);
                    paths.push(path);
                }
            }
        }
        // Roll back only unpublished directories from this import. A closed
        // shelf, another window or a running workflow can still hold a path.
        for dir in pending {
            let _ = dir.keep();
        }
        Ok(paths)
    }
}

/// A batch is validated in full before replacing the clipboard or initiating a drag.
pub(crate) struct Output {
    pub path: PathBuf,
    pub value: Value,
}

pub(crate) enum Value {
    File,
    Text(String),
    Link(String),
    Png(Vec<u8>),
}

impl Output {
    pub fn read(source: &crate::shelf::Source) -> io::Result<Self> {
        let path = source.resolve().ok_or_else(invalid)?;
        let value = if source.content.managed() {
            use std::io::Read;
            let mut file = fs::File::open(&path)?;
            if Some(crate::identity::Identity::of(&file)?) != source.reference.identity() {
                return Err(invalid());
            }
            match source.content {
                Kind::Image => {
                    let mut png = Vec::new();
                    file.read_to_end(&mut png)?;
                    Value::Png(png)
                }
                Kind::Text | Kind::Link => {
                    let mut text = String::new();
                    file.read_to_string(&mut text)?;
                    if source.content == Kind::Link && web_url(text.trim()) {
                        Value::Link(text)
                    } else {
                        Value::Text(text)
                    }
                }
                Kind::External => unreachable!(),
            }
        } else {
            Value::File
        };
        Ok(Self { path, value })
    }

    pub fn text(items: &[Self]) -> Option<String> {
        items
            .iter()
            .map(|item| match &item.value {
                Value::Text(s) | Value::Link(s) => Some(s.as_str()),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(|v| v.join("\n\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_link_and_multiline_text_survive_restart() {
        let temp = tempfile::tempdir().unwrap();
        let text = "می\u{200c}نویسم ۱۲۳\nReadyDrop 2026 https://example.org/a\n";
        let url = "https://example.org/سلام?q=42";
        let paths = Store::new(temp.path())
            .import(
                [text, url]
                    .map(|s| Offer {
                        text: Some(s.into()),
                        url: Some(url.into()),
                        ..Default::default()
                    })
                    .into(),
            )
            .unwrap();
        let restored = Store::new(temp.path());
        assert_eq!(restored.kind(&paths[0]), Kind::Text);
        assert_eq!(restored.kind(&paths[1]), Kind::Link);
        assert_eq!(fs::read_to_string(&paths[0]).unwrap(), text);
        assert_eq!(fs::read_to_string(&paths[1]).unwrap(), url);
        for bad in [
            "http://",
            "https:///x",
            "file:///tmp/a",
            "javascript:alert(1)",
            "www.example.org",
            "https://a.com\nand more",
        ] {
            assert!(!web_url(bad));
        }
    }

    #[test]
    fn representations_select_files_then_rgba_then_text_and_rollback_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let original = dir.path().join("Image-12345678.png");
        fs::write(&original, b"original").unwrap();
        let mut png = Cursor::new(vec![]);
        let image = image::RgbaImage::from_raw(2, 1, vec![1, 2, 3, 0, 50, 100, 150, 128]).unwrap();
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let offer = |files| Offer {
            files,
            image: Some(png.get_ref().clone()),
            text: Some("caption".into()),
            url: Some("https://example.org".into()),
        };
        let paths = store
            .import(vec![offer(vec![original.clone()]), offer(vec![])])
            .unwrap();
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], original);
        assert_eq!(store.kind(&original), Kind::External);
        assert_eq!(store.kind(&paths[1]), Kind::Image);
        assert_eq!(image::open(&paths[1]).unwrap().into_rgba8(), image);
        assert!(
            store
                .import(vec![
                    offer(vec![original.clone()]),
                    offer(vec![]),
                    Offer::default()
                ])
                .is_err()
        );
        assert_eq!(store.0.read_dir().unwrap().count(), 1);
        assert_eq!(fs::read(original).unwrap(), b"original");
    }
}
