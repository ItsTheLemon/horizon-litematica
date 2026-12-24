//! `TaskPasteSchematicPerChunkCommand` and `TaskPasteSchematicSetblockToMcfunction`.
use std::collections::HashMap;
use std::io::Write;
use std::time::Instant;

use super::{Phase, Task, Work, strict};
use crate::app;
use crate::cfg::Get;
use crate::msg::{self, Kind as Msg};
use crate::native_api::{Click, Native};
use crate::nbt::{Compound, Tag};
use crate::options::generic as g;
use crate::placement::Placement;
use crate::placing::Replace;
use crate::pos::{self, Bb, C, Dir, LayerRange, P};
use crate::st::St;
use crate::world::SChunk;

pub const FILE_LINES: i32 = 64000;
/// Waits for the next tick before the commands after it.
const DELAY: &str = "<TICK_DELAY>";
const MAX_COMMAND: usize = 255;
/// `Inventory.SLOT_OFFHAND`.
const OFFHAND: usize = 40;

pub struct CommandFile {
    base: String,
    index: i32,
    lines: i32,
    out: Option<std::io::BufWriter<std::fs::File>>,
}
impl CommandFile {
    fn next(&mut self) {
        self.out = None;
        let path = app::config_dir().join(format!("{}{:02}.mcfunction", self.base, self.index));
        if let Ok(f) = std::fs::File::create(path) {
            self.out = Some(std::io::BufWriter::new(f));
            self.index += 1;
            self.lines = 0;
        }
    }
}

pub struct CommandPaste {
    pub list: Vec<Placement>,
    pub range: LayerRange,
    pub file: Option<CommandFile>,
    changed_only: bool,
    replace: Replace,
    ignore_entities: bool,
    nbt: String,
    max_volume: i32,
    use_fill: bool,
    /// The blocks still to look at, without the fill command.
    next: Option<(Bb, i64)>,
    entities: Vec<Compound>,
    volumes: Vec<Volume>,
    placed: HashMap<P, Instant>,
    fills: i32,
    setblocks: i32,
}
/// A box of one state: its corner and the last block's offset.
#[derive(Clone, Copy)]
struct Volume {
    at: P,
    off: P,
}

impl CommandPaste {
    pub fn new(list: Vec<Placement>, range: LayerRange, changed_only: bool, to_file: bool) -> Self {
        let file = to_file.then(|| {
            let mut f = CommandFile { base: format!("paste_commands_{}_", crate::date::date("yyyy-MM-dd_HH-mm-ss")), index: 1, lines: 0, out: None };
            f.next();
            f
        });
        Self {
            list,
            range,
            file,
            changed_only,
            replace: Replace::read(&g::PASTE_REPLACE_BEHAVIOR),
            ignore_entities: g::PASTE_IGNORE_ENTITIES.on(),
            nbt: g::PASTE_NBT_BEHAVIOR.s(),
            max_volume: g::COMMAND_FILL_MAX_VOLUME.i(),
            use_fill: g::PASTE_USE_FILL_COMMAND.on(),
            next: None,
            entities: vec![],
            volumes: vec![],
            placed: HashMap::new(),
            fills: 0,
            setblocks: 0,
        }
    }
    /// One line of the command file; false when it could not be written.
    pub fn write(&mut self, command: &str) -> bool {
        let Some(f) = &mut self.file else { return true };
        if f.out.is_none() || f.lines > FILE_LINES {
            f.next();
        }
        let Some(out) = &mut f.out else { return false };
        if let Err(e) = writeln!(out, "{command}") {
            log::error!("Exception while writing paste commands to file: {e}");
            return false;
        }
        f.lines += 1;
        true
    }
    pub fn close(&mut self) {
        if let Some(f) = &mut self.file {
            f.out = None;
        }
    }
    pub fn message(&self, world_edit: bool) -> String {
        if world_edit {
            tr!("litematica.message.schematic_pasted_using_world_edit", self.setblocks + self.fills)
        } else if self.use_fill {
            tr!("litematica.message.schematic_pasted_using_fill_and_setblock", self.fills, self.setblocks)
        } else {
            tr!("litematica.message.schematic_pasted_using_setblock", self.setblocks)
        }
    }
    fn should_set(&self, s: St, client: St) -> bool {
        if s.has_block_entity() && g::PASTE_IGNORE_BE_ENTIRELY.on() {
            return false;
        }
        if (s.is_air() && client.is_air()) || (self.changed_only && s == client) {
            return false;
        }
        self.replace.allows(client, s)
    }
}

