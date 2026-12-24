//! `SchematicDowngradeConverter`: block entities, entities and items as 1.20.4 saved them.
use mod_api::ClientHost;

use super::convert::check_id;
use super::{EntityInfo, Region};
use crate::malilib::json::Json;
use crate::nbt::{Compound, Tag};

type Host<'a> = &'a dyn ClientHost;

pub fn region(h: Host, r: &Region) -> Region {
    let mut r = r.clone();
    r.tiles = r.tiles.into_iter().map(|(p, t)| (p, block_entity(h, t))).collect();
    r.entities = r.entities.into_iter().map(|e| EntityInfo { nbt: entity(h, &old_boats(e.nbt)), ..e }).collect();
    r
}

fn sub(t: &Tag) -> Compound {
    t.as_compound().cloned().unwrap_or_default()
}
/// `asList().orElse(empty)`, each entry as a compound.
fn entries(t: &Tag) -> Vec<Compound> {
    if let Tag::List(_, l) = t { l.iter().map(sub).collect() } else { vec![] }
}
fn compounds(l: Vec<Compound>) -> Tag {
    Tag::list(l.into_iter().map(Tag::Compound).collect())
}

/// `fixEntityTypesFrom1_21_2`.
fn old_boats(mut n: Compound) -> Compound {
    if !n.has("id", 8) {
        return n;
    }
    if n.has_list("Items", 10) {
        let l = super::convert::fix_items(n.list("Items"));
        n.put("Items", l);
    }
    let id = n.str_or("id", "").to_owned();
    let of = |end: &str| {
        let w = id.strip_prefix("minecraft:")?.strip_suffix(end)?;
        const WOODS: [&str; 9] = ["oak", "spruce", "birch", "jungle", "acacia", "cherry", "dark_oak", "mangrove", "pale_oak"];
        WOODS.contains(&w).then(|| if w == "pale_oak" { "oak".to_owned() } else { w.to_owned() })
    };
    let (new, kind) = match id.as_str() {
        "minecraft:bamboo_raft" => ("boat", "bamboo".to_owned()),
        "minecraft:bamboo_chest_raft" => ("chest_boat", "bamboo".to_owned()),
        i if i.contains("_chest_boat") => ("chest_boat", of("_chest_boat").unwrap_or_else(|| "oak".into())),
        i if i.contains("_boat") => ("boat", of("_boat").unwrap_or_else(|| "oak".into())),
        _ => return n,
    };
    n.put_str("id", format!("minecraft:{new}"));
    n.put_str("Type", kind);
    n
}

