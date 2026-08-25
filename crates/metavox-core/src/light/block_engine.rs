//! Block light propagation — MC's
//! `net.minecraft.world.level.lighting.BlockLightEngine`.
//!
//! A 1:1 translation of `BlockLightEngine.java`: `checkNode` seeds decreases
//! (and emission increases) for a changed block; `propagateIncrease` spreads
//! light outward with per-block opacity attenuation; `propagateDecrease`
//! removes light and re-seeds emitters; `propagateLightSources` seeds a freshly
//! loaded chunk.

use crate::block::BlockState;
use crate::light::engine::{
    block_pos_as_long, block_to_section_coord, get_opacity, is_empty_shape, long_get_x,
    long_get_y, long_get_z, queue_entry, shape_occludes, Dir, LightEngine, LightEngineBehavior,
    LightLayer, LightQueues, LightWorld, PULL_LIGHT_IN_ENTRY,
};
use crate::light::optics::optics_of;

/// MC's `BlockLightEngine.getEmission`: the block's emission, gated on the
/// column having its light enabled.
fn get_emission(world: &dyn LightWorld, x: i32, z: i32, state: BlockState) -> i32 {
    let e = optics_of(state.block_id).light_emission as i32;
    if e > 0 && world.light_on_in_column(block_to_section_coord(x), block_to_section_coord(z)) {
        e
    } else {
        0
    }
}

/// The block-light behaviour (MC's `BlockLightEngine`). Stateless.
pub struct BlockLightBehavior;

impl LightEngineBehavior for BlockLightBehavior {
    /// MC's `BlockLightEngine.checkNode` (BlockLightEngine.java:28-48).
    fn check_node(&mut self, queues: &mut LightQueues, world: &mut dyn LightWorld, pos: i64) {
        let x = long_get_x(pos);
        let y = long_get_y(pos);
        let z = long_get_z(pos);
        let section = (block_to_section_coord(x), block_to_section_coord(y), block_to_section_coord(z));

        if world.has_section(section.0, section.1, section.2) {
            let state = world.block_state(x, y, z);
            let emission = get_emission(world, x, z, state);
            let stored = world.get_stored_level(LightLayer::Block, x, y, z) as i32;

            if emission < stored {
                world.set_stored_level(LightLayer::Block, x, y, z, 0);
                queues.enqueue_decrease(pos, queue_entry::decrease_all_directions(stored as u8));
            } else {
                queues.enqueue_decrease(pos, PULL_LIGHT_IN_ENTRY);
            }

            if emission > 0 {
                queues.enqueue_increase(
                    pos,
                    queue_entry::increase_light_from_emission(emission as u8, is_empty_shape(state)),
                );
            }
        }
    }

    /// MC's `BlockLightEngine.propagateIncrease` (BlockLightEngine.java:51-88).
    fn propagate_increase(
        &mut self,
        queues: &mut LightQueues,
        world: &mut dyn LightWorld,
        pos: i64,
        entry: u64,
        from_level: u8,
    ) {
        let px = long_get_x(pos);
        let py = long_get_y(pos);
        let pz = long_get_z(pos);
        // MC lazily caches the source block state across the direction loop.
        let mut src_state: Option<BlockState> = None;

        for direction in Dir::ALL {
            if !queue_entry::should_propagate_in_direction(entry, direction) {
                continue;
            }
            let (dx, dy, dz) = direction.offset();
            let (nx, ny, nz) = (px + dx, py + dy, pz + dz);
            let (sx, sy, sz) = (
                block_to_section_coord(nx),
                block_to_section_coord(ny),
                block_to_section_coord(nz),
            );
            if !world.has_section(sx, sy, sz) {
                continue;
            }

            let stored = world.get_stored_level(LightLayer::Block, nx, ny, nz) as i32;
            let one_less = from_level as i32 - 1;
            if one_less <= stored {
                continue;
            }

            let neighbor_state = world.block_state(nx, ny, nz);
            let attenuated = from_level as i32 - get_opacity(neighbor_state);
            if attenuated <= stored {
                continue;
            }

            let src = match src_state {
                Some(s) => s,
                None => {
                    let s = if queue_entry::is_from_empty_shape(entry) {
                        BlockState::AIR
                    } else {
                        world.block_state(px, py, pz)
                    };
                    src_state = Some(s);
                    s
                }
            };

            if !shape_occludes(src, neighbor_state, direction) {
                world.set_stored_level(LightLayer::Block, nx, ny, nz, attenuated as u8);
                if attenuated > 1 {
                    let npos = block_pos_as_long(nx, ny, nz);
                    queues.enqueue_increase(
                        npos,
                        queue_entry::increase_skip_one_direction(
                            attenuated as u8,
                            is_empty_shape(neighbor_state),
                            direction.opposite(),
                        ),
                    );
                }
            }
        }
    }

