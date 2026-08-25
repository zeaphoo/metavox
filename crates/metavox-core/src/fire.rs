//! Fire — 1:1 with MC `FireBlock` / `BaseFireBlock` / `SoulFireBlock`.
//!
//! Implements the fire simulation that runs on scheduled block ticks
//! (MC `FireBlock.tick`):
//! - age growth (`min(15, age + randInt(3) / 2)`), tick delay `30 + randInt(10)`
//! - burn-out at age 15 (`randInt(4) == 0` over a non-burnable support)
//! - support/extinguish checks (`canSurvive`, `isValidFireLocation`)
//! - rain extinguishing (`nextFloat() < 0.2 + age * 0.03`)
//! - neighbor burn-out (`checkBurnOut` with the 300/250 chance bounds)
//! - the 3×6×5 neighbor-ignition loop (`getIgniteOdds` around air cells)
//! - the full `setFlammable` ignite/burn odds table (MC `FireBlock.bootStrap`)
//!
//! Soul fire (MC `SoulFireBlock`) never spreads and never schedules ticks;
//! it only dies when its support (`soul_fire_base_blocks` tag: soul sand /
//! soul soil) is removed.
//!
//! API shape follows [`crate::fluid::FluidSim`]: [`FireSim`] drives the
//! mutable world; the pure function [`fire_tick`] computes one MC tick
//! against a read-only [`BlockWorld`] and returns the resulting operations
//! ([`FireTickResult`]) so servers can also drive fire without handing over
//! a mutable world.
//!
//! Documented approximations (metavox-core has no biomes/heightmap, no
//! player list, no VoxelShape face solidity):
//! - `Level.isRainingAt(pos)` ≈ the uniform [`FireConfig::is_raining`] flag
//!   (hook: [`FireConfig::is_extinguished_by_rain`]).
//! - `ServerLevel.canSpreadFireAround` (gamerule
//!   `FIRE_SPREAD_RADIUS_AROUND_PLAYER` distance check) ≈
//!   [`FireConfig::can_spread_fire_around`].
//! - `EnvironmentAttributes.INCREASED_FIRE_BURNOUT` ≈
//!   [`FireConfig::increased_fire_burnout`].
//! - `BlockState.isFaceSturdy` uses the [`BlockWorld::is_face_solid`]
//!   default (`!is_air`). MC 1.21.11 semantics (verified against the
//!   decompiled client): `BlockStateBase.isFaceSturdy(getter, pos, dir)`
//!   with `SupportType.FULL` (SupportType.java) is
//!   `Block.isFaceFull(state.getBlockSupportShape(getter, pos), dir)`
//!   (Block.java:330-334) = `isShapeFullBlock(shape.getFaceShape(dir))` —
//!   the face must be fully covered by the support shape. A full cube
//!   passes; a bottom slab (collision 0..0.5 y) has an EMPTY UP face, so
//!   fire cannot sit on it (FireBlock.java:106/130/159, BaseFireBlock
//!   .java:71). The fire API only receives the [`BlockRegistry`] (block
//!   shapes live in `BlockBehaviorRegistry`, which fire never sees), so the
//!   `!is_air` approximation stays; a caller with shape access can tighten
//!   it by overriding `is_face_solid` with
//!   `get_collision_shape(state).is_full()` for the up face.
//! - setBlock flags (260 / 3) and the levelEvent 1009 fizz are not modeled;
//!   `TntBlock.prime` entity spawns are surfaced via
//!   [`FireTickResult::primed_tnt`] / [`FireSim::primed_tnt`].

use std::collections::HashMap;

use crate::behavior::BlockWorld;
use crate::block::{BlockId, BlockState};
use crate::direction::Direction;
use crate::registry::BlockRegistry;
use crate::tick::{BlockPos, TickPriority, TickScheduler};

// --- Block IDs (kept in sync with registry.rs) ---
pub const BEDROCK: u16 = 5;
pub const NETHERRACK: u16 = 79;
pub const SOUL_SAND: u16 = 80;
pub const SOUL_SOIL: u16 = 81;
pub const TNT: u16 = 98;
pub const MAGMA_BLOCK: u16 = 105;
pub const FIRE: u16 = 136;
pub const SOUL_FIRE: u16 = 137;

/// MC `FireBlock.MAX_AGE`.
pub const MAX_AGE: u8 = 15;
/// MC `BaseFireBlock` entity damage for fire (`fireDamage` in constructor).
pub const FIRE_DAMAGE: f32 = 1.0;
/// MC `BaseFireBlock` entity damage for soul fire.
pub const SOUL_FIRE_DAMAGE: f32 = 2.0;

/// MC `FireBlock.getFireTickDelay`: `30 + random.nextInt(10)`.
pub const FIRE_TICK_BASE_DELAY: u32 = 30;
pub const FIRE_TICK_DELAY_RANDOM: u32 = 10;

