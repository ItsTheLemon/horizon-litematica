// For Horizon: see the manifest.
fn litematica_tick(game: &mut Game<'_>) {
    crate::game::client_ambient::litematica_native::tick(game);
    mod_litematica::easy::use_tick(&mut crate::game::client_ambient::litematica_native::Here(&mut *game));
    mod_litematica::tasks::client_tick(&mut crate::game::client_ambient::litematica_native::Here(&mut *game));
}
