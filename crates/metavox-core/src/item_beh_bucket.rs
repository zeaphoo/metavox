//! Bucket item behaviors — MC 1.21.11 `BucketItem`, `MobBucketItem` (the
//! fish/axolotl/tadpole bucket class, named `EntityBucketItem` in some
//! mappings) and `SolidBucketItem` (powder snow bucket).
//!
//! Mirrors:
//! - `BucketItem` — the empty bucket picks up fluid sources (MC
//!   `BucketPickup.pickupBlock` path) and powder snow; water/lava buckets
//!   place their fluid (`BucketItem.emptyContents`).
//! - `MobBucketItem` — releasing the contained mob returns an empty bucket
//!   (`MobBucketItem.checkExtraContent` + `playEmptySound`).
//! - `SolidBucketItem` — the powder snow bucket places a powder snow block.
//!
//! The milk bucket is a consumable (see `item_beh_consumables.rs`) and is
//! not handled here. Entity construction happens in the app layer via
//! `ItemEvent::SpawnEntity` — core cannot depend on metavox-entity.
//!
//! TODO(parity): `DispensibleContainerItem.emptyContents` is also invoked by
//! dispensers (`DispenseItemBehavior` bucket paths); metavox dispensers do
//! not run item behaviors yet, so that path is unimplemented.

use std::sync::Arc;

use crate::behavior::{BlockBehaviorRegistry, BlockMaterial, BlockWorld, InteractionResult};
use crate::block::{BlockId, BlockState};
use crate::direction::Direction;
use crate::fluid::{LAVA, WATER};
use crate::item::{ItemId, ItemStack};
use crate::item_behavior::{
    ItemBehavior, ItemBehaviorRegistry, ItemEvent, PlayerCtx, UseCtx, UseOnCtx,
};
use crate::tick::BlockPos;

/// Powder snow block id (registry.rs / `BlockBehaviorRegistry::register_defaults`:
/// 17 = powder_snow).
const POWDER_SNOW: u16 = 17;

// MC `SoundEvents` bucket sound ids (verified against 1.21.11 SoundEvents.java).
const SOUND_FILL: &str = "minecraft:item.bucket.fill";
const SOUND_FILL_LAVA: &str = "minecraft:item.bucket.fill_lava";
const SOUND_FILL_POWDER_SNOW: &str = "minecraft:item.bucket.fill_powder_snow";
const SOUND_EMPTY: &str = "minecraft:item.bucket.empty";
const SOUND_EMPTY_LAVA: &str = "minecraft:item.bucket.empty_lava";
const SOUND_EMPTY_POWDER_SNOW: &str = "minecraft:item.bucket.empty_powder_snow";
const SOUND_EMPTY_FISH: &str = "minecraft:item.bucket.empty_fish";
const SOUND_EMPTY_AXOLOTL: &str = "minecraft:item.bucket.empty_axolotl";
const SOUND_EMPTY_TADPOLE: &str = "minecraft:item.bucket.empty_tadpole";

/// Player eye height for the `use` raycast (MC `Player.getEyeHeight`).
const PLAYER_EYE_HEIGHT: f64 = 1.62;

/// Clicked block offset onto the clicked face — MC
/// `UseOnContext.getClickedPos().relative(getClickedFace())`.
fn face_target(pos: BlockPos, face: Direction) -> BlockPos {
    let n = face.normal();
    [pos[0] + n.x, pos[1] + n.y, pos[2] + n.z]
}

/// Sound position for block-targeted bucket sounds — MC plays them at
/// `Vec3.atCenterOf(blockPos)`.
fn block_center(pos: BlockPos) -> [f64; 3] {
    [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5]
}

/// In-place hand-stack exchange — MC `ItemUtils.createFilledResult` (pickup)
/// and `BucketItem.getEmptySuccessItem` (emptying). Creative players
/// (`player.hasInfiniteMaterials()`) keep the original stack.
fn exchange_stack(stack: &mut ItemStack, creative: bool, result_id: &str) {
    if creative {
        return;
    }
    if stack.count > 1 {
        // TODO(parity): MC `ItemUtils.createFilledResult` inserts the result
        // bucket into the player's inventory (dropping it if it does not
        // fit); core behaviors can only mutate the hand stack, so the hand
        // stack is shrunk by one and the extra result is lost.
        stack.count -= 1;
        return;
    }
    stack.item = ItemId::new(result_id);
}