/// MC `FireBlock.bootStrap` — the complete `setFlammable` table, transcribed
/// 1:1 (block name, ignite odds / catchFire chance, burn odds). 206 entries.
/// Entries whose block is not registered in metavox's [`BlockRegistry`] are
/// skipped during resolution (`FlammabilityTables::resolve`) — they can never
/// match a world block.
pub const FLAMMABLE_BLOCKS: &[(&str, u32, u32)] = &[
    // Planks (5, 20)
    ("oak_planks", 5, 20),
    ("spruce_planks", 5, 20),
    ("birch_planks", 5, 20),
    ("jungle_planks", 5, 20),
    ("acacia_planks", 5, 20),
    ("cherry_planks", 5, 20),
    ("dark_oak_planks", 5, 20),
    ("pale_oak_planks", 5, 20),
    ("mangrove_planks", 5, 20),
    ("bamboo_planks", 5, 20),
    ("bamboo_mosaic", 5, 20),
    // Slabs (5, 20)
    ("oak_slab", 5, 20),
    ("spruce_slab", 5, 20),
    ("birch_slab", 5, 20),
    ("jungle_slab", 5, 20),
    ("acacia_slab", 5, 20),
    ("cherry_slab", 5, 20),
    ("dark_oak_slab", 5, 20),
    ("pale_oak_slab", 5, 20),
    ("mangrove_slab", 5, 20),
    ("bamboo_slab", 5, 20),
    ("bamboo_mosaic_slab", 5, 20),
    // Fence gates (5, 20)
    ("oak_fence_gate", 5, 20),
    ("spruce_fence_gate", 5, 20),
    ("birch_fence_gate", 5, 20),
    ("jungle_fence_gate", 5, 20),
    ("acacia_fence_gate", 5, 20),
    ("cherry_fence_gate", 5, 20),
    ("dark_oak_fence_gate", 5, 20),
    ("pale_oak_fence_gate", 5, 20),
    ("mangrove_fence_gate", 5, 20),
    ("bamboo_fence_gate", 5, 20),
    // Fences (5, 20)
    ("oak_fence", 5, 20),
    ("spruce_fence", 5, 20),
    ("birch_fence", 5, 20),
    ("jungle_fence", 5, 20),
    ("acacia_fence", 5, 20),
    ("cherry_fence", 5, 20),
    ("dark_oak_fence", 5, 20),
    ("pale_oak_fence", 5, 20),
    ("mangrove_fence", 5, 20),
    ("bamboo_fence", 5, 20),
    // Stairs (5, 20)
    ("oak_stairs", 5, 20),
    ("birch_stairs", 5, 20),
    ("spruce_stairs", 5, 20),
    ("jungle_stairs", 5, 20),
    ("acacia_stairs", 5, 20),
    ("cherry_stairs", 5, 20),
    ("dark_oak_stairs", 5, 20),
    ("pale_oak_stairs", 5, 20),
    ("mangrove_stairs", 5, 20),
    ("bamboo_stairs", 5, 20),
    ("bamboo_mosaic_stairs", 5, 20),
    // Logs (5, 5)
    ("oak_log", 5, 5),
    ("spruce_log", 5, 5),
    ("birch_log", 5, 5),
    ("jungle_log", 5, 5),
    ("acacia_log", 5, 5),
    ("cherry_log", 5, 5),
    ("pale_oak_log", 5, 5),
    ("dark_oak_log", 5, 5),
    ("mangrove_log", 5, 5),
    ("bamboo_block", 5, 5),
    // Stripped logs (5, 5)
    ("stripped_oak_log", 5, 5),
    ("stripped_spruce_log", 5, 5),
    ("stripped_birch_log", 5, 5),
    ("stripped_jungle_log", 5, 5),
    ("stripped_acacia_log", 5, 5),
    ("stripped_cherry_log", 5, 5),
    ("stripped_dark_oak_log", 5, 5),
    ("stripped_pale_oak_log", 5, 5),
    ("stripped_mangrove_log", 5, 5),
    ("stripped_bamboo_block", 5, 5),
    // Stripped wood (5, 5)
    ("stripped_oak_wood", 5, 5),
    ("stripped_spruce_wood", 5, 5),
    ("stripped_birch_wood", 5, 5),
    ("stripped_jungle_wood", 5, 5),
    ("stripped_acacia_wood", 5, 5),
    ("stripped_cherry_wood", 5, 5),
    ("stripped_dark_oak_wood", 5, 5),
    ("stripped_pale_oak_wood", 5, 5),
    ("stripped_mangrove_wood", 5, 5),
    // Wood (5, 5)
    ("oak_wood", 5, 5),
    ("spruce_wood", 5, 5),
    ("birch_wood", 5, 5),
    ("jungle_wood", 5, 5),
    ("acacia_wood", 5, 5),
    ("cherry_wood", 5, 5),
    ("pale_oak_wood", 5, 5),
    ("dark_oak_wood", 5, 5),
    ("mangrove_wood", 5, 5),
    ("mangrove_roots", 5, 20),
    // Leaves (30, 60)
    ("oak_leaves", 30, 60),
    ("spruce_leaves", 30, 60),
    ("birch_leaves", 30, 60),
    ("jungle_leaves", 30, 60),
    ("acacia_leaves", 30, 60),
    ("cherry_leaves", 30, 60),
    ("dark_oak_leaves", 30, 60),
    ("pale_oak_leaves", 30, 60),
    ("mangrove_leaves", 30, 60),
    ("bookshelf", 30, 20),
    ("tnt", 15, 100),
    // Plants and flowers (60, 100)
    ("short_grass", 60, 100),
    ("fern", 60, 100),
    ("dead_bush", 60, 100),
    ("short_dry_grass", 60, 100),
    ("tall_dry_grass", 60, 100),
    ("sunflower", 60, 100),
    ("lilac", 60, 100),
    ("rose_bush", 60, 100),
    ("peony", 60, 100),
    ("tall_grass", 60, 100),
    ("large_fern", 60, 100),
    ("dandelion", 60, 100),
    ("poppy", 60, 100),
    ("open_eyeblossom", 60, 100),
    ("closed_eyeblossom", 60, 100),
    ("blue_orchid", 60, 100),
    ("allium", 60, 100),
    ("azure_bluet", 60, 100),
    ("red_tulip", 60, 100),
    ("orange_tulip", 60, 100),
    ("white_tulip", 60, 100),
    ("pink_tulip", 60, 100),
    ("oxeye_daisy", 60, 100),
    ("cornflower", 60, 100),
    ("lily_of_the_valley", 60, 100),
    ("torchflower", 60, 100),
    ("pitcher_plant", 60, 100),
    ("wither_rose", 60, 100),
    ("pink_petals", 60, 100),
    ("wildflowers", 60, 100),
    ("leaf_litter", 60, 100),
    ("cactus_flower", 60, 100),
    // Wool (30, 60)
    ("white_wool", 30, 60),
    ("orange_wool", 30, 60),
    ("magenta_wool", 30, 60),
    ("light_blue_wool", 30, 60),
    ("yellow_wool", 30, 60),
    ("lime_wool", 30, 60),
    ("pink_wool", 30, 60),
    ("gray_wool", 30, 60),
    ("light_gray_wool", 30, 60),
    ("cyan_wool", 30, 60),
    ("purple_wool", 30, 60),
    ("blue_wool", 30, 60),
    ("brown_wool", 30, 60),
    ("green_wool", 30, 60),
    ("red_wool", 30, 60),
    ("black_wool", 30, 60),
    ("vine", 15, 100),
    ("coal_block", 5, 5),
    ("hay_block", 60, 20),
    ("target", 15, 20),
    // Carpets (60, 20)
    ("white_carpet", 60, 20),
    ("orange_carpet", 60, 20),
    ("magenta_carpet", 60, 20),
    ("light_blue_carpet", 60, 20),
    ("yellow_carpet", 60, 20),
    ("lime_carpet", 60, 20),
    ("pink_carpet", 60, 20),
    ("gray_carpet", 60, 20),
    ("light_gray_carpet", 60, 20),
    ("cyan_carpet", 60, 20),
    ("purple_carpet", 60, 20),
    ("blue_carpet", 60, 20),
    ("brown_carpet", 60, 20),
    ("green_carpet", 60, 20),
    ("red_carpet", 60, 20),
    ("black_carpet", 60, 20),
    ("pale_moss_block", 5, 100),
    ("pale_moss_carpet", 5, 100),
    ("pale_hanging_moss", 5, 100),
    ("dried_kelp_block", 30, 60),
    ("bamboo", 60, 60),
    ("scaffolding", 60, 60),
    ("lectern", 30, 20),
    ("composter", 5, 20),
    ("sweet_berry_bush", 60, 100),
    ("beehive", 5, 20),
    ("bee_nest", 30, 20),
    ("azalea_leaves", 30, 60),
    ("flowering_azalea_leaves", 30, 60),
    ("cave_vines", 15, 60),
    ("cave_vines_plant", 15, 60),
    ("spore_blossom", 60, 100),
    ("azalea", 30, 60),
    ("flowering_azalea", 30, 60),
    ("big_dripleaf", 60, 100),
    ("big_dripleaf_stem", 60, 100),
    ("small_dripleaf", 60, 100),
    ("hanging_roots", 30, 60),
    ("glow_lichen", 15, 100),
    ("firefly_bush", 60, 100),
    ("bush", 60, 100),
    // Shelves (30, 20)
    ("acacia_shelf", 30, 20),
    ("bamboo_shelf", 30, 20),
    ("birch_shelf", 30, 20),
    ("cherry_shelf", 30, 20),
    ("dark_oak_shelf", 30, 20),
    ("jungle_shelf", 30, 20),
    ("mangrove_shelf", 30, 20),
    ("oak_shelf", 30, 20),
    ("pale_oak_shelf", 30, 20),
    ("spruce_shelf", 30, 20),
];

/// Which dimension the fire burns in — selects the MC
/// `DimensionType.infiniburn()` tag used by `FireBlock.tick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FireDimension {
    /// `infiniburn_overworld`: netherrack, magma_block.
    Overworld,
    /// `infiniburn_nether`: same as overworld.
    Nether,
    /// `infiniburn_end`: overworld set + bedrock.
    End,
}

/// Environment/level settings for one fire simulation (fields mirror the MC
/// level state consulted by `FireBlock.tick`).
#[derive(Clone, Debug)]
pub struct FireConfig {
    /// MC `Level.getDifficulty().getId()` (0-3), used in the spread odds
    /// formula `(odds + 40 + difficulty * 7) / (age + 30)`.
    pub difficulty: u8,
    /// MC `Level.isRaining()`.
    pub is_raining: bool,
    /// MC `EnvironmentAttributes.INCREASED_FIRE_BURNOUT` (default false).
    pub increased_fire_burnout: bool,
    /// MC `ServerLevel.canSpreadFireAround` (gamerule
    /// `FIRE_SPREAD_RADIUS_AROUND_PLAYER` player-distance gate).
    /// metavox-core has no player list; default: true.
    pub can_spread_fire_around: bool,
    /// Selects the infiniburn tag set (MC `DimensionType.infiniburn()`).
    pub dimension: FireDimension,
}

