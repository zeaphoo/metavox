//! Block behavior framework — 1:1 with MC's `BlockBehaviour`.
//!
//! Each block type can implement behaviors: neighborChanged, onPlace, onBreak,
//! onUse, tick, randomTick, stepOn, getShape, etc. The trait has default no-op
//! implementations so only blocks that need behavior override specific methods.

use crate::aabb::Aabb;
use crate::block::{BlockId, BlockState};
use crate::direction::Direction;
use crate::tick::{BlockPos, TickScheduler};

/// Minimal world access trait for block behaviors.
/// Implemented by the actual chunk world (in metavox-render or metavox-app).
pub trait BlockWorld {
    fn get_block(&self, pos: BlockPos) -> BlockState;
    fn set_block(&mut self, pos: BlockPos, state: BlockState);
    fn is_air(&self, pos: BlockPos) -> bool {
        self.get_block(pos).is_air()
    }
    /// Get the block state at a position relative to the given one.
    fn get_relative(&self, pos: BlockPos, dir: Direction) -> BlockState {
        let n = dir.normal();
        self.get_block([pos[0] + n.x, pos[1] + n.y, pos[2] + n.z])
    }
    /// Whether the block at pos is a solid face in the given direction —
    /// MC `BlockStateBase.isFaceSturdy(SupportType.FULL)` →
    /// `isShapeFullBlock(shape.getFaceShape(dir))`: the face is solid when
    /// the collision shape fully covers the 16×16 face plane in that
    /// direction (Block.java:330-334). A full cube is solid on every face;
    /// a bottom slab (y 0..0.5) is solid on DOWN but not UP. The engine's
    /// `VoxelShape` has no face shapes, so the face coverage is tested
    /// directly on the boxes: the face is solid iff some box reaches the
    /// face plane (min == 0 for -dir, max == 1 for +dir) and spans the
    /// other two axes edge-to-edge (MC `isShapeFullBlock` requires the
    /// merged face coverage to be the full square).
    fn is_face_solid(&self, pos: BlockPos, dir: Direction) -> bool {
        let state = self.get_block(pos);
        if state.is_air() {
            return false;
        }
        let shape = self.collision_shape_at(pos);
        let face_plane = |b: &crate::aabb::Aabb| -> bool {
            let (lo, hi) = match dir {
                Direction::Down | Direction::North | Direction::West => (0, 0),
                _ => (1, 1),
            };
            let _ = (lo, hi);
            match dir {
                Direction::Down => b.min.y == 0.0,
                Direction::Up => b.max.y == 1.0,
                Direction::North => b.min.z == 0.0,
                Direction::South => b.max.z == 1.0,
                Direction::West => b.min.x == 0.0,
                Direction::East => b.max.x == 1.0,
            }
        };
        let spans_other_axes = |b: &crate::aabb::Aabb| -> bool {
            match dir {
                Direction::Down | Direction::Up => b.min.x <= 0.0 && b.max.x >= 1.0 && b.min.z <= 0.0 && b.max.z >= 1.0,
                Direction::North | Direction::South => b.min.x <= 0.0 && b.max.x >= 1.0 && b.min.y <= 0.0 && b.max.y >= 1.0,
                Direction::West | Direction::East => b.min.y <= 0.0 && b.max.y >= 1.0 && b.min.z <= 0.0 && b.max.z >= 1.0,
            }
        };
        match shape {
            VoxelShape::Full => true,
            VoxelShape::Empty => false,
            VoxelShape::Boxes(boxes) => boxes
                .iter()
                .any(|b| face_plane(b) && spans_other_axes(b)),
        }
    }
    /// The block's collision shape at a position (MC
    /// `BlockBehaviour.getCollisionShape`). Defaults to the full cube —
    /// most `BlockWorld` implementations have no shape data; worlds with a
    /// `BlockBehaviorRegistry` should override this so face-solidity tests
    /// (`is_face_solid`) match MC's `SupportType.FULL` semantics.
    fn collision_shape_at(&self, _pos: BlockPos) -> VoxelShape {
        VoxelShape::Full
    }

    /// Whether the position is waterlogged (contains water).
    fn is_water(&self, pos: BlockPos) -> bool {
        self.get_block(pos).block_id.0 == 4 // water
    }
    /// MC `ServerLevel.isLoaded(BlockPos)`: whether the chunk containing the
    /// position is currently loaded. Defaults to true — core test worlds and
    /// sims have no chunk concept; apps override it to check column loads.
    fn is_loaded(&self, _pos: BlockPos) -> bool {
        true
    }
}

/// Interaction result for on_use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionResult {
    Success,
    Consume,
    Pass,
    Fail,
}

/// Execution context passed to block behavior methods.
/// Avoids &mut World borrow conflicts by bundling all mutable access.
pub struct BlockContext<'a> {
    pub world: &'a mut dyn BlockWorld,
    pub scheduler: &'a mut TickScheduler,
    pub current_tick: u64,
    pub rand_value: &'a mut u32,
}

impl<'a> BlockContext<'a> {
    /// Schedule a tick for a position (convenience wrapper).
    pub fn schedule_tick(
        &mut self,
        pos: BlockPos,
        block: BlockId,
        delay: u32,
        priority: crate::tick::TickPriority,
    ) {
        self.scheduler
            .schedule(pos, block, delay, priority, self.current_tick);
    }

    /// Get the next random value (MC's LCG).
    pub fn next_rand(&mut self) -> u32 {
        *self.rand_value = self.rand_value.wrapping_mul(3).wrapping_add(1013904223);
        *self.rand_value
    }

    /// Random int in [0, bound) using the LCG.
    pub fn rand_int(&mut self, bound: u32) -> u32 {
        if bound == 0 {
            return 0;
        }
        (self.next_rand() >> 2) % bound
    }

    /// Random bool with given probability.
    pub fn rand_bool(&mut self, probability: f32) -> bool {
        (self.next_rand() as f32 / u32::MAX as f32) < probability
    }
}

/// Voxel shape — simplified from MC's BitSet-based VoxelShape to AABB list.
#[derive(Clone, Debug)]
pub enum VoxelShape {
    /// Full cube (0,0,0 → 1,1,1).
    Full,
    /// Empty shape (no collision).
    Empty,
    /// Union of axis-aligned boxes (coordinates in 0.0–1.0 range).
    Boxes(Vec<Aabb>),
}

impl VoxelShape {
    /// MC's `Shapes.block()` — full cube.
    pub const FULL_CUBE: VoxelShape = VoxelShape::Full;
    /// MC's `Shapes.empty()`.
    pub const EMPTY: VoxelShape = VoxelShape::Empty;

    /// Create a box shape from pixel coordinates (MC uses 0-16).
    pub fn box_shape(x1: f64, y1: f64, z1: f64, x2: f64, y2: f64, z2: f64) -> Self {
        VoxelShape::Boxes(vec![Aabb::new(
            x1 / 16.0,
            y1 / 16.0,
            z1 / 16.0,
            x2 / 16.0,
            y2 / 16.0,
            z2 / 16.0,
        )])
    }

    /// Create from multiple boxes (pixel coordinates).
    pub fn boxes(boxes: &[(f64, f64, f64, f64, f64, f64)]) -> Self {
        VoxelShape::Boxes(
            boxes
                .iter()
                .map(|&(x1, y1, z1, x2, y2, z2)| {
                    Aabb::new(x1 / 16.0, y1 / 16.0, z1 / 16.0, x2 / 16.0, y2 / 16.0, z2 / 16.0)
                })
                .collect(),
        )
    }

    /// Whether this shape is a full cube (for occlusion/solid-render checks).
    pub fn is_full(&self) -> bool {
        matches!(self, VoxelShape::Full)
    }

    /// Whether this shape is empty (no collision).
    pub fn is_empty(&self) -> bool {
        matches!(self, VoxelShape::Empty)
    }
}

/// Block material properties (MC's `MapColour` / `Material` equivalent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockMaterial {
    Stone,
    Dirt,
    Wood,
    Plant,
    ReplaceablePlant,
    Water,
    Lava,
    Metal,
    Glass,
    Wool,
    Sand,
    Ice,
    Snow,
    Air,
    Fire,
    Portal,
    Decoration,
    Cactus,
    Clay,
    Egg,
    Vegetable,
    ShulkerShell,
    Sculk,
    Amethyst,
    Bamboo,
    PowderSnow,
    Froglight,
    DecoratedPot,
    Web,
    Leaves,
    HeavyMetal,
    Moss,
}

/// Sound type for block placement/breaking/stepping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockSoundType {
    Stone,
    Wood,
    Gravel,
    Grass,
    Metal,
    Glass,
    Wool,
    Sand,
    Snow,
    Ladder,
    Anvil,
    Slime,
    Honey,
    WetGrass,
    Coral,
    Bamboo,
    BambooSapling,
    Scaffolding,
    SweetBerryBush,
    Crop,
    Stem,
    Vine,
    NetherWart,
    Lantern,
    NetherStem,
    Nylium,
    Fungus,
    Root,
    Shroomlight,
    NetherVine,
    NetherVineLowerPitch,
    SoulSand,
    SoulSoil,
    Basalt,
    WartBlock,
    Netherrack,
    NetherBricks,
    NetherSprouts,
    NetherOre,
    BoneBlock,
    NetheriteBlock,
    AncientDebris,
    Lodestone,
    Chain,
    NetherGoldOre,
    GildedBlackstone,
    Candle,
    Amethyst,
    AmethystCluster,
    SmallAmethystBud,
    MediumAmethystBud,
    LargeAmethystBud,
    Tuff,
    Calcite,
    DripstoneBlock,
    PointedDripstone,
    Copper,
    CaveVines,
    SporeBlossom,
    Azalea,
    FloweringAzalea,
    MossCarpet,
    PinkPetals,
    Moss,
    BigDripleaf,
    SmallDripleaf,
    RootedDirt,
    HangingRoots,
    AzaleaLeaves,
    Sculk,
    SculkCatalyst,
    SculkSensor,
    SculkVein,
    SculkShrieker,
    GlowLichen,
    Deepslate,
    DeepslateBricks,
    DeepslateTiles,
    PolishedDeepslate,
    Froglight,
    Frogspawn,
    MangroveRoots,
    MuddyMangroveRoots,
    Mud,
    MudBricks,
    PackedMud,
    HangingSign,
    NetherWoodHangingSign,
    BambooWoodHangingSign,
    CherryWoodHangingSign,
    CherryLeaves,
    CherryWood,
    CherrySapling,
    ChiseledBookshelf,
    SuspiciousSand,
    SuspiciousGravel,
    DecoratedPot,
    DecoratedPotCracked,
    TrialSpawner,
    Vault,
    HeavyCore,
    CreakingHeart,
    Resin,
    ResinBricks,
    PaleMoss,
    PaleHangingMoss,
    PaleGrass,
    DryGrass,
    ShortDryGrass,
    PowderSnow,
}

/// Block behavior trait (MC's `BlockBehaviour`).
///
/// Default implementations are no-ops. Blocks override only what they need.
/// All methods receive the block's current state for state-dependent behavior.
pub trait BlockBehavior: Send + Sync {
    /// MC's `BlockBehaviour.neighborChanged`.
    /// Called when a neighboring block changes.
    fn neighbor_changed(
        &self,
        _ctx: &mut BlockContext,
        _pos: BlockPos,
        _state: BlockState,
        _neighbor_pos: BlockPos,
    ) {
    }

    /// MC's `BlockBehaviour.onPlace`.
    /// Called when this block is placed in the world.
    fn on_place(&self, _ctx: &mut BlockContext, _pos: BlockPos, _old_state: BlockState) {}

