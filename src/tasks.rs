//! `scheduler/`: work spread over ticks. In singleplayer the direct tasks run on the integrated
//! server, everything else on the client.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use mod_api::LevelRef;

use crate::app;
use crate::cfg::Get;
use crate::msg::{self, Kind as Msg};
use crate::native_api::{self, Native};
use crate::options::{generic as g, info_overlays as io};
use crate::placement::{Placement, Req};
use crate::placing::{self, Opts, Replace, Turn};
use crate::pos::{self, Bb, C, LayerRange, P, SelBox};
use crate::schematic::world_ops::{Ghost, Live, SaveInfo, shared};
use crate::schematic::{SchRef, Schematic, now_ms};
use crate::st::{AIR, St};

mod commands;
pub use commands::CommandPaste;

/// What a task's listener is told.
pub struct Outcome {
    pub finished: bool,
    /// The schematic a save made.
    pub schematic: Option<SchRef>,
}
pub type Listener = Box<dyn FnOnce(&mut dyn Native, Outcome) + Send>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Save,
    Fill,
    Delete,
    Paste,
    PasteCommand,
    PasteFile,
    DeleteBlocks,
    Count,
}

pub struct Save {
    schematic: Schematic,
    boxes: Vec<SelBox>,
    file: Option<(std::path::PathBuf, String)>,
    info: SaveInfo,
    replace_file: bool,
    seen: HashSet<u128>,
}
pub struct Fill {
    state: St,
    replace: Option<St>,
    entities: bool,
    delete: bool,
}
pub struct Paste {
    list: Vec<Placement>,
    per_chunk: HashMap<C, Vec<usize>>,
    range: LayerRange,
    replace: Replace,
    rendered_only: bool,
}
/// `PlacementDeletionMode` by its config name.
pub struct DeleteBlocks {
    list: Vec<Placement>,
    range: LayerRange,
    mode: String,
    count: i64,
}
enum Work {
    Save(Box<Save>),
    Fill(Fill),
    Paste(Paste),
    Commands(Box<CommandPaste>),
    DeleteBlocks(DeleteBlocks),
    Count(Box<dyn Count>),
}
/// The material list's counters.
pub trait Count: Send {
    fn chunk(&mut self, game: &mut dyn Native, c: C, boxes: &[Bb]);
    fn done(self: Box<Self>, game: &mut dyn Native, finished: bool);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Init,
    Probe,
    Chunks,
    Blocks,
    Entities,
    Finished,
}
/// `TaskProcessChunkMultiPhase`.
struct Phases {
    phase: Phase,
    chunk: Option<C>,
    at: Option<Bb>,
    world_edit: bool,
    limit: i32,
    chunks_done: i32,
    sent: i32,
    probe_until: Instant,
    feedback: bool,
    queue: VecDeque<String>,
}

pub struct Task {
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    server: bool,
    interval: i32,
    counter: i32,
    print: bool,
    finished: bool,
    boxes: HashMap<C, Vec<Bb>>,
    pending: Vec<C>,
    work: Work,
    phases: Phases,
    listener: Option<Listener>,
}

#[derive(Default)]
struct Scheduler {
    client: Vec<Task>,
    server: Vec<Task>,
    new_client: Vec<Task>,
    new_server: Vec<Task>,
    /// Server tasks that ended: their messages and listeners run on the client.
    ended: Vec<Task>,
    /// Asked for by the task manager's screen.
    remove: Vec<u64>,
    remove_all: bool,
}
static TASKS: Mutex<Option<Scheduler>> = Mutex::new(None);
fn with<T>(f: impl FnOnce(&mut Scheduler) -> T) -> T {
    f(TASKS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Scheduler::default))
}

