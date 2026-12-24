//! Where TweakerMore, a mod of its own, takes part: the places its `lm*` mixins patch.
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

pub struct Tweaks {
    /// `lmMaterialListIgnoreStateMismatches`
    pub ignore_state_mismatches: fn() -> bool,
    /// `lmOriginOverride000`
    pub origin_000: fn() -> bool,
    /// Its two messages, with the schematic's name.
    pub origin_marked: fn(&str),
    pub origin_placed: fn(&str),
    /// `LitematicaRemoveEntityCommandOverrider.applyOverride`
    pub remove_entities: fn(String) -> String,
    /// serverDataSyncer: before a save or a clone of the area, with its name and boxes.
    pub sync_selection: fn(&mut dyn crate::native_api::Native, &str, &[crate::pos::SelBox]),
    /// What it got for a block and an entity.
    pub synced_block: fn(crate::pos::P) -> Option<mod_api::Compound>,
    pub synced_entity: fn(i32) -> Option<mod_api::Compound>,
    /// The info overlay shows this container.
    pub look_at_block: fn(crate::pos::P),
}
static TWEAKS: OnceLock<Tweaks> = OnceLock::new();
pub fn install(t: Tweaks) {
    let _ = TWEAKS.set(t);
}
pub fn get() -> Option<&'static Tweaks> {
    TWEAKS.get()
}
pub fn ignores_state() -> bool {
    get().is_some_and(|t| (t.ignore_state_mismatches)())
}
pub fn origin_000() -> bool {
    get().is_some_and(|t| (t.origin_000)())
}
/// `LitematicaOriginOverrideGlobals.ORIGIN_OVERRIDE_FLAG`
pub const ORIGIN_FLAG: &str = "OriginOverride000";

/// The commands a server told of (`ClientPacketListener.getCommands`); `None` when it has not.
pub static COMMANDS: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub fn sync_selection(n: &mut dyn crate::native_api::Native, area: &crate::select::Area) {
    if let Some(t) = get() {
        let boxes: Vec<_> = area.boxes.values().cloned().collect();
        (t.sync_selection)(n, &area.name, &boxes);
    }
}
pub fn synced_block(p: crate::pos::P) -> Option<crate::nbt::Compound> {
    get().and_then(|t| (t.synced_block)(p)).map(|c| crate::nbt::Compound::from_game(&c))
}
/// The entity as the server has it, where the client has it (`Entity.load`, then the packets that came since).
pub fn synced_entity(id: i32, own: &crate::nbt::Compound) -> Option<crate::nbt::Compound> {
    let mut c = get().and_then(|t| (t.synced_entity)(id)).map(|c| crate::nbt::Compound::from_game(&c))?;
    for key in ["id", "Pos", "Motion", "Rotation"] {
        if let Some(v) = own.get(key) {
            c.put(key, v.clone());
        }
    }
    Some(c)
}
pub fn look_at_block(p: crate::pos::P) {
    if let Some(t) = get() {
        (t.look_at_block)(p);
    }
}
