//! `WorldRendererSchematic.prepareEntities` and `prepareBlockEntities`: which of the schematic
//! world's entities and block entities are drawn. The game draws them (`mixin/native.rs`).
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use crate::app::App;
use crate::cfg::Get;
use crate::ghost;
use crate::options::{hotkeys as hk, visuals as v};
use crate::pos::P;

#[derive(Default)]
pub struct Actors {
    pub key: u64,
    /// `FakeLightingProvider`, or the light of a level that was never lit.
    pub light: Option<u8>,
    /// Position, the game's block state and the saved data.
    pub tiles: Vec<(P, u32, Option<mod_api::Compound>)>,
    pub entities: Vec<mod_api::Compound>,
}

static ACTORS: Mutex<Option<Arc<Actors>>> = Mutex::new(None);
static ENTITIES: AtomicBool = AtomicBool::new(false);
static TILES: AtomicBool = AtomicBool::new(false);

/// What to draw this frame.
pub fn shown() -> Option<Arc<Actors>> {
    ACTORS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
pub fn entities_on() -> bool {
    ENTITIES.load(Relaxed)
}
/// `MixinEntityHitboxDebugRenderer.litematica_renderEntityHitboxes`: the boxes F3+B shows.
pub fn hitboxes_on() -> bool {
    v::ENABLE_RENDERING.on() && v::ENABLE_SCHEMATIC_RENDERING.on() && v::RENDER_SCHEMATIC_ENTITIES.on() && v::ENABLE_SCHEMATIC_ENTITY_HITBOXES.on()
}
pub fn tiles_on() -> bool {
    TILES.load(Relaxed)
}

/// `updateConfigState`.
pub fn frame() {
    let on = v::ENABLE_RENDERING.on() && v::ENABLE_SCHEMATIC_RENDERING.on() != hk::INVERT_GHOST_BLOCK_RENDER_STATE.held();
    ENTITIES.store(on && v::RENDER_SCHEMATIC_ENTITIES.on(), Relaxed);
    TILES.store(on && v::RENDER_SCHEMATIC_TILE_ENTITIES.on(), Relaxed);
}

pub fn clear() {
    *ACTORS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Works the list out anew when the schematic world, its meshes or the layers changed.
pub fn tick(a: &App) {
    let world = &a.manager.world;
    let built: Vec<_> = {
        let s = ghost::SCENE.read().unwrap_or_else(|e| e.into_inner());
        s.chunks.values().cloned().collect()
    };
    let light = v::ENABLE_SCHEMATIC_FAKE_LIGHTING.on().then(|| v::RENDER_FAKE_LIGHTING_LEVEL.i().clamp(0, 15) as u8);
    let mut parts: Vec<_> = built.iter().map(|b| (b.at, b.version, 0)).collect();
    parts.extend(world.chunks.values().map(|c| (c.at, c.created as u64, Arc::as_ptr(c) as usize)));
    parts.sort_unstable();
    let mut h = std::hash::DefaultHasher::new();
    (parts, a.range.lo(), a.range.hi(), a.range.axis as u8, light).hash(&mut h);
    let key = h.finish().max(1);
    if shown().is_some_and(|s| s.key == key) {
        return;
    }
    let mut out = Actors { key, light, ..Actors::default() };
    for b in &built {
        for &p in b.tiles.iter().filter(|&&p| a.range.has(p)) {
            out.tiles.push((p, ghost::game_id(world.get(p)), world.tile(p).map(|c| c.to_game())));
        }
    }
    let mut seen = HashSet::new();
    for c in world.chunks.values().filter(|c| !c.is_empty()) {
        for e in &c.entities {
            let Some(at) = e.vec3d("Pos") else { continue };
            if a.range.has(at.map(|x| x.floor() as i32)) && seen.insert((at.map(f64::to_bits), format!("{:?}", e.get("UUID")))) {
                out.entities.push(e.to_game());
            }
        }
    }
    *ACTORS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(out));
}
