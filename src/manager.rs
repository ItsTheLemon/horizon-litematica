//! `SchematicPlacementManager` and `SchematicHolder`.
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Instant;

use mod_api::ClientHost;

use crate::cfg::Get;
use crate::malilib::json::Json;
use crate::msg::{self, Kind};
use crate::options::{generic as g, hotkeys as hk, info_overlays as io, visuals as v};
use crate::placement::{Placement, Req};
use crate::pos::{self, Bb, C, Dir, LayerMode, LayerRange, P};
use crate::schematic::{FileType, SchRef, Schematic};
use crate::st::{Mirror, Rotation};
use crate::world::SchematicWorld;

#[derive(Clone, Debug)]
pub struct Part {
    pub placement: u32,
    pub region: String,
    pub bb: Bb,
}

/// What other parts of the mod must do after a change here.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// `DataManager.setMaterialList(null)`.
    Selected,
    Removed(u32),
    Changed(u32),
}

#[derive(Default)]
pub struct Manager {
    pub schematics: Vec<SchRef>,
    pub list: Vec<Placement>,
    pub selected: Option<u32>,
    pub world: SchematicWorld,
    pub events: Vec<Event>,
    touching: HashMap<C, Vec<u32>>,
    parts: HashMap<C, Vec<Part>>,
    pre: HashSet<C>,
    /// Chunks to build once the client has them.
    queue: HashSet<C>,
    /// The client's loaded chunks, as last seen.
    pub loaded: HashSet<C>,
    last_check: Option<Instant>,
}

pub fn same(a: &SchRef, b: &SchRef) -> bool {
    Arc::ptr_eq(a, b)
}

impl Manager {
    // --- SchematicHolder ---
    pub fn get_or_load(&mut self, host: &dyn ClientHost, file: &Path) -> Option<SchRef> {
        load_into(&mut self.schematics, host, file)
    }
    pub fn add_schematic(&mut self, s: SchRef, duplicates: bool) {
        if !duplicates {
            let file = s.read().unwrap().file.clone();
            if self.schematics.iter().any(|o| same(o, &s) || (file.is_some() && o.read().unwrap().file == file)) {
                return;
            }
        }
        self.schematics.push(s);
    }
    pub fn remove_schematic(&mut self, s: &SchRef) -> bool {
        let n = self.schematics.len();
        self.schematics.retain(|o| !same(o, s));
        if self.schematics.len() == n {
            return false;
        }
        for id in self.placements_of(s) {
            self.remove(id);
        }
        true
    }

    // --- placements ---
    pub fn get(&self, id: u32) -> Option<&Placement> {
        self.list.iter().find(|p| p.id == id)
    }
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Placement> {
        self.list.iter_mut().find(|p| p.id == id)
    }
    pub fn current(&self) -> Option<&Placement> {
        self.get(self.selected?)
    }
    pub fn placements_of(&self, s: &SchRef) -> Vec<u32> {
        self.list.iter().filter(|p| same(&p.schematic, s)).map(|p| p.id).collect()
    }
    pub fn parts_in(&self, c: C) -> &[Part] {
        self.parts.get(&c).map_or(&[], |v| v)
    }
    /// Chunks waiting to be built (`queueRebuild`).
    pub fn waiting(&self) -> usize {
        self.queue.len()
    }
    pub fn touching(&self, c: C) -> usize {
        self.touching.get(&c).map_or(0, |l| l.len())
    }
    pub fn touched_chunks(&self) -> usize {
        self.parts.len()
    }
    pub fn select(&mut self, id: Option<u32>) {
        if id.is_none_or(|i| self.get(i).is_some()) {
            self.selected = id;
            self.events.push(Event::Selected);
        }
    }
    pub fn add(&mut self, p: Placement, layer: &LayerRange, print: bool) -> u32 {
        let (id, name) = (p.id, p.name.clone());
        self.list.push(p);
        self.add_chunks(id);
        crate::status::start_override_delay();
        if self.selected.is_none() {
            self.select(Some(id));
        }
        if print {
            msg::gui(Kind::Success, tr!("litematica.message.schematic_placement_created", name));
            if io::WARN_DISABLED_RENDERING.on() {
                if layer.mode != LayerMode::All {
                    msg::both(Kind::Warning, 5000, tr!("litematica.message.warn.layer_mode_currently_at", layer.mode.display()));
                }
                for (on, key, text) in [
                    (&v::ENABLE_RENDERING, &hk::TOGGLE_ALL_RENDERING, "litematica.message.warn.main_rendering_disabled"),
                    (&v::ENABLE_SCHEMATIC_RENDERING, &hk::TOGGLE_SCHEMATIC_RENDERING, "litematica.message.warn.schematic_rendering_disabled"),
                    (&v::ENABLE_SCHEMATIC_BLOCKS, &hk::TOGGLE_SCHEMATIC_BLOCK_RENDERING, "litematica.message.warn.schematic_blocks_rendering_disabled"),
                ] {
                    if !on.on() {
                        let keys = key.s().replace(',', " + ");
                        msg::both(Kind::Warning, 8000, tr!(text, on.name, key.name, keys));
                    }
                }
            }
        }
        id
    }
    pub fn remove(&mut self, id: u32) -> bool {
        if self.selected == Some(id) {
            self.select(None);
        }
        let Some(i) = self.list.iter().position(|p| p.id == id) else { return false };
        self.events.push(Event::Removed(id));
        self.remove_chunks(id);
        let p = self.list.remove(i);
        p.free_color();
        if self.selected.is_none() {
            if let Some(f) = self.list.first().map(|p| p.id) {
                self.select(Some(f));
            }
        }
        true
    }
    pub fn clear(&mut self) {
        // The Java leaves the colours marked as used.
        self.list.clear();
        self.selected = None;
        self.touching.clear();
        self.parts.clear();
        self.pre.clear();
        self.queue.clear();
        self.world.clear();
        self.schematics.clear();
    }

