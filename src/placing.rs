//! `SchematicPlacingUtils`/`WorldPlacingUtils`: a placement's blocks and entities of one chunk.
use crate::cfg::Get;
use crate::nbt::{Compound, Tag};
use crate::options::generic as g;
use crate::placement::{Placement, Req, Sub};
use crate::pos::{self, Bb, C, Dir, P};
use crate::schematic::Region;
use crate::st::{Mirror, Rotation, St};

/// The options that change what is placed, read once.
#[derive(Clone, Copy)]
pub struct Opts {
    pub ignore_inventories: bool,
    pub fix_chest_mirror: bool,
    pub persistent_leaves: bool,
}
impl Opts {
    pub fn read() -> Self {
        Self {
            ignore_inventories: g::PASTE_IGNORE_INVENTORY.on(),
            fix_chest_mirror: g::FIX_CHEST_MIRROR.on(),
            persistent_leaves: g::PASTE_ALWAYS_USE_PERSISTENT.on(),
        }
    }
}

/// `ReplaceBehavior`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Replace {
    None,
    All,
    WithNonAir,
}
impl Replace {
    pub fn read(o: &crate::malilib::options::Opt) -> Self {
        match o.s().as_str() {
            "none" => Self::None,
            "all" => Self::All,
            _ => Self::WithNonAir,
        }
    }
    pub fn allows(self, old: St, new: St) -> bool {
        !((self == Self::None && !old.is_air()) || (self == Self::WithNonAir && new.is_air()))
    }
}

/// How one sub-region's blocks land in the world.
#[derive(Clone, Copy)]
pub struct Turn {
    pub mirror_main: Mirror,
    pub mirror_sub: Mirror,
    pub rotation: Rotation,
    main_rotation: Rotation,
    sub: (Mirror, Rotation),
    /// Region's lowest corner relative to its own position.
    min_off: P,
    /// `regionPosTransformed` + origin.
    base: P,
    size: P,
}
impl Turn {
    pub fn new(pl: &Placement, sub: &Sub, region: &Region) -> Self {
        let end = pos::end_from_size(region.size);
        let mut mirror_sub = sub.mirror;
        if mirror_sub != Mirror::None && pl.rotation.quarter() {
            mirror_sub = if mirror_sub == Mirror::FrontBack { Mirror::LeftRight } else { Mirror::FrontBack };
        }
        Self {
            mirror_main: pl.mirror,
            mirror_sub,
            rotation: pl.rotation.then(sub.rotation),
            main_rotation: pl.rotation,
            sub: (sub.mirror, sub.rotation),
            min_off: pos::min([0; 3], end),
            base: pos::add(pos::transform(sub.pos, pl.mirror, pl.rotation), pl.origin),
            size: region.size.map(i32::abs),
        }
    }
    pub fn state(&self, s: St) -> St {
        s.mirrored(self.mirror_main).mirrored(self.mirror_sub).rotated(self.rotation)
    }
    /// Container position to world position.
    pub fn world(&self, p: P) -> P {
        let p = pos::transform(pos::add(p, self.min_off), self.mirror_main, self.main_rotation);
        pos::add(pos::transform(p, self.sub.0, self.sub.1), self.base)
    }
    /// World position to container position.
    pub fn local(&self, p: P) -> P {
        let p = pos::untransform(pos::sub(p, self.base), self.sub.0, self.sub.1);
        pos::sub(pos::untransform(p, self.mirror_main, self.main_rotation), self.min_off)
    }
    /// The container's cells whose world position is within `b`.
    pub fn local_box(&self, b: &Bb) -> Option<Bb> {
        let l = Bb::of(self.local(b.min), self.local(b.max));
        let hi = self.size.map(|v| v - 1);
        let r = Bb { min: pos::max(l.min, [0; 3]), max: pos::min(l.max, hi) };
        (0..3).all(|i| r.min[i] <= r.max[i]).then_some(r)
    }
}