fn is_leaves(s: St) -> bool {
    s.id().ends_with("leaves")
}
fn is_sign(s: St) -> bool {
    s.id().ends_with("_sign")
}
fn persistent(s: St) -> St {
    if is_leaves(s) && g::PASTE_ALWAYS_USE_PERSISTENT.on() && s.get("persistent") == Some("false") { s.with("persistent", "true") } else { s }
}
/// `be.saveWithoutMetadata`.
fn bare(tile: &Compound) -> Compound {
    let mut n = tile.clone();
    for k in ["id", "x", "y", "z", "keepPacked"] {
        n.remove(k);
    }
    n
}
/// Whether a text component shows anything.
fn has_text(t: &Tag) -> bool {
    match t {
        Tag::String(_) => !t.as_str().unwrap_or("").is_empty(),
        Tag::List(..) => t.items().iter().any(has_text),
        Tag::Compound(c) => ["text", "translate", "keybind", "selector", "score", "nbt", "object"].iter().any(|k| c.get(k).is_some_and(|v| v.as_str() != Some(""))) || c.get("extra").is_some_and(has_text),
        _ => false,
    }
}

impl Task {
    fn paste_work(&mut self) -> &mut CommandPaste {
        match &mut self.work {
            Work::Commands(p) => p,
            _ => unreachable!(),
        }
    }
    fn queue(&mut self, c: String) {
        self.phases.queue.push_back(c);
    }
    fn schematic_chunk(c: C) -> Option<std::sync::Arc<SChunk>> {
        app::lock().manager.world.chunks.get(&c).cloned()
    }

    pub(super) fn next_box(&mut self, game: &mut dyn Native, c: C) {
        let Some(b) = self.boxes.get(&c).and_then(|l| l.first()).copied() else {
            self.phases.at = None;
            self.phases.phase = Phase::Chunks;
            return;
        };
        self.phases.at = Some(b);
        let _ = game;
        if self.paste_work().use_fill {
            let Some(chunk) = Self::schematic_chunk(c) else { return };
            let p = self.paste_work();
            p.volumes = volumes(&chunk, &b, p.replace);
            p.volumes.reverse();
        } else {
            self.paste_work().next = Some((b, 0));
        }
        self.phases.phase = Phase::Blocks;
    }
    fn box_done(&mut self, game: &mut dyn Native) {
        let (Some(c), Some(b)) = (self.phases.chunk, self.phases.at.take()) else { return };
        if let Some(l) = self.boxes.get_mut(&c)
            && let Some(i) = l.iter().position(|x| *x == b)
        {
            l.remove(i);
        }
        let p = self.paste_work();
        p.next = None;
        p.entities.clear();
        if self.boxes.get(&c).is_none_or(Vec::is_empty) { self.chunk_done(c) } else { self.next_box(game, c) }
    }
    fn to_entities(&mut self, game: &mut dyn Native) {
        if self.paste_work().ignore_entities {
            self.box_done(game);
            return;
        }
        let Some(b) = self.phases.at else { return };
        let mut list = app::lock().manager.world.entities_in(&b);
        list.reverse();
        self.paste_work().entities = list;
        self.phases.phase = Phase::Entities;
    }

