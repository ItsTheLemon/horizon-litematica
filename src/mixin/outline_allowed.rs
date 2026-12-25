// `outline_drawn.rs`: a block the player gets no outline on still gives the ghosts their draw. Only the first
// question after `outline_pick.rs`, which is the frame's own about the block it got there.
fn litematica_outline_allowed() -> ::core::ops::ControlFlow<bool> {
    if mod_litematica::ghost::ASKED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        return ::core::ops::ControlFlow::Break(true);
    }
    ::core::ops::ControlFlow::Continue(())
}
