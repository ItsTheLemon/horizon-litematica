//! The screens (`gui/`): the open ones as a stack of parents, and how the game drives them.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use mod_api::{ClientHost, DrawContext, Flow};

use crate::cfg::Get;
use crate::malilib::gfx::{KeyEvent, MouseEvent};
use crate::msg::{self, Kind};
use crate::native_api::Native;
use crate::options::generic as g;

pub mod area;
pub mod browser;
pub mod config;
pub mod kit;
pub mod lists;
pub mod load;
pub mod manage;
pub mod materials;
pub mod menu;
pub mod placement;
pub mod projects;
pub mod save;
pub mod text;
pub mod verifier;

use kit::{Go, Logic, Pen, Screen, View};

const ID: &str = "litematica";

#[derive(Clone)]
pub enum Gui {
    SaveSchematic,
    InMemoryName(String),
    ProjectVersion,
    ConfirmPasteFile(Box<crate::placement::Placement>, bool),
    MainMenu,
    LoadedSchematics,
    AreaManager,
    Placements,
    Projects,
    Configs,
    CurrentPlacement,
    CurrentVerifier,
    CurrentMaterials,
    AreaEditor,
}

struct Stack {
    top: Option<Box<dyn Screen>>,
    /// The game has our screen open.
    open: bool,
    /// The character of the key that opened the screen is still to come.
    swallow: bool,
    size: (i32, i32),
}
static STACK: Mutex<Stack> = Mutex::new(Stack { top: None, open: false, swallow: false, size: (0, 0) });
type Job = Box<dyn FnOnce(&mut dyn Native) + Send>;
static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static WANT: Mutex<Vec<Go>> = Mutex::new(Vec::new());
static DONE: AtomicBool = AtomicBool::new(false);
static VERIFIED: AtomicBool = AtomicBool::new(false);

fn stack() -> std::sync::MutexGuard<'static, Stack> {
    STACK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Something for the game itself, at the end of this tick.
pub fn later(f: impl FnOnce(&mut dyn Native) + Send + 'static) {
    JOBS.lock().unwrap().push(Box::new(f));
}
/// `GuiBase.openGui`, from outside a screen.
pub fn show(go: Go) {
    WANT.lock().unwrap().push(go);
}
pub fn fresh(s: impl Logic) {
    show(Go::Fresh(Box::new(View::new(s))));
}
pub fn child(s: impl Logic) {
    show(Go::Child(Box::new(View::new(s))));
}
pub fn jobs(n: &mut dyn Native) {
    *crate::input::USER.lock().unwrap() = n.name();
    let jobs = std::mem::take(&mut *JOBS.lock().unwrap());
    for j in jobs {
        j(n);
    }
}

pub fn request(h: &mut dyn Native, gui: Gui) {
    match gui {
        Gui::SaveSchematic => child(save::Save::new(None)),
        Gui::InMemoryName(name) => child(text::TextInput::new("litematica.gui.title.create_in_memory_schematic", &name, 512, |_, name| {
            let name = name.to_string();
            later(move |n| save::in_memory(n, &name));
            true
        })),
        Gui::ProjectVersion => projects::new_version(),
        Gui::ConfirmPasteFile(p, changed_only) => {
            let p = *p;
            fresh(text::Confirm::new(320, "Confirm paste to command files", "Are you sure you want to paste the current placement as setblock commands into command/mcfunction files?".into(), move |_| {
                let p = p.clone();
                later(move |_| crate::ops::paste_to_file(p, changed_only));
            }));
        }
        Gui::MainMenu => fresh(menu::MainMenu),
        Gui::LoadedSchematics => fresh(lists::Loaded::default()),
        Gui::AreaManager => {
            if crate::projects::is_open() {
                msg::gui_or_bar(Kind::Warning, tr!("litematica.gui.button.hover.schematic_projects.area_browser_disabled_currently_in_projects_mode"));
            } else {
                fresh(area::Manager::new());
            }
        }
        Gui::Placements => fresh(lists::Placements::default()),
        Gui::Projects => projects::open_screen(),
        Gui::Configs => config::open(),
        Gui::CurrentPlacement => {
            let id = crate::app::lock().manager.selected;
            match id {
                Some(id) => {
                    let sub = crate::app::lock().manager.get(id).and_then(|p| p.selected_sub.clone());
                    match sub {
                        Some(sub) => fresh(placement::SubRegion::new(id, sub)),
                        None => fresh(placement::Configure::new(id)),
                    }
                }
                None => msg::error(tr!("litematica.message.error.no_placement_selected")),
            }
        }
        Gui::CurrentVerifier => {
            let id = crate::app::lock().manager.selected;
            match id {
                Some(id) => fresh(verifier::Results::new(id)),
                None => msg::error(tr!("litematica.message.error.no_placement_selected")),
            }
        }
        Gui::CurrentMaterials => materials::open_current(h.host()),
        Gui::AreaEditor => {
            if crate::app::lock().selections.area().is_none() {
                return msg::error(tr!("litematica.message.error.no_area_selected"));
            }
            if let Some(go) = area::editor() {
                show(Go::Fresh(go));
            }
        }
    }
}

