use super::*;
use package::{Links, Role::*};

#[derive(Default)]
pub(super) struct References {
    defined: BTreeSet<(Role, i32)>,
    notes: BTreeSet<(Role, i32)>,
    stories: BTreeSet<String>,
    comments: BTreeSet<i32>,
}

impl References {
    pub fn check(&self, pkg: &Package) -> Result<()> {
        if !self.notes.is_subset(&self.defined)
            || !self.comments.is_subset(&pkg.comments)
            || pkg
                .parts
                .iter()
                .any(|(path, r)| matches!(r, Header | Footer) && !self.stories.contains(path))
        {
            return Err(BAD);
        }
        Ok(())
    }
}

pub(super) struct Story<'a> {
    blocks: &'a mut Vec<Block>,
    text: &'a mut String,
    refs: &'a mut References,
    links: &'a Links,
    progress: &'a Progress,
    part: Part,
    tables: usize,
    paragraph: usize,
    section: &'static str,
    number: usize,
}

pub(super) fn id(n: Node<'_, '_>) -> Result<i32> {
    n.attribute((n.tag_name().namespace().ok_or(BAD)?, "id"))
        .ok_or(BAD)?
        .parse()
        .map_err(|_| BAD)
}

fn structural_extension(ns: &str) -> bool {
    ns.starts_with("http://schemas.microsoft.com/office/word/")
        || ns.starts_with("http://schemas.microsoft.com/office/drawing/")
        || ns == "http://schemas.openxmlformats.org/markup-compatibility/2006"
        || matches!(
            ns,
            "urn:schemas-microsoft-com:office:office"
                | "urn:schemas-microsoft-com:vml"
                | "http://schemas.openxmlformats.org/schemaLibrary/2006/main"
        )
}

fn unsupported(name: &str) -> Option<&'static str> {
    match name {
        "drawing" | "pict" | "txbxContent" | "textbox" | "chart" | "diagram" | "background"
        | "numPicBullet" => Some(DRAWING),
        "object" | "OLEObject" | "altChunk" | "subDoc" | "movie" | "control" | "mailMerge"
        | "attachedTemplate" => Some(EMBED),
        "ins" | "del" | "delText" | "delInstrText" | "trackRevisions" | "conflictIns"
        | "conflictDel" | "cellIns" | "cellDel" | "cellMerge" | "numberingChange" => {
            Some(REVISIONS)
        }
        s if s.starts_with("moveFrom") || s.starts_with("moveTo") || s.ends_with("Change") => {
            Some(REVISIONS)
        }
        "instrText" | "fldChar" | "fldSimple" | "dataBinding" | "sdt" | "sdtContent" => Some(FIELD),
        "customXml" | "customXmlPr" => Some(CUSTOM_XML),
        "AlternateContent" | "contentPart" | "sym" | "ruby" => Some(UNKNOWN),
        _ => None,
    }
}

impl<'a> Story<'a> {
    pub fn new(
        blocks: &'a mut Vec<Block>,
        text: &'a mut String,
        refs: &'a mut References,
        links: &'a Links,
        progress: &'a Progress,
    ) -> Self {
        Self {
            blocks,
            text,
            refs,
            links,
            progress,
            part: Part::default(),
            tables: 0,
            paragraph: 0,
            section: "red-word-main",
            number: 0,
        }
    }

