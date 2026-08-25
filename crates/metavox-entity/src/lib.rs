//! Lightweight ECS (Entity Component System) for metavox.
//!
//! ## Design
//!
//! - **Entity**: a 64-bit ID (index + generation) that uniquely identifies a
//!   game object. Reuse-safe via generation checking.
//! - **Components**: plain structs stored in per-type sparse sets for O(1)
//!   random access and fast iteration.
//! - **World**: owns all entities and component storages. Provides insert,
//!   remove, and query operations.
//!
//! No archetypes, no bundles, no derive macros — just type-safe sparse sets
//! and straightforward iteration. This keeps the implementation small (~300
//! lines) while handling the entity counts a Minecraft-style game needs.

mod ai;
mod attributes;
mod brain;
mod combat;
mod effects;
mod entity_data;
mod entity_nbt;
mod equipment;
mod gossip;
mod inventory;
mod mob_defs;
mod mob_drops;
mod mob_sounds;
mod movement;
mod passenger;
mod persistence;
mod raid;
mod sensing;
mod sparse;
mod spawn_group_data;
mod spawn_rules;
mod variants;
mod world;

pub use ai::{
    bat_steer, calculate_wander_target, fireball_accelerate, flee_from, ghast_impulse,
    is_looking_at, is_within_range, move_toward, navigation_for, phantom_speed_ramp,
    phantom_steer, rotate_towards, slime_jump_delay, vex_steer, yaw_towards, ActiveGoal,
    GoalType, MobAi, MobProperties, NavigationType,
};
pub use brain::{
    Activity, Behavior, BehaviorControl, BehaviorStatus, Brain, BrainContext, BrainMemories,
    ExpirableValue, MemoryModuleType, MemoryStatus, MemoryValue, NearestVisibleLivingEntities,
    PositionTracker, Sensor, SensorEntry, WalkTarget,
};
pub use sensing::{
    is_axolotl_always_hostile, is_axolotl_hunt_target, is_entity_attackable,
    is_entity_attackable_ignoring_line_of_sight, is_entity_targetable, is_followable_friendly_mob,
    remember_positives, AdultSensor, AdultSensorAnyType, AxolotlAttackablesSensor,
    BreezeAttackEntitySensor, DummySensor, FrogAttackablesSensor, HurtBySensor, IsInWaterSensor,
    MobSensor, NearestItemSensor, NearestLivingEntitySensor, PlayerSensor, SensorType,
    TemptingSensor, TargetingConditions, VillagerBabiesSensor, VillagerHostilesSensor,
    WardenEntitySensor,
};
pub use combat::{
    apply_damage, damage_after_armor, damage_after_magic, difficulty_scale, knockback,
    resistance_factor, DamageOutcome, DamageSource, Difficulty,
};
pub use effects::{
    apply_effect_tick, apply_instant_effect, attribute_modifiers, should_apply_effect_tick_this_tick,
    ActiveEffects, AddOutcome, DeathEffect, EffectAttributeModifier, EffectCategory, EffectEnv,
    EffectInstance, EffectType, InfestedTrigger, PotionKind, TickOutcome, INFINITE_DURATION,
    MAX_AMPLIFIER,
};
pub use inventory::{PlayerInventory, ARMOR_SLOTS, HOTBAR_SIZE, INVENTORY_SIZE, OFFHAND_SLOT};
pub use movement::{
    friction_influenced_speed, resolve_collision, rotate_input, tick_movement, MovementState,
    PlayerInput, AIR_FRICTION_Y, DEFAULT_FRICTION, FLYING_SPEED, GRAVITY,
    GROUND_FRICTION_MULTIPLIER, JUMP_STRENGTH, PLAYER_MOVEMENT_SPEED, SPRINT_JUMP_BOOST,
};
pub use attributes::{
    create_animal_attributes, create_base_horse_attributes, create_living_attributes,
    create_mob_attributes, create_player_attributes, Attribute, AttributeId, AttributeInstance,
    AttributeMap, AttributeModifier, AttributeSupplier, AttributeSupplierBuilder, ModifierId,
    Operation, PackedAttributeInstance, Sentiment, DEFAULT_ATTACK_SPEED,
};
pub use sparse::SparseSet;
pub use world::World;

pub use entity_data::{
    dimensions_for, entity_type_dimensions_for, spawn_bounding_box_for, EntityDimensions,
    EntityFlags, EntityTypeDimensions, LivingEntityFlags, Pose, SharedData,
    DEFAULT_ENTITY_DIMENSIONS, ENTITY_TYPE_DIMENSIONS, MAX_AIR_SUPPLY,
    PORTAL_COOLDOWN_AFTER_TELEPORT,
};
pub use entity_nbt::*;
pub use equipment::*;
pub use gossip::{GossipContainer, GossipEntry, GossipType};
pub use mob_defs::*;
pub use mob_drops::*;
pub use mob_sounds::*;
pub use passenger::*;
pub use persistence::*;
pub use raid::{RaiderState, VillagerMemory};
pub use spawn_group_data::*;
pub use spawn_rules::*;
pub use variants::*;

/// A unique entity identifier.
///
/// The upper 32 bits are the generation (incremented on reuse), the lower 32
/// bits are the index into the entity list. Generation prevents use-after-free
/// when IDs are recycled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Entity(u64);

impl Entity {
    pub(crate) fn new(index: u32, generation: u32) -> Self {
        Self(((generation as u64) << 32) | (index as u64))
    }

    pub fn index(self) -> u32 {
        self.0 as u32
    }

    pub fn generation(self) -> u32 {
        (self.0 >> 32) as u32
    }

    /// Raw packed id (generation << 32 | index) for crossing the snapshot boundary.
    pub fn id(self) -> u64 {
        self.0
    }

    /// Reconstruct an `Entity` from a raw packed id (see [`Entity::id`]).
    pub fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

// ── Core components ──────────────────────────────────────────────────────

/// World-space position stored as 64-bit floats (matching Minecraft's doubles).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Position {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// Chunk coordinates (floored block position / 16).
    pub fn chunk_pos(&self) -> (i32, i32) {
        ((self.x.floor() as i32) >> 4, (self.z.floor() as i32) >> 4)
    }
}

/// Position at the start of the previous sim tick (MC's `xo`/`yo`/`zo`).
/// Used by the renderer to interpolate between ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrevPosition(pub Position);

/// Velocity in blocks per tick (1 tick = 1/20 s).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Velocity {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Velocity {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
}

/// Health with current and maximum values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Health {
    pub current: f32,
    pub max: f32,
    /// Counts down from 10 on damage (drives red overlay).
    pub hurt_time: i32,
    /// Counts up from 0 to 20 on death (drives fall-over animation).
    pub death_time: i32,
    /// Extra shield health (MC absorption hearts), consumed before `current`.
    pub absorption: f32,
    /// Damage cooldown counter (MC `invulnerableTime`, set to 20 on a full hit).
    pub invulnerable_time: i32,
    /// Last damage amount taken (MC `lastHurt`, for the cooldown gate).
    pub last_hurt: f32,
    /// Duration of the hurt animation (MC `hurtDuration`).
    pub hurt_duration: i32,
}

impl Health {
    pub fn new(max: f32) -> Self {
        Self {
            current: max,
            max,
            hurt_time: 0,
            death_time: 0,
            absorption: 0.0,
            invulnerable_time: 0,
            last_hurt: 0.0,
            hurt_duration: 0,
        }
    }

    pub fn is_dead(&self) -> bool {
        self.current <= 0.0
    }

    /// Mirrors `LivingEntity.heal` — restore health up to the maximum.
    pub fn heal(&mut self, amount: f32) {
        self.current = (self.current + amount).min(self.max);
    }

    /// Apply damage, clamping at zero. Sets hurt_time for red overlay.
    pub fn hurt(&mut self, amount: f32) {
        self.current = (self.current - amount).max(0.0);
        self.hurt_time = 10;
    }

    /// Mirrors `Player.isHurt` — alive but below max health.
    pub fn is_hurt(&self) -> bool {
        self.current > 0.0 && self.current < self.max
    }

    /// Advance hurt/death timers each tick. Returns true if entity should be removed.
    pub fn tick_timers(&mut self) -> bool {
        if self.hurt_time > 0 {
            self.hurt_time -= 1;
        }
        if self.invulnerable_time > 0 {
            self.invulnerable_time -= 1;
        }
        if self.is_dead() {
            self.death_time += 1;
        }
        self.death_time >= 20
    }
}

/// Hunger / saturation / exhaustion — mirrors MC's `FoodData`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoodData {
    pub food_level: i32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub tick_timer: i32,
}

impl Default for FoodData {
    fn default() -> Self {
        Self {
            food_level: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            tick_timer: 0,
        }
    }
}

impl FoodData {
    fn add(&mut self, nutrition: i32, saturation_gain: f32) {
        self.food_level = (nutrition + self.food_level).clamp(0, 20);
        self.saturation = (saturation_gain + self.saturation).clamp(0.0, self.food_level as f32);
    }

    /// Mirrors `FoodData.eat(int, float)` — saturation gain = nutrition * modifier * 2.
    pub fn eat(&mut self, nutrition: i32, saturation_modifier: f32) {
        self.add(nutrition, nutrition as f32 * saturation_modifier * 2.0);
    }

    /// Mirrors `FoodData.addExhaustion` — capped at 40.
    pub fn add_exhaustion(&mut self, amount: f32) {
        self.exhaustion = (self.exhaustion + amount).min(40.0);
    }

    /// Mirrors `FoodData.hasEnoughFood` — enough to sprint / exhaustive manoeuvres.
    pub fn has_enough_food(&self) -> bool {
        self.food_level as f32 > 6.0
    }

    /// Mirrors `FoodData.needsFood`.
    pub fn needs_food(&self) -> bool {
        self.food_level < 20
    }

    /// Advance one game tick (20 TPS) — mirrors `FoodData.tick`.
    ///
    /// `natural_regen` is the `naturalHealthRegeneration` game rule. The
    /// difficulty flags drive the exhaustion-drain and starvation branches.
    pub fn tick(&mut self, health: &mut Health, natural_regen: bool, peaceful: bool, normal: bool, hard: bool) {
        if self.exhaustion > 4.0 {
            self.exhaustion -= 4.0;
            if self.saturation > 0.0 {
                self.saturation = (self.saturation - 1.0).max(0.0);
            } else if !peaceful {
                self.food_level = (self.food_level - 1).max(0);
            }
        }

        let is_hurt = health.is_hurt();

        if natural_regen && self.saturation > 0.0 && is_hurt && self.food_level >= 20 {
            self.tick_timer += 1;
            if self.tick_timer >= 10 {
                let f = self.saturation.min(6.0);
                health.heal(f / 6.0);
                self.add_exhaustion(f);
                self.tick_timer = 0;
            }
        } else if natural_regen && self.food_level >= 18 && is_hurt {
            self.tick_timer += 1;
            if self.tick_timer >= 80 {
                health.heal(1.0);
                self.add_exhaustion(6.0);
                self.tick_timer = 0;
            }
        } else if self.food_level <= 0 {
            self.tick_timer += 1;
            if self.tick_timer >= 80 {
                if health.current > 10.0 || hard || (health.current > 1.0 && normal) {
                    health.hurt(1.0);
                }
                self.tick_timer = 0;
            }
        } else {
            self.tick_timer = 0;
        }
    }
}

/// Accumulated fall distance in blocks — mirrors MC's `Entity.fallDistance`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FallDistance(pub f32);

/// Maximum breath supply — mirrors MC `Entity.getMaxAirSupply` (300 = 15s).
pub const MAX_AIR: i32 = 300;

/// Breath timer for drowning — mirrors MC `Entity.airSupply`. Decreases by 1
/// per tick while the head is underwater; damage is taken once it goes below 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Air(pub i32);

impl Default for Air {
    fn default() -> Self {
        Air(MAX_AIR)
    }
}

/// Remaining ticks the entity is on fire — mirrors MC `Entity.remainingFireTicks`.
/// While positive, the entity takes fire damage each tick (unless extinguished).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnFire(pub i32);

/// Remaining ticks before the entity can use a nether portal again.
/// MC `Entity.portalCooldown` — prevents instant re-teleport loops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortalCooldown(pub i32);

