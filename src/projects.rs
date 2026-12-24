//! `schematic/projects`: versions of one area, each a schematic file of its own.
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use mod_api::ClientHost;

use crate::app::{self, App, PROJECT_OPEN};
use crate::cfg::Get;
use crate::malilib::json::Json;
use crate::msg::{self, Kind};
use crate::native_api::Native;
use crate::ops::{self, EVERYTHING};
use crate::options::{generic as g, info_overlays as io};
use crate::placement::Placement;
use crate::pos::{self, P};
use crate::schematic::{self, FileType, Schematic, now_ms, world_ops};
use crate::select::{Area, Mode};
use crate::tasks::Task;

pub const MAX_DESCRIPTION: usize = 512;

/// `StringUtils.abbreviate`.
fn abbreviate(s: &str) -> String {
    if s.chars().count() <= MAX_DESCRIPTION {
        return s.into();
    }
    s.chars().take(MAX_DESCRIPTION - 3).collect::<String>() + "..."
}

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub name: String,
    pub file: String,
    pub description: String,
    pub offset: P,
    pub version: i32,
    pub time: i64,
}
impl Version {
    fn to_json(&self) -> Json {
        let mut o = Json::Obj(vec![]);
        o.set("name", Json::t(&self.name));
        o.set("file_name", Json::t(&self.file));
        o.set("description", Json::t(&self.description));
        o.set("area_offset", pos::pos_json(self.offset));
        o.set("version", Json::n(self.version));
        o.set("timestamp", Json::Num(self.time.to_string()));
        o
    }
    fn from_json(o: &Json) -> Option<Self> {
        let offset = pos::json_pos(o.get("area_offset"))?;
        let (name, file) = (o.str("name")?.to_string(), o.str("file_name")?.to_string());
        let time = match o.get("timestamp") {
            Some(Json::Num(n)) => n.parse().unwrap_or(0),
            _ => 0,
        };
        Some(Self { description: o.str("description").map_or(name.clone(), abbreviate), name, file, offset, version: o.int("version").unwrap_or(0), time })
    }
}

#[derive(Clone)]
pub struct Project {
    pub versions: Vec<Version>,
    pub dir: PathBuf,
    pub file: PathBuf,
    pub origin: P,
    pub name: String,
    pub normal: Area,
    last_seen: Area,
    pub simple: Area,
    pub mode: Mode,
    pub current: i32,
    checked_out: i32,
    pasted: i32,
    saving: bool,
    dirty: bool,
    pub placement: Option<u32>,
}

