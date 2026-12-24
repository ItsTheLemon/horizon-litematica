//! Sends the mod's `log::` lines to the game's log.
//!
//! A native mod is linked with its own copy of the `log` crate, and the game sets a logger only for
//! its own: without this every line is dropped in silence.

use std::sync::Mutex;

/// Writes one line in the game: the level (1 error … 3 info) and the text.
pub type Write = fn(u8, &str);

struct ToGame;
static LOGGER: ToGame = ToGame;
/// The game's writer, and the lines from before it was known.
static GAME: Mutex<(Option<Write>, Vec<(u8, String)>)> = Mutex::new((None, Vec::new()));

impl log::Log for ToGame {
    fn enabled(&self, meta: &log::Metadata<'_>) -> bool {
        meta.level() <= log::Level::Info
    }
    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!("[{}] {}", record.target(), record.args());
        let level = record.level() as u8;
        let write = {
            let mut game = GAME.lock().unwrap_or_else(|e| e.into_inner());
            if game.0.is_none() {
                game.1.push((level, line.clone()));
            }
            game.0
        };
        if let Some(write) = write {
            write(level, &line);
        }
    }
    fn flush(&self) {}
}

/// In `register`, before anything is logged.
pub fn install() {
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

/// From the mod's game module, once.
pub fn connect(write: Write) {
    let waiting = {
        let mut game = GAME.lock().unwrap_or_else(|e| e.into_inner());
        game.0 = Some(write);
        std::mem::take(&mut game.1)
    };
    waiting.iter().for_each(|(level, line)| write(*level, line));
}
