mod app;
mod archive;
mod flow;
mod grip;
mod history;
mod i18n;
mod platform;
#[cfg(target_os = "macos")]
use platform::macos;
use platform::{clipboard_files, identity};
#[cfg(any(local_model, test))]
mod naming;
mod path_serde;
mod preview;
mod properties;
mod settings;
mod shelf;
#[cfg(test)]
mod tests;
mod text_copy;
mod transfer;
mod ui;

pub use app::run;
use app::{close_panel, open_shelf, open_window};
use settings::Settings;
use shelf::{
    Shelf, Sort,
    window::{MissingTooltip, ShelfWindow, panel_size},
};
use ui::{BLUE, INK, MUTED, PIN, icon, info_button, motion, target, warn};

#[cfg(any(target_os = "macos", test))]
use shelf::window::ShelfAction;
