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
    let triplet = |values: [u32; 3]| Value::Rational(values.map(|v| (v, 1).into()).to_vec());
    for (tag, value) in [
        (Tag::Orientation, Value::Short(vec![6])),
        (Tag::GPSLatitude, triplet([48, 12, 0])),
        (Tag::GPSLongitude, triplet([16, 22, 0])),
        (
            Tag::GPSDateStamp,
            Value::Ascii(vec![b"2026:12:17".to_vec()]),
        ),
        (Tag::GPSTimeStamp, triplet([10, 30, 0])),
    ] {
        fields.push(Field {
            tag,
            ifd_num: In::PRIMARY,
            value,
        });
    }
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
    xml.push_str(
        " a:GPSDateStamp='2026-12-17' a:GPSDateTime='2026-12-17T10:30:00Z'>\
         <a:GPSTimeStamp>10:30:00Z</a:GPSTimeStamp>\
         <a:GPSLongitude>sample</a:GPSLongitude><a:Rating>3</a:Rating></x>",
    );
    let mut packet = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
    packet.extend(xml.as_bytes());
    let mut output = jpeg[..2].to_vec();
    output.extend(segment(225, &packet));
    output.extend(segment(226, b"ICC_PROFILE\0\x01\x01test profile    RGB "));
    output.extend(&jpeg[2..]);
    output
}
fn has(data: &[u8], name: impl AsRef<[u8]>) -> bool {
    let name = name.as_ref();
    data.windows(name.len()).any(|w| w == name)
}
fn tags(data: &[u8]) -> exif::Exif {
    exif::Reader::new()
        .read_from_container(&mut Cursor::new(data))
        .unwrap()
}
pub(in crate::flow) fn assert_scan_preserved(source: &[u8], clean: &[u8]) {
    let scan = |v: &[u8]| v.windows(2).position(|w| w == [255, 218]).unwrap();
    assert_eq!(&clean[scan(clean)..], &source[scan(source)..]);
}
pub(in crate::flow) fn assert_all_categories_removed(clean: &[u8]) {
    let fields = tags(clean);
    for (tag, key) in TAGS.into_iter().zip(ATTRS) {
        assert!(fields.get_field(tag, In::PRIMARY).is_none(), "EXIF {key}");
        assert!(!has(clean, key), "XMP {key}");
    }
    assert!(fields.get_field(Tag::Orientation, In::PRIMARY).is_some());
    assert!(has(clean, "ICC_PROFILE") && has(clean, "a:Rating"));
}
#[test]
fn compression_keeps_metadata_and_the_stored_pixel_orientation() {
    let data: Vec<u8> = (0u32..144 * 96 * 3)
        .map(|x| x.wrapping_mul(2654435761).rotate_left(11) as u8)
        .collect();
    let raw = exif_block();
    let mut jpg = vec![];
    let mut enc = JpegEncoder::new_with_quality(&mut jpg, 100);
    enc.set_exif_metadata(raw.clone()).unwrap();
    enc.set_icc_profile(b"test profile    RGB ".to_vec())
        .unwrap();
    enc.write_image(&data, 144, 96, ExtendedColorType::Rgb8)
        .unwrap();
    let xmp = segment(225, b"http://ns.adobe.com/xap/1.0/\0<x>Creator</x>");
    let comment = segment(254, b"Image comment");
    let iptc = segment(237, b"Photoshop 3.0\0");
    jpg.splice(20..20, [&xmp[..], &comment, &iptc].concat());
    let mut png = vec![];
    let mut enc = PngEncoder::new(&mut png);
    enc.set_exif_metadata(raw.clone()).unwrap();
    enc.write_image(&[88; 144 * 96 * 3], 144, 96, ExtendedColorType::Rgb8)
        .unwrap();
    let text = b"tEXtDescription\0Image comment";
    let mut chunk = ((text.len() - 4) as u32).to_be_bytes().to_vec();
    chunk.extend(text);
    chunk.extend(crc32fast::hash(text).to_be_bytes());
    png.splice(33..33, chunk);
    let mut webp = vec![];
    picture(WebPEncoder::new_lossless(&mut webp));
    for (name, image) in [
        ("tagged.jpg", jpg),
        ("tagged.png", png),
        ("tagged.webp", webp),
    ] {
        let candidate = pixels::process(&image, Compress, Options::default()).unwrap();
        assert!(has(&candidate, &raw), "{name} lost EXIF");
        assert_eq!(inspect(&candidate).unwrap(), inspect(&image).unwrap());
        assert_eq!(
            pixels::decode(&candidate).unwrap().profile,
            pixels::decode(&image).unwrap().profile
        );
        for field in [&xmp[..], &comment, &iptc, &text[..]] {
            assert_eq!(has(&image, field), has(&candidate, field));
        }
        if name == "tagged.webp" {
            assert_eq!(pixels::smaller(image.clone(), candidate), image);
        } else {
            assert!(candidate.len() < image.len(), "{name}");
        }
    }
}

#[test]
fn gps_timestamps_belong_to_time_and_location_but_coordinates_only_to_location() {
    let source = sample();
    let original = tags(&source);
    for category in [Time, Location, Device] {
        let mut s = Selection([false; 8]);
        s.0[category as usize] = true;
        let clean = strip(&source, s).unwrap();
        let fields = tags(&clean);
        assert_eq!(has(&clean, "GPSDateTime"), category == Device);
        for (tag, key, keep) in [
            (Tag::GPSDateStamp, "GPSDateStamp", category == Device),
            (Tag::GPSTimeStamp, "GPSTimeStamp", category == Device),
            (Tag::GPSLatitude, "GPSLatitude", category != Location),
            (Tag::GPSLongitude, "GPSLongitude", category != Location),
            (Tag::DateTime, "DateTimeOriginal", category != Time),
            (Tag::Copyright, "rights", true),
        ] {
            let value = |data: &exif::Exif| {
                data.get_field(tag, In::PRIMARY)
                    .map(|f| f.display_value().to_string())
            };
            assert_eq!(
                value(&fields),
                value(&original).filter(|_| keep),
                "EXIF {key}"
            );
            assert_eq!(has(&clean, key), keep, "XMP {key}");
        }
    }
}
#[test]
fn selective_exif_and_xmp_keep_orientation_icc_and_exact_jpeg_scan() {
    let source = sample();
    for n in 0..8 {
        let mut s = Selection([false; 8]);
        s.0[n] = true;
        let clean = strip(&source, s).unwrap();
        assert_scan_preserved(&source, &clean);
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
