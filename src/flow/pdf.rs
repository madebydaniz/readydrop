use super::*;
pub(super) mod raster;
pub(super) mod searchable;
use lopdf::{
    Document, LoadOptions, Object, ObjectId, Stream,
    content::{Content, Operation},
    dictionary,
};
use std::collections::HashSet;

const ENCRYPTED: &str = "flow-locked";
fn root(doc: &Document) -> Result<ObjectId> {
    doc.catalog()
        .and_then(|cat| cat.get(b"Pages"))
        .and_then(Object::as_reference)
        .map_err(|_| INVALID)
}
pub(super) fn read(data: &[u8]) -> Result<(Document, usize)> {
    let (doc, count) = parse(data)?;
    if doc.catalog().map_err(|_| INVALID)?.has(b"AcroForm") {
        return Err("flow-form");
    }
    Ok((doc, count))
}
pub(super) fn scan(data: &[u8]) -> Result<Kind> {
    let (doc, count) = parse(data)?;
    Ok(if doc.catalog().map_err(|_| INVALID)?.has(b"AcroForm") {
        Kind::ReadPdf(count)
    } else {
        Kind::Pdf(count)
    })
}
fn parse(data: &[u8]) -> Result<(Document, usize)> {
    let mut options = LoadOptions::with_max_decompressed_size(32 << 20);
    options.strict = true;
    let doc = Document::load_mem_with_options(data, options).map_err(|e| match e {
        lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_) => ENCRYPTED,
        _ => INVALID,
    })?;
    if doc.is_encrypted() || doc.was_encrypted() {
        return Err(ENCRYPTED);
    }
    if doc.objects.len() > 100_000 {
        return Err(LIMIT);
    }
    let pages = doc.get_dictionary(root(&doc)?).map_err(|_| INVALID)?;
    let count = pages
        .get(b"Count")
        .and_then(Object::as_i64)
        .map_err(|_| INVALID)?;
    if count > 1000 {
        return Err(LIMIT);
    }
    let mut ids = HashSet::new();
    for id in doc.page_iter().take(1001) {
        if !ids.insert(id) {
            return Err(INVALID);
        }
        let page = doc.get_dictionary(id).map_err(|_| INVALID)?;
        if let Ok(contents) = page.get(b"Contents") {
            let (_, contents) = doc.dereference(contents).map_err(|_| INVALID)?;
            match contents {
                Object::Array(items) => {
                    for item in items {
                        doc.dereference(item)
                            .and_then(|(_, o)| o.as_stream())
                            .map_err(|_| INVALID)?;
                    }
                }
                Object::Stream(_) | Object::Null => (),
                _ => return Err(INVALID),
            }
        }
    }
    if ids.is_empty() || count != ids.len() as i64 {
        return Err(INVALID);
    }
    Ok((doc, ids.len()))
}

fn save(mut doc: Document) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    doc.compress();
    doc.save_to(&mut bytes).map_err(|_| "flow-encode")?;
    Ok(bytes)
}
pub(super) fn optimize(data: &[u8]) -> Result<Vec<u8>> {
    let (doc, _) = read(data)?;
    let output = save(doc)?;
    if output.len() < data.len() {
        Ok(output)
    } else {
        Ok(data.to_owned())
    }
}

