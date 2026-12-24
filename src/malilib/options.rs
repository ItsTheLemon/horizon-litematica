//! The config types (`config/options/Config*.java`) as static descriptions over a `ConfigFile`.
use super::config::ConfigFile;
use super::json::Json;

/// `KeybindSettings`: activate_on 0 PRESS, 1 RELEASE, 2 BOTH; context 0 INGAME, 1 GUI, 2 ANY.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct KeySettings {
    pub context: u8,
    pub activate_on: u8,
    pub allow_extra_keys: bool,
    pub order_sensitive: bool,
    pub exclusive: bool,
    pub cancel: bool,
    pub allow_empty: bool,
}

pub const CONTEXTS: [&str; 3] = ["INGAME", "GUI", "ANY"];
pub const ACTIONS: [&str; 3] = ["PRESS", "RELEASE", "BOTH"];

impl KeySettings {
    /// `KeybindSettings.DEFAULT`.
    pub const DEFAULT: Self =
        Self { context: 0, activate_on: 0, allow_extra_keys: false, order_sensitive: true, exclusive: false, cancel: true, allow_empty: false };

    pub fn from_json(j: Option<&Json>, default: Self) -> Self {
        let Some(j) = j else { return default };
        let flag = |k: &str, d: bool| match j.get(k) {
            Some(Json::Bool(b)) => *b,
            _ => d,
        };
        let pick = |k: &str, names: [&str; 3]| match j.get(k) {
            Some(Json::Str(s)) => names.iter().position(|n| n.eq_ignore_ascii_case(s)).unwrap_or(0) as u8,
            _ => 0,
        };
        Self {
            context: pick("context", CONTEXTS),
            activate_on: pick("activate_on", ACTIONS),
            allow_extra_keys: flag("allow_extra_keys", false),
            order_sensitive: flag("order_sensitive", true),
            exclusive: flag("exclusive", false),
            cancel: flag("cancel", true),
            allow_empty: flag("allow_empty", false),
        }
    }

    pub fn to_json(self) -> Json {
        Json::Obj(vec![
            ("activate_on".into(), Json::Str(ACTIONS[self.activate_on as usize].into())),
            ("context".into(), Json::Str(CONTEXTS[self.context as usize].into())),
            ("allow_empty".into(), Json::Bool(self.allow_empty)),
            ("allow_extra_keys".into(), Json::Bool(self.allow_extra_keys)),
            ("order_sensitive".into(), Json::Bool(self.order_sensitive)),
            ("exclusive".into(), Json::Bool(self.exclusive)),
            ("cancel".into(), Json::Bool(self.cancel)),
        ])
    }
}

