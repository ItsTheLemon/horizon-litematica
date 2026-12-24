// Litematica 0.29.2 (sakura-ryoko/litematica, LTS/26.3) for Horizon. CHECKLIST.md says what is done.
#![allow(dead_code)]
#[allow(clippy::all)]
pub mod malilib;
pub mod actors;
pub mod app;
pub mod blocks;
pub mod boxes;
pub mod cfg;
pub mod ghost;
pub mod input;
pub mod jmap;
#[macro_use]
pub mod lang;
mod logger;
pub use logger::connect as connect_log;
pub mod msg;
pub mod nbt;
#[allow(clippy::all)]
pub mod options;
pub mod hud;
pub mod inv;
pub mod manager;
pub mod materials;
pub mod placement;
pub mod placing;
pub mod pos;
pub mod schematic;
pub mod select;
pub mod select_ops;
pub mod gui;
pub mod edit;
pub mod date;
pub mod ops;
pub mod tasks;
pub mod projects;
pub mod pick;
pub mod printer;
pub mod pm;
pub mod native_api;
pub mod easy;
pub mod st;
pub mod debug;
pub mod servux;
pub mod status;
pub mod tool;
pub mod trace;
pub mod tweaks;
pub mod verifier;
pub mod world;
pub mod keys;
pub mod recipes;

use mod_api::{ClientHost, ClientTickPostEvent, Hooks};

#[derive(Default)]
pub struct Litematica;

#[mod_api::horizon_mod]
impl Hooks for Litematica {
    fn register(&self, _r: &mut dyn mod_api::Registrar, _cx: &mod_api::RegistrationContext) {
        logger::install();
    }
    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        input::SCREEN_BEFORE.store(host.current_screen().is_some(), std::sync::atomic::Ordering::Relaxed);
        app::lock().tick(&*host);
        gui::tick(host);
        msg::flush(host);
    }
    fn register_debug_entries(&self, _context: &mod_api::RegistrationContext, event: &mut mod_api::RegisterDebugEntriesEvent<'_>) {
        if debug::mode() == "vanilla" {
            event.entries.push(mod_api::DebugEntry { id: debug::ENTRY.into(), group: mod_api::DebugGroup::ChunkGeneration });
        }
    }
    fn debug_entry_lines(&self, host: &dyn ClientHost, event: &mut mod_api::DebugEntryLinesEvent<'_>) {
        if event.id == debug::ENTRY && debug::mode() == "vanilla" {
            event.lines.extend(debug::lines(host.client_session().client_level().is_some()));
        }
    }
    fn client_chat(&self, host: &mut dyn ClientHost, event: &mut mod_api::ClientChatEvent<'_>) -> mod_api::Flow {
        if pm::command(&*host, &event.message) { mod_api::Flow::Cancel } else { mod_api::Flow::Continue }
    }
    fn client_block_changed(&self, _host: &dyn ClientHost, event: &mut mod_api::ClientBlockChangedEvent) {
        for v in app::lock().verifiers.values_mut() {
            v.block_changed([event.pos.x, event.pos.y, event.pos.z]);
        }
    }
    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut mod_api::RenderLevelStageEvent<'_>) {
        if st::ready() && event.stage == mod_api::RenderLevelStage::AfterLevel {
            boxes::draw(host, &mut *event.draw);
        }
    }
    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut mod_api::GuiRenderPostEvent<'_>) {
        // The first frames of a world come before its first tick.
        if st::ready() {
            hud::draw(host, &mut *event.batch, event.gui_hidden);
        }
    }
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
        gui::draw(host, &mut *event.draw, event.screen.mouse);
        if st::ready() {
            hud::highlight_slots(host, &mut *event.draw);
        }
    }
    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> mod_api::Flow {
        gui::pressed(host, gui::mouse(e.screen.mouse, e.button, e.modifiers))
    }
    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, _e: &mut mod_api::ScreenMouseButtonReleasedPreEvent<'_>) -> mod_api::Flow {
        gui::released(host)
    }
    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenMouseDraggedPreEvent<'_>) -> mod_api::Flow {
        gui::dragged(host, gui::mouse(e.screen.mouse, e.button, e.modifiers))
    }
    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenMouseScrolledPreEvent<'_>) -> mod_api::Flow {
        gui::scrolled(host, e.screen.mouse, f64::from(e.scroll[1]))
    }
    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> mod_api::Flow {
        gui::key(host, e.key, e.modifiers)
    }
    fn screen_char_typed_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenCharTypedPreEvent<'_>) -> mod_api::Flow {
        gui::typed(host, e.c)
    }
    fn screen_files_dropped(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenFilesDroppedEvent<'_>) {
        gui::dropped(host, e.paths);
    }
    fn screen_closing(&self, host: &dyn ClientHost, _event: &mut mod_api::ScreenClosingEvent<'_>) {
        gui::closing(host);
    }
    fn client_chat_received(&self, host: &mut dyn ClientHost, event: &mut mod_api::ClientChatReceivedEvent<'_>) -> mod_api::Flow {
        if let mod_api::text::TextContent::Translatable { key, arguments, .. } = &event.message.content {
            let args: Vec<String> = arguments.iter().map(|a| a.plain()).collect();
            if tasks::on_chat(host, key, &args) {
                return mod_api::Flow::Cancel;
            }
        }
        mod_api::Flow::Continue
    }
}