/// MC `emptyContents` replaceability test (`blockstate.canBeReplaced(fluid)`
/// plus the air / empty-collision cases). Sneaking players can only place
/// into air (MC `flag4 = isAir || ok && (!sneaking || hitResult == null)`;
/// the `use`/`useOn` paths always carry a hit result).
fn placeable(blocks: &BlockBehaviorRegistry, state: BlockState, sneaking: bool) -> bool {
    if state.is_air() {
        return true;
    }
    let beh = blocks.get_for_state(state);
    (!sneaking && beh.is_replaceable(state)) || !beh.has_collision(state)
}

// ---------------------------------------------------------------------------
// Empty bucket — MC `BucketItem` with `Fluids.EMPTY`
// ---------------------------------------------------------------------------

/// MC `BucketItem` (empty): picking up a fluid source block or powder snow
/// fills the bucket (water / lava / powder snow).
pub struct EmptyBucketBehavior {
    blocks: Arc<BlockBehaviorRegistry>,
}

impl EmptyBucketBehavior {
    /// MC `BucketItem.use` pickup branch (`block instanceof BucketPickup`).
    /// On success the block at `pos` becomes air (MC
    /// `LiquidBlock.pickupBlock` / `PowderSnowBlock.pickupBlock`) and the
    /// filled bucket item id + fill sound id are returned.
    fn pickup(
        &self,
        world: &mut dyn BlockWorld,
        pos: BlockPos,
    ) -> Option<(&'static str, &'static str)> {
        let state = world.get_block(pos);
        if state.block_id.0 == POWDER_SNOW {
            // MC `PowderSnowBlock` implements `BucketPickup` with
            // `SoundEvents.BUCKET_FILL_POWDER_SNOW`.
            world.set_block(pos, BlockState::AIR);
            return Some(("minecraft:powder_snow_bucket", SOUND_FILL_POWDER_SNOW));
        }
        let beh = self.blocks.get_for_state(state);
        // MC `ClipContext.Fluid.SOURCE_ONLY`: only source blocks can be
        // picked up. `state_data == 0` is the fluid source level (see the
        // level encoding in `crate::fluid`; MC `LiquidBlock.pickupBlock`
        // checks `LEVEL == 0`). The material check picks the right bucket.
        if beh.is_fluid_source() && state.state_data == 0 {
            let (filled, sound) = match beh.material() {
                BlockMaterial::Water => ("minecraft:water_bucket", SOUND_FILL),
                BlockMaterial::Lava => ("minecraft:lava_bucket", SOUND_FILL_LAVA),
                _ => return None,
            };
            world.set_block(pos, BlockState::AIR);
            return Some((filled, sound));
        }
        None
    }

    /// Common success path — fill sound + hand-stack exchange + `SUCCESS`.
    fn filled(
        events: &mut Vec<ItemEvent>,
        player: PlayerCtx,
        stack: &mut ItemStack,
        result: (&'static str, &'static str),
    ) -> InteractionResult {
        let (filled, sound) = result;
        // MC plays the pickup sound at the player
        // (`player.playSound(sound, 1.0F, 1.0F)`).
        events.push(ItemEvent::PlaySound {
            id: sound.to_string(),
            pos: player.position,
        });
        exchange_stack(stack, player.is_creative, filled);
        InteractionResult::Success
    }
}

impl ItemBehavior for EmptyBucketBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        // Core exposes the pickup on `use_on` as well (clicking the fluid
        // block directly); in MC the same pickup happens through the `use`
        // raycast alone.
        match self.pickup(ctx.world, ctx.clicked_pos) {
            Some(r) => Self::filled(&mut ctx.events, ctx.player, stack, r),
            // TODO(parity): MC returns FAIL when the targeted block is not
            // pickup-able; core returns Pass so the app layer can fall
            // through to other processing.
            None => InteractionResult::Pass,
        }
    }

    fn use_item(&self, ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        // MC `BucketItem.use`: `getPlayerPOVHitResult` with
        // `ClipContext.Fluid.SOURCE_ONLY`. Core approximates the raycast by
        // stepping along the view vector (same approach as
        // `SpawnEggBehavior::use_item`).
        // TODO(parity): MC's clip stops at the first solid block shape hit,
        // so fluids behind walls are unreachable; core steps through all
        // blocks and only tests fluid sources.
        let deg = std::f64::consts::PI / 180.0;
        let (sy, cy) = (ctx.player.yaw as f64 * deg).sin_cos();
        let (sp, cp) = (ctx.player.pitch as f64 * deg).sin_cos();
        let dir = [-sy * cp, -sp, cy * cp];
        let reach = if ctx.player.is_creative { 5.0 } else { 4.5 };
        let mut t = 0.0;
        let mut last: Option<BlockPos> = None;
        while t <= reach {
            let px = ctx.player.position[0] + dir[0] * t;
            let py = ctx.player.position[1] + PLAYER_EYE_HEIGHT + dir[1] * t;
            let pz = ctx.player.position[2] + dir[2] * t;
            let pos = [px.floor() as i32, py.floor() as i32, pz.floor() as i32];
            t += 0.05;
            if last == Some(pos) {
                continue;
            }
            last = Some(pos);
            if let Some(r) = self.pickup(ctx.world, pos) {
                return Self::filled(&mut ctx.events, ctx.player, stack, r);
            }
        }
        InteractionResult::Pass // MC `HitResult.Type.MISS`
    }
}

