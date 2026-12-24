//! `PositionUtils`, `IntBoundingBox` and MaLiLib's `LayerRange`.
use crate::malilib::json::Json;
use crate::st::{Mirror, Rotation};

pub type P = [i32; 3];
pub type C = (i32, i32);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Axis {
    X,
    Y,
    Z,
}
impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];
    pub fn i(self) -> usize {
        self as usize
    }
    pub fn name(self) -> &'static str {
        ["x", "y", "z"][self as usize]
    }
    pub fn upper(self) -> &'static str {
        ["X", "Y", "Z"][self as usize]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Dir {
    Down,
    Up,
    North,
    South,
    West,
    East,
}
impl Dir {
    pub const ALL: [Dir; 6] = [Dir::Down, Dir::Up, Dir::North, Dir::South, Dir::West, Dir::East];
    pub const HORIZONTAL: [Dir; 4] = [Dir::North, Dir::East, Dir::South, Dir::West];
    pub fn vec(self) -> P {
        [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]][self as usize]
    }
    pub fn opposite(self) -> Dir {
        Dir::ALL[self as usize ^ 1]
    }
    pub fn axis(self) -> Axis {
        [Axis::Y, Axis::Y, Axis::Z, Axis::Z, Axis::X, Axis::X][self as usize]
    }
    pub fn positive(self) -> bool {
        self as usize & 1 == 1
    }
    pub fn name(self) -> &'static str {
        ["down", "up", "north", "south", "west", "east"][self as usize]
    }
    pub fn parse(s: &str) -> Option<Dir> {
        Dir::ALL.into_iter().find(|d| d.name() == s)
    }
    pub fn clockwise(self) -> Dir {
        match self {
            Dir::North => Dir::East,
            Dir::East => Dir::South,
            Dir::South => Dir::West,
            Dir::West => Dir::North,
            d => d,
        }
    }
    pub fn counter_clockwise(self) -> Dir {
        self.clockwise().opposite()
    }
    /// `Direction.fromYRot`.
    pub fn from_yaw(yaw: f32) -> Dir {
        [Dir::South, Dir::West, Dir::North, Dir::East][((yaw as f64 / 90.0 + 0.5).floor() as i32 & 3) as usize]
    }
    pub fn yaw(self) -> f32 {
        match self {
            Dir::West => 90.0,
            Dir::North => 180.0,
            Dir::East => 270.0,
            _ => 0.0,
        }
    }
}

pub fn add(a: P, b: P) -> P {
    [a[0].wrapping_add(b[0]), a[1].wrapping_add(b[1]), a[2].wrapping_add(b[2])]
}
pub fn sub(a: P, b: P) -> P {
    [a[0].wrapping_sub(b[0]), a[1].wrapping_sub(b[1]), a[2].wrapping_sub(b[2])]
}
pub fn step(a: P, d: Dir, n: i32) -> P {
    let v = d.vec();
    [a[0] + v[0] * n, a[1] + v[1] * n, a[2] + v[2] * n]
}
pub fn min(a: P, b: P) -> P {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])]
}
pub fn max(a: P, b: P) -> P {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])]
}
pub fn dist_sq(a: P, b: P) -> f64 {
    (0..3).map(|i| (a[i] as f64 - b[i] as f64).powi(2)).sum()
}
pub fn chunk(p: P) -> C {
    (p[0] >> 4, p[2] >> 4)
}
/// `"x: %d, y: %d, z: %d"`, or the hidden form with `obfuscateCoordinates`.
pub fn text(p: P) -> String {
    use crate::cfg::Get;
    if crate::options::generic::OBFUSCATE_COORDINATES.on() {
        "x: ???, y: ???, z: ???".into()
    } else {
        format!("x: {}, y: {}, z: {}", p[0], p[1], p[2])
    }
}

