//! What the game's own code does for the mod (`mixin/native.rs` has the game's side).
use std::sync::{Mutex, MutexGuard, atomic::AtomicBool};

use mod_api::{ClientHost, ItemKey, ItemStack, LevelRef};

use crate::nbt::Compound;
use crate::pos::{Bb, Dir, P};
use crate::schematic::ScheduledTick;
use crate::schematic::world_ops::Found;
use crate::st::St;

/// `BlockHitResult`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    pub pos: P,
    pub side: Dir,
    pub at: [f64; 3],
}

/// `InteractionResult`, as far as the callers tell them apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Used {
    Success,
    Fail,
    Pass,
}

/// The block a click is forced onto while the mod uses an item (`outline_pick.rs`).
static FORCED: Mutex<Option<Click>> = Mutex::new(None);
pub fn forced() -> MutexGuard<'static, Option<Click>> {
    FORCED.lock().unwrap_or_else(|e| e.into_inner())
}
/// Whether the forced click wanted the arm to swing: it was `InteractionResult.SUCCESS`.
pub static SWUNG: AtomicBool = AtomicBool::new(false);

/// The player's open container menu.
pub struct Menu {
    /// The inventory's own.
    pub own: bool,
    /// What is in each slot, and whether it is the player's.
    pub slots: Vec<(Option<ItemStack>, bool)>,
    pub carried: Option<ItemStack>,
}

pub trait Native {
    fn host(&self) -> &dyn ClientHost;
    fn host_mut(&mut self) -> &mut dyn ClientHost;
    /// The creative inventory's own slot change, sent to the server.
    fn put_in_slot(&mut self, slot: usize, stack: Option<&ItemStack>);
    /// `MultiPlayerGameMode.useItemOn`, without the arm's swing.
    fn use_on(&mut self, offhand: bool, click: Click) -> Used;
    fn swing(&mut self, offhand: bool);
    /// `BlockState.getCloneItemStack`, with the block entity's data where the block reads it.
    fn clone_item(&self, state: St, tile: Option<&Compound>) -> Option<ItemStack>;
    /// `BlockUtils.setStackNbt`.
    fn with_tile(&self, stack: &ItemStack, tile: &Compound) -> ItemStack;
    /// `Block.getStateForPlacement` in the schematic or the client world; `look` is yaw, pitch and sneaking.
    fn placement_state(&mut self, schematic: bool, block: St, item: Option<ItemKey>, click: Click, look: (f32, f32, bool), replace: bool) -> Option<St>;

    /// A chat line with a link that opens the file.
    /// A line in the chat only this player sees.
    fn chat_line(&mut self, line: &str);
    fn chat_file(&mut self, before: &str, file: &std::path::Path, after: &str);
    /// The next frame, written to a file as a PNG.
    fn capture(&mut self, file: &std::path::Path) -> bool;
    /// The recipes of the client's recipe book.
    fn known_recipes(&mut self) -> crate::recipes::Known;
    /// A PNG's width, height and RGBA.
    fn read_png(&self, file: &std::path::Path) -> Option<(usize, usize, Vec<u8>)>;

