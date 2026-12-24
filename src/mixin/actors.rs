// `LevelExtractor.extractVisibleEntities`: the schematic's entities and block entities first.
fn litematica_actors(game: &mut Game<'_>, camera: glam::DVec3, alpha: f64, out: &mut Vec<Vertex>, additive: &mut Vec<Vertex>) {
    crate::game::client_ambient::litematica_native::actors(game, camera, alpha, out, additive);
}