/// MC `NeutralMob.remainingPersistentAnger` — remaining ticks the mob stays
/// angry at its persistent-anger target (Enderman stared at / hurt, untamed
/// wolf hurt by a player). MC `PERSISTENT_ANGER_TIME` = 20-39 s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PersistentAnger(pub i32);

/// MC `EnderMan.DATA_CARRY_STATE` — the block an enderman currently carries
/// (worldgen block id; `None` = not carrying). Drives the TakeBlock /
/// LeaveBlock goals and the carried-block drop on death.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EndermanCarried(pub Option<u16>);

/// MC `Entity.customName` — set by name tags (and spawn data).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomName(pub String);

/// MC `Leashable.leashHolder` — the entity this mob is leashed to
/// (`None` = unleashed; leash-knot/block leashes are Phase 3.4+).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Leash(pub Option<Entity>);

/// MC `WanderingTrader.despawnDelay` + `wanderTarget` — the trader never
/// distance-despawns (`removeWhenFarAway = false`); instead `maybeDespawn`
/// counts `despawnDelay` down while not trading and discards it at 0, and
/// `wanderTarget` is the MEETING POI it wanders toward after spawning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WanderingTraderState {
    pub despawn_delay: i32,
    pub wander_target: Option<[i32; 3]>,
}

impl Default for WanderingTraderState {
    fn default() -> Self {
        WanderingTraderState {
            despawn_delay: 0,
            wander_target: None,
        }
    }
}

/// MC `Sheep` state — `Color` + `Sheared` NBT flags (baby/age state is
/// Phase 3.3 with `AgeableMob`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheepState {
    pub color: variants::DyeColor,
    pub sheared: bool,
}

/// MC `TraceableEntity.getOwner()` — the mob that summoned this entity
/// (evoker → vex). Used for ally checks (`Evoker.considersEntityAsAlly`:
/// fangs skip vexes owned by their caster).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SummonOwner(pub Option<Entity>);

/// MC `Chicken.eggTime` — ticks until the next egg is laid; MC initializes
/// and resets it to `random.nextInt(6000) + 6000`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EggLayTime(pub i32);

/// MC `SnowGolem.DATA_PUMPKIN_ID` — whether the golem still wears its carved
/// pumpkin (`hasPumpkin`); shearing clears it once and drops the pumpkin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnowGolemState {
    pub has_pumpkin: bool,
}

impl Default for SnowGolemState {
    fn default() -> Self {
        SnowGolemState { has_pumpkin: true }
    }
}

impl Default for SheepState {
    fn default() -> Self {
        SheepState {
            color: variants::DyeColor::White,
            sheared: false,
        }
    }
}

/// MC `MushroomCow` (mooshroom) variant — MC `DATA_TYPE`, default `RED`.
/// Brown comes from breeding (`getOffspringVariant` 1/1024) or lightning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MushroomCowType(pub variants::MushroomCowVariant);

impl Default for MushroomCowType {
    fn default() -> Self {
        MushroomCowType(variants::MushroomCowVariant::Red)
    }
}

/// MC `Wolf` variant — the registry name (`pale`/`spotted`/`snowy`/...) of
/// the `WolfVariants.bootstrap` entry picked by `VariantUtils.selectVariantToSpawn`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WolfType(pub &'static str);

/// MC `Wolf` sound variant — `WolfSoundVariants.pickRandomSoundVariant`
/// (`classic`/`puglin`/`sad`/`angry`/`grumpy`/`big`/`cute`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WolfSoundType(pub &'static str);

/// MC `Cat` variant — the registry name from `CatVariants.bootstrap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatType(pub &'static str);

/// MC `Cow` variant — the registry name from `CowVariants.bootstrap`
/// (`temperate`/`warm`/`cold`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CowType(pub &'static str);

/// MC `Frog` variant — the registry name from `FrogVariants.bootstrap`
/// (`temperate`/`warm`/`cold`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrogType(pub &'static str);

/// MC `Rabbit` variant (`Rabbit.Variant`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RabbitType(pub variants::RabbitVariant);

/// MC `Parrot` variant (`Parrot.Variant`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParrotType(pub variants::ParrotVariant);

/// MC `Axolotl` variant (`Axolotl.Variant`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AxolotlType(pub variants::AxolotlVariant);

/// MC `Fox` variant (`Fox.Variant`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoxType(pub variants::FoxVariant);

/// MC `Tadpole.age` — a dedicated counter 0..24000 (NOT the `AgeableMob`
/// age): tadpoles tick +1 per server tick (`Tadpole.aiStep` → `setAge(age+1)`)
/// and convert to a frog at `ticksToBeFrog` (24000).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TadpoleAge(pub i32);

impl TadpoleAge {
    /// MC `Tadpole.ticksToBeFrog = Math.abs(BABY_START_AGE)`.
    pub const TICKS_TO_BE_FROG: i32 = 24000;

    /// MC `getTicksLeftUntilAdult() = max(0, 24000 - age)`.
    pub fn ticks_left(&self) -> i32 {
        (Self::TICKS_TO_BE_FROG - self.0).max(0)
    }

    /// MC `Tadpole.feed` → `ageUp(getSpeedUpSecondsWhenFeeding(ticksLeft))`.
    /// Unlike `AgeState.ageUp` there is no ≤ 0 clamp — the age counts up and
    /// `setAge` converts the moment it reaches `ticksToBeFrog`.
    pub fn feed(&mut self) {
        let seconds = AgeState::speed_up_seconds_when_feeding(self.ticks_left());
        self.0 += seconds * 20;
    }
}

/// MC `ZombieVillager.villagerConversionTime` — -1 while not converting,
/// otherwise it counts down each tick (`tick()` → `getConversionProgress`,
/// 1 normally) to 0 → `finishConversion` to Villager. `startConverting` sets
/// it to `random.nextInt(2401) + 3600` ticks (3-5 minutes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZombieVillagerState {
    pub conversion_time: i32,
}

impl Default for ZombieVillagerState {
    fn default() -> Self {
        // MC `NOT_CONVERTING = -1`.
        ZombieVillagerState { conversion_time: -1 }
    }
}

impl ZombieVillagerState {
    /// MC `isConverting()`.
    pub fn is_converting(&self) -> bool {
        self.conversion_time >= 0
    }
}

/// MC `Vindicator.isJohnny` — set when a name tag renames the vindicator to
/// `"Johnny"` (`Vindicator.setCustomName` → `isJohnny = name.equals("Johnny")`).
/// Johnny vindicators attack every living entity (see `VindicatorJohnnyAttackGoal`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VindicatorJohnny(pub bool);

/// MC `Allay` state — `Allay` holds a single item (its inventory is a
/// 1-slot `SimpleContainer`), has a liked player (`Allay.LIKED_PLAYER`
/// memory), and a duplication cooldown (`Allay.duplicationCooldown`).
/// The `dancing` flag / `jukebox_pos` mirror `Allay.DATA_DANCING` +
/// `jukeboxPos` (see `Allay.java`).
#[derive(Clone, Debug, PartialEq)]
pub struct AllayState {
    /// MC `Allay.inventory` slot 0 = `getItemInHand(MAINHAND)` — the single
    /// item the allay is holding (always count 1).
    pub held: metavox_core::item::ItemStack,
    /// MC `Allay.LIKED_PLAYER` memory — the player to bring items to.
    pub liked_player: Option<Entity>,
    /// MC `Allay.ITEM_PICKUP_COOLDOWN_TICKS` — remaining ticks before the
    /// allay may pick up items again (set to 60 after giving items).
    pub pickup_cooldown: i32,
    /// MC `Allay.duplicationCooldown` — remaining ticks before `canDuplicate()`.
    pub duplication_cooldown: i32,
    /// MC `Allay.DATA_DANCING`.
    pub dancing: bool,
    /// MC `Allay.jukeboxPos` — the noteblock/jukebox it is dancing to.
    pub jukebox_pos: Option<[i32; 3]>,
}

impl Default for AllayState {
    fn default() -> Self {
        AllayState {
            held: metavox_core::item::ItemStack::empty(),
            liked_player: None,
            pickup_cooldown: 0,
            duplication_cooldown: 0,
            dancing: false,
            jukebox_pos: None,
        }
    }
}

impl AllayState {
    /// MC `Allay.canDuplicate()`.
    pub fn can_duplicate(&self) -> bool {
        self.duplication_cooldown <= 0
    }

    /// MC `Allay.hasItemInHand()`.
    pub fn has_item_in_hand(&self) -> bool {
        !self.held.is_empty()
    }
}

/// MC `TamableAnimal` state — presence of this component means the mob is
/// tamed (MC flag bit 4). `owner` mirrors `DATA_OWNERUUID_ID`; `sitting`
/// mirrors `orderedToSit` + the sitting-pose flag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tamed {
    pub owner: Option<Entity>,
    pub sitting: bool,
}

/// MC `Ocelot` `DATA_TRUSTING` — a fed ocelot gains trust and stops fleeing
/// the player. Distinct from [`Tamed`]: no owner, no sitting/follow behavior.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trusting;

/// MC `Fox` FLAG_SLEEPING / FLAG_SITTING (Fox.java:111-113) plus the two
/// `aiStep` counters tied to them: `SleepGoal.countdown`
/// (`WAIT_TIME_BEFORE_SLEEP` = 140, Fox.java:1163-1167) and
/// `Fox.ticksSinceEaten` (Fox.java:214-227 — the held-food item is eaten
/// once it passes 600).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoxState {
    /// MC `Fox.isSleeping()` — `SleepGoal` (bright outside + stationary).
    pub sleeping: bool,
    /// MC `Fox.isSitting()` — `FoxLookAtPlayerGoal` stare pose.
    pub sitting: bool,
    /// MC `SleepGoal.countdown` — 0 → the fox lies down.
    pub sleep_countdown: i32,
    /// MC `Fox.ticksSinceEaten` — eating countdown for the held food.
    pub eat_ticks: i32,
}

impl Default for FoxState {
    fn default() -> Self {
        FoxState {
            sleeping: false,
            sitting: false,
            sleep_countdown: 140,
            eat_ticks: 0,
        }
    }
}

/// MC `Fox` mainhand item (Fox.java:531-548 `pickUpItem`) — the item held
/// in the fox's mouth. Spit out when a replacement is picked up
/// (`spitOutItem`), dropped on death, consumed by the eat timer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FoxHeldItem(pub metavox_core::item::ItemStack);

/// MC `Wolf.getTailAngle` (Wolf.java:525-532) — tail pitch in radians:
/// angry = 1.5393804, wild = 0.62831855, tamed = `(0.55 - f1·0.4)·π` where
/// `f1 = (maxHealth − health) / maxHealth` (the tail drops below 50% health
/// — cosmetic, consumed by the renderer when mob rendering lands).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WolfTailAngle(pub f32);

/// MC `Llama` saddle-slot carpet (the llama's `EquipmentSlot.SADDLE`
/// carpet) — a cosmetic variant color (`None` = no carpet).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LlamaCarpet(pub Option<DyeColor>);

impl Default for LlamaCarpet {
    fn default() -> Self {
        LlamaCarpet(None)
    }
}

/// MC `WanderingTrader.getOffers` (WanderingTrader.java:124-133
/// `updateTrades` → `VillagerTrades.WANDERING_TRADER_TRADES`: 2 + 2 + 5
/// random listings picked per group) in the snapshot wire form
/// `(item-in, count-in, item-out, count-out, max-uses, xp)` — the shape
/// `SimState.merchant_offers` syncs to clients.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraderOffers(pub Vec<(String, i32, String, i32, i32, i32)>);

/// MC `Panda` genes — `MAIN_GENE_ID`/`HIDDEN_GENE_ID` (`Gene` ids 0..=6:
/// normal, lazy, worried, playful, brown, weak, aggressive). Recessive
/// genes (brown/weak) only surface in the variant when both alleles match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PandaGenes {
    pub main: u8,
    pub hidden: u8,
}

impl PandaGenes {
    pub const NORMAL: u8 = 0;
    pub const LAZY: u8 = 1;
    pub const WORRIED: u8 = 2;
    pub const PLAYFUL: u8 = 3;
    pub const BROWN: u8 = 4;
    pub const WEAK: u8 = 5;
    pub const AGGRESSIVE: u8 = 6;