/// `placeBlocksWithinChunk`'s loop: each cell but structure voids, with its turned state and block entity data.
pub fn blocks_in(region: &Region, t: &Turn, area: &Bb, o: Opts, f: &mut dyn FnMut(P, St, Option<Compound>)) {
    let Some(b) = t.local_box(area) else { return };
    let void = crate::st::block("minecraft:structure_void");
    for p in b.iter() {
        let s = region.blocks.get(p[0], p[1], p[2]);
        if void == Some(s) {
            continue;
        }
        let mut te = if s.has_block_entity() { region.tiles.get(&p) } else { None };
        if o.fix_chest_mirror && !o.ignore_inventories && t.mirror_main != Mirror::None && s.is("minecraft:chest") {
            if let (Some(kind @ ("left" | "right")), Some(facing)) = (s.get("type"), s.get("facing").and_then(Dir::parse)) {
                // The type after `getOpposite`.
                let adj = if kind == "right" { facing.counter_clockwise() } else { facing.clockwise() };
                if let Some(n) = region.tiles.get(&pos::step(p, adj, 1)) {
                    te = Some(n);
                }
            }
        }
        let mut out = s;
        if o.persistent_leaves && s.get("persistent") == Some("false") {
            out = out.with("persistent", "true");
        }
        let w = t.world(p);
        let te = te.map(|n| {
            let mut n = n.clone();
            n.put_int("x", w[0]).put_int("y", w[1]).put_int("z", w[2]);
            if o.ignore_inventories {
                n.remove("Items");
            }
            n
        });
        f(w, t.state(out), te);
    }
}

/// `placeEntitiesToWorldWithinChunk`: entity data at its world position and turned. `keep` (`shouldPasteEntity`) sees the
/// position before a painting is shifted.
pub fn entities_in(region: &Region, pl: &Placement, sub: &Sub, chunk: Option<C>, keep: &dyn Fn(P) -> bool) -> Vec<Compound> {
    let t = Turn::new(pl, sub, region);
    let mut out = vec![];
    for e in &region.entities {
        let p = pos::transform_vec(e.pos, pl.mirror, pl.rotation);
        let p = pos::transform_vec(p, sub.mirror, sub.rotation);
        let p = [p[0] + t.base[0] as f64, p[1] + t.base[1] as f64, p[2] + t.base[2] as f64];
        if !keep(p.map(|v| v as i32)) {
            continue;
        }
        if chunk.is_some_and(|c| (p[0].floor() as i32) >> 4 != c.0 || (p[2].floor() as i32) >> 4 != c.1) {
            continue;
        }
        let mut n = e.nbt.clone();
        place_entity(&mut n, p, &t);
        out.push(n);
    }
    out
}

