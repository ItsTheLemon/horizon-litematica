//! `LitematicaSchematic`, `SchematicMetadata`, `SchematicaSchematic` and the files they come from.
pub mod container;
pub mod convert;
pub mod downgrade;
pub mod files;
pub mod schema;
pub mod world_ops;

use std::collections::HashMap;

use crate::jmap::JMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use mod_api::ClientHost;

use crate::cfg::Get;
use crate::msg;
use crate::nbt::{self, Compound, Tag};
use crate::options::generic;
use crate::st::{AIR, St};
use container::Container;
use convert::{DATA_VERSION, Tiles};

pub const EXT: &str = ".litematic";
pub const VERSION: i32 = 7;
pub const DATA_VERSION_1_20_4: i32 = 3700;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FileType {
    Invalid,
    #[default]
    Unknown,
    Json,
    Text,
    Litematica,
    Schematica,
    Sponge,
    Vanilla,
}

impl FileType {
    pub fn from_name(n: &str) -> Self {
        for (ext, t) in [
            (".litematic", Self::Litematica),
            (".schematic", Self::Schematica),
            (".nbt", Self::Vanilla),
            (".schem", Self::Sponge),
            (".json", Self::Json),
            (".txt", Self::Text),
        ] {
            if n.ends_with(ext) {
                return t;
            }
        }
        Self::Unknown
    }
    pub fn from_file(p: &Path) -> Self {
        if p.exists() { Self::from_name(&file_name(p)) } else { Self::Invalid }
    }
    /// `FileType.getString`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Litematica => "litematic",
            Self::Schematica => "schematic",
            Self::Sponge => "sponge",
            Self::Vanilla => "vanilla_nbt",
            Self::Json => "JSON",
            Self::Text => "TEXT",
            Self::Invalid => "invalid",
            Self::Unknown => "unknown",
        }
    }
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())
}
/// `getNameWithoutExtension`.
pub fn stem(name: &str) -> &str {
    name.rfind('.').map_or(name, |i| &name[..i])
}
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

const ILLEGAL: &[char] = &['/', '\n', '\r', '\t', '\0', '\x0c', '`', '?', '*', '\\', '<', '>', '|', '"', ':'];

/// `generateSimpleUnicodeSafeFileName`.
pub fn unicode_safe(name: &str) -> String {
    name.chars().filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()).collect()
}
/// `generateSafeFileName`.
pub fn safe_file_name(name: &str) -> String {
    name.chars().filter(|c| !ILLEGAL.contains(c)).collect::<String>().replace("COM", "").replace("PRN", "")
}
pub fn has_illegal(name: &str) -> bool {
    name.contains(ILLEGAL) || name.contains("COM") || name.contains("PRN")
}

#[derive(Clone, Debug)]
pub struct Metadata {
    pub name: String,
    pub author: String,
    pub description: String,
    pub size: [i32; 3],
    pub created: i64,
    pub modified: i64,
    pub data_version: i32,
    pub version: i32,
    pub kind: FileType,
    pub regions: i32,
    pub entities: i32,
    pub block_entities: i32,
    pub volume: i32,
    pub blocks: i32,
    pub modified_since_saved: bool,
    pub thumbnail: Option<Vec<i32>>,
}

impl Default for Metadata {
    fn default() -> Self {
        Self {
            name: "?".into(),
            author: "?".into(),
            description: String::new(),
            size: [0; 3],
            created: 0,
            modified: 0,
            data_version: 0,
            version: 0,
            kind: FileType::Unknown,
            regions: 0,
            entities: 0,
            block_entities: 0,
            volume: -1,
            blocks: -1,
            modified_since_saved: false,
            thumbnail: None,
        }
    }
}

