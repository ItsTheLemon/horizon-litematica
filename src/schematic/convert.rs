//! `SchematicConversionMaps`, `SchematicConverter`, `SchematicConversionFixers`, `WallStateFixer`
//! and the vanilla datafixer calls.
use std::collections::HashMap;
use std::sync::OnceLock;

use mod_api::{ClientHost, DataKind, HostBlockStates, StateCollision};

use super::container::Container;
use crate::cfg::Get;
use crate::nbt::{Compound, Tag};
use crate::options::generic;
use crate::st::{self, AIR, St};

pub const DATA_VERSION: i32 = 5141;
pub const DATA_VERSION_1_13_2: i32 = 1631;

pub type Tiles = HashMap<[i32; 3], Compound>;

/// `DataFixerMode.getEffectiveSchema(version) != null`.
pub fn fixer_on(version: i32) -> bool {
    let limit = match generic::DATAFIXER_MODE.s().as_str() {
        "below_1215" => 4325,
        "below_1205" => 3837,
        "below_120X" => 3463,
        "below_119X" => 3105,
        "below_117X" => 2724,
        "below_116X" => 2566,
        "below_113X" => 1519,
        "below_112X" => 1139,
        "never" => return false,
        _ => return true,
    };
    version < limit
}

struct Flattening {
    /// 1.12 `id << 4 | meta` to the 1.13 state.
    by_id: Vec<Option<Compound>>,
    names: HashMap<String, i32>,
}

fn state_nbt(name: &str, props: &str) -> Compound {
    let mut c = Compound::new();
    c.put_str("Name", name);
    let mut p = Compound::new();
    for (k, v) in props.split(';').filter_map(|kv| kv.split_once('=')) {
        p.put_str(k, v);
    }
    if !p.is_empty() {
        c.put("Properties", Tag::Compound(p));
    }
    c
}

fn flattening() -> &'static Flattening {
    static F: OnceLock<Flattening> = OnceLock::new();
    F.get_or_init(|| {
        let mut f = Flattening { by_id: vec![None; 65536], names: HashMap::new() };
        for line in include!("../flattening.rs").lines() {
            let v: Vec<&str> = line.split('\t').collect();
            let Some(id) = v.first().and_then(|s| s.parse::<usize>().ok()) else { continue };
            // `addOverrides`
            let name = match id {
                1648 => "minecraft:melon",
                2304 | 2305 | 2312 | 2313 => "minecraft:skeleton_skull",
                2306..=2309 | 2314..=2317 => "minecraft:skeleton_wall_skull",
                3664..=3669 => "minecraft:shulker_box",
                _ => v[1],
            };
            f.by_id[id].get_or_insert_with(|| state_nbt(name, v.get(2).unwrap_or(&"")));
            if let Some(old) = v.get(3).filter(|s| !s.is_empty()) {
                f.names.entry(old.to_string()).or_insert(id as i32 & 0xfff0);
            }
        }
        for (i, wood) in ["oak", "spruce", "birch", "jungle"].iter().enumerate() {
            f.by_id[(17 << 4 | 12) + i] = Some(state_nbt(&format!("minecraft:{wood}_wood"), "axis=y"));
        }
        for (i, wood) in ["acacia", "dark_oak"].iter().enumerate() {
            f.by_id[(162 << 4 | 12) + i] = Some(state_nbt(&format!("minecraft:{wood}_wood"), "axis=y"));
        }
        f
    })
}

/// `get_1_13_2_StateForIdMeta`.
pub fn state_for_id_meta(host: &dyn ClientHost, id: i32) -> Option<St> {
    let tag = flattening().by_id.get(id as usize)?.as_ref()?;
    Some(St::from_nbt(&fix(host, DataKind::BlockState, tag, 1519).unwrap_or_else(|| tag.clone())))
}

pub fn old_name_to_shifted_id(name: &str) -> i32 {
    flattening().names.get(name).copied().unwrap_or(-1)
}

/// The vanilla datafixer from `version` to the game's.
pub fn fix(host: &dyn ClientHost, kind: DataKind, nbt: &Compound, version: i32) -> Option<Compound> {
    if version >= DATA_VERSION {
        return Some(nbt.clone());
    }
    host.data_fix(kind, nbt.to_game(), version, DATA_VERSION).ok().map(|c| Compound::from_game(&c))
}

