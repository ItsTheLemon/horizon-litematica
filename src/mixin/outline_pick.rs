// `outline_drawn.rs`: with no block to outline, a place in the void above the world.
fn litematica_outline_pick(game: &Game<'_>) -> ::core::ops::ControlFlow<Option<Hit>> {
    if let Some(c) = *mod_litematica::native_api::forced() {
        return ::core::ops::ControlFlow::Break(Some(Hit { pos: c.pos, face: c.side.vec(), point: c.at, inside: false }));
    }
    use mod_litematica::ghost::STEP;
    use std::sync::atomic::Ordering::Relaxed;
    let step = STEP.load(Relaxed);
    if step != 1 && step != 2 {
        return ::core::ops::ControlFlow::Continue(());
    }
    STEP.store(4, Relaxed);
    let hit = if step == 1 { game.pick() } else { None };
    STEP.store(if hit.is_some() { 5 } else { 3 }, Relaxed);
    ::core::ops::ControlFlow::Break(Some(hit.unwrap_or(Hit { pos: [0, 100_000, 0], face: [0, 1, 0], point: [0.0, 100_000.0, 0.0], inside: false })))
}