// ---------------------------------------------------------------------------
// Water / lava bucket — MC `BucketItem` with a fluid content
// ---------------------------------------------------------------------------

/// MC `BucketItem` (water/lava): placing empties the bucket and sets the
/// fluid source block (`BucketItem.emptyContents`).
pub struct FilledBucketBehavior {
    /// `true` for the lava bucket, `false` for the water bucket.
    lava: bool,
    blocks: Arc<BlockBehaviorRegistry>,
}

impl ItemBehavior for FilledBucketBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        // MC `BucketItem.use` → `emptyContents`: the fluid goes into the
        // clicked block when that state can be replaced, otherwise onto the
        // clicked face.
        let state = ctx.world.get_block(ctx.clicked_pos);
        let target = if placeable(&self.blocks, state, ctx.player.is_sneaking) {
            ctx.clicked_pos
        } else {
            face_target(ctx.clicked_pos, ctx.clicked_face)
        };
        // TODO(parity): MC first checks `LiquidBlockContainer` targets
        // (waterlogging kelp/seagrass/etc.) before falling back to the face
        // position; core has no waterlogged block states yet.
        let tstate = ctx.world.get_block(target);
        if !placeable(&self.blocks, tstate, ctx.player.is_sneaking) {
            // MC `emptyContents` returns false → `InteractionResult.FAIL`.
            return InteractionResult::Fail;
        }
        // TODO(parity): MC checks `EnvironmentAttributes.WATER_EVAPORATES`
        // (nether dimension) for water buckets — the water evaporates with a
        // hiss (`block.fire.extinguish`) and smoke particles instead of
        // being placed. Core has no dimension context in `PlayerCtx`, so the
        // water is always placed.
        let block = if self.lava { LAVA } else { WATER };
        ctx.world.set_block(
            target,
            BlockState { block_id: BlockId(block), state_data: 0 },
        );
        ctx.events.push(ItemEvent::PlaySound {
            id: (if self.lava { SOUND_EMPTY_LAVA } else { SOUND_EMPTY }).to_string(),
            pos: block_center(target),
        });
        // MC `BucketItem.getEmptySuccessItem`: creative players
        // (`hasInfiniteMaterials`) keep the filled bucket.
        exchange_stack(stack, ctx.player.is_creative, "minecraft:bucket");
        InteractionResult::Success
    }
}

// ---------------------------------------------------------------------------
// Mob buckets — MC `MobBucketItem`
// ---------------------------------------------------------------------------

/// MC `MobBucketItem` (cod/salmon/tropical fish/pufferfish/axolotl/tadpole
/// buckets): releasing the mob returns an empty bucket.
pub struct EntityBucketBehavior {
    /// Entity type spawned on release (MC `EntityType`).
    kind: &'static str,
    /// MC `MobBucketItem.emptySound` — `SoundEvents.BUCKET_EMPTY_FISH` for
    /// all four fish buckets, `BUCKET_EMPTY_AXOLOTL` / `BUCKET_EMPTY_TADPOLE`
    /// for the others (see `Items.java` registrations).
    sound: &'static str,
}

