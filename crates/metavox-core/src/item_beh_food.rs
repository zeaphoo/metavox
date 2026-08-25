//! Food & drink item behaviors — MC 1.21.11 parity (Phase 2.1).
//!
//! In MC 1.21.11 food is fully component-driven:
//! - `Item.use` reads the `CONSUMABLE` component → `Consumable.startConsuming`
//!   → gated by `Consumable.canConsume` → `Player.canEat(canAlwaysEat)`
//!   (`invulnerable || canAlwaysEat || foodData.needsFood()`).
//! - The use session ticks `ItemStack.onUseTick` →
//!   `Consumable.shouldEmitParticlesAndSounds(remaining)` (periodic eat
//!   sounds/particles: elapsed > `(int)(consumeTicks * 0.21875)` and
//!   `remaining % 4 == 0`).
//! - `Item.finishUsingItem` → `Consumable.onConsume`, in order:
//!   1. `emitParticlesAndSounds` — the consume sound (`GENERIC_EAT`/`DRINK`).
//!   2. `ConsumableListener`s — `FoodProperties.onConsume` grants the food
//!      (`FoodData.eat`) and plays `PLAYER_BURP`.
//!   3. `onConsumeEffects` — each `ApplyStatusEffectsConsumeEffect` rolls
//!      `random.nextFloat() < probability` ONCE for its entire effect list.
//!   4. `itemstack.consume(1, player)` (creative `hasInfiniteMaterials`
//!      players are not consumed) + `usingConvertsTo` remainder (bowl).
//!
//! Nutrition/saturation come from `net/minecraft/world/food/Foods.java`
//! (1.21.11 carries NO effect lists there — those moved to
//! `Consumables.java`'s `ApplyStatusEffectsConsumeEffect`s, transcribed in
//! [`FOODS`]). The Foods.java `saturationModifier` values are stored raw;
//! `FoodData.eat` adds `nutrition * modifier * 2`
//! (`FoodConstants.saturationByModifier`) — the app layer performs that when
//! handling [`ItemEvent::FeedPlayer`], matching the `item_beh_consumables`
//! convention.
//!
//! Items already owned by `item_beh_consumables` are NOT registered here:
//! `milk_bucket`, `honey_bottle`, `potion`/splash/lingering, `suspicious_stew`,
//! `chorus_fruit`, `ominous_bottle`, `dried_kelp`. Cake is block-side food
//! (`CakeBlock`), not an item use.

use crate::behavior::InteractionResult;
use crate::component::UseAnimation;
use crate::item::{ItemId, ItemStack};
use crate::item_behavior::{ItemBehavior, ItemBehaviorRegistry, ItemEvent, UseCtx};

/// MC `SoundEvents.GENERIC_EAT` / `GENERIC_DRINK` / `PLAYER_BURP`.
const SOUND_EAT: &str = "minecraft:entity.generic.eat";
const SOUND_DRINK: &str = "minecraft:entity.generic.drink";
const SOUND_BURP: &str = "minecraft:entity.player.burp";

// ---------------------------------------------------------------------------
// Foods.java + Consumables.java data table
// ---------------------------------------------------------------------------

/// One status effect applied on consume: (effect registry id, duration in
/// ticks, amplifier). Durations/amplifiers are transcribed from the
/// `MobEffectInstance` arguments in `Consumables.java`.
pub type FoodEffectEntry = (&'static str, i32, i32);

/// MC `ApplyStatusEffectsConsumeEffect`: a single `nextFloat() < probability`
/// roll gates the whole effect list (MC rolls once per consume-effect, not
/// once per effect).
#[derive(Debug, Clone, Copy)]
pub struct FoodEffectGroup {
    /// MC `ApplyStatusEffectsConsumeEffect.probability` (1.0 = always).
    pub probability: f32,
    pub effects: &'static [FoodEffectEntry],
}

/// Data-driven food definition: `Foods.java` (nutrition, saturationModifier,
/// canAlwaysEat) + `Consumables.java` (consumeSeconds, onConsume effects) +
/// `Items.java` (`usingConvertsTo` remainder).
#[derive(Debug)]
pub struct FoodDef {
    /// MC item registry id (`Items.java` mapping of the `Foods` constant).
    pub id: &'static str,
    /// MC `Foods.*.nutrition`.
    pub nutrition: i32,
    /// MC `Foods.*.saturationModifier` (NOT the final saturation value;
    /// `FoodData.eat` adds `nutrition * modifier * 2`).
    pub saturation_modifier: f32,
    /// MC `Foods.*.alwaysEdible` (`FoodProperties.canAlwaysEat`).
    pub can_always_eat: bool,
    /// MC `Consumable.consumeSeconds` (`defaultFood()` = 1.6s for all
    /// entries registered here).
    pub consume_seconds: f32,
    /// MC `Consumable.animation` == `DRINK` (vs `EAT`); selects the sound.
    /// Every entry registered here is EAT (drinks are owned elsewhere), the
    /// field is kept so the model stays data-driven.
    pub drink: bool,
    /// MC `Item.Properties.usingConvertsTo` remainder item id (bowl for the
    /// soups); `None` when the item is simply consumed.
    pub remainder: Option<&'static str>,
    /// MC `Consumables.*.onConsume(ApplyStatusEffectsConsumeEffect...)`.
    pub effects: &'static [FoodEffectGroup],
}

impl FoodDef {
    /// MC `Consumable.consumeTicks`: `(int)(consumeSeconds * 20.0F)`.
    pub fn consume_ticks(&self) -> i32 {
        (self.consume_seconds * 20.0) as i32
    }

    /// Final saturation `FoodData.eat` adds — MC
    /// `FoodConstants.saturationByModifier`: `nutrition * modifier * 2`.
    pub fn saturation(&self) -> f32 {
        self.nutrition as f32 * self.saturation_modifier * 2.0
    }

    /// MC consume sound: `Consumable.sound` (`defaultFood`/`defaultDrink`).
    pub fn sound(&self) -> &'static str {
        if self.drink {
            SOUND_DRINK
        } else {
            SOUND_EAT
        }
    }
}

