//! `MaterialCache`, `InventoryUtils` and the pick block parts of `WorldUtils`.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, atomic::{AtomicUsize, Ordering::Relaxed}};

use mod_api::{ClientHost, ItemKey, ItemStack};

use crate::app;
use crate::cfg::Get;
use crate::msg;
use crate::native_api::Native;
use crate::options::generic as g;
use crate::st::St;
use crate::tool::ToolMode;
use crate::trace::{self, Target, View};

// ---- MaterialCache

#[derive(Default)]
struct Cache {
    build: HashMap<St, Option<ItemStack>>,
    display: HashMap<St, Option<ItemStack>>,
}
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

pub fn clear_cache() {
    *CACHE.lock().unwrap() = Cache::default();
}
pub fn stack_of(host: &dyn ClientHost, id: &str, count: u32) -> Option<ItemStack> {
    ItemStack::new(mod_api::Identifier::parse(id).ok().and_then(|i| host.item_key(&i))?, count)
}
/// `getRequiredBuildItemForState`; with a place in the schematic world, the block's own item there.
pub fn build_item(n: &dyn Native, s: St, at: Option<crate::pos::P>) -> Option<ItemStack> {
    if let Some(i) = CACHE.lock().unwrap().build.get(&s) {
        return i.clone();
    }
    let i = match item_override(n.host(), s) {
        Some(i) => i,
        None => {
            let tile = at.and_then(|p| app::lock().manager.world.tile(p).cloned());
            n.clone_item(s, tile.as_ref())
        }
    };
    let i = i.map(|i| sized(s, i));
    CACHE.lock().unwrap().build.insert(s, i.clone());
    i
}
/// `getItemForDisplayNameForState`: `Block.asItem`.
pub fn display_item(host: &dyn ClientHost, s: St) -> Option<ItemStack> {
    if let Some(i) = CACHE.lock().unwrap().display.get(&s) {
        return i.clone();
    }
    let i = as_item(host, s).map(|i| sized(s, i));
    CACHE.lock().unwrap().display.insert(s, i.clone());
    i
}
/// `Block.asItem().getDefaultInstance()`.
pub fn as_item(host: &dyn ClientHost, s: St) -> Option<ItemStack> {
    let k = host.block_item(s.key())?;
    (k.id(host).to_string() != "minecraft:air").then(|| ItemStack::of(k))
}
/// The block a `BlockItem` places, in its default state.
pub fn item_block(host: &dyn ClientHost, s: &ItemStack) -> Option<St> {
    let b = host.item_block(s.item())?;
    crate::st::block(&b.id(host).to_string())
}
/// `getRequiredBuildItemForState(state)` without a world.
pub fn material_item(host: &dyn ClientHost, s: St) -> Option<ItemStack> {
    if let Some(i) = CACHE.lock().unwrap().build.get(&s) {
        return i.clone();
    }
    let i = item_override(host, s).unwrap_or_else(|| as_item(host, s)).map(|i| sized(s, i));
    CACHE.lock().unwrap().build.insert(s, i.clone());
    i
}
/// `getStateToItemOverride`; `Some(None)` is no item at all.
fn item_override(host: &dyn ClientHost, s: St) -> Option<Option<ItemStack>> {
    let one = |id: &str| Some(stack_of(host, id, 1));
    match s.id() {
        "piston_head" | "moving_piston" | "nether_portal" | "end_portal" | "end_gateway" => Some(None),
        "farmland" => one("minecraft:dirt"),
        "brown_mushroom_block" | "red_mushroom_block" => one(s.name()),
        l @ ("lava" | "water") => {
            if s.int("level") == 0 { one(&format!("minecraft:{l}_bucket")) } else { Some(None) }
        }
        _ if s.get("half") == Some("upper") => Some(None),
        _ if s.get("part") == Some("head") && s.has("occupied") => Some(None),
        _ => None,
    }
}
/// `overrideStackSize`.
fn sized(s: St, mut i: ItemStack) -> ItemStack {
    let id = s.id();
    let n = if s.get("type") == Some("double") && id.ends_with("slab") {
        2
    } else if id == "snow" {
        s.int("layers")
    } else if id == "turtle_egg" {
        s.int("eggs")
    } else if id == "sea_pickle" {
        s.int("pickles")
    } else if s.has("candles") {
        s.int("candles")
    } else if matches!(id, "glow_lichen" | "sculk_vein" | "resin_clump") {
        ["down", "up", "north", "south", "west", "east"].into_iter().filter(|d| s.flag(d)).count() as i32
    } else {
        return i;
    };
    if n > 0 {
        let _ = i.set_count(n as u32);
    }
    i
}
/// `getItems`: what a potted plant or a filled cauldron is made of.
pub fn items_of(host: &dyn ClientHost, s: St) -> Vec<ItemStack> {
    let id = s.id();
    let one = |id: &str| stack_of(host, id, 1);
    if let Some(plant) = id.strip_prefix("potted_") {
        let plant = match plant {
            "azalea_bush" => "azalea",
            "flowering_azalea_bush" => "flowering_azalea",
            p => p,
        };
        return [one("minecraft:flower_pot"), one(&format!("minecraft:{plant}"))].into_iter().flatten().collect();
    }
    let water = || {
        let mut c = mod_api::Compound::default();
        c.insert("minecraft:potion_contents".into(), mod_api::Tag::compound([("potion", mod_api::Tag::String("minecraft:water".into()))]));
        one("minecraft:potion").map(|mut p| {
            let _ = p.set_components(c);
            p
        })
    };
    let rest = match id {
        "lava_cauldron" => vec![one("minecraft:lava_bucket")],
        "powder_snow_cauldron" => vec![one("minecraft:powder_snow_bucket")],
        "water_cauldron" => match s.int("level") {
            1 => vec![water()],
            2 => vec![water(), water()],
            3 => vec![one("minecraft:water_bucket")],
            _ => vec![],
        },
        _ => return material_item(host, s).into_iter().collect(),
    };
    one("minecraft:cauldron").into_iter().chain(rest.into_iter().flatten()).collect()
}
/// `requiresMultipleItems`.
pub fn needs_several(s: St) -> bool {
    let id = s.id();
    id.starts_with("potted_") || (id != "cauldron" && id.ends_with("cauldron"))
}

