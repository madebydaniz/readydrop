use std::path::Path;

use gpui::{
    AnimationExt, AnyElement, FontWeight, ObjectFit, StyledImage, div, img, prelude::*, px, rgb,
    rgba, svg,
};

use crate::{
    MissingTooltip, icon, motion,
    shelf::Availability,
    shelf::Item,
    target,
    transfer::{Batch, draggable},
};

pub fn stack(item: &Item, count: usize, batch: Batch) -> impl IntoElement {
    let card = target("stack")
        .debug_selector(|| "compact-stack".to_owned())
        .when(item.availability == Availability::Unavailable, |s| {
            s.opacity(0.52).tooltip(|_, cx| cx.new(|_| MissingTooltip).into())
        })
        .aria_label(crate::i18n::tr("drag-files"))
        .flex().items_center().justify_center()
        .when(count > 1, |el| el.child(
            div().absolute().child(
                svg().size(px(104.)).text_color(rgb(0xd9d9df))
                    .data(br#"<svg xmlns="http://www.w3.org/2000/svg" width="104" height="104" viewBox="0 0 104 104"><rect x="18" y="9" width="66" height="86" rx="8" transform="rotate(-8 52 52)"/></svg>"#)
            )
        ))
        .child(item_preview(item, 86.));
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let card = card.on_click(|event, window, cx| {
        if event.click_count() == 2
            && let Some(owner) = window.root::<crate::ShelfWindow>().flatten()
        {
            owner.update(cx, |shelf, cx| {
                #[cfg(target_os = "macos")]
                shelf.perform(crate::ShelfAction::Reveal, window, cx);
                #[cfg(target_os = "linux")]
                shelf.stack_click(cx);
            });
        }
    });
    div().absolute().top(px(50.)).flex().justify_center().child(
        draggable(card, batch).with_animation(("arrive", count), motion(210), |el, t| {
            el.opacity(t).top(px(9. * (1. - t)))
        }),
    )
}

pub fn item_preview(item: &Item, side: f32) -> AnyElement {
    if !item.available() && !item.directory {
        return icon("M5 2h10l4 4v16H5zM15 2v5h4M12 10v5m0 2v1", side, 0x78787e).into_any_element();
    }
    preview(&item.path, item.directory, item.content, side)
}

pub fn blurred(item: &Item, side: f32) -> AnyElement {
    // GPUI has no element blur filter. Sample the cached thumbnail with a
    // small binomial kernel only while the original is being dragged.
    let taps = [(-1., 0.25), (0., 0.5), (1., 0.25)];
    let spacing = px(side * 0.045);
    div()
        .relative()
        .size(px(side))
        .children(taps.into_iter().flat_map(|(x, wx)| {
            taps.into_iter().map(move |(y, wy)| {
                div()
                    .absolute()
                    .size_full()
                    .left(spacing * x)
                    .top(spacing * y)
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.5 * wx * wy)
                    .child(preview(&item.path, item.directory, item.content, side))
            })
        }))
        .into_any_element()
}

pub(crate) fn preview(
    path: &Path,
    directory: bool,
    content: crate::content::Kind,
    side: f32,
) -> AnyElement {
    if directory {
        return svg().size(px(side)).text_color(rgb(0x2989e4))
            .data(br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M1 7V5a2 2 0 0 1 2-2h6l2 2h10a2 2 0 0 1 2 2zM1 8h22v11a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2z"/></svg>"#)
            .into_any_element();
    }

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_uppercase();
    let image = matches!(ext.as_str(), "PNG" | "JPG" | "JPEG" | "WEBP" | "BMP");
    let color = match ext.as_str() {
        "PDF" => 0xe25748,
        "ZIP" | "RAR" | "7Z" | "GZ" | "TAR" => 0xe59021,
        "MOV" | "MP4" | "MKV" | "MP3" | "WAV" => 0x855bd9,
        "CSV" | "XLS" | "XLSX" => 0x209966,
        _ => 0x377ce5,
    };
    let label = if content == crate::content::Kind::Link {
        "URL".to_owned()
    } else if ext.is_empty() || ext.len() > 5 {
        crate::i18n::tr("file")
    } else {
        ext
    };
    let document = move || {
        div()
            .w(px(side * 0.76))
            .h(px(side))
            .rounded(px(side * 0.10))
            .bg(rgb(0xffffff))
            .shadow_sm()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(side * 0.08))
            .child(
                div()
                    .w(px(side * 0.48))
                    .h(px(side * 0.06))
                    .rounded_full()
                    .bg(rgb(0xc8d4e2)),
            )
            .child(
                div()
                    .w(px(side * 0.48))
                    .h(px(side * 0.06))
                    .rounded_full()
                    .bg(rgb(0xc8d4e2)),
            )
            .child(
                div()
                    .mt(px(side * 0.06))
                    .rounded(px(side * 0.045))
                    .px(px(side * 0.055))
                    .bg(rgb(color))
                    .text_color(rgb(0xffffff))
                    .text_size(px(side * 0.17))
                    .font_weight(FontWeight::BOLD)
                    .child(label.clone()),
            )
            .into_any_element()
    };
    if image {
        return div()
            // Each paste has a unique path. Keep decoded pixels only while its preview is visible.
            .when(content == crate::content::Kind::Image, |el| {
                el.image_cache(gpui::retain_all(std::sync::Arc::<Path>::from(path)))
            })
            .size(px(side))
            .rounded(px(7.))
            .shadow_sm()
            .overflow_hidden()
            .border_2()
            .border_color(rgba(0xffffffeb))
            .child(
                img(path.to_owned())
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .with_loading(document.clone())
                    .with_fallback(document),
            )
            .into_any_element();
    }
    document()
}

#[cfg(all(test, debug_assertions))]
#[gpui::test]
fn shelf_thumbnail_does_not_pin_the_image_in_the_app_cache(cx: &mut gpui::TestAppContext) {
    use crate::content::{Kind, Offer, Store};

    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(32, 32)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let paths = store
        .import(vec![Offer {
            image: Some(png.into_inner()),
            ..Default::default()
        }])
        .unwrap();
    cx.update(|cx| cx.set_global(store));
    let (owner, w) = cx.add_window_view(crate::ShelfWindow::new);
    owner.update(w, |view, cx| {
        view.shelf.add(&paths);
        view.shelf.apply_scan(view.shelf.scan()());
        cx.notify();
    });
    w.run_until_parked();
    owner.read_with(w, |view, _| {
        assert_eq!(view.shelf.items[0].content, Kind::Image);
        assert!(view.shelf.items[0].available());
    });
    w.update(|window, _| window.remove_window());
    drop(owner);
    cx.run_until_parked();
    cx.update(|cx| assert!(!gpui::ImageSource::from(paths[0].clone()).is_asset_cached(cx)));
    assert!(paths[0].is_file());
}
