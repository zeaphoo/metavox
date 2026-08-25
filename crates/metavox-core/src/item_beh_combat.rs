//! Combat & placeable-entity item behaviors — Phase 2.1.
//!
//! Ports the MC 1.21.11 item classes in `net.minecraft.world.item`:
//! `BowItem`, `CrossbowItem`, `TridentItem`, `MaceItem`, `ShieldItem`,
//! swords (no `SwordItem` class in 1.21.11 — plain `Item` + `Weapon`/`Tool`
//! components), `BoatItem`, `MinecartItem`, `ArmorStandItem`,
//! `HangingEntityItem`/`ItemFrameItem` (item frame, glow item frame,
//! painting), `EndCrystalItem`, elytra (component-driven, no hooks) and
//! `FishingRodItem`.
//!
//! Core has no player inventory, enchantments, or entity objects; those
//! interactions are marked `TODO(app)` / `TODO(parity)` / `TODO(enchant)`
//! and surfaced through [`ItemEvent`] payloads for the app layer.

use std::sync::Arc;

use crate::behavior::InteractionResult;
use crate::block::BlockState;
use crate::component::{ChargedProjectilesComponent, ComponentType, ComponentValue, UseAnimation};
use crate::direction::Direction;
use crate::item::{ItemId, ItemStack};
use crate::item_behavior::{
    EntityRef, ItemBehavior, ItemBehaviorRegistry, ItemEvent, UseCtx, UseOnCtx,
};
use crate::registry::BlockRegistry;
use crate::tick::BlockPos;

// ---------------------------------------------------------------------------
// Shared constants & helpers
// ---------------------------------------------------------------------------

const DEG_TO_RAD: f32 = 0.017453292;
/// Player eye height above the feet position (MC `Player.getEyeHeight`).
const PLAYER_EYE_HEIGHT: f64 = 1.62;
/// Arrows spawn at `shooter.getEyeY() - 0.1` (MC `AbstractArrow` ctor).
const PROJECTILE_EYE_OFFSET: f64 = 0.1;

/// SpawnEntity data flag: bit 0 set → projectile is critical.
pub const DATA_FLAG_CRIT: i32 = 1;
/// SpawnEntity data flag for trident: creative-only pickup.
const DATA_FLAG_TRIDENT_CREATIVE_PICKUP: i32 = 1;
/// FishingRod SpawnEntity data: 1 = cast request (app converts to retract
/// when a bobber already exists).
const DATA_FLAG_BOBBER_CAST: i32 = 1;

/// MC `BowItem.getPowerForTime` (exact replica).
pub fn get_power_for_time(ticks: i32) -> f32 {
    let mut f = ticks as f32 / 20.0;
    f = (f * f + f * 2.0) / 3.0;
    if f > 1.0 {
        f = 1.0;
    }
    f
}

/// MC `RandomSource.triangle(0.0, deviation)` = deviation * (nextFloat - nextFloat).
fn triangle(ctx: &mut UseCtx, deviation: f64) -> f64 {
    deviation * (ctx.rand_float() as f64 - ctx.rand_float() as f64)
}

/// MC `Entity.shootFromRotation` + `Projectile.shoot`/`getMovementToShoot`:
/// direction from (pitch, yaw), normalized, plus per-axis inaccuracy
/// triangles, scaled by `velocity`.
fn shoot_from_rotation(
    ctx: &mut UseCtx,
    pitch: f32,
    yaw: f32,
    roll_offset: f32,
    velocity: f32,
    inaccuracy: f32,
) -> [f64; 3] {
    let x = -(yaw * DEG_TO_RAD).sin() * (pitch * DEG_TO_RAD).cos();
    let y = -((pitch + roll_offset) * DEG_TO_RAD).sin();
    let z = (yaw * DEG_TO_RAD).cos() * (pitch * DEG_TO_RAD).cos();
    let len = ((x * x + y * y + z * z) as f64).sqrt();
    let (nx, ny, nz) = (x as f64 / len, y as f64 / len, z as f64 / len);
    // Projectile.getMovementToShoot: normalize, add triangle noise, scale.
    let dev = 0.0172275 * inaccuracy as f64;
    [
        (nx + triangle(ctx, dev)) * velocity as f64,
        (ny + triangle(ctx, dev)) * velocity as f64,
        (nz + triangle(ctx, dev)) * velocity as f64,
    ]
}

/// Consume one item unless the player is in creative mode
/// (MC `ItemStack.consume(1, player)` / `shrink`).
fn consume_one(stack: &mut ItemStack, creative: bool) {
    if creative {
        return;
    }
    stack.count -= 1;
    if stack.count <= 0 {
        *stack = ItemStack::empty();
    }
}

/// Spawn position helper: block center of `pos` with a y offset.
fn block_center(pos: BlockPos, dy: f64) -> [f64; 3] {
    [pos[0] as f64 + 0.5, pos[1] as f64 + dy, pos[2] as f64 + 0.5]
}

/// MC `Mth.wrapDegrees`.
fn wrap_degrees(mut angle: f64) -> f64 {
    angle %= 360.0;
    if angle >= 180.0 {
        angle -= 360.0;
    }
    if angle < -180.0 {
        angle += 360.0;
    }
    angle
}

/// Clicked block offset onto the clicked face (MC `getClickedPos().relative(face)`
/// for non-replaceable blocks).
fn face_target(ctx: &UseOnCtx) -> BlockPos {
    let n = ctx.clicked_face.normal();
    [
        ctx.clicked_pos[0] + n.x,
        ctx.clicked_pos[1] + n.y,
        ctx.clicked_pos[2] + n.z,
    ]
}

// ---------------------------------------------------------------------------
// Tool-component driven hooks (MC base `Item` methods reading the TOOL
// component: `getDestroySpeed`, `mineBlock`, `isCorrectToolForDrops`).
// Shared by swords, mace and trident.
// ---------------------------------------------------------------------------

/// MC `Item.getDestroySpeed` → `Tool.getMiningSpeed`.
fn tool_destroy_speed(stack: &ItemStack, state: BlockState, blocks: &BlockRegistry) -> f32 {
    match stack.get_component(ComponentType::Tool) {
        Some(ComponentValue::Tool(tool)) => {
            let name = blocks.name(state.block_id);
            for rule in &tool.rules {
                if let Some(speed) = rule.speed {
                    // TODO(tags): MC rules are HolderSets (may be block tags);
                    // core rules are plain block-name lists.
                    if rule.blocks.iter().any(|b| b == name) {
                        return speed;
                    }
                }
            }
            tool.default_mining_speed
        }
        _ => 1.0,
    }
}

/// MC `Item.isCorrectToolForDrops` → `Tool.isCorrectForDrops`.
fn tool_correct_for_drops(stack: &ItemStack, state: BlockState, blocks: &BlockRegistry) -> bool {
    match stack.get_component(ComponentType::Tool) {
        Some(ComponentValue::Tool(tool)) => {
            let name = blocks.name(state.block_id);
            for rule in &tool.rules {
                if let Some(correct) = rule.correct_for_drops {
                    if rule.blocks.iter().any(|b| b == name) {
                        return correct;
                    }
                }
            }
            false
        }
        _ => false,
    }
}

