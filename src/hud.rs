//! `render/infohud` and the parts of `RenderHandler`, `OverlayRenderer` and MaLiLib's messages drawn
//! over the game.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use mod_api::client::hud_layout::{Blend, PoseOp};
use mod_api::{ClientHost, DrawContext, EquipmentSlot, GuiDraw, ItemStack, Text};

use crate::app::{self, App};
use crate::boxes::coordinates;
use crate::cfg::Get;
use crate::inv;
use crate::malilib::options::{Kind as OptKind, Opt};
use crate::malilib::render::{TextBlock, render_text_shifted};
use crate::materials::{self, List};
use crate::options::{colors as col, generic as g, hotkeys as hk, info_overlays as io, visuals as v};
use crate::pick;
use crate::pos::{self, P};
use crate::select::Mode;
use crate::st::St;
use crate::tool::{ToolMode, delete_placement};
use crate::trace::{self, Target, View};

const G: &str = "\u{a7}a";
const R: &str = "\u{a7}r";
const GOLD: &str = "\u{a7}6";
const RED: &str = "\u{a7}c";
const WHITE: u32 = 0xffff_ffff;

/// `InfoHud`: the tasks and the verifiers are asked for their lines, the material list is held here.
struct Hud {
    enabled: bool,
    materials: Option<(List, Option<Instant>, Vec<materials::Entry>)>,
    /// `blockInfoLines`, updated every 50 ms.
    lines: Vec<String>,
    lines_at: Option<Instant>,
}
static HUD: Mutex<Hud> = Mutex::new(Hud { enabled: true, materials: None, lines: Vec::new(), lines_at: None });
fn hud() -> std::sync::MutexGuard<'static, Hud> {
    HUD.lock().unwrap_or_else(|e| e.into_inner())
}

/// `InfoHud.reset`.
pub fn clear() {
    let mut h = hud();
    h.materials = None;
    h.lines.clear();
    inv::clear();
    crate::servux::clear_lines();
}
pub fn enabled() -> bool {
    hud().enabled
}
pub fn set_enabled(on: bool) {
    hud().enabled = on;
}
pub fn toggle_enabled() -> bool {
    let mut h = hud();
    h.enabled = !h.enabled;
    h.enabled
}
/// Whether this list's HUD is on (`getShouldRenderCustom`).
pub fn shows(l: &List) -> bool {
    hud().materials.as_ref().is_some_and(|m| std::sync::Arc::ptr_eq(&m.0, l))
}
/// The material list screen's HUD button.
pub fn toggle_materials(l: &List) {
    let on = shows(l);
    let mut h = hud();
    if on {
        h.materials = None;
        drop(h);
        if crate::tasks::shown().is_empty() && !app::lock().verifiers.values().any(|v| v.hud_on()) {
            hud().enabled = false;
        }
    } else {
        h.materials = Some((l.clone(), None, vec![]));
        h.enabled = true;
    }
}
/// `DataManager.setMaterialList` takes the old one's HUD away.
pub fn drop_materials() {
    hud().materials = None;
}

/// `getOptionListValue().getDisplayName()`.
pub fn choice(o: &Opt) -> String {
    let s = o.s();
    match &o.kind {
        OptKind::Options { values, .. } => values.iter().find(|x| x.0 == s).map_or(s, |x| x.1.to_string()),
        _ => s,
    }
}
fn width(host: &dyn ClientHost, s: &str) -> i32 {
    if s.is_empty() { 0 } else { host.text_width(&Text::literal(s)).unwrap_or(0) }
}
fn text(s: &str, x: i32, y: i32, color: u32) -> GuiDraw {
    GuiDraw::Text { text: Text::literal(s), x, y, color, shadow: false }
}
fn fill(x: i32, y: i32, w: i32, h: i32, color: u32) -> GuiDraw {
    GuiDraw::Fill { x0: x, y0: y, x1: x + w, y1: y + h, color }
}
/// `drawOutline`.
pub fn outline(d: &mut Vec<GuiDraw>, x: i32, y: i32, w: i32, h: i32, b: i32, color: u32) {
    d.push(fill(x, y, b, h, color));
    d.push(fill(x + w - b, y, b, h, color));
    d.push(fill(x + b, y, w - 2 * b, b, color));
    d.push(fill(x + b, y + h - b, w - 2 * b, b, color));
}
/// `drawOutlinedBox`.
pub fn outlined_box(d: &mut Vec<GuiDraw>, x: i32, y: i32, w: i32, h: i32, bg: u32, border: u32) {
    d.push(fill(x, y, w, h, bg));
    outline(d, x - 1, y - 1, w + 2, h + 2, 1, border);
}

