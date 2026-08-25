//! Consumable & throwable item behaviors — MC 1.21.11 parity (Phase 2.1).
//!
//! In MC 1.21.11 most consumables are data-driven (the `CONSUMABLE` data
//! component drives `Item.use` → `Consumable.startConsuming`); the item
//! classes that remain are `PotionItem`/`ThrowablePotionItem` and the
//! projectile items. Metavox models each item explicitly, so this module
//! registers one [`ItemBehavior`] per item id, each mirroring the exact MC
//! logic it descends from:
//!
//! - `PotionItem` + `Consumables.DEFAULT_DRINK` → [`PotionDrinkBehavior`]
//! - `SplashPotionItem` / `LingeringPotionItem` → [`ThrownPotionBehavior`]
//! - `MilkBucketItem` (→ `Consumables.MILK_BUCKET`) → [`MilkBucketBehavior`]
//! - `HoneyBottleItem` (→ `Consumables.HONEY_BOTTLE`) → [`HoneyBottleBehavior`]
//! - `SuspiciousStewItem` (→ `SUSPICIOUS_STEW_EFFECTS` listener)
//!   → [`SuspiciousStewBehavior`]
//! - `ChorusFruitItem` (→ `TeleportRandomlyConsumeEffect`)
//!   → [`ChorusFruitBehavior`]
//! - `OminousBottleItem` (→ `OminousBottleAmplifier` listener)
//!   → [`OminousBottleBehavior`]
//! - `DriedKelpItem` (→ `Consumables.DRIED_KELP`) → [`DriedKelpBehavior`]
//! - `EggItem` / `SnowballItem` / `EnderpearlItem` / `ExperienceBottleItem` /
//!   `WindChargeItem` (projectile items) → [`ThrowableBehavior`]
//! - `EnderEyeItem` → [`EnderEyeBehavior`]
//! - `InstrumentItem` (goat horn) → [`GoatHornBehavior`]
//!
//! Velocity math replicates `Projectile.spawnProjectileFromRotation` →
//! `Projectile.shootFromRotation` → `Projectile.getMovementToShoot`
//! (direction from look rotation, pitch offset, inaccuracy triangle spread,
//! scaled by the item's `PROJECTILE_SHOOT_POWER`).
//!
//! Cake is intentionally not here (block-side, MC `CakeBlock`).

use crate::behavior::InteractionResult;
use crate::block::{BlockId, BlockState};
use crate::component::{ComponentType, UseAnimation};
use crate::direction::Direction;
use crate::item::{ItemId, ItemStack};
use crate::item_behavior::{ItemBehavior, ItemBehaviorRegistry, ItemEvent, UseCtx, UseOnCtx};

// ---------------------------------------------------------------------------
// MC `Potions.java` — potion → effects table (registry order).
// ---------------------------------------------------------------------------

/// One effect entry: (effect registry id, duration in ticks, amplifier).
type EffectEntry = (&'static str, i32, i32);

/// MC `Potions.java` definitions, in registration order. The index into this
/// table doubles as the `SpawnEntity.data` payload for thrown potions so the
/// entity side can recover the potion without an item stack.
///
/// NOTE(parity): the potion registry itself is being built elsewhere
/// (Phase 2.3); this table keys by the same id strings so it can be replaced
/// by a registry lookup without changing callers.
pub const POTIONS: &[(&str, &[EffectEntry])] = &[
    ("minecraft:water", &[]),
    ("minecraft:mundane", &[]),
    ("minecraft:thick", &[]),
    ("minecraft:awkward", &[]),
    ("minecraft:night_vision", &[("minecraft:night_vision", 3600, 0)]),
    ("minecraft:long_night_vision", &[("minecraft:night_vision", 9600, 0)]),
    ("minecraft:invisibility", &[("minecraft:invisibility", 3600, 0)]),
    ("minecraft:long_invisibility", &[("minecraft:invisibility", 9600, 0)]),
    ("minecraft:leaping", &[("minecraft:jump_boost", 3600, 0)]),
    ("minecraft:long_leaping", &[("minecraft:jump_boost", 9600, 0)]),
    ("minecraft:strong_leaping", &[("minecraft:jump_boost", 1800, 1)]),
    ("minecraft:fire_resistance", &[("minecraft:fire_resistance", 3600, 0)]),
    ("minecraft:long_fire_resistance", &[("minecraft:fire_resistance", 9600, 0)]),
    ("minecraft:swiftness", &[("minecraft:speed", 3600, 0)]),
    ("minecraft:long_swiftness", &[("minecraft:speed", 9600, 0)]),
    ("minecraft:strong_swiftness", &[("minecraft:speed", 1800, 1)]),
    ("minecraft:slowness", &[("minecraft:slowness", 1800, 0)]),
    ("minecraft:long_slowness", &[("minecraft:slowness", 4800, 0)]),
    ("minecraft:strong_slowness", &[("minecraft:slowness", 400, 3)]),
    (
        "minecraft:turtle_master",
        &[("minecraft:slowness", 400, 3), ("minecraft:resistance", 400, 2)],
    ),
    (
        "minecraft:long_turtle_master",
        &[("minecraft:slowness", 800, 3), ("minecraft:resistance", 800, 2)],
    ),
    (
        "minecraft:strong_turtle_master",
        &[("minecraft:slowness", 400, 5), ("minecraft:resistance", 400, 3)],
    ),
    ("minecraft:water_breathing", &[("minecraft:water_breathing", 3600, 0)]),
    ("minecraft:long_water_breathing", &[("minecraft:water_breathing", 9600, 0)]),
    ("minecraft:healing", &[("minecraft:instant_health", 1, 0)]),
    ("minecraft:strong_healing", &[("minecraft:instant_health", 1, 1)]),
    ("minecraft:harming", &[("minecraft:instant_damage", 1, 0)]),
    ("minecraft:strong_harming", &[("minecraft:instant_damage", 1, 1)]),
    ("minecraft:poison", &[("minecraft:poison", 900, 0)]),
    ("minecraft:long_poison", &[("minecraft:poison", 1800, 0)]),
    ("minecraft:strong_poison", &[("minecraft:poison", 432, 1)]),
    ("minecraft:regeneration", &[("minecraft:regeneration", 900, 0)]),
    ("minecraft:long_regeneration", &[("minecraft:regeneration", 1800, 0)]),
    ("minecraft:strong_regeneration", &[("minecraft:regeneration", 450, 1)]),
    ("minecraft:strength", &[("minecraft:strength", 3600, 0)]),
    ("minecraft:long_strength", &[("minecraft:strength", 9600, 0)]),
    ("minecraft:strong_strength", &[("minecraft:strength", 1800, 1)]),
    ("minecraft:weakness", &[("minecraft:weakness", 1800, 0)]),
    ("minecraft:long_weakness", &[("minecraft:weakness", 4800, 0)]),
    ("minecraft:luck", &[("minecraft:luck", 6000, 0)]),
    ("minecraft:slow_falling", &[("minecraft:slow_falling", 1800, 0)]),
    ("minecraft:long_slow_falling", &[("minecraft:slow_falling", 4800, 0)]),
    ("minecraft:wind_charged", &[("minecraft:wind_charged", 3600, 0)]),
    ("minecraft:weaving", &[("minecraft:weaving", 3600, 0)]),
    ("minecraft:oozing", &[("minecraft:oozing", 3600, 0)]),
    ("minecraft:infested", &[("minecraft:infested", 3600, 0)]),
];

/// Effects for a potion registry id (MC `Potion.getEffects`); empty slice
/// for unknown ids (matches `PotionContents.EMPTY`).
pub fn potion_effects(potion_id: &str) -> &'static [EffectEntry] {
    POTIONS
        .iter()
        .find(|(id, _)| *id == potion_id)
        .map(|(_, effects)| *effects)
        .unwrap_or(&[])
}