/// `updateBlockStates` (with the 1.12 table under it for older data).
pub fn update_state(host: &dyn ClientHost, nbt: &Compound, version: i32) -> Compound {
    fix(host, DataKind::BlockState, nbt, version).unwrap_or_else(|| {
        log::warn!("updateBlockStates: failed to update Block State [{}], preserving original state (data may become lost)", nbt.str_or("Name", "?"));
        nbt.clone()
    })
}

/// `updateBlockEntity`; empty for a removed one (1.12 beds).
pub fn update_block_entity(host: &dyn ClientHost, nbt: &Compound, version: i32) -> Compound {
    if nbt.str_or("id", "") == "minecraft:bed" {
        return Compound::new();
    }
    fix(host, DataKind::BlockEntity, nbt, version).unwrap_or_else(|| {
        log::warn!("updateBlockEntity: failed to update Block Entity [{}], preserving original state (data may become lost)", nbt.str_or("id", "?"));
        nbt.clone()
    })
}

pub fn update_entity(host: &dyn ClientHost, nbt: &Compound, version: i32) -> Compound {
    fix(host, DataKind::Entity, nbt, version).unwrap_or_else(|| {
        log::warn!("updateEntity: failed to update Entity [{}], preserving original state (data may become lost)", nbt.str_or("id", "?"));
        nbt.clone()
    })
}

/// `checkForIdTag`: block entities saved without an id.
pub fn check_id(mut t: Compound) -> Compound {
    if t.has("id", 8) {
        return t;
    }
    if t.has("Id", 8) {
        let id = t.str_or("Id", "").to_string();
        t.put_str("id", id);
        return t;
    }
    let a = |k: &str| t.any(k);
    let id = if a("Bees") || a("bees") {
        "beehive"
    } else if a("TransferCooldown") && a("Items") {
        "hopper"
    } else if a("SkullOwner") {
        "skull"
    } else if a("Patterns") || a("patterns") {
        "banner"
    } else if a("Sherds") || a("sherds") {
        "decorated_pot"
    } else if a("last_interacted_slot") && a("Items") {
        "chiseled_bookshelf"
    } else if a("CookTime") && a("Items") {
        "furnace"
    } else if a("RecordItem") {
        "jukebox"
    } else if a("Book") || a("book") {
        "lectern"
    } else if a("front_text") {
        "sign"
    } else if a("BrewTime") || a("Fuel") {
        "brewing_stand"
    } else if (a("LootTable") && a("LootTableSeed")) || a("hit_direction") || a("item") {
        "suspicious_sand"
    } else if a("SpawnData") || a("SpawnPotentials") {
        "spawner"
    } else if a("normal_config") {
        "trial_spawner"
    } else if a("shared_data") {
        "vault"
    } else if a("pool") && a("final_state") && a("placement_priority") {
        "jigsaw"
    } else if a("author") && a("metadata") && a("showboundingbox") {
        "structure_block"
    } else if a("ExactTeleport") && a("Age") {
        "end_gateway"
    } else if a("Items") {
        "chest"
    } else if a("last_vibration_frequency") || a("listener") {
        "sculk_sensor"
    } else if a("warning_level") {
        "sculk_shrieker"
    } else if a("OutputSignal") {
        "comparator"
    } else if a("facing") || a("extending") {
        "piston"
    } else if a("Text1") || a("Text2") || a("Text3") || a("Text4") {
        "sign"
    } else if a("x") && a("y") && a("z") {
        "piston"
    } else {
        ""
    };
    if !id.is_empty() {
        t.put_str("id", format!("minecraft:{id}"));
    }
    if t.has_list("Items", 10) {
        let items = fix_items(t.list("Items"));
        t.put("Items", items);
    }
    t
}

