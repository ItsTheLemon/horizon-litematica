fn litematica_state_end(done: ()) {
    mod_litematica::printer::TELLING.store(false, ::std::sync::atomic::Ordering::Relaxed);
    done
}
