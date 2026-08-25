//! Per-chunk sky light source tracking — MC's
//! `net.minecraft.world.level.lighting.ChunkSkyLightSources`.
//!
//! For each of the 256 columns (x, z) in a chunk, stores the Y coordinate of
//! the lowest sky light source: the first position (scanning top-down) where
//! the edge between the block above and the block below blocks sky light.
//! At and above this Y the column receives full sky light (15).

use crate::block::BlockState;
use crate::light::engine::LightWorld;
use crate::light::optics::optics_of;

/// MC's `ChunkSkyLightSources.NEGATIVE_INFINITY` — sentinel for "no occluder
/// found; the column is fully transparent to sky light."
pub const NEGATIVE_INFINITY: i32 = i32::MIN;

/// Per-chunk sky light source map (MC's `ChunkSkyLightSources`).
///
/// MC packs the per-column values into a `SimpleBitStorage(ceillog2(range), 256)`
/// offset by `minY`. Metavox stores the raw Y values in a plain array — the
/// algorithm is identical; only the storage format differs.
pub struct ChunkSkyLightSources {
    /// `level.getMinY() - 1` (MC). Columns with no occluder store this value,
    /// which maps to [`NEGATIVE_INFINITY`] on read.
    min_y: i32,
    /// Per-column lowest source Y, indexed by `local_x + local_z * 16`.
    lowest: [i32; 256],
}

impl ChunkSkyLightSources {
    pub fn new(min_y: i32) -> Self {
        Self { min_y, lowest: [min_y; 256] }
    }

    /// MC's `fillFrom`: scan every column top-down to find the lowest source Y.
    /// `top_y` is the first Y above the highest filled section (i.e. the
    /// starting point for the downward scan).
    pub fn fill_from(&mut self, world: &dyn LightWorld, cx: i32, cz: i32, top_y: i32) {
        let base_x = cx << 4;
        let base_z = cz << 4;
        for z in 0..16usize {
            for x in 0..16usize {
                let lowest =
                    self.find_lowest_source_y(world, base_x + x as i32, base_z + z as i32, top_y);
                self.lowest[x + z * 16] = lowest.max(self.min_y);
            }
        }
    }

    /// MC's `findLowestSourceY`: scan from `top_y` downward; return the Y of
    /// the first position whose lower edge is occluded, or `min_y` if none.
    fn find_lowest_source_y(&self, world: &dyn LightWorld, wx: i32, wz: i32, top_y: i32) -> i32 {
        let mut above = BlockState::AIR;
        let mut y = top_y;
        while y > self.min_y {
            let current = world.block_state(wx, y - 1, wz);
            if is_edge_occluded(above, current) {
                return y;
            }
            above = current;
            y -= 1;
        }
        self.min_y
    }

    /// MC's `update`: incrementally update after a block change at world
    /// position (x, y, z). Returns `true` if the column's lowest source changed.
    pub fn update(&mut self, world: &dyn LightWorld, x: i32, y: i32, z: i32) -> bool {
        let idx = (x & 15) as usize + ((z & 15) as usize) * 16;
        let current = self.lowest[idx];

        if y + 1 < current {
            return false;
        }

        let above = world.block_state(x, y + 1, z);
        let below = world.block_state(x, y, z);

        if self.update_edge(world, x, z, idx, current, y + 1, above, below) {
            return true;
        }

        let below_below = world.block_state(x, y - 1, z);
        self.update_edge(world, x, z, idx, current, y, below, below_below)
    }

    /// MC's `updateEdge`.
    fn update_edge(
        &mut self,
        world: &dyn LightWorld,
        wx: i32,
        wz: i32,
        idx: usize,
        current: i32,
        edge_y: i32,
        above: BlockState,
        below: BlockState,
    ) -> bool {
        if is_edge_occluded(above, below) {
            if edge_y > current {
                self.lowest[idx] = edge_y;
                return true;
            }
        } else if edge_y == current {
            self.lowest[idx] =
                self.find_lowest_source_below(world, wx, wz, edge_y - 1, below);
            return true;
        }
        false
    }