pub(super) struct Book {
    doc: Document,
    root: ObjectId,
    kids: Vec<Object>,
    pages: usize,
    budget: usize,
}
impl Book {
    pub fn new() -> Self {
        let mut doc = Document::with_version("1.7");
        let root = doc.new_object_id();
        Self {
            doc,
            root,
            kids: Vec::new(),
            pages: 0,
            budget: 0,
        }
    }
    pub fn push(&mut self, data: &[u8], kind: Kind, o: Options) -> Result<()> {
        self.pages += kind.pages();
        if self.pages > 1000 || self.budget.saturating_add(data.len()) > 128 << 20 {
            return Err(LIMIT);
        }
        match kind {
            Kind::ReadPdf(_) | Kind::Text | Kind::Docx | Kind::Xlsx | Kind::Markdown => {
                return Err(UNSUPPORTED);
            }
            Kind::Pdf(_) => {
                let (mut part, n) = read(data)?;
                if n != kind.pages() {
                    return Err(INVALID);
                }
                self.budget += data.len();
                // Attach the original page tree as a group to keep inherited resources and rotation.
                part.renumber_objects_with(self.doc.max_id + 1);
                let id = root(&part)?;
                part.get_dictionary_mut(id)
                    .map_err(|_| INVALID)?
                    .set("Parent", self.root);
                self.doc.max_id = part.max_id;
                self.doc.objects.append(&mut part.objects);
                self.kids.push(id.into());
            }
            Kind::Image(_, w, h) => {
                self.budget += w as usize * h as usize * 3;
                if self.budget > 128 << 20 {
                    return Err(LIMIT);
                }
                let picture = pixels::decode(data)?;
                let rgb = picture.flatten(o.black);
                let space = if let Some(profile) = picture.profile {
                    let id = self.doc.add_object(Stream::new(
                        dictionary! {"N"=>3,"Alternate"=>"DeviceRGB"},
                        profile,
                    ));
                    Object::Array(vec!["ICCBased".into(), id.into()])
                } else {
                    "DeviceRGB".into()
                };
                let image=self.doc.add_object(Stream::new(dictionary!{
     "Type"=>"XObject","Subtype"=>"Image","Width"=>w,"Height"=>h,"ColorSpace"=>space,"BitsPerComponent"=>8
    },rgb.into_raw()));
                let (x, y) = (w as f32, h as f32);
                let m = o.margin as f32;
                let (pw, ph) = match o.page {
                    Page::Auto => {
                        let s = (14000. / x.max(y)).min(1.);
                        (s * x + 2. * m, s * y + 2. * m)
                    }
                    Page::A4 => (595., 842.),
                    Page::Letter => (612., 792.),
                };
                let (aw, ah) = (pw - 2. * m, ph - 2. * m);
                if aw <= 0. || ah <= 0. {
                    return Err("flow-margin-error");
                }
                let scale = match o.fit {
                    Fit::Contain => (aw / x).min(ah / y),
                    Fit::Cover => (aw / x).max(ah / y),
                };
                let (iw, ih) = (scale * x, scale * y);
                let content = Content {
                    operations: vec![
                        Operation::new("q", vec![]),
                        Operation::new("re", vec![m.into(), m.into(), aw.into(), ah.into()]),
                        Operation::new("W", vec![]),
                        Operation::new("n", vec![]),
                        Operation::new(
                            "cm",
                            vec![
                                iw.into(),
                                0.into(),
                                0.into(),
                                ih.into(),
                                ((pw - iw) / 2.).into(),
                                ((ph - ih) / 2.).into(),
                            ],
                        ),
                        Operation::new("Do", vec!["Photo".into()]),
                        Operation::new("Q", vec![]),
                    ],
                }
                .encode()
                .map_err(|_| "flow-encode")?;
                let stream = self.doc.add_object(Stream::new(dictionary! {}, content));
                let page=self.doc.add_object(dictionary!{
      "Type"=>"Page","Parent"=>self.root,"MediaBox"=>vec![0.into(),0.into(),pw.into(),ph.into()],
      "Resources"=>dictionary!{"XObject"=>dictionary!{"Photo"=>image}},"Contents"=>stream
    });
                self.kids.push(page.into());
            }
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<Vec<u8>> {
        if self.pages == 0 {
            return Err("flow-empty");
        }
        self.doc.objects.insert(
            self.root,
            dictionary! {"Type"=>"Pages","Kids"=>self.kids,"Count"=>self.pages as i64}.into(),
        );
        let catalog = self
            .doc
            .add_object(dictionary! {"Type"=>"Catalog","Pages"=>self.root});
        self.doc.trailer.set("Root", catalog);
        self.doc.prune_objects();
        save(self.doc)
    }
}
