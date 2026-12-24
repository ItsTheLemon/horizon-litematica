// `MixinClientPacketListener`: `litematica_onCustomPayload`, `litematica_onQueryResponse` and `minihud_onCommandTree`.
fn litematica_payload(packet: &C) {
    match packet {
        C::CustomPayload(p) => mod_litematica::status::payload(&p.channel, &p.data),
        C::TagQuery(p) => crate::game::client_ambient::litematica_native::query(p.transaction, &p.tag),
        C::Commands(c) => {
            crate::game::client_ambient::litematica_native::commands(c);
            mod_litematica::servux::receive(mod_litematica::servux::In::Commands)
        }
        _ => {}
    }
}
