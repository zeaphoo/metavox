//! Spawn egg item behavior — MC 1.21.11 `SpawnEggItem`.
//!
//! Mirrors `SpawnEggItem.useOn` (spawn at the clicked block when its
//! collision shape is empty, else on the clicked face) and `SpawnEggItem.use`
//! (right-clicking a fluid surface spawns the mob in the liquid). Mob
//! construction itself happens in the app layer via `ItemEvent::SpawnEntity`
//! — core cannot depend on metavox-entity.

use std::sync::Arc;

use crate::behavior::{BlockBehaviorRegistry, InteractionResult};
use crate::fluid::{LAVA, WATER};
use crate::item::{ItemStack, SPAWN_EGG_MOBS};
use crate::item_behavior::{
    ItemBehavior, ItemBehaviorRegistry, ItemEvent, UseCtx, UseOnCtx,
};

/// Entity types built with `EntityType.Builder.notInPeaceful()` in MC 1.21.11
/// — their spawn eggs fail (`InteractionResult.FAIL`, egg kept) on Peaceful.
const NOT_ALLOWED_IN_PEACEFUL: &[&str] = &[
    "blaze", "bogged", "breeze", "cave_spider", "creaking", "creeper",
    "drowned", "elder_guardian", "enderman", "endermite", "evoker",
    "fishing_bobber", "ghast", "giant", "guardian", "husk", "illusioner",
    "magma_cube", "parched", "phantom", "piglin_brute", "pillager",
    "ravager", "silverfish", "skeleton", "slime", "spider", "stray", "vex",
    "vindicator", "warden", "witch", "wither", "wither_skeleton", "zoglin",
    "zombie", "zombie_villager", "zombified_piglin",
];

/// Consume one item unless creative — MC `itemstack.consume(1, player)`
/// skips the shrink when `player.hasInfiniteMaterials()`.
fn consume_one(stack: &mut ItemStack, creative: bool) {
    if creative {
        return;
    }
    stack.count -= 1;
    if stack.count <= 0 {
        *stack = ItemStack::empty();
    }
}

/// MC `SpawnEggItem` — one shared behavior for all egg items; the mob type
/// is derived from the item id (`minecraft:<mob>_spawn_egg`).
pub struct SpawnEggBehavior {
    blocks: Arc<BlockBehaviorRegistry>,
}

impl SpawnEggBehavior {
    /// MC `SpawnEggItem.spawnMob`: peaceful gate, spawn, consume on success.
    fn spawn_mob(
        &self,
        events: &mut Vec<ItemEvent>,
        peaceful: bool,
        creative: bool,
        stack: &mut ItemStack,
        pos: [f64; 3],
    ) -> InteractionResult {
        let Some(mob) = stack.item.path().strip_suffix("_spawn_egg") else {
            return InteractionResult::Fail;
        };
        if peaceful && NOT_ALLOWED_IN_PEACEFUL.contains(&mob) {
            return InteractionResult::Fail;
        }
        events.push(ItemEvent::SpawnEntity {
            kind: format!("minecraft:{}", mob),
            pos,
            velocity: [0.0; 3],
            data: 0,
        });
        consume_one(stack, creative);
        InteractionResult::Success
    }
}

