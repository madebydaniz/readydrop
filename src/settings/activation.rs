use crate::macos::shortcuts::Shortcuts;
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum Sensitivity {
    #[default]
    Standard,
    High,
    Maximum,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum Modifier {
    #[default]
    Shift,
    Command,
    Control,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum Position {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
    Center,
    Pointer,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum Destination {
    #[default]
    New,
    Visible,
    LastClosed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Activation {
    pub shake: bool,
    pub sensitivity: Sensitivity,
    pub hold: bool,
    pub modifier: Modifier,
    pub position: Position,
    pub clipboard: Destination,
    pub ignored: BTreeMap<String, String>,
    pub shortcuts: Shortcuts,
    pub interaction: super::interaction::Interaction,
    pub language: String,
}

impl Default for Activation {
    fn default() -> Self {
        Self {
            shake: true,
            sensitivity: Sensitivity::Standard,
            hold: true,
            modifier: Modifier::Shift,
            position: Position::TopRight,
            clipboard: Destination::New,
            ignored: BTreeMap::new(),
            shortcuts: Shortcuts::default(),
            interaction: Default::default(),
            language: String::new(),
        }
    }
}

impl Global for Activation {}

impl Activation {
    pub(crate) fn load() -> Self {
        crate::macos::activation::load()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub(crate) fn save(&self) {
        let json = serde_json::to_string(self).expect("serializable activation settings");
        crate::macos::activation::save(&json);
    }
    pub(crate) fn edit(cx: &mut App, change: impl FnOnce(&mut Self)) {
        let prefs = cx.global_mut::<Self>();
        let previous = prefs.interaction.clone();
        let language = prefs.language.clone();
        change(prefs);
        if !cfg!(test) {
            prefs.save();
        }
        let language_changed = prefs.language != language;
        let next = prefs.interaction.clone();
        if language_changed {
            crate::app::commands::refresh_language(cx);
        }
        next.refresh_open(&previous, language_changed, cx);
    }

    pub(crate) fn watches(&self, source: &str) -> bool {
        (self.shake || self.hold) && !self.ignored.contains_key(source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activation_preferences_survive_restart_and_missing_fields() {
        let mut prefs: Activation = serde_json::from_str(r#"{"position":"BottomLeft"}"#).unwrap();
        assert_eq!(prefs.position, Position::BottomLeft);
        prefs
            .ignored
            .insert("com.example.editor".into(), "Editor".into());
        prefs.shortcuts.0[1].enabled = true;
        let saved: Activation =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(prefs, saved);
        assert!(!saved.watches("com.example.editor"));
        assert!(saved.watches("com.apple.finder"));
    }
}
