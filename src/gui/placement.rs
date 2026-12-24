//! `GuiPlacementConfiguration` and `GuiSubRegionConfiguration`.
use super::area::natural;
use super::kit::*;
use super::lists::{dark, list};
use super::menu::{self, To};
use super::text::matches;
use crate::app;
use crate::cfg::Get;
use crate::malilib::gfx::Dim;
use crate::options::generic as g;
use crate::placement::{Placement, Sub};
use crate::pos::{self, P};
use crate::schematic::file_name;
use crate::select_ops::player_pos;

fn amount(ui: &Ui, button: i32) -> i32 {
    (if button == 1 { -1 } else { 1 }) * if ui.shift { 8 } else { 1 } * if ui.alt { 4 } else { 1 }
}
fn state(on: bool) -> (&'static str, String) {
    let c = if on { GREEN } else { RED };
    (c, format!("{c}{}{RST}", tr!(if on { "litematica.message.value.on" } else { "litematica.message.value.off" })))
}
/// The `R` button beside `Enabled`.
fn render_button<S: Logic>(ui: &Ui, p: &mut Page<S>, x: i32, y: i32, on: bool, act: impl Fn(&mut S, &mut Ui, i32) + Send + Sync + 'static) {
    let (c, s) = state(on);
    let t = format!("{c}{}{RST}", tr!("litematica.gui.button.schematic_placement.abbr.rendering"));
    p.button(Button::new(ui, x, y, 20, t, act).hover_lines(vec![tr!("litematica.gui.button.schematic_placement.hover.rendering", s)]));
}
/// A coordinate's label, box, buttons and lock.
struct Coordinates<S: ?Sized> {
    at: P,
    /// Where it is by now, a box being typed in.
    now: fn(&S) -> Option<P>,
    locks: i32,
    set: fn(&mut S, usize, i32),
    lock: fn(&mut S, usize),
}
fn coordinates<S: Logic>(ui: &Ui, p: &mut Page<S>, x: i32, y: i32, c: Coordinates<S>) {
    for axis in 0..3 {
        let y = y + 18 * axis as i32;
        let label = ["X:", "Y:", "Z:"][axis];
        p.label(ui, x, y, 20, WHITE, label);
        let at = x + ui.width(label) + 4;
        let set = c.set;
        if g::OBFUSCATE_COORDINATES.on() {
            p.field(at, y + 2, 70, 14, "???", 256, FieldKind::Text, |_, _, _| {});
        } else {
            p.field(at, y + 2, 70, 14, &c.at[axis].to_string(), 256, FieldKind::Int, move |s, ui, t| {
                if let Ok(v) = t.parse() {
                    set(s, axis, v);
                    ui.update = true;
                }
            });
        }
        let lock = c.lock;
        let hover = tr!("litematica.hud.schematic_placement.hover_info.lock_coordinate");
        p.check(ui, at + 70 + 20, y + 3, c.locks & (1 << axis) != 0, "", Some(&hover), move |s: &mut S, _, _| lock(s, axis));
        let now = c.now;
        let b = Button::icon(x + 85, y + 1, PLUS_MINUS_16, move |s: &mut S, ui, b| {
            if let Some(old) = now(s) {
                set(s, axis, old[axis].wrapping_add(amount(ui, b)));
            }
            ui.init = true;
        });
        p.button(b.hover(&["litematica.gui.button.hover.plus_minus_tip"]));
    }
}