impl ItemBehavior for SpawnEggBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        // TODO(parity): MC first checks for a Spawner block entity and
        // re-points the spawner instead of spawning; metavox has no spawner
        // block entity yet.
        let state = ctx.world.get_block(ctx.clicked_pos);
        let has_collision = self.blocks.get_for_state(state).has_collision(state);
        // MC: `collisionShape.isEmpty() ? clickedPos : clickedPos.relative(face)`.
        let target = if has_collision {
            let n = ctx.clicked_face.normal();
            [
                ctx.clicked_pos[0] + n.x,
                ctx.clicked_pos[1] + n.y,
                ctx.clicked_pos[2] + n.z,
            ]
        } else {
            ctx.clicked_pos
        };
        // TODO(parity): MC `EntityType.adjustSpawnPosition` snaps the spawn y
        // through full-collision blocks; core uses the block origin.
        let pos = [
            target[0] as f64 + 0.5,
            target[1] as f64,
            target[2] as f64 + 0.5,
        ];
        self.spawn_mob(&mut ctx.events, ctx.player.peaceful, ctx.player.is_creative, stack, pos)
    }

    fn use_item(&self, ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        // MC `SpawnEggItem.use`: `getPlayerPOVHitResult` with
        // `ClipContext.Fluid.SOURCE_ONLY`, requires a `LiquidBlock` hit.
        // Core approximates the raycast by stepping along the view vector.
        const PLAYER_EYE_HEIGHT: f64 = 1.62;
        let deg = std::f64::consts::PI / 180.0;
        let (sy, cy) = (ctx.player.yaw as f64 * deg).sin_cos();
        let (sp, cp) = (ctx.player.pitch as f64 * deg).sin_cos();
        let dir = [-sy * cp, -sp, cy * cp];
        let reach = if ctx.player.is_creative { 5.0 } else { 4.5 };
        let mut t = 0.0;
        while t <= reach {
            let px = ctx.player.position[0] + dir[0] * t;
            let py = ctx.player.position[1] + PLAYER_EYE_HEIGHT + dir[1] * t;
            let pz = ctx.player.position[2] + dir[2] * t;
            let pos = [px.floor() as i32, py.floor() as i32, pz.floor() as i32];
            let state = ctx.world.get_block(pos);
            if state.block_id.0 == WATER || state.block_id.0 == LAVA {
                let spos = [
                    pos[0] as f64 + 0.5,
                    pos[1] as f64,
                    pos[2] as f64 + 0.5,
                ];
                return self.spawn_mob(
                    &mut ctx.events,
                    ctx.player.peaceful,
                    ctx.player.is_creative,
                    stack,
                    spos,
                );
            }
            t += 0.05;
        }
        InteractionResult::Pass
    }
}

/// Register `SpawnEggBehavior` for every MC spawn egg item id.
pub fn register(reg: &mut ItemBehaviorRegistry) {
    let mut blocks = BlockBehaviorRegistry::new();
    blocks.register_defaults();
    let blocks = Arc::new(blocks);
    let behavior = Arc::new(SpawnEggBehavior { blocks });
    for mob in SPAWN_EGG_MOBS {
        let id = format!("minecraft:{}_spawn_egg", mob);
        reg.register(&id, Box::new(SpawnEggShare(behavior.clone())));
    }
}

/// Shareable wrapper — the registry owns `Box<dyn ItemBehavior>` per item,
/// but all eggs share one behavior instance.
struct SpawnEggShare(Arc<SpawnEggBehavior>);

impl ItemBehavior for SpawnEggShare {
    fn use_item(&self, ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        self.0.use_item(ctx, stack)
    }
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        self.0.use_on(ctx, stack)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behavior::BlockWorld;
    use crate::block::{BlockId, BlockState};
    use crate::direction::Direction;
    use crate::item::ItemId;
    use crate::item_behavior::{InteractionHand, PlayerCtx};
    use crate::tick::{BlockPos, TickScheduler};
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

    fn player(creative: bool, peaceful: bool) -> PlayerCtx {
        PlayerCtx {
            position: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            is_sneaking: false,
            is_creative: creative,
            food_level: 20,
            peaceful,
        }
    }

    fn behavior() -> SpawnEggBehavior {
        let mut blocks = BlockBehaviorRegistry::new();
        blocks.register_defaults();
        SpawnEggBehavior { blocks: Arc::new(blocks) }
    }

    fn stone() -> BlockState {
        BlockState { block_id: BlockId(crate::fluid::STONE), state_data: 0 }
    }

    fn egg(mob: &str) -> ItemStack {
        ItemStack::new(ItemId(format!("minecraft:{}_spawn_egg", mob)), 1)
    }

    #[test]
    fn every_egg_id_is_registered() {
        let mut reg = ItemBehaviorRegistry::new();
        register(&mut reg);
        for mob in SPAWN_EGG_MOBS {
            let id = ItemId(format!("minecraft:{}_spawn_egg", mob));
            assert!(reg.contains(&id), "missing {}", mob);
        }
        assert_eq!(SPAWN_EGG_MOBS.len(), 87);
    }