/// A task as the HUD and the task manager see it, also while it is running.
#[derive(Clone)]
pub struct Shown {
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    pub server: bool,
    pub lines: Vec<String>,
}
static SHOWN: Mutex<Vec<Shown>> = Mutex::new(Vec::new());
pub fn shown() -> Vec<Shown> {
    SHOWN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
/// `updateInfoHudLinesPendingChunks`.
pub fn pending_lines(name: &str, pending: impl Iterator<Item = C>, player: P) -> Vec<String> {
    let mut list: Vec<C> = pending.collect();
    if list.is_empty() {
        return vec![];
    }
    by_distance(&mut list, player);
    let mut lines = vec![format!("§f§l{}§r", tr!("litematica.gui.label.task.title.remaining_chunks", name, list.len()))];
    if !g::OBFUSCATE_COORDINATES.on() {
        for c in list.iter().take(io::INFO_HUD_MAX_LINES.i().max(0) as usize) {
            lines.push(tr!("litematica.gui.label.task.remaining_chunks_entry", c.0, c.1, c.0 << 4, c.1 << 4));
        }
    }
    lines
}
fn unshow(id: u64) {
    SHOWN.lock().unwrap_or_else(|e| e.into_inner()).retain(|s| s.id != id);
}
pub fn has(kinds: &[Kind]) -> bool {
    shown().iter().any(|s| kinds.contains(&s.kind))
}
pub fn remove(id: u64) {
    with(|s| s.remove.push(id));
}
/// `clearTasks` on both schedulers.
pub fn clear() {
    with(|s| {
        for mut t in s.client.drain(..).chain(s.server.drain(..)).collect::<Vec<_>>() {
            t.finished = false;
            s.ended.push(t);
        }
        for t in s.new_client.drain(..).chain(s.new_server.drain(..)) {
            unshow(t.id);
        }
        s.remove_all = true;
    });
}

static PLAYER: Mutex<P> = Mutex::new([0; 3]);
/// The client's dimension, and whether the integrated server is the world behind it.
static DIMENSION: Mutex<String> = Mutex::new(String::new());
static INTEGRATED: AtomicBool = AtomicBool::new(false);
pub fn integrated() -> bool {
    INTEGRATED.load(Relaxed)
}

/// `ChunkPosComparator`, closest first.
fn by_distance(list: &mut [C], from: P) {
    let d = |c: &C| {
        let (x, z) = (f64::from((c.0 << 4) - from[0]), f64::from((c.1 << 4) - from[2]));
        x * x + z * z
    };
    list.sort_by(|a, b| d(a).total_cmp(&d(b)));
}

/// `areSurroundingChunksLoaded`.
fn loaded(a: &app::App, c: C, r: i32) -> bool {
    (c.0 - r..=c.0 + r).all(|x| (c.1 - r..=c.1 + r).all(|z| a.env.loaded.contains(&(x, z))))
}

impl Task {
    fn new(kind: Kind, name: &str, server: bool, work: Work, limit: i32) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let t = Self {
            id: NEXT.fetch_add(1, Relaxed),
            kind,
            name: name.into(),
            server,
            interval: 1,
            counter: 0,
            print: true,
            finished: false,
            boxes: HashMap::new(),
            pending: vec![],
            work,
            phases: Phases {
                phase: Phase::Init,
                chunk: None,
                at: None,
                world_edit: g::COMMAND_USE_WORLDEDIT.on(),
                limit,
                chunks_done: 0,
                sent: 0,
                probe_until: Instant::now(),
                feedback: false,
                queue: VecDeque::new(),
            },
            listener: None,
        };
        SHOWN.lock().unwrap_or_else(|e| e.into_inner()).push(Shown { id: t.id, kind, name: t.name.clone(), server, lines: vec![] });
        t
    }
    pub fn save(schematic: Schematic, boxes: Vec<SelBox>, info: SaveInfo, file: Option<(std::path::PathBuf, String)>, replace_file: bool) -> Self {
        let mut t = Self::new(
            Kind::Save,
            &tr!("litematica.gui.label.task_name.save_schematic"),
            integrated(),
            Work::Save(Box::new(Save { schematic, boxes: boxes.clone(), file, info, replace_file, seen: HashSet::new() })),
            16,
        );
        t.per_chunk(&boxes, None);
        t
    }
    pub fn fill(boxes: &[SelBox], state: St, replace: Option<St>, entities: bool) -> Self {
        Self::filling(boxes, Fill { state, replace, entities, delete: false })
    }
    pub fn delete(boxes: &[SelBox], entities: bool) -> Self {
        Self::filling(boxes, Fill { state: AIR, replace: None, entities, delete: true })
    }
    fn filling(boxes: &[SelBox], f: Fill) -> Self {
        let (kind, name) = if f.delete { (Kind::Delete, tr!("litematica.gui.label.task_name.delete")) } else { (Kind::Fill, tr!("litematica.gui.label.task_name.fill")) };
        let mut t = Self::new(kind, &name, integrated(), Work::Fill(f), g::COMMAND_LIMIT.i());
        if g::COMMAND_FILL_NO_CHUNK_CLAMP.on() {
            let (lo, hi) = app::world_y();
            for b in boxes.iter().filter_map(SelBox::bb) {
                if let Some(c) = b.clamp_y(lo, hi) {
                    t.boxes.entry(pos::chunk(b.min)).or_default().push(c);
                }
            }
            t.take_chunks();
        } else {
            t.per_chunk(boxes, None);
        }
        t
    }
    pub fn paste(list: Vec<Placement>, range: LayerRange) -> Self {
        let work = Paste {
            list,
            per_chunk: HashMap::new(),
            range,
            replace: Replace::read(&g::PASTE_REPLACE_BEHAVIOR),
            rendered_only: g::PASTE_LAYER_BEHAVIOR.s() == "rendered_only",
        };
        Self::new(Kind::Paste, &tr!("litematica.gui.label.task_name.paste"), true, Work::Paste(work), 16)
    }
    /// The paste sent as commands, or written into command files.
    pub fn paste_commands(list: Vec<Placement>, range: LayerRange, changed_only: bool, to_file: bool) -> Self {
        let kind = if to_file { Kind::PasteFile } else { Kind::PasteCommand };
        let limit = if to_file { commands::FILE_LINES } else { g::COMMAND_LIMIT.i() };
        Self::new(kind, &tr!("litematica.gui.label.task_name.paste"), false, Work::Commands(Box::new(CommandPaste::new(list, range, changed_only, to_file))), limit)
    }
    pub fn delete_blocks(list: Vec<Placement>, mode: &str, range: LayerRange) -> Self {
        Self::new(Kind::DeleteBlocks, "Delete Blocks", integrated(), Work::DeleteBlocks(DeleteBlocks { list, range, mode: mode.into(), count: 0 }), 16)
    }
    pub fn count(name: &str, boxes: &[SelBox], range: Option<&LayerRange>, work: Box<dyn Count>) -> Self {
        let mut t = Self::new(Kind::Count, name, false, Work::Count(work), 16);
        t.per_chunk(boxes, range);
        t
    }
    pub fn quiet(mut self) -> Self {
        self.print = false;
        self
    }
    pub fn then(mut self, f: Listener) -> Self {
        self.listener = Some(f);
        self
    }
    /// `scheduleTask`.
    pub fn start(mut self, interval: i32) {
        self.interval = interval;
        with(|s| if self.server { s.new_server.push(self) } else { s.new_client.push(self) });
    }

    // --- `TaskProcessChunkBase`
    fn per_chunk(&mut self, boxes: &[SelBox], range: Option<&LayerRange>) {
        let (lo, hi) = app::world_y();
        for b in boxes.iter().filter_map(SelBox::bb) {
            let Some(b) = range.map_or(Some(b), |r| r.clamp(&b)).and_then(|b| b.clamp_y(lo, hi)) else { continue };
            for c in b.chunks() {
                if let Some(part) = b.in_chunk(c) {
                    self.boxes.entry(c).or_default().push(part);
                }
            }
        }
        self.take_chunks();
    }
    fn placement_boxes(&mut self, list: &[Placement], range: &LayerRange) -> Vec<(C, usize)> {
        let (lo, hi) = app::world_y();
        let mut out = vec![];
        for (i, pl) in list.iter().enumerate() {
            for c in pl.chunks(Req::Placement) {
                let parts: Vec<Bb> = pl.boxes_in_chunk(c, Req::Placement).into_iter().filter_map(|(_, b)| range.clamp(&b)?.clamp_y(lo, hi)).collect();
                if !parts.is_empty() {
                    self.boxes.entry(c).or_default().extend(parts);
                    out.push((c, i));
                }
            }
        }
        self.take_chunks();
        out
    }
    fn take_chunks(&mut self) {
        self.pending = self.boxes.keys().copied().collect();
        self.sort();
    }
    fn sort(&mut self) {
        if !self.pending.is_empty() {
            by_distance(&mut self.pending, *PLAYER.lock().unwrap());
            self.update_lines();
        }
    }
    fn update_lines(&self) {
        let lines = pending_lines(&self.name, self.pending.iter().copied(), *PLAYER.lock().unwrap());
        if let Some(s) = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().find(|s| s.id == self.id) {
            s.lines = lines;
        }
    }

    fn init(&mut self, game: &mut dyn Native) {
        match &mut self.work {
            Work::Paste(p) => {
                let (list, range) = (p.list.clone(), p.range.clone());
                let parts = self.placement_boxes(&list, &range);
                if let Work::Paste(p) = &mut self.work {
                    for (c, i) in parts {
                        p.per_chunk.entry(c).or_default().push(i);
                    }
                }
            }
            Work::Commands(p) => {
                let (list, range) = (p.list.clone(), p.range.clone());
                self.placement_boxes(&list, &range);
                self.neighbors_off(game);
            }
            Work::DeleteBlocks(d) => {
                let (list, range) = (d.list.clone(), d.range.clone());
                self.neighbors_off(game);
                self.placement_boxes(&list, &range);
            }
            Work::Fill(_) => self.neighbors_off(game),
            Work::Save(_) | Work::Count(_) => {}
        }
    }
    fn neighbors_off(&mut self, game: &mut dyn Native) {
        if self.phases.world_edit {
            self.send(game, "/perf neighbors off");
        }
    }
    fn send(&mut self, game: &mut dyn Native, command: &str) {
        self.phases.sent += 1;
        if let Work::Commands(p) = &mut self.work
            && p.file.is_some()
        {
            if !p.write(command) {
                self.phases.phase = Phase::Finished;
                self.finished = true;
            }
            return;
        }
        // A server task's commands go out with the client's next tick.
        if self.server {
            with_commands(|c| c.push(command.into()));
        } else {
            let _ = game.host_mut().send_chat(&format!("/{command}"));
        }
    }

    fn can_process(&self, c: C) -> bool {
        let a = app::lock();
        match &self.work {
            Work::Save(s) if s.info.from_schematic_world => a.manager.world.has(c),
            Work::Save(_) if !self.server => {
                let ready = loaded(&a, c, 0);
                drop(a);
                crate::servux::chunk_ready(c, ready, || {
                    let Work::Save(s) = &self.work else { unreachable!() };
                    let parts = s.boxes.iter().filter_map(|b| b.bb()?.in_chunk(c));
                    parts.fold((319, -60), |(lo, hi), b| (lo.min(b.min[1]), hi.max(b.max[1])))
                })
            }
            Work::Save(_) | Work::Fill(_) | Work::Count(_) => loaded(&a, c, 0),
            Work::Paste(_) | Work::Commands(_) => a.manager.settled(c) && loaded(&a, c, 1),
            Work::DeleteBlocks(_) => a.manager.world.has(c) && loaded(&a, c, 1),
        }
    }

    /// True once there is nothing left.
    fn execute(&mut self, game: &mut dyn Native, level: Option<LevelRef>) -> bool {
        match &self.work {
            Work::Save(_) | Work::Count(_) => self.all_pending(game, level),
            Work::Paste(_) => self.paste_direct(game, level),
            Work::Fill(_) | Work::DeleteBlocks(_) | Work::Commands(_) => self.multi_phase(game, level),
        }
    }
    fn all_pending(&mut self, game: &mut dyn Native, level: Option<LevelRef>) -> bool {
        let mut done = 0;
        for c in self.pending.clone() {
            if !self.can_process(c) {
                continue;
            }
            match &mut self.work {
                Work::Save(s) => {
                    if s.info.from_schematic_world {
                        let a = app::lock();
                        s.schematic.take_chunk(&mut Ghost(&a.manager.world), c, &s.boxes, s.info, &mut s.seen);
                    } else {
                        let Some(level) = level.or_else(|| game.host().client_session().client_level()) else { continue };
                        let max_y = app::world_y().1;
                        s.schematic.take_chunk(&mut Live { game: &mut *game, level, max_y }, c, &s.boxes, s.info, &mut s.seen);
                        crate::servux::chunk_saved(c);
                    }
                }
                Work::Count(n) => n.chunk(game, c, self.boxes.get(&c).map_or(&[], |b| b)),
                _ => {}
            }
            self.pending.retain(|p| *p != c);
            done += 1;
        }
        if done > 0 {
            self.update_lines();
        }
        self.finished = self.pending.is_empty();
        self.finished
    }

    // --- `TaskPasteSchematicPerChunkDirect`
    fn paste_direct(&mut self, game: &mut dyn Native, level: Option<LevelRef>) -> bool {
        let Some(level) = level else { return true };
        let (tick, start) = (game.server_tick_time(), Instant::now());
        self.sort();
        for c in self.pending.clone() {
            if tick + start.elapsed().as_nanos() as i64 >= 60_000_000 {
                break;
            }
            if !self.can_process(c) {
                continue;
            }
            let Work::Paste(p) = &mut self.work else { unreachable!() };
            let list = p.per_chunk.remove(&c).unwrap_or_default();
            let left: Vec<usize> = list.into_iter().filter(|i| !place(game, level, c, &p.list[*i], p.replace, p.rendered_only)).collect();
            if left.is_empty() {
                self.pending.retain(|p| *p != c);
            } else {
                p.per_chunk.insert(c, left);
            }
        }
        if self.pending.is_empty() {
            self.finished = true;
            return true;
        }
        self.update_lines();
        false
    }

    // --- `TaskProcessChunkMultiPhase`
    fn multi_phase(&mut self, game: &mut dyn Native, level: Option<LevelRef>) -> bool {
        let start = Instant::now();
        self.phases.sent = 0;
        self.phases.chunks_done = 0;
        if self.phases.phase == Phase::Init {
            if g::COMMAND_DISABLE_FEEDBACK.on() {
                self.send(game, "gamerule send_command_feedback");
                self.phases.probe_until = Instant::now() + Duration::from_secs(2);
                self.phases.phase = Phase::Probe;
            } else {
                self.phases.feedback = false;
                self.phases.phase = Phase::Chunks;
            }
        }
        if self.phases.phase == Phase::Probe {
            if Instant::now() > self.phases.probe_until {
                self.phases.feedback = false;
                self.phases.phase = Phase::Chunks;
            }
            return false;
        }
        if self.phases.chunk.is_some_and(|c| !self.can_process(c)) {
            return false;
        }
        let (mut sent, mut chunks) = (-1, -1);
        while self.phases.sent < self.phases.limit && (self.phases.sent > sent || self.phases.chunks_done != chunks) {
            if start.elapsed() >= Duration::from_millis(25) {
                break;
            }
            sent = self.phases.sent;
            chunks = self.phases.chunks_done;
            if self.phases.phase == Phase::Chunks {
                self.next_chunk(game, level);
            }
            if self.phases.phase == Phase::Blocks {
                if matches!(self.work, Work::Commands(_)) { self.paste_blocks(game) } else { self.send_queued(game) }
            }
            if self.phases.phase == Phase::Entities {
                self.paste_entities(game);
            }
            if self.phases.phase == Phase::Finished {
                return true;
            }
        }
        if self.phases.chunks_done > 0 {
            self.update_lines();
        }
        false
    }
    fn next_chunk(&mut self, game: &mut dyn Native, level: Option<LevelRef>) {
        if self.pending.is_empty() {
            self.phases.phase = Phase::Finished;
            self.finished = true;
            return;
        }
        self.sort();
        let c = self.pending[0];
        if !self.can_process(c) {
            return;
        }
        self.phases.chunk = Some(c);
        let boxes = self.boxes.get(&c).cloned().unwrap_or_default();
        match (&mut self.work, level) {
            (Work::Commands(_), _) => self.next_box(game, c),
            (Work::Fill(f), Some(level)) => {
                for b in &boxes {
                    f.direct(game, level, b);
                }
                self.chunk_done(c);
            }
            (Work::Fill(f), None) => {
                for b in &boxes {
                    f.queue(game, b, self.phases.world_edit, &mut self.phases.queue);
                }
                self.phases.phase = Phase::Blocks;
            }
            (Work::DeleteBlocks(d), level) => {
                let we = self.phases.world_edit;
                for b in &boxes {
                    match level {
                        Some(l) => game.discard_entities(l, b),
                        None => self.phases.queue.push_back(kill(b)),
                    }
                    d.remove_in(game, level, b, we, &mut self.phases.queue);
                }
                if level.is_some() { self.chunk_done(c) } else { self.phases.phase = Phase::Blocks }
            }
            _ => {}
        }
    }
    fn chunk_done(&mut self, c: C) {
        self.boxes.remove(&c);
        self.pending.retain(|p| *p != c);
        self.phases.chunk = None;
        self.phases.chunks_done += 1;
        self.phases.phase = Phase::Chunks;
    }
    fn send_queued(&mut self, game: &mut dyn Native) {
        while self.phases.sent < self.phases.limit
            && let Some(c) = self.phases.queue.pop_front()
        {
            self.send(game, &c);
        }
        if self.phases.queue.is_empty()
            && let Some(c) = self.phases.chunk
        {
            self.chunk_done(c);
        }
    }

    /// `onStop`, on the client.
    fn stop(mut self, game: &mut dyn Native) {
        let mut outcome = Outcome { finished: self.finished, schematic: None };
        let in_world = game.host().client_session().client_level().is_some();
        match std::mem::replace(&mut self.work, Work::Fill(Fill { state: AIR, replace: None, entities: false, delete: false })) {
            Work::Save(s) => outcome.schematic = s.stop(self.finished, self.print),
            Work::Fill(f) => {
                match (self.finished, f.delete) {
                    (true, false) if self.print => msg::gui(Msg::Success, tr!("litematica.message.area_filled")),
                    (true, true) if self.print => msg::gui(Msg::Success, tr!("litematica.message.area_cleared")),
                    (true, _) => {}
                    (false, false) => msg::gui(Msg::Error, tr!("litematica.message.area_fill_fail")),
                    (false, true) => msg::gui(Msg::Error, tr!("litematica.message.error.area_deletion_aborted")),
                }
                self.end_commands(game, in_world);
            }
            Work::Paste(_) => {
                if self.finished {
                    msg::gui_or_bar(Msg::Success, tr!("litematica.message.schematic_pasted"));
                } else {
                    msg::gui_or_bar(Msg::Error, tr!("litematica.message.error.schematic_paste_failed"));
                }
            }
            Work::Commands(mut p) => {
                if !self.finished {
                    msg::gui_or_bar(Msg::Error, tr!("litematica.message.error.schematic_paste_failed"));
                } else if self.print {
                    msg::gui_or_bar(Msg::Info, p.message(self.phases.world_edit));
                }
                // The end commands never reach the file: the Java has closed it by then.
                p.close();
                if p.file.is_none() {
                    self.end_commands(game, in_world);
                }
            }
            Work::DeleteBlocks(d) => {
                if self.finished {
                    msg::gui_or_bar(Msg::Success, format!("Deleted {} blocks", d.count));
                } else {
                    msg::gui_or_bar(Msg::Error, "Deletion task failed".into());
                }
                self.end_commands(game, in_world);
            }
            Work::Count(n) => n.done(game, self.finished && in_world),
        }
        unshow(self.id);
        if let Some(l) = self.listener.take() {
            l(game, outcome);
        }
    }
    fn end_commands(&mut self, game: &mut dyn Native, in_world: bool) {
        self.server = false;
        if in_world {
            if self.phases.world_edit {
                self.send(game, "/perf neighbors on");
            }
            if self.phases.feedback {
                self.send(game, "gamerule send_command_feedback true");
            }
        }
    }
}

