// `MixinDebugScreenOverlay.litematica_addDebugLines_Left`.
fn litematica_debug_lines(game: &Game<'_>, d: &mut horizon_client::debug_layout::Displayer) {
    let mut lines = Vec::new();
    mod_litematica::debug::insert(game, &mut lines);
    d.lines(horizon_client::debug_layout::Group::Misc, lines);
}
