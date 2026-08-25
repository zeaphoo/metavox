//! Sky light propagation — MC's
//! `net.minecraft.world.level.lighting.SkyLightEngine`.
//!
//! A 1:1 translation of `SkyLightEngine.java`: `checkNode` consults the
//! per-chunk [`ChunkSkyLightSources`] to decide whether a position is a sky
//! source (level 15) or an interior cell; `propagateIncrease` /
//! `propagateDecrease` spread and remove light with the same opacity
//! attenuation as block light, plus an empty-section vertical fast path
//! (`propagateFromEmptySections`); `propagateLightSources` fills columns from
//! the top section down to the lowest source and enqueues horizontal spill at
//! column boundaries.

use crate::block::BlockState;
use crate::light::engine::{
    block_pos_as_long, block_to_section_coord, get_opacity, is_empty_shape, long_get_x,
    long_get_y, long_get_z, queue_entry, section_relative, section_to_block_coord,
    shape_occludes, Dir, LightEngine, LightEngineBehavior, LightLayer, LightQueues, LightWorld,
    PULL_LIGHT_IN_ENTRY,
};
use crate::light::sky_sources::{ChunkSkyLightSources, NEGATIVE_INFINITY};

/// MC's `REMOVE_TOP_SKY_SOURCE_ENTRY` = `decreaseAllDirections(15)`.
const REMOVE_TOP_SKY_SOURCE_ENTRY: u64 = queue_entry::decrease_all_directions(15);

/// MC's `REMOVE_SKY_SOURCE_ENTRY` = `decreaseSkipOneDirection(15, UP)`.
const REMOVE_SKY_SOURCE_ENTRY: u64 = queue_entry::decrease_skip_one_direction(15, Dir::Up);

/// MC's `ADD_SKY_SOURCE_ENTRY` = `increaseSkipOneDirection(15, false, UP)`.
const ADD_SKY_SOURCE_ENTRY: u64 = queue_entry::increase_skip_one_direction(15, false, Dir::Up);

/// MC's `SkyLightEngine.isSourceLevel`.
#[inline]
fn is_source_level(level: i32) -> bool {
    level == 15
}

/// The sky-light behaviour (MC's `SkyLightEngine`). Stateless.
pub struct SkyLightBehavior;

impl SkyLightBehavior {
    /// MC's `getLowestSourceY(x, z, default)`.
    fn get_lowest_source_y(world: &dyn LightWorld, x: i32, z: i32, default: i32) -> i32 {
        let cx = block_to_section_coord(x);
        let cz = block_to_section_coord(z);
        match world.sky_sources(cx, cz) {
            Some(sources) => {
                sources.get_lowest_source_y(section_relative(x) as usize, section_relative(z) as usize)
            }
            None => default,
        }
    }

    /// MC's `updateSourcesInColumn`.
    fn update_sources_in_column(
        queues: &mut LightQueues,
        world: &mut dyn LightWorld,
        x: i32,
        z: i32,
        lowest: i32,
    ) {
        let bottom_block_y = section_to_block_coord(world.bottom_section_y());
        Self::remove_sources_below(queues, world, x, z, lowest, bottom_block_y);
        Self::add_sources_above(queues, world, x, z, lowest, bottom_block_y);
    }

    /// MC's `removeSourcesBelow` (SkyLightEngine.java:306-331).
    fn remove_sources_below(
        queues: &mut LightQueues,
        world: &mut dyn LightWorld,
        x: i32,
        z: i32,
        lowest: i32,
        bottom_block_y: i32,
    ) {
        if lowest <= bottom_block_y {
            return;
        }
        let cx = block_to_section_coord(x);
        let cz = block_to_section_coord(z);
        let top_y = lowest - 1;

        let mut sy = block_to_section_coord(top_y);
        while world.has_light_data_at_or_below(sy) {
            if world.has_section(cx, sy, cz) {
                let section_bottom = section_to_block_coord(sy);
                let section_top = section_bottom + 15;

                let mut y = section_top.min(top_y);
                while y >= section_bottom {
                    let pos = block_pos_as_long(x, y, z);
                    if !is_source_level(world.get_stored_level(LightLayer::Sky, x, y, z) as i32) {
                        return;
                    }
                    world.set_stored_level(LightLayer::Sky, x, y, z, 0);
                    let entry = if y == lowest - 1 {
                        REMOVE_TOP_SKY_SOURCE_ENTRY
                    } else {
                        REMOVE_SKY_SOURCE_ENTRY
                    };
                    queues.enqueue_decrease(pos, entry);
                    y -= 1;
                }
            }
            sy -= 1;
        }
    }

