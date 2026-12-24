//! `WorldUtils`' conversions between the schematic files.
use std::path::Path;

use mod_api::ClientHost;

use crate::cfg::Get;
use crate::msg::{self, Kind};
use crate::native_api::Native;
use crate::nbt::{self, Compound, Tag};
use crate::options::generic as g;
use crate::placement::Placement;
use crate::pos::{self, SelBox};
use crate::schematic::world_ops::{Ghost, SaveInfo, shared};
use crate::schematic::{FileType, Schematic, absolute, now_ms, stem};

const ALL: SaveInfo = SaveInfo { visible_only: false, support_blocks: false, ignore_entities: false, from_schematic_world: false };

/// The datafixer runs on everything while a file is converted.
fn always<R>(f: impl FnOnce() -> R) -> R {
    let old = g::DATAFIXER_MODE.s();
    g::DATAFIXER_MODE.put("always");
    let r = f();
    g::DATAFIXER_MODE.put(&old);
    r
}
/// The converting part of `createFromFile` for a schematic of any kind.
pub fn load_any(host: &dyn ClientHost, dir: &Path, name: &str, kind: FileType) -> Option<Schematic> {
    match kind {
        FileType::Litematica => Schematic::create_from_file(host, dir, name, kind),
        FileType::Schematica => match from_schematica(host, dir, name, false) {
            Ok(s) => Some(s),
            Err(_) => None,
        },
        FileType::Sponge => {
            let s = Schematic::create_from_file(host, dir, name, kind);
            if s.is_none() {
                msg::show(Kind::Error, format!("Failed to read the Sponge schematic from '{name}\""));
            }
            s
        }
        FileType::Vanilla => {
            let s = Schematic::create_from_file(host, dir, name, kind);
            if s.is_none() {
                msg::show(Kind::Error, format!("Failed to read the vanilla structure template from '{name}\""));
            }
            s
        }
        _ => None,
    }
}

type Feedback<T> = Result<T, String>;
fn said(key: &str) -> String {
    crate::lang::raw(&format!("litematica.error.schematic_conversion.{key}"))
}

/// `convertSchematicaSchematicToLitematicaSchematic`.
fn from_schematica(host: &dyn ClientHost, dir: &Path, name: &str, ignore_entities: bool) -> Feedback<Schematic> {
    let Some(mut s) = always(|| Schematic::create_from_file(host, dir, name, FileType::Schematica)) else {
        return Err(said("schematic_to_litematica.failed_to_read_schematic"));
    };
    let region = format!("{} (Converted Schematic)", stem(name));
    let old = s.regions.keys().next().cloned();
    if let Some(mut r) = old.and_then(|k| s.regions.remove(&k)) {
        if ignore_entities {
            r.entities.clear();
        }
        s.meta.block_entities = r.tiles.len() as i32;
        s.meta.entities = r.entities.len() as i32;
        s.meta.blocks = r.blocks.counts().iter().filter(|c| !c.0.is_air()).map(|c| c.1 as i32).sum();
        s.regions.insert(region.clone(), r);
    }
    let schema = super::schema::text(s.meta.data_version);
    s.kind = FileType::Litematica;
    s.file = None;
    s.meta.kind = FileType::Litematica;
    s.meta.name = region;
    s.meta.author = author();
    s.meta.description = format!("Converted Schematica Schematic, Schema {schema}");
    s.meta.created = now_ms();
    s.meta.touch();
    Ok(s)
}
fn author() -> String {
    crate::input::USER.lock().unwrap().clone()
}
/// The whole of it as one region, by way of a world it is placed in.
fn as_one(from: Schematic, name: &str, describe: impl Fn(&super::Metadata) -> String) -> Option<Schematic> {
    let meta = from.meta.clone();
    let from = shared(from);
    let size = total_size(&from);
    let w = crate::world::temporary(from);
    let region = stem(name);
    let b = SelBox::new([0; 3], pos::end_from_size(size), region);
    let mut s = Schematic::from_world(&mut Ghost(&w), region, [0; 3], &[b], ALL, "?");
    let known = |t: &str| !t.is_empty() && t != "?";
    s.meta.author = if known(&meta.author) { meta.author.clone() } else { author() };
    s.meta.name = if known(&meta.name) { meta.name.clone() } else { region.into() };
    s.meta.description = describe(&meta);
    s.meta.created = meta.created;
    s.meta.touch();
    Some(s)
}
/// `getTotalSize`.
fn total_size(s: &super::SchRef) -> [i32; 3] {
    let p = Placement::temporary(s, [0; 3]);
    let boxes = p.boxes(crate::placement::Req::Any);
    pos::enclosing(boxes.iter().map(|b| &b.1)).map_or([0; 3], |(a, b)| std::array::from_fn(|i| b[i] - a[i] + 1))
}

/// The import of a file as a `.litematic`, whatever it was; `Err` tells the feedback.
pub fn import(h: &dyn Native, dir: &Path, name: &str, kind: FileType, out: &Path, out_name: &str, ignore_entities: bool, replace: bool) -> Feedback<bool> {
    let host = h.host();
    let s = match kind {
        FileType::Schematica => from_schematica(host, dir, name, ignore_entities)?,
        FileType::Litematica => {
            let Some(mut s) = always(|| Schematic::create_from_file(host, dir, name, kind)) else {
                return Err(said("litematic_to_litematica.failed_to_read_litematic"));
            };
            let (v, data) = (s.meta.version, s.meta.data_version);
            if s.meta.author.is_empty() || s.meta.author == "?" {
                s.meta.author = author();
            }
            if s.meta.name.is_empty() || s.meta.name == "?" {
                s.meta.name = out_name.into();
            }
            s.meta.description = format!("Converted Litematic V{v}, Schema {}", super::schema::text(data));
            s.meta.touch();
            s
        }
        FileType::Sponge | FileType::Vanilla => {
            let sponge = kind == FileType::Sponge;
            let key = if sponge { "sponge_to_litematica.failed_to_read_sponge" } else { "structure_to_litematica.failed_to_read_structure" };
            let Some(s) = always(|| load_any(host, dir, name, kind)) else { return Err(said(key)) };
            let text = |m: &super::Metadata| {
                let schema = super::schema::text(m.data_version);
                if sponge { format!("Converted Sponge V{}, Schema {schema}", m.version) } else { format!("Converted Vanilla Strucutre, Schema {schema}") }
            };
            as_one(s, name, text).ok_or_else(|| said(if sponge { "sponge_to_litematica.failed_to_create_litematic" } else { "structure_to_litematica.failed_to_create_litematic" }))?
        }
        _ => return Ok(false),
    };
    Ok(s.write_to_file(out, out_name, replace))
}

