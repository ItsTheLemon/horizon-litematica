//! `WidgetFileBrowserBase` with its navigation bar, and the schematic browser's info panel.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mod_api::{ClientHost, GuiDraw};

use super::kit::*;
use super::text::TextInput;
use crate::malilib::gfx::Dim;
use crate::msg::{self, Kind};
use crate::schematic::{self, FileType, Metadata};

#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub is_dir: bool,
    pub dir: PathBuf,
    pub name: String,
    pub prefix: String,
}
impl Entry {
    pub fn path(&self) -> PathBuf {
        self.dir.join(&self.name)
    }
}

/// What an info panel shows of a file.
enum Info {
    Schematic(Box<Metadata>, Option<Arc<Vec<GuiDraw>>>),
    Materials(FileType, String, usize),
    None,
}
/// The panel right of the entries.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Panel {
    None,
    Schematics,
    Projects,
}

pub struct Browser {
    pub context: &'static str,
    pub root: PathBuf,
    pub dir: PathBuf,
    pub accept: fn(&str) -> bool,
    pub entries: Vec<Entry>,
    pub selected: Option<Entry>,
    pub panel: Panel,
    /// Of the whole widget, and the most the panel may be high.
    pub area: Dim,
    pub max_info: i32,
    pub entry_height: i32,
    pub keyboard: bool,
    infos: HashMap<PathBuf, Info>,
    pub file_icon: fn(&Path) -> Option<Icon>,
}

pub fn file_icon(p: &Path) -> Option<Icon> {
    match FileType::from_file(p) {
        FileType::Litematica => Some(FILE_LITEMATIC),
        FileType::Schematica => Some(FILE_SCHEMATIC),
        FileType::Sponge => Some(FILE_SPONGE),
        FileType::Vanilla => Some(FILE_VANILLA),
        FileType::Json => Some(FILE_JSON),
        FileType::Text => Some(FILE_TEXT),
        _ => None,
    }
}
/// `FileFilterSchematics`.
pub fn schematics(n: &str) -> bool {
    [".litematic", ".schem", ".schematic", ".nbt", ".json", ".txt"].iter().any(|e| n.ends_with(e))
}
pub fn material_lists(n: &str) -> bool {
    n.ends_with(".json") || n.ends_with(".txt")
}
pub fn json_files(n: &str) -> bool {
    n.ends_with(".json")
}

/// `GuiSchematicLoad` and `GuiSchematicManager.onMouseDropFiles`: asks before the files are copied into the folder shown, or the
/// one selected in it.
pub fn dropped(b: &Browser, ui: &mut Ui, files: &[PathBuf]) {
    let dest = match &b.selected {
        Some(e) if e.path().is_dir() => e.path(),
        _ if b.dir.is_dir() => b.dir.clone(),
        _ => return,
    };
    if !std::fs::metadata(&dest).is_ok_and(|m| !m.permissions().readonly()) {
        return;
    }
    let text = tr!("malilib.message.file_drop_confirm", files.len(), schematic::absolute(&dest));
    let files: Vec<PathBuf> = files.iter().filter(|f| f.file_name().is_some_and(|n| schematics(&n.to_string_lossy()))).cloned().collect();
    ui.child(super::text::Confirm::new(256, "malilib.gui.title.file_drop_confirm", text, move |ui| copy_all(&files, &dest, ui.shift)));
}
/// `FileCopierMulti.onSetPathsCompleted`.
fn copy_all(sources: &[PathBuf], dest: &Path, overwrite: bool) {
    use crate::cfg::Get;
    if sources.is_empty() {
        msg::gui_or_bar(Kind::Error, tr!("malilib.message.error.copier_multi.no_sources"));
        log::warn!("FileCopierMulti: Failed to copy files; Sources are invalid/empty.");
        return;
    }
    let (mut copied, mut failed) = (0, 0);
    for s in sources {
        match copy_one(s, dest, overwrite) {
            Ok(()) => copied += 1,
            Err(why) => {
                failed += 1;
                if let Some(why) = why {
                    log::warn!("FileCopierMulti: {why}");
                }
            }
        }
    }
    if crate::options::generic::DISPLAY_FILE_OPS_FEEDBACK.on() {
        let dest = schematic::absolute(dest);
        let (kind, text) = match (copied, failed) {
            (0, 0) => (Kind::Info, tr!("malilib.message.copier_multi.no_files_copied_no_errors", dest)),
            (0, _) => (Kind::Error, tr!("malilib.message.copier_multi.no_files_copied_with_errors", failed, dest)),
            (_, 0) => (Kind::Success, tr!("malilib.message.copier_multi.files_copied_no_errors", copied, dest)),
            _ => (Kind::Warning, tr!("malilib.message.copier_multi.files_copied_with_errors", copied, failed, dest)),
        };
        msg::gui_or_bar(kind, text);
    }
}
/// `walkEachFile`; what went wrong, when the Java logs it.
fn copy_one(source: &Path, dest: &Path, overwrite: bool) -> Result<(), Option<String>> {
    let from = schematic::absolute(source);
    if source.is_dir() {
        return Err(Some(format!("Skipping file '{from}'; Source is a directory.")));
    }
    let Some(name) = source.file_name().filter(|_| source.is_file()) else { return Err(None) };
    let new = dest.join(name);
    if from == schematic::absolute(&new) {
        return Err(Some(format!("Failed to copy file '{from}'; Destination is the same.")));
    }
    if new.exists() {
        if !overwrite {
            return Err(Some(format!("Failed to copy file '{from}'; Destination file exists.")));
        }
        std::fs::remove_file(&new).map_err(|e| Some(format!("Failed to delete file '{from}'; {e}")))?;
    }
    std::fs::copy(source, &new).map(|_| ()).map_err(|e| Some(format!("Exception copying file '{from}'; {e}")))
}

