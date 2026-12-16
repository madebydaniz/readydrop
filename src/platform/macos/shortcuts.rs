use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use gpui::{App, Global};
use objc2_app_kit::{NSApplication, NSEventModifierFlags as Flags, NSEventType};
use objc2_foundation::MainThreadMarker;
use serde::{Deserialize, Serialize};

use crate::settings::activation::Activation;
use crate::{app::recovery, open_shelf};

pub const COMMANDS: [&str; 3] = ["new-shelf", "clipboard-shelf", "reopen-last"];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    pub enabled: bool,
    pub key: HotKey,
    #[serde(default)]
    character: Option<char>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shortcuts(pub [Binding; COMMANDS.len()]);

impl Default for Shortcuts {
    fn default() -> Self {
        Self([Code::Space, Code::KeyA, Code::KeyR].map(|code| Binding {
            enabled: false,
            character: None,
            key: HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), code),
        }))
    }
}

const MODIFIERS: [(Modifiers, Flags); 4] = [
    (Modifiers::ALT, Flags::Option),
    (Modifiers::SHIFT, Flags::Shift),
    (Modifiers::META, Flags::Command),
    (Modifiers::CONTROL, Flags::Control),
];

impl Binding {
    pub fn record() -> Option<Self> {
        let event = NSApplication::sharedApplication(MainThreadMarker::new()?).currentEvent()?;
        if event.r#type() != NSEventType::KeyDown {
            return None;
        }
        let character = event
            .charactersByApplyingModifiers(Flags::empty())
            .and_then(|s| s.to_string().chars().next());
        Self::from_key(event.keyCode(), event.modifierFlags(), character)
    }

    fn from_key(scan: u16, flags: Flags, character: Option<char>) -> Option<Self> {
        // Carbon registers physical keys. The layout character is only for the menu and editor.
        let code = match scan {
            0x00 => Code::KeyA,
            0x01 => Code::KeyS,
            0x02 => Code::KeyD,
            0x03 => Code::KeyF,
            0x04 => Code::KeyH,
            0x05 => Code::KeyG,
            0x06 => Code::KeyZ,
            0x07 => Code::KeyX,
            0x08 => Code::KeyC,
            0x09 => Code::KeyV,
            0x0b => Code::KeyB,
            0x0c => Code::KeyQ,
            0x0d => Code::KeyW,
            0x0e => Code::KeyE,
            0x0f => Code::KeyR,
            0x10 => Code::KeyY,
            0x11 => Code::KeyT,
            0x12 => Code::Digit1,
            0x13 => Code::Digit2,
            0x14 => Code::Digit3,
            0x15 => Code::Digit4,
            0x16 => Code::Digit6,
            0x17 => Code::Digit5,
            0x19 => Code::Digit9,
            0x1a => Code::Digit7,
            0x1c => Code::Digit8,
            0x1d => Code::Digit0,
            0x1f => Code::KeyO,
            0x20 => Code::KeyU,
            0x22 => Code::KeyI,
            0x23 => Code::KeyP,
            0x25 => Code::KeyL,
            0x26 => Code::KeyJ,
            0x28 => Code::KeyK,
            0x2d => Code::KeyN,
            0x2e => Code::KeyM,
            0x31 => Code::Space,
            _ => return None,
        };
        let mut mods = Modifiers::empty();
        for (key, flag) in MODIFIERS {
            mods.set(key, flags.contains(flag));
        }
        if mods.bits().count_ones() < 2 || flags.contains(Flags::Function) {
            return None;
        }
        let mut binding = Self {
            enabled: true,
            key: HotKey::new(Some(mods), code),
            character: None,
        };
        if let Some(ch) = character.filter(char::is_ascii_alphanumeric) {
            let ch = ch.to_ascii_uppercase();
            if !binding.character().starts_with(ch) {
                binding.character = Some(ch);
            }
        }
        Some(binding)
    }

    pub fn menu_key(self, item: &objc2_app_kit::NSMenuItem) {
        let mut flags = Flags::empty();
        for (key, flag) in MODIFIERS {
            flags.set(flag, self.key.mods.contains(key));
        }
        let key = self.character().to_ascii_lowercase();
        item.setKeyEquivalent(&objc2_foundation::NSString::from_str(&key));
        item.setKeyEquivalentModifierMask(flags);
    }

    fn character(self) -> String {
        if let Some(ch) = self.character {
            return ch.into();
        }
        match self.key.key {
            Code::Space => " ".into(),
            code => code
                .to_string()
                .trim_start_matches("Key")
                .trim_start_matches("Digit")
                .to_owned(),
        }
    }

    pub fn label(self) -> String {
        let mut label = String::new();
        for (flag, symbol) in [
            (Modifiers::CONTROL, '⌃'),
            (Modifiers::ALT, '⌥'),
            (Modifiers::SHIFT, '⇧'),
            (Modifiers::META, '⌘'),
        ] {
            if self.key.mods.contains(flag) {
                label.push(symbol);
            }
        }
        label.push_str(&self.character().replace(' ', "␣"));
        label
    }
}