pub struct Configure {
    id: u32,
    name: String,
    shown: Vec<String>,
}
impl Configure {
    pub fn new(id: u32) -> Self {
        Self { id, name: String::new(), shown: vec![] }
    }
    fn get(&self) -> Option<Placement> {
        app::lock().manager.get(self.id).cloned()
    }
}
impl Logic for Configure {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        let Some(pl) = self.get() else {
            ui.go = Some(Go::Close(true));
            return;
        };
        let id = self.id;
        p.title = tr!("litematica.gui.title.configure_schematic_placement");
        let mut l = list(ui, 10, 62, 84, true);
        l.dim.width = ui.w - 150;
        l.browser_width = ui.w - 150;
        l.search = Some(Search::new(12, 66, ui.w - 164, 14, 0, false));
        p.list = Some(l);
        self.name = pl.name.clone();
        let w = 300.min(ui.w - 200);
        p.field(12, 24, w, 16, &pl.name, 256, FieldKind::Text, |s, _, t| s.name = t.into());
        p.button(Button::new(ui, 12 + w + 4, 22, -1, tr!("litematica.gui.button.rename"), move |s: &mut Self, ui, _| {
            if let Some(p) = app::lock().manager.get_mut(id) {
                p.name = s.name.clone();
            }
            ui.init = true;
        }));
        p.label(ui, 14, 48, 20, WHITE, &tr!("litematica.gui.label.schematic_placement.sub_regions", pl.subs.len()));
        let mut x = ui.w - 154;
        for on in [false, true] {
            let t = tr!(if on { "litematica.gui.button.schematic_placement.toggle_all_on" } else { "litematica.gui.button.schematic_placement.toggle_all_off" });
            let b = Button::new(ui, x, 44, -1, t, move |s: &mut Self, ui, _| {
                app::lock().manager.set_subs_enabled(id, on, &s.shown);
                ui.init = true;
            })
            .from_right();
            x = b.dim.x - 2;
            p.button(b);
        }
        let w = 120;
        let x = ui.w - w - 10;
        let mut y = 22;
        let on_off = |ui: &Ui, p: &mut Page<Self>, y: i32, w: i32, key: &str, hover: Option<&str>, on: bool, act: fn(&mut crate::manager::Manager, u32, bool)| {
            let mut b = Button::on_off(ui, x, y, w, false, key, on, move |_: &mut Self, ui, _| {
                act(&mut app::lock().manager, id, !on);
                ui.init = true;
            });
            if let Some(h) = hover {
                b = b.hover(&[h]);
            }
            p.button(b);
        };
        on_off(ui, p, y, w - 22, "litematica.gui.button.schematic_placements.placement_enabled", None, pl.enabled, |m, id, on| m.set_enabled(id, on));
        let render = pl.render;
        render_button(ui, p, x + w - 20, y, render, move |_: &mut Self, ui, _| {
            app::lock().manager.set_render(id, !render);
            ui.init = true;
        });
        y += 21;
        let hover = Some("litematica.gui.button.schematic_placement.hover.lock");
        on_off(ui, p, y, w - 22, "litematica.gui.button.schematic_placements.locked", hover, pl.locked, |m, id, on| {
            if let Some(p) = m.get_mut(id) {
                p.locked = on;
            }
        });
        let (_, s) = state(pl.render_enclosing);
        let b = Button::icon(x + w - 20, y + 2, if pl.render_enclosing { ENCLOSING_ON } else { ENCLOSING_OFF }, move |_: &mut Self, ui, _| {
            app::lock().manager.toggle_enclosing(id);
            ui.init = true;
        });
        p.button(b.hover_lines(vec![tr!("litematica.gui.button.schematic_placement.hover.enclosing_box", s)]));
        y += 21;
        on_off(ui, p, y, w, "litematica.gui.button.schematic_placement.ignore_entities", None, pl.ignore_entities, |m, id, _| m.toggle_ignore_entities(id));
        y += 21;
        p.label(ui, x + 2, y, 20, WHITE, &tr!("litematica.gui.label.placement_settings.placement_origin"));
        y += 14;
        let c = Coordinates::<Self> {
            at: pl.origin,
            now: |s| app::lock().manager.get(s.id).map(|p| p.origin),
            locks: pl.lock_mask,
            set: |s, axis, v| {
                let m = &mut app::lock().manager;
                if let Some(mut o) = m.get(s.id).map(|p| p.origin) {
                    o[axis] = v;
                    m.set_origin(s.id, o);
                }
            },
            lock: |s, axis| {
                if let Some(p) = app::lock().manager.get_mut(s.id) {
                    p.lock_mask ^= 1 << axis;
                }
            },
        };
        coordinates(ui, p, x + 2, y, c);
        y += 56;
        let mut wide = |ui: &Ui, p: &mut Page<Self>, t: String, act: fn(&mut Ui, u32, i32)| {
            p.button(Button::new(ui, x, y, w, t, move |_: &mut Self, ui, b| {
                act(ui, id, b);
                ui.init = true;
            }));
            y += 21;
        };
        wide(ui, p, tr!("litematica.gui.button.move_to_player"), |ui, id, _| {
            if let Some(at) = player_pos(ui.host) {
                app::lock().manager.set_origin(id, at);
            }
        });
        wide(ui, p, tr!("litematica.gui.button.rotation_value", pos::rotation_short(pl.rotation)), |_, id, b| {
            let next = pl_of(id).rotation.cycle(b == 1);
            app::lock().manager.set_rotation(id, next);
        });
        wide(ui, p, tr!("litematica.gui.button.mirror_value", pos::mirror_name(pl.mirror)), |_, id, b| {
            let next = pl_of(id).mirror.cycle(b == 1);
            app::lock().manager.set_mirror(id, next);
        });
        let t = tr!("litematica.gui.button.schematic_placement.reset_sub_region_placements");
        let modified = pl.regions_modified;
        wide(ui, p, if modified { format!("{GOLD}{t}{RST}") } else { t }, |_, id, _| app::lock().manager.reset_subs(id));
        p.buttons.last_mut().expect("just added").enabled = modified;
        y -= 21;

