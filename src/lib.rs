mod app;
mod archive;
mod content;
mod flow;
mod grip;
mod history;
mod i18n;
mod onboarding;
mod platform;
use platform::identity;
#[cfg(target_os = "macos")]
use platform::macos;
#[cfg(any(local_model, test))]
mod naming;
mod path_serde;
mod preview;
mod profile_store;
mod properties;
mod settings;
mod shelf;
#[cfg(test)]
mod tests;
mod text_copy;
mod transfer;
mod ui;
mod updates;

pub use app::run;
use app::{close_panel, open_shelf, open_window};
use settings::Settings;
use shelf::{
    Shelf, Sort,
    window::{MissingTooltip, ShelfWindow, panel_size},
};
use ui::{icon, info_button, motion, target, warn};

#[cfg(any(target_os = "macos", test))]
use shelf::window::ShelfAction;
