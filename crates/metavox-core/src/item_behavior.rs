//! Item behavior framework — core trait mirroring MC's `Item` class hooks.
//!
//! Like [`crate::behavior::BlockBehavior`] for blocks, each item can register
//! an [`ItemBehavior`] providing its use/mine/entity-interaction logic. The
//! app layer (`server.rs`) dispatches player actions into these hooks.
//!
//! Hook mapping to MC 1.21.11 `Item.java`:
//! - [`ItemBehavior::use_item`]            → `use`
//! - [`ItemBehavior::use_on`]              → `useOn`
//! - [`ItemBehavior::interact_living_entity`] → `interactLivingEntity`
//! - [`ItemBehavior::use_duration`]        → `getUseDuration`
//! - [`ItemBehavior::use_animation`]       → `getUseAnimation`
//! - [`ItemBehavior::release_using`]       → `releaseUsing`
//! - [`ItemBehavior::finish_using_item`]   → `finishUsingItem`
//! - [`ItemBehavior::on_use_tick`]         → `onUseTick`
//! - [`ItemBehavior::hurt_enemy`]          → `hurtEnemy`
//! - [`ItemBehavior::mine_block`]          → `mineBlock`
//! - [`ItemBehavior::destroy_speed`]       → `getDestroySpeed`
//! - [`ItemBehavior::is_correct_tool_for_drops`] → `isCorrectToolForDrops`
//! - [`ItemBehavior::inventory_tick`]      → `inventoryTick`

use crate::behavior::{BlockWorld, InteractionResult};
use crate::block::BlockState;
use crate::component::UseAnimation;
use crate::direction::Direction;
use crate::item::{ArmorSlot, ItemId, ItemStack};
use crate::tick::{BlockPos, TickScheduler};
use std::collections::HashMap;

/// Opaque entity reference — core has no entity types; the app layer maps
/// these to its ECS handles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntityRef(pub u64);

/// Effects requested by item behaviors; the app layer executes them after
/// dispatch (MC items call into Level/Player directly — core stays decoupled).
#[derive(Debug, Clone, PartialEq)]
pub enum ItemEvent {
    /// Spawn an entity (kind = metavox_entity::EntityType name, e.g.
    /// "minecraft:arrow"); `data` carries behavior-specific payload.
    SpawnEntity {
        kind: String,
        pos: [f64; 3],
        velocity: [f64; 3],
        data: i32,
    },
    /// Play a sound at a position (sound event id, MC SoundEvents name).
    PlaySound {
        id: String,
        pos: [f64; 3],
    },
    /// Teleport the using player (ender pearl / chorus fruit).
    TeleportPlayer { pos: [f64; 3] },
    /// Apply a status effect to the using player (effect registry id).
    ApplyPlayerEffect {
        effect: String,
        duration: i32,
        amplifier: i32,
    },
    /// Remove all status effects from the using player (milk bucket).
    ClearPlayerEffects,
    /// Restore player food (nutrition, saturation modifier).
    FeedPlayer {
        nutrition: i32,
        saturation: f32,
    },
    /// Damage the using player (MC hurt without a source).
    DamagePlayer { amount: f32 },
    /// Heal the using player (MC `LivingEntity.heal`, e.g. instant_health).
    HealPlayer { amount: f32 },
    /// Set the player on fire for N seconds.
    IgnitePlayer { seconds: i32 },
    /// Ignite a block position (flint and steel / fire charge → fire block).
    IgniteBlock { pos: BlockPos },
    /// Equip the held item into its armor slot (MC
    /// `Equippable.swapWithEquipmentSlot` from `Item.use`). The app layer
    /// performs the slot swap on the player inventory.
    EquipArmor {
        slot: ArmorSlot,
        equip_sound: String,
    },
    /// Set the interacted entity's custom name (MC `NameTagItem`).
    NameEntity { name: String },
    /// MC `EmptyMapItem.use` — create a fresh filled map at the player's
    /// block position (scale 0, tracking, not unlimited). The app layer
    /// allocates the map id in its MapStore and places the result stack
    /// (held-slot replacement when the consumed stack emptied, else
    /// inventory.add / drop, MC `heldItemTransformedTo`).
    CreateFilledMap { pos: [f64; 3] },
}

/// Which hand an interaction uses (MC `InteractionHand`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionHand {
    MainHand,
    OffHand,
}

/// Player snapshot visible to item behaviors (core has no Player type).
#[derive(Debug, Clone, Copy)]
pub struct PlayerCtx {
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub is_sneaking: bool,
    pub is_creative: bool,
    /// Current food level (MC `Player.canEat` gating for non-always-edible food).
    pub food_level: i32,
    /// World difficulty is Peaceful (MC `level.getDifficulty() == PEACEFUL`;
    /// gates spawn-egg use on non-peaceful entity types).
    pub peaceful: bool,
}

