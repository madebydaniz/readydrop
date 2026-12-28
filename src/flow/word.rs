//! Reflow PDFium/OCR rows into an editable, self-contained Word package.
use super::*;
use job::Progress;
use std::{
    io::{Cursor, Read},
    sync::atomic::Ordering::Relaxed,
};

mod package;
#[cfg(test)]
mod tests;

#[derive(Deserialize)]
struct Page {
    status: String,
    rules: usize,
    rows: Vec<Row>,
    figures: Vec<Figure>,
}
#[derive(Deserialize)]
struct Row {
    #[serde(default)]
    mid: f32,
    #[serde(default)]
    h: f32,
    cells: Vec<Cell>,
}
#[derive(Clone, Deserialize)]
struct Cell {
    #[serde(default)]
    x: f32,
    runs: Vec<Run>,
}
#[derive(Clone, Deserialize, Default)]
#[serde(default)]
struct Run {
    word: String,
    size: f32,
    bold: bool,
    italic: bool,
}
#[derive(Deserialize)]
struct Figure {
    width: u32,
    height: u32,
    points: f32,
    mid: f32,
}

impl Row {
    fn continues(&self, next: &Row) -> bool {
        if next.cells.len() != 1
            || self.h <= 0.
            || (next.h - self.h).abs() > self.h * 0.2
            || next.mid - self.mid > self.h * 1.6
        {
            return false;
        }
        let (a, b) = (&self.cells[0], &next.cells[0]);
        // A short label, a list marker or a new indentation starts a paragraph.
        (a.x - b.x).abs() < self.h * 0.4
            && a.runs.len() >= 6
            && a.runs
                .last()
                .is_some_and(|r| !r.word.ends_with(['.', '?', '!', ':', '؟']))
            && b.runs
                .first()
                .and_then(|r| r.word.chars().next())
                .is_some_and(char::is_lowercase)
    }
}

impl Page {
    fn read(input: &mut impl Read) -> Result<Self> {
        let mut size = [0; 4];
        input.read_exact(&mut size).map_err(|_| INVALID)?;
        let len = u32::from_le_bytes(size) as usize;
        if len > 8 << 20 {
            return Err(LIMIT);
        }
        let mut header = vec![0; len];
        input.read_exact(&mut header).map_err(|_| INVALID)?;
        let page: Self = serde_json::from_slice(&header).map_err(|_| INVALID)?;
        if page.status != "blank"
            && !page
                .rows
                .iter()
                .flat_map(|r| &r.cells)
                .flat_map(|c| &c.runs)
                .any(|r| !r.word.trim().is_empty())
        {
            return Err("word-empty");
        }
        Ok(page)
    }

    fn write(&self, out: &mut package::Writer, input: &mut impl Read, p: &Progress) -> Result<()> {
        let mut pictures = Vec::new();
        for f in &self.figures {
            p.check()?;
            pictures.push((f.mid, out.image(f, input)?));
        }
        pictures.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut i = 0;
        while i < self.rows.len() {
            p.check()?;
            let first = &self.rows[i];
            while pictures.last().is_some_and(|(y, _)| *y <= first.mid) {
                out.push(&pictures.pop().unwrap().1)?;
            }
            let cols = first.cells.len();
            let mut j = i + 1;
            // Group aligned cells before flattening. Read unruled prose
            // column-first, and ruled or numeric tables row-first.
            while cols > 1
                && j < self.rows.len()
                && self.rows[j].cells.len() == cols
                && self.rows[j]
                    .cells
                    .iter()
                    .zip(&first.cells)
                    .all(|(a, b)| (a.x - b.x).abs() < first.h)
            {
                j += 1;
            }
            let rows = &self.rows[i..j];
            let numeric = rows.len() >= 3
                && rows[1..].iter().all(|r| {
                    let cell = &r.cells[cols - 1];
                    cell.runs.len() <= 2
                        && cell
                            .runs
                            .iter()
                            .any(|t| t.word.chars().any(char::is_numeric))
                });
            if (2..=63).contains(&cols) && rows.len() >= 2 && (self.rules >= 3 || numeric) {
                out.table(rows)?;
            } else if cols == 1 {
                let mut paragraph = first.cells[0].clone();
                while j < self.rows.len() && self.rows[j - 1].continues(&self.rows[j]) {
                    paragraph
                        .runs
                        .extend_from_slice(&self.rows[j].cells[0].runs);
                    j += 1;
                }
                out.paragraph(&paragraph)?;
            } else {
                for col in 0..cols {
                    for row in rows {
                        out.paragraph(&row.cells[col])?;
                    }
                }
            }
            i = j;
        }
        for (_, xml) in pictures.into_iter().rev() {
            out.push(&xml)?;
        }
        Ok(())
    }
}

pub(super) fn convert(doc: &mut ocr::Document, p: &Progress) -> Result<Vec<u8>> {
    let mut out = package::Writer::new();
    let mut text = false;
    for n in 0..doc.count {
        p.check()?;
        p.page.store(n + 1, Relaxed);
        let mut input = doc.editable_page(n, p).map_err(|e| {
            if e == "md-overlap" {
                "word-conflict"
            } else {
                e
            }
        })?;
        let page = Page::read(&mut input)?;
        text |= !page.rows.is_empty();
        if n > 0 {
            out.push(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#)?;
        }
        page.write(&mut out, &mut input, p)?;
    }
    p.check()?;
    if !text {
        return Err("word-empty");
    }
    out.finish()
}

pub(super) fn validate(bytes: &[u8]) -> Result<bool> {
    let mut pkg = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| INVALID)?;
    for name in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/_rels/document.xml.rels",
        "word/styles.xml",
        "word/numbering.xml",
        "word/document.xml",
    ] {
        let entry = pkg.by_name(name).map_err(|_| INVALID)?;
        if entry.size() > 16 << 20 {
            return Err(LIMIT);
        }
        let mut xml = String::new();
        entry
            .take((16 << 20) + 1)
            .read_to_string(&mut xml)
            .map_err(|_| INVALID)?;
        let doc = markdown::xml(&xml)?;
        if name == "word/document.xml"
            && !doc
                .descendants()
                .any(|n| n.has_tag_name("t") && n.text().is_some_and(|s| !s.trim().is_empty()))
        {
            return Ok(false);
        }
    }
    Ok(true)
}
