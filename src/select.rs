//! `AreaSelection`, `AreaSelectionSimple` and `SelectionManager`.
use std::path::{Path, PathBuf};

use crate::cfg::Get;
use crate::jmap::JMap;
use crate::malilib::json::Json;
use crate::msg::{self, Kind};
use crate::options::{generic as g, info_overlays as io, visuals as v};
use crate::pos::{self, Corner, Dir, P, SelBox};
use crate::schematic::{absolute, safe_file_name};

#[derive(Clone, Debug)]
pub struct Area {
    pub boxes: JMap<SelBox>,
    pub name: String,
    pub origin_selected: bool,
    pub explicit_origin: Option<P>,
    pub current: Option<String>,
    /// `AreaSelectionSimple`: always one box, none can be added or removed.
    pub simple: bool,
}

impl Area {
    pub fn new() -> Self {
        Self { boxes: JMap::new(), name: "Unnamed".into(), origin_selected: false, explicit_origin: None, current: None, simple: false }
    }
    /// The box a simple selection starts with, at 0, 0, 0, before anyone has set a corner. The original draws it
    /// from the first start on, in the air of a flat world; here it stays hidden until it is used.
    pub fn untouched(&self) -> bool {
        self.simple
            && self.explicit_origin.is_none()
            && self.boxes.iter().all(|(_, b)| b.corner == Corner::None && [b.pos1, b.pos2] == [Some([0; 3]); 2])
    }
    pub fn new_simple(default_box: bool) -> Self {
        let mut a = Self { simple: true, ..Self::new() };
        if default_box {
            a.default_box();
        }
        a
    }
    /// `AreaSelection.fromPlacement`.
    pub fn from_placement(p: &crate::placement::Placement) -> Self {
        let mut a = Self::new();
        a.explicit_origin = Some(p.origin);
        a.name = p.name.clone();
        for (n, b) in p.boxes(crate::placement::Req::Placement) {
            a.boxes.insert(n, b);
        }
        a
    }
    fn default_box(&mut self) {
        if self.boxes.len() != 1 {
            self.boxes.clear();
            let n = self.name.clone();
            self.boxes.insert(n.clone(), SelBox::new([0; 3], [0; 3], &n));
            self.current = Some(n);
        } else if self.selected_box().is_none() {
            self.current = self.boxes.keys().next().cloned();
        }
    }
    fn dirty(&mut self) {
        if !v::ENABLE_AREA_SELECTION_RENDERING.on() {
            crate::status::start_override_delay();
        }
    }
    pub fn select(&mut self, name: Option<&str>) -> bool {
        if self.simple {
            return false;
        }
        if name.is_none_or(|n| self.boxes.contains_key(n)) {
            self.current = name.map(str::to_string);
            return true;
        }
        false
    }
    pub fn effective_origin(&self) -> P {
        self.explicit_origin.unwrap_or_else(|| pos::enclosing(self.boxes.values()).map_or([0; 3], |p| p.0))
    }
    pub fn set_origin(&mut self, o: Option<P>) {
        self.explicit_origin = o;
        if o.is_none() {
            self.origin_selected = false;
        }
    }
    pub fn selected_box(&self) -> Option<&SelBox> {
        self.boxes.get(self.current.as_deref()?)
    }
    pub fn selected_box_mut(&mut self) -> Option<&mut SelBox> {
        self.boxes.get_mut(self.current.as_deref()?)
    }
    pub fn corner(&mut self, c: Corner) {
        if let Some(b) = self.selected_box_mut() {
            b.corner = c;
        }
    }
    /// `createNewSubRegionBox`: the name it got.
    pub fn create_box(&mut self, at: P, name_in: &str) -> Option<String> {
        if self.simple {
            return None;
        }
        self.corner(Corner::None);
        self.origin_selected = false;
        let mut name = name_in.to_string();
        let mut i = 1;
        while self.boxes.contains_key(&name) {
            name = format!("{name_in} {i}");
            i += 1;
        }
        let mut b = SelBox::new(at, at, &name);
        b.corner = Corner::One;
        self.current = Some(name.clone());
        self.boxes.insert(name.clone(), b);
        self.dirty();
        Some(name)
    }
    pub fn add_box(&mut self, b: SelBox, replace: bool) -> bool {
        if self.simple || (!replace && self.boxes.contains_key(&b.name)) {
            return false;
        }
        self.boxes.insert(b.name.clone(), b);
        self.dirty();
        true
    }
    pub fn remove_box(&mut self, name: &str) -> bool {
        if self.simple {
            return false;
        }
        let ok = self.boxes.remove(name).is_some();
        self.dirty();
        if ok && self.current.as_deref() == Some(name) {
            self.current = None;
        }
        ok
    }
    pub fn remove_all_boxes(&mut self) {
        if !self.simple {
            self.boxes.clear();
            self.dirty();
        }
    }
    pub fn remove_selected_box(&mut self) -> bool {
        if self.simple {
            return false;
        }
        let ok = self.current.take().is_some_and(|n| self.boxes.remove(&n).is_some());
        self.dirty();
        ok
    }
    pub fn rename_box(&mut self, old: &str, new: &str, feedback: bool) -> bool {
        if !self.boxes.contains_key(old) {
            return false;
        }
        if self.boxes.contains_key(new) {
            if feedback {
                msg::error(tr!("litematica.error.area_editor.rename_sub_region.exists", new));
            }
            return false;
        }
        let mut b = self.boxes.remove(old).unwrap();
        b.name = new.into();
        self.boxes.insert(new.into(), b);
        if self.current.as_deref() == Some(old) {
            self.current = Some(new.into());
        }
        true
    }
    pub fn move_entire(&mut self, new_origin: P, print: bool) {
        let old = self.effective_origin();
        let d = pos::sub(new_origin, old);
        for b in self.boxes.values_mut() {
            b.pos1 = b.pos1.map(|p| pos::add(p, d));
            b.pos2 = b.pos2.map(|p| pos::add(p, d));
        }
        self.dirty();
        if self.explicit_origin.is_some() {
            self.set_origin(Some(new_origin));
        }
        if print {
            msg::gui_or_bar(Kind::Success, tr!("litematica.message.moved_selection", pos::text(old), pos::text(new_origin)));
        }
    }
    pub fn move_element(&mut self, d: Dir, n: i32) {
        if self.origin_selected {
            if let Some(o) = self.explicit_origin {
                self.set_origin(Some(pos::step(o, d, n)));
            }
        } else if let Some(b) = self.selected_box_mut() {
            if b.corner != Corner::Two {
                b.pos1 = b.pos1.map(|p| pos::step(p, d, n));
            }
            if b.corner != Corner::One {
                b.pos2 = b.pos2.map(|p| pos::step(p, d, n));
            }
            self.dirty();
        }
    }
    pub fn set_corner_pos(&mut self, c: Corner, p: P) {
        if let Some(b) = self.selected_box_mut() {
            b.set(c, p);
            self.dirty();
        }
    }
    /// `setSubRegionCornerPos`.
    pub fn set_box_corner(&mut self, name: &str, c: Corner, p: P) {
        if let Some(b) = self.boxes.get_mut(name) {
            b.set(c, p);
            self.dirty();
        }
    }
    /// `setCoordinate(box, corner, type, value)`; without a box and corner it is the origin's.
    pub fn set_coordinate(&mut self, name: Option<&str>, c: Corner, axis: usize, value: i32) {
        match name.and_then(|n| self.boxes.get_mut(n)) {
            Some(b) if c != Corner::None => {
                if let Some(mut p) = b.get(c) {
                    p[axis] = value;
                    b.set(c, p);
                    self.dirty();
                }
            }
            _ => {
                if let Some(mut o) = self.explicit_origin {
                    o[axis] = value;
                    self.set_origin(Some(o));
                }
            }
        }
    }
    pub fn from_json(o: &Json) -> Self {
        let mut a = Self::new();
        for e in o.arr("boxes").into_iter().flatten() {
            if let Some(b) = SelBox::from_json(e) {
                a.boxes.insert(b.name.clone(), b);
            }
        }
        if let Some(n) = o.str("name") {
            a.name = n.into();
        }
        a.current = o.str("current").map(str::to_string);
        a.explicit_origin = pos::json_pos(o.get("origin"));
        a
    }
    pub fn simple_from_json(o: &Json) -> Self {
        let mut a = Self::new_simple(false);
        if let Some(b) = o.arr("boxes").and_then(|b| b.first()).and_then(SelBox::from_json) {
            a.current = Some(b.name.clone());
            a.boxes.insert(b.name.clone(), b);
        }
        if let Some(n) = o.str("name") {
            a.name = n.into();
        }
        a.explicit_origin = pos::json_pos(o.get("origin"));
        a.default_box();
        a
    }
    pub fn to_json(&self) -> Json {
        let mut o = Json::Obj(vec![]);
        let arr: Vec<_> = self.boxes.values().filter_map(|b| b.to_json()).collect();
        o.set("name", Json::t(&self.name));
        if !arr.is_empty() {
            if let Some(c) = &self.current {
                o.set("current", Json::t(c));
            }
            o.set("boxes", Json::Arr(arr));
        }
        if let Some(p) = self.explicit_origin {
            o.set("origin", pos::pos_json(p));
        }
        o
    }
    /// `renameSubRegionBoxIfSingle`.
    pub fn rename_single(&mut self, new: &str) {
        if self.boxes.len() == 1 && self.boxes.values().next().unwrap().name == self.name {
            let old = self.name.clone();
            self.rename_box(&old, new, false);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Normal,
    Simple,
}
impl Mode {
    pub fn from_name(n: &str) -> Self {
        if n.eq_ignore_ascii_case("simple") { Mode::Simple } else { Mode::Normal }
    }
    pub fn name(self) -> &'static str {
        if self == Mode::Normal { "NORMAL" } else { "SIMPLE" }
    }
    pub fn display(self) -> String {
        if self == Mode::Normal { tr!("litematica.gui.label.area_selection.mode.normal") } else { tr!("litematica.gui.label.area_selection.mode.simple") }
    }
    pub fn other(self) -> Self {
        if self == Mode::Normal { Mode::Simple } else { Mode::Normal }
    }
}

pub struct Grabbed {
    pub box_name: String,
    pub corner: Corner,
    pub original: SelBox,
    pub at: [f64; 3],
    pub distance: f64,
}

pub struct SelectionManager {
    pub areas: JMap<Area>,
    pub read_only: JMap<Area>,
    pub current: Option<String>,
    pub grabbed: Option<Grabbed>,
    pub mode: Mode,
    pub mode_dirty: bool,
    pub simple: Area,
    pub project: Option<crate::projects::Project>,
}

impl Default for SelectionManager {
    fn default() -> Self {
        Self {
            areas: JMap::new(),
            read_only: JMap::new(),
            current: None,
            grabbed: None,
            mode: Mode::from_name(&io::DEFAULT_SELECTION_MODE.s()),
            mode_dirty: true,
            simple: Area::new_simple(true),
            project: None,
        }
    }
}

pub fn load_area(p: &Path) -> Option<Area> {
    Some(Area::from_json(&Json::read(p)?))
}

impl SelectionManager {
    /// `checkSelectionModeConfig`.
    pub fn check_mode(&mut self) {
        if self.mode_dirty {
            self.mode = Mode::from_name(&io::DEFAULT_SELECTION_MODE.s());
            self.mode_dirty = false;
        }
    }
    pub fn current_id(&self) -> Option<&str> {
        if self.mode == Mode::Normal { self.current.as_deref() } else { None }
    }
    pub fn normal(&self) -> Option<&Area> {
        self.areas.get(self.current.as_deref()?)
    }
    /// `getSelectionMode`.
    pub fn mode(&self) -> Mode {
        self.project.as_ref().filter(|_| crate::projects::is_open()).map_or(self.mode, |p| p.mode)
    }
    pub fn switch_mode(&mut self) {
        match &mut self.project {
            Some(p) if crate::projects::is_open() => p.switch_mode(),
            _ => self.mode = self.mode.other(),
        }
    }
    /// `getCurrentSelection`.
    pub fn area(&self) -> Option<&Area> {
        if let Some(p) = self.project.as_ref().filter(|_| crate::projects::is_open()) {
            return Some(p.area());
        }
        if self.mode == Mode::Simple { Some(&self.simple) } else { self.normal() }
    }
    pub fn area_mut(&mut self) -> Option<&mut Area> {
        if crate::projects::is_open()
            && let Some(p) = &mut self.project
        {
            return Some(p.area_mut());
        }
        if self.mode == Mode::Simple { Some(&mut self.simple) } else { self.areas.get_mut(self.current.as_deref()?) }
    }
    pub fn load(&mut self, id: &str) -> Option<&mut Area> {
        if !self.areas.contains_key(id) {
            self.areas.insert(id.into(), load_area(Path::new(id))?);
        }
        self.areas.get_mut(id)
    }
    pub fn load_read_only(&mut self, id: &str) -> Option<&Area> {
        if self.areas.contains_key(id) {
            return self.areas.get(id);
        }
        if !self.read_only.contains_key(id) {
            self.read_only.insert(id.into(), load_area(Path::new(id))?);
        }
        self.read_only.get(id)
    }
    pub fn remove(&mut self, id: &str) -> bool {
        if self.areas.remove(id).is_none() {
            return false;
        }
        let p = Path::new(id);
        if p.is_file() {
            let _ = std::fs::remove_file(p);
        }
        true
    }
    pub fn rename(&mut self, dir: &Path, id: &str, new: &str, copy: bool) -> bool {
        let file = Path::new(id);
        if !file.is_file() {
            return false;
        }
        let safe = safe_file_name(new);
        if safe.is_empty() {
            msg::error(tr!("litematica.error.area_selection.rename.invalid_safe_file_name", safe));
            return false;
        }
        let new_file = dir.join(format!("{safe}.json"));
        if new_file.exists() || (!copy && std::fs::rename(file, &new_file).is_err()) {
            msg::error(tr!("litematica.error.area_selection.rename.already_exists", format!("{safe}.json")));
            return false;
        }
        let new_id = absolute(&new_file);
        let area = if copy {
            if std::fs::copy(file, &new_file).is_err() {
                msg::error(tr!("litematica.error.area_selection.copy_failed"));
                return false;
            }
            self.load(&new_id).map(|a| a.clone())
        } else {
            self.areas.remove(id)
        };
        let Some(mut area) = area else { return false };
        area.rename_single(new);
        area.name = new.into();
        self.areas.insert(new_id.clone(), area);
        if self.current.as_deref() == Some(id) {
            self.current = Some(new_id);
        }
        true
    }
    pub fn set_current(&mut self, id: Option<&str>) {
        self.current = id.map(str::to_string);
        if let Some(id) = id {
            self.load(id);
        }
    }
    pub fn create(&mut self, dir: &Path, name_in: &str, at: P) -> String {
        let mut name = name_in.to_string();
        let make = |name: &str| {
            let safe = safe_file_name(name);
            let file = dir.join(format!("{safe}.json"));
            (safe.is_empty(), absolute(&file), file)
        };
        let (mut empty, mut id, mut file) = make(&name);
        let mut i = 1;
        while i < 1000 && (empty || self.areas.contains_key(&id) || file.exists()) {
            name = format!("{name_in} {i}");
            (empty, id, file) = make(&name);
            i += 1;
        }
        let mut a = Area::new();
        a.name = name.clone();
        a.create_box(at, &name);
        a.to_json().save(&file);
        self.areas.insert(id.clone(), a);
        self.current = Some(id.clone());
        id
    }
    pub fn create_from_placement(&mut self, dir: &Path, pl: &crate::placement::Placement, name: &str) -> bool {
        let safe = safe_file_name(name);
        if safe.is_empty() {
            msg::error(tr!("litematica.error.area_selection.rename.invalid_safe_file_name", safe));
            return false;
        }
        let file = dir.join(format!("{safe}.json"));
        let id = absolute(&file);
        if self.load_read_only(&id).is_some() {
            msg::error(tr!("litematica.error.area_selection.create_failed", safe));
            return false;
        }
        let mut a = Area::from_placement(pl);
        a.rename_single(name);
        a.name = name.into();
        a.to_json().save(&file);
        self.areas.insert(id.clone(), a);
        self.current = Some(id);
        true
    }
    pub fn clear(&mut self) {
        self.grabbed = None;
        self.current = None;
        self.areas.clear();
        self.read_only.clear();
    }
    pub fn load_json(&mut self, o: &Json) {
        self.clear();
        if let Some(id) = o.str("current") {
            if let Some(a) = load_area(Path::new(id)) {
                self.areas.insert(id.into(), a);
                self.current = Some(id.into());
            }
        }
        match o.str("mode") {
            Some(m) => {
                self.mode = Mode::from_name(m);
                self.mode_dirty = false;
            }
            None => self.mode = Mode::from_name(&io::DEFAULT_SELECTION_MODE.s()),
        }
    }
    pub fn to_json(&mut self) -> Json {
        let mut o = Json::Obj(vec![]);
        o.set("mode", Json::t(self.mode.name()));
        for (id, a) in &self.areas {
            a.to_json().save(Path::new(id));
        }
        let current = self.current.as_deref().and_then(|c| self.areas.remove(c));
        self.areas.clear();
        self.read_only.clear();
        if let Some(a) = current {
            let id = self.current.clone().unwrap();
            o.set("current", Json::t(&id));
            self.areas.insert(id, a);
        }
        o
    }
}

/// `DataManager.getAreaSelectionsBaseDirectory`.
pub fn base_dir(world: Option<&str>) -> PathBuf {
    let c = PathBuf::from("config/litematica");
    let d = match world {
        Some(w) if g::AREAS_PER_WORLD.on() => c.join("area_selections_per_world").join(w).join("area_selections"),
        _ => c.join("area_selections"),
    };
    let _ = std::fs::create_dir_all(&d);
    d
}