    #[test]
    fn use_on_spawns_at_face_when_clicked_block_has_collision() {
        let behavior = behavior();
        let mut world = TestWorld::default();
        world.set_block([0, 64, 0], stone());
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseOnCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(false, false),
            hand: InteractionHand::MainHand,
            clicked_pos: [0, 64, 0],
            clicked_face: Direction::Up,
            inside_block: false,
            events: Vec::new(),
        };
        let mut stack = egg("cow");
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(ctx.events.len(), 1);
        match &ctx.events[0] {
            ItemEvent::SpawnEntity { kind, pos, .. } => {
                assert_eq!(kind, "minecraft:cow");
                assert_eq!(*pos, [0.5, 65.0, 0.5]);
            }
            _ => panic!("expected SpawnEntity"),
        }
        assert_eq!(stack.count, 0); // consumed in survival
    }

    #[test]
    fn use_on_spawns_at_clicked_pos_when_no_collision() {
        let behavior = behavior();
        let mut world = TestWorld::default(); // all air → empty collision shape
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseOnCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(false, false),
            hand: InteractionHand::MainHand,
            clicked_pos: [3, 70, -2],
            clicked_face: Direction::Up,
            inside_block: false,
            events: Vec::new(),
        };
        let mut stack = egg("pig");
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        match &ctx.events[0] {
            ItemEvent::SpawnEntity { pos, .. } => assert_eq!(*pos, [3.5, 70.0, -1.5]),
            _ => panic!("expected SpawnEntity"),
        }
    }

    #[test]
    fn creative_is_not_consumed() {
        let behavior = behavior();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseOnCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(true, false),
            hand: InteractionHand::MainHand,
            clicked_pos: [0, 64, 0],
            clicked_face: Direction::Up,
            inside_block: false,
            events: Vec::new(),
        };
        let mut stack = egg("sheep");
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(stack.count, 1); // MC `consume` skips creative
        assert_eq!(ctx.events.len(), 1);
    }

    #[test]
    fn peaceful_blocks_monster_eggs_but_not_passive() {
        let behavior = behavior();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseOnCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(false, true),
            hand: InteractionHand::MainHand,
            clicked_pos: [0, 64, 0],
            clicked_face: Direction::Up,
            inside_block: false,
            events: Vec::new(),
        };
        let mut stack = egg("zombie");
        assert_eq!(behavior.use_on(&mut ctx, &mut stack), InteractionResult::Fail);
        assert!(ctx.events.is_empty());
        assert_eq!(stack.count, 1); // MC returns FAIL without consuming

        let mut ctx2 = UseOnCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(false, true),
            hand: InteractionHand::MainHand,
            clicked_pos: [0, 64, 0],
            clicked_face: Direction::Up,
            inside_block: false,
            events: Vec::new(),
        };
        let mut stack2 = egg("cow");
        assert_eq!(behavior.use_on(&mut ctx2, &mut stack2), InteractionResult::Success);
    }

    #[test]
    fn use_on_water_spawns_in_liquid() {
        let behavior = behavior();
        let mut world = TestWorld::default();
        world.set_block([0, 63, 4], BlockState { block_id: BlockId(WATER), state_data: 0 });
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            // Looking straight ahead (+Z, yaw 0) with the 1.62 eye height.
            player: PlayerCtx {
                position: [0.0, 62.0, 0.0],
                yaw: 0.0,
                pitch: 0.0,
                is_sneaking: false,
                is_creative: false,
                food_level: 20,
                peaceful: false,
            },
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        };
        let mut stack = egg("squid");
        assert_eq!(behavior.use_item(&mut ctx, &mut stack), InteractionResult::Success);
        match &ctx.events[0] {
            ItemEvent::SpawnEntity { kind, pos, .. } => {
                assert_eq!(kind, "minecraft:squid");
                assert_eq!(*pos, [0.5, 63.0, 4.5]);
            }
            _ => panic!("expected SpawnEntity"),
        }
    }

    #[test]
    fn use_in_air_passes() {
        let behavior = behavior();
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(false, false),
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        };
        let mut stack = egg("cow");
        assert_eq!(behavior.use_item(&mut ctx, &mut stack), InteractionResult::Pass);
        assert!(ctx.events.is_empty());
        assert_eq!(stack.count, 1);
    }
}
