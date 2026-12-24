// For Horizon: see the manifest.
fn litematica_server_level(game: &mut Game<'_>, level: LevelRef) {
    crate::game::client_ambient::litematica_native::server_level(game, level);
}
