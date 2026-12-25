// For Horizon (a module of `game::client_ambient`): what Litematica needs of the game itself, the
// block mesher and the client's chunks.

use super::Game;
use std::sync::Arc;

use horizon_client::chunk::{Chunk, Section};
use horizon_client::mesher::Mesher;
use horizon_client::streaming::WorkerContext;
use horizon_core::position::BlockPos;
use horizon_world::registry::BlockStateId;
use mod_litematica::compat::{self, HostExt as _};
use mod_litematica::ghost::{self, Built, Face, Facts, Input};
use mod_litematica::pos::{Bb, Dir, P};

type Around = [[Option<Arc<Chunk>>; 3]; 3];

struct GameFacts {
    context: Arc<WorkerContext>,
    visibility: horizon_world::block_render::FaceVisibility,
    client: Around,
    at: (i32, i32),
}

fn direction(d: Dir) -> horizon_core::geometry::Direction {
    use horizon_core::geometry::Direction as D;
    match d {
        Dir::Down => D::Down,
        Dir::Up => D::Up,
        Dir::North => D::North,
        Dir::South => D::South,
        Dir::West => D::West,
        Dir::East => D::East,
    }
}

impl Facts for GameFacts {
    fn faces(&mut self, state: u32, at: P) -> Vec<Face> {
        let Ok(models) = self.context.render.model_catalog.collect(BlockStateId(state), BlockPos::new(at[0], at[1], at[2])) else { return vec![] };
        models
            .iter()
            .flat_map(|(_, m)| m.faces.iter())
            .map(|f| Face { side: f.quad.cull.map(|d| Dir::ALL[d as usize]), at: f.quad.positions })
            .collect()
    }
    fn shows(&mut self, state: u32, neighbor: u32, side: Dir) -> bool {
        self.visibility.should_render_face(BlockStateId(state), BlockStateId(neighbor), direction(side), true).unwrap_or(true)
    }
    fn client(&self, p: P) -> u32 {
        let (x, z) = ((p[0] >> 4) - self.at.0 + 1, (p[2] >> 4) - self.at.1 + 1);
        if !(0..3).contains(&x) || !(0..3).contains(&z) {
            return 0;
        }
        self.client[z as usize][x as usize].as_ref().map_or(0, |c| c.get(p[0], p[1], p[2]))
    }
}

struct Look {
    nether: bool,
    zoom: horizon_core::biome::BiomeZoom,
    blend: i32,
    cutout_leaves: bool,
    /// `shader_pack_lighting`, `separate_ao`: how the running shader pack wants its vertices.
    pack: [bool; 2],
}

/// A chunk of the schematic world with the client's light and biomes, only the sections in `want`.
fn schematic_chunk(i: &Input, dx: usize, dz: usize, client: Option<&Arc<Chunk>>, layout: horizon_client::chunk::ColumnLayout, want: &[bool]) -> Option<Chunk> {
    let at = (i.at.0 + dx as i32 - 1, i.at.1 + dz as i32 - 1);
    let source = i.around[dz][dx].as_ref();
    let mut out = Chunk::with_layout(at.0, at.1, layout);
    let all = (i.range.lo(), i.range.hi());
    for (n, want) in want.iter().enumerate() {
        if !want {
            continue;
        }
        let mut s = client.and_then(|c| c.sections.get(n)).map_or_else(Section::default, |s| Section::clone(s));
        if let Some(l) = i.look.fake_light {
            s.light = horizon_client::chunk::Light::Uniform(l << 4 | l);
        }
        let mut ids = Box::new([0u32; 4096]);
        if let Some(b) = source.and_then(|c| c.sections.get(n)).and_then(|s| s.as_ref()) {
            let mut last = (mod_litematica::st::AIR, 0);
            for (k, st) in b.iter().enumerate() {
                if *st != last.0 {
                    last = (*st, ghost::game_id(*st));
                }
                ids[k] = last.1;
            }
            // Blocks outside the render layers are not there, so the faces at its edge show.
            if all != (-30000000, 30000000) {
                let base = [at.0 * 16, i.min_y + n as i32 * 16, at.1 * 16];
                for (k, id) in ids.iter_mut().enumerate() {
                    let k = k as i32;
                    if *id != 0 && !i.range.has([base[0] + (k & 15), base[1] + (k >> 8), base[2] + (k >> 4 & 15)]) {
                        *id = 0;
                    }
                }
            }
        }
        s.blocks = Section::from_blocks(&ids);
        out.sections[n] = Arc::new(s);
    }
    Some(out)
}

fn build(i: Input, mut f: GameFacts, look: Look) -> Built {
    let mut out = Built::default();
    let cells = ghost::plan(&i, &mut f, &mut out);
    if cells.is_empty() {
        return out;
    }
    let Some(own) = f.client[1][1].clone() else { return out };
    let layout = own.layout();
    let count = own.sections.len();
    let mut want = vec![false; count];
    for &s in cells.keys() {
        for k in s.saturating_sub(1)..=(s + 1).min(count.saturating_sub(1)) {
            want[k] = true;
        }
    }
    let made: Vec<Option<Chunk>> = (0..9).map(|n| schematic_chunk(&i, n % 3, n / 3, f.client[n / 3][n % 3].as_ref(), layout, &want)).collect();
    // With inner sides on, no block may hide another's faces: every second block is left out in turn.
    let passes = if i.look.translucent && i.look.inner_sides { 3 } else { 1 };
    for pass in 0..passes {
        let thinned: Option<Vec<Option<Chunk>>> = (pass > 0).then(|| {
            made.iter()
                .map(|c| {
                    let mut c = c.clone()?;
                    for s in &mut c.sections {
                        let mut ids = Box::new([0u32; 4096]);
                        for (k, id) in ids.iter_mut().enumerate() {
                            if ((k & 15) + (k >> 4 & 15) + (k >> 8)) & 1 == pass - 1 {
                                *id = s.get(k);
                            }
                        }
                        let mut n = Section::clone(s);
                        n.blocks = Section::from_blocks(&ids);
                        *s = Arc::new(n);
                    }
                    Some(c)
                })
                .collect()
        });
        let from = thinned.as_ref().unwrap_or(&made);
        let region: [[Option<&Chunk>; 3]; 3] = std::array::from_fn(|z| std::array::from_fn(|x| from[z * 3 + x].as_ref()));
        for (&sy, mask) in &cells {
            if sy >= count {
                continue;
            }
            let c = &f.context;
            let mut mesher = Mesher {
                nether_shading: look.nether,
                shader_pack_lighting: look.pack[0],
                separate_ao: look.pack[1],
                // Only this form says which block each quad is of.
                shader_pack: true,
                looks: false,
                zoom: look.zoom,
                blend_radius: look.blend,
                smooth_lighting: true,
                cutout_leaves: look.cutout_leaves,
                opaque_ice: false,
                translucent_layers: &[],
                leaf_culling: Default::default(),
                hidden_states: &[],
                part_tables: &c.part_tables,
                assets: &c.assets,
                render: &c.render,
                tables: &c.tables,
                biomes: &c.biomes,
                visibility: c.tables.visibility.clone(),
            };
            let mesh = mesher.mesh(&region, sy as i32);
            let up = (sy * 16) as f32;
            for (vertices, sources, see_through) in [(&mesh.solid, &mesh.solid_sources, i.look.translucent), (&mesh.translucent, &mesh.translucent_sources, true)] {
                for (quad, source) in vertices.chunks_exact(4).zip(sources.iter()) {
                    let source = bytemuck::cast::<_, [u32; 2]>(*source);
                    let cell = source[1];
                    let fluid = cell >> 12 & 1 == 1;
                    let k = ((cell >> 4 & 15) << 8 | (cell >> 8 & 15) << 4 | (cell & 15)) as usize;
                    if mask[k >> 6] >> (k & 63) & 1 == 0 || (fluid && !i.look.fluids) || (passes == 3 && fluid != (pass == 0)) {
                        continue;
                    }
                    let mut quad: [horizon_client::mesher::TerrainVertex; 4] = [quad[0], quad[1], quad[2], quad[3]];
                    for v in &mut quad {
                        v.pos[1] += up;
                    }
                    if see_through {
                        out.middles.push(std::array::from_fn(|a| (quad[0].pos[a] + quad[2].pos[a]) / 2.0));
                        out.translucent_sources.push(source);
                        out.translucent.extend_from_slice(bytemuck::cast_slice(&quad));
                    } else {
                        out.solid_sources.push(source);
                        out.solid.extend_from_slice(bytemuck::cast_slice(&quad));
                    }
                }
            }
        }
    }
    out
}

fn around(game: &Game<'_>, at: (i32, i32)) -> Around {
    std::array::from_fn(|z| std::array::from_fn(|x| game.world.chunks.get(&(at.0 + x as i32 - 1, at.1 + z as i32 - 1)).cloned()))
}

/// The end of each client tick: state numbers once, then the client's chunks that changed and the
/// schematic chunks to build.
fn write_log(level: u8, line: &str) {
    match level {
        1 => log::error!("{line}"),
        2 => log::warn!("{line}"),
        _ => log::info!("{line}"),
    }
}
fn slots(game: &Game<'_>) -> Vec<Option<ItemStack>> {
    use horizon_gameplay::api_values::TryIntoApi;
    game.inventory.iter().take(36).map(|s| s.clone()?.try_into_api().ok()).collect()
}

