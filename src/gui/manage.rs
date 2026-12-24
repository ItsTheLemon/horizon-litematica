//! `GuiSchematicManager`.
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::browser::{self, Browser, Entry, Panel};
use super::kit::*;
use super::load::{name_problem, rename_file, rename_with};
use super::menu;
use super::save::Save;
use super::text::{Confirm, TextInput};
use crate::cfg::Get;
use crate::msg::{self, Kind};
use crate::native_api::Native;
use crate::options::generic as g;
use crate::schematic::{self, FileType, Schematic, file_name};

/// `PreviewGenerator`: the schematic waiting for a picture.
pub static PREVIEW: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);

const EXPORTS: [&str; 3] = ["schematic", "v6_litematic", "vanilla"];
const EDITS: [&str; 3] = ["rename_schematic", "change_author", "set_preview"];
const FILES: [&str; 3] = ["rename", "copy", "delete"];
/// `ExportType.getDisplayName`.
pub fn export_name(k: usize) -> String {
    tr!(&format!("litematica.gui.label.schematic_manager.export_type.{}", EXPORTS[k]))
}

pub struct Manage {
    b: Browser,
    export: usize,
    edit: usize,
    op: usize,
}
#[derive(Clone, Copy, PartialEq)]
enum Do {
    Edit,
    Import,
    Export,
    Files,
    Materials,
}
impl Manage {
    pub fn new() -> Self {
        let dir = crate::cfg::schematics_dir();
        Self { b: Browser::new("schematic_manager", dir.clone(), dir, browser::schematics, Panel::Schematics), export: 1, edit: 0, op: 0 }
    }
    fn act(&mut self, ui: &mut Ui, what: Do, button: i32) {
        if what == Do::Edit && self.edit == 2 && button == 1 {
            if PREVIEW.lock().unwrap().take().is_some() {
                ui.message(Kind::Success, tr!("litematica.message.schematic_preview_cancelled"));
            }
            return;
        }
        let Some(e) = self.b.selected.clone() else {
            return ui.message(Kind::Error, tr!("litematica.error.schematic_load.no_schematic_selected"));
        };
        let file = e.path();
        if !file.is_file() || std::fs::File::open(&file).is_err() {
            return ui.message(Kind::Error, tr!("litematica.error.schematic_load.cant_read_file", e.name));
        }
        let kind = FileType::from_file(&file);
        match what {
            Do::Edit if kind == FileType::Litematica => self.edit(ui, &e),
            Do::Edit => ui.message(Kind::Error, tr!("litematica.error.schematic_manager.schematic_edit.unsupported_type", e.name)),
            Do::Export if kind == FileType::Litematica => ui.child(Save::exported(e, self.export)),
            Do::Export => ui.message(Kind::Error, tr!("litematica.error.schematic_manager.schematic_export.unsupported_type", e.name)),
            Do::Import => ui.child(Save::imported(e)),
            Do::Materials => match crate::materials::from_file(ui.host, &file) {
                Some(l) => {
                    let l = std::sync::Arc::new(Mutex::new(l));
                    super::materials::set_current(&l);
                    ui.fresh(super::materials::Materials::new(l));
                    ui.message(Kind::Success, tr!("litematica.info.material_list.custom_loaded", e.name));
                }
                None => ui.message(Kind::Error, tr!("litematica.error.material_list.custom_load_failed", e.name)),
            },
            Do::Files => match self.op {
                0 => rename_file(ui, &e),
                1 => {
                    let e = e.clone();
                    ui.child(TextInput::new("litematica.gui.title.copy_file", &e.name.clone(), 256, move |ui, name| copy(ui, &e.path(), name)));
                }
                _ => confirm_delete(ui, &e),
            },
        }
    }
    fn edit(&mut self, ui: &mut Ui, e: &Entry) {
        let load = |ui: &Ui| Schematic::create_from_file(ui.host, &e.dir, &e.name, FileType::Litematica);
        match self.edit {
            0 => {
                let old = load(ui).map(|s| s.meta.name).unwrap_or_default();
                rename_with(ui, e, "litematica.gui.title.rename_schematic", &old, 256, "litematica.error.schematic_load.cant_read_file", |s, t| s.meta.name = t);
            }
            1 => {
                let old = load(ui).map(|s| s.meta.author).unwrap_or_default();
                rename_with(ui, e, "litematica.gui.title.schematic_change_author", &old, 128, "litematica.error.schematic_load.cant_read_file", |s, t| s.meta.author = t);
            }
            _ if ui.shift && ui.ctrl && ui.alt => {
                let e = e.clone();
                super::later(move |n| {
                    let picture = e.dir.join("thumb.png");
                    if !picture.exists() {
                        return msg::both(Kind::Error, 5000, "Image 'thumb.png' not found".into());
                    }
                    let done = Schematic::create_from_file(n.host(), &e.dir, &e.name, FileType::Litematica)
                        .zip(n.read_png(&picture))
                        .map(|(s, p)| set_picture(s, &p, &e.dir, &e.name));
                    match done {
                        Some(true) => msg::both(Kind::Success, 5000, "Custom preview image set".into()),
                        Some(false) => {}
                        None => msg::both(Kind::Error, 5000, "Failed to set custom preview image".into()),
                    }
                    super::task_done();
                });
            }
            _ => {
                *PREVIEW.lock().unwrap() = Some((e.dir.clone(), e.name.clone()));
                ui.go = Some(Go::Close(false));
                msg::both(Kind::Info, 5000, tr!("litematica.info.schematic_manager.preview.set_preview_by_taking_a_screenshot"));
            }
        }
    }
}
/// `FileCopier`.
fn copy(ui: &Ui, file: &Path, name: &str) -> bool {
    let error = |t: String| msg::gui_or_bar(Kind::Error, t);
    let Some(new) = name_problem(ui, file, name, "malilib.message.error.failed_to_copy_file.destination_exists", "malilib.message.error.failed_to_copy_file.destination_exists") else {
        return false;
    };
    let Ok(new) = new else { return true };
    if let Err(e) = std::fs::copy(file, &new) {
        error(tr!("malilib.message.error.failed_to_copy_file.exception", schematic::absolute(file), schematic::absolute(&new), e));
        return false;
    }
    if g::DISPLAY_FILE_OPS_FEEDBACK.on() {
        msg::gui_or_bar(Kind::Success, tr!("malilib.message.file_copied", file_name(file), file_name(&new)));
    }
    true
}
/// `FileDeleter` behind its question.
pub fn confirm_delete(ui: &mut Ui, e: &Entry) {
    let file = e.path();
    let text = tr!("litematica.gui.message.confirm_file_deletion", e.name);
    ui.child(Confirm::new(400, "litematica.gui.title.confirm_file_deletion", text, move |_| {
        let at = schematic::absolute(&file);
        if !file.exists() {
            msg::gui_or_bar(Kind::Error, tr!("malilib.message.error.file_or_directory_does_not_exist", at));
        } else if std::fs::remove_file(&file).is_err() {
            msg::gui_or_bar(Kind::Error, tr!("malilib.message.error.failed_to_delete_file", at));
        } else if g::DISPLAY_FILE_OPS_FEEDBACK.on() {
            msg::gui_or_bar(Kind::Success, tr!("malilib.message.file_or_directory_deleted", file_name(&file)));
        }
    }));
}

