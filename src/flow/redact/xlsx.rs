use super::*;
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, BTreeSet};

mod output;
mod sheet;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const WORKBOOK: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const BAD: &str = "red-sheet-invalid";
const UNKNOWN: &str = "red-sheet-unsupported";
const FORMULA: &str = "red-sheet-formula";
const MAX_CELLS: usize = 32768;
const MAX_SHEETS: usize = 128;

#[derive(Default, PartialEq)]
struct Sheet {
    name: String,
    state: String,
    hidden_rows: Vec<u32>,
    hidden_cols: Vec<(u32, u32)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Number,
    Boolean,
}

struct Cell {
    sheet: usize,
    row: u32,
    address: String,
    hidden: bool,
    kind: Kind,
    range: Range<usize>,
}

#[derive(Default)]
pub(in crate::flow) struct Index {
    sheets: Vec<Sheet>,
    cells: Vec<Cell>,
}

impl Index {
    pub(super) fn units(&self) -> Vec<Range<usize>> {
        self.cells.iter().map(|c| c.range.clone()).collect()
    }
    fn cell(&self, at: usize) -> Option<&Cell> {
        self.cells
            .get(self.cells.partition_point(|c| c.range.end <= at))
    }
    pub(super) fn contains(&self, r: &Range<usize>) -> bool {
        !r.is_empty()
            && self
                .cell(r.start)
                .is_some_and(|c| c.range.start <= r.start && r.end <= c.range.end)
    }
    pub fn location(&self, at: usize) -> String {
        let Some(c) = self.cell(at) else {
            return String::new();
        };
        let mut label = format!("{} · {}", self.sheets[c.sheet].name, c.address);
        if c.hidden {
            label.push_str(" · ");
            label.push_str(&crate::i18n::tr("red-sheet-hidden"));
        }
        label
    }
    pub fn labels(&self, doc: &Review, after: bool) -> Vec<(usize, String)> {
        let text = &doc.text;
        let lines = |s: &str| s.bytes().filter(|b| *b == b'\n').count();
        let mut masked = if after { doc.ranges() } else { vec![] }
            .into_iter()
            .peekable();
        let mut line = 0;
        self.cells
            .iter()
            .map(|cell| {
                let first = line;
                line += 1 + lines(&text[cell.range.clone()]);
                while let Some(range) = masked.next_if(|r| r.start < cell.range.end) {
                    line -= lines(&text[range]);
                }
                (first, self.location(cell.range.start))
            })
            .collect()
    }
    pub(super) fn memory(&self) -> usize {
        self.cells.capacity() * (size_of::<Cell>() + 12)
            + self.sheets.capacity() * size_of::<Sheet>()
            + self
                .sheets
                .iter()
                .map(|s| {
                    s.name.capacity() + 4 * s.hidden_rows.capacity() + 8 * s.hidden_cols.capacity()
                })
                .sum::<usize>()
    }
}

fn xml<'a>(
    files: &'a office::Files,
    path: &str,
    namespace: &str,
    tag: &str,
) -> Result<Document<'a>> {
    let source = std::str::from_utf8(files.get(path).ok_or(BAD)?).map_err(|_| BAD)?;
    if source.contains("<!DOCTYPE") {
        return Err(BAD);
    }
    let doc =
        crate::flow::markdown::xml(source).map_err(|e| if e == LIMIT { LIMIT } else { BAD })?;
    if !doc.root_element().has_tag_name((namespace, tag)) {
        return Err(BAD);
    }
    Ok(doc)
}

fn elements<'a, 'b>(node: Node<'a, 'b>) -> impl Iterator<Item = Node<'a, 'b>> {
    node.children().filter(Node::is_element)
}

fn one<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Result<Node<'a, 'b>> {
    let mut iter = elements(node).filter(|c| c.has_tag_name((MAIN, name)));
    let child = iter.next().ok_or(BAD)?;
    if iter.next().is_some() {
        return Err(BAD);
    }
    Ok(child)
}

