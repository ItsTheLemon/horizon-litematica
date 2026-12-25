//! `GuiMaterialList`, `WidgetListMaterialList` and `WidgetMaterialListEntry`.
use crate::compat::TextExt;
use std::sync::atomic::AtomicI32;

use mod_api::ClientHost;

use super::kit::*;
use super::menu;
use super::text::matches;
use crate::app;
use crate::cfg;
use crate::hud;
use crate::malilib::gfx::Dim;
use crate::materials::{Entry, List as Materials_, Sort, Source, open};
use crate::msg::{self, Kind};

static SCROLL: AtomicI32 = AtomicI32::new(0);
const EXPORTS: [(&str, &str); 3] = [
    ("write_to_file", "material_list.write_hold_shift_for_csv"),
    ("write_to_json", "material_list.json_hold_shift_for_missing_only"),
    ("export_custom_json", "material_list.export_custom_json"),
];

/// `DataManager.setMaterialList`.
pub fn set_current(l: &Materials_) {
    hud::drop_materials();
    app::lock().materials = Some(l.clone());
}
/// The hotkey's: the last list, or the selected placement's.
pub fn open_current(host: &dyn ClientHost) {
    let mut a = app::lock();
    let last = a.materials.clone();
    let l = last.or_else(|| {
        let id = a.manager.selected?;
        let l = crate::materials::for_placement(host, &mut a, id)?;
        crate::materials::recreate_in(host, &a, &l);
        Some(l)
    });
    drop(a);
    match l {
        Some(l) => super::fresh(Materials::new(l)),
        None => msg::error(tr!("litematica.message.error.no_placement_selected")),
    }
}

pub struct Materials {
    list: Materials_,
    /// `exportType`.
    export: usize,
    shown: Vec<Entry>,
    revision: u32,
    started: bool,
    /// The widest text of each column.
    widths: [i32; 4],
    open_search: bool,
    mouse: (i32, i32),
}
fn bold(key: &str) -> String {
    format!("\u{a7}l{}{RST}", tr!(&format!("litematica.gui.label.material_list.title.{key}")))
}
const HEADERS: [&str; 4] = ["item", "total", "missing", "available"];