/// Table index for a potion id, or -1 (used as the `SpawnEntity.data`
/// payload for thrown potions).
pub fn potion_index(potion_id: &str) -> i32 {
    POTIONS
        .iter()
        .position(|(id, _)| *id == potion_id)
        .map(|i| i as i32)
        .unwrap_or(-1)
}

/// Inverse of [`potion_index`] (entity side decodes thrown-potion contents).
pub fn potion_by_index(index: i32) -> Option<&'static str> {
    POTIONS.get(index as usize).map(|(id, _)| *id)
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/// Player eye height (MC `Player.getEyeHeight` standing).
const PLAYER_EYE_HEIGHT: f64 = 1.62;

/// MC `Level.getMinY()` / logical height defaults for the overworld
/// (used by `TeleportRandomlyConsumeEffect` clamp).
const WORLD_MIN_Y: i32 = -64;
const WORLD_LOGICAL_HEIGHT: i32 = 384;

/// MC `ItemStack.consume(1, player)` + `usingConvertsTo` remainder.
///
/// Returns the stack to keep after consuming one. When the stack is
/// exhausted, `remainder` (MC `UseRemainder` / `usingConvertsTo`) is
/// returned instead.
///
/// TODO(parity): MC grants the remainder to the inventory when consuming
/// from a stack with count > 1 (e.g. honey bottles stack to 16); the core
/// event model can only return a single stack.
fn consume_with_remainder(mut stack: ItemStack, remainder: Option<ItemStack>) -> ItemStack {
    stack.count -= 1;
    if stack.count <= 0 {
        remainder.unwrap_or_else(ItemStack::empty)
    } else {
        stack
    }
}

/// MC `Projectile.spawnProjectileFromRotation` → `shootFromRotation` →
/// `getMovementToShoot`, computed from the player's yaw/pitch:
///
/// ```java
/// // Projectile.shootFromRotation
/// f5 = -sin(yRot) * cos(xRot);
/// f6 = -sin(xRot + pitchOffset);
/// f7 =  cos(yRot) * cos(xRot);
/// shoot(f5, f6, f7, velocity, inaccuracy);
/// // Projectile.getMovementToShoot
/// normalize().add(triangle(0, 0.0172275 * inaccuracy) per axis).scale(velocity)
/// ```
///
/// TODO(parity): MC adds the thrower's movement (`entity.getKnownMovement()`);
/// `PlayerCtx` does not carry velocity. Inaccuracy uses two `rand_float`
/// draws per axis (MC `RandomSource.triangle` = `(next - next) * dev`).
fn shoot_velocity(
    ctx: &mut UseCtx,
    pitch_offset_deg: f32,
    power: f32,
    inaccuracy: f32,
) -> [f64; 3] {
    let x_rot = ctx.player.pitch.to_radians();
    let y_rot = ctx.player.yaw.to_radians();
    let mut dx = (-y_rot.sin() * x_rot.cos()) as f64;
    let mut dy = (-(x_rot + pitch_offset_deg.to_radians()).sin()) as f64;
    let mut dz = (y_rot.cos() * x_rot.cos()) as f64;

    // Normalize (the rotation vector is unit-length already, but MC does).
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    if len > 0.0 {
        dx /= len;
        dy /= len;
        dz /= len;
    }

    // Inaccuracy: triangle(0, 0.0172275 * inaccuracy) per axis.
    let spread = (0.0172275 * inaccuracy) as f64;
    dx += (ctx.rand_float() as f64 - ctx.rand_float() as f64) * spread;
    dy += (ctx.rand_float() as f64 - ctx.rand_float() as f64) * spread;
    dz += (ctx.rand_float() as f64 - ctx.rand_float() as f64) * spread;

    [dx * power as f64, dy * power as f64, dz * power as f64]
}

/// MC `itemstack.consume(1, player)` — creative players don't consume.
fn consume_one(ctx: &UseCtx, stack: &mut ItemStack) {
    if !ctx.player.is_creative {
        stack.count -= 1;
        if stack.count <= 0 {
            *stack = ItemStack::empty();
        }
    }
}

/// Emit one effect (MC `PotionContents.applyEffects` per-effect handling:
/// instantaneous effects apply instantly rather than as timed effects).
fn emit_effect(events: &mut Vec<ItemEvent>, id: &str, duration: i32, amplifier: i32) {
    if id == "minecraft:instant_damage" {
        // MC `InstantenousMobEffect.applyInstantenousEffect`:
        // damage = 6 << amplifier (self-drink proximity 1.0).
        events.push(ItemEvent::DamagePlayer {
            amount: (6 << amplifier) as f32,
        });
    } else if id == "minecraft:instant_health" {
        // MC `HealOrHarmMobEffect.applyInstantenousEffect`: heal =
        // 4 << amplifier at drink proximity 1.0 (players are never undead,
        // so no heal/harm inversion applies here).
        events.push(ItemEvent::HealPlayer {
            amount: (4 << amplifier) as f32,
        });
    } else {
        events.push(ItemEvent::ApplyPlayerEffect {
            effect: id.to_string(),
            duration,
            amplifier,
        });
    }
}

/// Emit the potion's effects as events (MC `PotionContents.applyEffects` on
/// drink: potion effects + custom effects).
fn emit_potion_effects(ctx: &mut UseCtx, stack: &ItemStack) {
    let (potion, custom) = match stack.components.potion_contents() {
        Some(pc) => (pc.potion.clone(), pc.custom_effects.clone()),
        None => (None, Vec::new()),
    };
    if let Some(potion_id) = potion {
        for (id, duration, amplifier) in potion_effects(&potion_id) {
            emit_effect(&mut ctx.events, id, *duration, *amplifier);
        }
    }
    for inst in &custom {
        emit_effect(&mut ctx.events, &inst.id, inst.duration, inst.amplifier);
    }
}

fn glass_bottle() -> ItemStack {
    ItemStack::new(ItemId::new("minecraft:glass_bottle"), 1)
}

// ---------------------------------------------------------------------------
// PotionItem (drinkable) — MC `PotionItem` + `Consumables.DEFAULT_DRINK`
// ---------------------------------------------------------------------------

/// MC `PotionItem` (`minecraft:potion`): drinkable, 1.6s drink, converts to
/// a glass bottle (`usingConvertsTo(Items.GLASS_BOTTLE)`).
pub struct PotionDrinkBehavior;

impl ItemBehavior for PotionDrinkBehavior {
    // MC `Item.use` → `Consumable.startConsuming` → CONSUME.
    fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        InteractionResult::Consume
    }

    // MC `Consumables.DEFAULT_DRINK`: 1.6s → 32 ticks, DRINK animation.
    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        32
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Drink
    }

    fn finish_using_item(&self, ctx: &mut UseCtx, stack: ItemStack) -> ItemStack {
        emit_potion_effects(ctx, &stack);
        consume_with_remainder(stack, Some(glass_bottle()))
    }

    /// MC `PotionItem.useOn`: water potion + `CONVERTABLE_TO_MUD` block →
    /// mud (grass/dirt family converts).
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        let is_water = match stack.components.potion_contents() {
            Some(pc) => pc.potion.as_deref() == Some("minecraft:water"),
            None => false,
        };
        // MC `BlockTags.CONVERTABLE_TO_MUD`: grass_block, dirt,
        // coarse_dirt, podzol, mycelium, moss_block/carpet, rooted_dirt.
        // Block ids per metavox-worldgen `blocks` module.
        // TODO(parity): moss blocks / rooted dirt ids not registered yet.
        let state = ctx.world.get_block(ctx.clicked_pos);
        let convertable = matches!(state.block_id.0, 2 | 3 | 9 | 13 | 16);

        if ctx.clicked_face != Direction::Down && convertable && is_water {
            let pos = ctx.clicked_pos;
            ctx.events.push(ItemEvent::PlaySound {
                id: "minecraft:entity.generic.splash".to_string(),
                pos: [pos[0] as f64, pos[1] as f64, pos[2] as f64],
            });
            // MC also sends SPLASH particles (no particle event in core).
            ctx.events.push(ItemEvent::PlaySound {
                id: "minecraft:item.bottle.empty".to_string(),
                pos: [pos[0] as f64, pos[1] as f64, pos[2] as f64],
            });
            ctx.world.set_block(pos, BlockState::new(BlockId(12), 0)); // mud
            // MC `ItemUtils.createFilledResult`: bottle replaces the potion
            // (creative keeps the potion; handled by the app writing back).
            if !ctx.player.is_creative {
                *stack = glass_bottle();
            }
            InteractionResult::Success
        } else {
            InteractionResult::Pass
        }
    }
}