/// `getAreaSizeFromRelativeEndPosition`.
pub fn size_from_end(e: P) -> P {
    e.map(|v| if v >= 0 { v + 1 } else { v - 1 })
}
/// `getRelativeEndPositionFromAreaSize`.
pub fn end_from_size(s: P) -> P {
    s.map(|v| if v >= 0 { v - 1 } else { v + 1 })
}
/// `getTransformedBlockPos`.
pub fn transform(p: P, m: Mirror, r: Rotation) -> P {
    let [mut x, y, mut z] = p;
    match m {
        Mirror::LeftRight => z = -z,
        Mirror::FrontBack => x = -x,
        Mirror::None => {}
    }
    match r {
        Rotation::Cw90 => [-z, y, x],
        Rotation::Ccw90 => [z, y, -x],
        Rotation::Cw180 => [-x, y, -z],
        Rotation::None => [x, y, z],
    }
}
/// `getReverseTransformedBlockPos`.
pub fn untransform(p: P, m: Mirror, r: Rotation) -> P {
    let [x, y, z] = p;
    let (mut x, mut z) = match r {
        Rotation::Cw90 => (z, -x),
        Rotation::Ccw90 => (-z, x),
        Rotation::Cw180 => (-x, -z),
        Rotation::None => (x, z),
    };
    match m {
        Mirror::LeftRight => z = -z,
        Mirror::FrontBack => x = -x,
        Mirror::None => {}
    }
    [x, y, z]
}
/// `getTransformedPosition`: a position inside a block.
pub fn transform_vec(p: [f64; 3], m: Mirror, r: Rotation) -> [f64; 3] {
    let [mut x, y, mut z] = p;
    match m {
        Mirror::LeftRight => z = 1.0 - z,
        Mirror::FrontBack => x = 1.0 - x,
        Mirror::None => {}
    }
    match r {
        Rotation::Ccw90 => [z, y, 1.0 - x],
        Rotation::Cw90 => [1.0 - z, y, x],
        Rotation::Cw180 => [1.0 - x, y, 1.0 - z],
        Rotation::None => [x, y, z],
    }
}
pub fn reverse_rotation(r: Rotation) -> Rotation {
    match r {
        Rotation::Ccw90 => Rotation::Cw90,
        Rotation::Cw90 => Rotation::Ccw90,
        r => r,
    }
}
/// `getModifiedPartiallyLockedPosition`.
pub fn locked(old: P, new: P, mask: i32) -> P {
    std::array::from_fn(|i| if mask & (1 << i) != 0 { old[i] } else { new[i] })
}
/// `getFacingFromPositions`.
pub fn facing_between(a: P, b: P) -> Dir {
    let (x1, z1, x2, z2) = (a[0], a[2], b[0], b[2]);
    if x2 == x1 {
        return if z2 > z1 { Dir::South } else { Dir::North };
    }
    if z2 == z1 {
        return if x2 > x1 { Dir::East } else { Dir::West };
    }
    match (x2 > x1, z2 > z1) {
        (true, true) => Dir::East,
        (true, false) => Dir::North,
        (false, true) => Dir::South,
        (false, false) => Dir::West,
    }
}
pub fn rotation_short(r: Rotation) -> &'static str {
    match r {
        Rotation::None => "NONE",
        Rotation::Cw90 => "CW_90",
        Rotation::Cw180 => "CW_180",
        Rotation::Ccw90 => "CCW_90",
    }
}
pub fn mirror_name(m: Mirror) -> &'static str {
    match m {
        Mirror::None => "NONE",
        Mirror::LeftRight => "LEFT_RIGHT",
        Mirror::FrontBack => "FRONT_BACK",
    }
}
fn wrap_degrees(v: f32) -> f32 {
    let mut f = v % 360.0;
    if f >= 180.0 {
        f -= 360.0;
    }
    if f < -180.0 {
        f += 360.0;
    }
    f
}
pub fn rotated_yaw(yaw: f32, r: Rotation) -> f32 {
    wrap_degrees(yaw)
        + match r {
            Rotation::Cw180 => 180.0,
            Rotation::Ccw90 => 270.0,
            Rotation::Cw90 => 90.0,
            Rotation::None => 0.0,
        }
}
pub fn mirrored_yaw(yaw: f32, m: Mirror) -> f32 {
    let yaw = wrap_degrees(yaw);
    match m {
        Mirror::LeftRight => 180.0 - yaw,
        Mirror::FrontBack => -yaw,
        Mirror::None => yaw,
    }
}

