//! `KeyCallbacks` and `InputHandler`.
use crate::compat::{HostExt, TextExt};
use std::sync::atomic::Ordering::Relaxed;

use mod_api::ClientHost;

use crate::app::{self, App};
use crate::cfg::{self, Get};
use crate::gui::Gui;
use crate::input;
use crate::malilib::options::{Keys, Kind, Opt};
use crate::msg;
use crate::native_api::Native;
use crate::options::{generic as g, hotkeys as hk, info_overlays as io, *};
use crate::pos::{self, Corner};
use crate::select_ops::player_pos;
use crate::tool::{self, ToolMode};
use crate::trace::View;
use crate::{edit, ops, pick};

pub fn hotkey_options() -> impl Iterator<Item = &'static Opt> {
    generic::OPTIONS.into_iter().chain(hotkeys::OPTIONS).chain(info_overlays::OPTIONS).chain(visuals::OPTIONS).chain(printer_hotkeys().iter().copied()).filter(|o| o.has_hotkey())
}

/// Litematica Printer's, when it is there (`InputHandlerMixin`).
fn printer_hotkeys() -> &'static [&'static Opt] {
    if crate::printer::get().is_some() { &printer::HOTKEYS } else { &[] }
}

fn same(a: &Opt, b: &Opt) -> bool {
    std::ptr::eq(a, b) || (a.name == b.name && a.pretty == b.pretty)
}

/// `KeybindMulti.triggeredCount`: hotkeys that cancelled since all keys were up.
static TRIGGERED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A key or mouse button; true when its hotkey cancels the game's own action.
pub fn input(host: &mut dyn Native, name: String, down: bool) -> bool {
    let screen = input::SCREEN_BEFORE.load(Relaxed) || host.host().in_screen();
    let fired = {
        let c = cfg::lock();
        let mut keys = input::KEYS.lock().unwrap();
        let keys = keys.get_or_insert_with(Keys::default);
        let fired = keys.input(&c, hotkey_options(), name.clone(), down, screen);
        if keys.pressed.is_empty() {
            TRIGGERED.store(0, Relaxed);
        }
        fired
    };
    let mut cancel = false;
    for o in fired {
        let s = o.settings(&cfg::lock());
        if s.exclusive && TRIGGERED.load(Relaxed) != 0 {
            continue;
        }
        if fire(host, o) && s.cancel {
            TRIGGERED.fetch_add(1, Relaxed);
            cancel = true;
        }
    }
    // The input handlers run after a hotkey too; only the mouse ones look for a screen.
    if down && (!screen || !name.starts_with("MOUSE_")) && host.host().local_player().is_some() {
        cancel |= game_key(host, &name);
    }
    cancel
}

/// `KeybindMulti.hotkeyMatchesKeybind`: whether a hotkey is exactly the game's own key.
fn matches_game_key(host: &dyn ClientHost, o: &Opt, mapping: &str) -> bool {
    let keys = o.keys(&cfg::lock()).to_string();
    bound(host, mapping).is_some_and(|b| b == keys)
}
/// The MaLiLib name of the key a game mapping has.
pub fn bound(host: &dyn ClientHost, mapping: &str) -> Option<String> {
    let m = host.mapping(mapping).ok()??;
    let label = host.text_string(&m.label).unwrap_or_else(|_| m.label.plain());
    Some(match label.as_str() {
        "Left Button" => "MOUSE_LEFT".into(),
        "Right Button" => "MOUSE_RIGHT".into(),
        "Middle Button" => "MOUSE_MIDDLE".into(),
        l => crate::malilib::options::label_key(l),
    })
}

/// `InputHandler.onKeyInput` and `onMouseClick`.
fn game_key(host: &mut dyn Native, name: &str) -> bool {
    if bound(host.host(), "key.use").is_some_and(|b| b == name) {
        return use_key(host);
    }
    if bound(host.host(), "key.attack").is_some_and(|b| b == name) {
        return TRIGGERED.load(Relaxed) == 0 && attack_key(host);
    }
    if bound(host.host(), "key.screenshot").is_some_and(|b| b == name) {
        return crate::gui::preview_key(host);
    }
    false
}

