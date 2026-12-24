//! Facts about blocks that `net.minecraft` keeps in block classes.
use crate::st::St;

/// `BlockBehaviour.instrument()` of the block under a note block.
pub fn instrument(s: St) -> &'static str {
    let id = s.id();
    let end = |e: &[&str]| e.iter().any(|e| id.ends_with(e));
    match id {
        "gold_block" => "bell",
        "clay" => "flute",
        "packed_ice" => "chime",
        "bone_block" => "xylophone",
        "iron_block" => "iron_xylophone",
        "soul_sand" => "cow_bell",
        "pumpkin" | "carved_pumpkin" => "didgeridoo",
        "emerald_block" => "bit",
        "hay_block" => "banjo",
        "glowstone" => "pling",
        "sand" | "red_sand" | "gravel" | "suspicious_sand" | "suspicious_gravel" => "snare",
        "sea_lantern" | "beacon" => "hat",
        _ if end(&["_wool"]) => "guitar",
        _ if end(&["concrete_powder"]) => "snare",
        _ if end(&["glass", "glass_pane"]) => "hat",
        _ if end(&["_log", "_wood", "_planks", "_stem", "_hyphae", "bookshelf", "chest", "_sign", "_door", "_fence", "_fence_gate"])
            && !id.starts_with("iron") && !id.contains("nether_brick") =>
        {
            "bass"
        }
        _ if end(&["stone", "_ore", "bricks", "brick_slab", "_concrete", "_terracotta", "deepslate", "andesite", "diorite", "granite", "basalt", "obsidian", "netherrack", "blackstone"]) => "basedrum",
        _ => "harp",
    }
}

/// `CachedTagManager.buildReplaceableCache`: the tags whose blocks may stand in for each other. (The
/// fans' and glass panes' own lists name single blocks, which `isInSameGroup` never pairs.)
const GROUPS: [&str; 45] = [
    "air", "anvil", "bars", "beds", "buttons", "candle_cakes", "candles", "ceiling_hanging_signs", "chains", "concrete", "concrete_powders", "copper",
    "copper_chests", "copper_golem_statues", "coral_plants", "doors", "fence_gates", "fences", "flower_pots", "flowers", "glazed_terracotta", "impermeable",
    "lanterns", "leaves", "lightning_rods", "logs", "planks", "pressure_plates", "sand", "shulker_boxes", "slabs", "stairs", "standing_signs", "stone_bricks",
    "stone_buttons", "terracotta", "trapdoors", "wall_hanging_signs", "wall_signs", "walls", "wooden_buttons", "wooden_shelves", "wool", "wool_carpets", "wall_corals",
];
static GROUP: std::sync::RwLock<Vec<u8>> = std::sync::RwLock::new(Vec::new());

/// `CachedTagManager.startCache`, on joining a world.
pub fn read_groups(host: &dyn mod_api::ClientHost) {
    let tags: Vec<String> = GROUPS.iter().map(|t| format!("minecraft:{t}")).collect();
    let l = crate::st::table().blocks.iter().map(|b| tags.iter().position(|t| host.block_in_tag(b.key, t) == Some(true)).map_or(0, |i| i as u8 + 1)).collect();
    *GROUP.write().unwrap() = l;
}

/// `CachedTagUtils.matchReplaceableBlockTag`: the block's group, 0 for none.
pub fn group(s: St) -> u8 {
    GROUP.read().unwrap().get(s.block_index() as usize).copied().unwrap_or(0)
}
/// `BlockUtils.isInSameGroup`.
pub fn same_group(a: St, b: St) -> bool {
    let g = group(a);
    g != 0 && g == group(b)
}
/// `BlockUtils.matchPropertiesOnly`.
pub fn same_props(a: St, b: St) -> bool {
    let (p, q) = (&a.info().props, &b.info().props);
    p.len() == q.len() && p.iter().all(|x| q.contains(x)) && a.props().all(|(k, v)| b.get(k) == Some(v))
}
/// `BlockUtils.areStatesEqualIgnoringAge`.
pub fn equal_ignoring_age(a: St, b: St) -> bool {
    a == b || a.same_block(b) && a.props().all(|(k, v)| k.eq_ignore_ascii_case("age") || b.get(k) == Some(v))
}
/// The blocks a list entry stands for: a block, or a tag with `#`.
pub fn names(host: &dyn mod_api::ClientHost, entry: &str) -> Vec<&'static str> {
    if let Some(tag) = entry.strip_prefix('#') {
        let tag = if tag.contains(':') { tag.to_string() } else { format!("minecraft:{tag}") };
        return crate::st::table().blocks.iter().filter(|b| host.block_in_tag(b.key, &tag) == Some(true)).map(|b| b.default.name()).collect();
    }
    crate::st::block(entry).map(|s| s.name()).into_iter().collect()
}
