//! `LitematicaSchematic`: taking blocks and entities out of a world.
use std::collections::HashSet;

use super::convert::DATA_VERSION;
use super::{EntityInfo, FileType, Region, SchRef, Schematic, ScheduledTick, now_ms};
use crate::msg::{self, Kind};
use crate::native_api::{Native, full_face};
use crate::nbt::{Compound, Tag};
use crate::pos::{self, Bb, C, Dir, P, SelBox};
use crate::schematic::container::Container;
use crate::select::Area;
use crate::st::St;

/// `SchematicSaveInfo`.
#[derive(Clone, Copy, Debug)]
pub struct SaveInfo {
    pub visible_only: bool,
    pub support_blocks: bool,
    pub ignore_entities: bool,
    pub from_schematic_world: bool,
}

/// One entity as a save writes it.
pub struct Found {
    pub uuid: u128,
    pub number: i32,
    pub pos: [f64; 3],
    /// With its `id`.
    pub nbt: Compound,
}

/// The world a schematic is taken from.
pub trait Source {
    fn state(&self, p: P) -> St;
    /// `saveWithFullMetadata`.
    fn tile(&mut self, p: P) -> Option<Compound>;
    /// Players left out.
    fn entities(&mut self, b: &Bb) -> Vec<Found>;
    /// Scheduled block or fluid ticks: only the server's world has them.
    fn ticks(&mut self, b: &Bb, fluid: bool) -> Vec<(P, ScheduledTick)>;
    fn max_y(&self) -> i32;
}

/// The game's own world: the client's, or the integrated server's during its tick.
pub struct Live<'a> {
    pub game: &'a mut dyn Native,
    pub level: mod_api::LevelRef,
    pub max_y: i32,
}
impl Source for Live<'_> {
    fn state(&self, p: P) -> St {
        self.game.world_state(p)
    }
    fn tile(&mut self, p: P) -> Option<Compound> {
        crate::servux::saved_block(p).or_else(|| self.game.world_tile(self.level, p)).or_else(|| crate::tweaks::synced_block(p))
    }
    fn entities(&mut self, b: &Bb) -> Vec<Found> {
        let mut l = self.game.world_entities(self.level, b);
        for f in &mut l {
            if let Some(n) = crate::servux::saved_entity(f.number) {
                f.nbt = n;
                f.number = 0;
            } else if let Some(n) = crate::tweaks::synced_entity(f.number, &f.nbt) {
                f.nbt = n;
            }
        }
        l.retain(|f| !f.nbt.is_empty());
        l
    }
    fn ticks(&mut self, b: &Bb, fluid: bool) -> Vec<(P, ScheduledTick)> {
        self.game.world_ticks(b, fluid)
    }
    fn max_y(&self) -> i32 {
        self.max_y
    }
}
/// The schematic world.
pub struct Ghost<'a>(pub &'a crate::world::SchematicWorld);
impl Source for Ghost<'_> {
    fn state(&self, p: P) -> St {
        self.0.get(p)
    }
    fn tile(&mut self, p: P) -> Option<Compound> {
        self.0.tile(p).cloned()
    }
    fn entities(&mut self, b: &Bb) -> Vec<Found> {
        self.0
            .entities_in(b)
            .into_iter()
            .map(|n| Found { uuid: uuid_of(&n), number: 0, pos: n.vec3d("Pos").unwrap_or_default(), nbt: n })
            .collect()
    }
    fn ticks(&mut self, _: &Bb, _: bool) -> Vec<(P, ScheduledTick)> {
        vec![]
    }
    fn max_y(&self) -> i32 {
        self.0.max_y
    }
}
pub fn uuid_of(n: &Compound) -> u128 {
    match n.get("UUID") {
        Some(Tag::IntArray(v)) if v.len() == 4 => v.iter().fold(0, |u, i| u << 32 | u128::from(*i as u32)),
        _ => u128::from(uuid_fallback()),
    }
}
fn uuid_fallback() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