#[derive(Clone, Copy)]
pub enum Kind {
    Bool(bool),
    Int { def: i64, min: i64, max: i64, slider: bool },
    Double { def: f64, min: f64, max: f64 },
    Str(&'static str),
    Color(&'static str),
    StringList(&'static [&'static str]),
    /// `(stored string, shown name)`.
    Options { def: &'static str, values: &'static [(&'static str, &'static str)] },
    Hotkey { keys: &'static str, settings: KeySettings },
    /// A boolean with its own hotkey, stored in `section` and `hotkey_section`.
    Toggle { def: bool, keys: &'static str, settings: KeySettings },
    /// `ConfigBooleanHotkeyed`: `{"enabled": .., "hotkey": {..}}` under its own name.
    Nested { def: bool, keys: &'static str, settings: KeySettings },
}

pub struct Opt {
    /// The key in the file.
    pub name: &'static str,
    /// `getConfigGuiDisplayName`.
    pub display: &'static str,
    pub comment: &'static str,
    /// The name in toggle messages.
    pub pretty: &'static str,
    pub section: &'static str,
    pub hotkey_section: &'static str,
    pub kind: Kind,
}

impl Opt {
    fn hotkey_parts(&self) -> Option<(&'static str, &'static str, KeySettings)> {
        match self.kind {
            Kind::Hotkey { keys, settings } => Some((self.section, keys, settings)),
            Kind::Toggle { keys, settings, .. } => Some((self.hotkey_section, keys, settings)),
            Kind::Nested { keys, settings, .. } => Some((self.section, keys, settings)),
            _ => None,
        }
    }

    /// The structure hotkeys are stored as "Toggle <name>".
    fn hotkey_name(&self) -> std::borrow::Cow<'static, str> {
        if self.hotkey_section == "StructureHotkeys" { format!("Toggle {}", self.name).into() } else { self.name.into() }
    }

    /// A `Nested` option whose key `readHotkeyToggleOptions` also keeps in its own section
    /// (Tweakeroo's `DisableHotkeys`), which is read over the nested one.
    fn mirrored(&self) -> bool {
        matches!(self.kind, Kind::Nested { .. }) && !self.hotkey_section.is_empty()
    }

    fn hotkey_json<'a>(&self, c: &'a ConfigFile, section: &str) -> Option<&'a Json> {
        if self.mirrored()
            && let Some(v) = c.get(self.hotkey_section, self.name)
        {
            return Some(v);
        }
        let v = c.get(section, &self.hotkey_name())?;
        if let Kind::Nested { .. } = self.kind { v.get("hotkey") } else { Some(v) }
    }

    fn set_nested(&self, c: &mut ConfigFile, key: &str, value: Json) {
        let mut o = c.get(self.section, self.name).cloned().unwrap_or(Json::Obj(vec![
            ("enabled".into(), Json::Bool(self.bool(c))),
            ("hotkey".into(), Json::Obj(vec![("keys".into(), Json::Str(self.keys(c).into()))])),
        ]));
        o.set(key, value);
        c.set(self.section, self.name, o);
    }

    pub fn has_hotkey(&self) -> bool {
        self.hotkey_parts().is_some()
    }

    pub fn keys<'a>(&self, c: &'a ConfigFile) -> &'a str {
        let Some((section, def, _)) = self.hotkey_parts() else { return "" };
        match self.hotkey_json(c, section).and_then(|v| v.get("keys")) {
            Some(Json::Str(s)) => s,
            _ => def,
        }
    }

    pub fn default_settings(&self) -> KeySettings {
        self.hotkey_parts().map_or(KeySettings::DEFAULT, |p| p.2)
    }

    pub fn settings(&self, c: &ConfigFile) -> KeySettings {
        let Some((section, _, def)) = self.hotkey_parts() else { return KeySettings::DEFAULT };
        KeySettings::from_json(self.hotkey_json(c, section).and_then(|v| v.get("settings")), def)
    }

    /// `KeybindMulti.getAsJsonElement`: the settings only when they differ from the default.
    pub fn set_hotkey(&self, c: &mut ConfigFile, keys: &str, settings: KeySettings) {
        let Some((section, _, def)) = self.hotkey_parts() else { return };
        let mut o = vec![("keys".to_string(), Json::Str(keys.to_string()))];
        if settings != def {
            o.push(("settings".to_string(), settings.to_json()));
        }
        if let Kind::Nested { .. } = self.kind {
            if self.mirrored() {
                c.set(self.hotkey_section, self.name, Json::Obj(o.clone()));
            }
            self.set_nested(c, "hotkey", Json::Obj(o));
        } else {
            // A hotkey with its own on/off switch (TweakerMore's) keeps it in the same object.
            if let Some(on) = c.get(section, &self.hotkey_name()).and_then(|v| v.get("enabled")) {
                o.push(("enabled".to_string(), on.clone()));
            }
            c.set(section, &self.hotkey_name(), Json::Obj(o));
        }
    }

    pub fn bool(&self, c: &ConfigFile) -> bool {
        match self.kind {
            Kind::Bool(def) | Kind::Toggle { def, .. } => c.bool(self.section, self.name, def),
            Kind::Nested { def, .. } => match c.get(self.section, self.name).and_then(|v| v.get("enabled")) {
                Some(Json::Bool(b)) => *b,
                _ => def,
            },
            _ => false,
        }
    }

    pub fn int(&self, c: &ConfigFile) -> i64 {
        match self.kind {
            Kind::Int { def, min, max, .. } => c.int(self.section, self.name, def).clamp(min, max),
            _ => 0,
        }
    }

    pub fn double(&self, c: &ConfigFile) -> f64 {
        match self.kind {
            Kind::Double { def, min, max } => c.double(self.section, self.name, def).clamp(min, max),
            _ => 0.0,
        }
    }

    pub fn string<'a>(&self, c: &'a ConfigFile) -> &'a str {
        match self.kind {
            Kind::Str(def) | Kind::Color(def) | Kind::Options { def, .. } => c.string(self.section, self.name, def),
            _ => "",
        }
    }

    pub fn color(&self, c: &ConfigFile) -> u32 {
        match self.kind {
            Kind::Color(def) => c.color(self.section, self.name, u32::from_str_radix(&def[1..], 16).unwrap_or(0)),
            _ => 0,
        }
    }

    pub fn list(&self, c: &ConfigFile) -> Vec<String> {
        let Kind::StringList(def) = self.kind else { return Vec::new() };
        match c.get(self.section, self.name) {
            Some(Json::Arr(a)) => a.iter().filter_map(|v| if let Json::Str(s) = v { Some(s.clone()) } else { None }).collect(),
            _ => def.iter().map(|s| s.to_string()).collect(),
        }
    }

    pub fn set_list(&self, c: &mut ConfigFile, list: &[String]) {
        c.set(self.section, self.name, Json::Arr(list.iter().cloned().map(Json::Str).collect()));
    }

    /// The text field's content (`IStringRepresentable.getStringValue`).
    pub fn text(&self, c: &ConfigFile) -> String {
        match self.kind {
            Kind::Int { .. } => self.int(c).to_string(),
            Kind::Double { .. } => java_double(self.double(c)),
            _ => self.string(c).to_string(),
        }
    }

    /// `setValueFromString`; text that does not parse is dropped.
    pub fn set_text(&self, c: &mut ConfigFile, text: &str) {
        if text == self.text(c) {
            return;
        }
        match self.kind {
            Kind::Int { min, max, .. } => {
                if let Ok(v) = text.trim().parse::<i64>() {
                    c.set(self.section, self.name, Json::Num(v.clamp(min, max).to_string()));
                }
            }
            Kind::Double { min, max, .. } => {
                if let Ok(v) = text.trim().parse::<f64>() {
                    c.set(self.section, self.name, Json::Num(java_double(v.clamp(min, max))));
                }
            }
            Kind::Str(_) => c.set(self.section, self.name, Json::Str(text.to_string())),
            // `setOptionListValue` / `setBooleanValue` by name (a hotkey's).
            Kind::Options { values, .. } => {
                if let Some(v) = values.iter().find(|v| v.0.eq_ignore_ascii_case(text.trim())) {
                    c.set(self.section, self.name, Json::Str(v.0.to_string()));
                }
            }
            Kind::Bool(_) | Kind::Toggle { .. } | Kind::Nested { .. } => {
                if let Ok(v) = text.trim().parse::<bool>() {
                    self.set_bool(c, v);
                }
            }
            Kind::Color(_) => {
                let hex = text.trim().trim_start_matches('#').trim_start_matches("0x");
                if let Ok(v) = u32::from_str_radix(hex, 16) {
                    let v = if hex.len() <= 6 { 0xff00_0000 | v } else { v };
                    self.set_color(c, v);
                }
            }
            _ => {}
        }
    }

    pub fn set_color(&self, c: &mut ConfigFile, argb: u32) {
        c.set(self.section, self.name, Json::Str(format!("#{argb:08X}")));
    }

    pub fn set_bool(&self, c: &mut ConfigFile, value: bool) {
        if let Kind::Nested { .. } = self.kind {
            self.set_nested(c, "enabled", Json::Bool(value));
        } else {
            c.set(self.section, self.name, Json::Bool(value));
        }
    }

    pub fn cycle(&self, c: &mut ConfigFile, forward: bool) {
        let Kind::Options { values, .. } = self.kind else { return };
        let now = self.string(c);
        let i = values.iter().position(|v| v.0.eq_ignore_ascii_case(now)).unwrap_or(0);
        let next = (i + if forward { 1 } else { values.len() - 1 }) % values.len();
        c.set(self.section, self.name, Json::Str(values[next].0.to_string()));
    }

    /// `isModified` of the value (a hotkey's is `keys_modified`).
    pub fn modified(&self, c: &ConfigFile) -> bool {
        match self.kind {
            Kind::Bool(def) | Kind::Toggle { def, .. } | Kind::Nested { def, .. } => self.bool(c) != def,
            Kind::Int { def, .. } => self.int(c) != def,
            Kind::Double { def, .. } => self.double(c) != def,
            Kind::Str(def) | Kind::Options { def, .. } => self.string(c) != def,
            Kind::Color(def) => !self.string(c).eq_ignore_ascii_case(def),
            Kind::StringList(def) => self.list(c) != def,
            Kind::Hotkey { .. } => self.keys_modified(c),
        }
    }

    pub fn keys_modified(&self, c: &ConfigFile) -> bool {
        self.hotkey_parts().is_some_and(|p| self.keys(c) != p.1 || self.settings(c) != p.2)
    }

    pub fn reset(&self, c: &mut ConfigFile) {
        match self.kind {
            Kind::Bool(def) | Kind::Toggle { def, .. } | Kind::Nested { def, .. } => self.set_bool(c, def),
            Kind::Int { def, .. } => c.set(self.section, self.name, Json::Num(def.to_string())),
            Kind::Double { def, .. } => c.set(self.section, self.name, Json::Num(java_double(def))),
            Kind::Str(def) | Kind::Color(def) | Kind::Options { def, .. } => c.set(self.section, self.name, Json::Str(def.to_string())),
            Kind::StringList(def) => self.set_list(c, &def.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
            Kind::Hotkey { .. } => {}
        }
        if let Some((_, keys, settings)) = self.hotkey_parts() {
            self.set_hotkey(c, keys, settings);
        }
    }
}