impl EntityBucketBehavior {
    /// MC `MobBucketItem.checkExtraContent` + `playEmptySound` +
    /// `BucketItem.getEmptySuccessItem`.
    fn release(
        &self,
        events: &mut Vec<ItemEvent>,
        stack: &mut ItemStack,
        creative: bool,
        pos: [f64; 3],
    ) -> InteractionResult {
        // TODO(parity): MC `MobBucketItem` extends `BucketItem(Fluids.WATER)`,
        // so `emptyContents` also places a water source at the target before
        // `checkExtraContent` spawns the mob (`EntitySpawnReason.BUCKET`,
        // loading the `BUCKET_ENTITY_DATA` component — custom name, fish
        // variants, ...). Core only emits the entity spawn; entity NBT
        // passthrough is not modeled.
        events.push(ItemEvent::SpawnEntity {
            kind: self.kind.to_string(),
            pos,
            velocity: [0.0; 3],
            data: 0,
        });
        events.push(ItemEvent::PlaySound {
            id: self.sound.to_string(),
            pos,
        });
        exchange_stack(stack, creative, "minecraft:bucket");
        InteractionResult::Success
    }
}

impl ItemBehavior for EntityBucketBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        // MC spawns at the clicked block position (block center x/z, block
        // origin y — see `MobBucketItem.spawn`).
        let pos = [
            ctx.clicked_pos[0] as f64 + 0.5,
            ctx.clicked_pos[1] as f64,
            ctx.clicked_pos[2] as f64 + 0.5,
        ];
        self.release(&mut ctx.events, stack, ctx.player.is_creative, pos)
    }

    fn use_item(&self, ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        // All MC 1.21.11 mob buckets contain water — right-clicking a water
        // surface releases the mob into the liquid (same raycast
        // approximation as `SpawnEggBehavior::use_item`).
        // TODO(parity): MC's actual `use` raycast uses
        // `ClipContext.Fluid.NONE` (fluids are ignored; the bucket places
        // water + mob against the first solid block); core targets the
        // first water block hit instead, matching the spawn-egg pattern.
        let deg = std::f64::consts::PI / 180.0;
        let (sy, cy) = (ctx.player.yaw as f64 * deg).sin_cos();
        let (sp, cp) = (ctx.player.pitch as f64 * deg).sin_cos();
        let dir = [-sy * cp, -sp, cy * cp];
        let reach = if ctx.player.is_creative { 5.0 } else { 4.5 };
        let mut t = 0.0;
        let mut last: Option<BlockPos> = None;
        while t <= reach {
            let px = ctx.player.position[0] + dir[0] * t;
            let py = ctx.player.position[1] + PLAYER_EYE_HEIGHT + dir[1] * t;
            let pz = ctx.player.position[2] + dir[2] * t;
            let pos = [px.floor() as i32, py.floor() as i32, pz.floor() as i32];
            t += 0.05;
            if last == Some(pos) {
                continue;
            }
            last = Some(pos);
            if ctx.world.get_block(pos).block_id.0 == WATER {
                let spos = [
                    pos[0] as f64 + 0.5,
                    pos[1] as f64,
                    pos[2] as f64 + 0.5,
                ];
                return self.release(
                    &mut ctx.events,
                    stack,
                    ctx.player.is_creative,
                    spos,
                );
            }
        }
        InteractionResult::Pass
    }
}

// ---------------------------------------------------------------------------
// Powder snow bucket — MC `SolidBucketItem`
// ---------------------------------------------------------------------------

/// MC `SolidBucketItem` — the powder snow bucket places a powder snow block
/// where the target is empty/replaceable and returns the empty bucket.
pub struct PowderSnowBucketBehavior {
    blocks: Arc<BlockBehaviorRegistry>,
}