const BOWL: &str = "minecraft:bowl";

/// MC `Consumables.CHICKEN` onConsume effects.
const FX_CHICKEN: &[FoodEffectGroup] = &[FoodEffectGroup {
    probability: 0.3,
    effects: &[("minecraft:hunger", 600, 0)],
}];

/// MC `Consumables.ENCHANTED_GOLDEN_APPLE` onConsume effects.
const FX_ENCHANTED_GOLDEN_APPLE: &[FoodEffectGroup] = &[FoodEffectGroup {
    probability: 1.0,
    effects: &[
        ("minecraft:regeneration", 400, 1),
        ("minecraft:resistance", 6000, 0),
        ("minecraft:fire_resistance", 6000, 0),
        ("minecraft:absorption", 2400, 3),
    ],
}];

/// MC `Consumables.GOLDEN_APPLE` onConsume effects.
const FX_GOLDEN_APPLE: &[FoodEffectGroup] = &[FoodEffectGroup {
    probability: 1.0,
    effects: &[
        ("minecraft:regeneration", 100, 1),
        ("minecraft:absorption", 2400, 0),
    ],
}];

/// MC `Consumables.POISONOUS_POTATO` onConsume effects.
const FX_POISONOUS_POTATO: &[FoodEffectGroup] = &[FoodEffectGroup {
    probability: 0.6,
    effects: &[("minecraft:poison", 100, 0)],
}];

/// MC `Consumables.PUFFERFISH` onConsume effects.
const FX_PUFFERFISH: &[FoodEffectGroup] = &[FoodEffectGroup {
    probability: 1.0,
    effects: &[
        ("minecraft:poison", 1200, 1),
        ("minecraft:hunger", 300, 2),
        ("minecraft:nausea", 300, 0),
    ],
}];

/// MC `Consumables.ROTTEN_FLESH` onConsume effects.
const FX_ROTTEN_FLESH: &[FoodEffectGroup] = &[FoodEffectGroup {
    probability: 0.8,
    effects: &[("minecraft:hunger", 600, 0)],
}];

/// MC `Consumables.SPIDER_EYE` onConsume effects.
const FX_SPIDER_EYE: &[FoodEffectGroup] = &[FoodEffectGroup {
    probability: 1.0,
    effects: &[("minecraft:poison", 100, 0)],
}];

