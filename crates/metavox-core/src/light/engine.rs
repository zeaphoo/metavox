//! Two-phase BFS light propagation core — MC's
//! `net.minecraft.world.level.lighting.LightEngine`.
//!
//! MC 1.21.11 propagates light with a two-phase breadth-first search: first all
//! pending *decreases* are drained, then all pending *increases*. There is no
//! priority queue and no per-tick budget — `runLightUpdates` drains both queues
//! completely (LightEngine.java:137-154).
//!
//! This module implements the layer-agnostic machinery: the `QueueEntry` bit
//! encoding, the FIFO queues, the `run_light_updates` driver, and the shared
//! opacity/shape helpers. The concrete block/sky behaviour
//! (`check_node`/`propagate_increase`/`propagate_decrease`) is supplied via the
//! [`LightEngineBehavior`] trait (see `block_engine`/`sky_engine`).
//!
//! Storage differs from MC: light lives in each `ChunkSection`'s `DataLayer`s
//! rather than a separate double-buffered `SectionStorage`. The algorithm is
//! unchanged; the [`LightWorld`] trait abstracts the storage access.

use std::collections::{HashSet, VecDeque};

use crate::block::BlockState;
use crate::light::optics::optics_of;
use crate::light::sky_sources::ChunkSkyLightSources;

/// MC's `LightEngine.MAX_LEVEL`.
pub const MAX_LEVEL: u8 = 15;

/// MC's `LightEngine.PULL_LIGHT_IN_ENTRY` = `decreaseAllDirections(1)`.
pub const PULL_LIGHT_IN_ENTRY: u64 = queue_entry::decrease_all_directions(1);

/// The two light layers (MC's `LightLayer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LightLayer {
    Sky,
    Block,
}

/// MC's `Direction` in ordinal order (DOWN=0, UP=1, NORTH=2, SOUTH=3, WEST=4,
/// EAST=5). The ordinal is significant: `QueueEntry` direction bits are
/// `1 << (ordinal + 4)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl Dir {
    /// MC's `Direction.values()` order.
    pub const ALL: [Dir; 6] = [Dir::Down, Dir::Up, Dir::North, Dir::South, Dir::West, Dir::East];

    #[inline]
    pub const fn ordinal(self) -> usize {
        self as usize
    }

    /// Unit offset (dx, dy, dz) — MC's `Direction.getStepX/Y/Z`.
    #[inline]
    pub const fn offset(self) -> (i32, i32, i32) {
        match self {
            Dir::Down => (0, -1, 0),
            Dir::Up => (0, 1, 0),
            Dir::North => (0, 0, -1),
            Dir::South => (0, 0, 1),
            Dir::West => (-1, 0, 0),
            Dir::East => (1, 0, 0),
        }
    }

    /// MC's `Direction.getOpposite`.
    #[inline]
    pub const fn opposite(self) -> Dir {
        match self {
            Dir::Down => Dir::Up,
            Dir::Up => Dir::Down,
            Dir::North => Dir::South,
            Dir::South => Dir::North,
            Dir::West => Dir::East,
            Dir::East => Dir::West,
        }
    }
}

// --- BlockPos packing (MC `BlockPos.asLong` / `getX/getY/getZ`) -------------

/// MC's `BlockPos.asLong`: x in bits 38-63 (26 bits), z in bits 12-37
/// (26 bits), y in bits 0-11 (12 bits).
#[inline]
pub const fn block_pos_as_long(x: i32, y: i32, z: i32) -> i64 {
    (((x as i64) & 0x3FF_FFFF) << 38) | (((z as i64) & 0x3FF_FFFF) << 12) | ((y as i64) & 0xFFF)
}

#[inline]
pub const fn long_get_x(i: i64) -> i32 {
    (i >> 38) as i32
}

#[inline]
pub const fn long_get_y(i: i64) -> i32 {
    (i << 52 >> 52) as i32
}

#[inline]
pub const fn long_get_z(i: i64) -> i32 {
    (i << 26 >> 38) as i32
}