/// `mod_litematica::compat::Engine`: the game's own tables, which the mod API of this build does not show.
struct Tables {
    res: Arc<crate::game::Resources>,
    /// By the game's number, and back.
    states: Vec<Option<mod_api::BlockState>>,
    ids: std::collections::HashMap<mod_api::BlockState, u32>,
    turns: Option<&'static horizon_world::worldgen::structure::StateTransforms>,
    /// `entity-types.json`.
    sizes: std::collections::HashMap<String, [f32; 2]>,
}
impl Tables {
    fn of(game: &Game<'_>) -> Option<Self> {
        use horizon_gameplay::api_values::TryIntoApi;
        BlockStateId(0).try_into_api().ok()?;
        let states: Vec<Option<mod_api::BlockState>> = (0..game.res.facts().states.len() as u32).map(|i| BlockStateId(i).try_into_api().ok()).collect();
        let rows = std::fs::read(game.options.resources.join("entity-types.json")).ok();
        let rows = rows.and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).unwrap_or_default();
        let sizes = rows.as_object().into_iter().flatten().filter_map(|(id, r)| {
            let id = if id.contains(':') { id.clone() } else { format!("minecraft:{id}") };
            Some((id, [r.get("width")?.as_f64()? as f32, r.get("height")?.as_f64()? as f32]))
        });
        Some(Self {
            res: game.res.clone(),
            ids: states.iter().enumerate().filter_map(|(i, s)| Some(((*s)?, i as u32))).collect(),
            turns: game.state_transforms(),
            sizes: sizes.collect(),
            states,
        })
    }
    fn id(&self, s: mod_api::BlockState) -> Option<BlockStateId> {
        self.ids.get(&s).map(|i| BlockStateId(*i))
    }
    fn back(&self, s: BlockStateId) -> Option<mod_api::BlockState> {
        *self.states.get(s.0 as usize)?
    }
}
impl compat::Engine for Tables {
    fn is_air(&self, s: mod_api::BlockState) -> bool {
        self.id(s).is_some_and(|s| self.res.behaviours().is_air(s))
    }
    fn is_redstone_conductor(&self, s: mod_api::BlockState) -> bool {
        self.id(s).is_some_and(|s| self.res.behaviours().facts(s).flags & horizon_world::level::data::state_flags::CONDUCTOR != 0)
    }
    fn lets_sky_through(&self, s: mod_api::BlockState) -> bool {
        self.id(s).is_some_and(|s| self.res.facts().get(s).skylight_down)
    }
    fn collision(&self, s: mod_api::BlockState) -> compat::StateCollision {
        use compat::StateCollision as C;
        let (Some(id), collision) = (self.id(s), self.res.collision()) else { return C::Positional };
        let fluid = !self.res.behaviours().is_air(id) && collision.has_context_rule(id);
        let Ok(Some(shape)) = collision.cached_shapes().cached_shape(id) else {
            // Scaffolding, powder snow and fluids have rules of their own; anything else asks its place.
            return if fluid { C::Contextual(vec![]) } else { C::Positional };
        };
        let boxes = shape.boxes().iter().map(|b| {
            let (a, b) = (b.min_position(), b.max_position());
            [a.x, a.y, a.z, b.x, b.y, b.z]
        });
        if fluid { C::Contextual(boxes.collect()) } else { C::Fixed(boxes.collect()) }
    }
    fn rotated(&self, s: mod_api::BlockState, r: mod_api::StructureRotation) -> Option<mod_api::BlockState> {
        use horizon_world::worldgen::structure::Rotation as R;
        let r = match r {
            mod_api::StructureRotation::Clockwise90 => R::Clockwise90,
            mod_api::StructureRotation::Clockwise180 => R::Clockwise180,
            mod_api::StructureRotation::Counterclockwise90 => R::Counterclockwise90,
            _ => R::None,
        };
        self.back(self.turns?.rotate(self.id(s)?, r))
    }
    fn mirrored(&self, s: mod_api::BlockState, m: mod_api::StructureMirror) -> Option<mod_api::BlockState> {
        use horizon_world::worldgen::structure::Mirror as M;
        let m = match m {
            mod_api::StructureMirror::LeftRight => M::LeftRight,
            mod_api::StructureMirror::FrontBack => M::FrontBack,
            _ => M::None,
        };
        self.back(self.turns?.mirror(self.id(s)?, m))
    }
    fn fix_state(&self, version: i32, nbt: horizon_core::nbt::Compound) -> Option<horizon_core::nbt::Compound> {
        use horizon_core::nbt::Tag;
        // As the block of a falling block, which has been a state since 1.13; the older ones are `convert.rs`'s.
        let block = Tag::Compound(nbt);
        let entity = [("id".into(), Tag::String("minecraft:falling_block".into())), ("BlockState".into(), block)].into_iter().collect();
        match horizon_world::datafix::upgrade_entity(version.max(1452), entity).ok()?.get(&"BlockState".into())? {
            Tag::Compound(c) => Some(c.clone()),
            _ => None,
        }
    }
    fn fix_block_entity(&self, version: i32, nbt: horizon_core::nbt::Compound) -> Option<horizon_core::nbt::Compound> {
        horizon_world::datafix::upgrade_block_entity(version, nbt).ok()
    }
    fn fix_entity(&self, version: i32, nbt: horizon_core::nbt::Compound) -> Option<horizon_core::nbt::Compound> {
        horizon_world::datafix::upgrade_entity(version, nbt).ok()
    }
    fn entity_size(&self, id: &str) -> Option<[f32; 2]> {
        self.sizes.get(id).copied()
    }
    fn text_json(&self, tag: &horizon_core::nbt::Tag) -> String {
        horizon_client::lan::conn::component_json(tag)
    }
    fn cursor(&self, shape: compat::CursorShape) {
        use horizon_client::widgets::Cursor as C;
        horizon_client::widgets::request_cursor(match shape {
            compat::CursorShape::PointingHand => C::PointingHand,
            compat::CursorShape::Ibeam => C::Ibeam,
            compat::CursorShape::NotAllowed => C::NotAllowed,
            compat::CursorShape::ResizeEw => C::ResizeEw,
        });
    }
}

pub(crate) fn tick(game: &mut Game<'_>) {
    static LOG: std::sync::Once = std::sync::Once::new();
    LOG.call_once(|| mod_litematica::connect_log(write_log));
    if compat::engine().is_none()
        && let Some(e) = Tables::of(game)
    {
        compat::set_engine(|| Box::new(e));
    }
    compat::set_inventory(slots(game));
    for line in compat::take_action_bar() {
        game.titles.set_overlay(horizon_client::text::Text::literal(line), false);
    }
    if ghost::need_ids() {
        use horizon_gameplay::api_values::TryIntoApi;
        let facts = game.res.facts();
        let ids = (0..facts.states.len() as u32).map(|i| BlockStateId(i).try_into_api().map_or(mod_litematica::st::AIR, |s| mod_litematica::st::St::from(s))).collect();
        let shape = facts.states.iter().map(|s| (s.render_shape == horizon_client::blocks::RenderShape::Model, s.can_occlude)).collect();
        ghost::set_ids(ids, shape);
        full_faces(game);
    }
    let y = game.world.layout();
    mod_litematica::app::set_env(mod_litematica::app::Env {
        loaded: game.world.chunks.iter().map(|(k, _)| *k).collect(),
        view_distance: game.settings.render_distance as i32,
        y: (y.min_y(), y.max_y() - 1),
    });
    let watched = mod_litematica::app::watched_chunks();
    if watched.is_empty() {
        return;
    }
    let now: Vec<_> = watched.iter().filter_map(|c| Some((*c, game.world.chunks.get(c)?.clone()))).collect();
    mod_litematica::app::with_seen(|seen: &mut std::collections::HashMap<(i32, i32), Arc<dyn std::any::Any + Send + Sync>>| {
        let mut changed = vec![];
        for (c, chunk) in &now {
            let old = seen.get(c).and_then(|o| o.downcast_ref::<Vec<Arc<Section>>>());
            let same = old.is_some_and(|o| {
                o.len() == chunk.sections.len()
                    && o.iter().zip(&chunk.sections).all(|(a, b)| Arc::ptr_eq(a, b) || (0..4096).all(|k| a.get(k) == b.get(k)))
            });
            if !same {
                changed.push(*c);
            }
            if !same || old.is_some_and(|o| o.iter().zip(&chunk.sections).any(|(a, b)| !Arc::ptr_eq(a, b))) {
                seen.insert(*c, Arc::new(chunk.sections.clone()));
            }
        }
        changed
    });
    let pack = [game.streaming.shader_pack_lighting, game.streaming.separate_ao];
    static PACK: std::sync::Mutex<[bool; 2]> = std::sync::Mutex::new([false; 2]);
    if std::mem::replace(&mut *PACK.lock().unwrap_or_else(|e| e.into_inner()), pack) != pack {
        mod_litematica::app::redraw_all();
    }
    for i in mod_litematica::app::take_builds() {
        let at = i.at;
        let client = around(game, at);
        let context = game.worker_context();
        let facts = GameFacts { visibility: context.tables.visibility.clone(), context, client, at };
        let look = Look {
            nether: game.streaming.nether_shading,
            zoom: game.streaming.biome_zoom,
            blend: game.streaming.biome_blend,
            cutout_leaves: game.streaming.cutout_leaves,
            pack,
        };
        mod_litematica::app::start_build(at, move || build(i, facts, look));
    }
}

// ---- what the mod's logic asks of the game (`native_api.rs`)

use horizon_client::items::ItemStack as GameStack;
use horizon_client::first_person::Hand;
use horizon_client::{block_entity_item, item_data};
use horizon_core::nbt as gnbt;
use horizon_core::position::BlockPos as GamePos;
use horizon_world::level::{BlockEntityNeighbors, LevelAccess, Ticks, classes::Class};
use mod_api::{ClientHost, ItemKey, ItemStack};
use mod_litematica::native_api::{Click, Native, Used, forced};
use mod_litematica::nbt::Compound;
use mod_litematica::schematic::{ScheduledTick, world_ops::Found};
use mod_litematica::st::St;

fn patch(stack: &mut GameStack, patch: gnbt::Compound) {
    if patch.is_empty() {
        return;
    }
    let mut all = match item_data::encode_components(stack) {
        Some(gnbt::Tag::Compound(c)) => c,
        _ => gnbt::Compound::new(),
    };
    all.extend(patch);
    (stack.damage, stack.extra) = item_data::decode_components(Some(&gnbt::Tag::Compound(all)));
}
/// `BlockState.getCloneItemStack`'s own items (`block_items.rs`).
fn clone_name(name: &str) -> Option<&'static str> {
    Some(match name.strip_prefix("minecraft:")? {
        "pumpkin_stem" | "attached_pumpkin_stem" => "minecraft:pumpkin_seeds",
        "melon_stem" | "attached_melon_stem" => "minecraft:melon_seeds",
        "wheat" => "minecraft:wheat_seeds",
        "carrots" => "minecraft:carrot",
        "potatoes" => "minecraft:potato",
        "beetroots" => "minecraft:beetroot_seeds",
        "torchflower_crop" => "minecraft:torchflower_seeds",
        "bamboo_sapling" => "minecraft:bamboo",
        "sweet_berry_bush" => "minecraft:sweet_berries",
        "cave_vines" | "cave_vines_plant" => "minecraft:glow_berries",
        "big_dripleaf_stem" => "minecraft:big_dripleaf",
        "kelp_plant" => "minecraft:kelp",
        "tall_seagrass" => "minecraft:seagrass",
        "twisting_vines_plant" => "minecraft:twisting_vines",
        "weeping_vines_plant" => "minecraft:weeping_vines",
        n if n == "candle_cake" || n.ends_with("_candle_cake") => "minecraft:cake",
        _ => return None,
    })
}
/// The blocks around a place in either world, as the level a block reads its placement state from.
/// Any block that nothing replaces.
static BEDROCK: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
struct Schematic {
    /// The answer to the first question.
    first: std::cell::Cell<Option<u32>>,
    states: std::collections::HashMap<P, u32>,
    random: horizon_core::random::LegacyRandom,
}
impl BlockEntityNeighbors for Schematic {}
impl LevelAccess for Schematic {
    fn block_state(&self, p: GamePos) -> BlockStateId {
        BlockStateId(self.first.take().or_else(|| self.states.get(&[p.x, p.y, p.z]).copied()).unwrap_or(0))
    }
    fn set_raw(&mut self, _: GamePos, _: BlockStateId) -> Option<BlockStateId> {
        None
    }
    fn is_loaded(&self, _: GamePos) -> bool {
        true
    }
    fn random(&mut self) -> &mut horizon_core::random::LegacyRandom {
        &mut self.random
    }
    fn game_time(&self) -> i64 {
        0
    }
}

/// The schematic world itself, for the signals in it.
struct Locked {
    app: mod_litematica::app::Guard,
    random: horizon_core::random::LegacyRandom,
}
impl BlockEntityNeighbors for Locked {}
impl LevelAccess for Locked {
    fn block_state(&self, p: GamePos) -> BlockStateId {
        BlockStateId(ghost::game_id(self.app.manager.world.get([p.x, p.y, p.z])))
    }
    fn set_raw(&mut self, _: GamePos, _: BlockStateId) -> Option<BlockStateId> {
        None
    }
    fn is_loaded(&self, _: GamePos) -> bool {
        true
    }
    fn random(&mut self) -> &mut horizon_core::random::LegacyRandom {
        &mut self.random
    }
    fn game_time(&self) -> i64 {
        0
    }
}
impl<'b> Here<'_, 'b> {
    /// The client's level, only to read.
    fn read(&self) -> Option<crate::game::native_level_signals::ReadLevel<'_, 'b>> {
        let host: &dyn ClientHost = &*self.0;
        let level = host.client_level()?;
        Some(crate::game::native_level_signals::ReadLevel { game: &*self.0, level })
    }
    /// `MultiPlayerGameMode.startDestroyBlock` and `continueDestroyBlock` on a block that need not be looked at.
    fn dig(&mut self, p: P, side: Dir, start: bool) -> bool {
        let at = std::array::from_fn(|i| f64::from(p[i]) + 0.5 + 0.5 * f64::from(side.vec()[i]));
        *forced() = Some(Click { pos: p, side, at });
        let done = crate::game::remote::litematica_remote::mining(&mut *self.0, start);
        *forced() = None;
        done
    }
}

