//! The area selection screens: `GuiAreaSelectionManager`, `GuiAreaSelectionEditorNormal`, `...Simple` and `...SubRegion`.
use std::path::Path;

use super::browser::{self, Browser, Entry, Panel};
use super::kit::*;
use super::lists::{dark, list};
use super::menu::To;
use super::text::{TextInput, matches};
use crate::app;
use crate::cfg::{self, Get};
use crate::malilib::gfx::Dim;
use crate::msg::{self, Kind};
use crate::options::{generic as g, hotkeys as hk, visuals as v};
use crate::pos::{self, Corner, P};
use crate::schematic::absolute;
use crate::select::{Area, Mode};
use crate::select_ops::player_pos;

/// `SelectionManager.getEditGui`.
pub fn editor() -> Option<Box<dyn Screen>> {
    let (some, mode) = {
        let a = app::lock();
        (a.selections.area().is_some(), a.selections.mode())
    };
    Some(match mode {
        Mode::Normal if !some => {
            msg::gui_or_bar(Kind::Warning, tr!("litematica.error.area_editor.open_gui.no_selection"));
            return None;
        }
        Mode::Normal => Box::new(View::new(Editor::new(Of::Current, Look::Normal))),
        Mode::Simple => Box::new(View::new(Editor::new(Of::Current, Look::Simple))),
    })
}

fn is_json(e: &Entry) -> bool {
    !e.is_dir && e.name.ends_with(".json")
}
fn id_of(e: &Entry) -> String {
    absolute(&e.path())
}