    // --- the world in place: the client's, or the integrated server's during its tick
    fn world_state(&self, p: P) -> St;
    /// `BlockState.canSurvive`.
    fn survives(&mut self, p: P, s: St) -> bool;
    /// The account's name (`getGameProfile().name()`).
    fn name(&self) -> String;
    /// `saveWithFullMetadata`.
    fn world_tile(&self, level: LevelRef, p: P) -> Option<Compound>;
    /// Everything but players, and what rides another entity is inside that one's data.
    fn world_entities(&mut self, level: LevelRef, b: &Bb) -> Vec<Found>;
    /// The client's block entity type at a place, the places in a chunk, and its entities.
    fn tile_type(&self, p: P) -> Option<String>;
    fn client_tiles(&self, c: crate::pos::C) -> Vec<P>;
    fn client_entity(&self, id: i32) -> Option<(String, [f64; 3])>;
    fn client_entities(&self, c: crate::pos::C, y0: i32, y1: i32) -> Vec<i32>;
    fn load_client_tile(&mut self, p: P, data: &Compound);
    /// The owner's ender chest, on the integrated server.
    fn ender_items(&self) -> Vec<ItemStack>;
    /// How long the line over the hotbar stays.
    fn overlay_ticks(&mut self, ticks: i32);
    /// An entity's UUID (0: not known) and `getPickResult`.
    fn entity_extra(&self, id: u32) -> (u128, Option<ItemStack>);
    /// The player's 36 slots, the hotbar first; and two of them changing places, in the own menu.
    fn inventory(&self) -> Vec<Option<ItemStack>>;
    fn swap_inventory(&mut self, from: usize, hotbar: usize);
    fn send_payload(&mut self, channel: &str, data: Vec<u8>);
    /// `DebugQueryHandler`'s packets.
    fn query_tag(&mut self, id: i32, of: crate::servux::Of);
    fn world_ticks(&self, b: &Bb, fluid: bool) -> Vec<(P, ScheduledTick)>;

    // --- for the printer
    /// `isFaceSturdy` in the client's world; the whole face of the collision shape.
    fn face_sturdy(&self, p: P, side: Dir, kind: mod_api::SupportType) -> bool;
    fn face_full(&self, p: P, side: Dir) -> bool;
    /// `Level.hasSignal`, in the schematic's or the client's world.
    fn signal(&mut self, schematic: bool, p: P, d: Dir) -> bool;
    fn neighbor_signal(&mut self, p: P) -> bool;
    /// `isRedstoneConductor` and `propagatesSkylightDown`.
    fn conductor(&self, s: St) -> bool;
    fn lets_sky_through(&self, s: St) -> bool;
    fn beacon_shines(&self, p: P) -> bool;
    /// `PortalShape.findEmptyPortalShape`.
    fn portal_fits(&mut self, p: P) -> bool;
    fn tile(&self, p: P) -> Option<Compound>;
    fn set_client_block(&mut self, p: P, s: St);
    /// `getDestroySpeed`, `getDestroyProgress`, and an item's speed with Efficiency.
    fn hardness(&self, p: P) -> f32;
    fn destroy_progress(&mut self, p: P) -> f32;
    fn mining_speed(&self, item: &ItemStack, s: St) -> f32;
    /// `MultiPlayerGameMode`'s digging.
    fn start_destroy(&mut self, p: P, side: Dir) -> bool;
    fn continue_destroy(&mut self, p: P, side: Dir) -> bool;
    fn stop_destroy(&mut self);
    fn send_start_destroy(&mut self, p: P, side: Dir, sequence: i32);
    fn break_particles(&mut self, p: P, side: Dir);
    /// The hotbar slot, told to the server at once; a slot swapped with a hotbar one; the hands swapped.
    fn select_slot(&mut self, slot: usize);
    fn swap_slots(&mut self, from: usize, hotbar: usize);
    fn swap_hands(&mut self);
    fn own_menu(&self) -> bool;
    fn menu(&self) -> Option<Menu>;
    fn menu_click(&mut self, slot: usize, button: u8);
    fn close_menu(&mut self);
    fn send_look(&mut self, yaw: f32, pitch: f32);
    /// The sequence number of the last block prediction.
    fn sequence(&self) -> i32;
    fn sign_text(&mut self, p: P, front: bool, lines: [&String; 4]);
    fn attack_down(&self) -> bool;
    /// Alive and no spectator; no overlay and not using an item.
    fn can_act(&self) -> bool;
    fn idle_hands(&self) -> bool;

