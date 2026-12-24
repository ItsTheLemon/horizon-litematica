// The printer's `ClientPlayerEntityMixin`: the look the server is told instead of the player's.
fn litematica_look_sent(value: S) -> S {
    use horizon_protocol::packets::play::{MovePlayerPosRot, MovePlayerRot};
    if !mod_litematica::printer::TELLING.load(::std::sync::atomic::Ordering::Relaxed) {
        return value;
    }
    let Some((yaw, pitch)) = mod_litematica::printer::get().and_then(|p| (p.look)()) else { return value };
    match value {
        S::MovePlayerPos(p) => S::MovePlayerPosRot(MovePlayerPosRot { x: p.x, y: p.y, z: p.z, yaw, pitch, flags: p.flags }),
        S::MovePlayerPosRot(p) => S::MovePlayerPosRot(MovePlayerPosRot { yaw, pitch, ..p }),
        S::MovePlayerRot(p) => S::MovePlayerRot(MovePlayerRot { yaw, pitch, ..p }),
        S::MovePlayerStatus(p) => S::MovePlayerRot(MovePlayerRot { yaw, pitch, flags: p.flags }),
        other => other,
    }
}