/// `GuiAreaSelectionManager`.
pub struct Manager {
    b: Browser,
    warned: bool,
}
impl Manager {
    pub fn new() -> Self {
        let dir = app::lock().areas_dir();
        Self { b: Browser::new("area_selections", dir.clone(), dir, browser::json_files, Panel::None), warned: false }
    }
}
impl Logic for Manager {
    fn browser(&mut self) -> Option<&mut Browser> {
        Some(&mut self.b)
    }
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        self.b.place(10, 50, ui.w - 20, ui.h - 68, 0);
        self.b.entry_height = 22;
        self.b.keyboard = false;
        p.title = tr!("litematica.gui.title.area_selection_manager");
        let (simple, current) = {
            let a = app::lock();
            (a.selections.mode() == Mode::Simple, a.selections.current.clone())
        };
        if simple && !std::mem::replace(&mut self.warned, true) {
            ui.message(Kind::Warning, tr!("litematica.message.warn.area_selection.browser_open_in_simple_mode"));
        }
        let b = Button::new(ui, 10, 24, -1, To::AreaEditor.text(), |_: &mut Self, ui, _| To::AreaEditor.open(ui, true));
        p.button(b.with_icon(B_AREA_EDITOR, true));
        let mut x = ui.w - 13;
        for (k, key) in ["unselect", "create_selection_from_placement", "create_new_selection"].into_iter().enumerate() {
            let mut b = Button::new(ui, x - 2, 24, -1, tr!(&format!("litematica.gui.button.area_selections.{key}")), move |s: &mut Self, ui, _| {
                let dir = s.b.dir.clone();
                match k {
                    0 => {
                        app::lock().selections.set_current(None);
                        ui.init = true;
                    }
                    1 => {
                        let Some(pl) = app::lock().manager.current().cloned() else {
                            return ui.message(Kind::Error, tr!("litematica.error.area_selection.no_placement_selected"));
                        };
                        let (name, here) = (pl.name.clone(), msg::here());
                        ui.child(TextInput::new("litematica.gui.title.create_area_selection_from_placement", &name, 256, move |_, name| {
                            let ok = app::lock().selections.create_from_placement(&dir, &pl, name);
                            if ok {
                                msg::add(here, Kind::Success, tr!("litematica.message.area_selections.selection_created_from_placement", name));
                            }
                            ok
                        }));
                    }
                    _ => ui.child(TextInput::new("litematica.gui.title.create_area_selection", "", 256, move |ui, name| {
                        let at = player_pos(ui.host).unwrap_or_default();
                        app::lock().selections.create(&dir, name, at);
                        true
                    })),
                }
            })
            .from_right();
            if k == 0 {
                b = b.hover(&["litematica.gui.button.hover.area_selections.unselect"]);
            }
            x = b.dim.x;
            p.button(b);
        }
        if let Some(id) = current {
            let base = absolute(&self.b.root);
            if let Some(rest) = id.get(base.len() + 1..).filter(|r| !r.is_empty()) {
                let t = tr!("litematica.gui.label.area_selection_manager.current_selection", crate::schematic::stem(rest));
                p.label(ui, 10, ui.h - 15, 14, WHITE, &t);
            }
        }
    }
    fn select(&mut self, ui: &mut Ui, _i: Option<usize>) {
        if let Some(e) = self.b.selected.as_ref().filter(|e| is_json(e)) {
            let id = id_of(e);
            let s = &mut app::lock().selections;
            let same = s.current.as_deref() == Some(&id);
            s.set_current(if same { None } else { Some(&id) });
            ui.init = true;
        }
    }
    fn file_row(&mut self, ui: &Ui, i: usize, d: Dim, odd: bool, last: bool) -> Row<Self> {
        let e = self.b.entries[i].clone();
        if !is_json(&e) {
            return self.b.row(i, d, odd, last);
        }
        let id = id_of(&e);
        let mut a = app::lock();
        let selected = a.selections.current.as_deref() == Some(&id);
        let area = a.selections.load_read_only(&id).cloned();
        drop(a);
        let name = area.as_ref().map_or("<error>".into(), |a| format!("{}{}", e.prefix, a.name));
        let mut x = d.x + d.width - 2;
        let mut buttons = vec![];
        for (k, t) in [format!("{RED}-"), tr!("litematica.gui.button.rename"), tr!("litematica.gui.button.copy"), tr!("litematica.gui.button.configure")].into_iter().enumerate() {
            let w = (ui.width(&t) + 10).max(20);
            let (id, dir) = (id.clone(), e.dir.clone());
            x -= w;
            buttons.push(Widget::Button(Button::new(ui, x, d.y + 1, w, t, move |_: &mut Self, ui, _| act(ui, k, &id, &dir))));
            x -= 2;
        }
        let start = x;
        let mut r = Row::new(d, i, move |g, over| {
            g.p.rect(d.x, d.y, d.width, d.height, if selected || over { 0x70ff_ffff } else if odd { 0x20ff_ffff } else { 0x38ff_ffff });
            // `Icons.DUMMY.getIconForFile` has the file's own.
            g.p.icon(FILE_JSON, d.x, d.y + (d.height - 12) / 2);
            if selected {
                g.p.outline(d.x, d.y, d.width, d.height, 0xeeee_eeee);
            }
            g.p.text(&name, d.x + 16, d.y + (d.height - 9) / 2 + 1, WHITE);
        });
        r.widgets = buttons;
        r.select_to = start;
        let lines = area.map(|a| {
            let kind = tr!(if a.explicit_origin.is_none() { "litematica.gui.label.origin.auto" } else { "litematica.gui.label.origin.manual" });
            let o = format!("{} ({kind})", super::coordinates(a.effective_origin()));
            vec![tr!("litematica.gui.label.area_selection_origin", o), tr!("litematica.gui.label.area_selection_box_count", a.boxes.len())]
        });
        r.hover = Some(Box::new(move |g, _| {
            if g.over(Dim::new(d.x, d.y, start - 12, d.height)) {
                g.tooltip(lines.as_deref().unwrap_or_default());
            }
        }));
        r
    }
}
/// The buttons of an area selection file.
fn act(ui: &mut Ui, k: usize, id: &str, dir: &Path) {
    // Removing does not read the file: only what is loaded goes.
    let area = if k == 0 { None } else { app::lock().selections.load(id).map(|a| a.name.clone()) };
    let rename = |title: String, name: &str, copy: bool| {
        let (id, dir) = (id.to_string(), dir.to_path_buf());
        TextInput::titled(title, name, 160, move |_, new| app::lock().selections.rename(&dir, &id, new, copy))
    };
    match (k, area) {
        (0, _) => {
            app::lock().selections.remove(id);
        }
        (1, name) => ui.child(rename(tr!("litematica.gui.title.rename_area_selection"), name.as_deref().unwrap_or("<error>"), false)),
        (2, Some(name)) => ui.child(rename(tr!("litematica.gui.title.copy_area_selection", name), &name, true)),
        (2, None) => ui.message(Kind::Error, tr!("litematica.error.area_selection.failed_to_load")),
        (_, Some(_)) => ui.child(Editor::new(Of::Id(id.into()), Look::Normal)),
        _ => {}
    }
    ui.relist = true;
}

