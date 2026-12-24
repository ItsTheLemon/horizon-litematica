//! What `ToolUtils`, `SchematicUtils` and `SchematicPlacementManager` do to the world with an area or a placement.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::app;
use crate::cfg::Get;
use crate::gui::{self, Gui};
use crate::msg::{self, Kind};
use crate::native_api::Native;
use crate::options::generic as g;
use crate::pick::creative;
use crate::placement::Placement;
use crate::pos::{self, LayerRange, P, SelBox};
use crate::schematic::Schematic;
use crate::schematic::world_ops::SaveInfo;
use crate::select::Area;
use crate::st::St;
use crate::tasks::{self, Kind as TaskKind, Listener, Task};
use crate::tool::ToolMode;
use crate::trace::View;

pub const EVERYTHING: SaveInfo = SaveInfo { visible_only: false, support_blocks: false, ignore_entities: false, from_schematic_world: false };

fn no_area() {
    msg::show(Kind::Error, tr!("litematica.message.error.no_area_selected"));
}
fn creative_only() {
    msg::show(Kind::Error, tr!("litematica.error.generic.creative_mode_only"));
}
fn scheduled() {
    msg::show(Kind::Info, tr!("litematica.message.scheduled_task_added"));
}
fn selected_area() -> Option<Area> {
    app::lock().selections.area().cloned()
}
fn all_boxes(a: &Area) -> Vec<SelBox> {
    a.boxes.values().cloned().collect()
}
pub fn player_name(n: &dyn Native) -> String {
    n.name()
}

pub fn save_schematic(h: &mut dyn Native, in_memory: bool) -> bool {
    let Some(area) = selected_area() else { return false };
    crate::tweaks::sync_selection(h, &area);
    let name = area.name;
    let screen = if crate::projects::is_open() {
        Gui::ProjectVersion
    } else if in_memory {
        Gui::InMemoryName(name)
    } else {
        Gui::SaveSchematic
    };
    gui::request(h, screen);
    true
}

/// The selected box alone, or all of them.
fn target_boxes(a: &Area) -> Vec<SelBox> {
    a.selected_box().map_or_else(|| all_boxes(a), |b| vec![b.clone()])
}
pub fn fill(h: &mut dyn Native, state: St, replace: Option<St>) {
    if !creative(h.host()) {
        return creative_only();
    }
    let Some(area) = selected_area() else { return no_area() };
    if area.boxes.is_empty() {
        return msg::show(Kind::Error, tr!("litematica.message.error.empty_area_selection"));
    }
    if crate::servux::present() {
        return crate::servux::area_task(&target_boxes(&area), Some((state, replace)), false, None);
    }
    Task::fill(&target_boxes(&area), state, replace, false).start(g::COMMAND_TASK_INTERVAL.i());
    scheduled();
}
pub fn delete(h: &mut dyn Native, entities: bool) {
    let area = if app::lock().mode == ToolMode::Delete && crate::tool::delete_placement() {
        app::lock().manager.current().map(Area::from_placement)
    } else {
        selected_area()
    };
    delete_area(h, area, entities, None);
}
pub fn delete_area(h: &mut dyn Native, area: Option<Area>, entities: bool, then: Option<Listener>) {
    if !creative(h.host()) {
        return creative_only();
    }
    let Some(area) = area else { return no_area() };
    if area.boxes.is_empty() {
        return msg::show(Kind::Error, tr!("litematica.message.error.empty_area_selection"));
    }
    if crate::servux::present() {
        return crate::servux::area_task(&target_boxes(&area), None, entities, then);
    }
    let mut t = Task::delete(&target_boxes(&area), entities);
    if let Some(l) = then {
        t = t.then(l);
    }
    t.start(g::COMMAND_TASK_INTERVAL.i());
    scheduled();
}
/// `deleteBlocksByPlacement`.
pub fn delete_by_placement() {
    if app::lock().mode != ToolMode::Delete || !crate::tool::delete_placement() {
        return;
    }
    let current = app::lock().manager.current().cloned();
    match current {
        Some(p) => delete_blocks(p, None),
        None => {
            msg::show(Kind::Error, tr!("litematica.message.error.no_placement_selected"));
            msg::show(Kind::Info, "Select a placement either by looking at one in the world, holding the tool item and using the §etoolSelectElements§r hotkey (middle click by default), or alternatively by clicking on a placement in the Schematic Placements menu, so that it has the white outline indicating it's selected. The selected placement's name will also appear on the Tool HUD.".into());
        }
    }
}
pub fn delete_blocks(p: Placement, then: Option<Listener>) {
    let range = app::lock().range.clone();
    let mut t = Task::delete_blocks(vec![p], &g::SCHEMATIC_VCS_DELETE_MODE.s(), range);
    if let Some(l) = then {
        t = t.then(l);
    }
    t.start(g::COMMAND_TASK_INTERVAL.i());
    scheduled();
}