// ---------------------------------------------------------------------------
// Splash / Lingering potions — MC `ThrowablePotionItem`
// ---------------------------------------------------------------------------

/// MC `SplashPotionItem` / `LingeringPotionItem` (`ThrowablePotionItem`):
/// instant throw, `PROJECTILE_SHOOT_POWER` 0.5, pitch offset -20°.
///
/// `data` carries [`potion_index`] so the projectile entity can recover the
/// potion contents. Lingering potions spawn an area effect cloud on impact —
/// that is entity-side logic (MC `ThrownLingeringPotion.onHit`); the
/// `minecraft:lingering_potion` entity handles it.
pub struct ThrownPotionBehavior {
    /// Entity kind: `minecraft:potion` (splash) or
    /// `minecraft:lingering_potion` (lingering).
    kind: &'static str,
    sound: &'static str,
}

impl ItemBehavior for ThrownPotionBehavior {
    fn use_item(&self, ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        // MC `SplashPotionItem.use`: throw sound at the player, then
        // `ThrowablePotionItem.use` spawns the projectile.
        let pos = ctx.player.position;
        ctx.events.push(ItemEvent::PlaySound {
            id: self.sound.to_string(),
            pos,
        });

        let data = stack
            .components
            .potion_contents()
            .and_then(|pc| pc.potion.as_deref())
            .map(potion_index)
            .unwrap_or(-1);

        let spawn_pos = [pos[0], pos[1] + PLAYER_EYE_HEIGHT - 0.1, pos[2]];
        let velocity = shoot_velocity(ctx, -20.0, 0.5, 1.0);
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: self.kind.to_string(),
            pos: spawn_pos,
            velocity,
            data,
        });

        consume_one(ctx, stack);
        InteractionResult::Success
    }
}

// ---------------------------------------------------------------------------
// Milk bucket — MC `Consumables.MILK_BUCKET`
// ---------------------------------------------------------------------------

/// MC milk bucket: 1.6s drink, clears all status effects, remainder bucket.
pub struct MilkBucketBehavior;

impl ItemBehavior for MilkBucketBehavior {
    fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        32
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Drink
    }

    fn finish_using_item(&self, ctx: &mut UseCtx, stack: ItemStack) -> ItemStack {
        // MC `ClearAllStatusEffectsConsumeEffect`.
        ctx.events.push(ItemEvent::ClearPlayerEffects);
        consume_with_remainder(
            stack,
            Some(ItemStack::new(ItemId::new("minecraft:bucket"), 1)),
        )
    }
}

// ---------------------------------------------------------------------------
// Honey bottle — MC `Consumables.HONEY_BOTTLE`
// ---------------------------------------------------------------------------

/// MC honey bottle: 2.0s drink (`Consumables.HONEY_BOTTLE.consumeSeconds`),
/// food 6/0.1, removes poison only (`RemoveStatusEffectsConsumeEffect`),
/// remainder glass bottle.
pub struct HoneyBottleBehavior;

impl ItemBehavior for HoneyBottleBehavior {
    fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        40 // MC Consumables.HONEY_BOTTLE: 2.0s * 20
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Drink
    }

    fn finish_using_item(&self, ctx: &mut UseCtx, stack: ItemStack) -> ItemStack {
        // MC `Foods.HONEY_BOTTLE`: nutrition 6, saturation modifier 0.1.
        ctx.events.push(ItemEvent::FeedPlayer {
            nutrition: 6,
            saturation: 0.1,
        });
        // MC removes poison via `RemoveStatusEffectsConsumeEffect(POISON)`.
        // TODO(parity): no targeted-remove ItemEvent exists yet; emit a
        // duration-0 poison marker the app can interpret as removal (a
        // duration-0 apply is otherwise a no-op). ClearPlayerEffects would
        // be wrong — honey only cures poison.
        ctx.events.push(ItemEvent::ApplyPlayerEffect {
            effect: "minecraft:poison".to_string(),
            duration: 0,
            amplifier: 0,
        });
        consume_with_remainder(stack, Some(glass_bottle()))
    }
}

// ---------------------------------------------------------------------------
// Suspicious stew — MC `SuspiciousStewItem` (data-driven in 1.21.11)
// ---------------------------------------------------------------------------

/// MC suspicious stew: food 6/0.6 (always edible), applies the stored
/// `SUSPICIOUS_STEW_EFFECTS` component entries (amplifier 0, per-entry
/// duration), remainder bowl.
pub struct SuspiciousStewBehavior;

impl ItemBehavior for SuspiciousStewBehavior {
    fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        32 // MC default food consume: 1.6s
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Eat
    }

    fn finish_using_item(&self, ctx: &mut UseCtx, stack: ItemStack) -> ItemStack {
        // MC `Foods.SUSPICIOUS_STEW`: stew(6) → nutrition 6, modifier 0.6.
        ctx.events.push(ItemEvent::FeedPlayer {
            nutrition: 6,
            saturation: 0.6,
        });
        // MC `SuspiciousStewEffects.onConsume` (ConsumableListener): applies
        // each stored entry as a MobEffectInstance(effect, duration).
        // TODO(parity): metavox has no SuspiciousStewEffects component yet;
        // MC's default is `SuspiciousStewEffects.EMPTY` (no effects), so
        // nothing is applied until the component lands. Custom effects can
        // be carried on PotionContents as an interim channel:
        if let Some(pc) = stack.components.potion_contents() {
            for inst in &pc.custom_effects {
                ctx.events.push(ItemEvent::ApplyPlayerEffect {
                    effect: inst.id.clone(),
                    duration: inst.duration,
                    amplifier: inst.amplifier,
                });
            }
        }
        consume_with_remainder(
            stack,
            Some(ItemStack::new(ItemId::new("minecraft:bowl"), 1)),
        )
    }
}

// ---------------------------------------------------------------------------
// Chorus fruit — MC `TeleportRandomlyConsumeEffect`
// ---------------------------------------------------------------------------

/// MC chorus fruit: food 4/0.3 (always edible) +
/// `TeleportRandomlyConsumeEffect` (default diameter 16): up to 16 attempts,
/// each ±8 blocks per axis; `LivingEntity.randomTeleport` drops the target
/// down until a motion-blocking block is found.
pub struct ChorusFruitBehavior;

