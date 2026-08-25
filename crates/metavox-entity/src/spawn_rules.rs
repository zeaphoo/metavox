//! Natural-spawning rules — transcribed exactly from MC 1.21.11.
//!
//! ## Sources
//!
//! - `net.minecraft.world.entity.SpawnPlacements` — the static bootstrap
//!   (`register` calls, 82 entries) plus `getPlacementType` /
//!   `getHeightmapType` / `checkSpawnRules` semantics.
//! - `net.minecraft.world.entity.SpawnPlacementTypes` — the four placement
//!   types (`NO_RESTRICTIONS`, `IN_WATER`, `IN_LAVA`, `ON_GROUND`) and
//!   `NaturalSpawner.isValidEmptySpawnBlock`.
//! - The per-mob `check*SpawnRules` statics (see each function below for the
//!   exact Java class it mirrors).
//! - `data/minecraft/worldgen/biome/*.json` (65 files) — the `spawners`
//!   tables, `spawn_costs`, and `creature_spawn_probability` overrides.
//!
//! ## World access
//!
//! Predicates in MC query the level directly (`getBrightness`, `getFluidState`,
//! `canSeeSky`, biome tags, nearest player, ...). This crate has no world, so
//! every such query is precomputed by the caller into [`SpawnEnv`] and the
//! predicates here are pure functions of `(EntityType, &SpawnEnv, rng)`.
//!
//! ## Composition (MC `NaturalSpawner.isValidSpawnPostion` ordering)
//!
//! ```java
//! !SpawnPlacements.isSpawnPositionOk(entitytype, serverlevel, blockpos) ? false
//!   : (!SpawnPlacements.checkSpawnRules(entitytype, serverlevel,
//!          EntitySpawnReason.NATURAL, blockpos, serverlevel.random) ? false
//!   : serverlevel.noCollision(entitytype.getSpawnAABB(...)))
//! ```
//!
//! [`check_spawn`] covers the first two gates; `noCollision` needs the live
//! world and stays with the caller.
//!
//! ## RNG parity
//!
//! Predicate randomness goes through [`SpawnRandom`], implemented for
//! [`crate::JavaRandomLcg`] (bit-exact `java.util.Random`), so every
//! `nextInt`/`nextFloat`/`nextBoolean` gate reproduces MC's odds exactly.

// Everything here is `pub` and will be re-exported from `lib.rs`; allow
// dead code so the module stays warning-free from the moment only the
// `mod spawn_rules;` line is wired up.
#![allow(dead_code)]

use crate::{Difficulty, EntityType, JavaRandom, JavaRandomLcg, MobCategory};

// ---------------------------------------------------------------------------
// Heightmap type — MC `Heightmap.Types`
// ---------------------------------------------------------------------------

/// MC `Heightmap.Types` (1.21.11). Only the four non-worldgen variants are
/// used by `SpawnPlacements`, but the full enum is transcribed for parity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeightmapType {
    /// `WORLD_SURFACE_WG` (id 0, worldgen usage, NOT_AIR).
    WorldSurfaceWg,
    /// `WORLD_SURFACE` (id 1, NOT_AIR).
    WorldSurface,
    /// `OCEAN_FLOOR_WG` (id 2, worldgen usage, MATERIAL_MOTION_BLOCKING).
    OceanFloorWg,
    /// `OCEAN_FLOOR` (id 3, live world, MATERIAL_MOTION_BLOCKING).
    OceanFloor,
    /// `MOTION_BLOCKING` (id 4): `blocksMotion() || !fluid.isEmpty()`.
    MotionBlocking,
    /// `MOTION_BLOCKING_NO_LEAVES` (id 5): like `MotionBlocking` but leaves
    /// do not block. This is MC's default for unregistered entity types
    /// (`SpawnPlacements.getHeightmapType`).
    MotionBlockingNoLeaves,
}

impl HeightmapType {
    /// MC `Heightmap.Types.getSerializedName()`.
    pub fn name(self) -> &'static str {
        match self {
            HeightmapType::WorldSurfaceWg => "WORLD_SURFACE_WG",
            HeightmapType::WorldSurface => "WORLD_SURFACE",
            HeightmapType::OceanFloorWg => "OCEAN_FLOOR_WG",
            HeightmapType::OceanFloor => "OCEAN_FLOOR",
            HeightmapType::MotionBlocking => "MOTION_BLOCKING",
            HeightmapType::MotionBlockingNoLeaves => "MOTION_BLOCKING_NO_LEAVES",
        }
    }
}

// ---------------------------------------------------------------------------
// Spawn placement type — MC `SpawnPlacementType` / `SpawnPlacementTypes`
// ---------------------------------------------------------------------------

/// MC `SpawnPlacementTypes` (1.21.11): the surface-type gate applied before
/// any per-mob predicate (`SpawnPlacements.isSpawnPositionOk`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpawnPlacementType {
    /// `NO_RESTRICTIONS` — always true.
    NoRestrictions,
    /// `IN_WATER` — water fluid at the position and no redstone conductor
    /// above.
    InWater,
    /// `IN_LAVA` — lava fluid at the position.
    InLava,
    /// `ON_GROUND` — valid spawn block below and both the position and the
    /// block above pass `NaturalSpawner.isValidEmptySpawnBlock`.
    OnGround,
}

impl SpawnPlacementType {
    /// MC `SpawnPlacementType.isSpawnPositionOk(level, pos, type)`.
    ///
    /// ```java
    /// NO_RESTRICTIONS: true
    /// IN_WATER:  type != null && withinBounds(pos)
    ///            && fluidState(pos).is(WATER)
    ///            && !blockState(pos.above()).isRedstoneConductor(...)
    /// IN_LAVA:   type != null && withinBounds(pos) && fluidState(pos).is(LAVA)
    /// ON_GROUND: type != null && withinBounds(pos)
    ///            && blockState(pos.below()).isValidSpawn(...)
    ///            && isValidEmptySpawnBlock(pos) && isValidEmptySpawnBlock(pos.above())
    /// ```
    pub fn is_spawn_position_ok(self, env: &SpawnEnv) -> bool {
        match self {
            SpawnPlacementType::NoRestrictions => true,
            SpawnPlacementType::InWater => {
                env.within_world_border
                    && env.fluid_at_is_water
                    && !env.above_is_redstone_conductor
            }
            SpawnPlacementType::InLava => env.within_world_border && env.fluid_at_is_lava,
            SpawnPlacementType::OnGround => {
                env.within_world_border
                    && env.below_is_valid_spawn
                    && is_valid_empty_spawn_block(&env.pos_block)
                    && is_valid_empty_spawn_block(&env.above_block)
            }
        }
    }
}

/// Precomputed block/fluid flags one block-position check needs.
///
/// Mirrors the inputs of `NaturalSpawner.isValidEmptySpawnBlock(BlockGetter,
/// BlockPos, BlockState, FluidState, EntityType)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SpawnBlockFlags {
    /// `blockstate.isCollisionShapeFullBlock(blockgetter, blockpos)`.
    pub collision_shape_full_block: bool,
    /// `blockstate.isSignalSource()`.
    pub is_signal_source: bool,
    /// `fluidstate.isEmpty()` (true when the position holds no fluid).
    pub fluid_is_empty: bool,
    /// `blockstate.is(BlockTags.PREVENT_MOB_SPAWNING_INSIDE)`.
    pub prevent_mob_spawning_inside: bool,
    /// `entitytype.isBlockDangerous(blockstate)` for the spawning type.
    pub dangerous_to_type: bool,
}

/// MC `NaturalSpawner.isValidEmptySpawnBlock` (1.21.11):
///
/// ```java
/// return blockstate.isCollisionShapeFullBlock(blockgetter, blockpos) ? false
///     : (blockstate.isSignalSource() ? false
///     : (!fluidstate.isEmpty() ? false
///     : (blockstate.is(BlockTags.PREVENT_MOB_SPAWNING_INSIDE) ? false
///     : !entitytype.isBlockDangerous(blockstate))));
/// ```
pub fn is_valid_empty_spawn_block(block: &SpawnBlockFlags) -> bool {
    if block.collision_shape_full_block {
        return false;
    }
    if block.is_signal_source {
        return false;
    }
    if !block.fluid_is_empty {
        return false;
    }
    if block.prevent_mob_spawning_inside {
        return false;
    }
    !block.dangerous_to_type
}

// ---------------------------------------------------------------------------
// Spawn reason — MC `EntitySpawnReason`
// ---------------------------------------------------------------------------

/// MC `EntitySpawnReason` (1.21.11), exact enum order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntitySpawnReason {
    Natural,
    ChunkGeneration,
    Spawner,
    Structure,
    Breeding,
    MobSummoned,
    Jockey,
    Event,
    Conversion,
    Reinforcement,
    Triggered,
    Bucket,
    SpawnItemUse,
    Command,
    Dispenser,
    Patrol,
    TrialSpawner,
    Load,
    DimensionTravel,
}

impl EntitySpawnReason {
    /// MC `EntitySpawnReason.isSpawner` — `SPAWNER || TRIAL_SPAWNER`.
    pub fn is_spawner(self) -> bool {
        matches!(self, EntitySpawnReason::Spawner | EntitySpawnReason::TrialSpawner)
    }

    /// MC `EntitySpawnReason.ignoresLightRequirements` — `TRIAL_SPAWNER` only.
    pub fn ignores_light_requirements(self) -> bool {
        matches!(self, EntitySpawnReason::TrialSpawner)
    }
}

// ---------------------------------------------------------------------------
// RNG — MC `RandomSource` surface used by the predicates
// ---------------------------------------------------------------------------

/// The random draws spawn predicates need (MC `RandomSource.nextInt(int)`,
/// `nextFloat()`, `nextBoolean()`).
pub trait SpawnRandom {
    /// Uniform in `0..bound` (Java `nextInt(bound)`).
    fn next_int(&mut self, bound: i32) -> i32;
    /// Java `nextFloat()` — uniform in `[0, 1)`.
    fn next_float(&mut self) -> f32;
    /// Java `nextBoolean()`.
    fn next_boolean(&mut self) -> bool;
}

impl SpawnRandom for JavaRandomLcg {
    fn next_int(&mut self, bound: i32) -> i32 {
        JavaRandom::next_int(self, bound)
    }

    fn next_float(&mut self) -> f32 {
        JavaRandomLcg::next_float(self)
    }

    fn next_boolean(&mut self) -> bool {
        // Java `nextBoolean()` = `next(1) != 0`.
        self.next_bits(1) != 0
    }
}

/// MC `UniformInt.sample` — `min == max ? min : min + nextInt(max - min + 1)`.
/// Used for `DimensionType.monsterSpawnLightTest()` sampling; constant
/// datapack values (e.g. the Nether's `7`) are encoded as `min == max`.
fn sample_uniform(min: i32, max: i32, rng: &mut dyn SpawnRandom) -> i32 {
    if min == max {
        min
    } else {
        min + rng.next_int(max - min + 1)
    }
}

// ---------------------------------------------------------------------------
// SpawnEnv — every live-world query the predicates make, precomputed
// ---------------------------------------------------------------------------

