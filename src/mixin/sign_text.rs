// `MixinAbstractSignEditScreen.litematica_insertSignText`.
fn litematica_sign_text(game: &mut Game<'_>, pos: (i32, i32, i32), front: bool) {
    crate::game::client_ambient::litematica_native::sign_text(game, pos, front);
}