/// MC's `SectionPos.blockToSectionCoord`: floor-divide by 16.
#[inline]
pub const fn block_to_section_coord(i: i32) -> i32 {
    i >> 4
}

/// MC's `SectionPos.sectionRelative`: low 4 bits (0..=15, also for negatives).
#[inline]
pub const fn section_relative(i: i32) -> i32 {
    i & 15
}

/// MC's `SectionPos.sectionToBlockCoord`: `i << 4`.
#[inline]
pub const fn section_to_block_coord(i: i32) -> i32 {
    i << 4
}

// --- QueueEntry bit encoding (MC `LightEngine.QueueEntry`) ------------------

pub mod queue_entry {
    use super::Dir;

    pub const LEVEL_MASK: u64 = 15;
    pub const DIRECTIONS_MASK: u64 = 1008;
    pub const FLAG_FROM_EMPTY_SHAPE: u64 = 1024;
    pub const FLAG_INCREASE_FROM_EMISSION: u64 = 2048;

    #[inline]
    const fn with_level(i: u64, level: u64) -> u64 {
        (i & !LEVEL_MASK) | (level & LEVEL_MASK)
    }

    #[inline]
    const fn with_direction(i: u64, d: Dir) -> u64 {
        i | (1u64 << (d.ordinal() + 4))
    }

    #[inline]
    const fn without_direction(i: u64, d: Dir) -> u64 {
        i & !(1u64 << (d.ordinal() + 4))
    }

    /// MC's `decreaseAllDirections`.
    #[inline]
    pub const fn decrease_all_directions(level: u8) -> u64 {
        with_level(DIRECTIONS_MASK, level as u64)
    }

    /// MC's `decreaseSkipOneDirection`.
    #[inline]
    pub const fn decrease_skip_one_direction(level: u8, d: Dir) -> u64 {
        with_level(without_direction(DIRECTIONS_MASK, d), level as u64)
    }

    /// MC's `increaseLightFromEmission`.
    #[inline]
    pub const fn increase_light_from_emission(level: u8, from_empty: bool) -> u64 {
        let mut j = DIRECTIONS_MASK | FLAG_INCREASE_FROM_EMISSION;
        if from_empty {
            j |= FLAG_FROM_EMPTY_SHAPE;
        }
        with_level(j, level as u64)
    }

    /// MC's `increaseSkipOneDirection`.
    #[inline]
    pub const fn increase_skip_one_direction(level: u8, from_empty: bool, d: Dir) -> u64 {
        let mut j = without_direction(DIRECTIONS_MASK, d);
        if from_empty {
            j |= FLAG_FROM_EMPTY_SHAPE;
        }
        with_level(j, level as u64)
    }

    /// MC's `increaseOnlyOneDirection`.
    #[inline]
    pub const fn increase_only_one_direction(level: u8, from_empty: bool, d: Dir) -> u64 {
        let mut j = 0u64;
        if from_empty {
            j |= FLAG_FROM_EMPTY_SHAPE;
        }
        j = with_direction(j, d);
        with_level(j, level as u64)
    }

    /// MC's `increaseSkySourceInDirections` (never includes UP).
    #[inline]
    pub const fn increase_sky_source_in_directions(
        down: bool,
        north: bool,
        south: bool,
        west: bool,
        east: bool,
    ) -> u64 {
        let mut i = with_level(0, 15);
        if down {
            i = with_direction(i, Dir::Down);
        }
        if north {
            i = with_direction(i, Dir::North);
        }
        if south {
            i = with_direction(i, Dir::South);
        }
        if west {
            i = with_direction(i, Dir::West);
        }
        if east {
            i = with_direction(i, Dir::East);
        }
        i
    }

    #[inline]
    pub const fn get_from_level(i: u64) -> u8 {
        (i & LEVEL_MASK) as u8
    }

    #[inline]
    pub const fn is_from_empty_shape(i: u64) -> bool {
        (i & FLAG_FROM_EMPTY_SHAPE) != 0
    }

