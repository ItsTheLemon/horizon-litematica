//! `LitematicaDebugHud`: the lines under F3.
use crate::compat::HostExt;
use mod_api::ClientHost;

use crate::app;
use crate::cfg::Get;
use crate::ghost::SCENE;
use crate::options::generic as g;
use crate::pos::Bb;

pub const ENTRY: &str = "litematica:litematica_renderer";
pub fn mode() -> String {
    g::DEBUG_HUD_MODE.s()
}
/// `EntityUtils.getEntityDebug`: some names get a line of their own.
fn name_line(name: &str) -> Option<(&'static str, &'static str)> {
    use std::hash::{BuildHasher, RandomState};
    static COINS: std::sync::OnceLock<(bool, bool)> = std::sync::OnceLock::new();
    let (first, second) = *COINS.get_or_init(|| {
        let n = RandomState::new().hash_one(0);
        (n & 1 == 0, n & 2 == 0)
    });
    let name = name.to_lowercase();
    let either = |a, b| Some(if second { a } else { b });
    let only = |a| second.then_some(a);
    match name.as_str() {
        "sakuraryoko" => return Some(("Sakuramatica", "The Sakura Goddess Herself.")),
        "docm77" => return Some(("Goatmatica", "Grind. Optimize. Automate. Thrive.")),
        _ if !first => return None,
        _ => {}
    }
    match name.as_str() {
        "xisuma" | "xisumavoid" => either(("Xisumatica", "Chief architect & humble leader."), ("Xisumatica", "Check out Soulside Eclipse on Spotify.")),
        "renthedog" | "rentheking" | "rendog" => either(("Dogmatica", "Gigacorps' most famous employee."), ("Renmatica", "Docm77's single ladies' favorite.")),
        "geminitay" => either(("Slaymatica", "God's favorite Princess."), ("Slaymatica", "Hermitcraft's chief remover of heads.")),
        "pearlescentmoon" => only(("Pearlmatica", "The queen of aussie ping.")),
        "falsesymmetry" => only(("Queenmatica", "The Queen of Hearts, Heads, and Body Parts.")),
        "tango" => either(("Tangomatica", "The Dungeon Master."), ("Tangomatica", "Master of the thingificator.")),
        "etho" | "ethoslab" => only(("Slabmatica", "The Canadian legend.")),
        "ijevin" => only(("iJevinatica", "iJevin's favorite mod suite (thank you!)")),
        "cubfan135" => only(("Cubmatica", "Ladies and gentlemen; Beautiful, absolutely beautiful.")),
        "smajor1995" => only(("Scottmatica", "The most friendly and soothing voice in the game.")),
        "shubbleyt" => only(("Starmatica", "Red Mushroom blocks are soo underrated.")),
        "goodtimewithscar" => Some(("Scarmatica", "Architect of the whimsy.")),
        "joehillssays" | "joehillstsd" => either(("Joematica", "One of the True Hermits."), ("Hillsmatica", "Howdy y'all from Nashville, TN!")),
        "impulsesv" => either(("iMatica", "Underestimated, never duplicated."), ("iMatica", "One of the HermitCraft dads.")),
        "skizzleman" => either(("Skizzmatica", "Always gives the best bear hugs."), ("Skizzmatica", "One of the HermitCraft dads.")),
        "jojosolos" => Some(("Jojomatica", "The humble MCC champion.")),
        "ldshadowlady" => Some(("Lizziematica", "Never underestimate.")),
        "orionsound" => Some(("Olimatica", "A man of many talents.")),
        _ => None,
    }
}

/// `getDebugLines`.
pub fn lines(world: bool) -> Vec<String> {
    const PRE: &str = "\u{a7}6[Litematica]\u{a7}r";
    if !world {
        return vec![format!("\u{a7}6[Litematica]\u{a7}r\u{a7}c {}", tr!("litematica.gui.message.debug_hud.not_loaded"))];
    }
    let a = app::lock();
    let (total, shown, radius) = {
        let s = SCENE.read().unwrap_or_else(|e| e.into_inner());
        (s.chunks.len(), s.near().len(), s.radius)
    };
    let (waiting, packs) = (a.ghosts.running(), a.ghosts.idle());
    let mut out = vec![format!("{PRE} C: {shown:02}/{total:02} gU: {total:02}, (s) D: {radius:02}, L: 00, pC: {waiting:03}, aB: {packs}")];
    let w = &a.manager.world;
    if g::DEBUG_HUD_WORLD.on() {
        let (mut entities, mut tiles) = (0, 0);
        for c in w.chunks.values() {
            entities += c.entities.len();
            tiles += c.tiles.len();
        }
        let drawn = if crate::actors::entities_on() { crate::actors::shown().map_or(0, |s| s.entities.len()) } else { 0 };
        let visible = w.chunks.keys().filter(|c| a.range.clamp(&Bb { min: [c.0 << 4, w.min_y, c.1 << 4], max: [(c.0 << 4) + 15, w.max_y, (c.1 << 4) + 15] }).is_some()).count();
        out.push(format!(
            "{PRE} E: {drawn:02}/{entities:02}, B: 00 E: {entities:02} TE: {tiles:02} C: {:02}, CT: {:02}, CV: {visible:02}",
            w.chunks.len(),
            a.manager.touched_chunks()
        ));
    }
    if g::DEBUG_HUD_PM_THREADS.on() {
        let (threads, rebuild) = (g::PLACEMENT_MANAGER_THREAD_COUNT.i().max(1), a.manager.waiting());
        out.push(format!("{PRE} T: {threads:02} RB: {rebuild:03} O: 00 D: 00"));
    }
    if let Some((k, v)) = name_line(&crate::input::USER.lock().unwrap_or_else(|e| e.into_inner())) {
        out.push(format!("\u{a7}6[{k}]\u{a7}r {v}"));
    }
    out
}
/// `litematica_addDebugLines_Left`: above the help at the end of the left column.
pub fn insert(host: &dyn ClientHost, left: &mut Vec<String>) {
    // The help is there while the overlay is open, unless another mod draws the screen.
    if mode() != "default" || !left.last().is_some_and(|l| l.starts_with("To edit: press")) {
        return;
    }
    let at = left.len().saturating_sub(3);
    let lines = lines(host.client_level().is_some());
    left.splice(at..at, lines);
}
