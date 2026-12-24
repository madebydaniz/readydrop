use super::*;
use package::{Package, Role};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, BTreeSet};

mod package;
mod story;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const STRICT_W: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const STRICT_R: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";
const BAD: &str = "red-word-invalid";
const UNKNOWN: &str = "red-word-unknown";
const DRAWING: &str = "red-word-drawing";
const EMBED: &str = "red-word-embed";
const FIELD: &str = "red-word-field";
const REVISIONS: &str = "red-word-revisions";
const SIGNED: &str = "red-word-signed";
const LOCKED: &str = "red-word-locked";
const MACRO: &str = "red-word-macro";
const CUSTOM_XML: &str = "red-word-xml";

fn xml(bytes: &[u8]) -> Result<Document<'_>> {
    let s = std::str::from_utf8(bytes).map_err(|_| BAD)?;
    if s.contains("<!DOCTYPE") {
        return Err(BAD);
    }
    if let Some(header) = s
        .trim_start_matches('\u{feff}')
        .strip_prefix("<?xml")
        .and_then(|h| h.split_once("?>"))
        .map(|(h, _)| h)
        && let Some((_, enc)) = header.split_once("encoding")
        && !enc
            .split(['\'', '"'])
            .nth(1)
            .is_some_and(|e| e.eq_ignore_ascii_case("UTF-8"))
    {
        return Err(UNKNOWN);
    }
    let doc = crate::flow::markdown::xml(s).map_err(|e| if e == LIMIT { LIMIT } else { BAD })?;
    if doc.descendants().any(|n| n.is_pi()) {
        return Err(UNKNOWN);
    }
    if doc
        .descendants()
        .any(|n| n.ancestors().take(66).count() > 65)
    {
        return Err(LIMIT);
    }
    Ok(doc)
}

#[derive(Default, Clone, Copy)]
struct Cell {
    table: usize,
    row: usize,
    column: usize,
}

struct Block {
    first: usize,
    paragraph: usize,
    section: &'static str,
    number: usize,
    cell: Cell,
}

impl Block {
    fn label(&self) -> String {
        use crate::i18n::tr;
        let mut label = tr(self.section);
        if self.number > 0 {
            label.push_str(&format!(" {}", self.number));
        }
        let Cell { table, row, column } = self.cell;
        if table > 0 {
            label.push_str(&format!(
                " · {} {table} / {} {row} / {} {column}",
                tr("red-word-table"),
                tr("red-word-row"),
                tr("red-word-cell")
            ));
        }
        label.push_str(&format!(
            " · {} {}",
            tr("red-word-paragraph"),
            self.paragraph
        ));
        label
    }
}

// Source coordinates are independent of visual wrapping, preview sections and UI language.
// Each text node owns a UTF-8 interval in the scan and an element interval in its XML part.
struct Span {
    text: Range<usize>,
    element: Range<usize>,
    space: Option<Range<usize>>,
}
#[derive(Default)]
struct Part {
    nodes: Vec<Span>,
    remove: Vec<Range<usize>>,
}
#[derive(Default)]
pub(in crate::flow) struct Index {
    parts: BTreeMap<String, Part>,
    blocks: Vec<Block>,
}