fn place_entity(n: &mut Compound, p: [f64; 3], t: &Turn) {
    let mut p = p;
    let id = n.str_or("id", "").to_string();
    n.put_vec3d("Pos", p);
    let cell = p.map(|v| v as i32);
    let frame = id == "minecraft:glow_item_frame" || id == "minecraft:item_frame";
    if frame || id == "minecraft:leash_knot" || id == "minecraft:painting" {
        n.put_int("TileX", cell[0]).put_int("TileY", cell[1]).put_int("TileZ", cell[2]);
        n.put("block_pos", Tag::IntArray(cell.to_vec()));
    }
    for (key, with_radius) in [("leash", false), ("home_pos", true)] {
        if let Some(l) = n.pos_array(key).filter(|l| *l != [0; 3]) {
            if !with_radius || n.int_or("home_radius", -1) > 0 {
                n.put(key, Tag::IntArray(pos::add(l, t.base).to_vec()));
            }
        }
    }
    // A sleeper's bed is where it now lies.
    if n.pos_array("sleeping_pos").is_some() {
        n.put("sleeping_pos", Tag::IntArray(p.map(|v| v.floor() as i32).to_vec()));
    }
    let rot: Vec<f32> = n.list("Rotation").iter().filter_map(|r| r.as_f64()).map(|v| v as f32).collect();
    let (yaw, pitch) = (rot.first().copied().unwrap_or(0.0), rot.get(1).copied().unwrap_or(0.0));
    // `rotateEntity`: each mirror is taken from the entity's own yaw, then the turn is added.
    let mut new = yaw;
    if t.mirror_main != Mirror::None {
        new = pos::mirrored_yaw(yaw, t.mirror_main);
    }
    if t.mirror_sub != Mirror::None {
        new = pos::mirrored_yaw(yaw, t.mirror_sub);
    }
    if t.rotation != Rotation::None {
        new += yaw - pos::rotated_yaw(yaw, t.rotation);
    }
    if frame && new != yaw && pitch.abs() == 90.0 {
        new = yaw;
    }
    n.put("Rotation", Tag::list(vec![Tag::Float(new), Tag::Float(pitch)]));
    let turned = |d: Dir| -> Dir {
        let d = [t.mirror_main, t.mirror_sub].into_iter().fold(d, mirror_dir);
        rotate_dir(d, t.rotation)
    };
    if frame {
        if let Some(d) = Dir::ALL.get(n.int_or("Facing", 0) as usize) {
            let d = turned(*d);
            n.put("Facing", Tag::Byte(d as i8));
        }
    } else if id == "minecraft:painting" {
        // Paintings keep their side as a two-dimensional index: south, west, north, east.
        const FLAT: [Dir; 4] = [Dir::South, Dir::West, Dir::North, Dir::East];
        if let Some(d) = FLAT.get(n.int_or("facing", 0) as usize) {
            let d = turned(*d);
            n.put("facing", Tag::Byte(FLAT.iter().position(|x| *x == d).unwrap() as i8));
            let (w, h) = painting_size(n.str_or("variant", ""));
            let right = d.counter_clockwise();
            if w % 2 == 0 && right.positive() {
                p[0] -= right.vec()[0] as f64;
                p[2] -= right.vec()[2] as f64;
            }
            if h % 2 == 0 {
                p[1] -= 1.0;
            }
            n.put_vec3d("Pos", p);
            n.put("block_pos", Tag::IntArray(p.map(|v| v.floor() as i32).to_vec()));
        }
    }
}

pub fn mirror_dir(d: Dir, m: Mirror) -> Dir {
    match (m, d.axis()) {
        (Mirror::LeftRight, pos::Axis::Z) | (Mirror::FrontBack, pos::Axis::X) => d.opposite(),
        _ => d,
    }
}
pub fn rotate_dir(d: Dir, r: Rotation) -> Dir {
    if d.axis() == pos::Axis::Y {
        return d;
    }
    match r {
        Rotation::None => d,
        Rotation::Cw90 => d.clockwise(),
        Rotation::Cw180 => d.opposite(),
        Rotation::Ccw90 => d.counter_clockwise(),
    }
}

/// `PaintingVariant.width/height` of the vanilla paintings.
fn painting_size(id: &str) -> (i32, i32) {
    match id.trim_start_matches("minecraft:") {
        "kebab" | "aztec" | "alban" | "aztec2" | "bomb" | "plant" | "wasteland" | "meditative" => (1, 1),
        "pool" | "courbet" | "sea" | "sunset" | "creebet" => (2, 1),
        "wanderer" | "graham" | "prairie_ride" => (1, 2),
        "match" | "bust" | "stage" | "void" | "skull_and_roses" | "wither" | "baroque" | "humble" | "earth" | "wind" | "water" | "fire" => (2, 2),
        "fighters" | "changing" | "finding" | "lowmist" | "passage" => (4, 2),
        "skeleton" | "donkey_kong" => (4, 3),
        "pointer" | "pigscene" | "burning_skull" | "orb" | "unpacked" => (4, 4),
        "bouquet" | "cavebird" | "cotan" | "endboss" | "fern" | "owlemons" | "sunflowers" | "tides" | "dennis" => (3, 3),
        "backyard" | "pond" => (3, 4),
        _ => (1, 1),
    }
}

/// Every enabled region of `pl` that reaches into `c`.
pub fn regions_in(pl: &Placement, c: C) -> Vec<(String, Bb)> {
    pl.boxes_in_chunk(c, Req::Placement)
}
