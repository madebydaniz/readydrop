use super::*;
#[test]
fn rejects_broken_files_and_unrelated_data() {
    assert_eq!(inspect(b"%PDF-1.6 broken"), Err(INVALID));
    assert_eq!(inspect(b"not an image"), Err(UNSUPPORTED));
    assert_eq!(inspect(b"\x89PNG\r\n\x1a\n"), Err(INVALID));
}

use image::{
    ImageEncoder,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
fn png(w: u32, h: u32, r: u8) -> Vec<u8> {
    let mut out = vec![];
    let data = [r, 25, 55, 0, r, 35, 70, 255].repeat((w * h / 2) as usize);
    PngEncoder::new(&mut out)
        .write_image(&data, w, h, image::ExtendedColorType::Rgba8)
        .unwrap();
    out
}
fn book(inputs: &[&[u8]]) -> Vec<u8> {
    let mut book = pdf::Book::new();
    for data in inputs {
        book.push(data, inspect(data).unwrap(), Options::default())
            .unwrap();
    }
    book.finish().unwrap()
}
#[test]
fn normalizes_exif_and_checks_alpha_and_all_three_encoders() {
    use image::ImageDecoder;
    let mut jpg = vec![];
    let mut enc = JpegEncoder::new(&mut jpg);
    enc.set_exif_metadata(
        b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec(),
    )
    .unwrap();
    enc.write_image(&[44; 60], 5, 4, image::ExtendedColorType::Rgb8)
        .unwrap();
    assert_eq!(inspect(&jpg), Ok(Kind::Image(Format::Jpeg, 4, 5)));
    let clean = pixels::process(&jpg, Strip, Options::default()).unwrap();
    assert_eq!(inspect(&clean), inspect(&jpg));
    assert!(
        image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(clean))
            .unwrap()
            .exif_metadata()
            .unwrap()
            .is_none()
    );
    for format in [Format::Jpeg, Format::Png, Format::Webp] {
        let out = pixels::process(
            &png(4, 4, 77),
            Convert,
            Options {
                format,
                ..Default::default()
            },
        )
        .unwrap();
        let p = image::load_from_memory(&out).unwrap().to_rgba8();
        if format == Format::Jpeg {
            assert!(p[(0, 0)][0] > 200)
        } else {
            assert_eq!(p[(0, 0)][3], 0)
        }
    }
}
#[test]
fn pages_stay_in_order_without_rasterizing_existing_documents() {
    let first = book(&[&png(2, 2, 2), &png(4, 2, 4)]);
    let existing = book(&[&png(6, 2, 6), &png(8, 2, 8), &png(10, 2, 10)]);
    let combined = book(&[&existing, &first]);
    let smaller = pdf::optimize(&combined).unwrap();
    assert!(smaller.len() <= combined.len());
    let (doc, count) = pdf::read(&smaller).unwrap();
    assert_eq!(count, 5);
    let widths: Vec<_> = doc
        .page_iter()
        .map(|id| {
            let page = doc.get_dictionary(id).unwrap();
            page.get(b"MediaBox").unwrap().as_array().unwrap()[2]
                .as_float()
                .unwrap() as u32
        })
        .collect();
    assert_eq!(widths, [6, 8, 10, 2, 4]);
    assert!(pdf::Book::new().finish().is_err());
}
