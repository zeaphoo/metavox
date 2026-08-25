//! MC Brain system — memories, sensors, and behavior scheduling.
//!
//! 1:1 port of the `net.minecraft.world.entity.ai` machinery:
//! - `Brain` / `Brain.Provider` (memory map, sensor map, behavior-by-priority
//!   tree, activity requirements/erasure, the four-phase tick)
//! - `MemoryModuleType` (all fields of `MemoryModuleType.java`)
//! - `MemoryStatus` (`VALUE_PRESENT` / `VALUE_ABSENT` / `REGISTERED`)
//! - `ExpirableValue` (`tick` decrements unless `Long.MAX_VALUE`; `hasExpired`
//!   is `timeToLive <= 0`)
//! - `Behavior` / `BehaviorControl` (entry conditions, duration roll
//!   `min + nextInt(max + 1 - min)`, `endTimestamp = gameTime + duration`,
//!   `timedOut(i) = i > endTimestamp`, default `canStillUse = false`)
//! - `Sensor` (scan-rate timing: `--timeToTick <= 0` → reset + `doTick`)
//! - `Activity` (26 registry values in registration order)
//!
//! The engine owns no world reference here: behaviors and sensors receive a
//! `&mut BrainMemories` (the memory map, owned by the `Brain`) plus a
//! caller-supplied `&mut dyn BrainContext` for world queries and deferred
//! actions. `Brain` is a component in the engine's ECS.

use crate::combat::{DamageSource, Difficulty};
use crate::persistence::JavaRandom;
use crate::{Entity, EntityType, JavaRandomLcg};
use metavox_core::item::ItemId;
use std::any::Any;
use std::collections::HashMap;

// ── MemoryStatus ─────────────────────────────────────────────────────────

/// MC `MemoryStatus` (ai/memory/MemoryStatus.java): the three memory checks a
/// behavior/activity can require.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryStatus {
    ValuePresent,
    ValueAbsent,
    Registered,
}

// ── Activity ─────────────────────────────────────────────────────────────

/// MC `Activity` (schedule/Activity.java) — the 26 registered activities in
/// registration order. The variant order here matches the registry order
/// (CORE = 0 … DIG = 25).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Activity {
    Core,
    Idle,
    Work,
    Play,
    Rest,
    Meet,
    Panic,
    Raid,
    PreRaid,
    Hide,
    Fight,
    Celebrate,
    AdmireItem,
    Avoid,
    Ride,
    PlayDead,
    LongJump,
    Ram,
    Tongue,
    Swim,
    LaySpawn,
    Sniff,
    Investigate,
    Roar,
    Emerge,
    Dig,
}

impl Activity {
    /// MC `Activity.getName()` — the registry id string.
    pub fn name(self) -> &'static str {
        match self {
            Activity::Core => "core",
            Activity::Idle => "idle",
            Activity::Work => "work",
            Activity::Play => "play",
            Activity::Rest => "rest",
            Activity::Meet => "meet",
            Activity::Panic => "panic",
            Activity::Raid => "raid",
            Activity::PreRaid => "pre_raid",
            Activity::Hide => "hide",
            Activity::Fight => "fight",
            Activity::Celebrate => "celebrate",
            Activity::AdmireItem => "admire_item",
            Activity::Avoid => "avoid",
            Activity::Ride => "ride",
            Activity::PlayDead => "play_dead",
            Activity::LongJump => "long_jump",
            Activity::Ram => "ram",
            Activity::Tongue => "tongue",
            Activity::Swim => "swim",
            Activity::LaySpawn => "lay_spawn",
            Activity::Sniff => "sniff",
            Activity::Investigate => "investigate",
            Activity::Roar => "roar",
            Activity::Emerge => "emerge",
            Activity::Dig => "dig",
        }
    }
}

// ── MemoryModuleType ─────────────────────────────────────────────────────

/// MC `MemoryModuleType` (ai/memory/MemoryModuleType.java) — every field in
/// registration order, renamed to Rust snake_case. The variant order matches
/// the registry order exactly (DUMMY = 0 … BREEZE_LEAVING_WATER = 139).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryModuleType {
    Dummy,
    Home,
    JobSite,
    PotentialJobSite,
    MeetingPoint,
    SecondaryJobSite,
    NearestLivingEntities,
    NearestVisibleLivingEntities,
    VisibleVillagerBabies,
    NearestPlayers,
    NearestVisiblePlayer,
    NearestVisibleAttackablePlayer,
    NearestVisibleAttackablePlayers,
    WalkTarget,
    LookTarget,
    AttackTarget,
    AttackCoolingDown,
    InteractionTarget,
    BreedTarget,
    RideTarget,
    Path,
    InteractableDoors,
    DoorsToClose,
    NearestBed,
    HurtBy,
    HurtByEntity,
    AvoidTarget,
    NearestHostile,
    NearestAttackable,
    HidingPlace,
    HeardBellTime,
    CantReachWalkTargetSince,
    GolemDetectedRecently,
    DangerDetectedRecently,
    LastSlept,
    LastWoken,
    LastWorkedAtPoi,
    NearestVisibleAdult,
    NearestVisibleWantedItem,
    NearestVisibleNemesis,
    PlayDeadTicks,
    TemptingPlayer,
    TemptationCooldownTicks,
    GazeCooldownTicks,
    IsTempted,
    LongJumpCooldownTicks,
    LongJumpMidJump,
    HasHuntingCooldown,
    RamCooldownTicks,
    RamTarget,
    IsInWater,
    IsPregnant,
    IsPanicking,
    UnreachableTongueTargets,
    VisitedBlockPositions,
    UnreachableTransportBlockPositions,
    TransportItemsCooldownTicks,
    ChargeCooldownTicks,
    AttackTargetCooldown,
    SpearFleeingTime,
    SpearFleeingPosition,
    SpearChargePosition,
    SpearEngageTime,
    SpearStatus,
    AngryAt,
    UniversalAnger,
    AdmiringItem,
    TimeTryingToReachAdmireItem,
    DisableWalkToAdmireItem,
    AdmiringDisabled,
    HuntedRecently,
    CelebrateLocation,
    Dancing,
    NearestVisibleHuntableHoglin,
    NearestVisibleBabyHoglin,
    NearestTargetablePlayerNotWearingGold,
    NearbyAdultPiglins,
    NearestVisibleAdultPiglins,
    NearestVisibleAdultHoglins,
    NearestVisibleAdultPiglin,
    NearestVisibleZombified,
    VisibleAdultPiglinCount,
    VisibleAdultHoglinCount,
    NearestPlayerHoldingWantedItem,
    AteRecently,
    NearestRepellent,
    Pacified,
    RoarTarget,
    DisturbanceLocation,
    RecentProjectile,
    IsSniffing,
    IsEmerging,
    RoarSoundDelay,
    DigCooldown,
    RoarSoundCooldown,
    SniffCooldown,
    TouchCooldown,
    VibrationCooldown,
    SonicBoomCooldown,
    SonicBoomSoundCooldown,
    SonicBoomSoundDelay,
    LikedPlayer,
    LikedNoteblockPosition,
    LikedNoteblockCooldownTicks,
    ItemPickupCooldownTicks,
    SnifferExploredPositions,
    SnifferSniffingTarget,
    SnifferDigging,
    SnifferHappy,
    BreezeJumpCooldown,
    BreezeShoot,
    BreezeShootCharging,
    BreezeShootRecovering,
    BreezeShootCooldown,
    BreezeJumpInhaling,
    BreezeJumpTarget,
    BreezeLeavingWater,
}

