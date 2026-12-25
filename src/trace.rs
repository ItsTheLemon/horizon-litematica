//! `RayTraceUtils`: what the player looks at in the world, the schematics, the selection boxes and
//! the placements.
use crate::compat::HostExt;
use mod_api::{ClientHost, EntityRef, LevelRef};

use crate::app::App;
use crate::cfg::Get;
use crate::options::{hotkeys as hk, visuals as v};
use crate::placement::Req;
use crate::pos::{self, Corner, Dir, LayerRange, P};
use crate::st::St;

pub type V = [f64; 3];

fn dist_sq(a: V, b: V) -> f64 {
    (0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum()
}
fn dist(a: V, b: V) -> f64 {
    dist_sq(a, b).sqrt()
}
fn floor(v: V) -> P {
    v.map(|c| c.floor() as i32)
}

/// The camera entity's look.
#[derive(Clone, Copy)]
pub struct View {
    pub entity: EntityRef,
    pub level: LevelRef,
    pub eye: V,
    pub dir: V,
    pub at: V,
    pub yaw: f32,
    pub pitch: f32,
    pub sneaking: bool,
}

impl View {
    pub fn of(host: &dyn ClientHost) -> Option<View> {
        let entity = host.camera_entity()?;
        let r = entity.rotation(host)?;
        Some(View {
            entity,
            level: host.client_level()?,
            eye: entity.eye_position(host)?,
            dir: entity.view_vector(host)?,
            at: entity.position(host)?,
            yaw: r[0],
            pitch: r[1],
            sneaking: entity.is_shift_key_down(host).unwrap_or(false),
        })
    }
    pub fn end(&self, range: f64) -> V {
        std::array::from_fn(|i| self.eye[i] + self.dir[i] * range)
    }
    /// `EntityUtils.getClosestLookingDirection`.
    pub fn looking(&self) -> Dir {
        if self.pitch > 60.0 {
            Dir::Down
        } else if -self.pitch > 60.0 {
            Dir::Up
        } else {
            self.horizontal()
        }
    }
    /// `EntityUtils.getHorizontalLookingDirection`.
    pub fn horizontal(&self) -> Dir {
        Dir::from_yaw(self.yaw)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub at: V,
    pub pos: P,
    pub side: Dir,
    pub inside: bool,
}

/// `AABB.clip` over boxes in block space.
pub fn clip_boxes(boxes: &[[f64; 6]], start: V, end: V, pos: P) -> Option<Hit> {
    let d: V = std::array::from_fn(|i| end[i] - start[i]);
    let (mut t, mut side) = (1.0f64, None);
    for b in boxes {
        for a in 0..3 {
            if d[a].abs() <= 1.0e-7 {
                continue;
            }
            let forward = d[a] > 0.0;
            let plane = f64::from(pos[a]) + if forward { b[a] } else { b[a + 3] };
            let k = (plane - start[a]) / d[a];
            let (u, w) = ((a + 1) % 3, (a + 2) % 3);
            let on = |i: usize| {
                let c = start[i] + k * d[i];
                f64::from(pos[i]) + b[i] - 1.0e-7 < c && c < f64::from(pos[i]) + b[i + 3] + 1.0e-7
            };
            if 0.0 < k && k < t && on(u) && on(w) {
                t = k;
                side = Some(match (a, forward) {
                    (0, true) => Dir::West,
                    (0, false) => Dir::East,
                    (1, true) => Dir::Down,
                    (1, false) => Dir::Up,
                    (_, true) => Dir::North,
                    (_, false) => Dir::South,
                });
            }
        }
    }
    Some(Hit { at: std::array::from_fn(|i| start[i] + t * d[i]), pos, side: side?, inside: false })
}

/// `VoxelShape.clip`.
pub fn clip_shape(boxes: &[[f64; 6]], start: V, end: V, pos: P) -> Option<Hit> {
    let d: V = std::array::from_fn(|i| end[i] - start[i]);
    if boxes.is_empty() || dist_sq(start, end) < 1.0e-7 {
        return None;
    }
    let near: V = std::array::from_fn(|i| start[i] + d[i] * 0.001);
    let inside = |b: &[f64; 6]| (0..3).all(|i| (b[i]..b[i + 3]).contains(&(near[i] - f64::from(pos[i]))));
    if boxes.iter().any(inside) {
        let mut best = (f64::MIN, Dir::North);
        for s in Dir::ALL {
            let n = s.vec();
            let dot: f64 = (0..3).map(|i| f64::from(n[i]) * d[i]).sum();
            if dot > best.0 {
                best = (dot, s);
            }
        }
        return Some(Hit { at: near, pos, side: best.1.opposite(), inside: true });
    }
    clip_boxes(boxes, start, end, pos)
}

const FULL: [f64; 6] = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

/// A world's states, for the traces.
pub type States<'a> = &'a dyn Fn(P) -> St;

struct Walk<'a> {
    host: &'a dyn ClientHost,
    states: States<'a>,
    start: V,
    end: V,
    fluids: bool,
    layers: Option<&'a LayerRange>,
    last: P,
    p: P,
    c: V,
    side: Dir,
    trace: Option<Hit>,
}

impl Walk<'_> {
    /// The shape hit at the current block; `Err` where it has nothing to hit.
    fn here(&self) -> Result<Option<Hit>, ()> {
        let s = (self.states)(self.p);
        let shape = if s.is_air() { vec![] } else { self.host.state_outline(s.game()).unwrap_or_default() };
        let fluid = self.fluids && s.has_fluid();
        if shape.is_empty() && !fluid {
            return Err(());
        }
        let mut hit = clip_shape(&shape, self.start, self.end, self.p);
        if hit.is_none() && fluid {
            let above = (self.states)(pos::step(self.p, Dir::Up, 1));
            let same = (s.is_water() && above.is_water()) || (s.is_lava() && above.is_lava());
            let top = if same { 1.0 } else { f64::from(s.fluid_amount()) / 9.0 };
            hit = clip_shape(&[[0.0, 0.0, 0.0, 1.0, top, 1.0]], self.start, self.end, self.p);
        }
        Ok(hit)
    }
    fn in_range(&self) -> bool {
        self.layers.is_none_or(|l| l.has(self.p))
    }
    /// `traceLoopSteps`.
    fn visit(&mut self) -> bool {
        if self.in_range() {
            match self.here() {
                Err(()) => {}
                Ok(None) => {}
                Ok(hit) => {
                    self.trace = hit;
                    return true;
                }
            }
        }
        false
    }
    /// `rayTraceCalcs`: true at the end.
    fn step(&mut self) -> bool {
        if self.p == self.last {
            return true;
        }
        let mut next = [999.0; 3];
        let mut rel = [999.0f64; 3];
        let to: V = std::array::from_fn(|i| self.end[i] - self.c[i]);
        for i in 0..3 {
            if self.last[i] != self.p[i] {
                next[i] = f64::from(self.p[i]) + if self.last[i] > self.p[i] { 1.0 } else { 0.0 };
                rel[i] = (next[i] - self.c[i]) / to[i];
                if rel[i] == 0.0 {
                    rel[i] = -1.0e-4;
                }
            }
        }
        let a = if rel[0] < rel[1] && rel[0] < rel[2] {
            0
        } else if rel[1] < rel[2] {
            1
        } else {
            2
        };
        let up = self.last[a] > self.p[a];
        self.side = match (a, up) {
            (0, true) => Dir::West,
            (0, false) => Dir::East,
            (1, true) => Dir::Down,
            (1, false) => Dir::Up,
            (_, true) => Dir::North,
            (_, false) => Dir::South,
        };
        for i in 0..3 {
            self.c[i] = if i == a { next[a] } else { self.c[i] + to[i] * rel[a] };
        }
        self.p = floor(self.c);
        if !up {
            self.p[a] -= 1;
        }
        false
    }
}