    #[inline]
    pub const fn is_increase_from_emission(i: u64) -> bool {
        (i & FLAG_INCREASE_FROM_EMISSION) != 0
    }

    #[inline]
    pub const fn should_propagate_in_direction(i: u64, d: Dir) -> bool {
        (i & (1u64 << (d.ordinal() + 4))) != 0
    }
}

// --- Opacity / shape helpers (MC `LightEngine` statics) ---------------------

/// MC's `LightEngine.getOpacity`: `max(1, lightBlock)`.
#[inline]
pub fn get_opacity(state: BlockState) -> i32 {
    (optics_of(state.block_id).light_block as i32).max(1)
}

/// MC's `LightEngine.isEmptyShape`: `!canOcclude || !useShapeForLightOcclusion`.
#[inline]
pub fn is_empty_shape(state: BlockState) -> bool {
    let o = optics_of(state.block_id);
    !o.can_occlude || !o.use_shape_for_light_occlusion
}

/// MC's `LightEngine.shapeOccludes`.
///
/// Simplified shape model: in MC only blocks with `useShapeForLightOcclusion`
/// (the snow layer, among metavox's blocks) contribute a non-empty face
/// occlusion shape, and its partial-height face never fully covers the unit
/// square, so this returns `false` for every metavox block. Opaque full cubes
/// block light through opacity (`light_block = 15`) rather than shape, matching
/// MC where they have `useShapeForLightOcclusion = false`.
pub fn shape_occludes(_src: BlockState, _dst: BlockState, _dir: Dir) -> bool {
    false
}

// --- World access ------------------------------------------------------------

/// Block + light-storage access for the engine (MC's `LightChunkGetter` plus
/// the `LayerLightSectionStorage` data accessors). The concrete world owns the
/// per-section `DataLayer`s.
pub trait LightWorld {
    /// Block state at a world position (out-of-range reads as air).
    fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState;

    /// MC's `storingLightForSection`: does this section exist and hold light.
    fn has_section(&self, sx: i32, sy: i32, sz: i32) -> bool;

    /// MC's `lightOnInSection` (per-column): has the chunk's light been enabled.
    fn light_on_in_column(&self, cx: i32, cz: i32) -> bool;

    /// MC's `setLightEnabled`: mark a column's light as enabled/disabled.
    fn set_light_enabled(&mut self, cx: i32, cz: i32, enabled: bool);

    /// Read the stored light level for `layer` at a world position.
    fn get_stored_level(&self, layer: LightLayer, x: i32, y: i32, z: i32) -> u8;

    /// Write the stored light level for `layer` at a world position.
    fn set_stored_level(&mut self, layer: LightLayer, x: i32, y: i32, z: i32, level: u8);

    /// MC's `findBlockLightSources`: visit every block in the column whose
    /// `lightEmission > 0`.
    fn for_each_light_source(&self, cx: i32, cz: i32, f: &mut dyn FnMut(i32, i32, i32, BlockState));

    // --- Sky-light-specific accessors ----------------------------------------
    // Default implementations are safe no-ops so that block-light-only worlds
    // (and the block-engine tests) need not provide them.

    /// Per-chunk sky light source tracking (MC's
    /// `LightChunk.getSkyLightSources`). `None` if the chunk has no sources
    /// computed yet (treated as fully transparent by the sky engine).
    fn sky_sources(&self, _cx: i32, _cz: i32) -> Option<&ChunkSkyLightSources> {
        None
    }

    /// The highest section Y that stores sky light data for this column, plus
    /// one (MC's `SkyLightSectionStorage.getTopSectionY`). Sections at or above
    /// this Y are "above data" and read as sky light 15.
    fn top_section_y(&self, _cx: i32, _cz: i32) -> i32 {
        i32::MAX
    }

    /// Whether the section `(cx, sy, cz)` is above the sky light data region
    /// (MC's `SkyLightSectionStorage.isAboveData`).
    fn is_above_data(&self, _cx: i32, _sy: i32, _cz: i32) -> bool {
        true
    }

