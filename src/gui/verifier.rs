//! `GuiSchematicVerifier` and its list.
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};

use mod_api::{ClientHost, ItemStack};

use super::kit::*;
use super::materials::{column_at, column_header};
use super::menu;
use crate::app;
use crate::cfg::{self, Get};
use crate::hud::{self, BlockInfo, stack_name};
use crate::malilib::gfx::Dim;
use crate::msg;
use crate::options::{generic as g, hotkeys as hk, info_overlays as io};
use crate::pick::material_item;
use crate::st::St;
use crate::verifier::{self, Kind, Mismatch, Sort, Verifier};

static SCROLL: AtomicI32 = AtomicI32::new(0);
static MODE: Mutex<Kind> = Mutex::new(Kind::All);
/// Whose names the columns were measured for last (`u32::MAX` for none).
static LAST: AtomicU32 = AtomicU32::new(u32::MAX);
static WIDTHS: Mutex<[i32; 3]> = Mutex::new([0; 3]);

#[derive(Clone)]
enum Line {
    Title(Kind),
    Data(Mismatch),
}
pub struct Results {
    id: u32,
    lines: Vec<Line>,
    mouse: (i32, i32),
}
fn bold(key: &str) -> String {
    format!("\u{a7}l{}{RST}", tr!(&format!("litematica.gui.label.schematic_verifier.{key}")))
}
fn name(host: &dyn ClientHost, s: St) -> String {
    stack_name(host, material_item(host, s).as_ref())
}