/// `downgradeEntity_to_1_20_4`.
fn entity(h: Host, old: &Compound) -> Compound {
    if !old.has("id", 8) {
        return old.clone();
    }
    let mut n = Compound::new();
    for (key, t) in &old.0 {
        match key.as_str() {
            "x" | "y" | "z" => _ = n.put_int(key, old.int_or(key, 0)),
            "id" => _ = n.put_str("id", old.str_or("id", "")),
            "attributes" => _ = n.put("Attributes", attributes(t)),
            "flower_pos" => _ = n.put("FlowerPos", flower_pos(old, key)),
            "hive_pos" => _ = n.put("HivePos", flower_pos(old, key)),
            "ArmorItems" => _ = n.put(key, entity_items(h, t, 4)),
            "HandItems" => _ = n.put(key, entity_items(h, t, 2)),
            "Inventory" => _ = n.put(key, entity_items(h, t, 1)),
            "Item" => _ = n.put(key, Tag::Compound(entity_item(h, &sub(t)))),
            "equipment" => equipment(h, &sub(t), &mut n),
            "drop_chances" => drop_chances(&sub(t), &mut n),
            "fall_distance" => _ = n.put("FallDistance", Tag::Float(old.double_or(key, 0.0) as f32)),
            "anchor_pos" => block_pos(old, key, "A", &mut n),
            "block_pos" => block_pos(old, key, "Tile", &mut n),
            "bound_pos" => block_pos(old, key, "Bound", &mut n),
            "home_pos" => block_pos(old, key, "HomePos", &mut n),
            "sleeping_pos" => block_pos(old, key, "Sleeping", &mut n),
            "has_egg" => _ = n.put_bool("HasEgg", old.bool_or(key, false)),
            "life_ticks" => _ = n.put_int("LifeTicks", old.int_or(key, 0)),
            "size" => _ = n.put_int("Size", old.int_or(key, 0)),
            _ => _ = n.put(key, t.clone()),
        }
    }
    n
}
fn block_pos(old: &Compound, key: &str, prefix: &str, n: &mut Compound) {
    if let Some(p) = old.pos_array(key) {
        for (a, v) in ["X", "Y", "Z"].into_iter().zip(p) {
            n.put_int(&format!("{prefix}{a}"), v);
        }
    }
}
fn slot(key: &str) -> Option<(bool, usize)> {
    Some(match key {
        "mainhand" => (true, 0),
        "offhand" => (true, 1),
        "feet" => (false, 0),
        "legs" => (false, 1),
        "chest" => (false, 2),
        "head" => (false, 3),
        _ => return None,
    })
}
fn drop_chances(old: &Compound, n: &mut Compound) {
    let (mut hands, mut armor) = (vec![Tag::Float(0.085); 2], vec![Tag::Float(0.085); 4]);
    for (key, t) in &old.0 {
        if let Some((hand, i)) = slot(key) {
            (if hand { &mut hands } else { &mut armor })[i] = t.clone();
        }
    }
    n.put("HandDropChances", Tag::list(hands));
    n.put("ArmorDropChances", Tag::list(armor));
}
fn equipment(h: Host, old: &Compound, n: &mut Compound) {
    let (mut hands, mut armor) = (vec![Compound::new(); 2], vec![Compound::new(); 4]);
    let mut out = Compound::new();
    for (key, t) in &old.0 {
        let item = || entity_item(h, &sub(t));
        match (slot(key), key.as_str()) {
            (Some((hand, i)), _) => (if hand { &mut hands } else { &mut armor })[i] = item(),
            (_, "body") => {
                armor[2] = item();
                out.put("ArmorItem", Tag::Compound(item()));
            }
            (_, "saddle") => _ = out.put("SaddleItem", Tag::Compound(item())),
            _ => {}
        }
    }
    out.put("HandItems", compounds(hands));
    out.put("ArmorItems", compounds(armor));
    n.combine(out);
}

fn needs_damage(h: Host, id: &str) -> bool {
    crate::pick::stack_of(h, id, 1).is_some_and(|s| h.item_default_component(s.item(), "minecraft:max_damage").is_some())
}
/// The item's `tag` out of its components, or only its damage.
fn put_tag(h: Host, old: &Compound, id: &str, n: &mut Compound) {
    if old.has("components", 10) {
        n.put("tag", Tag::Compound(components(h, &old.compound("components"), id)));
    } else if needs_damage(h, id) {
        let mut t = Compound::new();
        t.put_int("Damage", 0);
        n.put("tag", Tag::Compound(t));
    }
}
fn put_count(old: &Compound, n: &mut Compound, default: Option<i8>) {
    if old.has("count", 3) {
        n.put("Count", Tag::Byte(old.int_or("count", 1) as i8));
    } else if let Some(d) = default {
        n.put("Count", Tag::Byte(d));
    }
}
/// `processEntityItem`.
fn entity_item(h: Host, old: &Compound) -> Compound {
    if !old.has("id", 8) {
        return old.clone();
    }
    let id = old.str_or("id", "");
    let mut n = Compound::new();
    n.put_str("id", id);
    put_count(old, &mut n, None);
    put_tag(h, old, id, &mut n);
    n
}
/// `processEntityItems`: the empty places it lacks come first.
fn entity_items(h: Host, t: &Tag, size: usize) -> Tag {
    let mut l: Vec<Compound> = entries(t)
        .iter()
        .map(|e| {
            let mut n = Compound::new();
            if e.has("id", 8) {
                let id = e.str_or("id", "");
                n.put_str("id", id);
                put_count(e, &mut n, Some(1));
                put_tag(h, e, id, &mut n);
            }
            n
        })
        .collect();
    while l.len() < size {
        l.insert(0, Compound::new());
    }
    compounds(l)
}

