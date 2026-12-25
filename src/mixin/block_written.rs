// The verifier hears of every block the client's world gets.
fn litematica_block_written(pos: [i32; 3]) {
    mod_litematica::block_changed(pos);
}
