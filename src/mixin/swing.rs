// `useItemOn` leaves the swing to its caller: the mod's own clicks only note it.
fn litematica_swing(game: &mut Game<'_>) -> ::core::ops::ControlFlow<()> {
    let _ = game;
    if mod_litematica::native_api::forced().is_some() {
        mod_litematica::native_api::SWUNG.store(true, ::core::sync::atomic::Ordering::Relaxed);
        return ::core::ops::ControlFlow::Break(());
    }
    ::core::ops::ControlFlow::Continue(())
}