/// The game as `Native`: the trait is another crate's, so it needs a type of this one.
pub(crate) struct Here<'a, 'b>(pub(crate) &'a mut Game<'b>);

impl Native for Here<'_, '_> {
    fn host(&self) -> &dyn ClientHost {
        &*self.0
    }
    fn host_mut(&mut self) -> &mut dyn ClientHost {
        &mut *self.0
    }
    fn put_in_slot(&mut self, slot: usize, stack: Option<&ItemStack>) {
        let stack = match stack.map(horizon_gameplay::api_values::stack_value) {
            Some(Ok(s)) => Some(s),
            Some(Err(_)) => return,
            None => None,
        };
        *self.0.stack_in_mut(slot) = stack;
        self.0.send_creative_slots();
    }
    fn use_on(&mut self, offhand: bool, click: Click) -> Used {
        let hand = if offhand { Hand::Off } else { Hand::Main };
        mod_litematica::easy::sent(click.pos, click.at[0]);
        *forced() = Some(click);
        mod_litematica::native_api::SWUNG.store(false, std::sync::atomic::Ordering::Relaxed);
        let done = crate::game::remote::litematica_remote::use_block(&mut *self.0, hand);
        *forced() = None;
        match (done, mod_litematica::native_api::SWUNG.load(std::sync::atomic::Ordering::Relaxed)) {
            (true, true) => Used::Success,
            (true, false) => Used::Fail,
            _ => Used::Pass,
        }
    }
    fn swing(&mut self, offhand: bool) {
        self.0.with_hand(if offhand { Hand::Off } else { Hand::Main }, Game::swing_arm);
    }
    fn clone_item(&self, state: St, tile: Option<&Compound>) -> Option<ItemStack> {
        use horizon_gameplay::api_values::TryIntoApi;
        let id = BlockStateId(ghost::game_id(state));
        let facts = self.0.res.facts().get(id);
        let behaviours = self.0.res.behaviours();
        let data = behaviours.data(id);
        let potted = data.is(Class::FlowerPot).then_some(data.link).flatten().map(|b| behaviours.block_data(b).item.to_string()).filter(|i| i != "minecraft:air");
        let item = match potted {
            Some(p) => p,
            None if state.id() == "piston_head" => if state.get("type") == Some("sticky") { "minecraft:sticky_piston" } else { "minecraft:piston" }.into(),
            None => clone_name(state.name()).map_or_else(|| facts.pick_item.to_string(), str::to_string),
        };
        if item == "minecraft:air" {
            return None;
        }
        let mut stack = GameStack::new(&item, 1);
        let mut add = gnbt::Compound::new();
        for (block, prop) in [("copper_golem_statue", "copper_golem_pose"), ("light", "level")] {
            if (state.id() == block || (block != "light" && state.id().ends_with(block)))
                && let Some(v) = state.get(prop)
            {
                add.insert("minecraft:block_state".into(), gnbt::Tag::compound([(prop, gnbt::Tag::String(v.into()))]));
            }
        }
        let pot = state.id() == "decorated_pot";
        if (pot || state.id().ends_with("banner") || state.id().ends_with("copper_golem_statue"))
            && let Some(t) = tile
        {
            let mut picked = block_entity_item::pick(&gnbt::Tag::Compound(t.to_game()));
            if pot {
                picked.retain(|k, _| *k == gnbt::JavaString::from("minecraft:pot_decorations"));
            }
            add.extend(picked);
        }
        patch(&mut stack, add);
        stack.try_into_api().ok()
    }
    fn with_tile(&self, stack: &ItemStack, tile: &Compound) -> ItemStack {
        use horizon_gameplay::api_values::TryIntoApi;
        let Ok(mut s) = horizon_gameplay::api_values::stack_value(stack) else { return stack.clone() };
        patch(&mut s, block_entity_item::pick(&gnbt::Tag::Compound(tile.to_game())));
        s.try_into_api().unwrap_or_else(|_| stack.clone())
    }
    fn placement_state(&mut self, schematic: bool, block: St, item: Option<ItemKey>, click: Click, look: (f32, f32, bool), replace: bool) -> Option<St> {
        let pos = if replace { click.pos } else { mod_litematica::pos::step(click.pos, click.side, 1) };
        let mut states = std::collections::HashMap::new();
        {
            let app = mod_litematica::app::lock();
            for x in -3..=3 {
                for y in -3..=3 {
                    for z in -3..=3 {
                        let p = [pos[0] + x, pos[1] + y, pos[2] + z];
                        states.insert(p, if schematic { ghost::game_id(app.manager.world.get(p)) } else { self.0.world.block(p[0], p[1], p[2]).0 });
                    }
                }
            }
        }
        let item = item.map_or(String::new(), |i| i.id(&*self.0).to_string());
        let behaviours = self.0.res.behaviours();
        let context = horizon_world::level::PlaceContext {
            clicked_pos: GamePos::new(click.pos[0], click.pos[1], click.pos[2]),
            face: direction(click.side),
            hit: horizon_core::geometry::Vec3::new(click.at[0], click.at[1], click.at[2]),
            inside: false,
            yaw: look.0,
            pitch: look.1,
            sneaking: look.2,
            item,
            can_use_game_master_blocks: false,
        };
        // This build works out by itself whether the clicked block is replaced, by the first state it asks for.
        let first = std::cell::Cell::new(Some(if replace { 0 } else { BEDROCK.get_or_init(|| ghost::game_id(mod_litematica::st::block("minecraft:bedrock").unwrap_or(block))).to_owned() }));
        let mut level = Schematic { first, states, random: horizon_core::random::LegacyRandom::new(0) };
        let id = behaviours.block(BlockStateId(ghost::game_id(block)));
        behaviours.state_for_placement(&mut level, &mut Ticks::default(), id, &context).map(|s| ghost::from_game(s.0))
    }

