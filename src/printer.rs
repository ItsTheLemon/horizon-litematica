//! Where Litematica Printer, a mod of its own, takes part: the places its Java mixins patch.
use std::sync::OnceLock;

use mod_api::ClientHost;

use crate::app::App;
use crate::native_api::{Native, Used};
use crate::pos::P;
use crate::st::St;

pub struct Printer {
    /// Instead of the easy place action; `None` leaves it to that.
    pub action: fn(&mut dyn Native) -> Option<Used>,
    /// Each tick instead of the held use key; true when it ran.
    pub use_tick: fn(&mut dyn Native) -> bool,
    /// The start of the client's tick.
    pub tick: fn(&mut dyn Native),
    /// Whether it places and breaks blocks now, several a tick.
    pub prints: fn() -> bool,
    /// Whether two containers differ in what is in them.
    pub contents_differ: fn(&dyn ClientHost, &App, P, St, St) -> bool,
    /// Blocks the player has no item of are not drawn (`printerRenderOnlyHoldingItems`).
    pub hidden: fn(St) -> bool,
    /// The look sent to the server, and the one placements are worked out with.
    pub look: fn() -> Option<(f32, f32)>,
    pub shown: fn(St, bool, (f32, f32)) -> Option<(f32, f32)>,
    /// The block entity a use click goes to.
    pub clicked: fn(Option<P>),
    /// The server's answers: a placement's sequence number, the block it says is there, a hotbar slot or all.
    pub acked: fn(i32),
    pub resolved: fn(P, St),
    pub slot_told: fn(Option<usize>),
    /// Whether what the server says of a slot is left out (`disableSync`): the state it names and the menu's own, if it is
    /// that menu's; then after a click, whether the client counts the states itself.
    pub keep_slot: fn(Told) -> bool,
    pub counts_states: fn() -> bool,
}
/// What the server says of the player's menus.
#[derive(Clone, Copy)]
pub enum Told {
    /// `known`: the container is the player's inventory or open menu.
    Slot { known: bool, state: i32, own: i32, creative: bool },
    Content { known: bool, state: i32 },
    Held,
    Opened,
    Closed,
}
/// While `LocalPlayer.sendChanges` sends.
pub static TELLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PRINTER: OnceLock<Printer> = OnceLock::new();
pub fn install(p: Printer) {
    let _ = PRINTER.set(p);
}
pub fn get() -> Option<&'static Printer> {
    PRINTER.get()
}
