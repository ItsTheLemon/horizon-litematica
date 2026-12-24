//! `BlockState` as a number: the game's block table copied once, so that schematic code can ask
//! for names and properties, rotate and mirror without a host.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::collections::HashMap;
use std::sync::OnceLock;

use mod_api::{BlockKey, BlockState, ClientHost, HostBlockStates, StructureMirror, StructureRotation};

use crate::nbt::{Compound, Tag};

/// `first state of the block + local ordinal`; 0 is air.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Default)]
pub struct St(pub u32);

pub const AIR: St = St(0);

pub struct BlockInfo {
    pub key: BlockKey,
    /// `minecraft:stone`
    pub name: String,
    pub first: u32,
    pub count: u32,
    /// Sorted by name, the last one changing fastest.
    pub props: Vec<(String, Vec<String>)>,
    pub default: St,
}

#[derive(Clone, Copy, Default)]
struct Facts {
    air: bool,
    entity: bool,
    replaceable: bool,
    /// Fluid: 0 none, 1 water, 2 lava, 3 another; amount and source.
    fluid: u8,
    amount: u8,
    source: bool,
    light: u8,
    turned: [u32; 3],
    mirrored: [u32; 2],
}

pub struct Table {
    pub blocks: Vec<BlockInfo>,
    states: Vec<BlockState>,
    of: Vec<u32>,
    facts: Vec<Facts>,
    by_name: HashMap<String, u32>,
    by_key: HashMap<BlockKey, u32>,
}

static TABLE: OnceLock<Table> = OnceLock::new();

/// `fixRailRotation` and `fixStairsMirror`, as of this tick.
pub static FIX_RAILS: AtomicBool = AtomicBool::new(false);
pub static FIX_STAIRS: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Rotation {
    #[default]
    None,
    Cw90,
    Cw180,
    Ccw90,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Mirror {
    #[default]
    None,
    LeftRight,
    FrontBack,
}

impl Table {
    pub fn states_len(&self) -> usize {
        self.states.len()
    }
}
impl Rotation {
    pub const ALL: [Rotation; 4] = [Rotation::None, Rotation::Cw90, Rotation::Cw180, Rotation::Ccw90];
    /// `Rotation.name()`.
    pub fn name(self) -> &'static str {
        ["NONE", "CLOCKWISE_90", "CLOCKWISE_180", "COUNTERCLOCKWISE_90"][self as usize]
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == s)
    }
    /// `getRotated`.
    pub fn then(self, other: Rotation) -> Rotation {
        Self::ALL[(self as usize + other as usize) & 3]
    }
    pub fn cycle(self, reverse: bool) -> Self {
        Self::ALL[(self as usize + if reverse { 3 } else { 1 }) & 3]
    }
    pub fn quarter(self) -> bool {
        matches!(self, Rotation::Cw90 | Rotation::Ccw90)
    }
}

impl Mirror {
    pub const ALL: [Mirror; 3] = [Mirror::None, Mirror::LeftRight, Mirror::FrontBack];
    pub fn name(self) -> &'static str {
        ["NONE", "LEFT_RIGHT", "FRONT_BACK"][self as usize]
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == s)
    }
    pub fn cycle(self, reverse: bool) -> Self {
        Self::ALL[(self as usize + if reverse { 2 } else { 1 }) % 3]
    }
}