    pub fn inspect(&mut self, doc: &Document<'_>, role: Role, num: usize) -> Result<Part> {
        let root = doc.root_element();
        let ns = root.tag_name().namespace().ok_or(BAD)?;
        let name = match role {
            Main => "document",
            Header => {
                self.section = "red-word-header";
                self.number = num;
                "hdr"
            }
            Footer => {
                self.section = "red-word-footer";
                self.number = num;
                "ftr"
            }
            Footnotes => {
                self.section = "red-word-footnote";
                "footnotes"
            }
            Endnotes => {
                self.section = "red-word-endnote";
                "endnotes"
            }
            Style(name) => name,
            _ => return Err(BAD),
        };
        let theme = role == Style("theme");
        if root.tag_name().name() != name
            || if theme {
                !matches!(
                    ns,
                    "http://schemas.openxmlformats.org/drawingml/2006/main"
                        | "http://purl.oclc.org/ooxml/drawingml/main"
                )
            } else {
                !matches!(ns, W | STRICT_W)
            }
        {
            return Err(BAD);
        }
        if role == Main
            && root
                .children()
                .filter(|n| n.has_tag_name((ns, "body")))
                .count()
                != 1
        {
            return Err(BAD);
        }
        let mut used = BTreeSet::new();
        for (i, n) in doc.descendants().enumerate() {
            if i % 1024 == 0 {
                self.progress.check()?;
            }
            if n.is_comment() {
                if !n
                    .ancestors()
                    .any(|a| matches!(a.tag_name().name(), "rsids" | "docVars" | "docId"))
                {
                    self.part.remove.push(n.range());
                }
                continue;
            }
            if n.is_text() {
                if n.text().is_some_and(|s| !s.trim().is_empty())
                    && !n.parent().is_some_and(|a| a.has_tag_name((ns, "t")))
                {
                    return Err(UNKNOWN);
                }
                continue;
            }
            if !n.is_element() {
                continue;
            }
            let key = n.tag_name().name();
            let space = n.tag_name().namespace().ok_or(UNKNOWN)?;
            let tracking_off = key == "trackRevisions"
                && role == Style("settings")
                && matches!(n.attribute((ns, "val")), Some("0" | "off" | "false"));
            if let Some(error) = unsupported(key)
                && !tracking_off
            {
                return Err(error);
            }
            let math_settings = role == Style("settings")
                && matches!(
                    space,
                    "http://schemas.openxmlformats.org/officeDocument/2006/math"
                        | "http://purl.oclc.org/ooxml/officeDocument/math"
                )
                && n.ancestors().any(|a| a.has_tag_name((space, "mathPr")));
            if space != ns
                && !math_settings
                && (!structural_extension(space) || matches!(key, "t" | "p" | "r" | "hyperlink"))
            {
                return Err(UNKNOWN);
            }
            if key == "t"
                && (matches!(role, Style(_))
                    || !n.parent().is_some_and(|a| a.has_tag_name((ns, "r")))
                    || !n.ancestors().any(|a| a.has_tag_name((ns, "p"))))
            {
                return Err(UNKNOWN);
            }
            if matches!(key, "docVars" | "rsids" | "docId") && role == Style("settings") {
                self.part.remove.push(n.range());
            }
            for a in n.attributes() {
                if matches!(a.namespace(), Some(R | STRICT_R)) {
                    if a.name() != "id" {
                        return Err(EMBED);
                    }
                    let link = self.links.get(a.value()).ok_or(BAD)?;
                    match (key, link.role) {
                        ("headerReference", Header) | ("footerReference", Footer)
                            if role == Main
                                && n.parent().is_some_and(|n| n.has_tag_name((ns, "sectPr"))) =>
                        {
                            self.refs.stories.insert(link.target.clone());
                        }
                        ("hyperlink", Link) if !matches!(role, Style(_)) => {}
                        _ => return Err(UNKNOWN),
                    }
                    used.insert(a.value());
                } else if a.namespace() == Some(ns)
                    && a.name().starts_with("rsid")
                    && !matches!(role, Style(_))
                {
                    self.part.remove.push(a.range());
                } else if matches!(a.name(), "author" | "initials" | "userId") {
                    return Err(UNKNOWN);
                }
            }
            let rid = n
                .attributes()
                .any(|a| matches!(a.namespace(), Some(R | STRICT_R)) && a.name() == "id");
            if matches!(key, "headerReference" | "footerReference") && !rid {
                return Err(BAD);
            }
            match key {
                "footnoteReference" | "endnoteReference" => {
                    self.refs.notes.insert((
                        if key == "footnoteReference" {
                            Footnotes
                        } else {
                            Endnotes
                        },
                        id(n)?,
                    ));
                }
                "footnote" | "endnote" if role == Style("settings") => {
                    let (parent, note) = if key == "footnote" {
                        ("footnotePr", Footnotes)
                    } else {
                        ("endnotePr", Endnotes)
                    };
                    if !n.parent().is_some_and(|p| p.has_tag_name((ns, parent))) || n.has_children()
                    {
                        return Err(BAD);
                    }
                    self.refs.notes.insert((note, id(n)?));
                }
                "footnote" | "endnote" => {
                    if !matches!((key, role), ("footnote", Footnotes) | ("endnote", Endnotes))
                        || !self.refs.defined.insert((role, id(n)?))
                    {
                        return Err(BAD);
                    }
                }
                "commentRangeStart" | "commentRangeEnd" | "commentReference" => {
                    self.refs.comments.insert(id(n)?);
                    if n.has_children() {
                        return Err(BAD);
                    }
                    self.part.remove.push(n.range());
                }
                "hyperlink" if rid || n.attribute((ns, "docLocation")).is_some() => {
                    if n.ancestors()
                        .skip(1)
                        .any(|p| p.has_tag_name((ns, "hyperlink")))
                    {
                        return Err(BAD);
                    }
                    if let (Some(first), Some(last)) = (n.first_child(), n.last_child()) {
                        self.part.remove.push(n.range().start..first.range().start);
                        self.part.remove.push(last.range().end..n.range().end);
                    } else {
                        self.part.remove.push(n.range());
                    }
                }
                _ => {}
            }
        }
        if self
            .links
            .iter()
            .any(|(id, r)| matches!(r.role, Header | Footer) && !used.contains(id.as_str()))
        {
            return Err(BAD);
        }
        if !matches!(role, Style(_)) {
            self.walk(root, Cell::default())?;
        }
        Ok(std::mem::take(&mut self.part))
    }