/// `convertLitematicaSchematicToV6LitematicaSchematic`.
pub fn export_v6(h: &dyn Native, dir: &Path, name: &str, out: &Path, out_name: &str, replace: bool) -> Feedback<bool> {
    let host = h.host();
    let Some(v7) = Schematic::create_from_file(host, dir, name, FileType::Litematica) else {
        return Err(said("litematic_to_litematica.failed_to_read_schematic"));
    };
    let mut v6 = Schematic::empty_from(&v7, &author());
    for (n, r) in v7.regions.iter() {
        v6.regions.insert(n.clone(), super::downgrade::region(host, r));
    }
    if v6.write_file_as(out, out_name, replace, true) { Ok(true) } else { Err(said("litematic_to_litematica.failed_to_downgrade_litematic")) }
}

/// `convertLitematicaSchematicToVanillaStructure`: `StructureTemplate.fillFromWorld` and `save`.
pub fn export_structure(h: &dyn Native, dir: &Path, name: &str, out: &Path, out_name: &str, ignore_entities: bool, replace: bool) -> Feedback<bool> {
    let host = h.host();
    let Some(s) = Schematic::create_from_file(host, dir, name, FileType::Litematica) else {
        return Err(said("litematic_to_structure.failed_to_read_litematic"));
    };
    let s = shared(s);
    let size = total_size(&s);
    let w = crate::world::temporary(s);
    let mut lists: [Vec<([i32; 3], crate::st::St, Option<Compound>)>; 3] = Default::default();
    let mut shapes = super::convert::Shapes::new(host);
    for x in 0..size[0] {
        for y in 0..size[1] {
            for z in 0..size[2] {
                let p = [x, y, z];
                let st = w.get(p);
                if st.id() == "structure_void" {
                    continue;
                }
                let tile = w.tile(p).filter(|_| st.has_block_entity()).map(|t| {
                    let mut t = t.clone();
                    for k in ["x", "y", "z"] {
                        t.remove(k);
                    }
                    t
                });
                let kind = if tile.is_some() { 1 } else if shapes.full(st) { 0 } else { 2 };
                lists[kind].push((p, st, tile));
            }
        }
    }
    let ints = |p: [i32; 3]| Tag::list(p.iter().map(|v| Tag::Int(*v)).collect());
    let (mut palette, mut blocks) = (vec![], vec![]);
    for l in &mut lists {
        l.sort_by_key(|(p, ..)| (p[1], p[0], p[2]));
        for (p, st, tile) in l.drain(..) {
            let n = palette.iter().position(|q| *q == st).unwrap_or_else(|| {
                palette.push(st);
                palette.len() - 1
            });
            let mut c = Compound::new();
            c.put("pos", ints(p)).put_int("state", n as i32);
            if let Some(t) = tile {
                c.put("nbt", Tag::Compound(t));
            }
            blocks.push(Tag::Compound(c));
        }
    }
    let mut entities = vec![];
    if !ignore_entities && size.iter().all(|v| *v > 0) {
        for n in w.entities_in(&pos::Bb::of([0; 3], size.map(|v| v - 1))) {
            let at = n.vec3d("Pos").unwrap_or_default();
            let block = if n.str_or("id", "") == "minecraft:painting" { n.pos_array("block_pos") } else { None };
            let mut c = Compound::new();
            c.put("pos", Tag::list(at.iter().map(|v| Tag::Double(*v)).collect()));
            c.put("blockPos", ints(block.unwrap_or_else(|| at.map(|v| v.floor() as i32))));
            c.put("nbt", Tag::Compound(n));
            entities.push(Tag::Compound(c));
        }
    }
    let state = |s: &crate::st::St| {
        let old = s.to_nbt();
        let mut c = Compound::new();
        c.put_str("id", s.name());
        if let Some(p) = old.get("Properties") {
            c.put("properties", p.clone());
        }
        Tag::Compound(c)
    };
    let mut root = Compound::new();
    root.put("size", ints(size));
    root.put("palette", Tag::list(palette.iter().map(state).collect()));
    root.put("blocks", Tag::list(blocks));
    root.put("entities", Tag::list(entities));
    root.put_int("DataVersion", super::convert::DATA_VERSION);

    let file = out.join(if out_name.ends_with(".nbt") { out_name.into() } else { format!("{out_name}.nbt") });
    let _ = std::fs::create_dir_all(out);
    if !out.is_dir() {
        return Err(tr!("litematica.error.schematic_write_to_file_failed.directory_creation_failed", absolute(out)));
    }
    if !replace && file.exists() {
        return Err(tr!("litematica.error.structure_write_to_file_failed.exists", absolute(&file)));
    }
    nbt::write_file(&file, &root).map(|()| true).map_err(|_| tr!("litematica.error.structure_write_to_file_failed.exception", absolute(&file)))
}
