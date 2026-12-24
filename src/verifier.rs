//! `SchematicVerifier` and `VerifierResultSorter`.
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use mod_api::ClientHost;

use crate::app::App;
use crate::cfg::Get;
use crate::options::{generic as g, info_overlays as io, visuals as v};
use crate::placement::{Placement, Req};
use crate::pos::{Bb, C, P, chunk};
use crate::st::St;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Kind {
    All,
    Missing,
    Extra,
    WrongBlock,
    WrongState,
    CorrectState,
    DiffBlock,
}
impl Kind {
    /// The order they are searched, shown and combined in.
    const ERRORS: [Kind; 5] = [Kind::Missing, Kind::Extra, Kind::WrongBlock, Kind::WrongState, Kind::DiffBlock];
    pub fn color(self) -> u32 {
        0xff00_0000 | [0xff0000, 0x00ffff, 0xff00cf, 0xff0000, 0xffaf00, 0x11ff11, 0xfaf000][self as usize]
    }
    pub fn display(self) -> String {
        let k = ["all", "missing", "extra", "wrong_blocks", "wrong_state", "correct_state", "diff_blocks"][self as usize];
        crate::lang::raw(&format!("litematica.gui.label.schematic_verifier_display_type.{k}"))
    }
    pub fn code(self) -> &'static str {
        ["\u{a7}f", "\u{a7}b", "\u{a7}d", "\u{a7}c", "\u{a7}6", "\u{a7}a", "\u{a7}e"][self as usize]
    }
}

pub type Pair = (St, St);
/// `BlockMismatch`; the count takes no part in comparing two.
#[derive(Clone, Copy, Debug)]
pub struct Mismatch {
    pub kind: Kind,
    pub expected: St,
    pub found: St,
    pub count: usize,
}
impl Mismatch {
    pub fn pair(&self) -> Pair {
        (self.expected, self.found)
    }
}
impl PartialEq for Mismatch {
    fn eq(&self, o: &Self) -> bool {
        self.kind == o.kind && self.pair() == o.pair()
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Sort {
    #[default]
    Expected,
    Found,
    Count,
}

/// `IgnoreBlockRegistry`.
fn ignored_blocks(host: &dyn ClientHost) -> HashSet<&'static str> {
    if !v::IGNORE_EXISTING_BLOCKS.on() {
        return HashSet::new();
    }
    v::IGNORABLE_EXISTING_BLOCKS.strings().iter().flat_map(|s| crate::blocks::names(host, s.trim())).collect()
}

#[derive(Default)]
pub struct Verifier {
    maps: HashMap<Kind, HashMap<Pair, Vec<P>>>,
    pub correct_states: HashMap<St, i32>,
    mismatches: HashMap<P, Mismatch>,
    pub ignored: Vec<Pair>,
    categories: HashSet<Kind>,
    entries: Vec<Mismatch>,
    required: HashSet<C>,
    recheck: HashSet<P>,
    pub shown: Vec<(Kind, P)>,
    pub sort: Sort,
    pub sort_reverse: bool,
    started: bool,
    pub active: bool,
    pub finished: bool,
    hide_hud: bool,
    pub total_chunks: usize,
    pub schematic_blocks: i32,
    pub client_blocks: i32,
    pub correct: i32,
    ignored_blocks: HashSet<&'static str>,
    pub hud: Vec<String>,
    /// Still among the scheduler's tasks.
    running: bool,
}

impl Verifier {
    pub fn paused(&self) -> bool {
        self.started && !self.active && !self.finished
    }
    pub fn unseen(&self) -> usize {
        self.required.len()
    }
    pub fn count(&self, k: Kind) -> usize {
        self.maps.get(&k).map_or(0, |m| m.values().map(Vec::len).sum())
    }
    pub fn errors(&self) -> usize {
        Kind::ERRORS.iter().map(|k| self.count(*k)).sum()
    }
    pub fn hud_on(&self) -> bool {
        !self.hide_hud && io::VERIFIER_OVERLAY_ENABLED.on()
    }
    pub fn toggle_hud(&mut self) {
        self.hide_hud = !self.hide_hud;
    }
    pub fn set_sort(&mut self, s: Sort) {
        if self.sort == s {
            self.sort_reverse = !self.sort_reverse;
        } else {
            self.sort = s;
            self.sort_reverse = s != Sort::Count;
        }
    }