/// Built when the game's table is complete; false until then.
pub fn init(host: &dyn ClientHost) -> bool {
    if TABLE.get().is_some() {
        return true;
    }
    let keys = host.block_keys();
    if keys.is_empty() {
        return false;
    }
    let states_api = host.block_states();
    let mut t = Table {
        blocks: Vec::with_capacity(keys.len()),
        states: Vec::new(),
        of: Vec::new(),
        facts: Vec::new(),
        by_name: HashMap::new(),
        by_key: HashMap::new(),
    };
    let air = host.block_key("minecraft:air");
    let ordered = air.into_iter().chain(keys.into_iter().filter(|k| Some(*k) != air));
    for key in ordered {
        let Some(range) = states_api.states_of(key) else { return false };
        let index = t.blocks.len() as u32;
        let first = t.states.len() as u32;
        let name = key.id(host).to_string();
        let props = states_api.definition(key).unwrap_or_default().into_iter().map(|p| (p.name, p.values)).collect();
        t.states.extend(range.iter());
        t.of.resize(t.states.len(), index);
        let default = host.block_state_default(key).map_or(first, |s| first + u32::from(s.ordinal()));
        t.by_name.insert(name.clone(), index);
        t.by_key.insert(key, index);
        t.blocks.push(BlockInfo { key, name, first, count: range.len(), props, default: St(default) });
    }
    let water = host.fluid_key("minecraft:water");
    let lava = host.fluid_key("minecraft:lava");
    let flowing_water = host.fluid_key("minecraft:flowing_water");
    let flowing_lava = host.fluid_key("minecraft:flowing_lava");
    for (i, &s) in t.states.iter().enumerate() {
        let id = |o: Option<BlockState>| o.map_or(i as u32, |b| t.blocks[t.by_key[&b.block()] as usize].first + u32::from(b.ordinal()));
        let turn = |r| id(states_api.rotated(s, [0; 3], r));
        let flip = |m| id(states_api.mirrored(s, [0; 3], m));
        let f = host.state_fluid_state(s).filter(|f| !f.is_empty());
        t.facts.push(Facts {
            air: states_api.is_air(s).unwrap_or(false),
            entity: states_api.has_block_entity(s).unwrap_or(false),
            replaceable: states_api.replaceable(s).unwrap_or(false),
            fluid: f.map_or(0, |f| {
                let k = Some(f.fluid);
                if k == water || k == flowing_water {
                    1
                } else if k == lava || k == flowing_lava {
                    2
                } else {
                    3
                }
            }),
            amount: f.map_or(0, |f| f.amount),
            source: f.is_some_and(|f| f.source),
            light: states_api.light_emission(s).unwrap_or(0),
            turned: [turn(StructureRotation::Clockwise90), turn(StructureRotation::Clockwise180), turn(StructureRotation::Counterclockwise90)],
            mirrored: [flip(StructureMirror::LeftRight), flip(StructureMirror::FrontBack)],
        });
    }
    // The ordinals are the properties' mixed radix; say so if a game version changes that.
    for (i, &s) in t.states.iter().enumerate() {
        let b = &t.blocks[t.of[i] as usize];
        let mut have: Vec<(String, String)> = Vec::new();
        let _ = s.visit_properties(&states_api, |k, v| have.push((k.into(), v.into())));
        let mut ordinal = 0;
        for (name, values) in &b.props {
            let v = have.iter().find(|h| h.0 == *name).map_or("", |h| h.1.as_str());
            ordinal = ordinal * values.len() as u32 + values.iter().position(|x| x == v).unwrap_or(0) as u32;
        }
        if ordinal != i as u32 - b.first {
            log::error!("block state order of {} is not the expected one", b.name);
            break;
        }
    }
    TABLE.set(t).is_ok()
}

pub fn ready() -> bool {
    TABLE.get().is_some()
}

pub fn table() -> &'static Table {
    TABLE.get().expect("the block table is built before a schematic is touched")
}

/// `Block.defaultBlockState` by name.
/// The block of a saved state, under 26.3's name for it or the older one.
pub fn saved_name(c: &Compound) -> &str {
    c.str_or("id", c.str_or("Name", "minecraft:air"))
}
pub fn block(name: &str) -> Option<St> {
    let t = table();
    let full;
    let name = if name.contains(':') {
        name
    } else {
        full = format!("minecraft:{name}");
        &full
    };
    t.by_name.get(name).map(|&b| t.blocks[b as usize].default)
}