    /// MC's `addSourcesAbove` (SkyLightEngine.java:333-359).
    fn add_sources_above(
        queues: &mut LightQueues,
        world: &mut dyn LightWorld,
        x: i32,
        z: i32,
        lowest: i32,
        bottom_block_y: i32,
    ) {
        let cx = block_to_section_coord(x);
        let cz = block_to_section_coord(z);
        let max_neighbor_lowest = {
            let n = Self::get_lowest_source_y(world, x - 1, z, NEGATIVE_INFINITY);
            let s = Self::get_lowest_source_y(world, x + 1, z, NEGATIVE_INFINITY);
            let w = Self::get_lowest_source_y(world, x, z - 1, NEGATIVE_INFINITY);
            let e = Self::get_lowest_source_y(world, x, z + 1, NEGATIVE_INFINITY);
            n.max(s).max(w).max(e)
        };
        let start_y = lowest.max(bottom_block_y);

        let mut sy = block_to_section_coord(start_y);
        while !world.is_above_data(cx, sy, cz) {
            if world.has_section(cx, sy, cz) {
                let section_bottom = section_to_block_coord(sy);
                let section_top = section_bottom + 15;

                let mut y = section_bottom.max(start_y);
                while y <= section_top {
                    let pos = block_pos_as_long(x, y, z);
                    if is_source_level(world.get_stored_level(LightLayer::Sky, x, y, z) as i32) {
                        return;
                    }
                    world.set_stored_level(LightLayer::Sky, x, y, z, 15);
                    if y < max_neighbor_lowest || y == lowest {
                        queues.enqueue_increase(pos, ADD_SKY_SOURCE_ENTRY);
                    }
                    y += 1;
                }
            }
            sy += 1;
        }
    }

    /// MC's `countEmptySectionsBelowIfAtBorder` (SkyLightEngine.java:435-463).
    fn count_empty_sections_below_if_at_border(world: &dyn LightWorld, pos: i64) -> i32 {
        let y = long_get_y(pos);
        if section_relative(y) != 0 {
            return 0;
        }
        let x = long_get_x(pos);
        let z = long_get_z(pos);
        let rx = section_relative(x);
        let rz = section_relative(z);
        if rx != 0 && rx != 15 && rz != 0 && rz != 15 {
            return 0;
        }
        let cx = block_to_section_coord(x);
        let sy = block_to_section_coord(y);
        let cz = block_to_section_coord(z);

        let mut count = 0i32;
        while !world.has_section(cx, sy - count - 1, cz)
            && world.has_light_data_at_or_below(sy - count - 1)
        {
            count += 1;
        }
        count
    }

    /// MC's `propagateFromEmptySections` (SkyLightEngine.java:465-503).
    fn propagate_from_empty_sections(
        queues: &mut LightQueues,
        world: &mut dyn LightWorld,
        pos: i64,
        direction: Dir,
        level: i32,
        increase: bool,
        empty_below: i32,
    ) {
        if empty_below == 0 {
            return;
        }
        let x = long_get_x(pos);
        let z = long_get_z(pos);
        if !crossed_section_edge(direction, section_relative(x), section_relative(z)) {
            return;
        }
        let y = long_get_y(pos);
        let cx = block_to_section_coord(x);
        let cz = block_to_section_coord(z);
        let mut sy = block_to_section_coord(y) - 1;
        let bottom_sy = sy - empty_below + 1;

        while sy >= bottom_sy {
            if !world.has_section(cx, sy, cz) {
                sy -= 1;
            } else {
                let section_bottom = section_to_block_coord(sy);
                for rel_y in (0..16).rev() {
                    let cell_y = section_bottom + rel_y;
                    let cell_pos = block_pos_as_long(x, cell_y, z);
                    if increase {
                        world.set_stored_level(LightLayer::Sky, x, cell_y, z, level as u8);
                        if level > 1 {
                            queues.enqueue_increase(
                                cell_pos,
                                queue_entry::increase_skip_one_direction(
                                    level as u8,
                                    true,
                                    direction.opposite(),
                                ),
                            );
                        }
                    } else {
                        world.set_stored_level(LightLayer::Sky, x, cell_y, z, 0);
                        queues.enqueue_decrease(
                            cell_pos,
                            queue_entry::decrease_skip_one_direction(
                                level as u8,
                                direction.opposite(),
                            ),
                        );
                    }
                }
                sy -= 1;
            }
        }
    }
}