impl MemoryModuleType {
    /// MC registry id string (used by `MemoryModuleType.toString`).
    pub fn name(self) -> &'static str {
        match self {
            MemoryModuleType::Dummy => "dummy",
            MemoryModuleType::Home => "home",
            MemoryModuleType::JobSite => "job_site",
            MemoryModuleType::PotentialJobSite => "potential_job_site",
            MemoryModuleType::MeetingPoint => "meeting_point",
            MemoryModuleType::SecondaryJobSite => "secondary_job_site",
            MemoryModuleType::NearestLivingEntities => "mobs",
            MemoryModuleType::NearestVisibleLivingEntities => "visible_mobs",
            MemoryModuleType::VisibleVillagerBabies => "visible_villager_babies",
            MemoryModuleType::NearestPlayers => "nearest_players",
            MemoryModuleType::NearestVisiblePlayer => "nearest_visible_player",
            MemoryModuleType::NearestVisibleAttackablePlayer => "nearest_visible_targetable_player",
            MemoryModuleType::NearestVisibleAttackablePlayers => "nearest_visible_targetable_players",
            MemoryModuleType::WalkTarget => "walk_target",
            MemoryModuleType::LookTarget => "look_target",
            MemoryModuleType::AttackTarget => "attack_target",
            MemoryModuleType::AttackCoolingDown => "attack_cooling_down",
            MemoryModuleType::InteractionTarget => "interaction_target",
            MemoryModuleType::BreedTarget => "breed_target",
            MemoryModuleType::RideTarget => "ride_target",
            MemoryModuleType::Path => "path",
            MemoryModuleType::InteractableDoors => "interactable_doors",
            MemoryModuleType::DoorsToClose => "doors_to_close",
            MemoryModuleType::NearestBed => "nearest_bed",
            MemoryModuleType::HurtBy => "hurt_by",
            MemoryModuleType::HurtByEntity => "hurt_by_entity",
            MemoryModuleType::AvoidTarget => "avoid_target",
            MemoryModuleType::NearestHostile => "nearest_hostile",
            MemoryModuleType::NearestAttackable => "nearest_attackable",
            MemoryModuleType::HidingPlace => "hiding_place",
            MemoryModuleType::HeardBellTime => "heard_bell_time",
            MemoryModuleType::CantReachWalkTargetSince => "cant_reach_walk_target_since",
            MemoryModuleType::GolemDetectedRecently => "golem_detected_recently",
            MemoryModuleType::DangerDetectedRecently => "danger_detected_recently",
            MemoryModuleType::LastSlept => "last_slept",
            MemoryModuleType::LastWoken => "last_woken",
            MemoryModuleType::LastWorkedAtPoi => "last_worked_at_poi",
            MemoryModuleType::NearestVisibleAdult => "nearest_visible_adult",
            MemoryModuleType::NearestVisibleWantedItem => "nearest_visible_wanted_item",
            MemoryModuleType::NearestVisibleNemesis => "nearest_visible_nemesis",
            MemoryModuleType::PlayDeadTicks => "play_dead_ticks",
            MemoryModuleType::TemptingPlayer => "tempting_player",
            MemoryModuleType::TemptationCooldownTicks => "temptation_cooldown_ticks",
            MemoryModuleType::GazeCooldownTicks => "gaze_cooldown_ticks",
            MemoryModuleType::IsTempted => "is_tempted",
            MemoryModuleType::LongJumpCooldownTicks => "long_jump_cooling_down",
            MemoryModuleType::LongJumpMidJump => "long_jump_mid_jump",
            MemoryModuleType::HasHuntingCooldown => "has_hunting_cooldown",
            MemoryModuleType::RamCooldownTicks => "ram_cooldown_ticks",
            MemoryModuleType::RamTarget => "ram_target",
            MemoryModuleType::IsInWater => "is_in_water",
            MemoryModuleType::IsPregnant => "is_pregnant",
            MemoryModuleType::IsPanicking => "is_panicking",
            MemoryModuleType::UnreachableTongueTargets => "unreachable_tongue_targets",
            MemoryModuleType::VisitedBlockPositions => "visited_block_positions",
            MemoryModuleType::UnreachableTransportBlockPositions => "unreachable_transport_block_positions",
            MemoryModuleType::TransportItemsCooldownTicks => "transport_items_cooldown_ticks",
            MemoryModuleType::ChargeCooldownTicks => "charge_cooldown_ticks",
            MemoryModuleType::AttackTargetCooldown => "attack_target_cooldown",
            MemoryModuleType::SpearFleeingTime => "spear_fleeing_time",
            MemoryModuleType::SpearFleeingPosition => "spear_fleeing_position",
            MemoryModuleType::SpearChargePosition => "spear_charge_position",
            MemoryModuleType::SpearEngageTime => "spear_engage_time",
            MemoryModuleType::SpearStatus => "spear_status",
            MemoryModuleType::AngryAt => "angry_at",
            MemoryModuleType::UniversalAnger => "universal_anger",
            MemoryModuleType::AdmiringItem => "admiring_item",
            MemoryModuleType::TimeTryingToReachAdmireItem => "time_trying_to_reach_admire_item",
            MemoryModuleType::DisableWalkToAdmireItem => "disable_walk_to_admire_item",
            MemoryModuleType::AdmiringDisabled => "admiring_disabled",
            MemoryModuleType::HuntedRecently => "hunted_recently",
            MemoryModuleType::CelebrateLocation => "celebrate_location",
            MemoryModuleType::Dancing => "dancing",
            MemoryModuleType::NearestVisibleHuntableHoglin => "nearest_visible_huntable_hoglin",
            MemoryModuleType::NearestVisibleBabyHoglin => "nearest_visible_baby_hoglin",
            MemoryModuleType::NearestTargetablePlayerNotWearingGold => "nearest_targetable_player_not_wearing_gold",
            MemoryModuleType::NearbyAdultPiglins => "nearby_adult_piglins",
            MemoryModuleType::NearestVisibleAdultPiglins => "nearest_visible_adult_piglins",
            MemoryModuleType::NearestVisibleAdultHoglins => "nearest_visible_adult_hoglins",
            MemoryModuleType::NearestVisibleAdultPiglin => "nearest_visible_adult_piglin",
            MemoryModuleType::NearestVisibleZombified => "nearest_visible_zombified",
            MemoryModuleType::VisibleAdultPiglinCount => "visible_adult_piglin_count",
            MemoryModuleType::VisibleAdultHoglinCount => "visible_adult_hoglin_count",
            MemoryModuleType::NearestPlayerHoldingWantedItem => "nearest_player_holding_wanted_item",
            MemoryModuleType::AteRecently => "ate_recently",
            MemoryModuleType::NearestRepellent => "nearest_repellent",
            MemoryModuleType::Pacified => "pacified",
            MemoryModuleType::RoarTarget => "roar_target",
            MemoryModuleType::DisturbanceLocation => "disturbance_location",
            MemoryModuleType::RecentProjectile => "recent_projectile",
            MemoryModuleType::IsSniffing => "is_sniffing",
            MemoryModuleType::IsEmerging => "is_emerging",
            MemoryModuleType::RoarSoundDelay => "roar_sound_delay",
            MemoryModuleType::DigCooldown => "dig_cooldown",
            MemoryModuleType::RoarSoundCooldown => "roar_sound_cooldown",
            MemoryModuleType::SniffCooldown => "sniff_cooldown",
            MemoryModuleType::TouchCooldown => "touch_cooldown",
            MemoryModuleType::VibrationCooldown => "vibration_cooldown",
            MemoryModuleType::SonicBoomCooldown => "sonic_boom_cooldown",
            MemoryModuleType::SonicBoomSoundCooldown => "sonic_boom_sound_cooldown",
            MemoryModuleType::SonicBoomSoundDelay => "sonic_boom_sound_delay",
            MemoryModuleType::LikedPlayer => "liked_player",
            MemoryModuleType::LikedNoteblockPosition => "liked_noteblock",
            MemoryModuleType::LikedNoteblockCooldownTicks => "liked_noteblock_cooldown_ticks",
            MemoryModuleType::ItemPickupCooldownTicks => "item_pickup_cooldown_ticks",
            MemoryModuleType::SnifferExploredPositions => "sniffer_explored_positions",
            MemoryModuleType::SnifferSniffingTarget => "sniffer_sniffing_target",
            MemoryModuleType::SnifferDigging => "sniffer_digging",
            MemoryModuleType::SnifferHappy => "sniffer_happy",
            MemoryModuleType::BreezeJumpCooldown => "breeze_jump_cooldown",
            MemoryModuleType::BreezeShoot => "breeze_shoot",
            MemoryModuleType::BreezeShootCharging => "breeze_shoot_charging",
            MemoryModuleType::BreezeShootRecovering => "breeze_shoot_recover",
            MemoryModuleType::BreezeShootCooldown => "breeze_shoot_cooldown",
            MemoryModuleType::BreezeJumpInhaling => "breeze_jump_inhaling",
            MemoryModuleType::BreezeJumpTarget => "breeze_jump_target",
            MemoryModuleType::BreezeLeavingWater => "breeze_leaving_water",
        }
    }
}

// ── ExpirableValue ───────────────────────────────────────────────────────

/// MC `ExpirableValue` (ai/memory/ExpirableValue.java).
#[derive(Clone, Debug, PartialEq)]
pub struct ExpirableValue<T> {
    value: T,
    time_to_live: i64,
}

impl<T> ExpirableValue<T> {
    pub fn new(value: T, time_to_live: i64) -> Self {
        Self { value, time_to_live }
    }

    /// MC `ExpirableValue.of(value)` — `Long.MAX_VALUE` ttl (never expires).
    pub fn of(value: T) -> Self {
        Self { value, time_to_live: i64::MAX }
    }

    /// MC `ExpirableValue.of(value, ticks)`.
    pub fn with_ttl(value: T, ticks: i64) -> Self {
        Self { value, time_to_live: ticks }
    }

    /// MC `ExpirableValue.tick()` — decrement unless the ttl is `MAX_VALUE`.
    pub fn tick(&mut self) {
        if self.can_expire() {
            self.time_to_live -= 1;
        }
    }

    pub fn get_value(&self) -> &T {
        &self.value
    }

    pub fn get_time_to_live(&self) -> i64 {
        self.time_to_live
    }

    /// MC `hasExpired()` — `timeToLive <= 0`.
    pub fn has_expired(&self) -> bool {
        self.time_to_live <= 0
    }

    /// MC `canExpire()` — `timeToLive != Long.MAX_VALUE`.
    pub fn can_expire(&self) -> bool {
        self.time_to_live != i64::MAX
    }
}

// ── PositionTracker / WalkTarget ─────────────────────────────────────────

/// The tracked position a `WalkTarget` points at — the engine equivalent of
/// MC's `PositionTracker` (`BlockPosTracker` / `EntityTracker`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PositionTracker {
    /// `BlockPosTracker` — `currentBlockPosition` is the block, the center
    /// position is the block center.
    BlockPos([i32; 3]),
    /// `EntityTracker` — `currentPosition` follows the entity.
    Entity(u64),
}

/// MC `WalkTarget` (ai/memory/WalkTarget.java).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkTarget {
    pub target: PositionTracker,
    pub speed_modifier: f32,
    pub close_enough_dist: i32,
}

// ── NearestVisibleLivingEntities ─────────────────────────────────────────

/// MC `NearestVisibleLivingEntities` (ai/memory/NearestVisibleLivingEntities.java)
/// — the distance-sorted nearby-entity list plus a lazy line-of-sight test,
/// stored in the `NEAREST_VISIBLE_LIVING_ENTITIES` memory.
///
/// MC builds the LoS predicate at construction (cached per entity with an
/// `Object2BooleanOpenHashMap`); the port evaluates `hasLineOfSight(owner, e)`
/// through the context at query time, which is observationally identical.
#[derive(Clone, Debug, PartialEq)]
pub struct NearestVisibleLivingEntities {
    /// The entity that owns the view (`livingentity` from the constructor).
    pub owner: Entity,
    /// The distance-sorted candidates (already filtered alive + `!= owner`).
    pub nearby: Vec<Entity>,
}

