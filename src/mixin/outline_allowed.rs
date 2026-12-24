// `outline_drawn.rs`: a block the player gets no outline on still gives the ghosts their draw.
fn litematica_outline_allowed(game: &Game<'_>, hit: &crate::game::Hit) -> ::core::ops::ControlFlow<bool> {
    use mod_litematica::ghost::STEP;
    use std::sync::atomic::Ordering::Relaxed;
    match STEP.load(Relaxed) {
        2 | 3 => STEP.store(3, Relaxed),
        1 | 5 => {
            STEP.store(4, Relaxed);
            let own = game.block_outline_allowed(hit);
            STEP.store(if own { 5 } else { 3 }, Relaxed);
        }
        _ => return ::core::ops::ControlFlow::Continue(()),
    }
    ::core::ops::ControlFlow::Break(true)
}
