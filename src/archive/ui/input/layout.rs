use super::*;
use gpui::ShapedLine;

struct Cell {
    range: Range<usize>,
    left: Pixels,
    right: Pixels,
    rtl: bool,
}

#[derive(Default)]
pub(super) struct Layout {
    cells: Vec<Cell>,
    stops: Vec<(usize, Pixels)>,
    origin: Point<Pixels>,
    pub(super) scroll: Pixels,
    pub(super) viewport: Bounds<Pixels>,
    pub(super) max_scroll: Pixels,
}

impl Layout {
    // Shaped glyphs are in paint order. Their source indices can go backwards
    // within an RTL run, and a ligature can cover more than one grapheme.
    fn shape(&mut self, text: &str, line: &ShapedLine, masked: bool) {
        self.cells.clear();
        self.stops.clear();
        if text.is_empty() {
            self.stops.push((0, px(0.)));
            return;
        }
        let bidi = unicode_bidi::BidiInfo::new(&line.text, None);
        let mut offsets = text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let count = offsets.len();
        offsets.push(text.len());
        let mut clusters = Vec::new();
        for glyph in line.runs.iter().flat_map(|run| run.glyphs.iter()) {
            let index = if masked {
                glyph.index / '•'.len_utf8()
            } else {
                offsets
                    .partition_point(|&i| i <= glyph.index)
                    .saturating_sub(1)
            };
            if index < count {
                clusters.push((
                    index,
                    glyph.position.x,
                    bidi.levels.get(glyph.index).is_some_and(|l| l.is_rtl()),
                ));
            }
        }
        clusters.sort_by_key(|&(i, x, _)| (i, x));
        clusters.dedup_by_key(|c| c.0);
        let mut ends = vec![count; count];
        for pair in clusters.windows(2) {
            ends[pair[0].0] = pair[1].0;
        }
        clusters.sort_by_key(|c| c.1);
        for (i, &(start, left, rtl)) in clusters.iter().enumerate() {
            let right = clusters.get(i + 1).map_or(line.width, |c| c.1);
            let end = ends[start];
            let unit = (right - left) / (end - start) as f32;
            for j in start..end {
                let x = left + unit * (if rtl { end - j - 1 } else { j - start }) as f32;
                self.cells.push(Cell {
                    range: offsets[j]..offsets[j + 1],
                    left: x,
                    right: x + unit,
                    rtl,
                });
                self.stops
                    .push((offsets[j], if rtl { x + unit } else { x }));
                if j + 1 == count {
                    self.stops
                        .push((text.len(), if rtl { x } else { x + unit }));
                }
            }
        }
        self.stops.sort_by_key(|s| s.1);
    }
    pub(super) fn rtl_at(&self, index: usize) -> bool {
        self.cells
            .iter()
            .find(|c| c.range.contains(&index))
            .or_else(|| self.cells.iter().find(|c| c.range.end == index))
            .is_some_and(|c| c.rtl)
    }
    pub(super) fn neighbor(&self, index: usize, right: bool) -> Option<usize> {
        let i = self.stops.iter().position(|s| s.0 == index)?;
        let next = if right { i + 1 } else { i.saturating_sub(1) };
        Some(self.stops.get(next).map_or(index, |s| s.0))
    }
    pub(super) fn hit(&self, x: Pixels) -> usize {
        self.stops
            .iter()
            .min_by_key(|s| (self.origin.x + s.1 - x).abs())
            .map_or(0, |s| s.0)
    }
    pub(super) fn drag_hit(&mut self, x: Pixels, tick: bool) -> (usize, bool) {
        let left = self.viewport.left();
        let right = (self.viewport.right() - px(2.)).max(left);
        let inset = px(INPUT_PADDING + 1.);
        let step = if x < left - inset {
            ((x - left) * 0.4).max(px(-24.))
        } else if x > self.viewport.right() + inset {
            ((x - right) * 0.4).min(px(24.))
        } else {
            px(0.)
        };
        // Apply movement on the timer only, independent of mouse event frequency.
        if tick {
            let next = (self.scroll + step).clamp(px(0.), self.max_scroll);
            self.origin.x -= next - self.scroll;
            self.scroll = next;
        }
        let more = (step < px(0.) && self.scroll > px(0.))
            || (step > px(0.) && self.scroll < self.max_scroll);
        (self.hit(x.clamp(left, right)), more)
    }
    fn caret(&self, index: usize) -> Pixels {
        self.stops
            .iter()
            .find(|s| s.0 == index)
            .map_or(px(0.), |s| s.1)
    }
    pub(super) fn rects(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut rects: Vec<Bounds<Pixels>> = Vec::new();
        for c in &self.cells {
            if range.is_empty() || range.start >= c.range.end || range.end <= c.range.start {
                continue;
            }
            let left = self.origin.x + c.left;
            if let Some(last) = rects.last_mut()
                && (last.right() - left).abs() < px(0.1)
            {
                last.size.width += c.right - c.left;
            } else {
                rects.push(Bounds::new(
                    point(left, self.origin.y),
                    size(c.right - c.left, px(18.)),
                ));
            }
        }
        if rects.is_empty() {
            rects.push(Bounds::new(
                point(self.origin.x + self.caret(range.end), self.origin.y),
                size(px(1.5), px(18.)),
            ));
        }
        rects
    }
}

