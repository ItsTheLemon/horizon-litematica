//! `EasyPlaceUtils`, the easy place parts of `WorldUtils`, and what `PlacementHandler` sends.
use std::sync::{Mutex, atomic::{AtomicBool, Ordering::Relaxed}};
use std::time::{Duration, Instant};

use mod_api::ClientHost;

use crate::app;
use crate::cfg::Get;
use crate::msg;
use crate::native_api::{Click, Native, Used, can_be_replaced};
use crate::options::{generic as g, hotkeys as hk, info_overlays as io};
use crate::pick;
use crate::pos::{self, Dir, P};
use crate::st::St;
use crate::tool::ToolMode;
use crate::trace::{self, Hit, Target, View, World};

type V = [f64; 3];

static POSITIONS: Mutex<Vec<(P, Instant)>> = Mutex::new(Vec::new());
static LAST_PICK: Mutex<Option<Instant>> = Mutex::new(None);
static HANDLING: AtomicBool = AtomicBool::new(false);
static FIRST_CLICK: AtomicBool = AtomicBool::new(false);
static FIRST_RESTRICTED: AtomicBool = AtomicBool::new(false);

/// `setEasyPlaceLastPickBlockTime`.
pub fn picked_now() {
    *LAST_PICK.lock().unwrap() = Some(Instant::now());
}
pub fn too_fast() -> bool {
    let wait = Duration::from_millis(g::EASY_PLACE_SWAP_INTERVAL.i().max(0) as u64);
    LAST_PICK.lock().unwrap().is_some_and(|t| t.elapsed() < wait)
}
pub fn is_cached(p: P) -> bool {
    let mut l = POSITIONS.lock().unwrap();
    l.retain(|e| e.1.elapsed() <= Duration::from_secs(2));
    l.iter().any(|e| e.0 == p)
}
pub fn cache(p: P) {
    POSITIONS.lock().unwrap().push((p, Instant::now()));
}