pub fn verifier_done(_id: u32) {
    VERIFIED.store(true, Relaxed);
}
/// `ICompletionListener` of the screen shown.
pub fn task_done() {
    DONE.store(true, Relaxed);
}
/// A preview picture is waiting to be taken.
pub fn preview_pending() -> bool {
    manage::PREVIEW.lock().unwrap().is_some()
}
pub fn preview_key(n: &mut dyn Native) -> bool {
    manage::take_preview(n)
}

/// Which screen this is, for the messages shown in it.
fn address(s: &dyn Screen) -> usize {
    std::ptr::from_ref(s).cast::<()>() as usize
}

impl Stack {
    fn go(&mut self, host: &dyn ClientHost, go: Go) {
        let (w, h) = self.size;
        let mut next = match go {
            Go::Close(to_parent) => {
                let Some(mut top) = self.top.take() else { return };
                top.closed(host);
                msg::forget(address(&*top));
                match top.parent().take() {
                    Some(p) if to_parent => p,
                    _ => return,
                }
            }
            Go::Child(mut s) => {
                *s.parent() = self.top.take();
                s
            }
            Go::Sibling(mut s) => {
                if let Some(mut top) = self.top.take() {
                    top.closed(host);
                    msg::forget(address(&*top));
                    *s.parent() = top.parent().take();
                }
                s
            }
            Go::Fresh(s) => {
                if let Some(mut top) = self.top.take() {
                    top.closed(host);
                    msg::forget(address(&*top));
                }
                s
            }
        };
        msg::SCREEN.store(address(&*next), Relaxed);
        msg::SCREEN_OPEN.store(true, Relaxed);
        let more = if w > 0 { next.init(host, w, h) } else { None };
        self.top = Some(next);
        if let Some(go) = more {
            self.go(host, go);
        }
    }
    fn with(&mut self, host: &dyn ClientHost, f: impl FnOnce(&mut Box<dyn Screen>) -> Option<Go>) {
        if let Some(go) = self.top.as_mut().and_then(f) {
            self.go(host, go);
        }
    }
}

/// `client_tick_post`: opens and closes the game's side of it.
pub fn tick(host: &mut dyn ClientHost) {
    let want = std::mem::take(&mut *WANT.lock().unwrap());
    let mut s = stack();
    for go in want {
        s.go(host, go);
    }
    let ours = host.mod_screen() == Some(ID);
    if s.top.is_some() && !ours {
        drop(s);
        let ok = host.mod_screen_open(ID);
        s = stack();
        (s.open, s.swallow) = (ok, true);
        if !ok {
            s.top = None;
        }
    } else if s.top.is_none() && ours {
        s.open = false;
        drop(s);
        host.mod_screen_close(ID);
        s = stack();
    }
    msg::SCREEN_OPEN.store(s.top.is_some(), Relaxed);
    let done = DONE.swap(false, Relaxed) | VERIFIED.swap(false, Relaxed);
    if s.size.0 > 0 {
        s.with(host, |t| t.tick(host, done));
    }
}
/// The game took the screen away.
pub fn closing(host: &dyn ClientHost) {
    // Called while `tick` opens or closes it, when there is nothing to do.
    let Ok(mut s) = STACK.try_lock() else { return };
    if !s.open {
        return;
    }
    s.open = false;
    while let Some(mut t) = s.top.take() {
        t.closed(host);
        s.top = t.parent().take();
    }
    msg::SCREEN_OPEN.store(false, Relaxed);
}

