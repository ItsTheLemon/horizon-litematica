// `MixinDebugScreenOverlay.litematica_addDebugLines_Left`.
fn litematica_debug_lines(value: (Vec<String>, Vec<String>), game: &Game<'_>) -> (Vec<String>, Vec<String>) {
    let mut value = value;
    mod_litematica::debug::insert(game, &mut value.0);
    value
}