impl NearestVisibleLivingEntities {
    /// MC `NearestVisibleLivingEntities.empty()` — LoS test always false.
    pub fn empty() -> Self {
        Self { owner: Entity::from_raw(0), nearby: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.nearby.is_empty()
    }

    /// MC `findClosest(predicate)` — first entity passing both the predicate
    /// and the line-of-sight test, in sorted order.
    pub fn find_closest(&self, ctx: &dyn BrainContext, pred: impl Fn(Entity) -> bool) -> Option<Entity> {
        self.nearby
            .iter()
            .copied()
            .find(|e| pred(*e) && ctx.has_line_of_sight(self.owner, *e))
    }

    /// MC `findAll(predicate)` (Iterable).
    pub fn find_all(&self, ctx: &dyn BrainContext, pred: impl Fn(Entity) -> bool) -> Vec<Entity> {
        self.nearby
            .iter()
            .copied()
            .filter(|e| pred(*e) && ctx.has_line_of_sight(self.owner, *e))
            .collect()
    }

    /// MC `contains(livingentity)`.
    pub fn contains_entity(&self, ctx: &dyn BrainContext, e: Entity) -> bool {
        self.nearby.contains(&e) && ctx.has_line_of_sight(self.owner, e)
    }

    /// MC `contains(predicate)`.
    pub fn contains_pred(&self, ctx: &dyn BrainContext, pred: impl Fn(Entity) -> bool) -> bool {
        self.nearby
            .iter()
            .any(|e| pred(*e) && ctx.has_line_of_sight(self.owner, *e))
    }
}

// ── MemoryValue ──────────────────────────────────────────────────────────

/// Type-erased value stored in a memory slot. Mirrors the value types of the
/// `MemoryModuleType` fields used by the engine's brain-based mobs.
#[derive(Clone, Debug, PartialEq)]
pub enum MemoryValue {
    /// `Unit` — `IS_IN_WATER`, `RECENT_PROJECTILE`, `BREEZE_SHOOT`, ….
    Unit,
    Bool(bool),
    Int(i32),
    Long(i64),
    /// A single entity reference (any `Entity`-derived memory type).
    Entity(u64),
    /// `List<LivingEntity>` / `List<Player>` / `List<AbstractPiglin>` ….
    EntityList(Vec<u64>),
    BlockPos([i32; 3]),
    Vec3([f64; 3]),
    WalkTarget(WalkTarget),
    /// `HURT_BY` (the engine `DamageSource`).
    DamageSource(DamageSource),
    /// `NEAREST_VISIBLE_LIVING_ENTITIES`.
    NearestVisibleLivingEntities(NearestVisibleLivingEntities),
}

impl MemoryValue {
    /// MC `Brain.isEmptyCollection` — `setMemoryInternal` erases a memory
    /// whose value is an empty `Collection`.
    fn is_empty_collection(&self) -> bool {
        matches!(self, MemoryValue::EntityList(v) if v.is_empty())
    }
}

// ── BrainContext ─────────────────────────────────────────────────────────

/// The world-facing context handed to behaviors and sensors each tick.
///
/// The app (which owns the world) implements this and uses `as_any_mut` to
/// downcast back to its concrete context struct. The framework itself only
/// reads `game_time`, the ticked entity, and the random source (used for the
/// behavior duration roll and sensor scheduling).
pub trait BrainContext {
    /// `serverlevel.getGameTime()` — captured once per phase, exactly like MC.
    fn game_time(&self) -> i64;
    /// The entity owning the brain being ticked.
    fn entity(&self) -> Entity;
    /// `serverlevel.getRandom()` — Java-RNG-compatible draws.
    fn random(&mut self) -> &mut JavaRandomLcg;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;

    // ── world queries (defaults: nothing visible / benign) ────────────────
    // The app implements these against its world. The defaults keep the
    // sensor/behavior library valid even before wiring: every query returns
    // the value a completely empty world would give.

    /// `entity.position()` — `[x, y, z]`.
    fn position(&self, _e: Entity) -> Option<[f64; 3]> {
        None
    }
    /// `entity.isAlive()`.
    fn is_alive(&self, _e: Entity) -> bool {
        false
    }
    /// `entity.isSpectator()`.
    fn is_spectator(&self, _e: Entity) -> bool {
        false
    }
    /// `entity instanceof Player`.
    fn is_player(&self, _e: Entity) -> bool {
        false
    }
    /// `entity instanceof LivingEntity`.
    fn is_living_entity(&self, _e: Entity) -> bool {
        false
    }
    /// `a.level() == b.level()`.
    fn same_level(&self, _a: Entity, _b: Entity) -> bool {
        true
    }
    /// `entity instanceof Mob` — players are **not** mobs.
    fn is_mob(&self, _e: Entity) -> bool {
        false
    }
    /// `(Mob) canAttackType(type)` — default true, some mobs override.
    fn can_attack_type(&self, _mob: Entity, _target: Entity) -> bool {
        true
    }
    /// `entity.isInvulnerable()`.
    fn is_invulnerable(&self, _e: Entity) -> bool {
        false
    }
    /// `entity.isInvisible()`.
    fn is_invisible(&self, _e: Entity) -> bool {
        false
    }
    /// `entity.isDiscrete()`.
    fn is_discrete(&self, _e: Entity) -> bool {
        false
    }
    /// `entity.isInWater()`.
    fn is_in_water(&self, _e: Entity) -> bool {
        false
    }
    /// `entity.isBaby()`.
    fn is_baby(&self, _e: Entity) -> bool {
        false
    }
    /// `entity.getType()`.
    fn entity_type(&self, _e: Entity) -> Option<EntityType> {
        None
    }
    /// `(Mob) getAttributeValue(FOLLOW_RANGE)`.
    fn follow_range(&self, _e: Entity) -> f64 {
        0.0
    }
    /// `(Mob) getAttributeValue(TEMPT_RANGE)`.
    fn tempt_range(&self, _e: Entity) -> f64 {
        0.0
    }
    /// `serverlevel.getDifficulty()`.
    fn difficulty(&self) -> Difficulty {
        Difficulty::Peaceful
    }
    /// Squared distance between two entities — `a.distanceToSqr(b)`.
    fn distance_sq(&self, _a: Entity, _b: Entity) -> f64 {
        f64::MAX
    }
    /// `a.closerThan(b, d)` — `distSq < d * d`.
    fn closer_than(&self, a: Entity, b: Entity, d: f64) -> bool {
        self.distance_sq(a, b) < d * d
    }
    /// `serverlevel.hasLineOfSight(owner, target)` (pathfinding node check).
    fn has_line_of_sight(&self, _owner: Entity, _target: Entity) -> bool {
        false
    }
    /// `mob.getBrain().isMemoryValue(ATTACK_TARGET, entity)`.
    fn is_attack_target(&self, _mob: Entity, _target: Entity) -> bool {
        false
    }
    /// `entity.isAlliedTo(other)`.
    fn is_allied_to(&self, _a: Entity, _b: Entity) -> bool {
        false
    }
    /// `entity.getArmorCoverPercentage()`.
    fn armor_cover_percentage(&self, _e: Entity) -> f32 {
        0.0
    }
    /// `(Mob) getItemBySlot(EquipmentSlot.HEAD)`.
    fn head_item(&self, _e: Entity) -> Option<ItemId> {
        None
    }
    /// `(Mob) isFood(item)` — item in the mob's food list.
    fn is_food_for(&self, _e: Entity, _item: ItemId) -> bool {
        false
    }
    /// `player.getMainHandItem()` then `player.getOffhandItem()`.
    fn held_items(&self, _e: Entity) -> Vec<ItemId> {
        Vec::new()
    }
    /// `(LivingEntity) getLastDamageSource()`.
    fn last_damage_source(&self, _e: Entity) -> Option<DamageSource> {
        None
    }
    /// `damageSource.getEntity()`.
    fn damage_source_entity(&self, _source: DamageSource) -> Option<Entity> {
        None
    }
    /// `serverlevel.getNearbyEntities` — living entities within `radius` of
    /// `center`, alive, `!= center`, sorted by squared distance (MC
    /// `getNearbyEntities(Class, AABB, predicate)`).
    fn living_entities_near(&self, _center: Entity, _radius: f64) -> Vec<Entity> {
        Vec::new()
    }
    /// `serverlevel.getEntitiesOfClass(ItemEntity, box inflated 32,16,32)`.
    fn item_entities_near(&self, _center: Entity) -> Vec<Entity> {
        Vec::new()
    }
    /// `serverlevel.players()`.
    fn players(&self) -> Vec<Entity> {
        Vec::new()
    }
    /// `mob.hasPassenger(player)`.
    fn has_passenger(&self, _mob: Entity, _player: Entity) -> bool {
        false
    }
    /// `entity instanceof ItemEntity` (item drop pickups).
    fn is_item_entity(&self, _e: Entity) -> bool {
        false
    }
    /// `(ItemEntity) getItem()`.
    fn item_of(&self, _e: Entity) -> Option<ItemId> {
        None
    }
    /// `(ItemEntity) isMerged()`.
    fn is_merged(&self, _e: Entity) -> bool {
        false
    }
    /// `(Mob) wantsToPickUp(level, item)`.
    fn wants_to_pick_up(&self, _mob: Entity, _item: ItemId) -> bool {
        false
    }
    /// `player.isCreative()`.
    fn is_creative(&self, _e: Entity) -> bool {
        false
    }
    /// `(Mob) canTargetEntity(target)` — warden target check.
    fn can_target_entity(&self, _mob: Entity, _target: Entity) -> bool {
        false
    }
    /// `Frog.canEat(target)`.
    fn can_eat(&self, _mob: Entity, _target: Entity) -> bool {
        false
    }
    /// `Armadillo.isScaredBy(other)`.
    fn is_scared_by(&self, _armadillo: Entity, _other: Entity) -> bool {
        false
    }
    /// `Armadillo.canStayRolledUp()`.
    fn can_stay_rolled_up(&self, _armadillo: Entity) -> bool {
        false
    }
}

// ── Behavior ─────────────────────────────────────────────────────────────

/// MC `Behavior` (ai/behavior/Behavior.java). Defaults match MC exactly:
/// `DEFAULT_DURATION = 60`, `checkExtraStartConditions` true, `canStillUse`
/// **false**, empty `start`/`tick`/`stop`.
pub trait Behavior: Send + Sync {
    /// The `entryCondition` map — every entry must pass `Brain.checkMemory`.
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)];

    /// MC `checkExtraStartConditions(ServerLevel, E)`.
    fn check_extra_start_conditions(
        &mut self,
        _memories: &BrainMemories,
        _ctx: &mut dyn BrainContext,
    ) -> bool {
        true
    }

    /// MC `start(ServerLevel, E, long)`.
    fn start(
        &mut self,
        _memories: &mut BrainMemories,
        _ctx: &mut dyn BrainContext,
        _game_time: i64,
    ) {
    }

    /// MC `tick(ServerLevel, E, long)`.
    fn tick(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) {}

    /// MC `stop(ServerLevel, E, long)`.
    fn stop(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) {}

    /// MC `canStillUse(ServerLevel, E, long)` — default **false**.
    fn can_still_use(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        false
    }

    /// `minDuration` (default `DEFAULT_DURATION` 60).
    fn min_duration(&self) -> i32 {
        60
    }

    /// `maxDuration` (default `DEFAULT_DURATION` 60).
    fn max_duration(&self) -> i32 {
        60
    }

    /// MC `debugString()` — the class simple name.
    fn debug_name(&self) -> &'static str;
}

