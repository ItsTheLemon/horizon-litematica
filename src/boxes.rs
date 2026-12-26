//! `OverlayRenderer` and `RenderHandler.onRenderWorldLast`: selection and placement boxes and the
//! rebuild tool's target.
use mod_api::{ClientHost, WorldDrawContext};

use crate::app::{self, App};
use crate::cfg::Get;
use crate::malilib::overlay::Overlay;
use crate::options::{colors as col, generic as g, hotkeys as hk, info_overlays as io, visuals as v};
use crate::placement::{Placement, Req};
use crate::pos::{Corner, Dir, P, SelBox};
use crate::tool::ToolMode;
use crate::trace::{self, Hit, Target, View};

const POS1: u32 = 0xffff_0f0f;
const POS2: u32 = 0xff0f_0fff;
const OVERLAPPING: u32 = 0xffff_0fff;
const AXES: [u32; 3] = [0xffff_3f3f, 0xff3f_ff3f, 0xff3f_3fff];
const AREA: u32 = 0xffff_ffff;
const PLACEMENT_SELECTED: u32 = 0xff16_ffff;
const SELECTED_CORNER: u32 = 0xff00_ffff;
const AREA_ORIGIN: u32 = 0xffff_9010;
const EXPAND: f64 = 0.001;

fn alpha(color: u32, a: f64) -> u32 {
    (color & 0xff_ffff) | ((a * 255.0) as u32) << 24
}
fn corners(a: P, b: P) -> ([f64; 3], [f64; 3]) {
    let lo = std::array::from_fn(|i| f64::from(a[i].min(b[i])));
    let hi = std::array::from_fn(|i| f64::from(a[i].max(b[i])) + 1.0);
    (lo, hi)
}
/// `renderAreaSides`.
fn sides(o: &mut Overlay, a: P, b: P, color: u32) {
    let (lo, hi) = corners(a, b);
    o.box_sides(lo.map(|v| v - 0.002), hi.map(|v| v + 0.002), color);
}
/// `renderBlockOutline`.
fn block(o: &mut Overlay, p: P, expand: f64, color: u32, width: f32) {
    let (lo, hi) = corners(p, p);
    o.box_edges(lo.map(|v| v - expand), hi.map(|v| v + expand), color, width);
}
/// `renderBlockOutlineOverlapping`: the edges at each corner in its colour, the others in the third.
fn block_overlapping(o: &mut Overlay, p: P, color1: u32, color2: u32, width: f32) {
    let (lo, hi) = corners(p, p);
    let (lo, hi) = (lo.map(|v| v - EXPAND), hi.map(|v| v + EXPAND));
    let at = |i: usize| std::array::from_fn(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] });
    for i in 0..8usize {
        for bit in [1, 2, 4] {
            if i & bit == 0 {
                let color = if i == 0 {
                    color1
                } else if i | bit == 7 {
                    color2
                } else {
                    OVERLAPPING
                };
                o.line(at(i), at(i | bit), color, width);
            }
        }
    }
}
/// `renderAreaOutlineNoCorners`: the edges stop short of the two corner blocks.
fn outline_no_corners(o: &mut Overlay, a: P, b: P, width: f32, colors: [u32; 3]) {
    let lo: P = std::array::from_fn(|i| a[i].min(b[i]));
    let hi: P = std::array::from_fn(|i| a[i].max(b[i]));
    for axis in 0..3 {
        let (u, w) = ((axis + 1) % 3, (axis + 2) % 3);
        for side in 0..4 {
            let mut near = lo;
            near[u] = if side & 1 == 0 { lo[u] } else { hi[u] };
            near[w] = if side & 2 == 0 { lo[w] } else { hi[w] };
            let mut far = near;
            far[axis] = hi[axis];
            let start = if near == a || near == b { lo[axis] + 1 } else { lo[axis] };
            let end = if far == a || far == b { hi[axis] } else { hi[axis] + 1 };
            if end <= start {
                continue;
            }
            let mut from = [0.0; 3];
            from[u] = if side & 1 == 0 { f64::from(lo[u]) - EXPAND } else { f64::from(hi[u]) + 1.0 + EXPAND };
            from[w] = if side & 2 == 0 { f64::from(lo[w]) - EXPAND } else { f64::from(hi[w]) + 1.0 + EXPAND };
            let mut to = from;
            from[axis] = f64::from(start) - EXPAND;
            to[axis] = f64::from(end) + EXPAND;
            o.line(from, to, colors[axis], width);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    AreaSelected,
    AreaUnselected,
    PlacementSelected,
    PlacementUnselected,
}
fn placement_color(p: &Placement) -> u32 {
    0xff00_0000 | p.color as u32
}
fn selection_box(o: &mut Overlay, b: &SelBox, kind: Kind, block_width: f32, area_width: f32, placement: Option<&Placement>) {
    let own = placement.map_or(0xffff_ffff, placement_color);
    let lines = match kind {
        Kind::AreaSelected => AXES,
        Kind::AreaUnselected => [AREA; 3],
        Kind::PlacementSelected => [PLACEMENT_SELECTED; 3],
        Kind::PlacementUnselected => [own; 3],
    };
    let area = matches!(kind, Kind::AreaSelected | Kind::AreaUnselected);
    let (color1, color2, side) = if area {
        (
            if b.corner == Corner::One { SELECTED_CORNER } else { POS1 },
            if b.corner == Corner::Two { SELECTED_CORNER } else { POS2 },
            col::AREA_SELECTION_BOX_SIDE_COLOR.argb(),
        )
    } else {
        (lines[0], lines[0], alpha(lines[0], v::PLACEMENT_BOX_SIDE_ALPHA.d()))
    };
    match (b.pos1, b.pos2) {
        (Some(p1), Some(p2)) if p1 != p2 => {
            outline_no_corners(o, p1, p2, area_width, lines);
            if if area { v::RENDER_AREA_SELECTION_BOX_SIDES.on() } else { v::RENDER_PLACEMENT_BOX_SIDES.on() } {
                sides(o, p1, p2, side);
            }
            match b.corner {
                Corner::One => sides(o, p1, p1, alpha(POS1, 0.4)),
                Corner::Two => sides(o, p2, p2, alpha(POS2, 0.4)),
                Corner::None => {}
            }
            block(o, p1, EXPAND, color1, block_width);
            block(o, p2, EXPAND, color2, block_width);
        }
        (Some(p1), Some(_)) => block_overlapping(o, p1, color1, color2, block_width),
        (p1, p2) => {
            for (p, c) in [(p1, color1), (p2, color2)] {
                if let Some(p) = p {
                    block(o, p, EXPAND, c, block_width);
                }
            }
        }
    }
}

/// `renderBoxes`.
fn boxes(o: &mut Overlay, a: &App) {
    let project = crate::projects::is_open();
    let block_width = v::SELECTION_BOX_BLOCK_LINE_WIDTH.d() as f32;
    let area_width = if project { v::SELECTION_BOX_PROJECT_AREA_LINE_WIDTH.d() } else { v::SELECTION_BOX_AREA_LINE_WIDTH.d() } as f32;
    if let Some(area) = a.selections.area().filter(|area| v::ENABLE_AREA_SELECTION_RENDERING.on() && !area.untouched()) {
        let current = area.selected_box().map(|b| b.name.as_str());
        for (name, b) in area.boxes.iter() {
            let kind = if current == Some(name.as_str()) { Kind::AreaSelected } else { Kind::AreaUnselected };
            selection_box(o, b, kind, block_width, area_width, None);
        }
        if let Some(origin) = area.explicit_origin {
            if area.origin_selected {
                sides(o, origin, origin, alpha(AREA_ORIGIN, 0.4));
            }
            block(o, origin, EXPAND, if area.origin_selected { SELECTED_CORNER } else { AREA_ORIGIN }, block_width);
        }
    }
    if v::ENABLE_PLACEMENT_BOXES_RENDERING.on() {
        let current = a.manager.current().map(|p| p.id);
        let (bw, aw) = (v::PLACEMENT_BOX_BLOCK_LINE_WIDTH.d() as f32, v::PLACEMENT_BOX_AREA_LINE_WIDTH.d() as f32);
        for p in a.manager.list.iter().filter(|p| p.enabled) {
            let selected = current == Some(p.id);
            let whole = p.selected_sub().is_none();
            for (name, b) in p.boxes(Req::Placement) {
                let on = selected && (whole || p.selected_sub.as_ref() == Some(&name));
                selection_box(o, &b, if on { Kind::PlacementSelected } else { Kind::PlacementUnselected }, bw, aw, Some(p));
            }
            let color = if selected && whole { SELECTED_CORNER } else { placement_color(p) };
            block(o, p.origin, EXPAND, color, block_width);
            if v::RENDER_PLACEMENT_ENCLOSING_BOX.on()
                && p.render_enclosing
                && let Some(SelBox { pos1: Some(p1), pos2: Some(p2), .. }) = p.enclosing
            {
                let (lo, hi) = corners(p1, p2);
                o.box_edges(lo, hi, color, v::PLACEMENT_BOX_OUTLINE_WIDTH.d() as f32);
                if v::RENDER_PLACEMENT_ENCLOSING_BOX_SIDES.on() {
                    sides(o, p1, p2, alpha(color, v::PLACEMENT_BOX_SIDE_ALPHA.d()));
                }
            }
        }
    }
    if let Some(origin) = a.selections.project.as_ref().filter(|_| project).map(|p| p.origin) {
        block(o, origin, EXPAND, OVERLAPPING, v::SELECTION_BOX_PROJECT_OUTLINE_WIDTH.d() as f32);
    }
}

/// `renderSchematicMismatches`: `list` as a position and its colour.
fn mismatches(o: &mut Overlay, view: &View, list: &[(P, u32)]) {
    let places: Vec<P> = list.iter().map(|e| e.0).collect();
    let looked_at = trace::positions(view, &places, 128.0).map(|h| h.pos);
    let width = v::VERIFIER_MISMATCH_LINE_WIDTH.d() as f32;
    let connect = v::RENDER_ERROR_MARKER_CONNECTIONS.on();
    let mut looked = None;
    let mut last: Option<P> = None;
    let corner = |p: P| p.map(f64::from);
    for &(p, color) in list {
        if Some(p) == looked_at {
            looked = Some((p, color));
        } else {
            block(o, p, 0.002, color, width);
        }
        if let Some(l) = last.filter(|_| connect) {
            o.line(corner(l), corner(p), color, width);
        }
        last = Some(p);
    }
    if let Some((p, color)) = looked {
        if let Some(l) = last.filter(|_| connect) {
            o.line(corner(l), corner(p), color, width);
        }
        block(o, p, 0.002, color, v::VERIFIER_MISMATCH_HIGHLIGHT_OUTLINE_WIDTH.d() as f32);
    }
    if v::RENDER_ERROR_MARKER_SIDES.on() {
        let a = io::VERIFIER_ERROR_HIGHLIGHT_ALPHA.d();
        for &(p, color) in list {
            sides(o, p, p, alpha(color, a));
        }
    }
}

/// `blockTargetingOverlayTranslations`: right, up and the face's centre, a little in front of it.
fn face(pos: P, side: Dir, facing: Dir) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let (away, right) = match facing {
        Dir::North => ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
        Dir::South => ([0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]),
        Dir::West => ([-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        _ => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    };
    let up = [0.0, 1.0, 0.0];
    let (right, up, normal) = match side {
        Dir::Up => (right, away, [0.0, 1.0, 0.0]),
        Dir::Down => (right, away.map(|v| -v), [0.0, -1.0, 0.0]),
        Dir::North => ([-1.0, 0.0, 0.0], up, [0.0, 0.0, -1.0]),
        Dir::South => ([1.0, 0.0, 0.0], up, [0.0, 0.0, 1.0]),
        Dir::West => ([0.0, 0.0, 1.0], up, [-1.0, 0.0, 0.0]),
        Dir::East => ([0.0, 0.0, -1.0], up, [1.0, 0.0, 0.0]),
    };
    (std::array::from_fn(|i| f64::from(pos[i]) + 0.5 + normal[i] * 0.51), right, up)
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Center,
    Left,
    Right,
    Bottom,
    Top,
}
/// `getHitPart`.
pub fn hit_part(side: Dir, facing: Dir, pos: P, at: [f64; 3]) -> Part {
    let [x, y, z]: [f64; 3] = std::array::from_fn(|i| at[i] - f64::from(pos[i]));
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
    let (dh, dv) = ((h - 0.5).abs(), (v - 0.5).abs());
    if dh <= 0.25 && dv <= 0.25 {
        Part::Center
    } else if dh > dv {
        if h < 0.5 { Part::Left } else { Part::Right }
    } else if v < 0.5 {
        Part::Bottom
    } else {
        Part::Top
    }
}

/// `renderSchematicRebuildTargetingOverlay`.
fn rebuild_target(o: &mut Overlay, host: &dyn ClientHost, a: &App, view: &View) {
    let break_color = || col::REBUILD_BREAK_OVERLAY_COLOR.argb();
    let replace_color = || col::REBUILD_REPLACE_OVERLAY_COLOR.argb();
    let (color, direction) = if hk::SCHEMATIC_EDIT_BREAK_ALL.held() {
        (break_color(), false)
    } else if hk::SCHEMATIC_EDIT_BREAK_ALL_EXCEPT.held() {
        (col::REBUILD_BREAK_EXCEPT_OVERLAY_COLOR.argb(), false)
    } else if hk::SCHEMATIC_EDIT_BREAK_DIRECTION.held() {
        (break_color(), true)
    } else if hk::SCHEMATIC_EDIT_REPLACE_ALL.held() || hk::SCHEMATIC_EDIT_REPLACE_BLOCK.held() {
        (replace_color(), false)
    } else if hk::SCHEMATIC_EDIT_REPLACE_DIRECTION.held() {
        (replace_color(), true)
    } else {
        return;
    };
    let Some(Target::Schematic(hit)) = trace::generic(host, a, view, 20.0, true, true, None) else { return };
    target(o, &hit, view.horizontal(), color, direction);
}
fn target(o: &mut Overlay, hit: &Hit, facing: Dir, color: u32, direction: bool) {
    const WHITE: u32 = 0xffff_ffff;
    const WIDTH: f32 = 1.6;
    let (c, right, up) = face(hit.pos, hit.side, facing);
    let at = |x: f64, y: f64| std::array::from_fn(|i| c[i] + right[i] * x + up[i] * y);
    let square = |r: f64| [at(-r, -r), at(r, -r), at(r, r), at(-r, r)];
    if !direction {
        o.quad(square(0.5), color);
        // Four corners drawn as separate lines: the lower and the upper one.
        o.line(at(-0.375, -0.375), at(0.375, -0.375), WHITE, WIDTH);
        o.line(at(0.375, 0.375), at(-0.375, 0.375), WHITE, WIDTH);
        return;
    }
    o.quad(square(0.5), 0x2dff_ffff);
    let (n, f) = (0.25, 0.5);
    o.quad(
        match hit_part(hit.side, facing, hit.pos, hit.at) {
            Part::Center => square(n),
            Part::Left => [at(-f, -f), at(-n, -n), at(-n, n), at(-f, f)],
            Part::Right => [at(f, -f), at(n, -n), at(n, n), at(f, f)],
            Part::Top => [at(-f, f), at(-n, n), at(n, n), at(f, f)],
            Part::Bottom => [at(-f, -f), at(-n, -n), at(n, -n), at(f, -f)],
        },
        color,
    );
    let s = square(n);
    for i in 0..4 {
        o.line(s[i], s[(i + 1) % 4], WHITE, WIDTH);
    }
    for (x, y) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
        o.line(at(f * x, f * y), at(n * x, n * y), WHITE, WIDTH);
    }
}

/// `onRenderWorldLast`.
pub fn draw(host: &dyn ClientHost, out: &mut dyn WorldDrawContext) {
    if !v::ENABLE_RENDERING.on() || host.local_player().is_none() {
        return;
    }
    let a = app::lock();
    let mut o = Overlay::default();
    boxes(&mut o, &a);
    let mut front = Overlay { through_walls: true, ..Overlay::default() };
    if let Some(view) = View::of(host) {
        if io::VERIFIER_OVERLAY_ENABLED.on() {
            let list = crate::verifier::shown_mismatches(&a);
            if !list.is_empty() {
                mismatches(&mut front, &view, &list);
            }
        }
        if a.mode == ToolMode::Rebuild {
            rebuild_target(&mut front, host, &a, &view);
        }
    }
    drop(a);
    o.draw(out);
    front.draw(out);
}
/// `OBFUSCATE_COORDINATES`.
pub fn coordinates(p: P) -> String {
    if g::OBFUSCATE_COORDINATES.on() { "???, ???, ???".into() } else { format!("{}, {}, {}", p[0], p[1], p[2]) }
}