        let (materials, verifier) = (tr!("litematica.gui.button.material_list"), tr!("litematica.gui.button.schematic_verifier"));
        let open_materials = move |_: &mut Self, ui: &mut Ui, _| {
            let l = crate::materials::for_placement(ui.host, &mut app::lock(), id);
            if let Some(l) = l {
                crate::materials::recreate(ui.host, &l);
                super::materials::set_current(&l);
                ui.child(super::materials::Materials::new(l));
            }
        };
        let open_verifier = move |_: &mut Self, ui: &mut Ui, _| ui.child(super::verifier::Results::new(id));
        let back = To::Placements.text();
        if ui.h < 328 {
            let y = ui.h - 22;
            let mut x = 10;
            x += 1 + p.button(Button::new(ui, x, y, -1, materials, open_materials));
            x += 1 + p.button(Button::new(ui, x, y, -1, verifier, open_verifier));
            p.button(Button::new(ui, x, y, -1, back, |_: &mut Self, ui, _| To::Placements.open(ui, false)));
        } else {
            y += 32;
            p.button(Button::new(ui, x, y, w, materials, open_materials));
            p.button(Button::new(ui, x, y + 21, w, verifier, open_verifier));
            p.button(Button::new(ui, ui.w - 9, y + 53, -1, back, |_: &mut Self, ui, _| To::Placements.open(ui, false)).from_right());
        }
    }
    fn entries(&mut self, _ui: &mut Ui, f: &str) -> usize {
        self.shown = self.get().map(|p| p.subs.keys().filter(|n| matches(n, f)).cloned().collect()).unwrap_or_default();
        self.shown.sort_by(|a, b| natural(a, b));
        self.shown.len()
    }
    fn select(&mut self, _ui: &mut Ui, i: Option<usize>) {
        let name = i.and_then(|i| self.shown.get(i)).cloned();
        if let Some(p) = app::lock().manager.get_mut(self.id) {
            p.selected_sub = name.filter(|n| p.selected_sub.as_ref() != Some(n));
        }
    }
    fn row(&mut self, ui: &Ui, i: usize, d: Dim, odd: bool) -> Row<Self> {
        let name = self.shown[i].clone();
        let id = self.id;
        let pl = self.get();
        let Some((pl, sub)) = pl.as_ref().and_then(|p| Some((p, p.subs.get(&name)?))) else { return Row::new(d, i, |_, _| {}) };
        let selected = pl.selected_sub.as_ref() == Some(&name);
        let (n, enabled) = (name.clone(), sub.enabled);
        let on = Button::on_off(ui, d.x + d.width - 2, d.y + 1, -1, true, "litematica.gui.button.schematic_placements.placement_enabled", enabled, move |_: &mut Self, ui, _| {
            app::lock().manager.change_sub(id, &n, false, |s| s.enabled = !s.enabled);
            ui.init = true;
        });
        let n = name.clone();
        let configure = Button::new(ui, on.dim.x - 2, d.y + 1, -1, tr!("litematica.gui.button.schematic_placements.configure"), move |_: &mut Self, ui, _| {
            ui.child(SubRegion::new(id, n.clone()));
        })
        .from_right();
        let start = configure.dim.x - 2;
        let modified = sub.modified();
        let (text, file) = {
            let s = pl.schematic.read().unwrap();
            let key = |k: &str| format!("litematica.gui.label.schematic_placement.{k}");
            let file = s.file.as_ref().map(|f| file_name(f));
            let mut t = vec![
                tr!(&key("schematic_name"), s.meta.name),
                tr!(&key("schematic_file"), file.clone().unwrap_or_else(|| tr!(&key("in_memory")))),
                tr!(&key("origin"), super::coordinates(world_pos(pl, sub))),
            ];
            if let Some(r) = s.regions.get(&name) {
                t.push(tr!("litematica.gui.label.placement_sub.region_size", format!("{} x {} x {}", r.size[0], r.size[1], r.size[2])));
            }
            (t, file.is_some())
        };
        let label = format!("{}{name}", if enabled { GREEN } else { RED });
        let mut r = Row::new(d, i, move |g, over| {
            dark(g, d, over, odd, selected);
            g.p.text(&label, d.x + 20, d.y + 7, WHITE);
            g.p.icon(if file { TYPE_FILE } else { TYPE_MEMORY }, d.x + 2, d.y + 5);
            if modified {
                g.p.icon(NOTICE, start - 13, d.y + 6);
            }
        });
        r.widgets = vec![Widget::Button(on), Widget::Button(configure)];
        r.select_to = start;
        r.hover = Some(Box::new(move |g, _| {
            if modified && g.over(Dim::new(d.x + start - 25, d.y + 6, 11, 11)) {
                g.tooltip(&[tr!("litematica.hud.schematic_placement.hover_info.placement_sub_region_modified")]);
            } else if g.over(Dim::new(d.x, d.y, start - 14, d.height)) {
                g.tooltip(&text);
            }
        }));
        r
    }
}
fn pl_of(id: u32) -> Turn {
    app::lock().manager.get(id).map(|p| Turn { rotation: p.rotation, mirror: p.mirror }).unwrap_or(Turn { rotation: crate::st::Rotation::None, mirror: crate::st::Mirror::None })
}
struct Turn {
    rotation: crate::st::Rotation,
    mirror: crate::st::Mirror,
}
fn world_pos(p: &Placement, s: &Sub) -> P {
    pos::add(pos::transform(s.pos, p.mirror, p.rotation), p.origin)
}

