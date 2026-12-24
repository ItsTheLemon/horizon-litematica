//! A MaLiLib config file (`ConfigUtils.readConfigBase` / `writeConfigBase` over the kept tree).
//! Getters take the Java default for a missing option.
use super::json::Json;

pub struct ConfigFile {
    path: String,
    pub root: Json,
    dirty: bool,
}

impl ConfigFile {
    pub fn load(path: &str) -> Self {
        let root = std::fs::read_to_string(path).ok().and_then(|t| Json::parse(&t)).unwrap_or(Json::Obj(Vec::new()));
        Self { path: path.to_string(), root, dirty: false }
    }

    /// `configWriteMethod` temp_and_rename.
    pub fn save_if_dirty(&mut self) {
        if !self.dirty {
            return;
        }
        if let Some(dir) = std::path::Path::new(&self.path).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let temp = format!("{}.tmp", self.path);
        if std::fs::write(&temp, self.root.write()).is_ok() && std::fs::rename(&temp, &self.path).is_ok() {
            self.dirty = false;
        }
    }

    pub fn get(&self, category: &str, name: &str) -> Option<&Json> {
        self.root.get(category)?.get(name)
    }

    pub fn bool(&self, category: &str, name: &str, default: bool) -> bool {
        match self.get(category, name) {
            Some(Json::Bool(b)) => *b,
            // `ConfigBooleanHotkeyed`: the value beside its hotkey.
            Some(o) => match o.get("enabled") {
                Some(Json::Bool(b)) => *b,
                _ => default,
            },
            _ => default,
        }
    }

    pub fn int(&self, category: &str, name: &str, default: i64) -> i64 {
        match self.get(category, name) {
            Some(Json::Num(n)) => n.parse::<f64>().map(|v| v as i64).unwrap_or(default),
            _ => default,
        }
    }

    pub fn double(&self, category: &str, name: &str, default: f64) -> f64 {
        match self.get(category, name) {
            Some(Json::Num(n)) => n.parse().unwrap_or(default),
            _ => default,
        }
    }

    pub fn string<'a>(&'a self, category: &str, name: &str, default: &'a str) -> &'a str {
        match self.get(category, name) {
            Some(Json::Str(s)) => s,
            _ => default,
        }
    }

    /// `ConfigColor`: `#AARRGGBB` (`#RRGGBB` is opaque).
    pub fn color(&self, category: &str, name: &str, default: u32) -> u32 {
        let s = self.string(category, name, "");
        let hex = s.strip_prefix('#').or_else(|| s.strip_prefix("0x")).unwrap_or(s);
        match u32::from_str_radix(hex, 16) {
            Ok(v) if hex.len() <= 6 => 0xff00_0000 | v,
            Ok(v) => v,
            Err(_) => default,
        }
    }

    pub fn set(&mut self, category: &str, name: &str, value: Json) {
        self.root.child(category).set(name, value);
        self.dirty = true;
    }
}
