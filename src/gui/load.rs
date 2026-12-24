//! `GuiSchematicLoad`.
use std::path::Path;

use super::browser::{self, Browser, Entry, Panel};
use super::kit::*;
use super::menu::{self, To};
use super::text::{Choose, TextInput};
use crate::app;
use crate::msg::{self, Kind};
use crate::schematic::{self, FileType, Schematic, files, world_ops::shared};

pub struct Load {
    b: Browser,
}
#[derive(Clone, Copy, PartialEq)]
enum Do {
    Load,
    Materials,
    RenameSchematic,
    RenameFile,
}

impl Load {
    pub fn new() -> Self {
        let dir = crate::cfg::schematics_dir();
        Self { b: Browser::new("schematic_load", dir.clone(), dir, browser::schematics, Panel::Schematics) }
    }
    fn act(&mut self, ui: &mut Ui, what: Do) {
        let Some(e) = self.b.selected.clone() else {
            return ui.message(Kind::Error, tr!("litematica.error.schematic_load.no_schematic_selected"));
        };
        let file = e.path();
        if std::fs::File::open(&file).is_err() {
            return ui.message(Kind::Error, tr!("litematica.error.schematic_load.cant_read_file", e.name));
        }
        let kind = FileType::from_file(&file);
        if what == Do::Materials && matches!(kind, FileType::Json | FileType::Text) {
            match crate::materials::from_file(ui.host, &file) {
                Some(l) => {
                    let l = std::sync::Arc::new(std::sync::Mutex::new(l));
                    super::materials::set_current(&l);
                    ui.fresh(super::materials::Materials::new(l));
                }
                None => ui.message(Kind::Error, tr!("litematica.error.material_list.custom_load_failed", e.name)),
            }
            return;
        }
        let schematic = match kind {
            FileType::Litematica | FileType::Schematica | FileType::Vanilla | FileType::Sponge => files::load_any(ui.host, &e.dir, &e.name, kind),
            _ => {
                ui.message(Kind::Error, tr!("litematica.error.schematic_load.unsupported_type", e.name));
                None
            }
        };
        let Some(s) = schematic else { return };
        match what {
            Do::Load => {
                let s = shared(s);
                app::lock().manager.add_schematic(s.clone(), true);
                ui.message(Kind::Success, tr!("litematica.info.schematic_load.schematic_loaded", e.name));
                let place = app::lock().create_placement_on_load;
                if place {
                    super::place_here(ui, &s);
                }
            }
            Do::Materials => {
                let s = shared(s);
                if ui.shift {
                    regions_dialog(ui, s);
                } else {
                    let l = crate::materials::for_schematic(ui.host, s, None);
                    super::materials::set_current(&l);
                    ui.fresh(super::materials::Materials::new(l));
                }
            }
            Do::RenameSchematic => rename_schematic(ui, &e, &s),
            Do::RenameFile => rename_file(ui, &e),
        }
        if kind != FileType::Litematica {
            msg::timed(Kind::Warning, 15000, tr!("litematica.message.warn.schematic_load_non_litematica"));
        }
    }
}
/// `SchematicRenamer`.
pub fn rename_schematic(ui: &mut Ui, e: &Entry, s: &Schematic) {
    rename_with(ui, e, "litematica.gui.title.rename_schematic", &s.meta.name, 256, "litematica.error.schematic_rename.read_failed", |s, t| s.meta.name = t);
}
/// A text of the schematic's metadata, changed in its file.
pub fn rename_with(ui: &mut Ui, e: &Entry, title: &str, old: &str, max: usize, error: &'static str, set: fn(&mut Schematic, String)) {
    let e = e.clone();
    ui.child(TextInput::new(title, old, max, move |ui, name| {
        let Some(mut s) = Schematic::create_from_file(ui.host, &e.dir, &e.name, FileType::Litematica) else {
            msg::gui(Kind::Error, tr!(error));
            return false;
        };
        set(&mut s, name.into());
        s.meta.touch();
        s.write_to_file(&e.dir, &e.name, true)
    }));
}
/// `FileRenamer`.
pub fn rename_file(ui: &mut Ui, e: &Entry) {
    let e = e.clone();
    ui.child(TextInput::new("litematica.gui.title.rename_file", &e.name.clone(), 256, move |ui, name| rename(ui, &e.path(), name)));
}
/// What `FileRenamer` and `FileCopier` look at first: `None` keeps the dialog open, `Err` closes it.
pub fn name_problem(ui: &Ui, file: &Path, name: &str, same: &str, exists: &str) -> Option<Result<std::path::PathBuf, ()>> {
    let abs = schematic::absolute;
    let error = |t: String| msg::gui_or_bar(Kind::Error, t);
    if name.is_empty() {
        error(tr!("malilib.message.error.invalid_file_or_directory"));
        return None;
    }
    let new = file.with_file_name(schematic::safe_file_name(name));
    if new.file_name() == file.file_name() {
        error(if same == exists { tr!(same, abs(file), abs(&new)) } else { tr!(same, abs(&new)) });
        return Some(Err(()));
    }
    if !file.exists() {
        error(tr!("malilib.message.error.file_or_directory_does_not_exist", abs(file)));
        return None;
    }
    if new.exists() {
        if !ui.shift {
            error(tr!(exists, abs(file), abs(&new)));
            return None;
        }
        if std::fs::remove_file(&new).is_err() {
            error(tr!("malilib.error.failed_to_delete_file", abs(file)));
            return None;
        }
    }
    Some(Ok(new))
}
fn rename(ui: &Ui, file: &Path, name: &str) -> bool {
    use crate::cfg::Get;
    let new = match name_problem(ui, file, name, "malilib.message.error.file_rename.same_name", "malilib.message.error.failed_to_rename_file.exists") {
        None => return false,
        Some(Err(())) => return true,
        Some(Ok(new)) => new,
    };
    if let Err(e) = std::fs::rename(file, &new) {
        msg::gui_or_bar(Kind::Error, tr!("malilib.message.error.failed_to_rename_file.exception", schematic::absolute(file), schematic::absolute(&new), e));
        return false;
    }
    if crate::options::generic::DISPLAY_FILE_OPS_FEEDBACK.on() {
        msg::gui_or_bar(Kind::Success, tr!("malilib.message.file_or_directory_renamed", schematic::file_name(file), schematic::file_name(&new)));
    }
    true
}

