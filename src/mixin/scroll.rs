// For Horizon: see the manifest.
fn litematica_scroll(game: &mut Game<'_>, scroll: [f64; 2], canceled: &mut bool) -> ::core::ops::ControlFlow<()> {
    if scroll[1] != 0.0 && mod_litematica::keys::scroll(&mut crate::game::client_ambient::litematica_native::Here(&mut *game), scroll[1]) {
        *canceled = true;
        return ::core::ops::ControlFlow::Break(());
    }
    ::core::ops::ControlFlow::Continue(())
}