impl From<BlockState> for St {
    fn from(s: BlockState) -> Self {
        let t = table();
        t.by_key.get(&s.block()).map_or(AIR, |&b| St(t.blocks[b as usize].first + u32::from(s.ordinal())))
    }
}

impl St {
    fn facts(self) -> Facts {
        table().facts[self.0 as usize]
    }
    pub fn game(self) -> BlockState {
        table().states[self.0 as usize]
    }
    pub fn block_index(self) -> u32 {
        table().of[self.0 as usize]
    }
    pub fn info(self) -> &'static BlockInfo {
        &table().blocks[self.block_index() as usize]
    }
    pub fn key(self) -> BlockKey {
        self.info().key
    }
    pub fn name(self) -> &'static str {
        &self.info().name
    }
    /// The name without `minecraft:`.
    pub fn id(self) -> &'static str {
        let n = self.name();
        n.strip_prefix("minecraft:").unwrap_or(n)
    }
    /// `Block.getDescriptionId`: a wall torch, sign, banner or head is named like the standing one.
    pub fn description_id(self) -> String {
        let n = self.name();
        let wall = n.starts_with("minecraft:") && ["wall_torch", "_wall_sign", "_wall_hanging_sign", "_wall_banner", "_wall_skull", "_wall_head"].iter().any(|e| n.ends_with(e));
        let n = if wall { n.replace("wall_", "") } else { n.to_string() };
        format!("block.{}", n.replace([':', '/'], "."))
    }
    pub fn is(self, id: &str) -> bool {
        self.id() == id
    }
    pub fn same_block(self, other: St) -> bool {
        self.block_index() == other.block_index()
    }
    pub fn default_state(self) -> St {
        self.info().default
    }
    pub fn is_air(self) -> bool {
        self.facts().air
    }
    pub fn has_block_entity(self) -> bool {
        self.facts().entity
    }
    pub fn replaceable(self) -> bool {
        self.facts().replaceable
    }
    pub fn light(self) -> u8 {
        self.facts().light
    }
    pub fn has_fluid(self) -> bool {
        self.facts().fluid != 0
    }
    pub fn is_water(self) -> bool {
        self.facts().fluid == 1
    }
    pub fn is_lava(self) -> bool {
        self.facts().fluid == 2
    }
    pub fn fluid_source(self) -> bool {
        self.facts().source
    }
    pub fn fluid_amount(self) -> u8 {
        self.facts().amount
    }
    /// `instanceof LiquidBlock`.
    /// `BlockState.liquid()`.
    pub fn is_liquid_block(self) -> bool {
        matches!(self.id(), "water" | "lava" | "bubble_column")
    }
    pub fn rotated(self, r: Rotation) -> St {
        match r {
            Rotation::None => self,
            // `litematica_fixRailRotation`.
            Rotation::Cw180 if FIX_RAILS.load(Relaxed) && self.id().ends_with("rail") && matches!(self.get("shape"), Some("east_west" | "north_south")) => self,
            _ => St(self.facts().turned[r as usize - 1]),
        }
    }
    pub fn mirrored(self, m: Mirror) -> St {
        match m {
            Mirror::None => self,
            _ if FIX_STAIRS.load(Relaxed) && self.id().ends_with("_stairs") => self.stairs_mirrored(m),
            _ => St(self.facts().mirrored[m as usize - 1]),
        }
    }

    /// `litematica_fixStairsMirror`.
    fn stairs_mirrored(self, m: Mirror) -> St {
        let x = matches!(self.get("facing"), Some("east" | "west"));
        let swapped = match self.get("shape") {
            Some("inner_left") => "inner_right",
            Some("inner_right") => "inner_left",
            Some("outer_left") => "outer_right",
            Some("outer_right") => "outer_left",
            _ => "straight",
        };
        match (x, m) {
            (true, Mirror::FrontBack) => self.rotated(Rotation::Cw180).with("shape", swapped),
            (true, Mirror::LeftRight) | (false, Mirror::FrontBack) => self.with("shape", swapped),
            _ => St(self.facts().mirrored[m as usize - 1]),
        }
    }

    pub fn props(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        let b = self.info();
        let mut left = self.0 - b.first;
        let mut out = Vec::with_capacity(b.props.len());
        for (name, values) in b.props.iter().rev() {
            let n = values.len() as u32;
            out.push((name.as_str(), values[(left % n) as usize].as_str()));
            left /= n;
        }
        out.into_iter().rev()
    }
    pub fn get(self, prop: &str) -> Option<&'static str> {
        let b = self.info();
        let mut left = self.0 - b.first;
        for (name, values) in b.props.iter().rev() {
            let n = values.len() as u32;
            if name == prop {
                return Some(&values[(left % n) as usize]);
            }
            left /= n;
        }
        None
    }
    pub fn has(self, prop: &str) -> bool {
        self.info().props.iter().any(|(n, _)| n == prop)
    }
    pub fn flag(self, prop: &str) -> bool {
        self.get(prop) == Some("true")
    }
    pub fn int(self, prop: &str) -> i32 {
        self.get(prop).and_then(|v| v.parse().ok()).unwrap_or(0)
    }
    /// `setValue`; unchanged when the block has no such property or value.
    pub fn with(self, prop: &str, value: &str) -> St {
        let b = self.info();
        let mut radix = 1;
        for (name, values) in b.props.iter().rev() {
            let n = values.len() as u32;
            if name == prop {
                let old = (self.0 - b.first) / radix % n;
                return match values.iter().position(|v| v == value) {
                    Some(new) => St((self.0 as i64 + (new as i64 - i64::from(old)) * i64::from(radix)) as u32),
                    None => self,
                };
            }
            radix *= n;
        }
        self
    }
    pub fn with_flag(self, prop: &str, value: bool) -> St {
        self.with(prop, if value { "true" } else { "false" })
    }
    /// Another block's state with every property both have.
    pub fn copy_props(self, from: St) -> St {
        from.props().fold(self, |s, (k, v)| s.with(k, v))
    }

    /// `BlockState.toString` without the `Block{}`: `minecraft:chest[facing=north]`.
    pub fn text(self) -> String {
        let props: Vec<String> = self.props().map(|(k, v)| format!("{k}={v}")).collect();
        if props.is_empty() { self.name().to_string() } else { format!("{}[{}]", self.name(), props.join(",")) }
    }
    pub fn from_text(s: &str) -> Option<St> {
        let (name, props) = match s.split_once('[') {
            Some((n, p)) => (n, p.strip_suffix(']').unwrap_or(p)),
            None => (s, ""),
        };
        let mut st = block(name)?;
        for (k, v) in props.split(',').filter_map(|p| p.split_once('=')) {
            st = st.with(k.trim(), v.trim());
        }
        Some(st)
    }
    /// `writeBlockStateToTag`.
    pub fn to_nbt(self) -> Compound {
        let mut c = Compound::new();
        c.put_str("Name", self.name());
        let mut p = Compound::new();
        for (k, v) in self.props() {
            p.put_str(k, v);
        }
        if !p.is_empty() {
            c.put("Properties", Tag::Compound(p));
        }
        c
    }
    /// `readBlockStateFromTag`: air for a block the game doesn't have.
    pub fn from_nbt(c: &Compound) -> St {
        // 26.3 writes `id` and `properties`; the files keep the old names.
        let Some(mut st) = block(saved_name(c)) else { return AIR };
        if let Some(Tag::Compound(p)) = c.get("properties").or_else(|| c.get("Properties")) {
            for (k, v) in &p.0 {
                if let Some(v) = v.as_str() {
                    st = st.with(k, v);
                }
            }
        }
        st
    }
}
