//! `DataManager`: the world's placements, selections, layers and tool, their files, and the work of
//! each client tick.
use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};

use mod_api::ClientHost;

use crate::cfg::Get;
use crate::ghost::{self, Built, Ghosts, Input, Look};
use crate::jmap::JMap;
use crate::malilib::json::Json;
use crate::manager::{Event, Manager};
use crate::options::generic as g;
use crate::pos::{Axis, C, LayerMode, LayerRange, chunk};
use crate::select::{Area, SelectionManager};
use crate::tool::{self, ToolMode};

pub static PROJECT_OPEN: AtomicBool = AtomicBool::new(false);
static VIEW: AtomicI32 = AtomicI32::new(8);

/// The client's world, read by the game-side module each tick.
#[derive(Default, Clone)]
pub struct Env {
    pub loaded: HashSet<C>,
    pub view_distance: i32,
    pub y: (i32, i32),
}

pub struct App {
    pub manager: Manager,
    pub selections: SelectionManager,
    pub range: LayerRange,
    /// `LayerUtils`: the layer key held, since when, and its last step.
    layer_repeat: Option<(i32, std::time::Instant, std::time::Instant)>,
    pub mode: ToolMode,
    pub ghosts: Ghosts,
    pub verifiers: HashMap<u32, crate::verifier::Verifier>,
    pub ticks: u64,
    /// The material list last looked at, and each placement's own.
    pub materials: Option<crate::materials::List>,
    pub lists: HashMap<u32, crate::materials::List>,
    /// `LAST_DIRECTORIES`.
    pub directories: JMap<String>,
    pub create_placement_on_load: bool,
    /// `ConfigGuiTab.name()`.
    pub config_tab: String,
    /// `EntityDataManager.toJson`, kept as it was read.
    block_entities: Option<Json>,
    can_save: bool,
    /// World or server name, and the dimension, the files belong to.
    pub world: Option<(Option<String>, String)>,
    pub env: Env,
    seen: HashMap<C, Arc<dyn Any + Send + Sync>>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            manager: Manager::default(),
            selections: SelectionManager::default(),
            range: LayerRange::default(),
            layer_repeat: None,
            mode: ToolMode::default(),
            ghosts: Ghosts::default(),
            verifiers: HashMap::new(),
            ticks: 0,
            materials: None,
            lists: HashMap::new(),
            directories: JMap::default(),
            create_placement_on_load: true,
            config_tab: "GENERIC".into(),
            block_entities: None,
            can_save: false,
            world: None,
            env: Env { y: (-64, 319), ..Env::default() },
            seen: HashMap::new(),
        }
    }
}

static APP: Mutex<Option<App>> = Mutex::new(None);