/// All vanilla food items registered by this module, in `Foods.java` order
/// (entries owned by `item_beh_consumables` omitted: `CHORUS_FRUIT`,
/// `DRIED_KELP`, `HONEY_BOTTLE`, `SUSPICIOUS_STEW`). Item ids verified
/// against `Items.java` `.food(...)` registrations.
pub const FOODS: &[FoodDef] = &[
    FoodDef {
        id: "minecraft:apple",
        nutrition: 4,
        saturation_modifier: 0.3,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:baked_potato",
        nutrition: 5,
        saturation_modifier: 0.6,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:beef",
        nutrition: 3,
        saturation_modifier: 0.3,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:beetroot",
        nutrition: 1,
        saturation_modifier: 0.6,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    // MC Items.BEETROOT_SOUP: food(Foods.BEETROOT_SOUP).usingConvertsTo(BOWL)
    FoodDef {
        id: "minecraft:beetroot_soup",
        nutrition: 6, // stew(6)
        saturation_modifier: 0.6,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: Some(BOWL),
        effects: &[],
    },
    FoodDef {
        id: "minecraft:bread",
        nutrition: 5,
        saturation_modifier: 0.6,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:carrot",
        nutrition: 3,
        saturation_modifier: 0.6,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:chicken",
        nutrition: 2,
        saturation_modifier: 0.3,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: FX_CHICKEN,
    },
    FoodDef {
        id: "minecraft:cod",
        nutrition: 2,
        saturation_modifier: 0.1,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:cooked_beef",
        nutrition: 8,
        saturation_modifier: 0.8,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:cooked_chicken",
        nutrition: 6,
        saturation_modifier: 0.6,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:cooked_cod",
        nutrition: 5,
        saturation_modifier: 0.6,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:cooked_mutton",
        nutrition: 6,
        saturation_modifier: 0.8,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:cooked_porkchop",
        nutrition: 8,
        saturation_modifier: 0.8,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:cooked_rabbit",
        nutrition: 5,
        saturation_modifier: 0.6,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:cooked_salmon",
        nutrition: 6,
        saturation_modifier: 0.8,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:cookie",
        nutrition: 2,
        saturation_modifier: 0.1,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:enchanted_golden_apple",
        nutrition: 4,
        saturation_modifier: 1.2,
        can_always_eat: true,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: FX_ENCHANTED_GOLDEN_APPLE,
    },
    FoodDef {
        id: "minecraft:golden_apple",
        nutrition: 4,
        saturation_modifier: 1.2,
        can_always_eat: true,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: FX_GOLDEN_APPLE,
    },
    FoodDef {
        id: "minecraft:golden_carrot",
        nutrition: 6,
        saturation_modifier: 1.2,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:melon_slice",
        nutrition: 2,
        saturation_modifier: 0.3,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    // MC Items.MUSHROOM_STEW: food(Foods.MUSHROOM_STEW).usingConvertsTo(BOWL)
    FoodDef {
        id: "minecraft:mushroom_stew",
        nutrition: 6, // stew(6)
        saturation_modifier: 0.6,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: Some(BOWL),
        effects: &[],
    },
    FoodDef {
        id: "minecraft:mutton",
        nutrition: 2,
        saturation_modifier: 0.3,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:poisonous_potato",
        nutrition: 2,
        saturation_modifier: 0.3,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: FX_POISONOUS_POTATO,
    },
    FoodDef {
        id: "minecraft:porkchop",
        nutrition: 3,
        saturation_modifier: 0.3,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:potato",
        nutrition: 1,
        saturation_modifier: 0.3,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:pufferfish",
        nutrition: 1,
        saturation_modifier: 0.1,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: FX_PUFFERFISH,
    },
    FoodDef {
        id: "minecraft:pumpkin_pie",
        nutrition: 8,
        saturation_modifier: 0.3,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:rabbit",
        nutrition: 3,
        saturation_modifier: 0.3,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    // MC Items.RABBIT_STEW: food(Foods.RABBIT_STEW).usingConvertsTo(BOWL)
    FoodDef {
        id: "minecraft:rabbit_stew",
        nutrition: 10, // stew(10)
        saturation_modifier: 0.6,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: Some(BOWL),
        effects: &[],
    },
    FoodDef {
        id: "minecraft:rotten_flesh",
        nutrition: 4,
        saturation_modifier: 0.1,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: FX_ROTTEN_FLESH,
    },
    FoodDef {
        id: "minecraft:salmon",
        nutrition: 2,
        saturation_modifier: 0.1,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:spider_eye",
        nutrition: 2,
        saturation_modifier: 0.8,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: FX_SPIDER_EYE,
    },
    FoodDef {
        id: "minecraft:sweet_berries",
        nutrition: 2,
        saturation_modifier: 0.1,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:glow_berries",
        nutrition: 2,
        saturation_modifier: 0.1,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
    FoodDef {
        id: "minecraft:tropical_fish",
        nutrition: 1,
        saturation_modifier: 0.1,
        can_always_eat: false,
        consume_seconds: 1.6,
        drink: false,
        remainder: None,
        effects: &[],
    },
];

/// Foods.java entries whose items are owned by other behavior modules
/// (`item_beh_consumables`): CHORUS_FRUIT, DRIED_KELP, HONEY_BOTTLE,
/// SUSPICIOUS_STEW. `FOODS` must contain every other Foods.java constant.
pub const FOODS_OWNED_ELSEWHERE: &[&str] = &[
    "minecraft:chorus_fruit",
    "minecraft:dried_kelp",
    "minecraft:honey_bottle",
    "minecraft:suspicious_stew",
];

/// Foods.java constant lookup by item id.
pub fn food_def(item_id: &str) -> Option<&'static FoodDef> {
    FOODS.iter().find(|d| d.id == item_id)
}

// ---------------------------------------------------------------------------
// FoodBehavior — MC `Item.use` → `Consumable` flow for food items
// ---------------------------------------------------------------------------

/// Data-driven food behavior for one [`FoodDef`]. Mirrors the MC
/// `CONSUMABLE`-component flow: [`ItemBehavior::use_item`] is
/// `Consumable.startConsuming` (with the `Player.canEat` gate),
/// [`ItemBehavior::on_use_tick`] is `ItemStack.onUseTick`
/// (`shouldEmitParticlesAndSounds`), [`ItemBehavior::finish_using_item`] is
/// `Consumable.onConsume`.
pub struct FoodBehavior {
    pub def: &'static FoodDef,
}

/// MC `ItemStack.consume(1, player)` + `usingConvertsTo` remainder.
///
/// Creative players have `hasInfiniteMaterials()` → the stack is not shrunk;
/// when the stack IS exhausted, the `usingConvertsTo` remainder (e.g. bowl)
/// replaces it.
///
/// TODO(parity): MC grants the remainder to the inventory when consuming
/// from a stack with count > 1; the core event model can only return a
/// single stack. (Moot today for soups — `stacksTo(1)` — but kept general.)
fn consume_with_remainder(mut stack: ItemStack, remainder: Option<ItemStack>) -> ItemStack {
    if stack.count > 0 {
        stack.count -= 1;
    }
    if stack.count <= 0 {
        remainder.unwrap_or_else(ItemStack::empty)
    } else {
        stack
    }
}

impl ItemBehavior for FoodBehavior {
    /// MC `Item.use` → `Consumable.startConsuming` → `canConsume` →
    /// `Player.canEat(canAlwaysEat)`: `invulnerable || canAlwaysEat ||
    /// foodLevel < 20`. Returns `Consume` to start the use session (MC
    /// `startUsingItem`).
    ///
    /// TODO(parity): MC returns `InteractionResult.FAIL` when the player
    /// can't eat (core convention here is `Pass` so the app can fall
    /// through); MC also lets invulnerable/creative players eat regardless
    /// of hunger (`abilities.invulnerable`).
    fn use_item(&self, ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        if !self.def.can_always_eat && ctx.player.food_level >= 20 {
            return InteractionResult::Pass;
        }
        InteractionResult::Consume
    }

    /// MC `Item.getUseDuration` → `Consumable.consumeTicks`
    /// (`(int)(consumeSeconds * 20)`): 32 ticks for the 1.6s default food.
    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        self.def.consume_ticks()
    }

    /// MC `Item.getUseAnimation` → `Consumable.animation` (EAT for food).
    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        if self.def.drink {
            UseAnimation::Drink
        } else {
            UseAnimation::Eat
        }
    }

    /// MC `ItemStack.onUseTick` → `Consumable.shouldEmitParticlesAndSounds`:
    /// elapsed (`consumeTicks - remaining`) must exceed
    /// `(int)(consumeTicks * 0.21875)` and `remaining % 4 == 0`.
    ///
    /// TODO(parity): MC's `emitParticlesAndSounds` consumes entity RNG draws
    /// (pitch jitter) and spawns item-crumb particles; the core event model
    /// carries neither, so only the sound id is emitted.
    fn on_use_tick(&self, ctx: &mut UseCtx, _stack: &mut ItemStack, remaining_ticks: i32) {
        let total = self.def.consume_ticks();
        let elapsed = total - remaining_ticks;
        let threshold = (total as f32 * 0.21875) as i32;
        if elapsed > threshold && remaining_ticks > 0 && remaining_ticks % 4 == 0 {
            ctx.events.push(ItemEvent::PlaySound {
                id: self.def.sound().to_string(),
                pos: ctx.player.position,
            });
        }
    }

    /// MC `Item.finishUsingItem` → `Consumable.onConsume` (see module docs
    /// for the exact ordering).
    fn finish_using_item(&self, ctx: &mut UseCtx, stack: ItemStack) -> ItemStack {
        let pos = ctx.player.position;

        // 1. MC `Consumable.onConsume` → `emitParticlesAndSounds`: the
        //    consume sound. NOTE: MC's `FoodProperties.onConsume` listener
        //    plays the same sound a second time at volume 1.0; emit once
        //    (identical same-tick duplicate at the same position).
        ctx.events.push(ItemEvent::PlaySound {
            id: self.def.sound().to_string(),
            pos,
        });

        // 2. MC `FoodProperties.onConsume` (ConsumableListener):
        //    `FoodData.eat(food)` then `PLAYER_BURP`. The FeedPlayer event
        //    carries the Foods.java saturation *modifier*; the app computes
        //    `nutrition * modifier * 2` like MC `FoodData.eat`.
        ctx.events.push(ItemEvent::FeedPlayer {
            nutrition: self.def.nutrition,
            saturation: self.def.saturation_modifier,
        });
        ctx.events.push(ItemEvent::PlaySound {
            id: SOUND_BURP.to_string(),
            pos,
        });

        // 3. MC `onConsumeEffects`: each `ApplyStatusEffectsConsumeEffect`
        //    rolls `random.nextFloat() < probability` once for its list.
        //    Probability 1.0 always applies (MC `nextFloat()` ∈ [0,1)); the
        //    roll is skipped at 1.0 to avoid the `rand_bool` `u32::MAX`
        //    granularity edge while keeping identical observable behavior.
        for group in self.def.effects {
            if group.probability >= 1.0 || ctx.rand_bool(group.probability) {
                for (effect, duration, amplifier) in group.effects {
                    ctx.events.push(ItemEvent::ApplyPlayerEffect {
                        effect: (*effect).to_string(),
                        duration: *duration,
                        amplifier: *amplifier,
                    });
                }
            }
        }

        // 4. MC `itemstack.consume(1, player)` + `usingConvertsTo`.
        let remainder = self
            .def
            .remainder
            .map(|id| ItemStack::new(ItemId::new(id), 1));
        if ctx.player.is_creative {
            // MC `hasInfiniteMaterials`: creative keeps the item, but the
            // stack transform path still returns the remainder for an
            // exhausted stack (single-use soups are stacksTo(1) anyway).
            if stack.count > 1 {
                let mut kept = stack;
                kept.count -= 1;
                kept
            } else {
                remainder.unwrap_or_else(ItemStack::empty)
            }
        } else {
            consume_with_remainder(stack, remainder)
        }
    }
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register all vanilla food behaviors (called from `register_defaults`).
/// Every `Foods.java` entry not owned by `item_beh_consumables` is
/// registered, keyed by its `Items.java` item id.
pub fn register(reg: &mut ItemBehaviorRegistry) {
    for def in FOODS {
        reg.register(def.id, Box::new(FoodBehavior { def }));
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behavior::BlockWorld;
    use crate::block::BlockState;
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

    fn make_ctx<'a>(
        world: &'a mut TestWorld,
        scheduler: &'a mut TickScheduler,
        rand: &'a mut u32,
        food_level: i32,
        is_creative: bool,
    ) -> UseCtx<'a> {
        UseCtx {
            world,
            scheduler,
            current_tick: 0,
            rand_value: rand,
            player: PlayerCtx {
                position: [0.0, 64.0, 0.0],
                yaw: 0.0,
                pitch: 0.0,
                is_sneaking: false,
                is_creative,
                food_level,
                peaceful: false,
            },
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        }
    }

    fn behavior(item_id: &str) -> FoodBehavior {
        FoodBehavior {
            def: food_def(item_id).unwrap_or_else(|| panic!("no food def for {}", item_id)),
        }
    }

    fn stack(item_id: &str, count: i32) -> ItemStack {
        ItemStack::new(ItemId::new(item_id), count)
    }

    fn feed_events(events: &[ItemEvent]) -> Vec<(i32, f32)> {
        events
            .iter()
            .filter_map(|e| match e {
                ItemEvent::FeedPlayer {
                    nutrition,
                    saturation,
                } => Some((*nutrition, *saturation)),
                _ => None,
            })
            .collect()
    }

    fn effect_events(events: &[ItemEvent]) -> Vec<(String, i32, i32)> {
        events
            .iter()
            .filter_map(|e| match e {
                ItemEvent::ApplyPlayerEffect {
                    effect,
                    duration,
                    amplifier,
                } => Some((effect.clone(), *duration, *amplifier)),
                _ => None,
            })
            .collect()
    }

    // -- Foods.java table transcription -------------------------------------

    #[test]
    fn foods_table_matches_vanilla_count() {
        // MC 1.21.11 Foods.java declares 40 constants; 4 are owned by
        // item_beh_consumables (chorus_fruit, dried_kelp, honey_bottle,
        // suspicious_stew) → 36 registered here.
        assert_eq!(FOODS.len(), 36);
        assert_eq!(FOODS.len() + FOODS_OWNED_ELSEWHERE.len(), 40);

        // No id is registered twice; none collide with owned ids.
        for (i, def) in FOODS.iter().enumerate() {
            assert!(
                FOODS[i + 1..].iter().all(|o| o.id != def.id),
                "duplicate: {}",
                def.id
            );
            assert!(!FOODS_OWNED_ELSEWHERE.contains(&def.id), "{}", def.id);
        }

        // Cake is block food — not an item and not in Foods.java.
        assert!(food_def("minecraft:cake").is_none());

        // 7 effect-bearing foods, 13 total effect entries (chicken 1,
        // enchanted_golden_apple 4, golden_apple 2, poisonous_potato 1,
        // pufferfish 3, rotten_flesh 1, spider_eye 1).
        let with_effects: Vec<&FoodDef> =
            FOODS.iter().filter(|d| !d.effects.is_empty()).collect();
        assert_eq!(with_effects.len(), 7);
        let entries: usize = FOODS
            .iter()
            .flat_map(|d| d.effects)
            .map(|g| g.effects.len())
            .sum();
        assert_eq!(entries, 13);

        // Exactly three soups convert to a bowl.
        let bowl_items: Vec<&str> = FOODS
            .iter()
            .filter(|d| d.remainder == Some(BOWL))
            .map(|d| d.id)
            .collect();
        assert_eq!(
            bowl_items,
            vec![
                "minecraft:beetroot_soup",
                "minecraft:mushroom_stew",
                "minecraft:rabbit_stew"
            ]
        );
    }

    #[test]
    fn spot_values_match_foods_java() {
        // (nutrition, saturationModifier, canAlwaysEat) — Foods.java.
        let cases: &[(&str, i32, f32, bool)] = &[
            ("minecraft:apple", 4, 0.3, false),
            ("minecraft:baked_potato", 5, 0.6, false),
            ("minecraft:beef", 3, 0.3, false),
            ("minecraft:beetroot", 1, 0.6, false),
            ("minecraft:beetroot_soup", 6, 0.6, false),
            ("minecraft:bread", 5, 0.6, false),
            ("minecraft:carrot", 3, 0.6, false),
            ("minecraft:chicken", 2, 0.3, false),
            ("minecraft:cod", 2, 0.1, false),
            ("minecraft:cooked_beef", 8, 0.8, false),
            ("minecraft:cooked_chicken", 6, 0.6, false),
            ("minecraft:cooked_cod", 5, 0.6, false),
            ("minecraft:cooked_mutton", 6, 0.8, false),
            ("minecraft:cooked_porkchop", 8, 0.8, false),
            ("minecraft:cooked_rabbit", 5, 0.6, false),
            ("minecraft:cooked_salmon", 6, 0.8, false),
            ("minecraft:cookie", 2, 0.1, false),
            ("minecraft:enchanted_golden_apple", 4, 1.2, true),
            ("minecraft:golden_apple", 4, 1.2, true),
            ("minecraft:golden_carrot", 6, 1.2, false),
            ("minecraft:melon_slice", 2, 0.3, false),
            ("minecraft:mushroom_stew", 6, 0.6, false),
            ("minecraft:mutton", 2, 0.3, false),
            ("minecraft:poisonous_potato", 2, 0.3, false),
            ("minecraft:porkchop", 3, 0.3, false),
            ("minecraft:potato", 1, 0.3, false),
            ("minecraft:pufferfish", 1, 0.1, false),
            ("minecraft:pumpkin_pie", 8, 0.3, false),
            ("minecraft:rabbit", 3, 0.3, false),
            ("minecraft:rabbit_stew", 10, 0.6, false),
            ("minecraft:rotten_flesh", 4, 0.1, false),
            ("minecraft:salmon", 2, 0.1, false),
            ("minecraft:spider_eye", 2, 0.8, false),
            ("minecraft:sweet_berries", 2, 0.1, false),
            ("minecraft:glow_berries", 2, 0.1, false),
            ("minecraft:tropical_fish", 1, 0.1, false),
        ];
        assert_eq!(cases.len(), FOODS.len());
        for (id, nutrition, sat, always) in cases {
            let def = food_def(id).unwrap_or_else(|| panic!("missing {}", id));
            assert_eq!(def.nutrition, *nutrition, "{} nutrition", id);
            assert!(
                (def.saturation_modifier - sat).abs() < 1e-6,
                "{} saturationModifier",
                id
            );
            assert_eq!(def.can_always_eat, *always, "{} alwaysEdible", id);
        }

        // Golden apple final saturation = 4 * 1.2 * 2 = 9.6
        // (FoodConstants.saturationByModifier — the "9.6" wiki value).
        let ega = food_def("minecraft:enchanted_golden_apple").unwrap();
        assert!((ega.saturation() - 9.6).abs() < 1e-6);
        let ga = food_def("minecraft:golden_apple").unwrap();
        assert!((ga.saturation() - 9.6).abs() < 1e-6);
    }

    #[test]
    fn use_duration_matches_consume_seconds() {
        // MC `Consumable.consumeTicks` = (int)(consumeSeconds * 20); all
        // entries registered here use `defaultFood()` = 1.6s → 32 ticks.
        for def in FOODS {
            assert_eq!(def.consume_seconds, 1.6, "{}", def.id);
            assert_eq!(def.consume_ticks(), 32, "{}", def.id);
            assert!(!def.drink, "{} must be EAT animation", def.id);
        }
        let b = behavior("minecraft:bread");
        let s = stack("minecraft:bread", 1);
        assert_eq!(b.use_duration(&s), 32);
        assert_eq!(b.use_animation(&s), UseAnimation::Eat);
    }

    // -- canEat gating -------------------------------------------------------

    #[test]
    fn full_hunger_passes_for_normal_food() {
        let b = behavior("minecraft:bread");
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 20, false);
        let mut s = stack("minecraft:bread", 1);
        assert_eq!(b.use_item(&mut ctx, &mut s), InteractionResult::Pass);
        assert!(ctx.events.is_empty(), "no session effects when gated");
        assert_eq!(s.count, 1, "stack untouched when gated");
    }

    #[test]
    fn always_edible_consumes_at_full_hunger() {
        for id in ["minecraft:golden_apple", "minecraft:enchanted_golden_apple"] {
            let b = behavior(id);
            let mut world = TestWorld::default();
            let mut scheduler = TickScheduler::new();
            let mut rand = 1u32;
            let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 20, false);
            let mut s = stack(id, 1);
            assert_eq!(b.use_item(&mut ctx, &mut s), InteractionResult::Consume, "{}", id);
        }
    }

    #[test]
    fn hungry_player_starts_eating() {
        let b = behavior("minecraft:bread");
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 19, false);
        let mut s = stack("minecraft:bread", 1);
        assert_eq!(b.use_item(&mut ctx, &mut s), InteractionResult::Consume);
    }

    // -- finish_using_item ---------------------------------------------------

    #[test]
    fn bread_feeds_and_consumes_stack() {
        let b = behavior("minecraft:bread");
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 10, false);
        let remainder = b.finish_using_item(&mut ctx, stack("minecraft:bread", 1));
        assert!(remainder.is_empty(), "no remainder for bread");
        assert_eq!(feed_events(&ctx.events), vec![(5, 0.6)]);
        assert!(effect_events(&ctx.events).is_empty());
        // Consume sound + burp.
        let sounds: Vec<&str> = ctx
            .events
            .iter()
            .filter_map(|e| match e {
                ItemEvent::PlaySound { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(sounds, vec![SOUND_EAT, SOUND_BURP]);
    }

    #[test]
    fn golden_apple_effects() {
        // MC Consumables.GOLDEN_APPLE: regen 100 amp 1 + absorption 2400
        // amp 0, probability 1.0 (always, no roll).
        let b = behavior("minecraft:golden_apple");
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 99u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 20, false);
        let _ = b.finish_using_item(&mut ctx, stack("minecraft:golden_apple", 1));
        assert_eq!(feed_events(&ctx.events), vec![(4, 1.2)]);
        assert_eq!(
            effect_events(&ctx.events),
            vec![
                ("minecraft:regeneration".to_string(), 100, 1),
                ("minecraft:absorption".to_string(), 2400, 0)
            ]
        );
    }

    #[test]
    fn enchanted_golden_apple_effects() {
        // MC Consumables.ENCHANTED_GOLDEN_APPLE: regen 400 amp 1, resistance
        // 6000 amp 0, fire_resistance 6000 amp 0, absorption 2400 amp 3.
        let b = behavior("minecraft:enchanted_golden_apple");
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 20, false);
        let _ = b.finish_using_item(&mut ctx, stack("minecraft:enchanted_golden_apple", 1));
        assert_eq!(
            effect_events(&ctx.events),
            vec![
                ("minecraft:regeneration".to_string(), 400, 1),
                ("minecraft:resistance".to_string(), 6000, 0),
                ("minecraft:fire_resistance".to_string(), 6000, 0),
                ("minecraft:absorption".to_string(), 2400, 3)
            ]
        );
    }

    #[test]
    fn pufferfish_effects() {
        // MC Consumables.PUFFERFISH: poison 1200 amp 1 + hunger 300 amp 2 +
        // nausea 300 amp 0, probability 1.0.
        let b = behavior("minecraft:pufferfish");
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 12345u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 10, false);
        let _ = b.finish_using_item(&mut ctx, stack("minecraft:pufferfish", 1));
        assert_eq!(
            effect_events(&ctx.events),
            vec![
                ("minecraft:poison".to_string(), 1200, 1),
                ("minecraft:hunger".to_string(), 300, 2),
                ("minecraft:nausea".to_string(), 300, 0)
            ]
        );
    }

    #[test]
    fn rotten_flesh_roll_is_seeded_and_deterministic() {
        // MC Consumables.ROTTEN_FLESH: hunger 600 amp 0 at probability 0.8,
        // rolled with the entity RNG (`nextFloat() < 0.8`). Core's LCG:
        // r = r*3 + 1013904223; rand_bool = (r / u32::MAX) < p.
        //
        // Seed 42: r1 = 1013904349 → 0.2361 < 0.8 → hunger applied.
        // Seed 807356538: r1 = 3435973837 → 0.8000000005 >= 0.8 → skipped.
        let run = |seed: u32| -> Vec<(String, i32, i32)> {
            let b = behavior("minecraft:rotten_flesh");
            let mut world = TestWorld::default();
            let mut scheduler = TickScheduler::new();
            let mut rand = seed;
            let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 10, false);
            let _ = b.finish_using_item(&mut ctx, stack("minecraft:rotten_flesh", 1));
            effect_events(&ctx.events)
        };

        // Determinism: same seed → identical roll outcome.
        assert_eq!(run(42), run(42));
        assert_eq!(run(807356538), run(807356538));

        // Exact outcomes for the two seeds.
        assert_eq!(
            run(42),
            vec![("minecraft:hunger".to_string(), 600, 0)],
            "seed 42 rolls under 0.8 → hunger applied"
        );
        assert_eq!(
            run(807356538),
            vec![],
            "seed 807356538 rolls >= 0.8 → no hunger"
        );
        // Food is granted regardless of the roll.
        let b = behavior("minecraft:rotten_flesh");
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 807356538u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 10, false);
        let _ = b.finish_using_item(&mut ctx, stack("minecraft:rotten_flesh", 1));
        assert_eq!(feed_events(&ctx.events), vec![(4, 0.1)]);
    }

    #[test]
    fn chicken_and_spider_eye_effects() {
        // Spider eye: poison 100 amp 0 at probability 1.0.
        let b = behavior("minecraft:spider_eye");
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 5u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 10, false);
        let _ = b.finish_using_item(&mut ctx, stack("minecraft:spider_eye", 1));
        assert_eq!(
            effect_events(&ctx.events),
            vec![("minecraft:poison".to_string(), 100, 0)]
        );

        // Chicken: hunger 600 amp 0 at probability 0.3. Seed 42 rolls
        // 0.2361 < 0.3 → applied; seed 807356538 rolls 0.8000000005 >= 0.3
        // → skipped.
        let roll = |seed: u32| -> Vec<(String, i32, i32)> {
            let b = behavior("minecraft:chicken");
            let mut world = TestWorld::default();
            let mut scheduler = TickScheduler::new();
            let mut rand = seed;
            let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 10, false);
            let _ = b.finish_using_item(&mut ctx, stack("minecraft:chicken", 1));
            effect_events(&ctx.events)
        };
        assert_eq!(
            roll(42),
            vec![("minecraft:hunger".to_string(), 600, 0)]
        );
        assert_eq!(roll(807356538), vec![]);
    }

    #[test]
    fn stews_return_bowl() {
        for id in [
            "minecraft:mushroom_stew",
            "minecraft:rabbit_stew",
            "minecraft:beetroot_soup",
        ] {
            let b = behavior(id);
            let mut world = TestWorld::default();
            let mut scheduler = TickScheduler::new();
            let mut rand = 1u32;
            let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 10, false);
            let remainder = b.finish_using_item(&mut ctx, stack(id, 1));
            assert_eq!(
                remainder.item,
                ItemId::new("minecraft:bowl"),
                "{} remainder",
                id
            );
            assert_eq!(remainder.count, 1, "{} bowl count", id);
        }
    }

    #[test]
    fn multi_count_stack_keeps_rest() {
        // Cookies stack to 64: consuming one keeps the rest, no remainder.
        let b = behavior("minecraft:cookie");
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 10, false);
        let remainder = b.finish_using_item(&mut ctx, stack("minecraft:cookie", 5));
        assert_eq!(remainder.item, ItemId::new("minecraft:cookie"));
        assert_eq!(remainder.count, 4);
    }

    // -- on_use_tick periodic sounds -----------------------------------------

    #[test]
    fn on_use_tick_eats_like_minecraft() {
        // consumeTicks = 32, threshold = (int)(32 * 0.21875) = 7.
        // Sounds at remaining ∈ {24, 20, 16, 12, 8, 4} (elapsed > 7, %4==0),
        // none at 28 (elapsed 4 ≤ 7) or 25 (%4 != 0).
        let b = behavior("minecraft:bread");
        let total = 32;
        let mut s = stack("minecraft:bread", 1);
        let mut expect_sound = |remaining: i32| -> bool {
            let mut world = TestWorld::default();
            let mut scheduler = TickScheduler::new();
            let mut rand = 1u32;
            let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, 10, false);
            b.on_use_tick(&mut ctx, &mut s, remaining);
            ctx.events.len() == 1
                && matches!(ctx.events[0], ItemEvent::PlaySound { .. })
        };
        let elapsed_ok = |remaining: i32| (total - remaining) > 7 && remaining % 4 == 0;
        for remaining in 1..=32 {
            assert_eq!(
                expect_sound(remaining),
                elapsed_ok(remaining),
                "remaining {}",
                remaining
            );
        }
    }

    // -- registration ---------------------------------------------------------

    #[test]
    fn registry_registers_all_foods() {
        let mut reg = ItemBehaviorRegistry::new();
        register(&mut reg);
        for def in FOODS {
            assert!(reg.contains(&ItemId::new(def.id)), "missing {}", def.id);
        }
        // Owned elsewhere → not registered by this module.
        for id in FOODS_OWNED_ELSEWHERE {
            assert!(!reg.contains(&ItemId::new(id)), "owned elsewhere: {}", id);
        }
        assert!(!reg.contains(&ItemId::new("minecraft:cake")));
        // Dispatch sanity: registry hands back a FoodBehavior with the right
        // duration.
        let bread = reg.get(&ItemId::new("minecraft:bread"));
        assert_eq!(bread.use_duration(&stack("minecraft:bread", 1)), 32);
    }
}