impl Project {
    fn new(dir: &Path, file: &Path) -> Self {
        Self {
            versions: vec![],
            dir: dir.into(),
            file: file.into(),
            origin: [0; 3],
            name: "unnamed".into(),
            normal: Area::new(),
            last_seen: Area::new(),
            simple: Area::new_simple(true),
            mode: Mode::from_name(&io::DEFAULT_SELECTION_MODE.s()),
            current: -1,
            checked_out: -1,
            pasted: -1,
            saving: false,
            dirty: true,
            placement: None,
        }
    }
    pub fn area(&self) -> &Area {
        if self.mode == Mode::Simple { &self.simple } else { &self.normal }
    }
    pub fn area_mut(&mut self) -> &mut Area {
        if self.mode == Mode::Simple { &mut self.simple } else { &mut self.normal }
    }
    pub fn switch_mode(&mut self) {
        self.mode = self.mode.other();
        self.dirty = true;
    }
    fn check_mode(&mut self) {
        if self.dirty {
            self.mode = Mode::from_name(&io::DEFAULT_SELECTION_MODE.s());
        }
    }
    pub fn version(&self) -> Option<&Version> {
        self.versions.get(usize::try_from(self.current).ok()?)
    }
    /// `getCurrentVersionName` and `getCurrentVersionDescription`.
    pub fn version_texts(&self) -> (String, String) {
        self.version().map_or_else(|| (self.area().name.clone(), String::new()), |v| (v.name.clone(), v.description.clone()))
    }
    pub fn set_name(&mut self, name: &str) {
        let file = self.dir.join(format!("{name}.json"));
        if file.exists() {
            return msg::show(Kind::Error, tr!("litematica.error.schematic_projects.failed_to_rename_project_file_exists", name));
        }
        if self.file.exists() && std::fs::rename(&self.file, &file).is_err() {
            return msg::show(Kind::Error, tr!("litematica.error.schematic_projects.failed_to_rename_project_file_exception", schematic::absolute(&file)));
        }
        self.name = name.into();
        self.file = file;
        for a in [&mut self.normal, &mut self.simple] {
            a.name = name.into();
            a.rename_single(name);
        }
        self.dirty = true;
    }
    pub fn save(&mut self) -> bool {
        if !self.dirty || self.to_json().save(&self.file) {
            self.dirty = false;
            return true;
        }
        false
    }
    fn to_json(&self) -> Json {
        let mut o = Json::Obj(vec![]);
        o.set("name", Json::t(&self.name));
        o.set("origin", pos::pos_json(self.origin));
        o.set("current_version_id", Json::n(self.current));
        o.set("last_pasted_version", Json::n(self.pasted));
        o.set("selection_normal", self.normal.to_json());
        o.set("selection_simple", self.simple.to_json());
        o.set("last_seen_area", self.last_seen.to_json());
        o.set("selection_mode", Json::t(self.mode.name()));
        if !self.versions.is_empty() {
            o.set("versions", Json::Arr(self.versions.iter().map(Version::to_json).collect()));
        }
        o
    }
    fn next_file_name(&self) -> String {
        (1..10_000_000).map(|n| format!("{}_{n:05}.litematic", self.name)).find(|n| !self.dir.join(n).exists()).unwrap_or(format!("{}_error", self.name))
    }
}

/// `loadProjectFromFile`; with `a`, the current version's placement is made too.
pub fn load(host: &dyn ClientHost, file: &Path, a: Option<&mut App>) -> Option<Project> {
    if FileType::from_file(file) != FileType::Json || !file.is_file() {
        return None;
    }
    let o = Json::read(file)?;
    let (origin, name, id) = (pos::json_pos(o.get("origin"))?, o.str("name")?, o.int("current_version_id")?);
    let file = std::fs::canonicalize(file).unwrap_or(file.into());
    let mut p = Project::new(file.parent()?, &file);
    p.name = name.into();
    p.origin = origin;
    if let Some(s) = o.obj("selection_normal") {
        p.normal = Area::from_json(s);
    }
    if let Some(s) = o.obj("selection_simple") {
        p.simple = Area::simple_from_json(s);
    }
    if let Some(s) = o.obj("last_seen_area") {
        p.last_seen = Area::from_json(s);
    }
    if let Some(m) = o.str("selection_mode") {
        p.mode = Mode::from_name(m);
    }
    p.versions = o.arr("versions").into_iter().flatten().filter_map(Version::from_json).collect();
    p.pasted = o.int("last_pasted_version").unwrap_or(-1);
    let last = p.versions.len() as i32 - 1;
    let id = if id >= 0 && id <= last { id } else { last };
    if id >= 0 {
        p.current = id;
        if let Some(a) = a {
            place_current(host, a, &mut p);
        }
    }
    p.dirty = false;
    Some(p)
}

