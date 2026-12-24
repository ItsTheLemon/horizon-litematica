// `EntityHitboxDebugRenderer.emitGizmos`: also the schematic's entities.
fn litematica_hitboxes(game: &Game<'_>, g: &mut Gizmos) {
    crate::game::client_ambient::litematica_native::hitboxes(game, g);
}
