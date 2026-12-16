use super::*;
use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, Limits, Pixel, Rgb, RgbImage,
    codecs::{
        jpeg::{JpegDecoder, JpegEncoder},
        png::{CompressionType, FilterType, PngDecoder, PngEncoder},
        webp::{WebPDecoder, WebPEncoder},
    },
    imageops::FilterType as Sampling,
};
use std::io::Cursor;

pub(super) struct Picture {
    pixels: DynamicImage,
    format: Format,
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
    let input = Cursor::new(data);
    match image::guess_format(data).map_err(|_| UNSUPPORTED)? {
        ImageFormat::Jpeg => load(JpegDecoder::new(input).map_err(|_| INVALID)?, Format::Jpeg),
        ImageFormat::Png => {
            let d = PngDecoder::with_limits(input, limits()).map_err(|_| INVALID)?;
            if d.is_apng().map_err(|_| INVALID)? {
                return Err("flow-animation");
            }
            load(d, Format::Png)
        }
        ImageFormat::WebP => {
            let d = WebPDecoder::new(input).map_err(|_| INVALID)?;
            if d.has_animation() {
                return Err("flow-animation");
            }
            load(d, Format::Webp)
        }
        _ => Err(UNSUPPORTED),
    }
}
fn load(mut decoder: impl ImageDecoder, format: Format) -> Result<Picture> {
    decoder.set_limits(limits()).map_err(|_| LIMIT)?;
    let (w, h) = decoder.dimensions();
    checked(w, h)?;
    let color = decoder.color_type();
    if color.bytes_per_pixel() > color.channel_count() {
        return Err("flow-color");
    }
    let orientation = decoder.orientation().map_err(|_| INVALID)?;
    let profile = decoder.icc_profile().map_err(|_| INVALID)?;
    if profile
        .as_ref()
        .is_some_and(|p| p.len() > 4 << 20 || p.get(16..20) != Some(b"RGB "))
    {
        return Err("flow-color");
    }
    let mut pixels = DynamicImage::from_decoder(decoder).map_err(|_| INVALID)?;
    pixels.apply_orientation(orientation);
    Ok(Picture {
        pixels,
        format,
        profile,
    })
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
fn write(
    mut enc: impl ImageEncoder,
    profile: Option<Vec<u8>>,
    pixels: &DynamicImage,
) -> Result<()> {
    if let Some(icc) = profile {
        enc.set_icc_profile(icc).map_err(|_| "flow-color")?;
    }
    enc.write_image(
        pixels.as_bytes(),
        pixels.width(),
        pixels.height(),
        pixels.color().into(),
    )
    .map_err(|_| "flow-encode")
}
pub(super) fn process(data: &[u8], op: Tool, o: Options) -> Result<Vec<u8>> {
    let mut p = decode(data)?;
    if op == Resize {
        let (w, h) = dimensions(p.pixels.width(), p.pixels.height(), o)?;
        if (w, h) != (p.pixels.width(), p.pixels.height()) {
            p.pixels = p.pixels.resize_exact(w, h, Sampling::Lanczos3);
        }
    }
    let mut out = Vec::new();
    match if op == Convert { o.format } else { p.format } {
        Format::Jpeg => {
            let rgb = DynamicImage::ImageRgb8(p.flatten(o.black));
            write(
                JpegEncoder::new_with_quality(&mut out, o.quality),
                p.profile,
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
                &p.pixels,
            )?;
        }
        Format::Webp => write(WebPEncoder::new_lossless(&mut out), p.profile, &p.pixels)?,
    }
    Ok(out)
}
