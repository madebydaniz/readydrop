use super::*;
use lopdf::{Dictionary, StringFormat};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const LAYOUT: &str = "ocr-layout";

// One rectangular metric glyph in invisible rendering mode, with a separate Unicode mapping for each CID.
// Both the embedded font and the PDF default advance are 1000 units.
#[derive(Default)]
struct Alphabet {
    ids: BTreeMap<char, u16>,
}
impl Alphabet {
    fn encode(&mut self, text: &str) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let bidi = unicode_bidi::BidiInfo::new(text, None);
        let para = bidi.paragraphs.first().ok_or(LAYOUT)?;
        for ch in bidi.reorder_line(para, para.range.clone()).chars() {
            if ch.is_control() || ch == '\u{fffd}' {
                return Err(LAYOUT);
            }
            let next = u16::try_from(self.ids.len() + 1).map_err(|_| LIMIT)?;
            bytes.extend(self.ids.entry(ch).or_insert(next).to_be_bytes());
        }
        Ok(bytes)
    }

    fn install(self, doc: &mut Document, id: ObjectId) {
        let mut cmap = String::from(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /ReadyDrop-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );
        let mut gids = vec![0, 0];
        let mut chars: Vec<_> = self.ids.into_iter().collect();
        chars.sort_unstable_by_key(|&(_, cid)| cid);
        for chunk in chars.chunks(100) {
            let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
            for &(ch, cid) in chunk {
                let _ = write!(cmap, "<{cid:04X}> <");
                for part in ch.encode_utf16(&mut [0; 2]) {
                    let _ = write!(cmap, "{part:04X}");
                }
                cmap.push_str(">\n");
                gids.extend([0, if ch == ' ' { 1 } else { 2 }]);
            }
            cmap.push_str("endbfchar\n");
        }
        cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        let unicode = doc.add_object(Stream::new(dictionary! {}, cmap.into_bytes()));
        let mapping = doc.add_object(Stream::new(dictionary! {}, gids));
        let bytes = include_bytes!("invisible.ttf");
        let file = doc.add_object(Stream::new(
            dictionary! {"Length1"=>bytes.len() as i64},
            bytes.to_vec(),
        ));
        let name = "ReadyDropInvisible";
        let descriptor = doc.add_object(dictionary!{
            "Type"=>"FontDescriptor","FontName"=>name,"Flags"=>5,
            "FontBBox"=>vec![0.into(),(-200).into(),1000.into(),800.into()],
            "Ascent"=>800,"Descent"=>-200,"CapHeight"=>800,"ItalicAngle"=>0,"StemV"=>80,"FontFile2"=>file
        });
        let descendant = doc.add_object(dictionary!{
            "Type"=>"Font","Subtype"=>"CIDFontType2","BaseFont"=>name,"FontDescriptor"=>descriptor,
            "CIDToGIDMap"=>mapping,"DW"=>1000,
            "CIDSystemInfo"=>dictionary!{"Registry"=>Object::string_literal("Adobe"),"Ordering"=>Object::string_literal("Identity"),"Supplement"=>0}
        });
        doc.set_object(
            id,
            dictionary! {
                "Type"=>"Font","Subtype"=>"Type0","BaseFont"=>name,"Encoding"=>"Identity-H",
                "DescendantFonts"=>vec![descendant.into()],"ToUnicode"=>unicode
            },
        );
    }
}

pub(in crate::flow) struct Overlay {
    doc: Document,
    pages: Vec<ObjectId>,
    font: ObjectId,
    alphabet: Alphabet,
}
fn put(ops: &mut Vec<Operation>, bytes: Vec<u8>, x: u32, advance: f32, height: f32, baseline: f32) {
    ops.push(Operation::new(
        "Tm",
        vec![
            advance.into(),
            0.into(),
            0.into(),
            height.into(),
            x.into(),
            baseline.into(),
        ],
    ));
    ops.push(Operation::new(
        "Tj",
        vec![Object::String(bytes, StringFormat::Hexadecimal)],
    ));
}
impl Overlay {
    pub fn new(data: &[u8], count: usize) -> Result<Self> {
        let (mut doc, pages) = read(data)?;
        if pages != count {
            return Err(INVALID);
        }
        let font = doc.new_object_id();
        let pages = doc.page_iter().collect();
        Ok(Self {
            doc,
            pages,
            font,
            alphabet: Alphabet::default(),
        })
    }