/// MC `Behavior.Status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorStatus {
    Stopped,
    Running,
}

/// MC `BehaviorControl` — a `Behavior` plus its runtime state (`status`,
/// `endTimestamp`). MC's `Behavior` *is* its own `BehaviorControl`; the
/// running state lives here in the port.
pub struct BehaviorControl {
    pub behavior: Box<dyn Behavior>,
    pub status: BehaviorStatus,
    pub end_timestamp: i64,
}

impl BehaviorControl {
    pub fn new(behavior: Box<dyn Behavior>) -> Self {
        Self { behavior, status: BehaviorStatus::Stopped, end_timestamp: 0 }
    }

    /// MC `Behavior.tryStart` — `hasRequiredMemories && checkExtraStartConditions`
    /// → RUNNING, `endTimestamp = gameTime + min + nextInt(max + 1 - min)`, then
    /// `start`. `game_time` is the phase-captured `getGameTime()`.
    fn try_start(
        &mut self,
        memories: &mut BrainMemories,
        ctx: &mut dyn BrainContext,
        game_time: i64,
    ) -> bool {
        if memories.check_all(self.behavior.entry_condition())
            && self
                .behavior
                .check_extra_start_conditions(memories, ctx)
        {
            self.status = BehaviorStatus::Running;
            let min = self.behavior.min_duration();
            let max = self.behavior.max_duration();
            let j = min + ctx.random().next_int(max + 1 - min);
            self.end_timestamp = game_time + j as i64;
            self.behavior.start(memories, ctx, game_time);
            true
        } else {
            false
        }
    }

    /// MC `Behavior.tickOrStop` — `!timedOut(i) && canStillUse` → `tick`,
    /// else `doStop`.
    fn tick_or_stop(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let game_time = ctx.game_time();
        if !self.timed_out(game_time) && self.behavior.can_still_use(memories, ctx) {
            self.behavior.tick(memories, ctx);
        } else {
            self.do_stop(memories, ctx);
        }
    }

    /// MC `Behavior.timedOut(i)` — `i > endTimestamp`.
    fn timed_out(&self, game_time: i64) -> bool {
        game_time > self.end_timestamp
    }

    /// MC `Behavior.doStop` — `status = STOPPED; stop()`.
    fn do_stop(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        self.status = BehaviorStatus::Stopped;
        self.behavior.stop(memories, ctx);
    }
}

// ── Sensor ───────────────────────────────────────────────────────────────

/// MC `Sensor` (ai/sensing/Sensor.java) — `requires()` registers the memory
/// types the sensor writes, `doTick` performs the scan. The `Brain` owns the
/// per-sensor `timeToTick` countdown (MC keeps it as a field of the `Sensor`
/// instance and `tick` is `final`).
pub trait Sensor: Send + Sync {
    /// MC `Sensor.requires()` — memory types to register on brain creation.
    fn requires(&self) -> &'static [MemoryModuleType];

    /// MC `Sensor.doTick(ServerLevel, E)`.
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext);

    /// MC scan rate (constructor arg; `DEFAULT_SCAN_RATE` 20).
    fn scan_rate(&self) -> i32 {
        20
    }
}

/// A `Sensor` plus its `timeToTick` countdown (MC `Sensor.timeToTick`,
/// initialized `RANDOM.nextInt(scanRate)`).
pub struct SensorEntry {
    pub sensor: Box<dyn Sensor>,
    time_to_tick: i64,
}

// ── BrainMemories ────────────────────────────────────────────────────────

/// The brain's memory map (`Map<MemoryModuleType<?>, Optional<ExpirableValue<?>>>`).
///
/// Memory slots only exist for registered types; `setMemoryInternal` no-ops
/// for unregistered types and erases empty collections, matching MC.
#[derive(Clone, Debug, Default)]
pub struct BrainMemories {
    map: HashMap<MemoryModuleType, Option<ExpirableValue<MemoryValue>>>,
}

impl BrainMemories {
    pub fn new() -> Self {
        Self::default()
    }

    fn register(&mut self, t: MemoryModuleType) {
        self.map.entry(t).or_insert(None);
    }

    /// Registers a memory type (used by `Brain::new` and tests).
    pub(crate) fn register_type(&mut self, t: MemoryModuleType) {
        self.register(t);
    }

    /// MC `Brain.hasMemoryValue`.
    pub fn has_memory_value(&self, t: MemoryModuleType) -> bool {
        self.check_memory(t, MemoryStatus::ValuePresent)
    }

    /// MC `Brain.clearMemories`.
    pub fn clear_memories(&mut self) {
        for slot in self.map.values_mut() {
            *slot = None;
        }
    }

    /// MC `Brain.eraseMemory` — `setMemory(module, Optional.empty())`.
    pub fn erase_memory(&mut self, t: MemoryModuleType) {
        self.set_memory_opt(t, None);
    }

    /// MC `Brain.setMemory(module, U)` — `Optional.of(value)` with no expiry.
    pub fn set_memory(&mut self, t: MemoryModuleType, value: MemoryValue) {
        self.set_memory_opt(t, Some(value));
    }

    /// MC `Brain.setMemory(module, Optional<U>)` — `None` erases.
    pub fn set_memory_opt(&mut self, t: MemoryModuleType, value: Option<MemoryValue>) {
        self.set_memory_internal(t, value.map(ExpirableValue::of));
    }

    /// MC `Brain.setMemoryWithExpiry(module, value, ticks)`.
    pub fn set_memory_with_expiry(&mut self, t: MemoryModuleType, value: MemoryValue, ticks: i64) {
        self.set_memory_internal(t, Some(ExpirableValue::with_ttl(value, ticks)));
    }

    /// MC `Brain.setMemoryInternal` — silently ignores unregistered types and
    /// erases empty collections.
    fn set_memory_internal(&mut self, t: MemoryModuleType, value: Option<ExpirableValue<MemoryValue>>) {
        if !self.map.contains_key(&t) {
            return;
        }
        if let Some(ev) = &value {
            if ev.get_value().is_empty_collection() {
                self.map.insert(t, None);
                return;
            }
        }
        self.map.insert(t, value);
    }

    /// MC `Brain.getMemory` — `Optional.map(ExpirableValue::getValue)`. MC
    /// throws for unregistered types; the port returns `None` (debug-asserts)
    /// instead of crashing the server.
    pub fn get_memory(&self, t: MemoryModuleType) -> Option<&MemoryValue> {
        debug_assert!(
            self.map.contains_key(&t),
            "Unregistered memory fetched: {}",
            t.name()
        );
        self.map.get(&t).and_then(|slot| slot.as_ref()).map(ExpirableValue::get_value)
    }

    /// MC `Brain.getMemoryInternal` — the raw slot (`None` when unregistered).
    pub fn get_memory_internal(&self, t: MemoryModuleType) -> Option<&Option<ExpirableValue<MemoryValue>>> {
        self.map.get(&t)
    }

    /// MC `Brain.getTimeUntilExpiry` — `optional.map(getTimeToLive).orElse(0L)`.
    pub fn get_time_until_expiry(&self, t: MemoryModuleType) -> i64 {
        self.map
            .get(&t)
            .and_then(|slot| slot.as_ref())
            .map(ExpirableValue::get_time_to_live)
            .unwrap_or(0)
    }

    /// MC `Brain.isMemoryValue(module, value)` — value equality.
    pub fn is_memory_value(&self, t: MemoryModuleType, value: &MemoryValue) -> bool {
        if !self.has_memory_value(t) {
            return false;
        }
        self.get_memory(t) == Some(value)
    }

    /// MC `Brain.checkMemory` — **unregistered types fail every status**,
    /// including `REGISTERED`.
    pub fn check_memory(&self, t: MemoryModuleType, status: MemoryStatus) -> bool {
        match self.map.get(&t) {
            None => false,
            Some(slot) => match status {
                MemoryStatus::Registered => true,
                MemoryStatus::ValuePresent => slot.is_some(),
                MemoryStatus::ValueAbsent => slot.is_none(),
            },
        }
    }

    /// All entries of an entry-condition map must pass (`Behavior.hasRequiredMemories`).
    fn check_all(&self, conditions: &[(MemoryModuleType, MemoryStatus)]) -> bool {
        conditions.iter().all(|(t, s)| self.check_memory(*t, *s))
    }

    /// MC `Brain.forgetOutdatedMemories` — erase expired values, then tick
    /// (decrement ttl) the surviving ones.
    pub fn forget_outdated_memories(&mut self) {
        for slot in self.map.values_mut() {
            if slot.is_none() {
                continue;
            }
            let mut ev = slot.take().unwrap();
            if ev.has_expired() {
                // MC erases the memory (the fetched value is discarded, so its
                // `tick()` has no observable effect).
                continue;
            }
            ev.tick();
            *slot = Some(ev);
        }
    }

