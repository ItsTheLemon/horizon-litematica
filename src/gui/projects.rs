//! `GuiSchematicProjectsBrowser`, `GuiSchematicProjectManager` and the new version's dialog.
use super::browser::{self, Browser, Panel};
use super::kit::*;
use super::lists::dark;
use super::manage::confirm_delete;
use super::menu::{self, To};
use super::text::{Confirm, TextInput, TwoTexts, matches};
use crate::app;
use crate::cfg::Get;
use crate::malilib::gfx::Dim;
use crate::msg::{self, Kind};
use crate::options::generic as g;
use crate::projects::{self, Project};
use crate::schematic::FileType;

fn key(k: &str) -> String {
    format!("litematica.gui.button.schematic_projects.{k}")
}
fn current() -> Option<Project> {
    app::lock().selections.project.clone()
}
/// `openSchematicProjectsGui`.
pub fn open_screen() {
    if !g::UNHIDE_SCHEMATIC_PROJECTS.on() {
        return msg::timed(Kind::Warning, 10000, tr!("litematica.message.warning.schematic_projects_hidden"));
    }
    if current().is_some() { super::child(Manager::default()) } else { super::child(Projects::new()) }
}
/// `saveSchematic` with a project open.
pub fn new_version() {
    let Some(p) = current() else { return };
    let (name, text) = p.version_texts();
    super::child(TwoTexts::new("litematica.gui.title.schematic_projects.save_new_version", &name, &text, 512, |_, name, text| {
        let (name, text) = (name.to_string(), text.to_string());
        super::later(move |n| {
            projects::commit(n, &name, &text);
        });
        true
    }));
}

/// `drawSelectedProjectInfo` and the list's own, which tells more.
fn info(g: &mut Gfx2, p: Option<&Project>, x: i32, y: i32, w: i32, h: i32, all: bool) {
    const GREY: u32 = 0xffb0_b0b0;
    g.p.outlined_box(x - 4, y - 4, w, h, 0xa000_0000, BAR);
    let Some(p) = p else { return };
    let label = |k: &str| format!("litematica.gui.label.schematic_projects.{k}");
    let white = |s: &str| format!("\u{a7}f{s}{RST}");
    let inner = if all { 4 } else { 8 };
    let n = if p.current >= 0 { (p.current + 1).to_string() } else { "N/A".into() };
    let mut lines = vec![
        (0, tr!(&label("project"))),
        (inner, white(&p.name)),
        (0, tr!(&label("version"), white(&n), white(&p.versions.len().to_string()))),
    ];
    if let Some(v) = p.version() {
        if all {
            let date = crate::date::date_of(v.time, "yyyy-MM-dd HH:mm:ss");
            lines.push((0, tr!("litematica.hud.schematic_projects.current_version_date", white(&date))));
            lines.push((0, tr!(&label("version_name"))));
            lines.push((4, white(&v.name)));
        }
        lines.push((0, tr!(&label("origin"))));
        let o = if g::OBFUSCATE_COORDINATES.on() { ["???".to_string(), "???".into(), "???".into()] } else { p.origin.map(|v| v.to_string()) };
        lines.push((if all { 0 } else { 8 }, format!("x: {}, y: {}, z: {}", white(&o[0]), white(&o[1]), white(&o[2]))));
        if all && !v.description.is_empty() {
            lines.push((0, tr!(&label("version_description"))));
            lines.extend(texts(g.host, &v.description).into_iter().map(|l| (0, format!("\u{a7}f  {l}"))));
        }
    }
    for (i, (dx, t)) in lines.iter().enumerate() {
        g.p.text(t, x + dx, y + 12 * i as i32, GREY);
    }
}
/// `splitTextToLines` with the longest description's length for a width.
fn texts(host: &dyn mod_api::ClientHost, s: &str) -> Vec<String> {
    split(host, s, 512).iter().map(|l| host.text_string(l).unwrap_or_default()).collect()
}

