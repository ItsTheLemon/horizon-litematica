//! `GuiMainMenu`, its buttons on the other screens, and `GuiRenderLayer`.
use super::kit::*;
use crate::app;
use crate::cfg::Get;
use crate::options::generic as g;
use crate::pos::{Axis, LayerMode, LayerRange};
use crate::select::Mode;

/// `ButtonListenerChangeMenu.ButtonType`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum To {
    Loaded,
    Placements,
    AreaBrowser,
    AreaEditor,
    Load,
    Manager,
    Tasks,
    Projects,
    Configs,
    Main,
}
impl To {
    const ALL: [To; 10] =
        [To::Loaded, To::Placements, To::AreaBrowser, To::AreaEditor, To::Load, To::Manager, To::Tasks, To::Projects, To::Configs, To::Main];
    pub fn text(self) -> String {
        let k = match self {
            To::Loaded => "show_loaded_schematics",
            To::Placements => "show_schematic_placements",
            To::AreaBrowser => "show_area_selections",
            To::AreaEditor => "area_editor",
            To::Load => "load_schematics_to_memory",
            To::Manager => "schematic_manager",
            To::Tasks => "task_manager",
            To::Projects => "schematic_projects_manager",
            To::Configs => "configuration_menu",
            To::Main => "to_main_menu",
        };
        tr!(&format!("litematica.gui.button.change_menu.{k}"))
    }
    fn icon(self) -> Option<Icon> {
        Some(match self {
            To::Loaded => B_LOADED,
            To::Placements => B_PLACEMENTS,
            To::AreaBrowser => B_AREA_SELECTION,
            To::AreaEditor => B_AREA_EDITOR,
            To::Load => B_BROWSER,
            To::Manager => B_MANAGER,
            To::Tasks => B_TASKS,
            To::Projects => B_PROJECTS,
            To::Configs => B_CONFIGURATION,
            To::Main => return None,
        })
    }
    /// `child`: this screen is the new one's parent, otherwise its own parent is.
    pub fn open(self, ui: &mut Ui, child: bool) {
        let screen: Box<dyn Screen> = match self {
            To::Loaded => Box::new(View::new(super::lists::Loaded::default())),
            To::Placements => Box::new(View::new(super::lists::Placements::default())),
            To::AreaBrowser => Box::new(View::new(super::area::Manager::new())),
            To::AreaEditor => match super::area::editor() {
                Some(s) => s,
                None => return,
            },
            To::Load => Box::new(View::new(super::load::Load::new())),
            To::Manager => Box::new(View::new(super::manage::Manage::new())),
            To::Tasks => Box::new(View::new(super::lists::Tasks::default())),
            To::Projects => return super::projects::open_screen(),
            To::Configs => return super::config::open(),
            To::Main => Box::new(View::new(MainMenu)),
        };
        ui.go = Some(if child { Go::Child(screen) } else { Go::Sibling(screen) });
    }
}
/// A menu's button on another screen: with its icon, or the main menu's at the right.
pub fn button<S: Logic>(ui: &Ui, p: &mut Page<S>, to: To, x: i32, y: i32) -> i32 {
    let t = to.text();
    let w = ui.width(&t) + 30;
    let mut b = Button::new(ui, x, y, w, t, move |_: &mut S, ui, _| to.open(ui, false));
    if let Some(i) = to.icon() {
        b = b.with_icon(i, false);
    }
    p.button(b)
}
/// `x` is the right edge.
pub fn main_button<S: Logic>(ui: &Ui, p: &mut Page<S>, right: i32, y: i32) -> i32 {
    let t = To::Main.text();
    let w = ui.width(&t) + 20;
    p.button(Button::new(ui, right - w, y, w, t, |_: &mut S, ui, _| To::Main.open(ui, false)))
}
/// The same with `ButtonListenerChangeMenu(type, null)`: the main menu then has no parent.
pub fn main_button_alone<S: Logic>(ui: &Ui, p: &mut Page<S>, right: i32, y: i32) -> i32 {
    let t = To::Main.text();
    let w = ui.width(&t) + 20;
    p.button(Button::new(ui, right - w, y, w, t, |_: &mut S, ui, _| ui.fresh(MainMenu)))
}

pub struct MainMenu;
impl Logic for MainMenu {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        p.title = tr!("litematica.gui.title.litematica_main_menu", "v0.29.2");
        let mode_text = |m: Mode| tr!("litematica.gui.button.area_selection_mode", m.display());
        let w = To::ALL
            .iter()
            .map(|t| ui.width(&t.text()) + 30)
            .chain([Mode::Normal, Mode::Simple].map(|m| ui.width(&mode_text(m)) + 10))
            .max()
            .unwrap_or(0);
        let (mode, tool) = {
            let a = app::lock();
            (a.selections.mode(), a.mode)
        };
        let mut at = |ui: &Ui, x: i32, y: i32, to: To| {
            let mut b = Button::new(ui, x, y, w, to.text(), move |_: &mut Self, ui, _| to.open(ui, true));
            if let Some(i) = to.icon() {
                b = b.with_icon(i, false);
            }
            if to == To::AreaBrowser && crate::projects::is_open() {
                b = b.enabled(false).hover(&["litematica.gui.button.hover.schematic_projects.area_browser_disabled_currently_in_projects_mode"]);
            } else if to == To::Projects {
                b = b.hover(&["litematica.gui.button.hover.schematic_projects.menu_warning"]);
            }
            p.button(b);
        };
        for (y, to) in [(30, To::Placements), (52, To::Loaded), (74, To::Load), (118, To::AreaEditor), (140, To::AreaBrowser)] {
            at(ui, 12, y, to);
        }
        let x = 12 + w + 20;
        at(ui, x, 30, To::Configs);
        at(ui, x, 118, To::Manager);
        at(ui, x, 140, To::Tasks);
        if g::UNHIDE_SCHEMATIC_PROJECTS.on() {
            at(ui, x, 162, To::Projects);
        }
        p.button(Button::new(ui, 12, 162, w, mode_text(mode), |_, ui, _| {
            app::lock().selections.switch_mode();
            ui.init = true;
        }));
        let t = tr!("litematica.gui.button.tool_mode", tool.display());
        p.button(Button::new(ui, 12, ui.h - 26, -1, t, |_, ui, button| {
            let creative = crate::pick::creative(ui.host);
            let a = &mut *app::lock();
            a.mode = a.mode.cycle(creative, button == 0);
            ui.init = true;
        }));
    }
}