    /// MC's `BlockBehaviour.onRemove`.
    /// Called when this block is removed from the world.
    fn on_remove(&self, _ctx: &mut BlockContext, _pos: BlockPos, _state: BlockState) {
        let _ = (_ctx, _pos, _state);
    }

    /// MC's `BlockBehaviour.use` — right-click interaction.
    fn on_use(
        &self,
        _ctx: &mut BlockContext,
        _pos: BlockPos,
        _state: BlockState,
    ) -> InteractionResult {
        InteractionResult::Pass
    }

    /// MC's `BlockBehaviour.attack` — left-click interaction.
    fn on_attack(&self, _ctx: &mut BlockContext, _pos: BlockPos, _state: BlockState) {
        let _ = (_ctx, _pos, _state);
    }

    /// MC's `BlockBehaviour.tick` (scheduled tick trigger).
    fn tick(&self, _ctx: &mut BlockContext, _pos: BlockPos, _state: BlockState) {}

    /// MC's `BlockBehaviour.randomTick`.
    fn random_tick(&self, _ctx: &mut BlockContext, _pos: BlockPos, _state: BlockState) {}

    /// MC's `BlockBehaviour.stepOn`.
    fn step_on(&self, _ctx: &mut BlockContext, _pos: BlockPos, _state: BlockState) {
        let _ = _ctx;
    }

    /// MC's `BlockBehaviour.entityInside`.
    /// Called when an entity is inside this block.
    fn entity_inside(&self, _ctx: &mut BlockContext, _pos: BlockPos, _state: BlockState) {
        let _ = (_ctx, _pos, _state);
    }

    /// MC's `BlockBehaviour.getShape` (outline/selection shape).
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Full
    }

    /// MC's `BlockBehaviour.getCollisionShape`.
    fn get_collision_shape(&self, state: BlockState) -> VoxelShape {
        self.get_shape(state)
    }

    /// MC's `BlockBehaviour.getInteractionShape` (raycast shape).
    fn get_interaction_shape(&self, state: BlockState) -> VoxelShape {
        self.get_shape(state)
    }

    /// Whether this block can be replaced during placement (grass, water, air).
    fn is_replaceable(&self, _state: BlockState) -> bool {
        false
    }

    /// Whether this block needs random ticks (MC's `isRandomlyTicking`).
    fn is_randomly_ticking(&self, _state: BlockState) -> bool {
        false
    }

    /// Light emission level 0-15 (MC's `getLightEmission`).
    fn light_emission(&self, _state: BlockState) -> u8 {
        0
    }

    /// Light block/occlusion level 0-15 (MC's `getLightBlock`).
    fn light_block(&self, _state: BlockState) -> u8 {
        15
    }

    /// Whether this block is opaque (blocks light and vision).
    fn is_opaque(&self, _state: BlockState) -> bool {
        true
    }

    /// Whether entities can collide with this block.
    fn has_collision(&self, _state: BlockState) -> bool {
        true
    }

    /// Friction factor (MC's `getFriction`). Default 0.6; ice 0.98; slime 0.8.
    fn get_friction(&self) -> f32 {
        0.6
    }

    /// Speed factor for entities on this block (MC's `getSpeedFactor`).
    fn get_speed_factor(&self) -> f32 {
        1.0
    }

    /// Jump factor for entities on this block (MC's `getJumpFactor`).
    fn get_jump_factor(&self) -> f32 {
        1.0
    }

    /// Explosion resistance (MC's `getExplosionResistance`).
    fn explosion_resistance(&self) -> f32 {
        0.0
    }

    /// Destroy time / hardness (MC's `getDestroyTime`). -1 = unbreakable.
    fn destroy_time(&self) -> f32 {
        0.0
    }

    /// Whether this block requires correct tool for drops.
    fn requires_correct_tool_for_drops(&self) -> bool {
        false
    }

    /// The material of this block.
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }

    /// The sound type of this block.
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }

    /// Whether this block can sustain fire on top.
    fn is_flammable(&self) -> bool {
        false
    }

    /// Fire spread speed (how fast fire spreads from this block). 0 = doesn't burn.
    fn fire_spread_speed(&self) -> u32 {
        0
    }

    /// Flammability (chance of catching fire). 0 = doesn't burn.
    fn flammability(&self) -> u32 {
        0
    }

    /// Whether this block is a valid spawn location for mobs.
    fn is_valid_spawn(&self, _state: BlockState) -> bool {
        false
    }

    /// Whether this block conducts redstone power.
    fn is_signal_source(&self, _state: BlockState) -> bool {
        false
    }

    /// Get the direct redstone power output (0-15).
    fn get_signal(&self, _state: BlockState, _dir: Direction) -> u8 {
        0
    }

    /// Get the indirect redstone power output (0-15).
    fn get_direct_signal(&self, _state: BlockState, _dir: Direction) -> u8 {
        0
    }

    /// Whether this block can be waterlogged.
    fn can_be_waterlogged(&self) -> bool {
        false
    }

    /// Whether this block is a fluid source.
    fn is_fluid_source(&self) -> bool {
        false
    }

    /// Whether this block is a redstone conductor. MC default:
    /// `isCollisionShapeFullBlock` — opacity is irrelevant (glass/ice conduct).
    fn is_redstone_conductor(&self, state: BlockState) -> bool {
        self.get_collision_shape(state).is_full()
    }

    /// Whether a redstone signal can pass through this block.
    fn can_connect_redstone(&self, _state: BlockState, _dir: Direction) -> bool {
        false
    }

    /// Whether this block can support a block above it (e.g., crops need farmland).
    fn can_support_above(&self, _ctx: &BlockContext, _pos: BlockPos, _state: BlockState) -> bool {
        true
    }

    /// Whether this block can support a block below it (e.g., hanging blocks).
    fn can_support_below(&self, _ctx: &BlockContext, _pos: BlockPos, _state: BlockState) -> bool {
        true
    }

    /// Whether a specific block can survive at this position (e.g., plants need soil).
    fn can_survive(&self, _ctx: &BlockContext, _pos: BlockPos, _state: BlockState) -> bool {
        true
    }

    /// Whether this block drops items when broken.
    fn should_drop(&self) -> bool {
        true
    }

    /// Whether this block is affected by gravity (sand, gravel, concrete powder).
    fn has_gravity(&self) -> bool {
        false
    }

    /// Whether this block is a sign/skull/banner (non-full block entity).
    fn is_block_entity(&self) -> bool {
        false
    }

    /// Whether this block can be pushed by a piston.
    fn is_pushable(&self) -> bool {
        true
    }

    /// Whether this block can be pulled by a sticky piston.
    fn is_pullable(&self) -> bool {
        self.is_pushable()
    }

    /// Whether this block breaks when pushed by a piston (flowers, torches, etc.).
    fn breaks_when_pushed(&self) -> bool {
        false
    }

    /// Whether this block is immovable (bedrock, obsidian, etc.).
    fn is_immovable(&self) -> bool {
        false
    }

    /// Whether this block can be broken by flowing water.
    fn can_be_broken_by_water(&self) -> bool {
        true
    }

    /// Whether this block prevents connections (e.g., for rails, redstone).
    fn is_connection_block(&self) -> bool {
        false
    }

    /// Whether this block is a rail.
    fn is_rail(&self) -> bool {
        false
    }

    /// Whether this block is a door/trapdoor/gate (openable).
    fn is_openable(&self) -> bool {
        false
    }

    /// Whether this block is a ladder/climbable.
    fn is_climbable(&self) -> bool {
        false
    }

    /// Whether this block is a campfire.
    fn is_campfire(&self) -> bool {
        false
    }

    /// Whether this block is a bed.
    fn is_bed(&self) -> bool {
        false
    }

    /// Whether this block is a turtle egg (MC `TurtleEggBlock`).
    fn is_turtle_egg(&self) -> bool {
        false
    }

    /// Whether this block is a sniffer egg (MC `SnifferEggBlock`).
    fn is_sniffer_egg(&self) -> bool {
        false
    }

    /// Whether this block is a portal.
    fn is_portal(&self) -> bool {
        false
    }

    /// Whether this block is a fence/wall/gate (connects to similar blocks).
    fn is_fence_like(&self) -> bool {
        false
    }

    /// Whether this block is a glass pane / iron bars (thin connecting blocks).
    fn is_pane(&self) -> bool {
        false
    }

    /// Whether this block is a slab.
    fn is_slab(&self) -> bool {
        false
    }

    /// Whether this block is stairs.
    fn is_stairs(&self) -> bool {
        false
    }

    /// Whether this block is a wall.
    fn is_wall(&self) -> bool {
        false
    }

    /// Whether this block is a fence gate.
    fn is_fence_gate(&self) -> bool {
        false
    }

    /// Whether this block is a door.
    fn is_door(&self) -> bool {
        false
    }

    /// Whether this block is a trapdoor.
    fn is_trapdoor(&self) -> bool {
        false
    }

    /// Whether this block is a pressure plate.
    fn is_pressure_plate(&self) -> bool {
        false
    }

    /// Whether this block is a button.
    fn is_button(&self) -> bool {
        false
    }

    /// Whether this block is a lever.
    fn is_lever(&self) -> bool {
        false
    }

    /// Whether this block is a redstone repeater.
    fn is_repeater(&self) -> bool {
        false
    }

    /// Whether this block is a redstone comparator.
    fn is_comparator(&self) -> bool {
        false
    }

    /// Whether this block is a piston.
    fn is_piston(&self) -> bool {
        false
    }

    /// Whether this block is an observer.
    fn is_observer(&self) -> bool {
        false
    }

    /// Whether this block is a hopper.
    fn is_hopper(&self) -> bool {
        false
    }

    /// Whether this block is a dispenser/dropper.
    fn is_dispenser_like(&self) -> bool {
        false
    }

    /// Whether this block is a redstone wire.
    fn is_redstone_wire(&self) -> bool {
        false
    }

    /// Whether this block is a torch (light source, attachable).
    fn is_torch(&self) -> bool {
        false
    }

    /// Whether this block is a sign.
    fn is_sign(&self) -> bool {
        false
    }

    /// Whether this block is a banner.
    fn is_banner(&self) -> bool {
        false
    }

    /// Whether this block is a skull/head.
    fn is_skull(&self) -> bool {
        false
    }

    /// Whether this block is a bed.
    fn is_bed_block(&self) -> bool {
        self.is_bed()
    }

    /// Whether this block is a cake.
    fn is_cake(&self) -> bool {
        false
    }

    /// Whether this block is a farmland.
    fn is_farmland(&self) -> bool {
        false
    }

    /// Whether this block is a crop.
    fn is_crop(&self) -> bool {
        false
    }

    /// Whether this block is a sapling.
    fn is_sapling(&self) -> bool {
        false
    }

    /// Whether this block is a flower.
    fn is_flower(&self) -> bool {
        false
    }

    /// Whether this block is a mushroom.
    fn is_mushroom(&self) -> bool {
        false
    }

    /// Whether this block is a cactus.
    fn is_cactus(&self) -> bool {
        false
    }

    /// Whether this block is a vine / climbing plant.
    fn is_vine(&self) -> bool {
        false
    }

    /// Whether this block is a kelp / seagrass.
    fn is_aquatic(&self) -> bool {
        false
    }

    /// Whether this block is a sugar cane / bamboo.
    fn is_stalk(&self) -> bool {
        false
    }

    /// Whether this block is a leaves block.
    fn is_leaves(&self) -> bool {
        false
    }

    /// Whether this block is a log.
    fn is_log(&self) -> bool {
        false
    }

    /// Whether this block is a wood plank.
    fn is_planks(&self) -> bool {
        false
    }

    /// Whether this block is a glass block.
    fn is_glass(&self) -> bool {
        false
    }

    /// Whether this block is an ice block.
    fn is_ice(&self) -> bool {
        false
    }

    /// Whether this block is a snow block.
    fn is_snow(&self) -> bool {
        false
    }

    /// Whether this block is a terracotta block.
    fn is_terracotta(&self) -> bool {
        false
    }

    /// Whether this block is a concrete block.
    fn is_concrete(&self) -> bool {
        false
    }

    /// Whether this block is a wool block.
    fn is_wool(&self) -> bool {
        false
    }

    /// Whether this block is a carpet.
    fn is_carpet(&self) -> bool {
        false
    }

    /// Whether this block is a candle.
    fn is_candle(&self) -> bool {
        false
    }

    /// Whether this block is a copper block (oxidizes).
    fn is_copper(&self) -> bool {
        false
    }

    /// Whether this block is a sculk block.
    fn is_sculk(&self) -> bool {
        false
    }

    /// Whether this block is a driplet / pointed dripstone.
    fn is_dripstone(&self) -> bool {
        false
    }

    /// Whether this block is an amethyst block.
    fn is_amethyst(&self) -> bool {
        false
    }

    /// Whether this block is a moss block.
    fn is_moss(&self) -> bool {
        false
    }

    /// Whether this block is a mud block.
    fn is_mud(&self) -> bool {
        false
    }

    /// Whether this block is a mangrove roots block.
    fn is_mangrove_roots(&self) -> bool {
        false
    }

    /// Whether this block is a cherry leaves block.
    fn is_cherry_leaves(&self) -> bool {
        false
    }

    /// Whether this block is a torchflower / pitcher plant.
    fn is_tall_flower(&self) -> bool {
        false
    }

    /// Whether this block is a creaking heart.
    fn is_creaking_heart(&self) -> bool {
        false
    }

    /// Whether this block is a short/long dry grass.
    fn is_dry_grass(&self) -> bool {
        false
    }

    /// Whether this block is a resin block.
    fn is_resin(&self) -> bool {
        false
    }

    /// Whether this block is a pale moss block.
    fn is_pale_moss(&self) -> bool {
        false
    }

    /// Whether this block is a hanging sign.
    fn is_hanging_sign(&self) -> bool {
        false
    }

    /// Whether this block is a chiseled bookshelf.
    fn is_chiseled_bookshelf(&self) -> bool {
        false
    }

    /// Whether this block is a decorated pot.
    fn is_decorated_pot(&self) -> bool {
        false
    }

    /// Whether this block is a brushable (suspicious) block.
    fn is_suspicious(&self) -> bool {
        false
    }

    /// Whether this block is a trial spawner.
    fn is_trial_spawner(&self) -> bool {
        false
    }

    /// Whether this block is a vault.
    fn is_vault(&self) -> bool {
        false
    }

    /// Whether this block is a creaking heart.
    fn is_creaking(&self) -> bool {
        false
    }

    /// Whether this block is an end gateway.
    fn is_end_gateway(&self) -> bool {
        false
    }

    /// Whether this block is a heavy core.
    fn is_heavy_core(&self) -> bool {
        false
    }
}