pub struct Projects {
    b: Browser,
    shown: Option<Project>,
}
impl Projects {
    pub fn new() -> Self {
        let dir = crate::cfg::schematics_dir();
        Self { b: Browser::new("version_control", dir.clone(), dir, browser::json_files, Panel::Projects), shown: None }
    }
    fn act(&mut self, ui: &mut Ui, k: &str) {
        let entry = self.b.selected.clone().filter(|e| !e.is_dir);
        match k {
            "load_project" => {
                let Some(e) = entry else { return };
                if !projects::open(ui.host, &mut app::lock(), &e.path()) {
                    return;
                }
                match current() {
                    Some(p) => {
                        ui.fresh(Manager::default());
                        msg::gui(Kind::Success, tr!("litematica.message.schematic_projects.project_loaded", p.name));
                    }
                    None => msg::gui(Kind::Error, tr!("litematica.error.schematic_projects.failed_to_load_project")),
                }
            }
            "delete_project" => {
                if let Some(e) = entry {
                    confirm_delete(ui, &e);
                }
            }
            "create_project" => {
                let (dir, here) = (self.b.dir.clone(), msg::here());
                ui.child(TextInput::new("litematica.gui.title.create_schematic_project", "", 256, move |ui, name| {
                    if dir.join(format!("{}.json", super::save::wanted_name(name))).exists() {
                        msg::gui(Kind::Error, tr!("litematica.error.schematic_projects.project_already_exists", name));
                        return false;
                    }
                    projects::create(ui.host, &mut app::lock(), &dir, name);
                    msg::add(here, Kind::Success, tr!("litematica.message.schematic_projects.project_created", name));
                    true
                }));
            }
            "close_project" => {
                projects::close(&mut app::lock());
                ui.init = true;
            }
            _ => {
                if projects::is_open() {
                    ui.fresh(Manager::default());
                }
            }
        }
    }
}
impl Logic for Projects {
    fn browser(&mut self) -> Option<&mut Browser> {
        Some(&mut self.b)
    }
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        self.b.place(10, 30, ui.w - 20, ui.h - 58, 0);
        p.title = tr!("litematica.gui.title.schematic_projects_browser");
        let y = ui.h - 24;
        let open = projects::is_open();
        let file = self.b.selected.as_ref().is_some_and(|e| FileType::from_file(&e.path()) == FileType::Json);
        let mut x = 10;
        for (on, k) in [(open, "open_manager_gui"), (true, "create_project"), (file, "load_project"), (file, "delete_project"), (open, "close_project")] {
            if on {
                x += 2 + p.button(Button::new(ui, x, y, -1, tr!(&key(k)), move |s: &mut Self, ui, _| s.act(ui, k)));
            }
        }
        menu::main_button_alone(ui, p, ui.w - 10, y);
    }
    fn select(&mut self, ui: &mut Ui, _i: Option<usize>) {
        if let Some(e) = &self.b.selected {
            self.shown = if e.is_dir { None } else { projects::load(ui.host, &e.path(), None) };
        }
        ui.init = true;
    }
    fn over(&mut self, g: &mut Gfx2) {
        let d = self.b.area;
        info(g, self.shown.as_ref(), d.x + d.width - 170 + 4, d.y + 4, 170, 100, false);
    }
}

