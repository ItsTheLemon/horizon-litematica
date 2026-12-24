// `LocalPlayer.sendChanges` runs: only its packets carry the printer's look.
fn litematica_state_start(input: u8) {
    let _ = input;
    mod_litematica::printer::TELLING.store(true, ::std::sync::atomic::Ordering::Relaxed);
}
