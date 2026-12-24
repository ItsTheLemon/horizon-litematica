// `MixinMinecraft_easyPlace.litematica_handlePlacementRestriction` and the head of
// `MixinClientPlayerInteractionManager_easyPlace`; the mod's own clicks pass.
fn litematica_use_block(game: &mut Game<'_>) -> ::core::ops::ControlFlow<bool> {
    if mod_litematica::native_api::forced().is_none() && (mod_litematica::easy::before_use(&mut crate::game::client_ambient::litematica_native::Here(&mut *game)) || mod_litematica::easy::before_use_on(&mut crate::game::client_ambient::litematica_native::Here(&mut *game))) {
        return ::core::ops::ControlFlow::Break(true);
    }
    ::core::ops::ControlFlow::Continue(())
}
