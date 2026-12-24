//! `WorldSchematic`: the chunks the placements fill, built by worker threads.
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use crate::nbt::Compound;
use crate::placement::Placement;
use crate::placing::{self, Opts, Replace, Turn};
use crate::pos::{C, P, chunk};
use crate::st::{AIR, St};

type Section = Box<[St; 4096]>;

pub struct SChunk {
    pub at: C,
    pub min_y: i32,
    pub sections: Vec<Option<Section>>,
    pub tiles: HashMap<P, Compound>,
    pub entities: Vec<Compound>,
    pub created: i64,
}

impl SChunk {
    pub fn new(at: C, min_y: i32, max_y: i32) -> Self {
        let n = ((max_y - min_y + 1) >> 4).max(0) as usize;
        Self { at, min_y, sections: (0..n).map(|_| None).collect(), tiles: HashMap::new(), entities: vec![], created: crate::schematic::now_ms() }
    }
    fn idx(p: P) -> usize {
        ((p[1] & 15) << 8 | (p[2] & 15) << 4 | (p[0] & 15)) as usize
    }
    pub fn get(&self, p: P) -> St {
        let i = (p[1] - self.min_y) >> 4;
        if i < 0 {
            return AIR;
        }
        self.sections.get(i as usize).and_then(|s| s.as_ref()).map_or(AIR, |s| s[Self::idx(p)])
    }
    pub fn set(&mut self, p: P, s: St) {
        let i = (p[1] - self.min_y) >> 4;
        if i < 0 || i as usize >= self.sections.len() {
            return;
        }
        let slot = &mut self.sections[i as usize];
        if slot.is_none() {
            if s.is_air() {
                return;
            }
            *slot = Some(Box::new([AIR; 4096]));
        }
        slot.as_mut().unwrap()[Self::idx(p)] = s;
    }
    pub fn is_empty(&self) -> bool {
        self.sections.iter().all(|s| s.is_none())
    }
}

struct Job {
    at: C,
    turn: u64,
    y: (i32, i32),
    placements: Vec<Placement>,
    opts: Opts,
    replace: Replace,
}

/// `PlacementManagerTaskRebuild`.
fn build(j: &Job) -> SChunk {
    let mut c = SChunk::new(j.at, j.y.0, j.y.1);
    for pl in &j.placements {
        for (name, bb) in placing::regions_in(pl, j.at) {
            let s = pl.schematic.read().unwrap_or_else(|e| e.into_inner());
            let (Some(region), Some(sub)) = (s.regions.get(&name), pl.subs.get(&name)) else { continue };
            let t = Turn::new(pl, sub, region);
            placing::blocks_in(region, &t, &bb, j.opts, &mut |p, st, te| {
                if !j.replace.allows(c.get(p), st) {
                    return;
                }
                c.set(p, st);
                c.tiles.remove(&p);
                if let Some(te) = te {
                    c.tiles.insert(p, te);
                }
            });
            if !pl.ignore_entities && !sub.ignore_entities {
                c.entities.extend(placing::entities_in(region, pl, sub, Some(j.at), &|_| true));
            }
        }
    }
    c
}

pub struct SchematicWorld {
    pub chunks: HashMap<C, Arc<SChunk>>,
    pub min_y: i32,
    pub max_y: i32,
    /// Chunks whose content changed since the renderer last looked.
    pub changed: Vec<C>,
    /// Newest job of each chunk still being built.
    pending: HashMap<C, u64>,
    turn: u64,
    pool: Option<(Sender<Job>, Receiver<(u64, SChunk)>)>,
    threads: i32,
}

impl Default for SchematicWorld {
    fn default() -> Self {
        Self { chunks: HashMap::new(), min_y: -64, max_y: 319, changed: vec![], pending: HashMap::new(), turn: 0, pool: None, threads: 0 }
    }
}