    /// MC `Gene.getRandom` — weighted draw from a `nextInt(16)` roll.
    pub fn random_gene(roll: i32) -> u8 {
        match roll {
            0 => Self::LAZY,
            1 => Self::WORRIED,
            2 => Self::PLAYFUL,
            4 => Self::AGGRESSIVE,
            0..=8 => Self::WEAK,
            9 | 10 => Self::BROWN,
            _ => Self::NORMAL,
        }
    }

    /// MC `Gene.isRecessive`.
    fn is_recessive(gene: u8) -> bool {
        matches!(gene, Self::BROWN | Self::WEAK)
    }

    /// MC `Gene.getVariantFromGenes`.
    pub fn variant(&self) -> u8 {
        if Self::is_recessive(self.main) {
            if self.main == self.hidden {
                self.main
            } else {
                Self::NORMAL
            }
        } else {
            self.main
        }
    }

    pub fn is_lazy(&self) -> bool {
        self.variant() == Self::LAZY
    }

    pub fn is_worried(&self) -> bool {
        self.variant() == Self::WORRIED
    }

    pub fn is_playful(&self) -> bool {
        self.variant() == Self::PLAYFUL
    }

    pub fn is_weak(&self) -> bool {
        self.variant() == Self::WEAK
    }

    pub fn is_aggressive(&self) -> bool {
        self.variant() == Self::AGGRESSIVE
    }
}

impl Default for PandaGenes {
    fn default() -> Self {
        PandaGenes {
            main: Self::NORMAL,
            hidden: Self::NORMAL,
        }
    }
}

/// MC `AbstractHorse.temper` — taming progress clamped to `0..=max_temper`
/// (`getMaxTemper` = 100).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HorseTemper {
    pub temper: i32,
    pub max_temper: i32,
}

impl Default for HorseTemper {
    fn default() -> Self {
        HorseTemper {
            temper: 0,
            max_temper: 100,
        }
    }
}

/// MC saddle slot occupied (`EquipmentSlot.SADDLE`) — pig/strider/equines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saddled;

/// MC `Mob.bodyArmorItem` (`EquipmentSlot.BODY`) — wolf armor / horse armor.
/// `damage` mirrors the stack's damage value (wolf armor has durability 64).
#[derive(Clone, Debug, PartialEq)]
pub struct BodyArmor {
    pub item: metavox_core::item::ItemId,
    pub damage: u16,
}

/// MC wolf collar color (default red; `WOLF_COLLAR` data component).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollarColor(pub DyeColor);

impl Default for CollarColor {
    fn default() -> Self {
        CollarColor(DyeColor::Red)
    }
}

/// MC `AbstractChestedHorse.hasChest` — donkey/mule/llama carry a chest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chested;

/// MC `AgeableMob` age state: `age` (negative = baby ticks remaining,
/// positive = breeding cooldown), `forced_age` (feeding-speedup accumulator)
/// and the client `forcedAgeTimer` particle counter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AgeState {
    pub age: i32,
    pub forced_age: i32,
    pub forced_age_timer: i32,
}

impl AgeState {
    /// MC `AgeableMob.BABY_START_AGE`.
    pub const BABY_START_AGE: i32 = -24000;

    /// MC `isBaby()` = `age < 0`.
    pub fn is_baby(&self) -> bool {
        self.age < 0
    }

    /// MC `setBaby(flag)` — -24000 / 0.
    pub fn set_baby(&mut self, baby: bool) {
        self.age = if baby { Self::BABY_START_AGE } else { 0 };
    }

    /// MC `AgeableMob.ageUp(seconds, forced)`: age += seconds·20 clamped ≤ 0;
    /// forced feeding adds the delta to `forced_age` and restarts the 40-tick
    /// particle timer; when age reaches 0 it snaps to `forced_age`.
    pub fn age_up(&mut self, seconds: i32, forced: bool) {
        let old = self.age;
        let mut new_age = old + seconds * 20;
        if new_age > 0 {
            new_age = 0;
        }
        let delta = new_age - old;
        self.age = new_age;
        if forced {
            self.forced_age += delta;
            if self.forced_age_timer == 0 {
                self.forced_age_timer = 40;
            }
        }
        if self.age == 0 {
            self.age = self.forced_age;
        }
    }

    /// MC `getSpeedUpSecondsWhenFeeding(age)` = `(age / 20) * 0.1`.
    pub fn speed_up_seconds_when_feeding(age: i32) -> i32 {
        ((age / 20) as f32 * 0.1) as i32
    }

    /// MC `AgeableMob.aiStep` server-side aging: babies tick age up toward 0,
    /// adults in breeding cooldown tick down toward 0; the forced-age particle
    /// timer counts down every tick.
    pub fn tick(&mut self) {
        if self.age < 0 {
            self.age += 1;
        } else if self.age > 0 {
            self.age -= 1;
        }
        if self.forced_age_timer > 0 {
            self.forced_age_timer -= 1;
        }
    }
}

/// MC `Animal.inLove` — love-mode countdown (600 ticks after feeding).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InLove(pub i32);

/// Per-entity animation state driving the model's `setupAnim`.
///
/// `walk_pos`/`walk_speed` mirror `walkAnimationPos`/`walkAnimationSpeed`;
/// `body_rot` is the body yaw in degrees (mirrors `yBodyRot`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WalkAnim {
    pub walk_pos: f32,
    pub walk_speed: f32,
    /// Body yaw in degrees (MC convention: 0 = facing +Z/south).
    pub body_rot: f32,
    /// Attack swing progress 0..1 (mirrors `attackTime`).
    pub attack_time: f32,
    /// Total age in ticks (for idle arm bob).
    pub age_ticks: f32,
    pub crouching: bool,
    /// 0..1 swim blend (mirrors `swimAmount`).
    pub swim_amount: f32,
}

/// Creeper fuse swell state — mirrors `Creeper.swellDir` / `CreeperRenderState.swelling`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CreeperSwell {
    /// 0..1 swell progress.
    pub swell: f32,
}

/// MC `Creeper.DATA_IS_POWERED` — set by `Creeper.thunderHit` (lightning
/// strike within 3 blocks). A powered creeper explodes at `radius × 2` and
/// its kills drop `charged_creeper/*.json` heads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreeperPowered(pub bool);

/// The last entity that dealt damage to this entity — MC `LivingEntity.
/// lastHurtByMob`, used for kill-attribution loot conditions (creeper music
/// discs, charged-creeper heads, player-kill gates).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LastAttacker(pub Option<Entity>);

/// MC `Slime.getSize()` (`ID_SIZE` synced data) — slime/magma-cube size 1-127.
/// Drives MC `Slime.setSize`: health = size², movement speed = 0.2 + 0.1·size,
/// attack damage = size, xp reward = size; dimensions scale by size. Natural
/// spawns roll size 1/2/4 (`finalizeSpawn`); deaths with size > 1 split into
/// 2-4 slimes of size/2 (`Slime.remove`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlimeSize(pub i32);

impl Default for SlimeSize {
    fn default() -> Self {
        SlimeSize(1)
    }
}

/// MC `Attributes.SPAWN_REINFORCEMENTS_CHANCE` — per-zombie reinforcement
/// roll chance. Base randomized at spawn (`Zombie.randomizeReinforcementsChance`,
/// `nextDouble() × 0.1`); on Hard difficulty a hurt zombie may call in a
/// reinforcement (`Zombie.hurtServer`), and both caller and callee get a
/// −0.05 charge afterwards.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ZombieReinforcements(pub f32);

/// A dropped item entity — mirrors `ItemEntity`.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemEntity {
    pub block_id: u16,
    /// Item id for loot drops that are not blocks (e.g. `minecraft:bone`).
    /// When set, this takes precedence over `block_id` for pickup.
    pub item: Option<metavox_core::item::ItemId>,
    /// Age in ticks (drives bob/spin).
    pub age_ticks: f32,
    /// Random offset for desync between items [0, 2π).
    pub bob_offset: f32,
    pub count: u8,
}

/// A shot arrow projectile — mirrors MC's `Arrow`. Carries the shooter for
/// damage attribution and a lifetime so stray arrows despawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrow {
    /// Entity that shot this arrow (for `DamageSource::Arrow`).
    pub owner: Option<Entity>,
    /// Remaining lifetime in ticks.
    pub life: i32,
    /// Target position for homing projectiles (ShulkerBullet).
    pub bullet_homing: Option<[f64; 3]>,
}

/// A fishing bobber — mirrors MC's `FishingHook` state machine. Spawned by
/// the fishing rod without an `Arrow` component (it is not a collision
/// projectile); ticked by `tick_fishing_bobbers`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FishingBobber {
    /// The entity that cast this bobber (the rod holder).
    pub owner: Option<Entity>,
    /// 0 = flying, 1 = bobbing in water, 2 = hooked into an entity.
    pub state: u8,
    /// Flying time in ticks; ground contact beyond 1200 discards the bobber.
    pub life: i32,
    /// Bite wait ticks (`nibble`); at 0 the bobber bites.
    pub nibble: i32,
    /// Ticks until the lure hook chance rolls (`timeUntilLured`).
    pub time_until_lured: i32,
    /// Ticks until the fish bites (`timeUntilHooked`).
    pub time_until_hooked: i32,
    /// `fishAngle` — random angle in degrees used for bite motion.
    pub fish_angle: f32,
    /// Open-water bonus — true when the hook is in open water.
    pub open_water: bool,
    /// Ticks spent out of water while bobbing (`outOfWaterTime`).
    pub out_of_water_time: i32,
    /// Bite state — true while the bobber is being pulled under.
    pub biting: bool,
    /// Entity this hook is stuck into (`hookedIn`).
    pub hooked_in: Option<Entity>,
    /// Lure-enchant luck contribution (`FISHING_LUCK_BONUS` per level).
    pub luck: f32,
    /// Lure-enchant hook-speed bonus (`FISHING_TIME_REDUCTION` ticks).
    pub lure_speed: i32,
    /// On the ground this tick (MC `onGround`).
    pub on_ground: bool,
}

impl Default for FishingBobber {
    fn default() -> Self {
        Self {
            owner: None,
            state: 0,
            life: 0,
            nibble: 0,
            time_until_lured: 0,
            time_until_hooked: 0,
            fish_angle: 0.0,
            open_water: false,
            out_of_water_time: 0,
            biting: false,
            hooked_in: None,
            luck: 0.0,
            lure_speed: 0,
            on_ground: false,
        }
    }
}

/// A dropped item entity that carries full item components (enchantments,
/// damage) — mirrors MC's `ItemEntity.getItem()` stack. Used by fishing loot
/// where the plain `ItemEntity` (id/count only) would drop components.
#[derive(Clone, Debug, PartialEq)]
pub struct StackEntity {
    pub stack: metavox_core::item::ItemStack,
    /// Age in ticks (drives pickup delay + bob).
    pub age_ticks: f32,
    /// Random offset for desync between items [0, 2π).
    pub bob_offset: f32,
}

/// Tipped-arrow contents — the `POTIONS`-table id (item_beh_consumables)
/// carried by the arrow item the player fired (MC `Arrow.getPotionContents`).
/// Absent for plain arrows and mob-shot arrows.
#[derive(Clone, Debug, PartialEq)]
pub struct ArrowPotion {
    pub potion: String,
}

/// A thrown splash potion — mirrors MC `ThrownSplashPotion`. Carries the
/// `Potion` contents (the kind a Witch throws) so the impact applies the
/// exact `MobEffectInstance` list.
#[derive(Clone, Debug, PartialEq)]
pub struct ThrownPotion {
    pub kind: PotionKind,
    /// The thrown potion's `POTIONS`-table id (item_beh_consumables).
    /// `None` for mob-thrown potions, which use `kind` directly.
    pub potion_id: Option<String>,
}

/// MC `LivingEntity.lastDamageSource` `#minecraft:is_fire` proxy — true when
/// the most recent dealt damage source was in the fire tag. The Witch's
/// drinking roll checks `getLastDamageSource().is(DamageTypeTags.IS_FIRE)`
/// (Witch.java:139) in addition to `isOnFire()`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LastFireSource(pub bool);