impl Index {
    pub fn location(&self, at: usize) -> String {
        let index = self.blocks.partition_point(|b| b.first <= at);
        self.blocks[index - 1].label()
    }
    pub fn labels(&self, text: &str) -> Vec<(usize, String)> {
        let mut line = 0;
        let mut start = 0;
        self.blocks
            .iter()
            .map(|b| {
                line += text[start..b.first].bytes().filter(|c| *c == b'\n').count();
                start = b.first;
                (line, b.label())
            })
            .collect()
    }
    pub(super) fn memory(&self) -> usize {
        self.blocks.capacity() * size_of::<Block>()
            + self
                .parts
                .iter()
                .map(|(k, p)| {
                    k.len()
                        + size_of::<Part>()
                        + p.nodes.capacity() * size_of::<Span>()
                        + p.remove.capacity() * size_of::<Range<usize>>()
                })
                .sum::<usize>()
    }
    pub(super) fn export(
        &self,
        data: &[u8],
        doc: &Review,
        marker: &str,
        p: &Progress,
    ) -> Result<Vec<u8>> {
        let mut package = Package::read(data, p)?;
        let ranges = doc.ranges();
        for (name, part) in &self.parts {
            p.check()?;
            let bytes = package.files.get_mut(name).ok_or(BAD)?;
            let raw = std::str::from_utf8(bytes).map_err(|_| BAD)?;
            let mut edits: Vec<_> = part
                .remove
                .iter()
                .map(|r| (r.clone(), String::new()))
                .collect();
            for node in &part.nodes {
                let s = &node.text;
                let first = ranges.partition_point(|r| r.end <= s.start);
                if first == ranges.len() || ranges[first].start >= s.end {
                    continue;
                }
                let mut next = String::new();
                let mut at = s.start;
                for hit in ranges[first..].iter().take_while(|r| r.start < s.end) {
                    if hit.start >= at {
                        next.push_str(&doc.text[at..hit.start]);
                        next.push_str(marker);
                    }
                    at = hit.end.min(s.end);
                }
                next.push_str(&doc.text[at..s.end]);
                let element = &raw[node.element.clone()];
                let open = element.find('>').ok_or(BAD)?;
                let close = element.rfind("</").ok_or(BAD)?;
                let mut start = element[..open].to_owned();
                if let Some(space) = &node.space {
                    start.replace_range(
                        space.start - node.element.start..space.end - node.element.start,
                        "preserve",
                    );
                } else {
                    start.push_str(" xml:space=\"preserve\"");
                }
                let value = next
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
                    .replace('\r', "&#13;");
                edits.push((
                    node.element.clone(),
                    format!("{start}>{value}{}", &element[close..]),
                ));
            }
            if edits.is_empty() {
                continue;
            }
            edits.sort_unstable_by_key(|(r, _)| r.start);
            let mut next = String::new();
            let mut pos = 0;
            for (r, value) in edits {
                if r.start < pos {
                    return Err(BAD);
                }
                next.push_str(&raw[pos..r.start]);
                next.push_str(&value);
                pos = r.end;
            }
            next.push_str(&raw[pos..]);
            *bytes = next.into_bytes();
        }
        package.pack(p)
    }
}

pub(super) fn read(data: &[u8], p: &Progress, clean: bool) -> Result<(Index, String)> {
    let package = Package::read(data, p)?;
    let mut index = Index::default();
    let mut text = String::new();
    let mut refs = story::References::default();
    let mut parts: Vec<_> = package.parts.iter().collect();
    parts.sort_by_key(|(_, role)| **role);
    let mut counts = BTreeMap::new();
    let mut nodes_left = 400_000usize;
    for (name, &role) in parts {
        p.check()?;
        if role == Role::Discard {
            if clean {
                return Err(BAD);
            }
            continue;
        }
        let links = &package.links[name];
        if clean && links.values().any(|r| r.role == Role::Link) {
            return Err(BAD);
        }
        let doc = xml(&package.files[name])?;
        nodes_left = nodes_left
            .checked_sub(doc.descendants().count())
            .ok_or(LIMIT)?;
        let number = counts.entry(role).or_insert(0);
        *number += 1;
        let mut story = story::Story::new(&mut index.blocks, &mut text, &mut refs, links, p);
        let part = story.inspect(&doc, role, *number)?;
        if clean && !part.remove.is_empty() {
            return Err(BAD);
        }
        index.parts.insert(name.to_owned(), part);
    }
    refs.check(&package)?;
    Ok((index, text))
}

pub(super) fn preview(text: &str, ranges: Vec<Range<usize>>, marker: &str) -> String {
    let mut out = String::new();
    let mut pos = 0;
    for r in ranges {
        out.push_str(&text[pos..r.start]);
        out.push_str(marker);
        pos = r.end;
    }
    out.push_str(&text[pos..]);
    out
}