pub fn fix_items(items: &[Tag]) -> Tag {
    let out = items
        .iter()
        .map(|t| {
            let mut e = t.as_compound().cloned().unwrap_or_default();
            let new = match e.str_or("id", "") {
                "minecraft:pale_oak_boat" | "minecraft:poplar_boat" => "minecraft:oak_boat",
                "minecraft:pale_oak_chest_boat" | "minecraft:poplar_chest_boat" => "minecraft:oak_chest_boat",
                _ => "",
            };
            if !new.is_empty() {
                e.put_str("id", new);
            }
            if let Some(Tag::Compound(tag)) = e.get_mut("tag")
                && let Some(Tag::Compound(be)) = tag.get_mut("BlockEntityTag")
                && be.has_list("Items", 10)
            {
                let nested = fix_items(be.list("Items"));
                be.put("Items", nested);
            }
            Tag::Compound(e)
        })
        .collect();
    Tag::List(10, out)
}

/// `BlockUtils.getBlockStateFromString`: a sponge palette key.
pub fn state_from_string(host: &dyn ClientHost, key: &str, version: i32) -> Option<St> {
    let (name, props) = match key.split_once('[') {
        Some((n, p)) => (n, p.strip_suffix(']').unwrap_or("")),
        None => (key, ""),
    };
    // Only the name goes through the fixer, as in the Java.
    let mut c = Compound::new();
    c.put_str("Name", name);
    let fixed = if version < DATA_VERSION { update_state(host, &c, version.max(1519)) } else { c };
    let mut s = st::block(st::saved_name(&fixed))?;
    for (k, v) in props.split(',').filter_map(|p| p.split_once('=')) {
        s = s.with(k, v);
    }
    Some(s)
}

// ---- post-processing fixers ----

pub const DIRS: [([i32; 3], &str); 6] =
    [([0, -1, 0], "down"), ([0, 1, 0], "up"), ([0, 0, -1], "north"), ([0, 0, 1], "south"), ([-1, 0, 0], "west"), ([1, 0, 0], "east")];
const HORIZONTAL: [usize; 4] = [2, 3, 4, 5];

fn dir(name: &str) -> usize {
    DIRS.iter().position(|d| d.1 == name).unwrap_or(2)
}
fn opposite(d: usize) -> usize {
    d ^ 1
}
fn clockwise(d: usize) -> usize {
    [0, 1, 5, 4, 2, 3][d]
}
fn off(p: [i32; 3], d: usize) -> [i32; 3] {
    let o = DIRS[d].0;
    [p[0] + o[0], p[1] + o[1], p[2] + o[2]]
}

/// Shapes and tags of states, asked from the host once each.
pub struct Shapes<'a> {
    pub host: &'a dyn ClientHost,
    boxes: HashMap<St, Vec<[f64; 6]>>,
}

impl<'a> Shapes<'a> {
    pub fn new(host: &'a dyn ClientHost) -> Self {
        Self { host, boxes: HashMap::new() }
    }
    fn collision(&mut self, s: St) -> &[[f64; 6]] {
        let host = self.host;
        self.boxes.entry(s).or_insert_with(|| match host.block_states().collision(s.game()) {
            Some(StateCollision::Fixed(b) | StateCollision::Contextual(b)) => b,
            _ => Vec::new(),
        })
    }
    fn tag(&self, s: St, tag: &str) -> bool {
        self.host.block_in_tag(s.key(), tag).unwrap_or(false)
    }
    /// Whether the boxes touching face `d` cover `[u0, v0, u1, v1]` of it.
    fn covers(&mut self, s: St, d: usize, area: [f64; 4]) -> bool {
        let (axis, high) = ([1, 1, 2, 2, 0, 0][d], d & 1 == 1);
        let (u, v) = [(1, 2), (0, 2), (0, 1)][axis];
        let rects: Vec<[f64; 4]> = self
            .collision(s)
            .iter()
            .filter(|b| if high { b[axis + 3] >= 0.9999 } else { b[axis] <= 0.0001 })
            .map(|b| [b[u], b[v], b[u + 3], b[v + 3]])
            .collect();
        let steps = |a: f64, b: f64| ((a * 16.0).round() as i32)..((b * 16.0).round() as i32);
        steps(area[0], area[2]).all(|i| {
            steps(area[1], area[3]).all(|j| {
                let (x, y) = ((f64::from(i) + 0.5) / 16.0, (f64::from(j) + 0.5) / 16.0);
                rects.iter().any(|r| r[0] <= x && x <= r[2] && r[1] <= y && y <= r[3])
            })
        })
    }
    /// `isFaceSturdy` (leaves have no support shape).
    pub fn sturdy(&mut self, s: St, d: usize) -> bool {
        !s.id().ends_with("_leaves") && self.covers(s, d, [0.0, 0.0, 1.0, 1.0])
    }
    /// `isCollisionShapeFullBlock` of a block whose shape never changes.
    pub fn full(&mut self, s: St) -> bool {
        matches!(self.host.block_states().collision(s.game()), Some(StateCollision::Fixed(_))) && self.collision(s) == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
    }
    /// `Block.isExceptionForConnection`.
    fn connection_exception(&self, s: St) -> bool {
        s.id().ends_with("_leaves")
            || matches!(s.id(), "barrier" | "carved_pumpkin" | "jack_o_lantern" | "melon" | "pumpkin")
            || self.tag(s, "minecraft:shulker_boxes")
    }
    fn conductor(&self, s: St) -> bool {
        self.host.block_states().is_redstone_conductor(s.game()).unwrap_or(false)
    }
}