/// `getHudOffsetForPotions`.
fn potion_shift(host: &dyn ClientHost, alignment: &str, scale: f64) -> i32 {
    if alignment != "top_right" || scale == 0.0 {
        return 0;
    }
    let Some(me) = host.local_player().and_then(|p| host.living(p.entity())) else { return 0 };
    let turtle = me.equipment(host, EquipmentSlot::Head).is_some_and(|s| s.item().id(host).to_string() == "minecraft:turtle_helmet");
    let effects = me.effects(host).unwrap_or_default();
    let mut y = [0, 0];
    for e in effects.iter().filter(|e| e.visible && e.show_icon) {
        if e.id.category(host) == Some(mod_api::EffectCategory::Beneficial) {
            y[0] = 26;
        } else {
            y[1] = 52;
            break;
        }
    }
    if turtle && y[0] == 0 {
        y[0] = 26;
    }
    (f64::from(y[0].max(y[1])) / scale) as i32
}
/// `getHudPosY`.
fn hud_y(alignment: &str, height: i32, y: i32, y_off: i32, content: i32, scale: f64) -> i32 {
    let h = f64::from(height) / scale;
    if alignment.starts_with("bottom") {
        (h - f64::from(content) - f64::from(y_off)) as i32
    } else if alignment.starts_with("center") {
        (h / 2.0 - f64::from(content) / 2.0 + f64::from(y_off)) as i32
    } else {
        y
    }
}

struct Look<'a> {
    alignment: &'a str,
    scale: f64,
    x: i32,
    y: i32,
    bg: u32,
    shadow: bool,
}
/// `RenderUtils.renderText`.
fn block(host: &dyn ClientHost, out: &mut dyn DrawContext, l: &Look, lines: &[String]) -> i32 {
    let [w, h] = out.size().map(|v| v as i32);
    let b = TextBlock { x_off: l.x, y_off: l.y, scale: l.scale, text_color: WHITE, bg_color: l.bg, alignment: l.alignment, background: true, shadow: l.shadow };
    let shift = potion_shift(host, l.alignment, l.scale);
    let lines = lines.iter().map(|s| (Text::literal(s.clone()), width(host, s))).collect();
    let mut d = vec![];
    let height = render_text_shifted(&b, w, h, shift, lines, &mut d);
    let _ = out.gui_paint(&d);
    height
}

/// `RenderHandler.onRenderGameOverlayPost` and MaLiLib's in-game messages.
pub fn draw(host: &dyn ClientHost, out: &mut dyn DrawContext, gui_hidden: bool) {
    if host.local_player().is_none() {
        return;
    }
    let screen = host.current_screen().is_some();
    if v::ENABLE_RENDERING.on() {
        info_hud(host, out, screen);
        if !screen {
            if !gui_hidden {
                tool_hud(host, out);
                hover_info(host, out);
            }
            if crate::gui::preview_pending() {
                let [w, h] = out.size().map(|v| v as i32);
                let side = w.min(h);
                let mut d = vec![];
                outline(&mut d, (w - side) / 2, (h - side) / 2, side, side, 2, WHITE);
                let _ = out.gui_paint(&d);
            }
        }
    }
    messages(host, out);
}

/// `InfoHud.renderHud`.
fn info_hud(host: &dyn ClientHost, out: &mut dyn DrawContext, screen: bool) {
    if !enabled() {
        return;
    }
    let max = io::INFO_HUD_MAX_LINES.i().max(0) as usize;
    let mut lines: Vec<String> = vec![];
    if !screen {
        lines.extend(crate::tasks::shown().into_iter().flat_map(|s| s.lines));
        lines.extend(crate::servux::lines());
        let a = app::lock();
        for v in a.verifiers.values().filter(|v| v.hud_on()) {
            lines.extend(v.hud.iter().cloned());
        }
    }
    lines.truncate(max);
    let alignment = io::INFO_HUD_ALIGNMENT.s();
    let scale = io::INFO_HUD_SCALE.d().max(0.05);
    let (x, mut y) = (io::INFO_HUD_OFFSET_X.i(), io::INFO_HUD_OFFSET_Y.i());
    if !lines.is_empty() {
        let h = block(host, out, &Look { alignment: &alignment, scale, x, y, bg: 0x8000_0000, shadow: true }, &lines);
        y += (f64::from(h) * scale).ceil() as i32;
    }
    if !screen || g::RENDER_MATERIALS_IN_GUI.on() {
        material_hud(host, out, &alignment, x, y);
    }
}