/// MC `AreaEffectCloud` — the lingering-potion / dragon-breath effect cloud
/// (AreaEffectCloud.java). Stationary (`noPhysics`), never moves; applies its
/// `effects` to every affected living entity inside its horizontal radius
/// every 5 ticks (`TIME_BETWEEN_APPLICATIONS`), with a per-victim
/// reapplication cooldown.
#[derive(Clone, Debug, PartialEq)]
pub struct AreaEffectCloud {
    /// Entity age in ticks (MC `tickCount`).
    pub age: i32,
    /// Current cloud radius (MC `DATA_RADIUS`, clamped 0..32).
    pub radius: f32,
    /// Effects applied to each affected entity. Durations are pre-scaled by
    /// `potion_duration_scale` (MC `PotionContents.forEachEffect(consumer, f)`
    /// → `withScaledDuration(f)`).
    pub effects: Vec<EffectInstance>,
    /// MC `potionDurationScale` — lingering potion item = 0.25
    /// (Items.java:1702), dragon breath cloud = 0.25.
    pub potion_duration_scale: f32,
    pub wait_time: i32,
    pub duration: i32,
    pub reapplication_delay: i32,
    pub radius_on_use: f32,
    pub radius_per_tick: f32,
    pub duration_on_use: i32,
    /// Entities currently on effect cooldown: (entity, tick at which it is
    /// re-eligible) — MC `victims` map.
    pub victims: Vec<(Entity, i32)>,
    pub owner: Option<Entity>,
}

impl AreaEffectCloud {
    /// MC `ThrownLingeringPotion.onHitAsPotion`: the standard lingering cloud
    /// (radius 3, radiusOnUse −0.5, duration 600, waitTime 10, radiusPerTick
    /// −radius/duration = −0.005). `effects` are pre-scaled by the lingering
    /// `potion_duration_scale` 0.25 here (MC `PotionContents.forEachEffect(f)`
    /// with `Items.LINGERING_POTION` `potion_duration_scale`).
    pub fn lingering_with_effects(owner: Option<Entity>, effects: Vec<EffectInstance>) -> Self {
        let scale = 0.25; // MC `LINGERING_POTION` `potion_duration_scale`
        AreaEffectCloud {
            age: 0,
            radius: 3.0,
            effects: effects
                .into_iter()
                .map(|inst| EffectInstance::new(inst.effect, scaled_duration(inst.duration, scale), inst.amplifier))
                .collect(),
            potion_duration_scale: scale,
            wait_time: 10,
            duration: 600,
            reapplication_delay: 20,
            radius_on_use: -0.5,
            radius_per_tick: -3.0 / 600.0,
            duration_on_use: 0,
            victims: Vec::new(),
            owner,
        }
    }

    /// MC `DragonFireball.onHit` → `makeAreaOfEffectCloud`: INSTANT_DAMAGE
    /// amplifier 1, radius 3, duration 600, radiusPerTick (7−3)/600, scale
    /// 0.25.
    pub fn dragon_breath(owner: Option<Entity>) -> Self {
        AreaEffectCloud {
            age: 0,
            radius: 3.0,
            effects: vec![EffectInstance::new(EffectType::InstantDamage, 1, 1)],
            potion_duration_scale: 0.25,
            wait_time: 20,
            duration: 600,
            reapplication_delay: 20,
            radius_on_use: 0.0,
            radius_per_tick: (7.0 - 3.0) / 600.0,
            duration_on_use: 0,
            victims: Vec::new(),
            owner,
        }
    }
}

/// MC `MobEffectInstance.withScaledDuration(f)` — `floor(duration × f)`,
/// clamped to ≥ 1 (MC `Mth.floor(max(1, d × f))` via `withScaledDuration`).
fn scaled_duration(duration: i32, scale: f32) -> i32 {
    let scaled = ((duration as f32) * scale).floor() as i32;
    scaled.max(1)
}

/// MC `ShulkerBullet` — homing bullet fired by Shulkers (ShulkerBullet.java).
/// Routes toward its target along block axes, re-rolling a move direction
/// every `flightSteps` ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShulkerBullet {
    pub owner: Option<Entity>,
    pub target: Option<Entity>,
    /// MC `currentMoveDirection` — the axis the bullet is currently routed
    /// along (`Direction.getStepX/Y/Z`); `None` = heading straight at the
    /// target center.
    pub move_direction: Option<[i8; 3]>,
    /// MC `flightSteps` — ticks before the next direction re-route.
    pub flight_steps: i32,
    /// MC `targetDeltaX/Y/Z` — ideal velocity (normalized × 0.15).
    pub target_delta: [f64; 3],
}

/// MC `EvokerFangs` — the evoker's summoned tooth attack (EvokerFangs.java).
/// Rises at the spawn point, deals 6.0 indirect magic damage at warmup −8,
/// then fades over `lifeTicks` 22.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvokerFangs {
    /// MC `warmupDelayTicks` — ticks before the attack triggers.
    pub warmup_delay_ticks: i32,
    /// MC `lifeTicks` — starts 22, decremented after warmup.
    pub life_ticks: i32,
    /// MC `sentSpikeEvent` — the rise/spike event already broadcast.
    pub sent_spike_event: bool,
    pub owner: Option<Entity>,
}

/// A dropped experience orb — mirrors MC `ExperienceOrb`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExperienceOrb {
    /// XP value carried by this orb.
    pub value: i32,
    /// Age in ticks; despawns at 6000.
    pub age: i32,
    /// Pickup delay counter (MC `takeXpDelay`).
    pub take_delay: i32,
}

/// Player experience state — mirrors MC `Player.experienceLevel` /
/// `experienceProgress` / `totalExperience`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Experience {
    pub level: i32,
    /// Progress toward the next level, 0..1.
    pub progress: f32,
    pub total: i32,
}

impl Experience {
    /// MC `Player.getXpNeededForNextLevel`.
    pub fn xp_for_next_level(level: i32) -> i32 {
        if level >= 30 {
            112 + (level - 30) * 9
        } else if level >= 15 {
            37 + (level - 15) * 5
        } else {
            7 + level * 2
        }
    }

    /// MC `Player.giveExperiencePoints` — add XP, levelling up as needed.
    pub fn give(&mut self, xp: i32) {
        self.total += xp;
        self.progress += xp as f32 / Self::xp_for_next_level(self.level) as f32;
        while self.progress >= 1.0 {
            let needed = Self::xp_for_next_level(self.level) as f32;
            self.progress = (self.progress * needed - needed) / Self::xp_for_next_level(self.level + 1) as f32;
            self.level += 1;
        }
    }
}

/// A falling block entity — mirrors MC `FallingBlockEntity`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FallingBlock {
    /// The block state (block_id) being carried.
    pub block_state: u16,
    /// Ticks since spawn.
    pub time: i32,
    /// Whether to drop the item when broken.
    pub drop_item: bool,
    /// Whether the drop is cancelled (anvil damage).
    pub cancel_drop: bool,
    /// Whether this falling block damages entities on land.
    pub hurt_entities: bool,
    /// Max fall damage.
    pub fall_damage_max: i32,
    /// Damage per distance fallen.
    pub fall_damage_per_distance: f32,
}

impl FallingBlock {
    pub fn new(block_state: u16) -> Self {
        FallingBlock {
            block_state,
            time: 0,
            drop_item: true,
            cancel_drop: false,
            hurt_entities: false,
            fall_damage_max: 40,
            fall_damage_per_distance: 0.0,
        }
    }

    /// Set hurt parameters. Anvils use `setHurtsEntities(2.0f, 40)` in MC.
    pub fn set_hurts_entities(&mut self, damage_per_distance: f32, max: i32) {
        self.hurt_entities = true;
        self.fall_damage_per_distance = damage_per_distance;
        self.fall_damage_max = max;
    }
}

/// A primed TNT entity — mirrors MC `PrimedTnt`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrimedTnt {
    /// Remaining fuse ticks (default 80 = 4 seconds).
    pub fuse: i32,
}

impl PrimedTnt {
    pub fn new() -> Self {
        PrimedTnt { fuse: 80 }
    }
}

/// A lightning bolt entity — mirrors MC `LightningBolt`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightningBolt {
    /// Remaining life in ticks (starts at 2).
    pub life: i32,
}

impl LightningBolt {
    pub fn new() -> Self {
        LightningBolt { life: 2 }
    }
}

/// An end crystal entity — mirrors MC `EndCrystal`.
/// Explodes when hit; normally heals the dragon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndCrystal {
    /// Whether to show the bedrock base.
    pub show_bottom: bool,
}

impl EndCrystal {
    pub fn new() -> Self {
        EndCrystal { show_bottom: true }
    }
}

/// An armor stand entity — mirrors MC `ArmorStand`.
/// Bit-packed flags: 1=small, 4=showArms, 8=noBasePlate, 16=marker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmorStand {
    pub flags: u8,
    pub invisible: bool,
}

impl ArmorStand {
    pub fn new() -> Self {
        ArmorStand { flags: 0, invisible: false }
    }

    pub fn is_small(&self) -> bool { self.flags & 1 != 0 }
    pub fn show_arms(&self) -> bool { self.flags & 4 != 0 }
    pub fn no_base_plate(&self) -> bool { self.flags & 8 != 0 }
    pub fn is_marker(&self) -> bool { self.flags & 16 != 0 }
}

/// A boat entity — mirrors MC `AbstractBoat`.
///
/// The extra fields (beyond the pre-movement `water_level`/`paddle`/
/// `bubble_time`) back the port of `AbstractBoat.floatBoat` /
/// `AbstractBoat.controlBoat`: the boat steers through its own yaw
/// (`deltaRotation` per tick, MC `getYRot() + deltaRotation`) and the
/// per-status drag/gravity table in `floatBoat`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boat {
    /// Water surface level (used for buoyancy).
    pub water_level: f64,
    /// Paddle state: bit 0 = left, bit 1 = right (MC `DATA_ID_PADDLE_LEFT/RIGHT`).
    pub paddle: u8,
    /// Ticks remaining before bubble column ejection.
    pub bubble_time: i32,
    /// Boat yaw in degrees (MC `AbstractBoat.getYRot` — the boat turns by
    /// `deltaRotation` each tick instead of following the rider's yaw).
    pub yaw: f32,
    /// MC `deltaRotation` — accumulated turn applied to the yaw each tick
    /// (`controlBoat`: left/right input ∓1, then `yaw += deltaRotation`).
    pub delta_rotation: f32,
    /// MC `inputLeft` / `inputRight` / `inputUp` / `inputDown` — the rider's
    /// movement keys, written by the steering pass and consumed by
    /// `controlBoat` in `tick_boats`.
    pub input_left: bool,
    pub input_right: bool,
    pub input_up: bool,
    pub input_down: bool,
    /// MC `landFriction` — average ground friction under the boat (0.6 for
    /// most blocks); halved while a player controls it (`floatBoat`).
    pub land_friction: f32,
    /// MC `lastYd` — previous vertical velocity (fall-distance tracking).
    pub last_yd: f64,
    /// MC `AbstractBoat.Status` ordinal: see [`Boat::STATUS_*`].
    pub status: u8,
    /// The status from the previous tick (MC `oldStatus` — drives the
    /// splash-landing branch of `floatBoat`).
    pub old_status: u8,
    /// MC `outOfControlTicks` — counts up while underwater; passengers are
    /// ejected at 60 (`TIME_TO_EJECT`).
    pub out_of_control_ticks: f32,
}

impl Boat {
    /// MC `AbstractBoat.Status.IN_WATER`.
    pub const STATUS_IN_WATER: u8 = 0;
    /// MC `AbstractBoat.Status.UNDER_WATER`.
    pub const STATUS_UNDER_WATER: u8 = 1;
    /// MC `AbstractBoat.Status.UNDER_FLOWING_WATER`.
    pub const STATUS_UNDER_FLOWING_WATER: u8 = 2;
    /// MC `AbstractBoat.Status.ON_LAND`.
    pub const STATUS_ON_LAND: u8 = 3;
    /// MC `AbstractBoat.Status.IN_AIR`.
    pub const STATUS_IN_AIR: u8 = 4;

    pub fn new() -> Self {
        Boat {
            water_level: 0.0,
            paddle: 0,
            bubble_time: 0,
            yaw: 0.0,
            delta_rotation: 0.0,
            input_left: false,
            input_right: false,
            input_up: false,
            input_down: false,
            land_friction: 0.6,
            last_yd: 0.0,
            status: Self::STATUS_IN_AIR,
            old_status: Self::STATUS_IN_AIR,
            out_of_control_ticks: 0.0,
        }
    }
}