impl Logic for Manage {
    fn browser(&mut self) -> Option<&mut Browser> {
        Some(&mut self.b)
    }
    fn files(&mut self, ui: &mut Ui, files: &[std::path::PathBuf]) {
        browser::dropped(&self.b, ui, files);
    }
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        self.b.place(10, 24, ui.w - 20, ui.h - 60, ui.h - 60);
        self.b.clear_cache();
        p.title = tr!("litematica.gui.title.schematic_manager");
        let y = ui.h - 26;
        let kind = self.b.selected.as_ref().map(|e| FileType::from_file(&e.path()));
        let list: &[Do] = match kind {
            Some(FileType::Litematica) => &[Do::Edit, Do::Import, Do::Export, Do::Files],
            Some(FileType::Sponge | FileType::Schematica | FileType::Vanilla) => &[Do::Import, Do::Files],
            Some(FileType::Text | FileType::Json) => &[Do::Materials, Do::Files],
            _ => &[],
        };
        let mut x = 10;
        for what in list.iter().copied() {
            let key = match what {
                Do::Edit => "schematic_manager.edit_schematic",
                Do::Import => "import",
                Do::Export => "schematic_manager.export_as",
                Do::Files => "schematic_manager.file_ops",
                Do::Materials => "material_list",
            };
            let key = format!("litematica.gui.button.{key}");
            let mut b = Button::new(ui, x, y, -1, tr!(&key), move |s: &mut Self, ui, b| s.act(ui, what, b));
            if what != Do::Materials {
                b = b.hover(&[&format!("{key}.hover")]);
            }
            x += p.button(b) + 4;
            let (names, now, prefix, field): (_, _, _, fn(&mut Self) -> &mut usize) = match what {
                Do::Edit => (EDITS, self.edit, "edit_type", |s| &mut s.edit),
                Do::Export => (EXPORTS, self.export, "export_type", |s| &mut s.export),
                Do::Files => (FILES, self.op, "file_op_type", |s| &mut s.op),
                _ => continue,
            };
            let key = format!("litematica.gui.label.schematic_manager.{prefix}.{}", names[now]);
            let b = Button::new(ui, x, y, -1, tr!(&key), move |s: &mut Self, ui, b| {
                let v = field(s);
                *v = (*v + if b == 1 { 2 } else { 1 }) % 3;
                ui.init = true;
            });
            x += p.button(b.hover(&[&format!("{key}.hover")])) + 4;
        }
        menu::main_button_alone(ui, p, ui.w - 10, y);
    }
    fn select(&mut self, ui: &mut Ui, _i: Option<usize>) {
        ui.init = true;
    }
    fn task_done(&mut self, ui: &mut Ui) {
        self.b.clear_cache();
        ui.relist = true;
    }
}

