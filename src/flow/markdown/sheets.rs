use super::*;

pub(super) fn catalog(pkg: &mut Package) -> Result<(Vec<Sheet>, bool)> {
    let links = pkg.relationships("xl/_rels/workbook.xml.rels", false)?;
    let data = pkg.read("xl/workbook.xml")?;
    let doc = xml(&data)?;
    let root = doc.root_element();
    let mac = child(root, "workbookPr")
        .is_some_and(|p| matches!(attr(p, "date1904"), Some("1" | "true")));
    let mut list = vec![];
    for s in child(root, "sheets")
        .ok_or(BAD)?
        .children()
        .filter(|n| named(*n, "sheet"))
    {
        if list.len() >= 256 {
            return Err(LIMIT);
        }
        if attr(s, "name").is_none_or(|name| name.len() > 256) {
            return Err(BAD);
        }
        let target = links.get(attr(s, "id").ok_or(BAD)?).ok_or(BAD)?;
        let path = if let Some(s) = target.strip_prefix('/') {
            s.to_owned()
        } else {
            format!("xl/{target}")
        };
        if !pkg.has(&path) {
            return Err(BAD);
        }
        list.push(Sheet {
            name: attr(s, "name").ok_or(BAD)?.into(),
            visible: attr(s, "state").is_none_or(|v| v == "visible"),
            path,
        });
    }
    if list.is_empty() {
        return Err(BAD);
    }
    Ok((list, mac))
}

#[derive(Clone, Copy, Default)]
enum Format {
    #[default]
    Raw,
    Date,
    Time,
    Both,
    Pct(usize),
    Pad(usize),
    Other,
}
// Recognize only simple calendar/clock formats. Decorations, literals,
// escapes and multiple sections fall back to the original numeric value.
fn temporal(code: &str) -> Format {
    let code = code.strip_suffix("am/pm").unwrap_or(code);
    let mut date = false;
    let mut time = false;
    let mut tokens = code.chars().peekable();
    while let Some(c) = tokens.next() {
        let mut len = 1;
        while tokens.next_if_eq(&c).is_some() {
            len += 1;
        }
        match c {
            'y' | 'd' if len <= 4 => date = true,
            'h' | 's' if len <= 2 => time = true,
            'm' if len <= 5 => (),
            '-' | '/' | '.' | ':' | ',' | ' ' => (),
            _ => return Format::Other,
        }
    }
    match (date, time) {
        (true, true) => Format::Both,
        (true, false) => Format::Date,
        (false, true) => Format::Time,
        _ => Format::Other,
    }
}