    fn survives(&mut self, p: P, s: St) -> bool {
        let state = BlockStateId(ghost::game_id(s));
        self.0.world.loaded(p[0], p[2])
            && self.0.world.shape.contains_y(p[1])
            && self.0.with_level(|b, level, ticks| b.can_survive(level, ticks, horizon_core::position::BlockPos::new(p[0], p[1], p[2]), state))
    }
    fn name(&self) -> String {
        self.0.options.player_name()
    }
    fn face_sturdy(&self, p: P, side: Dir, kind: mod_api::SupportType) -> bool {
        use horizon_client::collisions::SceneCollisions;
        use horizon_world::{block_support::SupportType, dynamic_support::DynamicSupport};
        let world = &self.0.world;
        if !world.is_loaded_at(p[0], p[1], p[2]) {
            return false;
        }
        let (state, side, b) = (world.block(p[0], p[1], p[2]), direction(side), self.0.res.behaviours());
        if b.has_cached_support(state) {
            return match kind {
                mod_api::SupportType::Center => b.is_face_sturdy_center(state, side),
                mod_api::SupportType::Rigid => b.is_face_sturdy_rigid(state, side),
                _ => b.is_face_sturdy(state, side),
            };
        }
        let binding = self.0.res.collision();
        let Some(dynamic) = binding.registry().state(state).and_then(|s| DynamicSupport::from_state(s).ok()?) else { return false };
        let kind = match kind {
            mod_api::SupportType::Center => SupportType::Center,
            mod_api::SupportType::Rigid => SupportType::Rigid,
            _ => SupportType::Full,
        };
        dynamic.is_face_sturdy(&mut SceneCollisions { world, binding, subject: None }, p, side, kind).unwrap_or(false)
    }
    fn face_full(&self, p: P, side: Dir) -> bool {
        // `Block.isFaceFull` of the collision shape, on the pixel grid shapes are made of.
        let Some(shape) = self.0.world.is_loaded_at(p[0], p[1], p[2]).then(|| self.0.block_collision_shape_in(&self.0.world, p)) else { return false };
        let boxes: Vec<[f64; 6]> = shape.boxes().iter().map(|b| (b.min_position(), b.max_position())).map(|(a, b)| [a.x, a.y, a.z, b.x, b.y, b.z]).collect();
        let k = side as usize;
        let (axis, high) = ([1, 2, 0][k / 2], k % 2 == 1);
        let (u, v) = [(1, 2), (0, 2), (0, 1)][axis];
        let own = p.map(f64::from);
        // The boxes may be the block's own or already where it stands.
        let base = if boxes.iter().all(|b| (0..3).all(|i| (-0.01..=1.51).contains(&b[i + 3]))) { [0.0; 3] } else { own };
        let touches = |b: &&[f64; 6]| if high { b[axis + 3] - base[axis] > 0.9999 } else { b[axis] - base[axis] < 0.0001 };
        let sides: Vec<_> = boxes.iter().filter(touches).collect();
        (0..256).all(|n| {
            let (a, b) = ((f64::from(n % 16) + 0.5) / 16.0, (f64::from(n / 16) + 0.5) / 16.0);
            sides.iter().any(|s| (s[u] - base[u]..s[u + 3] - base[u]).contains(&a) && (s[v] - base[v]..s[v + 3] - base[v]).contains(&b))
        })
    }
    fn signal(&mut self, schematic: bool, p: P, d: Dir) -> bool {
        let at = GamePos::new(p[0], p[1], p[2]);
        if schematic {
            let level = Locked { app: mod_litematica::app::lock(), random: horizon_core::random::LegacyRandom::new(0) };
            return self.0.res.behaviours().signals(&level, &Ticks::default()).has_signal(at, direction(d));
        }
        self.0.with_level(|b, level, ticks| b.signals(&*level, &*ticks).has_signal(at, direction(d)))
    }
    fn neighbor_signal(&mut self, p: P) -> bool {
        self.0.with_level(|b, level, ticks| b.signals(&*level, &*ticks).has_neighbor_signal(GamePos::new(p[0], p[1], p[2])))
    }
    fn conductor(&self, s: St) -> bool {
        compat::engine().is_some_and(|e| e.is_redstone_conductor(s.game()))
    }
    fn lets_sky_through(&self, s: St) -> bool {
        compat::engine().is_some_and(|e| e.lets_sky_through(s.game()))
    }
    fn beacon_shines(&self, p: P) -> bool {
        matches!(self.0.world.block_entities.get(&(p[0], p[1], p[2])), Some(horizon_client::containers::BlockEntity::Beacon(b)) if b.levels > 0 && !b.sections.is_empty())
    }
    fn portal_fits(&mut self, p: P) -> bool {
        self.0.with_level(|b, level, ticks| b.empty_portal_shape(level, ticks, GamePos::new(p[0], p[1], p[2]), true).is_some())
    }
    fn tile(&self, p: P) -> Option<Compound> {
        let horizon_core::nbt::Tag::Compound(n) = self.0.block_entity_nbt(p)? else { return None };
        Some(Compound::from_game(&n))
    }
    fn set_client_block(&mut self, p: P, s: St) {
        let (x, y, z) = (p[0], p[1], p[2]);
        if self.0.world.loaded(x, z) && self.0.world.shape.contains_y(y) {
            crate::game::remote::litematica_remote::set_block(&mut *self.0, p, ghost::game_id(s) as i32);
        }
    }
    fn hardness(&self, p: P) -> f32 {
        self.0.res.facts().get(self.0.world.block(p[0], p[1], p[2])).hardness
    }
    fn destroy_progress(&mut self, p: P) -> f32 {
        self.0.destroy_progress(p)
    }
    fn mining_speed(&self, item: &ItemStack, s: St) -> f32 {
        let Ok(stack) = horizon_gameplay::api_values::stack_value(item) else { return 1.0 };
        let speed = self.0.items().mining_speed(Some(&stack), s.name());
        let level = stack.tag_enchantment_level("minecraft:efficiency");
        if speed > 1.0 && level > 0 { speed + (level * level + 1) as f32 } else { speed }
    }
    fn start_destroy(&mut self, p: P, side: Dir) -> bool {
        self.dig(p, side, true)
    }
    fn continue_destroy(&mut self, p: P, side: Dir) -> bool {
        crate::game::remote::litematica_remote::send_carried(&mut *self.0);
        self.dig(p, side, false)
    }
    fn stop_destroy(&mut self) {
        if self.0.stop_remote_mining() {
            self.0.mining = None;
        }
    }
    fn send_start_destroy(&mut self, pos: P, side: Dir, sequence: i32) {
        use horizon_protocol::packets::play::{PlayerAction, Serverbound};
        self.0.send(Serverbound::PlayerAction(PlayerAction { action: 0, pos, direction: side as i32 as _, sequence }));
    }
    fn break_particles(&mut self, p: P, side: Dir) {
        let state = self.0.world.block(p[0], p[1], p[2]);
        for _ in 0..4 {
            self.0.crack_particle(p, side.vec(), state);
        }
    }
    fn select_slot(&mut self, slot: usize) {
        self.0.selected = slot.min(8);
        crate::game::remote::litematica_remote::send_carried(&mut *self.0);
    }
    fn swap_slots(&mut self, from: usize, hotbar: usize) {
        let host: &mut dyn ClientHost = &mut *self.0;
        let Some(menu) = host.local_player().and_then(|p| p.container_menu(&*host)) else { return };
        // The player's own menu: the hotbar comes last.
        let slot = if from < 9 { from + 36 } else { from };
        menu.click(host, &[mod_api::MenuClick::Swap { slot, with: mod_api::SwapWith::Hotbar(hotbar as u8) }]);
    }
    fn swap_hands(&mut self) {
        self.0.remote_swap_hands();
        // `InventoryUtils.survivalSwap` swaps them on the client too.
        let slot = self.0.selected;
        let off = self.0.offhand.take();
        self.0.offhand = std::mem::replace(self.0.stack_in_mut(slot), off);
    }
    fn own_menu(&self) -> bool {
        self.0.remote_menu().0 == 0
    }
    fn menu(&self) -> Option<mod_litematica::native_api::Menu> {
        let host: &dyn ClientHost = &*self.0;
        let own = self.own_menu();
        let menu = host.screen_menu().or_else(|| host.local_player()?.container_menu(host))?;
        let slots = (0..menu.slot_count(host)?)
            .map(|i| (menu.slot(host, i).flatten(), matches!(menu.slot_backing(host, i), Some(mod_api::MenuSlotBacking::Player(_)))))
            .collect();
        Some(mod_litematica::native_api::Menu { own, slots, carried: menu.carried(host).flatten() })
    }
    fn menu_click(&mut self, slot: usize, button: u8) {
        let host: &mut dyn ClientHost = &mut *self.0;
        let Some(menu) = host.screen_menu() else { return };
        let button = if button == 0 { mod_api::MouseButton::Left } else { mod_api::MouseButton::Right };
        menu.click(host, &[mod_api::MenuClick::Pickup { slot: Some(slot), button }]);
    }
    fn close_menu(&mut self) {
        let host: &mut dyn ClientHost = &mut *self.0;
        if let Some(menu) = host.screen_menu() {
            menu.close(host);
        }
    }
    fn send_look(&mut self, yaw: f32, pitch: f32) {
        use horizon_protocol::packets::play::{MovePlayerRot, Serverbound};
        let Some(p) = self.0.player.as_ref() else { return };
        let flags = u8::from(p.ground.on_ground) | u8::from(p.collision.horizontal) << 1;
        self.0.send(Serverbound::MovePlayerRot(MovePlayerRot { yaw, pitch, flags }));
    }
    fn sequence(&self) -> i32 {
        crate::game::remote::litematica_remote::sequence(&*self.0)
    }
    fn sign_text(&mut self, pos: P, front: bool, lines: [&String; 4]) {
        use horizon_protocol::packets::play::{Serverbound, SignUpdate};
        self.0.send(Serverbound::SignUpdate(SignUpdate { pos, lines: lines.map(String::clone), front }));
    }
    fn attack_down(&self) -> bool {
        self.0.left
    }
    fn can_act(&self) -> bool {
        !self.0.spectator() && self.0.player.as_ref().is_some_and(|p| p.health.health() > 0.0)
    }
    fn idle_hands(&self) -> bool {
        self.0.using.is_none()
    }
    fn world_state(&self, p: P) -> St {
        ghost::from_game(self.0.world.block(p[0], p[1], p[2]).0)
    }
    fn world_tile(&self, _level: mod_api::LevelRef, p: P) -> Option<Compound> {
        // `saveWithFullMetadata`.
        let horizon_core::nbt::Tag::Compound(n) = self.0.block_entity_nbt(p)? else { return None };
        let mut n = Compound::from_game(&n);
        n.set_block_pos(p);
        Some(n)
    }
    fn world_entities(&mut self, level: mod_api::LevelRef, b: &Bb) -> Vec<Found> {
        let host: &mut dyn mod_api::ServerHost = &mut *self.0;
        let (min, max) = (b.min.map(f64::from), b.max.map(|v| f64::from(v) + 1.0));
        let mut out = vec![];
        for e in level.entities_in(host, min, max).unwrap_or_default() {
            if e.vehicle(host).is_some() {
                continue;
            }
            // The dragon's parts have no kind of their own.
            let Some(id) = e.kind(host).map(|k| k.id(host).to_string()) else { continue };
            if id == "minecraft:player" {
                continue;
            }
            let (Some(pos), Some(uuid)) = (e.position(host), e.uuid(host)) else { continue };
            let mut nbt = match e.nbt(host) {
                Some(n) => Compound::from_game(&n),
                // A client knows only what the server told it.
                None => {
                    let mut n = Compound::new();
                    n.put("UUID", mod_litematica::nbt::Tag::IntArray((0..4).map(|i| (uuid >> (96 - 32 * i)) as i32).collect()));
                    n
                }
            };
            nbt.put_str("id", id);
            out.push(Found { uuid, number: e.id() as i32, pos, nbt });
        }
        out
    }
    fn tile_type(&self, p: P) -> Option<String> {
        // A server's chests are not in `block_entities` until something is told of them.
        if !self.world_state(p).has_block_entity() {
            return None;
        }
        let state = self.world_state(p);
        let name = state.name();
        // Horizon's table holds only the types that content blocks declare.
        Some(horizon_client::block_entity_types::type_for(name).map_or_else(|| vanilla_type(name), Into::into))
    }
    fn client_tiles(&self, c: mod_litematica::pos::C) -> Vec<P> {
        self.0.world.block_entities.in_chunk(c).map(|p| [p.0, p.1, p.2]).collect()
    }
    fn client_entity(&self, id: i32) -> Option<(String, [f64; 3])> {
        let host: &dyn ClientHost = &*self.0;
        let e = self.0.entity(id as u32)?;
        Some((e.kind(host)?.id(host).to_string(), e.position(host)?))
    }
    fn client_entities(&self, c: mod_litematica::pos::C, y0: i32, y1: i32) -> Vec<i32> {
        let host: &dyn ClientHost = &*self.0;
        let Some(level) = host.client_level() else { return vec![] };
        let (x, z) = (f64::from(c.0 * 16), f64::from(c.1 * 16));
        let l = level.entities_in(host, [x, f64::from(y0), z], [x + 16.0, f64::from(y1) + 1.0, z + 16.0]).unwrap_or_default();
        let player = |e: &mod_api::EntityRef| e.kind(host).is_some_and(|k| k.id(host).to_string() == "minecraft:player");
        l.into_iter().filter(|e| !player(e)).map(|e| e.id() as i32).collect()
    }
    fn load_client_tile(&mut self, p: P, data: &Compound) {
        let mut data = data.clone();
        data.set_block_pos(p);
        let tag = horizon_core::nbt::Tag::Compound(data.to_game());
        if let Some((key, e)) = horizon_client::save::decode_block_entity_for_block(&tag, self.world_state(p).name()) {
            self.0.world.block_entities.insert(key, e);
        }
    }
    fn ender_items(&self) -> Vec<ItemStack> {
        use horizon_gameplay::api_values::TryIntoApi;
        self.0.ender_items.iter().flatten().filter_map(|s| s.clone().try_into_api().ok()).collect()
    }
    fn entity_extra(&self, id: u32) -> (u128, Option<ItemStack>) {
        use horizon_gameplay::api_values::TryIntoApi;
        let words = self.0.known_resident_entity_uuid_at(self.0.native_level_key(), id).or_else(|| self.0.persist.uuids.get(&id).copied());
        let uuid = words.map_or(0, |w| w.iter().fold(0, |u, w| u << 32 | u128::from(*w as u32)));
        (uuid, i32::try_from(id).ok().and_then(|id| self.0.entity_pick_result(id)).and_then(|s| s.try_into_api().ok()))
    }
    fn inventory(&self) -> Vec<Option<ItemStack>> {
        slots(&*self.0)
    }
    fn swap_inventory(&mut self, from: usize, hotbar: usize) {
        self.swap_slots(from, hotbar);
    }
    fn overlay_ticks(&mut self, ticks: i32) {
        self.0.titles.overlay_time = ticks;
    }
    fn send_payload(&mut self, channel: &str, data: Vec<u8>) {
        self.0.send(horizon_protocol::packets::play::Serverbound::CustomPayload(horizon_protocol::packets::configuration::CustomPayload { channel: channel.into(), data }));
    }
    fn query_tag(&mut self, id: i32, of: mod_litematica::servux::Of) {
        use horizon_protocol::packets::play::{BlockEntityTagQuery, EntityTagQuery, Serverbound};
        self.0.send(match of {
            mod_litematica::servux::Of::Block(pos) => Serverbound::BlockEntityTagQuery(BlockEntityTagQuery { transaction: id, pos }),
            mod_litematica::servux::Of::Entity(entity) => Serverbound::EntityTagQuery(EntityTagQuery { transaction: id, entity }),
        });
    }
    fn world_ticks(&self, b: &Bb, fluid: bool) -> Vec<(P, ScheduledTick)> {
        if self.0.remote.is_some() {
            return vec![];
        }
        let now = self.0.world.game_time;
        let from = if fluid { &self.0.block_ticks.fluids } else { &self.0.block_ticks.blocks };
        let mut out = vec![];
        for c in b.chunks() {
            let Some(chunk) = from.chunk(horizon_core::position::ChunkPos::new(c.0, c.1)) else { continue };
            // The ones read from the save and not started yet, in the order they will start.
            let waiting = chunk.count() - chunk.queued().len();
            let waiting: Vec<_> = if waiting == 0 { vec![] } else { chunk.pack(now).into_iter().take(waiting).zip(-(waiting as i64)..).map(|(t, n)| t.unpack(now, n)).collect() };
            for t in chunk.queued().iter().chain(&waiting) {
                let p = [t.pos.x, t.pos.y, t.pos.z];
                if !b.contains(p) {
                    continue;
                }
                let id = if fluid {
                    let Some(f) = horizon_world::fluid::FluidKind::from_tick_id(t.kind.0) else { continue };
                    f.name().to_string()
                } else {
                    let s = self.world_state(p);
                    if u32::from(self.0.res.behaviours().block(BlockStateId(ghost::game_id(s))).0) != t.kind.0 {
                        continue;
                    }
                    s.name().to_string()
                };
                out.push((p, ScheduledTick { id, priority: t.priority as i32, sub_tick: t.sub_tick_order, time: t.trigger_tick - now }));
            }
        }
        out
    }
    fn set_block(&mut self, level: mod_api::LevelRef, p: P, s: St, flags: i32) -> bool {
        use mod_api::BlockUpdateFlags as F;
        let mut all = F::SKIP_ON_PLACE;
        for f in [F::NEIGHBORS, F::CLIENTS, F::INVISIBLE, F::KNOWN_SHAPE, F::SUPPRESS_DROPS] {
            if flags & f.bits() != 0 {
                all = all | f;
            }
        }
        // `Block.popResource` does nothing meanwhile.
        all = all | F::SUPPRESS_DROPS;
        let host: &mut dyn mod_api::ServerHost = &mut *self.0;
        level.set_block(host, p, s.game(), all).unwrap_or(false)
    }
    fn load_tile(&mut self, level: mod_api::LevelRef, p: P, data: &Compound) {
        let host: &mut dyn mod_api::ServerHost = &mut *self.0;
        if let Some(e) = host.block_entity(level, p) {
            let _ = e.replace_data(host, data.to_game());
        }
    }
    fn clear_container(&mut self, level: mod_api::LevelRef, p: P) {
        let host: &mut dyn mod_api::ServerHost = &mut *self.0;
        if let Some(e) = host.block_entity(level, p) {
            let mut d = Compound::from_game(&e.data(host).unwrap_or_default());
            // `Clearable.clearContent`.
            let had = ["Items", "RecordItem", "Book", "Page", "item"].map(|k| d.remove(k).is_some());
            if had.contains(&true) {
                let _ = e.replace_data(host, d.to_game());
            }
        }
    }
    fn discard_entities(&mut self, level: mod_api::LevelRef, b: &Bb) {
        let host: &mut dyn mod_api::ServerHost = &mut *self.0;
        let (min, max) = (b.min.map(f64::from), b.max.map(|v| f64::from(v) + 1.0));
        for e in level.entities_in(host, min, max).unwrap_or_default() {
            if e.kind(host).is_some_and(|k| &*k.id(host) != "minecraft:player") {
                e.discard(host);
            }
        }
    }
    fn spawn(&mut self, level: mod_api::LevelRef, data: &Compound) {
        let id = data.str_or("id", "").to_string();
        let Some(pos) = data.vec3d("Pos") else { return };
        let dimension = level.dimension_id();
        let host: &mut dyn mod_api::ServerHost = &mut *self.0;
        host.summon(dimension, &id, pos, data.to_game());
    }
    fn schedule(&mut self, p: P, tick: &ScheduledTick, fluid: bool) {
        use horizon_core::ticks as t;
        let kind = if fluid {
            let Some(f) = horizon_world::fluid::FluidKind::ALL.into_iter().find(|f| f.name() == tick.id) else { return };
            f.tick_id()
        } else {
            u32::from(self.0.res.behaviours().block(BlockStateId(ghost::game_id(self.world_state(p)))).0)
        };
        let one = t::ScheduledTick {
            kind: t::TickTypeId(kind),
            pos: GamePos::new(p[0], p[1], p[2]),
            trigger_tick: tick.time,
            priority: t::TickPriority::by_value(tick.priority),
            sub_tick_order: tick.sub_tick,
        };
        let to = if fluid { &mut self.0.block_ticks.fluids } else { &mut self.0.block_ticks.blocks };
        let _ = to.schedule(one);
    }
    fn chat_line(&mut self, line: &str) {
        self.0.chat_line(horizon_client::text::Text::literal(line));
    }
    fn chat_file(&mut self, before: &str, file: &std::path::Path, after: &str) {
        use horizon_client::text::{ClickEvent, Style, Text};
        let click = ClickEvent::OpenFile(file.to_string_lossy().into_owned());
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let line = Text::literal(before).append(Text::styled(&*name, Style { underlined: Some(true), click: Some(click), ..Style::default() })).append(Text::literal(after));
        self.0.chat_line(line);
    }
    fn capture(&mut self, file: &std::path::Path) -> bool {
        let Some(r) = self.0.renderer.as_mut().filter(|r| r.screenshot.is_none()) else { return false };
        r.screenshot = Some(horizon_client::gfx::ScreenshotRequest { path: file.into(), size: None, scaled: true, background: false });
        true
    }
    fn known_recipes(&mut self) -> mod_litematica::recipes::Known {
        use horizon_client::recipe_book::Display;
        use mod_litematica::recipes::{Ingredient, Kind, Known, Recipe, TAGS};
        type Raw = horizon_client::crafting::Ingredient;
        let g = &mut *self.0;
        let shown = g.recipe_book_displays().1;
        let entries = g.recipe_book_entries();
        let index = g.display_index();
        let of = |l: Vec<&Raw>, tags: &[Option<String>]| -> Vec<Ingredient> {
            let tag = |i: usize| tags.get(i).cloned().flatten();
            l.into_iter().enumerate().map(|(i, r)| Ingredient { items: r.order.clone(), tag: tag(i) }).collect()
        };
        // The tag an ingredient names stands only in the recipe's file.
        let files: std::collections::HashMap<&str, _> = g.recipes().by_type.values().flat_map(|l| l.iter()).map(|r| (r.id.as_str(), r)).collect();
        let tag = |v: &mod_api::serde_json::Value| v.as_str().and_then(|s| s.strip_prefix('#')).map(|t| if t.contains(':') { t.to_owned() } else { format!("minecraft:{t}") });
        let tags = |id: &str| -> Vec<Option<String>> {
            let Some(j) = files.get(id).map(|r| &r.json) else { return Vec::new() };
            if let Some(rows) = j["pattern"].as_array() {
                let all: String = rows.iter().filter_map(|r| r.as_str()).collect();
                return all.chars().filter(|c| *c != ' ').map(|c| tag(&j["key"][c.to_string().as_str()])).collect();
            }
            match j["ingredients"].as_array() {
                Some(l) => l.iter().map(tag).collect(),
                None => std::iter::once(tag(&j["ingredient"])).collect(),
            }
        };
        let stack = |s: &horizon_client::items::ItemStack| (s.item.to_string(), s.count as i32);
        let mut recipes = Vec::new();
        for d in shown {
            if let Some(e) = entries.iter().find(|e| e.display_id == d) {
                let kind = match &e.display {
                    Display::Shaped { .. } => Kind::Shaped,
                    Display::Shapeless(_) => Kind::Shapeless,
                    Display::Furnace(_) => Kind::Furnace,
                };
                let first = e.results().first().map(stack);
                let Some(result) = first else { continue };
                recipes.push(Recipe { id: d, category: format!("minecraft:{}", e.category.name()), kind, result, ingredients: of(e.requirements(), &tags(&e.id)) });
                continue;
            }
            let Some(id) = index.recipe_of_display(d) else { continue };
            if let Some(s) = g.stations().recipes.stonecutting.iter().find(|s| horizon_client::crafting::qualified(&s.id) == id) {
                recipes.push(Recipe { id: d, category: "minecraft:stonecutter".into(), kind: Kind::Stonecutter, result: stack(&s.result), ingredients: of(std::iter::once(&s.input).collect(), &tags(id)) });
            } else if let Some(c) = g.recipes().cooking.iter().find(|c| horizon_client::crafting::qualified(&c.id) == id) {
                recipes.push(Recipe { id: d, category: "minecraft:campfire".into(), kind: Kind::Furnace, result: stack(&c.result), ingredients: of(std::iter::once(&c.ingredient).collect(), &tags(id)) });
            }
        }
        let order = &g.items().item_tag_order;
        let tags = TAGS
            .iter()
            .map(|t| {
                let l = order.get(*t).or_else(|| order.get(format!("minecraft:{t}").as_str()));
                (*t, l.into_iter().flatten().map(|i| i.to_string()).collect())
            })
            .collect();
        Known { recipes, tags }
    }
    fn read_png(&self, file: &std::path::Path) -> Option<(usize, usize, Vec<u8>)> {
        let mut d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(file).ok()?));
        d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut r = d.read_info().ok()?;
        let mut data = vec![0; r.output_buffer_size()?];
        let i = r.next_frame(&mut data).ok()?;
        let (w, h) = (i.width as usize, i.height as usize);
        let data = match i.color_type {
            png::ColorType::Rgba => data,
            png::ColorType::GrayscaleAlpha => data.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            _ => return None,
        };
        (data.len() >= w * h * 4).then_some((w, h, data))
    }
    fn server_tick_time(&self) -> i64 {
        let host: &dyn mod_api::ServerHost = &*self.0;
        host.tick_times().first().map_or(0, |v| *v as i64)
    }
}