fn is_wall(s: St) -> bool {
    s.id().ends_with("_wall")
}
fn is_pane(s: St) -> bool {
    s.id() == "iron_bars" || s.id().ends_with("glass_pane") || s.id().ends_with("copper_bars")
}
fn is_gate(s: St) -> bool {
    s.id().ends_with("_fence_gate")
}
fn is_fence(s: St) -> bool {
    s.id().ends_with("_fence")
}
pub fn is_door(s: St) -> bool {
    s.id().ends_with("_door")
}
fn is_stairs(s: St) -> bool {
    s.id().ends_with("_stairs")
}
fn is_double_plant(s: St) -> bool {
    matches!(s.id(), "sunflower" | "lilac" | "rose_bush" | "peony" | "tall_grass" | "large_fern" | "pitcher_plant")
}
/// `FenceGateBlock.connectsToDirection`: the gate's axis is across `side`.
fn gate_connects(s: St, side: usize) -> bool {
    dir(s.get("facing").unwrap_or("north")) / 2 != side / 2
}

type Read<'a> = &'a dyn Fn([i32; 3]) -> St;

const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red",
    "black",
];

#[derive(Clone, Copy, PartialEq)]
enum Fixer {
    WireAdjacency,
    WireCross,
    Wall,
    Banner,
    Sign,
    Schematica,
}

fn banner(s: St, tag: Option<&mut Compound>) -> St {
    let Some(base) = tag.filter(|t| t.has("Base", 3)).map(|t| t.int_or("Base", 0)) else { return s };
    let color = COLORS[if (0..16).contains(&base) { base as usize } else { 0 }];
    let kind = if s.id().ends_with("wall_banner") { "wall_banner" } else { "banner" };
    st::block(&format!("{color}_{kind}")).map_or(s, |n| n.copy_props(s))
}

fn sign(tag: Option<&mut Compound>) {
    let Some(t) = tag else { return };
    if !["Text1", "Text2", "Text3", "Text4"].iter().any(|k| t.has(k, 8)) {
        return;
    }
    let line = |k: &str| {
        let s = t.str_or(k, "");
        crate::malilib::json::Json::parse(s).map_or_else(|| Tag::str(s), |j| json_text(&j))
    };
    let messages = ["Text1", "Text2", "Text3", "Text4"].map(line).to_vec();
    let mut front = Compound::new();
    // A list of one kind, as `ComponentSerialization` writes plain and styled lines mixed.
    let mixed = messages.iter().any(|m| m.id() != 8);
    let messages = messages
        .into_iter()
        .map(|m| match m {
            Tag::String(s) if mixed => {
                let mut c = Compound::new();
                c.put_str("text", s);
                Tag::Compound(c)
            }
            m => m,
        })
        .collect();
    front.put("messages", Tag::list(messages));
    front.put_str("color", if t.str_or("Color", "").is_empty() { "black" } else { t.str_or("Color", "") });
    front.put_bool("has_glowing_text", t.bool_or("GlowingText", false));
    t.put("front_text", Tag::Compound(front));
    for k in ["Color", "GlowingText", "Text1", "Text2", "Text3", "Text4"] {
        t.remove(k);
    }
}

