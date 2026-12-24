//! `SubRegionPlacement` and `SchematicPlacement`.
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::cfg::Get;
use crate::jmap::JMap;
use crate::malilib::json::Json;
use crate::options::visuals as v;
use crate::pos::{self, Bb, C, P, SelBox};
use crate::schematic::{SchRef, absolute};
use crate::st::{Mirror, Rotation};

/// `SubRegionPlacement.RequiredEnabled`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Req {
    Any,
    Placement,
    Rendering,
}

#[derive(Clone, Debug)]
pub struct Sub {
    pub name: String,
    pub default_pos: P,
    pub pos: P,
    pub rotation: Rotation,
    pub mirror: Mirror,
    pub enabled: bool,
    pub rendering: bool,
    pub ignore_entities: bool,
    pub lock_mask: i32,
}

impl Sub {
    pub fn new(pos: P, name: &str) -> Self {
        Self {
            name: name.into(),
            default_pos: pos,
            pos,
            rotation: Rotation::None,
            mirror: Mirror::None,
            enabled: true,
            rendering: true,
            ignore_entities: false,
            lock_mask: 0,
        }
    }
    pub fn matches(&self, r: Req) -> bool {
        match r {
            Req::Any => true,
            Req::Placement => self.enabled,
            Req::Rendering => self.enabled && self.rendering && v::ENABLE_RENDERING.on(),
        }
    }
    pub fn set_pos(&mut self, p: P) {
        self.pos = pos::locked(self.pos, p, self.lock_mask);
    }
    pub fn reset(&mut self) {
        self.pos = self.default_pos;
        self.rotation = Rotation::None;
        self.mirror = Mirror::None;
        self.enabled = true;
        self.ignore_entities = false;
    }
    pub fn modified(&self) -> bool {
        self.modified_from(self.default_pos)
    }
    pub fn modified_from(&self, original: P) -> bool {
        !self.enabled || self.ignore_entities || self.mirror != Mirror::None || self.rotation != Rotation::None || self.pos != original
    }
    fn to_json(&self) -> Json {
        let mut o = Json::Obj(vec![]);
        o.set("pos", pos::pos_json(self.pos));
        o.set("name", Json::t(&self.name));
        o.set("rotation", Json::t(self.rotation.name()));
        o.set("mirror", Json::t(self.mirror.name()));
        o.set("locked_coords", Json::n(self.lock_mask));
        o.set("enabled", Json::Bool(self.enabled));
        o.set("rendering_enabled", Json::Bool(self.rendering));
        o.set("ignore_entities", Json::Bool(self.ignore_entities));
        o
    }
    fn from_json(o: &Json) -> Option<Self> {
        let (name, rot, mir) = (o.str("name")?, o.str("rotation")?, o.str("mirror")?);
        let mut s = Sub::new(pos::json_pos(o.get("pos"))?, name);
        s.enabled = o.bool("enabled").unwrap_or(false);
        s.rendering = o.bool("rendering_enabled").unwrap_or(false);
        s.ignore_entities = o.bool("ignore_entities").unwrap_or(false);
        s.lock_mask = o.int("locked_coords").unwrap_or(0);
        match (Rotation::parse(rot), Mirror::parse(mir)) {
            (Some(r), Some(m)) => {
                s.rotation = r;
                s.mirror = m;
            }
            _ => log::warn!("Exception loading sub-region placement for region '{name}': Invalid rotation or mirror"),
        }
        Some(s)
    }
}

pub const KELLY_COLORS: [i32; 20] = [
    0xFFB300, 0x803E75, 0xFF6800, 0xA6BDD7, 0xC10020, 0xCEA262, 0x817066, 0x007D34, 0xF6768E, 0x00538A, 0xFF7A5C, 0x53377A, 0xFF8E00,
    0xB32851, 0xF4C800, 0x7F180D, 0x93AA00, 0x593315, 0xF13A13, 0x232C16,
];

struct Colors {
    used: Vec<i32>,
    next: usize,
}
static COLORS: Mutex<Colors> = Mutex::new(Colors { used: vec![], next: 0 });
static NEXT_ID: AtomicU32 = AtomicU32::new(1);

fn next_color() -> i32 {
    let mut c = COLORS.lock().unwrap();
    for _ in 0..KELLY_COLORS.len() {
        let color = KELLY_COLORS[c.next];
        c.next = (c.next + 1) % KELLY_COLORS.len();
        if !c.used.contains(&color) {
            return color;
        }
    }
    let color = KELLY_COLORS[c.next];
    c.next = (c.next + 1) % KELLY_COLORS.len();
    color
}

pub fn random_uuid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let r = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    let (a, b) = (r(), r());
    let (a, b) = (a & !0xF000 | 0x4000, b & !(3 << 62) | (2 << 62));
    format!("{:08x}-{:04x}-{:04x}-{:04x}-{:012x}", a >> 32, (a >> 16) & 0xFFFF, a & 0xFFFF, b >> 48, b & 0xFFFF_FFFF_FFFF)
}