    // --- chunks ---
    fn add_chunks(&mut self, id: u32) {
        let Some(chunks) = self.get(id).map(|p| p.chunks(Req::Placement)) else { return };
        for c in &chunks {
            let l = self.touching.entry(*c).or_default();
            if !l.contains(&id) {
                l.push(id);
            }
            self.update_parts(*c);
        }
        self.queue.extend(chunks);
        self.events.push(Event::Changed(id));
    }
    fn remove_chunks(&mut self, id: u32) {
        let Some(chunks) = self.get(id).map(|p| p.chunks(Req::Any)) else { return };
        for c in chunks {
            self.leave(c, id);
        }
        self.events.push(Event::Changed(id));
    }
    /// Takes the placement out of a chunk, which is unloaded or built again without it.
    fn leave(&mut self, c: C, id: u32) {
        let empty = self.touching.get_mut(&c).is_none_or(|l| {
            l.retain(|i| *i != id);
            l.is_empty()
        });
        self.update_parts(c);
        if empty {
            self.touching.remove(&c);
            self.queue.remove(&c);
            self.world.unload(c);
        } else {
            self.queue.insert(c);
        }
    }
    fn update_parts(&mut self, c: C) {
        self.parts.remove(&c);
        let mut out = vec![];
        for id in self.touching.get(&c).into_iter().flatten() {
            let Some(p) = self.get(*id).filter(|p| p.matches(Req::Rendering)) else { continue };
            out.extend(p.boxes_in_chunk(c, Req::Placement).into_iter().map(|(region, bb)| Part { placement: *id, region, bb }));
        }
        if !out.is_empty() {
            self.parts.insert(c, out);
        }
    }
    /// `onPrePlacementChange`, the change, `onPostPlacementChange`.
    pub fn change(&mut self, id: u32, f: impl FnOnce(&mut Placement)) {
        let Some(p) = self.get_mut(id) else { return };
        let mut pre = p.chunks(Req::Placement);
        f(p);
        p.check_modified();
        p.update_enclosing();
        let post = p.chunks(Req::Placement);
        pre.retain(|c| !post.contains(c));
        for c in pre {
            self.leave(c, id);
        }
        for c in &post {
            let l = self.touching.entry(*c).or_default();
            if !l.contains(&id) {
                l.push(id);
            }
            self.update_parts(*c);
        }
        self.queue.extend(post);
        self.events.push(Event::Changed(id));
    }
    /// `canProcessChunk`: the schematic chunk stands and no rebuild of it is waiting.
    pub fn settled(&self, c: C) -> bool {
        self.world.has(c) && !self.world.is_pending(c) && !self.queue.contains(&c)
    }
    pub fn mark(&mut self, c: C) {
        if self.touching.contains_key(&c) {
            self.queue.insert(c);
        }
    }
    pub fn mark_placement(&mut self, id: u32) {
        if let Some(p) = self.get(id).filter(|p| p.enabled) {
            let chunks = p.chunks(Req::Placement);
            self.queue.extend(chunks);
        }
    }
    pub fn mark_schematic(&mut self, s: &SchRef) {
        for id in self.placements_of(s) {
            self.mark_placement(id);
        }
    }
    /// `onToggleMainRendering`.
    pub fn on_main_rendering(&mut self, on: bool) {
        for id in self.list.iter().map(|p| p.id).collect::<Vec<_>>() {
            if on { self.add_chunks(id) } else { self.remove_chunks(id) }
        }
    }
    /// Once a tick: chunks the client gained or lost, then the queue.
    pub fn tick(&mut self, loaded: HashSet<C>, y: (i32, i32)) {
        let all = g::LOAD_ENTIRE_SCHEMATICS.on();
        if (self.world.min_y, self.world.max_y) != y {
            (self.world.min_y, self.world.max_y) = y;
            self.queue.extend(self.touching.keys().copied());
        }
        if !self.touching.is_empty() {
            for c in loaded.difference(&self.loaded) {
                if self.touching.contains_key(c) {
                    self.queue.insert(*c);
                }
            }
            if !all {
                for c in self.loaded.difference(&loaded) {
                    self.world.unload(*c);
                }
            }
            // `PlacementManagerTaskFixer`, every seven seconds.
            if self.last_check.is_none_or(|t| t.elapsed().as_secs() >= 7) {
                self.last_check = Some(Instant::now());
                if v::ENABLE_RENDERING.on() {
                    let missing: Vec<C> = self.touching.keys().filter(|c| (all || loaded.contains(c)) && !self.world.has(**c) && !self.world.is_pending(**c)).copied().collect();
                    self.queue.extend(missing);
                }
            }
        }
        self.loaded = loaded;
        self.world.poll();
        let ready: Vec<C> = self.queue.iter().filter(|c| all || self.loaded.contains(c)).copied().collect();
        for c in ready {
            self.queue.remove(&c);
            let list: Vec<Placement> = self.touching.get(&c).into_iter().flatten().filter_map(|id| self.get(*id)).filter(|p| p.enabled).cloned().collect();
            if list.is_empty() {
                self.world.unload(c);
            } else {
                self.world.rebuild(c, list);
            }
        }
    }