    fn walk(&mut self, n: Node<'_, '_>, mut cell: Cell) -> Result<()> {
        let name = n.tag_name().name();
        match name {
            "document" | "body" | "hdr" | "ftr" | "footnotes" | "endnotes" => {}
            "footnote" | "endnote" => {
                self.number = id(n)?.max(0) as usize;
                self.paragraph = 0;
            }
            "tbl" => {
                self.tables += 1;
                cell = Cell {
                    table: self.tables,
                    ..Default::default()
                };
            }
            "tr" if cell.table == 0 => return Err(BAD),
            "tc" if cell.row == 0 => return Err(BAD),
            "tr" | "tc" => {}
            "p" => {
                if self.blocks.len() >= 32_768 {
                    return Err(LIMIT);
                }
                if !self.blocks.is_empty() {
                    self.text.push('\n');
                }
                self.paragraph += 1;
                self.blocks.push(Block {
                    first: self.text.len(),
                    paragraph: self.paragraph,
                    section: self.section,
                    number: self.number,
                    cell,
                });
            }
            "t" => {
                if n.children().any(|c| !c.is_text())
                    || n.attributes().any(|a| {
                        a.name() != "space"
                            || a.namespace() != Some("http://www.w3.org/XML/1998/namespace")
                            || !matches!(a.value(), "default" | "preserve")
                    })
                {
                    return Err(BAD);
                }
                let text = n.text().unwrap_or_default();
                if !text.is_empty() {
                    let start = self.text.len();
                    self.text.push_str(text);
                    self.part.nodes.push(Span {
                        text: start..self.text.len(),
                        element: n.range(),
                        space: n
                            .attribute_node(("http://www.w3.org/XML/1998/namespace", "space"))
                            .map(|a| a.range_value()),
                    });
                }
            }
            "br"
            | "cr"
            | "tab"
            | "ptab"
            | "noBreakHyphen"
            | "softHyphen"
            | "footnoteReference"
            | "endnoteReference"
            | "footnoteRef"
            | "endnoteRef"
            | "separator"
            | "continuationSeparator" => {
                self.text.push(if matches!(name, "tab" | "ptab") {
                    '\t'
                } else {
                    '\n'
                });
            }
            "bookmarkStart"
            | "bookmarkEnd"
            | "proofErr"
            | "permStart"
            | "permEnd"
            | "lastRenderedPageBreak"
            | "commentRangeStart"
            | "commentRangeEnd"
            | "commentReference"
            | "r"
            | "hyperlink"
            | "bdo"
            | "dir"
            | "smartTag"
            | "smartTagPr" => {}
            "rPr" | "pPr" | "tblPr" | "tblGrid" | "tblPrEx" | "trPr" | "tcPr" | "sectPr"
            | "customXmlPr" => {
                if n.descendants()
                    .any(|c| matches!(c.tag_name().name(), "t" | "p" | "tbl"))
                {
                    return Err(UNKNOWN);
                }
                return Ok(());
            }
            _ => return Err(UNKNOWN),
        }
        if self.text.len() > MAX_TEXT {
            return Err(LIMIT);
        }
        for child in n.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "tr" if name == "tbl" => {
                    cell.row += 1;
                    cell.column = 0;
                }
                "tc" if name == "tr" => cell.column += 1,
                "tc" | "tr" => return Err(BAD),
                "p" | "tbl"
                    if !matches!(name, "body" | "tc" | "hdr" | "ftr" | "footnote" | "endnote") =>
                {
                    return Err(BAD);
                }
                "body" if name != "document" => return Err(BAD),
                "r" if !matches!(name, "p" | "hyperlink" | "bdo" | "dir" | "smartTag") => {
                    return Err(BAD);
                }
                "footnote" if name != "footnotes" => return Err(BAD),
                "endnote" if name != "endnotes" => return Err(BAD),
                "document" | "hdr" | "ftr" | "footnotes" | "endnotes" => return Err(BAD),
                _ => {}
            }
            self.walk(child, cell)?;
        }
        Ok(())
    }
}
