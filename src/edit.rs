//! `SchematicUtils`: the REBUILD tool's changes to the schematics.
use std::sync::Arc;

use crate::app::{self, App};
use crate::msg::{self, Kind};
use crate::native_api::{Click, Native, can_be_replaced};
use crate::pick;
use crate::placement::{Placement, Req};
use crate::placing::Turn;
use crate::pos::{self, Bb, Dir, P};
use crate::schematic::now_ms;
use crate::st::{AIR, Mirror, St};
use crate::tool::ToolMode;
use crate::trace::{self, Hit, Target, View};

/// `ReplacementInfo`.
struct Info {
    hit: Hit,
    original: St,
    new: St,
}

/// `getTargetInfo`.
fn target_info(n: &mut dyn Native) -> Option<Info> {
    let view = View::of(n.host())?;
    let stack = pick::held(n.host(), false);
    let block = stack.as_ref().and_then(|s| pick::item_block(n.host(), s));
    let primary = ToolMode::Rebuild.primary();
    if block.is_none() && !(stack.is_none() && primary.is_some()) {
        return None;
    }
    let (hit, original, beside) = {
        let a = app::lock();
        let Some(Target::Schematic(h)) = trace::generic(n.host(), &a, &view, 10.0, true, false, None) else { return None };
        (h, a.manager.world.get(h.pos), a.manager.world.get(pos::step(h.pos, h.side, 1)))
    };
    let new = match (block, stack) {
        (Some(b), Some(s)) => {
            let item = Some(s.item());
            let click = Click { pos: pos::step(hit.pos, hit.side, 1), side: hit.side, at: hit.at };
            let replace = can_be_replaced(n.host(), beside, beside, click, item, view.sneaking);
            n.placement_state(true, b, item, click, (view.yaw, view.pitch, view.sneaking), replace)?
        }
        _ => primary?,
    };
    Some(Info { hit, original, new })
}
/// The ghost block looked at from within ten blocks, when nothing is in front of it.
fn closest(n: &dyn Native, view: &View) -> Option<(Hit, St)> {
    let a = app::lock();
    let h = trace::schematic_if_closest(n.host(), &a, view, 10.0, false)?;
    Some((h, a.manager.world.get(h.pos)))
}

/// malilib's `getTargetedDirection`.
pub fn targeted_direction(side: Dir, facing: Dir, p: P, hit: [f64; 3]) -> Dir {
    let [x, y, z] = std::array::from_fn(|i| hit[i] - f64::from(p[i]));
    let (h, v) = match side {
        Dir::Down | Dir::Up => {
            let (h, v) = match facing {
                Dir::North => (x, 1.0 - z),
                Dir::South => (1.0 - x, z),
                Dir::West => (1.0 - z, 1.0 - x),
                Dir::East => (z, x),
                _ => (0.0, 0.0),
            };
            (h, if side == Dir::Down { 1.0 - v } else { v })
        }
        Dir::North => (1.0 - x, y),
        Dir::South => (x, y),
        Dir::West => (z, y),
        Dir::East => (1.0 - z, y),
    };
    let (off_h, off_v) = ((h - 0.5).abs(), (v - 0.5).abs());
    if off_h <= 0.25 && off_v <= 0.25 {
        return side;
    }
    if matches!(side, Dir::Down | Dir::Up) {
        if off_h > off_v {
            return if h < 0.5 { facing.counter_clockwise() } else { facing.clockwise() };
        }
        let back = if side == Dir::Down { v > 0.5 } else { v < 0.5 };
        return if back { facing.opposite() } else { facing };
    }
    if off_h > off_v {
        if h < 0.5 { side.clockwise() } else { side.counter_clockwise() }
    } else if v < 0.5 {
        Dir::Down
    } else {
        Dir::Up
    }
}
/// `getReplacementBoxEndPos`.
fn line_end(a: &App, start: P, d: Dir) -> P {
    let state = a.manager.world.get(start);
    let mut p = start;
    for _ in 0..10000 {
        let q = pos::step(p, d, 1);
        if !a.range.has(q) || !a.manager.world.has(pos::chunk(q)) || a.manager.world.get(q) != state {
            break;
        }
        p = q;
    }
    p
}