fn walk<'a>(host: &'a dyn ClientHost, states: States<'a>, start: V, end: V, fluids: bool, layers: Option<&'a LayerRange>) -> Option<Walk<'a>> {
    if start.iter().chain(&end).any(|c| c.is_nan()) {
        return None;
    }
    Some(Walk { host, states, start, end, fluids, layers, last: floor(end), p: floor(start), c: start, side: Dir::Up, trace: None })
}

/// `rayTraceBlocks`: the first block hit.
pub fn blocks(host: &dyn ClientHost, states: States<'_>, start: V, end: V, fluids: bool, layers: Option<&LayerRange>, steps: i32) -> Option<Hit> {
    let mut w = walk(host, states, start, end, fluids, layers)?;
    if w.visit() {
        return w.trace;
    }
    for _ in 0..steps {
        if w.step() {
            return None;
        }
        if w.visit() {
            return w.trace;
        }
    }
    None
}

/// `rayTraceBlocksToList`: every block hit on the way.
pub fn blocks_list(host: &dyn ClientHost, states: States<'_>, start: V, end: V, layers: Option<&LayerRange>, steps: i32) -> Vec<Hit> {
    let mut hits = vec![];
    let Some(mut w) = walk(host, states, start, end, false, layers) else { return hits };
    if w.visit() {
        hits.extend(w.trace);
    }
    for _ in 0..steps {
        if w.step() {
            return hits;
        }
        if w.visit() {
            hits.extend(w.trace);
        }
    }
    hits
}