/// MC `Item.mineBlock`: hurt `damage_per_block` when the block's destroy
/// speed is non-zero. Returns true if durability was consumed.
fn tool_mine_block(stack: &mut ItemStack, state: BlockState) -> bool {
    let per_block = match stack.get_component(ComponentType::Tool) {
        Some(ComponentValue::Tool(tool)) => tool.damage_per_block,
        _ => return false,
    };
    // TODO(parity): MC checks `blockstate.getDestroySpeed(level, pos) != 0.0`;
    // core BlockState has no hardness, so treat any non-air block as breakable.
    if state.is_air() || per_block <= 0 {
        return false;
    }
    stack.hurt(per_block, stack.max_damage());
    true
}

// ---------------------------------------------------------------------------
// BowItem
// ---------------------------------------------------------------------------

/// MC `BowItem` (+ `ProjectileWeaponItem`).
pub struct BowBehavior;

impl ItemBehavior for BowBehavior {
    /// MC `BowItem.use`: starts drawing if ammo is available
    /// (creative has infinite materials).
    fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        // TODO(app): MC does `!player.getProjectile(stack).isEmpty()` (findAmmo
        // semantics: offhand arrow, then mainhand, then inventory) and fails
        // without ammo in survival. Core has no inventory access; the app
        // layer must gate this use on ammo availability and consume 1 arrow
        // (unless creative or Infinity) on release.
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        72000 // MC BowItem.getUseDuration
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Bow
    }

    /// Framework convention so the app dispatches `release_using` on release
    /// (MC 1.21.11 BowItem relies on the base default; LivingEntity always
    /// calls `releaseUsing`).
    fn use_on_release(&self, _stack: &ItemStack) -> bool {
        true
    }

    /// MC `BowItem.releaseUsing`.
    fn release_using(&self, ctx: &mut UseCtx, stack: &mut ItemStack, remaining_ticks: i32) -> bool {
        let held = self.use_duration(stack) - remaining_ticks;
        let power = get_power_for_time(held);
        if (power as f64) < 0.1 {
            return false; // too weak to fire
        }

        let crit = power == 1.0; // MC: `f == 1.0F` → setCritArrow(true)
        // MC shoots with `f * 3.0F` velocity, inaccuracy 1.0.
        let velocity = shoot_from_rotation(
            ctx,
            ctx.player.pitch,
            ctx.player.yaw,
            0.0,
            power * 3.0,
            1.0,
        );
        let pos = [
            ctx.player.position[0],
            ctx.player.position[1] + PLAYER_EYE_HEIGHT - PROJECTILE_EYE_OFFSET,
            ctx.player.position[2],
        ];
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: "minecraft:arrow".to_string(),
            pos,
            velocity,
            data: if crit { DATA_FLAG_CRIT } else { 0 },
        });
        ctx.events.push(ItemEvent::PlaySound {
            id: "minecraft:entity.arrow.shoot".to_string(),
            pos: ctx.player.position,
        });
        // TODO(app): consume 1 arrow from the inventory unless the player has
        // infinite materials (creative) or the Infinity enchantment applies.
        // MC ProjectileWeaponItem.shoot → hurtAndBreak(getDurabilityUse=1).
        stack.hurt(1, stack.max_damage());
        true
    }
}

// ---------------------------------------------------------------------------
// CrossbowItem
// ---------------------------------------------------------------------------

/// MC `CrossbowItem.getChargeDuration`: 1.25s = 25 ticks.
/// TODO(enchant): Quick Charge reduces by 5 ticks per level (min 0).
const CROSSBOW_CHARGE_DURATION: i32 = 25;
/// MC `CrossbowItem.ARROW_POWER`.
const CROSSBOW_ARROW_POWER: f32 = 3.15;
/// MC `CrossbowItem.FIREWORK_POWER`.
const CROSSBOW_FIREWORK_POWER: f32 = 1.6;

fn crossbow_is_charged(stack: &ItemStack) -> bool {
    match stack.get_component(ComponentType::ChargedProjectiles) {
        Some(ComponentValue::ChargedProjectiles(cp)) => !cp.projectiles.is_empty(),
        _ => false,
    }
}

/// MC `CrossbowItem.getShootingPower`: fireworks 1.6, arrows 3.15.
fn crossbow_shooting_power(cp: &ChargedProjectilesComponent) -> f32 {
    if cp
        .projectiles
        .iter()
        .any(|s| s.item.0 == "minecraft:firework_rocket")
    {
        CROSSBOW_FIREWORK_POWER
    } else {
        CROSSBOW_ARROW_POWER
    }
}

/// MC `CrossbowItem` (+ `ProjectileWeaponItem`).
pub struct CrossbowBehavior;

impl ItemBehavior for CrossbowBehavior {
    /// MC `CrossbowItem.use`: fire when charged, otherwise start charging.
    fn use_item(&self, ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        if crossbow_is_charged(stack) {
            self.perform_shooting(ctx, stack);
            return InteractionResult::Consume;
        }
        // TODO(app): MC fails here when `player.getProjectile(stack)` is
        // empty (no arrow/firework in inventory, non-creative). Core has no
        // inventory access; the app layer must gate and consume the ammo.
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        72000 // MC CrossbowItem.getUseDuration
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Crossbow
    }

    fn use_on_release(&self, _stack: &ItemStack) -> bool {
        true // MC CrossbowItem.useOnRelease
    }

    /// MC `CrossbowItem.onUseTick`: charging sounds at 20%/50% progress,
    /// load projectiles at 100%.
    fn on_use_tick(&self, ctx: &mut UseCtx, stack: &mut ItemStack, remaining_ticks: i32) {
        let elapsed = self.use_duration(stack) - remaining_ticks;
        let charge = CROSSBOW_CHARGE_DURATION;
        let f = elapsed as f32 / charge as f32;
        // First tick reaching each threshold (MC plays each sound once via
        // instance flags; elapsed-equality is the stateless equivalent).
        let start_tick = (0.2 * charge as f32).ceil() as i32;
        let mid_tick = (0.5 * charge as f32).ceil() as i32;
        if elapsed == start_tick {
            ctx.events.push(ItemEvent::PlaySound {
                id: "minecraft:item.crossbow.loading_start".to_string(),
                pos: ctx.player.position,
            });
        } else if elapsed == mid_tick {
            ctx.events.push(ItemEvent::PlaySound {
                id: "minecraft:item.crossbow.loading_middle".to_string(),
                pos: ctx.player.position,
            });
        }
        if f >= 1.0 && !crossbow_is_charged(stack) {
            // MC tryLoadProjectiles: draw ammo from the inventory and store
            // it in CHARGED_PROJECTILES. TODO(app): ammo selection (arrow
            // vs firework rocket, Multishot) and inventory consumption
            // happen at the app layer; core assumes one plain arrow.
            stack.set_component(
                ComponentType::ChargedProjectiles,
                ComponentValue::ChargedProjectiles(ChargedProjectilesComponent {
                    projectiles: vec![ItemStack::new(ItemId::new("minecraft:arrow"), 1)],
                }),
            );
            ctx.events.push(ItemEvent::PlaySound {
                id: "minecraft:item.crossbow.loading_end".to_string(),
                pos: ctx.player.position,
            });
        }
    }

