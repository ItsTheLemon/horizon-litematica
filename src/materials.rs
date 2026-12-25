//! `materials/`: what a placement, a schematic, an area or a hand written list needs.
use crate::compat::{HostExt, StackExt};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use mod_api::{ClientHost, ItemKey, ItemStack};

use crate::app::{self, App};
use crate::cfg::Get;
use crate::malilib::json::Json;
use crate::msg::{self, Kind};
use crate::native_api::Native;
use crate::options::{generic as g, visuals as v};
use crate::pick;
use crate::placement::Req;
use crate::pos::{Bb, C, LayerRange};
use crate::schematic::SchRef;
use crate::select::Area;
use crate::st::St;
use crate::tasks::{Count, Task};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sort {
    Name,
    #[default]
    Total,
    Missing,
    Available,
}
const SORTS: [(Sort, &str); 4] = [(Sort::Name, "NAME"), (Sort::Total, "COUNT_TOTAL"), (Sort::Missing, "COUNT_MISSING"), (Sort::Available, "COUNT_AVAILABLE")];

/// Compared and hashed by its item alone.
#[derive(Clone, Debug)]
pub struct Entry {
    pub stack: ItemStack,
    pub total: i32,
    pub missing: i32,
    pub mismatched: i32,
    pub available: i32,
}

#[derive(Clone)]
pub enum Source {
    /// The placement's id and name.
    Placement(u32, String),
    Schematic(SchRef, Vec<String>),
    Area(Box<Area>),
    Custom(String, Option<PathBuf>),
}

pub struct MaterialList {
    pub source: Source,
    ignored: HashSet<ItemKey>,
    all: Vec<Entry>,
    pre: Vec<usize>,
    filtered: Vec<usize>,
    pub sort: Sort,
    /// `BlockInfoListType.RENDER_LAYERS`.
    pub layers: bool,
    pub reverse: bool,
    pub hide_available: bool,
    pub multiplier: i32,
    pub total: i64,
    pub missing: i64,
    pub mismatched: i64,
    /// Changes with every `setMaterialListEntries`, for an open screen to notice.
    pub revision: u32,
}
pub type List = Arc<Mutex<MaterialList>>;
pub fn open(l: &List) -> MutexGuard<'_, MaterialList> {
    l.lock().unwrap_or_else(|e| e.into_inner())
}