    /// MC's `BlockLightEngine.propagateDecrease` (BlockLightEngine.java:91-126).
    fn propagate_decrease(&mut self, queues: &mut LightQueues, world: &mut dyn LightWorld, pos: i64, entry: u64) {
        let from_level = queue_entry::get_from_level(entry) as i32;
        let px = long_get_x(pos);
        let py = long_get_y(pos);
        let pz = long_get_z(pos);

        for direction in Dir::ALL {
            if !queue_entry::should_propagate_in_direction(entry, direction) {
                continue;
            }
            let (dx, dy, dz) = direction.offset();
            let (nx, ny, nz) = (px + dx, py + dy, pz + dz);
            let (sx, sy, sz) = (
                block_to_section_coord(nx),
                block_to_section_coord(ny),
                block_to_section_coord(nz),
            );
            if !world.has_section(sx, sy, sz) {
                continue;
            }

            let stored = world.get_stored_level(LightLayer::Block, nx, ny, nz) as i32;
            if stored == 0 {
                continue;
            }

            let npos = block_pos_as_long(nx, ny, nz);
            if stored <= from_level - 1 {
                let neighbor_state = world.block_state(nx, ny, nz);
                let emission = get_emission(world, nx, nz, neighbor_state);
                world.set_stored_level(LightLayer::Block, nx, ny, nz, 0);

                if emission < stored {
                    queues.enqueue_decrease(
                        npos,
                        queue_entry::decrease_skip_one_direction(stored as u8, direction.opposite()),
                    );
                }
                if emission > 0 {
                    queues.enqueue_increase(
                        npos,
                        queue_entry::increase_light_from_emission(emission as u8, is_empty_shape(neighbor_state)),
                    );
                }
            } else {
                queues.enqueue_increase(
                    npos,
                    queue_entry::increase_only_one_direction(stored as u8, false, direction.opposite()),
                );
            }
        }
    }

    /// MC's `BlockLightEngine.propagateLightSources` (BlockLightEngine.java:135-147).
    fn propagate_light_sources(&mut self, queues: &mut LightQueues, world: &mut dyn LightWorld, cx: i32, cz: i32) {
        world.set_light_enabled(cx, cz, true);
        world.for_each_light_source(cx, cz, &mut |x, y, z, state| {
            let emission = optics_of(state.block_id).light_emission;
            let pos = block_pos_as_long(x, y, z);
            queues.enqueue_increase(
                pos,
                queue_entry::increase_light_from_emission(emission, is_empty_shape(state)),
            );
        });
    }
}

/// The block-light engine (MC's `BlockLightEngine`). A thin wrapper over the
/// shared [`LightEngine`] core so `BlockLightEngine::new()` is unambiguous.
pub struct BlockLightEngine(LightEngine<BlockLightBehavior>);

impl BlockLightEngine {
    pub fn new() -> Self {
        Self(LightEngine::new(LightLayer::Block, BlockLightBehavior))
    }
}

