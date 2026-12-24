//! `GuiSchematicSaveBase`, `GuiMaterialListSaveBase` and the screens made of them.
use super::browser::{self, Browser, Entry, Panel};
use super::kit::*;
use crate::app;
use crate::cfg::Get;
use crate::msg::Kind;
use crate::native_api::Native;
use crate::options::generic as g;
use crate::schematic::world_ops::SaveInfo;
use crate::schematic::{self, FileType, SchRef, Schematic, files, safe_file_name, stem, unicode_safe};
use crate::tasks::Task;

/// `GuiSchematicSave`, `...SaveExported`, `...SaveImported` and `GuiMaterialListSave`.
enum What {
    Area,
    Memory(SchRef),
    Exported(Entry, usize),
    Imported(Entry),
    Materials(crate::materials::List),
}
pub struct Save {
    b: Browser,
    what: What,
    text: String,
    default: String,
    info: SaveInfo,
    /// The text box has the keyboard.
    focused: bool,
}
/// `generateSimpleSafeFileName`.
fn simple(n: &str) -> String {
    n.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect()
}
/// The name a schematic file gets.
pub fn wanted_name(text: &str) -> String {
    let n = unicode_safe(text);
    if schematic::has_illegal(&n) { safe_file_name(&n) } else { n }
}
const NO: SaveInfo = SaveInfo { visible_only: false, support_blocks: false, ignore_entities: false, from_schematic_world: false };

/// `InMemorySchematicCreator`.
pub fn in_memory(n: &mut dyn Native, name: &str) {
    let area = app::lock().selections.area().cloned();
    let Some(area) = area else { return };
    let Some(mut s) = Schematic::from_area(&area, &crate::ops::player_name(n)) else { return };
    s.meta.name = name.into();
    Task::save(s, area.boxes.values().cloned().collect(), NO, None, false).start(10);
}

impl Save {
    pub fn new(schematic: Option<SchRef>) -> Self {
        let dir = crate::cfg::schematics_dir();
        let mut default = app::lock().selections.area().map(|a| safe_file_name(&a.name)).unwrap_or_default();
        if g::GENERATE_LOWERCASE_NAMES.on() {
            default = simple(&default);
        }
        Self {
            b: Browser::new("schematic_save", dir.clone(), dir, browser::schematics, Panel::Schematics),
            what: schematic.map_or(What::Area, What::Memory),
            text: String::new(),
            default,
            info: NO,
            focused: true,
        }
    }
    /// `kind` is 0 for schematica, 1 for an older litematic, 2 for a vanilla structure.
    pub fn exported(e: Entry, kind: usize) -> Self {
        Self { default: stem(&e.name).into(), what: What::Exported(e, kind), ..Self::at("schematic_save_exported") }
    }
    pub fn imported(e: Entry) -> Self {
        Self { default: stem(&e.name).into(), what: What::Imported(e), ..Self::at("schematic_save_imported") }
    }
    pub fn materials(l: crate::materials::List) -> Self {
        let mut s = Self::at("material_list_save");
        s.what = What::Materials(l);
        s.b.accept = browser::material_lists;
        s
    }
    fn at(context: &'static str) -> Self {
        let mut s = Self::new(None);
        s.b = Browser::new(context, s.b.root.clone(), s.b.root.clone(), browser::schematics, Panel::Schematics);
        s
    }
    fn save_materials(&self, ui: &mut Ui, l: &crate::materials::List) {
        let name = &self.text;
        if name.is_empty() {
            return ui.message(Kind::Error, tr!("litematica.error.material_list_save.invalid_name", name));
        }
        let f = self.b.dir.join(if name.ends_with(".json") { name.clone() } else { format!("{name}.json") });
        if f.exists() && !ui.shift {
            return ui.message(Kind::Error, tr!("litematica.error.material_list_write_to_file_failed.exists", name));
        }
        if crate::materials::open(l).write_custom(ui.host, &f, ui.shift) {
            ui.relist = true;
            super::materials::written(ui, "litematica.message.material_list_save.exported", &f);
        }
    }
    fn convert(&self, ui: &Ui, e: &Entry, export: Option<usize>, dir: std::path::PathBuf, name: String) {
        let from = wanted_name(&e.name);
        let kind = FileType::from_file(&e.dir.join(&from));
        let known = matches!(kind, FileType::Litematica) || export.is_none() && matches!(kind, FileType::Sponge | FileType::Schematica | FileType::Vanilla);
        if !known {
            let k = if export.is_some() { "litematica.error.schematic_export.unsupported_type" } else { "litematica.error.schematic_load.unsupported_type" };
            return ui.message(Kind::Error, tr!(k, e.name));
        }
        let (src, no_entities, replace) = (e.dir.clone(), self.info.ignore_entities, ui.shift);
        super::later(move |n| {
            let (done, key) = match export {
                None => (
                    files::import(n, &src, &from, kind, &dir, &name, no_entities, replace),
                    if kind == FileType::Litematica { "litematic_saved_as" } else { "schematic_saved_as" },
                ),
                Some(1) => (files::export_v6(n, &src, &from, &dir, &name, replace), "litematic_downgrade_exported_as"),
                Some(2) => (files::export_structure(n, &src, &from, &dir, &name, no_entities, replace), "schematic_exported_as"),
                // `convertLitematicaSchematicToSchematicaSchematic` is not done in the original either.
                Some(_) => (Ok(false), ""),
            };
            match done {
                Ok(true) => {
                    crate::msg::gui(Kind::Success, tr!(&format!("litematica.message.{key}"), name));
                    super::task_done();
                }
                Ok(false) => {}
                Err(t) => crate::msg::gui(Kind::Error, t),
            }
        });
    }
    fn save(&mut self, ui: &mut Ui) {
        let dir = self.b.dir.clone();
        let name = wanted_name(&self.text);
        if !dir.is_dir() {
            return ui.message(Kind::Error, tr!("litematica.error.schematic_save.invalid_directory", schematic::absolute(&dir)));
        }
        if let What::Materials(l) = &self.what {
            return self.save_materials(ui, l);
        }
        if name.is_empty() {
            return ui.message(Kind::Error, tr!("litematica.error.schematic_save.invalid_schematic_name", name));
        }
        match &self.what {
            What::Exported(e, k) => return self.convert(ui, e, Some(*k), dir, name),
            What::Imported(e) => return self.convert(ui, e, None, dir, name),
            _ => {}
        }
        if let What::Memory(s) = &self.what {
            let ok = s.read().unwrap().write_to_file(&dir, &name, ui.shift);
            if ok {
                s.write().unwrap().meta.modified_since_saved = false;
                ui.relist = true;
                ui.message(Kind::Success, tr!("litematica.message.schematic_saved_as", name));
            }
            return;
        }
        let Some(area) = app::lock().selections.area().cloned() else {
            return ui.message(Kind::Error, tr!("litematica.message.error.schematic_save_no_area_selected"));
        };
        let file = if name.ends_with(".litematic") { name.clone() } else { format!("{name}.litematic") };
        if dir.join(&file).exists() && !ui.shift {
            return ui.message(Kind::Error, tr!("litematica.error.schematic_write_to_file_failed.exists", file));
        }
        let author = ui.host.local_player().and_then(|p| p.name(ui.host)).unwrap_or_default();
        // An area without a complete box: `createEmptySchematic` has said so.
        let Some(s) = Schematic::from_area(&area, &author) else { return };
        Task::save(s, area.boxes.values().cloned().collect(), self.info, Some((dir, name)), ui.shift).then(Box::new(|_, _| super::task_done())).start(10);
        ui.message(Kind::Info, tr!("litematica.message.schematic_save_task_created"));
    }
}