    /// MC `CrossbowItem.releaseUsing`: releasing only "succeeds" once fully
    /// charged (the charge completed in `on_use_tick`); early release aborts.
    fn release_using(&self, _ctx: &mut UseCtx, stack: &mut ItemStack, remaining_ticks: i32) -> bool {
        let elapsed = self.use_duration(stack) - remaining_ticks;
        let mut f = elapsed as f32 / CROSSBOW_CHARGE_DURATION as f32;
        if f > 1.0 {
            f = 1.0;
        }
        f >= 1.0 && crossbow_is_charged(stack)
    }

    // MC durability use: 3 for firework rockets, 1 for arrows
    // (`getDurabilityUse`) — handled inside `perform_shooting`.
}

impl CrossbowBehavior {
    /// MC `CrossbowItem.performShooting` + `shoot` + `shootProjectile`.
    fn perform_shooting(&self, ctx: &mut UseCtx, stack: &mut ItemStack) {
        let charged = match stack
            .components
            .remove(ComponentType::ChargedProjectiles)
        {
            Some(ComponentValue::ChargedProjectiles(cp)) => cp,
            _ => return,
        };
        if charged.projectiles.is_empty() {
            return;
        }
        // MC getShootingPower: one power for the whole volley (firework 1.6
        // if any rocket is loaded, else arrow 3.15).
        let power = crossbow_shooting_power(&charged);
        for proj in &charged.projectiles {
            let (kind, eye_offset) = if proj.item.0 == "minecraft:firework_rocket" {
                // TODO(parity): firework rockets fly as FireworkRocketEntity
                // with their own flight duration; modeled as a plain spawn.
                ("minecraft:firework_rocket", 0.15)
            } else {
                ("minecraft:arrow", PROJECTILE_EYE_OFFSET)
            };
            // MC shoots along the view vector with spread offset 0 for the
            // single-projectile case; inaccuracy 1.0. Player-fired crossbow
            // arrows are always critical (`flag = livingentity instanceof
            // Player` → createProjectile sets crit).
            let velocity = shoot_from_rotation(ctx, ctx.player.pitch, ctx.player.yaw, 0.0, power, 1.0);
            ctx.events.push(ItemEvent::SpawnEntity {
                kind: kind.to_string(),
                pos: [
                    ctx.player.position[0],
                    ctx.player.position[1] + PLAYER_EYE_HEIGHT - eye_offset,
                    ctx.player.position[2],
                ],
                velocity,
                data: DATA_FLAG_CRIT,
            });
            ctx.events.push(ItemEvent::PlaySound {
                id: "minecraft:item.crossbow.shoot".to_string(),
                pos: ctx.player.position,
            });
            // MC getDurabilityUse: firework 3, arrow 1.
            let durability_use = if proj.item.0 == "minecraft:firework_rocket" { 3 } else { 1 };
            stack.hurt(durability_use, stack.max_damage());
        }
        // The component was removed above (MC sets CHARGED_PROJECTILES to
        // EMPTY in performShooting).
    }
}

// ---------------------------------------------------------------------------
// TridentItem
// ---------------------------------------------------------------------------

/// MC `TridentItem.THROW_THRESHOLD_TIME`.
const TRIDENT_THROW_THRESHOLD: i32 = 10;
/// MC `TridentItem.PROJECTILE_SHOOT_POWER`.
const TRIDENT_SHOOT_POWER: f32 = 2.5;

/// MC `TridentItem`.
pub struct TridentBehavior {
    /// For the base-`Item` Tool-component hooks (`createToolProperties`:
    /// no rules, default speed 1.0, damage per block 2).
    blocks: Arc<BlockRegistry>,
}

impl ItemBehavior for TridentBehavior {
    /// MC `TridentItem.use`: fails if the next hit would break the trident.
    fn use_item(&self, _ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        let max = stack.max_damage();
        if max > 0 && stack.component_damage() >= max - 1 {
            // MC: `itemstack.nextDamageWillBreak()` → FAIL.
            return InteractionResult::Fail;
        }
        // TODO(enchant): Riptide — MC also fails here when
        // getTridentSpinAttackStrength > 0 and the player is not in
        // water/rain. Enchantments are not readable in core.
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        72000 // MC TridentItem.getUseDuration
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Spear // MC ItemUseAnimation.TRIDENT
    }

    fn use_on_release(&self, _stack: &ItemStack) -> bool {
        true // framework convention; see BowBehavior note
    }

    /// MC `TridentItem.releaseUsing`.
    fn release_using(&self, ctx: &mut UseCtx, stack: &mut ItemStack, remaining_ticks: i32) -> bool {
        let held = self.use_duration(stack) - remaining_ticks;
        if held < TRIDENT_THROW_THRESHOLD {
            return false;
        }
        // TODO(enchant): Riptide spin attack path (strength > 0 pushes the
        // player instead of throwing); needs enchantment access.
        // MC: `itemstack.hurtWithoutBreaking(1, player)` — clamp to max-1.
        let max = stack.max_damage();
        if max > 0 {
            let new_damage = (stack.component_damage() + 1).min(max - 1);
            stack.set_damage(new_damage);
        }
        // MC throws a ThrownTrident holding a copy of the item stack; in
        // survival the hand stack is consumed (`consumeAndReturn(1)`).
        let velocity = shoot_from_rotation(
            ctx,
            ctx.player.pitch,
            ctx.player.yaw,
            0.0,
            TRIDENT_SHOOT_POWER,
            1.0,
        );
        let data = if ctx.player.is_creative {
            // MC: pickup = CREATIVE_ONLY for infinite materials.
            DATA_FLAG_TRIDENT_CREATIVE_PICKUP
        } else {
            0
        };
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: "minecraft:trident".to_string(),
            pos: [
                ctx.player.position[0],
                ctx.player.position[1] + PLAYER_EYE_HEIGHT - PROJECTILE_EYE_OFFSET,
                ctx.player.position[2],
            ],
            velocity,
            data,
        });
        ctx.events.push(ItemEvent::PlaySound {
            id: "minecraft:item.trident.throw".to_string(),
            pos: ctx.player.position,
        });
        // MC: the thrown-trident entity carries the item; consume the hand
        // stack in survival. TODO(app): recreate the item when the entity is
        // picked up (pickup rules above).
        consume_one(stack, ctx.player.is_creative);
        true
    }

    fn destroy_speed(&self, stack: &ItemStack, state: BlockState) -> f32 {
        tool_destroy_speed(stack, state, &self.blocks)
    }

    fn is_correct_tool_for_drops(&self, stack: &ItemStack, state: BlockState) -> bool {
        tool_correct_for_drops(stack, state, &self.blocks)
    }

    fn mine_block(&self, stack: &mut ItemStack, state: BlockState, _pos: BlockPos, _miner: EntityRef) -> bool {
        tool_mine_block(stack, state)
    }
}

// ---------------------------------------------------------------------------
// MaceItem
// ---------------------------------------------------------------------------