/// MC's `crossedSectionEdge` (SkyLightEngine.java:505-526).
fn crossed_section_edge(direction: Dir, rel_x: i32, rel_z: i32) -> bool {
    match direction {
        Dir::North => rel_z == 15,
        Dir::South => rel_z == 0,
        Dir::West => rel_x == 15,
        Dir::East => rel_x == 0,
        _ => false,
    }
}

impl LightEngineBehavior for SkyLightBehavior {
    /// MC's `SkyLightEngine.checkNode` (SkyLightEngine.java:268-297).
    fn check_node(&mut self, queues: &mut LightQueues, world: &mut dyn LightWorld, pos: i64) {
        let x = long_get_x(pos);
        let y = long_get_y(pos);
        let z = long_get_z(pos);
        let sx = block_to_section_coord(x);
        let sy = block_to_section_coord(y);
        let sz = block_to_section_coord(z);

        let lowest = if world.light_on_in_column(sx, sz) {
            Self::get_lowest_source_y(world, x, z, i32::MAX)
        } else {
            i32::MAX
        };

        if lowest != i32::MAX {
            Self::update_sources_in_column(queues, world, x, z, lowest);
        }

        if world.has_section(sx, sy, sz) {
            let is_source = y >= lowest;
            if is_source {
                queues.enqueue_decrease(pos, REMOVE_SKY_SOURCE_ENTRY);
                queues.enqueue_increase(pos, ADD_SKY_SOURCE_ENTRY);
            } else {
                let stored = world.get_stored_level(LightLayer::Sky, x, y, z) as i32;
                if stored > 0 {
                    world.set_stored_level(LightLayer::Sky, x, y, z, 0);
                    queues.enqueue_decrease(pos, queue_entry::decrease_all_directions(stored as u8));
                } else {
                    queues.enqueue_decrease(pos, PULL_LIGHT_IN_ENTRY);
                }
            }
        }
    }

    /// MC's `SkyLightEngine.propagateIncrease` (SkyLightEngine.java:362-402).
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
        let mut src_state: Option<BlockState> = None;
        let empty_below = Self::count_empty_sections_below_if_at_border(world, pos);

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