/// Precomputed world snapshot for one candidate spawn position.
///
/// The caller (which owns the world) fills in every query MC's predicates
/// would make; the predicates in this module never touch a world themselves.
/// Each field name documents the exact MC expression it stands for.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnEnv {
    /// The `EntitySpawnReason` argument every predicate receives.
    pub reason: EntitySpawnReason,
    /// `serverlevelaccessor.getDifficulty()`.
    pub difficulty: Difficulty,
    /// `blockpos.getY()`.
    pub y: i32,
    /// `levelaccessor.getSeaLevel()` (63 in the overworld).
    pub sea_level: i32,
    /// `levelaccessor.getHeightmapPos(Heightmap.Types.WORLD_SURFACE, pos).getY()`
    /// (used by [`check_bat_spawn_rules`]).
    pub world_surface_y: i32,
    /// `levelreader.getWorldBorder().isWithinBounds(blockpos)`.
    pub within_world_border: bool,
    /// `serverlevelaccessor.getLevel().isThundering()` (selects the
    /// 10-block-falloff brightness in [`is_dark_enough_to_spawn`]).
    pub is_thundering: bool,
    /// `serverlevelaccessor.canSeeSky(blockpos)`.
    pub can_see_sky: bool,
    /// `levelaccessor.canSeeSkyFromBelowWater(blockpos)` (guardian).
    pub can_see_sky_from_below_water: bool,
    /// Stray: walk up from `pos` while the block is powder snow, then
    /// `canSeeSky` at the last powder-snow position (`blockpos1.below()`).
    pub can_see_sky_above_powder_snow: bool,
    /// Strider: walk up from `pos` while the fluid is lava, then
    /// `blockState(pos).isAir()` at the first non-lava position.
    pub block_above_lava_column_is_air: bool,
    /// `getBrightness(LightLayer.SKY, pos)` (0..15).
    pub sky_light: i32,
    /// `getBrightness(LightLayer.BLOCK, pos)` (0..15).
    pub block_light: i32,
    /// `getRawBrightness(pos, 0)` (animals, glow squid).
    pub raw_brightness: i32,
    /// `getMaxLocalRawBrightness(pos)`.
    pub max_local_raw_brightness: i32,
    /// `getMaxLocalRawBrightness(pos, 10)` — the value used while thundering.
    pub max_local_raw_brightness_thunder: i32,
    /// `dimensionType().monsterSpawnBlockLightLimit()` (overworld 0, nether 15).
    pub monster_spawn_block_light_limit: i32,
    /// `dimensionType().monsterSpawnLightTest()` lower bound
    /// (overworld uniform 0..7 → 0; nether/end constant → min == max).
    pub monster_spawn_light_test_min: i32,
    /// `dimensionType().monsterSpawnLightTest()` upper bound
    /// (overworld 7, nether 7, end 15).
    pub monster_spawn_light_test_max: i32,
    /// `getFluidState(pos).is(FluidTags.WATER)`.
    pub fluid_at_is_water: bool,
    /// `getFluidState(pos).is(FluidTags.LAVA)`.
    pub fluid_at_is_lava: bool,
    /// `getBlockState(pos).is(Blocks.WATER)` (glow squid).
    pub block_at_is_water: bool,
    /// `getBlockState(pos.above()).is(Blocks.WATER)` (water animals,
    /// nautilus, tropical fish).
    pub above_is_water_block: bool,
    /// `getBlockState(pos.above()).isRedstoneConductor(...)` (`IN_WATER`).
    pub above_is_redstone_conductor: bool,
    /// Flags for the candidate position itself (`ON_GROUND`).
    pub pos_block: SpawnBlockFlags,
    /// Flags for `pos.above()` (`ON_GROUND`).
    pub above_block: SpawnBlockFlags,
    /// `getBlockState(pos.below()).isValidSpawn(level, pos.below(), type)`
    /// (`Mob::checkMobSpawnRules`, `ON_GROUND`).
    pub below_is_valid_spawn: bool,
    /// `getBlockState(pos.below()).is(BlockTags.ANIMALS_SPAWNABLE_ON)`.
    pub below_is_animal_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.SAND)` — turtle
    /// (`TurtleEggBlock.onSand`).
    pub below_is_sand: bool,
    /// `getBlockState(pos.below()).is(Blocks.NETHER_WART_BLOCK)` (hoglin,
    /// piglin, zombified piglin all reject it).
    pub below_is_nether_wart_block: bool,
    /// `getFluidState(pos.below()).is(FluidTags.WATER)`.
    pub below_is_water: bool,
    /// `getBlockState(pos.below()).is(BlockTags.AXOLOTLS_SPAWNABLE_ON)`.
    pub below_is_axolotls_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.ARMADILLO_SPAWNABLE_ON)`.
    pub below_is_armadillo_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.BATS_SPAWNABLE_ON)`.
    pub below_is_bats_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.CAMELS_SPAWNABLE_ON)`.
    pub below_is_camels_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.FROGS_SPAWNABLE_ON)`.
    pub below_is_frogs_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.GOATS_SPAWNABLE_ON)`.
    pub below_is_goats_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.RABBITS_SPAWNABLE_ON)`.
    pub below_is_rabbits_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.WOLVES_SPAWNABLE_ON)`.
    pub below_is_wolves_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.MOOSHROOMS_SPAWNABLE_ON)`.
    pub below_is_mooshrooms_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.PARROTS_SPAWNABLE_ON)`.
    pub below_is_parrots_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.FOXES_SPAWNABLE_ON)`.
    pub below_is_foxes_spawnable_on: bool,
    /// `getBlockState(pos.below()).is(BlockTags.POLAR_BEARS_SPAWNABLE_ON_ALTERNATE)`.
    pub below_is_polar_bears_spawnable_on_alternate: bool,
    /// `getBiome(pos).is(BiomeTags.ALLOWS_SURFACE_SLIME_SPAWNS)` (swamp,
    /// mangrove swamp).
    pub biome_allows_surface_slime_spawns: bool,
    /// `getBiome(pos).is(BiomeTags.MORE_FREQUENT_DROWNED_SPAWNS)` (river,
    /// frozen river variants).
    pub biome_more_frequent_drowned_spawns: bool,
    /// `getBiome(pos).is(BiomeTags.ALLOWS_TROPICAL_FISH_SPAWNS_AT_ANY_HEIGHT)`
    /// (lush caves).
    pub biome_allows_tropical_fish_any_height: bool,
    /// `getBiome(pos).is(BiomeTags.POLAR_BEARS_SPAWN_ON_ALTERNATE_BLOCKS)`
    /// (frozen oceans).
    pub biome_polar_bears_on_alternate_blocks: bool,
    /// `environmentAttributes().getValue(SURFACE_SLIME_SPAWN_CHANCE, pos)` —
    /// driven by the `moon` timeline: full moon 0.5, new moon 0.0 (default
    /// 0.0).
    pub surface_slime_spawn_chance: f32,
    /// Slime-chunk roll:
    /// `WorldgenRandom.seedSlimeChunk(cx, cz, seed, 987234911L).nextInt(10) == 0`.
    pub is_slime_chunk: bool,
    /// `levelaccessor instanceof WorldGenLevel` — the chunk branch of
    /// [`check_slime_spawn_rules`] returns false for other levels.
    pub is_world_gen_level: bool,
    /// `getNearestPlayer(x + 0.5, y + 0.5, z + 0.5, 5.0, true) != null`
    /// (silverfish / endermite reject positions near players).
    pub player_within_5_blocks: bool,
}

impl SpawnEnv {
    /// Convenience constructor for overworld natural spawning with every
    /// gate closed (darkness checks fail-safe). Datapack values: sea level
    /// 63 (`Level#getSeaLevel` default), `monster_spawn_block_light_limit` 0
    /// and `monster_spawn_light_level` uniform 0..7 from
    /// `dimension_type/overworld.json`.
    pub fn overworld(y: i32) -> Self {
        Self {
            reason: EntitySpawnReason::Natural,
            difficulty: Difficulty::Normal,
            y,
            sea_level: 63,
            world_surface_y: i32::MAX,
            within_world_border: true,
            is_thundering: false,
            can_see_sky: false,
            can_see_sky_from_below_water: false,
            can_see_sky_above_powder_snow: false,
            block_above_lava_column_is_air: false,
            sky_light: 15,
            block_light: 15,
            raw_brightness: 15,
            max_local_raw_brightness: 15,
            max_local_raw_brightness_thunder: 15,
            monster_spawn_block_light_limit: 0,
            monster_spawn_light_test_min: 0,
            monster_spawn_light_test_max: 7,
            fluid_at_is_water: false,
            fluid_at_is_lava: false,
            block_at_is_water: false,
            above_is_water_block: false,
            above_is_redstone_conductor: false,
            pos_block: SpawnBlockFlags::default(),
            above_block: SpawnBlockFlags::default(),
            below_is_valid_spawn: false,
            below_is_animal_spawnable_on: false,
            below_is_sand: false,
            below_is_nether_wart_block: false,
            below_is_water: false,
            below_is_axolotls_spawnable_on: false,
            below_is_armadillo_spawnable_on: false,
            below_is_bats_spawnable_on: false,
            below_is_camels_spawnable_on: false,
            below_is_frogs_spawnable_on: false,
            below_is_goats_spawnable_on: false,
            below_is_rabbits_spawnable_on: false,
            below_is_wolves_spawnable_on: false,
            below_is_mooshrooms_spawnable_on: false,
            below_is_parrots_spawnable_on: false,
            below_is_foxes_spawnable_on: false,
            below_is_polar_bears_spawnable_on_alternate: false,
            biome_allows_surface_slime_spawns: false,
            biome_more_frequent_drowned_spawns: false,
            biome_allows_tropical_fish_any_height: false,
            biome_polar_bears_on_alternate_blocks: false,
            surface_slime_spawn_chance: 0.0,
            is_slime_chunk: false,
            is_world_gen_level: false,
            player_within_5_blocks: false,
        }
    }

    /// An empty-spawn-block candidate: air (or any non-colliding, non-signal,
    /// fluid-free, non-dangerous block). Useful for filling `pos_block` /
    /// `above_block` on `ON_GROUND` checks.
    pub fn empty_block() -> SpawnBlockFlags {
        SpawnBlockFlags {
            fluid_is_empty: true,
            ..SpawnBlockFlags::default()
        }
    }
}

// ---------------------------------------------------------------------------
// Base predicates
// ---------------------------------------------------------------------------

/// MC `Mob::checkMobSpawnRules`:
///
/// ```java
/// BlockPos blockpos1 = blockpos.below();
/// return EntitySpawnReason.isSpawner(entityspawnreason)
///     || levelaccessor.getBlockState(blockpos1).isValidSpawn(levelaccessor, blockpos1, entitytype);
/// ```
pub fn check_mob_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.reason.is_spawner() || env.below_is_valid_spawn
}

/// MC `Monster::isDarkEnoughToSpawn`:
///
/// ```java
/// if (serverlevelaccessor.getBrightness(LightLayer.SKY, blockpos) > randomsource.nextInt(32)) {
///     return false;
/// } else {
///     DimensionType dimensiontype = serverlevelaccessor.dimensionType();
///     int i = dimensiontype.monsterSpawnBlockLightLimit();
///     if (i < 15 && serverlevelaccessor.getBrightness(LightLayer.BLOCK, blockpos) > i) {
///         return false;
///     } else {
///         int j = serverlevelaccessor.getLevel().isThundering()
///             ? serverlevelaccessor.getMaxLocalRawBrightness(blockpos, 10)
///             : serverlevelaccessor.getMaxLocalRawBrightness(blockpos);
///         return j <= dimensiontype.monsterSpawnLightTest().sample(randomsource);
///     }
/// }
/// ```
pub fn is_dark_enough_to_spawn(env: &SpawnEnv, rng: &mut dyn SpawnRandom) -> bool {
    if env.sky_light > rng.next_int(32) {
        return false;
    }
    let limit = env.monster_spawn_block_light_limit;
    if limit < 15 && env.block_light > limit {
        return false;
    }
    let brightness = if env.is_thundering {
        env.max_local_raw_brightness_thunder
    } else {
        env.max_local_raw_brightness
    };
    brightness <= sample_uniform(
        env.monster_spawn_light_test_min,
        env.monster_spawn_light_test_max,
        rng,
    )
}

/// MC `Monster::checkMonsterSpawnRules`:
///
/// ```java
/// return serverlevelaccessor.getDifficulty() != Difficulty.PEACEFUL
///     && (EntitySpawnReason.ignoresLightRequirements(entityspawnreason)
///         || isDarkEnoughToSpawn(serverlevelaccessor, blockpos, randomsource))
///     && checkMobSpawnRules(entitytype, serverlevelaccessor, entityspawnreason, blockpos, randomsource);
/// ```
pub fn check_monster_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    env.difficulty != Difficulty::Peaceful
        && (env.reason.ignores_light_requirements() || is_dark_enough_to_spawn(env, rng))
        && check_mob_spawn_rules(entity_type, env, rng)
}

/// MC `Monster::checkAnyLightMonsterSpawnRules` (blaze, breeze, zoglin, and
/// the base of pillager/silverfish/endermite):
///
/// ```java
/// return levelaccessor.getDifficulty() != Difficulty.PEACEFUL
///     && checkMobSpawnRules(entitytype, levelaccessor, entityspawnreason, blockpos, randomsource);
/// ```
pub fn check_any_light_monster_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    env.difficulty != Difficulty::Peaceful && check_mob_spawn_rules(entity_type, env, rng)
}

/// MC `Monster::checkSurfaceMonstersSpawnRules` (husk, parched, camel husk):
///
/// ```java
/// return checkMonsterSpawnRules(entitytype, serverlevelaccessor, entityspawnreason, blockpos, randomsource)
///     && (EntitySpawnReason.isSpawner(entityspawnreason) || serverlevelaccessor.canSeeSky(blockpos));
/// ```
pub fn check_surface_monsters_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    check_monster_spawn_rules(entity_type, env, rng)
        && (env.reason.is_spawner() || env.can_see_sky)
}

/// MC `Animal::isBrightEnoughToSpawn`: `getRawBrightness(pos, 0) > 8`.
pub fn is_bright_enough_to_spawn(env: &SpawnEnv) -> bool {
    env.raw_brightness > 8
}

/// MC `Animal::checkAnimalSpawnRules`:
///
/// ```java
/// boolean flag = EntitySpawnReason.ignoresLightRequirements(entityspawnreason)
///     || isBrightEnoughToSpawn(levelaccessor, blockpos);
/// return levelaccessor.getBlockState(blockpos.below()).is(BlockTags.ANIMALS_SPAWNABLE_ON) && flag;
/// ```
pub fn check_animal_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    let flag = env.reason.ignores_light_requirements() || is_bright_enough_to_spawn(env);
    env.below_is_animal_spawnable_on && flag
}

/// MC `WaterAnimal::checkSurfaceWaterAnimalSpawnRules` (cod, pufferfish,
/// salmon):
///
/// ```java
/// int i = levelaccessor.getSeaLevel();
/// int j = i - 13;
/// return blockpos.getY() >= j && blockpos.getY() <= i
///     && levelaccessor.getFluidState(blockpos.below()).is(FluidTags.WATER)
///     && levelaccessor.getBlockState(blockpos.above()).is(Blocks.WATER);
/// ```
pub fn check_surface_water_animal_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    let sea = env.sea_level;
    let floor = sea - 13;
    env.y >= floor
        && env.y <= sea
        && env.below_is_water
        && env.above_is_water_block
}

/// MC `AgeableWaterCreature::checkSurfaceAgeableWaterCreatureSpawnRules`
/// (dolphin, squid) — identical body to the `WaterAnimal` version.
pub fn check_surface_ageable_water_creature_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    check_surface_water_animal_spawn_rules(entity_type, env, rng)
}

// ---------------------------------------------------------------------------
// Per-mob predicates
// ---------------------------------------------------------------------------

/// MC `Axolotl::checkAxolotlSpawnRules`:
/// `getBlockState(pos.below()).is(BlockTags.AXOLOTLS_SPAWNABLE_ON)`.
pub fn check_axolotl_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.below_is_axolotls_spawnable_on
}