impl MaterialList {
    fn new(source: Source) -> Self {
        Self {
            source,
            ignored: HashSet::new(),
            all: vec![],
            pre: vec![],
            filtered: vec![],
            sort: Sort::Total,
            layers: false,
            reverse: false,
            hide_available: false,
            multiplier: 1,
            total: 0,
            missing: 0,
            mismatched: 0,
            revision: 0,
        }
    }
    pub fn name(&self) -> String {
        match &self.source {
            Source::Placement(_, n) | Source::Custom(n, _) => n.clone(),
            Source::Schematic(s, _) => s.read().unwrap().meta.name.clone(),
            Source::Area(a) => a.name.clone(),
        }
    }
    pub fn title(&self) -> String {
        let name = self.name();
        match &self.source {
            Source::Placement(..) => tr!("litematica.gui.title.material_list.placement", name),
            Source::Schematic(s, r) => tr!("litematica.gui.title.material_list.schematic", name, r.len(), s.read().unwrap().regions.len()),
            Source::Area(_) => tr!("litematica.gui.title.material_list.area_analyzer", name),
            Source::Custom(_, Some(f)) => tr!("litematica.gui.title.material_list.custom_file", name, crate::schematic::file_name(f)),
            Source::Custom(_, None) => tr!("litematica.gui.title.material_list.custom", name),
        }
    }
    pub fn supports_layers(&self) -> bool {
        matches!(self.source, Source::Placement(..))
    }
    pub fn all(&self) -> &[Entry] {
        &self.all
    }
    /// What is left to get of an entry: the missing count, or the whole list so many times over.
    pub fn needed(&self, e: &Entry) -> i32 {
        if self.multiplier == 1 { e.missing } else { self.multiplier.wrapping_mul(e.total) }
    }
    /// `getMaterialsFiltered`, in the chosen order.
    pub fn shown(&mut self, host: &dyn ClientHost, refresh: bool) -> Vec<Entry> {
        if self.hide_available {
            return self.missing_only(host, refresh);
        }
        self.sorted(host, false)
    }
    pub fn missing_only(&mut self, host: &dyn ClientHost, refresh: bool) -> Vec<Entry> {
        if refresh {
            self.refilter();
        }
        self.sorted(host, true)
    }
    fn sorted(&self, host: &dyn ClientHost, filtered: bool) -> Vec<Entry> {
        let list = if filtered { &self.filtered } else { &self.pre };
        let mut l: Vec<(String, Entry)> = list.iter().map(|i| self.all[*i].clone()).map(|e| (host.hover_name(&e.stack), e)).collect();
        l.sort_by(|(na, a), (nb, b)| {
            let names = na.cmp(nb);
            let count = |x: i32, y: i32| match (x == y, self.reverse) {
                (true, _) => names,
                (_, true) => x.cmp(&y),
                _ => y.cmp(&x),
            };
            match self.sort {
                Sort::Total => count(a.total, b.total),
                Sort::Missing => count(a.missing, b.missing),
                Sort::Available => count(a.available, b.available),
                Sort::Name if self.reverse => names,
                Sort::Name => names.reverse(),
            }
        });
        l.into_iter().map(|e| e.1).collect()
    }
    /// `recreateFilteredList`.
    pub fn refilter(&mut self) {
        let left = |i: &usize| self.all[*i].available < self.needed(&self.all[*i]);
        let filtered: Vec<usize> = self.pre.iter().copied().filter(|i| left(i)).collect();
        if self.hide_available {
            self.pre = filtered.clone();
        }
        self.filtered = filtered;
    }
    pub fn refresh_pre(&mut self) {
        self.pre = (0..self.all.len()).filter(|i| !self.ignored.contains(&self.all[*i].stack.item())).collect();
    }
    pub fn ignore(&mut self, item: ItemKey) {
        self.ignored.insert(item);
        self.pre.retain(|i| self.all[*i].stack.item() != item);
        self.refilter();
    }
    pub fn clear_ignored(&mut self) {
        self.ignored.clear();
        self.refresh_pre();
        self.refilter();
    }
    pub fn set_entries(&mut self, l: Vec<Entry>) {
        self.all = l;
        self.refresh_pre();
        // The Java keeps the old filtered list until the next refresh; the HUD must not go blank for that time.
        self.refilter();
        self.total = self.all.iter().map(|e| i64::from(e.total)).sum();
        self.missing = self.all.iter().map(|e| i64::from(e.missing)).sum();
        self.mismatched = self.all.iter().map(|e| i64::from(e.mismatched)).sum();
        self.revision += 1;
    }
    pub fn set_sort(&mut self, s: Sort) {
        if self.sort == s {
            self.reverse = !self.reverse;
        } else {
            self.sort = s;
            self.reverse = s == Sort::Name;
        }
    }
    /// `updateAvailableCounts`.
    pub fn update_available(&mut self, host: &dyn ClientHost) {
        if host.local_player().is_none() {
            return;
        }
        let have = available_and_memories(host);
        for e in &mut self.all {
            e.available = have.get(&e.stack.item()).copied().unwrap_or(0);
        }
    }
    pub fn to_json(&self) -> Json {
        let mut o = Json::Obj(vec![]);
        o.set("type", Json::t(if self.layers { "render_layers" } else { "all" }));
        o.set("sort_criteria", Json::t(SORTS.iter().find(|s| s.0 == self.sort).unwrap().1));
        o.set("sort_reverse", Json::Bool(self.reverse));
        o.set("hide_available", Json::Bool(self.hide_available));
        o.set("multiplier", Json::n(self.multiplier));
        o
    }
    fn read_json(&mut self, o: &Json) {
        self.layers = o.str("type").is_some_and(|t| t.eq_ignore_ascii_case("render_layers"));
        if let Some(s) = o.str("sort_criteria") {
            self.sort = SORTS.iter().find(|x| x.1.eq_ignore_ascii_case(s)).map_or(Sort::Total, |x| x.0);
        }
        self.reverse = o.bool("sort_reverse").unwrap_or(false);
        self.hide_available = o.bool("hide_available").unwrap_or(false);
        self.multiplier = o.int("multiplier").unwrap_or(1);
    }
}