impl Default for FireConfig {
    fn default() -> Self {
        Self {
            difficulty: 2, // MC Difficulty.NORMAL
            is_raining: false,
            increased_fire_burnout: false,
            can_spread_fire_around: true,
            dimension: FireDimension::Overworld,
        }
    }
}

impl FireConfig {
    /// Hook for MC rain extinguishing: `Level.isRaining && isNearRain(pos)`.
    /// The probabilistic part (MC `nextFloat() < 0.2 + age * 0.03`) is
    /// applied by [`fire_tick`]. metavox has no biomes/heightmap, so rain is
    /// uniform; an app can gate per-position exposure through this flag.
    pub fn is_extinguished_by_rain(&self, _pos: BlockPos) -> bool {
        self.is_raining
    }

    /// MC `DimensionType.infiniburn()` tag membership for the block below a
    /// fire. Fire on an infiniburn block never burns out and skips the
    /// support/rain checks.
    pub fn is_infiniburn(&self, state: BlockState) -> bool {
        matches!(state.block_id.0, NETHERRACK | MAGMA_BLOCK)
            || (self.dimension == FireDimension::End && state.block_id.0 == BEDROCK)
    }
}

/// Resolved per-block flammability tables (MC `FireBlock.igniteOdds` /
/// `burnOdds` maps), indexed by `BlockId`.
pub struct FlammabilityTables {
    /// MC `FireBlock.igniteOdds` (catchFire chance).
    pub ignite_odds: Vec<u32>,
    /// MC `FireBlock.burnOdds`.
    pub burn_odds: Vec<u32>,
}

impl FlammabilityTables {
    /// Resolve [`FLAMMABLE_BLOCKS`] against the registry; blocks that are not
    /// registered in metavox are skipped (they can never appear in a world).
    pub fn resolve(registry: &BlockRegistry) -> Self {
        let n = registry.block_count();
        let mut ignite_odds = vec![0u32; n];
        let mut burn_odds = vec![0u32; n];
        for &(name, ignite, burn) in FLAMMABLE_BLOCKS {
            if let Some(id) = registry.by_name(name) {
                ignite_odds[id.0 as usize] = ignite;
                burn_odds[id.0 as usize] = burn;
            }
        }
        Self { ignite_odds, burn_odds }
    }

    fn ignite(&self, id: BlockId) -> u32 {
        self.ignite_odds.get(id.0 as usize).copied().unwrap_or(0)
    }

    fn burn(&self, id: BlockId) -> u32 {
        self.burn_odds.get(id.0 as usize).copied().unwrap_or(0)
    }
}

/// MC `BlockBehaviour.Properties.ignitedByLava()` — the per-block property
/// that `BlockStateBase.ignitedByLava()` reads in `LavaFluid.isFlammable`.
///
/// This is a *different* table from [`FLAMMABLE_BLOCKS`] (`FireBlock.bootStrap`
/// `setFlammable`): only 121 blocks set `ignitedByLava()` in `Blocks.java`
/// (wood family, wool, short_grass, TNT, bookshelves, etc.), and the two
/// tables overlap only partially (e.g. oak_log is flammable but NOT
/// ignited-by-lava; TNT is both).
pub const IGNITED_BY_LAVA_BLOCKS: &[&str] = &[
    "acacia_fence", "acacia_planks", "acacia_shelf", "acacia_slab",
    "acacia_wood", "bamboo", "bamboo_fence", "bamboo_mosaic",
    "bamboo_mosaic_slab", "bamboo_planks", "bamboo_sapling", "bamboo_shelf",
    "bamboo_slab", "barrel", "beehive", "bee_nest", "birch_fence",
    "birch_planks", "birch_shelf", "birch_slab", "birch_wood", "black_bed",
    "black_wool", "blue_bed", "blue_wool", "bookshelf", "brown_bed",
    "brown_mushroom_block", "brown_wool", "bush",
    "cactus_flower", "cartography_table", "cherry_fence", "cherry_planks",
    "cherry_shelf", "cherry_slab", "cherry_wood", "chiseled_bookshelf",
    "composter", "crafting_table", "crimson_shelf", "cyan_bed", "cyan_wool",
    "dark_oak_fence", "dark_oak_planks", "dark_oak_shelf", "dark_oak_slab",
    "dark_oak_wood", "daylight_detector", "dead_bush", "fern", "firefly_bush",
    "fletching_table", "glow_lichen", "gray_bed", "gray_wool", "green_bed",
    "green_wool",
    "hanging_roots", "jukebox", "jungle_fence", "jungle_planks",
    "jungle_shelf", "jungle_slab", "jungle_wood", "large_fern", "lectern",
    "light_blue_bed", "light_blue_wool", "light_gray_bed", "light_gray_wool",
    "lilac", "lime_bed", "lime_wool", "loom",
    "magenta_bed", "magenta_wool", "mangrove_fence", "mangrove_planks",
    "mangrove_roots", "mangrove_shelf", "mangrove_slab", "mangrove_wood",
    "mushroom_stem",
    "note_block", "oak_fence", "oak_planks", "oak_shelf", "oak_slab",
    "oak_wood", "orange_bed", "orange_wool", "pale_hanging_moss",
    "pale_moss_carpet",
    "pale_oak_fence", "pale_oak_planks", "pale_oak_shelf", "pale_oak_slab",
    "pale_oak_wood", "peony", "pink_bed", "pink_wool", "pitcher_plant",
    "purple_bed", "purple_wool",
    "red_bed", "red_mushroom_block", "red_wool", "resin_clump", "rose_bush",
    "short_dry_grass", "short_grass", "smithing_table", "spruce_fence",
    "spruce_planks", "spruce_shelf", "spruce_slab", "spruce_wood",
    "stripped_acacia_wood", "stripped_birch_wood", "stripped_cherry_wood",
    "stripped_dark_oak_wood", "stripped_jungle_wood", "stripped_oak_wood",
    "stripped_pale_oak_wood", "stripped_spruce_wood", "sunflower",
    "tall_dry_grass", "tall_grass", "tnt", "trapped_chest", "vine",
    "warped_shelf", "white_bed", "white_wool", "yellow_bed", "yellow_wool",
];

/// Resolved `ignitedByLava` table indexed by `BlockId` (MC
/// `BlockStateBase.ignitedByLava`). Blocks that are not registered in metavox
/// are skipped (they can never appear in a world).
pub struct IgnitedByLavaTable {
    ignited: Vec<bool>,
}

impl IgnitedByLavaTable {
    /// Resolve [`IGNITED_BY_LAVA_BLOCKS`] against the registry.
    pub fn resolve(registry: &BlockRegistry) -> Self {
        let n = registry.block_count();
        let mut ignited = vec![false; n];
        for name in IGNITED_BY_LAVA_BLOCKS {
            if let Some(id) = registry.by_name(name) {
                ignited[id.0 as usize] = true;
            }
        }
        Self { ignited }
    }

    /// MC `BlockStateBase.ignitedByLava()`.
    pub fn ignited_by_lava(&self, state: BlockState) -> bool {
        self.ignited.get(state.block_id.0 as usize).copied().unwrap_or(false)
    }
}

/// MC `BlockStateProperties.WATERLOGGED` gate in
/// `FireBlock.getBurnOdds` / `getIgniteOdds`: waterlogged states have odds 0.
/// Boolean domain 0 = true in metavox's state encoding.
fn is_waterlogged(registry: &BlockRegistry, state: BlockState) -> bool {
    let def = registry.state_definition(state.block_id);
    matches!(def.get_by_name(state.state_data, "waterlogged"), Some(0))
}