    // --- changes the screens and hotkeys make ---
    fn unlocked(&self, id: u32) -> bool {
        let Some(p) = self.get(id) else { return false };
        if p.locked {
            msg::gui_or_bar(Kind::Error, tr!("litematica.message.placement.cant_modify_is_locked"));
        }
        !p.locked
    }
    pub fn set_origin(&mut self, id: u32, o: P) {
        if self.unlocked(id) {
            let p = self.get(id).unwrap();
            let o = pos::locked(p.origin, o, p.lock_mask);
            if o != p.origin {
                self.change(id, |p| p.origin = o);
            }
        }
    }
    pub fn set_rotation(&mut self, id: u32, r: Rotation) {
        if self.unlocked(id) && self.get(id).unwrap().rotation != r {
            self.change(id, |p| p.rotation = r);
        }
    }
    pub fn set_mirror(&mut self, id: u32, m: Mirror) {
        if self.unlocked(id) && self.get(id).unwrap().mirror != m {
            self.change(id, |p| p.mirror = m);
        }
    }
    pub fn set_enabled(&mut self, id: u32, on: bool) {
        if self.get(id).is_some_and(|p| p.enabled != on) {
            self.change(id, |p| p.enabled = on);
        }
    }
    pub fn set_render(&mut self, id: u32, on: bool) {
        if self.get(id).is_some_and(|p| p.render != on) {
            self.change(id, |p| p.render = on);
        }
    }
    pub fn toggle_ignore_entities(&mut self, id: u32) {
        self.change(id, |p| p.ignore_entities = !p.ignore_entities);
    }
    pub fn toggle_enclosing(&mut self, id: u32) {
        if let Some(p) = self.get_mut(id) {
            p.render_enclosing = !p.render_enclosing;
            p.update_enclosing();
        }
    }
    pub fn reset_subs(&mut self, id: u32) {
        if self.unlocked(id) {
            self.change(id, |p| p.reset_subs());
        }
    }
    /// A change to one sub-region; `locked_ok` for those Java allows on a locked placement.
    pub fn change_sub(&mut self, id: u32, name: &str, locked_ok: bool, f: impl FnOnce(&mut crate::placement::Sub)) {
        if (locked_ok || self.unlocked(id)) && self.get(id).is_some_and(|p| p.subs.contains_key(name)) {
            self.change(id, |p| f(p.subs.get_mut(name).unwrap()));
        }
    }
    pub fn move_sub_to(&mut self, id: u32, name: &str, world: P) {
        let Some(p) = self.get(id) else { return };
        let rel = pos::untransform(pos::sub(world, p.origin), p.mirror, p.rotation);
        self.change_sub(id, name, false, |s| s.set_pos(rel));
    }
    pub fn set_subs_enabled(&mut self, id: u32, on: bool, names: &[String]) {
        self.change(id, |p| {
            for n in names {
                if let Some(s) = p.subs.get_mut(n) {
                    s.enabled = on;
                }
            }
        });
    }
    /// `setPositionOfCurrentSelectionTo`.
    pub fn move_current_to(&mut self, at: P) {
        let Some(id) = self.selected else { return };
        if !self.unlocked(id) {
            return;
        }
        let p = self.get(id).unwrap();
        if p.selected_sub().is_some() {
            let name = p.selected_sub.clone().unwrap();
            self.move_sub_to(id, &name, at);
            msg::gui_or_bar(Kind::Success, tr!("litematica.message.placement.moved_subregion_to", pos::text(at)));
        } else {
            let old = p.origin;
            self.set_origin(id, at);
            if self.get(id).unwrap().origin != old {
                msg::gui_or_bar(Kind::Success, tr!("litematica.message.placement.moved_placement_origin", pos::text(old), pos::text(at)));
            }
        }
    }
    /// `nudgePositionOfCurrentSelection`.
    pub fn nudge(&mut self, d: Dir, n: i32) {
        let Some(id) = self.selected else { return };
        if !self.unlocked(id) {
            return;
        }
        let p = self.get(id).unwrap();
        if let Some(s) = p.selected_sub() {
            let old = pos::add(pos::transform(s.pos, p.mirror, p.rotation), p.origin);
            let name = p.selected_sub.clone().unwrap();
            self.move_sub_to(id, &name, pos::step(old, d, n));
        } else {
            let o = pos::step(p.origin, d, n);
            self.set_origin(id, o);
        }
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::Obj(vec![]);
        if self.list.is_empty() {
            return o;
        }
        let (mut arr, mut index, mut valid) = (vec![], 0, false);
        for p in self.list.iter().filter(|p| p.save) {
            if let Some(j) = p.to_json() {
                arr.push(j);
                if self.selected == Some(p.id) {
                    valid = true;
                } else if !valid {
                    index += 1;
                }
            }
        }
        o.set("placements", Json::Arr(arr));
        if valid {
            o.set("selected", Json::n(index));
            o.set("origin_selected", Json::Bool(true));
        }
        o
    }
    pub fn load_json(&mut self, host: &dyn ClientHost, o: &Json) {
        self.clear();
        let Some(arr) = o.arr("placements") else { return };
        for e in arr {
            let mut held = std::mem::take(&mut self.schematics);
            let p = Placement::from_json(e, &mut |f| load_into(&mut held, host, f));
            self.schematics = held;
            if let Some(p) = p {
                self.add(p, &LayerRange::default(), false);
            }
        }
        if let Some(p) = o.int("selected").and_then(|i| self.list.get(usize::try_from(i).ok()?)) {
            self.selected = Some(p.id);
        }
    }
}

fn load_into(list: &mut Vec<SchRef>, host: &dyn ClientHost, file: &Path) -> Option<SchRef> {
    if !file.is_file() {
        log::warn!("SchematicHolder#getOrLoad(): file is NULL or is unreadable; please correct this when attempting to load files.");
        return None;
    }
    if let Some(s) = list.iter().find(|s| s.read().unwrap().file.as_deref() == Some(file)) {
        return Some(s.clone());
    }
    let (dir, name) = (file.parent()?, file.file_name()?.to_string_lossy().to_string());
    let s = Schematic::create_from_file(host, dir, &name, FileType::from_file(file))?;
    let s = Arc::new(RwLock::new(s));
    list.push(s.clone());
    Some(s)
}