fn attributes(t: &Tag) -> Tag {
    let old = entries(t);
    if old.is_empty() {
        return match sub(t).get("modifiers") {
            Some(m) => modifiers(m),
            None => t.clone(),
        };
    }
    let each = |a: &Compound| {
        let mut n = Compound::new();
        let (id, base) = if a.has("type", 8) { ("type", "amount") } else { ("id", "base") };
        n.put_str("Name", attribute(a.str_or(id, "")));
        n.put_double("Base", a.double_or(base, 0.0));
        let m = a.get("modifiers").map(modifiers).filter(|m| !m.items().is_empty());
        if let Some(m) = m {
            n.put("Modifiers", m);
        }
        n
    };
    compounds(old.iter().map(each).collect())
}
fn modifiers(t: &Tag) -> Tag {
    let each = |m: &Compound| {
        let mut n = Compound::new();
        if m.has("type", 8) {
            n.put_str("Name", attribute(m.str_or("type", "")));
            n.put_double("Base", m.double_or("amount", 0.0));
        } else {
            n.put_double("Amount", m.double_or("amount", 0.0));
            n.put_str("Name", if m.str_or("id", "") == "minecraft:random_spawn_bonus" { "Random spawn bonus" } else { "" });
        }
        n.put_int("Operation", ["add_value", "add_multiplied_base", "add_multiplied_total"].iter().position(|o| *o == m.str_or("operation", "")).unwrap_or(0) as i32);
        let id = m.get("UUID").and_then(uuid).unwrap_or_else(random_uuid);
        // `AUTHLIB_CODEC` writes it without dashes.
        n.put_str("UUID", format!("{id:032x}"));
        n
    };
    compounds(entries(t).iter().map(each).collect())
}
fn uuid(t: &Tag) -> Option<u128> {
    match t {
        Tag::String(s) => u128::from_str_radix(&s.replace('-', ""), 16).ok(),
        Tag::IntArray(a) if a.len() == 4 => Some(a.iter().fold(0, |n, i| n << 32 | u128::from(*i as u32))),
        _ => None,
    }
}
pub fn random_uuid() -> u128 {
    use std::hash::{BuildHasher, RandomState};
    let half = || u128::from(RandomState::new().hash_one(std::time::SystemTime::now()));
    (half() << 64 | half()) & !(0xf000 << 64 | 0xc << 60) | 0x4000 << 64 | 0x8 << 60
}
fn attribute(id: &str) -> &str {
    let Some(name) = id.strip_prefix("minecraft:") else { return id };
    const NAMES: [&str; 31] = [
        "generic.armor", "generic.armor_toughness", "generic.attack_damage", "generic.attack_knockback", "generic.attack_speed", "generic.flying_speed",
        "generic.follow_range", "horse.jump_strength", "generic.knockback_resistance", "generic.luck", "generic.max_absorption", "generic.max_health",
        "generic.movement_speed", "zombie.spawn_reinforcements", "player.block_break_speed", "player.block_interaction_range", "generic.burning_time",
        "generic.explosion_knockback_resistance", "player.entity_interaction_range", "generic.fall_damage_multiplier", "generic.gravity",
        "player.mining_efficiency", "generic.movement_efficiency", "generic.oxygen_bonus", "generic.safe_fall_distance", "generic.scale",
        "player.sneaking_speed", "generic.step_height", "player.submerged_mining_speed", "player.sweeping_damage_ratio", "generic.water_movement_efficiency",
    ];
    static FULL: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| NAMES.iter().map(|n| format!("minecraft:{n}")).collect());
    NAMES.iter().position(|n| n.split_once('.').is_some_and(|n| n.1 == name)).map_or(id, |i| &FULL[i])
}