    /// Whether any section at or below section-Y `sy` stores sky light data
    /// (MC's `SkyLightSectionStorage.hasLightDataAtOrBelow`).
    fn has_light_data_at_or_below(&self, _sy: i32) -> bool {
        false
    }

    /// The global minimum section Y that could store sky light data (MC's
    /// `SkyLightSectionStorage.getBottomSectionY`).
    fn bottom_section_y(&self) -> i32 {
        0
    }

    /// Fill the section's sky light `DataLayer` with `value` if it is
    /// currently empty (MC's `DataLayer.fill(15)` in `setLightEnabled`).
    fn fill_section_sky_if_empty(&mut self, _cx: i32, _sy: i32, _cz: i32, _value: u8) {}
}

// --- Queues + behaviour ------------------------------------------------------

/// The two FIFO work queues (MC's `decreaseQueue` / `increaseQueue`, each a
/// `LongArrayFIFOQueue` of `(pos, entry)` pairs).
#[derive(Default)]
pub struct LightQueues {
    pub decrease_queue: VecDeque<(i64, u64)>,
    pub increase_queue: VecDeque<(i64, u64)>,
}

impl LightQueues {
    /// MC's `enqueueDecrease`.
    #[inline]
    pub fn enqueue_decrease(&mut self, pos: i64, entry: u64) {
        self.decrease_queue.push_back((pos, entry));
    }

    /// MC's `enqueueIncrease`.
    #[inline]
    pub fn enqueue_increase(&mut self, pos: i64, entry: u64) {
        self.increase_queue.push_back((pos, entry));
    }
}

/// The layer-specific behaviour (MC's abstract `checkNode` /
/// `propagateIncrease` / `propagateDecrease`).
pub trait LightEngineBehavior {
    fn check_node(&mut self, queues: &mut LightQueues, world: &mut dyn LightWorld, pos: i64);

    fn propagate_increase(
        &mut self,
        queues: &mut LightQueues,
        world: &mut dyn LightWorld,
        pos: i64,
        entry: u64,
        from_level: u8,
    );

    fn propagate_decrease(&mut self, queues: &mut LightQueues, world: &mut dyn LightWorld, pos: i64, entry: u64);

    /// MC's `propagateLightSources`: enable the column's light and seed the
    /// queue from every light source in the chunk (called on chunk load).
    fn propagate_light_sources(&mut self, queues: &mut LightQueues, world: &mut dyn LightWorld, cx: i32, cz: i32);
}

/// The shared engine core (MC's `LightEngine`): owns `blockNodesToCheck` and
/// the two queues, and drives `runLightUpdates`.
pub struct LightEngine<B: LightEngineBehavior> {
    layer: LightLayer,
    behavior: B,
    block_nodes_to_check: HashSet<i64>,
    queues: LightQueues,
}

impl<B: LightEngineBehavior> LightEngine<B> {
    pub fn new(layer: LightLayer, behavior: B) -> Self {
        Self {
            layer,
            behavior,
            block_nodes_to_check: HashSet::new(),
            queues: LightQueues::default(),
        }
    }

    /// MC's `checkBlock`: record a position to re-evaluate.
    pub fn check_block(&mut self, x: i32, y: i32, z: i32) {
        self.block_nodes_to_check.insert(block_pos_as_long(x, y, z));
    }

    /// MC's `hasLightWork` (ignoring storage inconsistencies, which metavox's
    /// storage model does not have).
    pub fn has_light_work(&self) -> bool {
        !self.block_nodes_to_check.is_empty()
            || !self.queues.decrease_queue.is_empty()
            || !self.queues.increase_queue.is_empty()
    }

