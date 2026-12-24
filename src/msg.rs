//! `InfoUtils`: messages in the open screen or over the hotbar, waiting for the next frame.
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Error,
    Warning,
    Success,
    Info,
}

impl Kind {
    /// `MessageType.getFormatting`.
    pub fn code(self) -> &'static str {
        match self {
            Kind::Error => "\u{a7}c",
            Kind::Warning => "\u{a7}e",
            Kind::Success => "\u{a7}a",
            Kind::Info => "\u{a7}f",
        }
    }
}

pub struct Message {
    pub kind: Kind,
    pub text: String,
    pub until: Instant,
    /// Shown in the screen (`IMessageConsumer`), otherwise in game.
    pub screen: bool,
    /// Which one: each `GuiBase` has its own messages.
    pub on: usize,
}

#[derive(Default)]
pub struct Queue {
    /// `InfoUtils.sendVanillaMessage`: lines for the chat.
    pub chat: Vec<String>,
    pub list: Vec<Message>,
    pub bar: Option<(String, Instant)>,
}

pub static QUEUE: Mutex<Queue> = Mutex::new(Queue { chat: Vec::new(), list: Vec::new(), bar: None });
pub static SCREEN_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub static SCREEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// That screen is gone.
pub fn forget(on: usize) {
    QUEUE.lock().unwrap().list.retain(|m| !m.screen || m.on != on);
}

/// `InfoUtils.showGuiOrInGameMessage(type, lifeTime, ...)`.
pub fn timed(kind: Kind, millis: u64, text: String) {
    let screen = SCREEN_OPEN.load(std::sync::atomic::Ordering::Relaxed);
    let mut q = QUEUE.lock().unwrap();
    q.list.push(Message { kind, text, until: Instant::now() + Duration::from_millis(millis), screen, on: SCREEN.load(std::sync::atomic::Ordering::Relaxed) });
}

pub fn show(kind: Kind, text: String) {
    timed(kind, 5000, text);
}
pub fn error(text: String) {
    show(Kind::Error, text);
}
pub fn warn(text: String) {
    show(Kind::Warning, text);
}
pub fn info(text: String) {
    show(Kind::Info, text);
}
pub fn success(text: String) {
    show(Kind::Success, text);
}

/// `InfoUtils.printActionbarMessage`.
pub fn bar(text: String) {
    QUEUE.lock().unwrap().bar = Some((text, Instant::now()));
}

fn push(kind: Kind, millis: u64, text: String, screen: bool) {
    QUEUE.lock().unwrap().list.push(Message { kind, text, until: Instant::now() + Duration::from_millis(millis), screen, on: SCREEN.load(std::sync::atomic::Ordering::Relaxed) });
}
fn in_screen() -> bool {
    SCREEN_OPEN.load(std::sync::atomic::Ordering::Relaxed)
}
/// The open screen, for `GuiBase.addMessage` from a dialog over it.
pub fn here() -> usize {
    SCREEN.load(std::sync::atomic::Ordering::Relaxed)
}
pub fn add(on: usize, kind: Kind, text: String) {
    QUEUE.lock().unwrap().list.push(Message { kind, text, until: Instant::now() + Duration::from_millis(5000), screen: true, on });
}
/// `InfoUtils.showGuiMessage`: only when a screen takes it.
pub fn gui(kind: Kind, text: String) {
    if in_screen() {
        push(kind, 5000, text, true);
    }
}
/// `InfoUtils.showGuiAndInGameMessage`.
pub fn both(kind: Kind, millis: u64, text: String) {
    if in_screen() {
        push(kind, millis, text.clone(), true);
    }
    push(kind, millis, text, false);
}
/// `InfoUtils.showInGameMessage`.
pub fn in_game(kind: Kind, millis: u64, text: String) {
    push(kind, millis, text, false);
}
/// `InfoUtils.showGuiOrActionBarMessage`.
pub fn gui_or_bar(kind: Kind, text: String) {
    if in_screen() {
        push(kind, 5000, text, true);
    } else {
        bar(format!("{}{}\u{a7}r", kind.code(), text));
    }
}
/// `InfoUtils.sendVanillaMessage`.
pub fn chat(text: String) {
    QUEUE.lock().unwrap().chat.push(text);
}
/// `sendOpenFileChatMessage`: the file's name is a link in the line.
pub fn file(key: &str, f: &std::path::Path) {
    let line = tr!(key, "\u{1}");
    let f = std::path::absolute(f).unwrap_or_else(|_| f.into());
    crate::gui::later(move |n| {
        let (before, after) = line.split_once('\u{1}').unwrap_or((&line, ""));
        n.chat_file(before, &f, after);
    });
}
/// `printActionbarMessage` and `sendVanillaMessage` both go over the hotbar.
pub fn flush(host: &mut dyn mod_api::ClientHost) {
    let (bar, chat) = {
        let mut q = QUEUE.lock().unwrap();
        (q.bar.take(), std::mem::take(&mut q.chat))
    };
    let on = crate::cfg::malilib().bool("Generic", "enableActionbarMessages", true);
    for t in bar.map(|b| b.0).filter(|_| on).into_iter().chain(chat) {
        host.show_action_bar(mod_api::Text::literal(t));
        // `ACTIONBAR_HUD_TICKS.isModified()`.
        let ticks = crate::cfg::malilib().int("Generic", "actionbarHudTicks", 60).clamp(1, 240) as i32;
        if ticks != 60 {
            crate::gui::later(move |n| n.overlay_ticks(ticks));
        }
    }
}