/// `getUntransformedBlockState`.
pub fn untransformed(s: St, pl: &Placement, region: &str) -> St {
    let Some(sub) = pl.subs.get(region) else { return s };
    let mut mirror = sub.mirror;
    if mirror != Mirror::None && pl.rotation.quarter() {
        mirror = if mirror == Mirror::FrontBack { Mirror::LeftRight } else { Mirror::FrontBack };
    }
    s.rotated(pos::reverse_rotation(pl.rotation.then(sub.rotation))).mirrored(mirror).mirrored(pl.mirror)
}
/// The first placement part a position is in.
fn part_at(a: &App, p: P) -> Option<(Placement, String)> {
    let part = a.manager.parts_in(pos::chunk(p)).iter().find(|q| q.bb.contains(p))?;
    Some((a.manager.get(part.placement)?.clone(), part.region.clone()))
}
fn touched(s: &mut crate::schematic::Schematic, blocks: i32) {
    s.meta.blocks = blocks;
    s.meta.modified = now_ms();
    s.meta.modified_since_saved = true;
}
fn change(old: St, new: St) -> i32 {
    i32::from(!new.is_air()) - i32::from(!old.is_air())
}
/// `setSchematicBlockStates` from one position to another, or `setTargetedSchematicBlockState` of one.
fn set_blocks(a: &mut App, from: P, to: P, state: St) -> bool {
    let Some((pl, region)) = part_at(a, from) else { return false };
    let state = untransformed(state, &pl, &region);
    let done = {
        let mut s = pl.schematic.write().unwrap_or_else(|e| e.into_inner());
        let mut blocks = s.meta.blocks;
        let (Some(sub), Some(r)) = (pl.subs.get(&region), s.regions.get_mut(&region)) else { return false };
        let turn = Turn::new(&pl, sub, r);
        let hi = r.blocks.size.map(|v| v - 1);
        let clamped = |p: P| -> P {
            let l = turn.local(p);
            std::array::from_fn(|i| l[i].min(hi[i]).max(0))
        };
        let b = Bb::of(clamped(from), clamped(to));
        for p in b.iter() {
            blocks += change(r.blocks.get(p[0], p[1], p[2]), state);
            r.blocks.set(p[0], p[1], p[2], state);
        }
        touched(&mut s, blocks);
        true
    };
    if from == to {
        a.manager.mark(pos::chunk(from));
    } else {
        a.manager.mark_schematic(&pl.schematic);
    }
    done
}
/// `setTargetedSchematicBlockState(pos, state)`.
pub fn set_block(a: &mut App, p: P, state: St) -> bool {
    set_blocks(a, p, p, state)
}
/// What `replaceAllIdenticalBlocks` and `setAllStatesToAirExcept` share: every block of the chosen
/// sub-regions within the render layers goes through `f`.
fn each_block(a: &mut App, at: P, y: (i32, i32), stamp: bool, f: &mut dyn FnMut(&Placement, &str, St) -> St) -> bool {
    let Some((pl, _)) = part_at(a, at) else { return false };
    let regions: Vec<String> = if let Some(s) = &pl.selected_sub {
        vec![s.clone()]
    } else if a.manager.selected == Some(pl.id) {
        pl.boxes(Req::Placement).into_iter().map(|b| b.0).collect()
    } else {
        msg::in_game(Kind::Warning, 20000, tr!("litematica.message.warn.schematic_rebuild_placement_not_selected"));
        return false;
    };
    const FAR: i32 = 30_000_000;
    let layers = a.range.clamp(&Bb { min: [-FAR, y.0, -FAR], max: [FAR, y.1, FAR] });
    {
        let mut s = pl.schematic.write().unwrap_or_else(|e| e.into_inner());
        let mut blocks = s.meta.blocks;
        for name in regions {
            let (Some(sub), Some(r)) = (pl.subs.get(&name), s.regions.get_mut(&name)) else { continue };
            let turn = Turn::new(&pl, sub, r);
            let Some(b) = layers.as_ref().and_then(|l| turn.local_box(l)) else { continue };
            for p in b.iter() {
                let old = r.blocks.get(p[0], p[1], p[2]);
                let new = f(&pl, &name, old);
                if new != old {
                    r.blocks.set(p[0], p[1], p[2], new);
                    blocks += change(old, new);
                }
            }
        }
        if stamp {
            touched(&mut s, blocks);
        } else {
            s.meta.blocks = blocks;
        }
    }
    let s = Arc::clone(&pl.schematic);
    a.manager.mark_schematic(&s);
    true
}
fn replace_identical(at: P, original: St, new: St, y: (i32, i32)) -> bool {
    each_block(&mut app::lock(), at, y, true, &mut |pl, region, old| if old == untransformed(original, pl, region) { untransformed(new, pl, region) } else { old })
}
fn heights(n: &dyn Native, view: &View) -> (i32, i32) {
    let _ = (n, view);
    let a = app::lock();
    (a.manager.world.min_y, a.manager.world.max_y)
}