// ---- the protocols

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Protocol {
    None,
    SlabOnly,
    V2,
    V3,
}
/// `getEffectiveProtocolVersion`.
pub fn protocol(host: &dyn ClientHost) -> Protocol {
    match g::EASY_PLACE_PROTOCOL.s().as_str() {
        "v3" => Protocol::V3,
        "v2" => Protocol::V2,
        "slabs_only" => Protocol::SlabOnly,
        "none" => Protocol::None,
        _ if local_server(host) || crate::status::SERVUX.load(Relaxed) || crate::servux::present() => Protocol::V3,
        _ if crate::status::CARPET.load(Relaxed) => Protocol::V2,
        _ => Protocol::SlabOnly,
    }
}
pub fn local_server(host: &dyn ClientHost) -> bool {
    host.client_session().client_server().is_some_and(|s| s.integrated_local)
}
/// `BlockUtils.getFirstDirectionProperty`: the first property whose values are directions.
pub fn direction_prop(s: St) -> Option<(&'static str, &'static [String])> {
    s.info().props.iter().find(|(n, v)| (n == "facing" || n == "vertical_direction") && v.iter().all(|v| Dir::parse(v).is_some())).map(|(n, v)| (n.as_str(), v.as_slice()))
}
/// Whether a property's values are `Direction`s.
pub fn direction_like(name: &str, values: &[String]) -> bool {
    (name == "facing" || name == "vertical_direction") && values.iter().all(|v| Dir::parse(v).is_some())
}
/// `BlockUtils.getFirstPropertyFacingValue`.
pub fn facing(s: St) -> Option<Dir> {
    s.get(direction_prop(s)?.0).and_then(Dir::parse)
}
const WHITELIST: [&str; 20] = [
    "inverted", "open", "attachment", "axis", "half", "face", "type", "mode", "hinge", "facing", "orientation", "shape", "copper_golem_pose", "bites", "delay", "note", "rotation", "powered", "waterlogged", "vertical_direction",
];
/// Whether the property is one of `WHITELISTED_PROPERTIES`: objects there, so the same name on
/// another property (a door's `half`, a piston head's `type`) doesn't count.
fn whitelisted(s: St, name: &str, values: &[String]) -> bool {
    let has = |v: &str| values.iter().any(|x| x == v);
    match name {
        "powered" | "waterlogged" | "vertical_direction" => false,
        "half" => has("top"),
        "type" => has("double") || has("single"),
        "axis" => values.len() == 3,
        "mode" => has("subtract"),
        "facing" => matches!(values.len(), 4..=6),
        "shape" => has("ascending_north") || has("inner_left"),
        "face" => has("floor"),
        "attachment" => has("double_wall"),
        "rotation" => values.len() == 16,
        "hinge" | "orientation" | "copper_golem_pose" | "bites" | "delay" | "note" | "open" | "inverted" => {
            let _ = s;
            true
        }
        _ => WHITELIST.contains(&name) && false,
    }
}
/// The order `Comparable.compareTo` gives a property's values: enum constants and numbers as
/// declared, booleans false first.
fn ordered(name: &str, values: &[String]) -> Vec<String> {
    let mut v = values.to_vec();
    if v.iter().all(|x| x == "true" || x == "false") {
        v.sort();
    } else if v.iter().all(|x| x.parse::<i32>().is_ok()) {
        v.sort_by_key(|x| x.parse::<i32>().unwrap());
    } else if v.iter().all(|x| Dir::parse(x).is_some()) {
        v.sort_by_key(|x| Dir::ALL.iter().position(|d| Some(*d) == Dir::parse(x)));
    } else {
        let _ = name;
    }
    v
}
fn bits(n: usize) -> u32 {
    n.next_power_of_two().trailing_zeros()
}
/// `applyPlacementProtocolV3(pos, state, hitVec)`.
pub fn hit_v3(p: P, s: St, hit: V) -> V {
    let mut props: Vec<(&str, &[String])> = s.info().props.iter().map(|(n, v)| (n.as_str(), v.as_slice())).collect();
    if props.is_empty() {
        return hit;
    }
    let (mut value, mut shift, mut count) = (0i32, 1u32, 0);
    let first = direction_prop(s);
    if let Some((n, _)) = first.filter(|f| f.0 != "vertical_direction") {
        let d = s.get(n).and_then(Dir::parse).unwrap_or(Dir::Down);
        value |= (d as i32) << shift;
        shift += 3;
        count += 1;
    }
    props.sort_by_key(|p| p.0);
    for (n, v) in props {
        if first.is_some_and(|f| f.0 == n) || !whitelisted(s, n, v) {
            continue;
        }
        if let Some(i) = ordered(n, v).iter().position(|x| Some(x.as_str()) == s.get(n)) {
            value |= (i as i32) << shift;
            shift += bits(v.len());
            count += 1;
        }
    }
    if count > 0 { [f64::from(p[0]) + (hit[0] - f64::from(p[0])) + 2.0 + f64::from(value), hit[1], hit[2]] } else { hit }
}
/// What `PlacementHandler.UseContext` answers about the level a block goes into.
pub trait Placing {
    fn survives(&mut self, s: St) -> bool;
    /// `BlockState.canBeReplaced(context)`.
    fn replaceable(&mut self, p: P) -> bool;
    fn pos(&self) -> P;
    fn hit_x(&self) -> f64;
    /// `LivingEntity.getDirection`.
    fn looking(&self) -> Dir;
}
/// Whether the game runs the server itself (`Minecraft.isLocalServer`).
pub static LOCAL: AtomicBool = AtomicBool::new(false);
/// The last protocol clicks of this client: the clicked block and the x.
static SENT: Mutex<Vec<(P, f64)>> = Mutex::new(Vec::new());
pub fn sent(p: P, x: f64) {
    let mut s = SENT.lock().unwrap();
    s.retain(|e| e.0 != p);
    if x - f64::from(p[0]) >= 2.0 {
        s.push((p, x));
        if s.len() > 64 {
            s.remove(0);
        }
    }
}
/// The x this client clicked with, when another mod's position check already brought it back.
pub fn sent_x(p: P) -> Option<f64> {
    SENT.lock().unwrap().iter().find(|e| e.0 == p).map(|e| e.1)
}
/// `EASY_PLACE_MODE` with `EASY_PLACE_SP_HANDLING`.
pub fn handles() -> bool {
    g::EASY_PLACE_MODE.on() && g::EASY_PLACE_SP_HANDLING.on()
}
pub fn validates() -> bool {
    g::EASY_PLACE_SP_VALIDATION.on()
}
/// `ITEM_USE_PACKET_CHECK_BYPASS`: the x a hit past the server's check goes on with.
pub fn past_check(block: i32, x: f64) -> Option<f64> {
    let past = x - f64::from(block);
    (past > 0.0 && (past - 0.5).abs() >= 1.0000001 && g::ITEM_USE_PACKET_CHECK_BYPASS.on()).then(|| f64::from(block) + past.fract())
}
/// `applyPlacementProtocolToPlacementState`: `None` refuses the placement.
pub fn placed(s: St, c: &mut dyn Placing) -> Option<St> {
    let v = match g::EASY_PLACE_PROTOCOL.s().as_str() {
        "v3" => Protocol::V3,
        "v2" => Protocol::V2,
        "slabs_only" | "none" => return Some(s),
        _ if LOCAL.load(Relaxed) || crate::status::SERVUX.load(Relaxed) || crate::servux::present() => Protocol::V3,
        _ if crate::status::CARPET.load(Relaxed) => Protocol::V2,
        _ => return Some(s),
    };
    let value = (c.hit_x() - f64::from(c.pos()[0])) as i32 - 2;
    if value < 0 {
        return Some(s);
    }
    if v == Protocol::V3 { placed_v3(s, c, value as u32) } else { placed_v2(s, c, value as u32) }
}
fn placed_v2(mut s: St, c: &mut dyn Placing, mut value: u32) -> Option<St> {
    if let Some((n, v)) = direction_prop(s) {
        s = placed_facing(s, c, n, v, value)?;
    } else if s.has("axis") {
        let axis = ["x", "y", "z"][((value >> 1) & 3) as usize % 3];
        s = s.with("axis", axis);
    }
    value >>= 5;
    if value > 0 {
        if s.id() == "repeater" {
            if value <= 4 {
                s = s.with("delay", &value.to_string());
            }
        } else if s.id() == "comparator" {
            s = s.with("mode", "subtract");
        }
    }
    if s.info().props.iter().any(|(n, v)| n == "half" && v.iter().any(|x| x == "top")) {
        s = s.with("half", if value > 0 { "top" } else { "bottom" });
    }
    Some(s)
}
fn placed_v3(orig: St, c: &mut dyn Placing, mut value: u32) -> Option<St> {
    let (mut s, mut old) = (orig, orig);
    let check = validates();
    let first = direction_prop(s);
    if let Some((n, v)) = first.filter(|f| f.0 != "vertical_direction") {
        s = placed_facing(s, c, n, v, value)?;
        if !check || c.survives(s) {
            old = s;
        } else {
            s = old;
        }
        value >>= 3;
    }
    value >>= 1;
    let mut props: Vec<(&str, &[String])> = s.info().props.iter().map(|(n, v)| (n.as_str(), v.as_slice())).collect();
    props.sort_by_key(|p| p.0);
    for (n, v) in props {
        if first.is_some_and(|f| f.0 == n) || !whitelisted(s, n, v) {
            continue;
        }
        let list = ordered(n, v);
        let need = bits(list.len());
        let Some(to) = list.get((value & ((1 << need) - 1)) as usize) else { continue };
        // A double slab by way of the protocol would copy slabs.
        if s.get(n) != Some(to.as_str()) && !(n == "type" && to == "double") {
            s = s.with(n, to);
            if !check || c.survives(s) {
                old = s;
            } else {
                s = old;
            }
        }
        value >>= need;
    }
    for n in ["waterlogged", "powered"] {
        if s.has(n) {
            s = s.with(n, "false");
        }
    }
    if s.has("waterlogged") && old.get("waterlogged") == Some("true") {
        s = s.with("waterlogged", "true");
    }
    (!check || c.survives(s)).then_some(s)
}
/// `applyDirectionProperty`.
fn placed_facing(s: St, c: &mut dyn Placing, name: &str, values: &[String], value: u32) -> Option<St> {
    let has = |d: Dir| values.iter().any(|v| Dir::parse(v) == Some(d));
    let orig = s.get(name).and_then(Dir::parse)?;
    let mut to = orig;
    match (value & 0xF) >> 1 {
        6 => to = to.opposite(),
        i @ 0..=5 => {
            to = Dir::ALL[i as usize];
            if !has(to) {
                to = c.looking().opposite();
            }
        }
        _ => {}
    }
    if to != orig && has(to) {
        if s.id().ends_with("_bed") && !c.replaceable(pos::step(c.pos(), to, 1)) {
            return None;
        }
        return Some(s.with(name, to.name()));
    }
    Some(s)
}
/// `applyCarpetProtocolHitVec`.
pub fn hit_v2(p: P, s: St, hit: V) -> V {
    let (mut value, mut has) = (0i32, false);
    if let Some(d) = facing(s) {
        value = d as i32;
        has = true;
    } else if let Some(a) = s.get("axis") {
        value = ["x", "y", "z"].iter().position(|x| *x == a).unwrap_or(0) as i32;
        has = true;
    }
    if s.id() == "repeater" {
        value += s.int("delay") * 16;
    } else if (s.id() == "comparator" && s.get("mode") == Some("subtract")) || s.get("half") == Some("top") || (is_slab(s) && s.get("type") == Some("top")) {
        value += 16;
    }
    let y = slab_or_stair_y(hit[1], p, s);
    [if value != 0 || has { hit[0] + f64::from(value * 2 + 2) } else { hit[0] }, y, hit[2]]
}
fn slab_or_stair_y(y: f64, p: P, s: St) -> f64 {
    let top = if is_slab(s) {
        s.get("type") == Some("top")
    } else if matches!(s.get("half"), Some("top" | "bottom")) {
        s.get("half") == Some("top")
    } else {
        return y;
    };
    f64::from(p[1]) + if top { 0.99 } else { 0.0 }
}
/// `applyBlockSlabProtocol`.
pub fn hit_slab(p: P, s: St, hit: V) -> V {
    [hit[0], slab_or_stair_y(hit[1], p, s), hit[2]]
}
pub fn is_slab(s: St) -> bool {
    s.has("type") && s.info().props.iter().any(|(n, v)| n == "type" && v.iter().any(|x| x == "double"))
}
fn double_slab(s: St) -> bool {
    is_slab(s) && s.get("type") == Some("double")
}