/// MC `FireBlock.getIgniteOdds(BlockState)`.
pub fn ignite_odds_of(
    registry: &BlockRegistry,
    tables: &FlammabilityTables,
    state: BlockState,
) -> u32 {
    if is_waterlogged(registry, state) {
        0
    } else {
        tables.ignite(state.block_id)
    }
}

/// MC `FireBlock.getBurnOdds(BlockState)`.
pub fn burn_odds_of(
    registry: &BlockRegistry,
    tables: &FlammabilityTables,
    state: BlockState,
) -> u32 {
    if is_waterlogged(registry, state) {
        0
    } else {
        tables.burn(state.block_id)
    }
}

/// MC `FireBlock.canBurn`: `getIgniteOdds(state) > 0`.
pub fn can_burn(registry: &BlockRegistry, tables: &FlammabilityTables, state: BlockState) -> bool {
    ignite_odds_of(registry, tables, state) > 0
}

/// MC `SoulFireBlock.canSurviveOnBlock`: block is in the
/// `soul_fire_base_blocks` tag (soul sand, soul soil).
pub fn is_soul_fire_base(state: BlockState) -> bool {
    matches!(state.block_id.0, SOUL_SAND | SOUL_SOIL)
}

/// Read the `age` property of a fire block state (0 if not fire).
pub fn fire_age(registry: &BlockRegistry, state: BlockState) -> u8 {
    if state.block_id.0 != FIRE {
        return 0;
    }
    let def = registry.state_definition(state.block_id);
    def.get_by_name(state.state_data, "age").unwrap_or(0)
}

/// Build the fire block state for a given age, keeping all other properties
/// of `base` (MC `blockstate.setValue(FireBlock.AGE, age)`).
fn fire_state_with_age(registry: &BlockRegistry, base: BlockState, age: u8) -> BlockState {
    let def = registry.state_definition(BlockId(FIRE));
    let sd = def
        .set_by_name(base.state_data, "age", age.min(MAX_AGE))
        .unwrap_or(base.state_data);
    BlockState::new(BlockId(FIRE), sd)
}

/// Build a fresh default fire state with the given age and all connection
/// booleans false (MC `FireBlock.registerDefaultState` + AGE).
#[cfg(test)]
fn fire_default_with_age(registry: &BlockRegistry, age: u8) -> BlockState {
    fire_state_with_age(registry, registry.default_state(BlockId(FIRE)), age)
}

// --- LCG rand helpers (MC's LCG, matches BlockContext::next_rand) ---

pub(crate) fn lcg_next(rand: &mut u32) -> u32 {
    *rand = rand.wrapping_mul(3).wrapping_add(1013904223);
    *rand
}

pub(crate) fn rand_int(rand: &mut u32, bound: u32) -> u32 {
    if bound == 0 {
        return 0;
    }
    (lcg_next(rand) >> 2) % bound
}

fn rand_float(rand: &mut u32) -> f32 {
    lcg_next(rand) as f32 / u32::MAX as f32
}

// --- World view with pending changes (keeps fire_tick pure) ---

/// Read-only world view layered over pending fire mutations, so later MC
/// logic observes the effects of earlier setBlock/removeBlock calls within
/// the same tick (MC reads the live level).
struct FireWorld<'w> {
    world: &'w dyn BlockWorld,
    changes: HashMap<BlockPos, BlockState>,
}

impl<'w> FireWorld<'w> {
    fn new(world: &'w dyn BlockWorld) -> Self {
        Self { world, changes: HashMap::new() }
    }

    fn get_block(&self, pos: BlockPos) -> BlockState {
        self.changes.get(&pos).copied().unwrap_or_else(|| self.world.get_block(pos))
    }

    fn is_face_solid(&self, pos: BlockPos, dir: Direction) -> bool {
        if self.changes.contains_key(&pos) {
            !self.get_block(pos).is_air()
        } else {
            self.world.is_face_solid(pos, dir)
        }
    }
}

fn offset(pos: BlockPos, dir: Direction) -> BlockPos {
    let n = dir.normal();
    [pos[0] + n.x, pos[1] + n.y, pos[2] + n.z]
}

/// MC `FireBlock.isValidFireLocation`: any of the six neighbors can burn.
fn is_valid_fire_location(
    world: &FireWorld,
    registry: &BlockRegistry,
    tables: &FlammabilityTables,
    pos: BlockPos,
) -> bool {
    Direction::ALL
        .iter()
        .any(|&dir| can_burn(registry, tables, world.get_block(offset(pos, dir))))
}

/// MC `FireBlock.canSurvive`: the block below has a sturdy top face, or a
/// burnable neighbor exists.
fn fire_can_survive(
    world: &FireWorld,
    registry: &BlockRegistry,
    tables: &FlammabilityTables,
    pos: BlockPos,
) -> bool {
    let below = [pos[0], pos[1] - 1, pos[2]];
    world.is_face_solid(below, Direction::Up)
        || is_valid_fire_location(world, registry, tables, pos)
}

/// MC `FireBlock.getIgniteOdds(LevelReader, BlockPos)`: only air cells can
/// catch fire; the odds are the max over the ignite odds of all six
/// neighbors.
fn get_ignite_odds_at(
    world: &FireWorld,
    registry: &BlockRegistry,
    tables: &FlammabilityTables,
    pos: BlockPos,
) -> u32 {
    if !world.get_block(pos).is_air() {
        return 0; // MC isEmptyBlock
    }
    let mut odds = 0;
    for &dir in &Direction::ALL {
        odds = odds.max(ignite_odds_of(registry, tables, world.get_block(offset(pos, dir))));
    }
    odds
}

/// MC `BaseFireBlock.getState` + `FireBlock.getStateForPlacement` +
/// `FireBlock.getStateWithAge`: soul fire above a soul base, otherwise fire
/// with connection booleans (burnable neighbors) when the support below is
/// neither burnable nor a sturdy face.
fn fire_state_for_placement(
    world: &FireWorld,
    registry: &BlockRegistry,
    tables: &FlammabilityTables,
    pos: BlockPos,
    age: u8,
) -> BlockState {
    let below = [pos[0], pos[1] - 1, pos[2]];
    let below_state = world.get_block(below);
    if is_soul_fire_base(below_state) {
        // MC: soul fire default state (no age property).
        return BlockState::new(BlockId(SOUL_FIRE), 0);
    }

    let def = registry.state_definition(BlockId(FIRE));
    let mut state = registry.default_state(BlockId(FIRE));
    if !can_burn(registry, tables, below_state)
        && !world.is_face_solid(below, Direction::Up)
    {
        // MC PROPERTY_BY_DIRECTION: all directions except DOWN.
        for &dir in &Direction::ALL {
            if dir == Direction::Down {
                continue;
            }
            if can_burn(registry, tables, world.get_block(offset(pos, dir))) {
                let name = match dir {
                    Direction::North => "north",
                    Direction::East => "east",
                    Direction::South => "south",
                    Direction::West => "west",
                    Direction::Up => "up",
                    Direction::Down => unreachable!(),
                };
                // Boolean domain 0 = true.
                state = state.set(def, name, 0).unwrap_or(state);
            }
        }
    }
    fire_state_with_age(registry, state, age)
}

/// MC `BaseFireBlock.getState(level, pos)`: soul fire above a
/// `soul_fire_base_blocks` block, otherwise `FireBlock.getStateForPlacement`
/// with age 0. Wraps `world` in a [`FireWorld`] so pending changes from
/// earlier calls in the same tick are observed (MC reads the live level).
pub fn base_fire_state(
    world: &dyn BlockWorld,
    registry: &BlockRegistry,
    tables: &FlammabilityTables,
    pos: BlockPos,
) -> BlockState {
    let view = FireWorld::new(world);
    fire_state_for_placement(&view, registry, tables, pos, 0)
}

