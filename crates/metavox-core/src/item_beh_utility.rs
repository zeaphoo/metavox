//! Small utility item behaviors — MC 1.21.11 `SpyglassItem`,
//! `FireworkRocketItem`.

use crate::behavior::InteractionResult;
use crate::component::UseAnimation;
use crate::item::ItemStack;
use crate::item_behavior::{
    ItemBehavior, ItemBehaviorRegistry, ItemEvent, UseCtx, UseOnCtx,
};

// ---------------------------------------------------------------------------
// SpyglassItem
// ---------------------------------------------------------------------------

/// MC `SpyglassItem` — 1200-tick scoped use with start/stop sounds.
pub struct SpyglassBehavior;

impl ItemBehavior for SpyglassBehavior {
    /// MC `SpyglassItem.USE_DURATION`.
    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        1200
    }

    /// MC `SpyglassItem.getUseAnimation` → `SPYGLASS`.
    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Spyglass
    }

    /// MC `SpyglassItem.use`: plays `SPYGLASS_USE` then
    /// `ItemUtils.startUsingInstantly`.
    fn use_item(&self, ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        ctx.events.push(ItemEvent::PlaySound {
            id: "minecraft:item.spyglass.use".to_string(),
            pos: ctx.player.position,
        });
        InteractionResult::Consume
    }

    /// MC `SpyglassItem.finishUsingItem` → `stopUsing` (stop sound).
    fn finish_using_item(&self, ctx: &mut UseCtx, stack: ItemStack) -> ItemStack {
        ctx.events.push(ItemEvent::PlaySound {
            id: "minecraft:item.spyglass.stop_using".to_string(),
            pos: ctx.player.position,
        });
        stack
    }

    /// MC `SpyglassItem.releaseUsing` → `stopUsing`, always consumed.
    fn release_using(&self, ctx: &mut UseCtx, _stack: &mut ItemStack, _remaining: i32) -> bool {
        ctx.events.push(ItemEvent::PlaySound {
            id: "minecraft:item.spyglass.stop_using".to_string(),
            pos: ctx.player.position,
        });
        true
    }
}

// ---------------------------------------------------------------------------
// FireworkRocketItem
// ---------------------------------------------------------------------------

/// MC `FireworkRocketItem.ROCKET_PLACEMENT_OFFSET`.
const ROCKET_PLACEMENT_OFFSET: f64 = 0.15;

/// MC `FireworkRocketItem` — clicking a block launches a rocket from the
/// hit point; the elytra-boost `use` path needs flight state (TODO).
pub struct FireworkRocketBehavior;

impl ItemBehavior for FireworkRocketBehavior {
    /// MC `FireworkRocketItem.useOn`: spawns `FireworkRocketEntity` at the
    /// click location offset 0.15 along the face, then `shrink(1)` (MC
    /// shrinks even in creative here).
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        // TODO(parity): MC returns PASS while `player.isFallFlying()`; core
        // has no elytra-flight state yet (Phase 3).
        // TODO(parity): MC uses the exact `getClickLocation`; core only has
        // the clicked block, so the hit point is the block center.
        let n = ctx.clicked_face.normal();
        let pos = [
            ctx.clicked_pos[0] as f64 + 0.5 + n.x as f64 * (0.5 + ROCKET_PLACEMENT_OFFSET),
            ctx.clicked_pos[1] as f64 + 0.5 + n.y as f64 * (0.5 + ROCKET_PLACEMENT_OFFSET),
            ctx.clicked_pos[2] as f64 + 0.5 + n.z as f64 * (0.5 + ROCKET_PLACEMENT_OFFSET),
        ];
        // TODO(parity): the `Fireworks` component (flight duration +
        // explosions) is not modeled; `data` carries flight duration 0.
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: "minecraft:firework_rocket".to_string(),
            pos,
            velocity: [0.0; 3],
            data: 0,
        });
        stack.count -= 1;
        if stack.count <= 0 {
            *stack = ItemStack::empty();
        }
        InteractionResult::Success
    }

    /// MC `FireworkRocketItem.use`: boosts elytra flight. Core has no
    /// fall-flying state yet, so the boost is deferred (MC returns PASS when
    /// not flying anyway).
    fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        // TODO(parity): elytra boost (Phase 3 flight tracking).
        InteractionResult::Pass
    }
}