/// Magma block — emits light 3, damages entities without fire resistance,
/// creates a downward (drag) bubble column in water.
pub struct MagmaBehavior;

impl BlockBehavior for MagmaBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        3
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
}

/// Bubble column — created by soul sand (rising) / magma (drag) under water.
pub struct BubbleColumnBehavior;

impl BlockBehavior for BubbleColumnBehavior {
    fn destroy_time(&self) -> f32 {
        0.1
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Water
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
}

/// Default no-op behavior for blocks without special logic.
pub struct DefaultBehavior;

impl BlockBehavior for DefaultBehavior {}

/// Air behavior — MC air has an empty collision shape and breaks instantly.
pub struct AirBehavior;

impl BlockBehavior for AirBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
}

/// Stone behavior — basic stone-type blocks.
pub struct StoneBehavior {
    pub destroy_time: f32,
    pub explosion_resistance: f32,
    pub requires_tool: bool,
}

impl StoneBehavior {
    pub fn new(destroy_time: f32, explosion_resistance: f32) -> Self {
        StoneBehavior { destroy_time, explosion_resistance, requires_tool: true }
    }
}

impl BlockBehavior for StoneBehavior {
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn explosion_resistance(&self) -> f32 {
        self.explosion_resistance
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        self.requires_tool
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
}

/// Dirt behavior — dirt, grass, coarse dirt, etc.
pub struct DirtBehavior {
    pub destroy_time: f32,
    pub sound: BlockSoundType,
}

impl BlockBehavior for DirtBehavior {
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Dirt
    }
    fn sound_type(&self) -> BlockSoundType {
        self.sound
    }
    fn is_valid_spawn(&self, _state: BlockState) -> bool {
        true
    }
}

/// Sand behavior — sand, gravel, concrete powder (gravity).
pub struct SandBehavior {
    pub destroy_time: f32,
    pub sound: BlockSoundType,
}

impl BlockBehavior for SandBehavior {
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Sand
    }
    fn sound_type(&self) -> BlockSoundType {
        self.sound
    }
    fn has_gravity(&self) -> bool {
        true
    }
}

/// Brushable behavior — suspicious sand/gravel (MC `BrushableBlock`).
///
/// Hardness 0.25, push reaction DESTROY, falls when unsupported. Brushing
/// state (DUSTED) is advanced by the server brush flow; on completion the
/// block turns into plain sand/gravel.
pub struct BrushableBlockBehavior {
    pub sound: BlockSoundType,
}

impl BlockBehavior for BrushableBlockBehavior {
    fn destroy_time(&self) -> f32 {
        0.25
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Sand
    }
    fn sound_type(&self) -> BlockSoundType {
        self.sound
    }
    fn has_gravity(&self) -> bool {
        true
    }
    fn is_suspicious(&self) -> bool {
        true
    }
}

/// Decorated pot behavior — MC `DecoratedPotBlock`.
///
/// Strength 0 / resistance 0, push reaction DESTROY, noOcclusion, and a
/// 14×16×14 column shape (x/z 1..15).
pub struct DecoratedPotBehavior;

impl BlockBehavior for DecoratedPotBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn explosion_resistance(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::DecoratedPot
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::DecoratedPot
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(1.0, 0.0, 1.0, 15.0, 16.0, 15.0)
    }
    fn is_decorated_pot(&self) -> bool {
        true
    }
}

/// End gateway behavior — MC `EndGatewayBlock`.
///
/// `Properties.of().noCollision().lightLevel(15).strength(-1.0F,
/// 3600000.0F).noLootTable().pushReaction(PushReaction.BLOCK)` — no
/// collision, full light, unbreakable, no drops, unpushable.
pub struct EndGatewayBehavior;

impl BlockBehavior for EndGatewayBehavior {
    fn destroy_time(&self) -> f32 {
        -1.0
    }
    fn explosion_resistance(&self) -> f32 {
        3600000.0
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        15
    }
    fn light_block(&self, _state: BlockState) -> u8 {
        0
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Portal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Glass
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn is_end_gateway(&self) -> bool {
        true
    }
}

/// Wood behavior — logs, planks, fences, etc.
pub struct WoodBehavior {
    pub destroy_time: f32,
    pub explosion_resistance: f32,
}

impl BlockBehavior for WoodBehavior {
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn explosion_resistance(&self) -> f32 {
        self.explosion_resistance
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_flammable(&self) -> bool {
        true
    }
    fn fire_spread_speed(&self) -> u32 {
        5
    }
    fn flammability(&self) -> u32 {
        20
    }
    fn is_log(&self) -> bool {
        true
    }
}

/// Planks behavior — wood planks.
pub struct PlanksBehavior {
    pub destroy_time: f32,
    pub explosion_resistance: f32,
}

impl BlockBehavior for PlanksBehavior {
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn explosion_resistance(&self) -> f32 {
        self.explosion_resistance
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_flammable(&self) -> bool {
        true
    }
    fn fire_spread_speed(&self) -> u32 {
        5
    }
    fn flammability(&self) -> u32 {
        20
    }
    fn is_planks(&self) -> bool {
        true
    }
}

/// Leaves behavior — leaves blocks.
pub struct LeavesBehavior {
    pub destroy_time: f32,
}

impl BlockBehavior for LeavesBehavior {
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Leaves
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Grass
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_flammable(&self) -> bool {
        true
    }
    fn fire_spread_speed(&self) -> u32 {
        30
    }
    fn flammability(&self) -> u32 {
        60
    }
    fn is_leaves(&self) -> bool {
        true
    }
    fn is_valid_spawn(&self, _state: BlockState) -> bool {
        true
    }
}

/// Glass behavior — glass, glass panes.
pub struct GlassBehavior;

impl BlockBehavior for GlassBehavior {
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Glass
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Glass
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn should_drop(&self) -> bool {
        false
    }
    fn is_glass(&self) -> bool {
        true
    }
    fn explosion_resistance(&self) -> f32 {
        0.3
    }
    fn destroy_time(&self) -> f32 {
        0.3
    }
}

/// Ore behavior — ore blocks.
pub struct OreBehavior {
    pub destroy_time: f32,
    pub explosion_resistance: f32,
    pub sound: BlockSoundType,
}

impl BlockBehavior for OreBehavior {
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn explosion_resistance(&self) -> f32 {
        self.explosion_resistance
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        self.sound
    }
}

/// Metal behavior — iron, gold, diamond, etc. blocks.
pub struct MetalBehavior {
    pub destroy_time: f32,
    pub explosion_resistance: f32,
    pub sound: BlockSoundType,
}

impl BlockBehavior for MetalBehavior {
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn explosion_resistance(&self) -> f32 {
        self.explosion_resistance
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn sound_type(&self) -> BlockSoundType {
        self.sound
    }
}

/// Wool behavior — wool blocks.
pub struct WoolBehavior;

impl BlockBehavior for WoolBehavior {
    fn destroy_time(&self) -> f32 {
        0.8
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wool
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wool
    }
    fn is_flammable(&self) -> bool {
        true
    }
    fn fire_spread_speed(&self) -> u32 {
        30
    }
    fn flammability(&self) -> u32 {
        60
    }
    fn is_wool(&self) -> bool {
        true
    }
}

/// Ice behavior — ice, packed ice, blue ice.
pub struct IceBehavior {
    pub friction: f32,
    pub destroy_time: f32,
}

impl BlockBehavior for IceBehavior {
    fn get_friction(&self) -> f32 {
        self.friction
    }
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Ice
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Glass
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_ice(&self) -> bool {
        true
    }
}

/// Snow behavior — snow, snow block.
pub struct SnowBehavior;

impl BlockBehavior for SnowBehavior {
    fn destroy_time(&self) -> f32 {
        0.1
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Snow
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Snow
    }
    fn is_snow(&self) -> bool {
        true
    }
    fn light_block(&self, _state: BlockState) -> u8 {
        0
    }
}

/// Clay behavior — clay block.
pub struct ClayBehavior;

impl BlockBehavior for ClayBehavior {
    fn destroy_time(&self) -> f32 {
        0.6
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Clay
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Gravel
    }
}

/// Plant behavior — flowers, grass, ferns, etc.
pub struct PlantBehavior {
    pub sound: BlockSoundType,
}

impl BlockBehavior for PlantBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Plant
    }
    fn sound_type(&self) -> BlockSoundType {
        self.sound
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_replaceable(&self, _state: BlockState) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
    fn is_flower(&self) -> bool {
        true
    }
}

/// Pumpkin behavior — carved pumpkin. MC `Blocks.CARVED_PUMPKIN`: hardness
/// 1.0, resistance 1.0, plant material, wood sound, full cube (unlike
/// `PlantBehavior`, which is non-solid).
pub struct PumpkinBehavior;

impl BlockBehavior for PumpkinBehavior {
    fn destroy_time(&self) -> f32 {
        1.0
    }
    fn explosion_resistance(&self) -> f32 {
        1.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Plant
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
}

/// Jack o'lantern behavior. MC `Blocks.JACK_O_LANTERN`: same as carved
/// pumpkin plus light 15.
pub struct JackOLanternBehavior;

impl BlockBehavior for JackOLanternBehavior {
    fn destroy_time(&self) -> f32 {
        1.0
    }
    fn explosion_resistance(&self) -> f32 {
        1.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Plant
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        15
    }
}

/// Tall plant behavior — tall flowers, tall grass (2-block tall).
pub struct TallPlantBehavior;

impl BlockBehavior for TallPlantBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::ReplaceablePlant
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Grass
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_replaceable(&self, _state: BlockState) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
    fn is_tall_flower(&self) -> bool {
        true
    }
}

/// Crop behavior — wheat, carrot, potato, etc.
pub struct CropBehavior;

impl BlockBehavior for CropBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Plant
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Crop
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_randomly_ticking(&self, _state: BlockState) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
    fn is_crop(&self) -> bool {
        true
    }
    fn can_survive(&self, ctx: &BlockContext, pos: BlockPos, _state: BlockState) -> bool {
        let below = ctx.world.get_block([pos[0], pos[1] - 1, pos[2]]);
        below.block_id.0 == 97 // farmland
    }
}

/// Sapling behavior — saplings that grow into trees.
pub struct SaplingBehavior;

impl BlockBehavior for SaplingBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Plant
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Grass
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(4.0, 0.0, 4.0, 12.0, 12.0, 12.0)
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_randomly_ticking(&self, _state: BlockState) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
    fn is_sapling(&self) -> bool {
        true
    }
}

/// Torch behavior — torches, redstone torches.
pub struct TorchBehavior {
    pub light: u8,
}

impl BlockBehavior for TorchBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        self.light
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Decoration
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(6.0, 0.0, 6.0, 10.0, 10.0, 10.0)
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
    fn is_torch(&self) -> bool {
        true
    }
}

