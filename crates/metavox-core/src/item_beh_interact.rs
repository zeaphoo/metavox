//! Entity-interaction item behaviors — MC 1.21.11 `Item.interactLivingEntity`.
//!
//! Right-clicking a living entity first runs the held item's
//! `interactLivingEntity` (MC `Player.interact`); only if that passes does
//! the entity's own `interact`/`mobInteract` run (handled app-side).
//!
//! Currently: [`NameTagBehavior`] (`NameTagItem`). `LeadItem` has no
//! `interactLivingEntity` in MC 1.21.11 — leashing lives in the entity-side
//! `Entity.interact` leash branch (app layer `mob_interact`).

use crate::behavior::InteractionResult;
use crate::component::{ComponentType, ComponentValue};
use crate::item::ItemStack;
use crate::item_behavior::{
    EntityRef, InteractionHand, ItemBehavior, ItemBehaviorRegistry, ItemEvent, UseCtx,
};

/// MC 1.21.11 `NameTagItem.interactLivingEntity` — applies the stack's
/// `CUSTOM_NAME` component (set by anvil rename) to the target and shrinks
/// the stack by one (plain `shrink` — consumed even in creative).
pub struct NameTagBehavior;

impl ItemBehavior for NameTagBehavior {
    fn interact_living_entity(
        &self,
        ctx: &mut UseCtx,
        stack: &mut ItemStack,
        _target: EntityRef,
        _hand: InteractionHand,
    ) -> InteractionResult {
        let Some(ComponentValue::Str(name)) = stack.get_component(ComponentType::CustomName)
        else {
            return InteractionResult::Pass;
        };
        if name.is_empty() {
            return InteractionResult::Pass;
        }
        ctx.events.push(ItemEvent::NameEntity { name: name.clone() });
        // MC `itemstack.shrink(1)` — not `consume`, so creative players use
        // the tag up too. The alive/canSerialize gates run app-side.
        stack.count -= 1;
        if stack.count <= 0 {
            *stack = ItemStack::empty();
        }
        InteractionResult::Success
    }
}

pub fn register(reg: &mut ItemBehaviorRegistry) {
    reg.register("minecraft:name_tag", Box::new(NameTagBehavior));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behavior::BlockWorld;
    use crate::block::BlockState;
    use crate::item::ItemId;
    use crate::item_behavior::PlayerCtx;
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

    fn ctx<'a>(
        world: &'a mut TestWorld,
        scheduler: &'a mut TickScheduler,
        rand: &'a mut u32,
    ) -> UseCtx<'a> {
        UseCtx {
            world,
            scheduler,
            current_tick: 0,
            rand_value: rand,
            player: player(),
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        }
    }

    #[test]
    fn named_tag_renames_and_shrinks() {
        let behavior = NameTagBehavior;
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = ctx(&mut world, &mut scheduler, &mut rand);
        let mut stack = ItemStack::new(ItemId::new("minecraft:name_tag"), 1);
        stack.set_component(
            ComponentType::CustomName,
            ComponentValue::Str("Dinnerbone".to_string()),
        );
        assert_eq!(
            behavior.interact_living_entity(
                &mut ctx,
                &mut stack,
                EntityRef(7),
                InteractionHand::MainHand
            ),
            InteractionResult::Success
        );
        assert_eq!(
            ctx.events,
            vec![ItemEvent::NameEntity {
                name: "Dinnerbone".to_string()
            }]
        );
        assert!(stack.is_empty()); // shrink(1) consumed the single tag
    }

    #[test]
    fn unnamed_tag_passes() {
        let behavior = NameTagBehavior;
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = ctx(&mut world, &mut scheduler, &mut rand);
        let mut stack = ItemStack::new(ItemId::new("minecraft:name_tag"), 1);
        assert_eq!(
            behavior.interact_living_entity(
                &mut ctx,
                &mut stack,
                EntityRef(7),
                InteractionHand::MainHand
            ),
            InteractionResult::Pass
        );
        assert!(ctx.events.is_empty());
        assert_eq!(stack.count, 1);
    }

    #[test]
    fn stacked_tags_shrink_to_two() {
        let behavior = NameTagBehavior;
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = ctx(&mut world, &mut scheduler, &mut rand);
        let mut stack = ItemStack::new(ItemId::new("minecraft:name_tag"), 3);
        stack.set_component(
            ComponentType::CustomName,
            ComponentValue::Str("Grumm".to_string()),
        );
        assert_eq!(
            behavior.interact_living_entity(
                &mut ctx,
                &mut stack,
                EntityRef(1),
                InteractionHand::MainHand
            ),
            InteractionResult::Success
        );
        assert_eq!(stack.count, 2);
    }
}