/// MC `Drowned::isDeepEnoughToSpawn`: `pos.getY() < getSeaLevel() - 5`.
fn drowned_is_deep_enough_to_spawn(env: &SpawnEnv) -> bool {
    env.y < env.sea_level - 5
}

/// MC `Drowned::checkDrownedSpawnRules`:
///
/// ```java
/// if (!serverlevelaccessor.getFluidState(blockpos.below()).is(FluidTags.WATER)
///         && !EntitySpawnReason.isSpawner(entityspawnreason)) {
///     return false;
/// } else {
///     Holder holder = serverlevelaccessor.getBiome(blockpos);
///     boolean flag = serverlevelaccessor.getDifficulty() != Difficulty.PEACEFUL
///         && (EntitySpawnReason.ignoresLightRequirements(entityspawnreason)
///             || isDarkEnoughToSpawn(serverlevelaccessor, blockpos, randomsource))
///         && (EntitySpawnReason.isSpawner(entityspawnreason)
///             || serverlevelaccessor.getFluidState(blockpos).is(FluidTags.WATER));
///     return flag && (EntitySpawnReason.isSpawner(entityspawnreason)
///             || entityspawnreason == EntitySpawnReason.REINFORCEMENT)
///         ? true
///         : (holder.is(BiomeTags.MORE_FREQUENT_DROWNED_SPAWNS)
///             ? randomsource.nextInt(15) == 0 && flag
///             : randomsource.nextInt(40) == 0 && isDeepEnoughToSpawn(serverlevelaccessor, blockpos) && flag);
/// }
/// ```
pub fn check_drowned_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    if !env.below_is_water && !env.reason.is_spawner() {
        return false;
    }
    let flag = env.difficulty != Difficulty::Peaceful
        && (env.reason.ignores_light_requirements() || is_dark_enough_to_spawn(env, rng))
        && (env.reason.is_spawner() || env.fluid_at_is_water);
    if flag && (env.reason.is_spawner() || env.reason == EntitySpawnReason::Reinforcement) {
        return true;
    }
    if env.biome_more_frequent_drowned_spawns {
        rng.next_int(15) == 0 && flag
    } else {
        rng.next_int(40) == 0 && drowned_is_deep_enough_to_spawn(env) && flag
    }
}

/// MC `Guardian::checkGuardianSpawnRules`:
///
/// ```java
/// return (randomsource.nextInt(20) == 0 || !levelaccessor.canSeeSkyFromBelowWater(blockpos))
///     && levelaccessor.getDifficulty() != Difficulty.PEACEFUL
///     && (EntitySpawnReason.isSpawner(entityspawnreason)
///         || levelaccessor.getFluidState(blockpos).is(FluidTags.WATER))
///     && levelaccessor.getFluidState(blockpos.below()).is(FluidTags.WATER);
/// ```
pub fn check_guardian_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    (rng.next_int(20) == 0 || !env.can_see_sky_from_below_water)
        && env.difficulty != Difficulty::Peaceful
        && (env.reason.is_spawner() || env.fluid_at_is_water)
        && env.below_is_water
}

/// MC `TropicalFish::checkTropicalFishSpawnRules`:
///
/// ```java
/// return levelaccessor.getFluidState(blockpos.below()).is(FluidTags.WATER)
///     && levelaccessor.getBlockState(blockpos.above()).is(Blocks.WATER)
///     && (levelaccessor.getBiome(blockpos).is(BiomeTags.ALLOWS_TROPICAL_FISH_SPAWNS_AT_ANY_HEIGHT)
///         || WaterAnimal.checkSurfaceWaterAnimalSpawnRules(...));
/// ```
pub fn check_tropical_fish_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    env.below_is_water
        && env.above_is_water_block
        && (env.biome_allows_tropical_fish_any_height
            || check_surface_water_animal_spawn_rules(entity_type, env, rng))
}

/// MC `GlowSquid::checkGlowSquidSpawnRules`:
///
/// ```java
/// return blockpos.getY() <= serverlevelaccessor.getSeaLevel() - 33
///     && serverlevelaccessor.getRawBrightness(blockpos, 0) == 0
///     && serverlevelaccessor.getBlockState(blockpos).is(Blocks.WATER);
/// ```
pub fn check_glow_squid_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.y <= env.sea_level - 33 && env.raw_brightness == 0 && env.block_at_is_water
}

/// MC `AbstractNautilus::checkNautilusSpawnRules`:
///
/// ```java
/// int i = levelaccessor.getSeaLevel();
/// int j = i - 25;
/// return blockpos.getY() >= j && blockpos.getY() <= i - 5
///     && levelaccessor.getFluidState(blockpos.below()).is(FluidTags.WATER)
///     && levelaccessor.getBlockState(blockpos.above()).is(Blocks.WATER);
/// ```
pub fn check_nautilus_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    let sea = env.sea_level;
    let floor = sea - 25;
    env.y >= floor
        && env.y <= sea - 5
        && env.below_is_water
        && env.above_is_water_block
}

/// MC `Armadillo::checkArmadilloSpawnRules`:
/// `below.is(BlockTags.ARMADILLO_SPAWNABLE_ON) && isBrightEnoughToSpawn`.
pub fn check_armadillo_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.below_is_armadillo_spawnable_on && is_bright_enough_to_spawn(env)
}

/// MC `Bat::checkBatSpawnRules`:
///
/// ```java
/// return blockpos.getY() >= levelaccessor.getHeightmapPos(Heightmap.Types.WORLD_SURFACE, blockpos).getY()
///     ? false
///     : (randomsource.nextBoolean() ? false
///     : (levelaccessor.getMaxLocalRawBrightness(blockpos) > randomsource.nextInt(4) ? false
///     : (!levelaccessor.getBlockState(blockpos.below()).is(BlockTags.BATS_SPAWNABLE_ON) ? false
///     : checkMobSpawnRules(...))));
/// ```
pub fn check_bat_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    if env.y >= env.world_surface_y {
        return false;
    }
    if rng.next_boolean() {
        return false;
    }
    if env.max_local_raw_brightness > rng.next_int(4) {
        return false;
    }
    if !env.below_is_bats_spawnable_on {
        return false;
    }
    check_mob_spawn_rules(entity_type, env, rng)
}

/// MC `Camel::checkCamelSpawnRules`:
/// `below.is(BlockTags.CAMELS_SPAWNABLE_ON) && isBrightEnoughToSpawn`.
pub fn check_camel_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.below_is_camels_spawnable_on && is_bright_enough_to_spawn(env)
}

/// MC `Frog::checkFrogSpawnRules`:
/// `below.is(BlockTags.FROGS_SPAWNABLE_ON) && isBrightEnoughToSpawn`.
pub fn check_frog_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.below_is_frogs_spawnable_on && is_bright_enough_to_spawn(env)
}

/// MC `Ghast::checkGhastSpawnRules`:
///
/// ```java
/// return levelaccessor.getDifficulty() != Difficulty.PEACEFUL
///     && randomsource.nextInt(20) == 0
///     && checkMobSpawnRules(...);
/// ```
pub fn check_ghast_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    env.difficulty != Difficulty::Peaceful
        && rng.next_int(20) == 0
        && check_mob_spawn_rules(entity_type, env, rng)
}

/// MC `Goat::checkGoatSpawnRules`:
/// `below.is(BlockTags.GOATS_SPAWNABLE_ON) && isBrightEnoughToSpawn`.
pub fn check_goat_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.below_is_goats_spawnable_on && is_bright_enough_to_spawn(env)
}

/// MC `Hoglin::checkHoglinSpawnRules`:
/// `!getBlockState(pos.below()).is(Blocks.NETHER_WART_BLOCK)`.
pub fn check_hoglin_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    !env.below_is_nether_wart_block
}

/// MC `Piglin::checkPiglinSpawnRules`:
/// `!getBlockState(pos.below()).is(Blocks.NETHER_WART_BLOCK)`.
pub fn check_piglin_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    !env.below_is_nether_wart_block
}

/// MC `PatrollingMonster::checkPatrollingMonsterSpawnRules` (pillager):
///
/// ```java
/// return levelaccessor.getBrightness(LightLayer.BLOCK, blockpos) > 8
///     ? false
///     : checkAnyLightMonsterSpawnRules(...);
/// ```
pub fn check_patrolling_monster_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    if env.block_light > 8 {
        return false;
    }
    check_any_light_monster_spawn_rules(entity_type, env, rng)
}

/// MC `PolarBear::checkPolarBearSpawnRules`:
///
/// ```java
/// Holder holder = levelaccessor.getBiome(blockpos);
/// return !holder.is(BiomeTags.POLAR_BEARS_SPAWN_ON_ALTERNATE_BLOCKS)
///     ? checkAnimalSpawnRules(...)
///     : isBrightEnoughToSpawn(levelaccessor, blockpos)
///         && levelaccessor.getBlockState(blockpos.below()).is(BlockTags.POLAR_BEARS_SPAWNABLE_ON_ALTERNATE);
/// ```
pub fn check_polar_bear_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    if !env.biome_polar_bears_on_alternate_blocks {
        check_animal_spawn_rules(entity_type, env, rng)
    } else {
        is_bright_enough_to_spawn(env) && env.below_is_polar_bears_spawnable_on_alternate
    }
}

/// MC `Rabbit::checkRabbitSpawnRules`:
/// `below.is(BlockTags.RABBITS_SPAWNABLE_ON) && isBrightEnoughToSpawn`.
pub fn check_rabbit_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.below_is_rabbits_spawnable_on && is_bright_enough_to_spawn(env)
}

/// Shared body of silverfish/endermite:
/// `checkAnyLightMonsterSpawnRules`, spawner bypass, else no player within 5.
fn check_small_burrowing_monster_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    if !check_any_light_monster_spawn_rules(entity_type, env, rng) {
        return false;
    }
    if env.reason.is_spawner() {
        return true;
    }
    // `getNearestPlayer(x + 0.5, y + 0.5, z + 0.5, 5.0, true) == null`
    !env.player_within_5_blocks
}

/// MC `Silverfish::checkSilverfishSpawnRules`:
///
/// ```java
/// if (!checkAnyLightMonsterSpawnRules(...)) return false;
/// else if (EntitySpawnReason.isSpawner(entityspawnreason)) return true;
/// else {
///     Player player = levelaccessor.getNearestPlayer(x + 0.5, y + 0.5, z + 0.5, 5.0, true);
///     return player == null;
/// }
/// ```
pub fn check_silverfish_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    check_small_burrowing_monster_rules(entity_type, env, rng)
}

/// MC `Endermite::checkEndermiteSpawnRules` — same shape as silverfish.
pub fn check_endermite_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    check_small_burrowing_monster_rules(entity_type, env, rng)
}

/// MC `SkeletonHorse::checkSkeletonHorseSpawnRules`:
///
/// ```java
/// return !EntitySpawnReason.isSpawner(entityspawnreason)
///     ? Animal.checkAnimalSpawnRules(...)
///     : EntitySpawnReason.ignoresLightRequirements(entityspawnreason)
///         || isBrightEnoughToSpawn(levelaccessor, blockpos);
/// ```
pub fn check_skeleton_horse_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    if !env.reason.is_spawner() {
        check_animal_spawn_rules(entity_type, env, rng)
    } else {
        env.reason.ignores_light_requirements() || is_bright_enough_to_spawn(env)
    }
}

/// MC `Slime::checkSlimeSpawnRules` (1.21.11 version — the surface branch
/// reads the `SURFACE_SLIME_SPAWN_CHANCE` environment attribute driven by
/// the moon timeline instead of testing `isFullMoon` directly):
///
/// ```java
/// if (levelaccessor.getDifficulty() != Difficulty.PEACEFUL) {
///     if (EntitySpawnReason.isSpawner(entityspawnreason)) {
///         return checkMobSpawnRules(...);
///     }
///     if (levelaccessor.getBiome(blockpos).is(BiomeTags.ALLOWS_SURFACE_SLIME_SPAWNS)
///             && blockpos.getY() > 50 && blockpos.getY() < 70) {
///         float f = levelaccessor.environmentAttributes()
///             .getValue(EnvironmentAttributes.SURFACE_SLIME_SPAWN_CHANCE, blockpos);
///         if (randomsource.nextFloat() < f
///                 && levelaccessor.getMaxLocalRawBrightness(blockpos) <= randomsource.nextInt(8)) {
///             return checkMobSpawnRules(...);
///         }
///     }
///     if (!(levelaccessor instanceof WorldGenLevel)) {
///         return false;
///     }
///     ChunkPos chunkpos = new ChunkPos(blockpos);
///     boolean flag = WorldgenRandom.seedSlimeChunk(chunkpos.x, chunkpos.z,
///             level.getSeed(), 987234911L).nextInt(10) == 0;
///     if (randomsource.nextInt(10) == 0 && flag && blockpos.getY() < 40) {
///         return checkMobSpawnRules(...);
///     }
/// }
/// return false;
/// ```
pub fn check_slime_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    if env.difficulty == Difficulty::Peaceful {
        return false;
    }
    if env.reason.is_spawner() {
        return check_mob_spawn_rules(entity_type, env, rng);
    }
    if env.biome_allows_surface_slime_spawns && env.y > 50 && env.y < 70 {
        if rng.next_float() < env.surface_slime_spawn_chance
            && env.max_local_raw_brightness <= rng.next_int(8)
        {
            return check_mob_spawn_rules(entity_type, env, rng);
        }
    }
    if !env.is_world_gen_level {
        return false;
    }
    if rng.next_int(10) == 0 && env.is_slime_chunk && env.y < 40 {
        return check_mob_spawn_rules(entity_type, env, rng);
    }
    false
}

