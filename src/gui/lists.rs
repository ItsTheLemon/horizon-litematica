//! `GuiSchematicLoadedList`, `GuiSchematicPlacementsList` and `GuiTaskManager`.
use super::kit::*;
use super::menu::{self, To};
use super::text::matches;
use crate::app;
use crate::malilib::gfx::Dim;
use crate::msg::Kind;
use crate::placement::Placement;
use crate::schematic::{SchRef, file_name, stem};

/// A list below the title of `h` less than the screen, with or without its search bar.
pub fn list(ui: &Ui, x: i32, y: i32, less: i32, search: bool) -> List {
    let mut l = List::new(x, y, ui.w - 20, ui.h - less);
    l.entry_height = 22;
    if search {
        l.search = Some(Search::new(x + 2, y + 4, ui.w - 20 - 14, 14, 0, false));
        l.offset_y = 17;
    }
    l
}
/// The three shades the simple lists use.
pub fn shade(g: &mut Gfx2, d: Dim, over: bool, odd: bool) {
    g.p.rect(d.x, d.y, d.width, d.height, if over { 0x70ff_ffff } else if odd { 0x20ff_ffff } else { 0x50ff_ffff });
}
/// Those of the lists with a chosen entry.
pub fn dark(g: &mut Gfx2, d: Dim, over: bool, odd: bool, selected: bool) {
    g.p.rect(d.x, d.y, d.width, d.height, if selected || over { 0xa070_7070 } else if odd { 0xa010_1010 } else { 0xa030_3030 });
    if selected {
        g.p.outline(d.x, d.y, d.width, d.height, 0xffe0_e0e0);
    }
}

#[derive(Default)]
pub struct Loaded {
    shown: Vec<SchRef>,
}
impl Logic for Loaded {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        p.title = tr!("litematica.gui.title.manage_loaded_schematics");
        p.list = Some(list(ui, 12, 30, 68, true));
        let y = ui.h - 26;
        let w = menu::button(ui, p, To::Load, 12, y);
        menu::button(ui, p, To::Placements, 12 + w + 4, y);
        menu::main_button(ui, p, ui.w - 10, y);
    }
    fn entries(&mut self, _ui: &mut Ui, f: &str) -> usize {
        self.shown = app::lock()
            .manager
            .schematics
            .iter()
            .filter(|s| {
                let s = s.read().unwrap();
                matches(&s.meta.name, f) || s.file.as_ref().is_some_and(|p| matches(stem(&file_name(p)), f))
            })
            .cloned()
            .collect();
        self.shown.len()
    }
    fn row(&mut self, ui: &Ui, i: usize, d: Dim, odd: bool) -> Row<Self> {
        let sch = self.shown[i].clone();
        let (name, modified, time, file) = {
            let s = sch.read().unwrap();
            (s.meta.name.clone(), s.meta.modified_since_saved, s.meta.modified, s.file.as_ref().map(|p| file_name(p)))
        };
        let mut x = d.x + d.width;
        let mut buttons = vec![];
        for (k, key) in ["unload", "reload", "save_to_file", "create_placement"].into_iter().enumerate() {
            let s = sch.clone();
            let mut b = Button::new(ui, x, d.y + 1, -1, tr!(&format!("litematica.gui.button.{key}")), move |_: &mut Self, ui, _| {
                match k {
                    0 => {
                        let a = &mut *app::lock();
                        a.manager.remove_schematic(&s);
                        ui.relist = true;
                    }
                    1 => {
                        let ok = s.write().unwrap().read_from_file(ui.host);
                        if ok {
                            app::lock().manager.mark_schematic(&s);
                        }
                    }
                    2 => ui.child(super::save::Save::new(Some(s.clone()))),
                    _ => super::place_here(ui, &s),
                }
            })
            .from_right();
            if k == 1 {
                b = b.hover(&["litematica.gui.button.hover.schematic_list.reload_schematic"]);
            }
            x -= b.dim.width + 2;
            buttons.push(Widget::Button(b));
        }
        let start = x;
        let has_file = file.is_some();
        let mut r = Row::new(d, i, move |g, over| {
            shade(g, d, over, odd);
            g.p.text(&name, d.x + 20, d.y + 8, if modified { 0xffff_9010 } else { WHITE });
            g.p.icon(if has_file { TYPE_FILE } else { TYPE_MEMORY }, d.x + 2, d.y + 5);
            if modified {
                g.p.icon(NOTICE, start - 13, d.y + 6);
            }
        });
        r.widgets = buttons;
        let file = file.unwrap_or_else(|| tr!("litematica.gui.label.schematic_placement.in_memory"));
        r.hover = Some(Box::new(move |g, _| {
            if modified && g.over(Dim::new(start - 13, d.y + 6, 11, 11)) {
                g.tooltip(&[tr!("litematica.gui.label.loaded_schematic.modified_on", crate::date::date_of(time, "yyyy-MM-dd HH:mm:ss"))]);
            } else if g.over(Dim::new(d.x, d.y, start - 12, d.height)) {
                g.tooltip(std::slice::from_ref(&file));
            }
        }));
        r
    }
}