/// `MaterialListHudRenderer.render`.
fn material_hud(host: &dyn ClientHost, out: &mut dyn DrawContext, alignment: &str, x_off: i32, y_off: i32) {
    let Some((list, at, mut entries)) = hud().materials.clone() else { return };
    if at.is_none_or(|t| t.elapsed() > Duration::from_millis(2000)) {
        let mut l = materials::open(&list);
        l.update_available(host);
        entries = l.missing_only(host, true);
        drop(l);
        if let Some(m) = hud().materials.as_mut() {
            m.1 = Some(Instant::now());
            m.2 = entries.clone();
        }
    }
    let scale = io::MATERIAL_LIST_HUD_SCALE.d();
    if entries.is_empty() || scale == 0.0 {
        return;
    }
    entries.truncate(io::MATERIAL_LIST_HUD_MAX_LINES.i().max(0) as usize);
    let l = materials::open(&list);
    let rows: Vec<(ItemStack, String, String)> = entries
        .iter()
        .map(|e| (e.stack.clone(), host.hover_name(&e.stack), materials::count_text(l.needed(e) - e.available, pick::max_stack(host, &e.stack))))
        .collect();
    drop(l);
    let names = rows.iter().map(|r| width(host, &r.1)).max().unwrap_or(0);
    let counts = rows.iter().map(|r| width(host, &format!("{RED}{}{R}", r.2))).max().unwrap_or(0);
    let line = names + counts + 30;
    let content = rows.len() as i32 * 16 + 2 + 10;
    let [w, h] = out.size().map(|v| v as i32);
    let x = if alignment.ends_with("right") {
        (f64::from(w) / scale - f64::from(line) - f64::from(x_off) - 2.0) as i32
    } else if alignment.ends_with("center") {
        (f64::from(w) / scale / 2.0 - f64::from(line / 2) - f64::from(x_off)) as i32
    } else {
        x_off + 2
    };
    let scaled_off = if scale == 1.0 { y_off } else { (f64::from(y_off) / scale) as i32 };
    let y = hud_y(alignment, h, y_off + 2, scaled_off, content, scale) + potion_shift(host, alignment, scale);
    let mut d = vec![];
    if scale != 1.0 {
        d.push(GuiDraw::Push(vec![PoseOp::Scale(scale as f32, scale as f32)]));
    }
    d.push(fill(x - 2, y - 2, line + 4, content + 2, 0xa000_0000));
    let title = format!("\u{a7}l{}{R}", tr!("litematica.gui.button.material_list"));
    d.push(text(&title, x + 2, y + 2, WHITE));
    let color = col::MATERIAL_LIST_HUD_ITEM_COUNTS.argb();
    for (i, (_, name, count)) in rows.iter().enumerate() {
        let y = y + 16 + 16 * i as i32;
        d.push(text(name, x + 18, y, WHITE));
        d.push(text(count, x + line - width(host, count) - 2, y, color));
    }
    if scale != 1.0 {
        d.push(GuiDraw::Pop);
    }
    let _ = out.gui_paint(&d);
    for (i, (stack, ..)) in rows.iter().enumerate() {
        let at = [f64::from(x) * scale, f64::from(y + 12 + 16 * i as i32) * scale];
        out.item_stack(stack, at.map(|v| v as f32), (16.0 * scale) as f32);
    }
}

/// `Block.getName().getString()`.
fn block_name(host: &dyn ClientHost, s: St) -> String {
    let t = Text::translate(s.description_id(), vec![]);
    host.text_string(&t).unwrap_or_else(|_| s.name().into())
}
/// `ToolHud.getBlockString`.
pub fn block_string(host: &dyn ClientHost, s: St) -> String {
    let mut t = format!("{G}{}{R}", block_name(host, s));
    if let Some(f) = crate::easy::facing(s) {
        t += &format!(" - {}", tr!("litematica.tool_hud.facing", format!("{GOLD}{}{R}", f.name())));
    }
    t
}
fn yes_no(on: bool) -> String {
    if on { format!("{G}{}{R}", tr!("litematica.label.yes")) } else { format!("{RED}{}{R}", tr!("litematica.label.no")) }
}