fn join_path(dir: &Path, root: &Path, max: i32) -> String {
    if max <= 0 {
        return "...".into();
    }
    let max = max as usize;
    let mut path = String::new();
    let mut at = Some(dir);
    while let Some(f) = at {
        let name = f.file_name().map_or_else(|| f.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
        path = if path.is_empty() { name } else { format!("{name} / {path}") };
        let n = path.chars().count();
        if n > max {
            path = format!("... {}", path.chars().skip(n - max).collect::<String>());
            break;
        }
        if f == root {
            break;
        }
        at = f.parent();
    }
    path
}
/// `FileOpener`: the folder in the system's file manager.
fn show_folder(p: &Path) {
    let p = schematic::absolute(p);
    let program = if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" };
    let _ = std::process::Command::new(program).arg(p).spawn();
}

impl Browser {
    pub fn new(context: &'static str, root: PathBuf, default: PathBuf, accept: fn(&str) -> bool, panel: Panel) -> Self {
        let _ = std::fs::create_dir_all(&root);
        let dir = crate::app::lock().directories.get(context).map_or(default, PathBuf::from);
        Self {
            context,
            root,
            dir,
            accept,
            entries: vec![],
            selected: None,
            panel,
            area: Dim::new(0, 0, 0, 0),
            max_info: 310,
            entry_height: 14,
            keyboard: true,
            infos: HashMap::new(),
            file_icon,
        }
    }
    /// The list widget at this place, `w` being the total width.
    pub fn place(&mut self, x: i32, y: i32, w: i32, h: i32, max_info: i32) {
        self.area = Dim::new(x, y, w, h);
        self.max_info = max_info;
    }
    pub fn list(&self, _ui: &Ui) -> List {
        let d = self.area;
        let mut l = List::new(d.x, d.y, d.width, d.height);
        l.browser_width = d.width - 6 - if self.panel == Panel::None { 0 } else { 170 };
        l.keyboard = self.keyboard;
        l.entry_height = self.entry_height;
        l.offset_y = 14 + 3;
        l.boxed = true;
        l.search = Some(Search::new(d.x + 2, d.y + 4, l.browser_width - 14, 14, 0, true));
        l
    }
    pub fn clear_cache(&mut self) {
        self.infos.clear();
    }
    fn is_root(&self) -> bool {
        schematic::absolute(&self.dir) == schematic::absolute(&self.root)
    }
    pub fn go(&mut self, dir: PathBuf) {
        self.selected = None;
        self.dir = dir.canonicalize().unwrap_or_else(|_| dir.clone());
        // Kept relative while it is below the game's folder, as the root is.
        if let Ok(rel) = std::env::current_dir().and_then(|c| c.canonicalize()).map(|c| self.dir.strip_prefix(&c).map(Path::to_path_buf))
            && let Ok(rel) = rel
            && self.root.is_relative()
        {
            self.dir = rel;
        }
        crate::app::lock().directories.insert(self.context.into(), dir.to_string_lossy().into_owned());
    }
    fn go_up(&mut self) {
        let here = schematic::absolute(&self.dir);
        match self.dir.parent().map(Path::to_path_buf) {
            Some(p) if !self.is_root() && here.contains(&schematic::absolute(&self.root)) => self.go(p),
            _ => self.go(self.root.clone()),
        }
    }

    fn read(&self, dir: &Path, folders: bool, filter: &str, prefix: &str) -> Vec<Entry> {
        let mut l: Vec<Entry> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| {
                let name = f.file_name().to_string_lossy().into_owned();
                let is_dir = f.path().is_dir();
                let fits = is_dir == folders && (folders || (self.accept)(&name));
                let low = name.to_lowercase();
                let found = super::text::matches(schematic::stem(&low), filter);
                (fits && found).then(|| Entry { is_dir, dir: dir.into(), name, prefix: prefix.into() })
            })
            .collect();
        l.sort_by_key(|e| e.name.to_lowercase());
        l
    }
    fn filtered(&self, dir: &Path, filter: &str, prefix: &str, out: &mut Vec<Entry>) {
        out.extend(self.read(dir, true, filter, prefix));
        for d in self.read(dir, true, "", "") {
            // What is found below is sorted by name as one.
            let mut l = vec![];
            self.filtered(&d.path(), filter, &format!("{prefix}{}/", d.name), &mut l);
            l.sort_by_key(|e| e.name.to_lowercase());
            out.extend(l);
        }
        out.extend(self.read(dir, false, filter, prefix));
    }
    /// `refreshBrowserEntries`.
    pub fn refresh(&mut self, filter: &str) -> usize {
        // A folder made in the dialog is the current one.
        if let Some(d) = crate::app::lock().directories.get(self.context).map(PathBuf::from)
            && schematic::absolute(&d) != schematic::absolute(&self.dir)
            && d.is_dir()
        {
            self.dir = d;
            self.selected = None;
        }
        let mut l = vec![];
        if self.dir.is_dir() {
            if filter.is_empty() {
                l = self.read(&self.dir, true, "", "");
                l.extend(self.read(&self.dir, false, "", ""));
            } else {
                self.filtered(&self.dir, filter, "", &mut l);
            }
        }
        self.entries = l;
        self.entries.len()
    }

    pub fn row<S>(&self, i: usize, at: Dim, odd: bool, selected: bool) -> Row<S> {
        let e = self.entries[i].clone();
        let icon = if e.is_dir { Some(DIR) } else { (self.file_icon)(&e.path()) };
        Row::new(at, i, move |g, over| {
            let color = if selected || over { 0x70ff_ffff } else if odd { 0x20ff_ffff } else { 0x38ff_ffff };
            g.p.rect(at.x, at.y, at.width, at.height, color);
            if let Some(i) = icon {
                g.p.icon(i, at.x, at.y + (at.height - i.3) / 2);
            }
            if selected {
                g.p.outline(at.x, at.y, at.width, at.height, 0xeeee_eeee);
            }
            let name = format!("{}{}", e.prefix, e.name);
            let shown = if e.is_dir { &name[..] } else { schematic::stem(&name) };
            g.p.text(shown, at.x + icon.map_or(0, |i| i.2) + 4, at.y + (at.height - 9) / 2 + 1, WHITE);
        })
    }
    /// A click on an entry; true when that changed the folder.
    pub fn enter(&mut self, i: usize, button: i32) -> bool {
        let Some(e) = self.entries.get(i).filter(|e| e.is_dir && button == 0).cloned() else { return false };
        self.go(e.path());
        true
    }
    pub fn key(&mut self, key: &str) -> bool {
        match key {
            "backspace" | "left" if !self.is_root() => self.go_up(),
            "right" | "enter" => match self.selected.clone().filter(|e| e.is_dir) {
                Some(e) => self.go(e.path()),
                None => return false,
            },
            _ => return false,
        }
        true
    }

    fn icons(l: &List) -> [(Icon, Dim); 4] {
        let (x, y) = (l.dim.x + 2, l.dim.y + 5);
        let at = |n: i32| Dim::new(x + 14 * n, y, 12, 12);
        [(DIR_ROOT, at(0)), (DIR_UP, at(1)), (CREATE_DIR, at(2)), (DIR, at(3))]
    }
    fn closed_search(l: &List) -> bool {
        !l.search.as_ref().is_some_and(|s| s.open)
    }
    /// `None` when the click was elsewhere, otherwise whether the folder changed.
    pub fn navigation_click<S>(&mut self, ui: &mut Ui, l: &List, x: i32, y: i32, button: i32) -> Option<bool>
    where
        S: Logic,
    {
        if !Self::closed_search(l) {
            return None;
        }
        let k = Self::icons(l).iter().position(|(_, d)| d.contains(f64::from(x), f64::from(y)))?;
        match (k, button) {
            (0, 0) => {
                self.go(self.root.clone());
                return Some(true);
            }
            (0, 1) => show_folder(&self.root),
            (1, 0) => {
                self.go_up();
                return Some(true);
            }
            (2, 0) => {
                let (dir, context) = (self.dir.clone(), self.context);
                ui.child(TextInput::new("malilib.gui.title.create_directory", "", 256, move |_, name| make_folder(&dir, context, name)));
            }
            (3, 0) => show_folder(&self.dir),
            _ => {}
        }
        Some(false)
    }
    pub fn navigation_hover(&self, g: &mut Gfx2, l: &List) {
        if !Self::closed_search(l) {
            return;
        }
        let keys = ["root", "up", "create_directory", "open_directory"];
        for ((_, d), k) in Self::icons(l).iter().zip(keys) {
            if g.over(*d) {
                g.tooltip(&[tr!(&format!("malilib.gui.button.hover.directory_widget.{k}"))]);
            }
        }
    }
    pub fn draw_navigation(&mut self, g: &mut Gfx2, l: &List) {
        if Self::closed_search(l) {
            for (i, d) in Self::icons(l) {
                g.p.icon(i, d.x, d.y);
                if g.over(d) {
                    g.p.outlined_box(d.x, d.y, 12, 12, 0x20c0_c0c0, 0xe0ff_ffff);
                }
            }
            let w = l.browser_width - 14;
            let x = l.dim.x + 2 + 14 * 3 + 12 + 6;
            let y = l.dim.y + 4;
            g.p.rect(x, y, w - x - 2, 14, 0x20ff_ffff);
            let max = (w - 40) / g.width("a").max(1) - 4;
            g.p.text(&join_path(&self.dir, &self.root, max), x + 3, y + 3, 0xc0c0_c0c0);
        }
        if self.panel == Panel::Schematics {
            self.draw_info(g);
        }
    }

    fn info(&mut self, host: &dyn ClientHost, e: &Entry) -> &Info {
        let p = e.path();
        self.infos.entry(p.clone()).or_insert_with(|| match FileType::from_name(&e.name) {
            FileType::Litematica | FileType::Sponge | FileType::Vanilla | FileType::Schematica => match schematic::read_metadata(&e.dir, &e.name) {
                Some(m) => {
                    let picture = m.thumbnail.as_ref().filter(|_| e.name.ends_with(".litematic")).and_then(|t| picture(t));
                    Info::Schematic(Box::new(m), picture)
                }
                None => Info::None,
            },
            k @ (FileType::Json | FileType::Text) => match crate::materials::from_file(host, &p) {
                Some(l) => Info::Materials(k, l.name(), l.all().len()),
                None => Info::None,
            },
            _ => Info::None,
        })
    }
    /// `drawSelectedSchematicInfo`.
    fn draw_info(&mut self, g: &mut Gfx2) {
        let (x, y0) = (self.area.x + self.area.width - 170, self.area.y);
        let height = 310.min(self.max_info);
        g.p.outlined_box(x, y0, 170, height, 0xa000_0000, BAR);
        let Some(e) = self.selected.clone() else { return };
        let x = x + 3;
        let mut y = y0 + 3;
        const DIM: u32 = 0xc0c0_c0c0;
        let tall = g.h >= 340;
        match self.info(g.host, &e) {
            Info::None => {}
            Info::Materials(kind, name, n) => {
                for (key, value) in [("title_colon", kind.name().to_string()), ("name", name.clone()), ("item_count", format!("{n:03}"))] {
                    g.p.text(&tr!(&format!("litematica.gui.label.material_list_info.{key}")), x, y, DIM);
                    g.p.text(&value, x + 4, y + 12, WHITE);
                    y += 24;
                }
            }
            Info::Schematic(m, picture) => {
                let picture = picture.clone();
                let key = |k: &str| format!("litematica.gui.label.schematic_info.{k}");
                let mut line = |s: String, dx: i32, color: u32| {
                    g.p.text(&s, x + dx, y, color);
                    y += 12;
                };
                let date = |t: i64| crate::date::date_of(t, "yyyy-MM-dd HH:mm:ss");
                line(tr!(&key("name")), 0, DIM);
                line(m.name.clone(), 4, WHITE);
                line(tr!(&key("schematic_author"), m.author), 0, DIM);
                line(tr!(&key("time_created"), date(m.created)), 0, DIM);
                if m.has_been_modified() {
                    line(tr!(&key("time_modified"), date(m.modified)), 0, DIM);
                }
                line(tr!(&key("region_count"), m.regions), 0, DIM);
                let size = format!("{} x {} x {}", m.size[0], m.size[1], m.size[2]);
                if tall {
                    line(tr!(&key("total_volume"), m.volume), 0, DIM);
                    if m.blocks > 0 {
                        line(tr!(&key("total_blocks"), m.blocks), 0, DIM);
                    }
                    line(tr!(&key("enclosing_size")), 0, DIM);
                    line(size, 4, WHITE);
                } else {
                    if m.blocks > 0 {
                        line(tr!(&key("total_blocks_and_volume"), m.blocks, m.volume), 0, DIM);
                    } else {
                        line(tr!(&key("total_volume"), m.volume), 0, DIM);
                    }
                    line(tr!(&key("enclosing_size_value"), size), 0, DIM);
                }
                match m.kind {
                    FileType::Litematica => line(tr!(&key("version"), m.version), 0, DIM),
                    FileType::Sponge => line(tr!(&key("sponge_version"), m.version), 0, DIM),
                    FileType::Vanilla => line(tr!(&key("vanilla_version")), 0, DIM),
                    _ => {}
                }
                if let Some((_, name)) = schematic::schema::of(m.data_version) {
                    let k = if m.data_version - schematic::convert::DATA_VERSION > 100 { "schema.newer" } else { "schema" };
                    line(tr!(&key(k), name, m.data_version), 0, DIM);
                }
                if let Some(p) = picture {
                    y += 12;
                    let side = m.thumbnail.as_ref().map_or(0, |t| (t.len() as f64).sqrt() as i32);
                    let shown = if height < 310 { height - y + y0 - 6 } else { side };
                    if shown > 0 && side > 0 {
                        g.p.outlined_box(x + 4, y, shown, shown, 0xa000_0000, BAR);
                        use mod_api::client::hud_layout::PoseOp;
                        let k = shown as f32 / side as f32;
                        g.p.ops.push(GuiDraw::Push(vec![PoseOp::Translate((x + 4) as f32, y as f32), PoseOp::Scale(k, k)]));
                        g.p.ops.extend(p.iter().cloned());
                        g.p.pop();
                    }
                }
            }
        }
    }
}