/// The client world's state (`level.getBlockState`).
pub fn client_state(host: &dyn ClientHost, level: LevelRef, p: P) -> St {
    level.block_state(host, p).map_or(crate::st::AIR, St::from)
}

#[derive(Clone, Debug)]
pub enum World {
    Miss,
    Block(Hit),
    Entity(EntityRef, V),
}

/// `getRayTraceFromEntity`.
pub fn world(host: &dyn ClientHost, view: &View, fluids: bool, range: f64) -> World {
    let end = view.end(range);
    let level = view.level;
    let hit = blocks(host, &|p| client_state(host, level, p), view.eye, end, fluids, None, 1000);
    let mut closest = hit.map_or(f64::MAX, |h| dist(view.eye, h.at));
    let mut out = hit.map_or(World::Miss, World::Block);
    if let Some([lo, hi]) = view.entity.bounding_box(host) {
        let reach: V = std::array::from_fn(|i| (view.dir[i] * range).abs() + 1.0);
        let lo = std::array::from_fn(|i| lo[i] - reach[i]);
        let hi = std::array::from_fn(|i| hi[i] + reach[i]);
        for e in level.entities_in(host, lo, hi).unwrap_or_default() {
            if e == view.entity {
                continue;
            }
            let Some([a, b]) = e.bounding_box(host) else { continue };
            if let Some(h) = clip_boxes(&[[a[0], a[1], a[2], b[0], b[1], b[2]]], view.eye, end, [0; 3]) {
                let d = dist(view.eye, h.at);
                if d <= closest {
                    closest = d;
                    out = World::Entity(e, h.at);
                }
            }
        }
    }
    let far = match &out {
        World::Miss => false,
        World::Block(h) => dist(view.eye, h.at) > range,
        World::Entity(_, at) => dist(view.eye, *at) > range,
    };
    if far { World::Miss } else { out }
}

/// `getTargetedPosition`.
pub fn targeted(host: &dyn ClientHost, view: &View, range: f64, sneak_to_offset: bool) -> Option<P> {
    let World::Block(h) = world(host, view, false, range) else { return None };
    Some(if sneak_to_offset == view.sneaking { pos::step(h.pos, h.side, 1) } else { h.pos })
}

/// `RayTraceWrapper`.
#[derive(Clone, Debug)]
pub enum Target {
    Miss,
    Vanilla(Hit),
    Schematic(Hit),
    Mismatch(Hit),
    SelectionBody { name: String, at: V },
    SelectionCorner { name: String, corner: Corner, at: V },
    SelectionOrigin,
    PlacementRegion { id: u32, region: String },
    PlacementOrigin { id: u32 },
}

fn clip_block_box(lo: P, hi: P, start: V, end: V) -> Option<V> {
    let b = [lo[0], lo[1], lo[2], hi[0] + 1, hi[1] + 1, hi[2] + 1].map(f64::from);
    clip_boxes(&[b], start, end, [0; 3]).map(|h| h.at)
}

/// `getWrappedRayTraceFromEntity`.
pub fn wrapped(host: &dyn ClientHost, app: &App, view: &View, range: f64) -> Target {
    let (start, end) = (view.eye, view.end(range));
    let vanilla = match world(host, view, false, range) {
        World::Miss => None,
        World::Block(h) => Some(dist(h.at, start)),
        World::Entity(_, at) => Some(dist(at, start)),
    };
    let mut body: Option<(f64, Target)> = None;
    let mut corner: Option<(f64, Target)> = None;
    let mut origin: Option<(f64, Target)> = None;
    let mut put = |slot: &mut Option<(f64, Target)>, at: V, t: Target| {
        let d = dist(at, start);
        if slot.as_ref().is_none_or(|s| d < s.0) {
            *slot = Some((d, t));
        }
    };
    if !app.mode.uses_schematic() {
        if let Some(area) = app.selections.area() {
            for (_, b) in area.boxes.iter() {
                let mut hit = false;
                for c in [Corner::One, Corner::Two] {
                    if let Some(at) = b.get(c).and_then(|p| clip_block_box(p, p, start, end)) {
                        put(&mut corner, at, Target::SelectionCorner { name: b.name.clone(), corner: c, at });
                        hit = true;
                    }
                }
                if !hit
                    && let Some(at) = b.bb().and_then(|bb| clip_block_box(bb.min, bb.max, start, end))
                {
                    put(&mut body, at, Target::SelectionBody { name: b.name.clone(), at });
                }
            }
            if let Some(at) = area.explicit_origin.and_then(|p| clip_block_box(p, p, start, end)) {
                put(&mut origin, at, Target::SelectionOrigin);
            }
        }
    } else {
        for p in app.manager.list.iter().filter(|p| p.enabled) {
            for (region, b) in p.boxes(Req::Placement) {
                if let Some(at) = b.bb().and_then(|bb| clip_block_box(bb.min, bb.max, start, end)) {
                    put(&mut body, at, Target::PlacementRegion { id: p.id, region });
                }
            }
            if let Some(at) = clip_block_box(p.origin, p.origin, start, end) {
                put(&mut origin, at, Target::PlacementOrigin { id: p.id });
            }
        }
    }
    let mut out = Target::Miss;
    for t in [body, corner, origin].into_iter().flatten() {
        if vanilla.is_none_or(|v| t.0 <= v) {
            out = t.1;
        }
    }
    out
}

