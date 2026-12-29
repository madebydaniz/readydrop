use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum FileClick {
    #[default]
    Reveal,
    Open,
    #[cfg(target_os = "macos")]
    Preview,
    None,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum BorderClick {
    #[default]
    Edge,
    Corner,
    None,
}

pub(crate) const FILE: &[(FileClick, &str)] = &[
    (FileClick::Reveal, crate::platform::REVEAL_LABEL),
    (FileClick::Open, "open-files"),
    #[cfg(target_os = "macos")]
    (FileClick::Preview, "quick-look"),
    (FileClick::None, "no-action"),
];

pub(crate) const BORDER: &[(BorderClick, &str)] = &[
    (BorderClick::Edge, "snap-edge"),
    (BorderClick::Corner, "move-corner"),
    (BorderClick::None, "no-action"),
];