    pub fn category_selected(&self, k: Kind) -> bool {
        self.categories.contains(&k)
    }
    pub fn entry_selected(&self, m: &Mismatch) -> bool {
        self.entries.contains(m)
    }
    pub fn toggle_category(&mut self, k: Kind, center: P) {
        if k == Kind::CorrectState {
            return;
        }
        if !self.categories.remove(&k) {
            self.categories.insert(k);
            self.entries.retain(|e| e.kind != k);
        }
        self.update_shown(center);
    }
    pub fn toggle_entry(&mut self, m: Mismatch, center: P) {
        if self.entries.contains(&m) {
            self.entries.retain(|e| *e != m);
        } else {
            self.categories.remove(&m.kind);
            self.entries.push(m);
        }
        self.update_shown(center);
    }

    pub fn start(&mut self, host: &dyn ClientHost, p: &Placement) {
        self.reset();
        self.ignored_blocks = ignored_blocks(host);
        self.required = p.chunks(Req::Placement);
        self.total_chunks = self.required.len();
        self.started = true;
        self.running = true;
        self.active = true;
        self.pending_lines(host);
    }
    pub fn resume(&mut self, host: &dyn ClientHost) {
        if self.started {
            self.active = true;
            self.pending_lines(host);
        }
    }
    pub fn stop(&mut self) {
        self.active = false;
    }
    /// The ignored pairs, sorting and HUD choice stay.
    pub fn reset(&mut self) {
        *self = Self {
            ignored: std::mem::take(&mut self.ignored),
            sort: self.sort,
            sort_reverse: self.sort_reverse,
            hide_hud: self.hide_hud,
            ..Self::default()
        };
    }

    pub fn block_changed(&mut self, p: P) {
        if self.finished && self.mismatches.contains_key(&p) {
            self.recheck.insert(p);
        }
    }

