// The printer's `ClientLevelMixin`: predictions the server has answered.
fn litematica_acked(game: &mut Game<'_>, sequence: i32) {
    if let (Some(p), Some(r)) = (mod_litematica::printer::get(), game.remote.as_ref()) {
        for (pos, e) in r.predictions.iter().filter(|(_, e)| e.sequence <= sequence) {
            (p.resolved)(*pos, mod_litematica::ghost::from_game(e.state as u32));
        }
        (p.acked)(sequence);
    }
}
