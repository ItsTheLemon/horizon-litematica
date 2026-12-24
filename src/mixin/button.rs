// For Horizon: see the manifest.
fn litematica_button(game: &mut Game<'_>, button: i32, pressed: bool, canceled: &mut bool) -> ::core::ops::ControlFlow<()> {
    if crate::game::client_ambient::litematica_native::button(game, button, pressed) {
        *canceled = true;
        return ::core::ops::ControlFlow::Break(());
    }
    ::core::ops::ControlFlow::Continue(())
}