    /// MC's `findLowestSourceBelow`: scan downward from a starting block to
    /// find the next occluding edge.
    fn find_lowest_source_below(
        &self,
        world: &dyn LightWorld,
        wx: i32,
        wz: i32,
        start_y: i32,
        start_state: BlockState,
    ) -> i32 {
        let mut above_state = start_state;
        let mut y = start_y;
        while y > self.min_y {
            let below_state = world.block_state(wx, y - 1, wz);
            if is_edge_occluded(above_state, below_state) {
                return y;
            }
            above_state = below_state;
            y -= 1;
        }
        self.min_y
    }

    /// MC's `getLowestSourceY`: the lowest source Y for a column, or
    /// [`NEGATIVE_INFINITY`] if the column is fully transparent.
    #[inline]
    pub fn get_lowest_source_y(&self, local_x: usize, local_z: usize) -> i32 {
        let v = self.lowest[local_x + local_z * 16];
        self.extend_sources_below_world(v)
    }

    /// MC's `getHighestLowestSourceY`: the maximum lowest-source-Y across all
    /// 256 columns (used by `setLightEnabled` to bulk-fill upper sections).
    pub fn get_highest_lowest_source_y(&self) -> i32 {
        let max = self.lowest.iter().copied().max().unwrap_or(self.min_y);
        self.extend_sources_below_world(max)
    }

    /// MC's `extendSourcesBelowWorld`: map `min_y` → `NEGATIVE_INFINITY`.
    #[inline]
    fn extend_sources_below_world(&self, v: i32) -> i32 {
        if v == self.min_y { NEGATIVE_INFINITY } else { v }
    }
}