/// `createAndAddPlacement`.
fn place_current(host: &dyn ClientHost, a: &mut App, p: &mut Project) {
    let Some(v) = p.version().cloned() else { return };
    if p.current == p.checked_out {
        return;
    }
    remove_placement(a, p);
    let kind = FileType::from_name(&v.file);
    let (name, kind) = if kind == FileType::Unknown { (format!("{}.litematic", v.file), FileType::Litematica) } else { (v.file.clone(), kind) };
    match schematic::files::load_any(host, &p.dir, &name, kind) {
        Some(s) => {
            let created = s.meta.created;
            let mut pl = Placement::create(&world_ops::shared(s), pos::add(p.origin, v.offset), &v.name, true, true);
            pl.unsaved = true;
            let range = a.range.clone();
            p.placement = Some(a.manager.add(pl, &range, false));
            if created != v.time {
                p.versions[p.current as usize].time = created;
                p.dirty = true;
            }
        }
        None => msg::show(Kind::Error, tr!("litematica.error.schematic_projects.failed_to_load_schematic")),
    }
    p.checked_out = p.current;
}
fn remove_placement(a: &mut App, p: &Project) {
    if let Some(id) = p.placement {
        a.manager.remove(id);
    }
}
fn switch(host: &dyn ClientHost, a: &mut App, p: &mut Project, to: i32) -> bool {
    if to == p.current || to < 0 || to >= p.versions.len() as i32 {
        return false;
    }
    p.current = to;
    p.dirty = true;
    place_current(host, a, p);
    true
}
/// `cacheCurrentAreaFromPlacement`.
fn cache_area(a: &App, p: &mut Project) {
    if let Some(pl) = p.placement.and_then(|id| a.manager.get(id)) {
        p.last_seen = Area::from_placement(pl);
        p.dirty = true;
    }
}

/// Runs on the open project with the app at hand.
pub fn with<R>(a: &mut App, f: impl FnOnce(&mut App, &mut Project) -> R) -> Option<R> {
    let mut p = a.selections.project.take()?;
    let r = f(a, &mut p);
    a.selections.project = Some(p);
    Some(r)
}
/// Whether there is a project and projects are shown.
pub fn sync(a: &App) {
    PROJECT_OPEN.store(a.selections.project.is_some() && g::UNHIDE_SCHEMATIC_PROJECTS.on(), Relaxed);
}
pub fn is_open() -> bool {
    PROJECT_OPEN.load(Relaxed)
}
fn none_open() {
    msg::show(Kind::Error, tr!("litematica.error.schematic_projects.no_project_open"));
}

pub fn set_origin(a: &mut App, origin: P) {
    with(a, |a, p| {
        for area in [&mut p.normal, &mut p.simple] {
            let offset = pos::sub(area.effective_origin(), p.origin);
            area.move_entire(pos::add(origin, offset), false);
        }
        p.last_seen = Area::new();
        p.origin = origin;
        p.pasted = -1;
        if let (Some(v), Some(id)) = (p.version(), p.placement) {
            a.manager.set_origin(id, pos::add(origin, v.offset));
        }
        p.dirty = true;
    });
}
pub fn create(host: &dyn ClientHost, a: &mut App, dir: &Path, name: &str) {
    close(a);
    let mut p = Project::new(dir, &dir.join(format!("{name}.json")));
    p.set_name(name);
    a.selections.project = Some(p);
    set_origin(a, crate::select_ops::player_pos(host).unwrap_or([0; 3]));
    with(a, |_, p| p.save());
    sync(a);
}
pub fn open(host: &dyn ClientHost, a: &mut App, file: &Path) -> bool {
    close(a);
    a.selections.project = load(host, file, Some(a)).map(|mut p| {
        p.check_mode();
        p
    });
    sync(a);
    if a.selections.project.is_none() {
        msg::show(Kind::Error, tr!("litematica.error.schematic_projects.failed_to_load_project"));
        return false;
    }
    true
}
pub fn close(a: &mut App) {
    with(a, |a, p| {
        p.save();
        remove_placement(a, p);
    });
    a.selections.project = None;
    sync(a);
}

// ---- saved with the world's data

pub fn to_json(a: &App) -> Json {
    let mut o = Json::Obj(vec![]);
    if let Some(p) = &a.selections.project {
        o.set("current_project", Json::Str(schematic::absolute(&p.file)));
    }
    o
}
pub fn load_json(host: &dyn ClientHost, a: &mut App, o: &Json) {
    if let Some(f) = o.str("current_project") {
        a.selections.project = load(host, Path::new(f), Some(a));
    }
    sync(a);
}

// ---- hotkeys and buttons

pub fn cycle_version(h: &mut dyn Native, amount: i32) {
    if !is_open() {
        return;
    }
    let mut a = app::lock();
    with(&mut a, |a, p| if p.current >= 0 { switch(h.host(), a, p, p.current + amount) } else { false });
}
pub fn switch_to(host: &dyn ClientHost, a: &mut App, index: i32) -> bool {
    with(a, |a, p| switch(host, a, p, index)).unwrap_or(false)
}