    /// MC's `runLightUpdates`: check all pending block nodes, then drain the
    /// decrease queue and then the increase queue. Returns the number of queue
    /// entries processed. No budget — drains everything.
    pub fn run_light_updates(&mut self, world: &mut dyn LightWorld) -> usize {
        let nodes: Vec<i64> = self.block_nodes_to_check.iter().copied().collect();
        for pos in nodes {
            self.behavior.check_node(&mut self.queues, world, pos);
        }
        self.block_nodes_to_check.clear();

        let mut count = 0;
        count += self.propagate_decreases(world);
        count += self.propagate_increases(world);
        count
    }

    /// MC's `propagateLightSources` (delegates to the layer-specific behavior).
    pub fn propagate_light_sources(&mut self, world: &mut dyn LightWorld, cx: i32, cz: i32) {
        self.behavior.propagate_light_sources(&mut self.queues, world, cx, cz);
    }

    /// MC's `propagateDecreases`.
    fn propagate_decreases(&mut self, world: &mut dyn LightWorld) -> usize {
        let mut i = 0;
        while let Some((pos, entry)) = self.queues.decrease_queue.pop_front() {
            i += 1;
            self.behavior.propagate_decrease(&mut self.queues, world, pos, entry);
        }
        i
    }

    /// MC's `propagateIncreases`.
    fn propagate_increases(&mut self, world: &mut dyn LightWorld) -> usize {
        let mut i = 0;
        while let Some((pos, entry)) = self.queues.increase_queue.pop_front() {
            i += 1;
            let x = long_get_x(pos);
            let y = long_get_y(pos);
            let z = long_get_z(pos);
            let mut stored = world.get_stored_level(self.layer, x, y, z) as i32;
            let from_level = queue_entry::get_from_level(entry) as i32;

            if queue_entry::is_increase_from_emission(entry) && stored < from_level {
                world.set_stored_level(self.layer, x, y, z, from_level as u8);
                stored = from_level;
            }

            if stored == from_level {
                self.behavior
                    .propagate_increase(&mut self.queues, world, pos, entry, stored as u8);
            }
        }
        i
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::BlockId;

    fn state(id: u16) -> BlockState {
        BlockState { block_id: BlockId(id), state_data: 0 }
    }

    // --- Dir ---

    #[test]
    fn dir_ordinals_match_mc() {
        assert_eq!(Dir::Down.ordinal(), 0);
        assert_eq!(Dir::Up.ordinal(), 1);
        assert_eq!(Dir::North.ordinal(), 2);
        assert_eq!(Dir::South.ordinal(), 3);
        assert_eq!(Dir::West.ordinal(), 4);
        assert_eq!(Dir::East.ordinal(), 5);
        assert_eq!(Dir::ALL.len(), 6);
    }

    #[test]
    fn dir_offsets_and_opposites() {
        assert_eq!(Dir::Down.offset(), (0, -1, 0));
        assert_eq!(Dir::Up.offset(), (0, 1, 0));
        assert_eq!(Dir::North.offset(), (0, 0, -1));
        assert_eq!(Dir::South.offset(), (0, 0, 1));
        assert_eq!(Dir::West.offset(), (-1, 0, 0));
        assert_eq!(Dir::East.offset(), (1, 0, 0));
        for d in Dir::ALL {
            assert_eq!(d.opposite().opposite(), d);
        }
        assert_eq!(Dir::Down.opposite(), Dir::Up);
        assert_eq!(Dir::North.opposite(), Dir::South);
        assert_eq!(Dir::West.opposite(), Dir::East);
    }

    // --- BlockPos packing ---

    #[test]
    fn block_pos_roundtrip() {
        for &(x, y, z) in &[(0, 0, 0), (1, 2, 3), (-5, 64, -7), (123, -64, -456), (1000, 319, -1000)] {
            let l = block_pos_as_long(x, y, z);
            assert_eq!(long_get_x(l), x, "x mismatch for ({x},{y},{z})");
            assert_eq!(long_get_y(l), y, "y mismatch for ({x},{y},{z})");
            assert_eq!(long_get_z(l), z, "z mismatch for ({x},{y},{z})");
        }
    }

    #[test]
    fn block_pos_matches_mc_golden() {
        // MC: asLong packs x<<38 | z<<12 | y (masked).
        let l = block_pos_as_long(1, 2, 3);
        assert_eq!(l, (1i64 << 38) | (3i64 << 12) | 2);
    }

    #[test]
    fn section_coord_floor_divides() {
        assert_eq!(block_to_section_coord(0), 0);
        assert_eq!(block_to_section_coord(15), 0);
        assert_eq!(block_to_section_coord(16), 1);
        assert_eq!(block_to_section_coord(-1), -1);
        assert_eq!(block_to_section_coord(-16), -1);
        assert_eq!(block_to_section_coord(-17), -2);
    }

    #[test]
    fn section_relative_is_low_bits() {
        assert_eq!(section_relative(0), 0);
        assert_eq!(section_relative(15), 15);
        assert_eq!(section_relative(16), 0);
        assert_eq!(section_relative(-1), 15);
        assert_eq!(section_relative(-17), 15);
    }

    // --- QueueEntry bit encoding (golden values) ---

    #[test]
    fn decrease_all_directions_bits() {
        // All six direction bits (0b111111 << 4 = 1008) + level.
        assert_eq!(queue_entry::decrease_all_directions(1), 1008 | 1);
        assert_eq!(queue_entry::decrease_all_directions(15), 1008 | 15);
        assert_eq!(queue_entry::decrease_all_directions(0), 1008);
    }

    #[test]
    fn decrease_skip_one_direction_bits() {
        // Skip UP (ordinal 1 -> bit 5 = 32).
        let e = queue_entry::decrease_skip_one_direction(15, Dir::Up);
        assert_eq!(e, (1008 & !32) | 15);
        assert!(!queue_entry::should_propagate_in_direction(e, Dir::Up));
        for d in [Dir::Down, Dir::North, Dir::South, Dir::West, Dir::East] {
            assert!(queue_entry::should_propagate_in_direction(e, d));
        }
        assert_eq!(queue_entry::get_from_level(e), 15);
    }

    #[test]
    fn increase_light_from_emission_bits() {
        // All directions + emission flag (+ empty-shape flag).
        let e = queue_entry::increase_light_from_emission(14, false);
        assert_eq!(e, 1008 | 2048 | 14);
        assert!(queue_entry::is_increase_from_emission(e));
        assert!(!queue_entry::is_from_empty_shape(e));
        assert_eq!(queue_entry::get_from_level(e), 14);

        let e2 = queue_entry::increase_light_from_emission(15, true);
        assert_eq!(e2, 1008 | 2048 | 1024 | 15);
        assert!(queue_entry::is_from_empty_shape(e2));
    }

    #[test]
    fn increase_skip_one_direction_bits() {
        // Skip the direction we came from (e.g. DOWN, ordinal 0 -> bit 4 = 16).
        let e = queue_entry::increase_skip_one_direction(13, true, Dir::Down);
        assert_eq!(e, (1008 & !16) | 1024 | 13);
        assert!(!queue_entry::should_propagate_in_direction(e, Dir::Down));
        assert!(queue_entry::should_propagate_in_direction(e, Dir::Up));
        assert!(queue_entry::is_from_empty_shape(e));
        assert!(!queue_entry::is_increase_from_emission(e));
    }

    #[test]
    fn increase_only_one_direction_bits() {
        let e = queue_entry::increase_only_one_direction(7, false, Dir::East);
        // Only EAST bit (ordinal 5 -> bit 9 = 512) + level 7.
        assert_eq!(e, 512 | 7);
        assert!(queue_entry::should_propagate_in_direction(e, Dir::East));
        for d in [Dir::Down, Dir::Up, Dir::North, Dir::South, Dir::West] {
            assert!(!queue_entry::should_propagate_in_direction(e, d));
        }
    }

    #[test]
    fn increase_sky_source_in_directions_bits() {
        // Level forced to 15, UP never set.
        let e = queue_entry::increase_sky_source_in_directions(true, true, false, false, true);
        assert_eq!(queue_entry::get_from_level(e), 15);
        assert!(queue_entry::should_propagate_in_direction(e, Dir::Down));
        assert!(queue_entry::should_propagate_in_direction(e, Dir::North));
        assert!(queue_entry::should_propagate_in_direction(e, Dir::East));
        assert!(!queue_entry::should_propagate_in_direction(e, Dir::South));
        assert!(!queue_entry::should_propagate_in_direction(e, Dir::West));
        assert!(!queue_entry::should_propagate_in_direction(e, Dir::Up));
    }

    #[test]
    fn pull_light_in_entry_is_decrease_all_dirs_1() {
        // MC: PULL_LIGHT_IN_ENTRY = decreaseAllDirections(1).
        assert_eq!(queue_entry::decrease_all_directions(1), 1008 | 1);
    }

    // --- Opacity / shape helpers ---

    #[test]
    fn get_opacity_clamps_to_one() {
        assert_eq!(get_opacity(state(0)), 1); // air: lightBlock 0 -> 1
        assert_eq!(get_opacity(state(1)), 15); // stone
        assert_eq!(get_opacity(state(4)), 1); // water
        assert_eq!(get_opacity(state(32)), 1); // leaves
    }

    #[test]
    fn is_empty_shape_matches_mc() {
        assert!(is_empty_shape(state(0))); // air: !canOcclude
        assert!(is_empty_shape(state(1))); // stone: canOcclude but !useShape
        assert!(is_empty_shape(state(4))); // water: !canOcclude
        assert!(is_empty_shape(state(32))); // leaves: !canOcclude
        // snow layer: canOcclude && useShape -> non-empty
        assert!(!is_empty_shape(state(70)));
    }

    #[test]
    fn shape_occludes_is_false_for_all_blocks() {
        for a in [0u16, 1, 4, 32, 70] {
            for b in [0u16, 1, 4, 32, 70] {
                for d in Dir::ALL {
                    assert!(!shape_occludes(state(a), state(b), d));
                }
            }
        }
    }

    // --- Engine core: FIFO + two-phase driver ---

    /// A minimal in-memory world for exercising the engine core.
    struct TestWorld {
        // Sparse map of (x,y,z) -> (block, sky, block_light)
        blocks: std::collections::HashMap<(i32, i32, i32), BlockState>,
        sky: std::collections::HashMap<(i32, i32, i32), u8>,
        block_light: std::collections::HashMap<(i32, i32, i32), u8>,
        sections: HashSet<(i32, i32, i32)>,
        lit_columns: HashSet<(i32, i32)>,
    }

    impl TestWorld {
        fn new() -> Self {
            Self {
                blocks: Default::default(),
                sky: Default::default(),
                block_light: Default::default(),
                sections: Default::default(),
                lit_columns: Default::default(),
            }
        }
    }

    impl LightWorld for TestWorld {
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
            let map = match layer {
                LightLayer::Sky => &self.sky,
                LightLayer::Block => &self.block_light,
            };
            map.get(&(x, y, z)).copied().unwrap_or(0)
        }
        fn set_stored_level(&mut self, layer: LightLayer, x: i32, y: i32, z: i32, level: u8) {
            let map = match layer {
                LightLayer::Sky => &mut self.sky,
                LightLayer::Block => &mut self.block_light,
            };
            map.insert((x, y, z), level);
        }
        fn for_each_light_source(&self, _cx: i32, _cz: i32, f: &mut dyn FnMut(i32, i32, i32, BlockState)) {
            for (&(x, y, z), &state) in &self.blocks {
                if crate::light::optics::optics_of(state.block_id).light_emission > 0 {
                    f(x, y, z, state);
                }
            }
        }
    }