/// `SchematicPlacement.getMaterialList`: made, and counted, when first asked for.
pub fn for_placement(host: &dyn ClientHost, a: &mut App, id: u32) -> Option<List> {
    if let Some(l) = a.lists.get(&id) {
        return Some(l.clone());
    }
    let p = a.manager.get(id)?;
    let mut m = MaterialList::new(Source::Placement(id, p.name.clone()));
    let saved = p.materials.clone();
    if let Some(o) = &saved {
        m.read_json(o);
    }
    let l = Arc::new(Mutex::new(m));
    a.lists.insert(id, l.clone());
    if saved.is_none() {
        recreate_in(host, a, &l);
    }
    Some(l)
}
pub fn for_schematic(host: &dyn ClientHost, s: SchRef, regions: Option<Vec<String>>) -> List {
    let regions = regions.unwrap_or_else(|| s.read().unwrap().regions.keys().cloned().collect());
    let l = Arc::new(Mutex::new(MaterialList::new(Source::Schematic(s, regions))));
    recreate(host, &l);
    l
}
pub fn for_area(a: Area) -> List {
    Arc::new(Mutex::new(MaterialList::new(Source::Area(Box::new(a)))))
}
pub fn custom(host: &dyn ClientHost, name: &str, items: &[(ItemKey, i32)], file: Option<&Path>) -> MaterialList {
    let mut m = MaterialList::new(Source::Custom(name.into(), file.map(Path::to_path_buf)));
    let have = available(host);
    m.set_entries(
        items.iter().map(|(k, n)| Entry { stack: ItemStack::of(*k), total: *n, missing: *n, mismatched: 0, available: have.get(k).copied().unwrap_or(0) }).collect(),
    );
    m
}

/// `reCreateMaterialList`.
pub fn recreate(host: &dyn ClientHost, l: &List) {
    recreate_in(host, &app::lock(), l);
}
pub fn recreate_in(host: &dyn ClientHost, a: &App, l: &List) {
    let mut m = open(l);
    let range = if m.layers { a.range.clone() } else { LayerRange::default() };
    match m.source.clone() {
        Source::Placement(id, _) => {
            if let Some(p) = a.manager.get(id) {
                let boxes: Vec<_> = p.boxes(Req::Placement).into_iter().map(|b| b.1).collect();
                let c = Counter { list: l.clone(), range: range.clone(), area: false, ignore_state: g::MATERIAL_LIST_IGNORE_STATE.on(), ..Counter::new(l.clone()) };
                Task::count("litematica.gui.label.task_name.material_list", &boxes, m.layers.then_some(&range), Box::new(c)).start(20);
            }
            msg::show(Kind::Info, tr!("litematica.message.scheduled_task_added"));
        }
        Source::Area(area) => {
            let boxes: Vec<_> = area.boxes.values().cloned().collect();
            let c = Counter { range, area: true, ..Counter::new(l.clone()) };
            Task::count("litematica.gui.label.task_name.area_analyzer", &boxes, None, Box::new(c)).start(20);
            msg::show(Kind::Info, tr!("litematica.message.scheduled_task_added"));
        }
        Source::Schematic(s, regions) => {
            let e = of_schematic(host, &s, &regions);
            m.set_entries(e);
        }
        Source::Custom(_, Some(f)) if f.exists() => {
            if let Some(n) = from_file(host, &f) {
                m.set_entries(n.all);
            }
        }
        Source::Custom(..) => log::warn!("MaterialListCustom#reCreateMaterialList: Cannot recreate material list - no source file"),
    }
}

// ---- counting