pub struct Guard(MutexGuard<'static, Option<App>>);
impl std::ops::Deref for Guard {
    type Target = App;
    fn deref(&self) -> &App {
        self.0.as_ref().unwrap()
    }
}
impl std::ops::DerefMut for Guard {
    fn deref_mut(&mut self) -> &mut App {
        self.0.as_mut().unwrap()
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        HOLDER.set(None);
    }
}
thread_local! {
    /// Where this thread took the lock it holds: taking it again would wait for ever.
    static HOLDER: std::cell::Cell<Option<&'static std::panic::Location<'static>>> = const { std::cell::Cell::new(None) };
}
#[track_caller]
pub fn lock() -> Guard {
    if let Some(at) = HOLDER.get() {
        panic!("the state is already in use at {at}");
    }
    HOLDER.set(Some(std::panic::Location::caller()));
    let mut g = APP.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(App::default);
    Guard(g)
}

/// The level's lowest and highest block, also for whoever already has the state.
pub fn world_y() -> (i32, i32) {
    *WORLD_Y.lock().unwrap_or_else(|e| e.into_inner())
}
static WORLD_Y: Mutex<(i32, i32)> = Mutex::new((-64, 319));

/// `StringUtils.getWorldOrServerName`.
fn world_name(host: &dyn ClientHost) -> Option<String> {
    let server = host.client_session().client_server()?;
    if server.integrated_local {
        let level = server.name.or(server.save_folder)?;
        return Some(safe_name(&level));
    }
    Some(server.address.map_or_else(|| "multiplayer_fallback".into(), |a| a.replace(':', "_")))
}
/// `FileUtils.generateSafeFileName`.
pub fn safe_name(n: &str) -> String {
    n.chars().filter(|c| !"\\/:*?\"<>|\0".contains(*c)).collect::<String>().replace("COM", "").replace("PRN", "")
}

pub fn config_dir() -> PathBuf {
    PathBuf::from("config/litematica")
}

impl App {
    fn storage(&self, global: bool) -> PathBuf {
        let name = match &self.world {
            Some((Some(n), _)) if global => n.clone(),
            Some((Some(n), d)) => format!("{n}_dim_{}", d.replace(':', "_")),
            _ => "default".into(),
        };
        config_dir().join(format!("litematica_{name}.json"))
    }
    pub fn areas_dir(&self) -> PathBuf {
        crate::select::base_dir(self.world.as_ref().and_then(|w| w.0.as_deref()))
    }

    // --- DataManager.load / save / clear
    fn load(&mut self, host: &dyn ClientHost) {
        self.selections.clear();
        self.manager.clear();
        self.selections.project = None;
        crate::projects::sync(self);
        self.block_entities = None;
        if let Some(o) = Json::read(&self.storage(false)).filter(|j| matches!(j, Json::Obj(_))) {
            if let Some(s) = o.obj("selections") {
                self.selections.load_json(s);
            }
            if let Some(p) = o.obj("placements") {
                self.manager.load_json(host, p);
            }
            if let Some(p) = o.obj("schematic_projects_manager") {
                crate::projects::load_json(host, self, p);
            }
            if let Some(r) = o.obj("render_range") {
                self.range = LayerRange::from_json(r);
            }
            if let Some(m) = o.str("operation_mode") {
                self.mode = ToolMode::parse(m).unwrap_or(self.mode);
            }
            if let Some(a) = o.obj("area_simple") {
                self.selections.simple = Area::simple_from_json(a);
            }
            if let Some(d) = o.obj("tool_mode_data").and_then(|d| d.obj("delete")) {
                tool::set_delete_placement(d.bool("use_placement").unwrap_or(false));
            }
            self.block_entities = o.obj("block_entities").cloned();
        }
        if let Some(o) = Json::read(&self.storage(true)) {
            self.directories = JMap::default();
            if let Some(Json::Obj(l)) = o.obj("last_directories") {
                for (k, v) in l {
                    if let Json::Str(d) = v
                        && Path::new(d).is_dir()
                    {
                        self.directories.insert(k.clone(), d.clone());
                    }
                }
            }
            if let Some(t) = o.str("config_gui_tab") {
                self.config_tab = t.into();
            }
            self.create_placement_on_load = o.bool("create_placement_on_load").unwrap_or(true);
        }
        self.can_save = true;
    }

    fn to_json(&mut self) -> Json {
        crate::projects::with(self, |_, p| p.save());
        for (id, l) in &self.lists {
            if let Some(p) = self.manager.get_mut(*id) {
                p.materials = Some(crate::materials::open(l).to_json());
            }
        }
        let mut o = Json::Obj(vec![]);
        o.set("selections", self.selections.to_json());
        o.set("placements", self.manager.to_json());
        o.set("schematic_projects_manager", crate::projects::to_json(self));
        o.set("operation_mode", Json::Str(self.mode.name().into()));
        o.set("render_range", self.range.to_json());
        o.set("area_simple", self.selections.simple.to_json());
        let mut d = Json::Obj(vec![]);
        d.set("use_placement", Json::Bool(tool::delete_placement()));
        let mut t = Json::Obj(vec![]);
        t.set("delete", d);
        o.set("tool_mode_data", t);
        o.set("block_entities", self.block_entities.clone().unwrap_or(Json::Obj(vec![])));
        o
    }
    pub fn save(&mut self, force: bool) {
        if !self.can_save && !force || self.world.is_none() {
            return;
        }
        let _ = std::fs::create_dir_all(config_dir());
        let (file, global) = (self.storage(false), self.storage(true));
        self.to_json().save(&file);
        let mut o = Json::Obj(vec![]);
        let dirs = self.directories.iter().map(|(k, d)| (k.clone(), Json::Str(std::path::absolute(d).map_or(d.clone(), |p| p.to_string_lossy().into())))).collect();
        o.set("last_directories", Json::Obj(dirs));
        o.set("create_placement_on_load", Json::Bool(self.create_placement_on_load));
        o.set("config_gui_tab", Json::Str(self.config_tab.clone()));
        o.save(&global);
        self.can_save = false;
    }
    /// `DataManager.clear`.
    fn clear(&mut self) {
        crate::tasks::clear();
        self.verifiers.clear();
        self.selections.project = None;
        crate::projects::sync(self);
        self.materials = None;
        self.lists.clear();
        crate::hud::clear();
        crate::actors::clear();
        self.manager.clear();
        self.selections.clear();
        self.ghosts.clear();
        self.seen.clear();
    }

    /// `WorldLoadListener`, then what the managers do each tick.
    pub fn tick(&mut self, host: &dyn ClientHost) {
        self.settings(host);
        crate::easy::LOCAL.store(crate::easy::local_server(host), std::sync::atomic::Ordering::Relaxed);
        let world = host.client_session().client_level().is_some().then(|| (world_name(host), host.dimension().to_string()));
        if world != self.world && (world.is_none() || crate::st::init(host)) {
            if self.world.is_some() {
                self.save(false);
                self.clear();
            }
            self.world = world;
            if self.world.is_some() {
                crate::blocks::read_groups(host);
                self.load(host);
            } else {
                crate::status::CARPET.store(false, Relaxed);
                crate::status::SERVUX.store(false, Relaxed);
            }
        }
        if self.world.is_none() {
            return;
        }
        ghost::init_full(host);
        self.selections.check_mode();
        let env = (self.env.loaded.clone(), self.env.y);
        *WORLD_Y.lock().unwrap_or_else(|e| e.into_inner()) = env.1;
        self.manager.tick(env.0, env.1);
        for e in std::mem::take(&mut self.manager.events) {
            match e {
                // The last viewed material list is forgotten with the selection.
                Event::Selected => {
                    self.materials = None;
                    crate::hud::drop_materials();
                }
                Event::Removed(id) => _ = self.lists.remove(&id),
                Event::Changed(_) => {}
            }
        }
        if let Some(e) = host.camera_entity().and_then(|e| e.position(host)) {
            self.range.follow_player(e);
        }
        self.layer_tick(host);
        crate::status::LAYERED.store(self.range.mode != LayerMode::All, Relaxed);
        self.ticks += 1;
        crate::projects::sync(self);
        crate::verifier::tick(host, self);
        self.mark_redraw();
        self.ghosts.poll();
        crate::actors::tick(self);
    }

    /// Settings other threads read, and the language.
    fn settings(&mut self, host: &dyn ClientHost) {
        crate::st::FIX_RAILS.store(g::FIX_RAIL_ROTATION.on(), Relaxed);
        crate::st::FIX_STAIRS.store(g::FIX_STAIRS_MIRROR.on(), Relaxed);
        ghost::Ignored::update(host);
        // `TranslationOverrideManager`: `i18nMode`.
        let game = host.client_session().client_language().unwrap_or_default();
        let code = match g::TRANSLATION_MODE.s().as_str() {
            "independent" => g::TRANSLATION_LANGUAGE.s(),
            "malilib" => {
                let c = crate::cfg::malilib();
                if c.string("Generic", "translationMode", "vanilla") == "independent" { c.string("Generic", "translationLanguage", "en_us").to_string() } else { game }
            }
            _ => game,
        };
        crate::lang::set(&code.to_lowercase());
    }
    /// `LayerUtils.onClientTick`.
    fn layer_tick(&mut self, host: &dyn ClientHost) {
        let Some(e) = host.camera_entity().and_then(|e| e.position(host)) else { return };
        if g::LAYER_MODE_DYNAMIC.on() {
            return self.range.set_boundary_to(e);
        }
        if host.current_screen().is_some() {
            return;
        }
        let dir = if crate::options::hotkeys::LAYER_NEXT.held() { 1 } else { -i32::from(crate::options::hotkeys::LAYER_PREVIOUS.held()) };
        let now = std::time::Instant::now();
        match &mut self.layer_repeat {
            _ if dir == 0 => self.layer_repeat = None,
            Some((d, start, last)) if *d == dir => {
                if start.elapsed().as_millis() >= 400 && last.elapsed().as_millis() >= 50 {
                    *last = now;
                    self.range.move_layer(dir, e);
                }
            }
            r => *r = Some((dir, now, now)),
        }
    }
    /// Chunks whose ghosts are out of date.
    fn mark_redraw(&mut self) {
        for (x, z) in std::mem::take(&mut self.manager.world.changed) {
            if self.manager.world.has((x, z)) {
                for (dx, dz) in (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))) {
                    self.ghosts.dirty.insert((x + dx, z + dz));
                }
            } else {
                self.ghosts.forget((x, z));
                self.seen.remove(&(x, z));
                for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    self.ghosts.dirty.insert((x + dx, z + dz));
                }
            }
        }
        for (axis, lo, hi) in std::mem::take(&mut self.range.dirty) {
            let all = axis == Axis::Y;
            let l: Vec<C> = self
                .manager
                .world
                .chunks
                .keys()
                .filter(|c| {
                    let at = if axis == Axis::X { c.0 } else { c.1 };
                    all || (at >= (lo.saturating_sub(1)) >> 4 && at <= (hi.saturating_add(1)) >> 4)
                })
                .copied()
                .collect();
            self.ghosts.dirty.extend(l);
        }
    }
    /// `SchematicWorldRefresher.updateAll`.
    pub fn redraw_all(&mut self) {
        self.ghosts.dirty.extend(self.manager.world.chunks.keys().copied());
    }
    pub fn redraw_block(&mut self, p: crate::pos::P) {
        self.ghosts.dirty.insert(chunk(p));
    }
}

