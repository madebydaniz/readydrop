use super::*;
use std::io::Write;
use zip::{ZipWriter, write::SimpleFileOptions};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const RELS: &str =
    r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;
const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Default Extension="png" ContentType="image/png"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>
</Types>"#;

pub(super) struct Writer {
    zip: ZipWriter<Cursor<Vec<u8>>>,
    body: String,
    rels: String,
    images: usize,
    media: usize,
    numbers: String,
    next: Option<u32>,
    list: usize,
}

// OCR may put a Latin label or a stray direction mark before a Persian
// sentence. Give each word one vote so a long product name cannot dominate.
fn rtl(text: &str) -> bool {
    use unicode_bidi::{BidiClass::*, bidi_class};

    let mut balance = 0;
    let mut first = None;
    let mut isolate = 0u32;
    for word in text.split_whitespace() {
        let mut vote = None;
        for ch in word.chars() {
            match bidi_class(ch) {
                LRI | RLI | FSI => isolate += 1,
                PDI => isolate = isolate.saturating_sub(1),
                class @ (R | AL | L) if isolate == 0 && ch.is_alphabetic() => {
                    vote.get_or_insert(class != L);
                }
                _ => {}
            }
        }
        if let Some(right) = vote {
            first.get_or_insert(right);
            balance += if right { 1 } else { -1 };
        }
    }
    balance > 0 || (balance == 0 && first.unwrap_or(false))
}

impl Writer {
    pub fn new() -> Self {
        Self {
            zip: ZipWriter::new(Cursor::new(vec![])),
            body: format!(
                r#"<w:document xmlns:w="{W}" xmlns:r="{REL}" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><w:body>"#
            ),
            rels: format!(
                r#"{RELS}<Relationship Id="styles" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="num" Type="{REL}/numbering" Target="numbering.xml"/>"#
            ),
            images: 0,
            media: 0,
            numbers: String::new(),
            next: None,
            list: 1,
        }
    }

    pub fn push(&mut self, xml: &str) -> Result<()> {
        if self.body.len() + xml.len() > 16 << 20 {
            return Err(LIMIT);
        }
        self.body.push_str(xml);
        Ok(())
    }

    fn file(&mut self, name: &str, data: &[u8]) -> Result<()> {
        self.zip
            .start_file(name, SimpleFileOptions::default())
            .map_err(|_| INVALID)?;
        self.zip.write_all(data).map_err(|_| INVALID)
    }