#[derive(Default)]
struct Tally {
    total: HashMap<St, i32>,
    missing: HashMap<St, i32>,
    mismatch: HashMap<St, i32>,
    /// Entity type and what picking it gives.
    entities: [Vec<(String, ItemStack)>; 3],
}
struct Counter {
    list: List,
    range: LayerRange,
    area: bool,
    ignore_state: bool,
    tally: Tally,
}
impl Counter {
    fn new(list: List) -> Self {
        Self { list, range: LayerRange::default(), area: false, ignore_state: false, tally: Tally::default() }
    }
}
/// An entity as the counting looks at it.
struct Seen {
    kind: String,
    uuid: u128,
    pos: [f64; 3],
    bounds: [[f64; 3]; 2],
    pick: Option<ItemStack>,
}
fn client_entities(n: &dyn Native, b: &Bb) -> Vec<Seen> {
    let host = n.host();
    let Some(level) = host.client_level() else { return vec![] };
    let (lo, hi) = (b.min.map(f64::from), b.max.map(|v| f64::from(v) + 1.0));
    level
        .entities_in(host, lo, hi)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            let kind = e.kind(host)?.id(host).to_string();
            (kind != "minecraft:player").then_some(())?;
            let (uuid, pick) = n.entity_extra(e.id());
            Some(Seen { kind, uuid, pos: e.position(host)?, bounds: e.bounding_box(host)?, pick })
        })
        .collect()
}
fn schematic_entity(host: &dyn ClientHost, n: &crate::nbt::Compound) -> Option<Seen> {
    let kind = n.str_or("id", "").to_string();
    let pos = n.vec3d("Pos")?;
    let (w, h) = crate::compat::engine().and_then(|e| e.entity_size(&kind)).map_or((0.0, 0.0), |[w, h]| (f64::from(w) / 2.0, f64::from(h)));
    Some(Seen {
        uuid: crate::schematic::world_ops::uuid_of(n),
        pos,
        bounds: [[pos[0] - w, pos[1], pos[2] - w], [pos[0] + w, pos[1] + h, pos[2] + w]],
        pick: pick_of(host, &kind, n),
        kind,
    })
}
/// `Entity.getPickResult` of a saved entity.
pub fn pick_of(host: &dyn ClientHost, kind: &str, n: &crate::nbt::Compound) -> Option<ItemStack> {
    let own = |id: &str| pick::stack_of(host, id, 1);
    match kind {
        "minecraft:item_frame" | "minecraft:glow_item_frame" => {
            n.get("Item").and_then(|t| t.as_compound()).filter(|c| !c.is_empty()).and_then(|c| ItemStack::from_nbt(host, &c.to_game())).or_else(|| own(kind))
        }
        "minecraft:leash_knot" => own("minecraft:lead"),
        "minecraft:spawner_minecart" => own("minecraft:minecart"),
        "minecraft:armor_stand" | "minecraft:painting" | "minecraft:end_crystal" => own(kind),
        _ if kind.ends_with("minecart") || kind.ends_with("_boat") || kind.ends_with("_raft") || kind.ends_with("cushion") => own(kind),
        _ => own(&format!("{kind}_spawn_egg")),
    }
}

