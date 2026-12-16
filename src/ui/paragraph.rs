use gpui::{
    App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId,
    Pixels, ShapedLine, Style, TextAlign, TextStyle, Window, point, px, size,
};

// Wrap logical words first. Wrapping a shaped RTL run in paint order reverses the lines.
pub(super) struct Paragraph(pub String);

fn lines(text: &str, width: Pixels, style: &TextStyle, w: &Window) -> Vec<ShapedLine> {
    let font_size = style.font_size.to_pixels(w.rem_size());
    let shape = |s: &str| {
        let s = format!("\u{200f}{s}");
        let run = style.to_run(s.len());
        w.text_system()
            .shape_line(s.into(), font_size, &[run], None)
    };
    let mut result = Vec::new();
    for paragraph in text.lines() {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let previous = current.len();
            if previous > 0 {
                current.push(' ');
            }
            current.push_str(word);
            if previous > 0 && shape(&current).width > width {
                result.push(shape(&current[..previous]));
                current.clear();
                current.push_str(word);
            }
        }
        result.push(shape(&current));
    }
    result
}

impl Element for Paragraph {
    type RequestLayoutState = ();
    type PrepaintState = Vec<ShapedLine>;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let style = w.text_style();
        let height = w.line_height();
        let text = self.0.clone();
        let id = w.request_measured_layout(Style::default(), move |known, space, w, _| {
            let width = known.width.unwrap_or(match space.width {
                AvailableSpace::Definite(px) => px,
                _ => px(f32::MAX),
            });
            let shaped = lines(&text, width, &style, w);
            let widest = shaped.iter().map(|l| l.width).max().unwrap_or_default();
            size(
                known.width.unwrap_or(widest.ceil().min(width)),
                height * shaped.len() as f32,
            )
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
        lines(&self.0, bounds.size.width, &w.text_style(), w)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        shaped: &mut Self::PrepaintState,
        w: &mut Window,
        cx: &mut App,
    ) {
        let height = w.line_height();
        for (i, line) in shaped.iter().enumerate() {
            let origin = point(
                bounds.right() - line.width,
                bounds.top() + height * i as f32,
            );
            let _ = line.paint(origin, height, TextAlign::Left, None, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[gpui::test]
    fn wraps_logical_words_before_bidi_layout(cx: &mut gpui::TestAppContext) {
        struct Host;
        impl gpui::Render for Host {
            fn render(
                &mut self,
                _: &mut Window,
                _: &mut gpui::Context<Self>,
            ) -> impl gpui::IntoElement {
                gpui::div()
            }
        }
        let (_, cx) = cx.add_window_view(|_, _| Host);
        cx.update(|w,_| {
            let text = "نام فایل در ZIP و 7z تغییر نمی‌کند. برای پوشه در macOS از / در انتهای node_modules/ استفاده کنید.";
            for width in [180., 410.] {
                let shaped = lines(text, px(width), &w.text_style(), w);
                assert!(shaped.len() > 1);
                assert!(shaped.iter().all(|l| l.width <= px(width)));
                let logical = shaped.iter().map(|l| l.text.trim_start_matches('\u{200f}')).collect::<Vec<_>>().join(" ");
                assert_eq!(logical,text);
            }
        });
    }
}