/// `ToolHud`.
fn tool_hud(host: &dyn ClientHost, out: &mut dyn DrawContext) {
    let has_tool = g::TOOL_ITEM_ENABLED.on() && pick::has_tool_item(host);
    let a = app::lock();
    let mut lines = tool_lines(host, &a, has_tool);
    if crate::status::shown() {
        let max = io::INFO_HUD_MAX_LINES.i().max(0) as usize;
        for l in crate::status::lines(&a.range, crate::projects::is_open()) {
            if lines.len() < max {
                lines.push(l);
            }
        }
    }
    drop(a);
    if !lines.is_empty() {
        let alignment = io::TOOL_HUD_ALIGNMENT.s();
        let look = Look {
            alignment: &alignment,
            scale: io::TOOL_HUD_SCALE.d().max(0.05),
            x: io::TOOL_HUD_OFFSET_X.i(),
            y: io::TOOL_HUD_OFFSET_Y.i(),
            bg: 0x8000_0000,
            shadow: true,
        };
        block(host, out, &look, &lines);
    }
}
/// `ToolHud.updateHudText`.
fn tool_lines(host: &dyn ClientHost, a: &App, has_tool: bool) -> Vec<String> {
    let mut l: Vec<String> = vec![];
    let green = |s: &str| format!("{G}{s}{R}");
    let corners = || tr!("litematica.hud.area_selection.selection_corners_mode", green(&choice(&g::SELECTION_CORNERS_MODE)));
    if has_tool && let Some(p) = &a.selections.project {
        l.push(tr!("litematica.hud.schematic_projects.project_name", green(&p.name)));
        if let Some(ver) = p.version() {
            l.push(tr!(
                "litematica.hud.schematic_projects.current_version",
                green(&ver.version.to_string()),
                green(&p.versions.len().to_string()),
                green(&ver.name)
            ));
            l.push(tr!("litematica.hud.schematic_projects.current_version_date", green(&crate::date::date_of(ver.time, "yyyy-MM-dd HH:mm:ss"))));
            l.push(tr!("litematica.hud.schematic_projects.origin", green(&coordinates(p.origin))));
        } else {
            l.push(tr!("litematica.hud.schematic_projects.no_versions"));
        }
        if a.selections.mode() == Mode::Normal
            && let Some(sub) = a.selections.area().and_then(|s| s.current.as_deref())
        {
            l.push(tr!("litematica.hud.area_selection.selected_sub_region", green(sub)));
        }
        l.push(corners());
        if !crate::status::shown() {
            l.push(tr!("litematica.hud.schematic_projects_mode"));
        }
        return l;
    }
    let mode = a.mode;
    if has_tool && mode == ToolMode::Delete {
        let t = if delete_placement() { "placement" } else { "area" };
        l.push(tr!("litematica.hud.delete.target_mode", green(&tr!(&format!("litematica.hud.delete.target_mode.{t}")))));
    }
    if has_tool && mode.uses_area() {
        if let Some(s) = a.selections.area() {
            let kind = if a.selections.mode() == Mode::Normal { "normal" } else { "simple" };
            l.push(tr!(&format!("litematica.hud.area_selection.selected_area_{kind}"), green(&s.name)));
            let (o, how) = match s.explicit_origin {
                Some(o) => (o, tr!("litematica.gui.label.origin.manual")),
                None => (s.effective_origin(), tr!("litematica.gui.label.origin.auto")),
            };
            let origin = tr!("litematica.hud.area_selection.origin", green(&format!("{} {R}[{GOLD}{how}{R}]", coordinates(o))));
            let boxes = tr!("litematica.hud.area_selection.box_count", green(&s.boxes.len().to_string()));
            l.push(format!("{origin} - {boxes}"));
            if let (Some(name), Some(b)) = (&s.current, s.selected_box()) {
                l.push(tr!("litematica.hud.area_selection.selected_sub_region", green(name)));
                if let (Some(p1), Some(p2)) = (b.pos1, b.pos2) {
                    let [x, y, z] = b.size().map(i32::abs);
                    l.push(tr!(
                        "litematica.hud.area_selection.dimensions_position",
                        green(&format!("{x}x{y}x{z}")),
                        green(&coordinates(p1)),
                        green(&coordinates(p2))
                    ));
                }
            }
        }
        if mode.uses_primary()
            && let Some(s) = mode.primary()
        {
            l.push(tr!("litematica.tool_hud.block_1", block_string(host, s)));
        }
        if mode.uses_secondary()
            && let Some(s) = mode.secondary()
        {
            l.push(tr!("litematica.tool_hud.block_2", block_string(host, s)));
        }
        l.push(corners());
    } else if (has_tool || mode == ToolMode::Rebuild) && mode.uses_schematic() {
        let selected = tr!("litematica.hud.schematic_placement.selected_placement");
        if let Some(p) = a.manager.current() {
            l.push(format!("{selected}: {G}{}{R}", p.name));
            l.push(format!(
                "{}: {G}{}{R} - {}: {}",
                tr!("litematica.hud.schematic_placement.sub_region_count"),
                p.subs.len(),
                tr!("litematica.hud.schematic_placement.sub_regions_modified"),
                yes_no(p.regions_modified)
            ));
            l.push(tr!("litematica.hud.area_selection.origin", green(&coordinates(p.origin))));
            if mode == ToolMode::Rebuild
                && let Some(s) = mode.primary()
                && (pick::held(host, false).is_none() || pick::tool_in_main_hand(host))
            {
                l.push(tr!("litematica.tool_hud.block_1", block_string(host, s)));
            }
            if let Some(sub) = p.selected_sub() {
                l.push(format!(
                    "{}: {G}{}{R} - {}: {}",
                    tr!("litematica.hud.schematic_placement.selected_sub_region"),
                    sub.name,
                    tr!("litematica.hud.schematic_placement.sub_region_modified"),
                    yes_no(sub.modified_from(sub.default_pos))
                ));
                let at = pos::add(pos::transform(sub.pos, p.mirror, p.rotation), p.origin);
                l.push(tr!("litematica.hud.schematic_placement.sub_region_origin", green(&coordinates(at))));
            }
            if mode == ToolMode::PasteSchematic {
                let c = if g::PASTE_REPLACE_BEHAVIOR.s() == "none" { RED } else { GOLD };
                l.push(tr!("litematica.hud.misc.schematic_paste.replace_mode", format!("{c}{}{R}", choice(&g::PASTE_REPLACE_BEHAVIOR))));
                let c = if g::PASTE_LAYER_BEHAVIOR.s() == "all" { G } else { "\u{a7}b" };
                l.push(tr!("litematica.hud.misc.schematic_paste.layer_mode", format!("{c}{}{R}", choice(&g::PASTE_LAYER_BEHAVIOR))));
                let servux = crate::servux::present() && g::PASTE_USING_SERVUX.on() && !g::PASTE_USING_COMMANDS_IN_SP.on();
                l.push(tr!(
                    "litematica.hud.misc.schematic_paste.data_restore_mode",
                    if servux { format!("{GOLD}Servux{R}") } else { choice(&g::PASTE_NBT_BEHAVIOR) }
                ));
                l.push(tr!("litematica.hud.misc.schematic_paste.ignore_inventory_contents", yes_no(g::PASTE_IGNORE_INVENTORY.on())));
            }
        } else {
            l.push(format!("{selected}: \u{a7}f<{}>{R}", tr!("litematica.label.none_lower")));
        }
    }
    if has_tool || mode == ToolMode::Rebuild {
        let name = if mode == ToolMode::Rebuild { format!("{GOLD}{}{R}", mode.display()) } else { mode.display() };
        l.push(format!("{} [{G}{}\u{a7}f/{G}{}\u{a7}f]: {G}{name}{R}", tr!("litematica.hud.selected_mode"), mode as usize + 1, ToolMode::ALL.len()));
    }
    l
}

