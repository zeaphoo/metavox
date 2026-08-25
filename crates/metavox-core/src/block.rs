//! Block identifiers — maps to `net.minecraft.world.level.block.Block` / `BlockState`.

use serde::{Deserialize, Serialize};

use crate::state::StateDefinition;

/// Unique numeric ID for a block type (air=0, stone=1, ...).
/// Matches Mojang's runtime block registry order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BlockId(pub u16);

/// A block type with optional state properties (facing, waterlogged, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BlockState {
    pub block_id: BlockId,
    /// Local state index into the block's StateDefinition (bit-packed properties).
    pub state_data: u16,
}

impl BlockState {
    /// The default "air" block state.
    pub const AIR: BlockState = BlockState {
        block_id: BlockId(0),
        state_data: 0,
    };

    pub const fn is_air(self) -> bool {
        self.block_id.0 == 0
    }

    /// Construct a state from a block ID and raw state_data.
    pub const fn new(block_id: BlockId, state_data: u16) -> Self {
        Self { block_id, state_data }
    }

    /// Get a property's domain value using the block's StateDefinition.
    pub fn get(self, def: &StateDefinition, name: &str) -> Option<u8> {
        def.get_by_name(self.state_data, name)
    }

    /// Set a property's domain value, returning a new BlockState.
    pub fn set(self, def: &StateDefinition, name: &str, value: u8) -> Option<BlockState> {
        def.set_by_name(self.state_data, name, value)
            .map(|sd| BlockState { block_id: self.block_id, state_data: sd })
    }

    /// Get a property's domain value by index (avoids name lookup).
    pub fn get_idx(self, def: &StateDefinition, prop_idx: usize) -> u8 {
        def.get(self.state_data, prop_idx)
    }

    /// Set a property's domain value by index, returning a new BlockState.
    pub fn set_idx(self, def: &StateDefinition, prop_idx: usize, value: u8) -> BlockState {
        BlockState {
            block_id: self.block_id,
            state_data: def.set(self.state_data, prop_idx, value),
        }
    }
}