fn json_text(j: &crate::malilib::json::Json) -> Tag {
    use crate::malilib::json::Json as J;
    match j {
        J::Str(s) => Tag::str(s.clone()),
        J::Obj(o) => {
            let mut c = Compound::new();
            for (k, v) in o {
                let t = match v {
                    J::Bool(b) => Tag::Byte((*b).into()),
                    J::Num(n) => n.parse().map(Tag::Int).unwrap_or(Tag::Double(n.parse().unwrap_or(0.0))),
                    J::Null => continue,
                    v => json_text(v),
                };
                c.put(k, t);
            }
            match c.0.as_slice() {
                [(k, Tag::String(s))] if k == "text" => Tag::str(s.clone()),
                _ => Tag::Compound(c),
            }
        }
        J::Arr(a) => {
            let parts: Vec<Tag> = a
                .iter()
                .map(|v| match json_text(v) {
                    Tag::Compound(c) => Tag::Compound(c),
                    Tag::String(s) => {
                        let mut c = Compound::new();
                        c.put_str("text", s);
                        Tag::Compound(c)
                    }
                    t => t,
                })
                .collect();
            Tag::list(parts)
        }
        _ => Tag::str(""),
    }
}

/// `RedStoneWireBlock.shouldConnectTo(state, direction)`.
fn wire_connects(s: St, d: Option<usize>) -> bool {
    let id = s.id();
    if id == "redstone_wire" {
        return true;
    }
    let facing = s.get("facing").map(dir);
    if id == "repeater" {
        return d.is_some() && (facing == d || facing.map(opposite) == d);
    }
    if id == "observer" {
        return d.is_some() && facing == d;
    }
    d.is_some()
        && (id.ends_with("_button")
            || id.ends_with("_pressure_plate")
            || id.ends_with("lightning_rod")
            || matches!(
                id,
                "lever" | "redstone_torch" | "redstone_wall_torch" | "redstone_block" | "comparator" | "daylight_detector" | "detector_rail"
                    | "target" | "tripwire_hook" | "trapped_chest" | "lectern" | "sculk_sensor" | "calibrated_sculk_sensor" | "jukebox"
            ))
}

/// `RedStoneWireBlock.getConnectionState`.
fn wire(r: Read, sh: &mut Shapes, s: St, p: [i32; 3]) -> St {
    let side = |s: St, d: usize| s.get(DIRS[d].1).unwrap_or("none") != "none";
    let dot = |s: St| HORIZONTAL.iter().all(|&d| !side(s, d));
    let was_dot = dot(s);
    let mut out = HORIZONTAL.iter().fold(s.default_state(), |s, &d| s.with(DIRS[d].1, "none"));
    out = out.with("power", s.get("power").unwrap_or("0"));
    let open_above = !sh.conductor(r(off(p, 1)));
    for d in HORIZONTAL {
        let at = off(p, d);
        let n = r(at);
        let mut v = "";
        if open_above {
            let holds = n.id().ends_with("_trapdoor") || n.is("hopper") || sh.sturdy(n, 1);
            if holds && wire_connects(r(off(at, 1)), None) {
                v = if sh.sturdy(n, opposite(d)) { "up" } else { "side" };
            }
        }
        if v.is_empty() {
            let none = !wire_connects(n, Some(d)) && (sh.conductor(n) || !wire_connects(r(off(at, 0)), None));
            v = if none { "none" } else { "side" };
        }
        out = out.with(DIRS[d].1, v);
    }
    if was_dot && dot(out) {
        return out;
    }
    let (n, so, w, e) = (side(out, 2), side(out, 3), side(out, 4), side(out, 5));
    let (no_ns, no_ew) = (!n && !so, !e && !w);
    for (name, missing) in [("west", !w && no_ns), ("east", !e && no_ns), ("north", !n && no_ew), ("south", !so && no_ew)] {
        if missing {
            out = out.with(name, "side");
        }
    }
    out
}

fn wire_cross(s: St) -> St {
    if HORIZONTAL.iter().all(|&d| s.get(DIRS[d].1) == Some("none")) {
        HORIZONTAL.iter().fold(s, |s, &d| s.with(DIRS[d].1, "side"))
    } else {
        s
    }
}