impl Count for Counter {
    fn chunk(&mut self, game: &mut dyn Native, _c: C, boxes: &[Bb]) {
        let host = game.host();
        let Some(level) = host.client_level() else { return };
        let t = &mut self.tally;
        for b in boxes.iter().filter_map(|b| self.range.clamp(b)) {
            if self.area {
                for p in b.iter() {
                    *t.total.entry(crate::trace::client_state(host, level, p)).or_default() += 1;
                }
                let l = client_entities(&*game, &b).into_iter().filter(|e| b.contains(e.pos.map(|v| v.floor() as i32)));
                t.entities[0].extend(l.filter_map(|e| Some((e.kind, e.pick?))));
                continue;
            }
            let (states, ghosts) = {
                let a = app::lock();
                (b.iter().map(|p| (p, a.manager.world.get(p))).filter(|s| !s.1.is_air()).collect::<Vec<_>>(), a.manager.world.entities_in(&b))
            };
            for (p, s) in states {
                let c = crate::trace::client_state(host, level, p);
                *t.total.entry(s).or_default() += 1;
                if crate::tweaks::ignores_state() && !c.is_air() && c.same_block(s) {
                    // TweakerMore's `lmMaterialListIgnoreStateMismatches`: neither count.
                } else if c.is_air() {
                    *t.missing.entry(s).or_default() += 1;
                } else if c != s && (!self.ignore_state || !c.same_block(s)) && !(v::IGNORE_CROP_AGE.on() && crate::blocks::equal_ignoring_age(s, c)) {
                    *t.missing.entry(s).or_default() += 1;
                    *t.mismatch.entry(s).or_default() += 1;
                }
            }
            count_entities(t, &b, &client_entities(&*game, &b), &ghosts.iter().filter_map(|n| schematic_entity(host, n)).collect::<Vec<_>>());
        }
    }
    fn done(self: Box<Self>, game: &mut dyn Native, finished: bool) {
        if finished {
            let e = entries(game.host(), &self.tally);
            open(&self.list).set_entries(e);
        }
    }
}
/// `TaskCountBlocksPlacement.countEntitiesInBox`.
fn count_entities(t: &mut Tally, b: &Bb, client: &[Seen], schematic: &[Seen]) {
    let inside = |e: &Seen| b.contains(e.pos.map(|v| v.floor() as i32));
    let (mut checked, mut accounted) = (HashSet::new(), HashSet::new());
    for s in schematic.iter().filter(|s| inside(s)) {
        if let Some(pick) = &s.pick {
            let it = (s.kind.clone(), pick.clone());
            t.entities[0].push(it.clone());
            if client.is_empty() {
                t.entities[1].push(it);
                continue;
            }
            let mut found = false;
            for c in client {
                let touch = (0..3).all(|i| c.bounds[0][i] < s.bounds[1][i] && c.bounds[1][i] > s.bounds[0][i]);
                if !touch || accounted.contains(&c.uuid) {
                    continue;
                }
                if c.kind == s.kind && c.pos == s.pos {
                    accounted.insert(c.uuid);
                    found = true;
                } else if !checked.contains(&c.uuid) {
                    t.entities[2].push(it.clone());
                    accounted.insert(c.uuid);
                }
            }
            if !found {
                t.entities[1].push(it);
            }
        }
        checked.insert(s.uuid);
    }
    for c in client.iter().filter(|c| inside(c) && !accounted.contains(&c.uuid) && !checked.contains(&c.uuid)) {
        if let Some(p) = &c.pick {
            t.entities[2].push((c.kind.clone(), p.clone()));
        }
    }
}

/// `createMaterialListFor`.
fn of_schematic(host: &dyn ClientHost, s: &SchRef, regions: &[String]) -> Vec<Entry> {
    let s = s.read().unwrap();
    let mut t = Tally::default();
    for r in regions.iter().filter_map(|n| s.regions.get(n)) {
        for (st, n) in r.blocks.counts() {
            *t.total.entry(st).or_default() += n as i32;
        }
        for e in &r.entities {
            let kind = e.nbt.str_or("id", "").to_string();
            if let Some(p) = pick_of(host, &kind, &e.nbt) {
                t.entities[0].push((kind, p));
            }
        }
    }
    t.missing = t.total.clone();
    t.entities[1] = t.entities[0].clone();
    entries(host, &t)
}
/// `getMaterialList`: states and entities to items; without a counted block there is no list.
fn entries(host: &dyn ClientHost, t: &Tally) -> Vec<Entry> {
    if t.total.is_empty() {
        return vec![];
    }
    let mut order: Vec<ItemStack> = vec![];
    let [total, missing, mismatched] = [&t.total, &t.missing, &t.mismatch].map(|m| {
        let mut out: HashMap<ItemKey, i32> = HashMap::new();
        let mut states: Vec<_> = m.iter().collect();
        states.sort();
        for (s, n) in states {
            for i in items_for(host, *s) {
                *out.entry(i.item()).or_default() += n * i.count() as i32;
                if std::ptr::eq(m, &t.total) && !order.iter().any(|o| o.same_item(&i)) {
                    order.push(i);
                }
            }
        }
        out
    });
    let mut counts = [total, missing, mismatched];
    for (k, l) in t.entities.iter().enumerate() {
        for (kind, pick) in l {
            let mut add = |i: &ItemStack, n: i32| {
                *counts[k].entry(i.item()).or_default() += n;
                if k == 0 && !order.iter().any(|o| o.same_item(i)) {
                    order.push(i.clone());
                }
            };
            if matches!(kind.as_str(), "minecraft:item_frame" | "minecraft:glow_item_frame")
                && let Some(frame) = pick::stack_of(host, kind, 1).filter(|f| !f.same_item(pick))
            {
                add(&frame, 1);
                if g::MATERIAL_LIST_IGNORE_ITEM_FRAME_ITEMS.on() {
                    continue;
                }
            }
            add(pick, pick.count() as i32);
        }
    }
    let have = available_and_memories(host);
    order
        .into_iter()
        .map(|mut stack| {
            let _ = stack.set_count(1);
            let n = |m: &HashMap<ItemKey, i32>| m.get(&stack.item()).copied().unwrap_or(0);
            Entry { total: n(&counts[0]), missing: n(&counts[1]), mismatched: n(&counts[2]), available: n(&have), stack }
        })
        .collect()
}
/// `convertStatesToStacks`.
fn items_for(host: &dyn ClientHost, s: St) -> Vec<ItemStack> {
    let mut out = vec![];
    let mut base = s;
    if s.flag("waterlogged") {
        base = s.with("waterlogged", "false");
        out.extend(pick::stack_of(host, "minecraft:water_bucket", 1));
    }
    if pick::needs_several(base) {
        out.extend(pick::items_of(host, base));
    } else {
        out.extend(pick::material_item(host, base));
    }
    out
}