/// `applyPlacementFacing`.
pub fn placement_facing(schematic: St, side: Dir, client: St) -> Dir {
    if is_slab(schematic) {
        if double_slab(schematic) && is_slab(client) && !double_slab(client) {
            return if client.get("type") == Some("top") { Dir::Down } else { Dir::Up };
        }
        return Dir::North;
    }
    match schematic.get("half") {
        Some("top") => Dir::Down,
        Some("bottom") => Dir::Up,
        _ => side,
    }
}

/// `applyPlacementProtocolAll`: `Err` when the placement must fail, else where to click instead.
pub fn attached(n: &mut dyn Native, p: P, s: St, hit: V) -> Result<Option<Click>, ()> {
    let host = n.host();
    let Some(level) = host.client_session().client_level() else { return Err(()) };
    let at = |p: P| trace::client_state(host, level, p);
    let id = s.id();
    let skull = id.ends_with("_skull") || id.ends_with("_head") && id != "piston_head";
    if id.ends_with("torch") || id.ends_with("banner") || id.ends_with("sign") || skull {
        let wall = id.contains("wall_") && !id.contains("hanging") && s.has("facing");
        let side = if wall { s.get("facing").and_then(Dir::parse).unwrap_or(Dir::North) } else { Dir::Up };
        let to = pos::step(p, side.opposite(), 1);
        return if at(to).is_air() { Err(()) } else { Ok(Some(Click { pos: to, side, at: hit })) };
    }
    if matches!(s.get("face"), Some("floor" | "wall" | "ceiling")) && s.has("facing") {
        return if n.survives(p, s) { Ok(None) } else { Err(()) };
    }
    if id.ends_with("rail") && s.has("shape") {
        // Block.canSupportRigidBlock: a rigid top face.
        let rigid = |p: P| level.block_face_sturdy(host, p, mod_api::BlockFace::Up, mod_api::SupportType::Rigid).unwrap_or(false);
        let slope = match s.get("shape") {
            Some("ascending_east") => Some(Dir::East),
            Some("ascending_west") => Some(Dir::West),
            Some("ascending_north") => Some(Dir::North),
            Some("ascending_south") => Some(Dir::South),
            _ => None,
        };
        if !rigid(pos::step(p, Dir::Down, 1)) || slope.is_some_and(|d| !rigid(pos::step(p, d, 1))) {
            return Err(());
        }
    }
    Ok(None)
}
fn with_protocol(proto: Protocol, p: P, s: St, hit: V, slab: bool) -> V {
    match proto {
        Protocol::V3 => hit_v3(p, s, hit),
        Protocol::V2 if !slab => hit_v2(p, s, hit),
        Protocol::SlabOnly => hit_slab(p, s, hit),
        _ => hit,
    }
}

