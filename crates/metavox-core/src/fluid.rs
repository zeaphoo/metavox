//! Fluid physics — MC `FlowingFluid` / `WaterFluid` / `LavaFluid` parity.
//!
//! Implements the fluid simulation that runs on scheduled block ticks:
//! downward flow priority, horizontal spread with slope-based falloff
//! (`getSpread` / `getSlopeDistance`), infinite-water source creation,
//! drying, lava-water reactions, and bubble columns. Operates generically
//! over the [`BlockWorld`] trait so it can run against any world storage.
//!
//! Level encoding — MC legacy level (`LiquidBlock.LEVEL`,
//! `FlowingFluid.getLegacyLevel`):
//! - `0`      = source block
//! - `1..=7`  = flowing, amount = `8 - level` (level 1 = amount 7, thinnest
//!              spread at level 7 = amount 1)
//! - `8..=15` = falling fluid, amount = `16 - level` (level 8 = full
//!              waterfall). MC's `LiquidBlock.getFluidState` clamps any
//!              level >= 8 to falling-full via `stateCache[min(i, 8)]`; the
//!              simulation only ever writes level 8, so the difference is
//!              not observable in practice.
//!
//! Documented approximations (metavox has no VoxelShape face-occlusion, no
//! `LiquidBlockContainer`/`placeLiquid`, no level-event channel, and no
//! `updateShape` plumbing): see `can_pass_through_wall`, `spread_to`,
//! `can_hold_any_fluid`, and the bubble column section.

use std::collections::HashMap;

use crate::behavior::{BlockBehaviorRegistry, BlockWorld, VoxelShape};
use crate::block::{BlockId, BlockState};
use crate::direction::Direction;
use crate::fire::{base_fire_state, rand_int, FlammabilityTables, IgnitedByLavaTable};
use crate::registry::BlockRegistry;
use crate::tick::{BlockPos, TickPriority, TickScheduler};

// --- Block IDs (kept in sync with registry.rs / worldgen blocks) ---
pub const STONE: u16 = 1;
pub const WATER: u16 = 4;
pub const ICE: u16 = 11;
pub const LAVA: u16 = 28;
pub const SOUL_SAND: u16 = 80;
pub const SOUL_SOIL: u16 = 81;
pub const BASALT: u16 = 82;
pub const OBSIDIAN: u16 = 103;
pub const COBBLESTONE: u16 = 104;
pub const MAGMA_BLOCK: u16 = 105;
pub const BUBBLE_COLUMN: u16 = 106;
/// Blue ice is not registered in metavox's block registry, so this sentinel
/// can never match a real block state. The basalt reaction (lava + soul soil
/// below + blue ice adjacent, MC `LiquidBlock.shouldSpreadLiquid`) therefore
/// stays inert until blue ice is added; the check itself is implemented.
pub const BLUE_ICE: u16 = u16::MAX;

/// MC scheduled-tick delay for fluids.
pub const WATER_TICK_DELAY: u32 = 5;
pub const LAVA_TICK_DELAY_OVERWORLD: u32 = 30;
pub const LAVA_TICK_DELAY_NETHER: u32 = 10;

/// MC `BubbleColumnBlock.CHECK_PERIOD` — bubble column self-refresh delay.
pub const BUBBLE_COLUMN_CHECK_PERIOD: u32 = 5;
/// MC `SoulSandBlock.BUBBLE_COLUMN_CHECK_DELAY` (same for magma).
pub const BUBBLE_BASE_CHECK_DELAY: u32 = 20;

/// The four horizontal directions in MC `Direction.Plane.HORIZONTAL`
/// iteration order (NORTH, EAST, SOUTH, WEST — see `Direction.java`).
const HORIZONTAL_SCAN: [Direction; 4] = [
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
];

/// Horizontal directions in MC `Direction` enum ordinal order (NORTH, SOUTH,
/// WEST, EAST) — the iteration order of the `EnumMap` returned by
/// `getSpread`.
const HORIZONTAL_SPREAD: [Direction; 4] = [
    Direction::North,
    Direction::South,
    Direction::West,
    Direction::East,
];

/// MC `LiquidBlock.POSSIBLE_FLOW_DIRECTIONS`; `shouldSpreadLiquid` checks the
/// *opposite* of each (i.e. UP, NORTH, SOUTH, WEST, EAST — everything except
/// straight down).
const LIQUID_FLOW_DIRECTIONS: [Direction; 5] = [
    Direction::Down,
    Direction::South,
    Direction::North,
    Direction::East,
    Direction::West,
];

/// Which fluid a block represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidKind {
    Water,
    Lava,
}

impl FluidKind {
    pub fn block_id(self) -> u16 {
        match self {
            FluidKind::Water => WATER,
            FluidKind::Lava => LAVA,
        }
    }
}

/// The state of a fluid at a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FluidState {
    pub kind: FluidKind,
    /// MC legacy level as stored in `LiquidBlock.LEVEL`: 0 = source,
    /// 1-7 = flowing (amount = 8 - level), 8-15 = falling (amount = 16 -
    /// level, 8 = full waterfall).
    pub level: u8,
}

impl FluidState {
    pub fn source(kind: FluidKind) -> Self {
        Self { kind, level: 0 }
    }

    /// Flowing fluid with the given amount (1-7). Encodes the MC legacy
    /// level: `8 - min(amount, 8)` (MC `getLegacyLevel`, not falling).
    pub fn flowing(kind: FluidKind, amount: u8) -> Self {
        Self {
            kind,
            level: 8 - amount.min(8),
        }
    }

    /// Falling fluid at full amount (legacy level 8).
    pub fn falling(kind: FluidKind) -> Self {
        Self { kind, level: 8 }
    }

    pub fn is_source(&self) -> bool {
        self.level == 0
    }

    pub fn is_falling(&self) -> bool {
        self.level >= 8
    }

    /// MC `getAmount` decoded from the legacy level: source and falling-full
    /// both count as 8; flowing level L has amount 8 - L; falling level L
    /// (8..=15) has amount 16 - L.
    pub fn amount(&self) -> u8 {
        match self.level {
            0 => 8,
            1..=7 => 8 - self.level,
            _ => 16 - self.level,
        }
    }

    /// MC `getOwnHeight`: amount / 9 (source = 8/9).
    pub fn own_height(&self) -> f32 {
        self.amount() as f32 / 9.0
    }
}

/// Read the fluid level stored in a block state via its state definition.
fn read_level(registry: &BlockRegistry, state: BlockState) -> u8 {
    let def = registry.state_definition(state.block_id);
    state.get(def, "level").unwrap_or(0)
}

/// Build a fluid block state for a given MC legacy level.
fn fluid_block_state(registry: &BlockRegistry, kind: FluidKind, level: u8) -> BlockState {
    let block_id = BlockId(kind.block_id());
    let def = registry.state_definition(block_id);
    let state_data = def.set(0, 0, level.min(15));
    BlockState::new(block_id, state_data)
}

/// Decode the fluid (if any) present in a block state.
///
/// MC `BlockState.getFluidState`: water/lava blocks decode their legacy
/// level; `BubbleColumnBlock.getFluidState` returns a water *source*.
pub fn fluid_state_of(registry: &BlockRegistry, state: BlockState) -> Option<FluidState> {
    match state.block_id.0 {
        WATER => Some(FluidState {
            kind: FluidKind::Water,
            level: read_level(registry, state),
        }),
        LAVA => Some(FluidState {
            kind: FluidKind::Lava,
            level: read_level(registry, state),
        }),
        BUBBLE_COLUMN => Some(FluidState::source(FluidKind::Water)),
        _ => None,
    }
}

/// MC `FlowingFluid.SpreadContext` — caches block states and hole checks
/// relative to the spread origin during one `getSpread` computation. Cache
/// keys match MC's `short` packing (x/z offset only; y is constant across a
/// slope search).
struct SpreadContext<'a, 'w> {
    sim: &'a FluidSim<'w>,
    origin: BlockPos,
    state_cache: HashMap<u16, BlockState>,
    hole_cache: HashMap<u16, bool>,
}

impl<'a, 'w> SpreadContext<'a, 'w> {
    fn new(sim: &'a FluidSim<'w>, origin: BlockPos) -> Self {
        Self {
            sim,
            origin,
            state_cache: HashMap::new(),
            hole_cache: HashMap::new(),
        }
    }

    fn cache_key(&self, pos: BlockPos) -> u16 {
        let dx = (pos[0] - self.origin[0] + 128) & 255;
        let dz = (pos[2] - self.origin[2] + 128) & 255;
        ((dx as u16) << 8) | dz as u16
    }

    fn get_block_state(&mut self, pos: BlockPos) -> BlockState {
        let key = self.cache_key(pos);
        *self
            .state_cache
            .entry(key)
            .or_insert_with(|| self.sim.world.get_block(pos))
    }

    /// MC `SpreadContext.isHole`: `isWaterHole` of the candidate position
    /// against the block below it (read from the world, not the state cache).
    fn is_hole(&mut self, kind: FluidKind, pos: BlockPos) -> bool {
        let key = self.cache_key(pos);
        if let Some(&h) = self.hole_cache.get(&key) {
            return h;
        }
        let state = self.get_block_state(pos);
        let below = [pos[0], pos[1] - 1, pos[2]];
        let below_state = self.sim.world.get_block(below);
        let hole = self.sim.is_water_hole(kind, pos, state, below, below_state);
        self.hole_cache.insert(key, hole);
        hole
    }
}