/// MC `MaceItem`. The smash-attack damage/knockback is entity-combat logic
/// (`canSmashAttack` needs `fallDistance`/elytra state, which core cannot
/// see); it is replicated here as hooks + TODOs.
pub struct MaceBehavior {
    blocks: Arc<BlockRegistry>,
}

impl ItemBehavior for MaceBehavior {
    /// MC `MaceItem.hurtEnemy`: smash attack when the attacker's
    /// `fallDistance > 1.5` and not elytra-flying — resets the target's
    /// y-motion to 0.01, plays smash sounds, knocks back nearby entities
    /// (radius 3.5, power 0.7, doubled for fallDistance > 5).
    fn hurt_enemy(&self, _stack: &mut ItemStack, _attacker: EntityRef, _target: EntityRef) {
        // TODO(parity): needs attacker fallDistance/onGround/elytra state.
        // Constants (MC MaceItem): SMASH_ATTACK_FALL_THRESHOLD = 1.5,
        // SMASH_ATTACK_HEAVY_THRESHOLD = 5.0, SMASH_ATTACK_KNOCKBACK_RADIUS
        // = 3.5, SMASH_ATTACK_KNOCKBACK_POWER = 0.7. Fall-based bonus damage
        // (getAttackDamageBonus): 4×fall ≤ 3 blocks, 12 + 2×(fall−3) ≤ 8,
        // 22 + (fall−8) beyond. The app combat layer owns this; the
        // KineticWeapon component on the stack carries the tuning.
    }

    /// MC `Item.getDestroySpeed` → `Tool` component (`createToolProperties`:
    /// no rules, default 1.0).
    fn destroy_speed(&self, stack: &ItemStack, state: BlockState) -> f32 {
        tool_destroy_speed(stack, state, &self.blocks)
    }

    /// MC `Item.isCorrectToolForDrops` → mace Tool has no rules → false.
    fn is_correct_tool_for_drops(&self, stack: &ItemStack, state: BlockState) -> bool {
        tool_correct_for_drops(stack, state, &self.blocks)
    }

    /// MC `Item.mineBlock` → damage_per_block 2 (mace Tool component).
    fn mine_block(&self, stack: &mut ItemStack, state: BlockState, _pos: BlockPos, _miner: EntityRef) -> bool {
        tool_mine_block(stack, state)
    }
}

// ---------------------------------------------------------------------------
// ShieldItem
// ---------------------------------------------------------------------------

/// MC `ShieldItem` — in 1.21.11 the class has no use hook of its own: the
/// base `Item.use` starts blocking when the stack has the `BLOCKS_ATTACKS`
/// component (duration 72000, animation BLOCK). Blocking state is modeled
/// purely via these return values; actual damage blocking happens in the
/// combat code reading `BlocksAttacksComponent` (block delay 0.25s, disables
/// cooldown, item damage per blocked attack).
pub struct ShieldBehavior;

impl ItemBehavior for ShieldBehavior {
    /// MC base `Item.use` for `BLOCKS_ATTACKS` stacks: start using.
    fn use_item(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        // TODO(app): MC applies a use cooldown after a shield is disabled by
        // an axe hit (BlocksAttacks.damage_disable_duration / cooldown scale).
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        72000 // MC base Item.getUseDuration for BLOCKS_ATTACKS
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Block // MC base Item.getUseAnimation for BLOCKS_ATTACKS
    }

    /// Framework convention: releasing the button ends the block.
    fn use_on_release(&self, _stack: &ItemStack) -> bool {
        true
    }

    // No finish_using_item effect — blocking is a sustained state.
}

// ---------------------------------------------------------------------------
// Swords (no SwordItem class in 1.21.11 — plain Item + components)
// ---------------------------------------------------------------------------

/// MC 1.21.11 swords are plain `Item`s with `Weapon(1)` and a `Tool`
/// component (`ToolMaterial.applySwordProperties`: cobweb 15.0 rule,
/// SWORD_INSTANTLY_MINES / SWORD_EFFICIENT speed overrides, default 1.0,
/// damage_per_block 2, no creative-block-destroy). Attack damage and speed
/// come from the attribute/Weapon components — no item hooks.
pub struct SwordBehavior {
    blocks: Arc<BlockRegistry>,
}

impl ItemBehavior for SwordBehavior {
    /// MC `Item.hurtEnemy` default is a no-op; the 1-durability-per-attack
    /// loss is component-driven (`ItemStack.postHurtEnemy` reads
    /// `Weapon.item_damage_per_attack`) and applied by the combat layer —
    /// swords do NOT have a hurtEnemy durability hook in 1.21.11.
    fn hurt_enemy(&self, _stack: &mut ItemStack, _attacker: EntityRef, _target: EntityRef) {}

    fn destroy_speed(&self, stack: &ItemStack, state: BlockState) -> f32 {
        tool_destroy_speed(stack, state, &self.blocks)
    }

    fn is_correct_tool_for_drops(&self, stack: &ItemStack, state: BlockState) -> bool {
        tool_correct_for_drops(stack, state, &self.blocks)
    }

    /// MC `Item.mineBlock`: swords lose `damage_per_block` = 2 durability
    /// per non-instant block (hardness check approximated, see helper).
    fn mine_block(&self, stack: &mut ItemStack, state: BlockState, _pos: BlockPos, _miner: EntityRef) -> bool {
        tool_mine_block(stack, state)
    }
}

// ---------------------------------------------------------------------------
// BoatItem
// ---------------------------------------------------------------------------

/// MC boat `Type` ordinals (Boat.java): oak, spruce, birch, jungle, acacia,
/// dark_oak, mangrove, cherry, pale_oak, bamboo.
fn boat_variant(item: &ItemId) -> i32 {
    match item.path() {
        "oak_boat" | "oak_chest_boat" => 0,
        "spruce_boat" | "spruce_chest_boat" => 1,
        "birch_boat" | "birch_chest_boat" => 2,
        "jungle_boat" | "jungle_chest_boat" => 3,
        "acacia_boat" | "acacia_chest_boat" => 4,
        "dark_oak_boat" | "dark_oak_chest_boat" => 5,
        "mangrove_boat" | "mangrove_chest_boat" => 6,
        "cherry_boat" | "cherry_chest_boat" => 7,
        "pale_oak_boat" | "pale_oak_chest_boat" => 8,
        "bamboo_raft" | "bamboo_chest_raft" => 9,
        _ => 0,
    }
}

/// Set for chest-boat variants (bit 4 of the data payload).
const DATA_FLAG_CHEST_BOAT: i32 = 0x10;

/// MC `BoatItem.use` — raycasts for a block/water hit and places the boat at
/// the hit location. Core only has the clicked block/face, so the spawn
/// position is approximated as the face-adjacent block center.
pub struct BoatBehavior;

impl ItemBehavior for BoatBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        // TODO(parity): MC raycasts (`getPlayerPOVHitResult` with
        // ClipContext.Fluid.ANY), checks entity collision along the view
        // vector and `noCollision` for the boat AABB. Core approximates with
        // the clicked block + face.
        let target = face_target(ctx);
        let mut data = boat_variant(&stack.item);
        if stack.item.path().contains("chest") {
            data |= DATA_FLAG_CHEST_BOAT;
        }
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: "minecraft:boat".to_string(),
            pos: block_center(target, 0.0),
            velocity: [0.0; 3],
            data,
        });
        ctx.events.push(ItemEvent::PlaySound {
            id: "minecraft:entity.item.boat.paddle".to_string(), // no dedicated place sound; MC uses ENTITY_PLACE game event
            pos: block_center(target, 0.0),
        });
        consume_one(stack, ctx.player.is_creative);
        InteractionResult::Success
    }
}

