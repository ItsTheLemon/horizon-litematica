//! Uncompressed NBT as `NbtIo.write/read` use it, keeping Java's `CompoundTag` key order so
//! a file that is loaded and saved without changes comes back byte for byte.

#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(u8, Vec<Tag>),
    Compound(Compound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Tag {
    pub fn id(&self) -> u8 {
        match self {
            Tag::Byte(_) => 1,
            Tag::Short(_) => 2,
            Tag::Int(_) => 3,
            Tag::Long(_) => 4,
            Tag::Float(_) => 5,
            Tag::Double(_) => 6,
            Tag::ByteArray(_) => 7,
            Tag::String(_) => 8,
            Tag::List(..) => 9,
            Tag::Compound(_) => 10,
            Tag::IntArray(_) => 11,
            Tag::LongArray(_) => 12,
        }
    }

    /// A list tag holding `items` (`TAG_End` element type when empty, as Java writes it).
    pub fn list(items: Vec<Tag>) -> Tag {
        Tag::List(items.first().map_or(0, Tag::id), items)
    }

    pub fn str(s: impl Into<String>) -> Tag {
        Tag::String(s.into())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Tag::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Tag::Byte(v) => Some(v.into()),
            Tag::Short(v) => Some(v.into()),
            Tag::Int(v) => Some(v.into()),
            Tag::Long(v) => Some(v as f64),
            Tag::Float(v) => Some(v.into()),
            Tag::Double(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Tag::Long(v) => Some(v),
            Tag::Float(v) => Some(v.floor() as i64),
            Tag::Double(v) => Some(v.floor() as i64),
            _ => self.as_f64().map(|v| v as i64),
        }
    }

    pub fn as_compound(&self) -> Option<&Compound> {
        match self {
            Tag::Compound(c) => Some(c),
            _ => None,
        }
    }
}

/// Entries in insertion order; [`write`] puts them in Java `HashMap` iteration order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Compound(pub Vec<(String, Tag)>);

impl Compound {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn put(&mut self, key: &str, tag: Tag) -> &mut Self {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some(e) => e.1 = tag,
            None => self.0.push((key.to_owned(), tag)),
        }
        self
    }

    pub fn put_bool(&mut self, key: &str, v: bool) -> &mut Self {
        self.put(key, Tag::Byte(v.into()))
    }
    pub fn put_int(&mut self, key: &str, v: i32) -> &mut Self {
        self.put(key, Tag::Int(v))
    }
    pub fn put_double(&mut self, key: &str, v: f64) -> &mut Self {
        self.put(key, Tag::Double(v))
    }
    pub fn put_str(&mut self, key: &str, v: impl Into<String>) -> &mut Self {
        self.put(key, Tag::String(v.into()))
    }

    pub fn get(&self, key: &str) -> Option<&Tag> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    /// `getBooleanOr`, `getIntOr`, ...: the value of any numeric tag, else the fallback.
    pub fn bool_or(&self, key: &str, d: bool) -> bool {
        self.get(key).and_then(Tag::as_i64).map_or(d, |v| v != 0)
    }
    pub fn int_or(&self, key: &str, d: i32) -> i32 {
        self.get(key).and_then(Tag::as_i64).map_or(d, |v| v as i32)
    }
    pub fn long_or(&self, key: &str, d: i64) -> i64 {
        self.get(key).and_then(Tag::as_i64).unwrap_or(d)
    }
    pub fn double_or(&self, key: &str, d: f64) -> f64 {
        self.get(key).and_then(Tag::as_f64).unwrap_or(d)
    }
    pub fn str_or<'a>(&'a self, key: &str, d: &'a str) -> &'a str {
        self.get(key).and_then(Tag::as_str).unwrap_or(d)
    }
    pub fn compound(&self, key: &str) -> Compound {
        self.get(key).and_then(Tag::as_compound).cloned().unwrap_or_default()
    }
    pub fn list(&self, key: &str) -> &[Tag] {
        match self.get(key) {
            Some(Tag::List(_, l)) => l,
            _ => &[],
        }
    }
    pub fn strings(&self, key: &str) -> Vec<String> {
        self.list(key).iter().map(|t| t.as_str().unwrap_or("").to_owned()).collect()
    }
}