pub fn draw(host: &dyn ClientHost, out: &mut dyn DrawContext, mouse: [f32; 2]) {
    if host.mod_screen() != Some(ID) {
        return;
    }
    let size = out.size().map(|v| v as i32);
    let mut s = stack();
    s.swallow = false;
    if s.size != (size[0], size[1]) || s.top.as_ref().is_some_and(|t| t.size() != (size[0], size[1])) {
        s.size = (size[0], size[1]);
        s.with(host, |t| t.init(host, size[0], size[1]));
    }
    let Some(top) = &mut s.top else { return };
    let mut p = Pen { out, ops: vec![] };
    top.draw(host, &mut p, mouse[0] as i32, mouse[1] as i32, true);
    p.flush();
    let shown = address(&**top);
    drop(s);
    let now = std::time::Instant::now();
    let list: Vec<(Kind, String)> = {
        let mut q = msg::QUEUE.lock().unwrap();
        q.list.retain(|m| m.until > now);
        q.list.iter().filter(|m| m.screen && m.on == shown).map(|m| (m.kind, m.text.clone())).collect()
    };
    if !list.is_empty() {
        crate::hud::message_box(host, out, size[0] / 2, size[1] / 2, true, &list);
    }
}

fn on(host: &dyn ClientHost, f: impl FnOnce(&mut Box<dyn Screen>) -> Option<Go>) -> Flow {
    if host.mod_screen() != Some(ID) {
        return Flow::Continue;
    }
    stack().with(host, f);
    Flow::Cancel
}
pub fn mouse(at: [f32; 2], button: i32, modifiers: u32) -> MouseEvent {
    MouseEvent { x: f64::from(at[0]), y: f64::from(at[1]), button: button.max(0) as u32, modifiers }
}
pub fn pressed(host: &dyn ClientHost, e: MouseEvent) -> Flow {
    on(host, |t| t.click(host, &e))
}
pub fn released(host: &dyn ClientHost) -> Flow {
    on(host, |t| {
        t.release();
        None
    })
}
pub fn dragged(host: &dyn ClientHost, e: MouseEvent) -> Flow {
    on(host, |t| t.drag(host, &e))
}
pub fn scrolled(host: &dyn ClientHost, at: [f32; 2], amount: f64) -> Flow {
    on(host, |t| t.scroll(host, at[0] as i32, at[1] as i32, amount))
}
pub fn key(host: &dyn ClientHost, key: &str, modifiers: u32) -> Flow {
    on(host, |t| t.key(host, &KeyEvent { key, modifiers }))
}
/// `GuiBase.onFilesDrop`.
static DROPPED: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());
pub fn drop_file(path: &std::path::Path) {
    DROPPED.lock().unwrap_or_else(|e| e.into_inner()).push(path.into());
}
/// The files dropped since the last frame, all of one drop together.
pub fn take_dropped(host: &dyn ClientHost) {
    let files = std::mem::take(&mut *DROPPED.lock().unwrap_or_else(|e| e.into_inner()));
    if !files.is_empty() {
        let _ = on(host, |t| t.files(host, &files));
    }
}
pub fn typed(host: &dyn ClientHost, c: char) -> Flow {
    if host.mod_screen() == Some(ID) && stack().swallow {
        return Flow::Cancel;
    }
    on(host, |t| t.char(host, c))
}

/// `DataManager.getCreatePlacementOnLoad` and the like: a placement where the player stands.
pub fn place_here(ui: &kit::Ui, s: &crate::schematic::SchRef) {
    let Some(pos) = crate::select_ops::player_pos(ui.host) else { return };
    let (name, marked) = { let s = s.read().unwrap(); (s.meta.name.clone(), s.origin_000) };
    let pos = match crate::tweaks::get() {
        Some(t) if marked && (t.origin_000)() => {
            (t.origin_placed)(&name);
            [0; 3]
        }
        _ => pos,
    };
    let on = !ui.shift;
    let p = crate::placement::Placement::create(s, pos, &name, on, on);
    let a = &mut *crate::app::lock();
    let id = a.manager.add(p, &a.range, true);
    a.manager.select(Some(id));
}
/// `drawString` of a coordinate, unless hidden.
pub fn coordinates(p: crate::pos::P) -> String {
    if g::OBFUSCATE_COORDINATES.on() { "x: ???, y: ???, z: ???".into() } else { format!("x: {}, y: {}, z: {}", p[0], p[1], p[2]) }
}
