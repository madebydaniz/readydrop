use super::*;
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\r', "&#13;")
}

impl Cell {
    fn edits(&self, ranges: &[Range<usize>]) -> Vec<Range<usize>> {
        let start = self.range.start;
        let first = ranges.partition_point(|r| r.end <= start);
        ranges[first..]
            .iter()
            .take_while(|r| r.start < self.range.end)
            .map(|r| r.start - start..r.end - start)
            .collect()
    }
    fn rendered(&self, doc: &Review, marker: &str, ranges: &[Range<usize>]) -> (Kind, String) {
        let value = &doc.text[self.range.clone()];
        let edits = self.edits(ranges);
        if edits.is_empty() {
            (self.kind, value.to_owned())
        } else {
            (Kind::Text, replace_text(value, edits, marker))
        }
    }
}

impl Index {
    pub(in crate::flow::redact) fn verifies(
        &self,
        copy: &Self,
        text: &str,
        doc: &Review,
        marker: &str,
    ) -> bool {
        let ranges = doc.ranges();
        self.sheets == copy.sheets
            && self.cells.len() == copy.cells.len()
            && self.cells.iter().zip(&copy.cells).all(|(a, b)| {
                let (kind, expected) = a.rendered(doc, marker, &ranges);
                a.sheet == b.sheet
                    && a.address == b.address
                    && b.kind == kind
                    && text[b.range.clone()] == expected
            })
    }

    pub(in crate::flow::redact) fn export(
        &self,
        doc: &Review,
        marker: &str,
        p: &Progress,
    ) -> Result<Vec<u8>> {
        let ranges = doc.ranges();
        if ranges.iter().any(|r| !self.contains(r)) {
            return Err(BAD);
        }
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let mut put = |name: &str, data: &str| -> Result<()> {
            p.check()?;
            if data.len() as u64 > office::PART {
                return Err(LIMIT);
            }
            zip.start_file(name, SimpleFileOptions::default())
                .map_err(|_| BAD)?;
            zip.write_all(data.as_bytes()).map_err(|_| BAD)
        };
        let mut types = format!(
            r#"<Types xmlns="{TYPES}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{WORKBOOK}"/>"#
        );
        put(
            "_rels/.rels",
            &format!(
                r#"<Relationships xmlns="{PACKAGE}"><Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        )?;
        let mut rels = format!(r#"<Relationships xmlns="{PACKAGE}">"#);
        let active = self
            .sheets
            .iter()
            .position(|s| s.state == "visible")
            .ok_or(BAD)?;
        let mut book = format!(
            r#"<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><bookViews><workbookView activeTab="{active}"/></bookViews><sheets>"#
        );
        let mut cells = self.cells.iter().peekable();
        for (i, sheet) in self.sheets.iter().enumerate() {
            let id = i + 1;
            let name = format!("worksheets/sheet{id}.xml");
            types.push_str(&format!(r#"<Override PartName="/xl/{name}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
            rels.push_str(&format!(
                r#"<Relationship Id="rId{id}" Type="{OFFICE}/worksheet" Target="{name}"/>"#
            ));
            book.push_str(&format!(
                r#"<sheet name="{}" sheetId="{id}" state="{}" r:id="rId{id}"/>"#,
                escape(&sheet.name),
                sheet.state
            ));
            let mut xml = format!(r#"<worksheet xmlns="{MAIN}">"#);
            if !sheet.hidden_cols.is_empty() {
                xml.push_str("<cols>");
                for (min, max) in &sheet.hidden_cols {
                    xml.push_str(&format!(r#"<col min="{min}" max="{max}" hidden="1"/>"#));
                }
                xml.push_str("</cols>");
            }
            xml.push_str("<sheetData>");
            let mut hidden = sheet.hidden_rows.iter().copied().peekable();
            loop {
                p.check()?;
                let row = cells.peek().filter(|c| c.sheet == i).map(|c| c.row);
                let Some(row) = row.into_iter().chain(hidden.peek().copied()).min() else {
                    break;
                };
                let attr = if hidden.next_if_eq(&row).is_some() {
                    r#" hidden="1""#
                } else {
                    ""
                };
                xml.push_str(&format!(r#"<row r="{row}"{attr}>"#));
                while let Some(cell) = cells.next_if(|c| c.sheet == i && c.row == row) {
                    let (kind, value) = cell.rendered(doc, marker, &ranges);
                    let addr = &cell.address;
                    match kind {
                        Kind::Text => {
                            if value.encode_utf16().count() > 32767 || sheet::escaped(&value) {
                                return Err(UNKNOWN);
                            }
                            xml.push_str(&format!(r#"<c r="{addr}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,escape(&value)));
                        }
                        Kind::Boolean | Kind::Number => {
                            let t = if kind == Kind::Boolean { "b" } else { "n" };
                            xml.push_str(&format!(r#"<c r="{addr}" t="{t}"><v>{value}</v></c>"#));
                        }
                    }
                }
                xml.push_str("</row>");
            }
            xml.push_str("</sheetData></worksheet>");
            put(&format!("xl/{name}"), &xml)?;
        }
        put(office::TYPES, &(types + "</Types>"))?;
        put("xl/workbook.xml", &(book + "</sheets></workbook>"))?;
        put("xl/_rels/workbook.xml.rels", &(rels + "</Relationships>"))?;
        Ok(zip.finish().map_err(|_| BAD)?.into_inner())
    }
}