impl ItemBehavior for ChorusFruitBehavior {
    fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        32
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Eat
    }

    fn finish_using_item(&self, ctx: &mut UseCtx, stack: ItemStack) -> ItemStack {
        // MC `Foods.CHORUS_FRUIT`: nutrition 4, saturation modifier 0.3.
        ctx.events.push(ItemEvent::FeedPlayer {
            nutrition: 4,
            saturation: 0.3,
        });

        // MC `TeleportRandomlyConsumeEffect.apply` (diameter 16.0).
        let [x, y, z] = ctx.player.position;
        let diameter = 16.0f64;
        let min_y = WORLD_MIN_Y as f64;
        let max_y = (WORLD_MIN_Y + WORLD_LOGICAL_HEIGHT - 1) as f64;
        for _ in 0..16 {
            let dx = x + (ctx.rand_float() as f64 - 0.5) * diameter;
            let dy = (y + (ctx.rand_float() as f64 - 0.5) * diameter).clamp(min_y, max_y);
            let dz = z + (ctx.rand_float() as f64 - 0.5) * diameter;

            // MC `LivingEntity.randomTeleport`: scan down from the target
            // position until a block blocks motion; land on top of it.
            let bx = dx.floor() as i32;
            let mut by = dy.floor() as i32;
            let bz = dz.floor() as i32;
            let mut land_y = dy;
            let mut found = false;
            while !found && by > WORLD_MIN_Y {
                let below = ctx.world.get_block([bx, by - 1, bz]);
                // MC `blocksMotion()` ≈ any non-air block.
                if !below.is_air() {
                    found = true;
                } else {
                    land_y -= 1.0;
                    by -= 1;
                }
            }
            // TODO(parity): MC also requires `noCollision` + no liquid at
            // the destination and chunk-loaded checks; core has no AABB
            // collision against blocks here.
            if found {
                ctx.events.push(ItemEvent::TeleportPlayer {
                    pos: [dx, land_y, dz],
                });
                // MC plays the teleport sound at the destination.
                ctx.events.push(ItemEvent::PlaySound {
                    id: "minecraft:item.chorus_fruit.teleport".to_string(),
                    pos: [dx, land_y, dz],
                });
                break;
            }
        }

        consume_with_remainder(stack, None)
    }
}

// ---------------------------------------------------------------------------
// Ominous bottle — MC `OminousBottleAmplifier` ConsumableListener
// ---------------------------------------------------------------------------

/// MC ominous bottle: 1.6s drink; grants Bad Omen for 120000 ticks at the
/// `OMINOUS_BOTTLE_AMPLIFIER` component value (0–4); plays the dispose sound
/// after consuming (`Consumables.OMINOUS_BOTTLE.soundAfterConsume`).
pub struct OminousBottleBehavior;

impl ItemBehavior for OminousBottleBehavior {
    fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        32
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Drink
    }

    fn finish_using_item(&self, ctx: &mut UseCtx, stack: ItemStack) -> ItemStack {
        // MC `OminousBottleAmplifier.onConsume`: BAD_OMEN, 120000, value.
        let amplifier = stack
            .components
            .ominous_bottle_amplifier()
            .unwrap_or(0)
            .clamp(0, 4);
        ctx.events.push(ItemEvent::ApplyPlayerEffect {
            effect: "minecraft:bad_omen".to_string(),
            duration: 120000,
            amplifier,
        });
        ctx.events.push(ItemEvent::PlaySound {
            id: "minecraft:item.ominous_bottle.dispose".to_string(),
            pos: ctx.player.position,
        });
        // No `usingConvertsTo` — the bottle is simply consumed.
        consume_with_remainder(stack, None)
    }
}

// ---------------------------------------------------------------------------
// Dried kelp — MC `Consumables.DRIED_KELP`
// ---------------------------------------------------------------------------

/// MC dried kelp: 0.8s eat (16 ticks — the fast food), food 1/0.3.
pub struct DriedKelpBehavior;

impl ItemBehavior for DriedKelpBehavior {
    fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        16 // MC Consumables.DRIED_KELP: 0.8s * 20
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Eat
    }

    fn finish_using_item(&self, ctx: &mut UseCtx, stack: ItemStack) -> ItemStack {
        // MC `Foods.DRIED_KELP`: nutrition 1, saturation modifier 0.3
        // (final saturation added by FoodData = 1 * 0.3 * 2 = 0.6).
        ctx.events.push(ItemEvent::FeedPlayer {
            nutrition: 1,
            saturation: 0.3,
        });
        consume_with_remainder(stack, None)
    }
}

// ---------------------------------------------------------------------------
// Throwable items — MC `EggItem` / `SnowballItem` / `EnderpearlItem` /
// `ExperienceBottleItem` / `WindChargeItem`
// ---------------------------------------------------------------------------

/// Shared throwable behavior (MC `ProjectileItem` use flow):
/// play throw sound, spawn the projectile from the look rotation
/// (`spawnProjectileFromRotation` with the item's pitch offset and
/// `PROJECTILE_SHOOT_POWER`), consume one unless creative, SUCCESS.
///
/// Landing effects (ender pearl teleport + 5 damage, splash potion area
/// effects, wind charge gust, egg/snowball hits) are entity-side.
///
/// TODO(parity): MC applies use cooldowns (ender pearl 1.0s, wind charge
/// 0.5s) before allowing another throw; cooldowns live app-side today.
pub struct ThrowableBehavior {
    kind: &'static str,
    /// MC `spawnProjectileFromRotation` pitch offset (degrees).
    pitch_offset: f32,
    /// MC per-item `PROJECTILE_SHOOT_POWER` / spawn power.
    power: f32,
    sound: &'static str,
}

impl ItemBehavior for ThrowableBehavior {
    fn use_item(&self, ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        // MC throws from eye height minus 0.1 (ThrowableItemProjectile).
        let pos = ctx.player.position;
        let spawn_pos = [pos[0], pos[1] + PLAYER_EYE_HEIGHT - 0.1, pos[2]];
        let velocity = shoot_velocity(ctx, self.pitch_offset, self.power, 1.0);

        ctx.events.push(ItemEvent::PlaySound {
            id: self.sound.to_string(),
            pos,
        });
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: self.kind.to_string(),
            pos: spawn_pos,
            velocity,
            data: 0,
        });

        consume_one(ctx, stack);
        InteractionResult::Success
    }
}

/// MC `EnderEyeItem.use`: launches an eye of ender toward the nearest
/// stronghold. Structure lookup is app/entity-side, so core emits the
/// entity with zero velocity and lets the entity resolve the target.
pub struct EnderEyeBehavior;

/// End portal frame block id (MC `Blocks.END_PORTAL_FRAME`).
const END_PORTAL_FRAME_ID: u16 = 148;
/// End portal block id (MC `Blocks.END_PORTAL`).
const END_PORTAL_ID: u16 = 149;

