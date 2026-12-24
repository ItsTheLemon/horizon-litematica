fn litematica_clicks_start(game: &mut Game<'_>, container: i32, clicks: &Vec<Predicted>) {
    crate::game::client_ambient::litematica_native::count_states(game, Some((container, clicks.len())));
}
