use super::*;
use image::{
    DynamicImage, ImageDecoder, ImageEncoder, Limits, Pixel, Rgb, RgbImage,
    codecs::{
        jpeg::{JpegDecoder, JpegEncoder},
        png::{CompressionType, FilterType, PngDecoder, PngEncoder},
        webp::{WebPDecoder, WebPEncoder},
    },
    imageops::FilterType as Sampling,
};
use std::io::Cursor;

pub(super) struct Picture {
    pub(super) pixels: DynamicImage,
    format: Format,
    exif: Option<Vec<u8>>,
    pub profile: Option<Vec<u8>>,
}

fn limits() -> Limits {
    let mut l = Limits::default();
    l.max_image_width = Some(16384);
    l.max_image_height = Some(16384);
    l.max_alloc = Some(192 << 20);
    l
}
fn checked(w: u32, h: u32) -> Result<(u32, u32)> {
    if w == 0 || h == 0 || w.max(h) > 16384 || w as u64 * h as u64 > 24_000_000 {
        Err(LIMIT)
    } else {
        Ok((w, h))
    }
}
pub(super) fn decode(data: &[u8]) -> Result<Picture> {
    let (mut picture, orientation) = decode_stored(data)?;
    picture.pixels.apply_orientation(orientation);
    Ok(picture)
}

fn decode_stored(data: &[u8]) -> Result<(Picture, image::metadata::Orientation)> {
    let input = Cursor::new(data);
    match Format::sniff(data).ok_or(UNSUPPORTED)? {
        Format::Jpeg => load(JpegDecoder::new(input).map_err(|_| INVALID)?, Format::Jpeg),
        Format::Png => {
            let d = PngDecoder::with_limits(input, limits()).map_err(|_| INVALID)?;
            if d.is_apng().map_err(|_| INVALID)? {
                return Err("flow-animation");
            }
            load(d, Format::Png)
        }
        Format::Webp => {
            let d = WebPDecoder::new(input).map_err(|_| INVALID)?;
            if d.has_animation() {
                return Err("flow-animation");
            }
            load(d, Format::Webp)
        }
    }
}
fn load(
    mut decoder: impl ImageDecoder,
    format: Format,
) -> Result<(Picture, image::metadata::Orientation)> {
    decoder.set_limits(limits()).map_err(|_| LIMIT)?;
    let (w, h) = decoder.dimensions();
    checked(w, h)?;
    let color = decoder.color_type();
    if color.bytes_per_pixel() > color.channel_count() {
        return Err("flow-color");
    }
    let exif = decoder.exif_metadata().map_err(|_| INVALID)?;
    let orientation = decoder.orientation().map_err(|_| INVALID)?;
    let profile = decoder.icc_profile().map_err(|_| INVALID)?;
    if profile
        .as_ref()
        .is_some_and(|p| p.len() > 4 << 20 || p.get(16..20) != Some(b"RGB "))
    {
        return Err("flow-color");
    }
    let pixels = DynamicImage::from_decoder(decoder).map_err(|_| INVALID)?;
    Ok((
        Picture {
            pixels,
            format,
            exif,
            profile,
        },
        orientation,
    ))
}
pub(super) fn dimensions(w: u32, h: u32, o: Options) -> Result<(u32, u32)> {
    if !(1..=16384).contains(&o.limit) {
        return Err("flow-dimension");
    }
    let side = match o.axis {
        Axis::Long => w.max(h),
        Axis::Width => w,
        Axis::Height => h,
    };
    if !o.upscale && side <= o.limit {
        return Ok((w, h));
    }
    let scale = |v: u32| ((v * o.limit + side / 2) / side).max(1);
    checked(scale(w), scale(h))
}
impl Picture {
    pub fn has_alpha(&self) -> bool {
        self.pixels.color().has_alpha()
    }
    pub fn kind(&self) -> Kind {
        Kind::Image(self.format, self.pixels.width(), self.pixels.height())
    }
    pub fn flatten(&self, black: bool) -> RgbImage {
        if !self.pixels.color().has_alpha() {
            return self.pixels.to_rgb8();
        }
        let bg = if black { 0 } else { 255 };
        let rgba = self.pixels.to_rgba8();
        RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
            let p = rgba.get_pixel(x, y);
            let a = u32::from(p[3]);
            Rgb(p
                .to_rgb()
                .0
                .map(|v| ((u32::from(v) * a + bg * (255 - a) + 127) / 255) as u8))
        })
    }
}
// Rebuild the primary EXIF directory after rotating pixels. Thumbnail directories
// and private offsets cannot safely be transplanted into a newly encoded image.
fn resized_exif(data: Vec<u8>, w: u32, h: u32) -> Result<Vec<u8>> {
    use exif::{In, Tag, Value, experimental::Writer};
    let error = "flow-exif";
    if data.len() > 1 << 20 {
        return Err(LIMIT);
    }
    let metadata = exif::Reader::new().read_raw(data).map_err(|_| error)?;
    let mut seen = std::collections::HashSet::new();
    let mut fields = Vec::new();
    for field in metadata.fields().filter(|f| f.ifd_num == In::PRIMARY) {
        if !seen.insert(field.tag) || matches!(field.value, Value::Unknown(..)) {
            return Err(error);
        }
        let mut f = field.clone();
        match f.tag {
            Tag::Orientation => f.value = Value::Short(vec![1]),
            Tag::ImageWidth | Tag::PixelXDimension => f.value = Value::Long(vec![w]),
            Tag::ImageLength | Tag::PixelYDimension => f.value = Value::Long(vec![h]),
            Tag::MakerNote | Tag::RelatedImageWidth | Tag::RelatedImageLength => continue,
            _ => {}
        }
        fields.push(f);
    }
    let mut writer = Writer::new();
    for f in &fields {
        writer.push_field(f);
    }
    let mut out = Cursor::new(Vec::new());
    writer
        .write(&mut out, metadata.little_endian())
        .map_err(|_| error)?;
    Ok(out.into_inner())
}