/// The iteration order of fastutil's `Object2ObjectOpenHashMap`, which `CompoundTag` keeps its
/// entries in: linear probing on `mix(hashCode)`, read from the top slot down. Insertion order
/// decides collisions, so keys are put in the order Java puts them.
fn java_order(c: &Compound) -> Vec<&(String, Tag)> {
    let home = |i: usize, n: usize| {
        let h = c.0[i].0.encode_utf16().fold(0u32, |h, u| h.wrapping_mul(31).wrapping_add(u.into()));
        let h = h.wrapping_mul(0x9e37_79b9);
        (h ^ (h >> 16)) as usize & (n - 1)
    };
    let insert = |t: &mut Vec<Option<usize>>, i: usize| {
        let n = t.len();
        let mut p = home(i, n);
        while t[p].is_some() {
            p = (p + 1) & (n - 1);
        }
        t[p] = Some(i);
    };
    // Default capacity 16 at load 0.75 gives 32 slots.
    let mut table = vec![None; 32];
    for i in 0..c.0.len() {
        insert(&mut table, i);
        let n = table.len();
        if i + 1 >= (n * 3).div_ceil(4).min(n - 1) {
            let mut bigger = vec![None; n * 2];
            table.iter().rev().flatten().for_each(|&k| insert(&mut bigger, k));
            table = bigger;
        }
    }
    table.iter().rev().flatten().map(|&i| &c.0[i]).collect()
}

pub fn write(root: &Compound) -> Vec<u8> {
    let mut out = vec![10, 0, 0];
    write_compound(&mut out, root);
    out
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    let mut b = Vec::with_capacity(s.len());
    for u in s.encode_utf16() {
        match u {
            0x01..=0x7f => b.push(u as u8),
            0 | 0x80..=0x7ff => b.extend([0xc0 | (u >> 6) as u8, 0x80 | (u & 0x3f) as u8]),
            _ => b.extend([0xe0 | (u >> 12) as u8, 0x80 | ((u >> 6) & 0x3f) as u8, 0x80 | (u & 0x3f) as u8]),
        }
    }
    let len = b.len().min(u16::MAX as usize);
    out.extend((len as u16).to_be_bytes());
    out.extend(&b[..len]);
}

fn write_compound(out: &mut Vec<u8>, c: &Compound) {
    for (k, v) in java_order(c) {
        out.push(v.id());
        write_str(out, k);
        write_payload(out, v);
    }
    out.push(0);
}

