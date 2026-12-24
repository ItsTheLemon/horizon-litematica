//! `StatusInfoRenderer`: what is shown and what is not, also for ten seconds after a change.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::cfg::Get;
use crate::options::{generic as g, info_overlays as io, visuals as v};
use crate::pos::{LayerMode, LayerRange};

static OVERRIDE_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
/// `DataManager.getRenderLayerRange().getLayerMode() != ALL`, for the check without the app.
pub static LAYERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `DataManager.isCarpetServer` and `hasServuxServer`: which payloads this server sent.
pub static CARPET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static SERVUX: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn start_override_delay() {
    let hidden = [
        &v::ENABLE_RENDERING,
        &v::ENABLE_SCHEMATIC_RENDERING,
        &v::ENABLE_SCHEMATIC_BLOCKS,
        &v::ENABLE_SCHEMATIC_OVERLAY,
        &v::ENABLE_AREA_SELECTION_RENDERING,
    ];
    if io::STATUS_INFO_HUD_AUTO.on() && (LAYERED.load(std::sync::atomic::Ordering::Relaxed) || hidden.iter().any(|o| !o.on())) {
        *OVERRIDE_UNTIL.lock().unwrap() = Some(Instant::now() + Duration::from_secs(10));
    }
}

pub fn shown() -> bool {
    OVERRIDE_UNTIL.lock().unwrap().is_some_and(|t| Instant::now() < t) || io::STATUS_INFO_HUD.on()
}

pub fn lines(range: &LayerRange, project_open: bool) -> Vec<String> {
    const G: &str = "\u{a7}a";
    const R: &str = "\u{a7}r";
    let mut out = vec![];
    if g::EASY_PLACE_MODE.on() {
        out.push(tr!("litematica.hud.misc.easy_place_mode_enabled"));
    } else if g::PLACEMENT_RESTRICTION.on() {
        out.push(tr!("litematica.hud.misc.placement_restriction_mode_enabled"));
    }
    let mode = format!("{G}{}{R}", range.mode.display());
    out.push(if range.mode == LayerMode::All {
        tr!("litematica.hud.misc.render_layer_mode_all", mode)
    } else {
        tr!("litematica.hud.misc.render_layer_mode", mode, format!("{G}{G}{} = {}{R}{R}", range.axis.name(), range.text()))
    });
    let on = |o: &crate::malilib::options::Opt| {
        if o.on() { format!("{G}{}{R}", tr!("litematica.message.value.on")) } else { format!("\u{a7}c{}{R}", tr!("litematica.message.value.off")) }
    };
    out.push(tr!(
        "litematica.hud.misc.renderer_status",
        on(&v::ENABLE_RENDERING),
        on(&v::ENABLE_SCHEMATIC_RENDERING),
        on(&v::ENABLE_SCHEMATIC_BLOCKS),
        on(&v::ENABLE_SCHEMATIC_OVERLAY),
        on(&v::ENABLE_AREA_SELECTION_RENDERING)
    ));
    if project_open {
        out.push(tr!("litematica.hud.schematic_projects_mode"));
    }
    out
}

/// `litematica_onCustomPayload`: what the channel tells about the server.
pub fn payload(channel: &str, data: &[u8]) {
    if matches!(channel, "servux:litematics" | "minecraft:register" | "minecraft:unregister") {
        crate::servux::receive(crate::servux::In::Payload(channel.into(), data.into()));
    }
    if channel == "carpet:hello" {
        CARPET.store(true, std::sync::atomic::Ordering::Relaxed);
    } else if channel.starts_with("servux:") {
        SERVUX.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