/// MC's `ChunkSkyLightSources.isEdgeOccluded`: the edge between `above` and
/// `below` blocks sky light if `below` has a non-zero lightBlock, or (in MC)
/// if the two blocks' face shapes together fully cover the contact face.
/// Metavox's simplified shape model makes the shape check always false
/// (matching `engine::shape_occludes`), so only the lightBlock test matters.
#[inline]
fn is_edge_occluded(_above: BlockState, below: BlockState) -> bool {
    optics_of(below.block_id).light_block != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::BlockId;
    use crate::light::engine::{LightLayer, LightWorld};
    use std::collections::HashMap;

    fn state(id: u16) -> BlockState {
        BlockState { block_id: BlockId(id), state_data: 0 }
    }

    struct ColumnWorld {
        blocks: HashMap<(i32, i32, i32), BlockState>,
    }

    impl ColumnWorld {
        fn new() -> Self {
            Self { blocks: HashMap::new() }
        }
        fn set(&mut self, x: i32, y: i32, z: i32, s: BlockState) {
            self.blocks.insert((x, y, z), s);
        }
    }

    impl LightWorld for ColumnWorld {
        fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
            self.blocks.get(&(x, y, z)).copied().unwrap_or(BlockState::AIR)
        }
        fn has_section(&self, _: i32, _: i32, _: i32) -> bool { true }
        fn light_on_in_column(&self, _: i32, _: i32) -> bool { true }
        fn set_light_enabled(&mut self, _: i32, _: i32, _: bool) {}
        fn get_stored_level(&self, _: LightLayer, _: i32, _: i32, _: i32) -> u8 { 0 }
        fn set_stored_level(&mut self, _: LightLayer, _: i32, _: i32, _: i32, _: u8) {}
        fn for_each_light_source(&self, _: i32, _: i32, _: &mut dyn FnMut(i32, i32, i32, BlockState)) {}
    }

    #[test]
    fn empty_chunk_all_negative_infinity() {
        let world = ColumnWorld::new();
        let mut sources = ChunkSkyLightSources::new(-65);
        sources.fill_from(&world, 0, 0, 320);
        for z in 0..16 {
            for x in 0..16 {
                assert_eq!(sources.get_lowest_source_y(x, z), NEGATIVE_INFINITY);
            }
        }
        assert_eq!(sources.get_highest_lowest_source_y(), NEGATIVE_INFINITY);
    }

    #[test]
    fn flat_terrain_finds_surface() {
        let mut world = ColumnWorld::new();
        // Stone floor at Y=64 across the whole chunk.
        for z in 0..16 {
            for x in 0..16 {
                world.set(x, 64, z, state(1));
            }
        }
        let mut sources = ChunkSkyLightSources::new(-65);
        sources.fill_from(&world, 0, 0, 320);
        // The edge (air at 65, stone at 64) is occluded → lowest source = 65.
        assert_eq!(sources.get_lowest_source_y(8, 8), 65);
        assert_eq!(sources.get_highest_lowest_source_y(), 65);
    }

    #[test]
    fn transparent_blocks_do_not_occlude() {
        let mut world = ColumnWorld::new();
        // Water at Y=64 (lightBlock=1 → occludes), air above.
        world.set(5, 64, 5, state(4));
        let mut sources = ChunkSkyLightSources::new(-65);
        sources.fill_from(&world, 0, 0, 320);
        assert_eq!(sources.get_lowest_source_y(5, 5), 65);
        // Neighboring column with no blocks stays fully transparent.
        assert_eq!(sources.get_lowest_source_y(6, 5), NEGATIVE_INFINITY);
    }

    #[test]
    fn update_raises_lowest_on_new_block() {
        let mut world = ColumnWorld::new();
        let mut sources = ChunkSkyLightSources::new(-65);
        sources.fill_from(&world, 0, 0, 320);
        assert_eq!(sources.get_lowest_source_y(3, 3), NEGATIVE_INFINITY);

        // Place stone at Y=100 → edge (air@101, stone@100) occludes → lowest=101.
        world.set(3, 100, 3, state(1));
        assert!(sources.update(&world, 3, 100, 3));
        assert_eq!(sources.get_lowest_source_y(3, 3), 101);
    }

    #[test]
    fn update_lowers_lowest_on_block_removal() {
        let mut world = ColumnWorld::new();
        world.set(3, 100, 3, state(1));
        world.set(3, 50, 3, state(1));
        let mut sources = ChunkSkyLightSources::new(-65);
        sources.fill_from(&world, 0, 0, 320);
        assert_eq!(sources.get_lowest_source_y(3, 3), 101);

        // Remove the top stone → scan finds the one at Y=50 → lowest=51.
        world.set(3, 100, 3, BlockState::AIR);
        assert!(sources.update(&world, 3, 100, 3));
        assert_eq!(sources.get_lowest_source_y(3, 3), 51);
    }

    #[test]
    fn update_ignores_changes_below_lowest() {
        let mut world = ColumnWorld::new();
        world.set(3, 100, 3, state(1));
        let mut sources = ChunkSkyLightSources::new(-65);
        sources.fill_from(&world, 0, 0, 320);
        assert_eq!(sources.get_lowest_source_y(3, 3), 101);

        // Change at Y=50 (well below 101) → no effect.
        world.set(3, 50, 3, state(1));
        assert!(!sources.update(&world, 3, 50, 3));
        assert_eq!(sources.get_lowest_source_y(3, 3), 101);
    }

    #[test]
    fn highest_lowest_tracks_maximum() {
        let mut world = ColumnWorld::new();
        world.set(0, 80, 0, state(1));
        world.set(5, 120, 5, state(1));
        let mut sources = ChunkSkyLightSources::new(-65);
        sources.fill_from(&world, 0, 0, 320);
        assert_eq!(sources.get_lowest_source_y(0, 0), 81);
        assert_eq!(sources.get_lowest_source_y(5, 5), 121);
        assert_eq!(sources.get_highest_lowest_source_y(), 121);
    }
}
