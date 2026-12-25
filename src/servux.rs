//! `EntityDataManager`, `ServuxLitematicaHandler`, `ServuxLitematicaPacket` and `InfoHudSync`: what a
//! server tells about its block entities and entities, and the tasks a Servux server does itself.
use crate::compat::HostExt;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::sync::{Mutex, MutexGuard};

use crate::cfg::Get;
use crate::msg::{self, Kind};
use crate::native_api::Native;
use crate::nbt::{self, Compound, Tag};
use crate::options::{generic as g, info_overlays as io};
use crate::pos::{self, C, LayerRange, P, SelBox};
use crate::placement::Placement;
use crate::st::St;
use crate::tasks::{self, Listener, Outcome};

const CHANNEL: &str = "servux:litematics";
const PROTOCOL: i32 = 2;
const MAX_FAILURES: u32 = 2;
/// `PacketSplitter`: 16 MiB in all, 32767 bytes a packet with room for its length.
const MAX_WHOLE: usize = 16_777_216;
const MAX_SLICE: usize = 32767 - 5;

/// `ServuxLitematicaPacket.Type`.
mod kind {
    pub const S2C_METADATA: i32 = 1;
    pub const C2S_METADATA_REQUEST: i32 = 2;
    pub const C2S_BLOCK_ENTITY_REQUEST: i32 = 3;
    pub const C2S_ENTITY_REQUEST: i32 = 4;
    pub const S2C_BLOCK: i32 = 5;
    pub const S2C_ENTITY: i32 = 6;
    pub const C2S_BULK_REQUEST: i32 = 7;
    pub const C2S_UNREGISTER_REPLY: i32 = 8;
    pub const S2C_DATA: i32 = 11;
    pub const C2S_DATA: i32 = 13;
    pub const C2S_TASK_REQUEST: i32 = 14;
    pub const S2C_TASK_STATUS_SYNC: i32 = 16;
}

/// `NetworkState`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Connected,
    Disconnected,
    VersionMismatch,
    GeneralError,
}
impl State {
    fn key(self) -> &'static str {
        match self {
            State::Connected => "malilib.label.network_state.connected",
            State::Disconnected => "malilib.label.network_state.disconnected",
            State::VersionMismatch => "malilib.label.network_state.version_mismatch",
            State::GeneralError => "malilib.label.network_state.general_error",
        }
    }
    /// The state's message with this text.
    fn show(self, status: String) {
        if !crate::cfg::malilib().bool("Generic", "enableNetworkStatusMessages", false) {
            return;
        }
        let (kind, code) = match self {
            State::Connected => (Kind::Success, "success"),
            State::Disconnected => (Kind::Warning, "warning"),
            _ => (Kind::Error, "error"),
        };
        let code = tr!(&format!("malilib.message.formatting_code.{code}"));
        msg::show(kind, tr!("malilib.message.network_status", "litematic_data", code, status));
    }
}