/// `BlockUtils.getFormattedBlockStateProperties`.
pub fn properties(s: St, separator: &str) -> Vec<String> {
    s.info()
        .props
        .iter()
        .map(|(name, values)| {
            let value = s.get(name).unwrap_or_default();
            let c = if values.iter().all(|v| v == "true" || v == "false") {
                if value == "true" { 'a' } else { 'c' }
            } else if values.iter().all(|v| v.parse::<i32>().is_ok()) {
                'b'
            } else if crate::easy::direction_like(name, values) {
                '6'
            } else if name == "orientation" {
                'd'
            } else {
                '3'
            };
            format!("{name}{separator}\u{a7}{c}{value}{R}")
        })
        .collect()
}

/// `renderHoverInfo`.
fn hover_info(host: &dyn ClientHost, out: &mut dyn DrawContext) {
    let Some(view) = View::of(host) else { return };
    let key = hk::RENDER_INFO_OVERLAY.held();
    if key && io::VERIFIER_OVERLAY_ENABLED.on() && verifier_overlay(host, out, &view) {
        block_lines(host, out, &view, None);
        return;
    }
    let overlay = key && io::BLOCK_INFO_OVERLAY_ENABLED.on();
    block_lines(host, out, &view, overlay.then_some(()));
}
fn block_lines(host: &dyn ClientHost, out: &mut dyn DrawContext, view: &View, overlay: Option<()>) {
    let lines_on = io::BLOCK_INFO_LINES_ENABLED.on();
    if !lines_on && overlay.is_none() {
        return;
    }
    let a = app::lock();
    let (hit, schematic) = match trace::generic(host, &a, view, 10.0, true, io::INFO_OVERLAYS_TARGET_FLUIDS.on(), None) {
        Some(Target::Vanilla(h)) => (h, false),
        Some(Target::Schematic(h)) => (h, true),
        _ => return,
    };
    let client = trace::client_state(host, view.level, hit.pos);
    let wanted = a.manager.world.get(hit.pos);
    let mut boxes = None;
    if overlay.is_some() {
        boxes = Some((inv::schematic(host, &a, hit.pos), inv::client(host, view.level, hit.pos)));
    }
    drop(a);
    if lines_on {
        let mut h = hud();
        if h.lines_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(50)) {
            h.lines_at = Some(Instant::now());
            h.lines.clear();
            let of = |s: St| std::iter::once(s.name().to_string()).chain(properties(s, ": "));
            if wanted != client && !client.is_air() && !wanted.is_air() {
                h.lines.push("\u{a7}nSchematic:".into());
                h.lines.extend(of(wanted));
                h.lines.push(String::new());
                h.lines.push("\u{a7}nClient:".into());
                h.lines.extend(of(client));
            } else if schematic {
                h.lines.push("\u{a7}nSchematic:".into());
                h.lines.extend(of(wanted));
            }
        }
        let lines = h.lines.clone();
        drop(h);
        if !lines.is_empty() {
            let alignment = io::BLOCK_INFO_LINES_ALIGNMENT.s();
            let look = Look {
                alignment: &alignment,
                scale: io::BLOCK_INFO_LINES_FONT_SCALE.d(),
                x: io::BLOCK_INFO_LINES_OFFSET_X.i(),
                y: io::BLOCK_INFO_LINES_OFFSET_Y.i(),
                bg: 0xa050_5050,
                shadow: false,
            };
            block(host, out, &look, &lines);
        }
    }
    if let Some((s, c)) = boxes {
        let height = inventories(host, out, s, c);
        let info = if wanted != client && client.id() != "air" && wanted.id() != "air" && wanted.id() != "void_air" {
            BlockInfo::mismatch(host, wanted, client)
        } else if schematic {
            BlockInfo::one(host, wanted, "litematica.gui.label.block_info.state_schematic")
        } else {
            BlockInfo::one(host, client, "litematica.gui.label.block_info.state_client")
        };
        info.place(host, out, height);
    }
}
/// `calculateCompatYShift`: room for Jade's box at the top.
fn compat_shift(host: &dyn ClientHost) -> i32 {
    static JADE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *JADE.get_or_init(|| host.loaded_mod_ids().iter().any(|id| id == "jade")) { 35 } else { 0 }
}
/// `renderInventoryOverlays`.
fn inventories(host: &dyn ClientHost, out: &mut dyn DrawContext, schematic: Option<inv::Inv>, client: Option<inv::Inv>) -> i32 {
    let center = io::BLOCK_INFO_OVERLAY_ALIGNMENT.s() == "center";
    let shift = compat_shift(host);
    let off = io::BLOCK_INFO_OVERLAY_OFFSET_Y.i() + if center { 0 } else { shift };
    let left = schematic.map_or(0, |i| i.draw(out, center, false, off) + shift);
    left.max(client.map_or(0, |i| i.draw(out, center, true, off) + shift))
}
/// `renderVerifierOverlay`.
fn verifier_overlay(host: &dyn ClientHost, out: &mut dyn DrawContext, view: &View) -> bool {
    let a = app::lock();
    let list: Vec<P> = crate::verifier::shown_mismatches(&a).into_iter().map(|m| m.0).collect();
    let Some(hit) = trace::positions(view, &list, 128.0) else { return false };
    let Some(m) = a.manager.current().and_then(|p| a.verifiers.get(&p.id)).and_then(|v| v.at(hit.pos)).cloned() else { return false };
    let s = inv::schematic(host, &a, hit.pos);
    drop(a);
    let c = inv::client(host, view.level, hit.pos);
    let height = inventories(host, out, s, c);
    BlockInfo::mismatch(host, m.expected, m.found).place(host, out, height);
    true
}