/// Execution context for air-use hooks. Bundles mutable world access to
/// avoid borrow conflicts, following the `BlockContext` pattern.
pub struct UseCtx<'a> {
    pub world: &'a mut dyn BlockWorld,
    pub scheduler: &'a mut TickScheduler,
    pub current_tick: u64,
    pub rand_value: &'a mut u32,
    pub player: PlayerCtx,
    pub hand: InteractionHand,
    /// Events requested by behaviors; drained by the app after dispatch.
    pub events: Vec<ItemEvent>,
}

impl<'a> UseCtx<'a> {
    /// Get the next random value (MC's LCG, matches BlockContext).
    pub fn next_rand(&mut self) -> u32 {
        *self.rand_value = self.rand_value.wrapping_mul(3).wrapping_add(1013904223);
        *self.rand_value
    }

    /// Random int in [0, bound).
    pub fn rand_int(&mut self, bound: u32) -> u32 {
        if bound == 0 {
            return 0;
        }
        (self.next_rand() >> 2) % bound
    }

    /// Random bool with the given probability.
    pub fn rand_bool(&mut self, probability: f32) -> bool {
        (self.next_rand() as f32 / u32::MAX as f32) < probability
    }

    /// Random float in [0, 1).
    pub fn rand_float(&mut self) -> f32 {
        self.next_rand() as f32 / u32::MAX as f32
    }
}

/// Execution context for block-targeted use (MC `UseOnContext`).
pub struct UseOnCtx<'a> {
    pub world: &'a mut dyn BlockWorld,
    pub scheduler: &'a mut TickScheduler,
    pub current_tick: u64,
    pub rand_value: &'a mut u32,
    pub player: PlayerCtx,
    pub hand: InteractionHand,
    /// The block that was clicked.
    pub clicked_pos: BlockPos,
    /// The face that was clicked (MC `getClickedFace`).
    pub clicked_face: Direction,
    /// MC `isInside` — click location was inside the block shape.
    pub inside_block: bool,
    /// Events requested by behaviors; drained by the app after dispatch.
    pub events: Vec<ItemEvent>,
}

impl<'a> UseOnCtx<'a> {
    pub fn next_rand(&mut self) -> u32 {
        *self.rand_value = self.rand_value.wrapping_mul(3).wrapping_add(1013904223);
        *self.rand_value
    }

    pub fn rand_int(&mut self, bound: u32) -> u32 {
        if bound == 0 {
            return 0;
        }
        (self.next_rand() >> 2) % bound
    }

    pub fn rand_bool(&mut self, probability: f32) -> bool {
        (self.next_rand() as f32 / u32::MAX as f32) < probability
    }

    pub fn rand_float(&mut self) -> f32 {
        self.next_rand() as f32 / u32::MAX as f32
    }
}

/// Per-item behavior hooks. All default to no-op / pass, matching the base
/// MC `Item` class defaults.
pub trait ItemBehavior: Send + Sync {
    /// MC `Item.use` — right-click in air. Return `Pass` to fall through to
    /// other processing (e.g. food consumption handled by components).
    fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        InteractionResult::Pass
    }

    /// MC `Item.useOn` — right-click targeting a block.
    fn use_on(&self, _ctx: &mut UseOnCtx, _stack: &mut ItemStack) -> InteractionResult {
        InteractionResult::Pass
    }

    /// MC `Item.interactLivingEntity` — right-click on an entity.
    fn interact_living_entity(
        &self,
        _ctx: &mut UseCtx,
        _stack: &mut ItemStack,
        _target: EntityRef,
        _hand: InteractionHand,
    ) -> InteractionResult {
        InteractionResult::Pass
    }

    /// MC `getUseDuration` — ticks of use before `finish_using_item`.
    /// 0 means the item is not used-over-time.
    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        0
    }

    /// MC `getUseAnimation`.
    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::None
    }

    /// MC `useOnRelease` (bow/crossbow style: released early finishes use).
    fn use_on_release(&self, _stack: &ItemStack) -> bool {
        false
    }

    /// MC `releaseUsing` — called when the player releases the use button
    /// early. `remaining_ticks` = ticks left on the use duration. Returns
    /// true if the behavior consumed the release.
    fn release_using(
        &self,
        _ctx: &mut UseCtx,
        _stack: &mut ItemStack,
        _remaining_ticks: i32,
    ) -> bool {
        false
    }

    /// MC `finishUsingItem` — called when the use duration completes.
    /// Returns the remainder stack (MC returns the possibly-converted stack).
    fn finish_using_item(&self, _ctx: &mut UseCtx, stack: ItemStack) -> ItemStack {
        stack
    }

    /// MC `onUseTick` — called each tick while using; `remaining_ticks` is
    /// the remaining duration.
    fn on_use_tick(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack, _remaining_ticks: i32) {}

    /// MC `hurtEnemy` — called after a successful attack.
    fn hurt_enemy(&self, _stack: &mut ItemStack, _attacker: EntityRef, _target: EntityRef) {}

    /// MC `mineBlock` — called when the holder mines a block. Returns true
    /// if durability was consumed.
    fn mine_block(
        &self,
        _stack: &mut ItemStack,
        _state: BlockState,
        _pos: BlockPos,
        _miner: EntityRef,
    ) -> bool {
        false
    }

    /// MC `getDestroySpeed` — mining speed multiplier for this stack.
    fn destroy_speed(&self, _stack: &ItemStack, _state: BlockState) -> f32 {
        1.0
    }

    /// MC `isCorrectToolForDrops`.
    fn is_correct_tool_for_drops(&self, _stack: &ItemStack, _state: BlockState) -> bool {
        false
    }

    /// MC `inventoryTick` — called each tick while in a player inventory.
    /// `slot` is -1 when held (MC passes the equipment slot or -1).
    fn inventory_tick(
        &self,
        _ctx: &mut UseCtx,
        _stack: &mut ItemStack,
        _holder: EntityRef,
        _slot: i32,
    ) {
    }

    /// MC `canDestroyBlock` — creative-mode override; default true.
    fn can_destroy_block(&self, _stack: &ItemStack, _state: BlockState) -> bool {
        true
    }
}

