// Once a frame, before the block outline is worked out: what `LitematicaRenderer` updates.
fn litematica_camera(game: &Game<'_>, camera: [f64; 3]) {
    let on = game.title.is_none() && mod_litematica::ghost::frame(camera, game.settings.render_distance as i32);
    mod_litematica::ghost::begin(on);
}