/// The fluid simulation context. Borrows the world and its schedulers.
pub struct FluidSim<'a> {
    pub world: &'a mut dyn BlockWorld,
    pub registry: &'a BlockRegistry,
    pub behaviors: &'a BlockBehaviorRegistry,
    pub scheduler: &'a mut TickScheduler,
    pub current_tick: u64,
    /// True for ultra-warm dimensions (the Nether) — lava flows like water.
    pub is_nether: bool,
    /// MC gamerule `waterSourceConversion` (infinite water).
    pub water_source_conversion: bool,
    /// MC gamerule `lavaSourceConversion` (infinite lava, default false).
    pub lava_source_conversion: bool,
    /// xorshift64 state for `LavaFluid.getSpreadDelay` randomness
    /// (MC `level.getRandom().nextInt(4)`). Deterministic for tests.
    pub rand_state: u64,
}

impl<'a> FluidSim<'a> {
    pub fn new(
        world: &'a mut dyn BlockWorld,
        registry: &'a BlockRegistry,
        behaviors: &'a BlockBehaviorRegistry,
        scheduler: &'a mut TickScheduler,
        current_tick: u64,
        is_nether: bool,
        water_source_conversion: bool,
    ) -> Self {
        Self {
            world,
            registry,
            behaviors,
            scheduler,
            current_tick,
            is_nether,
            water_source_conversion,
            lava_source_conversion: false,
            rand_state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    // --- Helpers -----------------------------------------------------------

    fn fluid_at(&self, pos: BlockPos) -> Option<FluidState> {
        fluid_state_of(self.registry, self.world.get_block(pos))
    }

    fn set_fluid(&mut self, pos: BlockPos, fs: FluidState) {
        self.world
            .set_block(pos, fluid_block_state(self.registry, fs.kind, fs.level));
    }

    fn offset(pos: BlockPos, dir: Direction) -> BlockPos {
        let n = dir.normal();
        [pos[0] + n.x, pos[1] + n.y, pos[2] + n.z]
    }

    /// xorshift64 — stands in for MC's level RNG.
    fn next_rand(&mut self) -> u64 {
        let mut x = self.rand_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rand_state = x;
        x
    }

    fn rand_int(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return 0;
        }
        (self.next_rand() >> 33) % bound
    }

    /// MC `getTickDelay`.
    pub fn tick_delay(&self, kind: FluidKind) -> u32 {
        match kind {
            FluidKind::Water => WATER_TICK_DELAY,
            FluidKind::Lava => {
                if self.is_nether {
                    LAVA_TICK_DELAY_NETHER
                } else {
                    LAVA_TICK_DELAY_OVERWORLD
                }
            }
        }
    }

    /// MC `getDropOff`: water 1; lava 1 in the nether (FAST_LAVA), else 2.
    fn drop_off(&self, kind: FluidKind) -> i32 {
        match kind {
            FluidKind::Water => 1,
            FluidKind::Lava => {
                if self.is_nether {
                    1
                } else {
                    2
                }
            }
        }
    }

    /// MC `getSlopeFindDistance`: water 4; lava 2 (4 in the nether).
    fn slope_find_distance(&self, kind: FluidKind) -> i32 {
        match kind {
            FluidKind::Water => 4,
            FluidKind::Lava => {
                if self.is_nether {
                    4
                } else {
                    2
                }
            }
        }
    }

    /// MC `canConvertToSource` gated by the gamerules.
    fn can_convert_to_source(&self, kind: FluidKind) -> bool {
        match kind {
            FluidKind::Water => self.water_source_conversion,
            FluidKind::Lava => self.lava_source_conversion,
        }
    }

    /// Schedule a fluid tick for `pos` (MC `level.scheduleTick`).
    pub fn schedule_fluid_tick(&mut self, pos: BlockPos, kind: FluidKind) {
        let delay = self.tick_delay(kind);
        self.schedule_fluid_tick_delay(pos, kind, delay);
    }

    fn schedule_fluid_tick_delay(&mut self, pos: BlockPos, kind: FluidKind, delay: u32) {
        self.scheduler.schedule(
            pos,
            BlockId(kind.block_id()),
            delay,
            TickPriority::Normal,
            self.current_tick,
        );
    }

    // --- Shape / solidity approximations -----------------------------------

    /// Collision shape used for flow checks. MC air has an empty collision
    /// shape, but metavox's `DefaultBehavior` reports a full cube for air;
    /// override that here so fluids can enter air blocks.
    fn collision_shape(&self, state: BlockState) -> VoxelShape {
        if state.is_air() {
            VoxelShape::EMPTY
        } else {
            self.behaviors.get_for_state(state).get_collision_shape(state)
        }
    }

    /// Approximation of MC `canPassThroughWall`.
    ///
    /// MC tests full VoxelShape face occlusion (`Shapes.mergedFaceOccludes`)
    /// with an LRU occlusion cache. Full shapes are not available in metavox,
    /// so this approximates: the wall blocks flow if EITHER side's collision
    /// shape is a full cube; otherwise (including both empty) flow passes.
    /// Partial shapes (slabs, farmland, ...) are treated as passable.
    fn can_pass_through_wall(
        &self,
        _pos: BlockPos,
        state: BlockState,
        _dir: Direction,
        _pos1: BlockPos,
        state1: BlockState,
    ) -> bool {
        if self.collision_shape(state1).is_full() {
            return false;
        }
        !self.collision_shape(state).is_full()
    }

    /// Approximation of MC `BlockState.blocksMotion()` (BlockBehaviour
    /// .java:912-916): block is not cobweb / bamboo sapling and `isSolid()`,
    /// where `isSolid()` is `legacySolid` from `calculateSolid()`
    /// (BlockBehaviour.java:858-874):
    ///
    /// ```java
    /// if (voxelshape.isEmpty()) return false;
    /// AABB aabb = voxelshape.bounds();
    /// return aabb.getSize() >= 0.7291666666666666D || aabb.getYsize() >= 1.0D;
    /// ```
    ///
    /// `AABB.getSize()` is the mean of the three axis extents
    /// (`(xsize + ysize + zsize) / 3.0`). metavox's cobweb has an empty
    /// collision shape, matching MC's special case (empty → false).
    fn blocks_motion(&self, state: BlockState) -> bool {
        let shape = self.collision_shape(state);
        if shape.is_empty() {
            return false;
        }
        let (sx, sy, sz) = shape_bounds_size(&shape);
        (sx + sy + sz) / 3.0 >= SOLID_SIZE_THRESHOLD || sy >= 1.0
    }

    /// MC `BlockState.isSolid()` (BlockBehaviour `calculateSolid`) used by
    /// `getNewLiquid` for infinite-source creation: empty collision shape →
    /// false, otherwise the 35/48 mean-size threshold (same as
    /// [`Self::blocks_motion`]). Not air/fluid/replaceable is enforced by
    /// the call sites.
    /// `getNewLiquid` for infinite-source creation: not air, not a fluid,
    /// not replaceable, and a full-cube collision shape.
    fn is_solid_approx(&self, state: BlockState) -> bool {
        if state.is_air() {
            return false;
        }
        if fluid_state_of(self.registry, state).is_some() {
            return false;
        }
        let behavior = self.behaviors.get_for_state(state);
        if behavior.is_replaceable(state) {
            return false;
        }
        let shape = behavior.get_collision_shape(state);
        if shape.is_empty() {
            return false;
        }
        let (sx, sy, sz) = shape_bounds_size(&shape);
        (sx + sy + sz) / 3.0 >= SOLID_SIZE_THRESHOLD || sy >= 1.0
    }

    /// MC `FlowingFluid.canHoldAnyFluid`: a `LiquidBlockContainer` always
    /// qualifies; otherwise the block must not block motion and must not be
    /// a door, sign, ladder, sugar cane, bubble column, nether portal, end
    /// portal, end gateway, or structure void.
    ///
    /// Metavox approximation: `LiquidBlockContainer` ≈ waterloggable
    /// behavior; ladder/sugar cane/portal blacklist entries that have no
    /// registered block IDs are matched through behavior flags instead
    /// (`is_climbable` also covers vines and `is_stalk` also covers bamboo —
    /// both slightly broader than MC but unreachable for unregistered
    /// blocks). End gateway and structure void are not modeled at all.
    fn can_hold_any_fluid(&self, state: BlockState) -> bool {
        let behavior = self.behaviors.get_for_state(state);
        if behavior.can_be_waterlogged() {
            return true;
        }
        if self.blocks_motion(state) {
            return false;
        }
        !(behavior.is_door()
            || behavior.is_sign()
            || behavior.is_climbable()
            || behavior.is_stalk()
            || state.block_id.0 == BUBBLE_COLUMN
            || behavior.is_portal())
    }

    /// MC `canHoldSpecificFluid`: delegates to
    /// `LiquidBlockContainer.canPlaceLiquid`. Metavox does not model
    /// `placeLiquid`, so every non-container block accepts every fluid
    /// (see `spread_to`).
    fn can_hold_specific_fluid(&self, state: BlockState) -> bool {
        let _ = state;
        true
    }

    /// MC `canMaybePassThrough`: not a source of the same fluid, the target
    /// can hold any fluid, and the wall between the positions is passable.
    fn can_maybe_pass_through(
        &self,
        kind: FluidKind,
        pos: BlockPos,
        state: BlockState,
        dir: Direction,
        pos1: BlockPos,
        state1: BlockState,
        fluid1: Option<FluidState>,
    ) -> bool {
        let source_of_same = fluid1.is_some_and(|f| f.kind == kind && f.is_source());
        !source_of_same
            && self.can_hold_any_fluid(state1)
            && self.can_pass_through_wall(pos, state, dir, pos1, state1)
    }

    /// MC `canPassThrough` (slope search): `canMaybePassThrough` plus
    /// `canHoldSpecificFluid` for the flowing form of this fluid.
    fn can_pass_through(
        &self,
        kind: FluidKind,
        pos: BlockPos,
        state: BlockState,
        dir: Direction,
        pos1: BlockPos,
        state1: BlockState,
        fluid1: Option<FluidState>,
    ) -> bool {
        self.can_maybe_pass_through(kind, pos, state, dir, pos1, state1, fluid1)
            && self.can_hold_specific_fluid(state1)
    }

    /// MC `isWaterHole`.
    fn is_water_hole(
        &self,
        kind: FluidKind,
        pos: BlockPos,
        state: BlockState,
        below: BlockPos,
        below_state: BlockState,
    ) -> bool {
        if !self.can_pass_through_wall(pos, state, Direction::Down, below, below_state) {
            return false;
        }
        if fluid_state_of(self.registry, below_state).is_some_and(|f| f.kind == kind) {
            return true;
        }
        self.can_hold_any_fluid(below_state) && self.can_hold_specific_fluid(below_state)
    }

    /// MC `FluidState.canBeReplacedWith` dispatched on the existing fluid:
    /// - empty (MC `EmptyFluid`): always true
    /// - water: `direction == DOWN && incoming is not water`
    /// - lava: `height >= 4/9 && incoming is water` — MC uses `getHeight`,
    ///   i.e. 1.0 when the same fluid is directly above, else amount / 9.
    fn can_be_replaced_with(
        &self,
        existing: Option<FluidState>,
        pos: BlockPos,
        incoming: Option<FluidKind>,
        dir: Direction,
    ) -> bool {
        let Some(fs) = existing else {
            return true;
        };
        match fs.kind {
            FluidKind::Water => dir == Direction::Down && incoming != Some(FluidKind::Water),
            FluidKind::Lava => self.height_at(pos, fs) >= 0.44444445 && incoming == Some(FluidKind::Water),
        }
    }

    /// MC `FluidState.getHeight`: 1.0 if the same fluid is above, else
    /// `getOwnHeight` (amount / 9).
    fn height_at(&self, pos: BlockPos, fs: FluidState) -> f32 {
        let above = [pos[0], pos[1] + 1, pos[2]];
        if self.fluid_at(above).is_some_and(|a| a.kind == fs.kind) {
            1.0
        } else {
            fs.own_height()
        }
    }

    // --- Re-derivation (MC getNewLiquid) ----------------------------------

    /// MC `FlowingFluid.getNewLiquid`: what fluid `kind` should have at
    /// `pos`. Returns `None` for the empty fluid state.
    ///
    /// Order per MC: horizontal neighbor scan (with `canPassThroughWall`
    /// filter) → source conversion (2+ source neighbors, below solid or
    /// source of same type) → above check (falling) → `max - dropOff`.
    fn get_new_liquid(&self, pos: BlockPos, kind: FluidKind) -> Option<FluidState> {
        let state = self.world.get_block(pos);

        let mut max_amount: i32 = 0;
        let mut source_count: i32 = 0;
        for dir in HORIZONTAL_SCAN {
            let npos = Self::offset(pos, dir);
            let nstate = self.world.get_block(npos);
            if let Some(nfs) = fluid_state_of(self.registry, nstate) {
                if nfs.kind == kind && self.can_pass_through_wall(pos, state, dir, npos, nstate) {
                    if nfs.is_source() {
                        source_count += 1;
                    }
                    max_amount = max_amount.max(nfs.amount() as i32);
                }
            }
        }

        if source_count >= 2 && self.can_convert_to_source(kind) {
            let below = [pos[0], pos[1] - 1, pos[2]];
            let below_state = self.world.get_block(below);
            let below_same_source = fluid_state_of(self.registry, below_state)
                .is_some_and(|f| f.kind == kind && f.is_source());
            if self.is_solid_approx(below_state) || below_same_source {
                return Some(FluidState::source(kind));
            }
        }

        let above = [pos[0], pos[1] + 1, pos[2]];
        let above_state = self.world.get_block(above);
        if let Some(afs) = fluid_state_of(self.registry, above_state) {
            if afs.kind == kind
                && self.can_pass_through_wall(pos, state, Direction::Up, above, above_state)
            {
                return Some(FluidState::falling(kind));
            }
        }

        let amount = max_amount - self.drop_off(kind);
        if amount <= 0 {
            None
        } else {
            Some(FluidState::flowing(kind, amount as u8))
        }
    }

    /// MC `getSpreadDelay`. Lava override: when old and new are both
    /// non-empty, neither is falling, the new height exceeds the old, and
    /// `random(4) != 0`, the delay is quadrupled.
    fn get_spread_delay(&mut self, pos: BlockPos, old: FluidState, new: Option<FluidState>) -> u32 {
        let mut delay = self.tick_delay(old.kind);
        if old.kind == FluidKind::Lava {
            if let Some(new_fs) = new {
                if !old.is_falling()
                    && !new_fs.is_falling()
                    && self.height_at(pos, new_fs) > self.height_at(pos, old)
                    && self.rand_int(4) != 0
                {
                    delay *= 4;
                }
            }
        }
        delay
    }

    // --- Lava / water reactions -------------------------------------------

    /// MC `LiquidBlock.shouldSpreadLiquid`, run from `neighborChanged` /
    /// `onPlace` on a lava block: water touching the lava from UP/N/S/W/E
    /// turns it into obsidian (source) or cobblestone (flowing); with soul
    /// soil below, adjacent blue ice turns it into basalt. Returns `false`
    /// if the lava was converted (MC then skips scheduling the fluid tick).
    fn should_spread_liquid(&mut self, pos: BlockPos) -> bool {
        let state = self.world.get_block(pos);
        let Some(fs) = fluid_state_of(self.registry, state) else {
            return true;
        };
        if fs.kind != FluidKind::Lava {
            return true;
        }
        let below = [pos[0], pos[1] - 1, pos[2]];
        let soul_soil_below = self.world.get_block(below).block_id.0 == SOUL_SOIL;
        for dir in LIQUID_FLOW_DIRECTIONS {
            let npos = Self::offset(pos, dir.opposite());
            let nstate = self.world.get_block(npos);
            if fluid_state_of(self.registry, nstate).is_some_and(|f| f.kind == FluidKind::Water) {
                let result = if fs.is_source() { OBSIDIAN } else { COBBLESTONE };
                self.world
                    .set_block(pos, BlockState::new(BlockId(result), 0));
                // MC fizz (levelEvent 1501) — metavox's BlockWorld trait has
                // no level-event channel, so the sound/particle is dropped.
                return false;
            }
            if soul_soil_below && nstate.block_id.0 == BLUE_ICE {
                self.world
                    .set_block(pos, BlockState::new(BlockId(BASALT), 0));
                // fizz — see above.
                return false;
            }
        }
        true
    }

    /// Approximation of MC neighbor notifications caused by a block change
    /// at `pos`: every adjacent lava block receives `neighborChanged` →
    /// `LiquidBlock.shouldSpreadLiquid` (and, if unconverted, a scheduled
    /// fluid tick).
    fn react_neighbors(&mut self, pos: BlockPos) {
        for dir in Direction::ALL {
            let npos = Self::offset(pos, dir);
            if self.world.get_block(npos).block_id.0 == LAVA {
                if self.should_spread_liquid(npos) {
                    self.schedule_fluid_tick(npos, FluidKind::Lava);
                }
            }
        }
    }

    /// Notify the neighbors of `pos` that its fluid changed or dried up
    /// (approximates MC's flag-3 setBlock neighbor plumbing: adjacent fluid
    /// blocks get `updateShape` ticks, adjacent lava blocks get
    /// `neighborChanged`).
    fn notify_neighbors(&mut self, pos: BlockPos) {
        for dir in HORIZONTAL_SPREAD {
            let npos = Self::offset(pos, dir);
            if let Some(nfs) = self.fluid_at(npos) {
                self.schedule_fluid_tick(npos, nfs.kind);
            }
        }
        let above = [pos[0], pos[1] + 1, pos[2]];
        if let Some(afs) = self.fluid_at(above) {
            self.schedule_fluid_tick(above, afs.kind);
        }
        self.react_neighbors(pos);
    }

    // --- Spreading ---------------------------------------------------------

    /// MC `FlowingFluid.spreadTo` (with the `LavaFluid.spreadTo` override).
    /// `incoming` is `None` for the empty fluid state.
    fn spread_to(&mut self, pos: BlockPos, dir: Direction, incoming: Option<FluidState>) {
        let existing = self.world.get_block(pos);

        // LavaFluid.spreadTo override: lava spreading DOWN onto water. If
        // the target block is a LiquidBlock (water/lava block) it becomes
        // STONE; in all cases the lava is consumed (fizz, no replacement).
        if incoming.is_some_and(|f| f.kind == FluidKind::Lava) && dir == Direction::Down {
            if let Some(target_fs) = fluid_state_of(self.registry, existing) {
                if target_fs.kind == FluidKind::Water {
                    if matches!(existing.block_id.0, WATER | LAVA) {
                        self.world
                            .set_block(pos, BlockState::new(BlockId(STONE), 0));
                    }
                    // fizz — not modeled (see should_spread_liquid).
                    return;
                }
            }
        }

        // FlowingFluid.spreadTo: LiquidBlockContainer targets would call
        // placeLiquid (waterlogging). Metavox does not model placeLiquid, so
        // every target is overwritten with the fluid legacy block below.
        if !existing.is_air() {
            // MC beforeDestroyingBlock (water: block drops, lava: fizz).
            // Metavox has no drop/event channel here — deliberately a no-op.
        }

        match incoming {
            Some(fs) => {
                self.set_fluid(pos, fs);
                // Bubble-column updateShape equivalents: water placed above
                // soul sand / magma schedules the +20 column check; a water
                // source placed above a bubble column schedules its +5
                // refresh.
                if fs.kind == FluidKind::Water {
                    let below = [pos[0], pos[1] - 1, pos[2]];
                    let below_id = self.world.get_block(below).block_id.0;
                    if below_id == SOUL_SAND || below_id == MAGMA_BLOCK {
                        self.scheduler.schedule(
                            below,
                            BlockId(below_id),
                            BUBBLE_BASE_CHECK_DELAY,
                            TickPriority::Normal,
                            self.current_tick,
                        );
                    } else if below_id == BUBBLE_COLUMN && fs.is_source() {
                        self.scheduler.schedule(
                            below,
                            BlockId(BUBBLE_COLUMN),
                            BUBBLE_COLUMN_CHECK_PERIOD,
                            TickPriority::Normal,
                            self.current_tick,
                        );
                    }
                }
                // MC LiquidBlock.onPlace: shouldSpreadLiquid, then schedule
                // the fluid tick (skipped when the lava was just converted).
                if fs.kind == FluidKind::Lava && !self.should_spread_liquid(pos) {
                    return;
                }
                self.schedule_fluid_tick(pos, fs.kind);
            }
            None => {
                // Spreading the empty fluid state sets AIR
                // (EmptyFluid.createLegacyBlock).
                self.world.set_block(pos, BlockState::AIR);
            }
        }

        // Neighbor notifications for the block change (lava reactions).
        self.react_neighbors(pos);
    }

    /// MC `FlowingFluid.spread`.
    fn spread(&mut self, pos: BlockPos, fs: FluidState) {
        let state = self.world.get_block(pos);
        let below = [pos[0], pos[1] - 1, pos[2]];
        let below_state = self.world.get_block(below);
        let below_fs = fluid_state_of(self.registry, below_state);

        if self.can_maybe_pass_through(
            fs.kind,
            pos,
            state,
            Direction::Down,
            below,
            below_state,
            below_fs,
        ) {
            let new_below = self.get_new_liquid(below, fs.kind);
            let incoming_kind = new_below.map(|f| f.kind);
            if self.can_be_replaced_with(below_fs, below, incoming_kind, Direction::Down)
                && self.can_hold_specific_fluid(below_state)
            {
                self.spread_to(below, Direction::Down, new_below);
                if self.source_neighbor_count(pos, fs.kind) >= 3 {
                    self.spread_to_sides(pos, fs);
                }
                return;
            }
        }

        if fs.is_source() || !self.is_water_hole(fs.kind, pos, state, below, below_state) {
            self.spread_to_sides(pos, fs);
        }
    }

    /// MC `spreadToSides`: amount − dropOff, or 7 when falling; then spread
    /// to every direction chosen by `getSpread`.
    fn spread_to_sides(&mut self, pos: BlockPos, fs: FluidState) {
        let mut amount = fs.amount() as i32 - self.drop_off(fs.kind);
        if fs.is_falling() {
            amount = 7;
        }
        if amount <= 0 {
            return;
        }
        for (dir, target_fs) in self.get_spread(pos, fs.kind) {
            let npos = Self::offset(pos, dir);
            self.spread_to(npos, dir, Some(target_fs));
        }
    }

    /// MC `sourceNeighborCount`.
    fn source_neighbor_count(&self, pos: BlockPos, kind: FluidKind) -> i32 {
        let mut count = 0;
        for dir in HORIZONTAL_SCAN {
            let npos = Self::offset(pos, dir);
            if self
                .fluid_at(npos)
                .is_some_and(|f| f.kind == kind && f.is_source())
            {
                count += 1;
            }
        }
        count
    }

    /// MC `getSpread`: pick the horizontal directions with the smallest
    /// slope distance (holes win with distance 0). Returns entries in MC
    /// `EnumMap` iteration order (NORTH, SOUTH, WEST, EAST).
    fn get_spread(&self, pos: BlockPos, kind: FluidKind) -> Vec<(Direction, FluidState)> {
        let state = self.world.get_block(pos);
        let mut best: i32 = 1000;
        let mut entries: [Option<FluidState>; 4] = [None; 4];
        let mut ctx: Option<SpreadContext<'_, '_>> = None;

        for dir in HORIZONTAL_SCAN {
            let npos = Self::offset(pos, dir);
            let nstate = match ctx.as_mut() {
                Some(c) => c.get_block_state(npos),
                None => self.world.get_block(npos),
            };
            let nfs = fluid_state_of(self.registry, nstate);
            if !self.can_maybe_pass_through(kind, pos, state, dir, npos, nstate, nfs) {
                continue;
            }
            let new_fs = self.get_new_liquid(npos, kind);
            let incoming_kind = new_fs.map(|f| f.kind);
            if !self.can_hold_specific_fluid(nstate) {
                continue;
            }
            let ctx = ctx.get_or_insert_with(|| SpreadContext::new(self, pos));
            let dist = if ctx.is_hole(kind, npos) {
                0
            } else {
                self.get_slope_distance(ctx, kind, npos, 1, dir.opposite(), nstate)
            };
            if dist < best {
                entries = [None; 4];
            }
            if dist <= best {
                if self.can_be_replaced_with(nfs, npos, incoming_kind, dir) {
                    if let Some(fs) = new_fs {
                        entries[Self::h_idx(dir)] = Some(fs);
                    }
                }
                best = dist;
            }
        }

        HORIZONTAL_SPREAD
            .iter()
            .filter_map(|&dir| entries[Self::h_idx(dir)].map(|fs| (dir, fs)))
            .collect()
    }

    /// MC `getSlopeDistance` (recursive slope search).
    fn get_slope_distance(
        &self,
        ctx: &mut SpreadContext<'_, '_>,
        kind: FluidKind,
        pos: BlockPos,
        depth: i32,
        from: Direction,
        state: BlockState,
    ) -> i32 {
        let mut best = 1000;
        for dir in HORIZONTAL_SCAN {
            if dir == from {
                continue;
            }
            let npos = Self::offset(pos, dir);
            let nstate = ctx.get_block_state(npos);
            let nfs = fluid_state_of(self.registry, nstate);
            if !self.can_pass_through(kind, pos, state, dir, npos, nstate, nfs) {
                continue;
            }
            if ctx.is_hole(kind, npos) {
                return depth;
            }
            if depth < self.slope_find_distance(kind) {
                let dist =
                    self.get_slope_distance(ctx, kind, npos, depth + 1, dir.opposite(), nstate);
                if dist < best {
                    best = dist;
                }
            }
        }
        best
    }

    fn h_idx(dir: Direction) -> usize {
        match dir {
            Direction::North => 0,
            Direction::South => 1,
            Direction::West => 2,
            Direction::East => 3,
            _ => 0,
        }
    }

    // --- Main tick ---------------------------------------------------------

    /// Run one scheduled fluid tick at `pos` (MC `FlowingFluid.tick`).
    ///
    /// Non-source fluid first re-derives its state (`getNewLiquid`): empty →
    /// set AIR; changed → set the new state and reschedule with
    /// `getSpreadDelay`. Spreading then ALWAYS runs with the (possibly
    /// updated) state — the empty fluid spreads nowhere.
    pub fn tick(&mut self, pos: BlockPos) {
        let Some(mut fs) = self.fluid_at(pos) else {
            return;
        };

        if !fs.is_source() {
            let new_fs = self.get_new_liquid(pos, fs.kind);
            let delay = self.get_spread_delay(pos, fs, new_fs);
            match new_fs {
                None => {
                    // MC: setBlock(AIR, 3); the now-empty fluid does not
                    // spread.
                    self.world.set_block(pos, BlockState::AIR);
                    self.notify_neighbors(pos);
                    return;
                }
                Some(nfs) if nfs != fs => {
                    self.set_fluid(pos, nfs);
                    self.schedule_fluid_tick_delay(pos, nfs.kind, delay);
                    self.notify_neighbors(pos);
                    fs = nfs;
                }
                _ => {}
            }
        }

        self.spread(pos, fs);
    }

    /// Call when a neighbor of the block at `pos` changed (block
    /// placed/removed). MC `LiquidBlock.neighborChanged`: run
    /// `shouldSpreadLiquid` (lava reactions) and schedule a fluid tick.
    pub fn on_neighbor_changed(&mut self, pos: BlockPos) {
        let state = self.world.get_block(pos);
        if state.block_id.0 == LAVA && !self.should_spread_liquid(pos) {
            return;
        }
        if let Some(fs) = fluid_state_of(self.registry, state) {
            self.schedule_fluid_tick(pos, fs.kind);
        }
    }

    // --- Bubble columns (MC BubbleColumnBlock / SoulSandBlock / MagmaBlock)

    fn bubble_column_state(&self, drag: bool) -> BlockState {
        let block_id = BlockId(BUBBLE_COLUMN);
        let def = self.registry.state_definition(block_id);
        // DRAG boolean property: raw 0 = true, raw 1 = false.
        let raw = u8::from(!drag);
        BlockState::new(block_id, def.set_raw(0, 0, raw))
    }

    /// MC `BubbleColumnBlock.canExistIn`: a bubble column, or a water block
    /// whose fluid is a source (amount >= 8 && isSource). Only water
    /// SOURCES convert.
    fn bubble_can_exist_in(&self, state: BlockState) -> bool {
        if state.block_id.0 == BUBBLE_COLUMN {
            return true;
        }
        state.block_id.0 == WATER
            && fluid_state_of(self.registry, state).is_some_and(|fs| fs.is_source())
    }

    /// MC `BubbleColumnBlock.getColumnState`: keep an existing column's drag;
    /// soul sand → drag=false (rising); magma → drag=true (whirlpool);
    /// anything else → revert to a water source.
    fn bubble_column_state_for(&self, below: BlockState) -> BlockState {
        match below.block_id.0 {
            BUBBLE_COLUMN => below,
            SOUL_SAND => self.bubble_column_state(false),
            MAGMA_BLOCK => self.bubble_column_state(true),
            _ => fluid_block_state(self.registry, FluidKind::Water, 0),
        }
    }

    /// MC `BubbleColumnBlock.updateColumn`: refresh the column starting at
    /// `pos`, converting water sources upward. MC sets with flag 2 (no
    /// neighbor updates) and stops when a block is already the target state.
    fn update_column(&mut self, pos: BlockPos) {
        let state = self.world.get_block(pos);
        if !self.bubble_can_exist_in(state) {
            return;
        }
        let below = [pos[0], pos[1] - 1, pos[2]];
        let column = self.bubble_column_state_for(self.world.get_block(below));
        self.world.set_block(pos, column);
        let mut cur = [pos[0], pos[1] + 1, pos[2]];
        loop {
            let cur_state = self.world.get_block(cur);
            if !self.bubble_can_exist_in(cur_state) {
                break;
            }
            if cur_state == column {
                // MC setBlock returns false when the state is unchanged.
                break;
            }
            self.world.set_block(cur, column);
            cur = [cur[0], cur[1] + 1, cur[2]];
        }
    }

    /// MC `SoulSandBlock.tick` / `MagmaBlock.tick`: update the column above
    /// the soul sand / magma block at `pos`. The +20 scheduling that MC does
    /// in `onPlace` / `updateShape` is provided by
    /// [`schedule_bubble_base_check`] and by `spread_to` when water is
    /// placed above the base.
    pub fn update_bubble_column(&mut self, pos: BlockPos) {
        let id = self.world.get_block(pos).block_id.0;
        if id != SOUL_SAND && id != MAGMA_BLOCK {
            return;
        }
        self.update_column([pos[0], pos[1] + 1, pos[2]]);
    }

    /// MC `SoulSandBlock.onPlace` / `updateShape` (water above): schedule
    /// the +20 tick column check for the soul sand / magma block at `pos`.
    pub fn schedule_bubble_base_check(&mut self, pos: BlockPos) {
        let id = self.world.get_block(pos).block_id.0;
        if id == SOUL_SAND || id == MAGMA_BLOCK {
            self.scheduler.schedule(
                pos,
                BlockId(id),
                BUBBLE_BASE_CHECK_DELAY,
                TickPriority::Normal,
                self.current_tick,
            );
        }
    }

    /// MC `BubbleColumnBlock.tick`: re-validate the column against the block
    /// below (`updateColumn`). Converts back to water when the base is gone.
    ///
    /// Metavox note: MC reschedules the 5-tick refresh from
    /// `BubbleColumnBlock.updateShape`; without updateShape plumbing this
    /// re-schedules itself while the column still exists.
    pub fn tick_bubble_column(&mut self, pos: BlockPos) {
        if self.world.get_block(pos).block_id.0 != BUBBLE_COLUMN {
            return;
        }
        self.update_column(pos);
        if self.world.get_block(pos).block_id.0 == BUBBLE_COLUMN {
            self.scheduler.schedule(
                pos,
                BlockId(BUBBLE_COLUMN),
                BUBBLE_COLUMN_CHECK_PERIOD,
                TickPriority::Normal,
                self.current_tick,
            );
        }
    }
}

// --- Lava random ticks (MC `LavaFluid.randomTick`) ---

/// MC `LavaFluid.randomTick` gate: `serverlevel.canSpreadFireAround(pos)` —
/// the `FIRE_SPREAD_RADIUS_AROUND_PLAYER` gamerule (default 128, -1 =
/// unlimited) checked against the player list (`ChunkMap.anyPlayerCloseEnoughTo`,
/// strict `< radius`, non-spectators). The app resolves the radius against
/// its players; core defaults to unlimited.
#[derive(Clone, Debug)]
pub struct LavaRandomTickConfig {
    /// MC `ServerLevel.canSpreadFireAround`: whether fire may spread around
    /// this position (already resolved against players). `true` = unlimited.
    pub can_spread_fire_around: bool,
}

impl Default for LavaRandomTickConfig {
    fn default() -> Self {
        Self { can_spread_fire_around: true }
    }
}

/// World mutations produced by one pure `LavaFluid.randomTick`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LavaRandomTickResult {
    /// Fire placements in MC execution order `(pos, state)`; apply them via
    /// `BlockWorld::set_block`.
    pub ignited: Vec<(BlockPos, BlockState)>,
}