/// `breakSchematicBlock`.
pub fn break_one(n: &mut dyn Native) -> bool {
    let Some(view) = View::of(n.host()) else { return false };
    let mut a = app::lock();
    match trace::generic(n.host(), &a, &view, pick::block_range(n.host()), true, false, None) {
        Some(Target::Schematic(h)) => set_block(&mut a, h.pos, AIR),
        _ => false,
    }
}
/// `placeSchematicBlock`.
pub fn place_one(n: &mut dyn Native) -> bool {
    let Some(i) = target_info(n) else { return false };
    let p = pos::step(i.hit.pos, i.hit.side, 1);
    let mut a = app::lock();
    a.range.has(p) && set_block(&mut a, p, i.new)
}
fn aimed(view: &View, h: &Hit) -> Dir {
    targeted_direction(h.side, view.horizontal(), h.pos, h.at)
}
/// `replaceSchematicBlocksInDirection`.
pub fn replace_direction(n: &mut dyn Native) -> bool {
    let (Some(view), Some(i)) = (View::of(n.host()), target_info(n)) else { return false };
    let d = aimed(&view, &i.hit);
    let d = if d == i.hit.side { d.opposite() } else { d };
    let mut a = app::lock();
    let end = line_end(&a, i.hit.pos, d);
    set_blocks(&mut a, i.hit.pos, end, i.new)
}
/// `replaceAllIdenticalSchematicBlocks`.
pub fn replace_all(n: &mut dyn Native) -> bool {
    let (Some(view), Some(i)) = (View::of(n.host()), target_info(n)) else { return false };
    replace_identical(i.hit.pos, i.original, i.new, heights(n, &view))
}
/// `replaceBlocksKeepingProperties`.
pub fn replace_keeping_properties(n: &mut dyn Native) -> bool {
    let (Some(view), Some(i)) = (View::of(n.host()), target_info(n)) else { return false };
    if i.new == i.original || i.new.info().props != i.original.info().props {
        return false;
    }
    let y = heights(n, &view);
    each_block(&mut app::lock(), i.hit.pos, y, true, &mut |_, _, old| if old.same_block(i.original) { i.new.copy_props(old) } else { old })
}
/// `breakSchematicBlocks`.
pub fn break_direction(n: &mut dyn Native) -> bool {
    let Some(view) = View::of(n.host()) else { return false };
    let Some((h, _)) = closest(n, &view) else { return false };
    let d = aimed(&view, &h);
    let d = if d == h.side { d.opposite() } else { d };
    let mut a = app::lock();
    let end = line_end(&a, h.pos, d);
    set_blocks(&mut a, h.pos, end, AIR)
}
/// `breakAllIdenticalSchematicBlocks`.
pub fn break_all(n: &mut dyn Native) -> bool {
    let Some(view) = View::of(n.host()) else { return false };
    let Some((h, s)) = closest(n, &view) else { return false };
    replace_identical(h.pos, s, AIR, heights(n, &view))
}
/// `placeSchematicBlocksInDirection`.
pub fn place_direction(n: &mut dyn Native) -> bool {
    let (Some(view), Some(i)) = (View::of(n.host()), target_info(n)) else { return false };
    let start = pos::step(i.hit.pos, i.hit.side, 1);
    let d = aimed(&view, &i.hit);
    let mut a = app::lock();
    if !a.manager.world.get(start).is_air() {
        return false;
    }
    let end = line_end(&a, start, d);
    set_blocks(&mut a, start, end, i.new)
}
/// `breakAllSchematicBlocksExceptTargeted`.
pub fn break_all_except(n: &mut dyn Native) -> bool {
    let Some(view) = View::of(n.host()) else { return false };
    let Some((h, s)) = closest(n, &view) else { return false };
    let y = heights(n, &view);
    each_block(&mut app::lock(), h.pos, y, false, &mut |pl, region, old| if old == untransformed(s, pl, region) || old.is_air() { old } else { AIR })
}
/// `fillAirWithBlocks`.
pub fn fill_air(n: &mut dyn Native) -> bool {
    let (Some(view), Some(i)) = (View::of(n.host()), target_info(n)) else { return false };
    let start = pos::step(i.hit.pos, i.hit.side, 1);
    let air = app::lock().manager.world.get(start).is_air();
    air && replace_identical(start, AIR, i.new, heights(n, &view))
}
/// `saveAreaSelectionToSchematic`: the world's blocks in the selection into the schematics there.
pub fn replace_selection(n: &mut dyn Native) -> bool {
    let Some(view) = View::of(n.host()) else { return false };
    let mut a = app::lock();
    let Some(boxes) = a.selections.area().map(|s| s.boxes.iter().map(|b| b.1.clone()).collect::<Vec<_>>()) else { return false };
    for b in boxes {
        let (Some(p1), Some(p2)) = (b.pos1, b.pos2) else { continue };
        let b = Bb::of(p1, p2);
        for y in b.min[1]..=b.max[1] {
            for x in b.min[0]..=b.max[0] {
                for z in b.min[2]..=b.max[2] {
                    let p = [x, y, z];
                    let world = trace::client_state(n.host(), view.level, p);
                    if world != a.manager.world.get(p) {
                        set_block(&mut a, p, world);
                    }
                }
            }
        }
    }
    true
}