impl Materials {
    pub fn new(list: Materials_) -> Self {
        Self { list, export: 0, shown: vec![], revision: 0, started: false, widths: [0; 4], open_search: false, mouse: (0, 0) }
    }
    fn measure(&mut self, host: &dyn ClientHost) {
        self.widths = HEADERS.map(|h| width(host, &bold(h)));
        let l = open(&self.list);
        for e in l.all() {
            let total = e.total.wrapping_mul(l.multiplier);
            let missing = if l.multiplier == 1 { e.missing } else { total };
            let texts = [host.hover_name(&e.stack), total.to_string(), missing.to_string(), e.available.to_string()];
            for (w, t) in self.widths.iter_mut().zip(texts) {
                *w = (*w).max(width(host, &t));
            }
        }
    }
    fn column(&self, x: i32, i: usize) -> i32 {
        [4, 40, 20, 20, 20][..=i].iter().sum::<i32>() + x + self.widths[..i].iter().sum::<i32>()
    }
    fn recreate(&self, ui: &Ui) {
        crate::materials::recreate(ui.host, &self.list);
    }
    /// `getMaterialListDump`, `DataDump` and its file.
    fn dump(&self, host: &dyn ClientHost, csv: bool) -> Option<std::path::PathBuf> {
        let mut l = open(&self.list);
        let mul = l.multiplier;
        let rows: Vec<[String; 6]> = l
            .shown(host, false)
            .iter()
            .map(|e| {
                let stack = host.max_stack_size(e.stack.item()).unwrap_or(64) as f64;
                let total = e.total.wrapping_mul(mul);
                let missing = if mul > 1 { total } else { e.missing };
                let boxes = |n: i32| format!("{:.2} SB", f64::from(n) / (27.0 * stack));
                [host.hover_name(&e.stack), total.to_string(), missing.to_string(), e.available.to_string(), boxes(total), boxes(missing)]
            })
            .collect();
        let total = if mul > 1 { format!("Total (x{mul})") } else { "Total".into() };
        let title = ["Item".into(), total, "Missing".into(), "Available".into(), "Total (sb)".into(), "Missing (sb)".into()];
        let lines = if csv { dump_csv(&title, &rows) } else { dump_ascii(&title, &rows, &l.title()) };
        drop(l);
        let dir = cfg::config_dir();
        let _ = std::fs::create_dir_all(&dir);
        let base = format!("material_list_{}", crate::date::date("yyyy-MM-dd_HH.mm.ss"));
        let ext = if csv { ".csv" } else { ".txt" };
        let f = std::iter::once(String::new()).chain((1..100).map(|i| format!("_{i}"))).map(|p| dir.join(format!("{base}{p}{ext}"))).find(|f| !f.exists())?;
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        match std::fs::write(&f, text) {
            Ok(()) => Some(f),
            Err(e) => {
                log::error!("dumpDataToFile(): Failed to create data dump file '{}': {e}", f.display());
                None
            }
        }
    }
    fn export(&mut self, ui: &mut Ui) {
        let kind = self.export;
        if kind == 2 {
            return ui.child(super::save::Save::materials(self.list.clone()));
        }
        if kind == 1 {
            return crate::recipes::export(ui, &self.list);
        }
        let file = if ui.alt {
            let f = cfg::config_dir().join(format!("material_list_{}.json", crate::date::date("yyyy-MM-dd_HH.mm.ss")));
            open(&self.list).export_json(ui.host, &f).then_some(f)
        } else {
            self.dump(ui.host, ui.shift)
        };
        if let Some(f) = file {
            written(ui, "litematica.message.material_list_written_to_file", &f);
        }
    }
}
/// The message on the screen and the one in the chat.
pub fn written(ui: &Ui, key: &'static str, f: &std::path::Path) {
    ui.message(Kind::Success, tr!(key, crate::schematic::file_name(f)));
    msg::file(key, f);
}
fn dump_ascii(title: &[String; 6], rows: &[[String; 6]], header: &str) -> Vec<String> {
    let len = |s: &str| s.encode_utf16().count();
    let mut w = [0; 6];
    for r in rows.iter().chain([title]) {
        for (w, t) in w.iter_mut().zip(r) {
            *w = (*w).max(len(t));
        }
    }
    let space = w.iter().sum::<usize>() + 15;
    let extra = len(header).saturating_sub(space);
    w[5] += extra;
    let space = space + extra;
    let fill = |s: &str, n: usize| " ".repeat(n - len(s));
    let line = |r: &[String; 6]| {
        let mut o = format!("| {}{} |", r[0], fill(&r[0], w[0]));
        for i in 1..6 {
            o += &format!(" {}{} |", fill(&r[i], w[i]), r[i]);
        }
        o
    };
    let sep = format!("+{}", w.map(|n| "-".repeat(n + 2) + "+").concat());
    let mut out = vec![sep.clone(), format!("| {header}{} |", fill(header, space)), sep.clone(), line(title), sep.clone()];
    out.extend(rows.iter().map(line));
    out.extend([sep.clone(), line(title), sep]);
    out
}
fn dump_csv(title: &[String; 6], rows: &[[String; 6]]) -> Vec<String> {
    let q = |s: &String| s.replace('"', "\"\"").trim().to_string();
    let mut out = vec![title.each_ref().map(|t| format!("\"{}\"", q(t))).join(",")];
    for r in rows {
        let cells: Vec<String> = r.iter().enumerate().map(|(i, t)| if (1..4).contains(&i) { q(t) } else { format!("\"{}\"", q(t)) }).collect();
        out.push(cells.join(","));
    }
    out
}
/// `getFormattedCountString` of the hover box.
fn count(total: i32, stack: i32) -> String {
    let boxes = f64::from(total) / (27.0 * f64::from(stack));
    let sb = tr!("litematica.gui.label.material_list.abbr.shulker_box");
    if total <= stack {
        total.to_string()
    } else if stack == 1 {
        format!("{total} = {boxes:.2} {sb}")
    } else if total % stack > 0 {
        format!("{total} = {} x {stack} + {} = {boxes:.2} {sb}", total / stack, total % stack)
    } else {
        format!("{total} = {} x {stack} = {boxes:.2} {sb}", total / stack)
    }
}
/// `renderColumnHeader`: the sort's arrow and a frame around each column.
pub fn column_header(g: &mut Gfx2, d: Dim, x: &[i32], sort: usize, reverse: bool) {
    let over = column_at(d, x, g.mx, g.my);
    g.p.icon(if reverse { ARROW_UP } else { ARROW_DOWN }, x[sort + 1] - 21, d.y + 3);
    for i in 0..x.len() - 1 {
        g.p.outline(x[i] - 3, d.y + 1, x[i + 1] - x[i] - 2, d.height - 2, if over == Some(i) { WHITE } else { 0xc070_7070 });
    }
}
pub fn column_at(d: Dim, x: &[i32], mx: i32, my: i32) -> Option<usize> {
    let inside = my >= d.y && my <= d.y + d.height && mx >= x[0] && mx < x[x.len() - 1];
    if inside { (1..x.len()).find(|i| mx < x[*i]).map(|i| i - 1) } else { None }
}