/// MC `Stray::checkStraySpawnRules` — walks up through powder snow before
/// the sky check (precomputed into
/// [`SpawnEnv::can_see_sky_above_powder_snow`]):
///
/// ```java
/// BlockPos blockpos1 = blockpos;
/// do {
///     blockpos1 = blockpos1.above();
/// } while (serverlevelaccessor.getBlockState(blockpos1).is(Blocks.POWDER_SNOW));
/// return Monster.checkMonsterSpawnRules(...)
///     && (EntitySpawnReason.isSpawner(entityspawnreason)
///         || serverlevelaccessor.canSeeSky(blockpos1.below()));
/// ```
pub fn check_stray_spawn_rules(
    entity_type: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    check_monster_spawn_rules(entity_type, env, rng)
        && (env.reason.is_spawner() || env.can_see_sky_above_powder_snow)
}

/// MC `Strider::checkStriderSpawnRules` — walks up through lava and requires
/// air above the column (precomputed into
/// [`SpawnEnv::block_above_lava_column_is_air`]):
///
/// ```java
/// BlockPos.MutableBlockPos blockpos_mutableblockpos = blockpos.mutable();
/// do {
///     blockpos_mutableblockpos.move(Direction.UP);
/// } while (levelaccessor.getFluidState(blockpos_mutableblockpos).is(FluidTags.LAVA));
/// return levelaccessor.getBlockState(blockpos_mutableblockpos).isAir();
/// ```
pub fn check_strider_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.block_above_lava_column_is_air
}

/// MC `Turtle::checkTurtleSpawnRules`:
///
/// ```java
/// return blockpos.getY() < levelaccessor.getSeaLevel() + 4
///     && TurtleEggBlock.onSand(levelaccessor, blockpos)
///     && isBrightEnoughToSpawn(levelaccessor, blockpos);
/// ```
///
/// (`onSand` = `getBlockState(pos.below()).is(BlockTags.SAND)`.)
pub fn check_turtle_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.y < env.sea_level + 4 && env.below_is_sand && is_bright_enough_to_spawn(env)
}

/// MC `Wolf::checkWolfSpawnRules`:
/// `below.is(BlockTags.WOLVES_SPAWNABLE_ON) && isBrightEnoughToSpawn`.
pub fn check_wolf_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.below_is_wolves_spawnable_on && is_bright_enough_to_spawn(env)
}

/// MC `ZombifiedPiglin::checkZombifiedPiglinSpawnRules`:
///
/// ```java
/// return levelaccessor.getDifficulty() != Difficulty.PEACEFUL
///     && !levelaccessor.getBlockState(blockpos.below()).is(Blocks.NETHER_WART_BLOCK);
/// ```
pub fn check_zombified_piglin_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.difficulty != Difficulty::Peaceful && !env.below_is_nether_wart_block
}

/// MC `MagmaCube::checkMagmaCubeSpawnRules`:
/// `getDifficulty() != Difficulty.PEACEFUL`.
pub fn check_magma_cube_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.difficulty != Difficulty::Peaceful
}

/// MC `MushroomCow::checkMushroomSpawnRules`:
/// `below.is(BlockTags.MOOSHROOMS_SPAWNABLE_ON) && isBrightEnoughToSpawn`.
pub fn check_mushroom_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.below_is_mooshrooms_spawnable_on && is_bright_enough_to_spawn(env)
}

/// MC `Ocelot::checkOcelotSpawnRules`: `randomsource.nextInt(3) != 0`
/// (1/3 of ocelot spawn attempts are discarded).
pub fn check_ocelot_spawn_rules(
    _entity_type: EntityType,
    _env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    rng.next_int(3) != 0
}

/// MC `Parrot::checkParrotSpawnRules`:
/// `below.is(BlockTags.PARROTS_SPAWNABLE_ON) && isBrightEnoughToSpawn`.
pub fn check_parrot_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.below_is_parrots_spawnable_on && is_bright_enough_to_spawn(env)
}

/// MC `Fox::checkFoxSpawnRules`:
/// `below.is(BlockTags.FOXES_SPAWNABLE_ON) && isBrightEnoughToSpawn`.
pub fn check_fox_spawn_rules(
    _entity_type: EntityType,
    env: &SpawnEnv,
    _rng: &mut dyn SpawnRandom,
) -> bool {
    env.below_is_foxes_spawnable_on && is_bright_enough_to_spawn(env)
}

// ---------------------------------------------------------------------------
// Placement registry — MC `SpawnPlacements` static bootstrap
// ---------------------------------------------------------------------------

/// Function-pointer type of every predicate above.
pub type SpawnPredicateFn = fn(EntityType, &SpawnEnv, &mut dyn SpawnRandom) -> bool;

/// MC `SpawnPlacements.Data` record: `(heightMap, placement, predicate)`.
#[derive(Clone, Copy)]
pub struct SpawnPlacement {
    /// `Heightmap.Types` used to pick the spawn candidate Y.
    pub heightmap: HeightmapType,
    /// Surface gate (`SpawnPlacementTypes`).
    pub placement: SpawnPlacementType,
    /// The `SpawnPredicate` identity.
    pub predicate: SpawnPredicateFn,
}

impl SpawnPlacement {
    const fn new(
        heightmap: HeightmapType,
        placement: SpawnPlacementType,
        predicate: SpawnPredicateFn,
    ) -> Self {
        Self {
            heightmap,
            placement,
            predicate,
        }
    }
}

/// MC `SpawnPlacements` static initializer (exact registration order).
/// `DATA_BY_TYPE` in Java; 82 entries.
static PLACEMENTS: &[(EntityType, SpawnPlacement)] = &[
    // ── Water creatures ──
    (
        EntityType::Axolotl,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_axolotl_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Cod,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_surface_water_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Dolphin,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_surface_ageable_water_creature_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Drowned,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_drowned_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Guardian,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_guardian_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Pufferfish,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_surface_water_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Salmon,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_surface_water_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Squid,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_surface_ageable_water_creature_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::TropicalFish,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_tropical_fish_spawn_rules as SpawnPredicateFn,
        ),
    ),
    // ── Land mobs ──
    (
        EntityType::Armadillo,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_armadillo_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Bat,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_bat_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Blaze,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_any_light_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Bogged,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Breeze,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_any_light_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Camel,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_camel_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::CamelHusk,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_surface_monsters_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::CaveSpider,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Chicken,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Cow,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Creeper,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Donkey,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Enderman,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Endermite,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_endermite_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::EnderDragon,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_mob_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Frog,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_frog_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Ghast,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_ghast_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::HappyGhast,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Giant,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::GlowSquid,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_glow_squid_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Goat,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_goat_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Horse,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Husk,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_surface_monsters_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::IronGolem,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_mob_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Llama,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::MagmaCube,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_magma_cube_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Mooshroom,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_mushroom_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Mule,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Nautilus,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_nautilus_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Ocelot,
        SpawnPlacement::new(
            HeightmapType::MotionBlocking,
            SpawnPlacementType::OnGround,
            check_ocelot_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Parrot,
        SpawnPlacement::new(
            HeightmapType::MotionBlocking,
            SpawnPlacementType::OnGround,
            check_parrot_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Pig,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Hoglin,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_hoglin_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Piglin,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_piglin_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Pillager,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_patrolling_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::PolarBear,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_polar_bear_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Rabbit,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_rabbit_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Sheep,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Silverfish,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_silverfish_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Skeleton,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::SkeletonHorse,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_skeleton_horse_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Slime,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_slime_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::SnowGolem,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_mob_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Spider,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Stray,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_stray_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Parched,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_surface_monsters_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Strider,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InLava,
            check_strider_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Turtle,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_turtle_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Villager,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_mob_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Witch,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Wither,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::WitherSkeleton,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Wolf,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_wolf_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Zoglin,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_any_light_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Creaking,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Zombie,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::ZombieHorse,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::ZombifiedPiglin,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_zombified_piglin_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::ZombieVillager,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Cat,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::ElderGuardian,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::InWater,
            check_guardian_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Evoker,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::NoRestrictions,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Fox,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::NoRestrictions,
            check_fox_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Illusioner,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::NoRestrictions,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Panda,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::NoRestrictions,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Phantom,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::NoRestrictions,
            check_mob_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Ravager,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Shulker,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::NoRestrictions,
            check_mob_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::TraderLlama,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::NoRestrictions,
            check_animal_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Vex,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::NoRestrictions,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Vindicator,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::NoRestrictions,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::WanderingTrader,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::OnGround,
            check_mob_spawn_rules as SpawnPredicateFn,
        ),
    ),
    (
        EntityType::Warden,
        SpawnPlacement::new(
            HeightmapType::MotionBlockingNoLeaves,
            SpawnPlacementType::NoRestrictions,
            check_monster_spawn_rules as SpawnPredicateFn,
        ),
    ),
];

/// MC `SpawnPlacements.DATA_BY_TYPE.get(type)` — `null` for unregistered
/// types (boats, minecarts, projectiles, villagers' breeding spawns, bees,
/// sniffer, etc. — those have no natural-spawn placement).
pub fn placement(t: EntityType) -> Option<&'static SpawnPlacement> {
    PLACEMENTS
        .iter()
        .find(|(ty, _)| *ty == t)
        .map(|(_, data)| data)
}

/// MC `SpawnPlacements.getPlacementType` — `NO_RESTRICTIONS` for
/// unregistered types.
pub fn placement_type(t: EntityType) -> SpawnPlacementType {
    placement(t)
        .map(|d| d.placement)
        .unwrap_or(SpawnPlacementType::NoRestrictions)
}

/// MC `SpawnPlacements.getHeightmapType` — `MOTION_BLOCKING_NO_LEAVES` for
/// unregistered types (and for `null`).
pub fn heightmap_type(t: EntityType) -> HeightmapType {
    placement(t)
        .map(|d| d.heightmap)
        .unwrap_or(HeightmapType::MotionBlockingNoLeaves)
}

/// MC `SpawnPlacements.isSpawnPositionOk` — the placement-type gate.
pub fn is_spawn_position_ok(t: EntityType, env: &SpawnEnv) -> bool {
    placement_type(t).is_spawn_position_ok(env)
}

/// MC `SpawnPlacements.checkSpawnRules` — the predicate gate. Unregistered
/// types pass (MC: `data == null || data.predicate.test(...)`).
pub fn check_spawn_rules(
    t: EntityType,
    env: &SpawnEnv,
    rng: &mut dyn SpawnRandom,
) -> bool {
    match placement(t) {
        Some(data) => (data.predicate)(t, env, rng),
        None => true,
    }
}

/// Full natural-spawn gate: placement-type position check **then** predicate,
/// mirroring MC `NaturalSpawner`'s ordering. `noCollision` (the third gate)
/// requires the live world and is left to the caller.
pub fn check_spawn(t: EntityType, env: &SpawnEnv, rng: &mut dyn SpawnRandom) -> bool {
    is_spawn_position_ok(t, env) && check_spawn_rules(t, env, rng)
}

// ---------------------------------------------------------------------------
// Biome spawn entries — `data/minecraft/worldgen/biome/*.json` (1.21.11)
// ---------------------------------------------------------------------------

/// One `spawners` entry from a biome JSON: `{type, weight, minCount,
/// maxCount}` plus its `MobCategory` group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpawnerEntry {
    pub entity: EntityType,
    pub category: MobCategory,
    pub weight: i32,
    pub min_count: i32,
    pub max_count: i32,
}

impl SpawnerEntry {
    const fn new(
        entity: EntityType,
        category: MobCategory,
        weight: i32,
        min_count: i32,
        max_count: i32,
    ) -> Self {
        Self {
            entity,
            category,
            weight,
            min_count,
            max_count,
        }
    }
}

/// One `spawn_costs` entry: `{energy_budget, charge}`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnCost {
    pub energy_budget: f64,
    pub charge: f64,
}

