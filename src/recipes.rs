//! `materials/json`: the recipe lists of the material list's JSON export.
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::cfg::{self, Get};
use crate::gui::kit::Ui;
use crate::malilib::json::Json;
use crate::materials::{self, List};
use crate::msg::{self, Kind as Msg};
use crate::options::generic as g;

/// `RecipeBookUtils.Type`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Furnace,
    Shaped,
    Shapeless,
    Smithing,
    Stonecutter,
    Unknown,
}
impl Kind {
    fn name(self) -> &'static str {
        ["FURNACE", "SHAPED", "SHAPELESS", "SMITHING", "STONECUTTER", "UNKNOWN"][self as usize]
    }
    fn crafting(self) -> bool {
        matches!(self, Self::Shaped | Self::Shapeless)
    }
}
/// One recipe the player's book knows (`RecipeDisplayEntry`).
#[derive(Clone, Debug)]
pub struct Recipe {
    pub id: i32,
    /// With its namespace.
    pub category: String,
    pub kind: Kind,
    pub result: (String, i32),
    pub ingredients: Vec<Ingredient>,
}
#[derive(Clone, Debug)]
pub struct Ingredient {
    pub items: Vec<String>,
    /// `#tag`, when the recipe names one.
    pub tag: Option<String>,
}
impl Ingredient {
    /// `Ingredient.CODEC`.
    fn json(&self) -> Json {
        match (&self.tag, &self.items[..]) {
            (Some(t), _) => Json::t(&format!("#{t}")),
            (None, [one]) => Json::t(one),
            (None, l) => Json::Arr(l.iter().map(|i| Json::t(i)).collect()),
        }
    }
    fn has(&self, i: &str) -> bool {
        self.items.iter().any(|x| x == i)
    }
}
/// The recipes in the order the client's book iterates, and the items of `TAGS`.
pub struct Known {
    pub recipes: Vec<Recipe>,
    pub tags: HashMap<&'static str, HashSet<String>>,
}
pub const TAGS: [&str; 12] = [
    "wool", "wool_carpets", "beds", "candles", "shulker_boxes", "banners", "terracotta", "bundles", "harnesses", "concrete_powders", "concrete", "glazed_terracotta",
];
const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];
/// `CachedTagManager.UNPACKED_BLOCK_ITEMS_KEY`.
const UNPACKED: [&str; 23] = [
    "bone", "clay_ball", "coal", "copper_ingot", "diamond", "emerald", "glowstone_dust", "gold_ingot", "gold_nugget", "honey_bottle", "ice", "iron_ingot",
    "iron_nugget", "lapis_lazuli", "melon_slice", "netherite_ingot", "nether_wart", "packed_ice", "redstone", "resin_brick", "resin_clump", "slime_ball", "wheat",
];
/// `initPackingOverrides`: what, into what, how many.
const PACKING: [(&str, &str, i32); 19] = [
    ("clay_ball", "clay", 4), ("honey_bottle", "honey_block", 4), ("bone_meal", "bone_block", 9), ("coal", "coal_block", 9), ("copper_ingot", "copper_block", 9),
    ("diamond", "diamond_block", 9), ("emerald", "emerald_block", 9), ("gold_ingot", "gold_block", 9), ("gold_nugget", "gold_ingot", 9),
    ("iron_ingot", "iron_block", 9), ("iron_nugget", "iron_ingot", 9), ("lapis_lazuli", "lapis_block", 9), ("melon_slice", "melon", 9),
    ("netherite_ingot", "netherite_block", 9), ("redstone", "redstone_block", 9), ("resin_brick", "resin_bricks", 9), ("resin_clump", "resin_block", 9),
    ("slime_ball", "slime_block", 9), ("wheat", "hay_block", 9),
];
fn bare(i: &str) -> &str {
    i.strip_prefix("minecraft:").unwrap_or(i)
}
fn mc(i: &str) -> String {
    format!("minecraft:{i}")
}
fn unpacked(i: &str) -> bool {
    UNPACKED.contains(&bare(i))
}
fn glass(i: &str, pane: bool) -> bool {
    let i = bare(i);
    let end = if pane { "glass_pane" } else { "glass" };
    i == end || !pane && i == "tinted_glass" || i.strip_suffix(end).and_then(|c| c.strip_suffix("_stained_")).is_some_and(|c| COLORS.contains(&c))
}
/// `matchOverride`; every one of them is one for one.
fn overridden(i: &str) -> String {
    let b = bare(i);
    let (wax, b) = b.strip_prefix("waxed_").map_or(("", b), |r| ("waxed_", r));
    if let Some(r) = ["exposed_", "weathered_", "oxidized_"].iter().find_map(|s| b.strip_prefix(s)) {
        // The plain block alone is called "copper_block" when it has not aged.
        const KINDS: [&str; 9] = ["copper", "copper_grate", "cut_copper", "chiseled_copper", "copper_bulb", "cut_copper_slab", "cut_copper_stairs", "copper_door", "copper_trapdoor"];
        if KINDS.contains(&r) {
            return mc(&format!("{wax}{}", if r == "copper" { "copper_block" } else { r }));
        }
    }
    if let Some(r) = b.strip_prefix("stripped_").filter(|_| wax.is_empty()) {
        const LOGS: [&str; 11] =
            ["acacia_log", "birch_log", "cherry_log", "crimson_stem", "dark_oak_log", "jungle_log", "mangrove_log", "oak_log", "pale_oak_log", "spruce_log", "warped_stem"];
        if LOGS.contains(&r) {
            return mc(r);
        }
        if r == "bamboo_block" {
            return mc("bamboo");
        }
    }
    if b.strip_suffix("_concrete").is_some_and(|c| COLORS.contains(&c)) {
        return mc(&format!("{b}_powder"));
    }
    if matches!(b, "chipped_anvil" | "damaged_anvil") {
        return mc("anvil");
    }
    i.into()
}
/// `matchPackingOverride`.
fn packed(i: &str, total: i32) -> (String, f32, i32) {
    match PACKING.iter().find(|p| p.0 == bare(i)) {
        Some((_, to, n)) => (mc(to), total as f32 * (1.0 / f64::from(*n)) as f32, *n),
        None => (i.into(), total as f32, 1),
    }
}
/// `Math.round`.
fn round(v: f32) -> i32 {
    (f64::from(v) + 0.5).floor() as i32
}