impl std::ops::Deref for BlockLightEngine {
    type Target = LightEngine<BlockLightBehavior>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for BlockLightEngine {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::BlockId;
    use std::collections::{HashMap, HashSet};

    fn state(id: u16) -> BlockState {
        BlockState { block_id: BlockId(id), state_data: 0 }
    }

    /// A small voxel world with explicit sections, for propagation tests.
    struct VoxelWorld {
        blocks: HashMap<(i32, i32, i32), BlockState>,
        block_light: HashMap<(i32, i32, i32), u8>,
        sections: HashSet<(i32, i32, i32)>,
        lit_columns: HashSet<(i32, i32)>,
    }

    impl VoxelWorld {
        /// A world with a single section at the origin covering [0,16)^3, all air.
        fn single_section() -> Self {
            let mut sections = HashSet::new();
            sections.insert((0, 0, 0));
            Self { blocks: HashMap::new(), block_light: HashMap::new(), sections, lit_columns: HashSet::new() }
        }

        /// A world with a 3x3x3 grid of sections covering [-16,32)^3.
        fn large() -> Self {
            let mut sections = HashSet::new();
            for sx in -1..=1 {
                for sy in -1..=1 {
                    for sz in -1..=1 {
                        sections.insert((sx, sy, sz));
                    }
                }
            }
            Self { blocks: HashMap::new(), block_light: HashMap::new(), sections, lit_columns: HashSet::new() }
        }

        fn set_block(&mut self, x: i32, y: i32, z: i32, s: BlockState) {
            self.blocks.insert((x, y, z), s);
        }

        fn light(&self, x: i32, y: i32, z: i32) -> u8 {
            self.block_light.get(&(x, y, z)).copied().unwrap_or(0)
        }
    }

    impl LightWorld for VoxelWorld {
        fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
            self.blocks.get(&(x, y, z)).copied().unwrap_or(BlockState::AIR)
        }
        fn has_section(&self, sx: i32, sy: i32, sz: i32) -> bool {
            self.sections.contains(&(sx, sy, sz))
        }
        fn light_on_in_column(&self, cx: i32, cz: i32) -> bool {
            self.lit_columns.contains(&(cx, cz))
        }
        fn set_light_enabled(&mut self, cx: i32, cz: i32, enabled: bool) {
            if enabled {
                self.lit_columns.insert((cx, cz));
            } else {
                self.lit_columns.remove(&(cx, cz));
            }
        }
        fn get_stored_level(&self, layer: LightLayer, x: i32, y: i32, z: i32) -> u8 {
            assert_eq!(layer, LightLayer::Block);
            self.light(x, y, z)
        }
        fn set_stored_level(&mut self, layer: LightLayer, x: i32, y: i32, z: i32, level: u8) {
            assert_eq!(layer, LightLayer::Block);
            self.block_light.insert((x, y, z), level);
        }
        fn for_each_light_source(&self, cx: i32, cz: i32, f: &mut dyn FnMut(i32, i32, i32, BlockState)) {
            for (&(x, y, z), &s) in &self.blocks {
                if block_to_section_coord(x) == cx
                    && block_to_section_coord(z) == cz
                    && optics_of(s.block_id).light_emission > 0
                {
                    f(x, y, z, s);
                }
            }
        }
    }

    #[test]
    fn lava_fills_open_space_with_falloff() {
        let mut world = VoxelWorld::single_section();
        // Lava at (8,8,8) emits 15 -> itself 15, neighbors 14, ... decaying by 1
        // per air block (air opacity = 1).
        world.set_block(8, 8, 8, state(28));
        world.set_light_enabled(0, 0, true);

        let mut engine = BlockLightEngine::new();
        engine.check_block(8, 8, 8);
        engine.run_light_updates(&mut world);

        assert_eq!(world.light(8, 8, 8), 15);
        assert_eq!(world.light(9, 8, 8), 14);
        assert_eq!(world.light(10, 8, 8), 13);
        assert_eq!(world.light(8, 9, 8), 14);
        assert_eq!(world.light(8, 8, 7), 14);
        // Manhattan distance 3 -> 12.
        assert_eq!(world.light(11, 8, 8), 12);
    }

    #[test]
    fn stone_wall_blocks_light() {
        let mut world = VoxelWorld::single_section();
        world.set_block(8, 8, 8, state(28)); // lava west of the wall
        // A full wall at x=9 spanning the whole section leaves no path around.
        for y in 0..16 {
            for z in 0..16 {
                world.set_block(9, y, z, state(1));
            }
        }
        world.set_light_enabled(0, 0, true);

        let mut engine = BlockLightEngine::new();
        engine.check_block(8, 8, 8);
        engine.run_light_updates(&mut world);

        // West side is lit; the stone cells and everything east stay dark.
        assert_eq!(world.light(8, 8, 8), 15);
        assert_eq!(world.light(7, 8, 8), 14);
        assert_eq!(world.light(9, 8, 8), 0);
        assert_eq!(world.light(10, 8, 8), 0);
        assert_eq!(world.light(15, 8, 8), 0);
    }