    fn send_waiting(&mut self, game: &mut dyn Native) {
        while self.phases.sent < self.phases.limit
            && let Some(c) = self.phases.queue.pop_front()
        {
            if c == DELAY {
                self.phases.sent = self.phases.limit;
            } else {
                self.send(game, &c);
            }
        }
    }
    fn room(&self) -> bool {
        (self.phases.queue.len() as i32) < self.phases.limit
    }
    pub(super) fn paste_blocks(&mut self, game: &mut dyn Native) {
        let Some(c) = self.phases.chunk else { return };
        let Some(chunk) = Self::schematic_chunk(c) else { return };
        if self.paste_work().use_fill {
            while self.room()
                && let Some(v) = self.paste_work().volumes.pop()
            {
                self.fill_volume(game, v, &chunk);
            }
            self.send_waiting(game);
            if self.paste_work().volumes.is_empty() && self.phases.queue.is_empty() {
                self.to_entities(game);
            }
            return;
        }
        let ignore = g::PASTE_IGNORE_CMD_LIMIT.on();
        while self.room() && (!ignore || self.phases.sent < self.phases.limit) {
            let Some((b, i)) = self.paste_work().next else { break };
            if i >= b.volume() {
                break;
            }
            self.paste_work().next = Some((b, i + 1));
            // `BlockPos.betweenClosed`: x runs fastest, then y, then z.
            let (w, h) = (i64::from(b.max[0] - b.min[0] + 1), i64::from(b.max[1] - b.min[1] + 1));
            let p = [b.min[0] + (i % w) as i32, b.min[1] + (i / w % h) as i32, b.min[2] + (i / w / h) as i32];
            self.paste_block(game, p, &chunk, ignore);
        }
        self.send_waiting(game);
        if self.paste_work().next.is_none_or(|(b, i)| i >= b.volume()) && self.phases.queue.is_empty() {
            self.to_entities(game);
        }
    }
    pub(super) fn paste_entities(&mut self, game: &mut dyn Native) {
        while self.room()
            && let Some(e) = self.paste_work().entities.pop()
        {
            self.summon(game, &e);
        }
        self.send_waiting(game);
        if self.paste_work().entities.is_empty() && self.phases.queue.is_empty() {
            self.box_done(game);
        }
    }