    // Copy the effective resource dictionaries so siblings keep their original font bindings.
    fn attach_font(&mut self, id: ObjectId) -> Result<String> {
        let doc = &mut self.doc;
        let (direct, ids) = doc.get_page_resources(id).map_err(|_| INVALID)?;
        let mut resources = match (direct, ids.first()) {
            (Some(d), _) => d.clone(),
            (_, Some(&rid)) => doc.get_dictionary(rid).map_err(|_| INVALID)?.clone(),
            _ => Dictionary::new(),
        };
        let mut fonts = match resources.get(b"Font") {
            Ok(obj) => doc
                .dereference(obj)
                .and_then(|(_, o)| o.as_dict())
                .map_err(|_| INVALID)?
                .clone(),
            Err(_) => Dictionary::new(),
        };
        let name = (0..=fonts.len())
            .map(|n| format!("RDOcr{n}"))
            .find(|key| !fonts.has(key.as_bytes()))
            .ok_or(LIMIT)?;
        fonts.set(name.as_bytes(), self.font);
        resources.set("Font", fonts);
        doc.get_dictionary_mut(id)
            .map_err(|_| INVALID)?
            .set("Resources", resources);
        Ok(name)
    }

    pub fn add(&mut self, page: usize, layout: &ocr::Placement) -> Result<()> {
        let id = self.pages[page];
        let matrix = layout.matrix;
        if !matrix.iter().all(|v| v.is_finite())
            || (matrix[0] * matrix[3] - matrix[1] * matrix[2]).abs() < f32::EPSILON
        {
            return Err(LAYOUT);
        }
        if layout.rows.iter().all(Vec::is_empty) {
            return Err(LAYOUT);
        }
        if layout.rows.iter().flatten().all(|word| word.native) {
            return Ok(());
        }
        let name = self.attach_font(id)?;
        let mut ops = vec![
            Operation::new("Q", vec![]),
            Operation::new("q", vec![]),
            Operation::new("cm", matrix.into_iter().map(Object::from).collect()),
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec![Object::Name(name.into_bytes()), 1.into()]),
            Operation::new("Tr", vec![3.into()]),
        ];
        for line in &layout.rows {
            let mut words = line.iter().filter(|w| !w.native).collect::<Vec<_>>();
            words.sort_by_key(|word| word.x);
            let Some(bottom) = words.iter().map(|w| w.y).min() else {
                continue;
            };
            let top = words.iter().map(|w| w.y + w.h).max().ok_or(LAYOUT)?;
            let height = (top - bottom) as f32;
            let baseline = bottom as f32 + 0.2 * height;
            for (i, word) in words.iter().enumerate() {
                let bytes = self.alphabet.encode(&word.word)?;
                if bytes.is_empty() || word.w == 0 || word.h == 0 {
                    return Err(LAYOUT);
                }
                let advance = word.w as f32 / (bytes.len() / 2) as f32;
                put(&mut ops, bytes, word.x, advance, height, baseline);
                if let Some(next) = words.get(i + 1) {
                    let end = word.x + word.w;
                    let space = next.x.saturating_sub(end).max(1);
                    put(
                        &mut ops,
                        self.alphabet.encode(" ")?,
                        end,
                        space as f32,
                        height,
                        baseline,
                    );
                }
            }
        }
        ops.push(Operation::new("ET", vec![]));
        ops.push(Operation::new("Q", vec![]));
        let content = Content { operations: ops }.encode().map_err(|_| LAYOUT)?;
        // Isolate the original graphics state, even for streams that leave a CTM or clip active.
        self.doc
            .add_page_contents(id, content)
            .map_err(|_| INVALID)?;
        let start = self
            .doc
            .add_object(Stream::new(dictionary! {}, b"q\n".to_vec()));
        self.doc
            .get_dictionary_mut(id)
            .and_then(|p| p.get_mut(b"Contents"))
            .and_then(Object::as_array_mut)
            .map_err(|_| INVALID)?
            .insert(0, start.into());
        Ok(())
    }

    pub fn finish(mut self, original: Vec<u8>) -> Result<Vec<u8>> {
        if self.alphabet.ids.is_empty() {
            return Ok(original);
        }
        self.alphabet.install(&mut self.doc, self.font);
        save(self.doc)
    }
}
