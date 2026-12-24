// `MixinBlockItem_easyPlace`: the placed block takes the state the placement protocol asks for.
fn litematica_placed_state(level: &GameLevel<'_>, ticks: &Ticks, state: BlockStateId, context: &PlacementContext, answer: &mut Option<Option<BlockStateId>>) {
    crate::game::client_ambient::litematica_native::placed_state(level, ticks, state, context, answer);
}