            let stored = world.get_stored_level(LightLayer::Sky, nx, ny, nz) as i32;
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
                world.set_stored_level(LightLayer::Sky, nx, ny, nz, attenuated as u8);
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
                Self::propagate_from_empty_sections(
                    queues, world, block_pos_as_long(nx, ny, nz), direction, attenuated, true,
                    empty_below,
                );
            }
        }
    }

    /// MC's `SkyLightEngine.propagateDecrease` (SkyLightEngine.java:405-433).
    fn propagate_decrease(&mut self, queues: &mut LightQueues, world: &mut dyn LightWorld, pos: i64, entry: u64) {
        let from_level = queue_entry::get_from_level(entry) as i32;
        let px = long_get_x(pos);
        let py = long_get_y(pos);
        let pz = long_get_z(pos);
        let empty_below = Self::count_empty_sections_below_if_at_border(world, pos);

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

            let stored = world.get_stored_level(LightLayer::Sky, nx, ny, nz) as i32;
            if stored == 0 {
                continue;
            }

            let npos = block_pos_as_long(nx, ny, nz);
            if stored <= from_level - 1 {
                world.set_stored_level(LightLayer::Sky, nx, ny, nz, 0);
                queues.enqueue_decrease(
                    npos,
                    queue_entry::decrease_skip_one_direction(stored as u8, direction.opposite()),
                );
                Self::propagate_from_empty_sections(
                    queues, world, npos, direction, stored, false, empty_below,
                );
            } else {
                queues.enqueue_increase(
                    npos,
                    queue_entry::increase_only_one_direction(stored as u8, false, direction.opposite()),
                );
            }
        }
    }

    /// MC's `SkyLightEngine.propagateLightSources` (SkyLightEngine.java:551-607)
    /// combined with `setLightEnabled` (SkyLightEngine.java:529-548).
    fn propagate_light_sources(&mut self, queues: &mut LightQueues, world: &mut dyn LightWorld, cx: i32, cz: i32) {
        // The column may have been unloaded between being enqueued for light
        // and being processed (the render thread unloads far columns while the
        // light worker catches up). `top_section_y` then reports `i32::MAX`
        // for the missing column and the fill loops below would spin through
        // ~2^31 sections (≈50 s) — bail out instead.
        let top_sy = world.top_section_y(cx, cz);
        if top_sy == i32::MAX {
            return;
        }
        world.set_light_enabled(cx, cz, true);

        // --- setLightEnabled: bulk-fill empty upper sections with 15 ---------
        let highest_lowest = match world.sky_sources(cx, cz) {
            Some(s) => s.get_highest_lowest_source_y(),
            None => NEGATIVE_INFINITY,
        };
        // MC: highestLowest - 1 (wrapping). Guard against MIN underflow.
        let fill_bottom_sy = if highest_lowest == NEGATIVE_INFINITY {
            i32::MAX // nothing to bulk-fill
        } else {
            let section_y = block_to_section_coord(highest_lowest.wrapping_sub(1)) + 1;
            world.bottom_section_y().max(section_y)
        };
        {
            let mut sy = top_sy - 1;
            while sy >= fill_bottom_sy {
                if world.has_section(cx, sy, cz) {
                    world.fill_section_sky_if_empty(cx, sy, cz, 15);
                }
                sy -= 1;
            }
        }

        // --- propagateLightSources: column fill + horizontal spill -----------
        // Copy source data for center + 4 neighbours into local arrays to avoid
        // holding immutable borrows while mutating the world.
        let mut center = [NEGATIVE_INFINITY; 256];
        let mut north = [NEGATIVE_INFINITY; 256];
        let mut south = [NEGATIVE_INFINITY; 256];
        let mut west = [NEGATIVE_INFINITY; 256];
        let mut east = [NEGATIVE_INFINITY; 256];

        fn copy_sources(sources: Option<&ChunkSkyLightSources>, dst: &mut [i32; 256]) {
            if let Some(s) = sources {
                for z in 0..16usize {
                    for x in 0..16usize {
                        dst[x + z * 16] = s.get_lowest_source_y(x, z);
                    }
                }
            }
        }
        copy_sources(world.sky_sources(cx, cz), &mut center);
        copy_sources(world.sky_sources(cx, cz - 1), &mut north);
        copy_sources(world.sky_sources(cx, cz + 1), &mut south);
        copy_sources(world.sky_sources(cx - 1, cz), &mut west);
        copy_sources(world.sky_sources(cx + 1, cz), &mut east);

        let bottom_sy = world.bottom_section_y();
        let base_x = section_to_block_coord(cx);
        let base_z = section_to_block_coord(cz);

        let mut sy = top_sy - 1;
        while sy >= bottom_sy {
            if !world.has_section(cx, sy, cz) {
                sy -= 1;
                continue;
            }
            let section_bottom = section_to_block_coord(sy);
            let section_top = section_bottom + 15;
            let mut any_below_lowest = false;

            for z in 0..16usize {
                for x in 0..16usize {
                    let lowest = center[x + z * 16];
                    if lowest > section_top {
                        continue;
                    }

                    let n_lowest = if z == 0 { north[x + 15 * 16] } else { center[x + (z - 1) * 16] };
                    let s_lowest = if z == 15 { south[x] } else { center[x + (z + 1) * 16] };
                    let w_lowest = if x == 0 { west[15 + z * 16] } else { center[x - 1 + z * 16] };
                    let e_lowest = if x == 15 { east[z * 16] } else { center[x + 1 + z * 16] };
                    let max_neighbor = n_lowest.max(s_lowest).max(w_lowest).max(e_lowest);

                    let fill_bottom = section_bottom.max(lowest);
                    let mut y = section_top;
                    while y >= fill_bottom {
                        let wx = base_x + x as i32;
                        let wz = base_z + z as i32;
                        world.set_stored_level(LightLayer::Sky, wx, y, wz, 15);
                        if y == lowest || y < max_neighbor {
                            let pos = block_pos_as_long(wx, y, wz);
                            queues.enqueue_increase(
                                pos,
                                queue_entry::increase_sky_source_in_directions(
                                    y == lowest,
                                    y < n_lowest,
                                    y < s_lowest,
                                    y < w_lowest,
                                    y < e_lowest,
                                ),
                            );
                        }
                        y -= 1;
                    }

                    if lowest < section_bottom {
                        any_below_lowest = true;
                    }
                }
            }

            if !any_below_lowest {
                break;
            }
            sy -= 1;
        }
    }
}