fn attack_key(host: &mut dyn Native) -> bool {
    if app::lock().mode != ToolMode::Rebuild {
        return false;
    }
    if hk::SCHEMATIC_EDIT_BREAK_DIRECTION.held() {
        edit::break_direction(host)
    } else if hk::SCHEMATIC_EDIT_BREAK_ALL_EXCEPT.held() {
        edit::break_all_except(host)
    } else if hk::SCHEMATIC_EDIT_BREAK_ALL.held() {
        edit::break_all(host)
    } else {
        edit::break_one(host)
    }
}

fn use_key(host: &mut dyn Native) -> bool {
    if app::lock().mode == ToolMode::Rebuild {
        return if hk::SCHEMATIC_EDIT_REPLACE_DIRECTION.held() {
            edit::replace_direction(host)
        } else if hk::SCHEMATIC_EDIT_REPLACE_ALL.held() {
            edit::replace_all(host)
        } else if hk::SCHEMATIC_EDIT_REPLACE_BLOCK.held() {
            edit::replace_keeping_properties(host)
        } else if hk::SCHEMATIC_EDIT_BREAK_DIRECTION.held() {
            edit::place_direction(host)
        } else if hk::SCHEMATIC_EDIT_BREAK_ALL.held() {
            edit::fill_air(host)
        } else {
            edit::place_one(host)
        };
    }
    if g::PICK_BLOCK_ENABLED.on() && matches_game_key(host.host(), &hk::PICK_BLOCK_LAST, "key.use") {
        pick::pick_block(host, false);
    }
    g::PLACEMENT_RESTRICTION.on() && crate::easy::placement_restriction(host)
}

/// `KeyCallbackToggleBooleanConfigWithMessage`.
pub fn toggle(o: &'static Opt) -> bool {
    let on = !o.on();
    o.put_on(on);
    let (color, state) = if on { ("\u{a7}a", tr!("malilib.message.value.on")) } else { ("\u{a7}c", tr!("malilib.message.value.off")) };
    msg::bar(tr!("malilib.message.toggled", o.pretty, format!("{color}{state}\u{a7}r")));
    on
}