/// `downgradeBlockEntity_to_1_20_4`.
fn block_entity(h: Host, old: Compound) -> Compound {
    let old = check_id(old);
    let mut n = Compound::new();
    for (key, t) in &old.0 {
        match key.as_str() {
            "x" | "y" | "z" => _ = n.put_int(key, old.int_or(key, 0)),
            "id" => _ = n.put_str("id", old.str_or("id", "")),
            "Items" => _ = n.put("Items", items(h, t)),
            "patterns" => _ = n.put("Patterns", patterns(t)),
            "profile" => {
                let s = skull(&sub(t), &n);
                n.put("SkullOwner", s);
            }
            "flower_pos" => _ = n.put("FlowerPos", flower_pos(&old, key)),
            "bees" => _ = n.put("Bees", bees(h, t)),
            "item" => _ = n.put("item", decorated_pot(h, &sub(t))),
            "ticks_since_song_started" => {
                n.put_long("RecordStartTick", 0);
                n.put_long("TickCount", old.long_or(key, 0));
                n.put("IsPlaying", Tag::Byte(0));
            }
            "RecordItem" => _ = n.put(key, record(h, &sub(t), false)),
            "Book" => _ = n.put(key, record(h, &sub(t), true)),
            "CustomName" | "custom_name" => _ = n.put_str("CustomName", component_json(t)),
            _ => _ = n.put(key, t.clone()),
        }
    }
    n
}
fn items(h: Host, t: &Tag) -> Tag {
    let each = |e: Compound| {
        let id = e.has("id", 8).then(|| e.str_or("id", ""))?;
        let mut n = Compound::new();
        n.put_str("id", id);
        put_count(&e, &mut n, None);
        if e.has("Slot", 1) {
            n.put("Slot", Tag::Byte(e.int_or("Slot", 1) as i8));
        }
        put_tag(h, &e, id, &mut n);
        Some(n)
    };
    compounds(entries(t).into_iter().filter_map(each).collect())
}
/// `processItemsTag_Nested`: a container component.
fn nested(h: Host, t: &Tag) -> Tag {
    let each = |e: Compound| {
        let i = e.compound("item");
        let id = i.has("id", 8).then(|| i.str_or("id", ""))?;
        let mut n = Compound::new();
        n.put_str("id", id);
        put_count(&i, &mut n, None);
        n.put("Slot", Tag::Byte(e.int_or("slot", 0) as i8));
        put_tag(h, &i, id, &mut n);
        Some(n)
    };
    compounds(entries(t).into_iter().filter_map(each).collect())
}
fn nested_pot(h: Host, t: &Tag) -> Tag {
    let e = entries(t).into_iter().next().unwrap_or_default();
    let i = e.compound("item");
    if !i.has("id", 8) {
        return Tag::Compound(e);
    }
    let id = i.str_or("id", "");
    let mut n = Compound::new();
    n.put_str("id", id);
    put_count(&i, &mut n, Some(1));
    put_tag(h, &i, id, &mut n);
    Tag::Compound(n)
}

