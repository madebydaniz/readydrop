use crate::i18n::{rtl, tr};
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_app_kit::{
    NSBox, NSBoxType, NSColor, NSFont, NSLineBreakMode, NSScrollView, NSTextAlignment, NSTextField,
    NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

const WIDTH: f64 = 300.;
const COLUMN: f64 = 138.;
const HEADER: f64 = 28.;

fn frame(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn divider(view: &NSView, y: f64) {
    let line = NSBox::initWithFrame(NSBox::alloc(view.mtm()), frame(8., y, WIDTH - 16., 1.));
    line.setBoxType(NSBoxType::Separator);
    view.addSubview(&line);
}

fn cells(
    row: &[String; 2],
    header: bool,
    mtm: MainThreadMarker,
) -> ([Retained<NSTextField>; 2], f64) {
    let mut height = 0_f64;
    let labels = std::array::from_fn(|i| {
        let label = NSTextField::wrappingLabelWithString(&NSString::from_str(&row[i]), mtm);
        let font = if header {
            NSFont::boldSystemFontOfSize(11.)
        } else {
            NSFont::monospacedSystemFontOfSize_weight(11., 0.)
        };
        label.setFont(Some(&font));
        if header || i == 0 {
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        }
        let left = (i == 0) != rtl();
        label.setAlignment(if left {
            NSTextAlignment::Left
        } else {
            NSTextAlignment::Right
        });
        label.setPreferredMaxLayoutWidth(COLUMN);
        label.setMaximumNumberOfLines(0);
        label.setLineBreakMode(NSLineBreakMode::ByCharWrapping);
        let h = label.sizeThatFits(NSSize::new(COLUMN, 1000.)).height.ceil();
        height = height.max(h);
        label.setFrame(frame(
            if left { 8. } else { WIDTH - 8. - COLUMN },
            0.,
            COLUMN,
            h,
        ));
        label
    });
    (labels, height + 10.)
}

fn place(view: &NSView, cells: [Retained<NSTextField>; 2], top: f64, height: f64) {
    for label in cells {
        let rect = label.frame();
        label.setFrameOrigin(NSPoint::new(
            rect.origin.x,
            top - (height + rect.size.height) / 2.,
        ));
        view.addSubview(&label);
    }
}

pub(super) fn table(rows: &[[String; 2]], mtm: MainThreadMarker) -> Retained<NSView> {
    let rows: Vec<_> = rows.iter().map(|row| cells(row, false, mtm)).collect();
    let height: f64 = rows.iter().map(|(_, h)| h).sum();
    let visible = height.min(300. - HEADER);
    let view = NSView::initWithFrame(NSView::alloc(mtm), frame(0., 0., WIDTH, visible + HEADER));
    let titles = [tr("rename-current"), tr("rename-new")];
    place(&view, cells(&titles, true, mtm).0, visible + HEADER, HEADER);
    divider(&view, visible);
    let scroll =
        NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame(0., 0., WIDTH, visible));
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    let body = NSView::initWithFrame(NSView::alloc(mtm), frame(0., 0., WIDTH, height));
    let mut top = height;
    for (row, h) in rows {
        place(&body, row, top, h);
        top -= h;
        if top > 0. {
            divider(&body, top);
        }
    }
    scroll.setDocumentView(Some(&body));
    view.addSubview(&scroll);
    body.scrollPoint(NSPoint::new(0., height - visible));
    view
}