fn wall(r: Read, sh: &mut Shapes, s: St, p: [i32; 3]) -> St {
    let above = r(off(p, 1));
    let mut out = s.default_state().with_flag("waterlogged", s.is_water());
    // The post's and the arms' tops, in x and z.
    let arms = [(2, [7.0, 0.0, 9.0, 9.0]), (5, [7.0, 7.0, 16.0, 9.0]), (3, [7.0, 7.0, 9.0, 16.0]), (4, [0.0, 7.0, 9.0, 9.0])];
    for (d, area) in arms {
        let n = r(off(p, d));
        let side = opposite(d);
        let connects = sh.tag(n, "minecraft:walls")
            || !sh.connection_exception(n) && sh.sturdy(n, side)
            || is_pane(n)
            || is_gate(n) && gate_connects(n, side);
        let v = if !connects {
            "none"
        } else if sh.covers(above, 0, area.map(|v| v / 16.0)) {
            "tall"
        } else {
            "low"
        };
        out = out.with(DIRS[d].1, v);
    }
    let up = if is_wall(above) && above.flag("up") {
        true
    } else {
        let v = |n: &str| out.get(n).unwrap_or("none");
        let (n, so, e, w) = (v("north"), v("south"), v("east"), v("west"));
        let none = |s: &str| s == "none";
        if none(n) && none(so) && none(w) && none(e) || none(n) != none(so) || none(w) != none(e) {
            true
        } else if n == "tall" && so == "tall" || e == "tall" && w == "tall" {
            false
        } else {
            sh.tag(above, "minecraft:wall_post_override") || sh.covers(above, 0, [7.0, 7.0, 9.0, 9.0].map(|v| v / 16.0))
        }
    };
    out.with_flag("up", up)
}

/// `StairBlock.getStairsShape`.
fn stairs(r: Read, s: St, p: [i32; 3]) -> St {
    let facing = dir(s.get("facing").unwrap_or("north"));
    let can_take = |face: usize| {
        let n = r(off(p, face));
        !is_stairs(n) || n.get("facing") != s.get("facing") || n.get("half") != s.get("half")
    };
    let shape = || {
        let n = r(off(p, facing));
        if is_stairs(n) && n.get("half") == s.get("half") {
            let nf = dir(n.get("facing").unwrap_or("north"));
            if nf / 2 != facing / 2 && can_take(opposite(nf)) {
                return if nf == opposite(clockwise(facing)) { "outer_left" } else { "outer_right" };
            }
        }
        let n = r(off(p, opposite(facing)));
        if is_stairs(n) && n.get("half") == s.get("half") {
            let nf = dir(n.get("facing").unwrap_or("north"));
            if nf / 2 != facing / 2 && can_take(nf) {
                return if nf == opposite(clockwise(facing)) { "inner_left" } else { "inner_right" };
            }
        }
        "straight"
    };
    s.with("shape", shape())
}