/// `Double.toString` for the magnitudes a config holds.
pub fn java_double(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') { s } else { format!("{s}.0") }
}

/// The MaLiLib name of the key Controls calls `label` ("Left Shift" is `LEFT_SHIFT`).
pub fn label_key(label: &str) -> String {
    match label {
        "Left Button" => "MOUSE_LEFT".into(),
        "Right Button" => "MOUSE_RIGHT".into(),
        "Middle Button" => "MOUSE_MIDDLE".into(),
        _ => super::hotkeys::java_name(&label.replace("Keypad ", "KP ").replace(' ', "_").to_uppercase()),
    }
}

/// MaLiLib's "cancel further processing", for `key_mapping_pre`: whether pressing the key
/// Controls calls `label`, with `pressed` already down, sets off a press-activated keybind that
/// cancels. `options` are those that have a callback. A release-activated keybind cancels only
/// its release, which the game cannot be denied.
pub fn cancels<'a>(options: impl Iterator<Item = &'a Opt>, c: &ConfigFile, pressed: &[String], label: &str, screen_open: bool) -> bool {
    let key = label_key(label);
    let mut now = pressed.to_vec();
    if !now.contains(&key) {
        now.push(key);
    }
    let mut options = options;
    options.any(|o| {
        let s = o.settings(c);
        let settings = super::hotkeys::Settings { allow_extra_keys: s.allow_extra_keys, order_sensitive: s.order_sensitive, ..Default::default() };
        s.cancel && s.activate_on != 1 && (s.context == 2 || (s.context == 1) == screen_open) && super::hotkeys::matches(o.keys(c), &now, &settings)
    })
}