/// The press `key_pressed` has already handed on; the game reports it once more when it is done.
static TAKEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Before the game does something with a key in play: whether a hotkey keeps it.
pub(crate) fn key_first(game: &mut Game<'_>, key: winit::keyboard::KeyCode) -> bool {
    let Some(name) = horizon_client::keybinds::key_name(key) else { return false };
    // Only a real key: the game itself also "presses" Escape and the inventory key.
    if game.is_logical_server() || !game.physical_keys.contains(&key) || TAKEN.lock().unwrap().as_deref() == Some(name) {
        return false;
    }
    *TAKEN.lock().unwrap() = Some(name.to_string());
    mod_litematica::keys::input(&mut Here(game), mod_litematica::malilib::hotkeys::key_name(name), true)
}
pub(crate) fn key(game: &mut Game<'_>, key: &str, action: mod_api::KeyAction) {
    let taken = TAKEN.lock().unwrap().take();
    let down = match action {
        mod_api::KeyAction::Press if taken.as_deref() == Some(key) => return,
        mod_api::KeyAction::Press => true,
        mod_api::KeyAction::Release => false,
        _ => return,
    };
    mod_litematica::keys::input(&mut Here(game), mod_litematica::malilib::hotkeys::key_name(key), down);
}
pub(crate) fn button(game: &mut Game<'_>, button: i32, pressed: bool) -> bool {
    let name = match button {
        0 => "MOUSE_LEFT".to_string(),
        1 => "MOUSE_RIGHT".to_string(),
        2 => "MOUSE_MIDDLE".to_string(),
        b => format!("MOUSE_{}", b + 1),
    };
    mod_litematica::keys::input(&mut Here(game), name, pressed)
}

/// Which sides each state closes, asked once.
pub(crate) fn full_faces(game: &Game<'_>) {
    mod_litematica::native_api::FULL.get_or_init(|| {
        use horizon_world::level::data::state_flags::CAN_OCCLUDE;
        let b = game.res.behaviours();
        (0..mod_litematica::st::table().states_len() as u32)
            .map(|i| {
                let id = BlockStateId(i);
                if b.facts(id).flags & CAN_OCCLUDE == 0 {
                    return 0;
                }
                Dir::ALL.iter().filter(|d| b.is_face_sturdy(id, direction(**d))).fold(0u8, |n, d| n | 1 << *d as u8)
            })
            .collect()
    });
}
/// The integrated server is about to tick a level.
pub(crate) fn server_level(game: &mut Game<'_>, level: mod_api::LevelRef) {
    if game.is_logical_server() {
        mod_litematica::tasks::server_tick(&mut Here(game), level);
    }
}