/// One world mutation produced by a fire tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FireOp {
    /// MC `level.setBlock(pos, state, flags)`.
    Set { pos: BlockPos, state: BlockState },
    /// MC `level.removeBlock(pos, false)` (sets air).
    Remove { pos: BlockPos },
}

/// Result of one pure [`fire_tick`] — everything MC's `FireBlock.tick`
/// decided for this tick.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FireTickResult {
    /// Age of the fire at `pos` after this tick (valid unless `extinguished`).
    pub new_age: u8,
    /// The fire at `pos` was removed this tick (MC `removeBlock`).
    pub extinguished: bool,
    /// Air positions that caught fire (MC ignite loop only).
    pub ignite_positions: Vec<BlockPos>,
    /// TNT blocks primed by burn-out (MC `TntBlock.prime` — the app spawns
    /// the primed TNT entity).
    pub primed_tnt: Vec<BlockPos>,
    /// All world mutations in MC execution order; apply them verbatim.
    pub ops: Vec<FireOp>,
    /// MC `getFireTickDelay`: delay for the rescheduled fire tick.
    pub next_delay: u32,
}

/// MC `FireBlock.checkBurnOut`.
#[allow(clippy::too_many_arguments)]
fn check_burn_out(
    world: &mut FireWorld,
    registry: &BlockRegistry,
    tables: &FlammabilityTables,
    cfg: &FireConfig,
    rand: &mut u32,
    pos: BlockPos,
    bound: u32,
    age: u8,
    result: &mut FireTickResult,
) {
    let k = burn_odds_of(registry, tables, world.get_block(pos));
    if rand_int(rand, bound) < k {
        let state = world.get_block(pos); // MC re-reads the state here
        if rand_int(rand, age as u32 + 10) < 5 && !cfg.is_extinguished_by_rain(pos) {
            let l = (age + (rand_int(rand, 5) / 4) as u8).min(MAX_AGE);
            let fire = fire_state_for_placement(world, registry, tables, pos, l);
            world.changes.insert(pos, fire);
            result.ops.push(FireOp::Set { pos, state: fire });
        } else {
            world.changes.insert(pos, BlockState::AIR);
            result.ops.push(FireOp::Remove { pos });
        }
        if state.block_id.0 == TNT {
            // MC TntBlock.prime(level, blockpos): spawns a PrimedTnt entity
            // (app-level); the TNT block itself was already replaced above.
            result.primed_tnt.push(pos);
        }
    }
}

/// One MC `FireBlock.tick` as a pure computation: reads `world`, consumes
/// `rand` exactly like MC, and returns all world mutations in `ops` without
/// touching the world. `pos` must currently hold a fire block.
pub fn fire_tick(
    pos: BlockPos,
    world: &dyn BlockWorld,
    registry: &BlockRegistry,
    tables: &FlammabilityTables,
    cfg: &FireConfig,
    rand: &mut u32,
) -> FireTickResult {
    let mut world = FireWorld::new(world);
    let mut result = FireTickResult::default();
    let state = world.get_block(pos);
    let i = fire_age(registry, state);
    result.new_age = i;

    // MC: serverlevel.scheduleTick(blockpos, this, getFireTickDelay(level.random))
    result.next_delay = FIRE_TICK_BASE_DELAY + rand_int(rand, FIRE_TICK_DELAY_RANDOM);

    // MC: if (!serverlevel.canSpreadFireAround(blockpos)) — everything below
    // is skipped, but the reschedule above already happened.
    if !cfg.can_spread_fire_around {
        return result;
    }

    // MC: if (!blockstate.canSurvive(serverlevel, blockpos)) removeBlock
    // (no return — MC continues with the stale state).
    if !fire_can_survive(&world, registry, tables, pos) {
        world.changes.insert(pos, BlockState::AIR);
        result.ops.push(FireOp::Remove { pos });
        result.extinguished = true;
    }

    let below = [pos[0], pos[1] - 1, pos[2]];
    let below_state = world.get_block(below);
    let flag = cfg.is_infiniburn(below_state);

    // MC rain extinguish:
    // !flag && isRaining && isNearRain(pos) && nextFloat() < 0.2 + age*0.03
    if !flag
        && cfg.is_raining
        && cfg.is_extinguished_by_rain(pos)
        && rand_float(rand) < 0.2 + i as f32 * 0.03
    {
        world.changes.insert(pos, BlockState::AIR);
        result.ops.push(FireOp::Remove { pos });
        result.extinguished = true;
        return result;
    }

    // MC: int j = Math.min(15, i + randomsource.nextInt(3) / 2)
    let j = (i + (rand_int(rand, 3) / 2) as u8).min(MAX_AGE);
    result.new_age = j;
    if i != j {
        // MC setBlock(pos, blockstate.setValue(AGE, j), 260): keeps the
        // tick-state's connection booleans.
        let aged = fire_state_with_age(registry, state, j);
        world.changes.insert(pos, aged);
        result.ops.push(FireOp::Set { pos, state: aged });
    }

    if !flag {
        if !is_valid_fire_location(&world, registry, tables, pos) {
            // Fire on an unburnable spot survives briefly on a sturdy face
            // (MC: while age <= 3).
            if !world.is_face_solid(below, Direction::Up) || i > 3 {
                world.changes.insert(pos, BlockState::AIR);
                result.ops.push(FireOp::Remove { pos });
                result.extinguished = true;
            }
            return result;
        }

        // MC burn-out: age 15, 1-in-4, non-burnable support.
        if i == 15 && rand_int(rand, 4) == 0 && !can_burn(registry, tables, world.get_block(below))
        {
            world.changes.insert(pos, BlockState::AIR);
            result.ops.push(FireOp::Remove { pos });
            result.extinguished = true;
            return result;
        }
    }

    // MC INCREASED_FIRE_BURNOUT environment attribute.
    let k: i32 = if cfg.increased_fire_burnout { -50 } else { 0 };

    // MC checkBurnOut order: east, west, below, above, north, south
    // (bounds 300, 300, 250, 250, 300, 300).
    check_burn_out(&mut world, registry, tables, cfg, rand, offset(pos, Direction::East), (300 + k) as u32, i, &mut result);
    check_burn_out(&mut world, registry, tables, cfg, rand, offset(pos, Direction::West), (300 + k) as u32, i, &mut result);
    check_burn_out(&mut world, registry, tables, cfg, rand, below, (250 + k) as u32, i, &mut result);
    check_burn_out(&mut world, registry, tables, cfg, rand, offset(pos, Direction::Up), (250 + k) as u32, i, &mut result);
    check_burn_out(&mut world, registry, tables, cfg, rand, offset(pos, Direction::North), (300 + k) as u32, i, &mut result);
    check_burn_out(&mut world, registry, tables, cfg, rand, offset(pos, Direction::South), (300 + k) as u32, i, &mut result);

    // MC neighbor-ignition loop. Loop order matters for rand parity:
    // dx -1..=1, dz -1..=1, dy -1..=4, skipping (0,0,0).
    for dx in -1i32..=1 {
        for dz in -1i32..=1 {
            for dy in -1i32..=4 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                let mut k1: u32 = 100;
                if dy > 1 {
                    k1 += ((dy - 1) * 100) as u32;
                }
                let tpos = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
                let l1 = get_ignite_odds_at(&world, registry, tables, tpos);
                if l1 > 0 {
                    let mut i2 =
                        (l1 + 40 + cfg.difficulty as u32 * 7) / (i as u32 + 30);
                    if cfg.increased_fire_burnout {
                        i2 /= 2;
                    }
                    if i2 > 0
                        && rand_int(rand, k1) <= i2
                        && !(cfg.is_raining && cfg.is_extinguished_by_rain(tpos))
                    {
                        let j2 = (i + (rand_int(rand, 5) / 4) as u8).min(MAX_AGE);
                        let fire =
                            fire_state_for_placement(&world, registry, tables, tpos, j2);
                        world.changes.insert(tpos, fire);
                        result.ops.push(FireOp::Set { pos: tpos, state: fire });
                        result.ignite_positions.push(tpos);
                    }
                }
            }
        }
    }

    result
}