/// The hotkeys that switch another option.
fn toggled(o: &Opt) -> Option<&'static Opt> {
    use printer as p;
    let printers: [(&Opt, &'static Opt); 8] = [
        (&p::PRINTER_OFF_HOTKEY, &p::PRINTER_OFF),
        (&p::PRINTER_AUTO_PRINT_HOTKEY, &p::PRINTER_AUTO_PRINT),
        (&p::PRINTER_ALLOW_INVENTORY_OPERATIONS_HOTKEY, &p::PRINTER_ALLOW_INVENTORY_OPERATIONS),
        (&p::PRINTER_BREAK_BLOCKS_HOTKEY, &p::PRINTER_BREAK_BLOCKS),
        (&p::PRINTER_CLEAR_FLUIDS_HOTKEY, &p::PRINTER_CLEAR_FLUIDS),
        (&p::PRINTER_CLEAR_SNOW_LAYER_HOTKEY, &p::PRINTER_CLEAR_SNOW_LAYER),
        (&p::PRINTER_CLEAR_FLUIDS_USE_COBBLESTONE_HOTKEY, &p::PRINTER_CLEAR_FLUIDS_USE_COBBLESTONE),
        (&p::PRINTER_BEDROCK_BREAKING_HOTKEY, &p::PRINTER_BEDROCK_BREAKING),
    ];
    if let Some(t) = printers.iter().find(|t| same(t.0, o)) {
        return Some(t.1);
    }
    let t: [(&Opt, &'static Opt); 17] = [
        (&hk::PICK_BLOCK_TOGGLE, &g::PICK_BLOCK_ENABLED),
        (&hk::EASY_PLACE_FIRST, &g::EASY_PLACE_FIRST),
        (&hk::EASY_PLACE_TOGGLE, &g::EASY_PLACE_MODE),
        (&hk::TOGGLE_ALL_RENDERING, &visuals::ENABLE_RENDERING),
        (&hk::TOGGLE_AREA_SELECTION_RENDERING, &visuals::ENABLE_AREA_SELECTION_RENDERING),
        (&hk::TOGGLE_SCHEMATIC_RENDERING, &visuals::ENABLE_SCHEMATIC_RENDERING),
        (&hk::TOGGLE_INFO_OVERLAY_RENDERING, &io::BLOCK_INFO_OVERLAY_ENABLED),
        (&hk::TOGGLE_OVERLAY_RENDERING, &visuals::ENABLE_SCHEMATIC_OVERLAY),
        (&hk::TOGGLE_OVERLAY_OUTLINE_RENDERING, &visuals::SCHEMATIC_OVERLAY_ENABLE_OUTLINES),
        (&hk::TOGGLE_OVERLAY_SIDE_RENDERING, &visuals::SCHEMATIC_OVERLAY_ENABLE_SIDES),
        (&hk::TOGGLE_PLACEMENT_RESTRICTION, &g::PLACEMENT_RESTRICTION),
        (&hk::TOGGLE_PLACEMENT_BOXES_RENDERING, &visuals::ENABLE_PLACEMENT_BOXES_RENDERING),
        (&hk::TOGGLE_SCHEMATIC_BLOCK_RENDERING, &visuals::ENABLE_SCHEMATIC_BLOCKS),
        (&hk::TOGGLE_SIGN_TEXT_PASTE, &g::SIGN_TEXT_PASTE),
        (&hk::TOGGLE_TRANSLUCENT_RENDERING, &visuals::RENDER_BLOCKS_AS_TRANSLUCENT),
        (&hk::TOGGLE_VERIFIER_OVERLAY_RENDERING, &io::VERIFIER_OVERLAY_ENABLED),
        (&hk::TOOL_ENABLED_TOGGLE, &g::TOOL_ITEM_ENABLED),
    ];
    t.iter().find(|(k, _)| same(k, o)).map(|(_, v)| *v)
}

/// The options whose change redraws the schematics (`renderChangeCallback`, `RenderToggle`).
fn redraws(o: &Opt) -> bool {
    visuals::OPTIONS.iter().any(|v| same(v, o))
}

fn fire(host: &mut dyn Native, o: &'static Opt) -> bool {
    let target = if matches!(o.kind, Kind::Hotkey { .. }) { toggled(o) } else { Some(o) };
    if let Some(t) = target {
        let on = toggle(t);
        if same(t, &visuals::ENABLE_RENDERING) {
            app::lock().manager.on_main_rendering(on);
        }
        if redraws(t) {
            app::redraw_all();
        }
        return true;
    }
    message_key(host, o) || (host.host().local_player().is_some() && action_key(host, o))
}

/// `EntityUtils.hasToolItem`: the tool in a hand.
pub fn has_tool(host: &dyn ClientHost) -> bool {
    pick::has_tool_item(host)
}

/// `KeyCallbackHotkeys`.
fn action_key(host: &mut dyn Native, o: &'static Opt) -> bool {
    let is = |k: &Opt| same(o, k);
    let tool_on = visuals::ENABLE_RENDERING.on() && g::TOOL_ITEM_ENABLED.on();
    let has_tool = has_tool(host.host());
    let Some(view) = View::of(host.host()) else { return false };
    let mode = app::lock().mode;
    let (primary, secondary, element) = (is(&hk::TOOL_PLACE_CORNER_1), is(&hk::TOOL_PLACE_CORNER_2), is(&hk::TOOL_SELECT_ELEMENTS));
    if tool_on && element {
        if mode.uses_primary() && hk::TOOL_SELECT_MODIFIER_BLOCK_1.held() {
            pick::set_tool_block(host.host(), mode, true);
            return true;
        }
        if mode.uses_secondary() && hk::TOOL_SELECT_MODIFIER_BLOCK_2.held() {
            pick::set_tool_block(host.host(), mode, false);
            return true;
        }
    }
    if tool_on && has_tool && (primary || secondary) {
        if mode.uses_area() {
            let grab = hk::SELECTION_GRAB_MODIFIER.held();
            if grab && mode == ToolMode::Move {
                if let Some(p) = crate::trace::targeted(host.host(), &view, crate::select_ops::MAX_DISTANCE, false) {
                    ops::move_region_to(host, p);
                }
            } else if g::SELECTION_CORNERS_MODE.s().eq_ignore_ascii_case("corners") {
                let corner = if primary { Corner::One } else { Corner::Two };
                app::lock().set_selection_to_look(host.host(), &view, corner, grab);
            } else {
                app::lock().cuboid_click(host.host(), &view, secondary, grab);
            }
        } else {
            app::lock().set_placement_to_look(host.host(), &view);
        }
        return true;
    }
    if tool_on && has_tool && element {
        let mut a = app::lock();
        if mode.uses_area() {
            if hk::SELECTION_GRAB_MODIFIER.held() {
                if a.selections.grabbed.is_some() {
                    a.selections.grabbed = None;
                } else {
                    a.grab_element(host.host(), &view);
                }
            } else {
                a.change_selection(host.host(), &view);
            }
        } else {
            a.change_placement(host.host(), &view);
        }
        return true;
    }
    if is(&hk::EASY_PLACE_ACTIVATION) {
        return crate::easy::handle(host);
    }
    if let Some(gui) = screen_of(o) {
        return open(host, gui);
    }
    if is(&hk::RERENDER_SCHEMATIC) {
        app::redraw_all();
        msg::bar(tr!("litematica.message.schematic_rendering_refreshed"));
    } else if is(&hk::LAYER_NEXT) {
        app::lock().range.move_layer(1, view.at);
    } else if is(&hk::LAYER_PREVIOUS) {
        app::lock().range.move_layer(-1, view.at);
    } else if is(&hk::LAYER_SET_HERE) {
        app::lock().range.set_boundary_to(view.at);
    } else if is(&hk::LAYER_MODE_NEXT) || is(&hk::LAYER_MODE_PREVIOUS) {
        let mut a = app::lock();
        let m = a.range.mode.cycle(is(&hk::LAYER_MODE_NEXT));
        a.range.set_mode(m);
    } else if is(&hk::PICK_BLOCK_FIRST) {
        return pick::should_pick(host.host()) && pick::pick_block(host, true);
    } else if is(&hk::PICK_BLOCK_LAST) {
        if pick::should_pick(host.host()) && !matches_game_key(host.host(), o, "key.use") {
            pick::pick_block(host, false);
        }
        return false;
    } else if is(&hk::SAVE_AREA_AS_SCHEMATIC_TO_FILE) {
        return ops::save_schematic(host, false);
    } else if is(&hk::SAVE_AREA_AS_IN_MEMORY_SCHEMATIC) {
        return ops::save_schematic(host, true);
    } else if is(&hk::SCHEMATIC_VERSION_CYCLE_NEXT) {
        crate::projects::cycle_version(host, 1);
    } else if is(&hk::SCHEMATIC_VERSION_CYCLE_PREVIOUS) {
        crate::projects::cycle_version(host, -1);
    } else if is(&hk::CLONE_SELECTION) {
        ops::clone_selection(host);
    } else if is(&hk::EXECUTE_OPERATION) && ((has_tool && tool_on) || !g::EXECUTE_REQUIRE_TOOL.on()) {
        return execute(host, mode);
    } else if is(&hk::SCHEMATIC_VCS_DELETE_BY_PLACEMENT) {
        if !crate::projects::is_open() {
            return false;
        }
        crate::projects::delete_by_placement(host);
    } else if is(&hk::NUDGE_SELECTION_NEGATIVE) || is(&hk::NUDGE_SELECTION_POSITIVE) {
        nudge(&mut app::lock(), &view, if is(&hk::NUDGE_SELECTION_POSITIVE) { 1 } else { -1 });
    } else if is(&hk::SELECTION_GROW_HOTKEY) || is(&hk::SELECTION_SHRINK_HOTKEY) {
        if !mode.uses_area() {
            return false;
        }
        app::lock().fit_selection(host.host(), is(&hk::SELECTION_GROW_HOTKEY));
    } else if is(&hk::UNLOAD_CURRENT_SCHEMATIC) {
        ops::unload_selected(host);
    } else {
        return false;
    }
    true
}

fn execute(host: &mut dyn Native, mode: ToolMode) -> bool {
    if crate::projects::is_open() {
        crate::projects::paste_current(host);
        return true;
    }
    match mode {
        ToolMode::PasteSchematic => ops::paste_current(host),
        ToolMode::Fill => match mode.primary() {
            Some(s) => ops::fill(host, s, None),
            None => return false,
        },
        ToolMode::ReplaceBlock => match (mode.primary(), mode.secondary()) {
            (Some(a), Some(b)) => ops::fill(host, a, Some(b)),
            _ => return false,
        },
        ToolMode::Delete => ops::delete(host, true),
        _ => return false,
    }
    true
}

/// The screens the `openGui*` hotkeys open.
fn screen_of(o: &Opt) -> Option<Gui> {
    let is = |k: &Opt| same(o, k);
    Some(if is(&hk::OPEN_GUI_MAIN_MENU) {
        Gui::MainMenu
    } else if is(&hk::OPEN_GUI_LOADED_SCHEMATICS) {
        Gui::LoadedSchematics
    } else if is(&hk::OPEN_GUI_SELECTION_MANAGER) {
        Gui::AreaManager
    } else if is(&hk::OPEN_GUI_SCHEMATIC_PLACEMENTS) {
        Gui::Placements
    } else if is(&hk::OPEN_GUI_SCHEMATIC_PROJECTS) {
        Gui::Projects
    } else if is(&hk::OPEN_GUI_SETTINGS) {
        Gui::Configs
    } else if is(&hk::OPEN_GUI_PLACEMENT_SETTINGS) {
        Gui::CurrentPlacement
    } else if is(&hk::OPEN_GUI_SCHEMATIC_VERIFIER) {
        Gui::CurrentVerifier
    } else if is(&hk::OPEN_GUI_MATERIAL_LIST) {
        Gui::CurrentMaterials
    } else if is(&hk::OPEN_GUI_AREA_SETTINGS) {
        Gui::AreaEditor
    } else {
        return None;
    })
}
fn open(host: &mut dyn Native, gui: Gui) -> bool {
    crate::gui::request(host, gui);
    true
}

/// `KeyCallbackToggleMessage`.
fn message_key(host: &mut dyn Native, o: &'static Opt) -> bool {
    let is = |k: &Opt| same(o, k);
    let mode = app::lock().mode;
    if is(&hk::ADD_SELECTION_BOX) {
        return mode.uses_area() && app::lock().create_sub_region(host.host(), true);
    } else if is(&hk::DELETE_SELECTION_BOX) {
        let mut a = app::lock();
        if let Some(area) = a.selections.area_mut().filter(|_| mode.uses_area()) {
            if area.origin_selected {
                area.set_origin(None);
                area.origin_selected = false;
                msg::bar(tr!("litematica.message.removed_area_origin"));
            } else if let Some(name) = area.current.clone()
                && area.remove_selected_box()
            {
                msg::bar(tr!("litematica.message.removed_selection_box", name));
                return true;
            }
        }
        return false;
    } else if is(&hk::MOVE_ENTIRE_SELECTION) {
        let Some(p) = player_pos(host.host()) else { return false };
        if !mode.uses_area() {
            app::lock().manager.move_current_to(p);
            return true;
        }
        if app::lock().selections.area().is_none() {
            return false;
        }
        if mode == ToolMode::Move {
            ops::move_region_to(host, p);
        } else if let Some(area) = app::lock().selections.area_mut() {
            area.move_entire(p, true);
        }
        return true;
    } else if is(&hk::SCHEMATIC_PLACEMENT_ROTATION) || is(&hk::SCHEMATIC_PLACEMENT_MIRROR) {
        let mut a = app::lock();
        let Some((id, locked, r, m)) = a.manager.current().map(|p| (p.id, p.locked, p.rotation, p.mirror)) else { return false };
        if locked {
            msg::gui_or_bar(msg::Kind::Error, tr!("litematica.message.placement.cant_modify_is_locked"));
        } else if is(&hk::SCHEMATIC_PLACEMENT_ROTATION) {
            let r = r.cycle(false);
            a.manager.set_rotation(id, r);
            msg::bar(tr!("litematica.message.placement.rotation_set_to", pos::rotation_short(r)));
        } else {
            let m = m.cycle(false);
            a.manager.set_mirror(id, m);
            msg::bar(tr!("litematica.message.placement.mirror_set_to", pos::mirror_name(m)));
        }
        return true;
    } else if is(&hk::SELECTION_MODE_CYCLE) {
        if mode == ToolMode::Delete {
            tool::set_delete_placement(!tool::delete_placement());
        } else {
            let o = match mode {
                ToolMode::PasteSchematic => &g::PASTE_REPLACE_BEHAVIOR,
                _ if mode.uses_area() => &g::SELECTION_CORNERS_MODE,
                _ => return true,
            };
            let mut c = cfg::lock();
            o.cycle(&mut c, false);
            c.save_if_dirty();
        }
        return true;
    } else if is(&hk::SET_AREA_ORIGIN) {
        let (Some(p), true) = (player_pos(host.host()), mode.uses_area()) else { return false };
        let mut a = app::lock();
        let Some(area) = a.selections.area_mut() else { return false };
        area.set_origin(Some(p));
        msg::bar(tr!("litematica.message.set_area_origin", pos::text(p)));
        return true;
    } else if is(&hk::SET_SELECTION_BOX_POSITION_1) || is(&hk::SET_SELECTION_BOX_POSITION_2) {
        let (Some(p), true) = (player_pos(host.host()), mode.uses_area()) else { return false };
        let mut a = app::lock();
        let Some(area) = a.selections.area_mut().filter(|a| a.selected_box().is_some()) else { return false };
        let corner = if is(&hk::SET_SELECTION_BOX_POSITION_1) { Corner::One } else { Corner::Two };
        area.set_corner_pos(corner, p);
        msg::chat(tr!("litematica.message.set_selection_box_point", corner as i32, pos::text(p)));
        return true;
    } else if is(&hk::SCHEMATIC_EDIT_REPLACE_SELECTION) {
        let done = edit::replace_selection(host);
        if let Some(at) = app::lock().selections.area().filter(|_| done).map(|a| a.effective_origin()) {
            msg::in_game(msg::Kind::Success, 5000, tr!("litematica.message.schematic_edit_replace_selection", pos::text(at)));
        }
        return done;
    }
    false
}

/// `InputHandler.nudgeSelection`.
fn nudge(a: &mut App, view: &View, amount: i32) -> bool {
    let d = view.looking();
    if a.mode.uses_area() {
        let Some(area) = a.selections.area_mut().filter(|a| a.selected_box().is_some() || a.origin_selected) else { return false };
        area.move_element(d, amount);
    } else {
        a.manager.nudge(d, amount);
    }
    true
}

/// `InputHandler.handleMouseScroll`; true cancels the game's own.
pub fn scroll(host: &mut dyn Native, wheel: f64) -> bool {
    if host.host().in_screen() || !(visuals::ENABLE_RENDERING.on() && g::TOOL_ITEM_ENABLED.on()) || !has_tool(host.host()) {
        return false;
    }
    let amount = if wheel > 0.0 { 1 } else { -1 };
    let Some(view) = View::of(host.host()) else { return false };
    let mode = app::lock().mode;
    if hk::SELECTION_GRAB_MODIFIER.held() && mode.uses_area() {
        let mut a = app::lock();
        if let Some(gr) = &mut a.selections.grabbed {
            gr.distance += f64::from(amount);
            a.move_grabbed(&view);
            return true;
        }
        if let Some(area) = a.selections.area_mut().filter(|a| a.origin_selected) {
            let to = pos::step(area.effective_origin(), view.looking(), amount);
            area.move_entire(to, false);
            return true;
        }
        if mode == ToolMode::Move {
            drop(a);
            ops::move_region_looking(host, &view, amount);
            return true;
        }
    }
    if hk::SELECTION_GROW_MODIFIER.held() {
        let mut a = app::lock();
        if !mode.uses_area() {
            return true;
        }
        let Some(area) = a.selections.area_mut() else {
            msg::error(tr!("litematica.message.error.no_area_selected"));
            return true;
        };
        let Some(b) = area.selected_box().map(|b| b.grown(amount)) else {
            msg::error(tr!("litematica.error.area_selection.grow.no_sub_region_selected"));
            return true;
        };
        for (c, p) in [(Corner::One, b.pos1), (Corner::Two, b.pos2)] {
            if let Some(p) = p {
                area.set_corner_pos(c, p);
            }
        }
        return true;
    }
    if hk::SELECTION_NUDGE_MODIFIER.held() {
        return nudge(&mut app::lock(), &view, amount);
    }
    if hk::OPERATION_MODE_CHANGE_MODIFIER.held() {
        let forward = (amount < 0) != g::REVERSE_OP_MODE_DIRECTION.on();
        app::lock().mode = mode.cycle(pick::creative(host.host()), forward);
        return true;
    }
    if hk::SCHEMATIC_VERSION_CYCLE_MODIFIER.held() {
        crate::projects::cycle_version(host, -amount);
        return true;
    }
    false
}

/// Horizon turns the view while an arrow key is held; Minecraft does not. Whether a hotkey is on one
/// (`layerNext` is UP), so that they are left to the hotkeys.
pub fn arrows_taken() -> bool {
    let c = cfg::lock();
    hotkey_options().any(|o| o.keys(&c).split(',').any(|k| matches!(k.trim(), "UP" | "DOWN" | "LEFT" | "RIGHT")))
}
