use super::*;

pub(super) fn escaped(text: &str) -> bool {
    text.as_bytes().windows(7).any(|s| {
        s[0] == b'_'
            && s[1].eq_ignore_ascii_case(&b'x')
            && s[6] == b'_'
            && s[2..6].iter().all(u8::is_ascii_hexdigit)
    })
}

fn string(item: Node<'_, '_>) -> Result<String> {
    let mut value = String::new();
    for child in elements(item) {
        let t = match child.tag_name().name() {
            "t" => child,
            "r" if elements(child).all(|n| matches!(n.tag_name().name(), "rPr" | "t")) => {
                one(child, "t")?
            }
            _ => return Err(UNKNOWN),
        };
        for part in t.children() {
            if !part.is_text() {
                return Err(UNKNOWN);
            }
            value.push_str(part.text().unwrap_or_default());
        }
    }
    if value.encode_utf16().count() > 32767 {
        return Err(LIMIT);
    }
    if escaped(&value) {
        return Err(UNKNOWN);
    }
    Ok(value)
}

pub(super) fn strings(files: &office::Files) -> Result<Vec<String>> {
    let path = "xl/sharedStrings.xml";
    if !files.contains_key(path) {
        return Ok(vec![]);
    }
    let doc = xml(files, path, MAIN, "sst")?;
    let mut table = vec![];
    for item in elements(doc.root_element()) {
        if table.len() >= MAX_CELLS {
            return Err(LIMIT);
        }
        if !item.has_tag_name((MAIN, "si")) {
            return Err(UNKNOWN);
        }
        table.push(string(item)?);
    }
    Ok(table)
}

fn value(cell: Node<'_, '_>, strings: &[String]) -> Result<(Kind, String)> {
    let format = cell.attribute("t").unwrap_or("n");
    if matches!(format, "str" | "e") {
        return Err(FORMULA);
    }
    if elements(cell)
        .any(|n| !n.has_tag_name((MAIN, if format == "inlineStr" { "is" } else { "v" })))
        || ["cm", "vm"].iter().any(|key| cell.has_attribute(*key))
    {
        return Err(UNKNOWN);
    }
    if elements(cell).next().is_none() {
        return if matches!(format, "n" | "inlineStr") {
            Ok((Kind::Text, String::new()))
        } else {
            Err(BAD)
        };
    }
    if format == "inlineStr" {
        return Ok((Kind::Text, string(one(cell, "is")?)?));
    }
    let v = one(cell, "v")?;
    if v.children().any(|n| !n.is_text()) {
        return Err(BAD);
    }
    let raw = v.text().unwrap_or_default();
    match format {
        "s" => Ok((
            Kind::Text,
            strings
                .get(raw.parse::<usize>().map_err(|_| BAD)?)
                .ok_or(BAD)?
                .clone(),
        )),
        "n" if raw.is_empty()
            || (raw.len() <= 64 && raw.parse::<f64>().is_ok_and(f64::is_finite)) =>
        {
            Ok((Kind::Number, raw.to_owned()))
        }
        "b" if matches!(raw, "0" | "1") => Ok((Kind::Boolean, raw.to_owned())),
        "n" | "b" => Err(BAD),
        _ => Err(UNKNOWN),
    }
}

fn number(n: Node<'_, '_>, key: &str, limit: u32) -> Result<u32> {
    n.attribute(key)
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|v| *v > 0 && *v <= limit)
        .ok_or(BAD)
}

fn flag(n: Node<'_, '_>, key: &str) -> Result<bool> {
    match n.attribute(key) {
        Some("true" | "1") => Ok(true),
        None | Some("false" | "0") => Ok(false),
        _ => Err(BAD),
    }
}

fn column(address: &str, row: u32) -> Result<u32> {
    let prefix = address.trim_end_matches(|c: char| c.is_ascii_digit());
    if !(1..=3).contains(&prefix.len())
        || !prefix.bytes().all(|b| b.is_ascii_uppercase())
        || address[prefix.len()..] != row.to_string()
    {
        return Err(BAD);
    }
    let col = prefix
        .bytes()
        .fold(0, |n, b| n * 26 + u32::from(b - b'A' + 1));
    if col > 16384 {
        return Err(BAD);
    }
    Ok(col)
}

impl Index {
    pub(super) fn parse(
        &mut self,
        mut sheet: Sheet,
        root: Node<'_, '_>,
        strings: &[String],
        text: &mut String,
        p: &Progress,
    ) -> Result<()> {
        if root
            .descendants()
            .any(|n| n.is_element() && n.tag_name().name() == "f")
        {
            return Err(FORMULA);
        }
        let mut last_col = 0;
        for child in elements(root) {
            match child.tag_name().name() {
                "sheetPr" | "dimension" | "sheetViews" | "sheetData" | "printOptions"
                | "pageMargins" | "pageSetup" => (),
                "sheetFormatPr" if !flag(child, "zeroHeight")? => (),
                "cols" => {
                    for col in elements(child) {
                        let min = number(col, "min", 16384)?;
                        let max = number(col, "max", 16384)?;
                        if !col.has_tag_name((MAIN, "col")) || min <= last_col || max < min {
                            return Err(BAD);
                        }
                        last_col = max;
                        if flag(col, "hidden")? {
                            sheet.hidden_cols.push((min, max));
                        }
                    }
                }
                _ => return Err(UNKNOWN),
            }
        }
        let mut last_row = 0;
        for row in elements(one(root, "sheetData")?) {
            p.check()?;
            let r = number(row, "r", 1048576)?;
            if !row.has_tag_name((MAIN, "row")) || r <= last_row {
                return Err(BAD);
            }
            last_row = r;
            let hidden = flag(row, "hidden")?;
            if hidden {
                if sheet.hidden_rows.len() >= MAX_CELLS {
                    return Err(LIMIT);
                }
                sheet.hidden_rows.push(r);
            }
            let mut last_col = 0;
            for cell in elements(row) {
                if !cell.has_tag_name((MAIN, "c")) {
                    return Err(UNKNOWN);
                }
                let address = cell.attribute("r").ok_or(BAD)?;
                let col = column(address, r)?;
                if col <= last_col {
                    return Err(BAD);
                }
                last_col = col;
                let (kind, content) = value(cell, strings)?;
                if content.is_empty() {
                    continue;
                }
                if self.cells.len() >= MAX_CELLS
                    || text.len() + usize::from(!text.is_empty()) + content.len() > MAX_TEXT
                {
                    return Err(LIMIT);
                }
                if !text.is_empty() {
                    text.push('\n');
                }
                let start = text.len();
                text.push_str(&content);
                let idx = sheet.hidden_cols.partition_point(|(_, end)| *end < col);
                self.cells.push(Cell {
                    sheet: self.sheets.len(),
                    row: r,
                    address: address.to_owned(),
                    hidden: hidden
                        || sheet.state != "visible"
                        || sheet
                            .hidden_cols
                            .get(idx)
                            .is_some_and(|(first, _)| *first <= col),
                    kind,
                    range: start..text.len(),
                });
            }
        }
        self.sheets.push(sheet);
        Ok(())
    }
}