struct Column {
    title: String,
    stack: Option<ItemStack>,
    name: String,
    id: &'static str,
    props: Vec<String>,
    width: i32,
}
/// `BlockInfo` with one column, `BlockMismatchInfo` with two.
pub struct BlockInfo {
    columns: Vec<Column>,
    slot: u32,
    pub width: i32,
    pub height: i32,
}
impl Column {
    fn new(host: &dyn ClientHost, s: St, title: &str) -> Self {
        let stack = pick::material_item(host, s);
        let name = stack_name(host, stack.as_ref());
        let props = properties(s, " = ");
        let id = s.name();
        let mut w = (width(host, &name) + 20).max(width(host, id));
        w = props.iter().map(|p| width(host, p)).fold(w, i32::max);
        Self { title: format!("\u{a7}f\u{a7}l{}{R}", tr!(title)), stack, name, id, props, width: w }
    }
}
/// `getDisplayName`: the item's name, `Air` for none.
pub fn stack_name(host: &dyn ClientHost, s: Option<&ItemStack>) -> String {
    match s {
        Some(s) => host.hover_name(s),
        None => host.text_string(&Text::translate("block.minecraft.air", vec![])).unwrap_or_default(),
    }
}
impl BlockInfo {
    pub fn one(host: &dyn ClientHost, s: St, title: &str) -> Self {
        let mut c = Column::new(host, s, title);
        // Unlike with two columns the properties do not count.
        c.width = (width(host, &c.name) + 20).max(width(host, c.id)).max(width(host, &c.title));
        Self { width: c.width + 40, height: c.props.len() as i32 * 11 + 60, columns: vec![c], slot: 0x20ff_ffff }
    }
    pub fn mismatch(host: &dyn ClientHost, expected: St, found: St) -> Self {
        let mut a = Column::new(host, expected, "litematica.gui.label.schematic_verifier.expected");
        let mut b = Column::new(host, found, "litematica.gui.label.schematic_verifier.found");
        // A flower pot is left to the block model, which is drawn no more.
        for (c, s) in [(&mut a, expected), (&mut b, found)] {
            if s.id() == "flower_pot" {
                c.stack = None;
            }
        }
        let rows = a.props.len().max(b.props.len()) as i32;
        Self { width: a.width + b.width + 40, height: rows * 11 + 60, columns: vec![a, b], slot: 0x50c0_c0c0 }
    }
    /// `getOverlayPosition`.
    fn place(&self, host: &dyn ClientHost, out: &mut dyn DrawContext, below: i32) {
        let [w, h] = out.size().map(|v| v as i32);
        let off = io::BLOCK_INFO_OVERLAY_OFFSET_Y.i();
        let y = if io::BLOCK_INFO_OVERLAY_ALIGNMENT.s() == "center" { h / 2 + off } else { below + off + if below > 0 { off } else { compat_shift(host) } };
        self.draw(out, w / 2 - self.width / 2, y);
    }
    pub fn draw(&self, out: &mut dyn DrawContext, x: i32, y: i32) {
        let mut d = vec![];
        outlined_box(&mut d, x, y, self.width, self.height, 0xff00_0000, 0xff99_9999);
        let mut at = x + 10;
        for c in &self.columns {
            d.push(text(&c.title, at, y + 4, WHITE));
            d.push(fill(at, y + 16, 16, 16, self.slot));
            d.push(text(&c.name, at + 20, y + 20, WHITE));
            d.push(text(c.id, at, y + 36, 0xff40_60ff));
            for (i, p) in c.props.iter().enumerate() {
                d.push(text(p, at, y + 49 + 11 * i as i32, 0xffb0_b0b0));
            }
            at += c.width + 20;
        }
        let _ = out.gui_paint(&d);
        let mut at = x + 10;
        for c in &self.columns {
            if let Some(s) = &c.stack {
                inv::item(out, s, at, y + 16);
            }
            at += c.width + 20;
        }
    }
}

