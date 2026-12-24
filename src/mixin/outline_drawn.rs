// The ghosts are drawn where the game draws its block outline (`draw.rs`), so there has to be one.
fn litematica_outline_drawn(hide_gui: bool, entity: bool, build: bool, panorama: bool) -> ::core::ops::ControlFlow<bool> {
    if panorama || !mod_litematica::ghost::active() {
        return ::core::ops::ControlFlow::Continue(());
    }
    mod_litematica::ghost::STEP.store(if !hide_gui && !entity && build { 1 } else { 2 }, std::sync::atomic::Ordering::Relaxed);
    ::core::ops::ControlFlow::Break(true)
}