    pub fn image(&mut self, f: &Figure, input: &mut impl Read) -> Result<String> {
        use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
        let pixels = u64::from(f.width) * u64::from(f.height);
        if !(1..=12_000_000).contains(&pixels) || self.images >= 512 {
            return Err(LIMIT);
        }
        let mut bytes = vec![0; 4 * pixels as usize];
        input.read_exact(&mut bytes).map_err(|_| INVALID)?;
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&bytes, f.width, f.height, ExtendedColorType::Rgba8)
            .map_err(|_| INVALID)?;
        self.media += png.len();
        if self.media > 96 << 20 {
            return Err(LIMIT);
        }
        self.images += 1;
        let id = self.images;
        self.file(&format!("word/media/{id}.png"), &png)?;
        self.rels.push_str(&format!(
            r#"<Relationship Id="img{id}" Type="{REL}/image" Target="media/{id}.png"/>"#
        ));
        let ratio = f.height as f32 / f.width as f32;
        let width = f.points.min(450.).min(620. / ratio);
        let x = (12700. * width).round() as u32;
        let y = (12700. * width * ratio).round() as u32;
        Ok(format!(
            r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="{x}" cy="{y}"/><wp:docPr id="{id}" name="Image {id}"/>
<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic>
<pic:nvPicPr><pic:cNvPr id="{id}" name="{id}.png"/><pic:cNvPicPr/></pic:nvPicPr>
<pic:blipFill><a:blip r:embed="img{id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>
<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{x}" cy="{y}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>
</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
        ))
    }

    fn marker(&mut self, runs: &[Run]) -> Option<usize> {
        if let [first, _, ..] = runs {
            if matches!(first.word.as_str(), "•" | "▪" | "●" | "-") {
                self.next = None;
                return Some(1);
            }
            if let Some(n) = first
                .word
                .strip_suffix('.')
                .filter(|v| !v.starts_with('0') && v.len() <= 4)
                .and_then(|v| v.parse::<u32>().ok())
            {
                if self.next != Some(n) {
                    self.list += 1;
                    self.numbers.push_str(&format!(r#"<w:num w:numId="{}"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="{n}"/></w:lvlOverride></w:num>"#,self.list));
                }
                self.next = Some(n + 1);
                return Some(self.list);
            }
        }
        self.next = None;
        None
    }

    pub fn paragraph(&mut self, c: &Cell) -> Result<()> {
        let marker = self.marker(&c.runs);
        let runs = &c.runs[usize::from(marker.is_some())..];
        let text = runs
            .iter()
            .map(|r| r.word.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let bidi = rtl(&text);
        self.push("<w:p><w:pPr>")?;
        if let Some(n) = marker {
            self.push(&format!(
                r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="{n}"/></w:numPr>"#
            ))?;
        } else if runs
            .first()
            .is_some_and(|r| r.size >= 16. || r.size >= 14. && r.bold)
            && text.chars().count() < 120
        {
            self.push(r#"<w:pStyle w:val="Heading1"/>"#)?;
        }
        if bidi {
            // Word paragraph justification is relative to the writing direction.
            self.push("<w:bidi/>")?;
        }
        self.push("</w:pPr>")?;
        let base = if bidi {
            unicode_bidi::Level::rtl()
        } else {
            unicode_bidi::Level::ltr()
        };
        let info = unicode_bidi::BidiInfo::new(&text, Some(base));
        // Levels are indexed by byte. Keep logical order and the original
        // formatting boundaries, including the space before each later word.
        let mut start = 0;
        for (i, run) in runs.iter().enumerate() {
            let end = start + usize::from(i != 0) + run.word.len();
            while start < end {
                let right = info.levels[start].is_rtl();
                let next = text[start..end]
                    .char_indices()
                    .find(|(j, _)| info.levels[start + j].is_rtl() != right)
                    .map_or(end, |(j, _)| start + j);
                self.text_run(run, &text[start..next], right)?;
                start = next;
            }
        }
        self.push("</w:p>")
    }

    fn text_run(&mut self, r: &Run, text: &str, right: bool) -> Result<()> {
        self.push("<w:r><w:rPr>")?;
        if r.bold {
            self.push("<w:b/><w:bCs/>")?;
        }
        if r.italic {
            self.push("<w:i/><w:iCs/>")?;
        }
        if (6.0..=72.).contains(&r.size) {
            let size = (r.size * 2.).round() as u32;
            self.push(&format!(
                r#"<w:sz w:val="{size}"/><w:szCs w:val="{size}"/>"#
            ))?;
        }
        if right {
            self.push("<w:rtl/>")?;
        }
        self.push(r#"</w:rPr><w:t xml:space="preserve">"#)?;
        self.push(
            &text
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;"),
        )?;
        self.push("</w:t></w:r>")
    }

    pub fn table(&mut self, rows: &[Row]) -> Result<()> {
        let width = 9000 / rows[0].cells.len();
        self.push(r#"<w:tbl><w:tblPr><w:tblW w:w="9000" w:type="dxa"/><w:tblBorders>"#)?;
        for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
            self.push(&format!(
                r#"<w:{side} w:val="single" w:sz="4" w:color="999999"/>"#
            ))?;
        }
        self.push("</w:tblBorders></w:tblPr><w:tblGrid>")?;
        for _ in &rows[0].cells {
            self.push(&format!(r#"<w:gridCol w:w="{width}"/>"#))?;
        }
        self.push("</w:tblGrid>")?;
        for row in rows {
            self.push("<w:tr>")?;
            for cell in &row.cells {
                self.push(&format!(
                    r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/></w:tcPr>"#
                ))?;
                self.paragraph(cell)?;
                self.push("</w:tc>")?;
            }
            self.push("</w:tr>")?;
        }
        self.push("</w:tbl>")
    }

    pub fn finish(mut self) -> Result<Vec<u8>> {
        self.push(r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1080" w:right="1080" w:bottom="1080" w:left="1080" w:header="540" w:footer="540" w:gutter="0"/></w:sectPr></w:body></w:document>"#)?;
        self.file("[Content_Types].xml", TYPES.as_bytes())?;
        self.file("_rels/.rels",format!(r#"{RELS}<Relationship Id="doc" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#).as_bytes())?;
        self.file("word/styles.xml",format!(r#"<w:styles xmlns:w="{W}">
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:outlineLvl w:val="0"/></w:pPr></w:style></w:styles>"#).as_bytes())?;
        self.file("word/numbering.xml",format!(r#"<w:numbering xmlns:w="{W}">
<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/></w:lvl></w:abstractNum>
<w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl></w:abstractNum>
<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>{}</w:numbering>"#,self.numbers).as_bytes())?;
        self.rels.push_str("</Relationships>");
        let rels = std::mem::take(&mut self.rels);
        self.file("word/_rels/document.xml.rels", rels.as_bytes())?;
        let body = std::mem::take(&mut self.body);
        self.file("word/document.xml", body.as_bytes())?;
        Ok(self.zip.finish().map_err(|_| INVALID)?.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(s: &str) -> Cell {
        Cell {
            x: 0.,
            runs: vec![Run {
                word: s.into(),
                size: 18.,
                bold: true,
                italic: true,
            }],
        }
    }

    #[test]
    fn word_paragraph_direction_uses_context_without_reordering_text() {
        for (text, expected) in [
            ("\u{200e}xy\u{200f} یک نمونه فارسی است.", true),
            ("PortableStudio برای ویرایش عکس", true),
            ("۱۲۳۴۵۶ سند خرید", true),
            ("Invoice A-۳۱-۷ on 2026/12/14 برای دفتر", false),
            ("سند RD-۴۱-۵۹", true),
            ("گزارش For review next Monday", false),
            ("Öl, schöne Grüße aus Köln — سلام", false),
            ("2026/۱۲/۳۱ 123", false),
        ] {
            let mut w = Writer::new();
            w.paragraph(&cell(text)).unwrap();
            assert_eq!(w.body.contains("<w:bidi/>"), expected, "{text}");
            assert!(w.body.contains("Heading1"));
            assert!(!w.body.contains("<w:jc "));
        }
    }

    #[test]
    fn word_mixed_table_runs_retain_styles_and_logical_order() {
        let text = "گزارش فارسی App-21 برای Wien ۱۴۰۵/۰۱/۱۲";
        let mut w = Writer::new();
        w.table(&[Row {
            mid: 0.,
            h: 12.,
            cells: vec![cell(text), cell("Page")],
        }])
        .unwrap();
        let xml = format!("{}</w:body></w:document>", w.body);
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let mut seen = String::new();
        for r in doc.descendants().filter(|n| n.has_tag_name((W, "r"))) {
            let has = |name: &str| r.descendants().any(|n| n.has_tag_name((W, name)));
            let value = r
                .descendants()
                .find(|n| n.is_text())
                .unwrap()
                .text()
                .unwrap();
            assert!(has("b") && has("bCs") && has("i") && has("iCs") && has("szCs"));
            if value.contains("گزارش") || value.contains("برای") {
                assert!(has("rtl"));
            }
            if value.contains("App") || value.contains("Wien") || value.contains("۱۴۰۵") {
                assert!(!has("rtl"));
            }
            seen.push_str(value);
        }
        assert_eq!(seen, format!("{text}Page"));
        assert_eq!(xml.matches("<w:bidi/>").count(), 1);
    }
}