impl Save {
    fn stop(mut self: Box<Self>, finished: bool, print: bool) -> Option<SchRef> {
        if !finished {
            msg::show(Msg::Warning, tr!("litematica.message.error.schematic_save_interrupted"));
            return None;
        }
        let time = now_ms();
        let s = &mut self.schematic;
        s.meta.created = time;
        s.meta.modified = time;
        s.meta.blocks = s.blocks_read;
        if let Some((dir, name)) = &self.file {
            if s.write_to_file(dir, name, self.replace_file) {
                if print {
                    msg::show(Msg::Success, tr!("litematica.message.schematic_saved_as", name));
                }
            } else {
                msg::show(Msg::Error, tr!("litematica.message.error.schematic_save_failed", name));
            }
            return Some(shared(self.schematic));
        }
        let name = s.meta.name.clone();
        let r = shared(self.schematic);
        app::lock().manager.add_schematic(r.clone(), true);
        if print {
            msg::show(Msg::Success, tr!("litematica.message.in_memory_schematic_created", name));
        }
        Some(r)
    }
}

/// `kill` for everything but players in a box.
fn kill(b: &Bb) -> String {
    let [x, y, z] = b.min;
    let d = pos::sub(b.max, b.min);
    let c = format!("kill @e[type=!player,x={x},y={y},z={z},dx={},dy={},dz={}]", d[0] + 1, d[1] + 1, d[2] + 1);
    match crate::tweaks::get() {
        Some(t) => (t.remove_entities)(c),
        None => c,
    }
}
pub(crate) fn strict() -> &'static str {
    if g::COMMAND_USE_STRICT.on() { " strict" } else { "" }
}