// Biome table generated from the 65 files in
// `data/minecraft/worldgen/biome/` of the MC 1.21.11 client jar
// (785 spawner entries total; biomes are in filename order and entries keep
// JSON order within each category group: monster, creature, ambient,
// axolotls, underground_water_creature, water_creature, water_ambient, misc).
// Generator note (not shipped): parse each JSON's `spawners` map per
// MobCategory and emit `SpawnerEntry::new(EntityType::<PascalCase(id)>,
// MobCategory::…, weight, minCount, maxCount)`; see the `#[cfg(test)]`
// totals test which pins the parsed counts.
static BIOME_SPAWNERS: &[(&str, &[SpawnerEntry])] = &[
    ("badlands", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Armadillo, MobCategory::Creature, 6, 1, 2),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("bamboo_jungle", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Ocelot, MobCategory::Monster, 2, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Parrot, MobCategory::Creature, 40, 1, 2),
        SpawnerEntry::new(EntityType::Panda, MobCategory::Creature, 80, 1, 2),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("basalt_deltas", &[
        SpawnerEntry::new(EntityType::Ghast, MobCategory::Monster, 40, 1, 1),
        SpawnerEntry::new(EntityType::MagmaCube, MobCategory::Monster, 100, 2, 5),
        SpawnerEntry::new(EntityType::Strider, MobCategory::Creature, 60, 1, 2),
    ]),
    ("beach", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Turtle, MobCategory::Creature, 5, 2, 5),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("birch_forest", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("cherry_grove", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 1, 1, 2),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 2, 2, 6),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 2, 2, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("cold_ocean", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::Squid, MobCategory::WaterCreature, 3, 1, 4),
        SpawnerEntry::new(EntityType::Nautilus, MobCategory::WaterCreature, 2, 1, 1),
        SpawnerEntry::new(EntityType::Cod, MobCategory::WaterAmbient, 15, 3, 6),
        SpawnerEntry::new(EntityType::Salmon, MobCategory::WaterAmbient, 15, 1, 5),
    ]),
    ("crimson_forest", &[
        SpawnerEntry::new(EntityType::ZombifiedPiglin, MobCategory::Monster, 1, 2, 4),
        SpawnerEntry::new(EntityType::Hoglin, MobCategory::Monster, 9, 3, 4),
        SpawnerEntry::new(EntityType::Piglin, MobCategory::Monster, 5, 3, 4),
        SpawnerEntry::new(EntityType::Strider, MobCategory::Creature, 60, 1, 2),
    ]),
    ("dark_forest", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("deep_cold_ocean", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::Squid, MobCategory::WaterCreature, 3, 1, 4),
        SpawnerEntry::new(EntityType::Nautilus, MobCategory::WaterCreature, 2, 1, 1),
        SpawnerEntry::new(EntityType::Cod, MobCategory::WaterAmbient, 15, 3, 6),
        SpawnerEntry::new(EntityType::Salmon, MobCategory::WaterAmbient, 15, 1, 5),
    ]),
    ("deep_dark", &[]),
    ("deep_frozen_ocean", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::PolarBear, MobCategory::Creature, 1, 1, 2),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::Squid, MobCategory::WaterCreature, 1, 1, 4),
        SpawnerEntry::new(EntityType::Nautilus, MobCategory::WaterCreature, 2, 1, 1),
        SpawnerEntry::new(EntityType::Salmon, MobCategory::WaterAmbient, 15, 1, 5),
    ]),
    ("deep_lukewarm_ocean", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::Squid, MobCategory::WaterCreature, 8, 1, 4),
        SpawnerEntry::new(EntityType::Dolphin, MobCategory::WaterCreature, 2, 1, 2),
        SpawnerEntry::new(EntityType::Nautilus, MobCategory::WaterCreature, 5, 1, 1),
        SpawnerEntry::new(EntityType::Cod, MobCategory::WaterAmbient, 8, 3, 6),
        SpawnerEntry::new(EntityType::Pufferfish, MobCategory::WaterAmbient, 5, 1, 3),
        SpawnerEntry::new(EntityType::TropicalFish, MobCategory::WaterAmbient, 25, 8, 8),
    ]),
    ("deep_ocean", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::Squid, MobCategory::WaterCreature, 1, 1, 4),
        SpawnerEntry::new(EntityType::Dolphin, MobCategory::WaterCreature, 1, 1, 2),
        SpawnerEntry::new(EntityType::Nautilus, MobCategory::WaterCreature, 5, 1, 1),
        SpawnerEntry::new(EntityType::Cod, MobCategory::WaterAmbient, 10, 3, 6),
    ]),
    ("desert", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 19, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 1, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 50, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Husk, MobCategory::Monster, 80, 4, 4),
        SpawnerEntry::new(EntityType::Parched, MobCategory::Monster, 50, 4, 4),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 12, 2, 3),
        SpawnerEntry::new(EntityType::Camel, MobCategory::Creature, 1, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("dripstone_caves", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("end_barrens", &[
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 4, 4),
    ]),
    ("end_highlands", &[
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 4, 4),
    ]),
    ("end_midlands", &[
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 4, 4),
    ]),
    ("eroded_badlands", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Armadillo, MobCategory::Creature, 6, 1, 2),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("flower_forest", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 4, 2, 3),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("forest", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Wolf, MobCategory::Creature, 5, 4, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("frozen_ocean", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::PolarBear, MobCategory::Creature, 1, 1, 2),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::Squid, MobCategory::WaterCreature, 1, 1, 4),
        SpawnerEntry::new(EntityType::Nautilus, MobCategory::WaterCreature, 2, 1, 1),
        SpawnerEntry::new(EntityType::Salmon, MobCategory::WaterAmbient, 15, 1, 5),
    ]),
    ("frozen_peaks", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Goat, MobCategory::Creature, 5, 1, 3),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("frozen_river", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 1, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::Squid, MobCategory::WaterCreature, 2, 1, 4),
        SpawnerEntry::new(EntityType::Salmon, MobCategory::WaterAmbient, 5, 1, 5),
    ]),
    ("grove", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Wolf, MobCategory::Creature, 1, 1, 1),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 8, 2, 3),
        SpawnerEntry::new(EntityType::Fox, MobCategory::Creature, 4, 2, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("ice_spikes", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 20, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Stray, MobCategory::Monster, 80, 4, 4),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 10, 2, 3),
        SpawnerEntry::new(EntityType::PolarBear, MobCategory::Creature, 1, 1, 2),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("jagged_peaks", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Goat, MobCategory::Creature, 5, 1, 3),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("jungle", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Ocelot, MobCategory::Monster, 2, 1, 3),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Parrot, MobCategory::Creature, 40, 1, 2),
        SpawnerEntry::new(EntityType::Panda, MobCategory::Creature, 1, 1, 2),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("lukewarm_ocean", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::Squid, MobCategory::WaterCreature, 10, 1, 2),
        SpawnerEntry::new(EntityType::Dolphin, MobCategory::WaterCreature, 2, 1, 2),
        SpawnerEntry::new(EntityType::Nautilus, MobCategory::WaterCreature, 5, 1, 1),
        SpawnerEntry::new(EntityType::Cod, MobCategory::WaterAmbient, 15, 3, 6),
        SpawnerEntry::new(EntityType::Pufferfish, MobCategory::WaterAmbient, 5, 1, 3),
        SpawnerEntry::new(EntityType::TropicalFish, MobCategory::WaterAmbient, 25, 8, 8),
    ]),
    ("lush_caves", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::Axolotl, MobCategory::Axolotls, 10, 4, 6),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::TropicalFish, MobCategory::WaterAmbient, 25, 8, 8),
    ]),
    ("mangrove_swamp", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 70, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 1, 1, 1),
        SpawnerEntry::new(EntityType::Bogged, MobCategory::Monster, 30, 4, 4),
        SpawnerEntry::new(EntityType::Frog, MobCategory::Creature, 10, 2, 5),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::TropicalFish, MobCategory::WaterAmbient, 25, 8, 8),
    ]),
    ("meadow", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Donkey, MobCategory::Creature, 1, 1, 2),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 2, 2, 6),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 2, 2, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("mushroom_fields", &[
        SpawnerEntry::new(EntityType::Mooshroom, MobCategory::Creature, 8, 4, 8),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("nether_wastes", &[
        SpawnerEntry::new(EntityType::Ghast, MobCategory::Monster, 50, 4, 4),
        SpawnerEntry::new(EntityType::ZombifiedPiglin, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::MagmaCube, MobCategory::Monster, 2, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 1, 4, 4),
        SpawnerEntry::new(EntityType::Piglin, MobCategory::Monster, 15, 4, 4),
        SpawnerEntry::new(EntityType::Strider, MobCategory::Creature, 60, 1, 2),
    ]),
    ("ocean", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::Squid, MobCategory::WaterCreature, 1, 1, 4),
        SpawnerEntry::new(EntityType::Dolphin, MobCategory::WaterCreature, 1, 1, 2),
        SpawnerEntry::new(EntityType::Nautilus, MobCategory::WaterCreature, 5, 1, 1),
        SpawnerEntry::new(EntityType::Cod, MobCategory::WaterAmbient, 10, 3, 6),
    ]),
    ("old_growth_birch_forest", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("old_growth_pine_taiga", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 25, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Wolf, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 4, 2, 3),
        SpawnerEntry::new(EntityType::Fox, MobCategory::Creature, 8, 2, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("old_growth_spruce_taiga", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Wolf, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 4, 2, 3),
        SpawnerEntry::new(EntityType::Fox, MobCategory::Creature, 8, 2, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("pale_garden", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("plains", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 90, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::ZombieHorse, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Horse, MobCategory::Creature, 5, 2, 6),
        SpawnerEntry::new(EntityType::Donkey, MobCategory::Creature, 1, 1, 3),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("river", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 100, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::Squid, MobCategory::WaterCreature, 2, 1, 4),
        SpawnerEntry::new(EntityType::Salmon, MobCategory::WaterAmbient, 5, 1, 5),
    ]),
    ("savanna", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 90, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::ZombieHorse, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Horse, MobCategory::Creature, 1, 2, 6),
        SpawnerEntry::new(EntityType::Donkey, MobCategory::Creature, 1, 1, 1),
        SpawnerEntry::new(EntityType::Armadillo, MobCategory::Creature, 10, 2, 3),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("savanna_plateau", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 90, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::ZombieHorse, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Horse, MobCategory::Creature, 1, 2, 6),
        SpawnerEntry::new(EntityType::Donkey, MobCategory::Creature, 1, 1, 1),
        SpawnerEntry::new(EntityType::Armadillo, MobCategory::Creature, 10, 2, 3),
        SpawnerEntry::new(EntityType::Llama, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Wolf, MobCategory::Creature, 8, 4, 8),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("small_end_islands", &[
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 4, 4),
    ]),
    ("snowy_beach", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("snowy_plains", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 90, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::ZombieHorse, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 20, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Stray, MobCategory::Monster, 80, 4, 4),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 10, 2, 3),
        SpawnerEntry::new(EntityType::PolarBear, MobCategory::Creature, 1, 1, 2),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("snowy_slopes", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 4, 2, 3),
        SpawnerEntry::new(EntityType::Goat, MobCategory::Creature, 5, 1, 3),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("snowy_taiga", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Wolf, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 4, 2, 3),
        SpawnerEntry::new(EntityType::Fox, MobCategory::Creature, 8, 2, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("soul_sand_valley", &[
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 20, 5, 5),
        SpawnerEntry::new(EntityType::Ghast, MobCategory::Monster, 50, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 1, 4, 4),
        SpawnerEntry::new(EntityType::Strider, MobCategory::Creature, 60, 1, 2),
    ]),
    ("sparse_jungle", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Wolf, MobCategory::Creature, 8, 2, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("stony_peaks", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("stony_shore", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("sunflower_plains", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 90, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::ZombieHorse, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Horse, MobCategory::Creature, 5, 2, 6),
        SpawnerEntry::new(EntityType::Donkey, MobCategory::Creature, 1, 1, 3),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("swamp", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 70, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 1, 1, 1),
        SpawnerEntry::new(EntityType::Bogged, MobCategory::Monster, 30, 4, 4),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Frog, MobCategory::Creature, 10, 2, 5),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("taiga", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Wolf, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Rabbit, MobCategory::Creature, 4, 2, 3),
        SpawnerEntry::new(EntityType::Fox, MobCategory::Creature, 8, 2, 4),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("the_end", &[
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 4, 4),
    ]),
    ("the_void", &[]),
    ("warm_ocean", &[
        SpawnerEntry::new(EntityType::Drowned, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
        SpawnerEntry::new(EntityType::Nautilus, MobCategory::WaterCreature, 5, 1, 1),
        SpawnerEntry::new(EntityType::Squid, MobCategory::WaterCreature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Dolphin, MobCategory::WaterCreature, 2, 1, 2),
        SpawnerEntry::new(EntityType::Pufferfish, MobCategory::WaterAmbient, 15, 1, 3),
        SpawnerEntry::new(EntityType::TropicalFish, MobCategory::WaterAmbient, 25, 8, 8),
    ]),
    ("warped_forest", &[
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 1, 4, 4),
        SpawnerEntry::new(EntityType::Strider, MobCategory::Creature, 60, 1, 2),
    ]),
    ("windswept_forest", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Llama, MobCategory::Creature, 5, 4, 6),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("windswept_gravelly_hills", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Llama, MobCategory::Creature, 5, 4, 6),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("windswept_hills", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Llama, MobCategory::Creature, 5, 4, 6),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("windswept_savanna", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 90, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::ZombieHorse, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Horse, MobCategory::Creature, 1, 2, 6),
        SpawnerEntry::new(EntityType::Donkey, MobCategory::Creature, 1, 1, 1),
        SpawnerEntry::new(EntityType::Armadillo, MobCategory::Creature, 10, 2, 3),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
    ("wooded_badlands", &[
        SpawnerEntry::new(EntityType::Spider, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Zombie, MobCategory::Monster, 95, 4, 4),
        SpawnerEntry::new(EntityType::ZombieVillager, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Creeper, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Slime, MobCategory::Monster, 100, 4, 4),
        SpawnerEntry::new(EntityType::Enderman, MobCategory::Monster, 10, 1, 4),
        SpawnerEntry::new(EntityType::Witch, MobCategory::Monster, 5, 1, 1),
        SpawnerEntry::new(EntityType::Sheep, MobCategory::Creature, 12, 4, 4),
        SpawnerEntry::new(EntityType::Pig, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Chicken, MobCategory::Creature, 10, 4, 4),
        SpawnerEntry::new(EntityType::Cow, MobCategory::Creature, 8, 4, 4),
        SpawnerEntry::new(EntityType::Armadillo, MobCategory::Creature, 6, 1, 2),
        SpawnerEntry::new(EntityType::Wolf, MobCategory::Creature, 2, 4, 8),
        SpawnerEntry::new(EntityType::Bat, MobCategory::Ambient, 10, 8, 8),
        SpawnerEntry::new(EntityType::GlowSquid, MobCategory::UndergroundWaterCreature, 10, 4, 6),
    ]),
];

/// `spawn_costs` from the same datapack (biome, entity, energy_budget, charge).
static SPAWN_COSTS: &[(&str, EntityType, f64, f64)] = &[
    ("soul_sand_valley", EntityType::Enderman, 0.15, 0.7),
    ("soul_sand_valley", EntityType::Ghast, 0.15, 0.7),
    ("soul_sand_valley", EntityType::Skeleton, 0.15, 0.7),
    ("soul_sand_valley", EntityType::Strider, 0.15, 0.7),
    ("warped_forest", EntityType::Enderman, 0.12, 1.0),
];

/// MC default `creatureSpawnProbability` (`MobSpawnSettings` — no biome in
/// 1.21.11 uses another value than the overrides below).
pub const DEFAULT_CREATURE_SPAWN_PROBABILITY: f32 = 0.1;

/// `creature_spawn_probability` overrides from the biome datapack.
static CREATURE_SPAWN_PROBABILITIES: &[(&str, f32)] = &[
    ("badlands", 0.03),
    ("eroded_badlands", 0.03),
    ("ice_spikes", 0.07),
    ("snowy_plains", 0.07),
    ("wooded_badlands", 0.04),
];

fn strip_namespace(biome_id: &str) -> &str {
    biome_id.strip_prefix("minecraft:").unwrap_or(biome_id)
}

/// All `spawners` entries of a biome (all categories interleaved in the
/// order listed above; each entry carries its [`MobCategory`]).
/// Accepts `"plains"` or `"minecraft:plains"`. Unknown biomes return `&[]`.
pub fn biome_spawners(biome_id: &str) -> &'static [SpawnerEntry] {
    let id = strip_namespace(biome_id);
    BIOME_SPAWNERS
        .iter()
        .find(|(name, _)| *name == id)
        .map(|(_, entries)| *entries)
        .unwrap_or(&[])
}