// --- which blocks a "visible blocks only" save keeps
pub fn is_exposed(w: &dyn Source, p: P) -> bool {
    Dir::ALL.iter().any(|d| !full_face(w.state(pos::step(p, *d, 1)), d.opposite()))
}
pub fn is_gravity(s: St) -> bool {
    let id = s.id();
    matches!(id, "sand" | "red_sand" | "suspicious_sand" | "suspicious_gravel" | "gravel" | "dragon_egg") || id.ends_with("_concrete_powder")
}
/// Every carpet block, moss included.
fn needs_support(s: St) -> bool {
    matches!(s.id(), "repeater" | "comparator" | "snow") || s.id().ends_with("_carpet")
}
fn supports_exposed(w: &dyn Source, p: P) -> bool {
    let mut up = pos::step(p, Dir::Up, 1);
    let mut s = w.state(up);
    loop {
        if needs_support(s) {
            return true;
        }
        if !is_gravity(s) {
            break;
        }
        if is_exposed(w, up) {
            return true;
        }
        up = pos::step(up, Dir::Up, 1);
        if up[1] > w.max_y() {
            break;
        }
        s = w.state(up);
    }
    false
}
pub fn is_support(w: &dyn Source, p: P) -> bool {
    let up = pos::step(p, Dir::Up, 1);
    let s = w.state(up);
    needs_support(s) || (is_gravity(s) && (is_exposed(w, up) || supports_exposed(w, up)))
}

/// An area's boxes with both corners set.
pub fn valid_boxes(area: &Area) -> Vec<SelBox> {
    area.boxes.values().filter(|b| b.pos1.is_some() && b.pos2.is_some()).cloned().collect()
}

impl Schematic {
    /// `createEmptySchematic`: the regions with nothing in them, filled chunk by chunk.
    pub fn from_area(area: &Area, author: &str) -> Option<Schematic> {
        let boxes = valid_boxes(area);
        if boxes.is_empty() {
            msg::show(Kind::Error, tr!("litematica.error.schematic.create.no_selections"));
            return None;
        }
        Some(Self::for_boxes(&area.name, area.effective_origin(), &boxes, author))
    }
    pub fn for_boxes(name: &str, origin: P, boxes: &[SelBox], author: &str) -> Schematic {
        let mut s = Schematic::empty(None, FileType::Litematica);
        s.origin_000 = crate::tweaks::origin_000();
        let origin = if s.origin_000 { [0; 3] } else { origin };
        for b in boxes {
            let size = b.size();
            s.regions.insert(
                b.name.clone(),
                Region {
                    pos: pos::sub(b.pos1.unwrap(), origin),
                    size,
                    blocks: Container::new(size.map(i32::abs)),
                    tiles: Default::default(),
                    entities: vec![],
                    block_ticks: Default::default(),
                    fluid_ticks: Default::default(),
                },
            );
        }
        let m = &mut s.meta;
        m.author = author.into();
        m.name = name.into();
        m.regions = boxes.len() as i32;
        m.volume = pos::total_volume(boxes);
        m.size = pos::enclosing(boxes).map_or([0; 3], |(a, b)| pos::size_from_end(pos::sub(b, a)));
        m.version = super::VERSION;
        m.data_version = DATA_VERSION;
        m.kind = FileType::Litematica;
        if s.origin_000 && let Some(t) = crate::tweaks::get() {
            (t.origin_marked)(name);
        }
        s
    }
    /// `createFromWorld`: the whole area at once.
    pub fn from_world(w: &mut dyn Source, name: &str, origin: P, boxes: &[SelBox], info: SaveInfo, author: &str) -> Schematic {
        let time = now_ms();
        let mut s = Self::for_boxes(name, origin, boxes, author);
        for b in boxes {
            if let Some(bb) = b.bb() {
                s.take_blocks(w, b, &bb, info);
            }
        }
        if !info.ignore_entities {
            for b in boxes {
                if let Some(bb) = b.bb() {
                    s.take_entities(w, b, &bb, None);
                }
            }
        }
        s.meta.created = time;
        s.meta.modified = time;
        s.meta.blocks = s.blocks_read;
        s
    }