impl Fill {
    fn direct(&self, game: &mut dyn Native, level: LevelRef, b: &Bb) {
        if self.entities {
            game.discard_entities(level, b);
        }
        for z in b.min[2]..=b.max[2] {
            for x in b.min[0]..=b.max[0] {
                for y in (b.min[1]..=b.max[1]).rev() {
                    let p = [x, y, z];
                    let old = game.world_state(p);
                    if (self.replace.is_none() && old != self.state) || Some(old) == self.replace {
                        set_direct(game, level, p, old, self.state);
                    }
                }
            }
        }
    }
    fn queue(&self, game: &mut dyn Native, b: &Bb, world_edit: bool, out: &mut VecDeque<String>) {
        if self.entities
            && let Some(level) = game.host().client_session().client_level()
            && !game.world_entities(level, b).is_empty()
        {
            out.push_back(kill(b));
        }
        let max = i64::from(g::COMMAND_FILL_MAX_VOLUME.i());
        if b.volume() <= max || world_edit {
            self.queue_box(b, world_edit, out);
            return;
        }
        let layer = i64::from(b.max[0] - b.min[0] + 1) * i64::from(b.max[2] - b.min[2] + 1);
        let height = (max / layer) as i32;
        if height < 1 {
            msg::show(Msg::Error, "Error: Calculated single box height was less than 1 block".into());
            return;
        }
        let mut y = b.min[1];
        while y <= b.max[1] {
            let top = (y + height - 1).min(b.max[1]);
            self.queue_box(&Bb { min: [b.min[0], y, b.min[2]], max: [b.max[0], top, b.max[2]] }, world_edit, out);
            y += height;
        }
    }
    fn queue_box(&self, b: &Bb, world_edit: bool, out: &mut VecDeque<String>) {
        let ([x, y, z], [a, h, c]) = (b.min, b.max);
        let state = self.state.text();
        if world_edit {
            out.push_back(format!("/pos1 {x},{y},{z}"));
            out.push_back(format!("/pos2 {a},{h},{c}"));
            out.push_back(match self.replace {
                Some(r) => format!("/replace {} {state}", r.text()),
                None => format!("/set {state}"),
            });
        } else {
            let replace = self.replace.map_or(String::new(), |r| format!(" replace {}", r.text()));
            out.push_back(format!("{} {x} {y} {z} {a} {h} {c} {state}{replace}{}", g::COMMAND_NAME_FILL.s(), strict()));
        }
    }
}
/// A container is emptied and made a barrier first, so that nothing falls out of it.
fn set_direct(game: &mut dyn Native, level: LevelRef, p: P, old: St, new: St) {
    if native_api::is_container(old) {
        game.clear_container(level, p);
        if let Some(b) = crate::st::block("minecraft:barrier") {
            game.set_block(level, p, b, 0x32);
        }
    }
    game.set_block(level, p, new, 0x32);
}