/// The entries of one `MobCategory` within a biome.
pub fn biome_spawners_for_category(
    biome_id: &str,
    category: MobCategory,
) -> impl Iterator<Item = &'static SpawnerEntry> {
    biome_spawners(biome_id)
        .iter()
        .filter(move |e| e.category == category)
}

// ---------------------------------------------------------------------------
// Structure spawn overrides — MC `StructureSpawnOverride` usage in the
// natural spawner (`NetherFortressStructure.FORTRESS_ENEMIES`)
// ---------------------------------------------------------------------------

/// MC `NetherFortressStructure.FORTRESS_ENEMIES` (1.21.11): the weighted
/// MONSTER spawn table `NaturalSpawner.mobsAt` substitutes for the biome
/// table inside nether-fortress bounds. Weights and counts match the Java
/// `WeightedList.builder()` exactly:
/// blaze 2–3 w10, zombified piglin 4–4 w5, wither skeleton 5–5 w8,
/// skeleton 5–5 w2, magma cube 4–4 w3.
pub static FORTRESS_ENEMIES: &[SpawnerEntry] = &[
    SpawnerEntry::new(EntityType::Blaze, MobCategory::Monster, 10, 2, 3),
    SpawnerEntry::new(EntityType::ZombifiedPiglin, MobCategory::Monster, 5, 4, 4),
    SpawnerEntry::new(EntityType::WitherSkeleton, MobCategory::Monster, 8, 5, 5),
    SpawnerEntry::new(EntityType::Skeleton, MobCategory::Monster, 2, 5, 5),
    SpawnerEntry::new(EntityType::MagmaCube, MobCategory::Monster, 3, 4, 4),
];

/// MC `NaturalSpawner.isInNetherFortressBounds` — the `mobsAt` override
/// gate. All three conditions must hold: MONSTER category, the block below
/// the position is `minecraft:nether_bricks`, and the fortress structure
/// has a piece at the position (`StructureManager.getStructureAt(...).isValid()`).
///
/// The engine has no nether-bricks block id in its registry and no structure
/// manager, so callers always pass `false` for the second and third
/// conditions and the override never engages; the gate is kept so the
/// natural spawner stays structurally 1:1 with the Java.
pub fn is_in_nether_fortress_bounds(
    category: MobCategory,
    below_is_nether_bricks: bool,
    fortress_piece_valid: bool,
) -> bool {
    category == MobCategory::Monster && below_is_nether_bricks && fortress_piece_valid
}

/// MC `Biome.getMobSettings().getSpawnCost(entityType)` — `spawn_costs` from
/// the biome JSON (`None` = no cost, i.e. the usual case).
pub fn spawn_cost(biome_id: &str, entity: EntityType) -> Option<SpawnCost> {
    let id = strip_namespace(biome_id);
    SPAWN_COSTS
        .iter()
        .find(|(name, ty, _, _)| *name == id && *ty == entity)
        .map(|(_, _, energy_budget, charge)| SpawnCost {
            energy_budget: *energy_budget,
            charge: *charge,
        })
}