/// `MessageRenderer.drawMessages`: a box of messages; `expand_up` from its lower edge.
pub fn message_box(host: &dyn ClientHost, out: &mut dyn DrawContext, x: i32, y: i32, border: bool, list: &[(crate::msg::Kind, String)]) {
    if list.is_empty() {
        return;
    }
    let split: Vec<Vec<Text>> = list
        .iter()
        .map(|(k, t)| t.split('\n').flat_map(|t| host.text_split(&Text::literal(format!("{}{t}{R}", k.code())), 380).unwrap_or_default()).collect())
        .collect();
    let height = split.iter().map(|l| l.len() as i32 * 10 + 4).sum::<i32>() + 20;
    let (x, y) = (x - 200, if border { y - height / 2 } else { y - height });
    let b = i32::from(border);
    let (inner_w, inner_h) = (400 - 2 * b, height - 2 * b);
    let mut d = vec![];
    // The texture repeats every 256; a draw past its edge would show the atlas's next picture.
    for dy in (0..inner_h).step_by(256) {
        for dx in (0..inner_w).step_by(256) {
            let (w, h) = ((inner_w - dx).min(256), (inner_h - dy).min(256));
            d.push(GuiDraw::Blit {
                texture: "gui/inworld_menu_list_background".into(),
                blend: Blend::Textured,
                x: x + b + dx,
                y: y + b + dy,
                w,
                h,
                uv: [0.0, 0.0],
                src: [w, h],
                tex: [256, 256],
                color: WHITE,
            });
        }
    }
    d.push(fill(x + b, y + b, inner_w, inner_h, if border { 0xdd00_0000 } else { 0xa000_0000 }));
    if border {
        outline(&mut d, x, y, 400, height, 1, 0xff99_9999);
    }
    let mut at = y + 10;
    for lines in split {
        for t in lines {
            d.push(GuiDraw::Text { text: t, x: x + 10, y: at, color: WHITE, shadow: false });
            at += 10;
        }
        at += 3;
    }
    let _ = out.gui_paint(&d);
}
/// `InfoUtils.renderInGameMessages`.
fn messages(host: &dyn ClientHost, out: &mut dyn DrawContext) {
    let now = Instant::now();
    let list: Vec<_> = {
        let mut q = crate::msg::QUEUE.lock().unwrap();
        let list = q.list.iter().filter(|m| !m.screen).map(|m| (m.kind, m.text.clone())).collect();
        q.list.retain(|m| m.until > now);
        list
    };
    let [w, h] = out.size().map(|v| v as i32);
    message_box(host, out, w / 2, h - 76, false, &list);
}