/// Whether pressing `label` in the world completes a keybind that cancels, however it activates:
/// for keys Horizon itself acts on (its emote wheel on B), which MaLiLib never had to share.
pub fn takes<'a>(mut options: impl Iterator<Item = &'a Opt>, c: &ConfigFile, pressed: &[String], label: &str) -> bool {
    let key = label_key(label);
    let mut now = pressed.to_vec();
    if !now.contains(&key) {
        now.push(key);
    }
    options.any(|o| {
        let s = o.settings(c);
        let settings = super::hotkeys::Settings { allow_extra_keys: s.allow_extra_keys, order_sensitive: s.order_sensitive, ..Default::default() };
        s.cancel && s.context != 1 && super::hotkeys::matches(o.keys(c), &now, &settings)
    })
}

/// `KeybindMulti`'s key state (`InputEventHandler`): feed it every key and mouse button.
#[derive(Default)]
pub struct Keys {
    /// Held keys, in press order.
    pub pressed: Vec<String>,
    /// Keybinds that act on release, armed by their press.
    armed: Vec<&'static Opt>,
}

impl Keys {
    /// A key (`hotkeys::key_name`) going down or up. Returns the keybinds of `options` that go
    /// off now. `screen_open` is whether a screen was open before this key.
    pub fn input(&mut self, c: &ConfigFile, options: impl Iterator<Item = &'static Opt>, name: String, down: bool, screen_open: bool) -> Vec<&'static Opt> {
        let mut fired = Vec::new();
        if down {
            if self.pressed.contains(&name) {
                return fired;
            }
            self.pressed.push(name);
            for o in options {
                let s = o.settings(c);
                let allowed = s.context == 2 || (s.context == 1) == screen_open;
                let settings = super::hotkeys::Settings { allow_extra_keys: s.allow_extra_keys, order_sensitive: s.order_sensitive, ..Default::default() };
                if allowed && super::hotkeys::matches(o.keys(c), &self.pressed, &settings) {
                    if s.activate_on != 0 && !self.armed.iter().any(|a| a.name == o.name) {
                        self.armed.push(o);
                    }
                    if s.activate_on != 1 {
                        fired.push(o);
                    }
                }
            }
            // `exclusive`: another keybind going off in the meantime drops it.
            if !fired.is_empty() {
                self.armed.retain(|a| !a.settings(c).exclusive || fired.iter().any(|n| n.name == a.name));
            }
        } else {
            fired = self.armed.iter().copied().filter(|o| super::hotkeys::parse_keys(o.keys(c)).contains(&name)).collect();
            self.armed.retain(|a| !fired.iter().any(|r| r.name == a.name));
            self.pressed.retain(|p| *p != name);
        }
        fired
    }

    /// Whether every key of `keys` is held (`isKeybindHeld`), or `keys` is empty.
    pub fn held(&self, keys: &str) -> bool {
        super::hotkeys::parse_keys(keys).iter().all(|k| self.pressed.contains(k))
    }
}