// ---- EntityUtils

pub fn creative(host: &dyn ClientHost) -> bool {
    host.local_player().and_then(|p| p.abilities(host)).is_some_and(|a| a.instabuild)
}
pub fn held(host: &dyn ClientHost, offhand: bool) -> Option<ItemStack> {
    host.local_held_stack(if offhand { mod_api::Hand::Off } else { mod_api::Hand::Main })
}
/// `hasToolItem`.
pub fn has_tool_item(host: &dyn ClientHost) -> bool {
    let components = g::TOOL_ITEM_COMPONENTS.s();
    if !components.is_empty() && components != "empty" {
        match host.item_from_snbt(&components).or_else(|| parse_item(host, &components)) {
            Some(tool) => return [false, true].into_iter().any(|o| held(host, o).is_some_and(|h| h.same_item(&tool) && h.same_components(&tool))),
            None => g::TOOL_ITEM_COMPONENTS.put("empty"),
        }
    }
    let name = g::TOOL_ITEM.s();
    let tool = match parse_item(host, &name) {
        Some(t) => t,
        None => {
            g::TOOL_ITEM.put("minecraft:stick");
            let Some(t) = parse_item(host, "minecraft:stick") else { return false };
            t
        }
    };
    if tool.item().id(host).to_string() == "minecraft:air" {
        return held(host, false).is_none();
    }
    [false, true].into_iter().any(|o| held(host, o).is_some_and(|h| h.same_item(&tool)))
}
/// `hasToolItemInHand(MAIN_HAND)`.
pub fn tool_in_main_hand(host: &dyn ClientHost) -> bool {
    if g::TOOL_ITEM.s() == "minecraft:air" && matches!(g::TOOL_ITEM_COMPONENTS.s().as_str(), "" | "empty") {
        return held(host, false).is_none();
    }
    let tool = host.item_from_snbt(&g::TOOL_ITEM_COMPONENTS.s()).filter(|_| g::TOOL_ITEM_COMPONENTS.s() != "empty");
    match (tool, held(host, false)) {
        (Some(t), Some(h)) => h.same_item(&t) && h.same_components(&t),
        (None, Some(h)) => parse_item(host, &g::TOOL_ITEM.s()).is_some_and(|t| h.same_item(&t)),
        _ => false,
    }
}
/// `ItemStack.getMaxStackSize`.
pub fn max_stack(host: &dyn ClientHost, s: &ItemStack) -> i32 {
    host.max_stack_size(s.item()).map_or(64, |n| n as i32).max(1)
}
/// `InventoryUtils.getItemStackFromString`.
pub fn parse_item(host: &dyn ClientHost, s: &str) -> Option<ItemStack> {
    let id = s.split(['[', '{']).next()?.trim();
    let id = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
    stack_of(host, &id, 1)
}
/// `getUsedHandForItem`: false for the main hand, true for the off hand.
pub fn used_hand(host: &dyn ClientHost, stack: &ItemStack) -> Option<bool> {
    match held(host, false) {
        Some(m) => m.same_item(stack).then_some(false),
        None => held(host, true).is_some_and(|o| o.same_item(stack)).then_some(true),
    }
}