    /// `ignore`: the commands of a block with data go out at once, past the limit.
    fn put(&mut self, game: &mut dyn Native, command: String, now: bool) {
        if now { self.send(game, &command) } else { self.queue(command) }
    }
    fn paste_block(&mut self, game: &mut dyn Native, p: P, chunk: &SChunk, ignore: bool) {
        let s = chunk.get(p);
        let client = game.world_state(p);
        if !self.paste_work().should_set(s, client) {
            return;
        }
        let tile = chunk.tiles.get(&p);
        if !self.phases.world_edit && (is_sign(s) || is_leaves(s)) {
            if is_sign(s) { self.paste_sign(game, p, s, tile) } else { self.setblock(game, p, persistent(s), false) }
            return;
        }
        let nbt = self.paste_work().nbt.clone();
        match tile {
            Some(t) if nbt != "none" && !self.phases.world_edit => {
                if nbt == "place_data_modify" {
                    self.data_modify(game, p, s, t, ignore);
                } else if nbt == "place_clone" {
                    self.place_clone(game, p, s, t, ignore);
                }
            }
            _ => self.setblock(game, p, s, false),
        }
    }
    fn setblock(&mut self, game: &mut dyn Native, [x, y, z]: P, s: St, now: bool) {
        if self.phases.world_edit {
            self.put(game, format!("/pos1 {x},{y},{z}"), now);
            self.put(game, format!("/pos2 {x},{y},{z}"), now);
            self.put(game, format!("/set {}", s.text()), now);
        } else {
            self.put(game, format!("{} {x} {y} {z} {}{}", g::COMMAND_NAME_SETBLOCK.s(), s.text(), strict()), now);
        }
        self.paste_work().setblocks += 1;
    }
    fn paste_sign(&mut self, game: &mut dyn Native, p: P, s: St, tile: Option<&Compound>) {
        let [x, y, z] = p;
        let name = g::COMMAND_NAME_SETBLOCK.s();
        let plain = |n: &str| format!("{name} {x} {y} {z} {}{n}{}", s.text(), strict());
        let Some(t) = tile else {
            self.queue(plain(""));
            self.paste_work().setblocks += 1;
            return;
        };
        let mut n = bare(t);
        for side in ["front_text", "back_text"] {
            let mut text = n.compound(side);
            if !text.list("messages").iter().any(has_text) {
                n.remove(side);
                continue;
            }
            if !text.bool_or("has_glowing_text", false) {
                text.remove("has_glowing_text");
            }
            if text.str_or("color", "black") == "black" {
                text.remove("color");
            }
            n.put(side, Tag::Compound(text));
        }
        if !n.bool_or("is_waxed", false) {
            n.remove("is_waxed");
        }
        n.remove("components");
        let whole = plain(&n.snbt());
        if whole.encode_utf16().count() <= MAX_COMMAND {
            self.queue(whole);
            self.paste_work().setblocks += 1;
            return;
        }
        let mut base = Compound::new();
        if let Some(w) = n.get("is_waxed") {
            base.put("is_waxed", w.clone());
        }
        let sides: Vec<String> = ["front_text", "back_text"]
            .iter()
            .filter_map(|k| {
                let mut v = String::new();
                n.get(k)?.snbt(&mut v);
                Some(format!("data modify block {x} {y} {z} {k} set value {v}"))
            })
            .collect();
        if sides.iter().any(|c| c.encode_utf16().count() > MAX_COMMAND) {
            self.data_modify(game, p, s, t, false);
            return;
        }
        self.queue(plain(&base.snbt()));
        for c in sides {
            self.queue(DELAY.into());
            self.queue(c);
        }
        self.paste_work().setblocks += 1;
    }
    /// `setDataViaDataModify`: the block is placed near the player with its data, which is then copied over key by key.
    fn data_modify(&mut self, game: &mut dyn Native, p: P, s: St, tile: &Compound, now: bool) {
        let Some(from) = self.place_picked(game, s, tile) else { return };
        self.setblock(game, p, s, now);
        let n = bare(tile);
        for k in n.keys() {
            self.put(game, DELAY.into(), now);
            self.put(game, format!("data modify block {} {} {} {k} set from block {} {} {} {k}", p[0], p[1], p[2], from[0], from[1], from[2]), now);
        }
        self.clear_picked(game, from, now);
    }
    fn place_clone(&mut self, game: &mut dyn Native, p: P, s: St, tile: &Compound, now: bool) {
        let Some(f) = self.place_picked(game, s, tile) else { return };
        let c = format!("{} {} {} {} {} {} {} {} {} {}{}", g::COMMAND_NAME_CLONE.s(), f[0], f[1], f[2], f[0], f[1], f[2], p[0], p[1], p[2], strict());
        self.put(game, c, now);
        self.clear_picked(game, f, now);
    }
    fn clear_picked(&mut self, game: &mut dyn Native, f: P, now: bool) {
        self.put(game, format!("{} {} {} {} air{}", g::COMMAND_NAME_SETBLOCK.s(), f[0], f[1], f[2], strict()), now);
    }
    fn place_picked(&mut self, game: &mut dyn Native, s: St, tile: &Compound) -> Option<P> {
        let me = game.host().local_player()?.entity().position(game.host())?;
        let reach = crate::pick::reach(game.host());
        let at = self.free_spot(game, me, 4, reach)?;
        let stack = game.with_tile(&game.clone_item(s, None)?, tile);
        game.put_in_slot(OFFHAND, Some(&stack));
        game.use_on(true, Click { pos: at, side: Dir::Up, at: at.map(|v| f64::from(v) + 0.5) });
        self.paste_work().placed.insert(at, Instant::now());
        game.put_in_slot(OFFHAND, None);
        Some(at)
    }
    /// `findEmptyNearbyPosition`.
    fn free_spot(&mut self, game: &dyn Native, c: [f64; 3], radius: i32, reach: f64) -> Option<P> {
        let ry = radius.min(2);
        let empty = |p: P| game.world_state(p).is_air() && Dir::ALL.iter().all(|d| game.world_state(pos::step(p, *d, 1)).is_air());
        for y in -ry..=ry {
            for z in -radius..=radius {
                for x in -radius..=radius {
                    if f64::from(x * x + y * y + z * z) > reach * reach {
                        continue;
                    }
                    if x.abs() < 2 && z.abs() < 2 {
                        continue;
                    }
                    let p = [c[0] + f64::from(x), c[1] + f64::from(y), c[2] + f64::from(z)].map(|v| v.floor() as i32);
                    // Two seconds before the same place is tried again.
                    if self.paste_work().placed.get(&p).is_some_and(|t| t.elapsed().as_secs() < 2) {
                        continue;
                    }
                    if empty(p) {
                        return Some(p);
                    }
                }
            }
        }
        None
    }

