// The printer's `ClientPlayNetworkHandlerMixin` and `InventorySyncTrackerMixin`.
fn litematica_told(game: &mut Game<'_>, packet: &C) -> ::core::ops::ControlFlow<Result<()>> {
    if matches!(packet, C::ContainerSetSlot(_) | C::ContainerSetContent(_)) {
        crate::game::client_ambient::litematica_native::count_states(game, None);
    }
    if crate::game::client_ambient::litematica_native::told(&*game, packet) {
        return ::core::ops::ControlFlow::Break(Ok(()));
    }
    ::core::ops::ControlFlow::Continue(())
}