/// `NetworkStateTracker`.
#[derive(Default)]
struct Tracker {
    states: Vec<(State, u32)>,
    locked: bool,
}
impl Tracker {
    fn tick(&mut self, s: State) {
        match self.states.iter_mut().find(|e| e.0 == s) {
            Some(e) => e.1 += 1,
            None => self.states.push((s, 1)),
        }
    }
    fn failures(&self) -> u32 {
        self.states.iter().filter(|e| matches!(e.0, State::VersionMismatch | State::GeneralError)).map(|e| e.1).sum()
    }
    fn show_top(&self) {
        if let Some((s, n)) = self.states.iter().max_by_key(|e| e.1) {
            s.show(tr!(&format!("{}.count", s.key()), n));
        }
    }
    fn show_all(&self) {
        for (s, n) in &self.states {
            s.show(tr!(&format!("{}.count", s.key()), n));
        }
    }
    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// What came from the server since the last tick.
pub enum In {
    Payload(String, Vec<u8>),
    /// `ClientboundTagQueryPacket`.
    Query(i32, Option<Compound>),
    /// `ClientboundCommandsPacket`.
    Commands,
}
static INBOX: Mutex<Vec<In>> = Mutex::new(Vec::new());
pub fn receive(i: In) {
    INBOX.lock().unwrap_or_else(|e| e.into_inner()).push(i);
}

enum Out {
    Payload(&'static str, Vec<u8>),
    Query(i32, Of),
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Of {
    Block(P),
    Entity(i32),
}

/// One `AbstractInfoHudSync`.
enum Info {
    Chunks(Vec<(String, i32, i32, i32)>),
    Text(Vec<String>),
}
struct Hud {
    id: u64,
    info: Vec<Info>,
    then: Option<Listener>,
}

#[derive(Default)]
struct Sync {
    joined: bool,
    dimension: String,
    /// The channels the server said it takes (`ClientPlayNetworking.canSend`).
    channels: HashSet<String>,
    /// Whether our receiver is registered.
    receiver: bool,
    servux: bool,
    /// `ServuxLitematicaHandler.servuxRegistered`.
    registered: bool,
    tracker: Tracker,
    check_op: bool,
    has_op: bool,
    last_op_check: u64,
    sent_backup: bool,
    received_backup: bool,
    long_timeout: bool,
    timeout: u64,
    cache: HashMap<Of, (u64, Compound)>,
    queue_blocks: VecDeque<P>,
    queue_entities: VecDeque<i32>,
    queries: HashMap<i32, Of>,
    next_query: i32,
    last_tick: u64,
    last_meta: u64,
    was_on: bool,
    pending: HashMap<C, u64>,
    completed: HashSet<C>,
    /// `requestBackupBulkEntityData`, for the next tick.
    backup: Vec<(C, i32, i32)>,
    backup_left: HashMap<C, HashSet<Of>>,
    huds: Vec<Hud>,
    active: Option<u64>,
    next_hud: u64,
    /// `PacketSplitter.ReadingSession`: the size to come, what came, and when.
    reading: Option<(usize, Vec<u8>, u64)>,
    out: Vec<Out>,
    loads: Vec<(P, Compound)>,
}
static SYNC: Mutex<Option<Sync>> = Mutex::new(None);
struct Guard(MutexGuard<'static, Option<Sync>>);
impl std::ops::Deref for Guard {
    type Target = Sync;
    fn deref(&self) -> &Sync {
        self.0.as_ref().unwrap()
    }
}
impl std::ops::DerefMut for Guard {
    fn deref_mut(&mut self) -> &mut Sync {
        self.0.as_mut().unwrap()
    }
}
fn sync() -> Guard {
    let mut s = SYNC.lock().unwrap_or_else(|e| e.into_inner());
    s.get_or_insert_with(|| Sync { check_op: true, ..Sync::default() });
    Guard(s)
}
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

// ---- the bytes

fn varint(out: &mut Vec<u8>, v: i32) {
    let mut v = v as u32;
    while v & !0x7f != 0 {
        out.push((v & 0x7f | 0x80) as u8);
        v >>= 7;
    }
    out.push(v as u8);
}
fn read_varint(b: &mut &[u8]) -> Option<i32> {
    let mut v = 0u32;
    for i in 0..5 {
        let (first, rest) = b.split_first()?;
        *b = rest;
        v |= u32::from(first & 0x7f) << (7 * i);
        if first & 0x80 == 0 {
            return Some(v as i32);
        }
    }
    None
}
fn take<const N: usize>(b: &mut &[u8]) -> Option<[u8; N]> {
    let (a, rest) = b.split_first_chunk::<N>()?;
    *b = rest;
    Some(*a)
}
/// `BlockPos.asLong`.
fn pack(p: P) -> i64 {
    (i64::from(p[0]) & 0x3ff_ffff) << 38 | (i64::from(p[2]) & 0x3ff_ffff) << 12 | i64::from(p[1]) & 0xfff
}
fn unpack(v: i64) -> P {
    [(v >> 38) as i32, (v << 52 >> 52) as i32, (v << 26 >> 38) as i32]
}
/// `DataByteBufUtils.toByteBuf`: gzipped, after its length. An empty compound is written as an end tag.
fn data(c: &Compound) -> Vec<u8> {
    let plain = if c.is_empty() { vec![0] } else { nbt::write(c) };
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let packed = e.write_all(&plain).and_then(|()| e.finish()).unwrap_or_default();
    let mut out = (packed.len() as u32).to_be_bytes().to_vec();
    out.extend(packed);
    out
}
/// `DataByteBufUtils.fromByteBuf`.
fn read_data(b: &mut &[u8]) -> Option<Compound> {
    let n = u32::from_be_bytes(take::<4>(b)?) as usize;
    let whole = b.get(..n)?;
    *b = &b[n..];
    let mut plain = Vec::new();
    let plain = if whole.starts_with(&[0x1f, 0x8b]) {
        flate2::read::MultiGzDecoder::new(whole).read_to_end(&mut plain).ok()?;
        &plain[..]
    } else {
        whole
    };
    if plain == [0] { Some(Compound::new()) } else { nbt::read(plain) }
}
/// `FriendlyByteBuf.writeNbt`: the root has no name.
fn network(c: &Compound) -> Vec<u8> {
    let mut b = nbt::write(c);
    b.drain(1..3);
    b
}
fn read_network(b: &[u8]) -> Option<Compound> {
    if b.first() != Some(&10) {
        return Some(Compound::new());
    }
    nbt::read(&[&[10, 0, 0], &b[1..]].concat())
}

impl Sync {
    /// `encodeClientData`, for everything that is not split.
    fn send(&mut self, kind: i32, body: &[u8]) {
        if !g::ENTITY_DATA_SYNC.on() || self.tracker.failures() > MAX_FAILURES {
            return;
        }
        if !self.channels.contains(CHANNEL) {
            return self.fail();
        }
        let mut b = Vec::with_capacity(body.len() + 1);
        varint(&mut b, kind);
        b.extend(body);
        self.out.push(Out::Payload(CHANNEL, b));
    }
    /// `tickFailures`.
    fn fail(&mut self) {
        if self.tracker.failures() > MAX_FAILURES {
            self.registered = false;
            self.tracker.locked = true;
            self.register(false);
            self.packet_failure();
        } else {
            self.tracker.tick(State::GeneralError);
        }
    }
    /// The splitter's path (`PACKET_C2S_NBT_RESPONSE_START`).
    fn send_large(&mut self, c: &Compound) {
        if !g::ENTITY_DATA_SYNC.on() || self.tracker.failures() > MAX_FAILURES {
            return;
        }
        let whole = data(c);
        if whole.len() > MAX_WHOLE - 4096 {
            return msg::show(Kind::Error, tr!("litematica.message.error.placement_paste_too_large_for_servux"));
        }
        for (i, slice) in whole.chunks(MAX_SLICE).enumerate() {
            let mut b = vec![];
            varint(&mut b, kind::C2S_DATA);
            if i == 0 {
                varint(&mut b, whole.len() as i32);
            }
            b.extend(slice);
            if self.channels.contains(CHANNEL) {
                self.out.push(Out::Payload(CHANNEL, b));
            }
        }
    }
    /// `registerPlayReceiver` and its opposite: Fabric tells the server.
    fn register(&mut self, on: bool) {
        if self.receiver != on {
            self.receiver = on;
            self.out.push(Out::Payload(if on { "minecraft:register" } else { "minecraft:unregister" }, CHANNEL.into()));
        }
    }
    /// `onPacketFailure`.
    fn packet_failure(&mut self) {
        self.servux = false;
        self.tracker.show_all();
    }
    fn backup_status(&self) -> bool {
        g::ENTITY_DATA_SYNC_BACKUP.on() && self.has_op
    }
    fn backup_received(&self) -> bool {
        g::ENTITY_DATA_SYNC_BACKUP.on() && self.sent_backup && self.received_backup
    }
    fn answers(&self) -> bool {
        self.servux || self.backup_received()
    }
    /// `shouldUseQuery`.
    fn use_query(&mut self) -> bool {
        if self.has_op {
            return true;
        }
        if self.check_op {
            if now().saturating_sub(self.last_op_check) < 900_000 {
                return true;
            }
            self.check_op = false;
        }
        false
    }
    fn modifier(&self) -> f32 {
        if self.servux {
            1.0
        } else if self.backup_status() {
            5.0
        } else {
            10.0
        }
    }
    /// `getCacheTimeout`.
    fn cache_timeout(&self) -> u64 {
        (g::ENTITY_DATA_SYNC_CACHE_TIMEOUT.d() as f32 * self.modifier()).clamp(1.0, 500.0) as u64 * 1000
    }
    /// `getCacheTimeoutLong`.
    fn cache_timeout_long(&self) -> u64 {
        let m = self.modifier();
        let t = (g::ENTITY_DATA_SYNC_CACHE_TIMEOUT.d() as f32 * m * 30.0).clamp(120.0, 300.0 * m) as u64 * 1000;
        if !self.servux && self.backup_received() { t + 3000 } else { t }
    }
    fn tick_cache(&mut self, now: u64) {
        self.timeout = if self.long_timeout { self.cache_timeout_long() } else { self.cache_timeout() };
        let t = self.timeout;
        self.cache.retain(|_, e| e.0 <= now && now - e.0 <= t);
        if self.cache.is_empty() {
            self.long_timeout = false;
        }
    }
    /// `requestMetadata`.
    fn request_metadata(&mut self) {
        if g::ENTITY_DATA_SYNC.on() {
            let mut c = Compound::new();
            c.put_int("version", PROTOCOL);
            self.send(kind::C2S_METADATA_REQUEST, &network(&c));
            if self.last_meta < 50 {
                self.last_meta = now();
            }
        }
    }
    /// `reset`.
    fn reset(&mut self, logout: bool) {
        if logout {
            self.reset_handler();
            self.servux = false;
            self.sent_backup = false;
            self.received_backup = false;
            self.check_op = false;
            self.has_op = false;
            self.last_op_check = 0;
            self.last_meta = 0;
            self.channels.clear();
            self.receiver = false;
            self.huds.clear();
            self.out.clear();
        } else {
            self.last_tick = now();
            self.check_op = true;
            self.last_op_check = self.last_tick;
        }
        self.cache.clear();
        self.clear_requests();
        self.completed.clear();
        self.pending.clear();
        self.backup.clear();
        self.backup_left.clear();
        self.clear_active();
        self.active = None;
    }
    fn reset_handler(&mut self) {
        if self.registered {
            self.registered = false;
            self.tracker.reset();
            self.reading = None;
        }
    }
    fn clear_requests(&mut self) {
        self.queue_blocks.clear();
        self.queue_entities.clear();
    }

    // ---- `InfoHudSync`
    fn clear_active(&mut self) {
        let id = self.active;
        if let Some(h) = self.huds.iter_mut().find(|h| Some(h.id) == id) {
            h.info.clear();
        }
    }
    fn new_hud(&mut self, then: Option<Listener>) {
        self.next_hud += 1;
        self.huds.push(Hud { id: self.next_hud, info: vec![], then });
        self.active = Some(self.next_hud);
    }
    /// `receiveServuxTaskStatusSync`; what is to be told that the task is over.
    fn status(&mut self, c: &Compound) -> Option<Listener> {
        if !self.servux {
            return None;
        }
        let id = self.active?;
        let i = self.huds.iter().position(|h| h.id == id)?;
        if c.bool_or("InfoHudComplete", false) {
            self.active = None;
            return self.huds.remove(i).then;
        }
        self.huds[i].info = c
            .list("InfoHudSync")
            .iter()
            .filter_map(Tag::as_compound)
            .filter_map(|e| match e.str_or("Type", "") {
                "REMAINING_CHUNKS" => Some(Info::Chunks(
                    e.list("Data")
                        .iter()
                        .filter_map(Tag::as_compound)
                        .filter(|e| !e.is_empty())
                        .map(|e| (e.str_or("n", "").into(), e.int_or("rc", -1), e.int_or("cx", -1), e.int_or("cz", -1)))
                        .collect(),
                )),
                "STRING" => Some(Info::Text(e.strings("Data"))),
                _ => None,
            })
            .collect();
        None
    }

    // ---- what the server answers
    /// `receiveServuxMetadata`.
    fn metadata(&mut self, c: &Compound) -> bool {
        if !g::ENTITY_DATA_SYNC.on() {
            return false;
        }
        let version = c.int_or("version", -1);
        let servux = c.str_or("servux", "?");
        if version != PROTOCOL || !servux.starts_with("servux-fabric-") {
            eprintln!("[Litematica] LitematicDataChannel: Mis-matched protocol version! (Expected: {PROTOCOL} but got {version} running on: {servux})");
            if version >= PROTOCOL {
                self.send(kind::C2S_UNREGISTER_REPLY, &data(&Compound::new()));
            }
            self.tracker.tick(State::VersionMismatch);
            self.tracker.locked = true;
            self.register(false);
            self.packet_failure();
            return false;
        }
        self.servux = true;
        self.tracker.reset();
        State::Connected.show(tr!(State::Connected.key()));
        true
    }
    /// `handleBlockEntityData` and `handleEntityData`.
    fn answer(&mut self, n: &dyn Native, of: Of, mut c: Compound) {
        let (id, chunk) = match of {
            Of::Block(p) => {
                self.queue_blocks.retain(|q| *q != p);
                let Some(t) = n.tile_type(p) else { return };
                (t, pos::chunk(p))
            }
            Of::Entity(e) => {
                self.queue_entities.retain(|q| *q != e);
                let Some((t, at)) = n.client_entity(e) else { return };
                (t, pos::chunk(at.map(|v| v.floor() as i32)))
            }
        };
        if !c.has("id", 8) {
            c.put_str("id", id);
        }
        self.cache.insert(of, (now(), c.clone()));
        let waiting = self.has_pending(chunk);
        if let Of::Block(p) = of
            && (waiting || crate::native_api::is_container(n.world_state(p)))
        {
            self.loads.push((p, c));
        }
        if waiting && !self.servux {
            self.backup_done(chunk, of);
        }
    }
    /// `markBackupBlockEntityComplete` and `markBackupEntityComplete`: each of the two lists ends the chunk.
    fn backup_done(&mut self, chunk: C, of: Of) {
        let Some(left) = self.backup_left.get_mut(&chunk) else { return };
        if !left.remove(&of) {
            return;
        }
        let same = |o: &Of| matches!((o, &of), (Of::Block(_), Of::Block(_)) | (Of::Entity(_), Of::Entity(_)));
        if !left.iter().any(same) {
            if left.is_empty() {
                self.backup_left.remove(&chunk);
            }
            self.pending.remove(&chunk);
            self.completed.insert(chunk);
        }
    }
    /// `handleBulkEntityData`.
    fn bulk(&mut self, n: &dyn Native, c: &Compound) {
        if c.str_or("Task", "BulkEntityReply") != "BulkEntityReply" {
            return;
        }
        let chunk = (c.int_or("chunkX", 0), c.int_or("chunkZ", 0));
        self.long_timeout = true;
        for t in c.list("TileEntities").iter().filter_map(Tag::as_compound) {
            if let Some(p) = t.block_pos() {
                self.answer(n, Of::Block(p), t.clone());
            }
        }
        for e in c.list("Entities").iter().filter_map(Tag::as_compound) {
            self.answer(n, Of::Entity(e.int_or("entityId", 0)), e.clone());
        }
        self.pending.remove(&chunk);
        self.completed.insert(chunk);
    }
    /// `PacketSplitter.receive`.
    fn slice(&mut self, mut b: &[u8]) -> Option<Vec<u8>> {
        // The cleaner drops one that waited for ten seconds.
        if self.reading.as_ref().is_some_and(|r| now().saturating_sub(r.2) > 10_000) {
            self.reading = None;
        }
        if self.reading.is_none() {
            let size = read_varint(&mut b)? as usize;
            if size > MAX_WHOLE || (size > 0) == b.is_empty() {
                eprintln!("[Litematica] ServuxLitematicaHandler: bad size of split data: {size}");
                return None;
            }
            self.reading = Some((size, vec![], now()));
        }
        let r = self.reading.as_mut()?;
        r.1.extend(b);
        if r.1.len() < r.0 {
            return None;
        }
        self.reading.take().map(|r| r.1)
    }
    /// `decodeClientData`.
    fn payload(&mut self, n: &dyn Native, mut b: &[u8]) -> Option<Listener> {
        if !self.receiver || !g::ENTITY_DATA_SYNC.on() || self.tracker.failures() > MAX_FAILURES {
            return None;
        }
        let kind = read_varint(&mut b)?;
        if kind == kind::S2C_METADATA {
            self.registered |= self.metadata(&read_network(b)?);
            return None;
        }
        if !self.registered {
            return None;
        }
        match kind {
            kind::S2C_TASK_STATUS_SYNC => return self.status(&read_data(&mut b)?),
            kind::S2C_BLOCK => {
                let p = unpack(i64::from_be_bytes(take::<8>(&mut b)?));
                let c = read_data(&mut b)?;
                self.answer(n, Of::Block(p), c);
            }
            kind::S2C_ENTITY => {
                let e = read_varint(&mut b)?;
                let c = read_data(&mut b)?;
                self.answer(n, Of::Entity(e), c);
            }
            kind::S2C_DATA => {
                let whole = self.slice(b)?;
                let c = read_data(&mut &whole[..])?;
                if !c.is_empty() {
                    self.bulk(n, &c);
                }
            }
            _ => eprintln!("[Litematica] ServuxLitematicaHandler#decodeClientData(): received unhandled packetType {kind} of size {} bytes.", b.len() + 2),
        }
        None
    }

    // ---- chunks a save waits for
    fn has_pending(&self, c: C) -> bool {
        self.answers() && self.pending.contains_key(&c)
    }
    /// `hasCompletedChunk`.
    fn has_completed(&mut self, c: C, loaded: bool) -> bool {
        if !self.answers() {
            return true;
        }
        if let Some(t) = self.pending.get_mut(&c) {
            let limit = if self.servux { 7500 } else { 10_500 };
            if !loaded {
                *t = now();
            } else if now().saturating_sub(*t) > limit {
                self.pending.remove(&c);
                self.completed.insert(c);
            }
        }
        self.completed.contains(&c)
    }
    /// `requestBackupBulkEntityData`.
    fn backup_bulk(&mut self, n: &dyn Native, c: C, y0: i32, y1: i32) {
        let mut left: HashSet<Of> = HashSet::new();
        for p in n.client_tiles(c) {
            left.insert(Of::Block(p));
            if (y0..=y1).contains(&p[1]) {
                self.schedule(Of::Block(p));
            }
        }
        for e in n.client_entities(c, y0, y1) {
            left.insert(Of::Entity(e));
            self.schedule(Of::Entity(e));
        }
        if left.is_empty() {
            self.pending.remove(&c);
            self.completed.insert(c);
        } else {
            self.backup_left.insert(c, left);
            self.pending.insert(c, now());
        }
    }
    fn schedule(&mut self, of: Of) {
        match of {
            Of::Block(p) if !self.queue_blocks.contains(&p) => self.queue_blocks.push_back(p),
            Of::Entity(e) if !self.queue_entities.contains(&e) => self.queue_entities.push_back(e),
            _ => {}
        }
    }
    /// One request of the queue.
    fn request(&mut self, of: Of) {
        if self.servux {
            match of {
                Of::Block(p) => self.send(kind::C2S_BLOCK_ENTITY_REQUEST, &pack(p).to_be_bytes()),
                Of::Entity(e) => {
                    let mut b = vec![];
                    varint(&mut b, e);
                    self.send(kind::C2S_ENTITY_REQUEST, &b);
                }
            }
        } else if self.use_query() && g::ENTITY_DATA_SYNC_BACKUP.on() {
            self.sent_backup = true;
            // Apart from the numbers the game's own debug query uses.
            self.next_query = (self.next_query + 1) & 0xff_ffff;
            let id = 0x4c00_0000 | self.next_query;
            self.queries.insert(id, of);
            self.out.push(Out::Query(id, of));
        }
    }
    /// `onClientTick`.
    fn tick(&mut self, n: &dyn Native, integrated: bool) {
        let t = now();
        if t.saturating_sub(self.last_tick) <= 50 {
            return;
        }
        if !g::ENTITY_DATA_SYNC.on() {
            if !integrated {
                if self.servux {
                    self.servux = false;
                    self.register(false);
                    State::Disconnected.show(tr!(State::Disconnected.key()));
                }
                self.tracker.locked = true;
            }
            if !g::ENTITY_DATA_SYNC_BACKUP.on() {
                self.clear_requests();
            }
        } else if !integrated && !self.servux && !self.tracker.locked {
            if self.last_meta > 0 && t.saturating_sub(self.last_meta) > 4000 {
                self.tracker.tick(State::GeneralError);
                self.tracker.locked = true;
                self.tracker.show_top();
            } else {
                self.register(true);
                self.request_metadata();
            }
        }
        self.tick_cache(t);
        for (c, y0, y1) in std::mem::take(&mut self.backup) {
            self.backup_bulk(n, c, y0, y1);
        }
        for _ in 0..g::SERVER_NBT_REQUEST_RATE.i() {
            let (p, e) = (self.queue_blocks.pop_front(), self.queue_entities.pop_front());
            if p.is_none() && e.is_none() {
                break;
            }
            p.into_iter().map(Of::Block).chain(e.into_iter().map(Of::Entity)).for_each(|of| self.request(of));
        }
        self.last_tick = t;
    }
}

/// The client's tick.
pub fn tick(n: &mut dyn Native) {
    let inbox = std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner()));
    let session = n.host().client_session();
    let world = n.host().client_level().is_some();
    let integrated = session.client_server().is_some_and(|s| s.integrated_local);
    let mut s = sync();
    if !world {
        if s.joined {
            s.joined = false;
            s.dimension.clear();
            s.reset(true);
        }
        return;
    }
    let dimension = n.host().dimension().to_string();
    if s.dimension != dimension {
        s.dimension = dimension;
        s.joined = true;
        s.reset(false);
        if !integrated {
            s.register(true);
        }
    }
    // `onEntityDataSyncToggled`.
    let on = g::ENTITY_DATA_SYNC.on();
    if on && !s.was_on {
        s.reset(false);
        s.reset_handler();
        s.servux = false;
        s.last_meta = 0;
    }
    s.was_on = on;
    let mut then = vec![];
    if !integrated {
        for i in inbox {
            match i {
                In::Payload(c, d) if c == "minecraft:register" || c == "minecraft:unregister" => {
                    for name in d.split(|b| *b == 0).filter_map(|n| std::str::from_utf8(n).ok()).filter(|n| !n.is_empty()) {
                        if c == "minecraft:register" {
                            s.channels.insert(name.into());
                        } else {
                            s.channels.remove(name);
                        }
                    }
                }
                In::Payload(_, d) => then.extend(s.payload(&*n, &d)),
                In::Query(id, c) if g::ENTITY_DATA_SYNC_BACKUP.on() => {
                    if s.check_op {
                        s.has_op = true;
                        s.check_op = false;
                        s.last_op_check = now();
                    }
                    if let Some(of) = s.queries.remove(&id) {
                        s.received_backup = true;
                        if let Some(c) = c {
                            s.answer(&*n, of, c);
                        }
                    }
                }
                In::Commands if g::ENTITY_DATA_SYNC_BACKUP.on() => {
                    // A player made operator gets the commands anew.
                    s.has_op = false;
                    s.check_op = true;
                    s.last_op_check = now();
                }
                _ => {}
            }
        }
    }
    s.tick(&*n, integrated);
    let (out, loads) = (std::mem::take(&mut s.out), std::mem::take(&mut s.loads));
    drop(s);
    for (p, c) in loads {
        n.load_client_tile(p, &c);
    }
    for o in out {
        match o {
            Out::Payload(c, d) => n.send_payload(c, d),
            Out::Query(id, of) => n.query_tag(id, of),
        }
    }
    for l in then {
        l(n, Outcome { finished: true, schematic: None });
    }
}

/// `EntityDataManager.hasServuxServer`.
pub fn present() -> bool {
    sync().servux
}
/// The lines of the `InfoHudSync`s.
pub fn lines() -> Vec<String> {
    let mut out = vec![];
    for i in sync().huds.iter().flat_map(|h| &h.info) {
        match i {
            Info::Text(l) => out.extend(l.iter().cloned()),
            Info::Chunks(l) => {
                let Some(first) = l.first() else { continue };
                let title = tr!("litematica.gui.label.task.title.remaining_chunks", format!("Servux: '\u{a7}d{}\u{a7}f'", first.0), first.1);
                out.push(format!("\u{a7}f\u{a7}l{title}\u{a7}r"));
                if !g::OBFUSCATE_COORDINATES.on() {
                    for (_, _, x, z) in l.iter().take(io::INFO_HUD_MAX_LINES.i().max(0) as usize).filter(|e| e.1 > 0 && e.2 != -1 && e.3 != -1) {
                        out.push(tr!("litematica.gui.label.task.remaining_chunks_entry", x, z, x << 4, z << 4));
                    }
                }
            }
        }
    }
    out
}
/// `InfoHud.reset`.
pub fn clear_lines() {
    sync().huds.clear();
}

/// `requestBlockEntity` on a server: what is known now, asking for more. `own` is the client's.
pub fn block_entity(p: P, own: impl FnOnce() -> Option<Compound>) -> Option<Compound> {
    let mut s = sync();
    let ask = !tasks::integrated() && (g::ENTITY_DATA_SYNC.on() || g::ENTITY_DATA_SYNC_BACKUP.on());
    if let Some((t, c)) = s.cache.get(&Of::Block(p)).cloned() {
        if ask && now().saturating_sub(t) > s.cache_timeout() / 4 {
            s.schedule(Of::Block(p));
        }
        return Some(c);
    }
    if ask {
        s.schedule(Of::Block(p));
    }
    let c = own()?;
    s.cache.insert(Of::Block(p), (now(), c.clone()));
    Some(c)
}
/// What a save on a server takes instead of the client's own block entity.
pub fn saved_block(p: P) -> Option<Compound> {
    let s = sync();
    if !s.answers() {
        return None;
    }
    s.cache.get(&Of::Block(p)).map(|e| e.1.clone()).filter(|c| !c.is_empty())
}
/// The same for an entity; `None` when the client's is to be taken, an empty one is left out.
pub fn saved_entity(id: i32) -> Option<Compound> {
    let s = sync();
    (s.servux || s.backup_status()).then(|| s.cache.get(&Of::Entity(id)).map(|e| e.1.clone()).unwrap_or_default())
}
/// `TaskSaveSchematic.canProcessChunk` once the chunk is loaded or not.
pub fn chunk_ready(c: C, loaded: bool, height: impl FnOnce() -> (i32, i32)) -> bool {
    let mut s = sync();
    if tasks::integrated() || !s.answers() {
        return loaded;
    }
    if s.has_completed(c, loaded) {
        return loaded;
    }
    if !s.has_pending(c) && loaded {
        let (y0, y1) = height();
        let (y0, y1) = (y0.clamp(-60, 319), y1.clamp(-60, 319));
        if s.servux {
            if s.pending.is_empty() {
                s.clear_active();
                s.new_hud(None);
            }
            s.completed.remove(&c);
            let mut r = Compound::new();
            r.put_str("Task", "BulkEntityRequest").put_int("minY", y0).put_int("maxY", y1);
            // `writeChunkPos`: z above x in one long.
            let mut b = (i64::from(c.0) & 0xffff_ffff | i64::from(c.1) << 32).to_be_bytes().to_vec();
            b.extend(data(&r));
            s.send(kind::C2S_BULK_REQUEST, &b);
        } else {
            s.completed.remove(&c);
            s.backup.push((c, y0, y1));
        }
        s.pending.insert(c, now());
    }
    false
}
/// `markCompletedChunkDirty`.
pub fn chunk_saved(c: C) {
    let mut s = sync();
    if s.answers() {
        s.completed.remove(&c);
    }
}

fn state(s: St) -> Tag {
    let old = s.to_nbt();
    let mut c = Compound::new();
    c.put_str("id", s.name());
    if let Some(p) = old.get("Properties") {
        c.put("properties", p.clone());
    }
    Tag::Compound(c)
}
/// `sendServuxTaskRequest` of a fill or, without a state, a delete.
pub fn area_task(boxes: &[SelBox], fill: Option<(St, Option<St>)>, entities: bool, then: Option<Listener>) {
    let mut c = Compound::new();
    c.put_str("Task", if fill.is_some() { "Fill" } else { "Delete" });
    c.put_bool("RemoveEntities", entities).put_int("Interval", 1);
    if let Some((s, replace)) = fill {
        c.put("FillState", state(s));
        if let Some(r) = replace {
            c.put("ReplaceState", state(r));
        }
    }
    let boxes = boxes.iter().map(|b| {
        let mut c = Compound::new();
        c.put("pos1", Tag::IntArray(b.pos1.unwrap_or_default().to_vec()));
        c.put("pos2", Tag::IntArray(b.pos2.unwrap_or_default().to_vec()));
        c.put_str("name", b.name.clone());
        Tag::Compound(c)
    });
    c.put("Boxes", Tag::list(boxes.collect()));
    let mut s = sync();
    s.new_hud(then);
    s.send(kind::C2S_TASK_REQUEST, &data(&c));
    drop(s);
    msg::timed(Kind::Info, 2500, tr!("litematica.message.scheduled_task_to_servux"));
}
/// `pastePlacementToWorld` by the server.
pub fn paste(p: &Placement, range: &LayerRange) {
    let mut c = placement(p, range);
    let mut s = sync();
    s.clear_active();
    s.new_hud(None);
    c.put_str("Task", "LitematicaPaste").put_int("Interval", 1);
    s.send_large(&c);
}
/// `SchematicPlacement.toData(true)`.
fn placement(p: &Placement, range: &LayerRange) -> Compound {
    let array = |p: P| Tag::IntArray(p.to_vec());
    let mut c = Compound::new();
    c.put_str("Name", p.name.clone()).put_str("HashCode", p.uuid.clone());
    c.put("Schematics", Tag::Compound(p.schematic.read().unwrap_or_else(|e| e.into_inner()).write_nbt(false)));
    c.put("Origin", array(p.origin)).put_int("Rotation", p.rotation as i32).put_int("Mirror", p.mirror as i32);
    let mut subs = Compound::new();
    for (name, s) in p.subs.iter() {
        let mut c = Compound::new();
        c.put("Pos", array(s.pos)).put_int("Rotation", s.rotation as i32).put_int("Mirror", s.mirror as i32);
        c.put_str("Name", s.name.clone()).put_bool("Enabled", s.enabled).put_bool("IgnoreEntities", s.ignore_entities);
        subs.put(name, Tag::Compound(c));
    }
    c.put("SubRegions", Tag::Compound(subs));
    c.put_str("ReplaceMode", g::PASTE_REPLACE_BEHAVIOR.s()).put_str("PasteLayerBehavior", g::PASTE_LAYER_BEHAVIOR.s());
    let mut r = Compound::new();
    r.put_str("mode", range.mode.name().to_lowercase()).put_str("axis", range.axis.name());
    for (k, v) in [
        ("layer_single", range.single),
        ("layer_above", range.above),
        ("layer_below", range.below),
        ("layer_range_min", range.min),
        ("layer_range_max", range.max),
        ("follow_player_offset", range.follow_offset),
    ] {
        r.put_int(k, v);
    }
    r.put_bool("hotkey_range_min", range.hotkey_min).put_bool("hotkey_range_max", range.hotkey_max).put_bool("follow_player", range.follow);
    c.put("RenderLayerRange", Tag::Compound(r));
    c
}