// ---- WorldUtils.doEasyPlaceAction

fn warn(key: &str) {
    match g::PLACEMENT_RESTRICTION_WARN.s().as_str() {
        "message" => msg::warn(crate::lang::tr(key, &[])),
        "actionbar" => msg::bar(crate::lang::tr(key, &[])),
        _ => {}
    }
}
/// `WorldUtils.handleEasyPlace`.
pub fn handle(n: &mut dyn Native) -> bool {
    if g::EASY_PLACE_POST_REWRITE.on() {
        // `EasyPlaceUtils.handleEasyPlaceWithMessage`, which does not ask for the mode either.
        return new_with_message(n);
    }
    if !g::EASY_PLACE_MODE.on() || app::lock().mode == ToolMode::Rebuild {
        return false;
    }
    match action(n) {
        Used::Fail => {
            warn("litematica.message.easy_place_fail");
            true
        }
        r => r != Used::Pass,
    }
}
/// `WorldUtils.easyPlaceOnUseTick`: the use key held down.
pub fn use_tick(n: &mut dyn Native) {
    // `ClientTickHandler`: not with a screen open.
    if n.host().current_screen().is_some() {
        return;
    }
    if crate::printer::get().is_some_and(|p| (p.use_tick)(n)) {
        return;
    }
    if app::lock().mode == ToolMode::Rebuild || !g::EASY_PLACE_MODE.on() || !g::EASY_PLACE_HOLD_ENABLED.on() || !hk::EASY_PLACE_ACTIVATION.held() {
        return;
    }
    if g::EASY_PLACE_POST_REWRITE.on() {
        if !HANDLING.swap(true, Relaxed) {
            new_action(n);
            HANDLING.store(false, Relaxed);
        }
    } else {
        action(n);
    }
}