    /// The scheduled task: the next chunks, then the changed blocks. True when the check ended now.
    fn run(&mut self, host: &dyn ClientHost, a: &App, p: &Placement, begun: Instant) -> bool {
        let ended = self.active && self.verify_chunks(host, a, p, begun);
        self.check_changed(host, a);
        ended
    }
    fn verify_chunks(&mut self, host: &dyn ClientHost, a: &App, p: &Placement, begun: Instant) -> bool {
        let mut checked = false;
        for c in self.required.iter().copied().collect::<Vec<_>>() {
            if begun.elapsed().as_millis() >= 50 {
                break;
            }
            let near = (-1..=1).all(|x| (-1..=1).all(|z| a.env.loaded.contains(&(c.0 + x, c.1 + z))));
            if near && a.manager.world.has(c) && a.manager.settled(c) {
                for (_, b) in p.boxes_in_chunk(c, Req::Placement) {
                    self.verify_box(host, a, p, &b);
                }
                self.required.remove(&c);
                checked = true;
            }
        }
        if checked {
            self.pending_lines(host);
        }
        if self.required.is_empty() {
            self.active = false;
            self.started = false;
            self.finished = true;
            return true;
        }
        false
    }
    fn verify_box(&mut self, host: &dyn ClientHost, a: &App, p: &Placement, b: &Bb) {
        let b = if p.verify_layers { a.range.clamp(b) } else { Some(*b) };
        let (Some(b), Some(level)) = (b, host.client_session().client_level()) else { return };
        for y in b.min[1]..=b.max[1] {
            for z in b.min[2]..=b.max[2] {
                for x in b.min[0]..=b.max[0] {
                    let client = crate::trace::client_state(host, level, [x, y, z]);
                    let schematic = a.manager.world.get([x, y, z]);
                    self.check(host, a, [x, y, z], schematic, client);
                    self.schematic_blocks += i32::from(!schematic.is_air());
                    self.client_blocks += i32::from(!client.is_air());
                }
            }
        }
    }
    fn check(&mut self, host: &dyn ClientHost, a: &App, p: P, schematic: St, client: St) {
        // The printer's `SchematicVerifierMixin`: containers that hold something else.
        if crate::printer::get().is_some_and(|m| (m.contents_differ)(host, a, p, schematic, client)) && !self.ignored.contains(&(schematic, client)) {
            self.maps.entry(Kind::WrongState).or_default().entry((schematic, client)).or_default().push(p);
            self.mismatches.insert(p, Mismatch { kind: Kind::WrongState, expected: schematic, found: client, count: 1 });
            return;
        }
        let correct = |s: &mut Self| {
            *s.correct_states.entry(client).or_default() += 1;
            s.correct += i32::from(!schematic.is_air());
        };
        if client == schematic || client.is_air() && schematic.is_air() {
            return correct(self);
        }
        if v::IGNORE_CROP_AGE.on() && crate::blocks::equal_ignoring_age(schematic, client) {
            return correct(self);
        }
        if self.ignored.contains(&(schematic, client)) {
            return;
        }
        let kind = if schematic.is_air() {
            if v::IGNORE_EXISTING_FLUIDS.on() && client.is_liquid_block() || self.ignored_blocks.contains(client.name()) {
                return;
            }
            Kind::Extra
        } else if client.is_air() {
            Kind::Missing
        } else if schematic.same_block(client) {
            Kind::WrongState
        } else if g::ENABLE_DIFFERENT_BLOCKS.on() && crate::blocks::same_group(schematic, client) {
            if crate::blocks::same_props(schematic, client) { Kind::DiffBlock } else { Kind::WrongState }
        } else {
            Kind::WrongBlock
        };
        self.maps.entry(kind).or_default().entry((schematic, client)).or_default().push(p);
        self.mismatches.insert(p, Mismatch { kind, expected: schematic, found: client, count: 1 });
    }
    fn check_changed(&mut self, host: &dyn ClientHost, a: &App) {
        if !self.finished || self.recheck.is_empty() {
            return;
        }
        let Some(level) = host.client_session().client_level() else { return };
        for p in self.recheck.iter().copied().collect::<Vec<_>>() {
            let c = chunk(p);
            if !a.env.loaded.contains(&c) || !a.manager.world.has(c) {
                continue;
            }
            let found = crate::trace::client_state(host, level, p);
            if let Some(m) = self.mismatches.remove(&p) {
                if let Some(map) = self.maps.get_mut(&m.kind)
                    && let Some(l) = map.get_mut(&m.pair())
                {
                    l.retain(|x| *x != p);
                    if l.is_empty() {
                        map.remove(&m.pair());
                    }
                }
                self.check(host, a, p, m.expected, found);
                self.client_blocks += i32::from(!found.is_air() && m.found.is_air());
            } else {
                self.check(host, a, p, a.manager.world.get(p), found);
            }
            self.recheck.remove(&p);
        }
        if self.recheck.is_empty()
            && let Some(at) = crate::select_ops::player_pos(host)
        {
            self.update_shown(at);
        }
    }

    pub fn ignore(&mut self, m: &Mismatch, center: Option<P>) {
        if !self.ignored.contains(&m.pair()) {
            self.ignored.push(m.pair());
            if let Some(map) = self.maps.get_mut(&m.kind) {
                map.remove(&m.pair());
            }
            self.mismatches.retain(|_, x| x != m);
        }
        if let Some(c) = center {
            self.update_shown(c);
        }
    }
    pub fn at(&self, p: P) -> Option<&Mismatch> {
        self.mismatches.get(&p)
    }
    /// `getMismatchOverviewFor`.
    pub fn overview(&self, k: Kind) -> Vec<Mismatch> {
        let list = |k: Kind| {
            let mut l: Vec<Mismatch> =
                self.maps.get(&k).into_iter().flatten().map(|(p, at)| Mismatch { kind: k, expected: p.0, found: p.1, count: at.len() }).collect();
            l.sort_by_key(|m| m.pair().0.0 as u64 * 0x1_0000_0000 + m.found.0 as u64);
            l
        };
        if k != Kind::All {
            return list(k);
        }
        let mut all: Vec<Mismatch> = Kind::ERRORS.iter().flat_map(|k| list(*k)).collect();
        all.sort_by(|a, b| b.count.cmp(&a.count));
        all
    }
    /// `getIgnoredStateMismatchPairs`.
    pub fn ignored_sorted(&self) -> Vec<Pair> {
        let mut l = self.ignored.clone();
        l.sort_by_key(|p| (p.0.name(), p.1.name()));
        l
    }