/// The schematic world's entities and block entities, in a level of their own for as long as the
/// game's renderers look at them.
struct Actors {
    key: u64,
    world: horizon_client::world::World,
    tiles: Vec<([i32; 3], u32)>,
    mobs: horizon_client::join_seq::JoinList<horizon_client::mobs::Mob>,
    frames: horizon_client::join_seq::JoinList<horizon_client::entities::ItemFrame>,
    stands: horizon_client::join_seq::JoinList<horizon_client::entities::ArmorStand>,
    paintings: horizon_client::join_seq::JoinList<horizon_client::entities::Painting>,
    cushions: horizon_client::join_seq::JoinList<horizon_client::entities::Cushion>,
    items: horizon_client::join_seq::JoinList<horizon_client::entities::ItemEntity>,
    boats: horizon_client::join_seq::JoinList<crate::game::boats::Boat, false>,
    carts: horizon_client::join_seq::JoinList<crate::game::minecarts::Minecart, false>,
    crystals: horizon_client::join_seq::JoinList<crate::game::dragon::Crystal>,
    projectiles: horizon_client::join_seq::JoinList<horizon_client::projectiles::Projectile, false>,
    orbs: Vec<horizon_client::entities::ExperienceOrb>,
    tnts: horizon_client::join_seq::JoinList<crate::game::tnt::PrimedTnt>,
    falling: Vec<crate::game::FallingBlock>,
    tridents: horizon_client::join_seq::JoinList<crate::game::trident::ThrownTrident>,
    dragons: Vec<crate::game::native_entity_refs::dragon_parts_table::DragonSlot>,
    /// `BaseSpawner.displayEntity` of the schematic's spawners, which nothing ticks.
    spawners: crate::game::spawner::SpawnerState,
}

thread_local! {
    static ACTORS: std::cell::RefCell<Option<Box<Actors>>> = const { std::cell::RefCell::new(None) };
}

fn cast(game: &mut Game<'_>, from: &mod_litematica::actors::Actors) -> Actors {
    use horizon_client::entity_nbt as saved;
    use horizon_core::nbt::Tag;
    let mut world = horizon_client::world::World::new(game.world.air, 0);
    world.shape = game.world.shape.clone();
    let sky = game.world.shape.sky_light;
    let light = from.light.map_or(if sky { 0xF0 } else { 0 }, |l| l << 4 | l);
    let layout = game.world.chunks.values().next().map(|c| c.layout()).unwrap_or(horizon_client::chunk::ColumnLayout::VANILLA);
    let mut out = Actors {
        key: from.key,
        world,
        tiles: vec![],
        mobs: Default::default(),
        frames: Default::default(),
        stands: Default::default(),
        paintings: Default::default(),
        cushions: Default::default(),
        items: Default::default(),
        boats: Default::default(),
        carts: Default::default(),
        crystals: Default::default(),
        projectiles: Default::default(),
        orbs: vec![],
        tnts: Default::default(),
        falling: vec![],
        tridents: Default::default(),
        dragons: vec![],
        spawners: Default::default(),
    };
    let ready = |world: &mut horizon_client::world::World, x: i32, z: i32| {
        let at = (x >> 4, z >> 4);
        if !world.chunks.contains_key(&at) {
            let mut c = Chunk::with_layout(at.0, at.1, layout);
            for s in &mut c.sections {
                let mut lit = Section::clone(s);
                lit.light = horizon_client::chunk::Light::Uniform(light);
                *s = Arc::new(lit);
            }
            world.chunks.insert(at, Arc::new(c));
        }
    };
    for (p, state, data) in &from.tiles {
        ready(&mut out.world, p[0], p[2]);
        let id = BlockStateId(*state);
        if out.world.set(p[0], p[1], p[2], id).is_err() {
            continue;
        }
        out.tiles.push((*p, *state));
        let (Some(data), Some(block)) = (data, game.pack.assets.registry.state(id)) else { continue };
        let mut data = data.clone();
        for (k, v) in ["x", "y", "z"].into_iter().zip(p) {
            data.insert(k.into(), Tag::Int(*v));
        }
        if let Some((key, e)) = horizon_client::save::decode_block_entity_for_block(&Tag::Compound(data), &block.name) {
            out.world.block_entities.insert(key, e);
        }
    }
    for (n, e) in from.entities.iter().enumerate() {
        let mut tag = Tag::Compound(e.clone());
        let id = 0x7000_0000 + n as u32;
        let Some(kind) = saved::kind(&tag) else { continue };
        if let Some(at) = saved::position(&tag) {
            ready(&mut out.world, at.x.floor() as i32, at.z.floor() as i32);
        }
        match kind.as_str() {
            "minecraft:item_frame" | "minecraft:glow_item_frame" => {
                // `WorldSchematic.getMapData` knows no map: the frame shows the item instead.
                if let Tag::Compound(frame) = &mut tag
                    && let Some(Tag::Compound(item)) = frame.get(&"Item".into()).cloned().as_mut()
                    && let Some(Tag::Compound(parts)) = item.get(&"components".into()).cloned().as_mut()
                    && parts.remove(&"minecraft:map_id".into()).is_some()
                {
                    item.insert("components".into(), Tag::Compound(parts.clone()));
                    frame.insert("Item".into(), Tag::Compound(item.clone()));
                }
                if let Some(f) = saved::item_frame_from_nbt(&tag, id) {
                    out.frames.push(f);
                }
            }
            "minecraft:armor_stand" => { for e in saved::armor_stand_from_nbt(&tag, id) { out.stands.push(e); } },
            "minecraft:cushion" => { for e in saved::cushion_from_nbt(&tag, id) { out.cushions.push(e); } },
            "minecraft:item" => { for e in saved::item_entity_from_nbt(&tag, id, 0.0) { out.items.push(e); } },
            "minecraft:painting" => {
                if let Some((pos, facing, variant)) = saved::painting_from_nbt(&tag)
                    && let Some(v) = game.painting_variants.saved_or_default(variant.as_deref())
                {
                    out.paintings.push(horizon_client::entities::Painting {
                        attachment_lifetime: Default::default(),
                        join: Default::default(),
                        id,
                        pos,
                        facing,
                        variant: v.id,
                        width: v.width,
                        height: v.height,
                        check_interval: 0,
                    });
                }
            }
            "minecraft:experience_orb" => out.orbs.extend(saved::orbs_from_nbt(&tag).into_iter().take(1)),
            "minecraft:arrow" | "minecraft:spectral_arrow" => out.projectiles.extend(saved::arrow_from_nbt(&tag, None, |_| None).map(|a| a.0)),
            "minecraft:llama_spit" | "minecraft:shulker_bullet" => out.projectiles.extend(saved::spit_or_bullet_from_nbt(&tag, None, None)),
            "minecraft:tnt" => {
                if let Some(position) = saved::position(&tag) {
                    out.tnts.push(crate::game::tnt::PrimedTnt {
                        used_portal: false,
                        attachment_lifetime: Default::default(),
                        rotation: saved::loaded_rotation(&tag),
                        join: Default::default(),
                        no_gravity: true,
                        id,
                        position,
                        previous: position,
                        velocity: saved::motion(&tag),
                        fuse: horizon_client::save::number(tag.get("fuse")).map_or(80, |f| f as _),
                        on_ground: true,
                        fall_distance: 0.0,
                        stuck: Default::default(),
                        in_water: false,
                        owner: None,
                        guest: None,
                        power: saved::tnt_power(&tag),
                        block_state: tag.get("block_state").and_then(|v| saved::state_from_nbt(game.pack.assets.registry, v)),
                    });
                }
            }
            "minecraft:falling_block" => {
                if let Some((state, position, velocity, age, fall_distance)) = saved::falling_block_from_nbt(&tag)
                    && let Some(state) = saved::falling_state_from_nbt(game.pack.assets.registry, &state)
                {
                    out.falling.push(crate::game::FallingBlock {
                        attachment_lifetime: Default::default(),
                        rotation: saved::loaded_rotation(&tag),
                        join: Default::default(),
                        id,
                        state,
                        start_pos: Default::default(),
                        position,
                        previous: position,
                        velocity,
                        age,
                        no_gravity: true,
                        portal: horizon_client::nether_portal::PortalState { cooldown: 0, process: None },
                        drop_item: false,
                        fall_distance,
                        on_ground: true,
                        stuck: Default::default(),
                        damage: horizon_client::falling_block::Damage::from_nbt(&tag, false),
                        saved: None,
                    });
                }
            }
            "minecraft:trident" => {
                if let Some(n) = saved::trident_from_nbt(&tag) {
                    let mut t = crate::game::trident::ThrownTrident::from_nbt(n, &tag, game.pack.assets.registry);
                    t.id = id;
                    out.tridents.push(t);
                }
            }
            "minecraft:ender_dragon" => {
                // Turned by its flight history, which is empty until its first tick (`EnderDragonRenderer`).
                if let Tag::Compound(d) = &mut tag {
                    d.insert("Rotation".into(), Tag::List([0.0f32; 2].iter().map(|r| Tag::Float(r.to_bits())).collect()));
                }
                if let Some(mut d) = crate::game::dragon::Dragon::from_nbt(&tag, 0) {
                    d.id = id;
                    let mut slot = crate::game::native_entity_refs::dragon_parts_table::DragonSlot::default();
                    slot.replace(d);
                    out.dragons.push(slot);
                }
            }
            // Never ticked, so without a `Display.RenderState`: `DisplayRenderer` draws nothing.
            "minecraft:block_display" | "minecraft:item_display" | "minecraft:text_display" => {}
            "minecraft:end_crystal" => {
                if let Some(mut c) = crate::game::dragon::Crystal::from_nbt(&tag, 0) {
                    c.id = id;
                    out.crystals.push(c);
                }
            }
            k => {
                if let Some(kind) = crate::game::minecarts::CartKind::from_id(k) {
                    { for e in crate::game::minecarts::Minecart::from_nbt(&tag, id, kind) { out.carts.push(e); } }
                } else if let Some((wood, chest)) = crate::game::boats::any_boat_wood(k) {
                    if let Some((position, _, yaw)) = saved::boat_from_nbt(&tag) {
                        let mut b = crate::game::boats::Boat::new(id, Arc::from(wood), position, yaw);
                        b.pitch = saved::rotation(&tag)[1];
                        out.boats.push(if chest { b.with_chest() } else { b });
                    }
                } else if let Some(p) = saved::fireball_from_nbt(&tag, None).or_else(|| saved::throwable_from_nbt(&tag, None)) {
                    out.projectiles.push(p);
                } else {
                    { for e in saved::mob_from_nbt_remote(&tag, game.res.mob_types(), id, Some(&game.pack.assets.registry)) { out.mobs.push(e); } }
                }
            }
        }
    }
    // `getOrCreateDisplayEntity`.
    std::mem::swap(&mut game.world, &mut out.world);
    std::mem::swap(&mut game.spawners, &mut out.spawners);
    let keys: Vec<_> = game.world.block_entities.keys().copied().collect();
    for k in keys {
        game.update_spawner_display(k);
    }
    std::mem::swap(&mut game.spawners, &mut out.spawners);
    std::mem::swap(&mut game.world, &mut out.world);
    out
}

/// `ClientPacketListener.getCommands`: the names under the root.
pub(crate) fn commands(c: &horizon_protocol::packets::play::Commands) {
    let root = usize::try_from(c.root).ok().and_then(|r| c.nodes.get(r));
    let names = root.map(|r| r.children.iter().filter_map(|&i| c.nodes.get(i as usize)).map(|n| n.name.clone()).collect());
    *mod_litematica::tweaks::COMMANDS.lock().unwrap_or_else(|e| e.into_inner()) = names;
}