impl SchematicWorld {
    pub fn get(&self, p: P) -> St {
        self.chunks.get(&chunk(p)).map_or(AIR, |c| c.get(p))
    }
    pub fn tile(&self, p: P) -> Option<&Compound> {
        self.chunks.get(&chunk(p))?.tiles.get(&p)
    }
    /// The entities standing in the box, their data in world positions.
    pub fn entities_in(&self, b: &crate::pos::Bb) -> Vec<Compound> {
        b.chunks()
            .filter_map(|c| self.chunks.get(&c))
            .flat_map(|c| c.entities.iter())
            .filter(|n| n.vec3d("Pos").is_some_and(|p| b.contains(p.map(|v| v.floor() as i32))))
            .cloned()
            .collect()
    }
    pub fn has(&self, c: C) -> bool {
        self.chunks.contains_key(&c)
    }
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }
    pub fn is_pending(&self, c: C) -> bool {
        self.pending.contains_key(&c)
    }
    pub fn unload(&mut self, c: C) {
        self.pending.remove(&c);
        if self.chunks.remove(&c).is_some() {
            self.changed.push(c);
        }
    }
    pub fn clear(&mut self) {
        self.pending.clear();
        self.changed.extend(self.chunks.keys().copied());
        self.chunks.clear();
    }
    pub fn rebuild(&mut self, at: C, placements: Vec<Placement>) {
        use crate::cfg::Get;
        let threads = crate::options::generic::PLACEMENT_MANAGER_THREAD_COUNT.i().max(1);
        if self.pool.is_none() || self.threads != threads {
            self.threads = threads;
            self.pool = Some(pool(threads));
        }
        self.turn += 1;
        self.pending.insert(at, self.turn);
        let job = Job { at, turn: self.turn, y: (self.min_y, self.max_y), placements, opts: Opts { persistent_leaves: false, ..Opts::read() }, replace: Replace::read(&crate::options::generic::PLACEMENT_REPLACE_BEHAVIOR) };
        let _ = self.pool.as_ref().unwrap().0.send(job);
    }
    /// Takes in the finished chunks.
    pub fn poll(&mut self) {
        let Some((_, rx)) = &self.pool else { return };
        while let Ok((turn, c)) = rx.try_recv() {
            let at = c.at;
            if self.pending.get(&at) == Some(&turn) {
                self.pending.remove(&at);
                self.chunks.insert(at, Arc::new(c));
                self.changed.push(at);
            }
        }
    }
}

/// `TemporaryWorldManager` with the schematic placed at its corner: a world for one conversion.
pub fn temporary(s: crate::schematic::SchRef) -> SchematicWorld {
    use crate::options::generic as g;
    let corner = crate::pos::enclosing(Placement::temporary(&s, [0; 3]).boxes(crate::placement::Req::Any).iter().map(|b| &b.1)).map_or([0; 3], |c| c.0);
    let pl = Placement::temporary(&s, crate::pos::sub([0; 3], corner));
    let mut w = SchematicWorld::default();
    for c in pl.chunks(crate::placement::Req::Any) {
        let j = Job { at: c, turn: 0, y: (w.min_y, w.max_y), placements: vec![pl.clone()], opts: Opts::read(), replace: Replace::read(&g::PLACEMENT_REPLACE_BEHAVIOR) };
        w.chunks.insert(c, Arc::new(build(&j)));
    }
    w
}
fn pool(n: i32) -> (Sender<Job>, Receiver<(u64, SChunk)>) {
    let (tx, jobs) = channel::<Job>();
    let (done, rx) = channel();
    let jobs = Arc::new(Mutex::new(jobs));
    for i in 0..n {
        let (jobs, done) = (jobs.clone(), done.clone());
        let _ = std::thread::Builder::new().name(format!("Litematica Placement Manager {}", i + 1)).spawn(move || {
            loop {
                let job = jobs.lock().unwrap_or_else(|e| e.into_inner()).recv();
                let Ok(job) = job else { return };
                let c = build(&job);
                if done.send((job.turn, c)).is_err() {
                    return;
                }
            }
        });
    }
    (tx, rx)
}