/// Layered world view for `lava_random_tick`: reads fall through to `world`
/// except for positions already written in this tick (MC reads the live level
/// as fire is placed).
struct LavaWorld<'w> {
    world: &'w dyn BlockWorld,
    changes: HashMap<BlockPos, BlockState>,
}

impl<'w> LavaWorld<'w> {
    fn new(world: &'w dyn BlockWorld) -> Self {
        Self { world, changes: HashMap::new() }
    }
}

impl BlockWorld for LavaWorld<'_> {
    fn get_block(&self, pos: BlockPos) -> BlockState {
        self.changes.get(&pos).copied().unwrap_or_else(|| self.world.get_block(pos))
    }
    fn set_block(&mut self, pos: BlockPos, state: BlockState) {
        self.changes.insert(pos, state);
    }
    fn is_loaded(&self, pos: BlockPos) -> bool {
        self.world.is_loaded(pos)
    }
    fn is_face_solid(&self, pos: BlockPos, dir: Direction) -> bool {
        if self.changes.contains_key(&pos) {
            !self.get_block(pos).is_air()
        } else {
            self.world.is_face_solid(pos, dir)
        }
    }
}

/// MC `AABB.getSize()` solidity threshold: `0.7291666666666666D` =
/// `35.0 / 48.0` (BlockBehaviour `calculateSolid`). Written as the exact
/// fraction, not a decimal literal, so the 1-ulp rounding of the Java
/// literal can never drift.
const SOLID_SIZE_THRESHOLD: f64 = 35.0 / 48.0;