/// `IntBoundingBox`, both ends inside.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Bb {
    pub min: P,
    pub max: P,
}
impl Bb {
    pub fn of(a: P, b: P) -> Bb {
        Bb { min: min(a, b), max: max(a, b) }
    }
    pub fn contains(&self, p: P) -> bool {
        (0..3).all(|i| p[i] >= self.min[i] && p[i] <= self.max[i])
    }
    pub fn intersects(&self, o: &Bb) -> bool {
        (0..3).all(|i| self.max[i] >= o.min[i] && self.min[i] <= o.max[i])
    }
    pub fn volume(&self) -> i64 {
        (0..3).map(|i| (self.max[i] - self.min[i] + 1) as i64).product()
    }
    /// `getBoundsWithinChunkForBox`.
    pub fn in_chunk(&self, c: C) -> Option<Bb> {
        let (x, z) = (c.0 << 4, c.1 << 4);
        if self.min[0] > x + 15 || self.min[2] > z + 15 || self.max[0] < x || self.max[2] < z {
            return None;
        }
        Some(Bb {
            min: [self.min[0].max(x), self.min[1], self.min[2].max(z)],
            max: [self.max[0].min(x + 15), self.max[1], self.max[2].min(z + 15)],
        })
    }
    pub fn chunks(&self) -> impl Iterator<Item = C> + use<> {
        let (a, b) = (chunk(self.min), chunk(self.max));
        (a.1..=b.1).flat_map(move |z| (a.0..=b.0).map(move |x| (x, z)))
    }
    /// `clampBoxToWorldHeightRange` (both ends inside).
    pub fn clamp_y(&self, lo: i32, hi: i32) -> Option<Bb> {
        if self.min[1] > hi || self.max[1] < lo {
            return None;
        }
        let mut b = *self;
        b.min[1] = b.min[1].max(lo);
        b.max[1] = b.max[1].min(hi);
        Some(b)
    }
    /// Every position, x fastest, then z, then y (`BlockPos.betweenClosed` goes x, y, z).
    pub fn iter(&self) -> impl Iterator<Item = P> + use<> {
        let b = *self;
        (b.min[1]..=b.max[1]).flat_map(move |y| (b.min[2]..=b.max[2]).flat_map(move |z| (b.min[0]..=b.max[0]).map(move |x| [x, y, z])))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Corner {
    #[default]
    None,
    One,
    Two,
}

/// `selection.Box`.
#[derive(Clone, Debug, PartialEq)]
pub struct SelBox {
    pub pos1: Option<P>,
    pub pos2: Option<P>,
    pub name: String,
    pub corner: Corner,
}
impl SelBox {
    pub fn new(a: P, b: P, name: &str) -> Self {
        Self { pos1: Some(a), pos2: Some(b), name: name.into(), corner: Corner::None }
    }
    pub fn size(&self) -> P {
        match (self.pos1, self.pos2) {
            (Some(a), Some(b)) => size_from_end(sub(b, a)),
            (None, None) => [0; 3],
            _ => [1; 3],
        }
    }
    pub fn get(&self, c: Corner) -> Option<P> {
        if c == Corner::One { self.pos1 } else { self.pos2 }
    }
    pub fn set(&mut self, c: Corner, p: P) {
        match c {
            Corner::One => self.pos1 = Some(p),
            Corner::Two => self.pos2 = Some(p),
            Corner::None => {}
        }
    }
    pub fn bb(&self) -> Option<Bb> {
        Some(Bb::of(self.pos1?, self.pos2?))
    }
    pub fn from_json(o: &Json) -> Option<Self> {
        let name = o.str("name")?;
        let pos = |k| json_pos(o.get(k)).unwrap_or([0; 3]);
        Some(Self::new(pos("pos1"), pos("pos2"), name))
    }
    pub fn to_json(&self) -> Option<Json> {
        if self.pos1.is_none() && self.pos2.is_none() {
            return None;
        }
        let mut o = Json::Obj(vec![]);
        if let Some(p) = self.pos1 {
            o.set("pos1", pos_json(p));
        }
        if let Some(p) = self.pos2 {
            o.set("pos2", pos_json(p));
        }
        o.set("name", Json::Str(self.name.clone()));
        Some(o)
    }
    /// `growOrShrinkBox`.
    pub fn grown(&self, amount: i32) -> SelBox {
        let (a, b) = match (self.pos1, self.pos2) {
            (None, None) => return self.clone(),
            (a, b) => (a.or(b).unwrap(), b.or(a).unwrap()),
        };
        let pair = |mut v1: i32, mut v2: i32| {
            if v2 >= v1 {
                if v2 + amount >= v1 {
                    v2 += amount;
                }
                if v1 - amount <= v2 {
                    v1 -= amount;
                }
            } else {
                if v1 + amount >= v2 {
                    v1 += amount;
                }
                if v2 - amount <= v1 {
                    v2 -= amount;
                }
            }
            (v1, v2)
        };
        let v: [(i32, i32); 3] = std::array::from_fn(|i| pair(a[i], b[i]));
        SelBox { pos1: Some(v.map(|p| p.0)), pos2: Some(v.map(|p| p.1)), ..self.clone() }
    }
}

/// `getEnclosingAreaCorners`.
pub fn enclosing<'a>(boxes: impl IntoIterator<Item = &'a SelBox>) -> Option<(P, P)> {
    let mut any = false;
    let (mut a, mut b) = ([60000000; 3], [-60000000; 3]);
    for x in boxes {
        any = true;
        for p in [x.pos1, x.pos2].into_iter().flatten() {
            a = min(a, p);
            b = max(b, p);
        }
    }
    any.then_some((a, b))
}
/// `getTotalVolume`.
pub fn total_volume<'a>(boxes: impl IntoIterator<Item = &'a SelBox>) -> i32 {
    boxes.into_iter().filter_map(|b| b.bb()).fold(0i32, |n, b| n.wrapping_add(b.volume() as i32))
}