/// Which selection an editor changes.
#[derive(Clone, PartialEq, Debug)]
enum Of {
    Current,
    Id(String),
}
impl Of {
    fn with<R>(&self, f: impl FnOnce(&mut Area) -> R) -> Option<R> {
        let a = &mut *app::lock();
        match self {
            Of::Current => a.selections.area_mut(),
            Of::Id(i) => a.selections.load(i),
        }
        .map(f)
    }
}
#[derive(Clone, PartialEq, Debug)]
enum Look {
    Normal,
    Simple,
    Sub(String),
}
pub struct Editor {
    of: Of,
    id: Option<String>,
    look: Look,
    name: String,
    box_name: String,
    shown: Vec<String>,
}
/// `createCoordinateInputs`' corners as the boxes see them.
const NONE: Corner = Corner::None;

impl Editor {
    fn new(of: Of, look: Look) -> Self {
        let id = match &of {
            Of::Current => app::lock().selections.current_id().map(str::to_string),
            Of::Id(i) => Some(i.clone()),
        };
        Self { of, id, look, name: String::new(), box_name: String::new(), shown: vec![] }
    }
    /// `getBox`.
    fn box_name_of(look: &Look, a: &Area) -> Option<String> {
        match look {
            Look::Normal => None,
            Look::Simple => a.current.clone(),
            Look::Sub(n) => Some(n.clone()),
        }
    }
    fn set(&self, c: Corner, axis: usize, f: impl FnOnce(i32) -> i32) {
        let look = &self.look;
        self.of.with(|a| {
            let name = Self::box_name_of(look, a);
            let old = match &name {
                _ if c == NONE => Some(a.effective_origin()),
                Some(n) => a.boxes.get(n).and_then(|b| b.get(c)),
                None => None,
            };
            a.set_coordinate(name.as_deref(), c, axis, f(old.map_or(0, |p| p[axis])));
        });
    }
    fn rename(&mut self) {
        let new = self.name.clone();
        if self.look == Look::Simple || crate::projects::is_open() {
            self.of.with(|a| {
                a.rename_single(&new);
                a.name = new;
            });
        } else if let Some(id) = self.id.clone() {
            let s = &mut app::lock().selections;
            let dir = Path::new(&id).parent().map(Path::to_path_buf).unwrap_or_default();
            if s.rename(&dir, &id, &new, false) && matches!(self.of, Of::Id(_)) {
                self.of = Of::Id(absolute(&dir.join(format!("{}.json", crate::schematic::safe_file_name(&new)))));
            }
            self.id = s.current_id().map(str::to_string);
        }
    }
    fn toggle_origin(&self, ui: &Ui) {
        let look = self.look.clone();
        let at = player_pos(ui.host);
        self.of.with(|a| {
            let new = match (&look, a.explicit_origin) {
                (_, Some(_)) => None,
                (Look::Normal, None) => at,
                (Look::Simple, None) => a.selected_box().and_then(|b| b.bb()).map(|b| b.min),
                (Look::Sub(_), None) => return,
            };
            a.set_origin(new);
        });
    }
    /// `createCoordinateInputs`; the y below it.
    fn coordinates(&self, ui: &Ui, p: &mut Page<Self>, a: &Area, x: i32, y: i32, c: Corner) -> i32 {
        let b = Self::box_name_of(&self.look, a).and_then(|n| a.boxes.get(&n).cloned());
        let (key, on, at): (_, _, P) = match c {
            Corner::None => ("origin", a.origin_selected, a.effective_origin()),
            Corner::One | Corner::Two => {
                let on = a.selected_box().is_some_and(|b| b.corner == c);
                (if c == Corner::One { "corner_1" } else { "corner_2" }, on, b.and_then(|b| b.get(c)).unwrap_or_default())
            }
        };
        p.check(ui, x, y + 3, on, &tr!(&format!("litematica.gui.label.area_editor.{key}")), None, move |s: &mut Self, ui, _| {
            s.of.with(|a| {
                if c == NONE {
                    a.origin_selected = !on;
                    if !on {
                        a.corner(NONE);
                    }
                } else {
                    if !on {
                        a.origin_selected = false;
                    }
                    a.corner(if on { NONE } else { c });
                }
            });
            ui.init = true;
        });
        for axis in 0..3 {
            let y = y + 14 + 20 * axis as i32;
            p.label(ui, x, y, 20, WHITE, ["X:", "Y:", "Z:"][axis]);
            if g::OBFUSCATE_COORDINATES.on() {
                p.field(x + 12, y + 2, 68, 16, "???", 256, FieldKind::Text, |_, _, _| {});
            } else {
                p.field(x + 12, y + 2, 68, 16, &at[axis].to_string(), 256, FieldKind::Int, move |s, _, t| {
                    if let Ok(v) = t.parse() {
                        s.set(c, axis, |_| v);
                    }
                });
            }
            let b = Button::icon(x + 12 + 68 + 4, y + 2, PLUS_MINUS_16, move |s: &mut Self, ui, b| {
                let n = amount(ui, b);
                s.set(c, axis, |v| v.wrapping_add(n));
                ui.init = true;
            });
            p.button(b.hover(&["litematica.gui.button.hover.plus_minus_tip_ctrl_alt_shift"]));
        }
        p.button(Button::new(ui, x + 10, y + 14 + 62, -1, tr!("litematica.gui.button.move_to_player"), move |s: &mut Self, ui, _| {
            if let Some(at) = player_pos(ui.host) {
                s.of.with(|a| if c == NONE { a.set_origin(Some(at)) } else { a.set_corner_pos(c, at) });
            }
            ui.init = true;
        }));
        y + 14 + 62 + 22
    }
    fn create_button(&self, ui: &Ui, p: &mut Page<Self>, x: i32, y: i32) -> i32 {
        let project = crate::projects::is_open();
        let t = tr!(if project { "litematica.gui.button.save_new_schematic_version" } else { "litematica.gui.button.area_editor.create_schematic" });
        let mut b = Button::new(ui, x, y, -1, t, |_: &mut Self, ui, _| {
            let shift = ui.shift;
            super::later(move |n| {
                crate::ops::save_schematic(n, shift);
            });
        });
        if !project {
            b = b.hover(&["litematica.gui.button.hover.area_editor.shift_for_in_memory"]);
        }
        p.button(b)
    }
    fn analyze_button(ui: &Ui, p: &mut Page<Self>, x: i32, y: i32) {
        p.button(Button::new(ui, x, y, -1, tr!("litematica.gui.button.area_editor.analyze_area"), |s: &mut Self, ui, _| {
            let Some(a) = s.of.with(|a| a.clone()) else { return };
            let l = crate::materials::for_area(a);
            super::materials::set_current(&l);
            ui.fresh(super::materials::Materials::new(l.clone()));
            crate::materials::recreate(ui.host, &l);
        }));
    }
    fn origin_button(ui: &Ui, p: &mut Page<Self>, a: &Area, x: i32, y: i32) -> i32 {
        let on = a.explicit_origin.is_some();
        p.button(Button::on_off(ui, x, y, -1, false, "litematica.gui.button.area_editor.origin_enabled", on, |s: &mut Self, ui, _| {
            s.toggle_origin(ui);
            ui.init = true;
        }))
    }
    /// `addRenderingDisabledWarning`.
    fn warning(ui: &Ui, p: &mut Page<Self>, x: i32, y: i32) {
        if v::ENABLE_AREA_SELECTION_RENDERING.on() {
            return;
        }
        let o = &hk::TOGGLE_AREA_SELECTION_RENDERING;
        let keys = crate::input::display(&o.keys(&cfg::lock()));
        let t = tr!("litematica.warning.area_editor.area_rendering_disabled", v::ENABLE_AREA_SELECTION_RENDERING.name, o.name, keys);
        let w = ui.w - x - 20;
        let lines: Vec<String> = split(ui.host, &t, w).iter().map(|l| ui.host.text_string(l).unwrap_or_default()).collect();
        p.widgets.push(Widget::Label(Label { dim: Dim::new(x, y, w, lines.len() as i32 * 10), lines, color: 0xffff_aa00, centered: false }));
    }
    fn box_field(&mut self, ui: &Ui, p: &mut Page<Self>, y: i32) {
        p.label(ui, 12, y, 16, WHITE, &tr!("litematica.gui.label.area_editor.box_name"));
        p.field(12, y + 15, 202, 16, &self.box_name, 256, FieldKind::Text, |s, _, t| s.box_name = t.into());
        p.button(Button::new(ui, 12 + 202 + 4, y + 13, -1, tr!("litematica.gui.button.area_editor.set_box_name"), |s: &mut Self, ui, _| {
            let (look, new) = (s.look.clone(), s.box_name.clone());
            let ok = s.of.with(|a| Self::box_name_of(&look, a).is_some_and(|old| a.rename_box(&old, &new, false)));
            if let (Look::Sub(n), Some(true)) = (&mut s.look, ok) {
                *n = new;
            }
            ui.init = true;
        }));
    }
}
/// The buttons that nudge a coordinate.
pub fn amount(ui: &Ui, button: i32) -> i32 {
    let mut n = if button == 1 { -1 } else { 1 };
    if ui.ctrl {
        n *= 100;
    }
    if ui.shift {
        n *= 10;
    }
    if ui.alt {
        n *= 5;
    }
    n
}
fn rows_of(s: &Editor, a: &Area, f: &str) -> Vec<String> {
    let _ = s;
    let mut l: Vec<String> = a.boxes.keys().filter(|n| matches(n, f)).cloned().collect();
    l.sort_by(|a, b| natural(a, b));
    l
}
/// `AlphaNumStringComparator`: runs of digits compare as numbers.
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    fn runs(s: &str) -> Vec<(bool, String)> {
        let mut out: Vec<(bool, String)> = vec![];
        for c in s.chars() {
            match out.last_mut() {
                Some((d, r)) if *d == c.is_ascii_digit() => r.push(c),
                _ => out.push((c.is_ascii_digit(), c.to_string())),
            }
        }
        out
    }
    for (x, y) in runs(a).iter().zip(&runs(b)) {
        let o = if x.0 && y.0 { x.1.len().cmp(&y.1.len()).then_with(|| x.1.cmp(&y.1)) } else { x.1.cmp(&y.1) };
        if o.is_ne() {
            return o;
        }
    }
    a.len().cmp(&b.len())
}