    #[test]
    fn light_bends_around_a_single_block() {
        let mut world = VoxelWorld::single_section();
        world.set_block(8, 8, 8, state(28)); // lava
        world.set_block(9, 8, 8, state(1)); // single stone block east
        world.set_light_enabled(0, 0, true);

        let mut engine = BlockLightEngine::new();
        engine.check_block(8, 8, 8);
        engine.run_light_updates(&mut world);

        // The stone cell itself is dark (opacity 15), but light routes over it:
        // (8,8,8)->(8,9,8)->(9,9,8)->(10,9,8)->(10,8,8) = 15 - 4 = 11.
        assert_eq!(world.light(9, 8, 8), 0);
        assert_eq!(world.light(10, 8, 8), 11);
    }

    #[test]
    fn removing_source_darkens() {
        let mut world = VoxelWorld::single_section();
        world.set_block(8, 8, 8, state(28));
        world.set_light_enabled(0, 0, true);

        let mut engine = BlockLightEngine::new();
        engine.check_block(8, 8, 8);
        engine.run_light_updates(&mut world);
        assert_eq!(world.light(10, 8, 8), 13);

        // Replace lava with air -> check the node again, light should drain.
        world.set_block(8, 8, 8, BlockState::AIR);
        engine.check_block(8, 8, 8);
        engine.run_light_updates(&mut world);

        assert_eq!(world.light(8, 8, 8), 0);
        assert_eq!(world.light(10, 8, 8), 0);
        assert_eq!(world.light(9, 8, 8), 0);
    }

    #[test]
    fn propagate_light_sources_seeds_chunk() {
        let mut world = VoxelWorld::single_section();
        world.set_block(4, 4, 4, state(28));
        // Column not yet light-enabled: propagate_light_sources enables it.
        let mut engine = BlockLightEngine::new();
        engine.propagate_light_sources(&mut world, 0, 0);
        engine.run_light_updates(&mut world);

        assert!(world.light_on_in_column(0, 0));
        assert_eq!(world.light(4, 4, 4), 15);
        assert_eq!(world.light(5, 4, 4), 14);
    }

    #[test]
    fn emission_gated_on_light_enabled() {
        let mut world = VoxelWorld::single_section();
        world.set_block(8, 8, 8, state(28));
        // Column NOT light-enabled -> getEmission returns 0.
        let mut engine = BlockLightEngine::new();
        engine.check_block(8, 8, 8);
        engine.run_light_updates(&mut world);
        assert_eq!(world.light(8, 8, 8), 0);
    }

    #[test]
    fn cross_section_propagation() {
        let mut world = VoxelWorld::large();
        // Source near a section boundary at (15,8,8); light should cross into
        // the +x section.
        world.set_block(15, 8, 8, state(28));
        world.set_light_enabled(0, 0, true);

        let mut engine = BlockLightEngine::new();
        engine.check_block(15, 8, 8);
        engine.run_light_updates(&mut world);

        assert_eq!(world.light(15, 8, 8), 15);
        assert_eq!(world.light(16, 8, 8), 14); // next section over
        assert_eq!(world.light(17, 8, 8), 13);
    }

    #[test]
    fn water_attenuates_by_one() {
        let mut world = VoxelWorld::single_section();
        world.set_block(8, 8, 8, state(28)); // lava
        world.set_block(9, 8, 8, state(4)); // water (lightBlock 1)
        world.set_light_enabled(0, 0, true);

        let mut engine = BlockLightEngine::new();
        engine.check_block(8, 8, 8);
        engine.run_light_updates(&mut world);

        // Water cell: 15 - 1 = 14; beyond it continues from 14.
        assert_eq!(world.light(9, 8, 8), 14);
        assert_eq!(world.light(10, 8, 8), 13);
    }
}