/// The fire simulation context. Borrows the world and its scheduler
/// (mirrors [`crate::fluid::FluidSim`]).
pub struct FireSim<'a> {
    pub world: &'a mut dyn BlockWorld,
    pub registry: &'a BlockRegistry,
    pub scheduler: &'a mut TickScheduler,
    pub current_tick: u64,
    pub config: FireConfig,
    /// MC `level.random` for fire ticks (LCG — matches `BlockContext`).
    pub rand_state: u32,
    /// TNT positions primed by fire since the last drain
    /// (MC `TntBlock.prime`; the app spawns primed TNT entities).
    pub primed_tnt: Vec<BlockPos>,
    tables: FlammabilityTables,
}

impl<'a> FireSim<'a> {
    pub fn new(
        world: &'a mut dyn BlockWorld,
        registry: &'a BlockRegistry,
        scheduler: &'a mut TickScheduler,
        current_tick: u64,
    ) -> Self {
        let tables = FlammabilityTables::resolve(registry);
        Self {
            world,
            registry,
            scheduler,
            current_tick,
            config: FireConfig::default(),
            rand_state: 0x9E37_79B9,
            primed_tnt: Vec::new(),
            tables,
        }
    }

    /// MC `FireBlock.getFireTickDelay`: `30 + randInt(10)` — delay ∈ [30, 40).
    pub fn fire_tick_delay(&mut self) -> u32 {
        FIRE_TICK_BASE_DELAY + self.rand_int(FIRE_TICK_DELAY_RANDOM)
    }

    fn next_rand(&mut self) -> u32 {
        self.rand_state = self.rand_state.wrapping_mul(3).wrapping_add(1013904223);
        self.rand_state
    }

    fn rand_int(&mut self, bound: u32) -> u32 {
        if bound == 0 {
            return 0;
        }
        (self.next_rand() >> 2) % bound
    }

    /// The resolved flammability tables (MC `igniteOdds` / `burnOdds`).
    pub fn tables(&self) -> &FlammabilityTables {
        &self.tables
    }

    /// MC `FireBlock.canBurn`.
    pub fn can_burn(&self, state: BlockState) -> bool {
        can_burn(self.registry, &self.tables, state)
    }

    /// MC `FireBlock.getIgniteOdds(BlockState)`.
    pub fn ignite_odds(&self, state: BlockState) -> u32 {
        ignite_odds_of(self.registry, &self.tables, state)
    }

    /// MC `FireBlock.getBurnOdds(BlockState)`.
    pub fn burn_odds(&self, state: BlockState) -> u32 {
        burn_odds_of(self.registry, &self.tables, state)
    }

    /// Read the age of the fire at `pos` (0 if there is no fire).
    pub fn fire_age_at(&self, pos: BlockPos) -> u8 {
        fire_age(self.registry, self.world.get_block(pos))
    }

    /// MC `FireBlock.canSurvive`.
    pub fn fire_can_survive(&self, pos: BlockPos) -> bool {
        let below = [pos[0], pos[1] - 1, pos[2]];
        self.world.is_face_solid(below, Direction::Up) || self.is_valid_fire_location(pos)
    }

    /// MC `FireBlock.isValidFireLocation`.
    pub fn is_valid_fire_location(&self, pos: BlockPos) -> bool {
        Direction::ALL.iter().any(|&dir| {
            let n = dir.normal();
            let npos = [pos[0] + n.x, pos[1] + n.y, pos[2] + n.z];
            self.can_burn(self.world.get_block(npos))
        })
    }

    /// Hook for MC rain extinguishing (see [`FireConfig::is_extinguished_by_rain`]).
    pub fn is_extinguished_by_rain(&self, pos: BlockPos) -> bool {
        self.config.is_extinguished_by_rain(pos)
    }

    // --- Fire (MC FireBlock) ---

    /// Run one scheduled fire tick at `pos` (MC `FireBlock.tick`). Applies
    /// all resulting world mutations and reschedules the next tick.
    pub fn tick(&mut self, pos: BlockPos) {
        // MC LevelTicks only fires when the block still matches the tick.
        if self.world.get_block(pos).block_id.0 != FIRE {
            return;
        }
        let cfg = self.config.clone();
        let mut rand = self.rand_state;
        let result = fire_tick(pos, self.world, self.registry, &self.tables, &cfg, &mut rand);
        self.rand_state = rand;

        // MC schedules the next tick first (same rand stream — consumed by
        // fire_tick as next_delay).
        self.scheduler.schedule(
            pos,
            BlockId(FIRE),
            result.next_delay,
            TickPriority::Normal,
            self.current_tick,
        );

        for op in &result.ops {
            match op {
                FireOp::Set { pos, state } => self.world.set_block(*pos, *state),
                FireOp::Remove { pos } => self.world.set_block(*pos, BlockState::AIR),
            }
        }
        self.primed_tnt.extend(result.primed_tnt.iter().copied());
    }

    /// MC `BaseFireBlock.getState`: soul fire above a soul base block,
    /// otherwise fire with connection states (`FireBlock.getStateForPlacement`).
    pub fn fire_state_for_placement(&self, pos: BlockPos) -> BlockState {
        let view = FireWorld::new(self.world);
        fire_state_for_placement(&view, self.registry, &self.tables, pos, 0)
    }

    /// Place fire at `pos` (flint & steel / fire charge / lightning path):
    /// MC `BaseFireBlock.getState` + `onPlace` + `FireBlock.onPlace`.
    /// Fire that cannot survive breaks immediately; nether-portal formation
    /// in `BaseFireBlock.onPlace` is not modeled (no portal blocks).
    pub fn place_fire(&mut self, pos: BlockPos) {
        let state = self.fire_state_for_placement(pos);
        self.world.set_block(pos, state);
        let survives = match state.block_id.0 {
            FIRE => self.fire_can_survive(pos),
            SOUL_FIRE => self.soul_fire_can_survive(pos),
            _ => true,
        };
        if !survives {
            // MC BaseFireBlock.onPlace: removeBlock(pos, false).
            self.world.set_block(pos, BlockState::AIR);
            return;
        }
        if state.block_id.0 == FIRE {
            // MC FireBlock.onPlace: scheduleTick(pos, this, getFireTickDelay).
            let delay = self.fire_tick_delay();
            self.scheduler.schedule(
                pos,
                BlockId(FIRE),
                delay,
                TickPriority::Normal,
                self.current_tick,
            );
        }
    }

    // --- Soul fire (MC SoulFireBlock) ---

    /// MC `SoulFireBlock.canSurvive`: the block below is in
    /// `soul_fire_base_blocks` (soul sand / soul soil).
    pub fn soul_fire_can_survive(&self, pos: BlockPos) -> bool {
        is_soul_fire_base(self.world.get_block([pos[0], pos[1] - 1, pos[2]]))
    }