pub(super) fn clean_png(pixels: image::RgbaImage) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    write(
        PngEncoder::new(&mut bytes),
        None,
        None,
        &DynamicImage::ImageRgba8(pixels),
    )?;
    Ok(bytes)
}
fn write(
    mut enc: impl ImageEncoder,
    profile: Option<Vec<u8>>,
    exif: Option<Vec<u8>>,
    pixels: &DynamicImage,
) -> Result<()> {
    if let Some(icc) = profile {
        enc.set_icc_profile(icc).map_err(|_| "flow-color")?;
    }
    if let Some(data) = exif {
        enc.set_exif_metadata(data).map_err(|_| "flow-exif")?;
    }
    enc.write_image(
        pixels.as_bytes(),
        pixels.width(),
        pixels.height(),
        pixels.color().into(),
    )
    .map_err(|_| "flow-encode")
}
pub(super) fn smaller(input: Vec<u8>, candidate: Vec<u8>) -> Vec<u8> {
    if candidate.len() < input.len() {
        candidate
    } else {
        input
    }
}

pub(super) fn process(data: &[u8], op: Tool, o: Options) -> Result<Vec<u8>> {
    if op == Strip {
        return metadata::strip(data, o.metadata);
    }
    // Compress retains the original metadata, including orientation and ICC.
    // Encode the stored pixels so readers apply that orientation exactly once.
    let mut p = if op == Compress {
        let (mut picture, _) = decode_stored(data)?;
        picture.profile = None;
        picture
    } else {
        decode(data)?
    };
    let mut exif = None;
    if op == Resize {
        let (w, h) = dimensions(p.pixels.width(), p.pixels.height(), o)?;
        if (w, h) == (p.pixels.width(), p.pixels.height()) {
            return Ok(data.to_vec());
        }
        exif = p.exif.take().map(|b| resized_exif(b, w, h)).transpose()?;
        if p.format == Format::Jpeg && exif.as_ref().is_some_and(|b| b.len() > 65527) {
            return Err("flow-exif");
        }
        p.pixels = p.pixels.resize_exact(w, h, Sampling::Lanczos3);
    }
    let mut out = Vec::new();
    match if op == Convert { o.format } else { p.format } {
        Format::Jpeg => {
            let rgb = DynamicImage::ImageRgb8(p.flatten(o.black));
            write(
                JpegEncoder::new_with_quality(&mut out, o.quality),
                p.profile,
                exif,
                &rgb,
            )?;
        }
        Format::Png => {
            let level = if o.best {
                CompressionType::Best
            } else {
                CompressionType::Fast
            };
            write(
                PngEncoder::new_with_quality(&mut out, level, FilterType::Adaptive),
                p.profile,
                exif,
                &p.pixels,
            )?;
        }
        Format::Webp => write(
            WebPEncoder::new_lossless(&mut out),
            p.profile,
            exif,
            &p.pixels,
        )?,
    }
    if op == Compress {
        return metadata::preserve(data, p.format, out);
    }
    Ok(out)
}
