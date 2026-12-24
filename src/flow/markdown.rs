use super::*;
use job::Progress;
use roxmltree::{Document, Node};
use std::{
    collections::HashMap,
    io::{Cursor, Read},
    sync::atomic::Ordering::Relaxed,
};

mod sheets;
#[cfg(test)]
mod tests;
mod word;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Mode {
    #[default]
    Auto,
    Off,
    Force,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Settings {
    pub mode: Mode,
    pub all: bool,
}
#[derive(Clone, Debug)]
pub(super) struct Sheet {
    pub name: String,
    pub visible: bool,
    path: String,
}

const BAD: &str = "md-invalid";
const MAX: usize = 8 << 20;
const OMIT: &str = "md-omitted";

pub(crate) fn office(path: &Path) -> bool {
    matches!(extension(path).as_str(), "docx" | "xlsx" | "doc" | "xls")
}
fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
pub(super) fn scan(path: &Path, data: &[u8], sheets: &mut Vec<Sheet>) -> Result<Kind> {
    let ext = extension(path);
    if matches!(ext.as_str(), "doc" | "xls") {
        return Err("md-legacy");
    }
    if data.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") {
        return Err("md-locked");
    }
    let mut pkg = Package::new(data)?;
    if ext == "xlsx" {
        *sheets = sheets::catalog(&mut pkg)?.0;
        Ok(Kind::Xlsx)
    } else if pkg.has("word/document.xml") {
        Ok(Kind::Docx)
    } else {
        Err(BAD)
    }
}
pub(super) fn convert(
    data: &[u8],
    kind: Kind,
    options: Options,
    selected: Option<&[String]>,
    models: Option<&Path>,
    p: &Progress,
) -> Result<(Vec<u8>, Vec<&'static str>)> {
    let mut out = Output {
        md: String::new(),
        warnings: vec![],
        p,
    };
    p.check()?;
    match kind {
        Kind::Docx => word::convert(&mut Package::new(data)?, &mut out)?,
        Kind::Xlsx => sheets::convert(
            &mut Package::new(data)?,
            &mut out,
            options.markdown.all,
            selected,
        )?,
        Kind::Pdf(n) | Kind::ReadPdf(n) => {
            let mut doc = ocr::Document::for_markdown(data, kind, options, models)?;
            p.pages.store(n, Relaxed);
            out.warn("md-layout");
            for i in 0..n {
                p.page.store(i + 1, Relaxed);
                let (text, ocr, skipped, graphics) = doc.markdown(i, options.markdown.mode, p)?;
                if ocr {
                    out.warn("md-recognized")
                }
                if skipped {
                    out.warn("md-skipped")
                }
                if graphics {
                    out.warn(OMIT)
                }
                if !text.is_empty() {
                    out.push(&text)?;
                    out.push("\n\n")?;
                }
            }
        }
        _ => return Err(UNSUPPORTED),
    }
    out.md.truncate(out.md.trim_end().len());
    if out.md.is_empty() {
        return Err("md-empty");
    }
    out.push("\n")?;
    Ok((out.md.into_bytes(), out.warnings))
}