/// Lantern behavior — lanterns, soul lanterns.
pub struct LanternBehavior {
    pub light: u8,
}

impl BlockBehavior for LanternBehavior {
    fn destroy_time(&self) -> f32 {
        3.5
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        self.light
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Lantern
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(5.0, 0.0, 5.0, 11.0, 9.0, 11.0)
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
}

/// Fire behavior — MC `Blocks.FIRE` (`FireBlock`).
///
/// MC properties: `mapColor(FIRE).replaceable().noCollision().instabreak()
/// .lightLevel(15).sound(WOOL).pushReaction(DESTROY)` — note there is NO
/// `randomTicks()` flag; fire runs entirely on scheduled ticks
/// (`FireBlock.tick`, see `crate::fire`).
pub struct FireBehavior {
    pub light: u8,
}

impl BlockBehavior for FireBehavior {
    fn destroy_time(&self) -> f32 {
        0.0 // instabreak
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        self.light
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Fire
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wool
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        // MC BaseFireBlock.SHAPE = Block.column(16, 0, 1): a 1-pixel-tall box.
        VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 1.0, 16.0)
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty // noCollision
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_replaceable(&self, _state: BlockState) -> bool {
        true
    }
    fn is_randomly_ticking(&self, _state: BlockState) -> bool {
        false
    }
    fn breaks_when_pushed(&self) -> bool {
        true // pushReaction DESTROY
    }
}

/// Soul fire behavior — MC `Blocks.SOUL_FIRE` (`SoulFireBlock`).
///
/// Same properties as fire but light 10; soul fire never spreads and never
/// burns out while its support (`soul_fire_base_blocks` tag) remains
/// (see `crate::fire`).
pub struct SoulFireBehavior;

impl BlockBehavior for SoulFireBehavior {
    fn destroy_time(&self) -> f32 {
        0.0 // instabreak
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        10
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Fire
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wool
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 1.0, 16.0)
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty // noCollision
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_replaceable(&self, _state: BlockState) -> bool {
        true
    }
    fn is_randomly_ticking(&self, _state: BlockState) -> bool {
        false
    }
    fn breaks_when_pushed(&self) -> bool {
        true // pushReaction DESTROY
    }
}

/// Cactus behavior — cactus blocks.
pub struct CactusBehavior;

impl BlockBehavior for CactusBehavior {
    fn destroy_time(&self) -> f32 {
        0.4
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Cactus
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wool
    }
    fn is_randomly_ticking(&self, _state: BlockState) -> bool {
        true
    }
    fn is_cactus(&self) -> bool {
        true
    }
    fn entity_inside(&self, _ctx: &mut BlockContext, _pos: BlockPos, _state: BlockState) {
        // Cactus deals damage to entities inside it.
        // Entity damage is handled in the entity system.
    }
}

/// Sugar cane behavior — sugar cane blocks.
pub struct SugarCaneBehavior;

impl BlockBehavior for SugarCaneBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Plant
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Grass
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(2.0, 0.0, 2.0, 14.0, 16.0, 14.0)
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_randomly_ticking(&self, _state: BlockState) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
    fn is_stalk(&self) -> bool {
        true
    }
}

/// Vine behavior — vines, twisting vines, weeping vines.
pub struct VineBehavior;

impl BlockBehavior for VineBehavior {
    fn destroy_time(&self) -> f32 {
        0.2
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::ReplaceablePlant
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Vine
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_replaceable(&self, _state: BlockState) -> bool {
        true
    }
    fn is_randomly_ticking(&self, _state: BlockState) -> bool {
        true
    }
    fn is_climbable(&self) -> bool {
        true
    }
    fn is_vine(&self) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
}

/// Ladder behavior — ladder blocks.
pub struct LadderBehavior;

impl BlockBehavior for LadderBehavior {
    fn destroy_time(&self) -> f32 {
        0.4
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Decoration
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Ladder
    }
    fn is_climbable(&self) -> bool {
        true
    }
}

/// Carpet behavior — carpets.
pub struct CarpetBehavior;

impl BlockBehavior for CarpetBehavior {
    fn destroy_time(&self) -> f32 {
        0.1
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wool
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wool
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 1.0, 16.0)
    }
    fn is_flammable(&self) -> bool {
        true
    }
    fn fire_spread_speed(&self) -> u32 {
        30
    }
    fn flammability(&self) -> u32 {
        60
    }
    fn is_carpet(&self) -> bool {
        true
    }
}

/// Bedrock behavior — unbreakable blocks.
pub struct BedrockBehavior;

impl BlockBehavior for BedrockBehavior {
    fn destroy_time(&self) -> f32 {
        -1.0
    }
    fn explosion_resistance(&self) -> f32 {
        3600000.0
    }
    fn is_immovable(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
}

/// Obsidian behavior — obsidian, crying obsidian.
pub struct ObsidianBehavior {
    pub light: u8,
}

impl BlockBehavior for ObsidianBehavior {
    fn destroy_time(&self) -> f32 {
        50.0
    }
    fn explosion_resistance(&self) -> f32 {
        1200.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        self.light
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
    fn is_immovable(&self) -> bool {
        true
    }
}

/// Portal behavior — nether portal (light 11), end portal (light 15).
pub struct PortalBehavior {
    pub light: u8,
}

impl BlockBehavior for PortalBehavior {
    fn destroy_time(&self) -> f32 {
        -1.0
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        self.light
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Portal
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_portal(&self) -> bool {
        true
    }
    fn is_immovable(&self) -> bool {
        true
    }
}

/// End portal frame behavior — MC `EndPortalFrameBlock`. Unbreakable
/// (strength -1), emits light 1, glass sound; the eye adds a protruding
/// 8x3x16 pillar on the facing side (SHAPE_EMPTY / SHAPE_FULL).
pub struct EndPortalFrameBehavior;

impl BlockBehavior for EndPortalFrameBehavior {
    fn destroy_time(&self) -> f32 {
        -1.0
    }
    fn explosion_resistance(&self) -> f32 {
        3600000.0
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        1
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Glass
    }
    fn get_shape(&self, state: BlockState) -> VoxelShape {
        // MC `EndPortalFrameBlock.SHAPE_EMPTY` = column(16, 0, 13);
        // `SHAPE_FULL` adds column(8, 13, 16) when the eye is inserted.
        if state.state_data & 4 == 0 {
            VoxelShape::boxes(&[(0.0, 0.0, 0.0, 16.0, 13.0, 16.0), (0.0, 13.0, 0.0, 8.0, 16.0, 16.0)])
        } else {
            VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 13.0, 16.0)
        }
    }
    fn is_immovable(&self) -> bool {
        true
    }
    fn is_signal_source(&self, _state: BlockState) -> bool {
        true
    }
    fn get_signal(&self, state: BlockState, _dir: Direction) -> u8 {
        // MC `getAnalogOutputSignal`: HAS_EYE ? 15 : 0.
        if state.state_data & 4 == 0 {
            15
        } else {
            0
        }
    }
}

/// Water behavior — water, flowing water.
pub struct WaterBehavior;

impl BlockBehavior for WaterBehavior {
    fn destroy_time(&self) -> f32 {
        -1.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Water
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_replaceable(&self, _state: BlockState) -> bool {
        true
    }
    fn is_randomly_ticking(&self, _state: BlockState) -> bool {
        true
    }
    fn is_fluid_source(&self) -> bool {
        true
    }
    fn explosion_resistance(&self) -> f32 {
        100.0
    }
}

/// Lava behavior — lava, flowing lava.
pub struct LavaBehavior;

impl BlockBehavior for LavaBehavior {
    fn destroy_time(&self) -> f32 {
        -1.0
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        15
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Lava
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_replaceable(&self, _state: BlockState) -> bool {
        true
    }
    fn is_randomly_ticking(&self, _state: BlockState) -> bool {
        true
    }
    fn is_fluid_source(&self) -> bool {
        true
    }
    fn explosion_resistance(&self) -> f32 {
        100.0
    }
}

/// Farmland behavior — farmland blocks.
pub struct FarmlandBehavior;

impl BlockBehavior for FarmlandBehavior {
    fn destroy_time(&self) -> f32 {
        0.6
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Dirt
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Gravel
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 15.0, 16.0)
    }
    fn is_randomly_ticking(&self, _state: BlockState) -> bool {
        true
    }
    fn is_farmland(&self) -> bool {
        true
    }
}

/// Redstone wire behavior.
pub struct RedstoneWireBehavior;

impl BlockBehavior for RedstoneWireBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Decoration
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 1.0, 16.0)
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_signal_source(&self, _state: BlockState) -> bool {
        true
    }
    fn is_redstone_wire(&self) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
}

/// Redstone torch behavior.
pub struct RedstoneTorchBehavior;

impl BlockBehavior for RedstoneTorchBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        7
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Decoration
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(6.0, 0.0, 6.0, 10.0, 10.0, 10.0)
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_signal_source(&self, _state: BlockState) -> bool {
        true
    }
    fn is_torch(&self) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
}

/// Redstone repeater behavior.
pub struct RepeaterBehavior;

impl BlockBehavior for RepeaterBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Decoration
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 2.0, 16.0)
    }
    fn is_signal_source(&self, _state: BlockState) -> bool {
        true
    }
    fn is_repeater(&self) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
}

/// Redstone comparator behavior.
pub struct ComparatorBehavior;

impl BlockBehavior for ComparatorBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Decoration
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 2.0, 16.0)
    }
    fn is_signal_source(&self, _state: BlockState) -> bool {
        true
    }
    fn is_comparator(&self) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
}

/// Button behavior.
pub struct ButtonBehavior {
    pub wooden: bool,
}