/// MC `BlockStateBase.blocksMotion()`:
/// `block != COBWEB && block != BAMBOO_SAPLING && isSolid()`, where
/// `isSolid()` is `legacySolid` (BlockBehaviour `calculateSolid`): empty
/// collision shape → false, otherwise the shape bounds satisfy
/// `getSize() >= 0.7291666666666666` (`(xsize+ysize+zsize)/3`, `AABB
/// .getSize()`) or `getYsize() >= 1.0`. Full cubes pass via the 1.0 mean;
/// partial blocks pass only when their bounds are big enough (e.g. a bottom
/// slab's 1.0 x/z extent → mean 0.833 → solid, while a 0.25 fence post
/// passes through the ysize >= 1.0 arm). COBWEB / BAMBOO_SAPLING are not
/// registered in metavox; their collision shapes are `Empty`, matching MC's
/// special-case exemption.
fn blocks_motion(behaviors: &BlockBehaviorRegistry, state: BlockState) -> bool {
    let shape = behaviors.get_for_state(state).get_collision_shape(state);
    if shape.is_empty() {
        return false;
    }
    let (sx, sy, sz) = shape_bounds_size(&shape);
    (sx + sy + sz) / 3.0 >= SOLID_SIZE_THRESHOLD || sy >= 1.0
}

