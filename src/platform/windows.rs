pub(super) mod files;
#[cfg(local_model)]
pub(super) mod naming;
pub(super) mod properties;

pub(crate) fn start_drag(
    paths: &gpui::FileDragPaths,
    window: &gpui::Window,
    _: &mut gpui::App,
) -> Result<(), Box<dyn std::error::Error>> {
    let files = paths
        .entries()
        .iter()
        .map(|(path, _)| path.clone())
        .collect();
    drag::start_drag(
        window,
        drag::DragItem::Files(files),
        drag::Image::Raw(Vec::new()),
        |_, _| {},
        drag::Options::default(),
    )
    .map_err(Into::into)
}
