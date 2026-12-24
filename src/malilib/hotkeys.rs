//! `KeybindMulti`: multi-key keybinds with their settings, over MaLiLib's key names ("H,C",
//! "LEFT_SHIFT,1", "MOUSE_MIDDLE").

/// A Horizon input name (`key.keyboard.left.shift`) as MaLiLib's.
pub fn key_name(key: &str) -> String {
    if let Some(mouse) = key.strip_prefix("key.mouse.") {
        return java_name(&format!("MOUSE_{}", mouse.to_uppercase()));
    }
    let k = key.strip_prefix("key.keyboard.").unwrap_or(key);
    java_name(&k.replace("keypad.", "kp.").replace('.', "_").to_uppercase())
}

/// The name `KeyCodes` writes for a key: the game's own names and the older configs' differ.
pub fn java_name(name: &str) -> String {
    match name {
        "ENTER" => "RETURN",
        "EQUAL" => "EQUALS",
        "GRAVE_ACCENT" => "GRAVE",
        "LEFT_WIN" | "LEFT_SUPER" => "LEFT_GUI",
        "RIGHT_WIN" | "RIGHT_SUPER" => "RIGHT_GUI",
        "KP_ADD" => "KP_PLUS",
        "KP_SUBTRACT" => "KP_MINUS",
        "KP_EQUAL" => "KP_EQUALS",
        "BUTTON_1" => "MOUSE_LEFT",
        "BUTTON_2" => "MOUSE_RIGHT",
        "BUTTON_3" => "MOUSE_MIDDLE",
        "BUTTON_4" | "MOUSE_4" => "MOUSE_BACK",
        "BUTTON_5" | "MOUSE_5" => "MOUSE_FORWARD",
        "BUTTON_6" | "MOUSE_6" => "MOUSE_EXTRA_3",
        "BUTTON_7" | "MOUSE_7" => "MOUSE_EXTRA_4",
        "BUTTON_8" | "MOUSE_8" => "MOUSE_EXTRA_5",
        other => other,
    }
    .to_string()
}

/// `KeybindSettings` (the defaults are `KeybindSettings.DEFAULT`).
#[derive(Clone, Copy)]
pub struct Settings {
    pub ingame: bool,
    pub gui: bool,
    pub on_press: bool,
    pub on_release: bool,
    pub allow_extra_keys: bool,
    pub order_sensitive: bool,
    pub cancel: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { ingame: true, gui: false, on_press: true, on_release: false, allow_extra_keys: false, order_sensitive: true, cancel: true }
    }
}

pub fn parse_keys(keys: &str) -> Vec<String> {
    keys.split(',').map(str::trim).filter(|k| !k.is_empty()).map(java_name).collect()
}

/// `KeybindMulti.updateIsPressed`: whether the pressed keys, in press order, are this keybind.
pub fn matches(keys: &str, pressed: &[String], settings: &Settings) -> bool {
    let keys = parse_keys(keys);
    if keys.is_empty() || pressed.len() < keys.len() {
        return false;
    }
    if !settings.allow_extra_keys && pressed.len() != keys.len() {
        return false;
    }
    if settings.order_sensitive {
        let mut at = 0;
        for p in pressed {
            if keys.get(at) == Some(p) {
                at += 1;
            }
        }
        at == keys.len()
    } else {
        keys.iter().all(|k| pressed.contains(k))
    }
}
