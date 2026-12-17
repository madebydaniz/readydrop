use super::*;
use exif::{Context, Field, In, Tag, Value, experimental::Writer};
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::{jpeg::JpegEncoder, png::PngEncoder, webp::WebPEncoder},
};
const TAGS: [Tag; 8] = [
    Tag(Context::Gps, 1),
    Tag::DateTime,
    Tag::Model,
    Tag::Artist,
    Tag::ImageDescription,
    Tag(Context::Tiff, 0x9c9e),
    Tag::Software,
    Tag::Copyright,
];
const ATTRS: [&str; 8] = [
    "GPSLatitude",
    "DateTimeOriginal",
    "Model",
    "creator",
    "description",
    "subject",
    "CreatorTool",
    "rights",
];
fn exif_block() -> Vec<u8> {
    let mut fields: Vec<_> = TAGS
        .iter()
        .map(|&tag| Field {
            tag,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![b"sample".to_vec()]),
        })
        .collect();
    fields.push(Field {
        tag: Tag::Orientation,
        ifd_num: In::PRIMARY,
        value: Value::Short(vec![6]),
    });
    let mut w = Writer::new();
    for f in &fields {
        w.push_field(f);
    }
    let mut raw = Cursor::new(Vec::new());
    w.write(&mut raw, true).unwrap();
    raw.into_inner()
}
fn picture(encoder: impl ImageEncoder) {
    let mut enc = encoder;
    enc.set_exif_metadata(exif_block()).unwrap();
    enc.write_image(&[80; 60], 5, 4, ExtendedColorType::Rgb8)
        .unwrap();
}
fn segment(id: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![255, id];
    v.extend(((data.len() + 2) as u16).to_be_bytes());
    v.extend(data);
    v
}
pub(in crate::flow) fn sample() -> Vec<u8> {
    let mut jpeg = vec![];
    picture(JpegEncoder::new(&mut jpeg));
    let mut xml = String::from("<x xmlns:a='urn:test' ");
    for k in ATTRS {
        xml.push_str(&format!(" a:{k}='sample' "));
    }
    xml.push_str("><a:GPSLongitude>sample</a:GPSLongitude><a:Rating>3</a:Rating></x>");
    let mut packet = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
    packet.extend(xml.as_bytes());
    let mut output = jpeg[..2].to_vec();
    output.extend(segment(225, &packet));
    output.extend(segment(226, b"ICC_PROFILE\0\x01\x01test profile    RGB "));
    output.extend(&jpeg[2..]);
    output
}
fn has(data: &[u8], name: &str) -> bool {
    data.windows(name.len()).any(|w| w == name.as_bytes())
}
fn tags(data: &[u8]) -> exif::Exif {
    exif::Reader::new()
        .read_from_container(&mut Cursor::new(data))
        .unwrap()
}
#[test]
fn selective_exif_and_xmp_keep_orientation_icc_and_exact_jpeg_scan() {
    let source = sample();
    let scan = |v: &[u8]| v.windows(2).position(|w| w == [255, 218]).unwrap();
    for n in 0..8 {
        let mut s = Selection([false; 8]);
        s.0[n] = true;
        let clean = strip(&source, s).unwrap();
        assert_eq!(&clean[scan(&clean)..], &source[scan(&source)..]);
        assert!(
            has(&clean, "ICC_PROFILE\0\x01\x01test profile    RGB ") && has(&clean, "a:Rating")
        );
        assert_eq!(has(&clean, "a:GPSLongitude"), n != 0);
        let fields = tags(&clean);
        assert_eq!(
            fields
                .get_field(Tag::Orientation, In::PRIMARY)
                .unwrap()
                .value
                .get_uint(0),
            Some(6)
        );
        for (i, tag) in TAGS.into_iter().enumerate() {
            assert_eq!(fields.get_field(tag, In::PRIMARY).is_some(), n != i);
            assert_eq!(has(&clean, ATTRS[i]), n != i);
        }
        assert_eq!(strip(&clean, s).unwrap(), clean);
    }
}
#[test]
fn png_and_webp_keep_pixels_and_unselected_exif() {
    let (mut png, mut webp) = (vec![], vec![]);
    picture(PngEncoder::new(&mut png));
    picture(WebPEncoder::new_lossless(&mut webp));
    for raw in [png, webp] {
        let clean = strip(&raw, Selection::default()).unwrap();
        assert_eq!(inspect(&clean).unwrap(), inspect(&raw).unwrap());
        assert_eq!(
            image::load_from_memory(&raw).unwrap(),
            image::load_from_memory(&clean).unwrap()
        );
        let meta = tags(&clean);
        for (i, tag) in TAGS.into_iter().enumerate() {
            assert_eq!(meta.get_field(tag, In::PRIMARY).is_some(), i >= 4);
        }
    }
}
#[test]
fn iptc_preserves_keywords_and_unsupported_packets_fail_closed() {
    let mut app = b"Photoshop 3.0\0".to_vec();
    app.extend(b"8BIM\x04\x04\0\0\0\0\0\x0e\x1c\x02\x5a\0\x02NY\x1c\x02\x19\0\x02OK");
    let clean = fields::photoshop(&app, Selection::default()).unwrap();
    assert!(!has(&clean, "NY") && has(&clean, "OK"));
    for packet in [
        b"unknown".as_slice(),
        b"Exif\0\0broken",
        b"http://ns.adobe.com/xap/1.0/\0<xml>",
    ] {
        let mut data = vec![255, 216];
        data.extend(segment(225, packet));
        data.extend([255, 217]);
        assert_eq!(strip(&data, Selection::default()), Err(UNSAFE));
    }
}

#[test]
fn xmp_rdf_container_is_never_a_description_field() {
    let packet=br#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:dc="http://purl.org/dc/elements/1.1/"><rdf:Description><dc:description><rdf:Alt><rdf:li xml:lang="en">caption</rdf:li></rdf:Alt></dc:description><dc:creator>creator</dc:creator></rdf:Description></rdf:RDF>"#;
    let mut s = Selection([false; 8]);
    s.0[4] = true;
    let edited = fields::xmp(packet, s).unwrap();
    assert!(has(&edited, "rdf:Description") && has(&edited, "dc:creator"));
    assert!(!has(&edited, "caption"));
    assert_eq!(fields::xmp(&edited, s).unwrap(), edited);
}
