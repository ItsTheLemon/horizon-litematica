//! `ChunkRendererSchematicVbo` and `WorldRendererSchematic`: which schematic blocks and overlays a
//! chunk shows, the threads that build them, and what the game's renderer draws from it.
//! `src/mixin/native.rs` meshes the blocks with the game's own mesher, `src/mixin/draw.rs` draws.
use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, RwLock};

use crate::cfg::Get;
use crate::options::{colors as co, generic as g, hotkeys as hk, visuals as v};
use crate::pos::{Axis, Bb, C, Dir, LayerRange, P};
use crate::st::{AIR, St};
use crate::world::SChunk;

/// A model face: the side it is culled by, and its corners in the block.
pub struct Face {
    pub side: Option<Dir>,
    pub at: [[f32; 3]; 4],
}

/// What only the game knows, asked from a worker thread.
pub trait Facts {
    /// `getModelParts`, all faces, without the block's random offset.
    fn faces(&mut self, state: u32, at: P) -> Vec<Face>;
    /// `Block.shouldRenderFace`.
    fn shows(&mut self, state: u32, neighbor: u32, side: Dir) -> bool;
    /// The client world's block, by the game's number.
    fn client(&self, p: P) -> u32;
}

/// The game's state numbers by mine, and back.
static IDS: OnceLock<(Vec<u32>, Vec<St>)> = OnceLock::new();
/// By my number: `getRenderShape() == MODEL`, `canOcclude()`.
static SHAPE: OnceLock<Vec<(bool, bool)>> = OnceLock::new();
/// `Block.isFaceFull(collision shape, side)` as a bit per side, by my number.
static FULL: OnceLock<Vec<u8>> = OnceLock::new();

pub fn need_ids() -> bool {
    IDS.get().is_none() && crate::st::ready()
}
/// `of[i]`: the state the game calls `i`.
pub fn set_ids(of: Vec<St>, shape: Vec<(bool, bool)>) {
    let n = crate::st::table().blocks.last().map_or(0, |b| b.first + b.count) as usize;
    let mut back = vec![0; n];
    let mut shapes = vec![(false, false); n];
    for (i, s) in of.iter().enumerate() {
        back[s.0 as usize] = i as u32;
        shapes[s.0 as usize] = shape[i];
    }
    let _ = SHAPE.set(shapes);
    let _ = IDS.set((back, of));
}
pub fn game_id(s: St) -> u32 {
    IDS.get().map_or(0, |i| i.0[s.0 as usize])
}
fn shape(s: St) -> (bool, bool) {
    SHAPE.get().map_or((false, false), |t| t[s.0 as usize])
}
pub fn from_game(id: u32) -> St {
    IDS.get().and_then(|i| i.1.get(id as usize).copied()).unwrap_or(AIR)
}

/// Collision faces, read once a setting asks for them.
pub fn init_full() {
    use crate::compat::StateCollision;
    if FULL.get().is_some() || !v::OVERLAY_REDUCED_INNER_SIDES.on() || !v::SCHEMATIC_OVERLAY_MODEL_SIDES.on() {
        return;
    }
    let Some(api) = crate::compat::engine() else { return };
    let n = IDS.get().map_or(0, |i| i.0.len());
    let full = (0..n as u32)
        .map(|i| {
            let boxes = match api.collision(St(i).game()) {
                StateCollision::Fixed(b) | StateCollision::Contextual(b) => b,
                StateCollision::Positional => vec![],
            };
            Dir::ALL.iter().enumerate().fold(0, |m, (k, d)| m | u8::from(face_full(&boxes, *d)) << k)
        })
        .collect();
    let _ = FULL.set(full);
}