pub struct SubRegion {
    id: u32,
    name: String,
    /// The reset button's place among the buttons.
    reset_at: usize,
}
impl SubRegion {
    pub fn new(id: u32, name: String) -> Self {
        Self { id, name, reset_at: usize::MAX }
    }
    fn reset_text(modified: bool) -> String {
        let t = tr!("litematica.gui.button.placement_sub.reset_sub_region_placement");
        if modified { format!("{GOLD}{t}{RST}") } else { t }
    }
    fn change(&self, f: impl FnOnce(&mut Sub)) {
        app::lock().manager.change_sub(self.id, &self.name, false, f);
    }
}
impl Logic for SubRegion {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        let found = {
            let a = app::lock();
            a.manager.get(self.id).and_then(|p| p.subs.get(&self.name).map(|s| (s.clone(), world_pos(p, s))))
        };
        let Some((sub, at)) = found else {
            ui.go = Some(Go::Close(true));
            return;
        };
        p.title = tr!("litematica.gui.title.configure_schematic_sub_region");
        let w = 120;
        let x = ui.w - w - 10;
        p.label(ui, 20, 26, 16, WHITE, &tr!("litematica.gui.label.placement_sub.region_name", sub.name));
        p.button(Button::on_off(ui, x, 10, w - 22, false, "litematica.gui.button.schematic_placement.region_enabled", sub.enabled, |s: &mut Self, ui, _| {
            s.change(|s| s.enabled = !s.enabled);
            ui.init = true;
        }));
        render_button(ui, p, x + w - 20, 10, sub.rendering, |s: &mut Self, ui, _| {
            app::lock().manager.change_sub(s.id, &s.name, true, |s| s.rendering = !s.rendering);
            ui.init = true;
        });
        p.button(Button::on_off(ui, x, 31, w, false, "litematica.gui.button.schematic_placement.ignore_entities", sub.ignore_entities, |s: &mut Self, ui, _| {
            s.change(|s| s.ignore_entities = !s.ignore_entities);
            ui.init = true;
        }));
        p.label(ui, x, 49, 20, WHITE, &tr!("litematica.gui.label.placement_sub.region_position"));
        let c = Coordinates::<Self> {
            at,
            now: |s| app::lock().manager.get(s.id).and_then(|p| p.subs.get(&s.name).map(|s| world_pos(p, s))),
            locks: sub.lock_mask,
            set: |s, axis, v| {
                let m = &mut app::lock().manager;
                let old = m.get(s.id).and_then(|p| p.subs.get(&s.name).map(|s| world_pos(p, s)));
                if let Some(mut o) = old {
                    o[axis] = v;
                    m.move_sub_to(s.id, &s.name, o);
                }
            },
            lock: |s, axis| {
                if let Some(s) = app::lock().manager.get_mut(s.id).and_then(|p| p.subs.get_mut(&s.name)) {
                    s.lock_mask ^= 1 << axis;
                }
            },
        };
        coordinates(ui, p, x + 2, 63, c);
        let modified = sub.modified();
        let texts: [String; 5] = [
            tr!("litematica.gui.button.move_to_player"),
            tr!("litematica.gui.button.rotation_value", pos::rotation_short(sub.rotation)),
            tr!("litematica.gui.button.mirror_value", pos::mirror_name(sub.mirror)),
            Self::reset_text(modified),
            tr!("litematica.gui.button.placement_sub.slice_type", "todo"),
        ];
        for (k, t) in texts.into_iter().enumerate() {
            let b = Button::new(ui, x, 120 + 21 * k as i32, w, t, move |s: &mut Self, ui, b| {
                match k {
                    0 => {
                        if let Some(at) = player_pos(ui.host) {
                            app::lock().manager.move_sub_to(s.id, &s.name, at);
                        }
                    }
                    1 => s.change(|s| s.rotation = s.rotation.cycle(b == 1)),
                    2 => s.change(|s| s.mirror = s.mirror.cycle(b == 1)),
                    3 => s.change(Sub::reset),
                    _ => {}
                }
                ui.init = true;
            });
            if k == 3 {
                self.reset_at = p.buttons.len();
            }
            p.button(b.enabled(k != 3 || modified));
        }
        let y = ui.h - 36;
        let bw = p.button(Button::new(ui, 10, y, -1, tr!("litematica.gui.button.placement_sub.placement_configuration"), |s: &mut Self, ui, _| {
            ui.fresh(Configure::new(s.id));
        }));
        let menu_w = ui.width(&To::Main.text()) + 20;
        menu::main_button(ui, p, if ui.w >= 270 { ui.w - 10 } else { 10 + bw + 4 + menu_w }, y);
    }
    /// `updateElements`.
    fn update(&mut self, _ui: &mut Ui, p: &mut Page<Self>) {
        let modified = app::lock().manager.get(self.id).and_then(|p| p.subs.get(&self.name)).is_some_and(Sub::modified);
        if let Some(b) = p.buttons.get_mut(self.reset_at) {
            (b.text, b.enabled) = (Self::reset_text(modified), modified);
        }
    }
}