impl Metadata {
    pub fn has_been_modified(&self) -> bool {
        self.created != self.modified
    }
    pub fn touch(&mut self) {
        self.modified = now_ms();
    }
    /// `setTimeModifiedToNowIfNotRecentlyCreated`.
    pub fn touch_if_old(&mut self) {
        let now = now_ms();
        if now - self.created > 600_000 {
            self.modified = now;
        }
    }
    pub fn write(&self) -> Compound {
        let mut c = Compound::new();
        c.put_str("Name", self.name.as_str());
        c.put_str("Author", self.author.as_str());
        c.put_str("Description", self.description.as_str());
        if self.regions > 0 {
            c.put_int("RegionCount", self.regions);
        }
        if self.volume > 0 {
            c.put_int("TotalVolume", self.volume);
        }
        if self.blocks >= 0 {
            c.put_int("TotalBlocks", self.blocks);
        }
        if self.created > 0 {
            c.put_long("TimeCreated", self.created);
        }
        if self.modified > 0 {
            c.put_long("TimeModified", self.modified);
        }
        c.put_vec3i("EnclosingSize", self.size);
        if let Some(t) = self.thumbnail.as_ref().filter(|t| !t.is_empty()) {
            c.put("PreviewImageData", Tag::IntArray(t.clone()));
        }
        c
    }
    pub fn read(&mut self, c: &Compound) {
        self.name = c.str_or("Name", "?").into();
        self.author = c.str_or("Author", "?").into();
        self.description = c.str_or("Description", "").into();
        self.regions = c.int_or("RegionCount", 0);
        self.created = c.long_or("TimeCreated", -1);
        self.modified = c.long_or("TimeModified", -1);
        if c.has("TotalVolume", 3) {
            self.volume = c.int_or("TotalVolume", 0);
        }
        if c.has("TotalBlocks", 3) {
            self.blocks = c.int_or("TotalBlocks", 0);
        }
        if c.has("EnclosingSize", 10) {
            self.size = c.compound("EnclosingSize").block_pos().unwrap_or([0; 3]);
        }
        self.thumbnail = match c.get("PreviewImageData") {
            Some(Tag::IntArray(v)) => Some(v.clone()),
            _ => None,
        };
    }
}

#[derive(Clone, Debug)]
pub struct EntityInfo {
    pub pos: [f64; 3],
    pub nbt: Compound,
}

