// `outline_drawn.rs`: a mod that cancels the outline cancels only that.
fn litematica_outline_highlight(game: &Game<'_>, pos: [i32; 3], state: BlockStateId, partial: f32, canceled: &mut bool) -> ::core::ops::ControlFlow<()> {
    use mod_litematica::ghost::STEP;
    use std::sync::atomic::Ordering::Relaxed;
    match STEP.load(Relaxed) {
        3 => {}
        5 => {
            STEP.store(4, Relaxed);
            game.native_block_highlight(pos, state, partial, canceled);
            STEP.store(if *canceled { 3 } else { 5 }, Relaxed);
            *canceled = false;
        }
        _ => return ::core::ops::ControlFlow::Continue(()),
    }
    ::core::ops::ControlFlow::Break(())
}