/// `getInventoryItemCounts` of the player: full shulker boxes and bundles count for what is in them.
fn available(host: &dyn ClientHost) -> HashMap<ItemKey, i32> {
    let mut out = HashMap::new();
    let mut add = |k: ItemKey, n: i32| *out.entry(k).or_default() += n;
    let ender = if g::MATERIAL_LIST_COUNT_ENDER_CACHE.on() { crate::inv::ender() } else { vec![] };
    for s in crate::compat::inventory().into_iter().flatten().chain(ender) {
        let (bundle, inside) = (is_bundle(host, &s), s.contained_stacks(host));
        if !inside.is_empty() && bundle {
            bundle_counts(host, &s, &mut add);
        } else if !inside.is_empty() && host.item_block(s.item()).is_some_and(|b| b.id(host).to_string().ends_with("shulker_box")) {
            for i in inside {
                // The Java adds a stored bundle's items, and then the bundle too.
                if is_bundle(host, &i) {
                    bundle_counts(host, &i, &mut add);
                }
                add(i.item(), (i.count() * s.count()) as i32);
            }
        } else {
            add(s.item(), s.count() as i32);
        }
    }
    out
}
/// The same with what Chest Tracker knows of, by its `MaterialListUtilsMixin`.
fn available_and_memories(host: &dyn ClientHost) -> HashMap<ItemKey, i32> {
    #[allow(unused_mut)]
    let mut out = available(host);
    mod_api::if_installed!(host, chesttracker, {
        // It wraps every count of an inventory: with the ender chest's own, there are two.
        let times = if g::MATERIAL_LIST_COUNT_ENDER_CACHE.on() && crate::tasks::integrated() { 2 } else { 1 };
        for s in chesttracker::api::available_materials(host) {
            *out.entry(s.item()).or_default() += s.count() as i32 * times;
        }
    });
    out
}
fn is_bundle(host: &dyn ClientHost, s: &ItemStack) -> bool {
    s.item().id(host).to_string().ends_with("bundle")
}
fn bundle_counts(host: &dyn ClientHost, s: &ItemStack, add: &mut dyn FnMut(ItemKey, i32)) {
    for i in s.contained_stacks(host) {
        if is_bundle(host, &i) {
            bundle_counts(host, &i, add);
        }
        add(i.item(), i.count() as i32);
    }
}

// ---- files