// ---- Chest Tracker's `GuiMaterialListMixin` and `WidgetMaterialListEntryMixin`

/// A text of the game's own or another mod's language file, which `tr!` does not hold.
#[allow(dead_code)]
fn game_text(host: &dyn mod_api::ClientHost, key: &str, args: Vec<mod_api::Text>) -> String {
    let t = mod_api::Text::translate(key, args);
    host.text_string(&t).unwrap_or_else(|_| t.plain())
}
#[allow(unused_variables)]
fn chest_tracker_search(ui: &Ui, p: &mut Page<Materials>, x: i32, y: i32) {
    mod_api::if_installed!(ui.host, chesttracker, {
        use chesttracker::api;
        if api::material_search_buttons() {
            let b = Button::new(ui, x, y, -1, game_text(ui.host, "chesttracker.compatibility.litematica.searchMissing", vec![]), |s: &mut Materials, ui, _| {
                let missing: Vec<_> = open(&s.list).missing_only(ui.host, true).into_iter().map(|e| e.stack).collect();
                api::search_missing(ui.host, &missing);
            });
            p.button(b.hover_lines(vec![game_text(ui.host, "chesttracker.title", vec![])]));
        }
        if let Some(on) = api::material_info() {
            let on = on.map(|v| mod_api::Text::translate(if v { "gui.yes" } else { "gui.no" }, vec![]));
            p.hover(Dim::new(ui.w - 36, 10, 11, 11), &game_text(ui.host, "chesttracker.compatibility.litematica.info", on.to_vec()));
        }
    });
}
#[allow(unused_variables)]
fn chest_tracker_icon(g: &mut Gfx2) {
    mod_api::if_installed!(g.host, chesttracker, {
        if chesttracker::api::material_info().is_some() {
            let id = mod_api::Identifier::parse("chesttracker:textures/gui/litematica_icon.png").expect("a fixed id");
            g.p.ops.push(mod_api::GuiDraw::Texture { id, x: g.w - 36, y: 10, w: 11, h: 11, uv: [0.0, 0.0], src: [11, 11], tex: [256, 256], color: WHITE });
        }
    });
}
#[allow(unused_variables)]
fn chest_tracker_row(ui: &Ui, r: &mut Row<Materials>, d: Dim, stack: &mod_api::ItemStack) {
    mod_api::if_installed!(ui.host, chesttracker, {
        if chesttracker::api::material_search_buttons() {
            let x = d.x + d.width - ui.width(&tr!("litematica.gui.button.material_list.ignore")) - 10;
            let stack = stack.clone();
            r.button(Button::new(ui, x, d.y + 1, -1, "Search", move |_: &mut Materials, ui, _| chesttracker::api::search_material(ui.host, &stack)).from_right());
        }
    });
}