impl Logic for Save {
    fn browser(&mut self) -> Option<&mut Browser> {
        Some(&mut self.b)
    }
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        self.b.place(10, 80, ui.w - 20, ui.h - 100, ui.h - 100);
        p.hierarchy = !matches!(self.what, What::Exported(..) | What::Imported(_));
        p.title = match &self.what {
            What::Memory(_) => tr!("litematica.gui.title.save_schematic_from_memory"),
            What::Area => tr!("litematica.gui.title.create_schematic_from_selection"),
            What::Exported(e, k) => tr!("litematica.gui.title.save_exported_schematic", super::manage::export_name(*k), e.name),
            What::Imported(_) => tr!("litematica.gui.title.save_imported_schematic"),
            What::Materials(_) => tr!("litematica.gui.title.save_material_list"),
        };
        if self.text.is_empty() {
            self.text = match (&self.b.selected, &self.what) {
                (Some(e), _) if !e.is_dir => stem(&e.name).into(),
                (_, What::Memory(s)) => s.read().unwrap().meta.name.clone(),
                (_, What::Materials(l)) => crate::materials::open(l).name(),
                _ => self.default.clone(),
            };
        }
        let w = ui.w - 260;
        let cx = crate::malilib::gfx::Cx { host: ui.host, width: ui.w, height: ui.h };
        let f = p.field(10, 32, w, 18, &self.text, 256, FieldKind::Text, |s, ui, t| {
            s.text = t.into();
            ui.unselect = true;
        });
        f.pass_on = true;
        f.edit.set_focused(&cx, std::mem::replace(&mut self.focused, true));
        let materials = matches!(self.what, What::Materials(_));
        let label = tr!(if materials { "litematica.gui.button.save_material_list" } else { "litematica.gui.button.save_schematic" });
        let b = Button::new(ui, 10, 54, -1, label, |s: &mut Self, ui, _| s.save(ui));
        p.button(b.hover(&["litematica.gui.label.schematic_save.hover_info.hold_shift_to_overwrite"]));
        if materials {
            return;
        }
        let x = 10 + w + 4;
        let key = |k: &str| tr!(&format!("litematica.gui.label.schematic_save.checkbox.{k}"));
        let hint = |k: &str| tr!(&format!("litematica.gui.label.schematic_save.hover_info.{k}"));
        let i = self.info;
        p.check(ui, x, 28, i.ignore_entities, &key("ignore_entities"), None, |s, _, _| s.info.ignore_entities ^= true);
        p.check(ui, x, 40, i.from_schematic_world, &key("save_from_schematic_world"), Some(&hint("save_from_schematic_world")), |s, _, _| s.info.from_schematic_world ^= true);
        p.check(ui, x, 52, i.visible_only, &key("visible_blocks_only"), None, |s, _, _| s.info.visible_only ^= true);
        p.check(ui, x, 64, i.support_blocks, &key("support_blocks"), Some(&hint("support_blocks")), |s, _, _| s.info.support_blocks ^= true);
    }
    fn select(&mut self, ui: &mut Ui, _i: Option<usize>) {
        if let Some(e) = self.b.selected.as_ref().filter(|e| !e.is_dir) {
            self.text = stem(&e.name).into();
            ui.init = true;
        }
    }
    fn task_done(&mut self, ui: &mut Ui) {
        self.b.clear_cache();
        ui.relist = true;
    }
}