impl BlockBehavior for ButtonBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn material(&self) -> BlockMaterial {
        if self.wooden {
            BlockMaterial::Wood
        } else {
            BlockMaterial::Decoration
        }
    }
    fn sound_type(&self) -> BlockSoundType {
        if self.wooden {
            BlockSoundType::Wood
        } else {
            BlockSoundType::Stone
        }
    }
    fn is_signal_source(&self, _state: BlockState) -> bool {
        true
    }
    fn is_button(&self) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
}

/// Lever behavior.
pub struct LeverBehavior;

impl BlockBehavior for LeverBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Decoration
    }
    fn is_signal_source(&self, _state: BlockState) -> bool {
        true
    }
    fn is_lever(&self) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
}

/// Pressure plate behavior.
pub struct PressurePlateBehavior {
    pub wooden: bool,
}

impl BlockBehavior for PressurePlateBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn material(&self) -> BlockMaterial {
        if self.wooden {
            BlockMaterial::Wood
        } else {
            BlockMaterial::Stone
        }
    }
    fn is_signal_source(&self, _state: BlockState) -> bool {
        true
    }
    fn is_pressure_plate(&self) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
}

/// Door behavior.
pub struct DoorBehavior {
    pub wooden: bool,
}

impl BlockBehavior for DoorBehavior {
    fn destroy_time(&self) -> f32 {
        3.0
    }
    fn material(&self) -> BlockMaterial {
        if self.wooden {
            BlockMaterial::Wood
        } else {
            BlockMaterial::Metal
        }
    }
    fn sound_type(&self) -> BlockSoundType {
        if self.wooden {
            BlockSoundType::Wood
        } else {
            BlockSoundType::Metal
        }
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(0.0, 0.0, 0.0, 3.0, 16.0, 16.0)
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_openable(&self) -> bool {
        true
    }
    fn is_door(&self) -> bool {
        true
    }
}

/// Trapdoor behavior.
pub struct TrapdoorBehavior {
    pub wooden: bool,
}

impl BlockBehavior for TrapdoorBehavior {
    fn destroy_time(&self) -> f32 {
        3.0
    }
    fn material(&self) -> BlockMaterial {
        if self.wooden {
            BlockMaterial::Wood
        } else {
            BlockMaterial::Metal
        }
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 3.0, 16.0)
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_openable(&self) -> bool {
        true
    }
    fn is_trapdoor(&self) -> bool {
        true
    }
}

/// Fence gate behavior.
pub struct FenceGateBehavior;

impl BlockBehavior for FenceGateBehavior {
    fn destroy_time(&self) -> f32 {
        2.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_openable(&self) -> bool {
        true
    }
    fn is_fence_gate(&self) -> bool {
        true
    }
}

/// Fence behavior.
pub struct FenceBehavior;

impl BlockBehavior for FenceBehavior {
    fn destroy_time(&self) -> f32 {
        2.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_fence_like(&self) -> bool {
        true
    }
}

/// Wall behavior.
pub struct WallBehavior;

impl BlockBehavior for WallBehavior {
    fn destroy_time(&self) -> f32 {
        2.0
    }
    fn explosion_resistance(&self) -> f32 {
        6.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_wall(&self) -> bool {
        true
    }
}

/// Stairs behavior.
pub struct StairsBehavior {
    pub destroy_time: f32,
    pub explosion_resistance: f32,
    pub requires_tool: bool,
}

impl BlockBehavior for StairsBehavior {
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn explosion_resistance(&self) -> f32 {
        self.explosion_resistance
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        self.requires_tool
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_stairs(&self) -> bool {
        true
    }
}

/// Slab behavior.
pub struct SlabBehavior {
    pub destroy_time: f32,
    pub explosion_resistance: f32,
    pub requires_tool: bool,
}

impl BlockBehavior for SlabBehavior {
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn explosion_resistance(&self) -> f32 {
        self.explosion_resistance
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        self.requires_tool
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_slab(&self) -> bool {
        true
    }
}

/// Glass pane behavior.
pub struct PaneBehavior;

impl BlockBehavior for PaneBehavior {
    fn destroy_time(&self) -> f32 {
        0.3
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Glass
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Glass
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_pane(&self) -> bool {
        true
    }
    fn should_drop(&self) -> bool {
        false
    }
}

/// Iron bars behavior.
pub struct IronBarsBehavior;

impl BlockBehavior for IronBarsBehavior {
    fn destroy_time(&self) -> f32 {
        5.0
    }
    fn explosion_resistance(&self) -> f32 {
        6.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Metal
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_pane(&self) -> bool {
        true
    }
}

/// Rail behavior (MC `BaseRailBlock` family: rail / powered / detector /
/// activator). Detector rail is a redstone source (`getSignal` = 15 while
/// POWERED, `getDirectSignal` UP only); the other rails emit nothing.
pub struct RailBehavior {
    pub powered: bool,
}

impl BlockBehavior for RailBehavior {
    fn destroy_time(&self) -> f32 {
        0.7
    }
    fn explosion_resistance(&self) -> f32 {
        0.7
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Decoration
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Metal
    }
    fn can_be_waterlogged(&self) -> bool {
        true
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 2.0, 16.0)
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_rail(&self) -> bool {
        true
    }
    fn breaks_when_pushed(&self) -> bool {
        true
    }
    fn is_signal_source(&self, state: BlockState) -> bool {
        state.block_id.0 == crate::redstone::DETECTOR_RAIL.0
    }
    fn get_signal(&self, state: BlockState, _dir: Direction) -> u8 {
        // MC `DetectorRailBlock.getSignal`: POWERED ? 15 : 0.
        if state.block_id.0 == crate::redstone::DETECTOR_RAIL.0 && state_powered(state) {
            15
        } else {
            0
        }
    }
    fn get_direct_signal(&self, state: BlockState, dir: Direction) -> u8 {
        // MC `DetectorRailBlock.getDirectSignal`: UP only.
        if dir == Direction::Up {
            self.get_signal(state, dir)
        } else {
            0
        }
    }
}

/// TNT behavior.
pub struct TntBehavior;

impl BlockBehavior for TntBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Grass
    }
    fn is_flammable(&self) -> bool {
        true
    }
    fn fire_spread_speed(&self) -> u32 {
        15
    }
    fn flammability(&self) -> u32 {
        100
    }
}

/// Campfire behavior.
pub struct CampfireBehavior {
    pub light: u8,
}

impl BlockBehavior for CampfireBehavior {
    fn destroy_time(&self) -> f32 {
        2.0
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        self.light
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_campfire(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Bed behavior — MC `BedBlock` (Blocks.registerBed): strength 0.2, wood
/// sound, no occlusion, ignited by lava, push reaction DESTROY.
pub struct BedBehavior;

/// Egg block behavior — MC `TurtleEggBlock` / `SnifferEggBlock`
/// (Blocks.java:1500-1501): strength 0.5, metal sound, no occlusion
/// (turtle eggs additionally `randomTicks`, sniffer eggs scheduled-tick).
pub struct EggBlockBehavior {
    /// Which egg kind this behavior serves.
    pub kind: EggKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EggKind {
    Turtle,
    Sniffer,
}

impl BlockBehavior for EggBlockBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn explosion_resistance(&self) -> f32 {
        0.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Metal
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_turtle_egg(&self) -> bool {
        self.kind == EggKind::Turtle
    }
    fn is_sniffer_egg(&self) -> bool {
        self.kind == EggKind::Sniffer
    }
}

impl BedBehavior {
    fn rotated_box(dir: u8, (x1, y1, z1, x2, y2, z2): (f64, f64, f64, f64, f64, f64)) -> (f64, f64, f64, f64, f64, f64) {
        let apply = |x: f64, z: f64| -> (f64, f64) {
            match dir {
                0 => (x, z),                    // NORTH
                1 => (16.0 - x, 16.0 - z),      // SOUTH
                2 => (16.0 - z, x),             // WEST (ROT_Y_270)
                _ => (z, 16.0 - x),             // EAST (ROT_Y_90)
            }
        };
        let (a1, b1) = apply(x1, z1);
        let (a2, b2) = apply(x2, z2);
        (a1.min(a2), y1, b1.min(b2), a1.max(a2), y2, b1.max(b2))
    }
}

impl BlockBehavior for BedBehavior {
    fn destroy_time(&self) -> f32 {
        0.2
    }
    fn explosion_resistance(&self) -> f32 {
        0.2
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_bed(&self) -> bool {
        true
    }
    fn get_shape(&self, state: BlockState) -> VoxelShape {
        // MC `BedBlock.getShape`: `SHAPES.get(getConnectedDirection(state).getOpposite())`
        // with getConnectedDirection = PART == HEAD ? FACING.opposite() : FACING.
        // Bit layout: FACING bits 0-1 (north=0, south=1, west=2, east=3),
        // PART bit 2 (0=head, 1=foot). FOOT picks FACING.opposite() (h_raw
        // `^ 1`), HEAD picks FACING itself.
        let facing = state.state_data & 3;
        let part = (state.state_data >> 2) & 1;
        let dir = if part == 1 { facing ^ 1 } else { facing };
        let base = [
            (0.0, 0.0, 0.0, 16.0, 3.0, 9.0),   // mattress column(16, 3, 9)
            (0.0, 0.0, 0.0, 3.0, 3.0, 3.0),    // leg
            (0.0, 0.0, 13.0, 3.0, 3.0, 16.0),  // leg (BLOCK_ROT_Y_90 of the first)
        ];
        VoxelShape::boxes(&base.map(|b| Self::rotated_box(dir as u8, b)))
    }
    fn is_block_entity(&self) -> bool {
        // MC beds have a block entity for the color, but metavox models the
        // color in the block id — no block entity needed.
        false
    }
}

/// Sign behavior.
pub struct SignBehavior {
    pub wooden: bool,
}

impl BlockBehavior for SignBehavior {
    fn destroy_time(&self) -> f32 {
        1.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_sign(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Banner behavior.
pub struct BannerBehavior;

impl BlockBehavior for BannerBehavior {
    fn destroy_time(&self) -> f32 {
        1.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_banner(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Skull behavior.
pub struct SkullBehavior;

impl BlockBehavior for SkullBehavior {
    fn destroy_time(&self) -> f32 {
        1.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Decoration
    }
    fn is_skull(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Spawner behavior.
pub struct SpawnerBehavior;

impl BlockBehavior for SpawnerBehavior {
    fn destroy_time(&self) -> f32 {
        5.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Metal
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Chest behavior.
pub struct ChestBehavior;

impl BlockBehavior for ChestBehavior {
    fn destroy_time(&self) -> f32 {
        2.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Furnace behavior.
pub struct FurnaceBehavior;

impl BlockBehavior for FurnaceBehavior {
    fn destroy_time(&self) -> f32 {
        3.5
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Crafting table behavior.
pub struct CraftingTableBehavior;

impl BlockBehavior for CraftingTableBehavior {
    fn destroy_time(&self) -> f32 {
        2.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
}

/// Enchanting table behavior.
pub struct EnchantingTableBehavior;

impl BlockBehavior for EnchantingTableBehavior {
    fn destroy_time(&self) -> f32 {
        5.0
    }
    fn explosion_resistance(&self) -> f32 {
        1200.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Anvil behavior.
pub struct AnvilBehavior;

impl BlockBehavior for AnvilBehavior {
    fn destroy_time(&self) -> f32 {
        5.0
    }
    fn explosion_resistance(&self) -> f32 {
        1200.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::HeavyMetal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Anvil
    }
    fn has_gravity(&self) -> bool {
        true
    }
}

/// Beacon behavior.
pub struct BeaconBehavior;

impl BlockBehavior for BeaconBehavior {
    fn destroy_time(&self) -> f32 {
        3.0
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        15
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Glass
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
    fn is_opaque(&self, _state: BlockState) -> bool {
        false
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Piston behavior. MC PistonBaseBlock has no isSignalSource override.
pub struct PistonBehavior {
    pub sticky: bool,
}

impl BlockBehavior for PistonBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
    fn is_piston(&self) -> bool {
        true
    }
}

/// Observer behavior.
pub struct ObserverBehavior;

impl BlockBehavior for ObserverBehavior {
    fn destroy_time(&self) -> f32 {
        3.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
    fn is_observer(&self) -> bool {
        true
    }
    fn is_signal_source(&self, _state: BlockState) -> bool {
        true
    }
}

/// Hopper behavior.
pub struct HopperBehavior;

impl BlockBehavior for HopperBehavior {
    fn destroy_time(&self) -> f32 {
        3.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Metal
    }
    fn is_hopper(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Dispenser/Dropper behavior.
pub struct DispenserBehavior {
    pub is_dropper: bool,
}

impl BlockBehavior for DispenserBehavior {
    fn destroy_time(&self) -> f32 {
        3.5
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
    fn is_dispenser_like(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Cauldron behavior.
pub struct CauldronBehavior;

impl BlockBehavior for CauldronBehavior {
    fn destroy_time(&self) -> f32 {
        2.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Metal
    }
}

/// Note block behavior.
pub struct NoteBlockBehavior;

impl BlockBehavior for NoteBlockBehavior {
    fn destroy_time(&self) -> f32 {
        0.8
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
}

/// Jukebox behavior.
pub struct JukeboxBehavior;

impl BlockBehavior for JukeboxBehavior {
    fn destroy_time(&self) -> f32 {
        2.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Bookshelf behavior.
pub struct BookshelfBehavior;

impl BlockBehavior for BookshelfBehavior {
    fn destroy_time(&self) -> f32 {
        1.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
}

/// Chiseled bookshelf behavior.
pub struct ChiseledBookshelfBehavior;

impl BlockBehavior for ChiseledBookshelfBehavior {
    fn destroy_time(&self) -> f32 {
        1.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::ChiseledBookshelf
    }
    fn is_chiseled_bookshelf(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Lectern behavior.
pub struct LecternBehavior;

impl BlockBehavior for LecternBehavior {
    fn destroy_time(&self) -> f32 {
        2.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_block_entity(&self) -> bool {
        true
    }
    fn is_signal_source(&self, _state: BlockState) -> bool {
        true
    }
    fn get_signal(&self, state: BlockState, _dir: Direction) -> u8 {
        // MC `LecternBlock.getSignal`: POWERED ? 15 : 0. POWERED is an
        // inverted bool (false = bit 2 SET in raw state_data).
        if state.state_data & 4 == 0 {
            15
        } else {
            0
        }
    }
    fn get_direct_signal(&self, state: BlockState, dir: Direction) -> u8 {
        // MC `LecternBlock.getDirectSignal`: dir == UP && POWERED ? 15 : 0.
        if dir == Direction::Up && state.state_data & 4 == 0 {
            15
        } else {
            0
        }
    }
}

/// Bell behavior.
pub struct BellBehavior;

impl BlockBehavior for BellBehavior {
    fn destroy_time(&self) -> f32 {
        5.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::HeavyMetal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Anvil
    }
    fn is_block_entity(&self) -> bool {
        true
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        // MC `BellBlock`: `Shapes.or(column(6, 6, 13), column(8, 4, 6))` —
        // the clapper plus the bell body. Non-full, so the bell is not a
        // redstone conductor (MC BellBlock has no full-collision shape).
        VoxelShape::boxes(&[(6.0, 6.0, 6.0, 13.0, 13.0, 10.0), (8.0, 4.0, 8.0, 10.0, 6.0, 10.0)])
    }
    fn get_collision_shape(&self, state: BlockState) -> VoxelShape {
        self.get_shape(state)
    }
}

/// Crafter behavior (MC `CrafterBlock`).
pub struct CrafterBehavior;

impl BlockBehavior for CrafterBehavior {
    fn destroy_time(&self) -> f32 {
        1.5
    }
    fn explosion_resistance(&self) -> f32 {
        3.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Metal
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

// --- Small state helpers shared by the redstone behaviors -------------------

/// Raw value of a block's `power` property (0-15), if present.
fn state_power(state: BlockState) -> u8 {
    // POWER is the first property of both sensor blocks (bits 0-3 / 2-5).
    if state.block_id.0 == crate::redstone::SCULK_SENSOR.0 {
        (state.state_data & 0xF) as u8
    } else if state.block_id.0 == crate::redstone::CALIBRATED_SCULK_SENSOR.0 {
        ((state.state_data >> 2) & 0xF) as u8
    } else {
        0
    }
}

/// Horizontal facing raw value of a block with a 4-value `facing` property.
fn state_facing(state: BlockState) -> Option<Direction> {
    match state.state_data & 0b11 {
        0 => Some(Direction::North),
        1 => Some(Direction::South),
        2 => Some(Direction::West),
        _ => Some(Direction::East),
    }
}

/// Inverted-bool `powered` property (raw 0 = true).
fn state_powered(state: BlockState) -> bool {
    state.state_data & (1 << 4) == 0
}

/// Composter behavior.
pub struct ComposterBehavior;

impl BlockBehavior for ComposterBehavior {
    fn destroy_time(&self) -> f32 {
        0.6
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
}

/// Beehive behavior.
pub struct BeehiveBehavior;

impl BlockBehavior for BeehiveBehavior {
    fn destroy_time(&self) -> f32 {
        0.6
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wood
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Cake behavior.
pub struct CakeBehavior;

impl BlockBehavior for CakeBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Vegetable
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wool
    }
    fn is_cake(&self) -> bool {
        true
    }
}

/// Candle behavior.
pub struct CandleBehavior {
    pub light: u8,
}

impl BlockBehavior for CandleBehavior {
    fn destroy_time(&self) -> f32 {
        0.1
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        self.light
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Decoration
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Candle
    }
    fn is_candle(&self) -> bool {
        true
    }
}

/// Sculk behavior.
pub struct SculkBehavior;

impl BlockBehavior for SculkBehavior {
    fn destroy_time(&self) -> f32 {
        0.2
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Sculk
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Sculk
    }
    fn is_sculk(&self) -> bool {
        true
    }
}

/// Sculk sensor behavior (MC `SculkSensorBlock`, both variants).
pub struct SculkSensorBehavior;

impl BlockBehavior for SculkSensorBehavior {
    fn destroy_time(&self) -> f32 {
        1.5
    }
    fn explosion_resistance(&self) -> f32 {
        1.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Sculk
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::SculkSensor
    }
    fn is_sculk(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
    fn can_be_waterlogged(&self) -> bool {
        true
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        // MC `SculkSensorBlock.SHAPE`: `Block.column(16, 0, 8)` — a 16×8×16
        // half-block. Non-full → not a redstone conductor.
        VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 8.0, 16.0)
    }
    fn get_collision_shape(&self, state: BlockState) -> VoxelShape {
        self.get_shape(state)
    }
    fn is_signal_source(&self, _state: BlockState) -> bool {
        true
    }
    fn get_signal(&self, state: BlockState, dir: Direction) -> u8 {
        // MC `SculkSensorBlock.getSignal` = POWER. The calibrated sensor
        // returns 0 toward its FACING (`CalibratedSculkSensorBlock.getSignal`).
        let power = state_power(state);
        if state.block_id.0 == crate::redstone::CALIBRATED_SCULK_SENSOR.0
            && state_facing(state) == Some(dir)
        {
            0
        } else {
            power
        }
    }
    fn get_direct_signal(&self, state: BlockState, dir: Direction) -> u8 {
        // MC `SculkSensorBlock.getDirectSignal`: `direction == UP` only.
        if dir == Direction::Up {
            self.get_signal(state, dir)
        } else {
            0
        }
    }
}

/// Sculk shrieker behavior.
pub struct SculkShriekerBehavior;

impl BlockBehavior for SculkShriekerBehavior {
    fn destroy_time(&self) -> f32 {
        3.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Sculk
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::SculkShrieker
    }
    fn is_sculk(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Sculk catalyst behavior.
pub struct SculkCatalystBehavior;

impl BlockBehavior for SculkCatalystBehavior {
    fn destroy_time(&self) -> f32 {
        3.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Sculk
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::SculkCatalyst
    }
    fn is_sculk(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Dripstone behavior.
pub struct DripstoneBehavior;

impl BlockBehavior for DripstoneBehavior {
    fn destroy_time(&self) -> f32 {
        1.5
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::DripstoneBlock
    }
    fn is_dripstone(&self) -> bool {
        true
    }
}

/// Amethyst behavior.
pub struct AmethystBehavior;

impl BlockBehavior for AmethystBehavior {
    fn destroy_time(&self) -> f32 {
        1.5
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Amethyst
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Amethyst
    }
    fn is_amethyst(&self) -> bool {
        true
    }
}

/// Copper behavior — copper blocks that oxidize.
pub struct CopperBehavior {
    pub destroy_time: f32,
    pub explosion_resistance: f32,
    pub light: u8,
}

impl BlockBehavior for CopperBehavior {
    fn destroy_time(&self) -> f32 {
        self.destroy_time
    }
    fn explosion_resistance(&self) -> f32 {
        self.explosion_resistance
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn light_emission(&self, _state: BlockState) -> u8 {
        self.light
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Copper
    }
    fn is_copper(&self) -> bool {
        true
    }
}

/// Moss behavior.
pub struct MossBehavior;

impl BlockBehavior for MossBehavior {
    fn destroy_time(&self) -> f32 {
        0.1
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Moss
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Moss
    }
    fn is_moss(&self) -> bool {
        true
    }
}

/// Mud behavior.
pub struct MudBehavior;

impl BlockBehavior for MudBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Clay
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Mud
    }
    fn is_mud(&self) -> bool {
        true
    }
    fn get_speed_factor(&self) -> f32 {
        0.4
    }
}

/// Netherrack behavior.
pub struct NetherrackBehavior;

impl BlockBehavior for NetherrackBehavior {
    fn destroy_time(&self) -> f32 {
        0.4
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Netherrack
    }
}

/// Soul sand behavior.
pub struct SoulSandBehavior;

impl BlockBehavior for SoulSandBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Sand
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::SoulSand
    }
    fn get_speed_factor(&self) -> f32 {
        0.4
    }
}

/// Soul soil behavior.
pub struct SoulSoilBehavior;

impl BlockBehavior for SoulSoilBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Dirt
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::SoulSoil
    }
}

/// End stone behavior.
pub struct EndStoneBehavior;

impl BlockBehavior for EndStoneBehavior {
    fn destroy_time(&self) -> f32 {
        3.0
    }
    fn explosion_resistance(&self) -> f32 {
        9.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
}

/// Terracotta behavior.
pub struct TerracottaBehavior;

impl BlockBehavior for TerracottaBehavior {
    fn destroy_time(&self) -> f32 {
        1.25
    }
    fn explosion_resistance(&self) -> f32 {
        4.2
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Clay
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
    fn is_terracotta(&self) -> bool {
        true
    }
}

/// Concrete behavior.
pub struct ConcreteBehavior;

impl BlockBehavior for ConcreteBehavior {
    fn destroy_time(&self) -> f32 {
        1.8
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Stone
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Stone
    }
    fn is_concrete(&self) -> bool {
        true
    }
}

/// Concrete powder behavior (gravity).
pub struct ConcretePowderBehavior;

impl BlockBehavior for ConcretePowderBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Sand
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Sand
    }
    fn has_gravity(&self) -> bool {
        true
    }
}

/// Web behavior — cobweb.
pub struct WebBehavior;

impl BlockBehavior for WebBehavior {
    fn destroy_time(&self) -> f32 {
        4.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Web
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Wool
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Full
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn entity_inside(&self, _ctx: &mut BlockContext, _pos: BlockPos, _state: BlockState) {
        // Entities in cobweb move very slowly.
        // Movement slowdown is handled in the entity system.
    }
}

/// Slime behavior.
pub struct SlimeBehavior;

impl BlockBehavior for SlimeBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Clay
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Slime
    }
    fn get_friction(&self) -> f32 {
        0.8
    }
}

/// Honey behavior.
pub struct HoneyBehavior;

impl BlockBehavior for HoneyBehavior {
    fn destroy_time(&self) -> f32 {
        0.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Clay
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Honey
    }
    fn get_friction(&self) -> f32 {
        0.8
    }
    fn get_speed_factor(&self) -> f32 {
        0.4
    }
}

/// Powder snow behavior.
pub struct PowderSnowBehavior;

impl BlockBehavior for PowderSnowBehavior {
    fn destroy_time(&self) -> f32 {
        0.25
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::PowderSnow
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::PowderSnow
    }
    fn get_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn entity_inside(&self, _ctx: &mut BlockContext, _pos: BlockPos, _state: BlockState) {
        // Entities sink into powder snow.
        // Handled in entity system.
    }
}

/// Trial spawner behavior.
pub struct TrialSpawnerBehavior;

impl BlockBehavior for TrialSpawnerBehavior {
    fn destroy_time(&self) -> f32 {
        5.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::TrialSpawner
    }
    fn is_trial_spawner(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Vault behavior.
pub struct VaultBehavior;

impl BlockBehavior for VaultBehavior {
    fn destroy_time(&self) -> f32 {
        5.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Vault
    }
    fn is_vault(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Creaking heart behavior.
pub struct CreakingHeartBehavior;

impl BlockBehavior for CreakingHeartBehavior {
    fn destroy_time(&self) -> f32 {
        5.0
    }
    fn requires_correct_tool_for_drops(&self) -> bool {
        true
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Wood
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::CreakingHeart
    }
    fn is_creaking_heart(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Resin behavior.
pub struct ResinBehavior;

impl BlockBehavior for ResinBehavior {
    fn destroy_time(&self) -> f32 {
        0.5
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Clay
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Resin
    }
    fn is_resin(&self) -> bool {
        true
    }
}

/// Resin clump behavior — MC `Blocks.RESIN_CLUMP` (MultifaceBlock):
/// instabreak, replaceable, no collision, resin sound, lit by lava.
pub struct ResinClumpBehavior;

impl BlockBehavior for ResinClumpBehavior {
    fn destroy_time(&self) -> f32 {
        0.0 // instabreak
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Clay
    }
    fn sound_type(&self) -> BlockSoundType {
        BlockSoundType::Resin
    }
    fn is_resin(&self) -> bool {
        true
    }
    fn get_collision_shape(&self, _state: BlockState) -> VoxelShape {
        VoxelShape::Empty // noCollision
    }
    fn has_collision(&self, _state: BlockState) -> bool {
        false
    }
    fn is_replaceable(&self, _state: BlockState) -> bool {
        true
    }
    fn light_block(&self, _state: BlockState) -> u8 {
        0 // thin face block, light passes
    }
}

/// Command block behavior.
pub struct CommandBlockBehavior;

impl BlockBehavior for CommandBlockBehavior {
    fn destroy_time(&self) -> f32 {
        -1.0
    }
    fn explosion_resistance(&self) -> f32 {
        3600000.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn is_immovable(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Structure block behavior.
pub struct StructureBlockBehavior;

impl BlockBehavior for StructureBlockBehavior {
    fn destroy_time(&self) -> f32 {
        -1.0
    }
    fn explosion_resistance(&self) -> f32 {
        3600000.0
    }
    fn material(&self) -> BlockMaterial {
        BlockMaterial::Metal
    }
    fn is_immovable(&self) -> bool {
        true
    }
    fn is_block_entity(&self) -> bool {
        true
    }
}

/// Block behavior registry — maps BlockId to behavior instances.
pub struct BlockBehaviorRegistry {
    behaviors: Vec<Box<dyn BlockBehavior>>,
}

impl BlockBehaviorRegistry {
    pub fn new() -> Self {
        BlockBehaviorRegistry {
            behaviors: Vec::new(),
        }
    }

    /// Register a behavior for a block ID.
    pub fn register(&mut self, block_id: u16, behavior: Box<dyn BlockBehavior>) {
        // Ensure the vector is large enough.
        while self.behaviors.len() <= block_id as usize {
            self.behaviors.push(Box::new(DefaultBehavior));
        }
        self.behaviors[block_id as usize] = behavior;
    }

    /// Get the behavior for a block ID.
    pub fn get(&self, block_id: u16) -> &dyn BlockBehavior {
        if (block_id as usize) < self.behaviors.len() {
            self.behaviors[block_id as usize].as_ref()
        } else {
            &DefaultBehavior
        }
    }

    /// Get the behavior for a block state.
    pub fn get_for_state(&self, state: BlockState) -> &dyn BlockBehavior {
        self.get(state.block_id.0)
    }

    /// Register all default behaviors (covers BlockRegistry IDs 0-137).
    pub fn register_defaults(&mut self) {
        // 0: air
        self.register(0, Box::new(AirBehavior));
        // 1: stone
        self.register(1, Box::new(StoneBehavior::new(1.5, 6.0)));
        // 2-3: dirt, grass_block
        self.register(2, Box::new(DirtBehavior { destroy_time: 0.5, sound: BlockSoundType::Gravel }));
        self.register(3, Box::new(DirtBehavior { destroy_time: 0.6, sound: BlockSoundType::Grass }));
        // 4: water
        self.register(4, Box::new(WaterBehavior));
        // 5: bedrock
        self.register(5, Box::new(BedrockBehavior));
        // 6-7: sand, gravel
        self.register(6, Box::new(SandBehavior { destroy_time: 0.5, sound: BlockSoundType::Sand }));
        self.register(7, Box::new(SandBehavior { destroy_time: 0.6, sound: BlockSoundType::Gravel }));
        // 8: calcite
        self.register(8, Box::new(StoneBehavior::new(0.75, 0.75)));
        // 9: coarse_dirt
        self.register(9, Box::new(DirtBehavior { destroy_time: 0.5, sound: BlockSoundType::Gravel }));
        // 10: deepslate
        self.register(10, Box::new(StoneBehavior::new(3.0, 6.0)));
        // 11: ice
        self.register(11, Box::new(IceBehavior { friction: 0.98, destroy_time: 0.5 }));
        // 12: mud
        self.register(12, Box::new(MudBehavior));
        // 13: mycelium
        self.register(13, Box::new(DirtBehavior { destroy_time: 0.6, sound: BlockSoundType::Grass }));
        // 14: orange_terracotta
        self.register(14, Box::new(TerracottaBehavior));
        // 15: packed_ice
        self.register(15, Box::new(IceBehavior { friction: 0.98, destroy_time: 0.5 }));
        // 16: podzol
        self.register(16, Box::new(DirtBehavior { destroy_time: 0.5, sound: BlockSoundType::Gravel }));
        // 17: powder_snow
        self.register(17, Box::new(PowderSnowBehavior));
        // 18: red_sand
        self.register(18, Box::new(SandBehavior { destroy_time: 0.5, sound: BlockSoundType::Sand }));
        // 19-20: red_sandstone, sandstone
        self.register(19, Box::new(StoneBehavior::new(0.8, 0.8)));
        self.register(20, Box::new(StoneBehavior::new(0.8, 0.8)));
        // 21: snow_block
        self.register(21, Box::new(SnowBehavior));
        // 22-27: terracotta family
        for id in 22u16..=27 {
            self.register(id, Box::new(TerracottaBehavior));
        }
        // 28: lava
        self.register(28, Box::new(LavaBehavior));
        // 29-31: logs
        for id in 29u16..=31 {
            self.register(id, Box::new(WoodBehavior { destroy_time: 2.0, explosion_resistance: 2.0 }));
        }
        // 32-34: leaves
        for id in 32u16..=34 {
            self.register(id, Box::new(LeavesBehavior { destroy_time: 0.2 }));
        }
        // 35-36: short_grass, fern
        for id in 35u16..=36 {
            self.register(id, Box::new(PlantBehavior { sound: BlockSoundType::Grass }));
        }
        // 37-40: tall_grass / large_fern (lower + upper)
        for id in 37u16..=40 {
            self.register(id, Box::new(TallPlantBehavior));
        }
        // 41-42: dandelion, poppy
        self.register(41, Box::new(PlantBehavior { sound: BlockSoundType::Grass }));
        self.register(42, Box::new(PlantBehavior { sound: BlockSoundType::Grass }));
        // 43-45: saplings
        for id in 43u16..=45 {
            self.register(id, Box::new(SaplingBehavior));
        }
        // 46-52: small flowers
        for id in 46u16..=52 {
            self.register(id, Box::new(PlantBehavior { sound: BlockSoundType::Grass }));
        }
        // 53-68: ores
        let ore_ids: Vec<(u16, BlockSoundType)> = vec![
            (53, BlockSoundType::Stone),       // coal ore
            (54, BlockSoundType::Deepslate),   // deepslate coal ore
            (55, BlockSoundType::Stone),       // iron ore
            (56, BlockSoundType::Deepslate),   // deepslate iron ore
            (57, BlockSoundType::Stone),       // copper ore
            (58, BlockSoundType::Deepslate),   // deepslate copper ore
            (59, BlockSoundType::Stone),       // gold ore
            (60, BlockSoundType::Deepslate),   // deepslate gold ore
            (61, BlockSoundType::Stone),       // redstone ore
            (62, BlockSoundType::Deepslate),   // deepslate redstone ore
            (63, BlockSoundType::Stone),       // lapis ore
            (64, BlockSoundType::Deepslate),   // deepslate lapis ore
            (65, BlockSoundType::Stone),       // diamond ore
            (66, BlockSoundType::Deepslate),   // deepslate diamond ore
            (67, BlockSoundType::Stone),       // emerald ore
            (68, BlockSoundType::Deepslate),   // deepslate emerald ore
        ];
        for (id, sound) in ore_ids {
            self.register(id, Box::new(OreBehavior {
                destroy_time: 3.0,
                explosion_resistance: 3.0,
                sound,
            }));
        }
        // 69: clay
        self.register(69, Box::new(ClayBehavior));
        // 70: snow layers
        self.register(70, Box::new(SnowBehavior));
        // 71-75: seagrass, tall seagrass, kelp
        for id in 71u16..=75 {
            self.register(id, Box::new(PlantBehavior { sound: BlockSoundType::WetGrass }));
        }
        // 76-78: mushroom blocks / stem
        for id in 76u16..=78 {
            self.register(id, Box::new(WoodBehavior { destroy_time: 0.2, explosion_resistance: 0.2 }));
        }
        // 79: netherrack
        self.register(79, Box::new(NetherrackBehavior));
        // 80-81: soul sand, soul soil
        self.register(80, Box::new(SoulSandBehavior));
        self.register(81, Box::new(SoulSoilBehavior));
        // 82-83: basalt, blackstone
        self.register(82, Box::new(StoneBehavior::new(1.25, 4.2)));
        self.register(83, Box::new(StoneBehavior::new(1.5, 6.0)));
        // 84-85: nylium
        self.register(84, Box::new(DirtBehavior { destroy_time: 0.4, sound: BlockSoundType::Nylium }));
        self.register(85, Box::new(DirtBehavior { destroy_time: 0.4, sound: BlockSoundType::Nylium }));
        // 86-87: wart blocks
        self.register(86, Box::new(WoodBehavior { destroy_time: 1.0, explosion_resistance: 1.0 }));
        self.register(87, Box::new(WoodBehavior { destroy_time: 1.0, explosion_resistance: 1.0 }));
        // 88: end_stone
        self.register(88, Box::new(EndStoneBehavior));
        // 89: oak_door
        self.register(89, Box::new(DoorBehavior { wooden: true }));
        // 90: oak_stairs
        self.register(90, Box::new(StairsBehavior { destroy_time: 2.0, explosion_resistance: 3.0, requires_tool: false }));
        // 91: oak_slab
        self.register(91, Box::new(SlabBehavior { destroy_time: 2.0, explosion_resistance: 3.0, requires_tool: false }));
        // 92: oak_fence
        self.register(92, Box::new(FenceBehavior));
        // 93: cobblestone_wall
        self.register(93, Box::new(WallBehavior));
        // 94: torch
        self.register(94, Box::new(TorchBehavior { light: 14 }));
        // 95: crafting_table
        self.register(95, Box::new(CraftingTableBehavior));
        // 96: furnace
        self.register(96, Box::new(FurnaceBehavior));
        // 97: farmland
        self.register(97, Box::new(FarmlandBehavior));
        // 98: tnt
        self.register(98, Box::new(TntBehavior));
        // 99: glass_pane
        self.register(99, Box::new(PaneBehavior));
        // 100: iron_door
        self.register(100, Box::new(DoorBehavior { wooden: false }));
        // 101: stone_stairs
        self.register(101, Box::new(StairsBehavior { destroy_time: 2.0, explosion_resistance: 6.0, requires_tool: true }));
        // 102: stone_slab
        self.register(102, Box::new(SlabBehavior { destroy_time: 2.0, explosion_resistance: 6.0, requires_tool: true }));
        // 103: obsidian — destroy 50, resistance 1200
        self.register(103, Box::new(StoneBehavior { destroy_time: 50.0, explosion_resistance: 1200.0, requires_tool: true }));
        // 104: cobblestone
        self.register(104, Box::new(StoneBehavior::new(2.0, 6.0)));
        // 105: magma_block
        self.register(105, Box::new(MagmaBehavior));
        // 106: bubble_column
        self.register(106, Box::new(BubbleColumnBehavior));
        // 136: fire — MC Blocks.FIRE (light 15, non-solid, replaceable)
        self.register(136, Box::new(FireBehavior { light: 15 }));
        // 137: soul_fire — MC Blocks.SOUL_FIRE (light 10, never spreads)
        self.register(137, Box::new(SoulFireBehavior));
        // 138: cake — MC Blocks.CAKE (bites 0-6, no drops)
        self.register(138, Box::new(CakeBehavior));
        // 139: iron_block — MC Blocks.IRON_BLOCK (hardness 5, resistance 6)
        self.register(139, Box::new(MetalBehavior { destroy_time: 5.0, explosion_resistance: 6.0, sound: BlockSoundType::Metal }));
        // 140: carved_pumpkin — MC Blocks.CARVED_PUMPKIN (hardness 1, resistance 1)
        self.register(140, Box::new(PumpkinBehavior));
        // 141: jack_o_lantern — MC Blocks.JACK_O_LANTERN (hardness 1, resistance 1, light 15)
        self.register(141, Box::new(JackOLanternBehavior));
        // 143: nether_portal — MC Blocks.NETHER_PORTAL (light 11, non-solid, immovable)
        self.register(143, Box::new(PortalBehavior { light: 11 }));
        // 144: creaking_heart — MC Blocks.CREAKING_HEART (hardness 5,
        // resistance 5, wood sound, block entity; spawns creakings)
        self.register(144, Box::new(CreakingHeartBehavior));
        // 145-146: pale_oak_log / pale_oak_wood — MC LogBlock / WoodBlock.
        self.register(145, Box::new(WoodBehavior { destroy_time: 2.0, explosion_resistance: 2.0 }));
        self.register(146, Box::new(WoodBehavior { destroy_time: 2.0, explosion_resistance: 2.0 }));
        // 147: resin_clump — MC Blocks.RESIN_CLUMP (MultifaceBlock).
        self.register(147, Box::new(ResinClumpBehavior));
        // 148: end_portal_frame — MC Blocks.END_PORTAL_FRAME (unbreakable,
        // light 1, glass sound; eye + analog output).
        self.register(148, Box::new(EndPortalFrameBehavior));
        // 149: end_portal — MC Blocks.END_PORTAL (light 15, non-solid,
        // immovable; teleports on entityInside).
        self.register(149, Box::new(PortalBehavior { light: 15 }));
        // 150-165: beds — MC BedBlock (strength 0.2, wood sound, no
        // occlusion, ignited by lava).
        for id in 150u16..=165 {
            self.register(id, Box::new(BedBehavior));
        }
        // 166: turtle_egg — MC TurtleEggBlock (strength 0.5, metal sound,
        // randomTicks, noOcclusion, push reaction DESTROY).
        self.register(166, Box::new(EggBlockBehavior { kind: EggKind::Turtle }));
        // 167: sniffer_egg — MC SnifferEggBlock (strength 0.5, metal sound,
        // noOcclusion).
        self.register(167, Box::new(EggBlockBehavior { kind: EggKind::Sniffer }));
        // 168: respawn_anchor — MC RespawnAnchorBlock (strength 50,
        // resistance 1200, stone sound, requires a pickaxe).
        self.register(168, Box::new(StoneBehavior::new(50.0, 1200.0)));
        // 169: bell — MC BellBlock (strength 5, resistance 1200, stone sound).
        self.register(169, Box::new(StoneBehavior::new(5.0, 1200.0)));
        // 170-171: suspicious blocks — MC BrushableBlock (strength 0.25,
        // DESTROY push reaction, falls when unsupported).
        self.register(170, Box::new(BrushableBlockBehavior { sound: BlockSoundType::SuspiciousSand }));
        self.register(171, Box::new(BrushableBlockBehavior { sound: BlockSoundType::SuspiciousGravel }));
        // 172: decorated pot — MC DecoratedPotBlock (strength 0/0, DESTROY).
        self.register(172, Box::new(DecoratedPotBehavior));
        // 173: end gateway — MC EndGatewayBlock (unbreakable, no collision,
        // light 15, no drops, unpushable).
        self.register(173, Box::new(EndGatewayBehavior));
        // 174: lectern — MC LecternBlock (strength 2.5, wood sound, block
        // entity; emits signal 15 when POWERED, direct signal up).
        self.register(174, Box::new(LecternBehavior));
        // 175-176: sculk sensors — MC SculkSensorBlock (strength 1.5,
        // sculk sound, waterloggable, non-full half-block, signal = POWER).
        self.register(175, Box::new(SculkSensorBehavior));
        self.register(176, Box::new(SculkSensorBehavior));
        // 177-180: rails — MC BaseRailBlock family (strength 0.7, metal
        // sound, no collision; detector rail is a signal source).
        for id in 177u16..=180 {
            self.register(id, Box::new(RailBehavior { powered: false }));
        }
        // 181: crafter — MC CrafterBlock (strength 1.5/3.5, metal sound).
        self.register(181, Box::new(CrafterBehavior));
        // 182-184: command blocks — MC CommandBlock family (unbreakable,
        // immovable, metal sound).
        for id in 182u16..=184 {
            self.register(id, Box::new(CommandBlockBehavior));
        }
    }
}

impl Default for BlockBehaviorRegistry {
    fn default() -> Self {
        let mut registry = BlockBehaviorRegistry::new();
        registry.register_defaults();
        registry
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voxel_shape_box_from_pixels() {
        let shape = VoxelShape::box_shape(0.0, 0.0, 0.0, 16.0, 8.0, 16.0);
        match shape {
            VoxelShape::Boxes(boxes) => {
                assert_eq!(boxes.len(), 1);
                let b = &boxes[0];
                assert!((b.min.y - 0.0).abs() < 1e-9);
                assert!((b.max.y - 0.5).abs() < 1e-9);
            }
            _ => panic!("expected Boxes"),
        }
    }

    #[test]
    fn voxel_shape_full_and_empty() {
        assert!(VoxelShape::Full.is_full());
        assert!(!VoxelShape::Full.is_empty());
        assert!(VoxelShape::Empty.is_empty());
        assert!(!VoxelShape::Empty.is_full());
    }

    #[test]
    fn default_behavior_is_noop() {
        let b = DefaultBehavior;
        assert!(matches!(b.get_shape(BlockState::AIR), VoxelShape::Full));
        assert!(!b.is_replaceable(BlockState::AIR));
        assert!(!b.is_randomly_ticking(BlockState::AIR));
        assert_eq!(b.light_emission(BlockState::AIR), 0);
    }

    #[test]
    fn block_context_rand() {
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rv = 42u32;
        let mut ctx = BlockContext {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 100,
            rand_value: &mut rv,
        };
        let v1 = ctx.rand_int(7);
        let v2 = ctx.rand_int(7);
        assert!(v1 < 7);
        assert!(v2 < 7);
    }

    #[test]
    fn registry_returns_default_for_unknown() {
        let registry = BlockBehaviorRegistry::new();
        let b = registry.get(9999);
        assert!(matches!(b.get_shape(BlockState::AIR), VoxelShape::Full));
    }

    #[test]
    fn registry_returns_registered_behavior() {
        let mut registry = BlockBehaviorRegistry::new();
        registry.register(1, Box::new(StoneBehavior::new(1.5, 6.0)));
        let b = registry.get(1);
        assert_eq!(b.destroy_time(), 1.5);
        assert_eq!(b.explosion_resistance(), 6.0);
        assert!(b.requires_correct_tool_for_drops());
    }

    #[test]
    fn fire_behaviors() {
        // MC FireBlock properties: replaceable, noCollision, instabreak,
        // lightLevel 15, WOOL sound, pushReaction DESTROY, no randomTicks.
        let fire = FireBehavior { light: 15 };
        let st = BlockState::AIR;
        assert_eq!(fire.destroy_time(), 0.0);
        assert_eq!(fire.light_emission(st), 15);
        assert!(matches!(fire.material(), BlockMaterial::Fire));
        assert!(matches!(fire.sound_type(), BlockSoundType::Wool));
        match fire.get_shape(st) {
            VoxelShape::Boxes(boxes) => {
                assert_eq!(boxes.len(), 1);
                assert!((boxes[0].max.y - (1.0 / 16.0)).abs() < 1e-9);
            }
            _ => panic!("fire shape must be a 1px-tall box"),
        }
        assert!(fire.get_collision_shape(st).is_empty());
        assert!(!fire.has_collision(st));
        assert!(fire.is_replaceable(st));
        assert!(!fire.is_randomly_ticking(st));
        assert!(fire.breaks_when_pushed());

        // Soul fire: identical except light level 10.
        let soul = SoulFireBehavior;
        assert_eq!(soul.light_emission(st), 10);
        assert_eq!(soul.destroy_time(), 0.0);
        assert!(soul.is_replaceable(st));
        assert!(!soul.is_randomly_ticking(st));

        // Wired into the default registry at fire=136, soul_fire=137.
        let mut registry = BlockBehaviorRegistry::new();
        registry.register_defaults();
        assert_eq!(registry.get(136).light_emission(st), 15);
        assert_eq!(registry.get(137).light_emission(st), 10);
        assert!(registry.get(136).get_collision_shape(st).is_empty());
        assert!(registry.get(137).get_collision_shape(st).is_empty());
    }

    #[derive(Default)]
    struct TestWorld {
        blocks: std::collections::HashMap<BlockPos, BlockState>,
    }

    impl BlockWorld for TestWorld {
        fn get_block(&self, pos: BlockPos) -> BlockState {
            self.blocks.get(&pos).copied().unwrap_or(BlockState::AIR)
        }
        fn set_block(&mut self, pos: BlockPos, state: BlockState) {
            self.blocks.insert(pos, state);
        }
    }
}