// ---------------------------------------------------------------------------
// MinecartItem
// ---------------------------------------------------------------------------

/// MC `AbstractMinecart.Type` ids: ride 0, chest 1, furnace 2, tnt 3,
/// spawner 4, hopper 5, command block 6.
fn minecart_variant(item: &ItemId) -> i32 {
    match item.path() {
        "minecart" => 0,
        "chest_minecart" => 1,
        "furnace_minecart" => 2,
        "tnt_minecart" => 3,
        "hopper_minecart" => 5,
        "command_block_minecart" => 6,
        _ => 0,
    }
}

/// MC `MinecartItem.useOn` — requires a rail block; core has no rail blocks
/// yet, so the entity is emitted regardless (TODO).
pub struct MinecartBehavior;

impl ItemBehavior for MinecartBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        // TODO(parity): MC fails unless the clicked block is in
        // `BlockTags.RAILS`, reads the rail shape for a +0.5 slope lift and
        // rejects occupied positions under experimental movement. Rails are
        // not modeled in the core block registry yet, so emit anyway.
        let pos = [
            ctx.clicked_pos[0] as f64 + 0.5,
            ctx.clicked_pos[1] as f64 + 0.0625, // MC rail-surface offset
            ctx.clicked_pos[2] as f64 + 0.5,
        ];
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: "minecraft:minecart".to_string(),
            pos,
            velocity: [0.0; 3],
            data: minecart_variant(&stack.item),
        });
        consume_one(stack, ctx.player.is_creative);
        InteractionResult::Success
    }
}

// ---------------------------------------------------------------------------
// ArmorStandItem
// ---------------------------------------------------------------------------

/// MC `ArmorStandItem.useOn`.
pub struct ArmorStandBehavior;

impl ItemBehavior for ArmorStandBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        if ctx.clicked_face == Direction::Down {
            return InteractionResult::Fail; // MC: face == DOWN → FAIL
        }
        // TODO(parity): MC checks AABB collision + other entities at the
        // placement position before spawning.
        let target = face_target(ctx);
        // MC snaps the stand rotation to 45° steps:
        // floor((wrapDegrees(rotation - 180) + 22.5) / 45) * 45.
        let rot = wrap_degrees(ctx.player.yaw as f64 - 180.0) + 22.5;
        let snapped = ((rot / 45.0).floor() * 45.0).rem_euclid(360.0) as i32;
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: "minecraft:armor_stand".to_string(),
            pos: block_center(target, 0.0), // MC Vec3.atBottomCenterOf
            velocity: [0.0; 3],
            data: snapped,
        });
        ctx.events.push(ItemEvent::PlaySound {
            id: "minecraft:entity.armor_stand.place".to_string(),
            pos: block_center(target, 0.0),
        });
        consume_one(stack, ctx.player.is_creative);
        InteractionResult::Success
    }
}

// ---------------------------------------------------------------------------
// HangingEntityItem (item frame, glow item frame, painting)
// ---------------------------------------------------------------------------

/// MC `HangingEntityItem` / `ItemFrameItem.useOn`.
pub struct HangingEntityBehavior {
    /// Entity kind to spawn ("minecraft:item_frame", ...).
    pub kind: &'static str,
    /// Placement sound (MC `HangingEntity.playPlacementSound`).
    pub sound: &'static str,
    /// MC base `mayPlace` rejects vertical faces; `ItemFrameItem.mayPlace`
    /// allows them (frames can go on floor/ceiling).
    pub horizontal_only: bool,
}

impl ItemBehavior for HangingEntityBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        if self.horizontal_only && !ctx.clicked_face.is_horizontal() {
            return InteractionResult::Fail; // paintings hang on walls only
        }
        // TODO(parity): MC builds the entity then checks
        // `HangingEntity.survives()` (solid backing block + free space);
        // core has no entity collision, so placement always succeeds.
        let target = face_target(ctx);
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: self.kind.to_string(),
            pos: block_center(target, 0.0),
            velocity: [0.0; 3],
            // Facing = clicked face ordinal; the app resolves the hanging
            // direction from it.
            data: ctx.clicked_face as i32,
        });
        ctx.events.push(ItemEvent::PlaySound {
            id: self.sound.to_string(),
            pos: block_center(target, 0.0),
        });
        consume_one(stack, ctx.player.is_creative);
        InteractionResult::Success
    }
}

// ---------------------------------------------------------------------------
// EndCrystalItem
// ---------------------------------------------------------------------------

/// MC `EndCrystalItem.useOn` — requires obsidian/bedrock below and empty
/// space above.
pub struct EndCrystalBehavior {
    blocks: Arc<BlockRegistry>,
}

impl ItemBehavior for EndCrystalBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        let base = ctx.world.get_block(ctx.clicked_pos);
        let name = self.blocks.name(base.block_id);
        // Core BlockRegistry names are un-prefixed ("obsidian").
        if name != "obsidian" && name != "bedrock" {
            return InteractionResult::Fail;
        }
        let above = [
            ctx.clicked_pos[0],
            ctx.clicked_pos[1] + 1,
            ctx.clicked_pos[2],
        ];
        if !ctx.world.is_air(above) {
            return InteractionResult::Fail;
        }
        // TODO(parity): MC also checks the 1×2×1 AABB above for entities.
        // Damage/explosion of existing crystals and dragon-fight respawn are
        // entity-level (EndCrystal.hitBy / EndDragonFight) — not item logic.
        let pos = [
            above[0] as f64 + 0.5,
            above[1] as f64, // MC: y at the block above's bottom face
            above[2] as f64 + 0.5,
        ];
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: "minecraft:end_crystal".to_string(),
            pos,
            velocity: [0.0; 3],
            data: 0,
        });
        consume_one(stack, ctx.player.is_creative);
        InteractionResult::Success
    }
}

// ---------------------------------------------------------------------------
// ElytraItem
// ---------------------------------------------------------------------------

/// MC elytra is a plain `Item` with the `GLIDER` + `EQUIPPABLE` components;
/// it has no use hooks. Flight is handled by the app/entity layer reading
/// `ItemStack::is_glider`.
pub struct ElytraBehavior;

impl ItemBehavior for ElytraBehavior {
    // TODO(app): elytra durability drains 1/tick while flying (app layer).
}

// ---------------------------------------------------------------------------
// FishingRodItem
// ---------------------------------------------------------------------------

/// MC `FishingRodItem.use` — toggles the bobber. Core cannot see the
/// player's existing bobber, so it emits a cast request; the app layer
/// converts it to a retract (durability cost 1, or 2 if something is
/// hooked — `FishingHook.retrieve`) when a bobber exists. The app layer
/// also plays the throw sound only when a real cast occurs.
pub struct FishingRodBehavior;