#[derive(Default)]
pub struct Placements {
    shown: Vec<u32>,
}
/// The lines a placement shows under the mouse.
fn describe(p: &Placement) -> Vec<String> {
    let s = p.schematic.read().unwrap();
    let file = s.file.as_ref().map_or_else(|| tr!("litematica.gui.label.schematic_placement.in_memory"), |f| file_name(f));
    let z = s.meta.size;
    let key = |k: &str| format!("litematica.gui.label.schematic_placement.{k}");
    vec![
        tr!(&key("schematic_name"), s.meta.name),
        tr!(&key("schematic_file"), file),
        tr!(&key("origin"), super::coordinates(p.origin)),
        tr!(&key("sub_region_count"), p.subs.len()),
        tr!(&key("enclosing_size"), format!("{} x {} x {}", z[0], z[1], z[2])),
    ]
}
impl Logic for Placements {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        p.title = tr!("litematica.gui.title.manage_schematic_placements");
        p.list = Some(list(ui, 12, 30, 64, true));
        menu::button(ui, p, To::Loaded, 12, ui.h - 26);
        menu::main_button(ui, p, ui.w - 10, ui.h - 26);
    }
    fn entries(&mut self, _ui: &mut Ui, f: &str) -> usize {
        self.shown = app::lock()
            .manager
            .list
            .iter()
            .filter(|p| matches(&p.name, f) || p.file().is_some_and(|p| matches(stem(&file_name(&p)), f)))
            .map(|p| p.id)
            .collect();
        self.shown.len()
    }
    fn select(&mut self, _ui: &mut Ui, i: Option<usize>) {
        let id = i.and_then(|i| self.shown.get(i)).copied();
        let m = &mut app::lock().manager;
        m.select(if id == m.selected { None } else { id });
    }
    fn row(&mut self, ui: &Ui, i: usize, d: Dim, odd: bool) -> Row<Self> {
        let id = self.shown[i];
        let a = app::lock();
        let Some(p) = a.manager.get(id) else { return Row::new(d, i, |_, _| {}) };
        let (y, key) = (d.y + 1, |k: &str| format!("litematica.gui.button.schematic_placements.{k}"));
        let remove = Button::new(ui, d.x + d.width - 2, y, -1, tr!(&key("remove")), move |_: &mut Self, ui, _| {
            let m = &mut app::lock().manager;
            if m.get(id).is_some_and(|p| p.locked) && !ui.shift {
                ui.message(Kind::Error, tr!("litematica.error.schematic_placements.remove_fail_locked"));
            } else {
                m.remove(id);
                ui.relist = true;
            }
        })
        .from_right();
        let on = Button::on_off(ui, remove.dim.x - 1, y, -1, true, &key("placement_enabled"), p.enabled, move |_: &mut Self, ui, _| {
            let m = &mut app::lock().manager;
            if let Some(on) = m.get(id).map(|p| p.enabled) {
                m.set_enabled(id, !on);
            }
            ui.relist = true;
        });
        let configure = Button::new(ui, on.dim.x - 2, y, -1, tr!(&key("configure")), move |_: &mut Self, ui, _| {
            ui.child(super::placement::Configure::new(id));
        })
        .from_right();
        let start = configure.dim.x - 1;
        let selected = a.manager.selected == Some(id);
        let name = format!("{}{}", if p.enabled { GREEN } else { RED }, p.name);
        let (file, modified, locked, lines) = (p.file().is_some(), p.regions_modified, p.locked, describe(p));
        let mut r = Row::new(d, i, move |g, over| {
            dark(g, d, over, odd, selected);
            g.p.text(&name, d.x + 20, d.y + 7, WHITE);
            g.p.icon(if file { TYPE_FILE } else { TYPE_MEMORY }, d.x + 2, d.y + 5);
            if modified {
                g.p.icon(NOTICE, start - 13, d.y + 6);
            }
            if locked {
                g.p.icon(LOCKED, start - 26, d.y + 6);
            }
        });
        r.select_to = start;
        r.widgets = vec![Widget::Button(remove), Widget::Button(on), Widget::Button(configure)];
        r.hover = Some(Box::new(move |g, _| {
            // The icons' places are counted from the row's left twice, as in the original.
            if locked && g.over(Dim::new(d.x + start - 38, d.y + 6, 11, 11)) {
                g.tooltip(&[tr!("litematica.hud.schematic_placement.hover_info.placement_locked")]);
            } else if modified && g.over(Dim::new(d.x + start - 25, d.y + 6, 11, 11)) {
                g.tooltip(&[tr!("litematica.hud.schematic_placement.hover_info.placement_modified")]);
            } else if g.over(Dim::new(d.x, d.y, start - 18, d.height)) {
                g.tooltip(&lines);
            }
        }));
        r
    }
}

#[derive(Default)]
pub struct Tasks {
    shown: Vec<crate::tasks::Shown>,
}
impl Logic for Tasks {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        p.title = tr!("litematica.gui.title.task_manager");
        p.list = Some(list(ui, 12, 30, 68, false));
        let b = Button::new(ui, ui.w - 10, ui.h - 26, -1, To::Main.text(), |_: &mut Self, ui, _| To::Main.open(ui, false));
        p.button(b.from_right());
    }
    fn entries(&mut self, _ui: &mut Ui, _f: &str) -> usize {
        self.shown = crate::tasks::shown();
        self.shown.sort_by_key(|t| t.server);
        self.shown.len()
    }
    fn row(&mut self, ui: &Ui, i: usize, d: Dim, odd: bool) -> Row<Self> {
        let t = &self.shown[i];
        let (id, name) = (t.id, t.name.clone());
        let mut r = Row::new(d, i, move |g, over| {
            shade(g, d, over, odd);
            g.p.text(&name, d.x + 4, d.y + 7, WHITE);
        });
        r.button(
            Button::new(ui, d.x + d.width, d.y + 1, -1, tr!("litematica.gui.button.remove"), move |_: &mut Self, ui, _| {
                crate::tasks::remove(id);
                ui.relist = true;
            })
            .from_right(),
        );
        r
    }
}