/// `GuiRenderLayer`: `buttons` is the config screen's row of tabs.
pub struct Layers {
    pub back: fn(&mut Ui, usize),
}
impl Layers {
    fn change(f: impl FnOnce(&mut LayerRange)) {
        f(&mut app::lock().range);
    }
    fn typed(second: bool, text: &str) {
        let Ok(v) = text.parse::<i32>() else { return };
        Self::change(|r| match r.mode {
            LayerMode::AllAbove => r.set_above(v),
            LayerMode::AllBelow => r.set_below(v),
            LayerMode::SingleLayer => r.set_single(v),
            LayerMode::LayerRange if second => {
                r.set_max(v, false);
            }
            LayerMode::LayerRange => {
                r.set_min(v, false);
            }
            LayerMode::All => {}
        });
    }
}
impl Logic for Layers {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        p.title = String::new();
        let mut x = 10;
        for (i, name) in super::config::tab_names().into_iter().enumerate() {
            let b = Button::new(ui, x, 26, -1, name, move |s: &mut Self, ui, _| (s.back)(ui, i)).enabled(i != 6);
            x += p.button(b) + 2;
        }
        let r = app::lock().range.clone();
        let t = tr!("malilib.gui.button.render_layers_gui.layers", r.mode.display());
        let w = p.button(Button::new(ui, 10, 60, -1, t, |_, ui, b| {
            Self::change(|r| r.set_mode(r.mode.cycle(b == 0)));
            ui.init = true;
        }));
        if r.mode == LayerMode::All {
            return;
        }
        let t = tr!("malilib.gui.button.render_layers_gui.axis", r.axis.upper());
        p.button(Button::new(ui, 10 + w + 2, 60, -1, t, |_, ui, b| {
            Self::change(|r| {
                let all = [Axis::X, Axis::Y, Axis::Z];
                r.set_axis(all[(r.axis.i() + if b == 0 { 1 } else { 2 }) % 3]);
            });
            ui.init = true;
        }));
        let mut y = 86;
        let range = r.mode == LayerMode::LayerRange;
        let label = |k: &str| format!("{}:", tr!(&format!("malilib.gui.label.render_layers.{k}")));
        let x = if range {
            let a = p.label(ui, 10, y, 20, WHITE, &label("layer_max"));
            let b = p.label(ui, 10, y + 23, 20, WHITE, &label("layer_min"));
            10 + a.max(b) + 10
        } else {
            10 + p.label(ui, 10, y, 20, WHITE, &label("layer")) + 10
        };
        for second in [true, false] {
            if second && !range {
                continue;
            }
            p.field(x, y, 60, 20, &r.current(second).to_string(), 256, FieldKind::Int, move |_, _, t| Self::typed(second, t));
            if range {
                let on = if second { r.hotkey_max } else { r.hotkey_min };
                let (t, h) = (tr!("litematica.gui.label.render_layers.hotkey"), tr!("litematica.gui.label.render_layers.hover.hotkey"));
                p.check(ui, x + 84, y + 4, on, &t, Some(&h), move |_, _, _| {
                    Self::change(|r| {
                        let v = if second { &mut r.hotkey_max } else { &mut r.hotkey_min };
                        *v = !*v;
                    });
                });
            }
            p.button(Button::icon(x + 63, y + 2, PLUS_MINUS_16, move |_, ui, b| {
                let n = if b == 1 { -1 } else { 1 } * if ui.shift { 16 } else { 1 } * if ui.ctrl { 64 } else { 1 };
                let e = crate::select_ops::player_exact(ui.host);
                Self::change(|r| match (r.mode, second) {
                    (LayerMode::LayerRange, true) => {
                        r.set_max(r.max + n, false);
                    }
                    (LayerMode::LayerRange, false) => {
                        r.set_min(r.min + n, false);
                    }
                    _ => {
                        r.move_layer(n, e);
                    }
                });
                ui.init = true;
            }));
            y += 23;
        }
        p.button(Button::new(ui, x - 1, y, -1, tr!("malilib.gui.button.render_layers_gui.set_here"), |_, ui, _| {
            if ui.host.local_player().is_some() {
                let e = crate::select_ops::player_exact(ui.host);
                Self::change(|r| r.set_to_position(e));
            }
            ui.init = true;
        }));
    }
}