    /// Number of registered memory slots (for `isBrainDead`).
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

// ── Brain ────────────────────────────────────────────────────────────────

/// MC `Brain<E>` (ai/Brain.java). Owns the memory map, the sensor map
/// (insertion-ordered), and the behavior tree
/// (`TreeMap<Integer, Map<Activity, Set<BehaviorControl>>>` — ported as a
/// `BTreeMap` keyed by priority with insertion-ordered activities and
/// behaviors, since MC's per-activity sets are `LinkedHashSet`).
pub struct Brain {
    memories: BrainMemories,
    sensors: Vec<SensorEntry>,
    /// `availableBehaviorsByPriority`: ascending priority → (activity,
    /// behaviors in registration order).
    available_behaviors_by_priority: std::collections::BTreeMap<i32, Vec<(Activity, Vec<BehaviorControl>)>>,
    activity_requirements: HashMap<Activity, Vec<(MemoryModuleType, MemoryStatus)>>,
    activity_memories_to_erase_when_stopped: HashMap<Activity, Vec<MemoryModuleType>>,
    core_activities: Vec<Activity>,
    active_activities: Vec<Activity>,
    default_activity: Activity,
    last_schedule_update: i64,
}

impl Brain {
    /// Constructs a brain with the given memory types and sensor instances.
    /// Every sensor's `requires()` types are registered too, and each sensor's
    /// `timeToTick` is initialized `nextInt(scanRate)` (MC `Sensor()` draws
    /// from a static RNG at sensor creation).
    pub fn new(
        types: &[MemoryModuleType],
        sensors: Vec<Box<dyn Sensor>>,
        rng: &mut JavaRandomLcg,
    ) -> Self {
        let mut memories = BrainMemories::new();
        for t in types {
            memories.register(*t);
        }
        let mut sensor_entries = Vec::with_capacity(sensors.len());
        for sensor in sensors {
            for t in sensor.requires() {
                memories.register(*t);
            }
            let rate = sensor.scan_rate();
            let time_to_tick = rng.next_int(rate) as i64;
            sensor_entries.push(SensorEntry { sensor, time_to_tick });
        }
        Brain {
            memories,
            sensors: sensor_entries,
            available_behaviors_by_priority: std::collections::BTreeMap::new(),
            activity_requirements: HashMap::new(),
            activity_memories_to_erase_when_stopped: HashMap::new(),
            core_activities: Vec::new(),
            active_activities: Vec::new(),
            default_activity: Activity::Idle,
            last_schedule_update: -9999,
        }
    }

    // ── memory API (delegates to the owned map) ──

    pub fn has_memory_value(&self, t: MemoryModuleType) -> bool {
        self.memories.has_memory_value(t)
    }

    pub fn clear_memories(&mut self) {
        self.memories.clear_memories();
    }

    pub fn erase_memory(&mut self, t: MemoryModuleType) {
        self.memories.erase_memory(t);
    }

    pub fn set_memory(&mut self, t: MemoryModuleType, value: MemoryValue) {
        self.memories.set_memory(t, value);
    }

    pub fn set_memory_opt(&mut self, t: MemoryModuleType, value: Option<MemoryValue>) {
        self.memories.set_memory_opt(t, value);
    }

    pub fn set_memory_with_expiry(&mut self, t: MemoryModuleType, value: MemoryValue, ticks: i64) {
        self.memories.set_memory_with_expiry(t, value, ticks);
    }

    pub fn get_memory(&self, t: MemoryModuleType) -> Option<&MemoryValue> {
        self.memories.get_memory(t)
    }

    pub fn get_memory_internal(
        &self,
        t: MemoryModuleType,
    ) -> Option<&Option<ExpirableValue<MemoryValue>>> {
        self.memories.get_memory_internal(t)
    }

    pub fn get_time_until_expiry(&self, t: MemoryModuleType) -> i64 {
        self.memories.get_time_until_expiry(t)
    }

    pub fn is_memory_value(&self, t: MemoryModuleType, value: &MemoryValue) -> bool {
        self.memories.is_memory_value(t, value)
    }

    pub fn check_memory(&self, t: MemoryModuleType, status: MemoryStatus) -> bool {
        self.memories.check_memory(t, status)
    }

    // ── activity API ──

    /// MC `Brain.setCoreActivities`.
    pub fn set_core_activities(&mut self, activities: &[Activity]) {
        self.core_activities = activities.to_vec();
    }

    /// MC `Brain.useDefaultActivity`.
    pub fn use_default_activity(&mut self) {
        self.set_active_activity(self.default_activity);
    }

    /// MC `Brain.getActiveNonCoreActivity` — first active activity not in the
    /// core set.
    pub fn get_active_non_core_activity(&self) -> Option<Activity> {
        self.active_activities
            .iter()
            .copied()
            .find(|a| !self.core_activities.contains(a))
    }

    /// MC `Brain.setActiveActivityIfPossible` — requirements met → switch,
    /// else fall back to the default activity.
    pub fn set_active_activity_if_possible(&mut self, activity: Activity) {
        if self.activity_requirements_are_met(activity) {
            self.set_active_activity(activity);
        } else {
            self.use_default_activity();
        }
    }

    /// MC `Brain.setActiveActivityToFirstValid(List<Activity>)`.
    pub fn set_active_activity_to_first_valid(&mut self, activities: &[Activity]) {
        for activity in activities {
            if self.activity_requirements_are_met(*activity) {
                self.set_active_activity(*activity);
                break;
            }
        }
    }

    /// MC `Brain.setDefaultActivity`.
    pub fn set_default_activity(&mut self, activity: Activity) {
        self.default_activity = activity;
    }

    /// MC `Brain.addActivity(activity, priority, behaviors)` — the list is
    /// assigned consecutive priorities starting at `priority` (`createPriorityPairs`).
    pub fn add_activity(
        &mut self,
        activity: Activity,
        base_priority: i32,
        behaviors: Vec<Box<dyn Behavior>>,
    ) {
        let pairs = Self::create_priority_pairs(base_priority, behaviors);
        self.add_activity_and_remove_memories_when_stopped(activity, pairs, Vec::new(), Vec::new());
    }

    /// MC `Brain.addActivityAndRemoveMemoryWhenStopped(activity, priority,
    /// behaviors, memoryType)` — the activity requires `memoryType` present
    /// and erases it when the activity stops.
    pub fn add_activity_and_remove_memory_when_stopped(
        &mut self,
        activity: Activity,
        base_priority: i32,
        behaviors: Vec<Box<dyn Behavior>>,
        memory_type: MemoryModuleType,
    ) {
        let requirements = vec![(memory_type, MemoryStatus::ValuePresent)];
        let erase = vec![memory_type];
        let pairs = Self::create_priority_pairs(base_priority, behaviors);
        self.add_activity_and_remove_memories_when_stopped(activity, pairs, requirements, erase);
    }

    /// MC `Brain.addActivityWithConditions(activity, pairs, requirements)`.
    pub fn add_activity_with_conditions(
        &mut self,
        activity: Activity,
        pairs: Vec<(i32, Box<dyn Behavior>)>,
        requirements: Vec<(MemoryModuleType, MemoryStatus)>,
    ) {
        self.add_activity_and_remove_memories_when_stopped(activity, pairs, requirements, Vec::new());
    }

    /// MC `Brain.addActivityAndRemoveMemoriesWhenStopped` — the core activity
    /// registrar. `requirements` gate the activity; `erase_set` memories are
    /// erased when the activity stops.
    pub fn add_activity_and_remove_memories_when_stopped(
        &mut self,
        activity: Activity,
        pairs: Vec<(i32, Box<dyn Behavior>)>,
        requirements: Vec<(MemoryModuleType, MemoryStatus)>,
        erase_set: Vec<MemoryModuleType>,
    ) {
        self.activity_requirements.insert(activity, requirements);
        if !erase_set.is_empty() {
            self.activity_memories_to_erase_when_stopped.insert(activity, erase_set);
        }
        for (priority, behavior) in pairs {
            let activities = self
                .available_behaviors_by_priority
                .entry(priority)
                .or_default();
            if let Some((_, controls)) = activities.iter_mut().find(|(a, _)| *a == activity) {
                controls.push(BehaviorControl::new(behavior));
            } else {
                activities.push((activity, vec![BehaviorControl::new(behavior)]));
            }
        }
    }

    /// MC `Brain.isActive`.
    pub fn is_active(&self, activity: Activity) -> bool {
        self.active_activities.contains(&activity)
    }

    // ── tick ──

    /// MC `Brain.tick(ServerLevel, E)` — `forgetOutdatedMemories` →
    /// `tickSensors` → `startEachNonRunningBehavior` →
    /// `tickEachRunningBehavior`.
    pub fn tick(&mut self, ctx: &mut dyn BrainContext) {
        let Self {
            memories,
            sensors,
            available_behaviors_by_priority,
            active_activities,
            ..
        } = self;
        memories.forget_outdated_memories();
        Self::tick_sensors(sensors, memories, ctx);
        Self::start_each_non_running_behavior(available_behaviors_by_priority, active_activities, memories, ctx);
        Self::tick_each_running_behavior(available_behaviors_by_priority, memories, ctx);
    }

    /// MC `Brain.tickSensors` — each sensor counts down; on `<= 0` it resets
    /// to its scan rate and runs `doTick`. (MC also refreshes the shared
    /// `TargetingConditions` ranges to the mob's `FOLLOW_RANGE` here; the
    /// engine's sensors read the follow range from the context instead.)
    fn tick_sensors(
        sensors: &mut Vec<SensorEntry>,
        memories: &mut BrainMemories,
        ctx: &mut dyn BrainContext,
    ) {
        for entry in sensors.iter_mut() {
            entry.time_to_tick -= 1;
            if entry.time_to_tick <= 0 {
                entry.time_to_tick = entry.sensor.scan_rate() as i64;
                entry.sensor.do_tick(memories, ctx);
            }
        }
    }

    /// MC `Brain.startEachNonRunningBehavior` — for every priority ascending,
    /// every active activity's stopped behavior tries to start.
    fn start_each_non_running_behavior(
        available_behaviors_by_priority: &mut std::collections::BTreeMap<i32, Vec<(Activity, Vec<BehaviorControl>)>>,
        active_activities: &[Activity],
        memories: &mut BrainMemories,
        ctx: &mut dyn BrainContext,
    ) {
        let game_time = ctx.game_time();
        for (_, activities) in available_behaviors_by_priority.iter_mut() {
            for (activity, controls) in activities.iter_mut() {
                if !active_activities.contains(activity) {
                    continue;
                }
                for control in controls.iter_mut() {
                    if control.status == BehaviorStatus::Stopped {
                        control.try_start(memories, ctx, game_time);
                    }
                }
            }
        }
    }