pub fn pos_json(p: P) -> Json {
    Json::Arr(p.iter().map(|v| Json::Num(v.to_string())).collect())
}
pub fn json_pos(j: Option<&Json>) -> Option<P> {
    let Some(Json::Arr(a)) = j else { return None };
    if a.len() != 3 {
        return None;
    }
    Some([a[0].as_i32()?, a[1].as_i32()?, a[2].as_i32()?])
}

/// `JsonUtils`' typed getters.
impl Json {
    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Json::Num(n) => n.parse::<i64>().ok().map(|v| v as i32).or_else(|| n.parse::<f64>().ok().map(|v| v as i32)),
            Json::Str(s) => s.parse().ok(),
            _ => None,
        }
    }
    pub fn str(&self, k: &str) -> Option<&str> {
        match self.get(k) {
            Some(Json::Str(s)) => Some(s),
            _ => None,
        }
    }
    pub fn bool(&self, k: &str) -> Option<bool> {
        match self.get(k) {
            Some(Json::Bool(b)) => Some(*b),
            _ => None,
        }
    }
    pub fn int(&self, k: &str) -> Option<i32> {
        self.get(k)?.as_i32()
    }
    pub fn arr(&self, k: &str) -> Option<&Vec<Json>> {
        match self.get(k) {
            Some(Json::Arr(a)) => Some(a),
            _ => None,
        }
    }
    pub fn obj(&self, k: &str) -> Option<&Json> {
        self.get(k).filter(|o| matches!(o, Json::Obj(_)))
    }
    pub fn read(path: &std::path::Path) -> Option<Json> {
        let j = Json::parse(&std::fs::read_to_string(path).ok()?)?;
        matches!(j, Json::Obj(_)).then_some(j)
    }
    /// `JsonUtils.writeJsonToFile`; leaves the file alone when nothing changed.
    pub fn save(&self, path: &std::path::Path) -> bool {
        let text = self.write();
        if std::fs::read_to_string(path).is_ok_and(|t| t == text) {
            return true;
        }
        let tmp = path.with_extension("json.tmp");
        match std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("Failed to write JSON data to file '{}': {e}", path.display());
                false
            }
        }
    }
    pub fn n(v: i32) -> Json {
        Json::Num(v.to_string())
    }
    pub fn t(v: &str) -> Json {
        Json::Str(v.to_string())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayerMode {
    All,
    SingleLayer,
    LayerRange,
    AllBelow,
    AllAbove,
}
impl LayerMode {
    pub const ALL: [LayerMode; 5] = [Self::All, Self::SingleLayer, Self::LayerRange, Self::AllBelow, Self::AllAbove];
    pub fn name(self) -> &'static str {
        ["ALL", "SINGLE_LAYER", "LAYER_RANGE", "ALL_BELOW", "ALL_ABOVE"][self as usize]
    }
    pub fn display(self) -> String {
        crate::lang::tr(&format!("malilib.gui.label.layer_mode.{}", self.name().to_lowercase()), &[])
    }
    pub fn cycle(self, forward: bool) -> Self {
        Self::ALL[(self as usize + if forward { 1 } else { 4 }) % 5]
    }
}