// ---------------------------------------------------------------------------
// EmptyMapItem
// ---------------------------------------------------------------------------

/// MC `EmptyMapItem` — instant use turns the empty map into a fresh filled
/// map at the player's position (scale 0, tracking position).
pub struct EmptyMapBehavior;

impl ItemBehavior for EmptyMapBehavior {
    /// MC `EmptyMapItem.use` (EmptyMapItem.java): consume one, award
    /// ITEM_USED (app-side on SUCCESS), play `UI_CARTOGRAPHY_TABLE_TAKE_RESULT`,
    /// then create the map. The app layer runs the creation (it owns the
    /// MapStore) and places the result: held-slot replacement when the
    /// consumed stack emptied (`heldItemTransformedTo`), else inventory.add
    /// or drop.
    fn use_item(&self, ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        if stack.count > 0 {
            stack.count -= 1;
        }
        ctx.events.push(ItemEvent::PlaySound {
            id: "minecraft:ui.cartography_table.take_result".to_string(),
            pos: ctx.player.position,
        });
        ctx.events.push(ItemEvent::CreateFilledMap {
            pos: ctx.player.position,
        });
        InteractionResult::Success
    }
}

/// Register utility item behaviors.
pub fn register(reg: &mut ItemBehaviorRegistry) {
    reg.register("minecraft:spyglass", Box::new(SpyglassBehavior));
    reg.register("minecraft:firework_rocket", Box::new(FireworkRocketBehavior));
    reg.register("minecraft:map", Box::new(EmptyMapBehavior));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behavior::BlockWorld;
    use crate::block::BlockState;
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

    fn player() -> PlayerCtx {
        PlayerCtx {
            position: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            is_sneaking: false,
            is_creative: false,
            food_level: 20,
            peaceful: false,
        }
    }

    #[test]
    fn spyglass_use_session() {
        let b = SpyglassBehavior;
        let stack = ItemStack::new(ItemId::new("minecraft:spyglass"), 1);
        assert_eq!(b.use_duration(&stack), 1200);
        assert_eq!(b.use_animation(&stack), UseAnimation::Spyglass);
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(),
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        };
        let mut stack = stack;
        assert_eq!(b.use_item(&mut ctx, &mut stack), InteractionResult::Consume);
        assert_eq!(ctx.events.len(), 1);
        let out = b.finish_using_item(&mut ctx, stack);
        assert_eq!(out.count, 1);
        assert_eq!(ctx.events.len(), 2); // stop sound
    }

    #[test]
    fn firework_rocket_launches_and_shrinks() {
        let b = FireworkRocketBehavior;
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseOnCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(),
            hand: InteractionHand::MainHand,
            clicked_pos: [0, 64, 0],
            clicked_face: Direction::Up,
            inside_block: false,
            events: Vec::new(),
        };
        let mut stack = ItemStack::new(ItemId::new("minecraft:firework_rocket"), 2);
        assert_eq!(b.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(stack.count, 1); // MC shrink(1) even in survival
        match &ctx.events[0] {
            ItemEvent::SpawnEntity { kind, pos, .. } => {
                assert_eq!(kind, "minecraft:firework_rocket");
                // Block center (0.5, 64.5, 0.5) + face up * 0.65.
                assert!((pos[0] - 0.5).abs() < 1e-9);
                assert!((pos[1] - 65.15).abs() < 1e-9);
                assert!((pos[2] - 0.5).abs() < 1e-9);
            }
            _ => panic!("expected SpawnEntity"),
        }
    }

    #[test]
    fn firework_use_without_flight_passes() {
        let b = FireworkRocketBehavior;
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(),
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        };
        let mut stack = ItemStack::new(ItemId::new("minecraft:firework_rocket"), 1);
        assert_eq!(b.use_item(&mut ctx, &mut stack), InteractionResult::Pass);
        assert!(ctx.events.is_empty());
    }
}