fn write_payload(out: &mut Vec<u8>, tag: &Tag) {
    let len = |out: &mut Vec<u8>, n: usize| out.extend((n as i32).to_be_bytes());
    match tag {
        Tag::Byte(v) => out.push(*v as u8),
        Tag::Short(v) => out.extend(v.to_be_bytes()),
        Tag::Int(v) => out.extend(v.to_be_bytes()),
        Tag::Long(v) => out.extend(v.to_be_bytes()),
        Tag::Float(v) => out.extend(v.to_be_bytes()),
        Tag::Double(v) => out.extend(v.to_be_bytes()),
        Tag::ByteArray(v) => {
            len(out, v.len());
            out.extend(v);
        }
        Tag::String(v) => write_str(out, v),
        Tag::List(id, v) => {
            out.push(if v.is_empty() { 0 } else { *id });
            len(out, v.len());
            v.iter().for_each(|t| write_payload(out, t));
        }
        Tag::Compound(c) => write_compound(out, c),
        Tag::IntArray(v) => {
            len(out, v.len());
            v.iter().for_each(|x| out.extend(x.to_be_bytes()));
        }
        Tag::LongArray(v) => {
            len(out, v.len());
            v.iter().for_each(|x| out.extend(x.to_be_bytes()));
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    depth: u32,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let (a, rest) = self.b.split_at_checked(n)?;
        self.b = rest;
        Some(a)
    }
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }
    fn len(&mut self) -> Option<usize> {
        usize::try_from(i32::from_be_bytes(self.array()?)).ok()
    }
    fn string(&mut self) -> Option<String> {
        let n = u16::from_be_bytes(self.array()?) as usize;
        let b = self.take(n)?;
        let mut units = Vec::with_capacity(n);
        let mut i = 0;
        while i < b.len() {
            let c = b[i] as u16;
            let next = |k: usize| b.get(i + k).map(|&x| (x & 0x3f) as u16);
            let (u, n) = if c < 0x80 {
                (c, 1)
            } else if c >> 5 == 6 {
                (((c & 0x1f) << 6) | next(1)?, 2)
            } else {
                (((c & 0x0f) << 12) | (next(1)? << 6) | next(2)?, 3)
            };
            units.push(u);
            i += n;
        }
        Some(String::from_utf16_lossy(&units))
    }
    fn payload(&mut self, id: u8) -> Option<Tag> {
        Some(match id {
            1 => Tag::Byte(self.array::<1>()?[0] as i8),
            2 => Tag::Short(i16::from_be_bytes(self.array()?)),
            3 => Tag::Int(i32::from_be_bytes(self.array()?)),
            4 => Tag::Long(i64::from_be_bytes(self.array()?)),
            5 => Tag::Float(f32::from_be_bytes(self.array()?)),
            6 => Tag::Double(f64::from_be_bytes(self.array()?)),
            7 => {
                let n = self.len()?;
                Tag::ByteArray(self.take(n)?.to_vec())
            }
            8 => Tag::String(self.string()?),
            9 => {
                let et = self.array::<1>()?[0];
                let n = self.len()?;
                self.depth += 1;
                if self.depth > 512 {
                    return None;
                }
                let mut v = Vec::with_capacity(n.min(1024));
                for _ in 0..n {
                    v.push(self.payload(et)?);
                }
                self.depth -= 1;
                Tag::List(et, v)
            }
            10 => {
                self.depth += 1;
                if self.depth > 512 {
                    return None;
                }
                let mut c = Compound::new();
                loop {
                    let t = self.array::<1>()?[0];
                    if t == 0 {
                        break;
                    }
                    let k = self.string()?;
                    let v = self.payload(t)?;
                    c.put(&k, v);
                }
                self.depth -= 1;
                // The file lists slots top down, so reversing restores which key of a collision
                // was put first, and an unchanged compound is written back in the same order.
                c.0.reverse();
                Tag::Compound(c)
            }
            11 => {
                let n = self.len()?;
                (0..n).map(|_| self.array().map(i32::from_be_bytes)).collect::<Option<Vec<_>>>().map(Tag::IntArray)?
            }
            12 => {
                let n = self.len()?;
                (0..n).map(|_| self.array().map(i64::from_be_bytes)).collect::<Option<Vec<_>>>().map(Tag::LongArray)?
            }
            _ => return None,
        })
    }
}

pub fn read(bytes: &[u8]) -> Option<Compound> {
    let mut r = Reader { b: bytes, depth: 0 };
    if r.array::<1>()?[0] != 10 {
        return None;
    }
    r.string()?;
    match r.payload(10)? {
        Tag::Compound(c) => Some(c),
        _ => None,
    }
}

// ---- what Litematica's `CompoundData` adds ----

impl Tag {
    pub fn as_i32(&self) -> Option<i32> {
        match *self {
            Tag::Float(v) => Some(v.floor() as i32),
            Tag::Double(v) => Some(v.floor() as i32),
            _ => self.as_i64().map(|v| v as i32),
        }
    }
    pub fn items(&self) -> &[Tag] {
        match self {
            Tag::List(_, v) => v,
            _ => &[],
        }
    }
    pub fn as_compound_mut(&mut self) -> Option<&mut Compound> {
        match self {
            Tag::Compound(c) => Some(c),
            _ => None,
        }
    }
}