fn styles(pkg: &mut Package) -> Result<Vec<Format>> {
    if !pkg.has("xl/styles.xml") {
        return Ok(vec![]);
    }
    let data = pkg.read("xl/styles.xml")?;
    let doc = xml(&data)?;
    let mut custom = HashMap::new();
    for n in doc.descendants().filter(|n| named(*n, "numFmt")) {
        let code = attr(n, "formatCode").ok_or(BAD)?.to_ascii_lowercase();
        let fmt = if code.len() <= 32 && code.chars().all(|c| c == '0') {
            Format::Pad(code.len())
        } else if let Some(p) = code
            .strip_suffix('%')
            .filter(|p| p.chars().all(|c| c == '0' || c == '.'))
        {
            Format::Pct(p.split_once('.').map_or(0, |(_, n)| n.len().min(12)))
        } else {
            temporal(&code)
        };
        custom.insert(attr(n, "numFmtId").ok_or(BAD)?, fmt);
    }
    let Some(xfs) = child(doc.root_element(), "cellXfs") else {
        return Ok(vec![]);
    };
    xfs.children()
        .filter(|n| named(*n, "xf"))
        .map(|xf| {
            let id = attr(xf, "numFmtId").unwrap_or("0");
            Ok(match id.parse::<usize>().map_err(|_| BAD)? {
                0 | 1 | 49 => Format::Raw,
                9 => Format::Pct(0),
                10 => Format::Pct(2),
                14..=17 => Format::Date,
                18..=21 => Format::Time,
                22 => Format::Both,
                _ => custom.get(id).copied().unwrap_or(Format::Other),
            })
        })
        .collect()
}
fn numeric(value: &str, fmt: Format, mac: bool, out: &mut Output) -> Result<String> {
    let x = value
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .ok_or(BAD)?;
    match fmt {
        Format::Raw => (),
        Format::Other => out.warn("md-format"),
        Format::Pad(n) => {
            if x.fract() == 0. && x.abs() < 1e16 {
                return Ok(format!("{:0n$}", x as i64));
            } else {
                out.warn("md-format")
            }
        }
        Format::Pct(n) if (x * 100.).is_finite() => return Ok(format!("{:.n$}%", x * 100.)),
        Format::Pct(_) => return Err(BAD),
        Format::Date | Format::Time | Format::Both => {
            // Excel's 1900 calendar includes a nonexistent leap day.
            let offset = if mac {
                24107
            } else if x < 60. {
                25568
            } else {
                25569
            };
            if !mac && x.floor() == 60. {
                out.warn("md-format")
            } else if (0.0..3_000_000.).contains(&x) {
                let seconds = (x * 86400.).round() as i64 - offset * 86400;
                let t = jiff::Timestamp::from_second(seconds).map_err(|_| BAD)?;
                let pattern = match fmt {
                    Format::Time => "%T",
                    Format::Date if seconds % 86400 == 0 => "%F",
                    _ => "%F %T",
                };
                return Ok(t.strftime(pattern).to_string());
            } else {
                out.warn("md-format")
            }
        }
    }
    Ok(value.into())
}
fn rich(n: Node) -> String {
    n.descendants()
        .filter(|t| named(*t, "t") && !t.ancestors().any(|a| named(a, "rPh")))
        .filter_map(|t| t.text())
        .collect()
}
struct Book {
    strings: Vec<String>,
    formats: Vec<Format>,
    mac: bool,
}
impl Book {
    fn cell(&self, c: Node, out: &mut Output) -> Result<String> {
        let value = child(c, "v").and_then(|v| v.text()).unwrap_or_default();
        let kind = attr(c, "t").unwrap_or("n");
        if let Some(f) = child(c, "f")
            && (value.is_empty() || kind == "e" || (kind == "n" && value.parse::<f64>().is_err()))
        {
            out.warn("md-formula");
            return Ok(match f.text() {
                Some(s) => format!("Formula (no cached result): ={}", escape(s)),
                None => "Formula (no cached result or expression)".into(),
            });
        }
        let number = |s: &str| s.parse::<usize>().map_err(|_| BAD);
        Ok(match kind {
            "inlineStr" => escape(&rich(c)),
            _ if value.is_empty() => String::new(),
            "s" => escape(self.strings.get(number(value)?).ok_or(BAD)?),
            "b" => match value {
                "0" => "FALSE".into(),
                "1" => "TRUE".into(),
                _ => return Err(BAD),
            },
            "n" => numeric(
                value,
                self.formats
                    .get(number(attr(c, "s").unwrap_or("0"))?)
                    .copied()
                    .unwrap_or_default(),
                self.mac,
                out,
            )?,
            "d" | "str" | "e" => escape(value),
            _ => return Err(BAD),
        })
    }

