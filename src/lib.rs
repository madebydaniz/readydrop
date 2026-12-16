mod app;
mod archive;
mod grip;
mod history;
mod i18n;
mod identity;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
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
use app::{clipboard_files, close_panel, open_shelf, open_window};
use settings::Settings;
use shelf::{
    Shelf, Sort,
    window::{MissingTooltip, ShelfAction, ShelfWindow, panel_size},
};
use ui::{BLUE, INK, MUTED, PIN, icon, info_button, motion, target, warn};
