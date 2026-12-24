// `MixinKeyboard`: a hotkey that cancels keeps the key from the game.
fn litematica_key_first(game: &mut Game<'_>, raw: KeyCode) -> ::core::ops::ControlFlow<Result<bool>> {
    if crate::game::client_ambient::litematica_native::key_first(game, raw) {
        return ::core::ops::ControlFlow::Break(Ok(false));
    }
    ::core::ops::ControlFlow::Continue(())
}