/// The sky-light engine (MC's `SkyLightEngine`). A thin wrapper over the
/// shared [`LightEngine`] core.
pub struct SkyLightEngine(LightEngine<SkyLightBehavior>);

impl SkyLightEngine {
    pub fn new() -> Self {
        Self(LightEngine::new(LightLayer::Sky, SkyLightBehavior))
    }
}

impl std::ops::Deref for SkyLightEngine {
    type Target = LightEngine<SkyLightBehavior>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for SkyLightEngine {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::BlockId;
    use crate::light::sky_sources::ChunkSkyLightSources;
    use std::collections::{HashMap, HashSet};

    fn state(id: u16) -> BlockState {
        BlockState { block_id: BlockId(id), state_data: 0 }
    }

    /// A voxel world with explicit sections and per-chunk sky sources.
    struct SkyWorld {
        blocks: HashMap<(i32, i32, i32), BlockState>,
        sky: HashMap<(i32, i32, i32), u8>,
        sections: HashSet<(i32, i32, i32)>,
        lit_columns: HashSet<(i32, i32)>,
        sources: HashMap<(i32, i32), ChunkSkyLightSources>,
        /// Per-column top section Y + 1.
        top_sections: HashMap<(i32, i32), i32>,
        bottom_sy: i32,
    }

    impl SkyWorld {
        /// A world with sections stacked from `sy_min` to `sy_max` (inclusive)
        /// for every column in a 3×3 chunk grid centred on the origin.
        fn with_sections(sy_min: i32, sy_max: i32) -> Self {
            let mut sections = HashSet::new();
            for cx in -1..=1 {
                for cz in -1..=1 {
                    for sy in sy_min..=sy_max {
                        sections.insert((cx, sy, cz));
                    }
                }
            }
            Self {
                blocks: HashMap::new(),
                sky: HashMap::new(),
                sections,
                lit_columns: HashSet::new(),
                sources: HashMap::new(),
                top_sections: HashMap::new(),
                bottom_sy: sy_min,
            }
        }

        fn set_block(&mut self, x: i32, y: i32, z: i32, s: BlockState) {
            self.blocks.insert((x, y, z), s);
        }

        fn light(&self, x: i32, y: i32, z: i32) -> u8 {
            self.sky.get(&(x, y, z)).copied().unwrap_or(0)
        }

        /// Compute sky sources and top-section tracking for a chunk column.
        fn prepare_chunk(&mut self, cx: i32, cz: i32, top_y: i32) {
            let mut src = ChunkSkyLightSources::new(self.bottom_sy * 16 - 1);
            src.fill_from(self, cx, cz, top_y);
            self.sources.insert((cx, cz), src);

            // top_section_y = highest section with blocks + 1, or the highest
            // existing section + 1 if no blocks.
            let mut highest = self.bottom_sy;
            for sy in self.bottom_sy..=20 {
                if self.has_section(cx, sy, cz) {
                    highest = sy + 1;
                }
            }
            self.top_sections.insert((cx, cz), highest);
        }

        /// Incrementally update sky sources after a block change.
        fn update_sky_source(&mut self, x: i32, y: i32, z: i32) {
            let cx = block_to_section_coord(x);
            let cz = block_to_section_coord(z);
            if let Some(mut src) = self.sources.remove(&(cx, cz)) {
                src.update(self, x, y, z);
                self.sources.insert((cx, cz), src);
            }
        }
    }

    impl LightWorld for SkyWorld {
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
            assert_eq!(layer, LightLayer::Sky);
            self.light(x, y, z)
        }
        fn set_stored_level(&mut self, layer: LightLayer, x: i32, y: i32, z: i32, level: u8) {
            assert_eq!(layer, LightLayer::Sky);
            if level == 0 {
                self.sky.remove(&(x, y, z));
            } else {
                self.sky.insert((x, y, z), level);
            }
        }
        fn for_each_light_source(&self, _: i32, _: i32, _: &mut dyn FnMut(i32, i32, i32, BlockState)) {}

        fn sky_sources(&self, cx: i32, cz: i32) -> Option<&ChunkSkyLightSources> {
            self.sources.get(&(cx, cz))
        }
        fn top_section_y(&self, cx: i32, cz: i32) -> i32 {
            self.top_sections.get(&(cx, cz)).copied().unwrap_or(i32::MAX)
        }
        fn is_above_data(&self, cx: i32, sy: i32, cz: i32) -> bool {
            match self.top_sections.get(&(cx, cz)) {
                Some(&top) => sy >= top,
                None => true,
            }
        }
        fn has_light_data_at_or_below(&self, sy: i32) -> bool {
            sy >= self.bottom_sy
        }
        fn bottom_section_y(&self) -> i32 {
            self.bottom_sy
        }
        fn fill_section_sky_if_empty(&mut self, cx: i32, sy: i32, cz: i32, value: u8) {
            if !self.has_section(cx, sy, cz) {
                return;
            }
            let base_x = cx << 4;
            let base_y = sy << 4;
            let base_z = cz << 4;
            // Only fill if every cell in the section is currently 0 (empty).
            let any_lit = (0..16).any(|dy| {
                (0..16).any(|dz| {
                    (0..16).any(|dx| self.light(base_x + dx, base_y + dy, base_z + dz) != 0)
                })
            });
            if !any_lit {
                for dy in 0..16 {
                    for dz in 0..16 {
                        for dx in 0..16 {
                            self.sky.insert((base_x + dx, base_y + dy, base_z + dz), value);
                        }
                    }
                }
            }
        }
    }