    /// One chunk of `takeBlocksFromWorldWithinChunk` and `takeEntitiesFromWorldWithinChunk`.
    pub fn take_chunk(&mut self, w: &mut dyn Source, c: C, boxes: &[SelBox], info: SaveInfo, seen: &mut HashSet<u128>) {
        let parts: Vec<(&SelBox, Bb)> = boxes.iter().filter_map(|b| Some((b, b.bb()?.in_chunk(c)?))).collect();
        for (b, bb) in &parts {
            self.take_blocks(w, b, bb, info);
        }
        if !info.ignore_entities {
            for (b, bb) in &parts {
                self.take_entities(w, b, bb, Some(seen));
            }
        }
    }
    fn take_blocks(&mut self, w: &mut dyn Source, whole: &SelBox, bb: &Bb, info: SaveInfo) {
        let (Some(min), Some(region)) = (whole.bb().map(|b| b.min), self.regions.get_mut(&whole.name)) else { return };
        for y in bb.min[1]..=bb.max[1] {
            for z in bb.min[2]..=bb.max[2] {
                for x in bb.min[0]..=bb.max[0] {
                    let p = [x, y, z];
                    if info.visible_only && !is_exposed(w, p) && (!info.support_blocks || !is_support(w, p)) {
                        continue;
                    }
                    let s = w.state(p);
                    let r = pos::sub(p, min);
                    region.blocks.set(r[0], r[1], r[2], s);
                    if !s.is_air() {
                        self.blocks_read += 1;
                    }
                    if s.has_block_entity()
                        && let Some(mut t) = w.tile(p)
                    {
                        t.set_block_pos(r);
                        region.tiles.insert(r, t);
                    }
                }
            }
        }
        // The Java box for scheduled ticks reaches one block past the volume.
        let around = Bb { min: bb.min, max: bb.max.map(|v| v + 1) };
        for (p, t) in w.ticks(&around, false) {
            region.block_ticks.insert(pos::sub(p, min), t);
        }
        for (p, t) in w.ticks(&around, true) {
            region.fluid_ticks.insert(pos::sub(p, min), t);
        }
    }
    fn take_entities(&mut self, w: &mut dyn Source, whole: &SelBox, bb: &Bb, mut seen: Option<&mut HashSet<u128>>) {
        let (Some(at), Some(region)) = (whole.pos1, self.regions.get_mut(&whole.name)) else { return };
        for f in w.entities(bb) {
            if seen.as_ref().is_some_and(|s| s.contains(&f.uuid)) {
                continue;
            }
            let mut n = f.nbt;
            if seen.is_some() && f.number != 0 {
                n.put_int("LastEntityID", f.number);
            }
            let rel = [f.pos[0] - at[0] as f64, f.pos[1] - at[1] as f64, f.pos[2] - at[2] as f64];
            let id = n.str_or("id", "").to_string();
            let hanging = matches!(id.as_str(), "minecraft:item_frame" | "minecraft:glow_item_frame" | "minecraft:painting");
            if hanging || id == "minecraft:leash_knot" {
                let p = pos::sub(n.pos_array("block_pos").unwrap_or_else(|| f.pos.map(|v| v.floor() as i32)), at);
                if hanging {
                    n.put_int("TileX", p[0]).put_int("TileY", p[1]).put_int("TileZ", p[2]);
                }
                n.put("block_pos", Tag::IntArray(p.to_vec()));
            }
            // A leash held by a knot is a position; one held by an entity is not.
            if let Some(l) = n.pos_array("leash") {
                n.put("leash", Tag::IntArray(pos::sub(l, at).to_vec()));
            }
            if let Some(h) = n.pos_array("home_pos").filter(|h| *h != [0; 3] && n.int_or("home_radius", -1) != -1) {
                n.put("home_pos", Tag::IntArray(pos::sub(h, at).to_vec()));
            }
            n.put_vec3d("Pos", rel);
            region.entities.push(EntityInfo::new(rel, n));
            if let Some(s) = &mut seen {
                s.insert(f.uuid);
            }
        }
    }

    /// `createEmptySchematicFromExisting`: the metadata alone.
    pub fn empty_from(other: &Schematic, author: &str) -> Schematic {
        let mut s = Schematic::empty(None, other.kind);
        s.meta = super::Metadata { thumbnail: None, entities: 0, block_entities: 0, modified_since_saved: false, ..other.meta.clone() };
        if !author.is_empty() {
            s.meta.author = author.into();
        }
        s.meta.touch();
        s
    }
}

pub fn shared(s: Schematic) -> SchRef {
    std::sync::Arc::new(std::sync::RwLock::new(s))
}