/// Union bounds sizes `(x, y, z)` of a collision shape (MC
/// `VoxelShape.bounds()` → `AABB.getXsize/getYsize/getZsize`).
fn shape_bounds_size(shape: &VoxelShape) -> (f64, f64, f64) {
    match shape {
        VoxelShape::Full => (1.0, 1.0, 1.0),
        VoxelShape::Empty => (0.0, 0.0, 0.0),
        VoxelShape::Boxes(boxes) => {
            let mut min = [f64::MAX; 3];
            let mut max = [f64::MIN; 3];
            for b in boxes {
                min[0] = min[0].min(b.min.x);
                min[1] = min[1].min(b.min.y);
                min[2] = min[2].min(b.min.z);
                max[0] = max[0].max(b.max.x);
                max[1] = max[1].max(b.max.y);
                max[2] = max[2].max(b.max.z);
            }
            (max[0] - min[0], max[1] - min[1], max[2] - min[2])
        }
    }
}

/// MC `LavaFluid.isFlammable`: inside build height, chunk loaded, and the
/// state `ignitedByLava()`. metavox has no build-height limit; reads outside
/// loaded columns return AIR (never in the table), so the `is_loaded` gate is
/// the only check needed.
fn is_flammable_at(
    world: &dyn BlockWorld,
    ignition: &IgnitedByLavaTable,
    pos: BlockPos,
) -> bool {
    world.is_loaded(pos) && ignition.ignited_by_lava(world.get_block(pos))
}