/// MC `MobSpawnSettings.getCreatureProbability()` for a biome — the datapack
/// `creature_spawn_probability` (default 0.1) used by
/// `NaturalSpawner.spawnMobsForChunkGeneration`.
pub fn creature_spawn_probability(biome_id: &str) -> f32 {
    let id = strip_namespace(biome_id);
    CREATURE_SPAWN_PROBABILITIES
        .iter()
        .find(|(name, _)| *name == id)
        .map(|(_, p)| *p)
        .unwrap_or(DEFAULT_CREATURE_SPAWN_PROBABILITY)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RNG whose draws are pre-scripted, so the exact MC random gates can be
    /// pinned (like `ScriptedRng` in `persistence.rs`).
    struct ScriptedRng {
        ints: Vec<i32>,
        floats: Vec<f32>,
        bools: Vec<bool>,
    }

    impl ScriptedRng {
        fn new(ints: &[i32], floats: &[f32], bools: &[bool]) -> Self {
            Self {
                ints: ints.to_vec(),
                floats: floats.to_vec(),
                bools: bools.to_vec(),
            }
        }
    }

    fn ints(v: &[i32]) -> ScriptedRng {
        ScriptedRng::new(v, &[], &[])
    }

    impl SpawnRandom for ScriptedRng {
        fn next_int(&mut self, _bound: i32) -> i32 {
            assert!(!self.ints.is_empty(), "int script exhausted");
            self.ints.remove(0)
        }

        fn next_float(&mut self) -> f32 {
            assert!(!self.floats.is_empty(), "float script exhausted");
            self.floats.remove(0)
        }

        fn next_boolean(&mut self) -> bool {
            assert!(!self.bools.is_empty(), "bool script exhausted");
            self.bools.remove(0)
        }
    }

    /// Dark overworld position with a valid, empty spawn space — the
    /// baseline a natural monster spawn needs.
    fn dark_overworld(y: i32) -> SpawnEnv {
        let mut env = SpawnEnv::overworld(y);
        env.sky_light = 0;
        env.block_light = 0;
        env.raw_brightness = 0;
        env.max_local_raw_brightness = 0;
        env.max_local_raw_brightness_thunder = 0;
        env.below_is_valid_spawn = true;
        env.pos_block = SpawnEnv::empty_block();
        env.above_block = SpawnEnv::empty_block();
        env
    }

    // ── Placement table ──────────────────────────────────────────────────

    #[test]
    fn placement_table_matches_mc_bootstrap() {
        // SpawnPlacements.java static initializer has exactly 82 registers.
        assert_eq!(PLACEMENTS.len(), 82);
        // No duplicate registrations (MC throws on duplicates).
        for (i, (a, _)) in PLACEMENTS.iter().enumerate() {
            for (b, _) in &PLACEMENTS[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    /// Invoke the predicate stored for `t` (pins predicate identity by
    /// behavior rather than function-pointer equality, which Rust warns
    /// against comparing).
    fn pred(t: EntityType, env: &SpawnEnv, rng: &mut dyn SpawnRandom) -> bool {
        (placement(t).unwrap().predicate)(t, env, rng)
    }

    #[test]
    fn placement_spot_checks() {
        let zombie = placement(EntityType::Zombie).unwrap();
        assert_eq!(zombie.heightmap, HeightmapType::MotionBlockingNoLeaves);
        assert_eq!(zombie.placement, SpawnPlacementType::OnGround);
        // Zombie predicate is Monster::checkMonsterSpawnRules: darkness gate
        // + peaceful gate.
        assert!(pred(EntityType::Zombie, &dark_overworld(64), &mut ints(&[0, 7])));
        let mut peaceful = dark_overworld(64);
        peaceful.difficulty = Difficulty::Peaceful;
        assert!(!pred(EntityType::Zombie, &peaceful, &mut ints(&[])));

        // Husk + parched are checkSurfaceMonstersSpawnRules: need open sky.
        assert!(!pred(EntityType::Husk, &dark_overworld(64), &mut ints(&[0, 7])));
        assert!(!pred(EntityType::Parched, &dark_overworld(64), &mut ints(&[0, 7])));
        let mut open = dark_overworld(64);
        open.can_see_sky = true;
        assert!(pred(EntityType::Husk, &open, &mut ints(&[0, 7])));
        assert!(pred(EntityType::Parched, &open, &mut ints(&[0, 7])));
        // Camel husk shares the surface predicate.
        assert!(!pred(EntityType::CamelHusk, &dark_overworld(64), &mut ints(&[0, 7])));

        // Ocelot + parrot use MOTION_BLOCKING (spawnable on leaves).
        assert_eq!(
            placement(EntityType::Ocelot).unwrap().heightmap,
            HeightmapType::MotionBlocking
        );
        assert_eq!(
            placement(EntityType::Parrot).unwrap().heightmap,
            HeightmapType::MotionBlocking
        );
        // Water placements.
        assert_eq!(
            placement(EntityType::Drowned).unwrap().placement,
            SpawnPlacementType::InWater
        );
        // Elder guardian shares Guardian::checkGuardianSpawnRules (1/20 roll
        // + water gates).
        let mut guardian_env = SpawnEnv::overworld(40);
        guardian_env.fluid_at_is_water = true;
        guardian_env.below_is_water = true;
        guardian_env.can_see_sky_from_below_water = true;
        assert!(pred(EntityType::ElderGuardian, &guardian_env, &mut ints(&[0])));
        assert!(!pred(EntityType::ElderGuardian, &guardian_env, &mut ints(&[1])));
        // Tropical fish: its custom any-height biome gate.
        let mut fish_env = SpawnEnv::overworld(20);
        fish_env.below_is_water = true;
        fish_env.above_is_water_block = true;
        fish_env.biome_allows_tropical_fish_any_height = true;
        assert!(pred(EntityType::TropicalFish, &fish_env, &mut ints(&[])));
        // The only IN_LAVA registration.
        assert_eq!(
            placement(EntityType::Strider).unwrap().placement,
            SpawnPlacementType::InLava
        );
        // NO_RESTRICTIONS registrations keep their predicate identity.
        let evoker = placement(EntityType::Evoker).unwrap();
        assert_eq!(evoker.placement, SpawnPlacementType::NoRestrictions);
        // Evoker predicate = monster rules (peaceful gate applies).
        assert!(!pred(EntityType::Evoker, &peaceful, &mut ints(&[])));
        assert!(pred(EntityType::Evoker, &dark_overworld(64), &mut ints(&[0, 7])));
        let phantom = placement(EntityType::Phantom).unwrap();
        assert_eq!(phantom.placement, SpawnPlacementType::NoRestrictions);
        // Phantom predicate = Mob::checkMobSpawnRules (no light gate at all).
        let mut bright = SpawnEnv::overworld(64);
        bright.below_is_valid_spawn = true;
        assert!(pred(EntityType::Phantom, &bright, &mut ints(&[])));

        // Custom predicates: slime chunk branch, mooshroom tag, zombified
        // piglin wart-block rule.
        let mut slime_env = SpawnEnv::overworld(39);
        slime_env.is_world_gen_level = true;
        slime_env.is_slime_chunk = true;
        slime_env.below_is_valid_spawn = true;
        assert!(pred(EntityType::Slime, &slime_env, &mut ints(&[0])));
        let mut shroom_env = SpawnEnv::overworld(64);
        shroom_env.below_is_mooshrooms_spawnable_on = true;
        shroom_env.raw_brightness = 9;
        assert!(pred(EntityType::Mooshroom, &shroom_env, &mut ints(&[])));
        shroom_env.below_is_mooshrooms_spawnable_on = false;
        assert!(!pred(EntityType::Mooshroom, &shroom_env, &mut ints(&[])));
        // Zombified piglin: no darkness needed, peaceful still blocks.
        assert!(pred(EntityType::ZombifiedPiglin, &bright, &mut ints(&[])));
        assert!(!pred(EntityType::ZombifiedPiglin, &peaceful, &mut ints(&[])));
    }

    #[test]
    fn unregistered_types_use_mc_defaults() {
        // MC: DATA_BY_TYPE.get(...) == null for boats, projectiles, bees...
        assert!(placement(EntityType::Player).is_none());
        assert!(placement(EntityType::Bee).is_none());
        assert!(placement(EntityType::Sniffer).is_none());
        // getPlacementType default = NO_RESTRICTIONS.
        assert_eq!(
            placement_type(EntityType::Player),
            SpawnPlacementType::NoRestrictions
        );
        // getHeightmapType default = MOTION_BLOCKING_NO_LEAVES.
        assert_eq!(
            heightmap_type(EntityType::Arrow),
            HeightmapType::MotionBlockingNoLeaves
        );
        // checkSpawnRules: data == null → true.
        let env = SpawnEnv::overworld(64);
        assert!(check_spawn_rules(
            EntityType::Bee,
            &env,
            &mut ints(&[])
        ));
    }

    // ── Monster light gates ──────────────────────────────────────────────

    #[test]
    fn zombie_spawns_in_dark_not_in_light() {
        let env = dark_overworld(64);
        // isDarkEnoughToSpawn: nextInt(32)=0 (sky 0 is not > 0), then
        // monsterSpawnLightTest uniform 0..7 samples nextInt(8)=7 → 0 <= 7.
        assert!(check_spawn(
            EntityType::Zombie,
            &env,
            &mut ints(&[0, 7])
        ));

        let mut bright = dark_overworld(64);
        bright.max_local_raw_brightness = 15;
        bright.raw_brightness = 15;
        // Sample is 0 → 15 <= 0 fails.
        assert!(!check_spawn(
            EntityType::Zombie,
            &bright,
            &mut ints(&[0, 0])
        ));
    }

    #[test]
    fn darkness_gate_respects_block_light_limit() {
        // Nether-like dimension: monster_spawn_block_light_limit = 15 →
        // the block-light check `i < 15 && ...` is skipped entirely.
        let mut env = dark_overworld(40);
        env.monster_spawn_block_light_limit = 15;
        env.block_light = 15;
        assert!(is_dark_enough_to_spawn(&env, &mut ints(&[0, 7])));

        // Overworld (limit 0): block light 1 > 0 fails before the sampling.
        let mut env2 = dark_overworld(40);
        env2.block_light = 1;
        // Only the first draw is consumed.
        assert!(!is_dark_enough_to_spawn(&env2, &mut ints(&[0])));
    }

    #[test]
    fn darkness_gate_uses_thunder_brightness() {
        let mut env = dark_overworld(64);
        env.max_local_raw_brightness = 7;
        env.max_local_raw_brightness_thunder = 8;
        env.is_thundering = false;
        assert!(is_dark_enough_to_spawn(&env, &mut ints(&[0, 7]))); // 7 <= 7
        env.is_thundering = true;
        assert!(!is_dark_enough_to_spawn(&env, &mut ints(&[0, 7]))); // 8 <= 7 fails
    }

    #[test]
    fn surface_monsters_require_open_sky() {
        let env = dark_overworld(64); // can_see_sky = false
        assert!(!check_spawn_rules(
            EntityType::Husk,
            &env,
            &mut ints(&[0, 7])
        ));
        let mut open = dark_overworld(64);
        open.can_see_sky = true;
        assert!(check_spawn_rules(
            EntityType::Husk,
            &open,
            &mut ints(&[0, 7])
        ));
        // Spawner reason bypasses the sky check.
        let mut spawner = dark_overworld(64);
        spawner.reason = EntitySpawnReason::Spawner;
        assert!(check_spawn_rules(
            EntityType::Husk,
            &spawner,
            &mut ints(&[0, 7])
        ));
    }

    #[test]
    fn peaceful_blocks_monsters_but_not_animals() {
        let mut env = dark_overworld(64);
        env.difficulty = Difficulty::Peaceful;
        assert!(!check_spawn_rules(
            EntityType::Zombie,
            &env,
            &mut ints(&[])
        ));
        // checkAnyLightMonsterSpawnRules (blaze) also fails on peaceful.
        assert!(!check_spawn_rules(
            EntityType::Blaze,
            &env,
            &mut ints(&[])
        ));
        let mut bright = SpawnEnv::overworld(64);
        bright.difficulty = Difficulty::Peaceful;
        bright.below_is_animal_spawnable_on = true;
        bright.raw_brightness = 9;
        assert!(check_spawn_rules(
            EntityType::Cow,
            &bright,
            &mut ints(&[])
        ));
    }

    // ── Placement-type gates ─────────────────────────────────────────────

    #[test]
    fn on_ground_position_gate() {
        let env = dark_overworld(64);
        assert!(is_spawn_position_ok(EntityType::Zombie, &env));

        let mut full_block = dark_overworld(64);
        full_block.pos_block.collision_shape_full_block = true;
        assert!(!is_spawn_position_ok(EntityType::Zombie, &full_block));

        let mut outside = dark_overworld(64);
        outside.within_world_border = false;
        assert!(!is_spawn_position_ok(EntityType::Zombie, &outside));

        let mut bad_floor = dark_overworld(64);
        bad_floor.below_is_valid_spawn = false;
        assert!(!is_spawn_position_ok(EntityType::Zombie, &bad_floor));
    }

    #[test]
    fn in_water_position_gate() {
        let mut env = SpawnEnv::overworld(55);
        env.fluid_at_is_water = true;
        assert!(is_spawn_position_ok(EntityType::Cod, &env));
        env.above_is_redstone_conductor = true;
        assert!(!is_spawn_position_ok(EntityType::Cod, &env));
        env.above_is_redstone_conductor = false;
        env.fluid_at_is_water = false;
        assert!(!is_spawn_position_ok(EntityType::Cod, &env));
    }

    #[test]
    fn is_valid_empty_spawn_block_gates() {
        assert!(is_valid_empty_spawn_block(&SpawnEnv::empty_block()));
        let mut b = SpawnEnv::empty_block();
        b.is_signal_source = true;
        assert!(!is_valid_empty_spawn_block(&b));
        let mut b = SpawnEnv::empty_block();
        b.fluid_is_empty = false;
        assert!(!is_valid_empty_spawn_block(&b));
        let mut b = SpawnEnv::empty_block();
        b.prevent_mob_spawning_inside = true;
        assert!(!is_valid_empty_spawn_block(&b));
        let mut b = SpawnEnv::empty_block();
        b.dangerous_to_type = true;
        assert!(!is_valid_empty_spawn_block(&b));
    }

    // ── Animal / land predicates ─────────────────────────────────────────

    #[test]
    fn animal_requires_grass_and_light() {
        let mut env = SpawnEnv::overworld(64);
        env.below_is_animal_spawnable_on = true;
        env.raw_brightness = 9;
        assert!(check_spawn_rules(EntityType::Cow, &env, &mut ints(&[])));
        env.raw_brightness = 8; // `> 8` fails
        assert!(!check_spawn_rules(EntityType::Cow, &env, &mut ints(&[])));
        env.raw_brightness = 9;
        env.below_is_animal_spawnable_on = false;
        assert!(!check_spawn_rules(EntityType::Cow, &env, &mut ints(&[])));
    }

    #[test]
    fn tagged_spawnable_on_predicates() {
        let mut env = SpawnEnv::overworld(64);
        env.raw_brightness = 9;
        // Every tag-gated predicate fails without its tag...
        assert!(!check_spawn_rules(EntityType::Wolf, &env, &mut ints(&[])));
        assert!(!check_spawn_rules(EntityType::Rabbit, &env, &mut ints(&[])));
        assert!(!check_spawn_rules(EntityType::Fox, &env, &mut ints(&[])));
        assert!(!check_spawn_rules(EntityType::Goat, &env, &mut ints(&[])));
        assert!(!check_spawn_rules(EntityType::Frog, &env, &mut ints(&[])));
        assert!(!check_spawn_rules(EntityType::Parrot, &env, &mut ints(&[])));
        assert!(!check_spawn_rules(EntityType::Mooshroom, &env, &mut ints(&[])));
        assert!(!check_spawn_rules(EntityType::Armadillo, &env, &mut ints(&[])));
        assert!(!check_spawn_rules(EntityType::Camel, &env, &mut ints(&[])));
        assert!(!check_spawn_rules(EntityType::Axolotl, &env, &mut ints(&[])));
        // ...and passes with it (brightness gate still applies).
        env.below_is_wolves_spawnable_on = true;
        assert!(check_spawn_rules(EntityType::Wolf, &env, &mut ints(&[])));
        env.below_is_wolves_spawnable_on = false;
        env.below_is_axolotls_spawnable_on = true;
        // Axolotl has no light gate.
        env.raw_brightness = 0;
        assert!(check_spawn_rules(EntityType::Axolotl, &env, &mut ints(&[])));
    }

    #[test]
    fn turtle_needs_sand_near_sea_level() {
        let mut env = SpawnEnv::overworld(66); // sea 63 → y < 67
        env.below_is_sand = true;
        env.raw_brightness = 9;
        assert!(check_spawn_rules(EntityType::Turtle, &env, &mut ints(&[])));
        let mut high = SpawnEnv::overworld(67);
        high.below_is_sand = true;
        high.raw_brightness = 9;
        assert!(!check_spawn_rules(EntityType::Turtle, &high, &mut ints(&[])));
    }

    #[test]
    fn nether_wart_block_rejects_hoglins_piglins() {
        let mut env = SpawnEnv::overworld(64);
        assert!(check_spawn_rules(EntityType::Hoglin, &env, &mut ints(&[])));
        assert!(check_spawn_rules(EntityType::Piglin, &env, &mut ints(&[])));
        env.below_is_nether_wart_block = true;
        assert!(!check_spawn_rules(EntityType::Hoglin, &env, &mut ints(&[])));
        assert!(!check_spawn_rules(EntityType::Piglin, &env, &mut ints(&[])));
        // Zombified piglin additionally needs non-peaceful.
        assert!(!check_spawn_rules(
            EntityType::ZombifiedPiglin,
            &env,
            &mut ints(&[])
        ));
        env.below_is_nether_wart_block = false;
        assert!(check_spawn_rules(
            EntityType::ZombifiedPiglin,
            &env,
            &mut ints(&[])
        ));
        env.difficulty = Difficulty::Peaceful;
        assert!(!check_spawn_rules(
            EntityType::ZombifiedPiglin,
            &env,
            &mut ints(&[])
        ));
    }

    #[test]
    fn patrolling_monster_block_light_gate() {
        let mut env = SpawnEnv::overworld(64);
        env.below_is_valid_spawn = true;
        env.block_light = 9;
        assert!(!check_spawn_rules(
            EntityType::Pillager,
            &env,
            &mut ints(&[])
        ));
        env.block_light = 8; // `> 8` fails → allowed
        assert!(check_spawn_rules(
            EntityType::Pillager,
            &env,
            &mut ints(&[])
        ));
    }

    // ── Water predicates ─────────────────────────────────────────────────

    #[test]
    fn surface_water_animal_band() {
        let mut env = SpawnEnv::overworld(50); // sea 63, band 50..=63
        env.below_is_water = true;
        env.above_is_water_block = true;
        assert!(check_spawn_rules(EntityType::Cod, &env, &mut ints(&[])));
        assert!(check_spawn_rules(EntityType::Squid, &env, &mut ints(&[])));
        assert!(check_spawn_rules(EntityType::Dolphin, &env, &mut ints(&[])));
        env.y = 49;
        assert!(!check_spawn_rules(EntityType::Cod, &env, &mut ints(&[])));
        env.y = 64;
        assert!(!check_spawn_rules(EntityType::Cod, &env, &mut ints(&[])));
    }

    #[test]
    fn nautilus_band_is_deeper() {
        // sea 63 → 38..=58
        let mut env = SpawnEnv::overworld(38);
        env.below_is_water = true;
        env.above_is_water_block = true;
        assert!(check_spawn_rules(EntityType::Nautilus, &env, &mut ints(&[])));
        env.y = 58;
        assert!(check_spawn_rules(EntityType::Nautilus, &env, &mut ints(&[])));
        env.y = 59;
        assert!(!check_spawn_rules(EntityType::Nautilus, &env, &mut ints(&[])));
        env.y = 37;
        assert!(!check_spawn_rules(EntityType::Nautilus, &env, &mut ints(&[])));
    }

    #[test]
    fn glow_squid_needs_dark_deep_water() {
        let mut env = SpawnEnv::overworld(30); // 63 - 33
        env.raw_brightness = 0;
        env.block_at_is_water = true;
        assert!(check_spawn_rules(EntityType::GlowSquid, &env, &mut ints(&[])));
        env.y = 31;
        assert!(!check_spawn_rules(
            EntityType::GlowSquid,
            &env,
            &mut ints(&[])
        ));
        env.y = 30;
        env.raw_brightness = 1;
        assert!(!check_spawn_rules(
            EntityType::GlowSquid,
            &env,
            &mut ints(&[])
        ));
    }

    #[test]
    fn guardian_gate() {
        let mut env = SpawnEnv::overworld(40);
        env.fluid_at_is_water = true;
        env.below_is_water = true;
        env.can_see_sky_from_below_water = true;
        // nextInt(20) == 1 and sky visible → denied.
        assert!(!check_spawn_rules(
            EntityType::Guardian,
            &env,
            &mut ints(&[1])
        ));
        // nextInt(20) == 0 → the 1/20 bypass.
        assert!(check_spawn_rules(
            EntityType::Guardian,
            &env,
            &mut ints(&[0])
        ));
        // No sky from below water → always allowed (non-peaceful).
        env.can_see_sky_from_below_water = false;
        assert!(check_spawn_rules(
            EntityType::Guardian,
            &env,
            &mut ints(&[19])
        ));
        env.difficulty = Difficulty::Peaceful;
        assert!(!check_spawn_rules(
            EntityType::Guardian,
            &env,
            &mut ints(&[0])
        ));
    }

    #[test]
    fn drowned_odds_river_vs_ocean() {
        let base = |y: i32| {
            let mut env = dark_overworld(y);
            env.below_is_water = true;
            env.fluid_at_is_water = true;
            env
        };
        // River biome (MORE_FREQUENT_DROWNED_SPAWNS): 1/15.
        let mut env = base(55);
        env.biome_more_frequent_drowned_spawns = true;
        assert!(check_spawn_rules(
            EntityType::Drowned,
            &env,
            &mut ints(&[0, 0, 0])
        ));
        let mut env = base(55);
        env.biome_more_frequent_drowned_spawns = true;
        assert!(!check_spawn_rules(
            EntityType::Drowned,
            &env,
            &mut ints(&[0, 0, 1])
        ));
        // Ocean: 1/40 plus depth gate (y < sea - 5 = 58).
        assert!(check_spawn_rules(
            EntityType::Drowned,
            &base(57),
            &mut ints(&[0, 0, 0])
        ));
        // Roll succeeds but too shallow → denied.
        assert!(!check_spawn_rules(
            EntityType::Drowned,
            &base(58),
            &mut ints(&[0, 0, 0])
        ));
        // No water below → immediate denial, no draws.
        let mut dry = base(50);
        dry.below_is_water = false;
        assert!(!check_spawn_rules(
            EntityType::Drowned,
            &dry,
            &mut ints(&[])
        ));
    }

    #[test]
    fn tropical_fish_any_height_biome() {
        let mut env = SpawnEnv::overworld(20); // below the surface band
        env.below_is_water = true;
        env.above_is_water_block = true;
        assert!(!check_spawn_rules(
            EntityType::TropicalFish,
            &env,
            &mut ints(&[])
        ));
        env.biome_allows_tropical_fish_any_height = true;
        assert!(check_spawn_rules(
            EntityType::TropicalFish,
            &env,
            &mut ints(&[])
        ));
    }

    // ── Slime ────────────────────────────────────────────────────────────

    #[test]
    fn slime_swamp_surface_branch() {
        let mut env = SpawnEnv::overworld(60); // 50 < y < 70
        env.biome_allows_surface_slime_spawns = true;
        env.surface_slime_spawn_chance = 0.5;
        env.max_local_raw_brightness = 0;
        env.below_is_valid_spawn = true;
        // nextFloat()=0.25 < 0.5, then brightness 0 <= nextInt(8)=7.
        let mut rng = ScriptedRng::new(&[7], &[0.25], &[]);
        assert!(check_spawn_rules(EntityType::Slime, &env, &mut rng));
        // Float roll fails → falls through to chunk branch (not worldgen → false).
        let mut rng = ScriptedRng::new(&[], &[0.9], &[]);
        assert!(!check_spawn_rules(EntityType::Slime, &env, &mut rng));
    }

    #[test]
    fn slime_chunk_branch() {
        let mut env = SpawnEnv::overworld(39);
        env.is_world_gen_level = true;
        env.is_slime_chunk = true;
        env.below_is_valid_spawn = true;
        assert!(check_spawn_rules(EntityType::Slime, &env, &mut ints(&[0])));
        // Non-slime chunk.
        env.is_slime_chunk = false;
        assert!(!check_spawn_rules(EntityType::Slime, &env, &mut ints(&[0])));
        // Not a worldgen level.
        env.is_slime_chunk = true;
        env.is_world_gen_level = false;
        assert!(!check_spawn_rules(EntityType::Slime, &env, &mut ints(&[])));
        // Above y 40.
        env.is_world_gen_level = true;
        env.y = 40;
        assert!(!check_spawn_rules(EntityType::Slime, &env, &mut ints(&[0])));
        // Peaceful.
        env.y = 39;
        env.difficulty = Difficulty::Peaceful;
        assert!(!check_spawn_rules(EntityType::Slime, &env, &mut ints(&[])));
    }

    // ── Misc predicates ──────────────────────────────────────────────────

    #[test]
    fn bat_gates_in_order() {
        let mut env = SpawnEnv::overworld(30);
        env.world_surface_y = 30; // y >= surface → denied with no draws
        assert!(!check_spawn_rules(EntityType::Bat, &env, &mut ints(&[])));

        env.world_surface_y = 63;
        env.below_is_bats_spawnable_on = true;
        env.below_is_valid_spawn = true;
        // nextBoolean() == true → denied without consuming an int.
        let mut rng = ScriptedRng::new(&[], &[], &[true]);
        assert!(!check_spawn_rules(EntityType::Bat, &env, &mut rng));
        // Brightness 3 > nextInt(4)=2 → denied.
        env.max_local_raw_brightness = 3;
        let mut rng = ScriptedRng::new(&[2], &[], &[false]);
        assert!(!check_spawn_rules(EntityType::Bat, &env, &mut rng));
        // Brightness 1 <= 3 → passes to checkMobSpawnRules.
        env.max_local_raw_brightness = 1;
        let mut rng = ScriptedRng::new(&[3], &[], &[false]);
        assert!(check_spawn_rules(EntityType::Bat, &env, &mut rng));
    }

    #[test]
    fn ghast_one_in_twenty() {
        let mut env = SpawnEnv::overworld(64);
        env.below_is_valid_spawn = true;
        assert!(!check_spawn_rules(EntityType::Ghast, &env, &mut ints(&[1])));
        assert!(check_spawn_rules(EntityType::Ghast, &env, &mut ints(&[0])));
        env.difficulty = Difficulty::Peaceful;
        assert!(!check_spawn_rules(EntityType::Ghast, &env, &mut ints(&[])));
    }

    #[test]
    fn ocelot_rejects_one_third() {
        let env = SpawnEnv::overworld(64);
        assert!(!check_spawn_rules(EntityType::Ocelot, &env, &mut ints(&[0])));
        assert!(check_spawn_rules(EntityType::Ocelot, &env, &mut ints(&[1])));
        assert!(check_spawn_rules(EntityType::Ocelot, &env, &mut ints(&[2])));
    }

    #[test]
    fn silverfish_and_endermite_player_gate() {
        let mut env = SpawnEnv::overworld(20);
        env.below_is_valid_spawn = true;
        assert!(check_spawn_rules(
            EntityType::Silverfish,
            &env,
            &mut ints(&[])
        ));
        assert!(check_spawn_rules(
            EntityType::Endermite,
            &env,
            &mut ints(&[])
        ));
        env.player_within_5_blocks = true;
        assert!(!check_spawn_rules(
            EntityType::Silverfish,
            &env,
            &mut ints(&[])
        ));
        // Spawner reason bypasses the player check.
        env.reason = EntitySpawnReason::Spawner;
        assert!(check_spawn_rules(
            EntityType::Silverfish,
            &env,
            &mut ints(&[])
        ));
    }

    #[test]
    fn stray_and_strider_env_gates() {
        let mut env = dark_overworld(70);
        assert!(!check_spawn_rules(EntityType::Stray, &env, &mut ints(&[0, 7])));
        env.can_see_sky_above_powder_snow = true;
        assert!(check_spawn_rules(EntityType::Stray, &env, &mut ints(&[0, 7])));

        let mut env = SpawnEnv::overworld(32);
        assert!(!check_spawn_rules(EntityType::Strider, &env, &mut ints(&[])));
        env.block_above_lava_column_is_air = true;
        assert!(check_spawn_rules(EntityType::Strider, &env, &mut ints(&[])));
    }

    #[test]
    fn polar_bear_alternate_blocks_biome() {
        let mut env = SpawnEnv::overworld(64);
        env.raw_brightness = 9;
        // Normal biome → animal rules.
        env.below_is_animal_spawnable_on = true;
        assert!(check_spawn_rules(
            EntityType::PolarBear,
            &env,
            &mut ints(&[])
        ));
        // Alternate-block biome (frozen ocean) → needs the alternate tag.
        env.biome_polar_bears_on_alternate_blocks = true;
        env.below_is_animal_spawnable_on = false;
        assert!(!check_spawn_rules(
            EntityType::PolarBear,
            &env,
            &mut ints(&[])
        ));
        env.below_is_polar_bears_spawnable_on_alternate = true;
        assert!(check_spawn_rules(
            EntityType::PolarBear,
            &env,
            &mut ints(&[])
        ));
    }

    #[test]
    fn skeleton_horse_spawner_branch() {
        let mut env = SpawnEnv::overworld(64);
        env.raw_brightness = 9;
        // Natural reason → full animal rules (no grass → fail).
        assert!(!check_spawn_rules(
            EntityType::SkeletonHorse,
            &env,
            &mut ints(&[])
        ));
        // Spawner reason → light check only.
        env.reason = EntitySpawnReason::Spawner;
        assert!(check_spawn_rules(
            EntityType::SkeletonHorse,
            &env,
            &mut ints(&[])
        ));
        env.raw_brightness = 8;
        assert!(!check_spawn_rules(
            EntityType::SkeletonHorse,
            &env,
            &mut ints(&[])
        ));
    }

    // ── Biome data ───────────────────────────────────────────────────────

    #[test]
    fn biome_table_totals_match_datapack() {
        // 65 biome files, 785 spawner entries, 5 spawn-cost entries.
        assert_eq!(BIOME_SPAWNERS.len(), 65);
        let total: usize = BIOME_SPAWNERS.iter().map(|(_, e)| e.len()).sum();
        assert_eq!(total, 785);
        assert_eq!(SPAWN_COSTS.len(), 5);
        // Every entry is sane (weights/counts as shipped by Mojang).
        for (_, entries) in BIOME_SPAWNERS {
            for e in *entries {
                assert!(e.weight > 0);
                assert!(e.min_count >= 1);
                assert!(e.max_count >= e.min_count);
            }
        }
    }

    #[test]
    fn biome_spawners_lookup() {
        let plains = biome_spawners("plains");
        assert_eq!(plains.len(), 17);
        // Bat 10 / 8-8 (ambient).
        let bat = plains.iter().find(|e| e.entity == EntityType::Bat).unwrap();
        assert_eq!((bat.weight, bat.min_count, bat.max_count), (10, 8, 8));
        assert_eq!(bat.category, MobCategory::Ambient);
        // Horse 5 / 2-6 (creature).
        let horse = plains
            .iter()
            .find(|e| e.entity == EntityType::Horse)
            .unwrap();
        assert_eq!(
            (horse.weight, horse.min_count, horse.max_count),
            (5, 2, 6)
        );
        // Namespace prefix is accepted.
        assert_eq!(biome_spawners("minecraft:plains"), plains);
        // Unknown biome → empty.
        assert!(biome_spawners("not_a_biome").is_empty());
        // deep_dark and the_void have no spawners.
        assert!(biome_spawners("deep_dark").is_empty());
        assert!(biome_spawners("the_void").is_empty());
    }

    #[test]
    fn biome_spawners_datapack_quirks() {
        // In 1.21.11 the jungle family lists ocelots under MONSTER.
        let bamboo_monster: Vec<&SpawnerEntry> =
            biome_spawners_for_category("bamboo_jungle", MobCategory::Monster).collect();
        let ocelot = bamboo_monster
            .iter()
            .find(|e| e.entity == EntityType::Ocelot)
            .unwrap();
        assert_eq!((ocelot.weight, ocelot.min_count, ocelot.max_count), (2, 1, 1));
        // River drowned: weight 100, 1-1.
        let drowned = biome_spawners_for_category("river", MobCategory::Monster)
            .find(|e| e.entity == EntityType::Drowned)
            .unwrap();
        assert_eq!(
            (drowned.weight, drowned.min_count, drowned.max_count),
            (100, 1, 1)
        );
        // zombie weights differ per biome (plains 90 vs river 95).
        let plains_z = biome_spawners_for_category("plains", MobCategory::Monster)
            .find(|e| e.entity == EntityType::Zombie)
            .unwrap();
        assert_eq!(plains_z.weight, 90);
        let river_z = biome_spawners_for_category("river", MobCategory::Monster)
            .find(|e| e.entity == EntityType::Zombie)
            .unwrap();
        assert_eq!(river_z.weight, 95);
    }

    #[test]
    fn spawn_costs_match_datapack() {
        for ty in [
            EntityType::Enderman,
            EntityType::Ghast,
            EntityType::Skeleton,
            EntityType::Strider,
        ] {
            let cost = spawn_cost("soul_sand_valley", ty).unwrap();
            assert_eq!(cost.energy_budget, 0.15);
            assert_eq!(cost.charge, 0.7);
        }
        let cost = spawn_cost("warped_forest", EntityType::Enderman).unwrap();
        assert_eq!(cost.energy_budget, 0.12);
        assert_eq!(cost.charge, 1.0);
        assert!(spawn_cost("warped_forest", EntityType::Ghast).is_none());
        assert!(spawn_cost("plains", EntityType::Zombie).is_none());
    }

    #[test]
    fn creature_spawn_probability_values() {
        assert_eq!(creature_spawn_probability("plains"), 0.1);
        assert_eq!(creature_spawn_probability("badlands"), 0.03);
        assert_eq!(creature_spawn_probability("eroded_badlands"), 0.03);
        assert_eq!(creature_spawn_probability("ice_spikes"), 0.07);
        assert_eq!(creature_spawn_probability("snowy_plains"), 0.07);
        assert_eq!(creature_spawn_probability("wooded_badlands"), 0.04);
    }

    #[test]
    fn fortress_enemies_match_nether_fortress_structure() {
        // NetherFortressStructure.FORTRESS_ENEMIES builder order + weights.
        let expected: &[(EntityType, i32, i32, i32)] = &[
            // (type, minCount, maxCount, weight)
            (EntityType::Blaze, 2, 3, 10),
            (EntityType::ZombifiedPiglin, 4, 4, 5),
            (EntityType::WitherSkeleton, 5, 5, 8),
            (EntityType::Skeleton, 5, 5, 2),
            (EntityType::MagmaCube, 4, 4, 3),
        ];
        assert_eq!(FORTRESS_ENEMIES.len(), expected.len());
        for (entry, (ty, min, max, weight)) in
            FORTRESS_ENEMIES.iter().zip(expected.iter())
        {
            assert_eq!(entry.entity, *ty);
            assert_eq!(entry.category, MobCategory::Monster);
            assert_eq!(entry.min_count, *min);
            assert_eq!(entry.max_count, *max);
            assert_eq!(entry.weight, *weight);
        }
        // The gate: MONSTER category is required, and the two engine-missing
        // halves (nether_bricks below, fortress piece) keep it closed.
        assert!(is_in_nether_fortress_bounds(
            MobCategory::Monster,
            true,
            true
        ));
        assert!(!is_in_nether_fortress_bounds(
            MobCategory::Creature,
            true,
            true
        ));
        assert!(!is_in_nether_fortress_bounds(
            MobCategory::Monster,
            false,
            true
        ));
        assert!(!is_in_nether_fortress_bounds(
            MobCategory::Monster,
            true,
            false
        ));
    }
}
