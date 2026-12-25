//! `PmCommand` ("#pm" in the chat) and the sign text of `WorldUtils.insertSignTextFromSchematic`.
use crate::compat::{HostExt, TextExt};
use mod_api::ClientHost;

use crate::cfg::Get;
use crate::options::generic as g;
use crate::pos::{C, P};
use crate::{app, ghost};

/// `ClientCommandHandler.onSendClientMessage`: whether the message was ours and is not sent.
pub fn command(host: &dyn ClientHost, message: &str) -> bool {
    if !message.starts_with("#pm") {
        return false;
    }
    let args: Vec<&str> = message.split_whitespace().collect();
    if !args[0].eq_ignore_ascii_case("#pm") {
        return false;
    }
    let Some(at) = host.camera_entity().and_then(|e| e.position(host)) else { return false };
    let own = ((at[0].floor() as i32) >> 4, (at[2].floor() as i32) >> 4);
    let (sub, rest) = (args.get(1).copied().unwrap_or("ci"), args.get(2..).unwrap_or(&[]));
    let act: fn(C) = match () {
        _ if sub.eq_ignore_ascii_case("ci") => debug,
        _ if sub.eq_ignore_ascii_case("rb") => rebuild,
        _ if sub.eq_ignore_ascii_case("help") => {
            say(tr!("litematica.pm_command.help"));
            return true;
        }
        _ => {
            say(tr!("litematica.pm_command.invalid_other"));
            return true;
        }
    };
    match rest {
        [x, z, ..] => match (x.parse(), z.parse()) {
            (Ok(x), Ok(z)) => act((x, z)),
            _ => say(tr!("litematica.pm_command.invalid_args")),
        },
        _ => act(own),
    }
    true
}

fn shown(c: C) -> C {
    if g::OBFUSCATE_COORDINATES.on() { (0, 0) } else { c }
}

/// `displayChunkDebugCmd`.
fn debug(c: C) {
    let (x, z) = shown(c);
    let a = app::lock();
    let m = &a.manager;
    let Some(chunk) = m.world.chunks.get(&c) else {
        return say(tr!("litematica.pm_command.display_chunk_debug.not_loaded", x, z));
    };
    let rendered = ghost::SCENE.read().unwrap_or_else(|e| e.into_inner()).chunks.contains_key(&c);
    let state = if rendered { "RENDERED" } else { "FILLED" };
    let sections = chunk.sections.len();
    say(tr!("litematica.pm_command.display_chunk_debug.base", x, z, state, chunk.created));
    say(tr!("litematica.pm_command.display_chunk_debug.entities", chunk.entities.len(), chunk.tiles.len()));
    say(tr!("litematica.pm_command.display_chunk_debug.sections", sections, sections * 16, m.world.min_y));
    say(tr!("litematica.pm_command.display_chunk_debug.schematics", m.touching(c), m.parts_in(c).len(), !m.settled(c)));
}

/// `markChunkForRebuildCmd`.
fn rebuild(c: C) {
    let (x, z) = shown(c);
    say(tr!("litematica.pm_command.mark_chunk_for_rebuild", x, z));
    app::lock().manager.mark(c);
}

/// The schematic's sign standing there: its state and data.
pub fn sign(p: P) -> Option<(u32, mod_api::Compound)> {
    if !g::SIGN_TEXT_PASTE.on() {
        return None;
    }
    let a = app::lock();
    let w = &a.manager.world;
    Some((ghost::game_id(w.get(p)), w.tile(p)?.to_game()))
}

/// `ChatComponent.addClientSystemMessage`.
fn say(line: String) {
    crate::gui::later(move |n| n.chat_line(&line));
}

/// The plain text of a saved text component.
pub fn component_text(host: &dyn mod_api::ClientHost, tag: &crate::nbt::Tag) -> String {
    host.text_from_nbt(&crate::nbt::tag_to_game(tag)).map_or_else(String::new, |t| t.plain())
}