    fn summon(&mut self, game: &mut dyn Native, e: &Compound) {
        let id = e.str_or("id", "").to_string();
        let Some([x, y, z]) = e.vec3d("Pos") else { return };
        if id.is_empty() || self.phases.at.is_some_and(|b| !b.contains([x, y, z].map(|v| v.floor() as i32))) {
            return;
        }
        let base = format!("{} {id} {x:.6} {y:.6} {z:.6}", g::COMMAND_NAME_SUMMON.s());
        if !matches!(id.as_str(), "minecraft:item_frame" | "minecraft:glow_item_frame") {
            self.queue(base);
            return;
        }
        let facing = e.int_or("Facing", 0);
        let facing_tag = format!("{{Facing:{facing}b}}");
        let item = e.compound("Item");
        if item.is_empty() {
            self.queue(format!("{base} {facing_tag}"));
            return;
        }
        let len = |s: &str| s.encode_utf16().count();
        let with = |n: &Compound| format!("{base} {{Facing:{facing}b,Item:{}}}", n.snbt());
        let full = with(&item);
        if len(&full) <= MAX_COMMAND {
            self.queue(full);
            return;
        }
        let _ = game;
        let item_id = item.str_or("id", "").to_string();
        let mut visual = Compound::new();
        let mut shown = format!("{base} {facing_tag}");
        if !item_id.is_empty() {
            visual.put_str("id", item_id.as_str());
            shown = with(&visual);
            let all = item.compound("components");
            let mut kept = Compound::new();
            for key in ["minecraft:custom_name", "minecraft:dyed_color"] {
                let Some(v) = all.get(key) else { continue };
                kept.put(key, v.clone());
                visual.put("components", Tag::Compound(kept.clone()));
                let test = with(&visual);
                if len(&test) <= MAX_COMMAND {
                    shown = test;
                } else {
                    kept.remove(key);
                }
            }
        }
        let data = format!("data modify entity @e[type=item_frame,x={x:.6},y={y:.6},z={z:.6},distance=..0.1,limit=1] Item set value {}", item.snbt());
        if !item_id.is_empty() && len(&data) <= MAX_COMMAND {
            self.queue(shown);
            self.queue(DELAY.into());
            self.queue(data);
        } else {
            log::error!("handleSummonItemFrame: Split command failed. NBT too large for command; using a fallback (visual only) item!");
            self.queue(shown);
        }
    }

    fn fill_volume(&mut self, game: &mut dyn Native, v: Volume, chunk: &SChunk) {
        if v.off == [0; 3] && !g::PASTE_ALWAYS_USE_FILL.on() {
            self.paste_block(game, v.at, chunk, false);
            return;
        }
        let s = persistent(chunk.get(v.at));
        let b = Bb { min: v.at, max: pos::add(v.at, v.off) };
        let max = self.paste_work().max_volume;
        let layer = (b.max[0] - b.min[0] + 1) * (b.max[2] - b.min[2] + 1);
        if layer * (b.max[1] - b.min[1] + 1) <= max || self.phases.world_edit {
            self.queue_fill(&b, s);
            return;
        }
        let height = max / layer;
        if height < 1 {
            msg::show(Msg::Error, "Error: Calculated single box height was less than 1 block".into());
            return;
        }
        let mut y = b.min[1];
        while y <= b.max[1] {
            let top = (y + height - 1).min(b.max[1]);
            self.queue_fill(&Bb { min: [b.min[0], y, b.min[2]], max: [b.max[0], top, b.max[2]] }, s);
            y += height;
        }
    }
    fn queue_fill(&mut self, b: &Bb, s: St) {
        let ([x, y, z], [a, h, c]) = (b.min, b.max);
        if self.phases.world_edit {
            self.queue(format!("/pos1 {x},{y},{z}"));
            self.queue(format!("/pos2 {a},{h},{c}"));
            self.queue(format!("/set {}", s.text()));
        } else {
            let replace = self.paste_work().replace;
            let air = if replace == Replace::None || (replace == Replace::WithNonAir && s.is_air()) { " replace air" } else { "" };
            self.queue(format!("{} {x} {y} {z} {a} {h} {c} {}{air}{}", g::COMMAND_NAME_FILL.s(), s.text(), strict()));
        }
        self.paste_work().fills += 1;
    }
}