/// The picture as coloured runs, there being no textures made at run time.
fn picture(t: &[i32]) -> Option<Arc<Vec<GuiDraw>>> {
    let side = (t.len() as f64).sqrt() as usize;
    if side == 0 || side * side != t.len() {
        return None;
    }
    let mut out = vec![];
    for (y, row) in t.chunks(side).enumerate() {
        let mut from = 0;
        for x in 1..=side {
            if x == side || row[x] != row[from] {
                out.push(GuiDraw::Fill { x0: from as i32, y0: y as i32, x1: x as i32, y1: y as i32 + 1, color: row[from] as u32 });
                from = x;
            }
        }
    }
    Some(Arc::new(out))
}

/// `DirectoryCreator`.
fn make_folder(dir: &Path, context: &'static str, name: &str) -> bool {
    let new = dir.join(name);
    if name.is_empty() {
        msg::gui_or_bar(Kind::Error, tr!("malilib.message.error.failed_to_create_directory", name));
        return false;
    }
    if new.exists() {
        msg::gui_or_bar(Kind::Error, tr!("malilib.message.error.file_or_directory_already_exists", schematic::absolute(&new)));
        return false;
    }
    if std::fs::create_dir(&new).is_err() {
        msg::gui_or_bar(Kind::Error, tr!("malilib.message.error.failed_to_create_directory", schematic::absolute(&new)));
        return false;
    }
    crate::app::lock().directories.insert(context.into(), new.to_string_lossy().into_owned());
    true
}