/// `createAndSetPreviewImage`, on the screenshot key.
pub fn take_preview(n: &mut dyn Native) -> bool {
    let Some((dir, name)) = PREVIEW.lock().unwrap().take() else { return false };
    let Some(s) = Schematic::create_from_file(n.host(), &dir, &name, FileType::Litematica) else {
        msg::show(Kind::Error, tr!("litematica.error.schematic_rename.read_failed"));
        return true;
    };
    let file = std::env::temp_dir().join(format!("litematica-preview-{}.png", std::process::id()));
    let _ = std::fs::remove_file(&file);
    if n.capture(&file) {
        wait(s, dir, name, file, 200);
    }
    true
}
/// Until the picture has been written, some ticks later.
fn wait(s: Schematic, dir: PathBuf, name: String, file: PathBuf, ticks: u32) {
    super::later(move |n| match n.read_png(&file) {
        Some(p) => {
            let _ = std::fs::remove_file(&file);
            set_picture(s, &p, &dir, &name);
            msg::show(Kind::Success, tr!("litematica.info.schematic_manager.preview.success"));
        }
        None if ticks > 0 => wait(s, dir, name, file, ticks - 1),
        None => log::warn!("Exception while creating preview image"),
    });
}
fn set_picture(mut s: Schematic, p: &(usize, usize, Vec<u8>), dir: &Path, name: &str) -> bool {
    s.meta.thumbnail = Some(scaled(p, 120));
    s.meta.touch();
    s.write_to_file(dir, name, true)
}
/// `resizeSubRectTo` of the middle square: stb's default filters, Mitchell for less and Catmull-Rom for more.
fn scaled((w, h, data): &(usize, usize, Vec<u8>), n: usize) -> Vec<i32> {
    let side = *w.min(h);
    let (x0, y0) = ((w - side) / 2, (h - side) / 2);
    let scale = n as f64 / side as f64;
    let less = scale < 1.0;
    let filter = |t: f64| {
        let t = t.abs();
        let (b, c) = if less { (1.0 / 3.0, 1.0 / 3.0) } else { (0.0, 0.5) };
        if t < 1.0 {
            ((12.0 - 9.0 * b - 6.0 * c) * t.powi(3) + (-18.0 + 12.0 * b + 6.0 * c) * t * t + 6.0 - 2.0 * b) / 6.0
        } else if t < 2.0 {
            ((-b - 6.0 * c) * t.powi(3) + (6.0 * b + 30.0 * c) * t * t + (-12.0 * b - 48.0 * c) * t + 8.0 * b + 24.0 * c) / 6.0
        } else {
            0.0
        }
    };
    let weights: Vec<Vec<(usize, f64)>> = (0..n)
        .map(|i| {
            let at = (i as f64 + 0.5) / scale - 0.5;
            let k = if less { scale } else { 1.0 };
            let r = 2.0 / k;
            let mut l: Vec<(usize, f64)> =
                ((at - r).ceil() as i64..=(at + r).floor() as i64).map(|j| (j.clamp(0, side as i64 - 1) as usize, filter((j as f64 - at) * k))).collect();
            let sum: f64 = l.iter().map(|x| x.1).sum();
            l.iter_mut().for_each(|x| x.1 /= sum);
            l
        })
        .collect();
    let mut rows = vec![[0f64; 4]; n * side];
    for y in 0..side {
        for (x, l) in weights.iter().enumerate() {
            for (sx, k) in l {
                let at = ((y0 + y) * w + x0 + sx) * 4;
                for c in 0..4 {
                    rows[y * n + x][c] += f64::from(data[at + c]) * k;
                }
            }
        }
    }
    let mut out = Vec::with_capacity(n * n);
    for l in &weights {
        for x in 0..n {
            let mut p = [0f64; 4];
            for (sy, k) in l {
                for c in 0..4 {
                    p[c] += rows[sy * n + x][c] * k;
                }
            }
            let [r, g, b, a] = p.map(|v| v.round().clamp(0.0, 255.0) as u32);
            out.push((a << 24 | r << 16 | g << 8 | b) as i32);
        }
    }
    out
}