fn schematica(r: Read, sh: &mut Shapes, s: St, p: [i32; 3], tag: Option<&mut Compound>) -> St {
    let id = s.id();
    if id == "chorus_plant" {
        return DIRS.iter().enumerate().fold(s, |s, (d, (_, name))| {
            let n = r(off(p, d));
            s.with_flag(name, n.same_block(s) || n.is("chorus_flower") || d == 0 && sh.tag(n, "minecraft:supports_chorus_plant"))
        });
    }
    if is_door(s) {
        let upper = s.get("half") == Some("upper");
        let other = r(off(p, if upper { 0 } else { 1 }));
        if !other.same_block(s) {
            return s;
        }
        let take = if upper { ["facing", "open"] } else { ["hinge", "powered"] };
        return take.iter().fold(s, |s, k| s.with(k, other.get(k).unwrap_or("")));
    }
    if is_fence(s) {
        return HORIZONTAL.iter().fold(s, |s, &d| {
            let n = r(off(p, d));
            let same = is_fence(n) && sh.tag(n, "minecraft:wooden_fences") == sh.tag(s, "minecraft:wooden_fences");
            let c = !sh.connection_exception(n) && sh.sturdy(n, opposite(d)) || same || is_gate(n) && gate_connects(n, opposite(d));
            s.with_flag(DIRS[d].1, c)
        });
    }
    if is_gate(s) {
        let x = matches!(s.get("facing"), Some("east" | "west"));
        let sides = if x { [2, 3] } else { [4, 5] };
        return s.with_flag("in_wall", sides.iter().any(|&d| sh.tag(r(off(p, d)), "minecraft:walls")));
    }
    if matches!(id, "fire" | "soul_fire") {
        let below = r(off(p, 0));
        if sh.tag(below, "minecraft:soul_fire_base_blocks") {
            return st::block("soul_fire").unwrap_or(s);
        }
        return st::block("fire").unwrap_or(s);
    }
    if matches!(id, "grass_block" | "mycelium" | "podzol") {
        let up = r(off(p, 1));
        return s.with_flag("snowy", up.is("snow_block") || up.is("snow"));
    }
    if is_pane(s) {
        return HORIZONTAL.iter().fold(s, |s, &d| {
            let n = r(off(p, d));
            let c = !sh.connection_exception(n) && sh.sturdy(n, opposite(d)) || is_pane(n) || sh.tag(n, "minecraft:walls");
            s.with_flag(DIRS[d].1, c)
        });
    }
    if id == "repeater" {
        let facing = dir(s.get("facing").unwrap_or("north"));
        let powered = [clockwise(facing), opposite(clockwise(facing))].iter().any(|&d| {
            let n = r(off(p, d));
            // `getDirectSignal` of a diode towards us.
            matches!(n.id(), "repeater" | "comparator") && n.flag("powered") && n.get("facing").map(dir) == Some(d)
        });
        return s.with_flag("locked", powered);
    }
    if is_double_plant(s) {
        let below = r(off(p, 0));
        if s.get("half") == Some("upper") && is_double_plant(below) {
            return below.with("half", "upper");
        }
        return s;
    }
    if is_stairs(s) {
        return stairs(r, s, p);
    }
    if id == "tripwire" {
        return HORIZONTAL.iter().fold(s, |s, &d| {
            let n = r(off(p, d));
            s.with_flag(DIRS[d].1, n.is("tripwire") || n.is("tripwire_hook") && n.get("facing").map(dir) == Some(opposite(d)))
        });
    }
    if id == "vine" {
        let up = r(off(p, 1));
        return s.with_flag("up", sh.sturdy(up, 0));
    }
    let Some(tag) = tag else { return s };
    if id.ends_with("_bed") {
        let c = tag.int_or("color", -1);
        return match COLORS.get(c as usize) {
            Some(color) if tag.has("color", 3) => st::block(&format!("{color}_bed")).map_or(s, |n| n.copy_props(s)),
            _ => s,
        };
    }
    if id == "flower_pot" || id.starts_with("potted_") {
        if !tag.has("Item", 8) || !tag.has("Data", 3) {
            return s;
        }
        let meta = tag.int_or("Data", 0) as usize;
        let pick = |list: &[&'static str]| list.get(meta).copied().unwrap_or("");
        let plant = match tag.str_or("Item", "") {
            "minecraft:sapling" => pick(&["oak_sapling", "spruce_sapling", "birch_sapling", "jungle_sapling", "acacia_sapling", "dark_oak_sapling"]),
            "minecraft:tallgrass" => pick(&["dead_bush", "", "fern"]),
            "minecraft:red_flower" => pick(&[
                "poppy", "blue_orchid", "allium", "azure_bluet", "red_tulip", "orange_tulip", "white_tulip", "pink_tulip", "oxeye_daisy",
            ]),
            "minecraft:yellow_flower" => "dandelion",
            "minecraft:brown_mushroom" => "brown_mushroom",
            "minecraft:red_mushroom" => "red_mushroom",
            "minecraft:deadbush" => "dead_bush",
            "minecraft:cactus" => "cactus",
            _ => "",
        };
        return if plant.is_empty() { s } else { st::block(&format!("potted_{plant}")).unwrap_or(s) };
    }
    if id == "note_block" {
        let instrument = crate::blocks::instrument(r(off(p, 0)));
        return s
            .with_flag("powered", tag.bool_or("powered", false))
            .with("note", &tag.int_or("note", 0).clamp(0, 24).to_string())
            .with("instrument", instrument);
    }
    if (id.ends_with("_skull") || id.ends_with("_head")) && tag.has("SkullType", 1) {
        let kind = ["skeleton", "wither_skeleton", "zombie", "player", "creeper", "dragon"][tag.int_or("SkullType", 0).clamp(0, 5) as usize];
        let end = if kind.ends_with("skeleton") { "skull" } else { "head" };
        if id.contains("_wall_") {
            return st::block(&format!("{kind}_wall_{end}")).map_or(s, |n| n.with("facing", s.get("facing").unwrap_or("north")));
        }
        let n = st::block(&format!("{kind}_{end}")).unwrap_or(s);
        return n.with("rotation", &tag.int_or("Rot", 0).clamp(0, 15).to_string());
    }
    s
}

fn fixer_for(s: St, source: i32, is_schematica: bool) -> Option<Fixer> {
    let id = s.id();
    if s.is_air() {
        return None;
    }
    let banner = id.ends_with("_banner");
    let sign = id.ends_with("_sign") && !id.ends_with("hanging_sign");
    if is_schematica {
        return Some(match id {
            "redstone_wire" => Fixer::WireAdjacency,
            _ if is_wall(s) => Fixer::Wall,
            _ if banner => Fixer::Banner,
            _ if sign => Fixer::Sign,
            _ => Fixer::Schematica,
        });
    }
    if id == "redstone_wire" {
        return if source < 1451 {
            Some(Fixer::WireAdjacency)
        } else if source < 2555 {
            Some(Fixer::WireCross)
        } else {
            None
        };
    }
    if source < 2504 && is_wall(s) {
        return Some(Fixer::Wall);
    }
    // `BannerBlock` and `StandingSignBlock`, not the wall kinds.
    if id.contains("_wall_") {
        return None;
    }
    if source < 1451 && banner {
        return Some(Fixer::Banner);
    }
    if source < 1451 && sign { Some(Fixer::Sign) } else { None }
}

/// `SchematicConverter.postProcessBlocks`.
pub fn post_process(host: &dyn ClientHost, c: &mut Container, tiles: &mut Tiles, source: i32, is_schematica: bool) {
    let needed: Vec<Option<Fixer>> = c.palette.iter().map(|&s| fixer_for(s, source, is_schematica)).collect();
    if needed.iter().all(Option::is_none) {
        return;
    }
    let filter: HashMap<St, Fixer> = c.palette.iter().zip(&needed).filter_map(|(&s, f)| Some((s, (*f)?))).collect();
    let mut sh = Shapes::new(host);
    for y in 0..c.size[1] {
        for z in 0..c.size[2] {
            for x in 0..c.size[0] {
                let s = c.get(x, y, z);
                let Some(&f) = filter.get(&s) else { continue };
                let p = [x, y, z];
                let read = |p: [i32; 3]| c.get_or_air(p);
                let new = match f {
                    Fixer::WireAdjacency => wire_cross(wire(&read, &mut sh, s, p)),
                    Fixer::WireCross => wire_cross(s),
                    Fixer::Wall => wall(&read, &mut sh, s, p),
                    Fixer::Banner => banner(s, tiles.get_mut(&p)),
                    Fixer::Sign => {
                        sign(tiles.get_mut(&p));
                        s
                    }
                    Fixer::Schematica => schematica(&read, &mut sh, s, p, tiles.get_mut(&p)),
                };
                if new != s {
                    c.set(x, y, z, new);
                }
            }
        }
    }
}

/// `SchematicConverter.getConvertedStatesForBlock`.
pub fn states_for_block(host: &dyn ClientHost, id: i32, name: &str, out: &mut [St]) -> bool {
    let old = old_name_to_shifted_id(name);
    if old < 0 {
        crate::msg::error(format!("Failed to convert block with old name '{name}'"));
        return false;
    }
    let mut any = false;
    for meta in 0..16 {
        if let Some(s) = state_for_id_meta(host, old | meta) {
            out[(id << 4 | meta) as usize] = s;
            any = true;
        }
    }
    any
}

/// `getVanillaBlockPalette`.
pub fn vanilla_palette(host: &dyn ClientHost, out: &mut [St]) {
    for (i, o) in out.iter_mut().enumerate() {
        *o = state_for_id_meta(host, i as i32).unwrap_or(AIR);
    }
}