impl EntityInfo {
    pub fn new(pos: [f64; 3], mut nbt: Compound) -> Self {
        if nbt.has("SleepingX", 3) {
            nbt.put_int("SleepingX", pos[0].floor() as i32);
        }
        if nbt.has("SleepingY", 3) {
            nbt.put_int("SleepingY", pos[1].floor() as i32);
        }
        if nbt.has("SleepingZ", 3) {
            nbt.put_int("SleepingZ", pos[2].floor() as i32);
        }
        Self { pos, nbt }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScheduledTick {
    pub id: String,
    pub priority: i32,
    pub sub_tick: i64,
    pub time: i64,
}
pub type Ticks = HashMap<[i32; 3], ScheduledTick>;

#[derive(Clone)]
pub struct Region {
    pub pos: [i32; 3],
    /// May be negative.
    pub size: [i32; 3],
    pub blocks: Container,
    pub tiles: Tiles,
    pub entities: Vec<EntityInfo>,
    pub block_ticks: Ticks,
    pub fluid_ticks: Ticks,
}

pub struct Schematic {
    pub regions: JMap<Region>,
    pub meta: Metadata,
    pub blocks_read: i32,
    pub file: Option<PathBuf>,
    pub kind: FileType,
    /// TweakerMore's `is000Origin`.
    pub origin_000: bool,
}

pub type SchRef = Arc<RwLock<Schematic>>;

/// `getRelativeEndPositionFromAreaSize`.
pub fn end_from_size(size: [i32; 3]) -> [i32; 3] {
    size.map(|v| if v >= 0 { v - 1 } else { v + 1 })
}

fn list_compounds(list: &[Tag]) -> impl Iterator<Item = &Compound> {
    list.iter().filter_map(Tag::as_compound)
}

fn default_schema() -> i32 {
    generic::DATAFIXER_DEFAULT_SCHEMA.i()
}

impl Schematic {
    pub fn empty(file: Option<PathBuf>, kind: FileType) -> Self {
        Self { regions: JMap::new(), meta: Metadata::default(), blocks_read: 0, file, kind, origin_000: false }
    }

    /// `getAreaSizes`-style total for the material list and info.
    pub fn total_blocks(&self) -> i32 {
        self.meta.blocks
    }

    pub fn write_nbt(&self, v6: bool) -> Compound {
        let mut c = Compound::new();
        c.put_int("MinecraftDataVersion", if v6 { DATA_VERSION_1_20_4 } else { DATA_VERSION });
        c.put_int("Version", if v6 { 6 } else { VERSION });
        c.put_int("SubVersion", 1);
        if self.origin_000 && crate::tweaks::origin_000() {
            c.put_bool(crate::tweaks::ORIGIN_FLAG, true);
        }
        c.put("Metadata", Tag::Compound(self.meta.write()));
        let mut regions = Compound::new();
        for (name, r) in &self.regions {
            let mut t = Compound::new();
            t.put("BlockStatePalette", r.blocks.palette_nbt());
            t.put("BlockStates", Tag::LongArray(r.blocks.words().to_vec()));
            t.put("TileEntities", Tag::list(r.tiles.values().map(|c| Tag::Compound(c.clone())).collect()));
            t.put("PendingBlockTicks", ticks_nbt(&r.block_ticks, "Block"));
            t.put("PendingFluidTicks", ticks_nbt(&r.fluid_ticks, "Fluid"));
            t.put("Entities", Tag::list(r.entities.iter().map(|e| Tag::Compound(e.nbt.clone())).collect()));
            t.put_vec3i("Position", r.pos);
            t.put_vec3i("Size", r.size);
            regions.put(name, Tag::Compound(t));
        }
        c.put("Regions", Tag::Compound(regions));
        c
    }

    fn read_litematica(&mut self, host: &dyn ClientHost, c: &Compound) -> bool {
        if crate::tweaks::origin_000() && c.bool_or(crate::tweaks::ORIGIN_FLAG, false) {
            self.origin_000 = true;
        }
        self.regions.clear();
        if !c.has("Version", 3) {
            msg::error(tr!("litematica.error.schematic_load.no_schematic_version_information"));
            return false;
        }
        let version = c.int_or("Version", -1);
        let data = c.int_or("MinecraftDataVersion", default_schema());
        if !(1..=VERSION).contains(&version) {
            msg::error(tr!("litematica.error.schematic_load.unsupported_schematic_version", version));
            return false;
        }
        if data - DATA_VERSION > 100 {
            msg::warn(tr!("litematica.error.schematic_load.newer_minecraft_version", data, DATA_VERSION));
        }
        self.meta.read(&c.compound("Metadata"));
        self.meta.version = version;
        self.meta.data_version = data;
        self.meta.kind = FileType::Litematica;
        if let Some(Tag::Compound(regions)) = c.get("Regions") {
            for (name, t) in &regions.0 {
                if let Some(t) = t.as_compound()
                    && let Some(r) = read_region(host, t, version, data)
                {
                    self.regions.insert(name.clone(), r);
                }
            }
        }
        true
    }

    fn sponge_meta(&mut self, name: &str, c: &Compound, size: [i32; 3], version: i32, data: i32) {
        if c.has("Metadata", 10) {
            let m = c.compound("Metadata");
            self.meta.name = m.str_or("Name", name).into();
            self.meta.author = m.str_or("Author", "?").into();
            self.meta.created = m.long_or("Date", now_ms());
        } else {
            self.meta.author = "unknown".into();
            self.meta.name = name.into();
            self.meta.created = now_ms();
        }
        if c.has("author", 8) {
            self.meta.author = c.str_or("author", "?").into();
        }
        self.meta.regions = 1;
        self.meta.volume = size[0] * size[1] * size[2];
        self.meta.size = size;
        self.meta.modified = self.meta.created;
        self.meta.blocks = self.blocks_read;
        self.meta.version = version;
        self.meta.data_version = data;
        self.meta.kind = FileType::Sponge;
    }

    /// The root with a v3 `Schematic` unwrapped, when valid.
    fn sponge_root(c: &Compound) -> Option<Compound> {
        let ok_size = |c: &Compound| sponge_size(c).iter().all(|&v| v > 0);
        let shorts = |c: &Compound| ["Width", "Height", "Length"].iter().all(|k| c.has(k, 2)) && c.has("Version", 3);
        if c.has("Schematic", 10) {
            let v3 = c.compound("Schematic");
            if shorts(&v3) && v3.int_or("Version", -1) >= 3 && v3.has("Blocks", 10) && v3.has("DataVersion", 3) && ok_size(&v3) {
                let mut root = c.clone();
                root.remove("Schematic");
                root.combine(v3);
                return Some(root);
            }
        }
        (shorts(c) && c.has("Palette", 10) && c.has("BlockData", 7) && ok_size(c)).then(|| c.clone())
    }

    /// `readFromSpongeSchematicMetadataOnly`.
    fn read_sponge_meta(&mut self, name: &str, c: &Compound) -> bool {
        let Some(c) = Self::sponge_root(c) else { return false };
        let version = c.int_or("Version", -1);
        let data = c.int_or("DataVersion", default_schema());
        let blocks = if version >= 3 && c.has("Blocks", 10) { c.compound("Blocks") } else { c.clone() };
        let bytes = blocks.byte_array(if version >= 3 { "Data" } else { "BlockData" }).len();
        self.blocks_read = bytes as i32;
        self.sponge_meta(name, &c, sponge_size(&c), version, data);
        true
    }

    fn read_sponge(&mut self, host: &dyn ClientHost, name: &str, c: &Compound) -> bool {
        let Some(c) = Self::sponge_root(c) else { return false };
        let version = c.int_or("Version", -1);
        let data = c.int_or("DataVersion", default_schema());
        let size = sponge_size(&c);
        let v3 = version >= 3 && c.has("Blocks", 10);
        let (blocks, data_key) = if v3 { (c.compound("Blocks"), "Data") } else { (c.clone(), "BlockData") };
        if !blocks.has("Palette", 10) || !blocks.has(data_key, 7) {
            return false;
        }
        let entries = blocks.compound("Palette");
        let mut palette = vec![AIR; entries.0.len()];
        for (key, id) in &entries.0 {
            let id = id.as_i32().unwrap_or(0);
            let state = convert::state_from_string(host, key, data).unwrap_or_else(|| {
                msg::warn(format!("Unknown block in the Sponge schematic palette: '{key}'"));
                AIR
            });
            if id < 0 || id as usize >= palette.len() {
                let text = format!("Invalid ID in the Sponge schematic palette: '{id}'");
                log::error!("{text}");
                msg::error(text);
                return false;
            }
            palette[id as usize] = state;
        }
        let Some(container) = Container::from_varints(size, palette, blocks.byte_array(data_key)) else {
            msg::error("Failed to read blocks from Sponge schematic".into());
            return false;
        };
        let offset = c.pos_array("Offset").unwrap_or([0; 3]);
        let tiles = sponge_tiles(if version >= 3 { &blocks } else { &c }, version);
        let tiles = fix_tiles(host, tiles, data);
        let mut entities = Vec::new();
        for e in list_compounds(c.list("Entities")) {
            let Some(mut pos) = e.vec3d("Pos") else { continue };
            let mut e = e.clone();
            let id = e.str_or("Id", "").to_string();
            e.put_str("id", id.as_str());
            e.remove("Id");
            if version >= 3 {
                e = e.compound("Data");
                if !e.has("id", 8) {
                    e.put_str("id", id);
                }
            } else {
                for (p, o) in pos.iter_mut().zip(offset) {
                    *p -= f64::from(o);
                }
            }
            entities.push(EntityInfo::new(pos, e));
        }
        let from = data.max(default_schema());
        if from < DATA_VERSION && convert::fixer_on(from) {
            for e in &mut entities {
                *e = EntityInfo::new(e.pos, convert::update_entity(host, &e.nbt, from));
            }
        }
        self.sponge_meta(name, &c, size, version, data);
        let region = Region {
            pos: [0; 3],
            size,
            blocks: container,
            tiles,
            entities,
            block_ticks: Ticks::new(),
            fluid_ticks: Ticks::new(),
        };
        self.regions.insert(name.into(), region);
        true
    }

    fn vanilla_meta(&mut self, name: &str, c: &Compound, size: [i32; 3]) {
        if c.has("author", 8) {
            self.meta.author = c.str_or("author", "?").into();
        }
        self.meta.name = name.into();
        self.meta.regions = 1;
        self.meta.volume = size[0] * size[1] * size[2];
        self.meta.size = size;
        self.meta.created = now_ms();
        self.meta.modified = self.meta.created;
        self.meta.version = 0;
        self.meta.data_version = c.int_or("DataVersion", default_schema());
        self.meta.kind = FileType::Vanilla;
        self.meta.blocks = c.list("blocks").len() as i32;
    }

    fn vanilla_size(c: &Compound) -> Option<[i32; 3]> {
        let ok = (c.has_list("palette", 10) || c.has_list("palettes", 9)) && c.has_list("blocks", 10);
        c.pos_list("size").filter(|s| ok && s.iter().all(|&v| v > 0))
    }

    fn read_vanilla(&mut self, host: &dyn ClientHost, name: &str, c: &Compound) -> bool {
        let Some(size) = Self::vanilla_size(c) else { return false };
        self.vanilla_meta(name, c, size);
        let palette = if c.has_list("palette", 10) {
            c.list("palette")
        } else {
            let all = c.list("palettes");
            // `nextInt(0, size - 1)`: the last one is never drawn.
            let pick = if all.len() > 1 { now_ms() as usize % (all.len() - 1) } else { 0 };
            all.get(pick).map_or(&[][..], Tag::items)
        };
        let data = self.meta.data_version;
        let fix = data < DATA_VERSION && convert::fixer_on(data);
        let states: Vec<St> = list_compounds(palette)
            .map(|t| if fix { St::from_nbt(&convert::update_state(host, t, data)) } else { St::from_nbt(t) })
            .collect();
        let mut blocks = Container::new(size);
        let mut tiles = Tiles::new();
        let mut total = 0;
        for b in list_compounds(c.list("blocks")) {
            let Some(pos) = b.pos_list("pos") else {
                msg::error("Failed to read block position for vanilla structure".into());
                return false;
            };
            let state = states.get(b.int_or("state", 0) as usize).copied().unwrap_or(AIR);
            if state != AIR {
                total += 1;
            }
            if pos.iter().zip(size).all(|(&p, s)| p >= 0 && p < s) {
                blocks.set(pos[0], pos[1], pos[2], state);
            }
            if b.has("nbt", 10) {
                tiles.insert(pos, b.compound("nbt"));
            }
        }
        self.meta.blocks = total;
        let mut entities = Vec::new();
        for e in list_compounds(c.list("entities")) {
            let mut n = e.compound("nbt");
            if fix {
                n = convert::update_entity(host, &n, data);
            }
            if let Some(pos) = e.vec3d("pos")
                && !n.is_empty()
            {
                entities.push(EntityInfo::new(pos, n));
            }
        }
        let region = Region { pos: [0; 3], size, blocks, tiles, entities, block_ticks: Ticks::new(), fluid_ticks: Ticks::new() };
        self.regions.insert(name.into(), region);
        true
    }

    /// `SchematicaSchematic.readFromData`, as `WorldUtils.convertSchematicaSchematicToLitematicaSchematic` keeps it.
    fn read_schematica(&mut self, host: &dyn ClientHost, name: &str, c: &Compound) -> bool {
        let Some(size) = self.schematica_meta(c) else { return false };
        let data = self.meta.data_version;
        let mut palette = vec![AIR; 65536];
        if !schematica_palette(host, c, &mut palette) {
            msg::error("SchematicaSchematic: Failed to read the block palette".into());
            return false;
        }
        if c.any("Add") {
            msg::error("SchematicaSchematic: Old Schematica format detected, not currently implemented...".into());
            return false;
        }
        let (ids, metas, add) = (c.byte_array("Blocks"), c.byte_array("Data"), c.byte_array("AddBlocks"));
        if c.has("AddBlocks", 7) {
            let expected = ids.len().div_ceil(2);
            if add.len() != expected {
                let text = format!("SchematicaSchematic: Add array size mismatch, blocks: {}, add: {}, expected add: {expected}", ids.len(), add.len());
                if add.len() < expected {
                    msg::error(text);
                    return false;
                }
                msg::warn(text);
            }
        }
        let mut blocks = Container::new(size);
        for i in 0..ids.len() {
            let extra = i32::from(add.get(i / 2).copied().unwrap_or(0));
            let high = if i & 1 == 0 { (extra & 0xf0) << 8 } else { (extra & 0x0f) << 12 };
            let state = palette[(high | i32::from(ids[i]) << 4 | i32::from(metas[i] & 15)) as usize];
            let i = i as i32;
            blocks.set(i % size[0], i / (size[0] * size[2]), i % (size[0] * size[2]) / size[0], state);
        }
        let fix = convert::fixer_on(data);
        let mut entities = Vec::new();
        for e in list_compounds(c.list("Entities")) {
            let e = if fix { convert::update_entity(host, e, data) } else { e.clone() };
            if let Some(pos) = e.vec3d("Pos") {
                entities.push(EntityInfo::new(pos, e));
            }
        }
        let mut tiles = Tiles::new();
        for t in list_compounds(c.list("TileEntities")) {
            let pos = [t.int_or("x", 0), t.int_or("y", 0), t.int_or("z", 0)];
            if !pos.iter().zip(size).all(|(&p, s)| p >= 0 && p < s) {
                continue;
            }
            let t = convert::check_id(t.clone());
            let t = if fix { convert::update_block_entity(host, &t, data) } else { t };
            if !t.is_empty() {
                tiles.insert(pos, t);
            }
        }
        convert::post_process(host, &mut blocks, &mut tiles, data, true);
        let region = Region { pos: [0; 3], size, blocks, tiles, entities, block_ticks: Ticks::new(), fluid_ticks: Ticks::new() };
        self.regions.insert(name.into(), region);
        true
    }

    /// `readBlocksFromDataMetadataOnly`.
    fn schematica_meta(&mut self, c: &Compound) -> Option<[i32; 3]> {
        if !c.has("Blocks", 7) || !c.has("Data", 7) || !["Width", "Height", "Length"].iter().all(|k| c.has(k, 99)) {
            return None;
        }
        let size = sponge_size(c);
        let (blocks, meta) = (c.byte_array("Blocks").len(), c.byte_array("Data").len());
        let [x, y, z] = size;
        if blocks as i64 != i64::from(x) * i64::from(y) * i64::from(z) {
            msg::error(format!(
                "SchematicaSchematic: Mismatched block array size compared to the width/height/length,\nblocks: {blocks}, W x H x L: {x} x {y} x {z}"
            ));
            return None;
        }
        if blocks != meta {
            msg::error(format!("SchematicaSchematic: Mismatched block ID and metadata array sizes, blocks: {blocks}, meta: {meta}"));
            return None;
        }
        self.meta.size = size;
        self.meta.blocks = blocks as i32;
        self.meta.volume = blocks as i32;
        self.meta.regions = 1;
        self.meta.kind = FileType::Schematica;
        self.meta.version = -1;
        self.meta.data_version = c.int_or("DataVersion", default_schema());
        Some(size)
    }

    pub fn read_from_file(&mut self, host: &dyn ClientHost) -> bool {
        let Some(path) = self.file.clone() else {
            msg::error(tr!("litematica.error.schematic_read_from_file_failed.no_file"));
            return false;
        };
        let Some(c) = read_data(&path) else { return false };
        let full = file_name(&path);
        let name = stem(&full);
        match self.kind {
            FileType::Sponge => self.read_sponge(host, &format!("{name} (Converted Sponge)"), &c),
            FileType::Vanilla => self.read_vanilla(host, &format!("{name} (Converted Structure)"), &c),
            FileType::Schematica => self.read_schematica(host, name, &c),
            FileType::Litematica => self.read_litematica(host, &c),
            _ => {
                msg::error(tr!("litematica.error.schematic_read_from_file_failed.cant_read", absolute(&path)));
                false
            }
        }
    }

    /// `createFromFile(dir, fileName, type)`.
    pub fn create_from_file(host: &dyn ClientHost, dir: &Path, name: &str, kind: FileType) -> Option<Schematic> {
        let mut s = Self::empty(Some(file_from(dir, name, kind)), kind);
        s.read_from_file(host).then_some(s)
    }

    /// `writeToFile`.
    pub fn write_to_file(&self, dir: &Path, name: &str, replace: bool) -> bool {
        self.write_file_as(dir, name, replace, false)
    }

    pub fn write_file_as(&self, dir: &Path, name: &str, replace: bool, v6: bool) -> bool {
        let mut name = unicode_safe(name);
        if !name.ends_with(EXT) {
            name += EXT;
        }
        let path = dir.join(safe_file_name(&name));
        let _ = std::fs::create_dir_all(dir);
        if !dir.is_dir() {
            msg::error(tr!("litematica.error.schematic_write_to_file_failed.directory_creation_failed", absolute(dir)));
            return false;
        }
        if !replace && path.exists() {
            msg::error(tr!("litematica.error.schematic_write_to_file_failed.exists", absolute(&path)));
            return false;
        }
        match nbt::write_file(&path, &self.write_nbt(v6)) {
            Ok(()) => true,
            Err(e) => {
                let text = tr!("litematica.error.schematic_write_to_file_failed.exception", absolute(&path));
                log::error!("{text}: {e}");
                msg::error(text);
                false
            }
        }
    }

    /// `getTotalAreaSize`-relevant boxes: region name to (relative position, size).
    pub fn areas(&self) -> Vec<(String, [i32; 3], [i32; 3])> {
        self.regions.iter().map(|(n, r)| (n.clone(), r.pos, r.size)).collect()
    }
}

pub fn absolute(p: &Path) -> String {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()).display().to_string()
}

fn sponge_size(c: &Compound) -> [i32; 3] {
    ["Width", "Height", "Length"].map(|k| c.int_or(k, 0))
}

fn sponge_tiles(c: &Compound, version: i32) -> Tiles {
    let mut out = Tiles::new();
    for t in list_compounds(c.list(if version == 1 { "TileEntities" } else { "BlockEntities" })) {
        let Some(pos) = t.pos_array("Pos") else { continue };
        let mut t = t.clone();
        if version >= 3 {
            // `Data` alone, with the id it lacks (`checkForIdTag` would guess it).
            let id = t.str_or("Id", "").to_string();
            let mut data = t.compound("Data");
            if !data.has("id", 8) {
                data.put_str("id", id);
            }
            out.insert(pos, data);
            continue;
        }
        let id = t.str_or("Id", "").to_string();
        t.put_str("id", id);
        t.remove("Id");
        t.remove("Pos");
        if version == 1 {
            t.remove("ContentVersion");
        }
        out.insert(pos, t);
    }
    out
}

fn schematica_palette(host: &dyn ClientHost, c: &Compound, out: &mut [St]) -> bool {
    let entries: Vec<(String, i32, &str)> = if c.has("SchematicaMapping", 10) {
        let Some(Tag::Compound(m)) = c.get("SchematicaMapping") else { return false };
        m.0.iter().map(|(k, v)| (k.clone(), v.as_i32().unwrap_or(-1), "SchematicaMapping")).collect()
    } else if c.has("BlockIDs", 10) {
        let Some(Tag::Compound(m)) = c.get("BlockIDs") else { return false };
        let mut v = Vec::new();
        for (id, name) in &m.0 {
            let name = name.as_str().unwrap_or("");
            let Ok(n) = id.parse::<i32>() else {
                msg::error(format!("SchematicaSchematic: Invalid ID '{id}' (not a number) in MCEdit2 palette for block '{name}'"));
                return false;
            };
            v.push((name.to_string(), n, "MCEdit2 palette"));
        }
        v
    } else {
        convert::vanilla_palette(host, out);
        return true;
    };
    for (name, id, what) in entries {
        if !(0..4096).contains(&id) {
            msg::error(format!("SchematicaSchematic: Invalid ID '{id}' in {what} for block '{name}', range: 0 - 4095"));
            return false;
        }
        if !convert::states_for_block(host, id, &name, out) {
            msg::error(format!("SchematicaSchematic: Missing/non-existing block '{name}' in {what}"));
        }
    }
    true
}

fn ticks_nbt(ticks: &Ticks, key: &str) -> Tag {
    let list = ticks
        .iter()
        .map(|(p, t)| {
            let mut c = Compound::new();
            c.put_str(key, t.id.as_str());
            c.put_int("Priority", t.priority);
            c.put_long("SubTick", t.sub_tick);
            c.put_int("Time", t.time as i32);
            c.set_block_pos(*p);
            Tag::Compound(c)
        })
        .collect();
    Tag::list(list)
}

fn read_ticks(list: &[Tag], key: &str) -> Ticks {
    list_compounds(list)
        .filter(|t| t.has("Time", 3) && !t.str_or(key, "").is_empty())
        .filter(|t| key == "Fluid" || crate::st::block(t.str_or(key, "")).is_some())
        .map(|t| {
            let tick = ScheduledTick {
                id: t.str_or(key, "").into(),
                priority: t.int_or("Priority", 0).clamp(-3, 3),
                sub_tick: t.long_or("SubTick", 0),
                time: t.int_or("Time", 0).into(),
            };
            ([t.int_or("x", 0), t.int_or("y", 0), t.int_or("z", 0)], tick)
        })
        .collect()
}

/// `convertTileEntities_to_1_20_5`.
fn fix_tiles(host: &dyn ClientHost, tiles: Tiles, data: i32) -> Tiles {
    let from = data.max(default_schema());
    if from >= DATA_VERSION || !convert::fixer_on(from) {
        return tiles;
    }
    tiles
        .into_iter()
        .map(|(p, t)| (p, convert::update_block_entity(host, &convert::check_id(t), from)))
        .filter(|(_, t)| !t.is_empty())
        .collect()
}

fn read_region(host: &dyn ClientHost, t: &Compound, version: i32, data: i32) -> Option<Region> {
    let pos = t.compound("Position").block_pos()?;
    let size = t.compound("Size").block_pos()?;
    let mut tiles = Tiles::new();
    let mut entities = Vec::new();
    let from = data.max(default_schema());
    if version >= 2 {
        for c in list_compounds(t.list("TileEntities")) {
            if let Some(p) = c.block_pos() {
                tiles.insert(p, c.clone());
            }
        }
        tiles = fix_tiles(host, tiles, data);
        let fix = from < DATA_VERSION && convert::fixer_on(from);
        for c in list_compounds(t.list("Entities")) {
            let c = if fix { convert::update_entity(host, c, from) } else { c.clone() };
            if let Some(p) = c.vec3d("Pos") {
                entities.push(EntityInfo::new(p, c));
            }
        }
    } else {
        for c in list_compounds(t.list("TileEntities")) {
            let mut n = c.compound("TileNBT");
            if let Some(p) = c.block_pos()
                && !n.is_empty()
            {
                n.set_block_pos(p);
                tiles.insert(p, n);
            }
        }
        for c in list_compounds(t.list("Entities")) {
            let mut n = c.compound("EntityData");
            if n.is_empty() || !["dx", "dy", "dz"].iter().all(|k| c.has(k, 99)) {
                continue;
            }
            let p = ["dx", "dy", "dz"].map(|k| c.double_or(k, 0.0));
            n.put_vec3d("Pos", p);
            entities.push(EntityInfo::new(p, n));
        }
    }
    let block_ticks = if version >= 3 { read_ticks(t.list("PendingBlockTicks"), "Block") } else { Ticks::new() };
    let fluid_ticks = if version >= 5 { read_ticks(t.list("PendingFluidTicks"), "Fluid") } else { Ticks::new() };
    let Some(Tag::LongArray(words)) = t.get("BlockStates") else { return None };
    let mut palette: Vec<Compound> = list_compounds(t.list("BlockStatePalette")).cloned().collect();
    let old = version < 5 || data < convert::DATA_VERSION_1_13_2 && data > 0;
    if old || from < DATA_VERSION && convert::fixer_on(from) {
        // The 1.12 table and the later fixes are one datafixer run here.
        let start = if old { data.clamp(1, 1518) } else { from };
        palette = palette.iter().map(|c| convert::update_state(host, c, start)).collect();
    }
    let blocks = Container::from_saved(size.map(i32::abs), container::palette_from(&palette), words.clone());
    let mut r = Region { pos, size, blocks, tiles, entities, block_ticks, fluid_ticks };
    if data < DATA_VERSION {
        convert::post_process(host, &mut r.blocks, &mut r.tiles, data, false);
    }
    Some(r)
}

/// `readDataFromFile`.
pub fn read_data(path: &Path) -> Option<Compound> {
    let c = nbt::read_file(path);
    if c.is_none() {
        msg::error(tr!("litematica.error.schematic_read_from_file_failed.cant_read", absolute(path)));
    }
    c
}

/// `fileFromDirAndName`.
pub fn file_from(dir: &Path, name: &str, kind: FileType) -> PathBuf {
    let mut n = unicode_safe(name);
    if has_illegal(&n) {
        n = safe_file_name(&n);
    }
    if kind == FileType::Litematica && !n.ends_with(EXT) {
        n += EXT;
    }
    dir.join(n)
}

/// `readMetadataAndVersionFromFile`: the metadata, with the schematic and data versions in it.
pub fn read_metadata(dir: &Path, name: &str) -> Option<Metadata> {
    let mut path = dir.join(name);
    let mut kind = FileType::from_file(&path);
    if kind == FileType::Invalid {
        path = file_from(dir, name, FileType::Litematica);
        kind = FileType::from_file(&path);
    }
    if !matches!(kind, FileType::Litematica | FileType::Sponge | FileType::Vanilla | FileType::Schematica) {
        return None;
    }
    let c = read_data(&path)?;
    let mut s = Schematic::empty(Some(path.clone()), kind);
    let ok = match kind {
        FileType::Litematica => {
            let version = c.int_or("Version", -1);
            if !c.has("Version", 3) || !(1..=VERSION).contains(&version) {
                return None;
            }
            s.meta.read(&c.compound("Metadata"));
            s.meta.kind = kind;
            s.meta.version = version;
            s.meta.data_version = c.int_or("MinecraftDataVersion", -1);
            return Some(s.meta);
        }
        FileType::Sponge => s.read_sponge_meta(name, &c),
        FileType::Vanilla => Schematic::vanilla_size(&c).map(|size| s.vanilla_meta(name, &c, size)).is_some(),
        _ => s.schematica_meta(&c).is_some(),
    };
    if !ok {
        return None;
    }
    // `updateMetadataWithFileTime`.
    if let Ok(m) = std::fs::metadata(&path) {
        let ms = |t: std::io::Result<std::time::SystemTime>| {
            t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
        };
        s.meta.created = ms(m.created());
        s.meta.modified = ms(m.modified());
    }
    Some(s.meta)
}