struct Aim {
    hit: Option<Target>,
    /// What the world itself has in the way.
    vanilla: World,
}
fn aim(n: &dyn Native, view: &View, range: f64) -> Aim {
    let host = n.host();
    let a = app::lock();
    let hit = if g::EASY_PLACE_FIRST.on() {
        trace::generic(host, &a, view, range, true, io::INFO_OVERLAYS_TARGET_FLUIDS.on(), None)
    } else {
        trace::furthest_trace(host, &a, view, range).map(Target::Schematic)
    };
    drop(a);
    Aim { hit, vanilla: trace::world(host, view, false, range) }
}
/// Without an adjusting protocol the click is the game's own when it leads to the same place.
fn vanilla_click(n: &mut dyn Native, view: &View, vanilla: &World, target: P, hand: bool) -> Option<Click> {
    let World::Block(h) = vanilla else { return None };
    let click = Click { pos: h.pos, side: h.side, at: h.at };
    let item = pick::held(n.host(), hand).map(|s| s.item());
    let replaced = !trace::client_state(n.host(), view.level, h.pos).is_air() && clicked_replaced(n.host(), view, click, item);
    (!replaced && pos::step(h.pos, h.side, 1) == target).then_some(click)
}
fn action(n: &mut dyn Native) -> Used {
    if let Some(r) = crate::printer::get().and_then(|p| (p.action)(n)) {
        return r;
    }
    let Some(view) = View::of(n.host()) else { return Used::Pass };
    let range = pick::block_range(n.host());
    let aim = aim(n, &view, range);
    let restricted = |n: &mut dyn Native| if old_restriction(n) { Used::Fail } else { Used::Pass };
    let h = match aim.hit {
        None if !g::EASY_PLACE_FIRST.on() => return restricted(n),
        Some(Target::Vanilla(_)) => return restricted(n),
        Some(Target::Schematic(h)) => h,
        _ => return Used::Pass,
    };
    let mut p = h.pos;
    let schematic = app::lock().manager.world.get(p);
    let client = trace::client_state(n.host(), view.level, p);
    let stack = pick::build_item(n, schematic, Some(p));
    if schematic.is_air() || schematic == client || is_cached(p) || too_fast() {
        return Used::Fail;
    }
    let Some(stack) = stack else { return Used::Fail };
    if checks_cancel(n, schematic, client, &aim.vanilla) {
        return Used::Fail;
    }
    pick::pick_from_schematic(n, Some(&stack), p);
    let Some(hand) = pick::used_hand(n.host(), &stack) else { return Used::Fail };
    let (mut at, mut side_orig) = (h.at, h.side);
    let proto = protocol(n.host());
    if matches!(proto, Protocol::None | Protocol::SlabOnly)
        && let Some(c) = vanilla_click(n, &view, &aim.vanilla, p, hand)
    {
        (at, side_orig) = (c.at, c.side);
    }
    let mut side = placement_facing(schematic, side_orig, client);
    match attached(n, p, schematic, at) {
        Err(()) => return Used::Fail,
        Ok(Some(c)) => (p, side, at) = (c.pos, c.side, c.at),
        Ok(None) => {}
    }
    at = with_protocol(proto, p, schematic, at, false);
    cache(p);
    let mut r = n.use_on(hand, Click { pos: p, side, at });
    if g::EASY_PLACE_SWING_HAND.on() {
        n.swing(hand);
    }
    if double_slab(schematic) {
        let client = trace::client_state(n.host(), view.level, p);
        if is_slab(client) && !double_slab(client) {
            side = placement_facing(schematic, side_orig, client);
            r = n.use_on(hand, Click { pos: p, side, at });
        }
    }
    r
}
/// `easyPlaceBlockChecksCancel`.
fn checks_cancel(n: &mut dyn Native, schematic: St, client: St, vanilla: &World) -> bool {
    if double_slab(schematic) && is_slab(client) && !double_slab(client) {
        return !schematic.same_block(client);
    }
    let World::Block(h) = vanilla else { return false };
    let item = pick::held(n.host(), false).map(|s| s.item());
    !replaceable_state(n, client, Click { pos: h.pos, side: h.side, at: h.at }, item)
}
/// `state.canBeReplaced(ctx)`; the context's click may be on another block.
fn replaceable_state(n: &mut dyn Native, s: St, click: Click, item: Option<mod_api::ItemKey>) -> bool {
    View::of(n.host()).is_some_and(|v| can_be_replaced(n.host(), s, trace::client_state(n.host(), v.level, click.pos), click, item, v.sneaking))
}
fn clicked_replaced(host: &dyn ClientHost, view: &View, click: Click, item: Option<mod_api::ItemKey>) -> bool {
    let s = trace::client_state(host, view.level, click.pos);
    can_be_replaced(host, s, s, click, item, view.sneaking)
}

// ---- PLACEMENT_RESTRICTION