impl Logic for Editor {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        p.hierarchy = false;
        let project = crate::projects::is_open();
        p.title = tr!(match self.look {
            Look::Sub(_) => "litematica.gui.title.area_editor_sub_region",
            _ if project => "litematica.gui.title.area_editor_normal_schematic_projects",
            Look::Normal => "litematica.gui.title.area_editor_normal",
            Look::Simple => "litematica.gui.title.area_editor_simple",
        });
        let Some(a) = self.of.with(|a| a.clone()) else {
            p.label(ui, 20, 30, 12, 0xffff_aa00, &tr!("litematica.error.area_editor.no_selection"));
            return;
        };
        self.name = a.name.clone();
        self.box_name = Self::box_name_of(&self.look, &a).unwrap_or_default();
        let sub = matches!(self.look, Look::Sub(_));
        let (mut x_origin, mut x_set) = (0, 0);
        if !sub {
            let mut x = 10;
            let mode = app::lock().selections.mode();
            x += 4 + p.button(Button::new(ui, x, 24, -1, tr!("litematica.gui.button.area_editor.change_selection_mode", mode.display()), |_: &mut Self, ui, _| {
                let s = &mut app::lock().selections;
                if s.mode() == Mode::Simple && s.normal().is_none() && !crate::projects::is_open() {
                    ui.message(Kind::Warning, tr!("litematica.error.area_editor.switch_mode.no_selection"));
                    ui.init = true;
                } else {
                    s.switch_mode();
                    super::later(|_| {
                        if let Some(e) = editor() {
                            super::show(Go::Fresh(e));
                        }
                    });
                }
            }));
            let corners = tr!("litematica.gui.button.area_editor.change_corner_mode", crate::hud::choice(&g::SELECTION_CORNERS_MODE));
            x += 4 + p.button(Button::new(ui, x, 24, -1, corners, |_: &mut Self, ui, _| {
                let mut c = cfg::lock();
                g::SELECTION_CORNERS_MODE.cycle(&mut c, false);
                c.save_if_dirty();
                drop(c);
                ui.init = true;
            }));
            x_origin = x;
            p.label(ui, 12, 44, 16, WHITE, &tr!("litematica.gui.label.area_editor.selection_name"));
            p.field(12, 59, 202, 16, &a.name, 256, FieldKind::Text, |s, _, t| s.name = t.into());
            let b = Button::new(ui, 12 + 206, 57, -1, tr!("litematica.gui.button.area_editor.set_selection_name"), |s: &mut Self, ui, _| {
                s.rename();
                ui.init = true;
            });
            x_set = 12 + 206 + p.button(b) + 10;
        }
        match self.look {
            Look::Normal => {
                let y = 81;
                let mut x = 10;
                x += 4 + p.button(Button::new(ui, x, y, -1, tr!("litematica.gui.button.area_editor.create_sub_region"), |s: &mut Self, ui, _| {
                    let of = s.of.clone();
                    ui.child(TextInput::new("litematica.gui.title.area_editor.sub_region_name", "", 512, move |ui, name| {
                        let _ = &of;
                        app::lock().create_sub_region_named(ui.host, name)
                    }));
                }));
                x += 4 + Self::origin_button(ui, p, &a, x, y);
                x += 4 + self.create_button(ui, p, x, y);
                if a.explicit_origin.is_some() {
                    if x_set - x > 5 {
                        x = x_set + 5;
                    }
                    self.coordinates(ui, p, &a, x.max(x_origin), 5, NONE);
                }
                p.label(ui, 12, 104, 16, WHITE, &format!("\u{a7}l{}", tr!("litematica.gui.label.area_editor.sub_regions", a.boxes.len())));
                Self::warning(ui, p, 120, 106);
                let y = ui.h - 26;
                let mut b = Button::new(ui, 12, y, -1, To::AreaBrowser.text(), |_: &mut Self, ui, _| To::AreaBrowser.open(ui, false)).with_icon(B_AREA_SELECTION, true);
                if project {
                    b = b.enabled(false).hover(&["litematica.gui.button.hover.schematic_projects.area_browser_disabled_currently_in_projects_mode"]);
                }
                let w = p.button(b);
                Self::analyze_button(ui, p, 12 + w + 4, y);
                p.button(Button::new(ui, ui.w - 10, y, -1, To::Main.text(), |_: &mut Self, ui, _| To::Main.open(ui, false)).from_right());
                p.list = Some(list(ui, 8, 116, 146, true));
            }
            Look::Simple => {
                self.box_field(ui, p, 77);
                Self::origin_button(ui, p, &a, x_origin, 24);
                self.coordinates(ui, p, &a, 12, 110, Corner::One);
                let y = self.coordinates(ui, p, &a, 122, 110, Corner::Two);
                Self::analyze_button(ui, p, 132, y);
                if a.explicit_origin.is_some() {
                    self.coordinates(ui, p, &a, 232, 110, NONE);
                }
                self.create_button(ui, p, 22, y);
                Self::warning(ui, p, 250, 48);
            }
            Look::Sub(_) => {
                self.box_field(ui, p, 24);
                self.coordinates(ui, p, &a, 12, 57, Corner::One);
                self.coordinates(ui, p, &a, 122, 57, Corner::Two);
            }
        }
    }
    fn entries(&mut self, _ui: &mut Ui, f: &str) -> usize {
        self.shown = self.of.with(|a| a.clone()).map(|a| rows_of(self, &a, f)).unwrap_or_default();
        self.shown.len()
    }
    fn select(&mut self, _ui: &mut Ui, i: Option<usize>) {
        let name = i.and_then(|i| self.shown.get(i)).cloned();
        self.of.with(|a| {
            let same = name.is_some() && a.current == name;
            a.select(name.as_deref().filter(|_| !same));
        });
    }
    fn row(&mut self, ui: &Ui, i: usize, d: Dim, odd: bool) -> Row<Self> {
        let name = self.shown[i].clone();
        let (selected, b) = self.of.with(|a| (a.current.as_ref() == Some(&name), a.boxes.get(&name).cloned())).unwrap_or_default();
        let mut x = d.x + d.width - 2;
        let mut buttons = vec![];
        for (k, t) in [format!("{RED}-"), tr!("litematica.gui.button.rename"), tr!("litematica.gui.button.configure")].into_iter().enumerate() {
            let name = name.clone();
            let b = Button::new(ui, x, d.y + 1, -1, t, move |s: &mut Self, ui, _| {
                let (of, name) = (s.of.clone(), name.clone());
                match k {
                    0 => {
                        of.with(|a| a.remove_box(&name));
                        ui.init = true;
                    }
                    1 => ui.child(TextInput::new("litematica.gui.title.rename_area_sub_region", &name.clone(), 160, move |_, new| {
                        of.with(|a| a.rename_box(&name, new, true)).unwrap_or(false)
                    })),
                    _ => ui.child(Editor::new(of, Look::Sub(name))),
                }
            })
            .from_right();
            x = b.dim.x - 1;
            buttons.push(Widget::Button(b));
        }
        let start = x;
        let mut r = Row::new(d, i, move |g, over| {
            dark(g, d, over, odd, selected);
            g.p.text(&name, d.x + 2, d.y + 7, WHITE);
        });
        r.widgets = buttons;
        r.select_to = start;
        r.hover = Some(Box::new(move |g, _| {
            let Some(b) = b.as_ref().filter(|_| g.over(Dim::new(d.x, d.y, start - 12, d.height))) else { return };
            let mut t = vec![];
            for (k, p) in [("pos1", b.pos1), ("pos2", b.pos2)] {
                if let Some(p) = p {
                    t.push(format!("{}: {}", tr!(&format!("litematica.gui.label.area_editor.{k}")), super::coordinates(p)));
                }
            }
            if let (Some(p), Some(q)) = (b.pos1, b.pos2) {
                let s = pos::size_from_end(pos::sub(q, p)).map(i32::abs);
                t.push(format!("{}: {} x {} x {}", tr!("litematica.gui.label.area_editor.dimensions"), s[0], s[1], s[2]));
            }
            g.tooltip(&t);
        }));
        r
    }
}