    // --- Tests ----------------------------------------------------------------

    #[test]
    fn open_column_is_fully_lit() {
        // Sections 0..2 (Y 0..47), no blocks → every cell should be 15.
        let mut world = SkyWorld::with_sections(0, 2);
        world.prepare_chunk(0, 0, 48);

        let mut engine = SkyLightEngine::new();
        engine.propagate_light_sources(&mut world, 0, 0);
        engine.run_light_updates(&mut world);

        for y in 0..48 {
            assert_eq!(world.light(8, y, 8), 15, "open column at y={y}");
        }
    }

    #[test]
    fn cave_interior_is_dark() {
        // Sections 0..2 (Y 0..47). Stone ceiling at Y=40 across the chunk,
        // air below. Cells below the ceiling should be dark.
        let mut world = SkyWorld::with_sections(0, 2);
        for z in 0..16 {
            for x in 0..16 {
                world.set_block(x, 40, z, state(1)); // stone
            }
        }
        world.prepare_chunk(0, 0, 48);

        let mut engine = SkyLightEngine::new();
        engine.propagate_light_sources(&mut world, 0, 0);
        engine.run_light_updates(&mut world);

        // Above the ceiling: lit.
        assert_eq!(world.light(8, 41, 8), 15);
        assert_eq!(world.light(8, 47, 8), 15);
        // The ceiling block itself and below: dark (stone opacity 15).
        assert_eq!(world.light(8, 40, 8), 0);
        assert_eq!(world.light(8, 39, 8), 0);
        assert_eq!(world.light(8, 20, 8), 0);
        assert_eq!(world.light(8, 0, 8), 0);
    }

    #[test]
    fn light_attenuates_through_transparent_blocks() {
        // A single water block (lightBlock=1) in an otherwise open column.
        let mut world = SkyWorld::with_sections(0, 2);
        world.set_block(8, 20, 8, state(4)); // water
        world.prepare_chunk(0, 0, 48);

        let mut engine = SkyLightEngine::new();
        engine.propagate_light_sources(&mut world, 0, 0);
        engine.run_light_updates(&mut world);

        assert_eq!(world.light(8, 21, 8), 15); // above water
        assert_eq!(world.light(8, 20, 8), 14); // water: 15 - 1
        // Below water: vertical path gives 13, but horizontal spill from
        // adjacent open columns (15 - 1 air opacity = 14) wins.
        assert_eq!(world.light(8, 19, 8), 14);
    }