/// `WorldUtils.handlePlacementRestriction`.
pub fn placement_restriction(n: &mut dyn Native) -> bool {
    let cancel = old_restriction(n);
    if cancel {
        warn("litematica.message.placement_restriction_fail");
    }
    cancel
}
/// `WorldUtils.placementRestrictionInEffect(mc)`.
fn old_restriction(n: &mut dyn Native) -> bool {
    let Some(view) = View::of(n.host()) else { return false };
    if pick::held(n.host(), false).or_else(|| pick::held(n.host(), true)).is_none() {
        return false;
    }
    let reach = pick::reach(n.host());
    let World::Block(h) = trace::world(n.host(), &view, false, reach) else { return false };
    let item = pick::held(n.host(), false).map(|s| s.item());
    let click = Click { pos: h.pos, side: h.side, at: h.at };
    let p = if clicked_replaced(n.host(), &view, click, item) { h.pos } else { pos::step(h.pos, h.side, 1) };
    let client = trace::client_state(n.host(), view.level, p);
    let (schematic, in_layers, near) = {
        let a = app::lock();
        (a.manager.world.get(p), a.range.has(p), near_regions(&a, p, 2))
    };
    if !schematic.is_air() && !in_layers || schematic.is_air() && near {
        return true;
    }
    if !replaceable_state(n, client, Click { pos: p, ..click }, item) {
        return true;
    }
    if let Some(stack) = pick::build_item(n, schematic, Some(p))
        && pick::used_hand(n.host(), &stack).is_none()
    {
        return true;
    }
    if schematic.is_air() {
        // Air is what air gives too.
        return false;
    }
    let id = schematic.id();
    let wall = id.contains("wall_") && !id.contains("hanging") && (id.ends_with("torch") || id.ends_with("banner") || id.ends_with("sign") || id.ends_with("skull") || id.ends_with("head"));
    if wall && schematic.get("facing").and_then(Dir::parse).is_some_and(|f| f != h.side) {
        return true;
    }
    // The orientation is wrong.
    let replace = replaceable_state(n, client, Click { pos: p, ..click }, item);
    let attempt = n.placement_state(false, schematic, item, Click { pos: p, ..click }, (view.yaw, view.pitch, view.sneaking), replace);
    !attempt.is_some_and(|a| same_orientation(a, schematic))
}
/// `isMatchingStatePlacementRestriction`.
fn same_orientation(a: St, b: St) -> bool {
    // By property object: each name with the values that tell it from its namesakes.
    let find = |s: St, p: &str, test: fn(&[String]) -> bool| s.info().props.iter().any(|(n, v)| n == p && test(v)).then(|| s.get(p));
    let props: [(&str, fn(&[String]) -> bool); 11] = [
        ("facing", |v| v.len() == 6),
        ("half", |v| v.iter().any(|x| x == "top")),
        ("facing", |v| v.len() == 5),
        ("hinge", |_| true),
        ("facing", |v| v.len() == 4),
        ("axis", |v| v.len() == 3),
        ("type", |v| v.iter().any(|x| x == "double")),
        ("vertical_direction", |_| true),
        ("rotation", |v| v.len() == 16),
        ("hanging", |_| true),
        ("face", |_| true),
    ];
    a == b || props.iter().all(|(n, t)| find(a, n, *t) == find(b, n, *t)) && find(a, "attachment", |_| true) == find(b, "attachment", |_| true)
}
/// `isPositionWithinRangeOfSchematicRegions`.
pub fn near_regions(a: &app::App, p: P, range: i32) -> bool {
    let (lo, hi) = (pos::chunk([p[0] - range, 0, p[2] - range]), pos::chunk([p[0] + range, 0, p[2] + range]));
    (lo.1..=hi.1).flat_map(|z| (lo.0..=hi.0).map(move |x| (x, z))).any(|c| {
        a.manager.parts_in(c).iter().any(|part| (0..3).all(|i| p[i] >= part.bb.min[i] - range && p[i] <= part.bb.max[i] + range))
    })
}

// ---- the rewritten easy place (easyPlacePostRewrite)