struct Output<'a> {
    md: String,
    warnings: Vec<&'static str>,
    p: &'a Progress,
}
impl Output<'_> {
    fn push(&mut self, s: &str) -> Result<()> {
        self.p.check()?;
        if self.md.len() + s.len() > MAX {
            return Err(LIMIT);
        }
        self.md.push_str(s);
        Ok(())
    }
    fn warn(&mut self, key: &'static str) {
        if !self.warnings.contains(&key) {
            self.warnings.push(key)
        }
    }
    fn row(&mut self, cells: &[String], cols: usize) -> Result<()> {
        self.push("|")?;
        for i in 0..cols {
            self.push(" ")?;
            if let Some(s) = cells.get(i) {
                self.push(&s.trim().replace('\n', "<br>"))?
            }
            self.push(" |")?;
        }
        self.push("\n")
    }
    fn table(&mut self, rows: &[Vec<String>], header: bool) -> Result<()> {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        if cols == 0 {
            return Ok(());
        }
        if cols > 512 || cols * rows.len() > 250_000 {
            return Err(LIMIT);
        }
        let header = usize::from(header);
        self.row(if header == 1 { &rows[0] } else { &[] }, cols)?;
        self.push(&format!("|{}\n", " --- |".repeat(cols)))?;
        for row in &rows[header..] {
            self.row(row, cols)?
        }
        self.push("\n")
    }
}
fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if "\\|*_[]`<>~#!".contains(c) {
            out.push('\\')
        }
        out.push(c)
    }
    if out.starts_with("- ") || out.starts_with("+ ") {
        out.insert(0, '\\')
    }
    let n = out.bytes().take_while(u8::is_ascii_digit).count();
    if n > 0 && (out[n..].starts_with(". ") || out[n..].starts_with(") ")) {
        out.insert(n, '\\')
    }
    out
}
fn link(label: &str, target: &str) -> Option<String> {
    if !["https://", "http://", "mailto:", "#"]
        .iter()
        .any(|prefix| target.starts_with(prefix))
        || target
            .chars()
            .any(|c| c.is_control() || "<>\\|".contains(c))
    {
        return None;
    }
    Some(format!("[{label}](<{}>)", target.replace(' ', "%20")))
}

// Only read explicitly referenced XML parts. No extraction to disk or external resolution.
struct Package<'a> {
    zip: zip::ZipArchive<Cursor<&'a [u8]>>,
    remaining: usize,
}
impl<'a> Package<'a> {
    fn new(data: &'a [u8]) -> Result<Self> {
        let zip = zip::ZipArchive::new(Cursor::new(data)).map_err(|_| BAD)?;
        if zip.len() > 8192 {
            return Err(LIMIT);
        }
        Ok(Self {
            zip,
            remaining: 32 << 20,
        })
    }
    fn has(&self, path: &str) -> bool {
        self.zip.index_for_name(path).is_some()
    }
    fn read(&mut self, path: &str) -> Result<String> {
        let f = self.zip.by_name(path).map_err(|_| BAD)?;
        let cap = self.remaining.min(16 << 20);
        if f.size() > cap as u64 {
            return Err(LIMIT);
        }
        let mut s = String::new();
        f.take(cap as u64 + 1)
            .read_to_string(&mut s)
            .map_err(|_| BAD)?;
        if s.len() > cap {
            return Err(LIMIT);
        }
        self.remaining -= s.len();
        Ok(s)
    }
    fn relationships(&mut self, path: &str, external: bool) -> Result<HashMap<String, String>> {
        let mut links = HashMap::new();
        if self.has(path) {
            let text = self.read(path)?;
            for rel in xml(&text)?
                .root_element()
                .children()
                .filter(|n| named(*n, "Relationship"))
            {
                if (attr(rel, "TargetMode") == Some("External")) == external {
                    links.insert(
                        attr(rel, "Id").ok_or(BAD)?.into(),
                        attr(rel, "Target").ok_or(BAD)?.into(),
                    );
                }
            }
        }
        Ok(links)
    }
}
pub(super) fn xml(text: &str) -> Result<Document<'_>> {
    Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            nodes_limit: 400_000,
            ..Default::default()
        },
    )
    .map_err(|e| match e {
        roxmltree::Error::NodesLimitReached => LIMIT,
        _ => BAD,
    })
}
fn named(n: Node<'_, '_>, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name
}
fn child<'a, 'b>(n: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    n.children().find(|c| named(*c, name))
}
fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}
fn on(n: Node<'_, '_>, key: &str) -> bool {
    child(n, key).is_some_and(|c| !matches!(attr(c, "val"), Some("false" | "0" | "off")))
}