    /// `updateMismatchOverlays`: the closest positions of what is selected.
    pub fn update_shown(&mut self, center: P) {
        let max = io::VERIFIER_ERROR_HIGHLIGHT_MAX_POSITIONS.i().max(0) as usize;
        let far = |p: &P| (0..3).map(|i| i64::from(p[i] - center[i]).pow(2)).sum::<i64>();
        let mut all = vec![];
        for k in [Kind::WrongBlock, Kind::DiffBlock, Kind::WrongState, Kind::Extra, Kind::Missing] {
            let Some(map) = self.maps.get(&k) else { continue };
            let mut l: Vec<P> = if self.categories.contains(&k) {
                map.values().flatten().copied().collect()
            } else {
                self.entries.iter().filter(|e| e.kind == k).filter_map(|e| map.get(&e.pair())).flatten().copied().collect()
            };
            l.sort_by_key(far);
            l.truncate(max);
            all.extend(l.into_iter().map(|p| (k, p)));
        }
        all.sort_by_key(|(_, p)| far(p));
        all.truncate(max);
        self.shown = all;
        self.hud.clear();
        let Some(&(first, _)) = self.shown.first() else { return };
        self.hud.push(if self.categories.len() == 1 && self.entries.is_empty() {
            format!("{}\u{a7}l{}\u{a7}r", first.code(), first.display())
        } else {
            format!("\u{a7}l{}\u{a7}r", tr!("litematica.gui.title.schematic_verifier_errors"))
        });
        for (k, p) in self.shown.iter().take(io::INFO_HUD_MAX_LINES.i().max(0) as usize) {
            self.hud.push(if g::OBFUSCATE_COORDINATES.on() {
                format!("{}x: ???, y: ???, z: ???\u{a7}r", k.code())
            } else {
                format!("{}x: {:5}, y: {:3}, z: {:5}\u{a7}r", k.code(), p[0], p[1], p[2])
            });
        }
    }
    fn pending_lines(&mut self, host: &dyn ClientHost) {
        if let Some(at) = crate::select_ops::player_pos(host) {
            self.hud = crate::tasks::pending_lines(&tr!("litematica.gui.label.schematic_verifier.verifier"), self.required.iter().copied(), at);
        }
    }
}

/// `VerifierResultSorter`; `name` is the item name of a state.
pub fn sort(list: &mut [Mismatch], by: Sort, reverse: bool, name: impl Fn(St) -> String) {
    list.sort_by(|a, b| {
        if by == Sort::Count {
            return if a.count == b.count {
                name(a.expected).cmp(&name(b.expected))
            } else if reverse {
                a.count.cmp(&b.count)
            } else {
                b.count.cmp(&a.count)
            };
        }
        let (a, b) = if by == Sort::Expected { ((a.expected, a.found), (b.expected, b.found)) } else { ((a.found, a.expected), (b.found, b.expected)) };
        let o = name(a.0).cmp(&name(b.0)).then_with(|| name(a.1).cmp(&name(b.1)));
        if reverse { o } else { o.reverse() }
    });
}

/// `getSelectedMismatchPositionsForRender` of the selected placement, with their colours.
pub fn shown_mismatches(a: &App) -> Vec<(P, u32)> {
    let Some(v) = a.manager.current().and_then(|p| a.verifiers.get(&p.id)) else { return vec![] };
    v.shown.iter().map(|(k, p)| (*p, k.color())).collect()
}

/// Every tick: the scheduler gives each its turn every tenth.
pub fn tick(host: &dyn ClientHost, a: &mut App) {
    let begun = Instant::now();
    a.verifiers.retain(|id, _| a.manager.list.iter().any(|p| p.id == *id));
    if a.ticks % 10 != 0 {
        return;
    }
    for (id, mut v) in std::mem::take(&mut a.verifiers) {
        if v.running
            && let Some(p) = a.manager.get(id)
            && v.run(host, a, p, begun)
        {
            crate::gui::verifier_done(id);
        }
        a.verifiers.insert(id, v);
    }
}