/// `shouldDoEasyPlaceActions`.
pub fn active(host: &dyn ClientHost) -> bool {
    g::EASY_PLACE_MODE.on() && g::EASY_PLACE_POST_REWRITE.on() && host.local_player().is_some() && app::lock().mode != ToolMode::Rebuild && hk::EASY_PLACE_ACTIVATION.held()
}
/// `MixinMinecraft_easyPlace`: before each `startUseItem` of `handleKeybinds`.
pub fn first_click(host: &dyn ClientHost) {
    if g::EASY_PLACE_MODE.on() && g::EASY_PLACE_POST_REWRITE.on() {
        if active(host) {
            FIRST_CLICK.store(true, Relaxed);
        }
        if g::PLACEMENT_RESTRICTION.on() {
            FIRST_RESTRICTED.store(true, Relaxed);
        }
    }
}
/// `startUseItem`'s own check, before the item is used; true cancels.
pub fn before_use(n: &mut dyn Native) -> bool {
    g::PLACEMENT_RESTRICTION.on() && (g::EASY_PLACE_POST_REWRITE.on() && new_restriction_handled(n) || placement_restriction(n))
}
/// `startUseItem`'s end.
pub fn after_use(n: &mut dyn Native) {
    if active(n.host()) && FIRST_CLICK.load(Relaxed) {
        new_with_message(n);
    }
}
/// `MultiPlayerGameMode.useItemOn`; true answers FAIL.
pub fn before_use_on(n: &mut dyn Native) -> bool {
    if !g::EASY_PLACE_MODE.on() || !g::EASY_PLACE_POST_REWRITE.on() || HANDLING.load(Relaxed) {
        return false;
    }
    if active(n.host()) { new_with_message(n) } else { g::PLACEMENT_RESTRICTION.on() && new_restriction_handled(n) }
}
fn new_with_message(n: &mut dyn Native) -> bool {
    if HANDLING.swap(true, Relaxed) {
        return false;
    }
    let r = new_action(n);
    HANDLING.store(false, Relaxed);
    if FIRST_CLICK.swap(false, Relaxed) && r == Used::Fail {
        warn("litematica.message.easy_place_fail");
        return true;
    }
    r != Used::Pass
}
fn new_restriction_handled(n: &mut dyn Native) -> bool {
    let cancel = new_restriction(n);
    if FIRST_RESTRICTED.swap(false, Relaxed) && cancel {
        warn("litematica.message.placement_restriction_fail");
    }
    cancel
}
/// `PlacementUtils.isReplaceable`: as written, whether the block could stay where it is.
fn replaceable(n: &mut dyn Native, view: &View, p: P, material: bool) -> bool {
    let s = trace::client_state(n.host(), view.level, p);
    n.survives(p, s) || (material && s.replaceable())
}
fn survives(n: &mut dyn Native, view: &View, p: P) -> bool {
    let s = trace::client_state(n.host(), view.level, p);
    n.survives(p, s)
}
fn new_restriction(n: &mut dyn Native) -> bool {
    let Some(view) = View::of(n.host()) else { return false };
    let World::Block(h) = trace::world(n.host(), &view, false, pick::reach(n.host())) else { return false };
    let mut p = h.pos;
    if !survives(n, &view, p) {
        p = pos::step(p, h.side, 1);
    }
    let client = trace::client_state(n.host(), view.level, p);
    let (near, schematic, layers) = {
        let a = app::lock();
        (near_regions(&a, p, 2), a.manager.world.get(p), a.range.has(p))
    };
    if !near {
        return false;
    }
    if !survives(n, &view, p) && !client.is_liquid_block() || schematic.is_air() || !layers {
        return true;
    }
    pick::build_item(n, schematic, Some(p)).is_none_or(|s| pick::used_hand(n.host(), &s).is_none())
}
fn side_hit(p: P, side: Dir) -> V {
    let v = side.vec();
    [
        f64::from(p[0]) + 0.5 - f64::from(v[0]) * 0.5,
        f64::from(p[1]) + if side == Dir::Down { 1.0 } else { 0.0 },
        f64::from(p[2]) + 0.5 - f64::from(v[2]) * 0.5,
    ]
}
fn adjacent(n: &mut dyn Native, view: &View, target: P) -> Option<Click> {
    if let World::Block(h) = trace::world(n.host(), view, false, pick::reach(n.host()))
        && !replaceable(n, view, h.pos, false)
        && target == pos::step(h.pos, h.side, 1)
    {
        return Some(Click { pos: h.pos, side: h.side, at: h.at });
    }
    Dir::ALL.into_iter().find_map(|d| {
        let p = pos::step(target, d, 1);
        (!replaceable(n, view, p, false)).then(|| Click { pos: p, side: d.opposite(), at: side_hit(p, d) })
    })
}
/// `clientBlockIsSameMaterialSingleSlab`.
fn same_single(schematic: St, client: St) -> bool {
    is_slab(schematic) && is_slab(client) && !double_slab(client) && schematic.get("type") == client.get("type")
}
fn can_click_slab(n: &mut dyn Native, view: &View, target: P, s: St, d: Dir) -> bool {
    let p = pos::step(target, d, 1);
    let o = trace::client_state(n.host(), view.level, p);
    !replaceable(n, view, p, false) && (!matches!(d, Dir::Down | Dir::Up) || !same_single(s, o) || o.get("type") != s.get("type"))
}
fn slab_half(n: &mut dyn Native, view: &View, target: Click, s: St, top: bool) -> Option<Click> {
    let p = target.pos;
    let side = if top { Dir::Down } else { Dir::Up };
    if !g::EASY_PLACE_CLICK_ADJACENT.on() {
        if replaceable(n, view, p, false) {
            if !same_single(s, trace::client_state(n.host(), view.level, pos::step(p, side, 1))) {
                return Some(Click { pos: p, side, at: [target.at[0], f64::from(p[1]) + 0.5, target.at[2]] });
            }
        } else if trace::client_state(n.host(), view.level, p).is_liquid_block() && can_click_slab(n, view, p, s, side.opposite()) {
            let q = pos::step(p, side.opposite(), 1);
            return Some(Click { pos: q, side, at: q.map(|v| f64::from(v) + 0.5) });
        }
    }
    let back = side.opposite();
    if can_click_slab(n, view, p, s, back) {
        let q = pos::step(p, back, 1);
        return Some(Click { pos: q, side, at: side_hit(q, back) });
    }
    Dir::ALL.into_iter().find(|d| can_click_slab(n, view, p, s, *d)).map(|d| {
        let q = pos::step(p, d, 1);
        let at = side_hit(q, d);
        Click { pos: q, side: d.opposite(), at: [at[0], f64::from(q[1]) + if top { 0.9 } else { 0.1 }, at[2]] }
    })
}
fn click_position(n: &mut dyn Native, view: &View, target: Click, s: St, client: St) -> Option<Click> {
    if !is_slab(s) {
        return if g::EASY_PLACE_CLICK_ADJACENT.on() { adjacent(n, view, target.pos) } else { Some(target) };
    }
    if double_slab(s) {
        if same_single(s, client) {
            let side = if client.get("type") == Some("top") { Dir::Down } else { Dir::Up };
            return Some(Click { pos: target.pos, side, at: [target.at[0], f64::from(target.pos[1]) + 0.5, target.at[2]] });
        }
        if replaceable(n, view, target.pos, true) {
            return slab_half(n, view, target, s, false).or_else(|| slab_half(n, view, target, s, true));
        }
        return None;
    }
    replaceable(n, view, target.pos, true).then(|| slab_half(n, view, target, s, s.get("type") == Some("top"))).flatten()
}
/// `EasyPlaceUtils.handleEasyPlace`.
fn new_action(n: &mut dyn Native) -> Used {
    if let Some(r) = crate::printer::get().and_then(|p| (p.action)(n)) {
        return r;
    }
    let Some(view) = View::of(n.host()) else { return Used::Pass };
    let aim = aim(n, &view, pick::block_range(n.host()));
    let restricted = |n: &mut dyn Native| if new_restriction(n) { Used::Fail } else { Used::Pass };
    let target: Hit = match aim.hit {
        None if !g::EASY_PLACE_FIRST.on() => return restricted(n),
        Some(Target::Vanilla(_)) => return restricted(n),
        Some(Target::Schematic(h)) => h,
        _ => return Used::Pass,
    };
    let p = target.pos;
    let s = app::lock().manager.world.get(p);
    let client = trace::client_state(n.host(), view.level, p);
    let stack = pick::build_item(n, s, Some(p));
    if s.is_air() || s == client || is_cached(p) || too_fast() {
        return Used::Fail;
    }
    let Some(stack) = stack else { return Used::Fail };
    let slab = is_slab(s);
    if !replaceable(n, &view, p, true) && !(slab && double_slab(s) && same_single(s, client)) {
        return Used::Fail;
    }
    let click = click_position(n, &view, Click { pos: p, side: target.side, at: target.at }, s, client);
    pick::pick_from_schematic(n, Some(&stack), p);
    let (Some(click), Some(hand)) = (click, pick::used_hand(n.host(), &stack)) else { return Used::Fail };
    let (mut to, mut at, mut side, mut side_orig) = (click.pos, click.at, click.side, target.side);
    let proto = protocol(n.host());
    if matches!(proto, Protocol::None | Protocol::SlabOnly) {
        let vanilla = trace::world(n.host(), &view, false, if g::EASY_PLACE_VANILLA_REACH.on() { 4.5 } else { 6.0 });
        if let Some(c) = vanilla_click(n, &view, &vanilla, p, hand) {
            (at, side_orig) = (c.at, c.side);
        }
    }
    if to == p && !slab {
        side = placement_facing(s, side, client);
        if !n.survives(p, client) && client.is_liquid_block() {
            to = pos::step(to, side, -1);
        }
    }
    match attached(n, to, s, at) {
        Err(()) => return Used::Fail,
        Ok(Some(c)) => (to, side, at) = (c.pos, c.side, c.at),
        Ok(None) => {}
    }
    at = with_protocol(proto, to, s, at, slab);
    cache(to);
    let used = n.use_on(hand, Click { pos: to, side, at });
    printer_swing(n);
    if used != Used::Pass {
        return Used::Pass;
    }
    if g::EASY_PLACE_SWING_HAND.on() {
        n.swing(hand);
    }
    if slab && double_slab(s) {
        let client = trace::client_state(n.host(), view.level, to);
        if is_slab(client) && !double_slab(client) {
            side = placement_facing(s, side_orig, client);
            n.use_on(hand, Click { pos: to, side, at });
            printer_swing(n);
        }
    }
    Used::Success
}
/// The Printer's `WorldUtilsMixin.swingHandAfterPlace`: with `printerOff` its swing option still counts here.
fn printer_swing(n: &mut dyn Native) {
    use crate::options::printer as p;
    if crate::printer::get().is_some() && p::PRINTER_OFF.on() && p::PRINTER_SHOULD_SWING_HAND.on() {
        n.swing(false);
    }
}