/// A minecart entity — mirrors MC `AbstractMinecart`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Minecart {
    /// Minecart type variant: 0=ride, 1=chest, 2=furnace, 3=tnt, 4=hopper.
    pub variant: u8,
    /// Whether the minecart is on rails (MC `AbstractMinecart.onRails`).
    pub on_rails: bool,
    /// MC `AbstractMinecart.activateMinecart` flag — set by a powered
    /// activator rail. In MC a TNT minecart primes its fuse on activation;
    /// the engine has no TNT-cart fuse, so the flag is stored for future
    /// wiring (the hopper-cart item-transfer branch is equally dormant).
    pub activated: bool,
}

impl Minecart {
    pub fn new(variant: u8) -> Self {
        Minecart { variant, on_rails: false, activated: false }
    }
}

/// The type of entity — maps to Minecraft's entity type registry
/// (MC 1.21.11 `EntityType` registration order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum EntityType {
    AcaciaBoat,
    AcaciaChestBoat,
    Allay,
    AreaEffectCloud,
    Armadillo,
    ArmorStand,
    Arrow,
    Axolotl,
    BambooChestRaft,
    BambooRaft,
    Bat,
    Bee,
    BirchBoat,
    BirchChestBoat,
    Blaze,
    BlockDisplay,
    Bogged,
    Breeze,
    BreezeWindCharge,
    Camel,
    CamelHusk,
    Cat,
    CaveSpider,
    CherryBoat,
    CherryChestBoat,
    ChestMinecart,
    Chicken,
    Cod,
    CopperGolem,
    CommandBlockMinecart,
    Cow,
    Creaking,
    Creeper,
    DarkOakBoat,
    DarkOakChestBoat,
    Dolphin,
    Donkey,
    DragonFireball,
    Drowned,
    Egg,
    ElderGuardian,
    Enderman,
    Endermite,
    EnderDragon,
    EnderPearl,
    EndCrystal,
    Evoker,
    EvokerFangs,
    ExperienceBottle,
    ExperienceOrb,
    EyeOfEnder,
    FallingBlock,
    Fireball,
    FireworkRocket,
    Fox,
    Frog,
    FurnaceMinecart,
    Ghast,
    HappyGhast,
    Giant,
    GlowItemFrame,
    GlowSquid,
    Goat,
    Guardian,
    Hoglin,
    HopperMinecart,
    Horse,
    Husk,
    Illusioner,
    Interaction,
    IronGolem,
    Item,
    ItemDisplay,
    ItemFrame,
    JungleBoat,
    JungleChestBoat,
    LeashKnot,
    LightningBolt,
    Llama,
    LlamaSpit,
    MagmaCube,
    MangroveBoat,
    MangroveChestBoat,
    Mannequin,
    Marker,
    Minecart,
    Mooshroom,
    Mule,
    Nautilus,
    OakBoat,
    OakChestBoat,
    Ocelot,
    OminousItemSpawner,
    Painting,
    PaleOakBoat,
    PaleOakChestBoat,
    Panda,
    Parched,
    Parrot,
    Phantom,
    Pig,
    Piglin,
    PiglinBrute,
    Pillager,
    PolarBear,
    SplashPotion,
    LingeringPotion,
    Pufferfish,
    Rabbit,
    Ravager,
    Salmon,
    Sheep,
    Shulker,
    ShulkerBullet,
    Silverfish,
    Skeleton,
    SkeletonHorse,
    Slime,
    SmallFireball,
    Sniffer,
    Snowball,
    SnowGolem,
    SpawnerMinecart,
    SpectralArrow,
    Spider,
    SpruceBoat,
    SpruceChestBoat,
    Squid,
    Stray,
    Strider,
    Tadpole,
    TextDisplay,
    Tnt,
    TntMinecart,
    TraderLlama,
    Trident,
    TropicalFish,
    Turtle,
    Vex,
    Villager,
    Vindicator,
    WanderingTrader,
    Warden,
    WindCharge,
    Witch,
    Wither,
    WitherSkeleton,
    WitherSkull,
    Wolf,
    Zoglin,
    Zombie,
    ZombieHorse,
    ZombieNautilus,
    ZombieVillager,
    ZombifiedPiglin,
    Player,
    FishingBobber,
}

impl EntityType {
    /// MC `#minecraft:undead` entity type tag — drives inverted heal/harm
    /// effect semantics. Delegates to `mob_defs().undead`, which mirrors the
    /// vanilla `undead.json` tag (skeletons + zombies subtags, wither, phantom).
    pub fn is_undead(self) -> bool {
        mob_defs::mob_def(self).map(|d| d.undead).unwrap_or(false)
    }

