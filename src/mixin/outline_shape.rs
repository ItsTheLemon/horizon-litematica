// `outline_drawn.rs`: air has no edges of its own.
fn litematica_outline_shape() -> ::core::ops::ControlFlow<Option<[f64; 6]>> {
    if mod_litematica::ghost::STEP.load(std::sync::atomic::Ordering::Relaxed) == 3 {
        return ::core::ops::ControlFlow::Break(Some([0.0, 0.0, 0.0, 1.0, 1.0, 1.0]));
    }
    ::core::ops::ControlFlow::Continue(())
}