// ---- InventoryUtils

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn pick_slots() -> Vec<usize> {
    let mut out = vec![];
    for n in g::PICK_BLOCKABLE_SLOTS.s().split(',').filter_map(|p| p.parse::<i32>().ok()) {
        let n = n - 1;
        if (0..9).contains(&n) && !out.contains(&(n as usize)) {
            out.push(n as usize);
        }
    }
    out
}
type Inventory = Vec<Option<ItemStack>>;

pub fn inventory(host: &dyn ClientHost) -> Inventory {
    host.local_inventory().unwrap_or_default()
}
/// `Inventory.findSlotMatchingItem`.
pub fn find_slot(inv: &Inventory, stack: &ItemStack) -> Option<usize> {
    inv.iter().position(|s| s.as_ref().is_some_and(|s| s.same_item(stack) && s.same_components(stack) && s.damage() == stack.damage()))
}
fn can_pick_to(host: &dyn ClientHost, inv: &Inventory, slots: &[usize], slot: usize) -> bool {
    if !slots.contains(&slot) {
        return false;
    }
    let Some(s) = inv.get(slot).and_then(|s| s.as_ref()) else { return true };
    !(g::PICK_BLOCK_AVOID_DAMAGEABLE.on() && mod_api::ItemResource::of(s).damageable(host)) && !(g::PICK_BLOCK_AVOID_TOOLS.on() && regular_tool(host, s))
}
/// `EquipmentUtils.isRegularTool`.
fn regular_tool(host: &dyn ClientHost, s: &ItemStack) -> bool {
    let id = s.item().id(host).to_string();
    ["_pickaxe", "_axe", "_hoe", "_shovel"].iter().any(|t| id.ends_with(t)) || (id.ends_with("shears") && host.item_default_component(s.item(), "minecraft:tool").is_some())
}
/// `getPickBlockTargetSlot`.
fn target_slot(host: &dyn ClientHost, inv: &Inventory) -> Option<usize> {
    let slots = pick_slots();
    let now = host.local_selected_slot()? as usize;
    if slots.is_empty() {
        return None;
    }
    if can_pick_to(host, inv, &slots, now) {
        return Some(now);
    }
    if NEXT.load(Relaxed) >= slots.len() {
        NEXT.store(0, Relaxed);
    }
    for _ in 0..slots.len() {
        let slot = slots[NEXT.load(Relaxed)];
        NEXT.store((NEXT.load(Relaxed) + 1) % slots.len(), Relaxed);
        if can_pick_to(host, inv, &slots, slot) {
            return Some(slot);
        }
    }
    None
}
/// `setPickedItemToHand(sourceSlot, stack, mc)`.
pub fn to_hand(n: &mut dyn Native, source: Option<usize>, stack: &ItemStack) {
    if let Some(s) = source.filter(|s| *s < 9) {
        let _ = n.host_mut().select_hotbar_slot(s as u8);
        return;
    }
    let slots = pick_slots();
    if slots.is_empty() {
        return msg::warn(tr!("litematica.message.warn.pickblock.no_valid_slots_configured"));
    }
    let inv = inventory(n.host());
    let slot = slots.iter().copied().find(|s| inv.get(*s).is_some_and(|s| s.is_none())).or_else(|| target_slot(n.host(), &inv));
    let Some(slot) = slot else {
        return msg::warn(tr!("litematica.message.warn.pickblock.no_suitable_slot_found"));
    };
    let _ = n.host_mut().select_hotbar_slot(slot as u8);
    if creative(n.host()) {
        n.put_in_slot(slot, Some(stack));
    } else {
        swap_to_main_hand(n, stack, slot);
    }
    crate::easy::picked_now();
}
/// malilib's `InventoryUtils.swapItemToMainHand`, in survival.
fn swap_to_main_hand(n: &mut dyn Native, stack: &ItemStack, selected: usize) {
    let inv = inventory(n.host());
    if inv.get(selected).and_then(|s| s.as_ref()).is_some_and(|h| h.same_item(stack)) {
        return;
    }
    // findSlotWithItem from the last menu slot: the hotbar's end, then the rest from its end.
    let like = |s: &ItemStack| {
        let (mut a, mut b) = (s.clone(), stack.clone());
        a.clear_damage();
        b.clear_damage();
        a.same_item(&b) && a.same_components(&b)
    };
    let found = (0..9).rev().chain((9..inv.len()).rev()).find(|i| inv[*i].as_ref().is_some_and(like));
    if let Some(i) = found.filter(|i| *i != selected) {
        n.host_mut().swap_inventory_slots(i as u8, selected as u8);
    }
}
/// `getStoredItems` holding the item, whatever its components.
pub fn box_holds(host: &dyn ClientHost, shulker: &ItemStack, item: &ItemStack) -> bool {
    shulker.contained_stacks(host).iter().any(|s| s.same_item(item))
}
/// `schematicWorldPickBlock`.
pub fn pick_from_schematic(n: &mut dyn Native, stack: Option<&ItemStack>, pos: crate::pos::P) {
    let Some(stack) = stack else { return };
    let mut stack = stack.clone();
    let inv = inventory(n.host());
    if creative(n.host()) {
        let tile = app::lock().manager.world.tile(pos).cloned();
        if let Some(t) = tile.filter(|_| ctrl_down()) {
            let air = n.host().client_session().client_level().is_some_and(|l| trace::client_state(n.host(), l, pos).is_air());
            if air {
                stack = n.with_tile(&stack, &t);
            }
        }
        to_hand(n, find_slot(&inv, &stack), &stack);
        // handleCreativeModeItemAdd of what is held now.
        if let (Some(s), Some(h)) = (n.host().local_selected_slot(), held(n.host(), false)) {
            n.put_in_slot(s as usize, Some(&h));
        }
        return;
    }
    let slot = find_slot(&inv, &stack);
    let selected = n.host().local_selected_slot().map(usize::from);
    match slot {
        Some(s) if selected != Some(s) => to_hand(n, slot, &stack),
        None if g::PICK_BLOCK_SHULKERS.on() => {
            // findSlotWithBoxWithItem: the inventory's rows, then the hotbar.
            let boxed = (9..inv.len()).chain(0..9).find(|i| inv[*i].as_ref().is_some_and(|b| box_holds(n.host(), b, &stack)));
            if let Some(b) = boxed.and_then(|i| inv[i].clone()) {
                to_hand(n, find_slot(&inv, &b), &b);
            }
        }
        _ => {}
    }
}
pub fn ctrl_down() -> bool {
    crate::input::held(if cfg!(target_os = "macos") { "LEFT_SUPER" } else { "LEFT_CONTROL" })
        || crate::input::held(if cfg!(target_os = "macos") { "RIGHT_SUPER" } else { "RIGHT_CONTROL" })
}