    /// MC `Brain.tickEachRunningBehavior` — collect the running behaviors
    /// (priority order, via `getRunningBehaviors`), then `tickOrStop` each.
    fn tick_each_running_behavior(
        available_behaviors_by_priority: &mut std::collections::BTreeMap<i32, Vec<(Activity, Vec<BehaviorControl>)>>,
        memories: &mut BrainMemories,
        ctx: &mut dyn BrainContext,
    ) {
        let mut running: Vec<(i32, usize, usize)> = Vec::new();
        for (priority, activities) in available_behaviors_by_priority.iter() {
            for (ai, (_, controls)) in activities.iter().enumerate() {
                for (ci, control) in controls.iter().enumerate() {
                    if control.status == BehaviorStatus::Running {
                        running.push((*priority, ai, ci));
                    }
                }
            }
        }
        for (priority, ai, ci) in running {
            if let Some(control) = available_behaviors_by_priority
                .get_mut(&priority)
                .and_then(|acts| acts.get_mut(ai))
                .and_then(|(_, controls)| controls.get_mut(ci))
            {
                control.tick_or_stop(memories, ctx);
            }
        }
    }

    /// MC `Brain.stopAll` — stop every running behavior.
    pub fn stop_all(&mut self, ctx: &mut dyn BrainContext) {
        let Self {
            memories,
            available_behaviors_by_priority,
            ..
        } = self;
        let mut running: Vec<(i32, usize, usize)> = Vec::new();
        for (priority, activities) in available_behaviors_by_priority.iter() {
            for (ai, (_, controls)) in activities.iter().enumerate() {
                for (ci, control) in controls.iter().enumerate() {
                    if control.status == BehaviorStatus::Running {
                        running.push((*priority, ai, ci));
                    }
                }
            }
        }
        for (priority, ai, ci) in running {
            if let Some(control) = available_behaviors_by_priority
                .get_mut(&priority)
                .and_then(|acts| acts.get_mut(ai))
                .and_then(|(_, controls)| controls.get_mut(ci))
            {
                control.do_stop(memories, ctx);
            }
        }
    }

    /// MC `Brain.updateActivityFromSchedule` — every 20 ticks (`> 20` since
    /// `lastScheduleUpdate`), pick the scheduled activity (no schedule system
    /// in the engine → `IDLE`) and activate it if possible.
    pub fn update_activity_from_schedule(&mut self, game_time: i64) {
        if game_time - self.last_schedule_update > 20 {
            self.last_schedule_update = game_time;
            let activity = Activity::Idle;
            if !self.active_activities.contains(&activity) {
                self.set_active_activity_if_possible(activity);
            }
        }
    }

    /// MC `Brain.isBrainDead`.
    pub fn is_brain_dead(&self) -> bool {
        self.memories.is_empty()
            && self.sensors.is_empty()
            && self.available_behaviors_by_priority.is_empty()
    }

    /// Debug helper — the currently running behaviors in tick order as
    /// `(priority, activity_index, control)`.
    pub fn running_behaviors_debug(&self) -> Vec<(i32, usize, &BehaviorControl)> {
        let mut out = Vec::new();
        for (priority, activities) in self.available_behaviors_by_priority.iter() {
            for (ai, (_, controls)) in activities.iter().enumerate() {
                for control in controls.iter() {
                    if control.status == BehaviorStatus::Running {
                        out.push((*priority, ai, control));
                    }
                }
            }
        }
        out
    }

    // ── internals ──

    fn set_active_activity(&mut self, activity: Activity) {
        if !self.is_active(activity) {
            self.erase_memories_for_other_activities_than(activity);
            self.active_activities.clear();
            self.active_activities.extend(self.core_activities.iter().copied());
            self.active_activities.push(activity);
        }
    }

    fn erase_memories_for_other_activities_than(&mut self, activity: Activity) {
        let others: Vec<Activity> = self
            .active_activities
            .iter()
            .copied()
            .filter(|a| *a != activity)
            .collect();
        for a in others {
            let erase_set: Vec<MemoryModuleType> = self
                .activity_memories_to_erase_when_stopped
                .get(&a)
                .cloned()
                .unwrap_or_default();
            for t in erase_set {
                self.erase_memory(t);
            }
        }
    }

    fn activity_requirements_are_met(&self, activity: Activity) -> bool {
        match self.activity_requirements.get(&activity) {
            None => false,
            Some(requirements) => requirements
                .iter()
                .all(|(t, s)| self.check_memory(*t, *s)),
        }
    }

    /// MC `Brain.createPriorityPairs(priority, behaviors)` — consecutive
    /// priorities starting at `priority`.
    fn create_priority_pairs(
        base_priority: i32,
        behaviors: Vec<Box<dyn Behavior>>,
    ) -> Vec<(i32, Box<dyn Behavior>)> {
        behaviors
            .into_iter()
            .enumerate()
            .map(|(i, b)| (base_priority + i as i32, b))
            .collect()
    }
}

// ── tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    // ── test context ──

    struct TestCtx {
        game_time: i64,
        entity: Entity,
        rng: JavaRandomLcg,
        calls: Arc<Mutex<Vec<&'static str>>>,
    }

    impl TestCtx {
        fn new(game_time: i64, seed: i64) -> (Self, Arc<Mutex<Vec<&'static str>>>) {
            let calls = Arc::new(Mutex::new(Vec::new()));
            let entity = Entity::from_raw(0);
            (
                TestCtx { game_time, entity, rng: JavaRandomLcg::new(seed), calls: calls.clone() },
                calls,
            )
        }

        fn tick(&mut self) {
            self.game_time += 1;
        }
    }

    impl BrainContext for TestCtx {
        fn game_time(&self) -> i64 {
            self.game_time
        }
        fn entity(&self) -> Entity {
            self.entity
        }
        fn random(&mut self) -> &mut JavaRandomLcg {
            &mut self.rng
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    // ── dummy behaviors / sensors ──

    struct DummyBehavior {
        name: &'static str,
        condition: &'static [(MemoryModuleType, MemoryStatus)],
        min: i32,
        max: i32,
        can_continue: bool,
        calls: Arc<Mutex<Vec<&'static str>>>,
    }

    impl Behavior for DummyBehavior {
        fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
            self.condition
        }
        fn check_extra_start_conditions(
            &mut self,
            _memories: &BrainMemories,
            _ctx: &mut dyn BrainContext,
        ) -> bool {
            true
        }
        fn start(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext, _game_time: i64) {
            self.calls.lock().unwrap().push(self.name);
        }
        fn tick(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) {
            self.calls.lock().unwrap().push(self.name);
        }
        fn stop(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) {
            self.calls.lock().unwrap().push(self.name);
        }
        fn can_still_use(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
            self.can_continue
        }
        fn min_duration(&self) -> i32 {
            self.min
        }
        fn max_duration(&self) -> i32 {
            self.max
        }
        fn debug_name(&self) -> &'static str {
            self.name
        }
    }

    struct RecordingSensor {
        requires: &'static [MemoryModuleType],
        rate: i32,
        writes: &'static [(MemoryModuleType, MemoryValue)],
        calls: Arc<Mutex<Vec<&'static str>>>,
    }