/// Whether the boxes touching a side cover all of it.
fn face_full(boxes: &[[f64; 6]], d: Dir) -> bool {
    let a = d.axis() as usize;
    let (u, w) = ((a + 1) % 3, (a + 2) % 3);
    let on: Vec<_> = boxes.iter().filter(|b| if d.positive() { b[a + 3] >= 1.0 - 1e-7 } else { b[a] <= 1e-7 }).collect();
    if on.is_empty() {
        return false;
    }
    let cuts = |k: usize| {
        let mut c: Vec<f64> = on.iter().flat_map(|b| [b[k], b[k + 3]]).chain([0.0, 1.0]).filter(|x| (0.0..=1.0).contains(x)).collect();
        c.sort_by(f64::total_cmp);
        c
    };
    let (cu, cw) = (cuts(u), cuts(w));
    cu.windows(2).filter(|x| x[1] - x[0] > 1e-7).all(|x| {
        cw.windows(2).filter(|y| y[1] - y[0] > 1e-7).all(|y| {
            let (p, q) = ((x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0);
            on.iter().any(|b| b[u] <= p && p <= b[u + 3] && b[w] <= q && q <= b[w + 3])
        })
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overlay {
    None,
    Missing,
    Extra,
    WrongState,
    WrongBlock,
    DiffBlock,
}

/// `IgnoreBlockRegistry`: `ignorableExistingBlocks` while `ignoreExistingBlocks` is on.
static IGNORED: LazyLock<RwLock<(Vec<String>, Ignored)>> = LazyLock::new(Default::default);
#[derive(Clone, Default)]
pub struct Ignored(HashSet<u32>);
impl Ignored {
    pub fn read() -> Self {
        IGNORED.read().unwrap_or_else(|e| e.into_inner()).1.clone()
    }
    /// The list again when the settings changed; a tag needs the game.
    pub fn update(host: &dyn mod_api::ClientHost) {
        let list = if v::IGNORE_EXISTING_BLOCKS.on() && crate::st::ready() { v::IGNORABLE_EXISTING_BLOCKS.strings() } else { vec![] };
        let mut now = IGNORED.write().unwrap_or_else(|e| e.into_inner());
        if now.0 != list {
            let names = list.iter().flat_map(|n| crate::blocks::names(host, n.trim()));
            let set = names.filter_map(crate::st::block).map(St::block_index).collect();
            *now = (list, Self(set));
        }
    }
    pub fn has(&self, s: St) -> bool {
        self.0.contains(&s.block_index())
    }
}

/// The settings a chunk is built with, read once per chunk.
#[derive(Clone)]
pub struct Look {
    pub colliding: bool,
    pub fluids: bool,
    pub overlay: bool,
    pub translucent: bool,
    pub inner_sides: bool,
    pub fake_light: Option<u8>,
    culling: bool,
    sides: bool,
    outlines: bool,
    reduced: bool,
    model_sides: bool,
    model_outline: bool,
    through: bool,
    width: f32,
    ignore_fluids: bool,
    ignore_crops: bool,
    different: bool,
    ignored: Ignored,
    colors: [Option<u32>; 6],
}

pub fn through() -> bool {
    v::SCHEMATIC_OVERLAY_RENDER_THROUGH.on() || hk::RENDER_OVERLAY_THROUGH_BLOCKS.held()
}

impl Look {
    pub fn read() -> Self {
        let through = through();
        let c = |on: &crate::malilib::options::Opt, c: &crate::malilib::options::Opt| on.on().then(|| c.argb());
        Self {
            colliding: v::RENDER_COLLIDING_SCHEMATIC_BLOCKS.on(),
            fluids: v::ENABLE_SCHEMATIC_FLUIDS.on(),
            overlay: v::ENABLE_SCHEMATIC_OVERLAY.on(),
            translucent: v::RENDER_BLOCKS_AS_TRANSLUCENT.on(),
            inner_sides: v::RENDER_TRANSLUCENT_INNER_SIDES.on(),
            fake_light: v::ENABLE_SCHEMATIC_FAKE_LIGHTING.on().then(|| v::RENDER_FAKE_LIGHTING_LEVEL.i().clamp(0, 15) as u8),
            culling: v::ENABLE_SCHEMATIC_OVERLAY_CULLING.on(),
            sides: v::SCHEMATIC_OVERLAY_ENABLE_SIDES.on(),
            outlines: v::SCHEMATIC_OVERLAY_ENABLE_OUTLINES.on(),
            reduced: v::OVERLAY_REDUCED_INNER_SIDES.on(),
            model_sides: v::SCHEMATIC_OVERLAY_MODEL_SIDES.on(),
            model_outline: v::SCHEMATIC_OVERLAY_MODEL_OUTLINE.on(),
            through,
            width: if through { v::SCHEMATIC_OVERLAY_OUTLINE_WIDTH_THROUGH.d() } else { v::SCHEMATIC_OVERLAY_OUTLINE_WIDTH.d() } as f32,
            ignore_fluids: v::IGNORE_EXISTING_FLUIDS.on(),
            ignore_crops: v::IGNORE_CROP_AGE.on(),
            different: g::ENABLE_DIFFERENT_BLOCKS.on(),
            ignored: Ignored::read(),
            colors: [
                None,
                c(&v::SCHEMATIC_OVERLAY_TYPE_MISSING, &co::SCHEMATIC_OVERLAY_COLOR_MISSING),
                c(&v::SCHEMATIC_OVERLAY_TYPE_EXTRA, &co::SCHEMATIC_OVERLAY_COLOR_EXTRA),
                c(&v::SCHEMATIC_OVERLAY_TYPE_WRONG_STATE, &co::SCHEMATIC_OVERLAY_COLOR_WRONG_STATE),
                c(&v::SCHEMATIC_OVERLAY_TYPE_WRONG_BLOCK, &co::SCHEMATIC_OVERLAY_COLOR_WRONG_BLOCK),
                c(&v::SCHEMATIC_OVERLAY_TYPE_DIFF_BLOCK, &co::SCHEMATIC_OVERLAY_COLOR_DIFF_BLOCK),
            ],
        }
    }

    /// `getOverlayType`.
    pub fn kind(&self, schematic: St, client: St) -> Overlay {
        if schematic == client {
            return Overlay::None;
        }
        let air = client.is_air();
        let fluid = self.ignore_fluids && client.is_liquid_block();
        if schematic.is_air() {
            return if air || fluid || self.ignored.has(client) { Overlay::None } else { Overlay::Extra };
        }
        if air || fluid {
            return Overlay::Missing;
        }
        if !schematic.same_block(client) {
            if self.different && crate::blocks::same_group(schematic, client) {
                return if crate::blocks::same_props(schematic, client) { Overlay::DiffBlock } else { Overlay::WrongState };
            }
            return Overlay::WrongBlock;
        }
        if self.ignore_crops && crate::blocks::equal_ignoring_age(schematic, client) {
            return Overlay::None;
        }
        Overlay::WrongState
    }
}

/// One chunk to build: the schematic's chunks around it, `around[dz][dx]`.
pub struct Input {
    pub at: C,
    pub min_y: i32,
    pub around: [[Option<Arc<SChunk>>; 3]; 3],
    pub boxes: Vec<Bb>,
    pub range: LayerRange,
    pub look: Look,
}

impl Input {
    pub fn schematic(&self, p: P) -> St {
        let (x, z) = ((p[0] >> 4) - self.at.0 + 1, (p[2] >> 4) - self.at.1 + 1);
        if !(0..3).contains(&x) || !(0..3).contains(&z) {
            return AIR;
        }
        self.around[z as usize][x as usize].as_ref().map_or(AIR, |c| c.get(p))
    }
}

/// The blocks to draw, a bit per cell (`y << 8 | z << 4 | x`), by section.
pub type Cells = HashMap<usize, Box<[u64; 64]>>;

#[derive(Default)]
pub struct Built {
    pub at: C,
    pub min_y: i32,
    pub version: u64,
    /// The game's 24-byte terrain vertices, four a quad, from the column's lowest corner.
    pub solid: Vec<u8>,
    pub translucent: Vec<u8>,
    /// The game's `TerrainSource` of each quad: which block a shader pack is told it is of.
    pub solid_sources: Vec<[u32; 2]>,
    pub translucent_sources: Vec<[u32; 2]>,
    /// Middle of each translucent quad, for sorting.
    pub middles: Vec<[f32; 3]>,
    /// Position and ARGB.
    pub quads: Vec<[f32; 4]>,
    /// From, to, ARGB, width.
    pub lines: Vec<[f32; 8]>,
    /// Blocks with a block entity that are drawn.
    pub tiles: Vec<P>,
}

impl Built {
    pub fn is_empty(&self) -> bool {
        self.solid.is_empty() && self.translucent.is_empty() && self.quads.is_empty() && self.lines.is_empty()
    }
}

const CORNERS: [[[u8; 3]; 4]; 6] = [
    [[1, 0, 1], [0, 0, 1], [0, 0, 0], [1, 0, 0]],
    [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]],
    [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]],
    [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
    [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
    [[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]],
];

pub fn side_index(d: Dir) -> usize {
    Dir::ALL.iter().position(|x| *x == d).unwrap()
}

/// `drawBoxAllEdgesBatchedFakeLines`.
pub fn box_lines(lo: [f32; 3], hi: [f32; 3], argb: u32, width: f32, out: &mut Vec<[f32; 8]>) {
    for a in 0..3 {
        let (u, w) = ((a + 1) % 3, (a + 2) % 3);
        for k in 0..4 {
            let mut p = lo;
            if k & 1 != 0 {
                p[u] = hi[u];
            }
            if k & 2 != 0 {
                p[w] = hi[w];
            }
            let mut q = p;
            q[a] = hi[a];
            out.push(line(p, q, argb, width));
        }
    }
}
pub fn line(p: [f32; 3], q: [f32; 3], argb: u32, width: f32) -> [f32; 8] {
    [p[0], p[1], p[2], q[0], q[1], q[2], f32::from_bits(argb), width]
}
/// `drawBlockBoxSideBatchedQuads`, for any box.
pub fn box_side(lo: [f32; 3], hi: [f32; 3], side: usize, argb: u32, out: &mut Vec<[f32; 4]>) {
    for c in CORNERS[side] {
        let at = |i: usize| if c[i] == 1 { hi[i] } else { lo[i] };
        out.push([at(0), at(1), at(2), f32::from_bits(argb)]);
    }
}

/// The four cells around an edge of a block: itself, two sides and the diagonal
/// (`EDGE_NEIGHBOR_OFFSETS`).
pub fn edge(axis: Axis, corner: usize) -> [P; 4] {
    let (u, w) = match axis {
        Axis::X => (1, 2),
        Axis::Y => (0, 2),
        Axis::Z => (0, 1),
    };
    let (su, sw) = (if corner & 1 == 0 { -1 } else { 1 }, if corner & 2 == 0 { -1 } else { 1 });
    let mut o = [[0; 3]; 4];
    o[1][u] = su;
    o[2][w] = sw;
    o[3][u] = su;
    o[3][w] = sw;
    o
}

/// `drawBlockBoxEdgeBatchedFakeLines`: the edge starts at the corner's own offset, as in the Java.
fn edge_line(at: [f32; 3], axis: Axis, corner: usize, argb: u32, width: f32) -> [f32; 8] {
    let o = edge(axis, corner)[corner];
    let p: [f32; 3] = std::array::from_fn(|i| at[i] + o[i] as f32);
    let mut q = p;
    q[axis as usize] += 1.0;
    line(p, q, argb, width)
}

/// The blocks to draw and the overlay (`renderBlocksAndOverlay` for every block of the boxes).
pub fn plan(i: &Input, f: &mut dyn Facts, out: &mut Built) -> Cells {
    let mut cells = Cells::new();
    out.at = i.at;
    out.min_y = i.min_y;
    for b in &i.boxes {
        let Some(b) = i.range.clamp(b) else { continue };
        for p in b.iter() {
            let (schematic, client) = (i.schematic(p), from_game(f.client(p)));
            let air = client.is_air();
            if air && schematic.is_air() || crate::printer::get().is_some_and(|m| (m.hidden)(schematic)) {
                continue;
            }
            let mut missing = false;
            if air || (schematic != client && i.look.colliding) {
                let y = p[1] - i.min_y;
                let n = ((y & 15) << 8 | (p[2] & 15) << 4 | (p[0] & 15)) as usize;
                if y >= 0 && !schematic.is_air() {
                    cells.entry((y >> 4) as usize).or_insert_with(|| Box::new([0; 64]))[n >> 6] |= 1 << (n & 63);
                }
                if schematic.has_block_entity() {
                    out.tiles.push(p);
                }
                missing = air && shape(schematic).0;
            }
            if i.look.overlay {
                let kind = i.look.kind(schematic, client);
                if let Some(argb) = i.look.colors[kind as usize]
                    && !culled(i, f, p, schematic, air)
                {
                    overlay(i, f, kind, p, schematic, missing, argb, out);
                }
            }
        }
    }
    cells
}

/// `shouldCullOverlayPos`.
fn culled(i: &Input, f: &mut dyn Facts, p: P, schematic: St, air: bool) -> bool {
    if schematic.has_fluid() && !i.look.fluids {
        return true;
    }
    if i.look.translucent && i.look.inner_sides {
        return false;
    }
    i.look.culling
        && air
        && Dir::ALL.iter().all(|&d| {
            let n = i.schematic(crate::pos::add(p, d.vec()));
            !i.range.at_edge(p, d) && !f.shows(game_id(schematic), game_id(n), d)
        })
}

#[allow(clippy::too_many_arguments)]
fn overlay(i: &Input, f: &mut dyn Facts, kind: Overlay, p: P, schematic: St, missing: bool, argb: u32, out: &mut Built) {
    let l = &i.look;
    let at = [(p[0] & 15) as f32, (p[1] - i.min_y) as f32, (p[2] & 15) as f32];
    let hi = at.map(|x| x + 1.0);
    let near = |f: &dyn Facts, d: P| {
        let q = crate::pos::add(p, d);
        l.kind(i.schematic(q), from_game(f.client(q)))
    };
    let mut faces: Option<Vec<Face>> = None;
    let model = |f: &mut dyn Facts| -> Vec<Face> { f.faces(game_id(schematic), p) };
    let face_quad = |face: &Face, out: &mut Built| {
        for c in &face.at {
            out.quads.push([at[0] + c[0], at[1] + c[1], at[2] + c[2], f32::from_bits(argb)]);
        }
    };
    if l.sides {
        let mut default = false;
        if l.reduced {
            let m = faces.get_or_insert_with(|| model(f));
            if m.is_empty() {
                default = true;
            } else {
                for (k, &d) in Dir::ALL.iter().enumerate() {
                    let above = kind as u8 > near(f, d.vec()) as u8;
                    if missing && l.model_sides {
                        let full = FULL.get().is_some_and(|t| t[schematic.0 as usize] >> k & 1 == 1);
                        if above || !full {
                            m.iter().filter(|x| x.side == Some(d)).for_each(|x| face_quad(x, out));
                        } else {
                            default = true;
                        }
                    } else if above {
                        box_side(at, hi, k, argb, &mut out.quads);
                    } else {
                        default = true;
                    }
                }
            }
        } else if missing && l.model_sides {
            let m = faces.get_or_insert_with(|| model(f));
            default = m.is_empty();
            m.iter().for_each(|x| face_quad(x, out));
        } else {
            default = true;
        }
        if default {
            (0..6).for_each(|k| box_side(at, hi, k, argb, &mut out.quads));
        }
    }
    if l.outlines {
        let argb = argb | 0xFF00_0000;
        let mut default = false;
        if missing && l.model_outline {
            if l.reduced && shape(schematic).1 {
                default = true;
            } else {
                let m = faces.get_or_insert_with(|| model(f));
                default = m.is_empty();
                for x in m.iter() {
                    let c = x.at.map(|c| [at[0] + c[0], at[1] + c[1], at[2] + c[2]]);
                    for k in 0..4 {
                        let (a, b) = (c[k], c[(k + 1) & 3]);
                        if (0..3).map(|i| (b[i] - a[i]).powi(2)).sum::<f32>() >= 1.0e-8 {
                            out.lines.push(line(a, b, argb, l.width));
                        }
                    }
                }
            }
        } else if l.reduced {
            reduced(p, kind, &|d| near(f, d), |axis, corner| out.lines.push(edge_line(at, axis, corner, argb, l.width)));
        } else {
            default = true;
        }
        if default {
            box_lines(at, hi, argb, l.width, &mut out.lines);
        }
    }
}

/// `renderOverlayReducedEdges`: of the cells of the highest priority around an edge, the lowest one
/// draws it.
fn reduced(p: P, own: Overlay, near: &dyn Fn(P) -> Overlay, mut draw: impl FnMut(Axis, usize)) {
    for axis in [Axis::X, Axis::Y, Axis::Z] {
        for corner in 0..4 {
            let mut top: Vec<(Overlay, P)> = Vec::with_capacity(4);
            let mut current = false;
            for (n, o) in edge(axis, corner).into_iter().enumerate() {
                let kind = if n == 0 { own } else { near(o) };
                if kind == Overlay::None {
                    continue;
                }
                match top.last() {
                    Some(t) if (kind as u8) < t.0 as u8 => continue,
                    Some(t) if kind as u8 > t.0 as u8 => top.clear(),
                    _ => {}
                }
                top.push((kind, crate::pos::add(p, o)));
                current |= n == 0;
            }
            if !top.is_empty() && current {
                let mut low = p;
                for (_, q) in &top {
                    if (0..3).all(|i| q[i] <= low[i]) {
                        low = *q;
                    }
                }
                if low == p {
                    draw(axis, corner);
                }
            }
        }
    }
}

// ---- the threads

type Work = Box<dyn FnOnce() -> Built + Send>;
type Pool = (Sender<Work>, Receiver<Built>);

/// `ChunkRenderDispatcherLitematica`: which chunks are drawn and which wait to be built.
#[derive(Default)]
pub struct Ghosts {
    pool: Option<Pool>,
    pub dirty: HashSet<C>,
    running: HashMap<C, u64>,
    turn: u64,
    most: usize,
}

impl Ghosts {
    pub fn running(&self) -> usize {
        self.running.len()
    }
    /// `freeBufferPacks`: as many as were ever used at once, less those in use.
    pub fn idle(&self) -> usize {
        let threads = v::RENDER_SCHEMATIC_MAX_THREADS.i().max(1) as usize;
        self.most.min(threads).saturating_sub(self.running.len())
    }
    /// The number a build has to carry to be taken.
    pub fn start(&mut self, at: C, work: impl FnOnce() -> Built + Send + 'static) {
        self.turn += 1;
        let turn = self.turn;
        self.running.insert(at, turn);
        self.most = self.most.max(self.running.len());
        let pool = self.pool.get_or_insert_with(|| {
            let (tx, jobs) = channel::<Work>();
            let (done, rx) = channel();
            let jobs = Arc::new(Mutex::new(jobs));
            for n in 0..v::RENDER_SCHEMATIC_MAX_THREADS.i().max(1) {
                let (jobs, done) = (jobs.clone(), done.clone());
                let _ = std::thread::Builder::new().name(format!("Litematica Render Worker {n}")).spawn(move || {
                    loop {
                        let job = jobs.lock().unwrap_or_else(|e| e.into_inner()).recv();
                        let Ok(job) = job else { return };
                        if done.send(job()).is_err() {
                            return;
                        }
                    }
                });
            }
            (tx, rx)
        });
        let _ = pool.0.send(Box::new(move || {
            let mut b = work();
            b.version = turn;
            b.at = at;
            b
        }));
    }
    pub fn poll(&mut self) {
        let Some((_, rx)) = &self.pool else { return };
        let mut s = SCENE.write().unwrap_or_else(|e| e.into_inner());
        while let Ok(b) = rx.try_recv() {
            if self.running.get(&b.at) == Some(&b.version) {
                self.running.remove(&b.at);
                s.chunks.insert(b.at, Arc::new(b));
            }
        }
    }
    pub fn forget(&mut self, at: C) {
        self.running.remove(&at);
        self.dirty.remove(&at);
        SCENE.write().unwrap_or_else(|e| e.into_inner()).chunks.remove(&at);
    }
    pub fn clear(&mut self) {
        self.running.clear();
        self.dirty.clear();
        SCENE.write().unwrap_or_else(|e| e.into_inner()).chunks.clear();
    }
}

// ---- what is drawn

/// Read by the renderer each frame.
#[derive(Default)]
pub struct Scene {
    pub chunks: HashMap<C, Arc<Built>>,
    pub camera: [f64; 3],
    pub blocks: bool,
    pub overlay: bool,
    pub through: bool,
    /// Every block in the translucent layer, with this alpha.
    pub translucent: bool,
    pub alpha: f32,
    pub sort: bool,
    /// `renderCollidingSchematicBlocks`: blocks a little nearer.
    pub offset: bool,
    /// In chunks around the camera.
    pub radius: i32,
}
pub static SCENE: LazyLock<RwLock<Scene>> = LazyLock::new(Default::default);

/// The renderer's own buffers and pipelines (types only it can name).
pub static GPU: Mutex<Option<Box<dyn Any + Send>>> = Mutex::new(None);

/// Once a frame, before it is drawn (`updateConfigState`). Whether there is something to draw.
pub fn frame(camera: [f64; 3], view_distance: i32) -> bool {
    let mut s = SCENE.write().unwrap_or_else(|e| e.into_inner());
    if s.chunks.is_empty() {
        return false;
    }
    let ghosts = v::ENABLE_RENDERING.on() && v::ENABLE_SCHEMATIC_RENDERING.on() != hk::INVERT_GHOST_BLOCK_RENDER_STATE.held();
    s.camera = camera;
    s.blocks = ghosts && v::ENABLE_SCHEMATIC_BLOCKS.on();
    s.overlay = ghosts && v::ENABLE_SCHEMATIC_OVERLAY.on() != hk::INVERT_OVERLAY_RENDER_STATE.held();
    s.through = through();
    s.translucent = v::RENDER_BLOCKS_AS_TRANSLUCENT.on();
    s.alpha = if s.translucent { v::GHOST_BLOCK_ALPHA.d() as f32 } else { 1.0 };
    s.offset = v::RENDER_COLLIDING_SCHEMATIC_BLOCKS.on();
    s.sort = v::RENDER_ENABLE_TRANSLUCENT_RESORTING.on();
    s.radius = if g::LOAD_ENTIRE_SCHEMATICS.on() { 256 } else { view_distance + 2 };
    s.blocks || s.overlay
}

impl Scene {
    /// The chunks in range, nearest first.
    pub fn near(&self) -> Vec<&Arc<Built>> {
        let c = [self.camera[0], self.camera[2]];
        let (cx, cz) = ((c[0] / 16.0).floor() as i32, (c[1] / 16.0).floor() as i32);
        let mut l: Vec<_> = self.chunks.values().filter(|b| !b.is_empty() && (b.at.0 - cx).abs() <= self.radius && (b.at.1 - cz).abs() <= self.radius).collect();
        l.sort_by_key(|b| {
            let (x, z) = (f64::from(b.at.0 * 16 + 8) - c[0], f64::from(b.at.1 * 16 + 8) - c[1]);
            (x * x + z * z) as i64
        });
        l
    }
    /// The chunk's lowest corner from the camera.
    pub fn origin(&self, b: &Built) -> [f32; 3] {
        [f64::from(b.at.0 * 16) - self.camera[0], f64::from(b.min_y) - self.camera[1], f64::from(b.at.1 * 16) - self.camera[2]].map(|x| x as f32)
    }
}

/// Quad indices with the farthest quad first (`VertexSorting.byDistance`).
pub fn sorted(b: &Built, origin: [f32; 3]) -> Vec<u32> {
    let mut order: Vec<(f32, u32)> = b.middles.iter().enumerate().map(|(n, m)| ((0..3).map(|i| (m[i] + origin[i]).powi(2)).sum(), n as u32)).collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    order.iter().flat_map(|&(_, n)| [0, 1, 2, 0, 2, 3].map(|k| n * 4 + k)).collect()
}

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn begin(on: bool) {
    crate::actors::frame();
    ACTIVE.store(on, Relaxed);
}
/// Whether this frame draws ghosts.
pub fn active() -> bool {
    ACTIVE.load(Relaxed)
}

/// How far the frame's block outline is (`mixin/outline_drawn.rs`): 0 none of ours, 1 the game wants
/// one, 2 it wants none, 3 made up for the ghosts, 4 asking the game, 5 the game's own.
pub static STEP: AtomicU8 = AtomicU8::new(0);
/// `outline_pick.rs` gave the frame its block, and the frame is about to ask whether the player may build there.
pub static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the game's own outline is to be drawn.
pub fn own_outline() -> bool {
    matches!(STEP.load(Relaxed), 0 | 5)
}