impl Known {
    fn tagged(&self, i: &str, tag: &str) -> bool {
        self.tags.get(tag).is_some_and(|t| t.contains(i))
    }
    /// `overridePrimaryMaterial`.
    fn primary(&self, i: &str) -> String {
        const FIRST: [(&str, &str); 9] = [
            ("wool", "white_wool"), ("wool_carpets", "white_carpet"), ("beds", "white_bed"), ("candles", "candle"), ("shulker_boxes", "shulker_box"),
            ("banners", "white_banner"), ("terracotta", "terracotta"), ("bundles", "bundle"), ("harnesses", "white_harness"),
        ];
        const LAST: [(&str, &str); 3] = [("concrete_powders", "white_concrete_powder"), ("concrete", "white_concrete"), ("glazed_terracotta", "white_glazed_terracotta")];
        let of = |l: &[(&str, &str)]| l.iter().find(|(t, _)| self.tagged(i, t)).map(|(_, to)| mc(to));
        of(&FIRST)
            .or_else(|| glass(i, false).then(|| mc("glass")))
            .or_else(|| glass(i, true).then(|| mc("glass_pane")))
            .or_else(|| of(&LAST))
            .unwrap_or_else(|| overridden(i))
    }
    /// `overrideShouldSkipRecipe`.
    fn skip(&self, input: &str, l: &[Ingredient]) -> bool {
        const KINDS: [(&str, &str); 7] =
            [("beds", "bed"), ("wool", "wool"), ("wool_carpets", "carpet"), ("candles", "candle"), ("shulker_boxes", "shulker_box"), ("banners", "banner"), ("terracotta", "terracotta")];
        const LAST: [(&str, &str); 3] = [("concrete", "concrete"), ("concrete_powders", "concrete_powder"), ("glazed_terracotta", "glazed_terracotta")];
        let of = |k: &[(&str, &'static str)]| k.iter().find(|(t, _)| self.tagged(input, t)).map(|(_, n)| *n);
        let name = of(&KINDS)
            .or_else(|| glass(input, false).then_some("stained_glass"))
            .or_else(|| glass(input, true).then_some("stained_glass_pane"))
            .or_else(|| of(&LAST));
        name.is_some_and(|n| l.iter().any(|i| i.has(&mc(&format!("white_{n}"))) || i.has(&mc(&format!("black_{n}")))))
    }
    /// `getDisplayEntryFromRecipeBook`: three at most.
    fn lookup(&self, result: &str, kinds: &[Kind]) -> Vec<&Recipe> {
        self.recipes.iter().filter(|r| kinds.contains(&r.kind) && r.result.0 == result).take(3).collect()
    }
}

/// `MaterialListJsonEntry`.
struct Materials<'a> {
    item: String,
    total: i32,
    kind: &'static str,
    recipe: Option<&'a Recipe>,
    needs: Vec<Base<'a>>,
}
impl<'a> Materials<'a> {
    fn build(k: &'a Known, input: &str, total: i32, kinds: &[Kind], prev: Option<&str>, crafting: bool, depth: u32) -> Self {
        let item = overridden(input);
        let none = |kind| Self { item: item.clone(), total, kind, recipe: None, needs: vec![] };
        if kinds.is_empty() {
            return none("EMPTY");
        }
        let l = k.lookup(&item, kinds);
        // The original overflows its stack when recipes go in a circle.
        if l.is_empty() || unpacked(&item) || depth > 100 {
            return none("LAST");
        }
        let mut r = l[0];
        if let Some(alt) = l.get(1) {
            if crafting && r.kind == Kind::Stonecutter && alt.kind.crafting() || !crafting && r.kind.crafting() && alt.kind == Kind::Stonecutter {
                r = *alt;
            }
            if k.skip(&item, &r.ingredients) {
                r = *alt;
            }
        }
        let mut each: Vec<(String, i32)> = vec![];
        for i in &r.ingredients {
            let Some(first) = i.items.first() else { continue };
            let first = if i.items.len() > 1 { k.primary(first) } else { first.clone() };
            if prev == Some(&first) {
                continue;
            }
            let mut n = total;
            let count = r.result.1;
            if count > 1 {
                let part = (f64::from(total) / f64::from(count)) as f32;
                let floor = part.floor() as i32;
                let rest = round(count as f32 * (part - floor as f32));
                n = floor + i32::from(rest > 0);
            }
            match each.iter_mut().find(|e| e.0 == first) {
                Some(e) => e.1 += n,
                None => each.push((first, n)),
            }
        }
        let needs = each.into_iter().map(|(i, n)| Base::new(k, &i, n, Some(&item), crafting, depth + 1)).collect();
        Self { kind: if l.len() > 1 { "MULTI" } else { "ONE" }, recipe: Some(r), needs, item, total }
    }
    fn json(&self) -> Json {
        let mut o = Json::Obj(vec![]);
        o.set("Item", Json::t(&self.item));
        o.set("Count", Json::n(self.total));
        o.set("Type", Json::t(self.kind));
        if let Some(r) = self.recipe {
            o.set("PrimaryId", Json::n(r.id));
            let mut e = Json::Obj(vec![]);
            e.set("NetworkId", Json::n(r.id));
            e.set("Category", Json::t(&r.category));
            e.set("Type", Json::t(r.kind.name()));
            e.set("Ingredients", Json::Arr(r.ingredients.iter().map(Ingredient::json).collect()));
            e.set("Requirements", Json::Arr(self.needs.iter().map(Base::json).collect()));
            o.set("Recipes", Json::Arr(vec![e]));
        }
        o
    }
}
/// `MaterialListJsonBase`.
struct Base<'a> {
    input: String,
    count: i32,
    crafting: Option<Materials<'a>>,
    stonecutter: Option<Materials<'a>>,
    furnace: Option<Materials<'a>>,
    remaining: Option<Materials<'a>>,
}
impl<'a> Base<'a> {
    fn new(k: &'a Known, input: &str, count: i32, prev: Option<&str>, only_crafting: bool, depth: u32) -> Self {
        let mut b = Self { input: input.into(), count, crafting: None, stonecutter: None, furnace: None, remaining: None };
        let build = |kinds: &[Kind]| Materials::build(k, input, count, kinds, prev, only_crafting, depth);
        let is = |i: &str| i == input || prev == Some(i);
        // `checkIfLoop`
        let circle = |m: &Materials| {
            let first = m.recipe.and_then(|r| r.ingredients.first());
            first.is_some_and(|i| i.items.iter().any(|i| is(i))) || m.needs.iter().any(|n| is(&n.input)) || prev == Some(input)
        };
        for kinds in [&[Kind::Stonecutter][..], &[Kind::Shaped, Kind::Shapeless], &[Kind::Furnace]] {
            let furnace = kinds[0] == Kind::Furnace;
            if furnace && (b.crafting.is_some() || b.stonecutter.is_some()) {
                break;
            }
            let m = build(kinds);
            if m.recipe.is_none() {
                continue;
            }
            if circle(&m) {
                b.remaining = Some(build(&[]));
                return b;
            }
            match kinds[0] {
                Kind::Furnace => b.furnace = Some(m),
                Kind::Stonecutter => b.stonecutter = Some(m),
                _ => b.crafting = Some(m),
            }
        }
        if b.crafting.is_some() && b.stonecutter.is_some() {
            if only_crafting {
                b.stonecutter = None;
            } else {
                b.crafting = None;
            }
        }
        if b.crafting.is_none() && b.stonecutter.is_none() && b.furnace.is_none() {
            b.remaining = Some(build(&[]));
        }
        b
    }
    fn json(&self) -> Json {
        let mut o = Json::Obj(vec![]);
        o.set("Item", Json::t(&self.input));
        o.set("Count", Json::n(self.count));
        for (k, m) in [("CraftingMaterials", &self.crafting), ("StonecutterMaterials", &self.stonecutter), ("FurnaceMaterials", &self.furnace), ("RemainingMaterials", &self.remaining)] {
            if let Some(m) = m {
                o.set(k, m.json());
            }
        }
        o
    }
}

