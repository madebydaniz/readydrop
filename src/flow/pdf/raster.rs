use super::*;
use std::io::Write;

const ANNOTATION: &str = "red-pdf-annotation";

pub(in crate::flow) fn count(data: &[u8]) -> Result<usize> {
    let (doc, count) = parse(data)?;
    let catalog = doc.catalog().map_err(|_| INVALID)?;
    if catalog.has(b"Perms")
        || doc
            .objects
            .values()
            .filter_map(|obj| obj.as_dict().ok())
            .any(|dict| {
                dict.has(b"ByteRange")
                    || [b"Type".as_slice(), b"FT"].iter().any(|key| {
                        dict.get_deref(key, &doc)
                            .and_then(Object::as_name)
                            .is_ok_and(|n| n == b"Sig")
                    })
            })
    {
        return Err("red-pdf-signed");
    }
    if catalog.has(b"AcroForm") {
        return Err("flow-form");
    }
    for id in doc.page_iter() {
        let page = doc.get_dictionary(id).map_err(|_| INVALID)?;
        if page.has(b"UserUnit")
            && page
                .get_deref(b"UserUnit", &doc)
                .and_then(Object::as_float)
                .map_err(|_| INVALID)?
                != 1.
        {
            return Err("red-pdf-scale");
        }
        if !page.has(b"Annots") {
            continue;
        }
        let annots = page
            .get_deref(b"Annots", &doc)
            .and_then(Object::as_array)
            .map_err(|_| INVALID)?;
        for obj in annots {
            let a = doc
                .dereference(obj)
                .and_then(|(_, o)| o.as_dict())
                .map_err(|_| INVALID)?;
            let flags = if a.has(b"F") {
                a.get_deref(b"F", &doc)
                    .and_then(Object::as_i64)
                    .map_err(|_| INVALID)?
            } else {
                0
            };
            // Hidden and NoView annotations have no screen appearance.
            if flags & (2 | 32) != 0 {
                continue;
            }
            let invisible_link = a
                .get(b"Subtype")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == b"Link")
                && !a.has(b"AP")
                && !a.has(b"BS")
                && a.get_deref(b"Border", &doc)
                    .and_then(Object::as_array)
                    .ok()
                    .and_then(|b| b.get(2))
                    .and_then(|v| v.as_float().ok())
                    == Some(0.);
            if !invisible_link {
                return Err(ANNOTATION);
            }
        }
    }
    Ok(count)
}

impl Book {
    // The only inputs to this page tree are opaque pixels and visible page dimensions.
    pub(in crate::flow) fn raster(
        &mut self,
        pixels: image::RgbaImage,
        [pw, ph]: [f32; 2],
        p: &job::Progress,
    ) -> Result<()> {
        let (w, h) = pixels.dimensions();
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut row = Vec::with_capacity(w as usize * 3);
        for line in pixels.rows() {
            p.check()?;
            row.clear();
            for pixel in line {
                if pixel[3] != 255 {
                    return Err(INVALID);
                }
                row.extend_from_slice(&pixel.0[..3]);
            }
            z.write_all(&row).map_err(|_| "flow-encode")?;
        }
        let bytes = z.finish().map_err(|_| "flow-encode")?;
        self.budget += bytes.len();
        if self.budget > 128 << 20 {
            return Err(LIMIT);
        }
        let image = self.doc.add_object(Stream::new(
            dictionary! {
                "Type"=>"XObject","Subtype"=>"Image","Width"=>w,"Height"=>h,
                "ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8,"Filter"=>"FlateDecode"
            },
            bytes,
        ));
        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![pw.into(), 0.into(), 0.into(), ph.into(), 0.into(), 0.into()],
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
        self.pages += 1;
        Ok(())
    }
}