    impl Sensor for RecordingSensor {
        fn requires(&self) -> &'static [MemoryModuleType] {
            self.requires
        }
        fn do_tick(&mut self, memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) {
            self.calls.lock().unwrap().push("sensor");
            for (t, v) in self.writes {
                memories.set_memory(*t, v.clone());
            }
        }
        fn scan_rate(&self) -> i32 {
            self.rate
        }
    }

    // ── ExpirableValue ──

    #[test]
    fn expirable_value_semantics() {
        let mut v = ExpirableValue::of(5);
        assert_eq!(v.get_value(), &5);
        assert_eq!(v.get_time_to_live(), i64::MAX);
        assert!(!v.can_expire());
        assert!(!v.has_expired());
        v.tick();
        assert_eq!(v.get_time_to_live(), i64::MAX); // no expiry → no decrement

        let mut w = ExpirableValue::with_ttl(7, 2);
        assert!(w.can_expire());
        assert_eq!(w.get_time_to_live(), 2);
        assert!(!w.has_expired());
        w.tick();
        assert_eq!(w.get_time_to_live(), 1);
        assert!(!w.has_expired());
        w.tick();
        assert_eq!(w.get_time_to_live(), 0);
        assert!(w.has_expired()); // ttl <= 0
    }

    // ── names / ordering ──

    #[test]
    fn activity_names_and_order() {
        assert_eq!(Activity::Core.name(), "core");
        assert_eq!(Activity::Idle.name(), "idle");
        assert_eq!(Activity::PlayDead.name(), "play_dead");
        assert_eq!(Activity::Dig.name(), "dig");
        // Registration order (0..25) — the variant order is the registry order.
        let all = [
            Activity::Core,
            Activity::Idle,
            Activity::Work,
            Activity::Play,
            Activity::Rest,
            Activity::Meet,
            Activity::Panic,
            Activity::Raid,
            Activity::PreRaid,
            Activity::Hide,
            Activity::Fight,
            Activity::Celebrate,
            Activity::AdmireItem,
            Activity::Avoid,
            Activity::Ride,
            Activity::PlayDead,
            Activity::LongJump,
            Activity::Ram,
            Activity::Tongue,
            Activity::Swim,
            Activity::LaySpawn,
            Activity::Sniff,
            Activity::Investigate,
            Activity::Roar,
            Activity::Emerge,
            Activity::Dig,
        ];
        for (i, a) in all.iter().enumerate() {
            assert_eq!(*a as usize, i, "activity {} out of registry order", a.name());
        }
    }

    #[test]
    fn memory_module_type_names() {
        assert_eq!(MemoryModuleType::Dummy.name(), "dummy");
        assert_eq!(MemoryModuleType::Home.name(), "home");
        assert_eq!(MemoryModuleType::NearestLivingEntities.name(), "mobs");
        assert_eq!(MemoryModuleType::WalkTarget.name(), "walk_target");
        assert_eq!(MemoryModuleType::PlayDeadTicks.name(), "play_dead_ticks");
        assert_eq!(MemoryModuleType::HasHuntingCooldown.name(), "has_hunting_cooldown");
        assert_eq!(MemoryModuleType::BreezeLeavingWater.name(), "breeze_leaving_water");
    }

    // ── memory semantics ──

    #[test]
    fn check_memory_status_semantics() {
        let mut memories = BrainMemories::new();
        memories.register(MemoryModuleType::WalkTarget);
        // Registered but empty.
        assert!(!memories.check_memory(MemoryModuleType::WalkTarget, MemoryStatus::ValuePresent));
        assert!(memories.check_memory(MemoryModuleType::WalkTarget, MemoryStatus::ValueAbsent));
        assert!(memories.check_memory(MemoryModuleType::WalkTarget, MemoryStatus::Registered));
        // Unregistered fails EVERY status, even REGISTERED (MC `optional == null ? false`).
        assert!(!memories.check_memory(MemoryModuleType::Home, MemoryStatus::Registered));
        assert!(!memories.check_memory(MemoryModuleType::Home, MemoryStatus::ValuePresent));
        assert!(!memories.check_memory(MemoryModuleType::Home, MemoryStatus::ValueAbsent));

        memories.set_memory(MemoryModuleType::WalkTarget, MemoryValue::BlockPos([1, 2, 3]));
        assert!(memories.check_memory(MemoryModuleType::WalkTarget, MemoryStatus::ValuePresent));
        assert!(!memories.check_memory(MemoryModuleType::WalkTarget, MemoryStatus::ValueAbsent));
        assert!(memories.has_memory_value(MemoryModuleType::WalkTarget));
        assert_eq!(
            memories.get_memory(MemoryModuleType::WalkTarget),
            Some(&MemoryValue::BlockPos([1, 2, 3]))
        );
    }

    #[test]
    fn set_memory_unregistered_is_noop() {
        let mut memories = BrainMemories::new();
        // No registration → setMemoryInternal silently drops it.
        memories.set_memory(MemoryModuleType::Home, MemoryValue::BlockPos([0, 0, 0]));
        assert!(!memories.check_memory(MemoryModuleType::Home, MemoryStatus::Registered));
    }

    #[test]
    fn empty_collection_value_erases() {
        let mut memories = BrainMemories::new();
        memories.register(MemoryModuleType::NearestLivingEntities);
        memories.set_memory(
            MemoryModuleType::NearestLivingEntities,
            MemoryValue::EntityList(Vec::new()),
        );
        // MC `isEmptyCollection` → erase.
        assert!(!memories.has_memory_value(MemoryModuleType::NearestLivingEntities));
        assert!(memories.check_memory(MemoryModuleType::NearestLivingEntities, MemoryStatus::ValueAbsent));

        // A non-empty list stays.
        memories.set_memory(
            MemoryModuleType::NearestLivingEntities,
            MemoryValue::EntityList(vec![Entity::from_raw(9).id()]),
        );
        assert!(memories.has_memory_value(MemoryModuleType::NearestLivingEntities));
    }

    #[test]
    fn memory_expiry_matches_mc_ticks() {
        let (mut ctx, _) = TestCtx::new(100, 1);
        let mut brain = Brain::new(&[MemoryModuleType::PlayDeadTicks], Vec::new(), &mut ctx.rng);
        brain.set_memory_with_expiry(MemoryModuleType::PlayDeadTicks, MemoryValue::Int(200), 2);

        // Tick at T=100: forget checks hasExpired(2<=0? no), then ticks ttl → 1.
        brain.tick(&mut ctx);
        assert!(brain.has_memory_value(MemoryModuleType::PlayDeadTicks));
        assert_eq!(
            brain.get_memory(MemoryModuleType::PlayDeadTicks),
            Some(&MemoryValue::Int(200))
        );
        assert_eq!(brain.get_time_until_expiry(MemoryModuleType::PlayDeadTicks), 1);

        // Tick at T=101: hasExpired(1<=0? no), tick ttl → 0. Still visible
        // (MC checks expiry *before* the tick that reaches 0).
        ctx.tick();
        brain.tick(&mut ctx);
        assert!(brain.has_memory_value(MemoryModuleType::PlayDeadTicks));
        assert_eq!(brain.get_time_until_expiry(MemoryModuleType::PlayDeadTicks), 0);

        // Tick at T=102: hasExpired(0<=0? yes) → erased before behaviors run.
        ctx.tick();
        brain.tick(&mut ctx);
        assert!(!brain.has_memory_value(MemoryModuleType::PlayDeadTicks));
        assert_eq!(brain.get_time_until_expiry(MemoryModuleType::PlayDeadTicks), 0);
    }

    #[test]
    fn set_memory_without_expiry_never_expires() {
        let (mut ctx, _) = TestCtx::new(0, 1);
        let mut brain = Brain::new(&[MemoryModuleType::IsPanicking], Vec::new(), &mut ctx.rng);
        brain.set_memory(MemoryModuleType::IsPanicking, MemoryValue::Bool(true));
        for _ in 0..100 {
            ctx.tick();
            brain.tick(&mut ctx);
        }
        assert!(brain.has_memory_value(MemoryModuleType::IsPanicking));
        assert_eq!(brain.get_memory(MemoryModuleType::IsPanicking), Some(&MemoryValue::Bool(true)));
    }

    // ── behavior scheduling ──

    #[test]
    fn create_priority_pairs_increments() {
        let (mut ctx, _) = TestCtx::new(0, 1);
        let mut brain = Brain::new(&[], Vec::new(), &mut ctx.rng);
        brain.add_activity(
            Activity::Core,
            0,
            vec![
                Box::new(DummyBehavior {
                    name: "b0",
                    condition: &[],
                    min: 60,
                    max: 60,
                    can_continue: false,
                    calls: Arc::new(Mutex::new(Vec::new())),
                }),
                Box::new(DummyBehavior {
                    name: "b1",
                    condition: &[],
                    min: 60,
                    max: 60,
                    can_continue: false,
                    calls: Arc::new(Mutex::new(Vec::new())),
                }),
                Box::new(DummyBehavior {
                    name: "b2",
                    condition: &[],
                    min: 60,
                    max: 60,
                    can_continue: false,
                    calls: Arc::new(Mutex::new(Vec::new())),
                }),
            ],
        );
        // MC `createPriorityPairs(0, list)` → priorities 0, 1, 2.
        let keys: Vec<i32> = brain.available_behaviors_by_priority.keys().copied().collect();
        assert_eq!(keys, vec![0, 1, 2]);
        // Every activity slot holds the single activity with one control.
        for (_, activities) in brain.available_behaviors_by_priority.iter() {
            assert_eq!(activities.len(), 1);
            assert_eq!(activities[0].1.len(), 1);
        }
    }

    #[test]
    fn behavior_duration_roll_and_timeout() {
        let (mut ctx, calls) = TestCtx::new(1000, 42);
        let mut brain = Brain::new(&[], Vec::new(), &mut ctx.rng);
        brain.set_core_activities(&[Activity::Core]);
        brain.add_activity(
            Activity::Core,
            0,
            vec![Box::new(DummyBehavior {
                name: "dur",
                condition: &[],
                min: 10,
                max: 20,
                can_continue: true,
                calls: calls.clone(),
            })],
        );
        brain.use_default_activity(); // default = IDLE, but core is active
        // Activate CORE by switching to a valid activity — requirements empty
        // means no activity is "valid" via set_active_activity_if_possible;
        // use set_active_activity_to_first_valid with CORE (no requirements
        // registered → false). Instead rely on use_default_activity? Default is
        // IDLE which was never registered → set_active_activity still activates
        // it (requirements are only checked in the IfPossible path). CORE is in
        // core_activities so active regardless.
        brain.set_active_activity(Activity::Core);
        assert!(brain.is_active(Activity::Core));

        // First tick: MC's tickEachRunningBehavior collects the just-started
        // behavior in the same tick, so start + one tick both fire on tick one.
        brain.tick(&mut ctx);
        assert_eq!(calls.lock().unwrap().as_slice(), &["dur", "dur"]);
        // The RNG draw is consumed by try_start; find the exact draw used.
        // JavaRandomLcg::new(42) — first nextInt(11) value:
        let mut rng = JavaRandomLcg::new(42);
        let draw = rng.next_int(11);
        let expected_end = 1000 + 10 + draw as i64;
        // Pull the running control's endTimestamp.
        let running = brain.running_behaviors_debug();
        assert_eq!(running.len(), 1);
        let (_, _, ctl) = &running[0];
        assert_eq!(ctl.end_timestamp, expected_end);

        // Tick at exactly endTimestamp: `timedOut(i) = i > endTimestamp` is
        // false, so canStillUse keeps it running.
        ctx.game_time = expected_end;
        brain.tick(&mut ctx);
        assert_eq!(calls.lock().unwrap().len(), 3);
        assert_eq!(brain.running_behaviors_debug().len(), 1);

        // The tick at endTimestamp+1 times out → doStop.
        ctx.game_time = expected_end + 1;
        brain.tick(&mut ctx);
        assert_eq!(brain.running_behaviors_debug().len(), 0);
        assert_eq!(calls.lock().unwrap().len(), 4); // stop() is the 4th call
    }

    #[test]
    fn default_can_still_use_is_false() {
        let (mut ctx, calls) = TestCtx::new(0, 1);
        let mut brain = Brain::new(&[], Vec::new(), &mut ctx.rng);
        brain.set_core_activities(&[Activity::Core]);
        brain.add_activity(
            Activity::Core,
            0,
            vec![Box::new(DummyBehavior {
                name: "once",
                condition: &[],
                min: 60,
                max: 60,
                can_continue: false, // default canStillUse=false
                calls: calls.clone(),
            })],
        );
        brain.set_active_activity(Activity::Core);
        brain.tick(&mut ctx);
        // Started (start called) and immediately stopped in the same tick
        // (tickOrStop sees canStillUse=false → doStop).
        assert_eq!(brain.running_behaviors_debug().len(), 0);
        assert!(calls.lock().unwrap().contains(&"once")); // start happened
    }

    // ── sensors ──

    #[test]
    fn sensor_scan_rate_timing() {
        // scan_rate 3. The initial timeToTick is overwritten to 0 so the first
        // doTick happens on the first tick; any seed works.
        let (mut ctx, calls) = TestCtx::new(0, 1);
        let mut brain = Brain::new(
            &[MemoryModuleType::IsInWater],
            vec![Box::new(RecordingSensor {
                requires: &[MemoryModuleType::IsInWater],
                rate: 3,
                writes: &[(MemoryModuleType::IsInWater, MemoryValue::Unit)],
                calls: calls.clone(),
            })],
            &mut ctx.rng,
        );
        brain.sensors[0].time_to_tick = 0;
        assert!(!brain.has_memory_value(MemoryModuleType::IsInWater));

        brain.tick(&mut ctx); // t1: 0 → -1 <= 0 → reset 3, doTick
        assert_eq!(calls.lock().unwrap().as_slice(), &["sensor"]);
        assert!(brain.has_memory_value(MemoryModuleType::IsInWater));

        brain.tick(&mut ctx); // t2: 3 → 2, no scan
        brain.tick(&mut ctx); // t3: 2 → 1, no scan
        brain.tick(&mut ctx); // t4: 1 → 0 <= 0 → reset 3, doTick (MC `--timeToTick <= 0`)
        assert_eq!(calls.lock().unwrap().len(), 2);
        brain.tick(&mut ctx); // t5: 3 → 2, no scan
        brain.tick(&mut ctx); // t6: 2 → 1, no scan
        brain.tick(&mut ctx); // t7: 1 → 0 <= 0 → reset 3, doTick
        assert_eq!(calls.lock().unwrap().len(), 3);
    }

    #[test]
    fn sensor_requires_registers_memories() {
        let (mut ctx, _) = TestCtx::new(0, 1);
        let brain = Brain::new(
            &[],
            vec![Box::new(RecordingSensor {
                requires: &[MemoryModuleType::NearestVisiblePlayer],
                rate: 20,
                writes: &[],
                calls: Arc::new(Mutex::new(Vec::new())),
            })],
            &mut ctx.rng,
        );
        // Registered via the sensor's requires() even though not in types[].
        assert!(brain.check_memory(MemoryModuleType::NearestVisiblePlayer, MemoryStatus::Registered));
        assert!(!brain.check_memory(MemoryModuleType::NearestVisiblePlayer, MemoryStatus::ValuePresent));
    }

    // ── activities ──

    #[test]
    fn activity_requirements_gate_switching() {
        let (mut ctx, _) = TestCtx::new(0, 1);
        let mut brain = Brain::new(&[MemoryModuleType::PlayDeadTicks], Vec::new(), &mut ctx.rng);
        brain.set_core_activities(&[Activity::Core]);
        brain.set_default_activity(Activity::Idle);
        // PLAY_DEAD requires PLAY_DEAD_TICKS present and erases it on stop.
        brain.add_activity_and_remove_memory_when_stopped(
            Activity::PlayDead,
            0,
            vec![Box::new(DummyBehavior {
                name: "pd",
                condition: &[(MemoryModuleType::PlayDeadTicks, MemoryStatus::ValuePresent)],
                min: 60,
                max: 60,
                can_continue: true,
                calls: Arc::new(Mutex::new(Vec::new())),
            })],
            MemoryModuleType::PlayDeadTicks,
        );
        brain.use_default_activity();
        assert_eq!(brain.get_active_non_core_activity(), Some(Activity::Idle));

        // Requirement not met → falls back to default (IDLE).
        brain.set_active_activity_if_possible(Activity::PlayDead);
        assert_eq!(brain.get_active_non_core_activity(), Some(Activity::Idle));

        // Set the requirement → switch succeeds.
        brain.set_memory_with_expiry(MemoryModuleType::PlayDeadTicks, MemoryValue::Int(200), 200);
        brain.set_active_activity_if_possible(Activity::PlayDead);
        assert_eq!(brain.get_active_non_core_activity(), Some(Activity::PlayDead));
    }

    #[test]
    fn activity_switch_erases_memories() {
        let (mut ctx, _) = TestCtx::new(0, 1);
        let mut brain = Brain::new(
            &[
                MemoryModuleType::WalkTarget,
                MemoryModuleType::AttackTarget,
                MemoryModuleType::PlayDeadTicks,
            ],
            Vec::new(),
            &mut ctx.rng,
        );
        brain.set_core_activities(&[Activity::Core]);
        brain.set_default_activity(Activity::Idle);
        // FIGHT erases ATTACK_TARGET when it stops (like the axolotl).
        brain.add_activity_and_remove_memory_when_stopped(
            Activity::Fight,
            0,
            Vec::new(),
            MemoryModuleType::AttackTarget,
        );
        brain.use_default_activity(); // IDLE active
        brain.set_memory(MemoryModuleType::WalkTarget, MemoryValue::BlockPos([1, 2, 3]));
        brain.set_memory(MemoryModuleType::AttackTarget, MemoryValue::Entity(5));

        // Entering FIGHT erases only the OTHER active activities' erase sets
        // (IDLE has none) — ATTACK_TARGET survives entering.
        brain.set_active_activity(Activity::Fight);
        assert!(brain.has_memory_value(MemoryModuleType::AttackTarget));
        assert!(brain.has_memory_value(MemoryModuleType::WalkTarget));
        assert_eq!(brain.get_active_non_core_activity(), Some(Activity::Fight));

        // Leaving FIGHT fires its erase set: ATTACK_TARGET is erased.
        brain.set_active_activity(Activity::Idle);
        assert!(!brain.has_memory_value(MemoryModuleType::AttackTarget));
        assert!(brain.has_memory_value(MemoryModuleType::WalkTarget));
        assert_eq!(brain.get_active_non_core_activity(), Some(Activity::Idle));
    }

    #[test]
    fn set_active_activity_first_valid() {
        let (mut ctx, _) = TestCtx::new(0, 1);
        let mut brain = Brain::new(&[MemoryModuleType::PlayDeadTicks], Vec::new(), &mut ctx.rng);
        brain.set_core_activities(&[Activity::Core]);
        brain.add_activity_and_remove_memory_when_stopped(
            Activity::PlayDead,
            0,
            Vec::new(),
            MemoryModuleType::PlayDeadTicks,
        );
        // PLAY_DEAD requires PLAY_DEAD_TICKS; not present → skip to IDLE
        // (IDLE has no registered requirements → not "valid" via requirements,
        // so nothing activates — matching MC when no activity requirements are met).
        brain.set_active_activity_to_first_valid(&[Activity::PlayDead, Activity::Fight, Activity::Idle]);
        assert_eq!(brain.get_active_non_core_activity(), None);

        brain.set_memory_with_expiry(MemoryModuleType::PlayDeadTicks, MemoryValue::Int(200), 200);
        brain.set_active_activity_to_first_valid(&[Activity::PlayDead, Activity::Fight, Activity::Idle]);
        assert_eq!(brain.get_active_non_core_activity(), Some(Activity::PlayDead));
    }

    #[test]
    fn update_activity_from_schedule_interval() {
        let (mut ctx, _) = TestCtx::new(0, 1);
        let mut brain = Brain::new(&[], Vec::new(), &mut ctx.rng);
        brain.set_core_activities(&[Activity::Core]);
        brain.set_default_activity(Activity::Idle);
        brain.use_default_activity();
        assert_eq!(brain.get_active_non_core_activity(), Some(Activity::Idle));

        // First call (lastScheduleUpdate = -9999): 0 - (-9999) > 20 → schedule
        // IDLE; already active → no change.
        brain.update_activity_from_schedule(0);
        assert_eq!(brain.last_schedule_update, 0);

        // Within 20 ticks: no re-evaluation.
        brain.update_activity_from_schedule(19);
        assert_eq!(brain.last_schedule_update, 0);

        // At exactly 20 ticks after the last update: 20 > 20 is false — MC's
        // `> 20` (not `>=`).
        brain.update_activity_from_schedule(20);
        assert_eq!(brain.last_schedule_update, 0);

        // At 21: re-evaluates.
        brain.update_activity_from_schedule(21);
        assert_eq!(brain.last_schedule_update, 21);
    }

    #[test]
    fn brain_tick_order_sensors_then_behaviors() {
        let (mut ctx, calls) = TestCtx::new(0, 1);
        let mut brain = Brain::new(
            &[MemoryModuleType::NearestVisiblePlayer],
            vec![Box::new(RecordingSensor {
                requires: &[MemoryModuleType::NearestVisiblePlayer],
                rate: 1,
                writes: &[],
                calls: calls.clone(),
            })],
            &mut ctx.rng,
        );
        brain.set_core_activities(&[Activity::Core]);
        brain.add_activity(
            Activity::Core,
            0,
            vec![Box::new(DummyBehavior {
                name: "b",
                condition: &[],
                min: 60,
                max: 60,
                can_continue: true,
                calls: calls.clone(),
            })],
        );
        brain.set_active_activity(Activity::Core);
        brain.tick(&mut ctx);
        // Sensor ran before the behavior started.
        assert_eq!(calls.lock().unwrap().as_slice(), &["sensor", "b", "b"]);
    }

    #[test]
    fn stop_all_stops_running_behaviors() {
        let (mut ctx, calls) = TestCtx::new(0, 1);
        let mut brain = Brain::new(&[], Vec::new(), &mut ctx.rng);
        brain.set_core_activities(&[Activity::Core]);
        brain.add_activity(
            Activity::Core,
            0,
            vec![Box::new(DummyBehavior {
                name: "s",
                condition: &[],
                min: 60,
                max: 60,
                can_continue: true,
                calls: calls.clone(),
            })],
        );
        brain.set_active_activity(Activity::Core);
        brain.tick(&mut ctx);
        assert_eq!(brain.running_behaviors_debug().len(), 1);
        brain.stop_all(&mut ctx);
        assert_eq!(brain.running_behaviors_debug().len(), 0);
    }

    // ── brain lifecycle ──

    #[test]
    fn is_brain_dead() {
        let (mut ctx, _) = TestCtx::new(0, 1);
        let brain = Brain::new(&[], Vec::new(), &mut ctx.rng);
        assert!(brain.is_brain_dead());
        let mut brain2 = Brain::new(&[MemoryModuleType::WalkTarget], Vec::new(), &mut ctx.rng);
        assert!(!brain2.is_brain_dead());
        brain2.clear_memories();
        assert!(!brain2.is_brain_dead()); // still registered slots
    }
}