impl Compound {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn remove(&mut self, key: &str) -> Option<Tag> {
        let i = self.0.iter().position(|(k, _)| k == key)?;
        Some(self.0.remove(i).1)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Tag> {
        self.0.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(k, _)| k.as_str())
    }
    /// `contains(key, type)`; 99 is any number.
    pub fn has(&self, key: &str, id: u8) -> bool {
        self.get(key).is_some_and(|t| if id == 99 { (1..=6).contains(&t.id()) } else { t.id() == id })
    }
    /// `containsList(key, type)`.
    pub fn has_list(&self, key: &str, id: u8) -> bool {
        matches!(self.get(key), Some(Tag::List(t, v)) if v.is_empty() || *t == id)
    }
    /// `containsLenient`.
    pub fn any(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    pub fn put_long(&mut self, key: &str, v: i64) -> &mut Self {
        self.put(key, Tag::Long(v))
    }
    pub fn put_vec3i(&mut self, key: &str, p: [i32; 3]) -> &mut Self {
        self.put(key, Tag::Compound(vec3i_tag(p)))
    }
    /// `combine`.
    pub fn combine(&mut self, other: Compound) {
        for (k, v) in other.0 {
            self.put(&k, v);
        }
    }
    /// `readBlockPos`: x, y and z as numbers.
    pub fn block_pos(&self) -> Option<[i32; 3]> {
        if !["x", "y", "z"].iter().all(|k| self.has(k, 99)) {
            return None;
        }
        Some([self.int_or("x", 0), self.int_or("y", 0), self.int_or("z", 0)])
    }
    pub fn set_block_pos(&mut self, p: [i32; 3]) {
        self.put_int("x", p[0]).put_int("y", p[1]).put_int("z", p[2]);
    }
    /// `getVec3dCodec`.
    pub fn vec3d(&self, key: &str) -> Option<[f64; 3]> {
        let v = self.list(key);
        (v.len() == 3).then(|| [v[0].as_f64(), v[1].as_f64(), v[2].as_f64()]).and_then(|[a, b, c]| Some([a?, b?, c?]))
    }
    pub fn put_vec3d(&mut self, key: &str, p: [f64; 3]) {
        self.put(key, Tag::List(6, p.map(Tag::Double).to_vec()));
    }
    /// `readBlockPosFromListTag`.
    pub fn pos_list(&self, key: &str) -> Option<[i32; 3]> {
        let v = self.list(key);
        (v.len() == 3).then(|| [v[0].as_i32(), v[1].as_i32(), v[2].as_i32()]).and_then(|[a, b, c]| Some([a?, b?, c?]))
    }
    pub fn pos_array(&self, key: &str) -> Option<[i32; 3]> {
        match self.get(key) {
            Some(Tag::IntArray(v)) if v.len() == 3 => Some([v[0], v[1], v[2]]),
            _ => None,
        }
    }
    pub fn byte_array(&self, key: &str) -> &[u8] {
        match self.get(key) {
            Some(Tag::ByteArray(v)) => v,
            _ => &[],
        }
    }
    pub fn to_game(&self) -> mod_api::Compound {
        self.0.iter().map(|(k, v)| (k.as_str().into(), tag_to_game(v))).collect()
    }
    pub fn from_game(c: &mod_api::Compound) -> Compound {
        Compound(c.iter().map(|(k, v)| (k.to_string_lossy(), tag_from_game(v))).collect())
    }
}

pub fn vec3i_tag(p: [i32; 3]) -> Compound {
    let mut c = Compound::new();
    c.set_block_pos(p);
    c
}

pub fn tag_to_game(t: &Tag) -> mod_api::Tag {
    use mod_api::Tag as G;
    match t {
        Tag::Byte(v) => G::Byte(*v),
        Tag::Short(v) => G::Short(*v),
        Tag::Int(v) => G::Int(*v),
        Tag::Long(v) => G::Long(*v),
        Tag::Float(v) => G::Float(v.to_bits()),
        Tag::Double(v) => G::Double(v.to_bits()),
        Tag::ByteArray(v) => G::ByteArray(v.clone()),
        Tag::String(v) => G::String(v.as_str().into()),
        Tag::List(_, v) => G::List(v.iter().map(tag_to_game).collect()),
        Tag::Compound(v) => G::Compound(v.to_game()),
        Tag::IntArray(v) => G::IntArray(v.clone()),
        Tag::LongArray(v) => G::LongArray(v.clone()),
    }
}

pub fn tag_from_game(t: &mod_api::Tag) -> Tag {
    use mod_api::Tag as G;
    match t {
        G::End => Tag::Byte(0),
        G::Byte(v) => Tag::Byte(*v),
        G::Short(v) => Tag::Short(*v),
        G::Int(v) => Tag::Int(*v),
        G::Long(v) => Tag::Long(*v),
        G::Float(v) => Tag::Float(f32::from_bits(*v)),
        G::Double(v) => Tag::Double(f64::from_bits(*v)),
        G::ByteArray(v) => Tag::ByteArray(v.clone()),
        G::String(v) => Tag::String(v.to_string_lossy()),
        G::List(v) => Tag::list(v.iter().map(tag_from_game).collect()),
        G::Compound(v) => Tag::Compound(Compound::from_game(v)),
        G::IntArray(v) => Tag::IntArray(v.clone()),
        G::LongArray(v) => Tag::LongArray(v.clone()),
    }
}

/// `DataFileUtils.readCompoundDataFromNbtFile`: gzip, or plain when it isn't.
pub fn read_file(path: &std::path::Path) -> Option<Compound> {
    use std::io::Read;
    let bytes = std::fs::read(path).ok()?;
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::MultiGzDecoder::new(&bytes[..]).read_to_end(&mut out).ok()?;
        read(&out)
    } else {
        read(&bytes)
    }
}