fn workbook_parts(files: &office::Files) -> Result<BTreeMap<String, String>> {
    let types = xml(files, office::TYPES, TYPES, "Types")?;
    let mut standard = false;
    for part in elements(types.root_element()) {
        let mime = part.attribute("ContentType").ok_or(BAD)?;
        if mime.contains("macroEnabled") || mime.contains("vbaProject") {
            return Err(UNKNOWN);
        }
        if part.attribute("PartName") == Some("/xl/workbook.xml") {
            if standard || mime != WORKBOOK {
                return Err(UNKNOWN);
            }
            standard = true;
        }
    }
    if !standard {
        return Err(BAD);
    }
    let mut sheets = BTreeMap::new();
    let mut root = false;
    let mut strings = false;
    for (book, path) in [(false, "_rels/.rels"), (true, "xl/_rels/workbook.xml.rels")] {
        let doc = xml(files, path, PACKAGE, "Relationships")?;
        let mut ids = BTreeSet::new();
        for rel in elements(doc.root_element()) {
            let target = rel.attribute("Target").ok_or(BAD)?;
            let id = rel.attribute("Id").ok_or(BAD)?;
            if !rel.has_tag_name((PACKAGE, "Relationship"))
                || id.is_empty()
                || !ids.insert(id)
                || rel.attribute("TargetMode").is_some_and(|m| m != "Internal")
            {
                return Err(UNKNOWN);
            }
            let name = match target.strip_prefix('/') {
                Some(absolute) => absolute.to_owned(),
                None if book => format!("xl/{target}"),
                _ => target.to_owned(),
            };
            if !files.contains_key(&name) {
                return Err(BAD);
            }
            let kind = rel.attribute("Type").ok_or(BAD)?;
            match (book, kind.strip_prefix(OFFICE), name.as_str()) {
                (false, Some("/officeDocument"), "xl/workbook.xml") if !root => root = true,
                (false, _, "docProps/core.xml" | "docProps/app.xml" | "docProps/custom.xml") => (),
                (true, Some("/worksheet"), n)
                    if n.starts_with("xl/worksheets/") && n.ends_with(".xml") =>
                {
                    sheets.insert(id.to_owned(), name);
                }
                (true, Some("/sharedStrings"), "xl/sharedStrings.xml") if !strings => {
                    strings = true
                }
                (true, Some("/styles"), "xl/styles.xml")
                | (true, Some("/theme"), "xl/theme/theme1.xml") => (),
                _ => return Err(UNKNOWN),
            }
        }
    }
    if !root || strings != files.contains_key("xl/sharedStrings.xml") {
        return Err(BAD);
    }
    for name in files.keys() {
        if !matches!(
            name.as_str(),
            office::TYPES
                | "_rels/.rels"
                | "xl/workbook.xml"
                | "xl/_rels/workbook.xml.rels"
                | "xl/styles.xml"
                | "xl/theme/theme1.xml"
                | "docProps/core.xml"
                | "docProps/app.xml"
                | "docProps/custom.xml"
                | "xl/sharedStrings.xml"
        ) && !sheets.values().any(|v| v == name)
        {
            return Err(UNKNOWN);
        }
    }
    Ok(sheets)
}

pub(super) fn read(data: &[u8], p: &Progress) -> Result<(Index, String)> {
    let files = office::unpack(
        data,
        p,
        office::Errors {
            invalid: BAD,
            locked: "red-sheet-locked",
            signed: UNKNOWN,
            custom_xml: UNKNOWN,
            macros: UNKNOWN,
        },
    )?;
    let mut parts = workbook_parts(&files)?;
    let strings = sheet::strings(&files)?;
    let doc = xml(&files, "xl/workbook.xml", MAIN, "workbook")?;
    let root = doc.root_element();
    for child in elements(root) {
        match child.tag_name().name() {
            "fileVersion" | "workbookPr" | "bookViews" | "sheets" | "calcPr" => (),
            "definedNames" if elements(child).next().is_none() => (),
            _ => return Err(UNKNOWN),
        }
    }
    let mut names = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut index = Index::default();
    let mut text = String::new();
    for entry in elements(one(root, "sheets")?) {
        p.check()?;
        if index.sheets.len() >= MAX_SHEETS {
            return Err(LIMIT);
        }
        let name = entry.attribute("name").ok_or(BAD)?;
        let state = entry.attribute("state").unwrap_or("visible");
        let id = entry.attribute((OFFICE, "id")).ok_or(BAD)?;
        let number = entry
            .attribute("sheetId")
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or(BAD)?;
        let path = parts.remove(id).ok_or(BAD)?;
        if !entry.has_tag_name((MAIN, "sheet"))
            || name.trim().is_empty()
            || name.encode_utf16().count() > 31
            || name.contains([':', '\\', '/', '?', '*', '[', ']', '\r', '\n', '\t'])
            || name.starts_with('\'')
            || name.ends_with('\'')
            || sheet::escaped(name)
            || !names.insert(name.to_lowercase())
            || number == 0
            || !ids.insert(number)
            || !paths.insert(path.clone())
            || !matches!(state, "visible" | "hidden" | "veryHidden")
        {
            return Err(BAD);
        }
        let sheet = Sheet {
            name: name.to_owned(),
            state: state.to_owned(),
            ..Default::default()
        };
        let page = xml(&files, &path, MAIN, "worksheet")?;
        index.parse(sheet, page.root_element(), &strings, &mut text, p)?;
    }
    if !parts.is_empty() || !index.sheets.iter().any(|s| s.state == "visible") {
        return Err(BAD);
    }
    Ok((index, text))
}