impl ItemBehavior for PowderSnowBucketBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        // MC `SolidBucketItem` extends `BlockItem`: placement goes into the
        // clicked block when that state is replaceable, otherwise onto the
        // clicked face; `SolidBucketItem.emptyContents` then requires an
        // empty block at the final position.
        let state = ctx.world.get_block(ctx.clicked_pos);
        let target = if state.is_air() || self.blocks.get_for_state(state).is_replaceable(state)
        {
            ctx.clicked_pos
        } else {
            face_target(ctx.clicked_pos, ctx.clicked_face)
        };
        let tstate = ctx.world.get_block(target);
        // TODO(parity): MC `SolidBucketItem.emptyContents` strictly requires
        // `level.isEmptyBlock` (air); core also accepts replaceable states
        // at the final position, matching `BlockItem` placement semantics.
        if !(tstate.is_air()
            || self.blocks.get_for_state(tstate).is_replaceable(tstate))
        {
            return InteractionResult::Fail;
        }
        ctx.world.set_block(
            target,
            BlockState { block_id: BlockId(POWDER_SNOW), state_data: 0 },
        );
        // MC `SolidBucketItem.getPlaceSound` = `BUCKET_EMPTY_POWDER_SNOW`.
        ctx.events.push(ItemEvent::PlaySound {
            id: SOUND_EMPTY_POWDER_SNOW.to_string(),
            pos: block_center(target),
        });
        // MC `SolidBucketItem.useOn` → `BucketItem.getEmptySuccessItem`.
        exchange_stack(stack, ctx.player.is_creative, "minecraft:bucket");
        InteractionResult::Success
    }
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register all bucket item behaviors (MC `Items.BUCKET` family). The milk
/// bucket is intentionally excluded — it lives in `item_beh_consumables`.
pub fn register(reg: &mut ItemBehaviorRegistry) {
    let mut blocks = BlockBehaviorRegistry::new();
    blocks.register_defaults();
    let blocks = Arc::new(blocks);

    reg.register(
        "minecraft:bucket",
        Box::new(EmptyBucketBehavior { blocks: blocks.clone() }),
    );
    reg.register(
        "minecraft:water_bucket",
        Box::new(FilledBucketBehavior { lava: false, blocks: blocks.clone() }),
    );
    reg.register(
        "minecraft:lava_bucket",
        Box::new(FilledBucketBehavior { lava: true, blocks: blocks.clone() }),
    );
    reg.register(
        "minecraft:powder_snow_bucket",
        Box::new(PowderSnowBucketBehavior { blocks: blocks.clone() }),
    );

    // MC `MobBucketItem` registrations (`Items.java`): all four fish buckets
    // play `item.bucket.empty_fish`; axolotl and tadpole have their own
    // empty sounds.
    for (item, kind) in [
        ("minecraft:cod_bucket", "minecraft:cod"),
        ("minecraft:salmon_bucket", "minecraft:salmon"),
        ("minecraft:tropical_fish_bucket", "minecraft:tropical_fish"),
        ("minecraft:pufferfish_bucket", "minecraft:pufferfish"),
    ] {
        reg.register(
            item,
            Box::new(EntityBucketBehavior { kind, sound: SOUND_EMPTY_FISH }),
        );
    }
    reg.register(
        "minecraft:axolotl_bucket",
        Box::new(EntityBucketBehavior {
            kind: "minecraft:axolotl",
            sound: SOUND_EMPTY_AXOLOTL,
        }),
    );
    reg.register(
        "minecraft:tadpole_bucket",
        Box::new(EntityBucketBehavior {
            kind: "minecraft:tadpole",
            sound: SOUND_EMPTY_TADPOLE,
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_behavior::InteractionHand;
    use crate::tick::TickScheduler;
    use std::collections::HashMap as Map;

    #[derive(Default)]
    struct TestWorld {
        blocks: Map<BlockPos, BlockState>,
    }

    impl BlockWorld for TestWorld {
        fn get_block(&self, pos: BlockPos) -> BlockState {
            self.blocks.get(&pos).copied().unwrap_or(BlockState::AIR)
        }
        fn set_block(&mut self, pos: BlockPos, state: BlockState) {
            self.blocks.insert(pos, state);
        }
    }

    fn player(creative: bool) -> PlayerCtx {
        PlayerCtx {
            position: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            is_sneaking: false,
            is_creative: creative,
            food_level: 20,
            peaceful: false,
        }
    }

    fn block_registry() -> Arc<BlockBehaviorRegistry> {
        let mut blocks = BlockBehaviorRegistry::new();
        blocks.register_defaults();
        Arc::new(blocks)
    }

    fn empty_bucket() -> EmptyBucketBehavior {
        EmptyBucketBehavior { blocks: block_registry() }
    }

    fn filled_bucket(lava: bool) -> FilledBucketBehavior {
        FilledBucketBehavior { lava, blocks: block_registry() }
    }

    fn powder_snow_bucket() -> PowderSnowBucketBehavior {
        PowderSnowBucketBehavior { blocks: block_registry() }
    }

    fn water() -> BlockState {
        BlockState { block_id: BlockId(WATER), state_data: 0 }
    }

    fn lava() -> BlockState {
        BlockState { block_id: BlockId(LAVA), state_data: 0 }
    }

    fn powder_snow() -> BlockState {
        BlockState { block_id: BlockId(POWDER_SNOW), state_data: 0 }
    }

    fn stone() -> BlockState {
        BlockState { block_id: BlockId(crate::fluid::STONE), state_data: 0 }
    }

    fn item(id: &str, count: i32) -> ItemStack {
        ItemStack::new(ItemId::new(id), count)
    }

    fn on_ctx<'a>(
        world: &'a mut TestWorld,
        scheduler: &'a mut TickScheduler,
        rand: &'a mut u32,
        player: PlayerCtx,
        clicked_pos: BlockPos,
        clicked_face: Direction,
    ) -> UseOnCtx<'a> {
        UseOnCtx {
            world,
            scheduler,
            current_tick: 0,
            rand_value: rand,
            player,
            hand: InteractionHand::MainHand,
            clicked_pos,
            clicked_face,
            inside_block: false,
            events: Vec::new(),
        }
    }

    fn use_ctx<'a>(
        world: &'a mut TestWorld,
        scheduler: &'a mut TickScheduler,
        rand: &'a mut u32,
        player: PlayerCtx,
    ) -> UseCtx<'a> {
        UseCtx {
            world,
            scheduler,
            current_tick: 0,
            rand_value: rand,
            player,
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        }
    }

    fn sound_id(events: &[ItemEvent]) -> Option<&str> {
        events.iter().find_map(|e| match e {
            ItemEvent::PlaySound { id, .. } => Some(id.as_str()),
            _ => None,
        })
    }

    // --- Registration ------------------------------------------------------

    #[test]
    fn every_bucket_id_is_registered() {
        let mut reg = ItemBehaviorRegistry::new();
        register(&mut reg);
        for id in [
            "minecraft:bucket",
            "minecraft:water_bucket",
            "minecraft:lava_bucket",
            "minecraft:powder_snow_bucket",
            "minecraft:cod_bucket",
            "minecraft:salmon_bucket",
            "minecraft:tropical_fish_bucket",
            "minecraft:pufferfish_bucket",
            "minecraft:axolotl_bucket",
            "minecraft:tadpole_bucket",
        ] {
            assert!(reg.contains(&ItemId::new(id)), "missing {}", id);
        }
        // The milk bucket stays in item_beh_consumables.
        assert!(!reg.contains(&ItemId::new("minecraft:milk_bucket")));
    }

    // --- Empty bucket pickup -----------------------------------------------

    #[test]
    fn empty_bucket_picks_up_water_source() {
        let behavior = empty_bucket();
        let mut world = TestWorld::default();
        world.set_block([1, 64, 2], water());
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [1, 64, 2],
            Direction::Up,
        );
        let mut stack = item("minecraft:bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(stack, item("minecraft:water_bucket", 1));
        assert!(ctx.world.get_block([1, 64, 2]).is_air()); // MC pickupBlock → air
        assert_eq!(sound_id(&ctx.events), Some(SOUND_FILL));
    }

    #[test]
    fn empty_bucket_picks_up_lava_source() {
        let behavior = empty_bucket();
        let mut world = TestWorld::default();
        world.set_block([0, 10, 0], lava());
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [0, 10, 0],
            Direction::Up,
        );
        let mut stack = item("minecraft:bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(stack, item("minecraft:lava_bucket", 1));
        assert!(ctx.world.get_block([0, 10, 0]).is_air());
        assert_eq!(sound_id(&ctx.events), Some(SOUND_FILL_LAVA));
    }

    #[test]
    fn empty_bucket_picks_up_powder_snow() {
        let behavior = empty_bucket();
        let mut world = TestWorld::default();
        world.set_block([3, 70, 3], powder_snow());
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [3, 70, 3],
            Direction::Up,
        );
        let mut stack = item("minecraft:bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(stack, item("minecraft:powder_snow_bucket", 1));
        assert!(ctx.world.get_block([3, 70, 3]).is_air());
        assert_eq!(sound_id(&ctx.events), Some(SOUND_FILL_POWDER_SNOW));
    }

    #[test]
    fn empty_bucket_on_non_fluid_passes() {
        let behavior = empty_bucket();
        let mut world = TestWorld::default();
        world.set_block([0, 64, 0], stone());
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [0, 64, 0],
            Direction::Up,
        );
        let mut stack = item("minecraft:bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Pass);
        assert_eq!(stack, item("minecraft:bucket", 1));
        assert!(ctx.events.is_empty());
    }

    #[test]
    fn empty_bucket_does_not_pick_up_flowing_water() {
        // MC `ClipContext.Fluid.SOURCE_ONLY` + `LiquidBlock.pickupBlock`
        // require LEVEL == 0 (state_data 0 in core).
        let behavior = empty_bucket();
        let mut world = TestWorld::default();
        world.set_block([0, 64, 0], BlockState { block_id: BlockId(WATER), state_data: 3 });
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [0, 64, 0],
            Direction::Up,
        );
        let mut stack = item("minecraft:bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Pass);
        assert_eq!(stack, item("minecraft:bucket", 1));
    }

    #[test]
    fn empty_bucket_stack_gt_one_shrinks() {
        // TODO(parity): MC hands the filled bucket to the inventory; core
        // only shrinks the hand stack (see exchange_stack).
        let behavior = empty_bucket();
        let mut world = TestWorld::default();
        world.set_block([0, 64, 0], water());
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [0, 64, 0],
            Direction::Up,
        );
        let mut stack = item("minecraft:bucket", 5);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(stack, item("minecraft:bucket", 4));
    }

    #[test]
    fn empty_bucket_raycast_picks_up_water() {
        let behavior = empty_bucket();
        let mut world = TestWorld::default();
        world.set_block([0, 63, 4], water());
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = use_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            // Looking straight ahead (+Z, yaw 0) with the 1.62 eye height.
            PlayerCtx { position: [0.0, 62.0, 0.0], ..player(false) },
        );
        let mut stack = item("minecraft:bucket", 1);
        assert_eq!(behavior.use_item(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(stack, item("minecraft:water_bucket", 1));
        assert!(ctx.world.get_block([0, 63, 4]).is_air());
        assert_eq!(sound_id(&ctx.events), Some(SOUND_FILL));
    }

    #[test]
    fn empty_bucket_raycast_in_air_passes() {
        let behavior = empty_bucket();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = use_ctx(&mut world, &mut scheduler, &mut rand, player(false));
        let mut stack = item("minecraft:bucket", 1);
        assert_eq!(behavior.use_item(&mut ctx, &mut stack), InteractionResult::Pass);
        assert!(ctx.events.is_empty());
        assert_eq!(stack, item("minecraft:bucket", 1));
    }

    // --- Filled buckets ----------------------------------------------------

    #[test]
    fn water_bucket_places_water_survival() {
        let behavior = filled_bucket(false);
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        // Clicked block is air-replaceable → fluid goes into the clicked pos.
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [2, 64, 2],
            Direction::Up,
        );
        let mut stack = item("minecraft:water_bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(ctx.world.get_block([2, 64, 2]), water());
        assert_eq!(stack, item("minecraft:bucket", 1)); // survival exchange
        assert_eq!(sound_id(&ctx.events), Some(SOUND_EMPTY));
    }

    #[test]
    fn water_bucket_creative_keeps_bucket() {
        let behavior = filled_bucket(false);
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(true),
            [2, 64, 2],
            Direction::Up,
        );
        let mut stack = item("minecraft:water_bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(ctx.world.get_block([2, 64, 2]), water());
        assert_eq!(stack, item("minecraft:water_bucket", 1)); // creative keeps it
    }

    #[test]
    fn lava_bucket_places_lava() {
        let behavior = filled_bucket(true);
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [0, 64, 0],
            Direction::Up,
        );
        let mut stack = item("minecraft:lava_bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(ctx.world.get_block([0, 64, 0]), lava());
        assert_eq!(stack, item("minecraft:bucket", 1));
        assert_eq!(sound_id(&ctx.events), Some(SOUND_EMPTY_LAVA));
    }

    #[test]
    fn filled_bucket_places_on_face_when_clicked_block_is_solid() {
        let behavior = filled_bucket(false);
        let mut world = TestWorld::default();
        world.set_block([0, 64, 0], stone());
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [0, 64, 0],
            Direction::Up,
        );
        let mut stack = item("minecraft:water_bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        // Stone has collision and is not replaceable → face-relative pos.
        assert_eq!(ctx.world.get_block([0, 65, 0]), water());
        assert_eq!(ctx.world.get_block([0, 64, 0]), stone());
    }

    #[test]
    fn filled_bucket_fails_when_both_positions_occupied() {
        let behavior = filled_bucket(false);
        let mut world = TestWorld::default();
        world.set_block([0, 64, 0], stone());
        world.set_block([0, 65, 0], stone()); // face target occupied too
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [0, 64, 0],
            Direction::Up,
        );
        let mut stack = item("minecraft:water_bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Fail);
        assert_eq!(stack, item("minecraft:water_bucket", 1));
        assert!(ctx.events.is_empty());
    }

    // --- Mob buckets ---------------------------------------------------------

    #[test]
    fn cod_bucket_spawns_cod_and_becomes_bucket() {
        let behavior = EntityBucketBehavior {
            kind: "minecraft:cod",
            sound: SOUND_EMPTY_FISH,
        };
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [5, 62, -3],
            Direction::Up,
        );
        let mut stack = item("minecraft:cod_bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(stack, item("minecraft:bucket", 1));
        assert_eq!(ctx.events.len(), 2);
        match &ctx.events[0] {
            ItemEvent::SpawnEntity { kind, pos, velocity, data } => {
                assert_eq!(kind, "minecraft:cod");
                assert_eq!(*pos, [5.5, 62.0, -2.5]);
                assert_eq!(*velocity, [0.0; 3]);
                assert_eq!(*data, 0);
            }
            _ => panic!("expected SpawnEntity"),
        }
        assert_eq!(sound_id(&ctx.events), Some(SOUND_EMPTY_FISH));
    }

    #[test]
    fn axolotl_bucket_creative_keeps_bucket_and_uses_own_sound() {
        let behavior = EntityBucketBehavior {
            kind: "minecraft:axolotl",
            sound: SOUND_EMPTY_AXOLOTL,
        };
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(true),
            [0, 64, 0],
            Direction::Up,
        );
        let mut stack = item("minecraft:axolotl_bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(stack, item("minecraft:axolotl_bucket", 1)); // creative
        assert_eq!(sound_id(&ctx.events), Some(SOUND_EMPTY_AXOLOTL));
    }

    #[test]
    fn tadpole_bucket_raycast_spawns_into_water() {
        let behavior = EntityBucketBehavior {
            kind: "minecraft:tadpole",
            sound: SOUND_EMPTY_TADPOLE,
        };
        let mut world = TestWorld::default();
        world.set_block([0, 63, 4], water());
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = use_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            PlayerCtx { position: [0.0, 62.0, 0.0], ..player(false) },
        );
        let mut stack = item("minecraft:tadpole_bucket", 1);
        assert_eq!(behavior.use_item(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(stack, item("minecraft:bucket", 1));
        match &ctx.events[0] {
            ItemEvent::SpawnEntity { kind, pos, .. } => {
                assert_eq!(kind, "minecraft:tadpole");
                assert_eq!(*pos, [0.5, 63.0, 4.5]);
            }
            _ => panic!("expected SpawnEntity"),
        }
    }

    #[test]
    fn mob_bucket_raycast_without_water_passes() {
        let behavior = EntityBucketBehavior {
            kind: "minecraft:cod",
            sound: SOUND_EMPTY_FISH,
        };
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = use_ctx(&mut world, &mut scheduler, &mut rand, player(false));
        let mut stack = item("minecraft:cod_bucket", 1);
        assert_eq!(behavior.use_item(&mut ctx, &mut stack), InteractionResult::Pass);
        assert!(ctx.events.is_empty());
        assert_eq!(stack, item("minecraft:cod_bucket", 1));
    }

    // --- Powder snow bucket --------------------------------------------------

    #[test]
    fn powder_snow_bucket_places_powder_snow() {
        let behavior = powder_snow_bucket();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [1, 64, 1],
            Direction::Up,
        );
        let mut stack = item("minecraft:powder_snow_bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        // Block id 17 at the clicked (air) position.
        assert_eq!(ctx.world.get_block([1, 64, 1]), powder_snow());
        assert_eq!(stack, item("minecraft:bucket", 1));
        assert_eq!(sound_id(&ctx.events), Some(SOUND_EMPTY_POWDER_SNOW));
    }

    #[test]
    fn powder_snow_bucket_places_on_face_of_solid_block() {
        let behavior = powder_snow_bucket();
        let mut world = TestWorld::default();
        world.set_block([0, 64, 0], stone());
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [0, 64, 0],
            Direction::Up,
        );
        let mut stack = item("minecraft:powder_snow_bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(ctx.world.get_block([0, 65, 0]), powder_snow());
        assert_eq!(stack, item("minecraft:bucket", 1));
    }

    #[test]
    fn powder_snow_bucket_fails_when_target_is_occupied() {
        let behavior = powder_snow_bucket();
        let mut world = TestWorld::default();
        world.set_block([0, 64, 0], stone());
        world.set_block([0, 65, 0], stone()); // face target occupied too
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = on_ctx(
            &mut world,
            &mut scheduler,
            &mut rand,
            player(false),
            [0, 64, 0],
            Direction::Up,
        );
        let mut stack = item("minecraft:powder_snow_bucket", 1);
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Fail);
        assert_eq!(stack, item("minecraft:powder_snow_bucket", 1));
        assert!(ctx.events.is_empty());
    }
}