/// `processComponentsTag`.
fn components(h: Host, old: &Compound, item: &str) -> Compound {
    let (mut n, mut be, mut disp) = (Compound::new(), Compound::new(), Compound::new());
    let needs = needs_damage(h, item);
    for (key, t) in &old.0 {
        let same = || t.clone();
        match key.strip_prefix("minecraft:").unwrap_or("") {
            "attribute_modifiers" => _ = n.put("AttributeModifiers", attributes(t)),
            "banner_patterns" => {
                be.put("Patterns", patterns(t));
                be.put_str("id", "minecraft:banner");
            }
            "bees" => {
                be.put("Bees", bees(h, t));
                be.put_str("id", item);
            }
            "block_state" => _ = n.put("BlockStateTag", same()),
            "block_entity_data" => be.combine(block_entity(h, sub(t))),
            "bucket_entity_data" => be.combine(sub(t)),
            "bundle_contents" => _ = n.put("Items", items(h, t)),
            "can_break" => _ = n.put("CanDestroy", same()),
            "can_place_on" => _ = n.put("CanPlaceOn", same()),
            "container" => {
                if item.contains("decorated_pot") {
                    be.put("item", nested_pot(h, t));
                } else {
                    be.put("Items", nested(h, t));
                }
                be.put_str("id", if item.contains("shulker") { "minecraft:shulker_box" } else { item });
            }
            "charged_projectiles" => {
                n.put("ChargedProjectiles", projectiles(h, t));
                n.put_bool("Charged", true);
            }
            "container_loot" => {
                let old = sub(t);
                let mut loot = old.compound("loot_table");
                if old.has("seed", 4) {
                    loot.put_long("LootTableSeed", old.long_or("seed", 0));
                }
                be.put("LootTable", Tag::Compound(loot));
                be.put_str("id", item);
            }
            "custom_data" => n.combine(sub(t)),
            "custom_model_data" => _ = n.put_int("CustomModelData", old.int_or(key, 0)),
            "custom_name" => _ = disp.put_str("Name", component_json(t)),
            "damage" => _ = n.put_int("Damage", old.int_or(key, 0)),
            "debug_stick_state" => _ = n.put("DebugProperty", same()),
            "dyed_color" => _ = disp.put_int("color", sub(t).int_or("rgb", 10_511_680)),
            "enchantments" => _ = n.put("Enchantments", enchantments(&sub(t))),
            "entity_data" => _ = n.put("EntityTag", Tag::Compound(entity(h, &sub(t)))),
            "stored_enchantments" => _ = n.put("StoredEnchantments", enchantments(&sub(t))),
            "fireworks" => _ = n.put("Fireworks", fireworks(&sub(t))),
            "firework_explosion" => _ = n.put("Explosion", explosion(&sub(t))),
            "instrument" => _ = n.put("instrument", same()),
            "item_name" => {
                let mut s = String::new();
                t.snbt(&mut s);
                disp.put_str("Name", s);
            }
            "lock" => {
                be.put("Lock", same());
                be.put_str("id", item);
            }
            "lodestone_tracker" => {
                let old = sub(t);
                if old.has("tracked", 1) {
                    n.put_bool("LodestoneTracked", old.bool_or("tracked", false));
                }
                if old.has("target", 10) {
                    let to = old.compound("target");
                    let of = |k: &str| to.get(k).cloned().unwrap_or_else(|| Tag::Compound(Compound::new()));
                    n.put("LodestoneDimension", of("dimension"));
                    n.put("LodestonePos", of("pos"));
                }
            }
            "lore" => _ = disp.put("Lore", same()),
            "map_id" => _ = n.put("map", same()),
            "map_color" => _ = disp.put("MapColor", same()),
            "map_decorations" => _ = n.put("Decorations", decorations(&sub(t))),
            "note_block_sound" => _ = be.put("note_block_sound", same()),
            "pot_decorations" => {
                be.put("sherds", same());
                be.put_str("id", item);
            }
            "potion_contents" => {
                let old = sub(t);
                if old.has("potion", 8) {
                    n.put_str("Potion", old.str_or("potion", ""));
                }
                for (from, to) in [("custom_color", "CustomPotionColor"), ("custom_effects", "custom_potion_effects")] {
                    if let Some(v) = old.get(from) {
                        n.put(to, v.clone());
                    }
                }
            }
            "profile" => _ = n.put("SkullOwner", skull(&sub(t), &disp)),
            "repair_cost" => _ = n.put_int("RepairCost", old.int_or(key, 0)),
            "recipes" => _ = n.put("Recipes", same()),
            "suspicious_stew_effects" => _ = n.put("effects", same()),
            "trim" => _ = n.put("Trim", same()),
            "writable_book_content" => n.combine(book(&old.compound(key), false)),
            "written_book_content" => n.combine(book(&old.compound(key), true)),
            "unbreakable" => _ = n.put_bool("Unbreakable", sub(t).bool_or("show_in_tooltip", false)),
            _ => {}
        }
    }
    if !be.is_empty() {
        n.put("BlockEntityTag", Tag::Compound(be));
    }
    if !disp.is_empty() {
        n.put("display", Tag::Compound(disp));
    }
    if !n.has("RepairCost", 3) && (item == "minecraft:dragon_head" || needs) {
        n.put_int("RepairCost", 0);
    }
    if !n.has("Damage", 3) && needs {
        n.put_int("Damage", 0);
    }
    n
}
fn decorations(old: &Compound) -> Tag {
    const TYPES: [&str; 34] = [
        "player", "frame", "red_marker", "blue_marker", "target_x", "target_point", "player_off_map", "player_off_limits", "mansion", "monument", "banner_white",
        "banner_orange", "banner_magenta", "banner_light_blue", "banner_yellow", "banner_lime", "banner_pink", "banner_gray", "banner_light_gray", "banner_cyan",
        "banner_purple", "banner_blue", "banner_brown", "banner_green", "banner_red", "banner_black", "red_x", "village_desert", "village_plains", "village_savanna",
        "village_snowy", "village_taiga", "jungle_temple", "swamp_hut",
    ];
    let each = |(key, t): &(String, Tag)| {
        let e = sub(t);
        let of = |k: &str, id: u8| if e.has(k, id) { e.double_or(k, 0.0) } else { 0.0 };
        let mut n = Compound::new();
        n.put_str("id", key.as_str());
        n.put_double("x", of("x", 6));
        n.put_double("z", of("z", 6));
        n.put_double("rot", of("rotation", 5));
        let kind = e.str_or("type", "").strip_prefix("minecraft:").and_then(|k| TYPES.iter().position(|t| *t == k));
        n.put("type", Tag::Byte(kind.unwrap_or(0) as i8));
        n
    };
    compounds(old.0.iter().map(each).collect())
}
fn projectiles(h: Host, t: &Tag) -> Tag {
    let each = |e: Compound| {
        let id = e.has("id", 8).then(|| e.str_or("id", ""))?;
        let mut n = Compound::new();
        n.put_str("id", id);
        put_count(&e, &mut n, Some(1));
        if e.has("components", 10) {
            n.put("tag", Tag::Compound(components(h, &e.compound("components"), id)));
        }
        Some(n)
    };
    compounds(entries(t).into_iter().filter_map(each).collect())
}
fn decorated_pot(h: Host, old: &Compound) -> Tag {
    let mut n = Compound::new();
    let id = old.str_or("id", "");
    for key in old.keys() {
        match key {
            "id" => _ = n.put_str("id", id),
            "count" => _ = n.put("Count", Tag::Byte(old.int_or("count", 1) as i8)),
            "components" => _ = n.put("tag", Tag::Compound(components(h, &old.compound("components"), id))),
            _ => {}
        }
    }
    if !n.has("tag", 10) && old.has("id", 8) && needs_damage(h, id) {
        let mut t = Compound::new();
        t.put_int("Damage", 0);
        n.put("tag", Tag::Compound(t));
    }
    Tag::Compound(n)
}
/// Reads the `levels` of the older component only, as the original does.
fn enchantments(old: &Compound) -> Tag {
    let levels = old.compound("levels");
    let each = |key: &str| {
        let mut n = Compound::new();
        n.put("lvl", Tag::Short(levels.int_or(key, 1) as i16));
        n.put_str("id", if key.contains(':') { key.to_owned() } else { format!("minecraft:{key}") });
        n
    };
    compounds(levels.keys().map(each).collect())
}
fn fireworks(old: &Compound) -> Tag {
    let mut n = Compound::new();
    if old.has("flight_duration", 1) {
        n.put("Flight", Tag::Byte(old.int_or("flight_duration", 1) as i8));
    }
    if old.has_list("explosions", 10) {
        n.put("Explosions", Tag::list(old.list("explosions").iter().map(|e| explosion(&sub(e))).collect()));
    }
    Tag::Compound(n)
}
fn explosion(old: &Compound) -> Tag {
    let mut n = Compound::new();
    if old.has("shape", 8) {
        let shape = ["small_ball", "large_ball", "star", "creeper", "burst"].iter().position(|s| *s == old.str_or("shape", ""));
        n.put("Type", Tag::Byte(shape.unwrap_or(0) as i8));
    }
    for (from, to) in [("colors", "Colors"), ("fade_colors", "FadeColors")] {
        if let Some(c @ Tag::IntArray(_)) = old.get(from) {
            n.put(to, c.clone());
        }
    }
    for (from, to) in [("has_trail", "Trail"), ("has_twinkle", "Flicker")] {
        if old.has(from, 1) {
            n.put_bool(to, old.bool_or(from, false));
        }
    }
    Tag::Compound(n)
}
/// `processRecordItem` and `processBookTag`.
fn record(h: Host, old: &Compound, book: bool) -> Tag {
    let id = old.str_or("id", "");
    let mut n = Compound::new();
    n.put_str("id", id);
    n.put("Count", Tag::Byte(old.int_or("count", 1) as i8));
    if book && old.has("Page", 3) {
        n.put_int("Page", old.int_or("Page", 1));
    }
    if old.has("components", 10) {
        n.put("tag", Tag::Compound(components(h, &old.compound("components"), id)));
    }
    Tag::Compound(n)
}
fn book(old: &Compound, written: bool) -> Compound {
    let (mut n, mut filtered) = (Compound::new(), Compound::new());
    if written {
        if old.has("author", 8) {
            n.put_str("author", old.str_or("author", "?"));
        }
        if old.has("title", 10) {
            n.put_str("title", old.compound("title").str_or("raw", ""));
        }
        if old.has("resolved", 1) {
            n.put_bool("resolved", old.bool_or("resolved", false));
        }
        if old.has("generation", 3) {
            n.put_int("generation", old.int_or("generation", 1));
        }
    }
    // Text that is no JSON stays as it is.
    let again = |s: &str| read_text(s).map_or_else(|| s.to_owned(), |j| compact(&j));
    let mut pages = vec![];
    if old.has_list("pages", 10) {
        for p in old.list("pages").iter().map(sub) {
            if written && p.has("filtered", 8) {
                let f = p.str_or("filtered", "");
                filtered.put_str(f, again(f));
            }
            pages.push(Tag::str(again(p.str_or("raw", ""))));
        }
    }
    if !pages.is_empty() {
        n.put("pages", Tag::list(pages));
    }
    if !filtered.is_empty() {
        n.put("filtered_pages", Tag::Compound(filtered));
    }
    n
}
fn patterns(t: &Tag) -> Tag {
    const COLORS: [&str; 16] = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];
    const NAMES: [(&str, &str); 41] = [
        ("base", "b"), ("square_bottom_left", "bl"), ("square_bottom_right", "br"), ("square_top_left", "tl"), ("square_top_right", "tr"), ("stripe_bottom", "bs"),
        ("stripe_top", "ts"), ("stripe_left", "ls"), ("stripe_right", "rs"), ("stripe_center", "cs"), ("stripe_middle", "ms"), ("stripe_downright", "drs"),
        ("stripe_downleft", "dls"), ("small_stripes", "ss"), ("cross", "cr"), ("straight_cross", "sc"), ("triangle_bottom", "bt"), ("triangle_top", "tt"),
        ("triangles_bottom", "bts"), ("triangles_top", "tts"), ("diagonal_left", "ld"), ("diagonal_up_right", "rd"), ("diagonal_up_left", "lud"),
        ("diagonal_right", "rud"), ("circle", "mc"), ("rhombus", "mr"), ("half_vertical", "vh"), ("half_horizontal", "hh"), ("half_vertical_right", "vhr"),
        ("half_horizontal_bottom", "hhb"), ("border", "bo"), ("curly_border", "cbo"), ("gradient", "gra"), ("gradient_up", "gru"), ("bricks", "bri"),
        ("globe", "glb"), ("creeper", "cre"), ("skull", "sku"), ("flower", "flo"), ("mojang", "moj"), ("piglin", "pig"),
    ];
    let each = |e: &Compound| {
        let mut n = Compound::new();
        let name = e.str_or("pattern", "").strip_prefix("minecraft:").and_then(|p| NAMES.iter().find(|n| n.0 == p));
        n.put_str("Pattern", name.map_or("b", |n| n.1));
        n.put_int("Color", COLORS.iter().position(|c| *c == e.str_or("color", "")).unwrap_or(0) as i32);
        n
    };
    compounds(entries(t).iter().map(each).collect())
}
fn skull(old: &Compound, names: &Compound) -> Tag {
    let mut name = old.str_or("name", "").to_owned();
    if name.is_empty()
        && let Some(custom) = ["Name", "CustomName"].iter().map(|k| names.str_or(k, "")).find(|n| !n.is_empty())
    {
        // `tryCollapseToString`: only a text without style or siblings.
        name = match read_text(custom) {
            Some(Json::Str(s)) => s,
            _ => custom.to_owned(),
        };
    }
    let mut n = Compound::new();
    n.put_str("Name", name);
    let id = old.get("id").and_then(uuid).unwrap_or(0);
    n.put("Id", Tag::IntArray((0..4).map(|i| (id >> (96 - 32 * i)) as u32 as i32).collect()));
    let mut props = Compound::new();
    for p in old.list("properties").iter().map(sub).filter(|p| p.str_or("name", "") == "textures") {
        let mut v = Compound::new();
        v.put_str("Value", p.str_or("value", ""));
        props.put("textures", compounds(vec![v]));
    }
    n.put("Properties", Tag::Compound(props));
    Tag::Compound(n)
}
fn flower_pos(old: &Compound, key: &str) -> Tag {
    let mut n = Compound::new();
    block_pos(old, key, "", &mut n);
    Tag::Compound(n)
}
fn bees(h: Host, t: &Tag) -> Tag {
    let each = |e: &Compound| {
        let mut n = Compound::new();
        n.put_int("TicksInHive", e.int_or("ticks_in_hive", 0));
        n.put_int("MinOccupationTicks", e.int_or("min_ticks_in_hive", 0));
        n.put("EntityData", Tag::Compound(entity(h, &e.compound("entity_data"))));
        n
    };
    compounds(entries(t).iter().map(each).collect())
}

