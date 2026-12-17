use super::*;
use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache};
use image::{Rgba, RgbaImage};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub(super) enum Shape {
    #[default]
    Wide,
    Tall,
    Square,
    Pixels,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Crop {
    pub shape: Shape,
    pub width: u32,
    pub height: u32,
    pub x: u8,
    pub y: u8,
}
impl Default for Crop {
    fn default() -> Self {
        Self {
            shape: Shape::Wide,
            width: 640,
            height: 360,
            x: 50,
            y: 50,
        }
    }
}
impl Crop {
    pub fn rect(&self, (w, h): (u32, u32)) -> Result<(u32, u32, u32, u32)> {
        let (a, b) = match self.shape {
            Shape::Wide => (16, 9),
            Shape::Tall => (9, 16),
            Shape::Square => (1, 1),
            Shape::Pixels => (self.width, self.height),
        };
        let (cw, ch) = if self.shape == Shape::Pixels {
            (a, b)
        } else {
            let k = (w / a).min(h / b) & !1;
            (a * k, b * k)
        };
        if cw < 2
            || ch < 2
            || cw > w
            || ch > h
            || cw % 2 != 0
            || ch % 2 != 0
            || self.x > 100
            || self.y > 100
        {
            return Err(INVALID.into());
        }
        Ok((
            cw,
            ch,
            ((w - cw) * self.x as u32 / 100) & !1,
            ((h - ch) * self.y as u32 / 100) & !1,
        ))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum Anchor {
    TopLeft,
    TopRight,
    Center,
    BottomLeft,
    BottomRight,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Mark {
    pub logo: Option<PathBuf>,
    pub text: String,
    pub font: String,
    pub color: String,
    pub points: u32,
    pub width: u8,
    pub opacity: u8,
    pub angle: i32,
    pub margin: u8,
    pub anchor: Anchor,
}
impl Default for Mark {
    fn default() -> Self {
        Self {
            logo: None,
            text: "ReadyDrop".into(),
            font: String::new(),
            color: "ffffff".into(),
            points: 48,
            width: 25,
            opacity: 85,
            angle: 0,
            margin: 4,
            anchor: Anchor::BottomRight,
        }
    }
}
impl Mark {
    pub fn raster(&self) -> Result<(RgbaImage, bool)> {
        if let Some(path) = &self.logo {
            if !path.is_absolute()
                || !path.is_file()
                || fs::metadata(path).map_err(io)?.len() > 32 << 20
            {
                return Err(INVALID.into());
            }
            let mut reader = image::ImageReader::open(path).map_err(io)?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(4096);
            limits.max_image_height = Some(4096);
            limits.max_alloc = Some(128 << 20);
            reader.limits(limits);
            return Ok((reader.decode().map_err(|_| INVALID)?.into_rgba8(), false));
        }
        let color = self.color.trim_start_matches('#');
        if color.len() != 6
            || self.text.trim().is_empty()
            || self.text.len() > 512
            || !(8..=256).contains(&self.points)
        {
            return Err(INVALID.into());
        }
        let rgb = u32::from_str_radix(color, 16).map_err(|_| INVALID)?;
        let mut fonts = FontSystem::new();
        let pts = self.points as f32;
        let mut buffer = Buffer::new(&mut fonts, Metrics::new(pts, 1.45 * pts));
        let mut b = buffer.borrow_with(&mut fonts);
        b.set_size(Some(4096.), Some(1024.));
        let mut attrs = Attrs::new();
        if !self.font.trim().is_empty() {
            attrs = attrs.family(Family::Name(self.font.trim()))
        }
        b.set_text(&self.text, &attrs, Shaping::Advanced, None);
        let mut runs = b.layout_runs();
        let first = runs.next().ok_or(INVALID)?;
        let rtl = first.rtl;
        if runs.next().is_some() || first.glyphs.iter().any(|g| g.glyph_id == 0) {
            return Err("video-font".into());
        }
        let mut img = RgbaImage::new(4096, 1024);
        let mut bounds = (4096, 1024, 0, 0);
        b.draw(
            &mut SwashCache::new(),
            Color::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
            |x, y, w, h, c| {
                for i in x..x + w as i32 {
                    for j in y..y + h as i32 {
                        let (x, y) = (i as u32, j as u32);
                        if x < 4096 && y < 1024 && c.a() != 0 {
                            img.put_pixel(x, y, Rgba([c.r(), c.g(), c.b(), c.a()]));
                            bounds = (
                                bounds.0.min(x),
                                bounds.1.min(y),
                                bounds.2.max(x),
                                bounds.3.max(y),
                            );
                        }
                    }
                }
            },
        );
        let (l, t, r, d) = bounds;
        if r < l || d < t {
            return Err("video-font".into());
        }
        Ok((
            image::imageops::crop_imm(&img, l, t, r - l + 1, d - t + 1).to_image(),
            rtl,
        ))
    }
    pub fn filter(&self, dir: &Path, (w, h): (u32, u32)) -> Result<String> {
        if self.margin > 40
            || self.angle.unsigned_abs() > 360
            || !(1..=100).contains(&self.width)
            || !(1..=100).contains(&self.opacity)
        {
            return Err(INVALID.into());
        }
        let (img, _) = self.raster()?;
        let id = format!("m{}", uuid::Uuid::new_v4().simple());
        img.save(dir.join(format!("{id}.png")))
            .map_err(|_| INVALID)?;
        let m = w.min(h) * self.margin as u32 / 100;
        let width = (w - 2 * m) * self.width as u32 / 100;
        let angle = (self.angle as f64).to_radians();
        let ratio = img.height() as f64 / img.width() as f64;
        let (a, b) = (angle.cos().abs(), angle.sin().abs());
        let text_scale = if self.logo.is_some() {
            1.
        } else {
            self.points as f64 / 48.
        };
        let scale = (width as f64 * text_scale)
            .min((w - 2 * m) as f64 / (a + ratio * b))
            .min((h - 2 * m) as f64 / (b + ratio * a));
        let ow = scale.floor() as u32;
        let oh = (scale * ratio).floor() as u32;
        if ow < 2 || oh < 2 {
            return Err(INVALID.into());
        }
        let (x, y) = match self.anchor {
            Anchor::TopLeft => (m.to_string(), m.to_string()),
            Anchor::TopRight => (format!("W-w-{m}"), m.to_string()),
            Anchor::Center => ("(W-w)/2".into(), "(H-h)/2".into()),
            Anchor::BottomLeft => (m.to_string(), format!("H-h-{m}")),
            Anchor::BottomRight => (format!("W-w-{m}"), format!("H-h-{m}")),
        };
        let alpha = self.opacity as f32 / 100.;
        Ok(format!(
            "null[{id}base];movie={id}.png,format=rgba,scale={ow}:{oh},colorchannelmixer=aa={alpha},rotate={angle}:ow=rotw({angle}):oh=roth({angle}):c=none[{id}];[{id}base][{id}]overlay={x}:{y}:eof_action=repeat"
        ))
    }
}