struct Manager(GlobalHotKeyManager);
impl Global for Manager {}

pub fn install(shortcuts: &mut Shortcuts, cx: &mut App) {
    let manager = GlobalHotKeyManager::new()
        .map_err(|e| eprintln!("Cannot start global shortcuts: {e}"))
        .ok();
    for binding in &mut shortcuts.0 {
        if binding.enabled
            && !manager
                .as_ref()
                .is_some_and(|m| m.register(binding.key).is_ok())
        {
            binding.enabled = false;
            eprintln!("Shortcut unavailable: {}", binding.label());
        }
    }
    let Some(manager) = manager else { return };
    cx.set_global(Manager(manager));
    let (tx, rx) = async_channel::unbounded();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = tx.try_send(event.id);
        }
    }));
    cx.spawn(async move |cx| {
        while let Ok(id) = rx.recv().await {
            cx.update(|cx| {
                let bindings = cx.global::<Activation>().shortcuts.0;
                let Some(index) = bindings.iter().position(|b| b.enabled && b.key.id() == id)
                else {
                    return;
                };
                if crate::settings::preferences::capture(bindings[index], cx) {
                    return;
                }
                match index {
                    0 => open_shelf(cx),
                    1 => crate::app::paste(cx),
                    2 => recovery::reopen(0, cx),
                    _ => {}
                }
            });
        }
    })
    .detach();
}

pub fn change(index: usize, next: Binding, cx: &mut App) -> bool {
    let current = &cx.global::<Activation>().shortcuts.0;
    let old = current[index];
    if old == next {
        return true;
    }
    let Some(Manager(manager)) = cx.try_global::<Manager>() else {
        return false;
    };
    // Reserve the replacement first so a conflict leaves the existing shortcut working.
    let same_key = old.enabled && next.enabled && old.key == next.key;
    if next.enabled
        && !same_key
        && (current.iter().any(|b| b.enabled && b.key == next.key)
            || manager.register(next.key).is_err())
    {
        return false;
    }
    if old.enabled && !same_key && manager.unregister(old.key).is_err() {
        if next.enabled {
            let _ = manager.unregister(next.key);
        }
        return false;
    }
    let prefs = cx.global_mut::<Activation>();
    prefs.shortcuts.0[index] = next;
    prefs.save();
    super::menu::refresh_shortcuts(cx);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_protects_typing_and_standard_commands() {
        for flags in [
            Flags::empty(),
            Flags::Command,
            Flags::Option,
            Flags::Shift,
            Flags::Function | Flags::Command,
        ] {
            assert!(Binding::from_key(0, flags, Some('a')).is_none());
        }
        let binding = Binding::from_key(0, Flags::Option | Flags::Shift, Some('a')).unwrap();
        assert_eq!(binding.label(), "⌥⇧A");
        assert!(binding.enabled);
        assert_eq!(binding.key, Shortcuts::default().0[1].key);
    }

    #[test]
    fn qwertz_and_shifted_digits_keep_physical_keys_and_layout_labels() {
        let flags = Flags::Option | Flags::Shift;
        for (scan, key, character) in [
            (0x06, Code::KeyZ, 'Y'),
            (0x10, Code::KeyY, 'Z'),
            (0x12, Code::Digit1, '1'),
        ] {
            let binding = Binding::from_key(scan, flags, Some(character)).unwrap();
            assert_eq!(binding.label(), format!("⌥⇧{character}"));
            assert_eq!(
                binding.key,
                HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), key)
            );
            let saved = serde_json::to_string(&binding).unwrap();
            assert_eq!(serde_json::from_str::<Binding>(&saved).unwrap(), binding);
        }
        assert!(Binding::from_key(0x35, flags, None).is_none());
    }
}