    #[test]
    fn horizontal_spill_around_obstacle() {
        // Stone wall at x=8 spanning Y=0..47, z=0..15. West side open, east
        // side should receive spill light that routes over/around the wall.
        let mut world = SkyWorld::with_sections(0, 2);
        for y in 0..48 {
            for z in 0..16 {
                world.set_block(8, y, z, state(1));
            }
        }
        world.prepare_chunk(0, 0, 48);

        let mut engine = SkyLightEngine::new();
        engine.propagate_light_sources(&mut world, 0, 0);
        engine.run_light_updates(&mut world);

        // West of wall: fully lit (open sky).
        assert_eq!(world.light(7, 30, 8), 15);
        // The wall itself: dark (stone opacity 15 blocks all light).
        assert_eq!(world.light(8, 30, 8), 0);
        // East of wall: also open to the sky (no blocks above x=9), so fully
        // lit from above. The wall blocks horizontal spill from west, but the
        // east column has its own sky source.
        assert_eq!(world.light(9, 30, 8), 15);
    }

    #[test]
    fn removing_ceiling_lights_cave() {
        let mut world = SkyWorld::with_sections(0, 2);
        for z in 0..16 {
            for x in 0..16 {
                world.set_block(x, 40, z, state(1));
            }
        }
        world.prepare_chunk(0, 0, 48);

        let mut engine = SkyLightEngine::new();
        engine.propagate_light_sources(&mut world, 0, 0);
        engine.run_light_updates(&mut world);
        assert_eq!(world.light(8, 20, 8), 0);

        // Remove a 1×1 hole in the ceiling.
        world.set_block(8, 40, 8, BlockState::AIR);
        world.update_sky_source(8, 40, 8);
        engine.check_block(8, 40, 8);
        // Also check neighbours so light can spread.
        for dy in -1..=1 {
            engine.check_block(8, 40 + dy, 8);
        }
        engine.run_light_updates(&mut world);

        // Light should now reach below the hole. The column has no remaining
        // occluder, so it is fully transparent and every cell is a source.
        assert_eq!(world.light(8, 40, 8), 15);
        assert_eq!(world.light(8, 39, 8), 15);
        assert_eq!(world.light(8, 20, 8), 15);
    }

    #[test]
    fn cross_section_propagation() {
        // Light should propagate across section boundaries.
        let mut world = SkyWorld::with_sections(0, 3);
        // Stone floor at Y=16 (section boundary) with a gap at (8,16,8).
        for z in 0..16 {
            for x in 0..16 {
                if x != 8 || z != 8 {
                    world.set_block(x, 16, z, state(1));
                }
            }
        }
        world.prepare_chunk(0, 0, 64);

        let mut engine = SkyLightEngine::new();
        engine.propagate_light_sources(&mut world, 0, 0);
        engine.run_light_updates(&mut world);

        // Above the floor: lit.
        assert_eq!(world.light(8, 17, 8), 15);
        // Through the gap: the column has no occluder, so it is fully
        // transparent and every cell is a sky source (15).
        assert_eq!(world.light(8, 16, 8), 15);
        assert_eq!(world.light(8, 15, 8), 15);
        // The solid floor blocks light in other columns.
        assert_eq!(world.light(7, 16, 8), 0);
        // Below the floor next to the gap: light spills horizontally from
        // the gap column (15 - 1 air opacity = 14).
        assert_eq!(world.light(7, 15, 8), 14);
    }

    #[test]
    fn data_above_top_section_reads_as_source() {
        // propagate_light_sources should fill all sections up to top_section_y.
        let mut world = SkyWorld::with_sections(0, 2);
        world.prepare_chunk(0, 0, 48);

        let mut engine = SkyLightEngine::new();
        engine.propagate_light_sources(&mut world, 0, 0);
        engine.run_light_updates(&mut world);

        // The top section (sy=2, Y 32..47) should be fully lit.
        assert_eq!(world.light(0, 47, 0), 15);
        assert_eq!(world.light(15, 32, 15), 15);
    }

    #[test]
    fn check_block_without_sources_is_safe() {
        // A world with no sky sources prepared — check_block should not panic.
        let mut world = SkyWorld::with_sections(0, 1);
        world.set_light_enabled(0, 0, true);

        let mut engine = SkyLightEngine::new();
        engine.check_block(8, 8, 8);
        engine.run_light_updates(&mut world);
        // No sources → lowest = MAX → treated as non-source → PULL_LIGHT_IN.
        assert_eq!(world.light(8, 8, 8), 0);
    }
}