impl Results {
    pub fn new(id: u32) -> Self {
        Self { id, lines: vec![], mouse: (0, 0) }
    }
    fn with<R>(&self, f: impl FnOnce(&mut Verifier) -> R) -> R {
        f(app::lock().verifiers.entry(self.id).or_default())
    }
    fn measure(&self, host: &dyn ClientHost) {
        let mut w = [width(host, &bold("expected")), width(host, &bold("found")), (7 * width(host, "8")).max(width(host, &bold("count")))];
        for m in self.with(|v| v.overview(Kind::All)) {
            w[0] = w[0].max(width(host, &name(host, m.expected)));
            w[1] = w[1].max(width(host, &name(host, m.found)));
        }
        *WIDTHS.lock().unwrap() = w;
    }
    fn columns(x: i32) -> [i32; 4] {
        let w = *WIDTHS.lock().unwrap();
        let x2 = x + 4 + w[0] + 40;
        let x3 = x2 + w[1] + 40;
        [x + 4, x2, x3, x3 + w[2] + 20]
    }
    fn start(&mut self, ui: &Ui) {
        let a = &mut *app::lock();
        let Some(p) = a.manager.get(self.id) else { return };
        let v = a.verifiers.entry(self.id).or_default();
        if v.paused() {
            v.resume(ui.host);
        } else {
            v.start(ui.host, p);
        }
        LAST.store(u32::MAX, Relaxed);
    }
    /// `addEntriesForType`.
    fn add(&mut self, host: &dyn ClientHost, k: Kind) {
        self.lines.push(Line::Title(k));
        let (mut l, sort, reverse) = self.with(|v| {
            let l = if k == Kind::CorrectState { correct(host, &v.correct_states) } else { v.overview(k) };
            (l, v.sort, v.sort_reverse)
        });
        let mut names: HashMap<St, String> = HashMap::new();
        for m in &l {
            for s in [m.expected, m.found] {
                names.entry(s).or_insert_with(|| name(host, s));
            }
        }
        verifier::sort(&mut l, sort, reverse, |s| names[&s].clone());
        self.lines.extend(l.into_iter().map(Line::Data));
    }
}
/// The correct states, counted by the item they need.
fn correct(host: &dyn ClientHost, states: &HashMap<St, i32>) -> Vec<Mismatch> {
    let mut all: Vec<(St, i32)> = states.iter().filter(|(s, _)| !s.is_air()).map(|(s, n)| (*s, *n)).collect();
    all.sort_by_key(|(s, _)| s.0);
    let mut out: Vec<(Option<ItemStack>, Mismatch)> = vec![];
    for (s, n) in all {
        let item = material_item(host, s);
        let same = |a: &Option<ItemStack>| match (a, &item) {
            (Some(a), Some(b)) => a.same_item(b),
            (a, b) => a.is_none() && b.is_none(),
        };
        match out.iter_mut().find(|o| same(&o.0)) {
            Some(o) => o.1.count += n as usize,
            None => out.push((item, Mismatch { kind: Kind::CorrectState, expected: s, found: s, count: n as usize })),
        }
    }
    out.into_iter().map(|o| o.1).collect()
}
impl Logic for Results {
    fn scroll_memory(&self) -> Option<&'static AtomicI32> {
        Some(&SCROLL)
    }
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        let Some((title, layers)) = app::lock().manager.get(self.id).map(|p| (p.name.clone(), p.verify_layers)) else {
            ui.go = Some(Go::Close(true));
            return;
        };
        p.title = tr!("litematica.gui.title.schematic_verifier", title);
        if LAST.swap(self.id, Relaxed) != self.id {
            self.measure(ui.host);
        }
        let mut l = List::new(10, 60, ui.w - 20, ui.h - 94);
        l.entry_height = 22;
        p.list = Some(l);
        let key = |k: &str| format!("litematica.gui.button.schematic_verifier.{k}");
        let diff = g::ENABLE_DIFFERENT_BLOCKS.on();
        let hud_enabled = hud::enabled();
        let (paused, active, finished, ignored, hud_on, status) = self.with(|v| {
            let status = if v.active {
                vec![tr!("litematica.gui.label.schematic_verifier.status.verifying", v.unseen(), v.total_chunks)]
            } else if v.finished {
                let [wb, ws, m, e, d] = [Kind::WrongBlock, Kind::WrongState, Kind::Missing, Kind::Extra, Kind::DiffBlock].map(|k| v.count(k));
                vec![
                    if diff {
                        tr!("litematica.gui.label.schematic_verifier.status.done_errors", wb, ws, m, e, d)
                    } else {
                        tr!("litematica.gui.label.schematic_verifier.status.done_errors.no_diff", wb, ws, m, e)
                    },
                    tr!("litematica.gui.label.schematic_verifier.status.done_correct_total", v.correct, v.schematic_blocks),
                ]
            } else {
                vec![]
            };
            (v.paused(), v.active, v.finished, !v.ignored.is_empty(), hud_enabled && v.hud_on(), status)
        });
        let hud = format!("{}{}{RST}", if hud_on { GREEN } else { RED }, tr!(if hud_on { "litematica.message.value.on" } else { "litematica.message.value.off" }));
        let kind = tr!(if layers { "litematica.gui.label.block_info_list_type.render_layers" } else { "litematica.gui.label.block_info_list_type.all" });
        let first = [
            (tr!(&key(if paused { "resume" } else { "start" })), paused || !active),
            (tr!(&key("stop")), active),
            (tr!(&key("reset_verifier")), active || paused || finished),
            (tr!(&key("range_type"), kind), true),
            (tr!(&key("reset_ignored")), ignored),
            (tr!(&key("toggle_info_hud"), hud), true),
        ];
        let mut x = 12;
        for (k, (t, on)) in first.into_iter().enumerate() {
            let b = Button::new(ui, x, 20, -1, t, move |s: &mut Self, ui, _| {
                match k {
                    0 => s.start(ui),
                    1 => s.with(Verifier::stop),
                    2 => s.with(Verifier::reset),
                    3 => {
                        s.with(Verifier::reset);
                        if let Some(p) = app::lock().manager.get_mut(s.id) {
                            p.verify_layers = !p.verify_layers;
                        }
                    }
                    4 => s.with(|v| v.ignored.clear()),
                    _ => {
                        s.with(Verifier::toggle_hud);
                        if s.with(|v| v.hud_on()) {
                            hud::set_enabled(true);
                        }
                    }
                }
                ui.init = true;
            });
            x += p.button(b.enabled(on)) + 4;
        }
        let mode = *MODE.lock().unwrap();
        x = 12;
        for k in [Kind::All, Kind::WrongBlock, Kind::WrongState, Kind::Extra, Kind::Missing, Kind::CorrectState, Kind::DiffBlock] {
            if k == Kind::DiffBlock && !diff {
                continue;
            }
            let t = if k == Kind::All && !diff { tr!("litematica.gui.label.schematic_verifier_display_type.all_not_ignored") } else { k.display() };
            let b = Button::new(ui, x, 42, -1, t, move |_: &mut Self, ui, _| {
                *MODE.lock().unwrap() = k;
                ui.init = true;
            });
            x += p.button(b.enabled(mode != k)) + 4;
        }
        for (i, t) in status.iter().enumerate() {
            p.label(ui, 12, ui.h - 36 + 14 * i as i32, 12, 0xfff0_f0f0, t);
        }
        menu::main_button(ui, p, ui.w - 10, ui.h - 36);
    }
    fn task_done(&mut self, ui: &mut Ui) {
        self.measure(ui.host);
        ui.init = true;
    }
    fn entries(&mut self, ui: &mut Ui, _f: &str) -> usize {
        self.lines.clear();
        match *MODE.lock().unwrap() {
            Kind::All => {
                for k in [Kind::WrongBlock, Kind::DiffBlock, Kind::WrongState, Kind::Extra, Kind::Missing] {
                    if k != Kind::DiffBlock || g::ENABLE_DIFFERENT_BLOCKS.on() {
                        self.add(ui.host, k);
                    }
                }
            }
            k => self.add(ui.host, k),
        }
        self.lines.len()
    }
    fn select(&mut self, ui: &mut Ui, i: Option<usize>) {
        let Some(l) = i.and_then(|i| self.lines.get(i)).cloned() else { return };
        let at = crate::select_ops::player_pos(ui.host).unwrap_or_default();
        self.with(|v| match l {
            Line::Title(k) => v.toggle_category(k, at),
            Line::Data(m) => v.toggle_entry(m, at),
        });
        if !io::VERIFIER_OVERLAY_ENABLED.on() {
            let o = &hk::TOGGLE_VERIFIER_OVERLAY_RENDERING;
            let keys = crate::input::display(&o.keys(&cfg::lock()));
            msg::gui(msg::Kind::Warning, tr!("litematica.message.warn.schematic_verifier.overlay_disabled", io::VERIFIER_OVERLAY_ENABLED.name, o.name, keys));
        }
    }
    fn mouse(&mut self, _ui: &mut Ui, x: i32, y: i32, _b: i32) -> bool {
        self.mouse = (x, y);
        false
    }
    fn header(&mut self, _ui: &Ui, d: Dim) -> Option<Row<Self>> {
        let x = Self::columns(d.x);
        let (sort, reverse) = self.with(|v| (v.sort as usize, v.sort_reverse));
        let found = *MODE.lock().unwrap() != Kind::CorrectState;
        let mut r = Row::new(d, 0, move |g, over| {
            g.p.rect(d.x, d.y, d.width, d.height, if over { 0xa050_5050 } else { 0xa010_1010 });
            g.p.text(&bold("expected"), x[0], d.y + 7, WHITE);
            if found {
                g.p.text(&bold("found"), x[1], d.y + 7, WHITE);
            }
            g.p.text(&bold("count"), x[2], d.y + 7, WHITE);
            column_header(g, d, &x, sort, reverse);
        });
        r.index = None;
        r.act = Some(std::sync::Arc::new(move |s: &mut Self, ui: &mut Ui, _| {
            if let Some(c) = column_at(d, &x, s.mouse.0, s.mouse.1) {
                s.with(|v| v.set_sort([Sort::Expected, Sort::Found, Sort::Count][c]));
                ui.relist = true;
            }
        }));
        Some(r)
    }
    fn row(&mut self, ui: &Ui, i: usize, d: Dim, odd: bool) -> Row<Self> {
        let line = self.lines[i].clone();
        let selected = self.with(|v| match &line {
            Line::Title(k) => v.category_selected(*k),
            Line::Data(m) => v.entry_selected(m),
        });
        let back = move |g: &mut Gfx2, over: bool| {
            g.p.rect(d.x, d.y, d.width, d.height, if selected { 0xa070_7070 } else if over { 0xa050_5050 } else if odd { 0xa010_1010 } else { 0xa030_3030 });
            if selected {
                g.p.outline(d.x, d.y, d.width, d.height, 0xffe0_e0e0);
            }
        };
        let m = match line {
            Line::Title(k) => {
                return Row::new(d, i, move |g, over| {
                    back(g, over);
                    g.p.text(&format!("{}{}{RST}", k.code(), k.display()), d.x + 4, d.y + 7, WHITE);
                });
            }
            Line::Data(m) => m,
        };
        let x = Self::columns(d.x);
        let both = m.kind != Kind::CorrectState;
        let states: Vec<(St, i32)> = if both { vec![(m.expected, x[0]), (m.found, x[1])] } else { vec![(m.expected, x[0])] };
        let cells: Vec<(String, Option<ItemStack>, i32)> = states
            .into_iter()
            // A flower pot is left to the block model, which is drawn no more.
            .map(|(s, x)| (name(ui.host, s), material_item(ui.host, s).filter(|_| s.id() != "flower_pot"), x))
            .collect();
        let mut r = Row::new(d, i, move |g, over| {
            back(g, over);
            for (name, stack, x) in &cells {
                g.p.text(name, x + 20, d.y + 7, WHITE);
                g.p.rect(*x, d.y + 3, 16, 16, 0x20ff_ffff);
                if let Some(s) = stack {
                    g.p.item(s, *x, d.y + 3);
                }
            }
            g.p.text(&m.count.to_string(), x[2], d.y + 7, WHITE);
        });
        if both {
            let b = Button::new(ui, d.x + d.width, d.y + 1, -1, tr!("litematica.gui.button.schematic_verifier.ignore"), move |s: &mut Self, ui, _| {
                let at = crate::select_ops::player_pos(ui.host);
                s.with(|v| v.ignore(&m, at));
                ui.init = true;
            })
            .from_right();
            let start = b.dim.x;
            r.select_to = start;
            r.button(b);
            let info = BlockInfo::mismatch(ui.host, m.expected, m.found);
            r.hover = Some(Box::new(move |g, _| {
                if g.mx >= start {
                    return;
                }
                let (w, h) = (info.width, info.height);
                let x = if g.mx + 10 + w > g.w { g.mx - w - 10 } else { g.mx + 10 };
                let y = if g.my + h > g.h { g.my - h - 2 } else { g.my };
                g.p.flush();
                info.draw(g.p.out, x, y);
            }));
        }
        r
    }
}