/// `renderEntities` and `renderBlockEntities`, before the game's own.
pub(crate) fn actors(game: &mut Game<'_>, camera: glam::DVec3, alpha: f64, out: &mut Vec<horizon_client_render::render_geometry::Vertex>) {
    use mod_litematica::actors as list;
    let Some(want) = list::shown().filter(|w| list::entities_on() || list::tiles_on() && !w.tiles.is_empty()) else { return };
    if want.tiles.is_empty() && want.entities.is_empty() {
        return;
    }
    ACTORS.with_borrow_mut(|held| {
        if held.as_ref().is_none_or(|h| h.key != want.key) {
            *held = Some(Box::new(cast(game, &want)));
        }
        let Some(a) = held.as_deref_mut() else { return };
        std::mem::swap(&mut game.world, &mut a.world);
        if list::entities_on() {
            stage(game, a, camera, alpha, out);
        }
        if list::tiles_on() {
            furnish(game, &a.tiles, camera, alpha, out);
            std::mem::swap(&mut game.spawners, &mut a.spawners);
            game.spawner_geometry(camera, alpha, out);
            std::mem::swap(&mut game.spawners, &mut a.spawners);
        }
        std::mem::swap(&mut game.world, &mut a.world);
        game.mark_motion(out.len(), 0);
        game.mark_entity(out.len(), "minecraft:item");
    });
}
thread_local! {
    /// The additive vertices of the schematic's dragons, for the pass that comes later in the frame.
    static EYES: std::cell::RefCell<Vec<horizon_client_render::render_geometry::Vertex>> = const { std::cell::RefCell::new(Vec::new()) };
}
pub(crate) fn dragon_eyes(additive: &mut Vec<horizon_client_render::render_geometry::Vertex>) {
    EYES.with_borrow_mut(|e| additive.append(e));
}

/// This build draws the game's own lists, so the schematic's stand in for them; each is put back at once.
fn stage(game: &mut Game<'_>, a: &mut Actors, camera: glam::DVec3, alpha: f64, out: &mut Vec<horizon_client_render::render_geometry::Vertex>) {
    macro_rules! each {
        ($list:ident, $own:ident, $name:literal, $draw:expr) => {
            if !a.$list.is_empty() {
                game.mark_entity(out.len(), $name);
                std::mem::swap(&mut game.$own, &mut a.$list);
                game.lit(out, $draw);
                std::mem::swap(&mut game.$own, &mut a.$list);
                game.mark_motion(out.len(), 0);
            }
        };
    }
    if !a.mobs.is_empty() || !a.projectiles.is_empty() {
        // Draws the spawners and the projectiles too: none of the game's own twice.
        let mut none = crate::game::spawner::SpawnerState::default();
        std::mem::swap(&mut game.spawners, &mut none);
        std::mem::swap(&mut game.mobs, &mut a.mobs);
        std::mem::swap(&mut game.creatures.projectiles, &mut a.projectiles);
        game.mob_geometry(camera, alpha, out);
        std::mem::swap(&mut game.creatures.projectiles, &mut a.projectiles);
        std::mem::swap(&mut game.mobs, &mut a.mobs);
        std::mem::swap(&mut game.spawners, &mut none);
        game.mark_motion(out.len(), 0);
    }
    each!(stands, armor_stands, "minecraft:armor_stand", |g, o| g.armor_stand_geometry(camera, alpha, o));
    each!(carts, carts, "minecraft:minecart", |g, o| g.cart_geometry(camera, alpha, o));
    if !a.crystals.is_empty() {
        // Without the eyes of ender in flight, which are the game's own.
        let own = std::mem::take(&mut game.end);
        std::mem::swap(&mut game.crystals, &mut a.crystals);
        game.end_geometry(camera, out);
        std::mem::swap(&mut game.crystals, &mut a.crystals);
        game.end = own;
    }
    each!(boats, boats, "minecraft:oak_boat", |g, o| g.boat_geometry(camera, alpha, o));
    each!(paintings, paintings, "minecraft:painting", |g, o| g.painting_geometry(camera, o));
    each!(cushions, cushions, "", |g, o| g.cushion_geometry(camera, o));
    if !a.frames.is_empty() {
        game.mark_entity(out.len(), "minecraft:item_frame");
        std::mem::swap(&mut game.item_frames, &mut a.frames);
        game.frame_geometry(camera, out);
        std::mem::swap(&mut game.item_frames, &mut a.frames);
        game.mark_motion(out.len(), 0);
    }
    if !a.tridents.is_empty() {
        game.mark_entity(out.len(), "minecraft:trident");
        std::mem::swap(&mut game.tridents, &mut a.tridents);
        game.trident_geometry(camera, alpha, out);
        std::mem::swap(&mut game.tridents, &mut a.tridents);
    }
    for d in &mut a.dragons {
        game.mark_entity(out.len(), "minecraft:ender_dragon");
        let (start, mut eyes) = (out.len(), vec![]);
        std::mem::swap(&mut game.dragon, d);
        game.dragon_geometry(camera, alpha, out, &mut eyes);
        std::mem::swap(&mut game.dragon, d);
        game.lit_entity(start..out.len());
        EYES.with_borrow_mut(|e| e.append(&mut eyes));
    }
    each!(tnts, tnts, "minecraft:tnt", |g, o| g.tnt_geometry(camera, alpha, o));
    if !a.orbs.is_empty() {
        game.mark_entity(out.len(), "minecraft:experience_orb");
        let live = a.orbs.iter().map(|o| (o, [o.position.x, o.position.y, o.position.z], alpha as f32));
        game.orb_geometry(camera, live, None, out);
    }
    for f in &a.falling {
        let tables = &game.pack.context.tables;
        let o = (f.model_origin(alpha, |state, x, z| tables.offset(state, x, z)) - camera).as_vec3();
        let (x, y, z) = (f.position.x.floor() as i32, f.position.y.floor() as i32, f.position.z.floor() as i32);
        let Some((_, tint)) = game.falling_block_face_sprite(f.state) else { continue };
        let light = game.world.light(x, y + 1, z);
        let packed = (u32::from(light >> 4) * 16) | ((u32::from(light & 15) * 16) << 8);
        let start = out.len();
        game.mark_entity(start, "minecraft:falling_block");
        game.falling_model_vertices(f.state, f.start_pos, o, packed, out);
        let tint = horizon_client::mobs::render::abgr(tint);
        for vertex in &mut out[start..] {
            vertex.color = horizon_client::hud_layout::multiply(vertex.color, tint);
        }
    }
    if !a.items.is_empty() {
        game.mark_entity(out.len(), "minecraft:item");
        std::mem::swap(&mut game.dropped, &mut a.items);
        game.dropped_item_geometry(camera, alpha, out);
        std::mem::swap(&mut game.dropped, &mut a.items);
        game.mark_motion(out.len(), 0);
    }
}

fn furnish(game: &Game<'_>, tiles: &[([i32; 3], u32)], camera: glam::DVec3, alpha: f64, out: &mut Vec<horizon_client_render::render_geometry::Vertex>) {
    use horizon_client::containers::BlockEntity;
    let anim = |p: [i32; 3]| game.block_anim(p, alpha as f32);
    let scene = horizon_client::block_entity_render::Scene {
        camera,
        spyglass_outline: game.camera_type.is_first_person() && game.scoping(),
        orientation: game.camera_orientation(),
        anim: &anim,
        texts: None,
        partial: alpha as f32,
        game_time: game.world.game_time,
        max_y: game.world.shape.max_y() - 1,
        world: &game.world,
        sprites: &game.gui.atlas.sprites,
        emissive: &game.gui.atlas.emissive,
        translucent_sprites: &game.gui.atlas.translucent,
        atlas_revision: game.gui.atlas.revision,
        nether: game.nether_lighting(),
        lid: &|_| 0.0,
        sign: &|p| match game.world.block_entities.get(&(p[0], p[1], p[2])) {
            Some(BlockEntity::Sign(sign)) => Some(sign),
            _ => None,
        },
        banner: &|p| game.banner_layers_at(p),
        skull: &|p| game.skull_skin_at(p),
        glyph: &|c| game.gui.atlas.glyph_cell(c),
        glyphs: game.gui.atlas.font.epoch(),
        font: Some(&game.gui.atlas.font),
        dynamic_visible: None,
    };
    let renderer = game.res.block_entity_render();
    for &(p, state) in tiles {
        // `BlockEntityRenderer.shouldRender`: within 64 blocks.
        let at = glam::DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
        if !renderer.renders(state) || (at + 0.5).distance_squared(camera) >= 64.0 * 64.0 {
            continue;
        }
        let base = glam::Mat4::from_translation((at - camera).as_vec3());
        renderer.render_block(&scene, p, state, base, game.world.light(p[0], p[1], p[2]), out);
    }
    game.vault_geometry(camera, alpha, out);
    game.campfire_geometry(camera, out);
    game.brushable_geometry(camera, out);
    game.shelf_geometry(camera, out);
}

/// `insertSignTextFromSchematic`: the sign in the client's level takes the schematic sign's text, which
/// its screen then starts with.
pub(crate) fn sign_text(game: &mut Game<'_>, pos: (i32, i32, i32), front: bool) {
    use horizon_client::containers::BlockEntity;
    use horizon_core::nbt::Tag;
    if game.is_logical_server() {
        return;
    }
    let p = [pos.0, pos.1, pos.2];
    let Some((state, mut data)) = mod_litematica::pm::sign(p) else { return };
    for (k, v) in ["x", "y", "z"].into_iter().zip(p) {
        data.insert(k.into(), Tag::Int(v));
    }
    let Some(block) = game.pack.assets.registry.state(BlockStateId(state)).map(|b| b.name.to_string()) else { return };
    let Some((_, BlockEntity::Sign(theirs))) = horizon_client::save::decode_block_entity_for_block(&Tag::Compound(data), &block) else { return };
    if let Some(BlockEntity::Sign(ours)) = game.world.block_entities.get_mut(&pos) {
        if front {
            ours.front = theirs.front;
        } else {
            ours.back = theirs.back;
        }
    }
}

