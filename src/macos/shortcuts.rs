use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use gpui::{App, Global, Keystroke};
use serde::{Deserialize, Serialize};

use super::activation::{self, Activation};
use crate::{history, open_shelf};

pub const COMMANDS: [&str; 3] = ["new-shelf", "clipboard-shelf", "reopen-last"];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    pub enabled: bool,
    pub key: HotKey,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shortcuts(pub [Binding; COMMANDS.len()]);

impl Default for Shortcuts {
    fn default() -> Self {
        Self([Code::Space, Code::KeyA, Code::KeyR].map(|code| Binding {
            enabled: false,
            key: HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), code),
        }))
    }
}

impl Binding {
    pub fn record(stroke: &Keystroke) -> Option<Self> {
        let m = stroke.modifiers;
        if !(m.platform || m.alt || m.control) || m.number_of_modifiers() < 2 || m.function {
            return None;
        }
        let mut mods = Modifiers::empty();
        mods.set(Modifiers::SHIFT, m.shift);
        mods.set(Modifiers::CONTROL, m.control);
        mods.set(Modifiers::ALT, m.alt);
        mods.set(Modifiers::META, m.platform);
        let key = stroke.key.as_str();
        if key != "space" && !(key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric()) {
            return None;
        }
        let code = key.parse::<HotKey>().ok()?.key;
        Some(Self {
            enabled: true,
            key: HotKey::new(Some(mods), code),
        })
    }

    pub fn menu_key(self, item: &objc2_app_kit::NSMenuItem) {
        use objc2_app_kit::NSEventModifierFlags as Flags;
        let mut flags = Flags::empty();
        for (key, flag) in [
            (Modifiers::ALT, Flags::Option),
            (Modifiers::SHIFT, Flags::Shift),
            (Modifiers::META, Flags::Command),
            (Modifiers::CONTROL, Flags::Control),
        ] {
            flags.set(flag, self.key.mods.contains(key));
        }
        let key = self.character().to_ascii_lowercase();
        item.setKeyEquivalent(&objc2_foundation::NSString::from_str(&key));
        item.setKeyEquivalentModifierMask(flags);
    }

    fn character(self) -> String {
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
                if super::preferences::capture(bindings[index], cx) {
                    return;
                }
                match index {
                    0 => open_shelf(cx),
                    1 => activation::paste(cx),
                    2 => history::reopen(0, cx),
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
    if next.enabled
        && (current.iter().any(|b| b.enabled && b.key == next.key)
            || manager.register(next.key).is_err())
    {
        return false;
    }
    if old.enabled && manager.unregister(old.key).is_err() {
        if next.enabled {
            let _ = manager.unregister(next.key);
        }
        return false;
    }
    let prefs = cx.global_mut::<Activation>();
    prefs.shortcuts.0[index] = next;
    prefs.save();
    super::menu::refresh_history(cx);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_protects_typing_and_standard_commands() {
        for key in ["a", "cmd-q", "alt-space", "shift-1", "escape"] {
            assert!(Binding::record(&Keystroke::parse(key).unwrap()).is_none());
        }
        let binding = Binding::record(&Keystroke::parse("alt-shift-a").unwrap()).unwrap();
        assert_eq!(binding.label(), "⌥⇧A");
        assert!(binding.enabled);
        assert_eq!(binding.key, Shortcuts::default().0[1].key);
    }
}