/// `MaterialListCustom.fromFile`: `.json`, or the older `.txt`.
pub fn from_file(host: &dyn ClientHost, f: &Path) -> Option<MaterialList> {
    let full = crate::schematic::file_name(f);
    let lower = full.to_lowercase();
    let mut items: Vec<(ItemKey, i32)> = vec![];
    let mut add = |id: &str, count: i32| {
        if count <= 0 {
            return log::warn!("MaterialListCustom: Skipping item '{id}' with invalid count {count} in '{full}'");
        }
        let Ok(i) = mod_api::Identifier::parse(id) else {
            return log::warn!("MaterialListCustom: Invalid item ID '{id}' in '{full}'");
        };
        // An unknown item is air in the registry, which makes an entry of nothing.
        let Some(k) = host.item_key(&i) else { return };
        match items.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1 += count,
            None => items.push((k, count)),
        }
    };
    let mut name = full.clone();
    if lower.ends_with(".json") {
        let Some(root) = Json::read(f).filter(|j| matches!(j, Json::Obj(_))) else {
            log::error!("MaterialListCustom#fromJsonFile: Invalid JSON file '{full}' - root must be an object");
            return None;
        };
        if let Some(n) = root.str("name") {
            name = n.into();
        }
        let Some(l) = root.arr("items") else {
            log::error!("MaterialListCustom#fromJsonFile: JSON file '{full}' missing 'items' array");
            return None;
        };
        for o in l {
            match (o.str("id"), o.int("count")) {
                (Some(id), Some(n)) => add(id, n),
                _ => log::warn!("MaterialListCustom#fromJsonFile: Skipping item entry missing 'id' or 'count' in '{full}'"),
            }
        }
    } else if lower.ends_with(".txt") {
        for (i, line) in std::fs::read_to_string(f).ok()?.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            match parts[..] {
                [id, n] if n.parse::<i32>().is_ok() => add(id, n.parse().unwrap()),
                _ => log::warn!("MaterialListCustom#fromTextFile: Invalid line {} in '{full}': expected 'item_id count'", i + 1),
            }
        }
    } else {
        log::error!("MaterialListCustom#fromFile: Unsupported file format '{full}' - expected .json or .txt");
        return None;
    }
    if items.is_empty() {
        log::error!("MaterialListCustom: No valid items found in '{full}'");
        return None;
    }
    Some(custom(host, &name, &items, Some(f)))
}
impl MaterialList {
    /// `MaterialListCustom.toJsonFile`.
    pub fn write_custom(&self, host: &dyn ClientHost, f: &Path, replace: bool) -> bool {
        if f.exists() && !replace {
            log::error!("MaterialListCustom#toJsonFile: Failed; file '{}' already exists", crate::schematic::file_name(f));
            return false;
        }
        let mut o = Json::Obj(vec![]);
        o.set("name", Json::t(&self.name()));
        let item = |e: &Entry| Json::Obj(vec![("id".into(), Json::t(&e.stack.item().id(host).to_string())), ("count".into(), Json::n(e.total))]);
        o.set("items", Json::Arr(self.all.iter().map(item).collect()));
        o.save(f)
    }
    /// `MaterialListJsonExporter`.
    pub fn export_json(&mut self, host: &dyn ClientHost, f: &Path) -> bool {
        let mul = self.multiplier;
        let l = self.shown(host, false);
        if l.is_empty() {
            return false;
        }
        let entry = |e: &Entry| {
            let total = e.total.wrapping_mul(mul);
            let mut o = Json::Obj(vec![("Item".into(), Json::t(&e.stack.item().id(host).to_string()))]);
            for (k, n) in [("Total", total), ("Missing", if mul > 1 { total } else { e.missing }), ("Mismatched", e.mismatched.wrapping_mul(mul)), ("Available", e.available)] {
                o.set(k, Json::n(n));
            }
            o
        };
        let mut o = Json::Obj(vec![]);
        o.set("Name", Json::t(&self.name()));
        o.set("Title", Json::t(&self.title()));
        o.set("Multiplier", Json::n(mul));
        o.set("Date", Json::t(&crate::date::rfc1123()));
        o.set("Materials", Json::Arr(l.iter().map(entry).collect()));
        o.save(f)
    }
}

/// `getFormattedCountString`.
pub fn count_text(count: i32, stack: i32) -> String {
    let boxes = f64::from(count) / (27.0 * f64::from(stack));
    if count <= stack {
        count.to_string()
    } else if boxes >= 1.0 {
        format!("{count} ({boxes:.2} {})", tr!("litematica.gui.label.material_list.abbr.shulker_box"))
    } else if count % stack > 0 {
        format!("{count} ({} x {stack} + {})", count / stack, count % stack)
    } else {
        format!("{count} ({} x {stack})", count / stack)
    }
}