impl Logic for Materials {
    fn scroll_memory(&self) -> Option<&'static AtomicI32> {
        Some(&SCROLL)
    }
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        if !std::mem::replace(&mut self.started, true) {
            open(&self.list).update_available(ui.host);
            self.measure(ui.host);
            let none = app::lock().materials.is_none();
            if none {
                set_current(&self.list);
            }
        }
        let hud_on = hud::shows(&self.list);
        let l = open(&self.list);
        self.revision = l.revision;
        p.title = l.title();
        p.hierarchy = false;
        let mut w = List::new(10, 44, ui.w - 20, ui.h - 80);
        w.entry_height = 22;
        w.search = Some(Search::new(12, 52, ui.w - 36, 14, 0, true));
        p.list = Some(w);

        // createMultiplier
        let t = tr!("litematica.gui.label.material_list.multiplier");
        p.label(ui, ui.w - ui.width(&t) - 56, 29, 12, WHITE, &t);
        p.field(ui.w - 52, 26, 40, 16, &l.multiplier.to_string(), 256, FieldKind::Int, |s, ui, t| {
            let mut l = open(&s.list);
            let n = t.parse().unwrap_or(1);
            if n != l.multiplier {
                l.multiplier = n.max(1);
                ui.relist = true;
            }
        });
        p.widgets.push(Widget::Icon(ui.w - 23, 10, INFO));
        p.hover(Dim::new(ui.w - 23, 10, INFO.2, INFO.3), &tr!("litematica.info.material_list"));

        // createButtons
        let key = |k: &str| format!("litematica.gui.button.material_list.{k}");
        let kind = tr!(if l.layers { "litematica.gui.label.block_info_list_type.render_layers" } else { "litematica.gui.label.block_info_list_type.all" });
        let (export, hover) = EXPORTS[self.export];
        let list_type = tr!(&key("list_type"), kind);
        let export = tr!(&key(export));
        let on_off = |k: &str, on| Button::<Self>::on_off(ui, 0, 0, -1, false, &key(k), on, |_, _, _| {}).dim.width;
        let texts = [tr!(&key("refresh_list")), list_type.clone(), tr!(&key("clear_ignored")), tr!(&key("clear_cache")), tr!(&key("export")), export.clone(), t];
        let total = texts.iter().map(|t| ui.width(t)).sum::<i32>() + on_off("hide_available", false) + on_off("toggle_info_hud", false) + 130;
        let mut x = 12;
        let mut y = 24;
        x += 1 + p.button(Button::new(ui, x, y, -1, tr!(&key("refresh_list")), |s: &mut Self, ui, _| {
            s.recreate(ui);
            ui.init = true;
        }));
        if l.supports_layers() {
            x += 1 + p.button(Button::new(ui, x, y, -1, list_type, |s: &mut Self, ui, _| {
                let mut l = open(&s.list);
                l.layers = !l.layers;
                drop(l);
                s.recreate(ui);
                ui.init = true;
            }));
        }
        x += 1 + p.button(Button::on_off(ui, x, y, -1, false, &key("hide_available"), l.hide_available, |s: &mut Self, ui, _| {
            let mut l = open(&s.list);
            l.hide_available = !l.hide_available;
            l.refresh_pre();
            l.refilter();
            ui.init = true;
        }));
        x += 1 + p.button(Button::on_off(ui, x, y, -1, false, &key("toggle_info_hud"), hud_on, |s: &mut Self, ui, _| {
            hud::toggle_materials(&s.list);
            ui.init = true;
        }));
        if ui.w < total {
            (x, y) = (12, ui.h - 22);
        }
        x += 1 + p.button(Button::new(ui, x, y, -1, tr!(&key("clear_ignored")), |s: &mut Self, ui, _| {
            open(&s.list).clear_ignored();
            ui.init = true;
        }));
        let b = Button::new(ui, x, y, -1, tr!(&key("clear_cache")), |_: &mut Self, ui, _| {
            crate::pick::clear_cache();
            msg::timed(Kind::Success, 3000, tr!("litematica.message.material_list.material_cache_cleared"));
            ui.init = true;
        });
        x += 1 + p.button(b.hover(&["litematica.gui.button.hover.material_list.clear_cache"]));
        let b = Button::new(ui, x, y, -1, tr!(&key("export")), |s: &mut Self, ui, _| {
            s.export(ui);
            ui.init = true;
        });
        x += 1 + p.button(b.hover(&["litematica.gui.button.hover.material_list.export_as"]));
        let b = Button::new(ui, x, y, -1, export, |s: &mut Self, ui, b| {
            s.export = (s.export + if b == 1 { 2 } else { 1 }) % 3;
            ui.init = true;
        });
        x += 1 + p.button(b.hover(&[&format!("litematica.gui.button.hover.{hover}")]));
        chest_tracker_search(ui, p, x, y);
        menu::main_button(ui, p, ui.w - 10, ui.h - 36);

        // createCounts
        let (total, wrong) = (l.total, l.mismatched);
        let missing = l.missing - wrong;
        if total != 0 && !matches!(l.source, Source::Area(_)) {
            let key = |k: &str| format!("litematica.gui.label.material_list.progress{k}");
            let part = |n: i64| n as f64 / total as f64 * 100.0;
            let done = part(total - (missing + wrong));
            let t = if missing == 0 && wrong == 0 {
                tr!(&key(".done"), format!("{done:.0} %"))
            } else {
                let [a, b, c] = [("done", done), ("missing", part(missing)), ("mismatch", part(wrong))].map(|(k, n)| tr!(&key(&format!(".{k}")), format!("{n:.1} %")));
                format!("{a} / {b} / {c}")
            };
            let t = format!("{} / {}", tr!("litematica.gui.label.material_list.total", total), tr!(&key(""), t));
            p.label(ui, 12, ui.h - 36, 12, WHITE, &t);
        }
        if ui.host.local_player().is_none() {
            msg::timed(Kind::Warning, 3000, tr!("litematica.message.warn.material_list.no_player_inv"));
        }
    }
    fn over(&mut self, g: &mut Gfx2) {
        chest_tracker_icon(g);
    }
    fn tick(&mut self, ui: &mut Ui) {
        if open(&self.list).revision != self.revision {
            self.task_done(ui);
        }
    }
    fn task_done(&mut self, ui: &mut Ui) {
        self.measure(ui.host);
        ui.init = true;
    }
    fn entries(&mut self, ui: &mut Ui, f: &str) -> usize {
        self.shown = open(&self.list).shown(ui.host, true);
        self.shown.retain(|e| f.is_empty() || matches(&ui.host.hover_name(&e.stack), f) || matches(&e.stack.item().id(ui.host).to_string(), f));
        self.shown.len()
    }
    fn mouse(&mut self, _ui: &mut Ui, x: i32, y: i32, _b: i32) -> bool {
        self.mouse = (x, y);
        false
    }
    fn search_open(&mut self, open: bool) {
        self.open_search = open;
    }
    fn header(&mut self, _ui: &Ui, d: Dim) -> Option<Row<Self>> {
        let x: [i32; 5] = std::array::from_fn(|i| self.column(d.x, i));
        let l = open(&self.list);
        let (sort, reverse, closed) = (l.sort as usize, l.reverse, !self.open_search);
        drop(l);
        let mut r = Row::new(d, 0, move |g, _| {
            g.p.rect(d.x, d.y, d.width, d.height, 0xa010_1010);
            if closed {
                for (i, h) in HEADERS.iter().enumerate() {
                    g.p.text(&bold(h), x[i], d.y + 7, WHITE);
                }
                column_header(g, d, &x, sort, reverse);
            }
        });
        r.index = None;
        r.act = Some(std::sync::Arc::new(move |s: &mut Self, ui: &mut Ui, _| {
            if let Some(c) = column_at(d, &x, s.mouse.0, s.mouse.1) {
                open(&s.list).set_sort([Sort::Name, Sort::Total, Sort::Missing, Sort::Available][c]);
                ui.relist = true;
            }
        }));
        Some(r)
    }
    fn row(&mut self, ui: &Ui, i: usize, d: Dim, odd: bool) -> Row<Self> {
        let e = self.shown[i].clone();
        let mul = open(&self.list).multiplier;
        let x: [i32; 4] = std::array::from_fn(|i| self.column(d.x, i));
        let name = ui.host.hover_name(&e.stack);
        let total = e.total.wrapping_mul(mul);
        let missing = if mul == 1 { e.missing } else { total };
        let enough = e.available >= missing;
        let (c3, c4) = (if missing == 0 { GREEN } else if enough { GOLD } else { RED }, if enough { GREEN } else { RED });
        let texts = [name.clone(), total.to_string(), format!("{c3}{missing}"), format!("{c4}{}", e.available)];
        let stack = e.stack.clone();
        let mut r = Row::new(d, i, move |g, over| {
            g.p.rect(d.x, d.y, d.width, d.height, if over { 0xa070_7070 } else if odd { 0xa010_1010 } else { 0xa030_3030 });
            for (k, t) in texts.iter().enumerate() {
                g.p.text(t, x[k] + if k == 0 { 20 } else { 0 }, d.y + 7, WHITE);
            }
            g.p.rect(x[0], d.y + 3, 16, 16, 0x20ff_ffff);
            g.p.item(&stack, x[0], d.y + 3);
        });
        r.select_to = 0;
        let item = e.stack.item();
        r.button(
            Button::new(ui, d.x + d.width, d.y + 1, -1, tr!("litematica.gui.button.material_list.ignore"), move |s: &mut Self, ui, _| {
                open(&s.list).ignore(item);
                ui.relist = true;
            })
            .from_right(),
        );
        chest_tracker_row(ui, &mut r, d, &e.stack);
        let size = ui.host.max_stack_size(item).unwrap_or(64) as i32;
        let (total, missing) = (count(total, size), count(missing, size));
        let stack = e.stack;
        r.hover = Some(Box::new(move |g, _| {
            let heads = ["item", "total", "missing"].map(|h| bold(h).trim_end_matches(RST).to_string());
            let w1 = heads.iter().map(|h| g.width(h)).max().unwrap_or(0);
            let w2 = (g.width(&name) + 20).max(g.width(&total)).max(g.width(&missing));
            let w = w1 + w2 + 60;
            let mut x = g.mx + 10;
            let y = g.my - 10;
            // Counted against the row's width, as in the original.
            if x + w - 20 >= d.width {
                x -= w + 20;
            }
            let (x1, x2) = (x + 10, x + 10 + w1 + 20);
            g.p.outlined_box(x, y, w, 60, 0xff00_0000, BAR);
            for (i, (h, t)) in heads.iter().zip([&name, &total, &missing]).enumerate() {
                let y = y + 10 + 16 * i as i32;
                g.p.text(h, x1, y, WHITE);
                g.p.text(t, x2 + if i == 0 { 20 } else { 0 }, y, WHITE);
            }
            g.p.rect(x2, y + 6, 16, 16, 0x20ff_ffff);
            g.p.item(&stack, x2, y + 6);
        }));
        r
    }
}