impl DeleteBlocks {
    fn remove_in(&mut self, game: &mut dyn Native, level: Option<LevelRef>, b: &Bb, world_edit: bool, out: &mut VecDeque<String>) {
        for y in (b.min[1]..=b.max[1]).rev() {
            for x in b.min[0]..=b.max[0] {
                for z in b.min[2]..=b.max[2] {
                    let p = [x, y, z];
                    let old = game.world_state(p);
                    if old == AIR {
                        continue;
                    }
                    let s = app::lock().manager.world.get(p);
                    let hit = match self.mode.as_str() {
                        "matching_block" => s != AIR && s == old,
                        "non_matching_block" => s != AIR && s != old,
                        "any_schematic_block" => s != AIR,
                        "no_schematic_block" => s == AIR,
                        _ => true,
                    };
                    if !hit {
                        continue;
                    }
                    self.count += 1;
                    if let Some(l) = level {
                        set_direct(game, l, p, old, AIR);
                        continue;
                    }
                    // The Java takes the block out of the client's own world too, next to the command.
                    game.set_client_block(p, AIR);
                    if world_edit {
                        out.push_back(format!("/pos1 {x},{y},{z}"));
                        out.push_back(format!("/pos2 {x},{y},{z}"));
                        out.push_back(format!("/set {}", AIR.text()));
                    } else {
                        out.push_back(format!("{} {x} {y} {z} {}{}", g::COMMAND_NAME_SETBLOCK.s(), AIR.text(), strict()));
                    }
                }
            }
        }
    }
}