#[derive(Default)]
pub struct Manager {
    shown: Vec<usize>,
}
fn confirm(ui: &mut Ui, what: &str, then: fn(&mut dyn crate::native_api::Native)) {
    let text = tr!(&format!("litematica.gui.message.schematic_projects.confirm_{what}"));
    ui.child(Confirm::new(320, &format!("litematica.gui.title.schematic_projects.confirm_{what}"), text, move |_| super::later(then)));
}
impl Logic for Manager {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        p.title = tr!("litematica.gui.title.schematic_project_manager");
        let w = ui.w - 20 - 186;
        let mut l = List::new(10, 24, w, ui.h - 74);
        l.entry_height = 16;
        l.browser_width = w - 186;
        l.offset_y = 17;
        l.boxed = true;
        l.search = Some(Search::new(12, 28, w - 14, 14, 0, false));
        p.list = Some(l);
        let mut add = |ui: &Ui, x: &mut i32, y: i32, k: &'static str, hover: Option<&str>, act: fn(&mut Ui)| {
            let mut b = Button::new(ui, *x, y, -1, tr!(&key(k)), move |_: &mut Self, ui, _| act(ui));
            if let Some(h) = hover {
                b = b.hover(&[&format!("litematica.gui.button.hover.schematic_projects.{h}")]);
            }
            *x += 2 + p.button(b);
        };
        let (mut x, y) = (10, ui.h - 46);
        add(ui, &mut x, y, "save_version", Some("save_new_version"), |_| {
            super::later(|n| {
                crate::ops::save_schematic(n, false);
            })
        });
        add(ui, &mut x, y, "open_area_editor", None, |ui| {
            if app::lock().selections.area().is_some() {
                To::AreaEditor.open(ui, true);
            }
        });
        add(ui, &mut x, y, "move_origin_to_player", Some("move_origin_to_player"), |ui| {
            if let Some(at) = crate::select_ops::player_pos(ui.host) {
                projects::set_origin(&mut app::lock(), at);
            }
            ui.init = true;
        });
        add(ui, &mut x, y, "place_to_world", Some("place_to_world_warning"), |ui| confirm(ui, "place_to_world", projects::paste_current));
        add(ui, &mut x, y, "delete_area", Some("delete_area"), |ui| confirm(ui, "delete_area", projects::delete_last_seen));
        x = 10;
        add(ui, &mut x, y + 22, "open_project_browser", None, |ui| ui.fresh(Projects::new()));
        add(ui, &mut x, y + 22, "close_project", None, |ui| {
            projects::close(&mut app::lock());
            ui.fresh(Projects::new());
        });
    }
    fn task_done(&mut self, ui: &mut Ui) {
        ui.relist = true;
    }
    fn entries(&mut self, _ui: &mut Ui, f: &str) -> usize {
        self.shown = current()
            .map(|p| p.versions.iter().enumerate().filter(|(_, v)| matches(&v.name, f) || matches(&v.file, f)).map(|(i, _)| i).collect())
            .unwrap_or_default();
        self.shown.len()
    }
    fn select(&mut self, ui: &mut Ui, i: Option<usize>) {
        if let Some(i) = i.and_then(|i| self.shown.get(i)) {
            projects::switch_to(ui.host, &mut app::lock(), *i as i32);
            ui.relist = true;
        }
        ui.init = true;
    }
    fn under(&mut self, g: &mut Gfx2) {
        info(g, current().as_ref(), 10 + g.w - 206 - 180 + 4, 28, 180, 200, true);
    }
    fn row(&mut self, ui: &Ui, i: usize, d: Dim, odd: bool) -> Row<Self> {
        let n = self.shown[i];
        let Some((v, selected)) = current().and_then(|p| Some((p.versions.get(n)?.clone(), p.current == n as i32))) else {
            return Row::new(d, i, |_, _| {});
        };
        let label = |k: &str| format!("litematica.gui.label.schematic_projects.{k}");
        let t = tr!(&label("version_entry"), v.version, v.name);
        let mut r = Row::new(d, i, move |g, over| {
            dark(g, d, over, odd, selected);
            g.p.text(&t, d.x + 4, d.y + 4, WHITE);
        });
        let mut lines = vec![
            tr!(&label("version_hover.entry"), v.version, v.name),
            tr!(&label("version_hover.timestamp"), crate::date::date_of(v.time, "yyyy-MM-dd_HH.mm.ss")),
        ];
        if !v.description.is_empty() {
            lines.push(tr!(&label("version_hover.description")));
            lines.extend(texts(ui.host, &v.description).into_iter().map(|l| format!("  \u{a7}f{l}")));
        }
        r.hover = Some(Box::new(move |g, _| g.tooltip(&lines)));
        r
    }
}