    /// Behaviour that records calls, for verifying the driver's ordering.
    struct RecordingBehavior {
        checked: Vec<i64>,
        increased: Vec<(i64, u8)>,
        decreased: Vec<i64>,
        // On check_node, enqueue a decrease + an increase for the same pos.
        enqueue_on_check: bool,
    }

    impl LightEngineBehavior for RecordingBehavior {
        fn check_node(&mut self, queues: &mut LightQueues, _world: &mut dyn LightWorld, pos: i64) {
            self.checked.push(pos);
            if self.enqueue_on_check {
                queues.enqueue_decrease(pos, queue_entry::decrease_all_directions(5));
                queues.enqueue_increase(pos, queue_entry::increase_light_from_emission(5, true));
            }
        }
        fn propagate_increase(
            &mut self,
            _queues: &mut LightQueues,
            _world: &mut dyn LightWorld,
            pos: i64,
            _entry: u64,
            from_level: u8,
        ) {
            self.increased.push((pos, from_level));
        }
        fn propagate_decrease(&mut self, _queues: &mut LightQueues, _world: &mut dyn LightWorld, pos: i64, _entry: u64) {
            self.decreased.push(pos);
        }
        fn propagate_light_sources(&mut self, _queues: &mut LightQueues, _world: &mut dyn LightWorld, _cx: i32, _cz: i32) {}
    }