/// `MaterialListJsonCache.Step`.
#[derive(Clone, PartialEq)]
struct Step {
    item: String,
    count: i32,
    kind: Kind,
    category: String,
    id: i32,
}
/// Every step list of one material is the same list, which goes on growing.
type Steps = Rc<RefCell<Vec<Step>>>;
#[derive(Clone)]
struct Entry {
    raw: String,
    total: i32,
    steps: Steps,
    results: Vec<(String, i32)>,
}
impl Entry {
    fn json(&self) -> Json {
        let step = |s: &Step| {
            let mut o = Json::Obj(vec![]);
            o.set("StepItem", Json::t(&s.item));
            o.set("StepCount", Json::n(s.count));
            o.set("RecipeType", Json::t(&s.kind.name().to_lowercase()));
            o.set("RecipeCategory", Json::t(&s.category));
            o.set("RecipeId", Json::n(s.id));
            o
        };
        let result = |r: &(String, i32)| Json::Obj(vec![("ResultItem".into(), Json::t(&r.0)), ("ResultTotal".into(), Json::n(r.1))]);
        let mut o = Json::Obj(vec![]);
        o.set("RawItem", Json::t(&self.raw));
        o.set("TotalEstimate", Json::n(self.total));
        o.set("Steps", Json::Arr(self.steps.borrow().iter().map(step).collect()));
        o.set("Results", Json::Arr(self.results.iter().map(result).collect()));
        o
    }
}
fn same_steps(a: &Steps, b: &Steps) -> bool {
    let (a, b) = (a.borrow(), b.borrow());
    let within = |a: &[Step], b: &[Step]| a.iter().filter(|s| b.contains(s)).count();
    a.len() == b.len() && within(&a, &b) == within(&b, &a)
}
#[derive(Default)]
struct Cache {
    flat: Vec<Entry>,
    combined: Vec<Entry>,
}
impl Cache {
    fn put_flat(&mut self, mut e: Entry) {
        if let Some(r) = e.results.first()
            && self.flat.iter().any(|o| o.results.first() == Some(r) && same_steps(&e.steps, &o.steps))
        {
            e.steps = Steps::default();
        }
        self.flat.push(e);
    }
    fn put_combined(&mut self, e: Entry, add: bool) {
        let Some(old) = self.combined.iter_mut().find(|o| o.raw == e.raw) else {
            return self.combined.push(Entry { steps: Steps::default(), ..e });
        };
        old.total += e.total;
        old.steps = Steps::default();
        // `combineResults`
        if e.results.is_empty() {
            return;
        }
        let right = std::mem::take(&mut old.results);
        let mut used = HashSet::new();
        for (item, count) in &e.results {
            let mut matched = false;
            for (j, o) in right.iter().enumerate().filter(|(_, o)| o.0 == *item) {
                used.insert(j);
                old.results.push((item.clone(), if add { count + o.1 } else { *count }));
                matched = true;
            }
            if !matched {
                old.results.push((item.clone(), *count));
            }
        }
        old.results.extend(right.into_iter().enumerate().filter(|(j, _)| !used.contains(j)).map(|(_, r)| r));
    }
    /// `buildStepsBase`.
    fn build(&mut self, b: &Base, steps: &Steps, result: &(String, i32)) {
        let mut needs: Vec<&Base> = vec![];
        for (m, kind) in [(&b.furnace, Kind::Furnace), (&b.stonecutter, Kind::Stonecutter), (&b.crafting, Kind::Shapeless), (&b.remaining, Kind::Unknown)] {
            let Some(m) = m else { continue };
            let (kind, category, id) = m.recipe.map_or((kind, "GATHER".into(), -1), |r| (r.kind, r.category.clone(), r.id));
            steps.borrow_mut().insert(0, Step { item: m.item.clone(), count: m.total, kind, category, id });
            if m.recipe.is_some() {
                needs.extend(&m.needs);
            }
        }
        if !needs.is_empty() {
            for n in needs {
                self.build(n, steps, result);
            }
        } else if b.remaining.is_some() {
            let e = Entry { raw: b.input.clone(), total: b.count, steps: steps.clone(), results: vec![result.clone()] };
            self.put_flat(e.clone());
            self.put_combined(e, true);
        }
    }
    /// `simplifyFlatEntrySteps` and `simplyFlatEntryResults`.
    fn simplify(&mut self) {
        let mut last = self.flat.first().map(|e| e.steps.clone()).unwrap_or_default();
        for e in self.flat.iter_mut().skip(1) {
            if !last.borrow().is_empty() && same_steps(&e.steps, &last) {
                e.steps = Steps::default();
            } else {
                last = e.steps.clone();
            }
        }
        for i in 0..self.flat.len() {
            let (result, steps) = (self.flat[i].results.first().cloned(), self.flat[i].steps.clone());
            if result.is_none() || steps.borrow().is_empty() {
                continue;
            }
            for (_, o) in self.flat.iter_mut().enumerate().filter(|(j, _)| *j != i) {
                if !o.steps.borrow().is_empty() && o.results.first() == result.as_ref() && same_steps(&o.steps, &steps) {
                    o.steps = Steps::default();
                }
            }
        }
    }
    /// `repackCombinedEntries`.
    fn repack(&mut self) {
        for e in std::mem::take(&mut self.combined).into_iter().flat_map(|e| repacked(&e)) {
            self.put_combined(e, false);
        }
    }
}
/// `combineUnpackedItems`.
fn repacked(e: &Entry) -> Vec<Entry> {
    let mut base = e.raw.clone();
    if !unpacked(&base) {
        return vec![e.clone()];
    }
    let of = |raw: &str, total| Entry { raw: raw.into(), total, ..e.clone() };
    let split = |p: &(String, f32, i32)| {
        let floor = p.1.floor();
        (floor as i32, round(p.2 as f32 * (p.1 - floor)))
    };
    let mut l = vec![];
    let mut p = packed(&base, e.total);
    if matches!(bare(&base), "iron_nugget" | "gold_nugget") {
        let (floor, rest) = split(&p);
        if rest > 0 {
            l.push(of(&base, rest));
        }
        base = p.0;
        p = packed(&base, floor);
    }
    if p.0 != base && p.1 > 0.0 {
        let (floor, rest) = split(&p);
        if rest > 0 {
            l.insert(0, of(&base, rest));
        }
        if floor > 0 {
            l.insert(0, of(&p.0, floor));
        }
    }
    if l.is_empty() { vec![e.clone()] } else { l }
}

