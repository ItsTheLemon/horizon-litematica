// The start of `Minecraft.tick`, for the printer.
fn litematica_tick_start(game: &mut Game<'_>) {
    if let Some(p) = mod_litematica::printer::get() {
        (p.tick)(&mut crate::game::client_ambient::litematica_native::Here(&mut *game));
    }
}