    /// MC registry id (`EntityType.getKey`) in `minecraft:` form.
    pub fn id(self) -> &'static str {
        use EntityType::*;
        match self {
            AcaciaBoat => "minecraft:acacia_boat",
            AcaciaChestBoat => "minecraft:acacia_chest_boat",
            Allay => "minecraft:allay",
            AreaEffectCloud => "minecraft:area_effect_cloud",
            Armadillo => "minecraft:armadillo",
            ArmorStand => "minecraft:armor_stand",
            Arrow => "minecraft:arrow",
            Axolotl => "minecraft:axolotl",
            BambooChestRaft => "minecraft:bamboo_chest_raft",
            BambooRaft => "minecraft:bamboo_raft",
            Bat => "minecraft:bat",
            Bee => "minecraft:bee",
            BirchBoat => "minecraft:birch_boat",
            BirchChestBoat => "minecraft:birch_chest_boat",
            Blaze => "minecraft:blaze",
            BlockDisplay => "minecraft:block_display",
            Bogged => "minecraft:bogged",
            Breeze => "minecraft:breeze",
            BreezeWindCharge => "minecraft:breeze_wind_charge",
            Camel => "minecraft:camel",
            CamelHusk => "minecraft:camel_husk",
            Cat => "minecraft:cat",
            CaveSpider => "minecraft:cave_spider",
            CherryBoat => "minecraft:cherry_boat",
            CherryChestBoat => "minecraft:cherry_chest_boat",
            ChestMinecart => "minecraft:chest_minecart",
            Chicken => "minecraft:chicken",
            Cod => "minecraft:cod",
            CopperGolem => "minecraft:copper_golem",
            CommandBlockMinecart => "minecraft:command_block_minecart",
            Cow => "minecraft:cow",
            Creaking => "minecraft:creaking",
            Creeper => "minecraft:creeper",
            DarkOakBoat => "minecraft:dark_oak_boat",
            DarkOakChestBoat => "minecraft:dark_oak_chest_boat",
            Dolphin => "minecraft:dolphin",
            Donkey => "minecraft:donkey",
            DragonFireball => "minecraft:dragon_fireball",
            Drowned => "minecraft:drowned",
            Egg => "minecraft:egg",
            ElderGuardian => "minecraft:elder_guardian",
            Enderman => "minecraft:enderman",
            Endermite => "minecraft:endermite",
            EnderDragon => "minecraft:ender_dragon",
            EnderPearl => "minecraft:ender_pearl",
            EndCrystal => "minecraft:end_crystal",
            Evoker => "minecraft:evoker",
            EvokerFangs => "minecraft:evoker_fangs",
            ExperienceBottle => "minecraft:experience_bottle",
            ExperienceOrb => "minecraft:experience_orb",
            EyeOfEnder => "minecraft:eye_of_ender",
            FallingBlock => "minecraft:falling_block",
            Fireball => "minecraft:fireball",
            FireworkRocket => "minecraft:firework_rocket",
            Fox => "minecraft:fox",
            Frog => "minecraft:frog",
            FurnaceMinecart => "minecraft:furnace_minecart",
            Ghast => "minecraft:ghast",
            HappyGhast => "minecraft:happy_ghast",
            Giant => "minecraft:giant",
            GlowItemFrame => "minecraft:glow_item_frame",
            GlowSquid => "minecraft:glow_squid",
            Goat => "minecraft:goat",
            Guardian => "minecraft:guardian",
            Hoglin => "minecraft:hoglin",
            HopperMinecart => "minecraft:hopper_minecart",
            Horse => "minecraft:horse",
            Husk => "minecraft:husk",
            Illusioner => "minecraft:illusioner",
            Interaction => "minecraft:interaction",
            IronGolem => "minecraft:iron_golem",
            Item => "minecraft:item",
            ItemDisplay => "minecraft:item_display",
            ItemFrame => "minecraft:item_frame",
            JungleBoat => "minecraft:jungle_boat",
            JungleChestBoat => "minecraft:jungle_chest_boat",
            LeashKnot => "minecraft:leash_knot",
            LightningBolt => "minecraft:lightning_bolt",
            Llama => "minecraft:llama",
            LlamaSpit => "minecraft:llama_spit",
            MagmaCube => "minecraft:magma_cube",
            MangroveBoat => "minecraft:mangrove_boat",
            MangroveChestBoat => "minecraft:mangrove_chest_boat",
            Mannequin => "minecraft:mannequin",
            Marker => "minecraft:marker",
            Minecart => "minecraft:minecart",
            Mooshroom => "minecraft:mooshroom",
            Mule => "minecraft:mule",
            Nautilus => "minecraft:nautilus",
            OakBoat => "minecraft:oak_boat",
            OakChestBoat => "minecraft:oak_chest_boat",
            Ocelot => "minecraft:ocelot",
            OminousItemSpawner => "minecraft:ominous_item_spawner",
            Painting => "minecraft:painting",
            PaleOakBoat => "minecraft:pale_oak_boat",
            PaleOakChestBoat => "minecraft:pale_oak_chest_boat",
            Panda => "minecraft:panda",
            Parched => "minecraft:parched",
            Parrot => "minecraft:parrot",
            Phantom => "minecraft:phantom",
            Pig => "minecraft:pig",
            Piglin => "minecraft:piglin",
            PiglinBrute => "minecraft:piglin_brute",
            Pillager => "minecraft:pillager",
            PolarBear => "minecraft:polar_bear",
            SplashPotion => "minecraft:splash_potion",
            LingeringPotion => "minecraft:lingering_potion",
            Pufferfish => "minecraft:pufferfish",
            Rabbit => "minecraft:rabbit",
            Ravager => "minecraft:ravager",
            Salmon => "minecraft:salmon",
            Sheep => "minecraft:sheep",
            Shulker => "minecraft:shulker",
            ShulkerBullet => "minecraft:shulker_bullet",
            Silverfish => "minecraft:silverfish",
            Skeleton => "minecraft:skeleton",
            SkeletonHorse => "minecraft:skeleton_horse",
            Slime => "minecraft:slime",
            SmallFireball => "minecraft:small_fireball",
            Sniffer => "minecraft:sniffer",
            Snowball => "minecraft:snowball",
            SnowGolem => "minecraft:snow_golem",
            SpawnerMinecart => "minecraft:spawner_minecart",
            SpectralArrow => "minecraft:spectral_arrow",
            Spider => "minecraft:spider",
            SpruceBoat => "minecraft:spruce_boat",
            SpruceChestBoat => "minecraft:spruce_chest_boat",
            Squid => "minecraft:squid",
            Stray => "minecraft:stray",
            Strider => "minecraft:strider",
            Tadpole => "minecraft:tadpole",
            TextDisplay => "minecraft:text_display",
            Tnt => "minecraft:tnt",
            TntMinecart => "minecraft:tnt_minecart",
            TraderLlama => "minecraft:trader_llama",
            Trident => "minecraft:trident",
            TropicalFish => "minecraft:tropical_fish",
            Turtle => "minecraft:turtle",
            Vex => "minecraft:vex",
            Villager => "minecraft:villager",
            Vindicator => "minecraft:vindicator",
            WanderingTrader => "minecraft:wandering_trader",
            Warden => "minecraft:warden",
            WindCharge => "minecraft:wind_charge",
            Witch => "minecraft:witch",
            Wither => "minecraft:wither",
            WitherSkeleton => "minecraft:wither_skeleton",
            WitherSkull => "minecraft:wither_skull",
            Wolf => "minecraft:wolf",
            Zoglin => "minecraft:zoglin",
            Zombie => "minecraft:zombie",
            ZombieHorse => "minecraft:zombie_horse",
            ZombieNautilus => "minecraft:zombie_nautilus",
            ZombieVillager => "minecraft:zombie_villager",
            ZombifiedPiglin => "minecraft:zombified_piglin",
            Player => "minecraft:player",
            FishingBobber => "minecraft:fishing_bobber",
        }
    }

    /// Parse an MC registry id (with or without the `minecraft:` prefix).
    pub fn from_id(id: &str) -> Option<EntityType> {
        let id = id.strip_prefix("minecraft:").unwrap_or(id);
        let mut lo: String = String::with_capacity(id.len());
        for c in id.chars() {
            lo.push(c.to_ascii_lowercase());
        }
        Some(match lo.as_str() {
            "acacia_boat" => EntityType::AcaciaBoat,
            "acacia_chest_boat" => EntityType::AcaciaChestBoat,
            "allay" => EntityType::Allay,
            "area_effect_cloud" => EntityType::AreaEffectCloud,
            "armadillo" => EntityType::Armadillo,
            "armor_stand" => EntityType::ArmorStand,
            "arrow" => EntityType::Arrow,
            "axolotl" => EntityType::Axolotl,
            "bamboo_chest_raft" => EntityType::BambooChestRaft,
            "bamboo_raft" => EntityType::BambooRaft,
            "bat" => EntityType::Bat,
            "bee" => EntityType::Bee,
            "birch_boat" => EntityType::BirchBoat,
            "birch_chest_boat" => EntityType::BirchChestBoat,
            "blaze" => EntityType::Blaze,
            "block_display" => EntityType::BlockDisplay,
            "bogged" => EntityType::Bogged,
            "breeze" => EntityType::Breeze,
            "breeze_wind_charge" => EntityType::BreezeWindCharge,
            "camel" => EntityType::Camel,
            "camel_husk" => EntityType::CamelHusk,
            "cat" => EntityType::Cat,
            "cave_spider" => EntityType::CaveSpider,
            "cherry_boat" => EntityType::CherryBoat,
            "cherry_chest_boat" => EntityType::CherryChestBoat,
            "chest_minecart" => EntityType::ChestMinecart,
            "chicken" => EntityType::Chicken,
            "cod" => EntityType::Cod,
            "copper_golem" => EntityType::CopperGolem,
            "command_block_minecart" => EntityType::CommandBlockMinecart,
            "cow" => EntityType::Cow,
            "creaking" => EntityType::Creaking,
            "creeper" => EntityType::Creeper,
            "dark_oak_boat" => EntityType::DarkOakBoat,
            "dark_oak_chest_boat" => EntityType::DarkOakChestBoat,
            "dolphin" => EntityType::Dolphin,
            "donkey" => EntityType::Donkey,
            "dragon_fireball" => EntityType::DragonFireball,
            "drowned" => EntityType::Drowned,
            "egg" => EntityType::Egg,
            "elder_guardian" => EntityType::ElderGuardian,
            "enderman" => EntityType::Enderman,
            "endermite" => EntityType::Endermite,
            "ender_dragon" => EntityType::EnderDragon,
            "ender_pearl" => EntityType::EnderPearl,
            "end_crystal" => EntityType::EndCrystal,
            "evoker" => EntityType::Evoker,
            "evoker_fangs" => EntityType::EvokerFangs,
            "experience_bottle" => EntityType::ExperienceBottle,
            "experience_orb" => EntityType::ExperienceOrb,
            "eye_of_ender" => EntityType::EyeOfEnder,
            "falling_block" => EntityType::FallingBlock,
            "fireball" => EntityType::Fireball,
            "firework_rocket" => EntityType::FireworkRocket,
            "fox" => EntityType::Fox,
            "frog" => EntityType::Frog,
            "furnace_minecart" => EntityType::FurnaceMinecart,
            "ghast" => EntityType::Ghast,
            "happy_ghast" => EntityType::HappyGhast,
            "giant" => EntityType::Giant,
            "glow_item_frame" => EntityType::GlowItemFrame,
            "glow_squid" => EntityType::GlowSquid,
            "goat" => EntityType::Goat,
            "guardian" => EntityType::Guardian,
            "hoglin" => EntityType::Hoglin,
            "hopper_minecart" => EntityType::HopperMinecart,
            "horse" => EntityType::Horse,
            "husk" => EntityType::Husk,
            "illusioner" => EntityType::Illusioner,
            "interaction" => EntityType::Interaction,
            "iron_golem" => EntityType::IronGolem,
            "item" => EntityType::Item,
            "item_display" => EntityType::ItemDisplay,
            "item_frame" => EntityType::ItemFrame,
            "jungle_boat" => EntityType::JungleBoat,
            "jungle_chest_boat" => EntityType::JungleChestBoat,
            "leash_knot" => EntityType::LeashKnot,
            "lightning_bolt" => EntityType::LightningBolt,
            "llama" => EntityType::Llama,
            "llama_spit" => EntityType::LlamaSpit,
            "magma_cube" => EntityType::MagmaCube,
            "mangrove_boat" => EntityType::MangroveBoat,
            "mangrove_chest_boat" => EntityType::MangroveChestBoat,
            "mannequin" => EntityType::Mannequin,
            "marker" => EntityType::Marker,
            "minecart" => EntityType::Minecart,
            "mooshroom" => EntityType::Mooshroom,
            "mule" => EntityType::Mule,
            "nautilus" => EntityType::Nautilus,
            "oak_boat" => EntityType::OakBoat,
            "oak_chest_boat" => EntityType::OakChestBoat,
            "ocelot" => EntityType::Ocelot,
            "ominous_item_spawner" => EntityType::OminousItemSpawner,
            "painting" => EntityType::Painting,
            "pale_oak_boat" => EntityType::PaleOakBoat,
            "pale_oak_chest_boat" => EntityType::PaleOakChestBoat,
            "panda" => EntityType::Panda,
            "parched" => EntityType::Parched,
            "parrot" => EntityType::Parrot,
            "phantom" => EntityType::Phantom,
            "pig" => EntityType::Pig,
            "piglin" => EntityType::Piglin,
            "piglin_brute" => EntityType::PiglinBrute,
            "pillager" => EntityType::Pillager,
            "polar_bear" => EntityType::PolarBear,
            "splash_potion" => EntityType::SplashPotion,
            "lingering_potion" => EntityType::LingeringPotion,
            "pufferfish" => EntityType::Pufferfish,
            "rabbit" => EntityType::Rabbit,
            "ravager" => EntityType::Ravager,
            "salmon" => EntityType::Salmon,
            "sheep" => EntityType::Sheep,
            "shulker" => EntityType::Shulker,
            "shulker_bullet" => EntityType::ShulkerBullet,
            "silverfish" => EntityType::Silverfish,
            "skeleton" => EntityType::Skeleton,
            "skeleton_horse" => EntityType::SkeletonHorse,
            "slime" => EntityType::Slime,
            "small_fireball" => EntityType::SmallFireball,
            "sniffer" => EntityType::Sniffer,
            "snowball" => EntityType::Snowball,
            "snow_golem" => EntityType::SnowGolem,
            "spawner_minecart" => EntityType::SpawnerMinecart,
            "spectral_arrow" => EntityType::SpectralArrow,
            "spider" => EntityType::Spider,
            "spruce_boat" => EntityType::SpruceBoat,
            "spruce_chest_boat" => EntityType::SpruceChestBoat,
            "squid" => EntityType::Squid,
            "stray" => EntityType::Stray,
            "strider" => EntityType::Strider,
            "tadpole" => EntityType::Tadpole,
            "text_display" => EntityType::TextDisplay,
            "tnt" => EntityType::Tnt,
            "tnt_minecart" => EntityType::TntMinecart,
            "trader_llama" => EntityType::TraderLlama,
            "trident" => EntityType::Trident,
            "tropical_fish" => EntityType::TropicalFish,
            "turtle" => EntityType::Turtle,
            "vex" => EntityType::Vex,
            "villager" => EntityType::Villager,
            "vindicator" => EntityType::Vindicator,
            "wandering_trader" => EntityType::WanderingTrader,
            "warden" => EntityType::Warden,
            "wind_charge" => EntityType::WindCharge,
            "witch" => EntityType::Witch,
            "wither" => EntityType::Wither,
            "wither_skeleton" => EntityType::WitherSkeleton,
            "wither_skull" => EntityType::WitherSkull,
            "wolf" => EntityType::Wolf,
            "zoglin" => EntityType::Zoglin,
            "zombie" => EntityType::Zombie,
            "zombie_horse" => EntityType::ZombieHorse,
            "zombie_nautilus" => EntityType::ZombieNautilus,
            "zombie_villager" => EntityType::ZombieVillager,
            "zombified_piglin" => EntityType::ZombifiedPiglin,
            "player" => EntityType::Player,
            "fishing_bobber" => EntityType::FishingBobber,
            _ => return None,
        })
    }

    /// MC `EntityType.getCategory()` — the spawn-cap group of this type.
    pub fn category(self) -> MobCategory {
        match self.id() {
            "minecraft:acacia_boat" => MobCategory::Misc,
            "minecraft:acacia_chest_boat" => MobCategory::Misc,
            "minecraft:allay" => MobCategory::Creature,
            "minecraft:area_effect_cloud" => MobCategory::Misc,
            "minecraft:armadillo" => MobCategory::Creature,
            "minecraft:armor_stand" => MobCategory::Misc,
            "minecraft:arrow" => MobCategory::Misc,
            "minecraft:axolotl" => MobCategory::Axolotls,
            "minecraft:bamboo_chest_raft" => MobCategory::Misc,
            "minecraft:bamboo_raft" => MobCategory::Misc,
            "minecraft:bat" => MobCategory::Ambient,
            "minecraft:bee" => MobCategory::Creature,
            "minecraft:birch_boat" => MobCategory::Misc,
            "minecraft:birch_chest_boat" => MobCategory::Misc,
            "minecraft:blaze" => MobCategory::Monster,
            "minecraft:block_display" => MobCategory::Misc,
            "minecraft:bogged" => MobCategory::Monster,
            "minecraft:breeze" => MobCategory::Monster,
            "minecraft:breeze_wind_charge" => MobCategory::Misc,
            "minecraft:camel" => MobCategory::Creature,
            "minecraft:camel_husk" => MobCategory::Monster,
            "minecraft:cat" => MobCategory::Creature,
            "minecraft:cave_spider" => MobCategory::Monster,
            "minecraft:cherry_boat" => MobCategory::Misc,
            "minecraft:cherry_chest_boat" => MobCategory::Misc,
            "minecraft:chest_minecart" => MobCategory::Misc,
            "minecraft:chicken" => MobCategory::Creature,
            "minecraft:cod" => MobCategory::WaterAmbient,
            "minecraft:command_block_minecart" => MobCategory::Misc,
            "minecraft:copper_golem" => MobCategory::Misc,
            "minecraft:cow" => MobCategory::Creature,
            "minecraft:creaking" => MobCategory::Monster,
            "minecraft:creeper" => MobCategory::Monster,
            "minecraft:dark_oak_boat" => MobCategory::Misc,
            "minecraft:dark_oak_chest_boat" => MobCategory::Misc,
            "minecraft:dolphin" => MobCategory::WaterCreature,
            "minecraft:donkey" => MobCategory::Creature,
            "minecraft:dragon_fireball" => MobCategory::Misc,
            "minecraft:drowned" => MobCategory::Monster,
            "minecraft:egg" => MobCategory::Misc,
            "minecraft:elder_guardian" => MobCategory::Monster,
            "minecraft:end_crystal" => MobCategory::Misc,
            "minecraft:ender_dragon" => MobCategory::Monster,
            "minecraft:ender_pearl" => MobCategory::Misc,
            "minecraft:enderman" => MobCategory::Monster,
            "minecraft:endermite" => MobCategory::Monster,
            "minecraft:evoker" => MobCategory::Monster,
            "minecraft:evoker_fangs" => MobCategory::Misc,
            "minecraft:experience_bottle" => MobCategory::Misc,
            "minecraft:experience_orb" => MobCategory::Misc,
            "minecraft:eye_of_ender" => MobCategory::Misc,
            "minecraft:falling_block" => MobCategory::Misc,
            "minecraft:fireball" => MobCategory::Misc,
            "minecraft:firework_rocket" => MobCategory::Misc,
            "minecraft:fishing_bobber" => MobCategory::Misc,
            "minecraft:fox" => MobCategory::Creature,
            "minecraft:frog" => MobCategory::Creature,
            "minecraft:furnace_minecart" => MobCategory::Misc,
            "minecraft:ghast" => MobCategory::Monster,
            "minecraft:giant" => MobCategory::Monster,
            "minecraft:glow_item_frame" => MobCategory::Misc,
            "minecraft:glow_squid" => MobCategory::UndergroundWaterCreature,
            "minecraft:goat" => MobCategory::Creature,
            "minecraft:guardian" => MobCategory::Monster,
            "minecraft:happy_ghast" => MobCategory::Creature,
            "minecraft:hoglin" => MobCategory::Monster,
            "minecraft:hopper_minecart" => MobCategory::Misc,
            "minecraft:horse" => MobCategory::Creature,
            "minecraft:husk" => MobCategory::Monster,
            "minecraft:illusioner" => MobCategory::Monster,
            "minecraft:interaction" => MobCategory::Misc,
            "minecraft:iron_golem" => MobCategory::Misc,
            "minecraft:item" => MobCategory::Misc,
            "minecraft:item_display" => MobCategory::Misc,
            "minecraft:item_frame" => MobCategory::Misc,
            "minecraft:jungle_boat" => MobCategory::Misc,
            "minecraft:jungle_chest_boat" => MobCategory::Misc,
            "minecraft:leash_knot" => MobCategory::Misc,
            "minecraft:lightning_bolt" => MobCategory::Misc,
            "minecraft:lingering_potion" => MobCategory::Misc,
            "minecraft:llama" => MobCategory::Creature,
            "minecraft:llama_spit" => MobCategory::Misc,
            "minecraft:magma_cube" => MobCategory::Monster,
            "minecraft:mangrove_boat" => MobCategory::Misc,
            "minecraft:mangrove_chest_boat" => MobCategory::Misc,
            "minecraft:mannequin" => MobCategory::Misc,
            "minecraft:marker" => MobCategory::Misc,
            "minecraft:minecart" => MobCategory::Misc,
            "minecraft:mooshroom" => MobCategory::Creature,
            "minecraft:mule" => MobCategory::Creature,
            "minecraft:nautilus" => MobCategory::WaterCreature,
            "minecraft:oak_boat" => MobCategory::Misc,
            "minecraft:oak_chest_boat" => MobCategory::Misc,
            "minecraft:ocelot" => MobCategory::Creature,
            "minecraft:ominous_item_spawner" => MobCategory::Misc,
            "minecraft:painting" => MobCategory::Misc,
            "minecraft:pale_oak_boat" => MobCategory::Misc,
            "minecraft:pale_oak_chest_boat" => MobCategory::Misc,
            "minecraft:panda" => MobCategory::Creature,
            "minecraft:parched" => MobCategory::Monster,
            "minecraft:parrot" => MobCategory::Creature,
            "minecraft:phantom" => MobCategory::Monster,
            "minecraft:pig" => MobCategory::Creature,
            "minecraft:piglin" => MobCategory::Monster,
            "minecraft:piglin_brute" => MobCategory::Monster,
            "minecraft:pillager" => MobCategory::Monster,
            "minecraft:player" => MobCategory::Misc,
            "minecraft:polar_bear" => MobCategory::Creature,
            "minecraft:pufferfish" => MobCategory::WaterAmbient,
            "minecraft:rabbit" => MobCategory::Creature,
            "minecraft:ravager" => MobCategory::Monster,
            "minecraft:salmon" => MobCategory::WaterAmbient,
            "minecraft:sheep" => MobCategory::Creature,
            "minecraft:shulker" => MobCategory::Monster,
            "minecraft:shulker_bullet" => MobCategory::Misc,
            "minecraft:silverfish" => MobCategory::Monster,
            "minecraft:skeleton" => MobCategory::Monster,
            "minecraft:skeleton_horse" => MobCategory::Creature,
            "minecraft:slime" => MobCategory::Monster,
            "minecraft:small_fireball" => MobCategory::Misc,
            "minecraft:sniffer" => MobCategory::Creature,
            "minecraft:snow_golem" => MobCategory::Misc,
            "minecraft:snowball" => MobCategory::Misc,
            "minecraft:spawner_minecart" => MobCategory::Misc,
            "minecraft:spectral_arrow" => MobCategory::Misc,
            "minecraft:spider" => MobCategory::Monster,
            "minecraft:splash_potion" => MobCategory::Misc,
            "minecraft:spruce_boat" => MobCategory::Misc,
            "minecraft:spruce_chest_boat" => MobCategory::Misc,
            "minecraft:squid" => MobCategory::WaterCreature,
            "minecraft:stray" => MobCategory::Monster,
            "minecraft:strider" => MobCategory::Creature,
            "minecraft:tadpole" => MobCategory::Creature,
            "minecraft:text_display" => MobCategory::Misc,
            "minecraft:tnt" => MobCategory::Misc,
            "minecraft:tnt_minecart" => MobCategory::Misc,
            "minecraft:trader_llama" => MobCategory::Creature,
            "minecraft:trident" => MobCategory::Misc,
            "minecraft:tropical_fish" => MobCategory::WaterAmbient,
            "minecraft:turtle" => MobCategory::Creature,
            "minecraft:vex" => MobCategory::Monster,
            "minecraft:villager" => MobCategory::Misc,
            "minecraft:vindicator" => MobCategory::Monster,
            "minecraft:wandering_trader" => MobCategory::Creature,
            "minecraft:warden" => MobCategory::Monster,
            "minecraft:wind_charge" => MobCategory::Misc,
            "minecraft:witch" => MobCategory::Monster,
            "minecraft:wither" => MobCategory::Monster,
            "minecraft:wither_skeleton" => MobCategory::Monster,
            "minecraft:wither_skull" => MobCategory::Misc,
            "minecraft:wolf" => MobCategory::Creature,
            "minecraft:zoglin" => MobCategory::Monster,
            "minecraft:zombie" => MobCategory::Monster,
            "minecraft:zombie_horse" => MobCategory::Monster,
            "minecraft:zombie_nautilus" => MobCategory::Monster,
            "minecraft:zombie_villager" => MobCategory::Monster,
            "minecraft:zombified_piglin" => MobCategory::Monster,
            _ => MobCategory::Misc,
        }
    }

    /// All entity types in MC registration order.
    pub fn all() -> &'static [EntityType] {
        use EntityType::*;
        &[
            AcaciaBoat, AcaciaChestBoat, Allay, AreaEffectCloud, Armadillo, ArmorStand, Arrow,
            Axolotl, BambooChestRaft, BambooRaft, Bat, Bee, BirchBoat, BirchChestBoat, Blaze,
            BlockDisplay, Bogged, Breeze, BreezeWindCharge, Camel, CamelHusk, Cat, CaveSpider,
            CherryBoat, CherryChestBoat, ChestMinecart, Chicken, Cod, CopperGolem,
            CommandBlockMinecart, Cow, Creaking, Creeper, DarkOakBoat, DarkOakChestBoat, Dolphin,
            Donkey, DragonFireball, Drowned, Egg, ElderGuardian, Enderman, Endermite, EnderDragon,
            EnderPearl, EndCrystal, Evoker, EvokerFangs, ExperienceBottle, ExperienceOrb,
            EyeOfEnder, FallingBlock, Fireball, FireworkRocket, Fox, Frog, FurnaceMinecart, Ghast,
            HappyGhast, Giant, GlowItemFrame, GlowSquid, Goat, Guardian, Hoglin, HopperMinecart,
            Horse, Husk, Illusioner, Interaction, IronGolem, Item, ItemDisplay, ItemFrame,
            JungleBoat, JungleChestBoat, LeashKnot, LightningBolt, Llama, LlamaSpit, MagmaCube,
            MangroveBoat, MangroveChestBoat, Mannequin, Marker, Minecart, Mooshroom, Mule,
            Nautilus, OakBoat, OakChestBoat, Ocelot, OminousItemSpawner, Painting, PaleOakBoat,
            PaleOakChestBoat, Panda, Parched, Parrot, Phantom, Pig, Piglin, PiglinBrute, Pillager,
            PolarBear, SplashPotion, LingeringPotion, Pufferfish, Rabbit, Ravager, Salmon, Sheep,
            Shulker, ShulkerBullet, Silverfish, Skeleton, SkeletonHorse, Slime, SmallFireball,
            Sniffer, Snowball, SnowGolem, SpawnerMinecart, SpectralArrow, Spider, SpruceBoat,
            SpruceChestBoat, Squid, Stray, Strider, Tadpole, TextDisplay, Tnt, TntMinecart,
            TraderLlama, Trident, TropicalFish, Turtle, Vex, Villager, Vindicator, WanderingTrader,
            Warden, WindCharge, Witch, Wither, WitherSkeleton, WitherSkull, Wolf, Zoglin, Zombie,
            ZombieHorse, ZombieNautilus, ZombieVillager, ZombifiedPiglin, Player, FishingBobber,
        ]
    }

    /// Whether this type is a flying projectile — entities that carry the
    /// `Arrow` component and are ticked by `tick_arrows` for collision,
    /// lifetime, and impact logic.
    pub fn is_projectile(self) -> bool {
        use EntityType::*;
        matches!(
            self,
            Arrow
                | SpectralArrow
                | Trident
                | Snowball
                | Egg
                | EnderPearl
                | ExperienceBottle
                | EyeOfEnder
                | SplashPotion
                | LingeringPotion
                | Fireball
                | SmallFireball
                | DragonFireball
                | WitherSkull
                | WindCharge
                | BreezeWindCharge
                | LlamaSpit
                | ShulkerBullet
                | FireworkRocket
                | FishingBobber
        )
    }

    pub fn is_boat(self) -> bool {
        use EntityType::*;
        matches!(
            self,
            OakBoat | SpruceBoat | BirchBoat | JungleBoat
                | AcaciaBoat | DarkOakBoat | MangroveBoat | CherryBoat
                | PaleOakBoat | BambooRaft
                | OakChestBoat | SpruceChestBoat | BirchChestBoat
                | JungleChestBoat | AcaciaChestBoat | DarkOakChestBoat
                | MangroveChestBoat | CherryChestBoat | PaleOakChestBoat
                | BambooChestRaft
        )
    }

    pub fn is_minecart(self) -> bool {
        use EntityType::*;
        matches!(
            self,
            Minecart | ChestMinecart | FurnaceMinecart | TntMinecart
                | HopperMinecart | SpawnerMinecart | CommandBlockMinecart
        )
    }
}