    fn sheet(&self, pkg: &mut Package, s: &Sheet, out: &mut Output) -> Result<()> {
        let text = pkg.read(&s.path)?;
        let doc = xml(&text)?;
        if doc.descendants().any(|n| {
            matches!(
                n.tag_name().name(),
                "drawing" | "mergeCell" | "picture" | "oleObjects" | "legacyDrawing"
            )
        }) {
            out.warn(OMIT)
        }
        let Some(data) = child(doc.root_element(), "sheetData") else {
            return Err("md-sheet-type");
        };
        let mut rows: Vec<Vec<String>> = vec![];
        let mut size = 0;
        let mut count = 0;
        for row in data.children().filter(|n| named(*n, "row")) {
            out.p.check()?;
            let index = attr(row, "r")
                .map(str::parse::<usize>)
                .transpose()
                .map_err(|_| BAD)?
                .unwrap_or(rows.len() + 1);
            if index > 50000 {
                return Err(LIMIT);
            }
            if index <= rows.len() {
                return Err(BAD);
            }
            rows.resize_with(index, Vec::new);
            let cells = &mut rows[index - 1];
            for c in row.children().filter(|n| named(*n, "c")) {
                let col = match attr(c, "r") {
                    Some(r) => column(r)?,
                    None => cells.len() + 1,
                };
                if col <= cells.len() {
                    return Err(BAD);
                }
                count += col - cells.len();
                if col > 512 || count > 250_000 {
                    return Err(LIMIT);
                }
                let cell = self.cell(c, out)?;
                size += cell.len();
                if size > MAX {
                    return Err(LIMIT);
                }
                cells.resize(col - 1, String::new());
                cells.push(cell)
            }
        }
        if let Some(links) = child(doc.root_element(), "hyperlinks") {
            let (dir, file) = s.path.rsplit_once('/').ok_or(BAD)?;
            let targets = pkg.relationships(&format!("{dir}/_rels/{file}.rels"), true)?;
            for h in links.children().filter(|n| named(*n, "hyperlink")) {
                let r = attr(h, "ref").ok_or(BAD)?;
                if let Some(target) = attr(h, "id").and_then(|id| targets.get(id))
                    && let Ok(i) = r
                        .trim_start_matches(|c: char| c.is_ascii_alphabetic())
                        .parse::<usize>()
                    && let Some(v) = rows
                        .get_mut(i.saturating_sub(1))
                        .and_then(|row| row.get_mut(column(r).ok()? - 1))
                    && let Some(l) = link(v, target)
                {
                    size += l.len();
                    if size > MAX {
                        return Err(LIMIT);
                    }
                    *v = l;
                } else {
                    out.warn(OMIT)
                }
            }
        }
        out.push(&format!("## {}\n\n", escape(&s.name)))?;
        out.table(&rows, false)
    }
}
pub(super) fn column(s: &str) -> Result<usize> {
    let mut col = 0;
    for b in s.bytes().take_while(u8::is_ascii_uppercase) {
        col = col * 26 + usize::from(b - b'A' + 1);
        if col > 512 {
            return Err(LIMIT);
        }
    }
    if col == 0 { Err(BAD) } else { Ok(col) }
}
pub(super) fn convert(
    pkg: &mut Package,
    out: &mut Output,
    all: bool,
    selected: Option<&[String]>,
) -> Result<()> {
    let (sheets, mac) = catalog(pkg)?;
    if selected.is_some_and(|names| {
        names
            .iter()
            .any(|name| !sheets.iter().any(|s| &s.name == name))
    }) {
        return Err("md-sheets-missing");
    }
    let sheets: Vec<_> = sheets
        .iter()
        .filter(|s| selected.map_or(all || s.visible, |names| names.contains(&s.name)))
        .collect();
    if sheets.is_empty() {
        return Err("md-no-sheets");
    }
    let mut book = Book {
        formats: styles(pkg)?,
        mac,
        strings: vec![],
    };
    if pkg.has("xl/sharedStrings.xml") {
        let strings = pkg.read("xl/sharedStrings.xml")?;
        book.strings = xml(&strings)?
            .root_element()
            .children()
            .filter(|n| named(*n, "si"))
            .map(rich)
            .collect();
    }
    for s in sheets {
        out.p.check()?;
        book.sheet(pkg, s, out)?
    }
    Ok(())
}
