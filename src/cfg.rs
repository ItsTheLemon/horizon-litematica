//! `Configs`: `config/litematica.json` and `malilib.json`, readable from anywhere.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use crate::malilib::config::ConfigFile;
use crate::malilib::options::Opt;

static CONFIG: Mutex<Option<ConfigFile>> = Mutex::new(None);
static MALILIB: Mutex<Option<ConfigFile>> = Mutex::new(None);

pub struct Guard(MutexGuard<'static, Option<ConfigFile>>);

impl std::ops::Deref for Guard {
    type Target = ConfigFile;
    fn deref(&self) -> &ConfigFile {
        self.0.as_ref().unwrap()
    }
}
impl std::ops::DerefMut for Guard {
    fn deref_mut(&mut self) -> &mut ConfigFile {
        self.0.as_mut().unwrap()
    }
}

/// The file itself. Not to be held over a call that reads an option through [`Get`].
pub fn lock() -> Guard {
    let mut g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(ConfigFile::load("config/litematica.json"));
    }
    Guard(g)
}

pub fn malilib() -> Guard {
    let mut g = MALILIB.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(ConfigFile::load("config/malilib.json"));
    }
    Guard(g)
}

pub fn save() {
    lock().save_if_dirty();
}

/// `Configs.Generic.X.getBooleanValue()` and the others.
pub trait Get {
    fn on(&self) -> bool;
    fn i(&self) -> i32;
    fn d(&self) -> f64;
    fn s(&self) -> String;
    fn argb(&self) -> u32;
    fn strings(&self) -> Vec<String>;
    fn put_on(&self, v: bool);
    fn put(&self, v: &str);
    fn held(&self) -> bool;
}

impl Get for Opt {
    fn on(&self) -> bool {
        self.bool(&lock())
    }
    fn i(&self) -> i32 {
        self.int(&lock()) as i32
    }
    fn d(&self) -> f64 {
        self.double(&lock())
    }
    fn s(&self) -> String {
        self.string(&lock()).to_string()
    }
    fn argb(&self) -> u32 {
        self.color(&lock())
    }
    fn strings(&self) -> Vec<String> {
        self.list(&lock())
    }
    fn put_on(&self, v: bool) {
        let mut c = lock();
        self.set_bool(&mut c, v);
        c.save_if_dirty();
    }
    fn put(&self, v: &str) {
        let mut c = lock();
        self.set_text(&mut c, v);
        c.save_if_dirty();
    }
    /// `getKeybind().isKeybindHeld()`.
    fn held(&self) -> bool {
        let c = lock();
        let (keys, s) = (self.keys(&c).to_string(), self.settings(&c));
        drop(c);
        if keys.is_empty() { s.allow_empty } else { crate::input::held_with(&keys, &s) }
    }
}

/// `getConfigDirectory().resolve(MOD_ID)`.
pub fn config_dir() -> PathBuf {
    PathBuf::from("config/litematica")
}
/// `DataManager.getSchematicsBaseDirectory`.
pub fn schematics_dir() -> PathBuf {
    use crate::options::generic as g;
    let default = PathBuf::from("schematics");
    let dir = if g::CUSTOM_SCHEMATIC_BASE_DIRECTORY_ENABLED.on() {
        let s = g::CUSTOM_SCHEMATIC_BASE_DIRECTORY.s();
        if s.is_empty() { default } else { PathBuf::from(s) }
    } else {
        default
    };
    let _ = std::fs::create_dir_all(&dir);
    dir
}