/// `LayerRange`. What its listener (`SchematicWorldRefresher`) must redraw is left in `dirty`.
#[derive(Clone, Debug)]
pub struct LayerRange {
    pub mode: LayerMode,
    pub axis: Axis,
    pub single: i32,
    pub above: i32,
    pub below: i32,
    pub min: i32,
    pub max: i32,
    pub follow_offset: i32,
    pub hotkey_min: bool,
    pub hotkey_max: bool,
    pub follow: bool,
    pub dirty: Vec<(Axis, i32, i32)>,
}
impl Default for LayerRange {
    fn default() -> Self {
        Self {
            mode: LayerMode::All,
            axis: Axis::Y,
            single: 0,
            above: 0,
            below: 0,
            min: 0,
            max: 0,
            follow_offset: 0,
            hotkey_min: false,
            hotkey_max: false,
            follow: false,
            dirty: vec![],
        }
    }
}
const GREEN: &str = "\u{a7}a";
impl LayerRange {
    pub fn lo(&self) -> i32 {
        match self.mode {
            LayerMode::All | LayerMode::AllBelow => -30000000,
            LayerMode::SingleLayer => self.single,
            LayerMode::AllAbove => self.above,
            LayerMode::LayerRange => self.min,
        }
    }
    pub fn hi(&self) -> i32 {
        match self.mode {
            LayerMode::All | LayerMode::AllAbove => 30000000,
            LayerMode::SingleLayer => self.single,
            LayerMode::AllBelow => self.below,
            LayerMode::LayerRange => self.max,
        }
    }
    pub fn current(&self, second: bool) -> i32 {
        match self.mode {
            LayerMode::SingleLayer => self.single,
            LayerMode::AllAbove => self.above,
            LayerMode::AllBelow => self.below,
            LayerMode::LayerRange => if second { self.max } else { self.min },
            LayerMode::All => 0,
        }
    }
    fn all_dirty(&mut self) {
        self.dirty.push((Axis::Y, i32::MIN, i32::MAX));
    }
    fn between(&mut self, a: i32, b: i32) {
        self.dirty.push((self.axis, a.min(b), a.max(b)));
    }
    pub fn set_mode(&mut self, m: LayerMode) {
        self.mode = m;
        self.all_dirty();
        crate::msg::bar(tr!("malilib.message.set_layer_mode_to", format!("{GREEN}{}", m.display())));
    }
    pub fn set_axis(&mut self, a: Axis) {
        self.axis = a;
        self.all_dirty();
        crate::msg::bar(tr!("malilib.message.set_layer_axis_to", format!("{GREEN}{}", a.upper())));
    }
    pub fn set_single(&mut self, v: i32) {
        let old = self.single;
        if v != old {
            self.single = v;
            self.between(old, old);
            self.between(v, v);
        }
    }
    pub fn set_above(&mut self, v: i32) {
        let old = self.above;
        if v != old {
            self.above = v;
            self.between(old, v);
        }
    }
    pub fn set_below(&mut self, v: i32) {
        let old = self.below;
        if v != old {
            self.below = v;
            self.between(old, v);
        }
    }
    pub fn set_min(&mut self, v: i32, force: bool) -> bool {
        let (old, v) = (self.min, if force { v } else { v.min(self.max) });
        if v != old {
            self.min = v;
            self.between(old, v);
        }
        v != old
    }
    pub fn set_max(&mut self, v: i32, force: bool) -> bool {
        let (old, v) = (self.max, if force { v } else { v.max(self.min) });
        if v != old {
            self.max = v;
            self.between(old, v);
        }
        v != old
    }
    fn pos_of(&self, e: [f64; 3]) -> i32 {
        e[self.axis.i()].floor() as i32
    }
    pub fn set_to_position(&mut self, e: [f64; 3]) {
        let p = self.pos_of(e);
        if self.mode == LayerMode::LayerRange {
            self.set_min(p, true);
            self.set_max(p, true);
        } else {
            self.set_boundary(p);
        }
    }
    pub fn set_boundary(&mut self, p: i32) {
        match self.mode {
            LayerMode::SingleLayer => self.set_single(p),
            LayerMode::AllAbove => self.set_above(p),
            LayerMode::AllBelow => self.set_below(p),
            _ => {}
        }
    }
    pub fn set_boundary_to(&mut self, e: [f64; 3]) {
        self.set_boundary(self.pos_of(e));
    }
    pub fn set_range_to(&mut self, p: i32) {
        let (a, b) = (self.min, self.max);
        self.min = p;
        self.max = p;
        self.between(a, b);
        self.between(p, p);
    }
    pub fn follow_player(&mut self, e: [f64; 3]) {
        if !self.follow {
            return;
        }
        let p = self.pos_of(e) + self.follow_offset;
        if self.mode == LayerMode::LayerRange {
            let size = self.max - self.min;
            if self.min_closest(e) {
                self.set_max(p + size, true);
                self.set_min(p, true);
            } else {
                self.set_min(p - size, true);
                self.set_max(p, true);
            }
        } else {
            self.set_boundary(p);
        }
    }
    fn min_closest(&self, e: [f64; 3]) -> bool {
        let p = e[self.axis.i()];
        let (a, b) = (self.min as f64 + 0.5, self.max as f64 + 0.5);
        p < a || (p - a).abs() < (p - b).abs()
    }
    pub fn move_layer(&mut self, amount: i32, e: [f64; 3]) -> bool {
        let to = |v: i32, a: Axis| format!("{GREEN}{} = {v}", a.name());
        match self.mode {
            LayerMode::All => return false,
            LayerMode::SingleLayer => {
                self.set_single(self.single + amount);
                crate::msg::bar(tr!("malilib.message.set_layer_to", to(self.single, self.axis)));
            }
            LayerMode::AllAbove => {
                self.set_above(self.above + amount);
                crate::msg::bar(tr!("malilib.message.moved_min_layer_to", to(self.above, self.axis)));
            }
            LayerMode::AllBelow => {
                self.set_below(self.below + amount);
                crate::msg::bar(tr!("malilib.message.moved_max_layer_to", to(self.below, self.axis)));
            }
            LayerMode::LayerRange => {
                let closest = self.min_closest(e);
                let mv_min = self.hotkey_min || (closest && !self.hotkey_max);
                let mv_max = self.hotkey_max || (!closest && !self.hotkey_min);
                let force = mv_min && mv_max;
                let mut moved = false;
                if mv_min {
                    moved |= self.set_min(self.min + amount, force);
                }
                if mv_max {
                    moved |= self.set_max(self.max + amount, force);
                }
                if moved {
                    let axis = self.axis.name();
                    crate::msg::bar(if force {
                        tr!("malilib.message.moved_layer_range", amount, axis)
                    } else {
                        let which = tr!(if mv_min { "malilib.message.layer_range.range_min" } else { "malilib.message.layer_range.range_max" });
                        tr!("malilib.message.moved_layer_range_boundary", which, amount, axis)
                    });
                }
            }
        }
        true
    }
    pub fn text(&self) -> String {
        match self.mode {
            LayerMode::All => String::new(),
            LayerMode::LayerRange => format!("{} ... {}", self.min, self.max),
            _ => self.current(false).to_string(),
        }
    }
    pub fn has(&self, p: P) -> bool {
        let v = p[self.axis.i()];
        self.mode == LayerMode::All || (v >= self.lo() && v <= self.hi())
    }
    /// `isPositionAtRenderEdgeOnSide`.
    pub fn at_edge(&self, p: P, side: Dir) -> bool {
        side.axis() == self.axis && p[self.axis.i()] == if side.positive() { self.hi() } else { self.lo() }
    }
    pub fn intersects(&self, b: &Bb) -> bool {
        let i = self.axis.i();
        !(b.max[i] < self.lo() || b.min[i] > self.hi())
    }
    /// `getClampedBox`.
    /// `isPositionWithinRange`.
    pub fn contains(&self, p: P) -> bool {
        let v = p[self.axis as usize];
        v >= self.lo() && v <= self.hi()
    }
    pub fn clamp(&self, b: &Bb) -> Option<Bb> {
        if !self.intersects(b) {
            return None;
        }
        let (mut b, i) = (*b, self.axis.i());
        b.min[i] = b.min[i].max(self.lo());
        b.max[i] = b.max[i].min(self.hi());
        Some(b)
    }
    pub fn to_json(&self) -> Json {
        let mut o = Json::Obj(vec![]);
        o.set("mode", Json::t(self.mode.name()));
        o.set("axis", Json::t(self.axis.name()));
        o.set("follow_player", Json::Bool(self.follow));
        for (k, v) in [
            ("layer_single", self.single),
            ("layer_above", self.above),
            ("layer_below", self.below),
            ("layer_range_min", self.min),
            ("layer_range_max", self.max),
            ("player_follow_offset", self.follow_offset),
        ] {
            o.set(k, Json::n(v));
        }
        o.set("hotkey_range_min", Json::Bool(self.hotkey_min));
        o.set("hotkey_range_max", Json::Bool(self.hotkey_max));
        o
    }
    pub fn from_json(o: &Json) -> Self {
        let i = |k| o.int(k).unwrap_or(0);
        let b = |k| o.bool(k).unwrap_or(false);
        let mode = o.str("mode").unwrap_or("");
        let axis = o.str("axis").unwrap_or("y").to_lowercase();
        Self {
            mode: LayerMode::ALL.into_iter().find(|m| m.name().eq_ignore_ascii_case(mode)).unwrap_or(LayerMode::All),
            axis: Axis::ALL.into_iter().find(|a| a.name() == axis).unwrap_or(Axis::Y),
            single: i("layer_single"),
            above: i("layer_above"),
            below: i("layer_below"),
            min: i("layer_range_min"),
            max: i("layer_range_max"),
            follow_offset: i("player_follow_offset"),
            hotkey_min: b("hotkey_range_min"),
            hotkey_max: b("hotkey_range_max"),
            follow: b("follow_player"),
            dirty: vec![(Axis::Y, i32::MIN, i32::MAX)],
        }
    }
}