    /// Soul fire validation (MC `SoulFireBlock.updateShape` → AIR when the
    /// support is gone). Soul fire NEVER schedules ticks and NEVER spreads:
    /// MC `SoulFireBlock` has no `tick` override, so this is only invoked
    /// from neighbor-change plumbing.
    pub fn tick_soul_fire(&mut self, pos: BlockPos) {
        if self.world.get_block(pos).block_id.0 != SOUL_FIRE {
            return;
        }
        if !self.soul_fire_can_survive(pos) {
            self.world.set_block(pos, BlockState::AIR);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct TestWorld {
        blocks: HashMap<BlockPos, BlockState>,
    }

    impl BlockWorld for TestWorld {
        fn get_block(&self, pos: BlockPos) -> BlockState {
            self.blocks.get(&pos).copied().unwrap_or(BlockState::AIR)
        }
        fn set_block(&mut self, pos: BlockPos, state: BlockState) {
            self.blocks.insert(pos, state);
        }
    }

    fn env() -> BlockRegistry {
        BlockRegistry::new()
    }

    fn block(id: u16) -> BlockState {
        BlockState::new(BlockId(id), 0)
    }

    fn fire_with_age(reg: &BlockRegistry, age: u8) -> BlockState {
        fire_default_with_age(reg, age)
    }

    /// Event-driven simulation: process the scheduler until `duration` game
    /// ticks have passed (matching MC's scheduled-tick model).
    fn drive(sim: &mut FireSim, duration: u64) {
        let end = sim.current_tick + duration;
        loop {
            let t = sim.current_tick;
            if t >= end {
                break;
            }
            let due = sim.scheduler.collect_due(t, 65536);
            for st in due {
                match st.block.0 {
                    FIRE => sim.tick(st.pos),
                    SOUL_FIRE => sim.tick_soul_fire(st.pos),
                    _ => {}
                }
            }
            sim.current_tick = t + 1;
        }
    }

    fn count_fires(world: &TestWorld) -> usize {
        world
            .blocks
            .values()
            .filter(|s| matches!(s.block_id.0, FIRE | SOUL_FIRE))
            .count()
    }

    // --- Tables ---

    #[test]
    fn flammable_table_transcribed_from_mc() {
        // Exact entry count of FireBlock.bootStrap (206 setFlammable calls).
        assert_eq!(FLAMMABLE_BLOCKS.len(), 206);
        // Spot-checks vs FireBlock.java values.
        for &(name, ignite, burn) in &[
            ("oak_planks", 5u32, 20u32),
            ("oak_slab", 5, 20),
            ("oak_fence_gate", 5, 20),
            ("oak_fence", 5, 20),
            ("oak_stairs", 5, 20),
            ("oak_log", 5, 5),
            ("stripped_oak_log", 5, 5),
            ("oak_wood", 5, 5),
            ("mangrove_roots", 5, 20),
            ("oak_leaves", 30, 60),
            ("bookshelf", 30, 20),
            ("tnt", 15, 100),
            ("short_grass", 60, 100),
            ("fern", 60, 100),
            ("tall_grass", 60, 100),
            ("dandelion", 60, 100),
            ("white_wool", 30, 60),
            ("vine", 15, 100),
            ("coal_block", 5, 5),
            ("hay_block", 60, 20),
            ("target", 15, 20),
            ("white_carpet", 60, 20),
            ("dried_kelp_block", 30, 60),
            ("bamboo", 60, 60),
            ("scaffolding", 60, 60),
            ("lectern", 30, 20),
            ("composter", 5, 20),
            ("sweet_berry_bush", 60, 100),
            ("beehive", 5, 20),
            ("bee_nest", 30, 20),
            ("cave_vines", 15, 60),
            ("glow_lichen", 15, 100),
            ("oak_shelf", 30, 20),
        ] {
            let entry = FLAMMABLE_BLOCKS
                .iter()
                .find(|&&(n, _, _)| n == name)
                .unwrap_or_else(|| panic!("{name} missing from table"));
            assert_eq!(entry.1, ignite, "{name} ignite odds");
            assert_eq!(entry.2, burn, "{name} burn odds");
        }
    }

    #[test]
    fn resolved_tables_match_registered_blocks() {
        let reg = env();
        let tables = FlammabilityTables::resolve(&reg);
        assert_eq!(tables.ignite_odds.len(), reg.block_count());
        // Registered flammable blocks resolve to the MC values.
        let at = |id: u16| (tables.ignite_odds[id as usize], tables.burn_odds[id as usize]);
        assert_eq!(at(TNT), (15, 100));
        assert_eq!(at(29), (5, 5)); // oak_log
        assert_eq!(at(32), (30, 60)); // oak_leaves
        assert_eq!(at(35), (60, 100)); // short_grass
        assert_eq!(at(36), (60, 100)); // fern
        assert_eq!(at(42), (60, 100)); // poppy
        assert_eq!(at(90), (5, 20)); // oak_stairs
        assert_eq!(at(91), (5, 20)); // oak_slab
        assert_eq!(at(92), (5, 20)); // oak_fence
        assert_eq!(at(135), (5, 20)); // oak_fence_gate
        // Unregistered table entries (e.g. oak_planks) are simply absent:
        // fire itself and soul fire are never flammable.
        assert_eq!(at(FIRE), (0, 0));
        assert_eq!(at(SOUL_FIRE), (0, 0));
    }

    #[test]
    fn waterlogged_blocks_cannot_burn() {
        let reg = env();
        let tables = FlammabilityTables::resolve(&reg);
        let slab = BlockId(91); // oak_slab has a waterlogged property
        let def = reg.state_definition(slab);
        // Default slab: waterlogged=false → flammable (5, 20).
        let dry = reg.default_state(slab);
        assert_eq!(ignite_odds_of(&reg, &tables, dry), 5);
        assert_eq!(burn_odds_of(&reg, &tables, dry), 20);
        // Waterlogged=true (domain 0) → odds 0 (MC getIgniteOdds gate).
        let wet = BlockState::new(slab, def.set_by_name(dry.state_data, "waterlogged", 0).unwrap());
        assert_eq!(ignite_odds_of(&reg, &tables, wet), 0);
        assert_eq!(burn_odds_of(&reg, &tables, wet), 0);
        assert!(!can_burn(&reg, &tables, wet));
    }

    // --- Tick delay / pure API ---

    #[test]
    fn fire_tick_delay_in_mc_range() {
        let reg = env();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        for _ in 0..200 {
            let d = sim.fire_tick_delay();
            assert!((30..40).contains(&d), "delay {d} outside 30 + randInt(10)");
        }
    }

    #[test]
    fn pure_fire_tick_does_not_mutate_world() {
        let reg = env();
        let tables = FlammabilityTables::resolve(&reg);
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], block(1)); // stone floor
        world.set_block([0, 1, 0], fire_with_age(&reg, 3));
        let before = world.blocks.clone();

        let cfg = FireConfig::default();
        let mut rand = 1234u32;
        let result = fire_tick([0, 1, 0], &world, &reg, &tables, &cfg, &mut rand);
        assert_eq!(world.blocks, before, "pure fire_tick must not write");
        assert!(result.next_delay >= 30 && result.next_delay < 40);
        assert!(!result.extinguished, "fire on sturdy stone survives");
    }

    #[test]
    fn fire_ages_up_to_max_on_infiniburn() {
        let reg = env();
        let tables = FlammabilityTables::resolve(&reg);
        let mut world = TestWorld::default();
        // Netherrack = infiniburn (overworld tag): fire never burns out and
        // skips the support checks, so only aging happens.
        world.set_block([0, 0, 0], block(NETHERRACK));
        world.set_block([0, 1, 0], fire_with_age(&reg, 0));

        let cfg = FireConfig::default();
        let mut rand = 777u32;
        let mut age = 0;
        for _ in 0..60 {
            let result = fire_tick([0, 1, 0], &world, &reg, &tables, &cfg, &mut rand);
            for op in &result.ops {
                match op {
                    FireOp::Set { pos, state } => world.set_block(*pos, *state),
                    FireOp::Remove { pos } => world.set_block(*pos, BlockState::AIR),
                }
            }
            assert!(!result.extinguished, "infiniburn fire never extinguishes");
            age = fire_age(&reg, world.get_block([0, 1, 0]));
            if age == MAX_AGE {
                break;
            }
        }
        assert_eq!(age, MAX_AGE, "age grows via min(15, age + randInt(3)/2)");
    }

    // --- Sim-level behavior ---

