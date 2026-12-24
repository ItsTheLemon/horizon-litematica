// `MixinServerGamePacketListenerImpl_easyPlace`: a protocol hit passes the server's position check.
fn litematica_hit_check(game: &mut Game<'_>, conn: u32, gi: usize, hit: &Hit, hand: Hand) -> ::core::ops::ControlFlow<Result<bool, ActionRefused>> {
    let Some(x) = mod_litematica::easy::past_check(hit.pos[0], hit.point[0]) else {
        return ::core::ops::ControlFlow::Continue(());
    };
    let mut near = hit.clone();
    near.point[0] = x;
    let last = crate::game::client_ambient::litematica_native::packet(Some(hit.point[0]));
    let done = game.guest_use_item_on(conn, gi, near, hand);
    crate::game::client_ambient::litematica_native::packet(last);
    ::core::ops::ControlFlow::Break(done)
}