thread_local! {
    /// The protocol x of the use packet the server is handling.
    static PACKET: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
    static PLACING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// The printer's `ClientPlayerInteractionManagerMixin`: with `disableSync` the client counts the menu's states itself.
pub(crate) fn count_states(game: &mut Game<'_>, more: Option<(i32, usize)>) {
    let before = std::mem::replace(&mut *CLICKED.lock().unwrap(), more);
    if let Some((container, count)) = before.filter(|_| mod_litematica::printer::get().is_some_and(|p| (p.counts_states)())) {
        let state = crate::game::remote::litematica_remote::menu_state(game);
        crate::game::remote::litematica_remote::set_menu_state(game, container, state.wrapping_add(count as i32) & 32767);
    }
}
/// Menu clicks sent since then: the container and how many.
static CLICKED: std::sync::Mutex<Option<(i32, usize)>> = std::sync::Mutex::new(None);
/// The server's word on the player's menus, told to the printer; true when it is to be left out.
pub(crate) fn told(game: &Game<'_>, packet: &horizon_protocol::packets::play::Clientbound) -> bool {
    use horizon_protocol::packets::play::Clientbound as C;
    use mod_litematica::printer::Told;
    let Some(m) = mod_litematica::printer::get().filter(|_| !game.is_logical_server()) else { return false };
    let open = game.remote_menu().0;
    let known = |id: i32| id == 0 || id == open;
    match packet {
        C::ContainerSetSlot(p) => {
            let own = crate::game::remote::litematica_remote::menu_state(game);
            let creative = game.screen == crate::game::Screen::Creative;
            if (m.keep_slot)(Told::Slot { known: known(p.container), state: p.state, own, creative }) {
                return true;
            }
            if p.container == 0 && (36..45).contains(&p.slot) {
                (m.slot_told)(Some(p.slot as usize - 36));
            }
        }
        C::ContainerSetContent(p) => {
            (m.keep_slot)(Told::Content { known: known(p.container), state: p.state });
            if p.container == 0 {
                (m.slot_told)(None);
            }
        }
        C::SetPlayerInventory(p) if (0..9).contains(&p.slot) => (m.slot_told)(Some(p.slot as usize)),
        C::SetHeldSlot(_) => return (m.keep_slot)(Told::Held),
        C::OpenScreen(_) => {
            (m.keep_slot)(Told::Opened);
        }
        C::ContainerClose(_) => {
            (m.keep_slot)(Told::Closed);
        }
        _ => {}
    }
    false
}
/// `startUseItem`: the block entity the click goes to.
pub(crate) fn clicked(game: &Game<'_>) {
    if let Some(m) = mod_litematica::printer::get() {
        (m.clicked)(game.pick().map(|h| h.pos).filter(|p| game.world.block_entities.contains_key(&(p[0], p[1], p[2]))));
    }
}
pub(crate) fn packet(x: Option<f64>) -> Option<f64> {
    PACKET.replace(x)
}

/// `PlacementHandler.UseContext` over the level a block goes into, which it only reads.
struct Placing<'a, 'l> {
    level: &'a crate::game::GameLevel<'l>,
    dry: &'a mut (dyn LevelAccess + 'a),
    context: &'a horizon_world::level::PlacementContext,
    x: f64,
}
impl mod_litematica::easy::Placing for Placing<'_, '_> {
    fn survives(&mut self, s: St) -> bool {
        self.level.behaviours.can_survive(&mut *self.dry, &mut Ticks::default(), self.context.pos, BlockStateId(ghost::game_id(s)))
    }
    fn replaceable(&mut self, p: P) -> bool {
        ghost::from_game(self.level.world.block(p[0], p[1], p[2]).0).replaceable()
    }
    fn pos(&self) -> P {
        [self.context.pos.x, self.context.pos.y, self.context.pos.z]
    }
    fn hit_x(&self) -> f64 {
        self.x
    }
    fn looking(&self) -> Dir {
        let yaw = self.context.yaw;
        // `Direction.fromYRot`: south, west, north, east.
        [Dir::South, Dir::West, Dir::North, Dir::East][((f64::from(yaw) / 90.0 + 0.5).floor() as i64 & 3) as usize]
    }
}
/// `MixinBlockItem_easyPlace.litematica_modifyPlacementState`.
pub(crate) fn placed_state(level: &crate::game::GameLevel<'_>, state: BlockStateId, context: &horizon_world::level::PlacementContext, answer: &mut Option<Option<BlockStateId>>) {
    use horizon_world::level::data::ItemKind;
    let own = (context.yaw, context.pitch);
    // The same click, as the game asks for a state.
    let mut again = horizon_world::level::PlaceContext {
        clicked_pos: context.hit_pos,
        face: context.face,
        hit: context.hit,
        inside: context.inside,
        yaw: context.yaw,
        pitch: context.pitch,
        sneaking: context.sneaking,
        item: context.item.clone(),
        can_use_game_master_blocks: false,
    };
    let look = || (p_shown()?)(ghost::from_game(state.0), context.replace_clicked, own);
    fn p_shown() -> Option<fn(St, bool, (f32, f32)) -> Option<(f32, f32)>> {
        mod_litematica::printer::get().filter(|_| !PLACING.get() && mod_litematica::st::ready()).map(|p| p.shown)
    }
    // The printer's `ItemPlacementContextMixin` and `ItemUsageContextMixin`: its look instead of the player's.
    // The game's own server was told that look by packet; asking here would give it the next block's.
    if level.is_client_side()
        && let Some((yaw, pitch)) = look()
    {
        (again.yaw, again.pitch) = (yaw, pitch);
        PLACING.set(true);
        let b = level.behaviours;
        let mut dry = crate::game::remote::litematica_remote::dry(level);
        *answer = Some(b.state_for_placement(&mut *dry, &mut Ticks::default(), b.block(state), &again));
        PLACING.set(false);
        return;
    }
    if PLACING.get() || !mod_litematica::easy::handles() || !mod_litematica::st::ready() {
        return;
    }
    let at = f64::from(context.pos.x);
    let mut x = PACKET.get().unwrap_or(context.hit.x);
    if x - at < 2.0 {
        x = mod_litematica::easy::sent_x([context.hit_pos.x, context.hit_pos.y, context.hit_pos.z]).unwrap_or(x);
    }
    if x - at < 2.0 {
        return;
    }
    let b = level.behaviours;
    // These two items choose between their blocks themselves.
    let Some(kind) = b.item_binding(&context.item).map(|i| i.kind) else { return };
    if matches!(kind, ItemKind::StandingAndWall | ItemKind::HangingSign) {
        return;
    }
    PLACING.set(true);
    let mut dry = crate::game::remote::litematica_remote::dry(level);
    let orig = b.state_for_placement(&mut *dry, &mut Ticks::default(), b.block(state), &again);
    if let Some(orig) = orig {
        let fits = !mod_litematica::easy::validates()
            || (kind == ItemKind::Scaffolding || b.can_survive(&mut *dry, &mut Ticks::default(), context.pos, orig)) && level.is_unobstructed(context.pos, orig);
        if fits {
            let mut place = Placing { level, dry: &mut *dry, context, x };
            *answer = Some(mod_litematica::easy::placed(ghost::from_game(orig.0), &mut place).map(|s| BlockStateId(ghost::game_id(s))));
        }
    }
    PLACING.set(false);
}

/// `WorldRendererSchematic.renderEntityDebugHitboxes`, with the sizes of the game's own boxes.
pub(crate) fn hitboxes(game: &Game<'_>, g: &mut horizon_client::gizmos::Gizmos) {
    use crate::game::{boats, minecarts};
    use horizon_client::projectiles::ProjectileKind as K;
    if !game.debug_entry("entity_hitboxes") || !mod_litematica::actors::hitboxes_on() {
        return;
    }
    let step_view = |step: [i32; 3]| {
        let [x, y, z] = step.map(f64::from);
        ((-y).asin().to_degrees() as f32, (-x.atan2(z)).to_degrees() as f32)
    };
    let mut sized = |g: &mut horizon_client::gizmos::Gizmos, p: [f64; 3], [w, h, eye]: [f32; 3], living: bool, view: (f32, f32)| {
        let half = f64::from(w) / 2.0;
        g.entity_box([p[0] - half, p[1], p[2] - half], [p[0] + half, p[1] + f64::from(h), p[2] + half], p, eye, living, view);
    };
    ACTORS.with_borrow(|held| {
        let Some(a) = held.as_deref() else { return };
        for m in a.mobs.iter().filter(|m| !m.is_invisible()) {
            let b = m.bounds_at(m.position);
            let (min, max) = (b.min_position(), b.max_position());
            g.entity_box([min.x, min.y, min.z], [max.x, max.y, max.z], [m.position.x, m.position.y, m.position.z], m.eye_height() as f32, true, (m.head_pitch, m.head_yaw));
        }
        for p in &a.projectiles {
            let [w, h, eye] = match p.kind {
                K::Arrow { .. } | K::Trident => [0.5, 0.5, 0.13],
                K::Snowball | K::Egg | K::EnderPearl | K::LlamaSpit | K::Potion { .. } | K::ExperienceBottle | K::Thrown(_) => [0.25, 0.25, 0.2125],
                K::SmallFireball | K::ShulkerBullet { .. } | K::WitherSkull { .. } => [0.3125, 0.3125, 0.265_625],
                K::WindCharge | K::BreezeWindCharge => [0.3125, 0.3125, 0.0],
                K::LargeFireball { .. } | K::DragonFireball => [1.0, 1.0, 0.85],
            };
            sized(g, [p.position.x, p.position.y, p.position.z], [w, h, eye], false, (p.pitch, p.yaw));
        }
        for s in a.stands.iter().filter(|s| !s.invisible) {
            let dims = match (s.marker, s.small) {
                (true, _) => [0.0; 3],
                (_, true) => [0.25, 0.9875, 0.9875],
                _ => [0.5, 1.975, 1.7775],
            };
            sized(g, [s.position.x, s.position.y, s.position.z], dims, true, (0.0, s.render_yaw(1.0)));
        }
        for b in &a.boats {
            let h = boats::HEIGHT as f32;
            sized(g, [b.position.x, b.position.y, b.position.z], [boats::WIDTH as f32, h, h], false, (0.0, b.yaw));
        }
        for c in &a.carts {
            let h = minecarts::HEIGHT as f32;
            sized(g, [c.position.x, c.position.y, c.position.z], [minecarts::WIDTH as f32, h, h * 0.85], false, (0.0, c.yaw));
        }
        for c in &a.crystals {
            sized(g, [c.position.x, c.position.y, c.position.z], [2.0, 2.0, 1.7], false, (0.0, 0.0));
        }
        for i in &a.items {
            sized(g, [i.position.x, i.position.y, i.position.z], [0.25, 0.25, 0.2125], false, (0.0, 0.0));
        }
        for p in &a.paintings {
            let (min, max) = p.bounds();
            g.entity_box(min, max, std::array::from_fn(|i| (min[i] + max[i]) / 2.0), 0.425, false, step_view(p.step()));
        }
        for f in a.frames.iter().filter(|f| !f.invisible) {
            let (min, max) = f.bounds();
            g.entity_box(min, max, std::array::from_fn(|i| (min[i] + max[i]) / 2.0), 0.0, false, step_view(f.step()));
        }
        for c in &a.cushions {
            let (min, max) = c.bounds();
            g.entity_box(min, max, [c.position.x, c.position.y, c.position.z], 0.2125, false, (0.0, c.yaw));
        }
    });
}

/// The answer to a tag query; an end tag is none.
pub(crate) fn query(id: i32, tag: &horizon_core::nbt::Tag) {
    let data = match tag {
        horizon_core::nbt::Tag::Compound(c) => Some(Compound::from_game(c)),
        _ => None,
    };
    mod_litematica::servux::receive(mod_litematica::servux::In::Query(id, data));
}

/// The block entity type of the game's own blocks: that of the block's name, but for the families.
fn vanilla_type(name: &str) -> String {
    let id = name.strip_prefix("minecraft:").unwrap_or(name);
    let family = |ends: &[&str]| ends.iter().any(|e| id == e.trim_start_matches('_') || id.ends_with(e));
    let kind = match id {
        _ if family(&["_hanging_sign"]) => "hanging_sign",
        _ if family(&["_sign"]) => "sign",
        _ if family(&["_banner"]) => "banner",
        _ if family(&["_shulker_box"]) => "shulker_box",
        _ if family(&["_skull", "_head"]) && id != "piston_head" => "skull",
        _ if family(&["_command_block"]) => "command_block",
        _ if id.ends_with("copper_chest") => "copper_chest",
        _ if id.ends_with("copper_golem_statue") => "copper_golem_statue",
        _ if family(&["_shelf"]) && !id.ends_with("bookshelf") => "shelf",
        _ if family(&["_campfire"]) => "campfire",
        "bee_nest" => "beehive",
        "moving_piston" => "piston",
        "spawner" => "mob_spawner",
        "suspicious_sand" | "suspicious_gravel" => "brushable_block",
        _ if family(&["_bed"]) => "bed",
        _ => id,
    };
    format!("minecraft:{kind}")
}