    // --- the integrated server's world only
    /// `setBlock` while Litematica holds block updates back.
    fn set_block(&mut self, level: LevelRef, p: P, s: St, flags: i32) -> bool;
    fn load_tile(&mut self, level: LevelRef, p: P, data: &Compound);
    fn clear_container(&mut self, level: LevelRef, p: P);
    fn discard_entities(&mut self, level: LevelRef, b: &Bb);
    /// With its passengers; `id` and `Pos` are in the data.
    fn spawn(&mut self, level: LevelRef, data: &Compound);
    /// The tick's time is used as it is, as in the Java.
    fn schedule(&mut self, p: P, tick: &ScheduledTick, fluid: bool);
    /// How long the server's tick a hundred ago took, in nanoseconds.
    fn server_tick_time(&self) -> i64;
}

/// `BlockState.canBeReplaced(BlockPlaceContext)`; the context's clicked block is `clicked`.
pub fn can_be_replaced(host: &dyn ClientHost, s: St, clicked: St, click: Click, item: Option<ItemKey>, sneaking: bool) -> bool {
    let inner = |replace: bool| replaced_by(host, s, click, item, sneaking, replace);
    // The context asks this of its own clicked block first, taking it for replaced.
    let replace = replaced_by(host, clicked, click, item, sneaking, true);
    inner(replace)
}
fn replaced_by(host: &dyn ClientHost, s: St, click: Click, item: Option<ItemKey>, sneaking: bool, replace: bool) -> bool {
    let own = |s: St| item.is_some() && host.block_item(s.key()) == item;
    let default = s.replaceable() && (item.is_none() || !own(s));
    let more = |prop: &str| (!sneaking && own(s) && s.int(prop) < 4) || default;
    let side = click.side.vec()[1] == 0;
    let id = s.id();
    match id {
        "sea_pickle" => more("pickles"),
        "turtle_egg" => more("eggs"),
        "leaf_litter" => more("segment_amount"),
        "pink_petals" | "wildflowers" => more("flower_amount"),
        "pitcher_crop" => false,
        "scaffolding" => own(s),
        "glow_lichen" | "sculk_vein" | "resin_clump" => !own(s) || ["down", "up", "north", "south", "west", "east"].iter().any(|d| !s.flag(d)),
        "kelp_plant" | "twisting_vines_plant" | "weeping_vines_plant" | "cave_vines_plant" => {
            let head = crate::st::block(&id.replace("_plant", ""));
            default && !head.is_some_and(own)
        }
        "snow" => {
            if own(s) && s.int("layers") < 8 { !replace || click.side == Dir::Up } else { s.int("layers") == 1 }
        }
        "vine" => ["up", "north", "south", "west", "east"].iter().filter(|d| s.flag(d)).count() < 5,
        _ if s.has("candles") => more("candles"),
        _ if crate::easy::is_slab(s) => {
            let kind = s.get("type");
            if kind == Some("double") || !own(s) {
                return false;
            }
            let above = click.at[1] - f64::from(click.pos[1]) > 0.5;
            !replace || if kind == Some("bottom") { click.side == Dir::Up || (above && side) } else { click.side == Dir::Down || (!above && side) }
        }
        _ => default,
    }
}

/// Per state: one bit for each side it fully closes (`canOcclude` and `isFaceSturdy`).
pub static FULL: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
pub fn full_face(s: St, d: Dir) -> bool {
    FULL.get().and_then(|f| f.get(crate::ghost::game_id(s) as usize)).is_some_and(|f| f & 1 << d as u8 != 0)
}
/// `BlockEntity instanceof Container`.
pub fn is_container(s: St) -> bool {
    let id = s.id();
    matches!(
        id,
        "chest" | "trapped_chest" | "barrel" | "hopper" | "dispenser" | "dropper" | "furnace" | "blast_furnace" | "smoker" | "brewing_stand" | "crafter" | "jukebox" | "chiseled_bookshelf" | "decorated_pot"
    ) || id.ends_with("copper_chest")
        || id.ends_with("shulker_box")
        || id.ends_with("_shelf")
}
