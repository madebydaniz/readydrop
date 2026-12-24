use super::*;
use std::collections::HashSet;

#[derive(Default)]
struct Span {
    style: usize,
    body: String,
}

impl Span {
    fn flush(&mut self, text: &mut String) {
        let s = &self.body;
        if self.style == 0 || s.trim().is_empty() {
            text.push_str(s);
        } else {
            let mark = "*".repeat(self.style);
            text.push_str(&s[..s.len() - s.trim_start().len()]);
            text.push_str(&mark);
            text.push_str(s.trim());
            text.push_str(&mark);
            text.push_str(&s[s.trim_end().len()..]);
        }
        self.body.clear();
    }
}

struct Styles {
    links: HashMap<String, String>,
    ordered: HashSet<(String, String)>,
    hidden: HashSet<String>,
    headings: HashMap<String, usize>,
    lists: HashMap<String, (String, String)>,
}

fn val<'a>(n: Node<'a, '_>, key: &str) -> Option<&'a str> {
    attr(child(n, key)?, "val")
}
fn hidden(n: Node<'_, '_>) -> bool {
    child(n, "rPr").is_some_and(|p| on(p, "vanish") || on(p, "webHidden") || on(p, "specVanish"))
}
fn heading(s: &str) -> Option<usize> {
    let s = s.to_ascii_lowercase();
    s.strip_prefix("heading")?
        .trim()
        .parse()
        .ok()
        .filter(|n| (1..=6).contains(n))
}
impl Styles {
    fn read(pkg: &mut Package) -> Result<Self> {
        let mut styles = Self {
            links: pkg.relationships("word/_rels/document.xml.rels", true)?,
            ordered: HashSet::new(),
            hidden: HashSet::new(),
            headings: HashMap::new(),
            lists: HashMap::new(),
        };
        if pkg.has("word/styles.xml") {
            let text = pkg.read("word/styles.xml")?;
            let doc = xml(&text)?;
            let mut parents = HashMap::new();
            for s in doc.root_element().children().filter(|n| named(*n, "style")) {
                let Some(id) = attr(s, "styleId") else {
                    continue;
                };
                if let Some(num) = child(s, "pPr").and_then(|p| child(p, "numPr"))
                    && let Some(number) = val(num, "numId").filter(|v| *v != "0")
                {
                    styles.lists.insert(
                        id.into(),
                        (number.into(), val(num, "ilvl").unwrap_or("0").into()),
                    );
                }
                if hidden(s) {
                    styles.hidden.insert(id.to_owned());
                }
                if let Some(k) = val(s, "name").and_then(heading) {
                    styles.headings.insert(id.into(), k);
                }
                if let Some(base) = val(s, "basedOn") {
                    parents.insert(id, base);
                }
            }
            for id in parents.keys() {
                let mut current = *id;
                for _ in 0..32 {
                    let Some(&next) = parents.get(current) else {
                        break;
                    };
                    if styles.hidden.contains(next) {
                        styles.hidden.insert((*id).into());
                        break;
                    }
                    current = next;
                }
            }
        }
        if pkg.has("word/numbering.xml") {
            let text = pkg.read("word/numbering.xml")?;
            let doc = xml(&text)?;
            let mut levels: HashMap<_, Vec<_>> = HashMap::new();
            let mut used = 0;
            for def in doc
                .root_element()
                .children()
                .filter(|n| named(*n, "abstractNum"))
            {
                for level in def.children().filter(|n| named(*n, "lvl")) {
                    if !matches!(val(level, "numFmt"), Some("bullet" | "none") | None) {
                        levels
                            .entry(attr(def, "abstractNumId").ok_or(BAD)?)
                            .or_default()
                            .push(attr(level, "ilvl").ok_or(BAD)?);
                    }
                }
            }
            for num in doc.root_element().children().filter(|n| named(*n, "num")) {
                if let Some(list) = val(num, "abstractNumId").and_then(|k| levels.get(k)) {
                    for level in list {
                        used += 1;
                        if used > 8192 {
                            return Err(LIMIT);
                        }
                        let id = attr(num, "numId").ok_or(BAD)?;
                        if id.len() > 16 || level.len() > 4 {
                            return Err(BAD);
                        }
                        styles.ordered.insert((id.into(), (*level).into()));
                    }
                }
            }
        }
        Ok(styles)
    }
    fn inline(&self, n: Node, out: &mut Output, depth: u8) -> Result<String> {
        if depth > 16 {
            return Err(LIMIT);
        }
        let mut text = String::new();
        let mut span = Span::default();
        for r in n.children().filter(Node::is_element) {
            out.p.check()?;
            match r.tag_name().name() {
                "r" => {
                    let props = child(r, "rPr");
                    if hidden(r)
                        || props
                            .and_then(|p| val(p, "rStyle"))
                            .is_some_and(|id| self.hidden.contains(id))
                    {
                        continue;
                    }
                    let mut s = String::new();
                    for c in r.children().filter(Node::is_element) {
                        match c.tag_name().name() {
                            "t" => s.push_str(&escape(c.text().unwrap_or_default())),
                            "tab" => s.push_str("    "),
                            "br" | "cr" => s.push_str("  \n"),
                            "noBreakHyphen" => s.push('‑'),
                            "rPr"
                            | "instrText"
                            | "fldChar"
                            | "commentReference"
                            | "lastRenderedPageBreak" => (),
                            _ => out.warn(OMIT),
                        }
                    }
                    let stars = props.map_or(0, |p| {
                        usize::from(on(p, "b") || on(p, "bCs")) * 2
                            + usize::from(on(p, "i") || on(p, "iCs"))
                    });
                    if stars != span.style {
                        span.flush(&mut text);
                        span.style = stars;
                    }
                    span.body.push_str(&s);
                }
                "hyperlink" => {
                    span.flush(&mut text);
                    let label = self.inline(r, out, depth + 1)?;
                    if label.trim().is_empty() {
                        continue;
                    }
                    let href = attr(r, "id")
                        .and_then(|id| self.links.get(id).cloned())
                        .or_else(|| attr(r, "anchor").map(|a| format!("#{a}")));
                    if let Some(s) = href.and_then(|h| link(&label, &h)) {
                        text.push_str(&s)
                    } else {
                        out.warn(OMIT);
                        text.push_str(&label)
                    }
                }
                "ins" | "moveTo" | "smartTag" | "sdt" | "sdtContent" | "fldSimple" => {
                    span.flush(&mut text);
                    text.push_str(&self.inline(r, out, depth + 1)?)
                }
                "del" | "moveFrom" | "pPr" | "bookmarkStart" | "bookmarkEnd"
                | "commentRangeStart" | "commentRangeEnd" | "proofErr" => (),
                _ => out.warn(OMIT),
            }
            if text.len() + span.body.len() > MAX {
                return Err(LIMIT);
            }
        }
        span.flush(&mut text);
        Ok(text)
    }
    fn paragraph(&self, n: Node, out: &mut Output) -> Result<(String, bool)> {
        let props = child(n, "pPr");
        let style = props.and_then(|p| val(p, "pStyle")).unwrap_or_default();
        if self.hidden.contains(style) {
            return Ok((String::new(), false));
        }
        let text = self.inline(n, out, 0)?;
        if text.trim().is_empty() {
            return Ok((String::new(), false));
        }
        let list = match props.and_then(|p| child(p, "numPr")) {
            Some(num) => val(num, "numId")
                .filter(|v| *v != "0")
                .map(|id| (id, val(num, "ilvl").unwrap_or("0"))),
            None => self
                .lists
                .get(style)
                .map(|(id, level)| (id.as_str(), level.as_str())),
        };
        if let Some((id, level)) = list {
            let depth = level.parse::<usize>().ok().filter(|v| *v <= 8).ok_or(BAD)?;
            let bullet = if self.ordered.contains(&(id.into(), level.into())) {
                "1."
            } else {
                "-"
            };
            return Ok((format!("{}{bullet} {text}", "    ".repeat(depth)), true));
        }
        if let Some(n) = self.headings.get(style).copied().or_else(|| heading(style)) {
            return Ok((format!("{} {text}", "#".repeat(n)), false));
        }
        Ok((text, false))
    }
    fn blocks(&self, root: Node, out: &mut Output, depth: u8) -> Result<()> {
        if depth > 16 {
            return Err(LIMIT);
        }
        let mut list = false;
        for block in root.children().filter(Node::is_element) {
            match block.tag_name().name() {
                "p" => {
                    let (s, item) = self.paragraph(block, out)?;
                    if s.is_empty() {
                        continue;
                    }
                    if list && !item {
                        out.push("\n")?
                    }
                    out.push(&s)?;
                    out.push(if item { "\n" } else { "\n\n" })?;
                    list = item
                }
                "tbl" => {
                    if list {
                        out.push("\n")?;
                        list = false
                    }
                    let mut rows = vec![];
                    let mut header = false;
                    let mut size = 0;
                    for row in block.children().filter(|n| named(*n, "tr")) {
                        if rows.is_empty() {
                            header = child(row, "trPr").is_some_and(|n| on(n, "tblHeader"))
                        }
                        let mut cells = vec![];
                        for cell in row.children().filter(|n| named(*n, "tc")) {
                            let mut parts = vec![];
                            for p in cell.children().filter(|n| named(*n, "p")) {
                                let s = self.paragraph(p, out)?.0;
                                size += s.len();
                                if size > MAX {
                                    return Err(LIMIT);
                                }
                                parts.push(s)
                            }
                            cells.push(parts.join("<br>"))
                        }
                        rows.push(cells)
                    }
                    out.table(&rows, header)?
                }
                "sdt" | "sdtContent" | "ins" => self.blocks(block, out, depth + 1)?,
                "sectPr" | "bookmarkStart" | "bookmarkEnd" | "del" | "moveFrom" => (),
                _ => out.warn(OMIT),
            }
        }
        Ok(())
    }
}
pub(super) fn convert(pkg: &mut Package, out: &mut Output) -> Result<()> {
    let styles = Styles::read(pkg)?;
    let data = pkg.read("word/document.xml")?;
    let doc = xml(&data)?;
    if doc.descendants().any(|n| {
        matches!(
            n.tag_name().name(),
            "drawing"
                | "pict"
                | "oMath"
                | "gridSpan"
                | "vMerge"
                | "headerReference"
                | "footerReference"
                | "object"
        ) || (named(n, "tbl") && n.ancestors().skip(1).any(|p| named(p, "tc")))
    }) {
        out.warn(OMIT)
    }
    let body = child(doc.root_element(), "body").ok_or(BAD)?;
    styles.blocks(body, out, 0)
}