/// A text component as JSON; one of nothing but text is a string.
fn text(t: &Tag) -> Json {
    match t {
        Tag::String(s) => Json::t(s),
        Tag::Compound(c) => match c.0.as_slice() {
            [(k, Tag::String(s))] if k == "text" => Json::t(s),
            l => Json::Obj(l.iter().map(|(k, v)| (k.clone(), field(k, v))).collect()),
        },
        Tag::List(_, l) => Json::Arr(l.iter().map(text).collect()),
        t => field("", t),
    }
}
fn field(key: &str, t: &Tag) -> Json {
    const FLAGS: [&str; 7] = ["bold", "italic", "underlined", "strikethrough", "obfuscated", "interpret", "hat"];
    match t {
        Tag::Byte(b) if FLAGS.contains(&key) => Json::Bool(*b != 0),
        Tag::String(_) | Tag::Compound(_) | Tag::List(..) => text(t),
        Tag::IntArray(a) => Json::Arr(a.iter().map(|i| Json::n(*i)).collect()),
        Tag::LongArray(a) => Json::Arr(a.iter().map(|i| Json::Num(i.to_string())).collect()),
        t => t.as_i64().filter(|_| !matches!(t, Tag::Float(_) | Tag::Double(_))).map_or_else(|| Json::Num(format!("{:?}", t.as_f64().unwrap_or(0.0))), |i| Json::Num(i.to_string())),
    }
}
fn component_json(t: &Tag) -> String {
    compact(&text(t))
}
/// `JsonParser.parseString` then the component codec, for what the codec takes.
fn read_text(s: &str) -> Option<Json> {
    let s = s.trim();
    if mod_api::serde_json::from_str::<mod_api::serde_json::Value>(s).is_ok() {
        return match Json::parse(s)? {
            Json::Obj(o) => match o.as_slice() {
                [(k, Json::Str(t))] if k == "text" => Some(Json::t(t)),
                _ => Some(Json::Obj(o)),
            },
            j @ (Json::Str(_) | Json::Arr(_)) => Some(j),
            _ => None,
        };
    }
    // Gson takes one bare word for a string.
    let bare = !s.is_empty() && !s.contains(|c: char| c.is_whitespace() || "{}[]:,;=\\/#\"'".contains(c));
    bare.then(|| Json::t(s))
}
/// Gson without pretty printing.
fn compact(j: &Json) -> String {
    match j {
        Json::Arr(l) => format!("[{}]", l.iter().map(compact).collect::<Vec<_>>().join(",")),
        Json::Obj(o) => format!("{{{}}}", o.iter().map(|(k, v)| format!("{}:{}", Json::t(k).write(), compact(v))).collect::<Vec<_>>().join(",")),
        j => j.write(),
    }
}