/// Tag component: entity is on the ground (used for jump/damage logic).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnGround(pub bool);

/// Tag component: spider is clinging to a wall (MC `Spider.setClimbing` /
/// `onClimbable` — set from `horizontalCollision`, cancels gravity/fall).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Climbing(pub bool);

/// Tag component: entity is marked for removal at end of tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MarkedForRemoval;

/// The player entity — singleton component.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Player;

// ── World ────────────────────────────────────────────────────────────────

/// Convenience methods on `World` for component operations.
impl World {
    /// Spawn an entity with the given components. Returns the new entity ID.
    pub fn spawn(&mut self, components: impl IntoComponents) -> Entity {
        components.into_components(self)
    }

    /// Mark an entity for removal. It will be despawned at end of tick.
    pub fn despawn(&mut self, entity: Entity) {
        self.insert(entity, MarkedForRemoval);
    }
}

/// Helper trait so callers can write `world.spawn((Position::new(...), Health::new(20.0)))`.
pub trait IntoComponents {
    fn into_components(self, world: &mut World) -> Entity;
}

// Implement for tuples up to 6 components.
macro_rules! impl_into_components {
    ($($T:ident),+) => {
        impl<$($T),+> IntoComponents for ($($T,)+)
        where
            $($T: 'static + Send + Sync,)+
        {
            fn into_components(self, world: &mut World) -> Entity {
                #[allow(non_snake_case)]
                let ($($T,)+) = self;
                let entity = world.create_entity();
                $(world.insert(entity, $T);)+
                entity
            }
        }
    };
}

impl_into_components!(A);
impl_into_components!(A, B);
impl_into_components!(A, B, C);
impl_into_components!(A, B, C, D);
impl_into_components!(A, B, C, D, E);
impl_into_components!(A, B, C, D, E, F);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_type_id_round_trip() {
        let all = EntityType::all();
        assert_eq!(all.len(), 157, "MC 1.21.11 registers 157 entity types");
        for t in all.iter().copied() {
            let id = t.id();
            assert!(id.starts_with("minecraft:"), "{t:?} id {id}");
            assert_eq!(EntityType::from_id(id), Some(t), "round trip {id}");
            assert_eq!(
                EntityType::from_id(id.strip_prefix("minecraft:").unwrap()),
                Some(t)
            );
        }
    }

    #[test]
    fn entity_type_undead_matches_mc_tag() {
        // MC `data/minecraft/tags/entity_type/undead.json` =
        // #skeletons + #zombies + wither + phantom.
        use EntityType::*;
        let undead: &[EntityType] = &[
            Skeleton,
            Stray,
            WitherSkeleton,
            SkeletonHorse,
            Bogged,
            Parched,
            Zombie,
            Husk,
            Drowned,
            ZombieHorse,
            ZombieVillager,
            ZombifiedPiglin,
            Zoglin,
            CamelHusk,
            ZombieNautilus,
            Wither,
            Phantom,
        ];
        for t in EntityType::all().iter().copied() {
            assert_eq!(
                t.is_undead(),
                undead.contains(&t),
                "undead membership for {t:?}"
            );
        }
    }

    #[test]
    fn entity_type_category_counts_match_mc() {
        use std::collections::HashMap;
        let mut counts: HashMap<&'static str, usize> = HashMap::new();
        for t in EntityType::all().iter().copied() {
            *counts.entry(t.category().name()).or_default() += 1;
        }
        // MC 1.21.11 EntityType registration categories.
        assert_eq!(counts["monster"], 44);
        assert_eq!(counts["creature"], 31);
        assert_eq!(counts["ambient"], 1);
        assert_eq!(counts["axolotls"], 1);
        assert_eq!(counts["underground_water_creature"], 1);
        assert_eq!(counts["water_creature"], 3);
        assert_eq!(counts["water_ambient"], 4);
        assert_eq!(counts["misc"], 72);
        assert_eq!(EntityType::from_id("minecraft:bogged"), Some(EntityType::Bogged));
        assert_eq!(EntityType::from_id("minecraft:not_a_mob"), None);
    }

    #[test]
    fn entity_generation_reuse_safety() {
        let a = Entity::new(0, 0);
        let b = Entity::new(0, 1);
        assert_ne!(a, b);
        assert_eq!(a.index(), 0);
        assert_eq!(a.generation(), 0);
        assert_eq!(b.generation(), 1);
    }

    #[test]
    fn spawn_and_query() {
        let mut world = World::new();
        let e = world.spawn((Position::new(1.0, 2.0, 3.0), Health::new(20.0)));
        assert_eq!(world.get::<Position>(e).map(|p| p.y), Some(2.0));
        assert_eq!(world.get::<Health>(e).map(|h| h.max), Some(20.0));
        assert!(world.get::<Velocity>(e).is_none());
    }

    #[test]
    fn remove_component() {
        let mut world = World::new();
        let e = world.spawn((Position::new(0.0, 0.0, 0.0), Health::new(10.0)));
        assert!(world.get::<Health>(e).is_some());
        world.remove::<Health>(e);
        assert!(world.get::<Health>(e).is_none());
        assert!(world.get::<Position>(e).is_some());
    }

    #[test]
    fn despawn_removes_all() {
        let mut world = World::new();
        let e = world.spawn((Position::new(0.0, 0.0, 0.0), Health::new(10.0)));
        world.despawn(e);
        world.maintain();
        assert!(world.get::<Position>(e).is_none());
    }

    #[test]
    fn query_iterates_entities() {
        let mut world = World::new();
        let e1 = world.spawn((Position::new(0.0, 0.0, 0.0), Health::new(10.0)));
        let e2 = world.spawn((Position::new(1.0, 1.0, 1.0), Velocity::new(0.0, -1.0, 0.0)));
        // Only e1 has Health.
        let mut count = 0;
        for (entity, health) in world.query::<Health>() {
            assert_eq!(entity, e1);
            assert_eq!(health.max, 10.0);
            count += 1;
        }
        assert_eq!(count, 1);
        // e2 has Velocity.
        let mut count = 0;
        for (entity, _vel) in world.query::<Velocity>() {
            assert_eq!(entity, e2);
            count += 1;
        }
        assert_eq!(count, 1);
    }

    #[test]
    fn query_multi_component() {
        let mut world = World::new();
        world.spawn((Position::new(0.0, 0.0, 0.0), Health::new(10.0), Velocity::new(1.0, 0.0, 0.0)));
        world.spawn((Position::new(1.0, 1.0, 1.0), Health::new(20.0)));
        // Query for entities with both Position AND Velocity.
        let mut count = 0;
        for (_entity, (pos, vel)) in world.query2::<Position, Velocity>() {
            assert_eq!(pos.x, 0.0);
            assert_eq!(vel.x, 1.0);
            count += 1;
        }
        assert_eq!(count, 1);
    }

    #[test]
    fn tamable_component_defaults() {
        // MC defaults: untamed (absent), collar red, temper 0/100, unsaddled.
        assert_eq!(Tamed::default().owner, None);
        assert!(!Tamed::default().sitting);
        assert_eq!(CollarColor::default().0, DyeColor::Red);
        let temper = HorseTemper::default();
        assert_eq!(temper.temper, 0);
        assert_eq!(temper.max_temper, 100);
    }

    #[test]
    fn tamable_components_roundtrip() {
        let mut world = World::new();
        let wolf = world.spawn((Position::new(0.0, 0.0, 0.0), Health::new(8.0)));
        assert!(world.get::<Tamed>(wolf).is_none());
        world.insert(wolf, CollarColor::default());
        world.insert(
            wolf,
            Tamed {
                owner: Some(wolf),
                sitting: true,
            },
        );
        world.insert(wolf, Saddled);
        let t = *world.get::<Tamed>(wolf).unwrap();
        assert_eq!(t.owner, Some(wolf));
        assert!(t.sitting);
        assert_eq!(world.get::<CollarColor>(wolf).unwrap().0, DyeColor::Red);
        assert!(world.get::<Saddled>(wolf).is_some());
        // Body armor with damage (wolf armor durability 64).
        world.insert(
            wolf,
            BodyArmor {
                item: metavox_core::item::ItemId::new("minecraft:wolf_armor"),
                damage: 64,
            },
        );
        let armor = world.get::<BodyArmor>(wolf).unwrap();
        assert_eq!(armor.damage, 64);
    }

    #[test]
    fn age_state_baby_and_tick() {
        let mut a = AgeState::default();
        assert!(!a.is_baby());
        a.set_baby(true);
        assert_eq!(a.age, AgeState::BABY_START_AGE);
        assert!(a.is_baby());
        // Babies age up one tick at a time.
        a.tick();
        assert_eq!(a.age, AgeState::BABY_START_AGE + 1);
        // Adults in breeding cooldown tick down.
        let mut c = AgeState { age: 6000, ..Default::default() };
        c.tick();
        assert_eq!(c.age, 5999);
    }

    #[test]
    fn age_state_age_up_forced() {
        // MC ageUp: age += seconds*20 clamped to <= 0; forced accumulates the
        // positive delta into forcedAge and restarts the particle timer.
        let mut a = AgeState { age: -100, ..Default::default() };
        a.age_up(1, true); // +20 → -80, delta +20 forced
        assert_eq!(a.age, -80);
        assert_eq!(a.forced_age, 20);
        assert_eq!(a.forced_age_timer, 40);
        // Overshoot clamps to 0 then snaps to forcedAge (MC pushes the baby
        // into positive age = breeding cooldown when overfed).
        let mut b = AgeState { age: -10, ..Default::default() };
        b.age_up(5, true);
        assert_eq!(b.forced_age, 10);
        assert_eq!(b.age, 10);
    }

    #[test]
    fn age_state_speed_up_feeding() {
        // MC getSpeedUpSecondsWhenFeeding(-age) = (age/20)*0.1.
        assert_eq!(AgeState::speed_up_seconds_when_feeding(24000), 120);
        assert_eq!(AgeState::speed_up_seconds_when_feeding(0), 0);
    }

    #[test]
    fn tadpole_age_ticks_up_to_frog() {
        // MC Tadpole.age starts at 0; ticksLeft = 24000 - age.
        let mut t = TadpoleAge(0);
        assert_eq!(t.ticks_left(), 24000);
        // One server tick (Tadpole.aiStep) ages +1.
        t.0 += 1;
        assert_eq!(t.0, 1);
        assert_eq!(t.ticks_left(), 23999);
    }

    #[test]
    fn tadpole_age_feed_matches_mc() {
        // Fresh tadpole: feed → ageUp(getSpeedUpSecondsWhenFeeding(24000))
        // = 120 seconds = +2400 ticks.
        let mut t = TadpoleAge(0);
        t.feed();
        assert_eq!(t.0, 2400);
        // Near-adult: ticksLeft = 1000 → 5 seconds = +100 ticks → 23100.
        let mut t2 = TadpoleAge(23000);
        t2.feed();
        assert_eq!(t2.0, 23100);
    }

    #[test]
    fn zombie_villager_state_default_not_converting() {
        let s = ZombieVillagerState::default();
        assert_eq!(s.conversion_time, -1);
        assert!(!s.is_converting());
        let c = ZombieVillagerState { conversion_time: 3600 };
        assert!(c.is_converting());
    }
}

    #[test]
    fn lingering_cloud_matches_thrown_lingering_potion() {
        // MC `ThrownLingeringPotion.onHitAsPotion` + `Items.java:1702`:
        // radius 3.0, radiusOnUse −0.5, duration 600, waitTime 10,
        // radiusPerTick −radius/duration, potionDurationScale 0.25.
        let cloud = AreaEffectCloud::lingering_with_effects(None, PotionKind::Poison.effects());
        assert_eq!(cloud.age, 0);
        assert_eq!(cloud.radius, 3.0);
        assert_eq!(cloud.wait_time, 10);
        assert_eq!(cloud.duration, 600);
        assert_eq!(cloud.reapplication_delay, 20);
        assert_eq!(cloud.radius_on_use, -0.5);
        assert!((cloud.radius_per_tick - (-3.0 / 600.0)).abs() < 1e-6);
        assert!((cloud.potion_duration_scale - 0.25).abs() < 1e-6);
        // Poison 900 ticks → floor(900×0.25) = 225 (clamped ≥ 1).
        assert_eq!(cloud.effects.len(), 1);
        assert_eq!(cloud.effects[0].effect, EffectType::Poison);
        assert_eq!(cloud.effects[0].duration, 225);
        assert_eq!(cloud.effects[0].amplifier, 0);
    }

    #[test]
    fn lingering_cloud_instant_effect_scales_duration_to_one() {
        // Harming is instant — scaled duration floor(1×0.25) = 0 → clamped to 1.
        let cloud = AreaEffectCloud::lingering_with_effects(None, PotionKind::Harming.effects());
        assert_eq!(cloud.effects[0].effect, EffectType::InstantDamage);
        assert_eq!(cloud.effects[0].duration, 1);
        assert_eq!(cloud.effects[0].amplifier, 0);
    }

    #[test]
    fn dragon_breath_cloud_matches_dragon_fireball() {
        // MC `DragonFireball.onHit` → `makeAreaOfEffectCloud`: INSTANT_DAMAGE
        // amplifier 1, radius 3, duration 600, radiusPerTick (7−3)/600, scale
        // 0.25, waitTime 20.
        let cloud = AreaEffectCloud::dragon_breath(None);
        assert_eq!(cloud.radius, 3.0);
        assert_eq!(cloud.duration, 600);
        assert_eq!(cloud.wait_time, 20);
        assert!((cloud.radius_per_tick - (4.0 / 600.0)).abs() < 1e-6);
        assert!((cloud.potion_duration_scale - 0.25).abs() < 1e-6);
        assert_eq!(cloud.effects.len(), 1);
        assert_eq!(cloud.effects[0].effect, EffectType::InstantDamage);
        assert_eq!(cloud.effects[0].amplifier, 1);
        assert_eq!(cloud.effects[0].duration, 1);
    }