impl ItemBehavior for FishingRodBehavior {
    fn use_item(&self, ctx: &mut UseCtx, stack: &mut ItemStack) -> InteractionResult {
        // MC FishingHook constructor: position slightly behind the eye line,
        // velocity from the clamped view slope with random speed jitter.
        let pitch = ctx.player.pitch;
        let yaw = ctx.player.yaw;
        let f2 = (-yaw * DEG_TO_RAD - std::f32::consts::PI).cos();
        let f3 = (-yaw * DEG_TO_RAD - std::f32::consts::PI).sin();
        let f4 = -(-pitch * DEG_TO_RAD).cos();
        let f5 = (-pitch * DEG_TO_RAD).sin();
        let pos = [
            ctx.player.position[0] - f3 as f64 * 0.3,
            ctx.player.position[1] + PLAYER_EYE_HEIGHT,
            ctx.player.position[2] - f2 as f64 * 0.3,
        ];
        let vx = -f3 as f64;
        let vy = (-(f5 / f4)).clamp(-5.0, 5.0) as f64;
        let vz = -f2 as f64;
        let len = (vx * vx + vy * vy + vz * vz).sqrt();
        // MC multiplies each axis by `0.6/len + random.triangle(0.5, 0.0103365)`.
        let dev = 0.0103365;
        let velocity = [
            vx * (0.6 / len + 0.5 + triangle(ctx, dev)),
            vy * (0.6 / len + 0.5 + triangle(ctx, dev)),
            vz * (0.6 / len + 0.5 + triangle(ctx, dev)),
        ];
        ctx.events.push(ItemEvent::SpawnEntity {
            kind: "minecraft:fishing_bobber".to_string(),
            pos,
            velocity,
            data: DATA_FLAG_BOBBER_CAST,
        });
        // MC casts cost no durability.
        let _ = stack;
        InteractionResult::Success
    }
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register all combat & placeable-entity item behaviors.
pub fn register(reg: &mut ItemBehaviorRegistry) {
    let blocks = Arc::new(BlockRegistry::new());

    reg.register("minecraft:bow", Box::new(BowBehavior));
    reg.register("minecraft:crossbow", Box::new(CrossbowBehavior));
    reg.register(
        "minecraft:trident",
        Box::new(TridentBehavior { blocks: blocks.clone() }),
    );
    reg.register(
        "minecraft:mace",
        Box::new(MaceBehavior { blocks: blocks.clone() }),
    );
    reg.register("minecraft:shield", Box::new(ShieldBehavior));

    // Swords — MC 1.21.11 has no SwordItem class; these are plain items with
    // Weapon/Tool components, so one shared behavior covers all tiers.
    for id in [
        "minecraft:wooden_sword",
        "minecraft:stone_sword",
        "minecraft:copper_sword",
        "minecraft:iron_sword",
        "minecraft:golden_sword",
        "minecraft:diamond_sword",
        "minecraft:netherite_sword",
    ] {
        reg.register(id, Box::new(SwordBehavior { blocks: blocks.clone() }));
    }

    // Boat item ids (BoatItem): each spawns "minecraft:boat" with the wood
    // variant in the data payload.
    for id in [
        "minecraft:oak_boat",
        "minecraft:oak_chest_boat",
        "minecraft:spruce_boat",
        "minecraft:spruce_chest_boat",
        "minecraft:birch_boat",
        "minecraft:birch_chest_boat",
        "minecraft:jungle_boat",
        "minecraft:jungle_chest_boat",
        "minecraft:acacia_boat",
        "minecraft:acacia_chest_boat",
        "minecraft:dark_oak_boat",
        "minecraft:dark_oak_chest_boat",
        "minecraft:mangrove_boat",
        "minecraft:mangrove_chest_boat",
        "minecraft:cherry_boat",
        "minecraft:cherry_chest_boat",
        "minecraft:bamboo_raft",
        "minecraft:bamboo_chest_raft",
    ] {
        reg.register(id, Box::new(BoatBehavior));
    }

    // Minecarts (MinecartItem per cart type).
    for id in [
        "minecraft:minecart",
        "minecraft:chest_minecart",
        "minecraft:furnace_minecart",
        "minecraft:tnt_minecart",
        "minecraft:hopper_minecart",
        "minecraft:command_block_minecart",
    ] {
        reg.register(id, Box::new(MinecartBehavior));
    }

    reg.register("minecraft:armor_stand", Box::new(ArmorStandBehavior));

    reg.register(
        "minecraft:item_frame",
        Box::new(HangingEntityBehavior {
            kind: "minecraft:item_frame",
            sound: "minecraft:entity.item_frame.place",
            horizontal_only: false, // ItemFrameItem.mayPlace allows floors/ceilings
        }),
    );
    reg.register(
        "minecraft:glow_item_frame",
        Box::new(HangingEntityBehavior {
            kind: "minecraft:glow_item_frame",
            sound: "minecraft:entity.glow_item_frame.place",
            horizontal_only: false,
        }),
    );
    reg.register(
        "minecraft:painting",
        Box::new(HangingEntityBehavior {
            kind: "minecraft:painting",
            sound: "minecraft:entity.painting.place",
            horizontal_only: true, // base HangingEntityItem.mayPlace
        }),
    );

    reg.register(
        "minecraft:end_crystal",
        Box::new(EndCrystalBehavior { blocks: blocks.clone() }),
    );

    reg.register("minecraft:elytra", Box::new(ElytraBehavior));
    reg.register("minecraft:fishing_rod", Box::new(FishingRodBehavior));
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behavior::BlockWorld;
    use crate::item_behavior::InteractionHand;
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

    fn player(creative: bool) -> crate::item_behavior::PlayerCtx {
        crate::item_behavior::PlayerCtx {
            position: [0.0, 64.0, 0.0],
            yaw: 0.0,
            pitch: 0.0,
            is_sneaking: false,
            is_creative: creative,
            food_level: 20,
            peaceful: false,
        }
    }

    fn stack_with_durability(id: &str, max_damage: i32) -> ItemStack {
        let mut s = ItemStack::new(ItemId::new(id), 1);
        s.set_component(ComponentType::MaxDamage, ComponentValue::Int(max_damage));
        s.set_component(
            ComponentType::Durability,
            ComponentValue::Durability(crate::component::DurabilityComponent {
                max_durability: max_damage,
                damage: 0,
            }),
        );
        s
    }

    fn find_spawn<'a>(events: &'a [ItemEvent], kind: &str) -> Option<&'a ItemEvent> {
        events.iter().find(|e| {
            matches!(e, ItemEvent::SpawnEntity { kind: k, .. } if k == kind)
        })
    }

    #[test]
    fn bow_power_curve_matches_mc() {
        // MC getPowerForTime: f = t/20; (f² + 2f)/3 clamped to 1.
        assert_eq!(get_power_for_time(0), 0.0);
        assert!((get_power_for_time(5) - 0.1875).abs() < 1e-6);
        assert!((get_power_for_time(10) - (0.25 + 1.0) / 3.0).abs() < 1e-6);
        assert!((get_power_for_time(15) - 0.6875).abs() < 1e-6);
        assert_eq!(get_power_for_time(20), 1.0);
        // Clamps beyond full draw.
        assert_eq!(get_power_for_time(25), 1.0);
        assert_eq!(get_power_for_time(72000), 1.0);
    }

    #[test]
    fn bow_full_charge_fires_critical_arrow() {
        let bow = BowBehavior;
        let mut world = TestWorld::default();
        let mut scheduler = crate::tick::TickScheduler::new();
        let mut rand = 7u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(false),
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        };
        let mut stack = stack_with_durability("minecraft:bow", 384);
        assert_eq!(bow.use_duration(&stack), 72000);
        assert_eq!(bow.use_animation(&stack), UseAnimation::Bow);

        // Held exactly 20 ticks → power 1.0 → critical.
        let fired = bow.release_using(&mut ctx, &mut stack, 72000 - 20);
        assert!(fired);
        let spawn = find_spawn(&ctx.events, "minecraft:arrow").expect("arrow spawned");
        if let ItemEvent::SpawnEntity { velocity, data, pos, .. } = spawn {
            assert_eq!(data & DATA_FLAG_CRIT, DATA_FLAG_CRIT);
            // Speed 3.0*power with small inaccuracy noise.
            let len = (velocity[0] * velocity[0] + velocity[1] * velocity[1]
                + velocity[2] * velocity[2])
                .sqrt();
            assert!((len - 3.0).abs() < 0.1, "speed {}", len);
            // yaw=pitch=0 → -sin(0), -sin(0), cos(0) → +Z.
            assert!(velocity[2] > 2.8);
            assert!(velocity[0].abs() < 0.2);
            // Eye height minus arrow offset.
            assert!((pos[1] - (64.0 + 1.52)).abs() < 1e-9);
        }
        // Durability hurt 1 and shoot sound played.
        assert_eq!(stack.component_damage(), 1);
        assert!(ctx
            .events
            .iter()
            .any(|e| matches!(e, ItemEvent::PlaySound { id, .. } if id == "minecraft:entity.arrow.shoot")));
    }

    #[test]
    fn bow_weak_release_fires_nothing() {
        let bow = BowBehavior;
        let mut world = TestWorld::default();
        let mut scheduler = crate::tick::TickScheduler::new();
        let mut rand = 3u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(false),
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        };
        let mut stack = stack_with_durability("minecraft:bow", 384);
        // Held 1 tick → power 0.034 < 0.1 → too weak.
        assert!(!bow.release_using(&mut ctx, &mut stack, 72000 - 1));
        assert!(ctx.events.is_empty());
        assert_eq!(stack.component_damage(), 0);
        // Held 2 ticks → power 0.07 < 0.1 → still too weak.
        assert!(!bow.release_using(&mut ctx, &mut stack, 72000 - 2));
        assert!(ctx.events.is_empty());
        // Held 3 ticks → power 0.1075 ≥ 0.1 → fires, not critical.
        assert!(bow.release_using(&mut ctx, &mut stack, 72000 - 3));
        let spawn = find_spawn(&ctx.events, "minecraft:arrow").expect("arrow spawned");
        if let ItemEvent::SpawnEntity { data, velocity, .. } = spawn {
            assert_eq!(data & DATA_FLAG_CRIT, 0);
            let len = (velocity[0] * velocity[0] + velocity[1] * velocity[1]
                + velocity[2] * velocity[2])
                .sqrt();
            let expected = get_power_for_time(3) * 3.0;
            assert!((len - expected as f64).abs() < 0.1);
        }
    }

    #[test]
    fn crossbow_charge_then_fire() {
        let crossbow = CrossbowBehavior;
        let mut world = TestWorld::default();
        let mut scheduler = crate::tick::TickScheduler::new();
        let mut rand = 11u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(false),
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        };
        let mut stack = stack_with_durability("minecraft:crossbow", 465);

        // Charging: use starts the draw.
        assert_eq!(crossbow.use_item(&mut ctx, &mut stack), InteractionResult::Consume);
        assert_eq!(crossbow.use_animation(&stack), UseAnimation::Crossbow);
        assert!(!crossbow_is_charged(&stack));

        // Charging sounds at 20% and 50% of the 25-tick charge.
        crossbow.on_use_tick(&mut ctx, &mut stack, 72000 - 5);
        assert!(ctx
            .events
            .iter()
            .any(|e| matches!(e, ItemEvent::PlaySound { id, .. } if id == "minecraft:item.crossbow.loading_start")));
        crossbow.on_use_tick(&mut ctx, &mut stack, 72000 - 13);
        assert!(ctx
            .events
            .iter()
            .any(|e| matches!(e, ItemEvent::PlaySound { id, .. } if id == "minecraft:item.crossbow.loading_middle")));

        // Not charged before the charge duration completes.
        crossbow.on_use_tick(&mut ctx, &mut stack, 72000 - 24);
        assert!(!crossbow_is_charged(&stack));

        // Charge completes at 25 ticks: ChargedProjectiles set with one arrow.
        crossbow.on_use_tick(&mut ctx, &mut stack, 72000 - 25);
        assert!(crossbow_is_charged(&stack));
        match stack.get_component(ComponentType::ChargedProjectiles) {
            Some(ComponentValue::ChargedProjectiles(cp)) => {
                assert_eq!(cp.projectiles.len(), 1);
                assert_eq!(cp.projectiles[0].item.0, "minecraft:arrow");
            }
            _ => panic!("charged projectiles missing"),
        }
        assert!(ctx
            .events
            .iter()
            .any(|e| matches!(e, ItemEvent::PlaySound { id, .. } if id == "minecraft:item.crossbow.loading_end")));

        // releaseUsing succeeds only when fully charged.
        assert!(crossbow.release_using(&mut ctx, &mut stack, 72000 - 25));
        assert!(!crossbow.release_using(&mut ctx, &mut stack, 72000 - 10));

        // Firing: spawns a critical arrow at 3.15 power, clears the charge,
        // and costs 1 durability.
        ctx.events.clear();
        assert_eq!(crossbow.use_item(&mut ctx, &mut stack), InteractionResult::Consume);
        assert!(!crossbow_is_charged(&stack));
        let spawn = find_spawn(&ctx.events, "minecraft:arrow").expect("arrow fired");
        if let ItemEvent::SpawnEntity { velocity, data, .. } = spawn {
            assert_eq!(data & DATA_FLAG_CRIT, DATA_FLAG_CRIT);
            let len = (velocity[0] * velocity[0] + velocity[1] * velocity[1]
                + velocity[2] * velocity[2])
                .sqrt();
            assert!((len - 3.15).abs() < 0.1, "speed {}", len);
        }
        assert_eq!(stack.component_damage(), 1);
    }

    #[test]
    fn boat_places_entity_and_consumption_mode() {
        let boat = BoatBehavior;
        for creative in [false, true] {
            let mut world = TestWorld::default();
            let mut scheduler = crate::tick::TickScheduler::new();
            let mut rand = 0u32;
            let mut ctx = UseOnCtx {
                world: &mut world,
                scheduler: &mut scheduler,
                current_tick: 0,
                rand_value: &mut rand,
                player: player(creative),
                hand: InteractionHand::MainHand,
                clicked_pos: [1, 64, 2],
                clicked_face: Direction::Up,
                inside_block: false,
                events: Vec::new(),
            };
            let mut stack = ItemStack::new(ItemId::new("minecraft:oak_boat"), 1);
            assert_eq!(boat.use_on(&mut ctx, &mut stack), InteractionResult::Success);
            let spawn = find_spawn(&ctx.events, "minecraft:boat").expect("boat spawned");
            if let ItemEvent::SpawnEntity { pos, data, .. } = spawn {
                // Face-adjacent block center: clicked (1,64,2) + Up.
                assert_eq!(*pos, [1.5, 65.0, 2.5]);
                assert_eq!(*data, 0); // oak variant, not a chest boat
            }
            if creative {
                assert_eq!(stack.count, 1);
            } else {
                assert!(stack.is_empty());
            }
        }
    }

    #[test]
    fn trident_requires_min_hold_and_consumes_in_survival() {
        let trident = TridentBehavior {
            blocks: Arc::new(BlockRegistry::new()),
        };
        let mut world = TestWorld::default();
        let mut scheduler = crate::tick::TickScheduler::new();
        let mut rand = 5u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(false),
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        };
        let mut stack = stack_with_durability("minecraft:trident", 250);
        // Under 10 ticks: no throw.
        assert!(!trident.release_using(&mut ctx, &mut stack, 72000 - 9));
        assert!(ctx.events.is_empty());
        // At 10 ticks: throws, hurts 1 (clamped, never breaks), consumes.
        assert!(trident.release_using(&mut ctx, &mut stack, 72000 - 10));
        let spawn = find_spawn(&ctx.events, "minecraft:trident").expect("trident thrown");
        if let ItemEvent::SpawnEntity { velocity, data, .. } = spawn {
            let len = (velocity[0] * velocity[0] + velocity[1] * velocity[1]
                + velocity[2] * velocity[2])
                .sqrt();
            assert!((len - 2.5).abs() < 0.1);
            assert_eq!(*data, 0); // survival pickup allowed
        }
        assert!(stack.is_empty());
    }

    #[test]
    fn end_crystal_requires_obsidian_or_bedrock() {
        let crystal = EndCrystalBehavior {
            blocks: Arc::new(BlockRegistry::new()),
        };
        let blocks = BlockRegistry::new();
        let obsidian = blocks.by_name("obsidian").expect("obsidian registered");
        let bedrock = blocks.by_name("bedrock").expect("bedrock registered");

        for (block_id, expect_success) in [
            (obsidian, true),
            (bedrock, true),
            (blocks.by_name("stone").unwrap(), false),
        ] {
            let mut world = TestWorld::default();
            world.set_block([0, 10, 0], BlockState::new(block_id, 0));
            let mut scheduler = crate::tick::TickScheduler::new();
            let mut rand = 0u32;
            let mut ctx = UseOnCtx {
                world: &mut world,
                scheduler: &mut scheduler,
                current_tick: 0,
                rand_value: &mut rand,
                player: player(false),
                hand: InteractionHand::MainHand,
                clicked_pos: [0, 10, 0],
                clicked_face: Direction::Up,
                inside_block: false,
                events: Vec::new(),
            };
            let mut stack = ItemStack::new(ItemId::new("minecraft:end_crystal"), 2);
            let result = crystal.use_on(&mut ctx, &mut stack);
            if expect_success {
                assert_eq!(result, InteractionResult::Success);
                let spawn = find_spawn(&ctx.events, "minecraft:end_crystal").unwrap();
                if let ItemEvent::SpawnEntity { pos, .. } = spawn {
                    assert_eq!(*pos, [0.5, 11.0, 0.5]);
                }
                assert_eq!(stack.count, 1);
            } else {
                assert_eq!(result, InteractionResult::Fail);
                assert!(ctx.events.is_empty());
                assert_eq!(stack.count, 2);
            }
        }

        // Blocked when the space above is occupied.
        let mut world = TestWorld::default();
        world.set_block([0, 10, 0], BlockState::new(obsidian, 0));
        world.set_block([0, 11, 0], BlockState::new(bedrock, 0));
        let mut scheduler = crate::tick::TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseOnCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(false),
            hand: InteractionHand::MainHand,
            clicked_pos: [0, 10, 0],
            clicked_face: Direction::Up,
            inside_block: false,
            events: Vec::new(),
        };
        let mut stack = ItemStack::new(ItemId::new("minecraft:end_crystal"), 1);
        assert_eq!(crystal.use_on(&mut ctx, &mut stack), InteractionResult::Fail);
    }

    #[test]
    fn shield_blocks_via_use_values() {
        let shield = ShieldBehavior;
        let stack = ItemStack::new(ItemId::new("minecraft:shield"), 1);
        assert_eq!(shield.use_duration(&stack), 72000);
        assert_eq!(shield.use_animation(&stack), UseAnimation::Block);
        assert!(shield.use_on_release(&stack));
        let mut world = TestWorld::default();
        let mut scheduler = crate::tick::TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(false),
            hand: InteractionHand::OffHand,
            events: Vec::new(),
        };
        let mut stack = stack;
        assert_eq!(shield.use_item(&mut ctx, &mut stack), InteractionResult::Consume);
        assert!(ctx.events.is_empty()); // blocking is purely state
    }

    #[test]
    fn sword_mining_costs_double_durability() {
        let sword = SwordBehavior {
            blocks: Arc::new(BlockRegistry::new()),
        };
        let mut stack = stack_with_durability("minecraft:iron_sword", 250);
        // MC Tool component: damage_per_block 2 for swords.
        stack.set_component(
            ComponentType::Tool,
            ComponentValue::Tool(crate::component::ToolComponent {
                rules: Vec::new(),
                default_mining_speed: 1.5,
                damage_per_block: 2,
            }),
        );
        let blocks = BlockRegistry::new();
        let stone = blocks.by_name("stone").unwrap();
        let consumed =
            sword.mine_block(&mut stack, BlockState::new(stone, 0), [0, 0, 0], EntityRef(1));
        assert!(consumed);
        assert_eq!(stack.component_damage(), 2);
        // No durability loss on hurt_enemy (component-driven in 1.21.11).
        sword.hurt_enemy(&mut stack, EntityRef(1), EntityRef(2));
        assert_eq!(stack.component_damage(), 2);
        // destroy_speed falls back to the Tool default with no matching rule.
        assert_eq!(sword.destroy_speed(&stack, BlockState::new(stone, 0)), 1.5);
    }

    #[test]
    fn register_covers_phase_items() {
        let mut reg = ItemBehaviorRegistry::new();
        register(&mut reg);
        for id in [
            "minecraft:bow",
            "minecraft:crossbow",
            "minecraft:trident",
            "minecraft:mace",
            "minecraft:shield",
            "minecraft:iron_sword",
            "minecraft:oak_boat",
            "minecraft:minecart",
            "minecraft:armor_stand",
            "minecraft:item_frame",
            "minecraft:glow_item_frame",
            "minecraft:painting",
            "minecraft:end_crystal",
            "minecraft:elytra",
            "minecraft:fishing_rod",
        ] {
            assert!(reg.contains(&ItemId::new(id)), "missing behavior for {}", id);
        }
    }
}