/// MC `LavaFluid.hasFlammableNeighbours`: any of the six neighbors is
/// flammable.
fn has_flammable_neighbours(
    world: &dyn BlockWorld,
    ignition: &IgnitedByLavaTable,
    pos: BlockPos,
) -> bool {
    Direction::ALL.iter().any(|&dir| {
        let n = dir.normal();
        is_flammable_at(world, ignition, [pos[0] + n.x, pos[1] + n.y, pos[2] + n.z])
    })
}

/// One MC `LavaFluid.randomTick` as a pure computation: reads `world`,
/// consumes `rand` (MC's `Level.random` LCG — fire, fluid, and random ticks
/// all draw from that stream in MC), and returns the fire placements without
/// touching the world.
///
/// MC double-dispatch note: `ServerLevel.tickChunk` invokes
/// `LiquidBlock.randomTick` (→ `FluidState.randomTick` → this) and
/// `FluidState.randomTick` (a no-op-gated override) for every selected
/// position, so lava runs this twice per selected cell; the app must call it
/// twice to match the real random-tick stream.
#[allow(clippy::too_many_arguments)]
pub fn lava_random_tick(
    pos: BlockPos,
    world: &dyn BlockWorld,
    registry: &BlockRegistry,
    behaviors: &BlockBehaviorRegistry,
    ignition: &IgnitedByLavaTable,
    flammability: &FlammabilityTables,
    cfg: &LavaRandomTickConfig,
    rand: &mut u32,
) -> LavaRandomTickResult {
    let mut world = LavaWorld::new(world);
    let mut result = LavaRandomTickResult::default();

    if !cfg.can_spread_fire_around {
        return result;
    }

    let i = rand_int(rand, 3);
    if i > 0 {
        // MC upward walk: up to `i` steps, each stepping +1 y and
        // `nextInt(3) - 1` in x and z (RNG consumed dx first, then dz).
        let mut walk = pos;
        for _ in 0..i {
            let dx = rand_int(rand, 3) as i32 - 1;
            let dz = rand_int(rand, 3) as i32 - 1;
            walk = [walk[0] + dx, walk[1] + 1, walk[2] + dz];
            if !world.is_loaded(walk) {
                return result;
            }
            let state = world.get_block(walk);
            if state.is_air() {
                if has_flammable_neighbours(&world, ignition, walk) {
                    let fire = base_fire_state(&world, registry, flammability, walk);
                    world.set_block(walk, fire);
                    result.ignited.push((walk, fire));
                    return result;
                }
            } else if blocks_motion(behaviors, state) {
                return result;
            }
        }
    } else {
        // MC horizontal probes: three attempts around the lava, each probing
        // the block and placing fire above it when the block is flammable.
        for _ in 0..3 {
            let dx = rand_int(rand, 3) as i32 - 1;
            let dz = rand_int(rand, 3) as i32 - 1;
            let probe = [pos[0] + dx, pos[1], pos[2] + dz];
            if !world.is_loaded(probe) {
                return result;
            }
            let fire_pos = [probe[0], probe[1] + 1, probe[2]];
            if world.get_block(fire_pos).is_air() && is_flammable_at(&world, ignition, probe) {
                // MC quirk: `BaseFireBlock.getState(level, probe)` is computed
                // at the flammable block (soul-base check below it,
                // connection booleans around it) but the fire is placed one
                // block above it.
                let fire = base_fire_state(&world, registry, flammability, probe);
                world.set_block(fire_pos, fire);
                result.ignited.push((fire_pos, fire));
            }
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct TestWorld {
        blocks: HashMap<BlockPos, BlockState>,
        /// Positions treated as unloaded (MC `ServerLevel.isLoaded` false).
        unloaded: std::collections::HashSet<BlockPos>,
    }

    impl BlockWorld for TestWorld {
        fn get_block(&self, pos: BlockPos) -> BlockState {
            self.blocks.get(&pos).copied().unwrap_or(BlockState::AIR)
        }
        fn set_block(&mut self, pos: BlockPos, state: BlockState) {
            self.blocks.insert(pos, state);
        }
        fn is_loaded(&self, pos: BlockPos) -> bool {
            !self.unloaded.contains(&pos)
        }
    }

    fn env() -> (BlockRegistry, BlockBehaviorRegistry) {
        (BlockRegistry::new(), BlockBehaviorRegistry::default())
    }

    /// Event-driven simulation: seed fluid ticks, then process the scheduler
    /// in time order until it drains (matching MC's scheduled-tick model).
    fn drive(sim: &mut FluidSim, seeds: &[BlockPos], duration: u64) {
        for &p in seeds {
            if let Some(fs) = sim.fluid_at(p) {
                sim.schedule_fluid_tick(p, fs.kind);
            }
        }
        let end = sim.current_tick + duration;
        loop {
            let t = sim.current_tick;
            if t >= end {
                break;
            }
            let due = sim.scheduler.collect_due(t, 65536);
            if !due.is_empty() {
                for st in due {
                    match st.block.0 {
                        WATER | LAVA => sim.tick(st.pos),
                        BUBBLE_COLUMN => sim.tick_bubble_column(st.pos),
                        SOUL_SAND | MAGMA_BLOCK => sim.update_bubble_column(st.pos),
                        _ => {}
                    }
                }
            }
            sim.current_tick = t + 1;
        }
    }

    fn level_of(reg: &BlockRegistry, state: BlockState) -> Option<u8> {
        fluid_state_of(reg, state).map(|fs| fs.level)
    }

    fn stone(id: u16) -> BlockState {
        BlockState::new(BlockId(id), 0)
    }

    #[test]
    fn legacy_level_encoding() {
        // Encode: level 0 = source, 1-7 = flowing (amount 8-level),
        // 8 = falling full.
        assert_eq!(FluidState::source(FluidKind::Water).level, 0);
        assert_eq!(FluidState::flowing(FluidKind::Water, 7).level, 1);
        assert_eq!(FluidState::flowing(FluidKind::Water, 1).level, 7);
        assert_eq!(FluidState::falling(FluidKind::Lava).level, 8);
        // Decode.
        let fs = FluidState { kind: FluidKind::Lava, level: 2 };
        assert_eq!(fs.amount(), 6);
        assert!(!fs.is_source() && !fs.is_falling());
        let fs = FluidState { kind: FluidKind::Water, level: 9 };
        assert!(fs.is_falling());
        assert_eq!(fs.amount(), 7); // 16 - 9
        let fs = FluidState { kind: FluidKind::Water, level: 8 };
        assert_eq!(fs.amount(), 8);
        // Round-trip through a block state.
        let (reg, _) = env();
        let state = fluid_block_state(&reg, FluidKind::Water, 1);
        let fs = fluid_state_of(&reg, state).unwrap();
        assert_eq!(fs.amount(), 7);
        assert_eq!(fs.own_height(), 7.0 / 9.0);
    }

    #[test]
    fn water_source_spreads_seven_blocks() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        // Wide floor: no edge within slope-find distance 4, so all spread
        // directions are equally good and water flows the full 7 blocks.
        for x in -8..=16 {
            for z in -8..=8 {
                world.set_block([x, 0, z], stone(STONE));
            }
        }
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        drive(&mut sim, &[[0, 1, 0]], 400);

        assert_eq!(level_of(&reg, world.get_block([0, 1, 0])), Some(0));
        for x in 1..=7 {
            assert!(
                level_of(&reg, world.get_block([x, 1, 0])).is_some(),
                "water should reach x={x}"
            );
        }
        // Legacy levels along the flow: amount 7 at x=1 down to amount 1.
        assert_eq!(level_of(&reg, world.get_block([1, 1, 0])), Some(1));
        assert_eq!(level_of(&reg, world.get_block([7, 1, 0])), Some(7));
        assert_eq!(
            level_of(&reg, world.get_block([8, 1, 0])),
            None,
            "water must not reach x=8"
        );
    }

    #[test]
    fn lava_spreads_three_blocks_overworld() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        // Wide floor: no edge within lava's slope-find distance (2).
        for x in -5..=9 {
            for z in -4..=4 {
                world.set_block([x, 0, z], stone(STONE));
            }
        }
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Lava, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        drive(&mut sim, &[[0, 1, 0]], 600);

        for x in 1..=3 {
            assert!(
                level_of(&reg, world.get_block([x, 1, 0])).is_some(),
                "lava should reach x={x}"
            );
        }
        // Lava drop-off is 2 in the overworld: amounts 6, 4, 2 → levels 2, 4, 6.
        assert_eq!(level_of(&reg, world.get_block([1, 1, 0])), Some(2));
        assert_eq!(level_of(&reg, world.get_block([3, 1, 0])), Some(6));
        assert_eq!(
            level_of(&reg, world.get_block([4, 1, 0])),
            None,
            "lava must not reach x=4 in overworld"
        );
    }

    #[test]
    fn lava_spreads_seven_blocks_nether() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        // Wide floor: no edge within nether lava's slope-find distance (4).
        for x in -8..=16 {
            for z in -8..=8 {
                world.set_block([x, 0, z], stone(STONE));
            }
        }
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Lava, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, true, true);
        drive(&mut sim, &[[0, 1, 0]], 600);

        for x in 1..=7 {
            assert!(
                level_of(&reg, world.get_block([x, 1, 0])).is_some(),
                "lava should reach x={x} in nether"
            );
        }
        assert_eq!(level_of(&reg, world.get_block([8, 1, 0])), None);
    }

    #[test]
    fn water_falls_downward() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        world.set_block([0, 5, 0], fluid_block_state(&reg, FluidKind::Water, 0));
        // Floor at y=-1.
        world.set_block([0, -1, 0], stone(STONE));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        drive(&mut sim, &[[0, 5, 0]], 200);

        assert!(
            level_of(&reg, world.get_block([0, 0, 0])).is_some(),
            "water should fall to y=0"
        );
        assert_eq!(
            level_of(&reg, world.get_block([0, 3, 0])),
            Some(8),
            "falling column uses legacy level 8"
        );
        assert_eq!(
            level_of(&reg, world.get_block([0, 5, 0])),
            Some(0),
            "source remains"
        );
    }

    #[test]
    fn falling_fluid_does_not_overwrite_same_source_below() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        // Source below, falling segment in the middle, and a source above
        // sustaining it (without fluid above, the tick re-derives the falling
        // block to empty and it dries up — MC behavior).
        world.set_block([0, 0, 0], fluid_block_state(&reg, FluidKind::Water, 0));
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 8));
        world.set_block([0, 2, 0], fluid_block_state(&reg, FluidKind::Water, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        sim.tick([0, 1, 0]);
        drop(sim);

        // MC canMaybePassThrough rejects a same-fluid source below
        // (isSourceBlockOfThisType), and isWaterHole suppresses side spread.
        assert_eq!(
            level_of(&reg, world.get_block([0, 0, 0])),
            Some(0),
            "source below a falling column is untouched"
        );
        assert_eq!(level_of(&reg, world.get_block([0, 1, 0])), Some(8));
        assert_eq!(
            level_of(&reg, world.get_block([1, 1, 0])),
            None,
            "no sideways spread onto a water hole"
        );
    }

    #[test]
    fn slope_preference_toward_hole() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        // Floor with a hole at [2,0,0].
        for x in -2..=5 {
            for z in -2..=2 {
                if x == 2 && z == 0 {
                    continue;
                }
                world.set_block([x, 0, z], stone(STONE));
            }
        }
        // Pit floor far below so falling water has somewhere to go.
        for x in 0..=4 {
            for z in -2..=2 {
                world.set_block([x, -5, z], stone(STONE));
            }
        }
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        drive(&mut sim, &[[0, 1, 0]], 300);

        // The hole direction (distance 0) clears the spread map: water flows
        // straight for the hole and falls.
        assert!(
            level_of(&reg, world.get_block([2, 1, 0])).is_some(),
            "water reaches the hole"
        );
        assert!(
            level_of(&reg, world.get_block([2, -4, 0])).is_some()
                || level_of(&reg, world.get_block([2, 0, 0])).is_some(),
            "water fell through the hole"
        );
        assert_eq!(
            level_of(&reg, world.get_block([1, 1, -1])),
            None,
            "slope preference suppresses the diagonal spread on the first hop"
        );
    }

    #[test]
    fn water_not_replaced_horizontally() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        for x in -2..=4 {
            world.set_block([x, 0, 0], stone(STONE));
            world.set_block([x, 0, 1], stone(STONE));
            world.set_block([x, 0, -1], stone(STONE));
        }
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));
        // Thin flowing water (legacy level 7 = amount 1) next to the source.
        world.set_block([1, 1, 0], fluid_block_state(&reg, FluidKind::Water, 7));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        drive(&mut sim, &[[0, 1, 0]], 200);

        // MC WaterFluid.canBeReplacedWith is only true for DOWN + non-water
        // incoming, so horizontal spread never overwrites existing water.
        assert_eq!(
            level_of(&reg, world.get_block([1, 1, 0])),
            Some(7),
            "existing water keeps its level"
        );
        assert_eq!(
            level_of(&reg, world.get_block([2, 1, 0])),
            None,
            "no flow through the thin water (it is not re-fed from the side)"
        );
    }

    #[test]
    fn infinite_water_creates_source() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        // Wide floor so both sources spread toward the gap instead of
        // preferring a nearby floor edge.
        for x in -6..=8 {
            for z in -6..=6 {
                world.set_block([x, 0, z], stone(STONE));
            }
        }
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));
        world.set_block([2, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        drive(&mut sim, &[[0, 1, 0], [2, 1, 0]], 300);

        assert_eq!(
            level_of(&reg, world.get_block([1, 1, 0])),
            Some(0),
            "gap between two sources becomes a source"
        );
    }

    #[test]
    fn no_infinite_water_when_disabled() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        for x in -6..=8 {
            for z in -6..=6 {
                world.set_block([x, 0, z], stone(STONE));
            }
        }
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));
        world.set_block([2, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, false);
        drive(&mut sim, &[[0, 1, 0], [2, 1, 0]], 300);

        let lv = level_of(&reg, world.get_block([1, 1, 0]));
        assert!(lv != Some(0), "gap must not become a source when disabled");
    }

    #[test]
    fn water_next_to_lava_source_makes_obsidian() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        // Wide floor: water reaches the lava instead of preferring an edge.
        for x in -12..=14 {
            for z in -12..=12 {
                world.set_block([x, 0, z], stone(STONE));
            }
        }
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Lava, 0));
        world.set_block([2, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        drive(&mut sim, &[[2, 1, 0]], 200);

        // MC mechanism: water spreading adjacent to the lava fires the lava
        // block's neighborChanged → LiquidBlock.shouldSpreadLiquid.
        assert_eq!(
            world.get_block([0, 1, 0]).block_id.0,
            OBSIDIAN,
            "lava source next to arriving water becomes obsidian"
        );
    }

    #[test]
    fn flowing_lava_next_to_water_makes_cobblestone() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        for x in -1..=3 {
            world.set_block([x, 0, 0], stone(STONE));
        }
        // Flowing lava (legacy level 2 = amount 6) with water beside it.
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Lava, 2));
        world.set_block([1, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        sim.on_neighbor_changed([0, 1, 0]);

        assert_eq!(
            world.get_block([0, 1, 0]).block_id.0,
            COBBLESTONE,
            "flowing lava touching water becomes cobblestone"
        );
    }

    #[test]
    fn lava_onto_water_makes_stone() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));
        world.set_block([0, 2, 0], fluid_block_state(&reg, FluidKind::Lava, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        drive(&mut sim, &[[0, 2, 0]], 200);

        // MC LavaFluid.spreadTo: lava spreading DOWN onto water sets STONE
        // (target is a LiquidBlock) and the lava is consumed.
        assert_eq!(
            world.get_block([0, 1, 0]).block_id.0,
            STONE,
            "lava falling onto water becomes stone"
        );
    }

    #[test]
    fn water_dries_up_when_source_removed() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        // Floor plus z-walls to confine the water to a 1-D channel along x.
        // Long enough that no channel edge is within slope-find distance 4.
        for x in -12..=12 {
            world.set_block([x, 0, 0], stone(STONE));
            world.set_block([x, 1, 1], stone(STONE));
            world.set_block([x, 1, -1], stone(STONE));
        }
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));

        // Spread first.
        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        drive(&mut sim, &[[0, 1, 0]], 300);
        drop(sim);
        assert!(
            level_of(&reg, world.get_block([3, 1, 0])).is_some(),
            "water spread before removal"
        );

        // Remove the source and let the flowing water dry up.
        world.set_block([0, 1, 0], BlockState::AIR);
        let mut scheduler2 = TickScheduler::new();
        let mut sim = FluidSim::new(
            &mut world,
            &reg,
            &behaviors,
            &mut scheduler2,
            500,
            false,
            true,
        );
        // Notify the fluid on both sides of the removed source.
        sim.on_neighbor_changed([1, 1, 0]);
        sim.on_neighbor_changed([-1, 1, 0]);
        drive(&mut sim, &[], 800);
        drop(sim);

        assert_eq!(
            level_of(&reg, world.get_block([3, 1, 0])),
            None,
            "flowing water dries up once source is gone"
        );
    }

    #[test]
    fn bubble_column_forms_above_soul_sand() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        world.set_block([0, 0, 0], stone(SOUL_SAND));
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));
        world.set_block([0, 2, 0], fluid_block_state(&reg, FluidKind::Water, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        // MC model: soul sand schedules a +20 tick; the tick runs
        // BubbleColumnBlock.updateColumn above it.
        sim.schedule_bubble_base_check([0, 0, 0]);
        drive(&mut sim, &[], 40);

        for y in 1..=2 {
            assert_eq!(
                world.get_block([0, y, 0]).block_id.0,
                BUBBLE_COLUMN,
                "water source at y={y} above soul sand becomes a bubble column"
            );
        }
        let def = reg.state_definition(BlockId(BUBBLE_COLUMN));
        let drag_raw = def.get_raw(world.get_block([0, 1, 0]).state_data, 0);
        assert_eq!(drag_raw, 1, "soul sand column has drag=false (raw 1)");
    }

    #[test]
    fn bubble_column_magma_has_drag() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        world.set_block([0, 0, 0], stone(MAGMA_BLOCK));
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        sim.schedule_bubble_base_check([0, 0, 0]);
        drive(&mut sim, &[], 40);

        assert_eq!(world.get_block([0, 1, 0]).block_id.0, BUBBLE_COLUMN);
        let def = reg.state_definition(BlockId(BUBBLE_COLUMN));
        let drag_raw = def.get_raw(world.get_block([0, 1, 0]).state_data, 0);
        assert_eq!(drag_raw, 0, "magma column has drag=true (raw 0)");
    }

    #[test]
    fn bubble_column_only_converts_water_sources() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        world.set_block([0, 0, 0], stone(SOUL_SAND));
        // Flowing water (legacy level 1 = amount 7) above the soul sand.
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 1));

        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        sim.schedule_bubble_base_check([0, 0, 0]);
        drive(&mut sim, &[], 40);

        assert_eq!(
            world.get_block([0, 1, 0]).block_id.0,
            WATER,
            "flowing water is not converted (canExistIn requires a source)"
        );
    }

    #[test]
    fn bubble_column_reverts_when_base_removed() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        world.set_block([0, 0, 0], stone(SOUL_SAND));
        world.set_block([0, 1, 0], fluid_block_state(&reg, FluidKind::Water, 0));

        {
            let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
            sim.update_bubble_column([0, 0, 0]);
        }
        assert_eq!(world.get_block([0, 1, 0]).block_id.0, BUBBLE_COLUMN);

        // Remove the base; the column's own tick (MC BubbleColumnBlock.tick)
        // reverts it to a water source via getColumnState.
        world.set_block([0, 0, 0], BlockState::AIR);
        {
            let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
            sim.tick_bubble_column([0, 1, 0]);
        }

        assert_eq!(
            level_of(&reg, world.get_block([0, 1, 0])),
            Some(0),
            "column reverts to a water source"
        );
    }

    #[test]
    fn bubble_column_fluid_state_is_water_source() {
        let (reg, _) = env();
        let column = BlockState::new(BlockId(BUBBLE_COLUMN), 0);
        let fs = fluid_state_of(&reg, column).unwrap();
        assert_eq!(fs.kind, FluidKind::Water);
        assert!(fs.is_source());
    }

    #[test]
    fn fluid_tick_delays_match_mc() {
        let (reg, behaviors) = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut sim = FluidSim::new(&mut world, &reg, &behaviors, &mut scheduler, 0, false, true);
        assert_eq!(sim.tick_delay(FluidKind::Water), 5);
        assert_eq!(sim.tick_delay(FluidKind::Lava), 30);
        sim.is_nether = true;
        assert_eq!(sim.tick_delay(FluidKind::Lava), 10);
    }

    // --- Lava random ticks (MC `LavaFluid.randomTick` → fire ignition) ---

    fn lava_env(
    ) -> (
        BlockRegistry,
        BlockBehaviorRegistry,
        IgnitedByLavaTable,
        FlammabilityTables,
    ) {
        let reg = BlockRegistry::new();
        let ignition = IgnitedByLavaTable::resolve(&reg);
        let flammability = FlammabilityTables::resolve(&reg);
        (reg, BlockBehaviorRegistry::default(), ignition, flammability)
    }

    fn tnt() -> BlockState {
        BlockState::new(BlockId(crate::fire::TNT), 0)
    }

    /// Deterministic LCG seeds for the `rand_int(rand, 3)` stream, verified
    /// against the recurrence `rand = rand*3 + 1013904223`:
    ///   seed 0 → i=1, step dx=0 dz=0
    ///   seed 2 → i=0, probe1 dx=1 dz=-1, probe2 dx=1 dz=1, probe3 dx=0 dz=-1
    #[test]
    fn lava_upward_walk_ignites_air_with_flammable_neighbor() {
        let (reg, behaviors, ignition, flammability) = lava_env();
        let mut world = TestWorld::default();
        world.set_block([0, 1, 0], BlockState::new(BlockId(LAVA), 0));
        world.set_block([1, 2, 0], tnt());

        let mut rand: u32 = 0;
        let result = lava_random_tick(
            [0, 1, 0],
            &world,
            &reg,
            &behaviors,
            &ignition,
            &flammability,
            &LavaRandomTickConfig::default(),
            &mut rand,
        );

        assert_eq!(result.ignited.len(), 1);
        let (pos, state) = &result.ignited[0];
        assert_eq!(*pos, [0, 2, 0]);
        assert_eq!(state.block_id.0, crate::fire::FIRE);
    }

    #[test]
    fn lava_upward_walk_returns_on_solid_block() {
        let (reg, behaviors, ignition, flammability) = lava_env();
        let mut world = TestWorld::default();
        world.set_block([0, 1, 0], BlockState::new(BlockId(LAVA), 0));
        world.set_block([0, 2, 0], stone(STONE));

        let mut rand: u32 = 0;
        let result = lava_random_tick(
            [0, 1, 0],
            &world,
            &reg,
            &behaviors,
            &ignition,
            &flammability,
            &LavaRandomTickConfig::default(),
            &mut rand,
        );

        assert!(result.ignited.is_empty());
    }

    #[test]
    fn lava_upward_walk_air_without_flammable_neighbor_no_fire() {
        let (reg, behaviors, ignition, flammability) = lava_env();
        let mut world = TestWorld::default();
        world.set_block([0, 1, 0], BlockState::new(BlockId(LAVA), 0));

        let mut rand: u32 = 0;
        let result = lava_random_tick(
            [0, 1, 0],
            &world,
            &reg,
            &behaviors,
            &ignition,
            &flammability,
            &LavaRandomTickConfig::default(),
            &mut rand,
        );

        assert!(result.ignited.is_empty());
    }

    #[test]
    fn lava_upward_walk_returns_when_position_unloaded() {
        let (reg, behaviors, ignition, flammability) = lava_env();
        let mut world = TestWorld::default();
        world.set_block([0, 1, 0], BlockState::new(BlockId(LAVA), 0));
        world.set_block([1, 2, 0], tnt());
        world.unloaded.insert([0, 2, 0]);

        let mut rand: u32 = 0;
        let result = lava_random_tick(
            [0, 1, 0],
            &world,
            &reg,
            &behaviors,
            &ignition,
            &flammability,
            &LavaRandomTickConfig::default(),
            &mut rand,
        );

        assert!(result.ignited.is_empty());
    }

    #[test]
    fn lava_horizontal_probe_ignites_above_flammable_block() {
        let (reg, behaviors, ignition, flammability) = lava_env();
        let mut world = TestWorld::default();
        world.set_block([0, 1, 0], BlockState::new(BlockId(LAVA), 0));
        // Seed 2: probe1 = lava + (1, 0, -1).
        world.set_block([1, 1, -1], tnt());

        let mut rand: u32 = 2;
        let result = lava_random_tick(
            [0, 1, 0],
            &world,
            &reg,
            &behaviors,
            &ignition,
            &flammability,
            &LavaRandomTickConfig::default(),
            &mut rand,
        );

        assert_eq!(result.ignited.len(), 1);
        let (pos, state) = &result.ignited[0];
        assert_eq!(*pos, [1, 2, -1]);
        assert_eq!(state.block_id.0, crate::fire::FIRE);
    }

    #[test]
    fn lava_horizontal_probe_places_soul_fire_above_soul_base() {
        let (reg, behaviors, ignition, flammability) = lava_env();
        let mut world = TestWorld::default();
        world.set_block([0, 1, 0], BlockState::new(BlockId(LAVA), 0));
        // MC quirk: `BaseFireBlock.getState` is computed at the flammable
        // probe — a soul base below it yields SOUL_FIRE, placed one above.
        world.set_block([1, 1, -1], tnt());
        world.set_block([1, 0, -1], BlockState::new(BlockId(crate::fire::SOUL_SAND), 0));

        let mut rand: u32 = 2;
        let result = lava_random_tick(
            [0, 1, 0],
            &world,
            &reg,
            &behaviors,
            &ignition,
            &flammability,
            &LavaRandomTickConfig::default(),
            &mut rand,
        );

        assert_eq!(result.ignited.len(), 1);
        let (pos, state) = &result.ignited[0];
        assert_eq!(*pos, [1, 2, -1]);
        assert_eq!(state.block_id.0, crate::fire::SOUL_FIRE);
    }

    #[test]
    fn lava_horizontal_probe_returns_when_position_unloaded() {
        let (reg, behaviors, ignition, flammability) = lava_env();
        let mut world = TestWorld::default();
        world.set_block([0, 1, 0], BlockState::new(BlockId(LAVA), 0));
        world.set_block([1, 1, -1], tnt());
        world.unloaded.insert([1, 1, -1]);

        let mut rand: u32 = 2;
        let result = lava_random_tick(
            [0, 1, 0],
            &world,
            &reg,
            &behaviors,
            &ignition,
            &flammability,
            &LavaRandomTickConfig::default(),
            &mut rand,
        );

        assert!(result.ignited.is_empty());
    }

    #[test]
    fn lava_random_tick_gated_by_can_spread_fire_around() {
        let (reg, behaviors, ignition, flammability) = lava_env();
        let mut world = TestWorld::default();
        world.set_block([0, 1, 0], BlockState::new(BlockId(LAVA), 0));
        world.set_block([1, 1, -1], tnt());

        let mut rand: u32 = 2;
        let cfg = LavaRandomTickConfig { can_spread_fire_around: false };
        let result = lava_random_tick(
            [0, 1, 0],
            &world,
            &reg,
            &behaviors,
            &ignition,
            &flammability,
            &cfg,
            &mut rand,
        );

        assert!(result.ignited.is_empty());
        assert_eq!(rand, 2, "gated-out tick must not consume the RNG");
    }

}