/// No-op behavior matching base MC `Item` defaults.
pub struct DefaultItemBehavior;
impl ItemBehavior for DefaultItemBehavior {}

/// Registry keyed by item id string (MC items are id-keyed, not numeric).
pub struct ItemBehaviorRegistry {
    behaviors: HashMap<String, Box<dyn ItemBehavior>>,
}

impl ItemBehaviorRegistry {
    pub fn new() -> Self {
        ItemBehaviorRegistry {
            behaviors: HashMap::new(),
        }
    }

    pub fn register(&mut self, item: &str, behavior: Box<dyn ItemBehavior>) {
        self.behaviors.insert(item.to_string(), behavior);
    }

    pub fn get(&self, item: &ItemId) -> &dyn ItemBehavior {
        match self.behaviors.get(&item.0) {
            Some(b) => b.as_ref(),
            None => &DefaultItemBehavior,
        }
    }

    pub fn contains(&self, item: &ItemId) -> bool {
        self.behaviors.contains_key(&item.0)
    }

    /// Register all built-in item behaviors (MC item classes).
    pub fn register_defaults(&mut self) {
        crate::item_beh_consumables::register(self);
        crate::item_beh_food::register(self);
        crate::item_beh_tools::register(self);
        crate::item_beh_combat::register(self);
        crate::item_beh_spawn::register(self);
        crate::item_beh_utility::register(self);
        crate::item_beh_bucket::register(self);
        crate::item_beh_armor::register(self);
        crate::item_beh_interact::register(self);
    }
}

impl Default for ItemBehaviorRegistry {
    fn default() -> Self {
        ItemBehaviorRegistry::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    struct EatingBehavior;
    impl ItemBehavior for EatingBehavior {
        fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
            InteractionResult::Consume
        }
        fn use_duration(&self, _stack: &ItemStack) -> i32 {
            32
        }
        fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
            UseAnimation::Eat
        }
        fn finish_using_item(&self, _ctx: &mut UseCtx, mut stack: ItemStack) -> ItemStack {
            stack.count -= 1;
            stack
        }
    }

    #[test]
    fn registry_falls_back_to_default() {
        let reg = ItemBehaviorRegistry::new();
        let id = ItemId("minecraft:dirt".to_string());
        let b = reg.get(&id);
        assert_eq!(b.use_duration(&ItemStack::new(id.clone(), 1)), 0);
        assert_eq!(
            b.use_animation(&ItemStack::new(id, 1)),
            UseAnimation::None
        );
    }

    #[test]
    fn registered_behavior_dispatches() {
        let mut reg = ItemBehaviorRegistry::new();
        reg.register("minecraft:apple", Box::new(EatingBehavior));
        let id = ItemId("minecraft:apple".to_string());
        let b = reg.get(&id);
        let stack = ItemStack::new(id, 1);
        assert_eq!(b.use_duration(&stack), 32);
        assert_eq!(b.use_animation(&stack), UseAnimation::Eat);

        // Exercise use_item + finish_using_item through a context.
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: PlayerCtx {
                position: [0.0; 3],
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
        let mut stack = ItemStack::new(ItemId("minecraft:apple".to_string()), 1);
        assert_eq!(b.use_item(&mut ctx, &mut stack), InteractionResult::Consume);
        let remainder = b.finish_using_item(&mut ctx, stack);
        assert_eq!(remainder.count, 0);
    }
}