/// `SchematicPlacingUtils.placeToWorldWithinChunk` on the server's world. False when schematic data is missing.
pub fn place(game: &mut dyn Native, level: LevelRef, c: C, pl: &Placement, replace: Replace, rendered_only: bool) -> bool {
    let range = rendered_only.then(|| app::lock().range.clone());
    let shown = |p: P| range.as_ref().is_none_or(|r| r.contains(p));
    let barrier = crate::st::block("minecraft:barrier");
    let opts = Opts::read();
    let schematic = pl.schematic.read().unwrap_or_else(|e| e.into_inner());
    let mut all = true;
    for (name, bb) in placing::regions_in(pl, c) {
        let (Some(region), Some(sub)) = (schematic.regions.get(&name), pl.subs.get(&name)) else {
            all = false;
            continue;
        };
        if !sub.enabled {
            continue;
        }
        let t = Turn::new(pl, sub, region);
        placing::blocks_in(region, &t, &bb, opts, &mut |p, s, tile| {
            if !shown(p) {
                return;
            }
            let old = game.world_state(p);
            if !replace.allows(old, s) {
                return;
            }
            if old.has_block_entity() {
                if native_api::is_container(old) {
                    game.clear_container(level, p);
                }
                if let Some(b) = barrier {
                    game.set_block(level, p, b, 0x14);
                }
            }
            if game.set_block(level, p, s, 0x12)
                && let Some(n) = tile
            {
                game.load_tile(level, p, &n);
                if opts.ignore_inventories && native_api::is_container(s) {
                    game.clear_container(level, p);
                }
            }
        });
        if let Some(local) = t.local_box(&bb) {
            for (ticks, fluid) in [(&region.block_ticks, false), (&region.fluid_ticks, true)] {
                for (p, tick) in ticks.iter().filter(|(p, _)| local.contains(**p)) {
                    let w = t.world(*p);
                    let s = game.world_state(w);
                    let same = if fluid { fluid_name(s) == Some(tick.id.as_str()) } else { s.name() == tick.id };
                    if same {
                        game.schedule(w, tick, fluid);
                    }
                }
            }
        }
        if !pl.ignore_entities && !sub.ignore_entities {
            let once = g::DEDUPLICATE_SCHEMATIC_ENTITIES.on();
            let far = Bb { min: [-30_000_000, -4096, -30_000_000], max: [30_000_000, 4096, 30_000_000] };
            let there: Vec<u128> = if once { game.world_entities(level, &far).iter().map(|e| e.uuid).collect() } else { vec![] };
            for mut n in placing::entities_in(region, pl, sub, Some(c), &shown) {
                if !once {
                    renew(&mut n);
                } else if there.contains(&crate::schematic::world_ops::uuid_of(&n)) {
                    continue;
                }
                game.spawn(level, &n);
            }
        }
    }
    all
}
fn fluid_name(s: St) -> Option<&'static str> {
    Some(match (s.is_water(), s.is_lava(), s.fluid_source()) {
        (true, _, true) => "minecraft:water",
        (true, _, false) => "minecraft:flowing_water",
        (_, true, true) => "minecraft:lava",
        (_, true, false) => "minecraft:flowing_lava",
        _ => return None,
    })
}