/// `generateFillVolumes`: strips along x, joined along z, then upwards.
fn volumes(chunk: &SChunk, b: &Bb, replace: Replace) -> Vec<Volume> {
    let alone_be = g::PASTE_IGNORE_BE_IN_FILL.on() && g::PASTE_NBT_BEHAVIOR.s() != "none";
    let no_be = g::PASTE_IGNORE_BE_ENTIRELY.on();
    let (h, min_y) = (b.max[1] - b.min[1] + 1, b.min[1]);
    // Each cell: how far it reaches in x and z.
    let mut work = vec![(0i32, 0i32); (16 * 16 * h) as usize];
    let at = |x: i32, y: i32, z: i32| (((y - min_y) << 8) | (z << 4) | x) as usize;
    let get = |x: i32, y: i32, z: i32| chunk.get([(b.min[0] & !15) + x, y, (b.min[2] & !15) + z]);
    let (x0, x1, z0, z1) = (b.min[0] & 15, b.max[0] & 15, b.min[2] & 15, b.max[2] & 15);
    for y in b.min[1]..=b.max[1] {
        for z in z0..=z1 {
            let mut x = x0;
            while x <= x1 {
                let s = get(x, y, z);
                if s.is_air() && replace != Replace::All {
                    x += 1;
                    continue;
                }
                if s.has_block_entity() && (alone_be || no_be) {
                    if alone_be {
                        work[at(x, y, z)] = (1, 0);
                    }
                    x += 1;
                    continue;
                }
                let mut n = 1;
                while x + n <= x1 && get(x + n, y, z) == s {
                    n += 1;
                }
                work[at(x, y, z)] = (n, 0);
                x += n;
            }
        }
    }
    let joins = |s: St| !alone_be || !s.has_block_entity();
    for y in b.min[1]..=b.max[1] {
        for x in x0..=x1 {
            let mut z = z0;
            while z <= z1 {
                let (n, _) = work[at(x, y, z)];
                if n == 0 {
                    z += 1;
                    continue;
                }
                let s = get(x, y, z);
                let mut strips = 1;
                if joins(s) {
                    while z + strips <= 15 && work[at(x, y, z + strips)] == (n, 0) && get(x, y, z + strips) == s {
                        work[at(x, y, z + strips)] = (0, 0);
                        strips += 1;
                    }
                }
                work[at(x, y, z)] = (n, strips);
                z += strips;
            }
        }
    }
    let mut out = vec![];
    for x in x0..=x1 {
        for z in z0..=z1 {
            let mut y = b.min[1];
            while y <= b.max[1] {
                let size = work[at(x, y, z)];
                if size == (0, 0) {
                    y += 1;
                    continue;
                }
                let s = get(x, y, z);
                let mut layers = 1;
                if joins(s) {
                    while y + layers <= b.max[1] && work[at(x, y + layers, z)] == size && get(x, y + layers, z) == s {
                        work[at(x, y + layers, z)] = (0, 0);
                        layers += 1;
                    }
                }
                out.push(Volume { at: [(b.min[0] & !15) + x, y, (b.min[2] & !15) + z], off: [size.0 - 1, layers - 1, size.1 - 1] });
                y += layers;
            }
        }
    }
    out
}
