//! `LitematicaBlockStateContainer`, its bit array and palette.
use std::collections::HashMap;

use crate::nbt::{Compound, Tag};
use crate::st::{AIR, St};

#[derive(Clone)]
pub struct Container {
    pub size: [i32; 3],
    bits: u32,
    words: Vec<i64>,
    pub palette: Vec<St>,
    ids: HashMap<St, u32>,
}

fn bits_for(palette: usize) -> u32 {
    (usize::BITS - palette.saturating_sub(1).leading_zeros()).max(2)
}

impl Container {
    pub fn new(size: [i32; 3]) -> Self {
        Self::with(size, 2, None, vec![AIR])
    }

    pub fn volume(&self) -> usize {
        self.size.iter().map(|&v| v.max(0) as usize).product()
    }

    fn with(size: [i32; 3], bits: u32, words: Option<Vec<i64>>, palette: Vec<St>) -> Self {
        let volume: usize = size.iter().map(|&v| v.max(0) as usize).product();
        let need = (volume * bits as usize).div_ceil(64).max(1);
        let mut words = words.unwrap_or_default();
        if words.len() < need {
            words.resize(need, 0);
        }
        let mut c = Self { size, bits, words, palette, ids: HashMap::new() };
        c.index_palette();
        c
    }

    fn index_palette(&mut self) {
        self.ids.clear();
        for (i, &s) in self.palette.iter().enumerate() {
            self.ids.entry(s).or_insert(i as u32);
        }
    }

    /// `createFrom`: the saved palette and long array.
    pub fn from_saved(size: [i32; 3], palette: Vec<St>, words: Vec<i64>) -> Self {
        let bits = bits_for(palette.len());
        Self::with(size, bits, Some(words), if palette.is_empty() { vec![AIR] } else { palette })
    }

    /// `createContainer`: a sponge schematic's varint block data.
    pub fn from_varints(size: [i32; 3], palette: Vec<St>, data: &[u8]) -> Option<Self> {
        let bits = bits_for(palette.len());
        let mut c = Self::with(size, bits, None, palette);
        let mut at = 0;
        for i in 0..c.volume() {
            let (mut id, mut shift) = (0u32, 0);
            loop {
                let b = *data.get(at)?;
                at += 1;
                id |= u32::from(b & 0x7f) << shift;
                if b & 0x80 == 0 {
                    break;
                }
                shift += 7;
                if shift > 28 {
                    return None;
                }
            }
            c.put(i, id);
        }
        Some(c)
    }

    fn raw(&self, i: usize) -> u32 {
        let bit = i * self.bits as usize;
        let (a, off) = (bit >> 6, bit & 63);
        let end = (bit + self.bits as usize - 1) >> 6;
        let mask = (1u64 << self.bits) - 1;
        let mut v = (self.words[a] as u64) >> off;
        if end != a {
            v |= (self.words[end] as u64) << (64 - off);
        }
        (v & mask) as u32
    }

    fn put(&mut self, i: usize, id: u32) {
        let bit = i * self.bits as usize;
        let (a, off) = (bit >> 6, bit & 63);
        let end = (bit + self.bits as usize - 1) >> 6;
        let mask = (1u64 << self.bits) - 1;
        let id = u64::from(id) & mask;
        self.words[a] = ((self.words[a] as u64) & !(mask << off) | id << off) as i64;
        if end != a {
            let done = 64 - off;
            let rest = self.bits as usize - done;
            self.words[end] = ((self.words[end] as u64) >> rest << rest | id >> done) as i64;
        }
    }

    pub fn index(&self, x: i32, y: i32, z: i32) -> usize {
        (y as usize * self.size[2] as usize + z as usize) * self.size[0] as usize + x as usize
    }

    pub fn at(&self, i: usize) -> St {
        self.palette.get(self.raw(i) as usize).copied().unwrap_or(AIR)
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> St {
        self.at(self.index(x, y, z))
    }

    /// Air outside.
    pub fn get_or_air(&self, [x, y, z]: [i32; 3]) -> St {
        let s = self.size;
        if x < 0 || y < 0 || z < 0 || x >= s[0] || y >= s[1] || z >= s[2] { AIR } else { self.get(x, y, z) }
    }

    pub fn id_for(&mut self, s: St) -> u32 {
        if let Some(&id) = self.ids.get(&s) {
            return id;
        }
        let id = self.palette.len() as u32;
        self.palette.push(s);
        self.ids.insert(s, id);
        if id >> self.bits != 0 {
            let old = self.clone();
            self.bits += 1;
            self.words = vec![0; (self.volume() * self.bits as usize).div_ceil(64).max(1)];
            for i in 0..self.volume() {
                self.put(i, old.raw(i));
            }
        }
        id
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, s: St) {
        let id = self.id_for(s);
        self.put(self.index(x, y, z), id);
    }

    /// How often each palette entry is used, as (state, count) without repeats.
    pub fn counts(&self) -> Vec<(St, u64)> {
        let mut n = vec![0u64; self.palette.len().max(1 << self.bits)];
        for i in 0..self.volume() {
            n[self.raw(i) as usize] += 1;
        }
        let mut out: Vec<(St, u64)> = Vec::new();
        for (i, &s) in self.palette.iter().enumerate() {
            match out.iter_mut().find(|(o, _)| *o == s) {
                Some(o) => o.1 += n[i],
                None => out.push((s, n[i])),
            }
        }
        out
    }

    pub fn palette_nbt(&self) -> Tag {
        Tag::List(10, self.palette.iter().map(|s| Tag::Compound(s.to_nbt())).collect())
    }

    pub fn words(&self) -> &[i64] {
        &self.words
    }

    /// `replaceBlock`-style changes: every palette entry through `f`.
    pub fn map_palette(&mut self, f: impl Fn(St) -> St) {
        self.palette.iter_mut().for_each(|s| *s = f(*s));
        self.index_palette();
    }
}

/// A palette list from a file, already at the game's version.
pub fn palette_from(list: &[Compound]) -> Vec<St> {
    list.iter().map(St::from_nbt).collect()
}