/// A new file in the mod's config folder; none when it cannot be written.
fn write(name: &str, date: &str, missing: bool, l: Vec<Json>) -> Result<PathBuf, PathBuf> {
    let f = cfg::config_dir().join(format!("raw_material_list_{name}{}{date}.json", if missing { "_missing_only" } else { "" }));
    if !l.is_empty() && Json::Arr(l).save(&f) { Ok(f) } else { Err(f) }
}
/// The "Write to JSON" of `GuiMaterialList`.
pub fn export(ui: &mut Ui, l: &List) {
    let (missing, crafting) = (ui.shift, ui.alt);
    let needed: Vec<(String, i32)> = {
        let mut l = materials::open(l);
        let entries = if missing { l.missing_only(ui.host, true) } else { l.all().to_vec() };
        entries.iter().map(|e| (e.stack.item().id(ui.host).to_string(), e.stack.count() as i32 * e.total)).collect()
    };
    let date = format!("_{}", crate::date::date("yyyy-MM-dd_HH.mm.ss"));
    crate::gui::later(move |n| {
        let known = n.known_recipes();
        let name = |f: &Path| crate::schematic::file_name(f);
        let failed = |f: &Path| msg::gui(Msg::Error, tr!("litematica.message.error.json_material_list_failure", name(f)));
        if needed.is_empty() {
            let f = format!("raw_material_list_recipe_details{}{date}.json", if missing { "_missing_only" } else { "" });
            return msg::gui(Msg::Error, tr!("litematica.message.error.json_material_list_copy_failure", f));
        }
        let mut cache = Cache::default();
        let mut data = vec![];
        for (item, total) in &needed {
            let b = Base::new(&known, item, *total, None, crafting, 0);
            cache.build(&b, &Steps::default(), &(item.clone(), *total));
            data.push(b);
        }
        cache.simplify();
        cache.repack();
        if g::MATERIAL_LIST_RECIPE_DETAILS.on()
            && let Err(f) = write("recipe_details", &date, missing, data.iter().map(Base::json).collect())
        {
            return failed(&f);
        }
        if let Err(f) = write("recipe_steps", &date, missing, cache.flat.iter().map(Entry::json).collect()) {
            return failed(&f);
        }
        match write("simplified", &date, missing, cache.combined.iter().map(Entry::json).collect()) {
            Ok(f) => {
                let key = "litematica.message.material_list_written_to_json_file";
                msg::gui(Msg::Success, tr!(key, name(&f)));
                msg::file(key, &f);
            }
            Err(f) => failed(&f),
        }
    });
}
