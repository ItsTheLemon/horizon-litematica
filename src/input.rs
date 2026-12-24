//! `InputEventHandler`'s pressed keys.
use std::sync::Mutex;

use crate::malilib::options::Keys;

pub static KEYS: Mutex<Option<Keys>> = Mutex::new(None);

pub fn held(keys: &str) -> bool {
    KEYS.lock().unwrap().get_or_insert_with(Keys::default).held(keys)
}

/// `isKeybindHeld`, with the hotkey's own settings.
pub fn held_with(keys: &str, s: &crate::malilib::options::KeySettings) -> bool {
    let h = crate::malilib::hotkeys::Settings { allow_extra_keys: s.allow_extra_keys, order_sensitive: s.order_sensitive, ..Default::default() };
    crate::malilib::hotkeys::matches(keys, &KEYS.lock().unwrap().get_or_insert_with(Keys::default).pressed, &h)
}

/// Whether a screen was open at the end of the last tick.
pub static SCREEN_BEFORE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `getKeysDisplayString`.
pub fn display(keys: &str) -> String {
    keys.replace(',', " + ")
}

/// The player's account name, kept for work that has no game at hand.
pub static USER: Mutex<String> = Mutex::new(String::new());