/// MC `BlockPattern.find` for `EndPortalFrameBlock.getOrCreatePortalShape`:
/// a 5x5 flat ring (`"?vvv?"`, `">???<"`, `">???<"`, `">???<"`, `"?^^^?"`)
/// of eyed frames facing the center. Scans the 5x5x5 cube anchored at
/// `eye_pos` for every (forwards, up) direction pair, exactly like MC, and
/// returns the `frontTopLeft` origin of the first match.
fn find_end_portal_ring(world: &dyn crate::behavior::BlockWorld, eye_pos: [i32; 3]) -> Option<[i32; 3]> {
    // Pattern rows in `BlockPatternBuilder.aisle` order: single depth layer
    // (k=0), height = row, width = column.
    const ROWS: [&[u8; 5]; 5] = [b"?vvv?", b">???<", b">???<", b">???<", b"?^^^?"];
    for dx in 0..5 {
        for dy in 0..5 {
            for dz in 0..5 {
                let origin = [eye_pos[0] + dx, eye_pos[1] + dy, eye_pos[2] + dz];
                for &forwards in &Direction::ALL {
                    for &up in &Direction::ALL {
                        // MC `find`: up must not equal forwards or its opposite.
                        if up == forwards || up == forwards.opposite() {
                            continue;
                        }
                        if ring_matches(world, origin, forwards, up, &ROWS) {
                            return Some(origin);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Check one origin/direction combination against the 5x5 ring pattern
/// (MC `BlockPattern.matches` → `translateAndRotate`, depth k = 0).
fn ring_matches(
    world: &dyn crate::behavior::BlockWorld,
    origin: [i32; 3],
    forwards: Direction,
    up: Direction,
    rows: &[&[u8; 5]; 5],
) -> bool {
    let f = forwards.normal();
    let u = up.normal();
    let cross = f.cross(u);
    for (j, row) in rows.iter().enumerate() {
        for (i, &ch) in row.iter().enumerate() {
            if ch == b'?' {
                continue;
            }
            // translateAndRotate(origin, forwards, up, i, j, k=0):
            // offset = up * -j + cross * i.
            let pos = [
                origin[0] + u.x * -(j as i32) + cross.x * i as i32,
                origin[1] + u.y * -(j as i32) + cross.y * i as i32,
                origin[2] + u.z * -(j as i32) + cross.z * i as i32,
            ];
            if !ring_cell_matches(world, pos, ch) {
                return false;
            }
        }
    }
    true
}

/// One ring cell: an eyed end portal frame facing the char's direction
/// (MC `BlockStatePredicate.forBlock(END_PORTAL_FRAME).where(HAS_EYE, true)
/// .where(FACING, ...)`; unloaded columns never match).
fn ring_cell_matches(world: &dyn crate::behavior::BlockWorld, pos: [i32; 3], ch: u8) -> bool {
    if !world.is_loaded(pos) {
        return false;
    }
    let state = world.get_block(pos);
    if state.block_id.0 != END_PORTAL_FRAME_ID || state.state_data & 4 != 0 {
        return false;
    }
    // FACING raw: north=0, south=1, west=2, east=3 (low 2 bits).
    match state.state_data & 3 {
        0 => ch == b'v',
        1 => ch == b'^',
        2 => ch == b'>',
        _ => ch == b'<',
    }
}

impl ItemBehavior for EnderEyeBehavior {
    fn use_item(&self, ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        let pos = ctx.player.position;
        // MC `EyeOfEnder` spawns at (x, y + 0.5, z).
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: "minecraft:eye_of_ender".to_string(),
            pos: [pos[0], pos[1] + 0.5, pos[2]],
            // TODO(parity): MC signals the eye toward the nearest
            // `EYE_OF_ENDER_LOCATED` structure; no structure registry in
            // core yet — the entity side must handle the flight path.
            velocity: [0.0, 0.0, 0.0],
            data: 0,
        });
        ctx.events.push(ItemEvent::PlaySound {
            id: "minecraft:entity.ender_eye.launch".to_string(),
            pos,
        });
        consume_one(ctx, stack);
        InteractionResult::Success
    }

    // MC `EnderEyeItem.useOn`: insert the eye into an eyeless end portal
    // frame; when the 12th frame completes the ring, fill the 3x3 interior
    // with end portal blocks and play the spawn sound.
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        let state = ctx.world.get_block(ctx.clicked_pos);
        // HAS_EYE is bit 2 (raw 0 = true). Non-frame or already-eyed → PASS.
        if state.block_id.0 != END_PORTAL_FRAME_ID || state.state_data & 4 == 0 {
            return InteractionResult::Pass;
        }
        // MC `level.setBlock(pos, HAS_EYE=true, 2)`. `Block.pushEntitiesUp`
        // (bump entities out of the block) has no core equivalent.
        ctx.world
            .set_block(ctx.clicked_pos, BlockState::new(state.block_id, state.state_data & 3));
        // MC `itemstack.shrink(1)`; creative `hasInfiniteMaterials` restores
        // the count afterwards (ServerPlayerGameMode.useItemOn).
        if !ctx.player.is_creative {
            stack.count -= 1;
            if stack.count <= 0 {
                *stack = ItemStack::empty();
            }
        }
        // MC `level.levelEvent(1503, blockpos, 0)`.
        ctx.events.push(ItemEvent::PlaySound {
            id: "minecraft:block.end_portal_frame.fill".to_string(),
            pos: [
                ctx.clicked_pos[0] as f64,
                ctx.clicked_pos[1] as f64,
                ctx.clicked_pos[2] as f64,
            ],
        });
        if let Some(front_top_left) = find_end_portal_ring(ctx.world, ctx.clicked_pos) {
            // MC: interior at frontTopLeft.offset(-3, 0, -3), filled 3x3
            // (destroyBlock first, then setBlock — the interior is air in
            // normal play, so a plain set matches).
            for i in 0..3 {
                for j in 0..3 {
                    let p = [
                        front_top_left[0] - 3 + i,
                        front_top_left[1],
                        front_top_left[2] - 3 + j,
                    ];
                    ctx.world.set_block(p, BlockState::new(BlockId(END_PORTAL_ID), 0));
                }
            }
            // MC `level.globalLevelEvent(1038, frontTopLeft.offset(-2, 0, -2))`.
            ctx.events.push(ItemEvent::PlaySound {
                id: "minecraft:block.end_portal.spawn".to_string(),
                pos: [
                    (front_top_left[0] - 2) as f64,
                    front_top_left[1] as f64,
                    (front_top_left[2] - 2) as f64,
                ],
            });
        }
        InteractionResult::Success
    }

    // MC `EnderEyeItem.getUseDuration` returns 0.
    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        0
    }
}

// ---------------------------------------------------------------------------
// Goat horn — MC `InstrumentItem`
// ---------------------------------------------------------------------------

/// MC goat horn (`InstrumentItem`): starts a 7-second toot, plays the
/// instrument sound at volume `range / 16` (256 / 16 = 16).
///
/// TODO(parity): metavox has no INSTRUMENT component yet; the instrument
/// (and its sound variant) is read from a `JukeboxPlayable`-style string on
/// the stack if present, otherwise the default ponder horn sound variant 0
/// is used. `UseAnimation::TOOT_HORN` has no core equivalent either.
pub struct GoatHornBehavior;

/// MC `Instruments`: all goat horns use 7.0s duration, 256 range.
const GOAT_HORN_DURATION_TICKS: i32 = 140; // floor(7.0 * 20)

impl ItemBehavior for GoatHornBehavior {
    fn use_item(&self, ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        // Instrument sound: MC `Instrument.soundEvent`. Without the
        // INSTRUMENT component, fall back to the first variant
        // (`item.goat_horn.sound.0` = ponder goat horn, the default horn).
        let sound = stack
            .components
            .get_str(ComponentType::JukeboxPlayable)
            .map(|s| s.to_string())
            .unwrap_or_else(|| "minecraft:item.goat_horn.sound.0".to_string());
        ctx.events.push(ItemEvent::PlaySound {
            id: sound,
            pos: ctx.player.position,
        });
        // MC: `player.startUsingItem` + cooldown floor(useDuration * 20).
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        GOAT_HORN_DURATION_TICKS
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        // TODO(parity): MC returns TOOT_HORN; not modeled in core.
        UseAnimation::None
    }
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register all consumable & throwable behaviors (called from app setup).
pub fn register(reg: &mut ItemBehaviorRegistry) {
    // Drinks / food.
    reg.register("minecraft:potion", Box::new(PotionDrinkBehavior));
    reg.register(
        "minecraft:splash_potion",
        Box::new(ThrownPotionBehavior {
            kind: "minecraft:potion",
            sound: "minecraft:entity.splash_potion.throw",
        }),
    );
    reg.register(
        "minecraft:lingering_potion",
        Box::new(ThrownPotionBehavior {
            kind: "minecraft:lingering_potion",
            sound: "minecraft:entity.lingering_potion.throw",
        }),
    );
    reg.register("minecraft:milk_bucket", Box::new(MilkBucketBehavior));
    reg.register("minecraft:honey_bottle", Box::new(HoneyBottleBehavior));
    reg.register(
        "minecraft:suspicious_stew",
        Box::new(SuspiciousStewBehavior),
    );
    reg.register("minecraft:chorus_fruit", Box::new(ChorusFruitBehavior));
    reg.register("minecraft:ominous_bottle", Box::new(OminousBottleBehavior));
    reg.register("minecraft:dried_kelp", Box::new(DriedKelpBehavior));
    reg.register("minecraft:goat_horn", Box::new(GoatHornBehavior));

    // Throwables (MC per-item power / pitch offset from the item classes).
    reg.register(
        "minecraft:egg",
        Box::new(ThrowableBehavior {
            kind: "minecraft:egg",
            pitch_offset: 0.0,
            power: 1.5,
            sound: "minecraft:entity.egg.throw",
        }),
    );
    reg.register(
        "minecraft:snowball",
        Box::new(ThrowableBehavior {
            kind: "minecraft:snowball",
            pitch_offset: 0.0,
            power: 1.5,
            sound: "minecraft:entity.snowball.throw",
        }),
    );
    reg.register(
        "minecraft:ender_pearl",
        Box::new(ThrowableBehavior {
            kind: "minecraft:ender_pearl",
            pitch_offset: 0.0,
            power: 1.5,
            sound: "minecraft:entity.ender_pearl.throw",
        }),
    );
    // MC `ExperienceBottleItem`: pitch offset -20°, power 0.7.
    reg.register(
        "minecraft:experience_bottle",
        Box::new(ThrowableBehavior {
            kind: "minecraft:experience_bottle",
            pitch_offset: -20.0,
            power: 0.7,
            sound: "minecraft:entity.experience_bottle.throw",
        }),
    );
    reg.register(
        "minecraft:wind_charge",
        Box::new(ThrowableBehavior {
            kind: "minecraft:wind_charge",
            pitch_offset: 0.0,
            power: 1.5,
            sound: "minecraft:entity.wind_charge.throw",
        }),
    );
    reg.register("minecraft:ender_eye", Box::new(EnderEyeBehavior));
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behavior::BlockWorld;
    use crate::component::{
        ComponentValue, PotionContentsComponent, StatusEffectInstance,
    };
    use crate::item_behavior::InteractionHand;
    use crate::tick::{BlockPos, TickScheduler};
    use std::collections::HashMap as Map;

    /// Flat world: solid stone at and below y=63, air above.
    #[derive(Default)]
    struct TestWorld {
        blocks: Map<BlockPos, BlockState>,
    }

    impl BlockWorld for TestWorld {
        fn get_block(&self, pos: BlockPos) -> BlockState {
            if let Some(state) = self.blocks.get(&pos) {
                return *state;
            }
            if pos[1] <= 63 {
                BlockState::new(BlockId(1), 0) // stone ground
            } else {
                BlockState::AIR
            }
        }
        fn set_block(&mut self, pos: BlockPos, state: BlockState) {
            self.blocks.insert(pos, state);
        }
    }

    fn make_ctx<'a, W: BlockWorld + 'a>(
        world: &'a mut W,
        scheduler: &'a mut TickScheduler,
        rand: &'a mut u32,
        player: [f64; 3],
        is_creative: bool,
    ) -> UseCtx<'a> {
        UseCtx {
            world,
            scheduler,
            current_tick: 0,
            rand_value: rand,
            player: crate::item_behavior::PlayerCtx {
                position: player,
                yaw: 0.0,
                pitch: 0.0,
                is_sneaking: false,
                is_creative,
                food_level: 20,
                peaceful: false,
            },
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        }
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

    fn potion_stack(potion_id: &str) -> ItemStack {
        let mut stack = ItemStack::new(ItemId::new("minecraft:potion"), 1);
        stack.set_component(
            ComponentType::PotionContents,
            ComponentValue::PotionContents(PotionContentsComponent {
                potion: Some(potion_id.to_string()),
                custom_color: None,
                custom_effects: Vec::new(),
            }),
        );
        stack
    }

    #[test]
    fn potion_drink_applies_effects_and_returns_bottle() {
        let behavior = PotionDrinkBehavior;
        let stack = potion_stack("minecraft:regeneration");
        assert_eq!(behavior.use_duration(&stack), 32);
        assert_eq!(behavior.use_animation(&stack), UseAnimation::Drink);

        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [0.0; 3], false);
        let remainder = behavior.finish_using_item(&mut ctx, stack);

        let effects = effect_events(&ctx.events);
        assert_eq!(
            effects,
            vec![("minecraft:regeneration".to_string(), 900, 0)]
        );
        assert_eq!(remainder.item, ItemId::new("minecraft:glass_bottle"));
        assert_eq!(remainder.count, 1);
    }

    #[test]
    fn potion_drink_applies_custom_effects_and_harming_damage() {
        let behavior = PotionDrinkBehavior;
        let mut stack = ItemStack::new(ItemId::new("minecraft:potion"), 1);
        stack.set_component(
            ComponentType::PotionContents,
            ComponentValue::PotionContents(PotionContentsComponent {
                potion: Some("minecraft:strong_harming".to_string()),
                custom_color: None,
                custom_effects: vec![StatusEffectInstance {
                    id: "minecraft:speed".to_string(),
                    amplifier: 1,
                    duration: 1200,
                    ambient: false,
                    show_particles: true,
                    show_icon: true,
                }],
            }),
        );

        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [0.0; 3], false);
        let _ = behavior.finish_using_item(&mut ctx, stack);

        // strong_harming = instant_damage amp 1 → DamagePlayer 12 (6 << 1);
        // custom effect applied as a timed effect.
        assert!(ctx
            .events
            .contains(&ItemEvent::DamagePlayer { amount: 12.0 }));
        let effects = effect_events(&ctx.events);
        assert_eq!(effects, vec![("minecraft:speed".to_string(), 1200, 1)]);
    }

    #[test]
    fn potion_drink_healing_emits_heal_player() {
        // MC `HealOrHarmMobEffect.applyInstantenousEffect` at drink proximity
        // 1.0: heal = 4 << amplifier.
        let behavior = PotionDrinkBehavior;
        for (potion, expected) in [("minecraft:healing", 4.0), ("minecraft:strong_healing", 8.0)] {
            let stack = potion_stack(potion);
            let mut world = TestWorld::default();
            let mut scheduler = TickScheduler::new();
            let mut rand = 1u32;
            let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [0.0; 3], false);
            let remainder = behavior.finish_using_item(&mut ctx, stack);
            assert!(
                ctx.events.contains(&ItemEvent::HealPlayer { amount: expected }),
                "{} should heal {}",
                potion,
                expected
            );
            assert_eq!(remainder.item, ItemId::new("minecraft:glass_bottle"));
        }
    }

    #[test]
    fn milk_clears_effects_and_returns_bucket() {
        let behavior = MilkBucketBehavior;
        let stack = ItemStack::new(ItemId::new("minecraft:milk_bucket"), 1);
        assert_eq!(behavior.use_duration(&stack), 32);
        assert_eq!(behavior.use_animation(&stack), UseAnimation::Drink);

        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [0.0; 3], false);
        let remainder = behavior.finish_using_item(&mut ctx, stack);

        assert!(ctx.events.contains(&ItemEvent::ClearPlayerEffects));
        assert_eq!(remainder.item, ItemId::new("minecraft:bucket"));
    }

    #[test]
    fn chorus_fruit_teleports_within_bounds() {
        let behavior = ChorusFruitBehavior;
        let stack = ItemStack::new(ItemId::new("minecraft:chorus_fruit"), 4);

        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 12345u32; // fixed seed
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [100.0, 70.0, 100.0], false);
        let remainder = behavior.finish_using_item(&mut ctx, stack);
        assert_eq!(remainder.count, 3);

        let teleports: Vec<[f64; 3]> = ctx
            .events
            .iter()
            .filter_map(|e| match e {
                ItemEvent::TeleportPlayer { pos } => Some(*pos),
                _ => None,
            })
            .collect();
        assert_eq!(teleports.len(), 1, "exactly one successful teleport");
        let [tx, ty, tz] = teleports[0];
        // ±diameter/2 = ±8 on each axis from (100, 70, 100).
        assert!((tx - 100.0).abs() <= 8.0);
        assert!((tz - 100.0).abs() <= 8.0);
        // Ground is at y=64 (stone at <=63); landing snaps onto it when the
        // candidate is above, otherwise lands at the candidate depth... the
        // scan only descends, so ty <= candidate <= 78 and ty >= 64.
        assert!((64.0..=78.0).contains(&ty));
    }

    #[test]
    fn chorus_fruit_no_teleport_without_ground() {
        let behavior = ChorusFruitBehavior;
        let stack = ItemStack::new(ItemId::new("minecraft:chorus_fruit"), 1);

        // Void world: get_block always AIR → every attempt fails.
        struct VoidWorld;
        impl BlockWorld for VoidWorld {
            fn get_block(&self, _pos: BlockPos) -> BlockState {
                BlockState::AIR
            }
            fn set_block(&mut self, _pos: BlockPos, _state: BlockState) {}
        }

        let mut world = VoidWorld;
        let mut scheduler = TickScheduler::new();
        let mut rand = 7u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [0.0, 100.0, 0.0], false);
        let _ = behavior.finish_using_item(&mut ctx, stack);

        assert!(ctx
            .events
            .iter()
            .all(|e| !matches!(e, ItemEvent::TeleportPlayer { .. })));
        // Food is still granted (MC consumes before the teleport effect).
        assert!(ctx.events.iter().any(|e| matches!(
            e,
            ItemEvent::FeedPlayer { nutrition: 4, .. }
        )));
    }

    #[test]
    fn throwable_spawns_with_velocity_and_consumes_survival() {
        let behavior = ThrowableBehavior {
            kind: "minecraft:egg",
            pitch_offset: 0.0,
            power: 1.5,
            sound: "minecraft:entity.egg.throw",
        };
        let mut stack = ItemStack::new(ItemId::new("minecraft:egg"), 8);

        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 42u32;
        // Player looks level toward +z (yaw 0, pitch 0).
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [0.0, 64.0, 0.0], false);
        let result = behavior.use_item(&mut ctx, &mut stack);
        assert_eq!(result, InteractionResult::Success);
        assert_eq!(stack.count, 7, "survival consumes one");

        let spawns: Vec<_> = ctx
            .events
            .iter()
            .filter_map(|e| match e {
                ItemEvent::SpawnEntity { kind, pos, velocity, .. } => {
                    Some((kind.clone(), *pos, *velocity))
                }
                _ => None,
            })
            .collect();
        assert_eq!(spawns.len(), 1);
        let (kind, pos, vel) = &spawns[0];
        assert_eq!(kind, "minecraft:egg");
        // Spawns at eye height - 0.1.
        assert!((pos[1] - (64.0 + PLAYER_EYE_HEIGHT - 0.1)).abs() < 1e-9);
        let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();
        assert!(speed > 0.0, "velocity must be nonzero");
        // Power 1.5 with tiny inaccuracy spread.
        assert!((speed - 1.5).abs() < 0.1);
        // Looking level at yaw 0 → forward is +z (MC convention).
        assert!(vel[2] > 1.0);
    }

    #[test]
    fn throwable_not_consumed_in_creative() {
        let behavior = ThrowableBehavior {
            kind: "minecraft:ender_pearl",
            pitch_offset: 0.0,
            power: 1.5,
            sound: "minecraft:entity.ender_pearl.throw",
        };
        let mut stack = ItemStack::new(ItemId::new("minecraft:ender_pearl"), 8);

        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 42u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [0.0, 64.0, 0.0], true);
        let result = behavior.use_item(&mut ctx, &mut stack);
        assert_eq!(result, InteractionResult::Success);
        assert_eq!(stack.count, 8, "creative does not consume");
        assert!(ctx.events.iter().any(|e| matches!(
            e,
            ItemEvent::SpawnEntity { kind, .. } if kind == "minecraft:ender_pearl"
        )));
    }

    #[test]
    fn splash_potion_throws_with_potion_data() {
        let behavior = ThrownPotionBehavior {
            kind: "minecraft:potion",
            sound: "minecraft:entity.splash_potion.throw",
        };
        let mut stack = potion_stack("minecraft:healing");
        stack.item = ItemId::new("minecraft:splash_potion");

        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 42u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [0.0, 64.0, 0.0], false);
        let result = behavior.use_item(&mut ctx, &mut stack);
        assert_eq!(result, InteractionResult::Success);
        assert!(stack.is_empty(), "single splash potion is consumed");

        let spawn = ctx
            .events
            .iter()
            .find_map(|e| match e {
                ItemEvent::SpawnEntity {
                    kind, velocity, data, ..
                } => Some((kind.clone(), *velocity, *data)),
                _ => None,
            })
            .expect("spawn event");
        assert_eq!(spawn.0, "minecraft:potion");
        assert_eq!(spawn.2, potion_index("minecraft:healing"));
        let speed = (spawn.1[0] * spawn.1[0] + spawn.1[1] * spawn.1[1] + spawn.1[2] * spawn.1[2])
            .sqrt();
        assert!((speed - 0.5).abs() < 0.05, "throw power is 0.5");
        // Pitch offset -20° throws upward when looking level.
        assert!(spawn.1[1] > 0.0);
        // Decodable round-trip for the entity side.
        assert_eq!(
            potion_by_index(spawn.2),
            Some("minecraft:healing")
        );
    }

    #[test]
    fn ominous_bottle_applies_bad_omen_from_component() {
        let behavior = OminousBottleBehavior;
        let mut stack = ItemStack::new(ItemId::new("minecraft:ominous_bottle"), 1);
        stack.set_component(
            ComponentType::OminousBottleAmplifier,
            ComponentValue::OminousBottleAmplifier(3),
        );

        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [0.0; 3], false);
        let remainder = behavior.finish_using_item(&mut ctx, stack);
        assert!(remainder.is_empty(), "no glass bottle remainder");

        let effects = effect_events(&ctx.events);
        assert_eq!(
            effects,
            vec![("minecraft:bad_omen".to_string(), 120000, 3)]
        );
    }

    #[test]
    fn dried_kelp_fast_eat() {
        let behavior = DriedKelpBehavior;
        let stack = ItemStack::new(ItemId::new("minecraft:dried_kelp"), 1);
        assert_eq!(behavior.use_duration(&stack), 16);

        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [0.0; 3], false);
        let _ = behavior.finish_using_item(&mut ctx, stack);
        assert!(ctx.events.iter().any(|e| matches!(
            e,
            ItemEvent::FeedPlayer {
                nutrition: 1,
                saturation,
            } if (*saturation - 0.3).abs() < 1e-6
        )));
    }

    #[test]
    fn honey_bottle_feeds_and_returns_bottle() {
        let behavior = HoneyBottleBehavior;
        let stack = ItemStack::new(ItemId::new("minecraft:honey_bottle"), 1);
        assert_eq!(behavior.use_duration(&stack), 40);

        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = make_ctx(&mut world, &mut scheduler, &mut rand, [0.0; 3], false);
        let remainder = behavior.finish_using_item(&mut ctx, stack);
        assert_eq!(remainder.item, ItemId::new("minecraft:glass_bottle"));
        assert!(ctx.events.iter().any(|e| matches!(
            e,
            ItemEvent::FeedPlayer {
                nutrition: 6,
                saturation,
            } if (*saturation - 0.1).abs() < 1e-6
        )));
        // No blanket clear — honey only targets poison.
        assert!(!ctx.events.contains(&ItemEvent::ClearPlayerEffects));
    }

    #[test]
    fn potion_use_on_converts_dirt_to_mud() {
        let behavior = PotionDrinkBehavior;
        let mut stack = potion_stack("minecraft:water");

        let mut world = TestWorld::default();
        let pos: BlockPos = [3, 64, 3];
        world.set_block(pos, BlockState::new(BlockId(2), 0)); // dirt

        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = UseOnCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: crate::item_behavior::PlayerCtx {
                position: [0.0; 3],
                yaw: 0.0,
                pitch: 0.0,
                is_sneaking: false,
                is_creative: false,
                food_level: 20,
                peaceful: false,
            },
            hand: InteractionHand::MainHand,
            clicked_pos: pos,
            clicked_face: Direction::Up,
            inside_block: false,
            events: Vec::new(),
        };
        let result = behavior.use_on(&mut ctx, &mut stack);
        assert_eq!(result, InteractionResult::Success);
        assert_eq!(ctx.world.get_block(pos), BlockState::new(BlockId(12), 0));
        assert_eq!(stack.item, ItemId::new("minecraft:glass_bottle"));
    }

    #[test]
    fn registry_registers_all_consumables() {
        let mut reg = ItemBehaviorRegistry::new();
        register(&mut reg);
        for id in [
            "minecraft:potion",
            "minecraft:splash_potion",
            "minecraft:lingering_potion",
            "minecraft:milk_bucket",
            "minecraft:honey_bottle",
            "minecraft:suspicious_stew",
            "minecraft:chorus_fruit",
            "minecraft:ominous_bottle",
            "minecraft:dried_kelp",
            "minecraft:goat_horn",
            "minecraft:egg",
            "minecraft:snowball",
            "minecraft:ender_pearl",
            "minecraft:experience_bottle",
            "minecraft:wind_charge",
            "minecraft:ender_eye",
        ] {
            assert!(reg.contains(&ItemId::new(id)), "missing registration: {}", id);
        }
    }

    /// One end portal frame state: facing raw (0-3) in low 2 bits, EYE bit
    /// (`eye` true → raw 0 at bit 2).
    fn frame_state(facing: u16, eye: bool) -> BlockState {
        let eye_bit = if eye { 0 } else { 4 };
        BlockState::new(BlockId(END_PORTAL_FRAME_ID), facing | eye_bit)
    }

    /// Place the 12-frame end portal ring spanning x0..x0+4 / z0..z0+4 at
    /// height y, with every eye pointing inward (the layout MC's
    /// `EndPortalFrameBlock.getOrCreatePortalShape` matches).
    fn place_end_ring(world: &mut TestWorld, x0: i32, y: i32, z0: i32) {
        for dx in 1..4 {
            world.set_block([x0 + dx, y, z0], frame_state(1, true)); // north side faces south
            world.set_block([x0 + dx, y, z0 + 4], frame_state(0, true)); // south side faces north
        }
        for dz in 1..4 {
            world.set_block([x0, y, z0 + dz], frame_state(3, true)); // west side faces east
            world.set_block([x0 + 4, y, z0 + dz], frame_state(2, true)); // east side faces west
        }
    }

    #[test]
    fn end_portal_ring_detected_when_complete() {
        let mut world = TestWorld::default();
        let y = 80;
        // Only the north row (3 eyed frames) — no ring yet.
        for dx in 1..4 {
            world.set_block([dx, y, 0], frame_state(1, true));
        }
        assert_eq!(find_end_portal_ring(&world, [2, y, 0]), None);
        assert_eq!(find_end_portal_ring(&world, [0, y, 2]), None);

        place_end_ring(&mut world, 0, y, 0);
        // The 12th eye can be clicked on any of the 12 frames; the match
        // origin is the ring's south-east corner (4, y, 4).
        for click in [
            [2, y, 0], // north row
            [0, y, 2], // west column
            [2, y, 4], // south row
            [4, y, 2], // east column
        ] {
            assert_eq!(
                find_end_portal_ring(&world, click),
                Some([4, y, 4]),
                "click at {:?}",
                click
            );
        }
    }

    #[test]
    fn ender_eye_use_on_completes_portal() {
        let mut world = TestWorld::default();
        let y = 80;
        place_end_ring(&mut world, 0, y, 0);
        // Remove the eye from the west-column top frame (facing east, raw 3):
        // this is the "12th" eye the player inserts.
        let clicked: BlockPos = [0, y, 1];
        world.set_block(clicked, frame_state(3, false));
        assert_eq!(find_end_portal_ring(&world, clicked), None);

        let mut stack = ItemStack::new(ItemId::new("minecraft:ender_eye"), 1);
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = UseOnCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: crate::item_behavior::PlayerCtx {
                position: [0.0; 3],
                yaw: 0.0,
                pitch: 0.0,
                is_sneaking: false,
                is_creative: false,
                food_level: 20,
                peaceful: false,
            },
            hand: InteractionHand::MainHand,
            clicked_pos: clicked,
            clicked_face: Direction::Up,
            inside_block: false,
            events: Vec::new(),
        };
        let result = EnderEyeBehavior.use_on(&mut ctx, &mut stack);
        assert_eq!(result, InteractionResult::Success);
        // Eye inserted (raw 0 at bit 2), item consumed.
        assert_eq!(ctx.world.get_block(clicked), frame_state(3, true));
        assert!(stack.is_empty());
        // Ring complete → 3x3 interior filled with end portal blocks.
        for dx in 1..4 {
            for dz in 1..4 {
                assert_eq!(
                    ctx.world.get_block([dx, y, dz]),
                    BlockState::new(BlockId(END_PORTAL_ID), 0),
                    "interior at [{}, {}, {}]",
                    dx,
                    y,
                    dz
                );
            }
        }
        // Fill sound at the frame, spawn sound at the interior center.
        let sounds: Vec<&str> = ctx
            .events
            .iter()
            .filter_map(|e| match e {
                ItemEvent::PlaySound { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            sounds,
            vec!["minecraft:block.end_portal_frame.fill", "minecraft:block.end_portal.spawn"]
        );
    }

    #[test]
    fn ender_eye_use_on_ignores_non_frame_blocks() {
        let mut world = TestWorld::default();
        let y = 80;
        let mut stack = ItemStack::new(ItemId::new("minecraft:ender_eye"), 1);
        let mut scheduler = TickScheduler::new();
        let mut rand = 1u32;
        let mut ctx = UseOnCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: crate::item_behavior::PlayerCtx {
                position: [0.0; 3],
                yaw: 0.0,
                pitch: 0.0,
                is_sneaking: false,
                is_creative: false,
                food_level: 20,
                peaceful: false,
            },
            hand: InteractionHand::MainHand,
            clicked_pos: [0, y, 0],
            clicked_face: Direction::Up,
            inside_block: false,
            events: Vec::new(),
        };
        // Air block → PASS, nothing changes.
        let result = EnderEyeBehavior.use_on(&mut ctx, &mut stack);
        assert_eq!(result, InteractionResult::Pass);
        assert_eq!(stack.count, 1);
        assert!(ctx.events.is_empty());

        // An already-eyed frame → PASS too (MC returns PASS for HAS_EYE=true).
        ctx.clicked_pos = [1, y, 0];
        ctx.world.set_block(ctx.clicked_pos, frame_state(1, true));
        let result = EnderEyeBehavior.use_on(&mut ctx, &mut stack);
        assert_eq!(result, InteractionResult::Pass);
        assert_eq!(stack.count, 1);
        assert!(ctx.events.is_empty());
    }
}