impl Logic for Load {
    fn browser(&mut self) -> Option<&mut Browser> {
        Some(&mut self.b)
    }
    fn files(&mut self, ui: &mut Ui, files: &[std::path::PathBuf]) {
        browser::dropped(&self.b, ui, files);
    }
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        self.b.place(12, 24, ui.w - 20, ui.h - 70, ui.h - 60);
        self.b.clear_cache();
        p.title = tr!("litematica.gui.title.load_schematic");
        let on = app::lock().create_placement_on_load;
        let (t, h) = (tr!("litematica.gui.label.schematic_load.checkbox.create_placement"), tr!("litematica.gui.label.schematic_load.hoverinfo.create_placement"));
        p.check(ui, 12, ui.h - 40, on, &t, Some(&h), |_, _, _| {
            let a = &mut *app::lock();
            a.create_placement_on_load = !a.create_placement_on_load;
        });
        let y = ui.h - 26;
        let mut x = 12;
        let kind = self.b.selected.as_ref().map(|e| FileType::from_file(&e.path()));
        let list: &[(Do, &str)] = match kind {
            Some(FileType::Litematica | FileType::Sponge | FileType::Schematica | FileType::Vanilla) => &[
                (Do::Load, "load_schematic_to_memory"),
                (Do::Materials, "material_list"),
                (Do::RenameSchematic, "rename_schematic"),
                (Do::RenameFile, "rename_file"),
            ],
            Some(FileType::Text | FileType::Json) => &[(Do::Materials, "material_list"), (Do::RenameFile, "rename_file")],
            _ => &[],
        };
        for (what, key) in list {
            let what = *what;
            let mut b = Button::new(ui, x, y, -1, tr!(&format!("litematica.gui.button.{key}")), move |s: &mut Self, ui, _| s.act(ui, what));
            if what == Do::Materials {
                b = b.hover(&["litematica.gui.button.hover.material_list_shift_to_select_sub_regions"]);
            }
            x += p.button(b) + 4;
        }
        menu::button(ui, p, To::Loaded, x, y);
        menu::main_button(ui, p, ui.w - 10, y);
    }
    fn select(&mut self, ui: &mut Ui, _i: Option<usize>) {
        ui.init = true;
    }
}
/// The dialog for a material list of some regions.
pub fn regions_dialog(ui: &mut Ui, s: crate::schematic::SchRef) {
    let (name, all) = {
        let s = s.read().unwrap();
        (s.meta.name.clone(), s.regions.keys().cloned().collect::<Vec<_>>())
    };
    ui.child(Choose::new(tr!("litematica.gui.title.material_list.select_schematic_regions", name), all, move |ui, picked| {
        let l = crate::materials::for_schematic(ui.host, s.clone(), Some(picked));
        super::materials::set_current(&l);
        ui.fresh(super::materials::Materials::new(l));
    }));
}