/// `traceToPositions`.
pub fn positions(view: &View, list: &[P], range: f64) -> Option<Hit> {
    let end = view.end(range);
    let mut best: Option<(f64, Hit)> = None;
    for p in list {
        if let Some(h) = clip_boxes(&[FULL], view.eye, end, *p) {
            let d = dist(h.at, view.eye);
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, h));
            }
        }
    }
    best.map(|b| b.1)
}

/// `traceToSchematicWorld`.
pub fn schematic(host: &dyn ClientHost, app: &App, view: &View, range: f64, respect_range: bool, fluids: bool) -> Option<Hit> {
    let invert = hk::INVERT_GHOST_BLOCK_RENDER_STATE.held();
    if respect_range && (!v::ENABLE_RENDERING.on() || v::ENABLE_SCHEMATIC_RENDERING.on() == invert) {
        return None;
    }
    let states = |p: P| app.manager.world.get(p);
    blocks(host, &states, view.eye, view.end(range), fluids, respect_range.then_some(&app.range), 200)
}

/// `getGenericTrace`; `mismatches` are the verifier's shown positions.
pub fn generic(host: &dyn ClientHost, app: &App, view: &View, range: f64, respect_range: bool, fluids: bool, mismatches: Option<&[P]>) -> Option<Target> {
    let mut best: Option<(f64, Target)> = None;
    if let Some(h) = schematic(host, app, view, range, respect_range, fluids) {
        best = Some((dist_sq(view.eye, h.at), Target::Schematic(h)));
    }
    if let World::Block(h) = world(host, view, fluids, range) {
        let d = dist_sq(view.eye, h.at);
        if best.as_ref().is_none_or(|b| d < b.0) {
            best = Some((d, Target::Vanilla(h)));
        }
    }
    if let Some(h) = mismatches.and_then(|l| positions(view, l, range)) {
        return Some(Target::Mismatch(h));
    }
    best.map(|b| b.1)
}

/// `getSchematicWorldTraceWrapperIfClosest(NoFluids)`.
pub fn schematic_if_closest(host: &dyn ClientHost, app: &App, view: &View, range: f64, fluids: bool) -> Option<Hit> {
    match generic(host, app, view, range, true, fluids, None)? {
        Target::Schematic(h) => Some(h),
        _ => None,
    }
}

/// The furthest schematic block in front of the world's own, and the world's hit.
fn furthest(host: &dyn ClientHost, app: &App, view: &View, range: f64) -> (Option<Hit>, Option<Hit>) {
    let vanilla = match world(host, view, false, range) {
        World::Block(h) => Some(h),
        _ => None,
    };
    let limit = vanilla.map(|h| dist_sq(h.at, view.eye));
    let states = |p: P| app.manager.world.get(p);
    let mut best: Option<(f64, Hit)> = None;
    for h in blocks_list(host, &states, view.eye, view.end(range), Some(&app.range), 200) {
        let d = dist_sq(h.at, view.eye);
        if best.is_none_or(|b| d > b.0) && limit.is_none_or(|l| d < l) && vanilla.is_none_or(|v| v.pos != h.pos) {
            best = Some((d, h));
        }
        if limit.is_some_and(|l| d > l) {
            break;
        }
    }
    (best.map(|b| b.1), vanilla)
}

/// `getFurthestSchematicWorldBlockBeforeVanilla`.
pub fn furthest_block(host: &dyn ClientHost, app: &App, view: &View, range: f64, require_behind: bool) -> Option<P> {
    let (best, vanilla) = furthest(host, app, view, range);
    if vanilla.is_none() && require_behind {
        return None;
    }
    if let (None, Some(h)) = (best, vanilla) {
        let p = pos::step(h.pos, h.side, 1);
        if app.range.has(p) && !app.manager.world.get(p).is_air() && client_state(host, view.level, p).is_air() {
            return Some(p);
        }
    }
    best.map(|h| h.pos)
}
/// `getFurthestSchematicWorldTraceBeforeVanilla`.
pub fn furthest_trace(host: &dyn ClientHost, app: &App, view: &View, range: f64) -> Option<Hit> {
    furthest(host, app, view, range).0
}
