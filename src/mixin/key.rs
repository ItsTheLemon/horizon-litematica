// For Horizon: see the manifest.
fn litematica_key(game: &mut Game<'_>, key: &str, action: mod_api::KeyAction) {
    crate::game::client_ambient::litematica_native::key(game, key, action);
}
