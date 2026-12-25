//! What the client's network code of this build keeps to itself.
use super::*;

pub(crate) fn mining(game: &mut Game<'_>, start: bool) -> bool {
    game.remote_mining(start)
}
pub(crate) fn use_block(game: &mut Game<'_>, hand: horizon_client::first_person::Hand) -> bool {
    game.remote_use_block(hand)
}
pub(crate) fn set_block(game: &mut Game<'_>, pos: [i32; 3], state: i32) {
    game.set_block(pos, state, false);
}
pub(crate) fn send_carried(game: &mut Game<'_>) {
    game.remote_send_carried();
}
pub(crate) fn sequence(game: &Game<'_>) -> i32 {
    game.remote.as_ref().map_or(0, |r| r.sequence)
}
/// This build keeps one number, the open menu's.
pub(crate) fn menu_state(game: &Game<'_>) -> i32 {
    game.remote.as_ref().map_or(0, |r| r.state_id)
}
pub(crate) fn set_menu_state(game: &mut Game<'_>, container: i32, state: i32) {
    game.remote_menu_state(container, state);
}
/// A level over another that keeps what is written to itself.
pub(crate) fn dry<'w>(level: &'w dyn horizon_world::level::LevelAccess) -> Box<dyn horizon_world::level::LevelAccess + 'w> {
    Box::new(dry_level::DryLevel::new(level))
}