/// `GuiConfigs.onSettingsChanged` and the rendering hotkeys.
pub fn redraw_all() {
    lock().redraw_all();
}

// ---- called by the game-side module (src/mixin/native.rs) ----

pub fn view_distance() -> i32 {
    VIEW.load(Relaxed)
}
pub fn set_env(e: Env) {
    VIEW.store(e.view_distance, Relaxed);
    lock().env = e;
}
/// The chunks whose client blocks matter: those the schematics fill.
pub fn watched_chunks() -> Vec<C> {
    lock().manager.world.chunks.keys().copied().collect()
}
pub fn with_seen(f: impl FnOnce(&mut HashMap<C, Arc<dyn Any + Send + Sync>>) -> Vec<C>) {
    let mut a = lock();
    let mut seen = std::mem::take(&mut a.seen);
    let changed = f(&mut seen);
    a.seen = seen;
    a.ghosts.dirty.extend(changed);
}
/// What to build now, nearest first.
pub fn take_builds() -> Vec<Input> {
    let mut a = lock();
    if a.ghosts.dirty.is_empty() {
        return vec![];
    }
    let camera = ghost::SCENE.read().unwrap_or_else(|e| e.into_inner()).camera;
    let all = g::LOAD_ENTIRE_SCHEMATICS.on();
    let mut now: Vec<C> = a.ghosts.dirty.iter().filter(|c| a.manager.world.has(**c) && (all || a.env.loaded.contains(c))).copied().collect();
    let world: HashSet<C> = a.manager.world.chunks.keys().copied().collect();
    a.ghosts.dirty.retain(|c| world.contains(c) && !now.contains(c));
    now.sort_by_key(|c| {
        let (x, z) = (f64::from(c.0 * 16 + 8) - camera[0], f64::from(c.1 * 16 + 8) - camera[2]);
        (x * x + z * z) as i64
    });
    if now.is_empty() {
        return vec![];
    }
    let look = Look::read();
    let mut range = a.range.clone();
    range.dirty.clear();
    now.into_iter()
        .map(|c| Input {
            at: c,
            min_y: a.manager.world.min_y,
            around: std::array::from_fn(|z| std::array::from_fn(|x| a.manager.world.chunks.get(&(c.0 + x as i32 - 1, c.1 + z as i32 - 1)).cloned())),
            boxes: a.manager.parts_in(c).iter().map(|p| p.bb.clone()).collect(),
            range: range.clone(),
            look: look.clone(),
        })
        .collect()
}
pub fn start_build(at: C, f: impl FnOnce() -> Built + Send + 'static) {
    lock().ghosts.start(at, f);
}