impl Editor {
    pub(super) fn paint(
        &mut self,
        bounds: Bounds<Pixels>,
        (field, key): (Field, &'static str),
        masked: bool,
        focused: bool,
        w: &mut Window,
        cx: &mut App,
    ) {
        let style = w.text_style();
        let rename = matches!(field, Field::Rename(_));
        let display = if self.is_empty() && !rename {
            tr(key)
        } else if masked {
            "•".repeat(self.graphemes(true).count())
        } else {
            self.to_string()
        };
        let run = gpui::TextRun {
            len: display.len(),
            font: style.font(),
            color: style.color.opacity(if self.is_empty() { 0.5 } else { 1. }),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = w
            .text_system()
            .shape_line(display.into(), px(13.), &[run], None);
        let selection = self.selection();
        let layout = &mut self.layout;
        layout.shape(&self.state.text, &line, masked);
        let width = (bounds.size.width - px(2.)).max(px(1.));
        layout.viewport = bounds;
        layout.max_scroll = (line.width - width).max(px(0.));
        let head = layout.caret(self.state.head);
        layout.scroll = layout
            .scroll
            .min(head)
            .max(head - width)
            .min(layout.max_scroll);
        let align = if crate::i18n::rtl() && !rename && line.width < width {
            width - line.width
        } else {
            px(0.)
        };
        layout.origin = point(bounds.left() + align - layout.scroll, bounds.top());
        if field == Field::Rename(rename::Input::Format) {
            for (range, _) in crate::transfer::batch_rename::variables(&self.state.text) {
                for mut rect in layout.rects(range) {
                    rect.origin.x -= px(2.);
                    rect.size.width += px(4.);
                    w.paint_quad(fill(rect, rgba(0x087aff54)).corner_radii(px(8.)));
                }
            }
        }
        if focused && !selection.is_empty() {
            for rect in layout.rects(selection.clone()) {
                w.paint_quad(fill(rect, rgba(0x087aff53)));
            }
        }
        let _ = line.paint(layout.origin, px(18.), gpui::TextAlign::Left, None, w, cx);
        if focused {
            if let Some(marked) = &self.marked {
                for mut rect in layout.rects(marked.clone()) {
                    rect.origin.y += px(17.);
                    rect.size.height = px(1.);
                    w.paint_quad(fill(rect, style.color));
                }
            }
            if selection.is_empty() {
                let mut cursor = layout.rects(selection)[0];
                if self.state.text.is_empty() && crate::i18n::rtl() && !rename {
                    cursor.origin.x = bounds.left() + width;
                }
                w.paint_quad(fill(cursor, rgb(0x087aff)));
            }
        }
    }
}