pub fn write_file(path: &std::path::Path, root: &Compound) -> std::io::Result<()> {
    use std::io::Write;
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(&write(root))?;
    std::fs::write(path, e.finish()?)
}

// --- `StringTagVisitor`
fn quoted(s: &str, out: &mut String) {
    let quote = if s.chars().find(|c| matches!(c, '"' | '\'')) == Some('"') { '\'' } else { '"' };
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(quote);
}
fn joined<T>(items: &[T], open: &str, out: &mut String, mut f: impl FnMut(&T, &mut String)) {
    out.push_str(open);
    for (i, t) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        f(t, out);
    }
}
impl Tag {
    pub fn snbt(&self, out: &mut String) {
        use std::fmt::Write;
        match self {
            Tag::Byte(v) => _ = write!(out, "{v}b"),
            Tag::Short(v) => _ = write!(out, "{v}s"),
            Tag::Int(v) => _ = write!(out, "{v}"),
            Tag::Long(v) => _ = write!(out, "{v}L"),
            Tag::Float(v) => _ = write!(out, "{v:?}f"),
            Tag::Double(v) => _ = write!(out, "{v:?}d"),
            Tag::String(_) => quoted(self.as_str().unwrap_or(""), out),
            Tag::ByteArray(v) => {
                joined(v, "[B;", out, |t, o| _ = write!(o, "{t}B"));
                out.push(']');
            }
            Tag::IntArray(v) => {
                joined(v, "[I;", out, |t, o| _ = write!(o, "{t}"));
                out.push(']');
            }
            Tag::LongArray(v) => {
                joined(v, "[L;", out, |t, o| _ = write!(o, "{t}L"));
                out.push(']');
            }
            Tag::List(..) => {
                joined(self.items(), "[", out, |t, o| t.snbt(o));
                out.push(']');
            }
            Tag::Compound(c) => c.snbt_to(out),
        }
    }
}
impl Compound {
    fn snbt_to(&self, out: &mut String) {
        let mut all: Vec<&(String, Tag)> = self.0.iter().collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        joined(&all, "{", out, |(k, t), o| {
            let plain = !k.is_empty()
                && !k.eq_ignore_ascii_case("true")
                && !k.eq_ignore_ascii_case("false")
                && k.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '.')
                && k.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c));
            if plain { o.push_str(k) } else { quoted(k, o) }
            o.push(':');
            t.snbt(o);
        });
        out.push('}');
    }
    /// `CompoundTag.toString`.
    pub fn snbt(&self) -> String {
        let mut s = String::new();
        self.snbt_to(&mut s);
        s
    }
}
