// `MixinMinecraft_easyPlace.onUseKeyPost`.
fn litematica_use_end(game: &mut Game<'_>, done: ()) {
    mod_litematica::easy::after_use(&mut crate::game::client_ambient::litematica_native::Here(&mut *game));
    done
}