#[derive(Clone)]
pub struct Placement {
    pub id: u32,
    pub uuid: String,
    pub schematic: SchRef,
    pub origin: P,
    pub name: String,
    pub rotation: Rotation,
    pub mirror: Mirror,
    /// `BlockInfoListType.RENDER_LAYERS`.
    pub verify_layers: bool,
    pub ignore_entities: bool,
    pub enabled: bool,
    pub render: bool,
    pub render_enclosing: bool,
    pub regions_modified: bool,
    pub locked: bool,
    pub save: bool,
    pub lock_mask: i32,
    pub color: i32,
    pub enclosing: Option<SelBox>,
    pub selected_sub: Option<String>,
    pub subs: JMap<Sub>,
    /// The material list's settings, written with the placement once it was opened.
    pub materials: Option<Json>,
    /// `shouldBeSaved(false)`: a project's own placement.
    pub unsaved: bool,
}

impl Placement {
    fn new(schematic: SchRef, origin: P, name: &str, enabled: bool, render: bool, uuid: Option<String>) -> Self {
        Self {
            id: NEXT_ID.fetch_add(1, Relaxed),
            uuid: uuid.unwrap_or_else(random_uuid),
            schematic,
            origin,
            name: name.into(),
            rotation: Rotation::None,
            mirror: Mirror::None,
            verify_layers: false,
            ignore_entities: false,
            enabled,
            render,
            render_enclosing: false,
            regions_modified: false,
            locked: false,
            save: true,
            lock_mask: 0,
            color: 0xFFFFFF,
            enclosing: None,
            selected_sub: None,
            subs: JMap::new(),
            materials: None,
            unsaved: false,
        }
    }
    /// `createFor`.
    pub fn create(schematic: &SchRef, origin: P, name: &str, enabled: bool, render: bool) -> Self {
        let mut p = Self::new(schematic.clone(), origin, name, enabled, render, None);
        p.set_color(next_color());
        p.reset_subs();
        p
    }
    /// `createTemporary`.
    pub fn temporary(schematic: &SchRef, origin: P) -> Self {
        let mut p = Self::new(schematic.clone(), origin, "?", true, true, None);
        p.reset_subs();
        p
    }
    pub fn set_color(&mut self, c: i32) {
        self.color = c;
        COLORS.lock().unwrap().used.push(c);
    }
    /// `onRemoved`.
    pub fn free_color(&self) {
        let mut c = COLORS.lock().unwrap();
        let color = self.color;
        c.used.retain(|u| *u != color);
        if c.used.is_empty() {
            c.next = 0;
        }
    }
    pub fn matches(&self, r: Req) -> bool {
        match r {
            Req::Any => true,
            Req::Placement => self.enabled,
            Req::Rendering => self.enabled && self.render && v::ENABLE_RENDERING.on(),
        }
    }
    pub fn selected_sub(&self) -> Option<&Sub> {
        self.subs.get(self.selected_sub.as_deref()?)
    }
    /// The schematic's file, whole path.
    pub fn file(&self) -> Option<std::path::PathBuf> {
        self.schematic.read().unwrap().file.clone()
    }
    /// The state a fresh placement's sub-regions have.
    pub fn reset_subs(&mut self) {
        let areas = self.schematic.read().unwrap().areas();
        self.subs.clear();
        self.regions_modified = false;
        for (n, p, _) in areas {
            self.subs.insert(n.clone(), Sub::new(p, &n));
        }
    }
    pub fn sub_box(&self, sub: &Sub, size: P) -> SelBox {
        let a = pos::add(pos::transform(sub.pos, self.mirror, self.rotation), self.origin);
        let e = pos::transform(pos::end_from_size(size), self.mirror, self.rotation);
        SelBox::new(a, pos::add(pos::transform(e, sub.mirror, sub.rotation), a), &sub.name)
    }
    /// `getSubRegionBoxes`.
    pub fn boxes(&self, r: Req) -> Vec<(String, SelBox)> {
        if !self.matches(r) {
            return vec![];
        }
        let s = self.schematic.read().unwrap();
        let mut out = Vec::with_capacity(self.subs.len());
        for (n, sub) in &self.subs {
            let Some(region) = s.regions.get(n) else {
                log::warn!("SchematicPlacement.getSubRegionBoxes(): Size for sub-region '{n}' not found in the schematic '{}'", s.meta.name);
                continue;
            };
            if sub.matches(r) {
                let mut b = self.sub_box(sub, region.size);
                b.name = n.clone();
                out.push((n.clone(), b));
            }
        }
        out
    }
    /// `getSubRegionBoxFor`.
    pub fn box_of(&self, name: &str, r: Req) -> Option<SelBox> {
        let sub = self.subs.get(name).filter(|s| s.matches(r))?;
        let size = self.schematic.read().unwrap().regions.get(name)?.size;
        let mut b = self.sub_box(sub, size);
        b.name = name.into();
        Some(b)
    }
    pub fn boxes_in_chunk(&self, c: C, r: Req) -> Vec<(String, Bb)> {
        self.boxes(r).into_iter().filter_map(|(n, b)| Some((n, b.bb()?.in_chunk(c)?))).collect()
    }
    /// `getTouchedChunks`.
    pub fn chunks(&self, r: Req) -> std::collections::HashSet<C> {
        self.boxes(r).iter().filter_map(|b| b.1.bb()).flat_map(|b| b.chunks()).collect()
    }
    pub fn check_modified(&mut self) {
        let areas = self.schematic.read().unwrap().areas();
        self.regions_modified =
            areas.len() != self.subs.len() || areas.iter().any(|(n, p, _)| self.subs.get(n).is_none_or(|s| s.modified_from(*p)));
    }
    pub fn update_enclosing(&mut self) {
        if self.render_enclosing {
            let boxes = self.boxes(Req::Any);
            if let Some((a, b)) = pos::enclosing(boxes.iter().map(|b| &b.1)) {
                self.enclosing = Some(SelBox::new(a, b, "Enclosing Box"));
            }
        }
    }
    pub fn to_json(&self) -> Option<Json> {
        if self.unsaved {
            return None;
        }
        let file = self.file()?;
        let mut o = Json::Obj(vec![]);
        o.set("schematic", Json::Str(absolute(&file)));
        o.set("name", Json::t(&self.name));
        o.set("origin", pos::pos_json(self.origin));
        o.set("rotation", Json::t(self.rotation.name()));
        o.set("mirror", Json::t(self.mirror.name()));
        o.set("ignore_entities", Json::Bool(self.ignore_entities));
        o.set("enabled", Json::Bool(self.enabled));
        o.set("enable_render", Json::Bool(self.render));
        o.set("render_enclosing_box", Json::Bool(self.render_enclosing));
        o.set("locked", Json::Bool(self.locked));
        o.set("locked_coords", Json::n(self.lock_mask));
        o.set("bb_color", Json::n(self.color));
        o.set("verifier_type", Json::t(if self.verify_layers { "render_layers" } else { "all" }));
        o.set("hash_code", Json::t(&self.uuid));
        if let Some(s) = &self.selected_sub {
            o.set("selected_region", Json::t(s));
        }
        if let Some(m) = &self.materials {
            o.set("material_list", m.clone());
        }
        if !self.subs.is_empty() {
            let list = self.subs.iter().map(|(n, s)| Json::Obj(vec![("name".into(), Json::t(n)), ("placement".into(), s.to_json())]));
            o.set("placements", Json::Arr(list.collect()));
        }
        Some(o)
    }
    /// `fromJson`; `load` is the `SchematicHolder`.
    pub fn from_json(o: &Json, load: &mut dyn FnMut(&std::path::Path) -> Option<SchRef>) -> Option<Self> {
        let (file, name, rot, mir) = (o.str("schematic")?, o.str("name")?, o.str("rotation")?, o.str("mirror")?);
        let (origin, subs) = (o.arr("origin")?, o.arr("placements")?);
        let Some(schematic) = load(std::path::Path::new(file)) else {
            log::warn!("Failed to load schematic '{file}'");
            return None;
        };
        if origin.len() != 3 {
            log::warn!("Failed to load schematic placement for '{file}', invalid origin position");
            return None;
        }
        let b = |k| o.bool(k).unwrap_or(false);
        let origin = pos::json_pos(o.get("origin"))?;
        let mut p = Self::new(schematic, origin, name, b("enabled"), b("enable_render"), o.str("hash_code").map(str::to_string));
        p.rotation = Rotation::parse(rot)?;
        p.mirror = Mirror::parse(mir)?;
        p.ignore_entities = b("ignore_entities");
        p.render_enclosing = b("render_enclosing_box");
        p.locked = b("locked");
        p.lock_mask = o.int("locked_coords").unwrap_or(0);
        p.set_color(o.int("bb_color").unwrap_or_else(next_color));
        p.materials = o.obj("material_list").cloned();
        p.verify_layers = o.str("verifier_type").is_some_and(|t| t.eq_ignore_ascii_case("render_layers"));
        p.selected_sub = o.str("selected_region").map(str::to_string);
        for e in subs {
            if let (Some(n), Some(s)) = (e.str("name"), e.obj("placement").and_then(Sub::from_json)) {
                p.subs.insert(n.into(), s);
            }
        }
        p.check_modified();
        p.update_enclosing();
        Some(p)
    }
}