    fn setup_fire_on_stone(reg: &BlockRegistry) -> (TestWorld, TickScheduler) {
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], block(1)); // stone
        world.set_block([0, 1, 0], fire_with_age(reg, 0));
        (world, TickScheduler::new())
    }

    #[test]
    fn fire_on_non_flammable_support_extinguishes() {
        let reg = env();
        let (mut world, mut scheduler) = setup_fire_on_stone(&reg);
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        sim.place_fire([0, 1, 0]); // schedules the first tick
        drop(sim);
        // Fire with no burnable neighbor survives while age <= 3 (sturdy
        // stone below), then MC removes it.
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        drive(&mut sim, 1000);
        drop(sim);
        assert!(
            world.get_block([0, 1, 0]).is_air(),
            "fire on bare stone must extinguish once age > 3"
        );
    }

    #[test]
    fn fire_ignites_adjacent_flammable_block() {
        let reg = env();
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], block(1)); // stone under the fire
        world.set_block([1, 0, 0], block(1)); // stone under the grass
        world.set_block([0, 1, 0], fire_with_age(&reg, 0));
        world.set_block([1, 1, 0], block(35)); // short_grass: ignite 60, burn 100

        let mut scheduler = TickScheduler::new();
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        sim.place_fire([0, 1, 0]);
        drop(sim);
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        drive(&mut sim, 2000);
        drop(sim);

        // MC outcome: the grass cell catches fire (checkBurnOut replaces it)
        // or an air cell around it ignites (ignite loop). Either way fire
        // reached the flammable block's location/neighborhood.
        let grass_burned = world.get_block([1, 1, 0]).block_id.0 == FIRE
            || world.get_block([1, 1, 0]).is_air()
            || world.get_block([1, 2, 0]).block_id.0 == FIRE
            || world.get_block([2, 1, 0]).block_id.0 == FIRE
            || world.get_block([1, 1, 1]).block_id.0 == FIRE
            || world.get_block([1, 1, -1]).block_id.0 == FIRE;
        assert!(grass_burned, "fire must spread to the adjacent short_grass");
    }

    #[test]
    fn fire_burns_out_at_max_age() {
        let reg = env();
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], block(1)); // stone (non-burnable support)
        world.set_block([0, 1, 0], fire_with_age(&reg, 0));
        world.set_block([2, 1, 0], block(29)); // oak_log keeps the fire valid

        let mut scheduler = TickScheduler::new();
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        sim.place_fire([0, 1, 0]);
        drop(sim);
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        drive(&mut sim, 4000);
        drop(sim);

        // MC: at age 15, each tick has a 1-in-4 chance to burn out over a
        // non-burnable support; once the log is gone the fire also dies via
        // isValidFireLocation. Either path ends with no fire at the origin.
        assert!(
            world.get_block([0, 1, 0]).is_air(),
            "fire must eventually burn out (age 15 + randInt(4) == 0)"
        );
    }

    #[test]
    fn rain_extinguishes_fire_and_stops_spread() {
        let reg = env();
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], block(1));
        world.set_block([1, 0, 0], block(1));
        world.set_block([0, 1, 0], fire_with_age(&reg, 0));
        world.set_block([1, 1, 0], block(35)); // short_grass

        let mut scheduler = TickScheduler::new();
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        sim.config.is_raining = true;
        sim.place_fire([0, 1, 0]);
        drop(sim);
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        sim.config.is_raining = true;
        drive(&mut sim, 2000);
        drop(sim);

        assert!(
            world.get_block([0, 1, 0]).is_air(),
            "rain must extinguish the fire (nextFloat < 0.2 + age*0.03)"
        );
        assert_eq!(
            world.get_block([1, 1, 0]).block_id.0,
            35,
            "rain suppresses ignition of the adjacent grass"
        );
        assert_eq!(count_fires(&world), 0, "no fire survives in the rain");
    }

    #[test]
    fn soul_fire_never_spreads() {
        let reg = env();
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], block(SOUL_SOIL));
        world.set_block([0, 1, 0], block(SOUL_FIRE));
        // Flammable neighbors that normal fire would ignite.
        world.set_block([1, 0, 0], block(1));
        world.set_block([1, 1, 0], block(29)); // oak_log
        world.set_block([-1, 1, 0], block(35)); // short_grass

        let mut scheduler = TickScheduler::new();
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        // Soul fire schedules no ticks in MC; exercise the validation hook
        // repeatedly anyway (neighbor-change plumbing equivalent).
        for t in 0..500 {
            sim.current_tick = t;
            sim.tick_soul_fire([0, 1, 0]);
        }
        drop(sim);

        assert_eq!(
            world.get_block([0, 1, 0]).block_id.0,
            SOUL_FIRE,
            "soul fire burns forever on soul soil"
        );
        assert_eq!(world.get_block([1, 1, 0]).block_id.0, 29, "log untouched");
        assert_eq!(world.get_block([-1, 1, 0]).block_id.0, 35, "grass untouched");
        assert_eq!(count_fires(&world), 1, "no spread fires created");
    }

    #[test]
    fn soul_fire_extinguishes_without_soul_base() {
        let reg = env();
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], block(1)); // stone, not a soul base
        world.set_block([0, 1, 0], block(SOUL_FIRE));

        let mut scheduler = TickScheduler::new();
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        assert!(!sim.soul_fire_can_survive([0, 1, 0]));
        sim.tick_soul_fire([0, 1, 0]);
        drop(sim);
        assert!(world.get_block([0, 1, 0]).is_air());

        // Placement above soul sand becomes soul fire (MC BaseFireBlock.getState).
        world.set_block([5, 0, 0], block(SOUL_SAND));
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 100);
        let state = sim.fire_state_for_placement([5, 1, 0]);
        assert_eq!(state.block_id.0, SOUL_FIRE);
        sim.place_fire([5, 1, 0]);
        drop(sim);
        assert_eq!(world.get_block([5, 1, 0]).block_id.0, SOUL_FIRE);

        // Placement above plain stone with no burnable neighbor breaks
        // immediately (MC BaseFireBlock.onPlace canSurvive check).
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 200);
        sim.place_fire([9, 1, 0]);
        drop(sim);
        assert!(world.get_block([9, 1, 0]).is_air());
    }

    #[test]
    fn placement_sets_connection_states() {
        let reg = env();
        let mut world = TestWorld::default();
        // No sturdy/burnable support below, burnable neighbor to the east:
        // MC FireBlock.getStateForPlacement sets east=true.
        world.set_block([1, 1, 0], block(29)); // oak_log
        let mut scheduler = TickScheduler::new();
        let sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        let state = sim.fire_state_for_placement([0, 1, 0]);
        drop(sim);
        assert_eq!(state.block_id.0, FIRE);
        let def = reg.state_definition(BlockId(FIRE));
        assert_eq!(def.get_by_name(state.state_data, "east"), Some(0)); // true
        assert_eq!(def.get_by_name(state.state_data, "west"), Some(1)); // false
        assert_eq!(def.get_by_name(state.state_data, "up"), Some(1)); // false
        assert_eq!(def.get_by_name(state.state_data, "age"), Some(0));
    }

    #[test]
    fn tnt_burn_out_primes_tnt() {
        let reg = env();
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], block(1));
        world.set_block([1, 0, 0], block(1));
        world.set_block([0, 1, 0], fire_with_age(&reg, 0));
        world.set_block([1, 1, 0], block(TNT));

        let mut scheduler = TickScheduler::new();
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        sim.place_fire([0, 1, 0]);
        drop(sim);
        let mut sim = FireSim::new(&mut world, &reg, &mut scheduler, 0);
        drive(&mut sim, 4000);
        let primed = sim.primed_tnt.clone();
        drop(sim);

        // MC checkBurnOut(east, 300): TNT burn odds 100 → 1/3 per tick, then
        // TntBlock.prime. The TNT must be gone and primed.
        assert!(
            world.get_block([1, 1, 0]).block_id.0 != TNT,
            "fire consumes the TNT block"
        );
        assert!(
            primed.contains(&[1, 1, 0]),
            "TNT burn-out must surface a prime event"
        );
    }
}