// ---- WorldUtils

/// `Player.blockInteractionRange`.
pub fn reach(host: &dyn ClientHost) -> f64 {
    host.local_player().and_then(|p| host.living(p.entity()).and_then(|l| l.attribute_value(host, "minecraft:block_interaction_range"))).unwrap_or(4.5)
}
/// `getValidBlockRange`.
pub fn block_range(host: &dyn ClientHost) -> f64 {
    let reach = reach(host);
    if g::EASY_PLACE_VANILLA_REACH.on() { reach } else { reach + 1.0 }
}
/// `InputHandler`/`KeyCallbacks` ask this before a pick block.
pub fn should_pick(_host: &dyn ClientHost) -> bool {
    g::PICK_BLOCK_ENABLED.on() && app::lock().mode != ToolMode::Rebuild
}
/// `setToolModeBlockState`.
pub fn set_tool_block(host: &dyn ClientHost, mode: ToolMode, primary: bool) {
    let Some(view) = View::of(host) else { return };
    let a = app::lock();
    let s = match trace::generic(host, &a, &view, block_range(host), true, false, None) {
        Some(Target::Schematic(h)) => a.manager.world.get(h.pos),
        Some(Target::Vanilla(h)) => host.client_session().client_level().map_or(crate::st::AIR, |l| trace::client_state(host, l, h.pos)),
        _ => crate::st::AIR,
    };
    if primary { mode.set_primary(Some(s)) } else { mode.set_secondary(Some(s)) }
}
/// `doSchematicWorldPickBlock`.
pub fn pick_block(n: &mut dyn Native, closest: bool) -> bool {
    let Some((p, s)) = (|| {
        let view = View::of(n.host())?;
        let a = app::lock();
        let range = block_range(n.host());
        let p = if closest {
            trace::schematic_if_closest(n.host(), &a, &view, range, false).map(|h| h.pos)
        } else {
            trace::furthest_block(n.host(), &a, &view, range, true)
        }?;
        Some((p, a.manager.world.get(p)))
    })() else {
        return false;
    };
    let stack = build_item(n, s, Some(p));
    pick_from_schematic(n, stack.as_ref(), p);
    true
}

/// The registry key of an item's id.
pub fn key(host: &dyn ClientHost, id: &str) -> Option<ItemKey> {
    mod_api::Identifier::parse(id).ok().and_then(|i| host.item_key(&i))
}