pub fn paste_current(h: &mut dyn Native) {
    let p = app::lock().manager.current().cloned();
    paste(h, p, true, true);
}
/// `pastePlacementToWorld`.
pub fn paste(h: &mut dyn Native, placement: Option<Placement>, changed_only: bool, print: bool) {
    if !creative(h.host()) {
        return creative_only();
    }
    let Some(p) = placement else {
        return msg::show(Kind::Error, tr!("litematica.message.error.no_placement_selected"));
    };
    if !p.enabled {
        return msg::show(Kind::Error, tr!("litematica.message.error.placement_paste_rendering_disabled"));
    }
    if g::PASTE_TO_MCFUNCTION.on() {
        return gui::request(h, Gui::ConfirmPasteFile(Box::new(p), changed_only));
    }
    let range = app::lock().range.clone();
    if !tasks::integrated() || g::PASTE_USING_COMMANDS_IN_SP.on() {
        if crate::servux::present() && g::PASTE_USING_SERVUX.on() {
            msg::gui_or_bar(Kind::Info, tr!("litematica.message.paste_with_servux"));
            return crate::servux::paste(&p, &range);
        }
        Task::paste_commands(vec![p], range, changed_only, false).start(g::COMMAND_TASK_INTERVAL.i());
    } else {
        Task::paste(vec![p], range).start(g::COMMAND_TASK_INTERVAL.i());
    }
    if print {
        msg::gui_or_bar(Kind::Info, tr!("litematica.message.scheduled_task_added"));
    }
}
/// `PasteToCommandsListener`.
pub fn paste_to_file(p: Placement, changed_only: bool) {
    let range = app::lock().range.clone();
    Task::paste_commands(vec![p], range, changed_only, true).start(1);
}

pub fn clone_selection(h: &mut dyn Native) {
    if let Some(area) = selected_area() {
        crate::tweaks::sync_selection(h, &area);
    }
    let Some(area) = selected_area().filter(|a| !a.boxes.is_empty()) else { return no_area() };
    let Some(schematic) = Schematic::from_area(&area, &player_name(h)) else { return };
    let host = h.host();
    let origin = if g::CLONE_AT_ORIGINAL_POS.on() {
        area.effective_origin()
    } else {
        let view = View::of(host);
        let looked = view.and_then(|v| crate::trace::targeted(host, &v, crate::pick::block_range(host), false));
        match looked.or_else(|| host.camera_entity()?.position(host).map(|p| p.map(|v| v.floor() as i32))) {
            Some(p) => p,
            None => return,
        }
    };
    let name = schematic.meta.name.clone();
    Task::save(schematic, all_boxes(&area), EVERYTHING, None, false)
        .quiet()
        .then(Box::new(move |h, o| {
            let Some(s) = o.schematic else { return };
            let creative = creative(h.host());
            let a = &mut *app::lock();
            let id = a.manager.add(Placement::create(&s, origin, &name, true, true), &a.range, false);
            a.manager.select(Some(id));
            if creative {
                a.mode = ToolMode::PasteSchematic;
            }
        }))
        .start(10);
}

static MOVED: Mutex<Option<Instant>> = Mutex::new(None);
fn moved_now() {
    *MOVED.lock().unwrap() = Some(Instant::now());
}
pub fn move_region_looking(h: &mut dyn Native, view: &View, amount: i32) {
    let Some(from) = selected_area().filter(|a| !a.boxes.is_empty()).map(|a| a.effective_origin()) else { return };
    move_region_to(h, pos::step(from, view.looking(), amount));
}
/// `moveCurrentlySelectedWorldRegionTo`: saved, deleted, pasted at the new place, and the selection follows.
pub fn move_region_to(h: &mut dyn Native, to: P) {
    if !creative(h.host()) {
        return creative_only();
    }
    let recent = MOVED.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(400));
    if recent || tasks::has(&[TaskKind::Save, TaskKind::Delete, TaskKind::PasteCommand, TaskKind::Paste]) {
        return msg::show(Kind::Error, tr!("litematica.message.error.move.pending_tasks"));
    }
    let Some(area) = selected_area().filter(|a| !a.boxes.is_empty()) else { return no_area() };
    let Some(schematic) = Schematic::from_area(&area, "") else { return };
    let boxes = all_boxes(&area);
    moved_now();
    let save = Task::save(schematic, boxes.clone(), EVERYTHING, None, false).quiet();
    save.then(Box::new(move |_, o| {
        let Some(s) = o.schematic else { return };
        let placement = Placement::create(&s, to, "-", true, true);
        {
            let a = &mut *app::lock();
            a.manager.add(placement.clone(), &a.range, false);
        }
        moved_now();
        let delete = Task::delete(&boxes, true).quiet();
        delete
            .then(Box::new(move |_, o| {
                if !o.finished {
                    return;
                }
                let range = LayerRange::default();
                let paste = if tasks::integrated() { Task::paste(vec![placement], range) } else { Task::paste_commands(vec![placement], range, false, false) };
                moved_now();
                paste
                    .quiet()
                    .then(Box::new(move |_, o| {
                        if !o.finished {
                            return;
                        }
                        let mut a = app::lock();
                        a.manager.remove_schematic(&s);
                        if let Some(area) = a.selections.area_mut() {
                            area.move_entire(to, false);
                        }
                        moved_now();
                    }))
                    .start(1);
            }))
            .start(1);
    }))
    .start(1);
}

pub fn unload_selected(_h: &mut dyn Native) {
    let mut a = app::lock();
    match a.manager.current().map(|p| p.schematic.clone()) {
        Some(s) => _ = a.manager.remove_schematic(&s),
        None => msg::show(Kind::Error, tr!("litematica.message.error.no_placement_selected")),
    }
}