/// `spawnEntityAndPassengersInWorld`: every one gets a new UUID.
fn renew(n: &mut crate::nbt::Compound) {
    use crate::nbt::Tag;
    let u = crate::schematic::downgrade::random_uuid();
    n.put("UUID", Tag::IntArray((0..4).map(|i| (u >> (96 - 32 * i)) as i32).collect()));
    if let Some(Tag::List(_, l)) = n.get_mut("Passengers") {
        l.iter_mut().filter_map(Tag::as_compound_mut).for_each(renew);
    }
}

// --- running them
static COMMANDS: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn with_commands<T>(f: impl FnOnce(&mut Vec<String>) -> T) -> T {
    f(&mut COMMANDS.lock().unwrap_or_else(|e| e.into_inner()))
}
fn run(list: &mut Vec<Task>, game: &mut dyn Native, level: Option<LevelRef>, remove: &[u64], ended: &mut Vec<Task>) {
    let mut i = 0;
    while i < list.len() {
        let t = &mut list[i];
        let mut stop = remove.contains(&t.id);
        if !stop {
            t.counter -= 1;
            if t.counter <= 0 {
                t.counter = t.interval;
                stop = t.execute(game, level);
            }
        }
        if stop {
            ended.push(list.remove(i));
        } else {
            i += 1;
        }
    }
}
/// The end of the client's tick.
pub fn client_tick(game: &mut dyn Native) {
    crate::servux::tick(game);
    crate::gui::jobs(game);
    let session = game.host().client_session();
    let world = session.client_level().is_some();
    INTEGRATED.store(session.client_server().is_some_and(|s| s.integrated_local), Relaxed);
    if world {
        *DIMENSION.lock().unwrap() = game.host().dimension().to_string();
        if let Some(p) = crate::select_ops::player_pos(game.host()) {
            *PLAYER.lock().unwrap() = p;
        }
        for c in with_commands(std::mem::take) {
            let _ = game.host_mut().send_chat(&format!("/{c}"));
        }
    } else {
        with_commands(Vec::clear);
    }
    let (mut list, new, mut ended, remove) = with(|s| {
        s.remove_all = false;
        (std::mem::take(&mut s.client), std::mem::take(&mut s.new_client), std::mem::take(&mut s.ended), s.remove.clone())
    });
    if world {
        run(&mut list, game, None, &remove, &mut ended);
        for mut t in new {
            t.init(game);
            list.push(t);
        }
    } else {
        ended.append(&mut list);
        ended.extend(new);
    }
    with(|s| {
        // One removed while it was out here is caught on the next tick.
        s.remove.retain(|id| !ended.iter().any(|t| t.id == *id));
        list.append(&mut s.client);
        s.client = list;
    });
    for t in ended {
        t.stop(game);
    }
}
/// The integrated server is about to tick `level`.
pub fn server_tick(game: &mut dyn Native, level: LevelRef) {
    if level.dimension_id() != DIMENSION.lock().unwrap().as_str() {
        return;
    }
    crate::inv::serve(game, level);
    let (mut list, new, remove) = with(|s| {
        s.remove_all = false;
        (std::mem::take(&mut s.server), std::mem::take(&mut s.new_server), s.remove.clone())
    });
    if list.is_empty() && new.is_empty() {
        return;
    }
    let mut ended = vec![];
    run(&mut list, game, Some(level), &remove, &mut ended);
    for mut t in new {
        t.init(game);
        list.push(t);
    }
    with(|s| {
        s.remove.retain(|id| !ended.iter().any(|t| t.id == *id));
        // The world was left meanwhile.
        if s.remove_all {
            for mut t in list.drain(..) {
                t.finished = false;
                ended.push(t);
            }
        }
        s.ended.append(&mut ended);
        list.append(&mut s.server);
        s.server = list;
    });
}

/// `checkCommandFeedbackGameRuleState`; true hides the line.
pub fn on_chat(host: &mut dyn mod_api::ClientHost, key: &str, args: &[String]) -> bool {
    if key != "commands.gamerule.query" {
        return false;
    }
    let mut hide = false;
    let mut send = false;
    with(|s| {
        for t in s.client.iter_mut().chain(&mut s.server) {
            if t.phases.phase == Phase::Probe {
                t.phases.feedback = args.len() == 1 && args[0] == "true";
                t.phases.phase = Phase::Chunks;
                send |= t.phases.feedback;
                hide = true;
                break;
            }
        }
    });
    if send {
        let _ = host.send_chat("/gamerule send_command_feedback false");
    }
    hide
}