    #[test]
    fn run_light_updates_checks_nodes_then_drains_decreases_before_increases() {
        let behavior = RecordingBehavior { checked: vec![], increased: vec![], decreased: vec![], enqueue_on_check: true };
        let mut engine = LightEngine::new(LightLayer::Block, behavior);
        let mut world = TestWorld::new();

        engine.check_block(0, 0, 0);
        engine.check_block(1, 0, 0);
        assert!(engine.has_light_work());

        let processed = engine.run_light_updates(&mut world);

        // Both nodes checked.
        assert_eq!(engine.behavior.checked.len(), 2);
        // Decreases drained before increases: 1 decrease + 1 increase per node.
        assert_eq!(engine.behavior.decreased.len(), 2);
        assert_eq!(engine.behavior.increased.len(), 2);
        assert_eq!(processed, 4);
        // Emission entry raised stored level to 5 before propagate_increase.
        for &(_, lvl) in &engine.behavior.increased {
            assert_eq!(lvl, 5);
        }
        assert!(!engine.has_light_work());
    }

    #[test]
    fn increase_sets_stored_level_when_emission_exceeds_stored() {
        let behavior = RecordingBehavior { checked: vec![], increased: vec![], decreased: vec![], enqueue_on_check: false };
        let mut engine = LightEngine::new(LightLayer::Block, behavior);
        let mut world = TestWorld::new();

        // Enqueue an emission increase of level 9 at a dark position.
        let pos = block_pos_as_long(3, 3, 3);
        engine.queues.enqueue_increase(pos, queue_entry::increase_light_from_emission(9, true));
        engine.run_light_updates(&mut world);

        assert_eq!(world.get_stored_level(LightLayer::Block, 3, 3, 3), 9);
        assert_eq!(engine.behavior.increased, vec![(pos, 9)]);
    }

    #[test]
    fn increase_skips_propagation_when_stored_below_from_level() {
        let behavior = RecordingBehavior { checked: vec![], increased: vec![], decreased: vec![], enqueue_on_check: false };
        let mut engine = LightEngine::new(LightLayer::Block, behavior);
        let mut world = TestWorld::new();

        // A non-emission entry with from_level 9 but stored level 3 -> no propagation.
        let pos = block_pos_as_long(3, 3, 3);
        world.set_stored_level(LightLayer::Block, 3, 3, 3, 3);
        engine.queues.enqueue_increase(pos, queue_entry::increase_skip_one_direction(9, false, Dir::Down));
        engine.run_light_updates(&mut world);

        assert!(engine.behavior.increased.is_empty());
        assert_eq!(world.get_stored_level(LightLayer::Block, 3, 3, 3), 3);
    }

    #[test]
    fn queues_are_fifo() {
        let mut q = LightQueues::default();
        for i in 0..10 {
            q.enqueue_decrease(i, i as u64);
        }
        for i in 0..10 {
            assert_eq!(q.decrease_queue.pop_front(), Some((i, i as u64)));
        }
    }
}