/// `pasteToWorld`.
pub fn paste_current(h: &mut dyn Native) {
    let Some((placement, last)) = ({
        let mut a = app::lock();
        with(&mut a, |a, p| {
            let pl = p.placement.and_then(|id| a.manager.get(id)).cloned()?;
            Some((pl, usize::try_from(p.pasted).is_ok_and(|i| i < p.versions.len())))
        })
        .flatten()
    }) else {
        return;
    };
    if !crate::pick::creative(h.host()) {
        return msg::show(Kind::Error, tr!("litematica.error.generic.creative_mode_only"));
    }
    let seen = with(&mut app::lock(), |a, p| {
        cache_area(a, p);
        p.last_seen.clone()
    });
    let paste = move |h: &mut dyn Native| {
        with(&mut app::lock(), |_, p| {
            p.pasted = p.current;
            p.dirty = true;
        });
        ops::paste(h, Some(placement), false, true);
    };
    if g::SCHEMATIC_VCS_DELETE_MODE.s() == "entire_volume" {
        return ops::delete_area(h, seen, true, Some(Box::new(move |h, _| paste(h))));
    }
    // Taking away the last version's blocks is commented out in the original.
    if !last {
        msg::show(Kind::Error, "No previous pasted version known, skipping delete".into());
    }
    paste(h);
}
pub fn delete_last_seen(h: &mut dyn Native) {
    let seen = with(&mut app::lock(), |_, p| p.last_seen.clone());
    if seen.is_some() {
        ops::delete_area(h, seen, true, None);
    }
}
pub fn delete_by_placement(_h: &mut dyn Native) {
    let p = with(&mut app::lock(), |a, p| p.placement.and_then(|id| a.manager.get(id)).cloned()).flatten();
    if let Some(p) = p {
        ops::delete_blocks(p, None);
    }
}

/// `commitNewVersion`.
pub fn commit(h: &mut dyn Native, name: &str, description: &str) -> bool {
    let Some(p) = app::lock().selections.project.clone() else {
        none_open();
        return false;
    };
    let wrong = if p.saving {
        "save_already_in_progress"
    } else if !p.dir.is_dir() {
        "invalid_project_directory"
    } else if p.area().boxes.is_empty() {
        "empty_selection"
    } else if h.host().local_player().is_none() {
        "null_player"
    } else {
        ""
    };
    if !wrong.is_empty() {
        msg::show(Kind::Error, tr!(&format!("litematica.error.schematic_projects.{wrong}")));
        return false;
    }
    let (file, area) = (p.next_file_name(), p.area().clone());
    let Some(mut s) = Schematic::from_area(&area, &ops::player_name(h)) else { return false };
    s.meta.name = name.into();
    let v = Version {
        name: name.into(),
        file: file.clone(),
        description: abbreviate(description),
        offset: pos::sub(area.effective_origin(), p.origin),
        version: p.versions.len() as i32 + 1,
        time: 0,
    };
    let project = p.file.clone();
    Task::save(s, area.boxes.values().cloned().collect(), EVERYTHING, Some((p.dir.clone(), file)), false)
        .then(Box::new(move |h, o| {
            if o.finished {
                saved(h.host(), &project, v);
            }
        }))
        .start(2);
    with(&mut app::lock(), |_, p| {
        p.saving = true;
        p.dirty = true;
        p.save();
    });
    true
}
fn saved(host: &dyn ClientHost, project: &Path, mut v: Version) {
    v.time = now_ms();
    let (n, name) = (v.version, v.name.clone());
    with(&mut app::lock(), |a, p| {
        if p.file == project {
            p.versions.push(v);
            switch(host, a, p, p.versions.len() as i32 - 1);
            cache_area(a, p);
            p.saving = false;
        }
    });
    crate::gui::task_done();
    msg::show(Kind::Success, tr!("litematica.message.schematic_projects.version_saved", n, name));
}
