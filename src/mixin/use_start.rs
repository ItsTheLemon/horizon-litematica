// `MixinMinecraft_easyPlace.onUseKeyPre`.
fn litematica_use_start(game: &mut Game<'_>) {
    crate::game::client_ambient::litematica_native::clicked(&*game);
    mod_litematica::easy::first_click(&*game);
}