/// `renderLookedAtBlockInInventory`.
pub fn highlight_slots(host: &dyn ClientHost, out: &mut dyn DrawContext) {
    if !g::HIGHLIGHT_BLOCK_IN_INV.on() {
        return;
    }
    let Some(menu) = host.screen_menu() else { return };
    let (Some(view), Some(boxes)) = (View::of(host), menu.slot_boxes(host)) else { return };
    let a = app::lock();
    let Some(Target::Schematic(hit)) = trace::generic(host, &a, &view, 10.0, true, false, None) else { return };
    let s = a.manager.world.get(hit.pos);
    drop(a);
    let Some(item) = pick::material_item(host, s) else { return };
    let color = col::HIGHLIGHT_BLOCK_IN_INV_COLOR.argb();
    let mut d = vec![];
    for (i, b) in boxes.iter().enumerate() {
        let (Some([x, y, ..]), Some(Some(stack))) = (*b, menu.slot(host, i)) else { continue };
        if stack.same_item(&item) || pick::box_holds(host, &stack, &item) {
            let (x, y) = (x as i32, y as i32);
            d.push(fill(x + 1, y + 1, 14, 14, color));
            outline(&mut d, x, y, 16, 16, 1, color | 0xff00_0000);
        }
    }
    let _ = out.gui_paint(&d);
}
