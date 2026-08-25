//! MC sensor system — `TargetingConditions` + concrete sensors.
//!
//! 1:1 port of `net.minecraft.world.entity.ai.sensing` (the sensors the
//! engine's brain-based mobs use) plus `ai/targeting/TargetingConditions.java`.
//! `SensorType` mirrors the full registry (24 ids in registration order);
//! sensor types that depend on later phases (POI, piglin AI) return `None`
//! from `create()` until ported.
//!
//! Sensors receive `&mut BrainMemories` (the entity's brain memory map) plus a
//! `&mut dyn BrainContext` for world queries, exactly like behaviors.

use std::sync::Arc;

use crate::brain::{
    BrainContext, BrainMemories, MemoryModuleType, MemoryValue, NearestVisibleLivingEntities,
    Sensor,
};
use crate::combat::Difficulty;
use crate::{Entity, EntityType};
use metavox_core::item::ItemId;

// ── Entity type tags ─────────────────────────────────────────────────────

/// MC `EntityTypeTags.AXOLOTL_ALWAYS_HOSTILES`.
pub fn is_axolotl_always_hostile(t: Option<EntityType>) -> bool {
    matches!(t, Some(EntityType::Drowned) | Some(EntityType::Guardian) | Some(EntityType::ElderGuardian))
}

/// MC `EntityTypeTags.AXOLOTL_HUNT_TARGETS`.
pub fn is_axolotl_hunt_target(t: Option<EntityType>) -> bool {
    matches!(
        t,
        Some(EntityType::TropicalFish)
            | Some(EntityType::Pufferfish)
            | Some(EntityType::Salmon)
            | Some(EntityType::Cod)
            | Some(EntityType::Squid)
            | Some(EntityType::GlowSquid)
            | Some(EntityType::Tadpole)
    )
}

/// MC `EntityTypeTags.FOLLOWABLE_FRIENDLY_MOBS`.
pub fn is_followable_friendly_mob(t: Option<EntityType>) -> bool {
    matches!(
        t,
        Some(EntityType::Armadillo)
            | Some(EntityType::Bee)
            | Some(EntityType::Camel)
            | Some(EntityType::Cat)
            | Some(EntityType::Chicken)
            | Some(EntityType::Cow)
            | Some(EntityType::Donkey)
            | Some(EntityType::Fox)
            | Some(EntityType::Goat)
            | Some(EntityType::HappyGhast)
            | Some(EntityType::Horse)
            | Some(EntityType::SkeletonHorse)
            | Some(EntityType::Llama)
            | Some(EntityType::Mule)
            | Some(EntityType::Ocelot)
            | Some(EntityType::Panda)
            | Some(EntityType::Parrot)
            | Some(EntityType::Pig)
            | Some(EntityType::PolarBear)
            | Some(EntityType::Rabbit)
            | Some(EntityType::Sheep)
            | Some(EntityType::Sniffer)
            | Some(EntityType::Strider)
            | Some(EntityType::Villager)
            | Some(EntityType::Wolf)
    )
}

/// MC `ItemTags.NAUTILUS_FOOD` — `#minecraft:fishes` + `#minecraft:nautilus_bucket_food`.
fn is_nautilus_food(item: &ItemId) -> bool {
    matches!(
        item.0.as_str(),
        "minecraft:cod"
            | "minecraft:cooked_cod"
            | "minecraft:salmon"
            | "minecraft:cooked_salmon"
            | "minecraft:pufferfish"
            | "minecraft:tropical_fish"
            | "minecraft:pufferfish_bucket"
            | "minecraft:cod_bucket"
            | "minecraft:salmon_bucket"
            | "minecraft:tropical_fish_bucket"
    )
}

// ── TargetingConditions ──────────────────────────────────────────────────

/// MC `TargetingConditions` (ai/targeting/TargetingConditions.java).
///
/// `test(serverlevel, attacker, target)` — `attacker` is `None` when the
/// conditions are used by sensors/behaviors that scan without an attacker
/// entity (e.g. `NearestVisibleLivingEntitySensor`).
#[derive(Clone)]
pub struct TargetingConditions {
    is_combat: bool,
    range: f64,
    check_line_of_sight: bool,
    test_invisible: bool,
    selector: Option<Arc<dyn Fn(Entity, &dyn BrainContext) -> bool + Send + Sync>>,
}

impl TargetingConditions {
    /// MC `forCombat()`.
    pub fn for_combat() -> Self {
        Self {
            is_combat: true,
            range: -1.0,
            check_line_of_sight: true,
            test_invisible: true,
            selector: None,
        }
    }

    /// MC `forNonCombat()`.
    pub fn for_non_combat() -> Self {
        Self {
            is_combat: false,
            range: -1.0,
            check_line_of_sight: true,
            test_invisible: true,
            selector: None,
        }
    }

    /// MC `copy()`.
    pub fn copy(&self) -> Self {
        self.clone()
    }

    /// MC `range(d0)`.
    pub fn range(mut self, range: f64) -> Self {
        self.range = range;
        self
    }

    /// MC `ignoreLineOfSight()`.
    pub fn ignore_line_of_sight(mut self) -> Self {
        self.check_line_of_sight = false;
        self
    }

    /// MC `ignoreInvisibilityTesting()`.
    pub fn ignore_invisibility_testing(mut self) -> Self {
        self.test_invisible = false;
        self
    }

    /// MC `selector(Selector)`.
    pub fn selector(
        mut self,
        selector: Arc<dyn Fn(Entity, &dyn BrainContext) -> bool + Send + Sync>,
    ) -> Self {
        self.selector = Some(selector);
        self
    }

    /// MC `test(ServerLevel, @Nullable LivingEntity attacker, LivingEntity target)`.
    pub fn test(&self, ctx: &dyn BrainContext, attacker: Option<Entity>, target: Entity) -> bool {
        if attacker == Some(target) {
            return false;
        }
        if !can_be_seen_by_anyone(ctx, target) {
            return false;
        }
        if let Some(selector) = &self.selector {
            if !selector(target, ctx) {
                return false;
            }
        }
        match attacker {
            None => {
                if self.is_combat
                    && (!can_be_seen_as_enemy(ctx, target) || ctx.difficulty() == Difficulty::Peaceful)
                {
                    return false;
                }
            }
            Some(attacker_entity) => {
                if self.is_combat
                    && (!can_attack(ctx, attacker_entity, target)
                        || !ctx.can_attack_type(attacker_entity, target)
                        || ctx.is_allied_to(attacker_entity, target))
                {
                    return false;
                }
                if self.range > 0.0 {
                    let d0 = if self.test_invisible {
                        visibility_percent(ctx, Some(attacker_entity), target)
                    } else {
                        1.0
                    };
                    let d1 = (self.range * d0).max(2.0);
                    let d2 = ctx.distance_sq(attacker_entity, target);
                    if d2 > d1 * d1 {
                        return false;
                    }
                }
                if self.check_line_of_sight && ctx.is_mob(attacker_entity) {
                    if !ctx.has_line_of_sight(attacker_entity, target) {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// MC `LivingEntity.canBeSeenByAnyone()` — `!isSpectator() && isAlive()`.
fn can_be_seen_by_anyone(ctx: &dyn BrainContext, e: Entity) -> bool {
    !ctx.is_spectator(e) && ctx.is_alive(e)
}

/// MC `LivingEntity.canBeSeenAsEnemy()` — `!isInvulnerable() && canBeSeenByAnyone()`.
fn can_be_seen_as_enemy(ctx: &dyn BrainContext, e: Entity) -> bool {
    !ctx.is_invulnerable(e) && can_be_seen_by_anyone(ctx, e)
}

/// MC `Mob.canAttack(target)` — the default (non-overridden) behavior:
/// `!(target instanceof Player && difficulty == PEACEFUL) && target.canBeSeenAsEnemy()`.
fn can_attack(ctx: &dyn BrainContext, _attacker: Entity, target: Entity) -> bool {
    let peaceful_player = ctx.is_player(target) && ctx.difficulty() == Difficulty::Peaceful;
    !peaceful_player && can_be_seen_as_enemy(ctx, target)
}

/// MC `LivingEntity.getVisibilityPercent(attacker)`.
fn visibility_percent(
    ctx: &dyn BrainContext,
    attacker: Option<Entity>,
    target: Entity,
) -> f64 {
    let mut d0 = 1.0;
    if ctx.is_discrete(target) {
        d0 *= 0.8;
    }
    if ctx.is_invisible(target) {
        let d1 = match attacker {
            Some(a) => ctx.armor_cover_percentage(a) as f64,
            None => 1.0,
        };
        d0 *= 0.7 * d1.max(0.1);
    }
    if let Some(attacker_entity) = attacker {
        let head_disguised = match (ctx.entity_type(attacker_entity), ctx.head_item(attacker_entity)) {
            (Some(EntityType::Skeleton), Some(h)) => h.0 == "minecraft:skeleton_skull",
            (Some(EntityType::Zombie), Some(h)) => h.0 == "minecraft:zombie_head",
            (Some(EntityType::Piglin), Some(h)) => h.0 == "minecraft:piglin_head",
            (Some(EntityType::PiglinBrute), Some(h)) => h.0 == "minecraft:piglin_head",
            (Some(EntityType::Creeper), Some(h)) => h.0 == "minecraft:creeper_head",
            _ => false,
        };
        if head_disguised {
            d0 *= 0.5;
        }
    }
    d0
}

// ── Sensor statics ───────────────────────────────────────────────────────

/// MC `Sensor.isEntityTargetable` — the non-combat conditions, with
/// invisibility testing skipped when the target is the mob's attack target.
pub fn is_entity_targetable(
    memories: &BrainMemories,
    ctx: &dyn BrainContext,
    owner: Entity,
    target: Entity,
) -> bool {
    let follow = ctx.follow_range(owner);
    let conditions = if memories.is_memory_value(
        MemoryModuleType::AttackTarget,
        &MemoryValue::Entity(target.id()),
    ) {
        TargetingConditions::for_non_combat()
            .range(follow)
            .ignore_invisibility_testing()
    } else {
        TargetingConditions::for_non_combat().range(follow)
    };
    conditions.test(ctx, Some(owner), target)
}

/// MC `Sensor.isEntityAttackable` — the combat conditions, with invisibility
/// testing skipped when the target is the mob's attack target.
pub fn is_entity_attackable(
    memories: &BrainMemories,
    ctx: &dyn BrainContext,
    owner: Entity,
    target: Entity,
) -> bool {
    let follow = ctx.follow_range(owner);
    let conditions = if memories.is_memory_value(
        MemoryModuleType::AttackTarget,
        &MemoryValue::Entity(target.id()),
    ) {
        TargetingConditions::for_combat()
            .range(follow)
            .ignore_invisibility_testing()
    } else {
        TargetingConditions::for_combat().range(follow)
    };
    conditions.test(ctx, Some(owner), target)
}

/// MC `Sensor.isEntityAttackableIgnoringLineOfSight`.
pub fn is_entity_attackable_ignoring_line_of_sight(
    memories: &BrainMemories,
    ctx: &dyn BrainContext,
    owner: Entity,
    target: Entity,
) -> bool {
    let follow = ctx.follow_range(owner);
    let conditions = if memories.is_memory_value(
        MemoryModuleType::AttackTarget,
        &MemoryValue::Entity(target.id()),
    ) {
        TargetingConditions::for_combat()
            .range(follow)
            .ignore_line_of_sight()
            .ignore_invisibility_testing()
    } else {
        TargetingConditions::for_combat().range(follow).ignore_line_of_sight()
    };
    conditions.test(ctx, Some(owner), target)
}

/// MC `Sensor.rememberPositives` — a predicate that stays true for `n` more
/// calls after the last positive result (the `AtomicInteger` starts at 0).
pub fn remember_positives<T, U>(
    n: i32,
    test: impl Fn(&T, &U) -> bool + 'static,
) -> Box<dyn FnMut(&T, &U) -> bool + 'static> {
    let mut counter: i32 = 0;
    Box::new(move |a: &T, b: &U| {
        if test(a, b) {
            counter = n;
            true
        } else {
            counter -= 1;
            counter >= 0
        }
    })
}

// ── SensorType registry ──────────────────────────────────────────────────

/// MC `SensorType` registry — all 24 ids in registration order
/// (`SensorType.java`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SensorType {
    Dummy,
    NearestItems,
    NearestLivingEntities,
    NearestPlayers,
    NearestBed,
    HurtBy,
    VillagerHostiles,
    VillagerBabies,
    SecondaryPois,
    GolemDetected,
    ArmadilloScareDetected,
    PiglinSpecificSensor,
    PiglinBruteSpecificSensor,
    HoglinSpecificSensor,
    NearestAdult,
    NearestAdultAnyType,
    AxolotlAttackables,
    FoodTemptations,
    FrogTemptations,
    NautilusTemptations,
    FrogAttackables,
    IsInWater,
    WardenEntitySensor,
    BreezeAttackEntitySensor,
}

impl SensorType {
    /// MC registry id string.
    pub fn name(self) -> &'static str {
        match self {
            SensorType::Dummy => "dummy",
            SensorType::NearestItems => "nearest_items",
            SensorType::NearestLivingEntities => "nearest_living_entities",
            SensorType::NearestPlayers => "nearest_players",
            SensorType::NearestBed => "nearest_bed",
            SensorType::HurtBy => "hurt_by",
            SensorType::VillagerHostiles => "villager_hostiles",
            SensorType::VillagerBabies => "villager_babies",
            SensorType::SecondaryPois => "secondary_pois",
            SensorType::GolemDetected => "golem_detected",
            SensorType::ArmadilloScareDetected => "armadillo_scare_detected",
            SensorType::PiglinSpecificSensor => "piglin_specific_sensor",
            SensorType::PiglinBruteSpecificSensor => "piglin_brute_specific_sensor",
            SensorType::HoglinSpecificSensor => "hoglin_specific_sensor",
            SensorType::NearestAdult => "nearest_adult",
            SensorType::NearestAdultAnyType => "nearest_adult_any_type",
            SensorType::AxolotlAttackables => "axolotl_attackables",
            SensorType::FoodTemptations => "food_temptations",
            SensorType::FrogTemptations => "frog_temptations",
            SensorType::NautilusTemptations => "nautilus_temptations",
            SensorType::FrogAttackables => "frog_attackables",
            SensorType::IsInWater => "is_in_water",
            SensorType::WardenEntitySensor => "warden_entity_sensor",
            SensorType::BreezeAttackEntitySensor => "breeze_attack_entity_sensor",
        }
    }

    /// MC `SensorType.create()`. Returns `None` for sensor types whose
    /// dependencies are ported in later phases (POI in #88, piglin AI in
    /// #87/#88).
    pub fn create(self) -> Option<Box<dyn Sensor>> {
        match self {
            SensorType::Dummy => Some(Box::new(DummySensor)),
            SensorType::NearestItems => Some(Box::new(NearestItemSensor)),
            SensorType::NearestLivingEntities => Some(Box::new(NearestLivingEntitySensor)),
            SensorType::NearestPlayers => Some(Box::new(PlayerSensor)),
            SensorType::NearestBed => None,
            SensorType::HurtBy => Some(Box::new(HurtBySensor)),
            SensorType::VillagerHostiles => Some(Box::new(VillagerHostilesSensor)),
            SensorType::VillagerBabies => Some(Box::new(VillagerBabiesSensor)),
            SensorType::SecondaryPois => None,
            SensorType::GolemDetected => None,
            SensorType::ArmadilloScareDetected => Some(Box::new(MobSensor::armadillo_scare_detected())),
            SensorType::PiglinSpecificSensor => None,
            SensorType::PiglinBruteSpecificSensor => None,
            SensorType::HoglinSpecificSensor => None,
            SensorType::NearestAdult => Some(Box::new(AdultSensor::new())),
            SensorType::NearestAdultAnyType => Some(Box::new(AdultSensorAnyType::new())),
            SensorType::AxolotlAttackables => Some(Box::new(AxolotlAttackablesSensor)),
            SensorType::FoodTemptations => Some(Box::new(TemptingSensor::for_animal())),
            SensorType::FrogTemptations => Some(Box::new(TemptingSensor::new(|item| {
                item.0 == "minecraft:slime_ball"
            }))),
            SensorType::NautilusTemptations => {
                Some(Box::new(TemptingSensor::new(is_nautilus_food)))
            }
            SensorType::FrogAttackables => Some(Box::new(FrogAttackablesSensor)),
            SensorType::IsInWater => Some(Box::new(IsInWaterSensor)),
            SensorType::WardenEntitySensor => Some(Box::new(WardenEntitySensor)),
            SensorType::BreezeAttackEntitySensor => Some(Box::new(BreezeAttackEntitySensor)),
        }
    }
}

// ── Dummy ────────────────────────────────────────────────────────────────

/// MC `DummySensor` — tick does nothing, requires nothing.
pub struct DummySensor;

impl Sensor for DummySensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[]
    }
    fn do_tick(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) {}
}

// ── NearestLivingEntitySensor ────────────────────────────────────────────

/// MC `NearestLivingEntitySensor` — fills `NEAREST_LIVING_ENTITIES` (sorted
/// by squared distance within `FOLLOW_RANGE`) and
/// `NEAREST_VISIBLE_LIVING_ENTITIES` (the same list with lazy LoS).
pub struct NearestLivingEntitySensor;

impl Sensor for NearestLivingEntitySensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
        ]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let owner = ctx.entity();
        let follow = ctx.follow_range(owner);
        // MC predicate: `entity != mob && entity.isAlive()`.
        let mut list: Vec<Entity> = ctx
            .living_entities_near(owner, follow)
            .into_iter()
            .filter(|e| *e != owner && ctx.is_alive(*e))
            .collect();
        list.sort_by(|a, b| {
            ctx.distance_sq(owner, *a)
                .partial_cmp(&ctx.distance_sq(owner, *b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        memories.set_memory(
            MemoryModuleType::NearestLivingEntities,
            MemoryValue::EntityList(list.iter().map(|e| e.id()).collect()),
        );
        memories.set_memory(
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryValue::NearestVisibleLivingEntities(NearestVisibleLivingEntities {
                owner,
                nearby: list,
            }),
        );
    }
}

/// MC `NearestVisibleLivingEntitySensor.doTick` — shared by the sensors that
/// find the closest matching visible entity and store it in `memory`.
fn nearest_visible_do_tick(
    memories: &mut BrainMemories,
    ctx: &mut dyn BrainContext,
    memory: MemoryModuleType,
    is_matching: impl Fn(&BrainMemories, &dyn BrainContext, Entity, Entity) -> bool,
) {
    let owner = ctx.entity();
    let found = match memories.get_memory(MemoryModuleType::NearestVisibleLivingEntities) {
        Some(MemoryValue::NearestVisibleLivingEntities(nvle)) => {
            nvle.find_closest(ctx, |e| is_matching(memories, ctx, owner, e))
        }
        _ => None,
    };
    memories.set_memory_opt(memory, found.map(|e| MemoryValue::Entity(e.id())));
}

// ── PlayerSensor ─────────────────────────────────────────────────────────

/// MC `PlayerSensor` — nearby players sorted by distance, then the visible
/// (targetable) and attackable subsets.
pub struct PlayerSensor;

impl Sensor for PlayerSensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[
            MemoryModuleType::NearestPlayers,
            MemoryModuleType::NearestVisiblePlayer,
            MemoryModuleType::NearestVisibleAttackablePlayer,
            MemoryModuleType::NearestVisibleAttackablePlayers,
        ]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let owner = ctx.entity();
        let follow = ctx.follow_range(owner);
        let mut players: Vec<Entity> = ctx
            .players()
            .into_iter()
            .filter(|p| !ctx.is_spectator(*p))
            .filter(|p| ctx.closer_than(owner, *p, follow))
            .collect();
        players.sort_by(|a, b| {
            ctx.distance_sq(owner, *a)
                .partial_cmp(&ctx.distance_sq(owner, *b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        memories.set_memory(
            MemoryModuleType::NearestPlayers,
            MemoryValue::EntityList(players.iter().map(|p| p.id()).collect()),
        );
        let targetable: Vec<Entity> = players
            .iter()
            .copied()
            .filter(|p| is_entity_targetable(memories, ctx, owner, *p))
            .collect();
        memories.set_memory_opt(
            MemoryModuleType::NearestVisiblePlayer,
            targetable.first().map(|p| MemoryValue::Entity(p.id())),
        );
        let attackable: Vec<Entity> = targetable
            .iter()
            .copied()
            .filter(|p| is_entity_attackable(memories, ctx, owner, *p))
            .collect();
        // Empty list erases the memory via `setMemoryInternal` (MC behavior).
        memories.set_memory(
            MemoryModuleType::NearestVisibleAttackablePlayers,
            MemoryValue::EntityList(attackable.iter().map(|p| p.id()).collect()),
        );
        memories.set_memory_opt(
            MemoryModuleType::NearestVisibleAttackablePlayer,
            attackable.first().map(|p| MemoryValue::Entity(p.id())),
        );
    }
}

// ── HurtBySensor ─────────────────────────────────────────────────────────

/// MC `HurtBySensor` — mirrors `HURT_BY` from the last damage source and
/// `HURT_BY_ENTITY` (the damage source's entity, if living and alive).
pub struct HurtBySensor;

impl Sensor for HurtBySensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[MemoryModuleType::HurtBy, MemoryModuleType::HurtByEntity]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let owner = ctx.entity();
        if let Some(source) = ctx.last_damage_source(owner) {
            memories.set_memory(MemoryModuleType::HurtBy, MemoryValue::DamageSource(source));
            if let Some(e) = ctx.damage_source_entity(source) {
                if ctx.is_living_entity(e) {
                    memories.set_memory(MemoryModuleType::HurtByEntity, MemoryValue::Entity(e.id()));
                }
            }
        } else {
            memories.erase_memory(MemoryModuleType::HurtBy);
        }
        if let Some(MemoryValue::Entity(id)) = memories.get_memory(MemoryModuleType::HurtByEntity) {
            let e = Entity::from_raw(*id);
            if !ctx.is_alive(e) || !ctx.same_level(e, owner) {
                memories.erase_memory(MemoryModuleType::HurtByEntity);
            }
        }
    }
}

// ── VillagerHostilesSensor ───────────────────────────────────────────────

/// MC `VillagerHostilesSensor` — the nearest hostile within its
/// acceptable-distance map.
pub struct VillagerHostilesSensor;

/// MC `VillagerHostilesSensor.ACCEPTABLE_DISTANCE_FROM_HOSTILES`.
fn acceptable_hostile_distance(t: Option<EntityType>) -> Option<f32> {
    Some(match t {
        Some(EntityType::Drowned) => 8.0,
        Some(EntityType::Evoker) => 12.0,
        Some(EntityType::Husk) => 8.0,
        Some(EntityType::Illusioner) => 12.0,
        Some(EntityType::Pillager) => 15.0,
        Some(EntityType::Ravager) => 12.0,
        Some(EntityType::Vex) => 8.0,
        Some(EntityType::Vindicator) => 10.0,
        Some(EntityType::Zoglin) => 10.0,
        Some(EntityType::Zombie) => 8.0,
        Some(EntityType::ZombieVillager) => 8.0,
        _ => return None,
    })
}

impl Sensor for VillagerHostilesSensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[MemoryModuleType::NearestHostile]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        nearest_visible_do_tick(
            memories,
            ctx,
            MemoryModuleType::NearestHostile,
            |_memories, ctx, owner, target| {
                let f = match acceptable_hostile_distance(ctx.entity_type(target)) {
                    Some(f) => f as f64,
                    None => return false,
                };
                ctx.distance_sq(target, owner) <= f * f
            },
        );
    }
}

// ── VillagerBabiesSensor ─────────────────────────────────────────────────

/// MC `VillagerBabiesSensor` — visible villager babies.
pub struct VillagerBabiesSensor;

impl Sensor for VillagerBabiesSensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[MemoryModuleType::VisibleVillagerBabies]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let nvle = match memories.get_memory(MemoryModuleType::NearestVisibleLivingEntities) {
            Some(MemoryValue::NearestVisibleLivingEntities(nvle)) => nvle.clone(),
            _ => NearestVisibleLivingEntities::empty(),
        };
        let babies = nvle.find_all(ctx, |e| {
            ctx.entity_type(e) == Some(EntityType::Villager) && ctx.is_baby(e)
        });
        // MC `ImmutableList.copyOf` — an empty list erases via setMemoryInternal.
        memories.set_memory(
            MemoryModuleType::VisibleVillagerBabies,
            MemoryValue::EntityList(babies.iter().map(|e| e.id()).collect()),
        );
    }
}

// ── AdultSensor ──────────────────────────────────────────────────────────

/// MC `AdultSensor` — the nearest visible adult of the same type.
pub struct AdultSensor {
    any_type: bool,
}

impl AdultSensor {
    /// MC `AdultSensor()`.
    pub fn new() -> Self {
        Self { any_type: false }
    }

    fn is_adult(&self, ctx: &dyn BrainContext, owner: Entity, e: Entity) -> bool {
        if self.any_type {
            is_followable_friendly_mob(ctx.entity_type(e)) && !ctx.is_baby(e)
        } else {
            ctx.entity_type(e) == ctx.entity_type(owner) && !ctx.is_baby(e)
        }
    }
}

impl Default for AdultSensor {
    fn default() -> Self {
        Self::new()
    }
}

impl Sensor for AdultSensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[
            MemoryModuleType::NearestVisibleAdult,
            MemoryModuleType::NearestVisibleLivingEntities,
        ]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let owner = ctx.entity();
        if let Some(MemoryValue::NearestVisibleLivingEntities(nvle)) =
            memories.get_memory(MemoryModuleType::NearestVisibleLivingEntities)
        {
            let found = nvle.find_closest(ctx, |e| self.is_adult(ctx, owner, e));
            memories.set_memory_opt(
                MemoryModuleType::NearestVisibleAdult,
                found.map(|e| MemoryValue::Entity(e.id())),
            );
        }
    }
}

/// MC `AdultSensorAnyType` — the nearest visible adult of any
/// `FOLLOWABLE_FRIENDLY_MOBS` type.
pub struct AdultSensorAnyType;

impl AdultSensorAnyType {
    /// MC `AdultSensorAnyType()`.
    pub fn new() -> Self {
        Self
    }
}

impl Default for AdultSensorAnyType {
    fn default() -> Self {
        Self::new()
    }
}

impl Sensor for AdultSensorAnyType {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[
            MemoryModuleType::NearestVisibleAdult,
            MemoryModuleType::NearestVisibleLivingEntities,
        ]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        if let Some(MemoryValue::NearestVisibleLivingEntities(nvle)) =
            memories.get_memory(MemoryModuleType::NearestVisibleLivingEntities)
        {
            let found = nvle.find_closest(ctx, |e| {
                is_followable_friendly_mob(ctx.entity_type(e)) && !ctx.is_baby(e)
            });
            memories.set_memory_opt(
                MemoryModuleType::NearestVisibleAdult,
                found.map(|e| MemoryValue::Entity(e.id())),
            );
        }
    }
}

// ── AxolotlAttackablesSensor ─────────────────────────────────────────────

/// MC `AxolotlAttackablesSensor` — the nearest attackable target within 8
/// blocks, in water, either an `AXOLOTL_ALWAYS_HOSTILES` type or an
/// `AXOLOTL_HUNT_TARGETS` type while not on a hunting cooldown.
pub struct AxolotlAttackablesSensor;

impl Sensor for AxolotlAttackablesSensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[MemoryModuleType::NearestAttackable]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        nearest_visible_do_tick(
            memories,
            ctx,
            MemoryModuleType::NearestAttackable,
            |memories, ctx, owner, target| {
                let close = ctx.distance_sq(target, owner) <= 64.0;
                let in_water = ctx.is_in_water(target);
                let hostile = is_axolotl_always_hostile(ctx.entity_type(target));
                let hunt = !memories.has_memory_value(MemoryModuleType::HasHuntingCooldown)
                    && is_axolotl_hunt_target(ctx.entity_type(target));
                close
                    && in_water
                    && (hostile || hunt)
                    && is_entity_attackable(memories, ctx, owner, target)
            },
        );
    }
}

// ── FrogAttackablesSensor ────────────────────────────────────────────────

/// MC `FrogAttackablesSensor` — the nearest attackable target within 10
/// blocks that the frog can eat, excluding unreachable tongue targets while
/// on a hunting cooldown.
pub struct FrogAttackablesSensor;

impl Sensor for FrogAttackablesSensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[MemoryModuleType::NearestAttackable]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        nearest_visible_do_tick(
            memories,
            ctx,
            MemoryModuleType::NearestAttackable,
            |memories, ctx, owner, target| {
                let eligible = !memories.has_memory_value(MemoryModuleType::HasHuntingCooldown)
                    && is_entity_attackable(memories, ctx, owner, target)
                    && ctx.can_eat(owner, target)
                    && !is_unreachable_tongue_target(memories, target);
                eligible && ctx.closer_than(target, owner, 10.0)
            },
        );
    }
}

/// MC `isUnreachableAttackTarget` — `UNREACHABLE_TONGUE_TARGETS.contains(uuid)`.
fn is_unreachable_tongue_target(memories: &BrainMemories, target: Entity) -> bool {
    matches!(
        memories.get_memory(MemoryModuleType::UnreachableTongueTargets),
        Some(MemoryValue::EntityList(ids)) if ids.contains(&target.id())
    )
}

// ── MobSensor (armadillo) ────────────────────────────────────────────────

/// MC `MobSensor<T>` — sets `toSet` with an expiry when `mobTest` passes for
/// any nearby entity, while `readyTest` holds.
pub struct MobSensor {
    scan_rate: i32,
    mob_test: Box<dyn Fn(&dyn BrainContext, Entity, Entity) -> bool + Send + Sync>,
    ready_test: Box<dyn Fn(&dyn BrainContext, Entity) -> bool + Send + Sync>,
    to_set: MemoryModuleType,
    memory_time_to_live: i64,
}

impl MobSensor {
    /// MC `MobSensor(scanRate, mobTest, readyTest, toSet, memoryTimeToLive)`.
    pub fn new(
        scan_rate: i32,
        mob_test: Box<dyn Fn(&dyn BrainContext, Entity, Entity) -> bool + Send + Sync>,
        ready_test: Box<dyn Fn(&dyn BrainContext, Entity) -> bool + Send + Sync>,
        to_set: MemoryModuleType,
        memory_time_to_live: i64,
    ) -> Self {
        Self { scan_rate, mob_test, ready_test, to_set, memory_time_to_live }
    }

    /// MC `SensorType.ARMADILLO_SCARE_DETECTED` factory:
    /// `new MobSensor<>(5, Armadillo::isScaredBy, Armadillo::canStayRolledUp,
    /// DANGER_DETECTED_RECENTLY, 80)`.
    pub fn armadillo_scare_detected() -> Self {
        Self::new(
            5,
            Box::new(|ctx, armadillo, other| ctx.is_scared_by(armadillo, other)),
            Box::new(|ctx, armadillo| ctx.can_stay_rolled_up(armadillo)),
            MemoryModuleType::DangerDetectedRecently,
            80,
        )
    }

    /// MC `MobSensor.checkForMobsNearby`.
    fn check_for_mobs_nearby(&self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let owner = ctx.entity();
        let mob_test = &self.mob_test;
        if let Some(MemoryValue::EntityList(ids)) =
            memories.get_memory(MemoryModuleType::NearestLivingEntities)
        {
            if ids.iter().any(|id| mob_test(ctx, owner, Entity::from_raw(*id))) {
                self.mob_detected(memories);
            }
        }
    }

    /// MC `MobSensor.mobDetected` — `setMemoryWithExpiry(toSet, true, ttl)`.
    fn mob_detected(&self, memories: &mut BrainMemories) {
        memories.set_memory_with_expiry(self.to_set, MemoryValue::Bool(true), self.memory_time_to_live);
    }

    /// MC `MobSensor.clearMemory`.
    fn clear_memory(&self, memories: &mut BrainMemories) {
        memories.erase_memory(self.to_set);
    }
}

impl Sensor for MobSensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[MemoryModuleType::NearestLivingEntities]
    }
    fn scan_rate(&self) -> i32 {
        self.scan_rate
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let owner = ctx.entity();
        if !(self.ready_test)(ctx, owner) {
            self.clear_memory(memories);
        } else {
            self.check_for_mobs_nearby(memories, ctx);
        }
    }
}

// ── TemptingSensor ───────────────────────────────────────────────────────

/// MC `TemptingSensor` — the nearest non-spectator player, within
/// `TEMPT_RANGE`, holding a tempting item, and not riding the mob.
pub struct TemptingSensor {
    temptations: Box<dyn Fn(&dyn BrainContext, Entity, ItemId) -> bool + Send + Sync>,
}

impl TemptingSensor {
    /// MC `TemptingSensor(Predicate<ItemStack>)`.
    pub fn new(pred: impl Fn(&ItemId) -> bool + Send + Sync + 'static) -> Self {
        Self { temptations: Box::new(move |_ctx, _mob, item| pred(&item)) }
    }

    /// MC `TemptingSensor.forAnimal()` — `animal.isFood(item)`.
    pub fn for_animal() -> Self {
        Self {
            temptations: Box::new(|ctx, mob, item| ctx.is_food_for(mob, item.clone())),
        }
    }

    /// MC `playerHoldingTemptation` — `isTemptation(mainHand) ||
    /// isTemptation(offhand)`.
    fn player_holding_temptation(
        &self,
        ctx: &dyn BrainContext,
        mob: Entity,
        player: Entity,
    ) -> bool {
        ctx.held_items(player)
            .iter()
            .any(|item| (self.temptations)(ctx, mob, item.clone()))
    }
}

impl Sensor for TemptingSensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[MemoryModuleType::TemptingPlayer]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let mob = ctx.entity();
        let conditions = TargetingConditions::for_non_combat()
            .ignore_line_of_sight()
            .range(ctx.tempt_range(mob));
        let mut list: Vec<Entity> = ctx
            .players()
            .into_iter()
            .filter(|p| !ctx.is_spectator(*p))
            .filter(|p| conditions.test(ctx, Some(mob), *p))
            .filter(|p| self.player_holding_temptation(ctx, mob, *p))
            .filter(|p| !ctx.has_passenger(mob, *p))
            .collect();
        list.sort_by(|a, b| {
            ctx.distance_sq(mob, *a)
                .partial_cmp(&ctx.distance_sq(mob, *b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(player) = list.first() {
            memories.set_memory(MemoryModuleType::TemptingPlayer, MemoryValue::Entity(player.id()));
        } else {
            memories.erase_memory(MemoryModuleType::TemptingPlayer);
        }
    }
}

// ── NearestItemSensor ────────────────────────────────────────────────────

/// MC `NearestItemSensor` — the nearest visible item within 32 blocks that
/// the mob wants to pick up.
pub struct NearestItemSensor;

impl Sensor for NearestItemSensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[MemoryModuleType::NearestVisibleWantedItem]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let mob = ctx.entity();
        let mut items: Vec<Entity> = ctx.item_entities_near(mob);
        items.sort_by(|a, b| {
            ctx.distance_sq(mob, *a)
                .partial_cmp(&ctx.distance_sq(mob, *b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let found = items
            .into_iter()
            .filter(|e| {
                ctx.item_of(*e)
                    .map(|item| ctx.wants_to_pick_up(mob, item))
                    .unwrap_or(false)
            })
            .filter(|e| ctx.closer_than(*e, mob, 32.0))
            .find(|e| ctx.has_line_of_sight(mob, *e));
        memories.set_memory_opt(
            MemoryModuleType::NearestVisibleWantedItem,
            found.map(|e| MemoryValue::Entity(e.id())),
        );
    }
}

// ── IsInWaterSensor ──────────────────────────────────────────────────────

/// MC `IsInWaterSensor` — `IS_IN_WATER` unit memory while in water.
pub struct IsInWaterSensor;

impl Sensor for IsInWaterSensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[MemoryModuleType::IsInWater]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        if ctx.is_in_water(ctx.entity()) {
            memories.set_memory(MemoryModuleType::IsInWater, MemoryValue::Unit);
        } else {
            memories.erase_memory(MemoryModuleType::IsInWater);
        }
    }
}

// ── WardenEntitySensor ───────────────────────────────────────────────────

/// MC `WardenEntitySensor` — runs `NearestLivingEntitySensor.doTick`, then
/// picks `NEAREST_ATTACKABLE` preferring players, among targetable nearby
/// entities.
pub struct WardenEntitySensor;

impl Sensor for WardenEntitySensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestAttackable,
        ]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let owner = ctx.entity();
        let follow = ctx.follow_range(owner);
        // MC predicate: `entity != mob && entity.isAlive()`.
        let mut list: Vec<Entity> = ctx
            .living_entities_near(owner, follow)
            .into_iter()
            .filter(|e| *e != owner && ctx.is_alive(*e))
            .collect();
        list.sort_by(|a, b| {
            ctx.distance_sq(owner, *a)
                .partial_cmp(&ctx.distance_sq(owner, *b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        memories.set_memory(
            MemoryModuleType::NearestLivingEntities,
            MemoryValue::EntityList(list.iter().map(|e| e.id()).collect()),
        );
        memories.set_memory(
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryValue::NearestVisibleLivingEntities(NearestVisibleLivingEntities {
                owner,
                nearby: list,
            }),
        );
        let found = get_closest(owner, memories, ctx, |t| {
            ctx.entity_type(t) == Some(EntityType::Player)
        })
        .or_else(|| {
            get_closest(owner, memories, ctx, |t| ctx.entity_type(t) != Some(EntityType::Player))
        });
        match found {
            Some(e) => {
                memories.set_memory(MemoryModuleType::NearestAttackable, MemoryValue::Entity(e.id()));
            }
            None => memories.erase_memory(MemoryModuleType::NearestAttackable),
        }
    }
}

/// MC `WardenEntitySensor.getClosest(warden, predicate)` — first targetable
/// entity in `NEAREST_LIVING_ENTITIES` passing the predicate.
fn get_closest(
    warden: Entity,
    memories: &BrainMemories,
    ctx: &dyn BrainContext,
    pred: impl Fn(Entity) -> bool,
) -> Option<Entity> {
    match memories.get_memory(MemoryModuleType::NearestLivingEntities) {
        Some(MemoryValue::EntityList(ids)) => ids
            .iter()
            .copied()
            .map(Entity::from_raw)
            .filter(|e| ctx.can_target_entity(warden, *e))
            .find(|e| pred(*e)),
        _ => None,
    }
}

// ── BreezeAttackEntitySensor ─────────────────────────────────────────────

/// MC `BreezeAttackEntitySensor` — runs `NearestLivingEntitySensor.doTick`,
/// then `NEAREST_ATTACKABLE` = the first attackable nearby entity that is not
/// creative or spectator.
pub struct BreezeAttackEntitySensor;

impl Sensor for BreezeAttackEntitySensor {
    fn requires(&self) -> &'static [MemoryModuleType] {
        &[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestAttackable,
        ]
    }
    fn do_tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let owner = ctx.entity();
        let follow = ctx.follow_range(owner);
        // MC predicate: `entity != mob && entity.isAlive()`.
        let mut list: Vec<Entity> = ctx
            .living_entities_near(owner, follow)
            .into_iter()
            .filter(|e| *e != owner && ctx.is_alive(*e))
            .collect();
        list.sort_by(|a, b| {
            ctx.distance_sq(owner, *a)
                .partial_cmp(&ctx.distance_sq(owner, *b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        memories.set_memory(
            MemoryModuleType::NearestLivingEntities,
            MemoryValue::EntityList(list.iter().map(|e| e.id()).collect()),
        );
        memories.set_memory(
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryValue::NearestVisibleLivingEntities(NearestVisibleLivingEntities {
                owner,
                nearby: list,
            }),
        );
        let found = match memories.get_memory(MemoryModuleType::NearestLivingEntities) {
            Some(MemoryValue::EntityList(ids)) => ids
                .iter()
                .copied()
                .map(Entity::from_raw)
                // MC `EntitySelector.NO_CREATIVE_OR_SPECTATOR`.
                .filter(|e| {
                    !ctx.is_spectator(*e) && !(ctx.is_player(*e) && ctx.is_creative(*e))
                })
                .find(|e| is_entity_attackable(memories, ctx, owner, *e)),
            _ => None,
        };
        match found {
            Some(e) => {
                memories.set_memory(MemoryModuleType::NearestAttackable, MemoryValue::Entity(e.id()));
            }
            None => memories.erase_memory(MemoryModuleType::NearestAttackable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::DamageSource;
    use crate::JavaRandomLcg;
    use std::collections::HashMap;

    fn entity(id: u64) -> Entity {
        Entity::from_raw(id)
    }

    /// Test world: positions and per-entity query state, implementing only the
    /// queries each test needs.
    struct MockWorld {
        owner: Entity,
        game_time: i64,
        rng: JavaRandomLcg,
        pos: HashMap<Entity, [f64; 3]>,
        alive: HashMap<Entity, bool>,
        spectator: HashMap<Entity, bool>,
        creative: HashMap<Entity, bool>,
        invisible: HashMap<Entity, bool>,
        discrete: HashMap<Entity, bool>,
        in_water: HashMap<Entity, bool>,
        baby: HashMap<Entity, bool>,
        etype: HashMap<Entity, EntityType>,
        follow_range: HashMap<Entity, f64>,
        tempt_range: HashMap<Entity, f64>,
        difficulty: Difficulty,
        los: HashMap<(Entity, Entity), bool>,
        allied: HashMap<(Entity, Entity), bool>,
        armor_cover: HashMap<Entity, f32>,
        head: HashMap<Entity, ItemId>,
        food: HashMap<(Entity, ItemId), bool>,
        held: HashMap<Entity, Vec<ItemId>>,
        last_damage: HashMap<Entity, Option<DamageSource>>,
        nearby: HashMap<Entity, Vec<Entity>>,
        items_near: HashMap<Entity, Vec<Entity>>,
        players: Vec<Entity>,
        passengers: Vec<(Entity, Entity)>,
        item_of: HashMap<Entity, ItemId>,
        wants: HashMap<(Entity, ItemId), bool>,
        can_target: HashMap<(Entity, Entity), bool>,
        can_eat: HashMap<(Entity, Entity), bool>,
        scared_by: HashMap<(Entity, Entity), bool>,
        stay_rolled: HashMap<Entity, bool>,
    }

    impl MockWorld {
        fn new(owner: Entity) -> Self {
            Self {
                owner,
                game_time: 0,
                rng: JavaRandomLcg::new(42),
                pos: HashMap::new(),
                alive: HashMap::new(),
                spectator: HashMap::new(),
                creative: HashMap::new(),
                invisible: HashMap::new(),
                discrete: HashMap::new(),
                in_water: HashMap::new(),
                baby: HashMap::new(),
                etype: HashMap::new(),
                follow_range: HashMap::new(),
                tempt_range: HashMap::new(),
                difficulty: Difficulty::Normal,
                los: HashMap::new(),
                allied: HashMap::new(),
                armor_cover: HashMap::new(),
                head: HashMap::new(),
                food: HashMap::new(),
                held: HashMap::new(),
                last_damage: HashMap::new(),
                nearby: HashMap::new(),
                items_near: HashMap::new(),
                players: Vec::new(),
                passengers: Vec::new(),
                item_of: HashMap::new(),
                wants: HashMap::new(),
                can_target: HashMap::new(),
                can_eat: HashMap::new(),
                scared_by: HashMap::new(),
                stay_rolled: HashMap::new(),
            }
        }

        fn at(mut self, e: Entity, x: f64, y: f64, z: f64) -> Self {
            self.pos.insert(e, [x, y, z]);
            self
        }

        fn alive(mut self, e: Entity) -> Self {
            self.alive.insert(e, true);
            self
        }
    }

    impl BrainContext for MockWorld {
        fn game_time(&self) -> i64 {
            self.game_time
        }
        fn entity(&self) -> Entity {
            self.owner
        }
        fn random(&mut self) -> &mut JavaRandomLcg {
            &mut self.rng
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
        fn position(&self, e: Entity) -> Option<[f64; 3]> {
            self.pos.get(&e).copied()
        }
        fn is_alive(&self, e: Entity) -> bool {
            self.alive.get(&e).copied().unwrap_or(false)
        }
        fn is_spectator(&self, e: Entity) -> bool {
            self.spectator.get(&e).copied().unwrap_or(false)
        }
        fn is_player(&self, e: Entity) -> bool {
            self.etype.get(&e) == Some(&EntityType::Player)
        }
        fn is_living_entity(&self, _e: Entity) -> bool {
            true
        }
        fn is_mob(&self, e: Entity) -> bool {
            self.etype.get(&e) != Some(&EntityType::Player)
        }
        fn is_creative(&self, e: Entity) -> bool {
            self.creative.get(&e).copied().unwrap_or(false)
        }
        fn is_invulnerable(&self, _e: Entity) -> bool {
            false
        }
        fn is_invisible(&self, e: Entity) -> bool {
            self.invisible.get(&e).copied().unwrap_or(false)
        }
        fn is_discrete(&self, e: Entity) -> bool {
            self.discrete.get(&e).copied().unwrap_or(false)
        }
        fn is_in_water(&self, e: Entity) -> bool {
            self.in_water.get(&e).copied().unwrap_or(false)
        }
        fn is_baby(&self, e: Entity) -> bool {
            self.baby.get(&e).copied().unwrap_or(false)
        }
        fn entity_type(&self, e: Entity) -> Option<EntityType> {
            self.etype.get(&e).copied()
        }
        fn follow_range(&self, e: Entity) -> f64 {
            self.follow_range.get(&e).copied().unwrap_or(16.0)
        }
        fn tempt_range(&self, e: Entity) -> f64 {
            self.tempt_range.get(&e).copied().unwrap_or(10.0)
        }
        fn difficulty(&self) -> Difficulty {
            self.difficulty
        }
        fn distance_sq(&self, a: Entity, b: Entity) -> f64 {
            match (self.pos.get(&a), self.pos.get(&b)) {
                (Some(p), Some(q)) => {
                    let dx = p[0] - q[0];
                    let dy = p[1] - q[1];
                    let dz = p[2] - q[2];
                    dx * dx + dy * dy + dz * dz
                }
                _ => f64::MAX,
            }
        }
        fn has_line_of_sight(&self, owner: Entity, target: Entity) -> bool {
            self.los.get(&(owner, target)).copied().unwrap_or(true)
        }
        fn is_allied_to(&self, a: Entity, b: Entity) -> bool {
            self.allied.get(&(a, b)).copied().unwrap_or(false)
        }
        fn armor_cover_percentage(&self, e: Entity) -> f32 {
            self.armor_cover.get(&e).copied().unwrap_or(0.0)
        }
        fn head_item(&self, e: Entity) -> Option<ItemId> {
            self.head.get(&e).cloned()
        }
        fn is_food_for(&self, e: Entity, item: ItemId) -> bool {
            self.food.get(&(e, item)).copied().unwrap_or(false)
        }
        fn held_items(&self, e: Entity) -> Vec<ItemId> {
            self.held.get(&e).cloned().unwrap_or_default()
        }
        fn last_damage_source(&self, e: Entity) -> Option<DamageSource> {
            self.last_damage.get(&e).cloned().flatten()
        }
        fn damage_source_entity(&self, source: DamageSource) -> Option<Entity> {
            match source {
                DamageSource::Mob { attacker } | DamageSource::Player { attacker } => {
                    Some(attacker)
                }
                _ => None,
            }
        }
        fn living_entities_near(&self, center: Entity, _radius: f64) -> Vec<Entity> {
            self.nearby.get(&center).cloned().unwrap_or_default()
        }
        fn item_entities_near(&self, center: Entity) -> Vec<Entity> {
            self.items_near.get(&center).cloned().unwrap_or_default()
        }
        fn players(&self) -> Vec<Entity> {
            self.players.clone()
        }
        fn has_passenger(&self, mob: Entity, player: Entity) -> bool {
            self.passengers.contains(&(mob, player))
        }
        fn is_item_entity(&self, _e: Entity) -> bool {
            true
        }
        fn item_of(&self, e: Entity) -> Option<ItemId> {
            self.item_of.get(&e).cloned()
        }
        fn is_merged(&self, _e: Entity) -> bool {
            false
        }
        fn wants_to_pick_up(&self, mob: Entity, item: ItemId) -> bool {
            self.wants.get(&(mob, item)).copied().unwrap_or(false)
        }
        fn can_target_entity(&self, mob: Entity, target: Entity) -> bool {
            self.can_target.get(&(mob, target)).copied().unwrap_or(true)
        }
        fn can_eat(&self, mob: Entity, target: Entity) -> bool {
            self.can_eat.get(&(mob, target)).copied().unwrap_or(false)
        }
        fn is_scared_by(&self, armadillo: Entity, other: Entity) -> bool {
            self.scared_by.get(&(armadillo, other)).copied().unwrap_or(false)
        }
        fn can_stay_rolled_up(&self, armadillo: Entity) -> bool {
            self.stay_rolled.get(&armadillo).copied().unwrap_or(true)
        }
    }

    /// A brain memory map with all the sensor-written types registered.
    fn memories(types: &[MemoryModuleType]) -> BrainMemories {
        let mut m = BrainMemories::new();
        for t in types {
            m.register_type(*t);
        }
        m
    }

    /// MC sensor order for the tests: `NearestLivingEntitySensor` first fills
    /// `NEAREST_LIVING_ENTITIES` / `NEAREST_VISIBLE_LIVING_ENTITIES`, which the
    /// per-mob sensors then read.
    fn fill_nearby(world: &mut MockWorld, memories: &mut BrainMemories) {
        NearestLivingEntitySensor.do_tick(memories, world);
    }

    #[test]
    fn targeting_conditions_matches_mc() {
        let owner = entity(1);
        let target = entity(2);
        let world =
            MockWorld::new(owner).at(owner, 0.0, 0.0, 0.0).at(target, 5.0, 0.0, 0.0).alive(target);

        // Same entity → false.
        let c = TargetingConditions::for_combat();
        assert!(!c.test(&world, Some(owner), owner));
        // Dead target → false.
        let c = TargetingConditions::for_non_combat();
        assert!(!c.test(&world, None, owner));
        // Non-combat, no attacker, alive → true.
        assert!(c.test(&world, None, target));

        // Combat + no attacker + peaceful → false.
        let world_peaceful = {
            let mut w = MockWorld::new(owner).at(target, 5.0, 0.0, 0.0).alive(target);
            w.difficulty = Difficulty::Peaceful;
            w
        };
        assert!(!TargetingConditions::for_combat().test(&world_peaceful, None, target));
        // Combat + no attacker + normal → true (canBeSeenAsEnemy).
        assert!(TargetingConditions::for_combat().test(&world, None, target));

        // Combat + attacker: range. dist=5, range=4 → d1=4, 25 > 16 → false.
        let c = TargetingConditions::for_combat().range(4.0);
        assert!(!c.test(&world, Some(owner), target));
        // range=8 → d1=8, 25 <= 64 → true.
        let c = TargetingConditions::for_combat().range(8.0);
        assert!(c.test(&world, Some(owner), target));

        // Player target + peaceful attacker-canAttack check.
        let world_player = {
            let mut w = MockWorld::new(owner).at(owner, 0.0, 0.0, 0.0).at(target, 5.0, 0.0, 0.0).alive(target);
            w.etype.insert(target, EntityType::Player);
            w.difficulty = Difficulty::Peaceful;
            w
        };
        assert!(!TargetingConditions::for_combat().test(&world_player, Some(owner), target));

        // Invisible target at 2.5 blocks, range 40: d0=0.7*max(0,0.1)=0.07,
        // d1=max(2.8,2)=2.8 → 6.25 <= 7.84 → true.
        let world_invis = {
            let mut w = MockWorld::new(owner).at(owner, 0.0, 0.0, 0.0).at(target, 2.5, 0.0, 0.0).alive(target);
            w.invisible.insert(target, true);
            w
        };
        let c = TargetingConditions::for_combat().range(40.0);
        assert!(c.test(&world_invis, Some(owner), target));
        // ignoreInvisibilityTesting → d0=1, d1=40 → true.
        let c = TargetingConditions::for_combat().range(40.0).ignore_invisibility_testing();
        assert!(c.test(&world_invis, Some(owner), target));

        // Skeleton attacker wearing a skeleton skull halves d0 → d1=1.4 → floor
        // 2.0 → 6.25 > 4 → false (distinguishable from the bare case above).
        let world_disguised = {
            let mut w = MockWorld::new(owner).at(owner, 0.0, 0.0, 0.0).at(target, 2.5, 0.0, 0.0).alive(target);
            w.invisible.insert(target, true);
            w.etype.insert(owner, EntityType::Skeleton);
            w.etype.insert(target, EntityType::Player);
            w.head.insert(owner, ItemId::new("minecraft:skeleton_skull"));
            w
        };
        let c = TargetingConditions::for_combat().range(40.0);
        assert!(!c.test(&world_disguised, Some(owner), target));

        // Allied → false.
        let world_allied = {
            let mut w = MockWorld::new(owner).at(target, 5.0, 0.0, 0.0).alive(target);
            w.allied.insert((owner, target), true);
            w
        };
        assert!(!TargetingConditions::for_combat().test(&world_allied, Some(owner), target));

        // Line of sight: mob attacker + no LoS → false; ignoreLineOfSight → true.
        let world_los = {
            let mut w = MockWorld::new(owner).at(owner, 0.0, 0.0, 0.0).at(target, 5.0, 0.0, 0.0).alive(target);
            w.etype.insert(owner, EntityType::Zombie);
            w.etype.insert(target, EntityType::Player);
            w.los.insert((owner, target), false);
            w
        };
        assert!(!TargetingConditions::for_combat().test(&world_los, Some(owner), target));
        let c = TargetingConditions::for_combat().ignore_line_of_sight();
        assert!(c.test(&world_los, Some(owner), target));

        // Player attacker is not a Mob → the LoS check is skipped.
        let world_player_los = {
            let mut w = MockWorld::new(owner).at(owner, 0.0, 0.0, 0.0).at(target, 5.0, 0.0, 0.0).alive(target);
            w.etype.insert(owner, EntityType::Player);
            w.etype.insert(target, EntityType::Player);
            w.los.insert((owner, target), false);
            w
        };
        let c = TargetingConditions::for_combat().range(8.0);
        assert!(c.test(&world_player_los, Some(owner), target));
    }

    #[test]
    fn nearest_living_entity_sensor_sorts_and_stores() {
        let owner = entity(1);
        let a = entity(10);
        let b = entity(11);
        let mut world = MockWorld::new(owner)
            .at(owner, 0.0, 0.0, 0.0)
            .at(a, 3.0, 0.0, 0.0)
            .at(b, 1.0, 0.0, 0.0)
            .alive(a)
            .alive(b);
        world.nearby.insert(owner, vec![a, b]);
        let mut m = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
        ]);
        NearestLivingEntitySensor.do_tick(&mut m, &mut world);
        // Sorted: b (1) before a (3).
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestLivingEntities),
            Some(&MemoryValue::EntityList(vec![b.id(), a.id()]))
        );
        assert!(matches!(
            m.get_memory(MemoryModuleType::NearestVisibleLivingEntities),
            Some(MemoryValue::NearestVisibleLivingEntities(nvle)) if nvle.nearby == vec![b, a] && nvle.owner == owner
        ));
        // Empty list erases the memory (MC setMemoryInternal).
        let mut world_empty = MockWorld::new(owner);
        NearestLivingEntitySensor.do_tick(&mut m, &mut world_empty);
        assert!(!m.has_memory_value(MemoryModuleType::NearestLivingEntities));
    }

    #[test]
    fn player_sensor_filters_and_sorts() {
        let owner = entity(1);
        let p1 = entity(20);
        let p2 = entity(21);
        let spect = entity(22);
        let mut world = MockWorld::new(owner)
            .at(owner, 0.0, 0.0, 0.0)
            .at(p1, 10.0, 0.0, 0.0)
            .at(p2, 5.0, 0.0, 0.0)
            .at(spect, 3.0, 0.0, 0.0)
            .alive(p1)
            .alive(p2)
            .alive(spect);
        world.players = vec![p1, p2, spect];
        world.spectator.insert(spect, true);
        for p in [p1, p2] {
            world.etype.insert(p, EntityType::Player);
        }
        let mut m = memories(&[
            MemoryModuleType::NearestPlayers,
            MemoryModuleType::NearestVisiblePlayer,
            MemoryModuleType::NearestVisibleAttackablePlayer,
            MemoryModuleType::NearestVisibleAttackablePlayers,
        ]);
        PlayerSensor.do_tick(&mut m, &mut world);
        // Spectator excluded; sorted by distance: p2 (5) then p1 (10).
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestPlayers),
            Some(&MemoryValue::EntityList(vec![p2.id(), p1.id()]))
        );
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestVisiblePlayer),
            Some(&MemoryValue::Entity(p2.id()))
        );
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestVisibleAttackablePlayers),
            Some(&MemoryValue::EntityList(vec![p2.id(), p1.id()]))
        );
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestVisibleAttackablePlayer),
            Some(&MemoryValue::Entity(p2.id()))
        );
        // No players → all erased (empty lists erase).
        let mut world_none = MockWorld::new(owner);
        PlayerSensor.do_tick(&mut m, &mut world_none);
        assert!(!m.has_memory_value(MemoryModuleType::NearestPlayers));
        assert!(!m.has_memory_value(MemoryModuleType::NearestVisiblePlayer));
        assert!(!m.has_memory_value(MemoryModuleType::NearestVisibleAttackablePlayers));
        assert!(!m.has_memory_value(MemoryModuleType::NearestVisibleAttackablePlayer));
    }

    #[test]
    fn hurt_by_sensor_erases_and_cleans() {
        let owner = entity(1);
        let attacker = entity(9);
        let mut world = MockWorld::new(owner);
        let mut m = memories(&[MemoryModuleType::HurtBy, MemoryModuleType::HurtByEntity]);
        // No damage source → HURT_BY erased.
        HurtBySensor.do_tick(&mut m, &mut world);
        assert!(!m.has_memory_value(MemoryModuleType::HurtBy));

        // Mob damage source → HURT_BY set, HURT_BY_ENTITY set (living entity).
        world.last_damage.insert(owner, Some(DamageSource::Mob { attacker }));
        world.alive.insert(attacker, true);
        HurtBySensor.do_tick(&mut m, &mut world);
        assert_eq!(
            m.get_memory(MemoryModuleType::HurtBy),
            Some(&MemoryValue::DamageSource(DamageSource::Mob { attacker }))
        );
        assert_eq!(
            m.get_memory(MemoryModuleType::HurtByEntity),
            Some(&MemoryValue::Entity(attacker.id()))
        );
        // Attacker dies → HURT_BY_ENTITY erased next tick.
        world.alive.insert(attacker, false);
        HurtBySensor.do_tick(&mut m, &mut world);
        assert!(!m.has_memory_value(MemoryModuleType::HurtByEntity));
    }

    #[test]
    fn tempting_sensor_uses_food_and_passenger() {
        let owner = entity(1);
        let p1 = entity(20);
        let p2 = entity(21);
        let food = ItemId::new("minecraft:wheat");
        let mut world = MockWorld::new(owner)
            .at(owner, 0.0, 0.0, 0.0)
            .at(p1, 5.0, 0.0, 0.0)
            .at(p2, 3.0, 0.0, 0.0)
            .alive(p1)
            .alive(p2);
        world.players = vec![p1, p2];
        for p in [p1, p2] {
            world.etype.insert(p, EntityType::Player);
        }
        // p1 holds wheat; p2 holds wheat but is a passenger of the mob.
        world.food.insert((owner, food.clone()), true);
        world.held.insert(p1, vec![food.clone()]);
        world.held.insert(p2, vec![food.clone()]);
        world.passengers.push((owner, p2));
        let mut m = memories(&[MemoryModuleType::TemptingPlayer]);
        TemptingSensor::for_animal().do_tick(&mut m, &mut world);
        assert_eq!(
            m.get_memory(MemoryModuleType::TemptingPlayer),
            Some(&MemoryValue::Entity(p1.id()))
        );
        // No temptations → erased.
        let mut world_none = MockWorld::new(owner);
        TemptingSensor::for_animal().do_tick(&mut m, &mut world_none);
        assert!(!m.has_memory_value(MemoryModuleType::TemptingPlayer));
    }

    #[test]
    fn axolotl_sensor_matches_tags() {
        let owner = entity(1);
        let drowned = entity(10);
        let cod = entity(11);
        let zombie = entity(12);
        let mut world = MockWorld::new(owner)
            .at(owner, 0.0, 0.0, 0.0)
            .at(drowned, 2.0, 0.0, 0.0)
            .at(cod, 3.0, 0.0, 0.0)
            .at(zombie, 4.0, 0.0, 0.0)
            .alive(drowned)
            .alive(cod)
            .alive(zombie);
        world.etype.insert(drowned, EntityType::Drowned);
        world.etype.insert(cod, EntityType::Cod);
        world.etype.insert(zombie, EntityType::Zombie);
        world.in_water.insert(drowned, true);
        world.in_water.insert(cod, true);
        world.in_water.insert(zombie, true);
        world.nearby.insert(owner, vec![drowned, cod, zombie]);
        let mut m = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestAttackable,
        ]);
        fill_nearby(&mut world, &mut m);
        AxolotlAttackablesSensor.do_tick(&mut m, &mut world);
        // Drowned is a hostile target (closest); cod is a hunt target; zombie is neither.
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestAttackable),
            Some(&MemoryValue::Entity(drowned.id()))
        );
        // Hunting cooldown blocks hunt targets (cod) but not hostiles (drowned).
        let mut m2 = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestAttackable,
            MemoryModuleType::HasHuntingCooldown,
        ]);
        m2.set_memory(MemoryModuleType::HasHuntingCooldown, MemoryValue::Unit);
        fill_nearby(&mut world, &mut m2);
        AxolotlAttackablesSensor.do_tick(&mut m2, &mut world);
        assert_eq!(
            m2.get_memory(MemoryModuleType::NearestAttackable),
            Some(&MemoryValue::Entity(drowned.id()))
        );
    }

    #[test]
    fn villager_hostiles_uses_acceptable_distance() {
        let owner = entity(1);
        let zombie = entity(10);
        let evoker = entity(11);
        let mut world = MockWorld::new(owner)
            .at(owner, 0.0, 0.0, 0.0)
            .at(zombie, 10.0, 0.0, 0.0)
            .at(evoker, 10.0, 0.0, 0.0)
            .alive(zombie)
            .alive(evoker);
        world.etype.insert(zombie, EntityType::Zombie);
        world.etype.insert(evoker, EntityType::Evoker);
        world.nearby.insert(owner, vec![zombie, evoker]);
        let mut m = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestHostile,
        ]);
        fill_nearby(&mut world, &mut m);
        VillagerHostilesSensor.do_tick(&mut m, &mut world);
        // Zombie acceptable at 8 blocks: dist 10 > 8 → excluded; evoker at 12: 10 <= 12 → selected.
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestHostile),
            Some(&MemoryValue::Entity(evoker.id()))
        );
    }

    #[test]
    fn frog_sensor_respects_cooldown_and_unreachable() {
        let owner = entity(1);
        let prey = entity(10);
        let mut world = MockWorld::new(owner)
            .at(owner, 0.0, 0.0, 0.0)
            .at(prey, 5.0, 0.0, 0.0)
            .alive(prey);
        world.nearby.insert(owner, vec![prey]);
        world.can_eat.insert((owner, prey), true);
        let mut m = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestAttackable,
            MemoryModuleType::UnreachableTongueTargets,
        ]);
        fill_nearby(&mut world, &mut m);
        FrogAttackablesSensor.do_tick(&mut m, &mut world);
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestAttackable),
            Some(&MemoryValue::Entity(prey.id()))
        );
        // Hunting cooldown → excluded.
        let mut m2 = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestAttackable,
            MemoryModuleType::UnreachableTongueTargets,
            MemoryModuleType::HasHuntingCooldown,
        ]);
        m2.set_memory(MemoryModuleType::HasHuntingCooldown, MemoryValue::Unit);
        fill_nearby(&mut world, &mut m2);
        FrogAttackablesSensor.do_tick(&mut m2, &mut world);
        assert!(!m2.has_memory_value(MemoryModuleType::NearestAttackable));
        // Unreachable tongue target → excluded.
        let mut m3 = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestAttackable,
            MemoryModuleType::UnreachableTongueTargets,
        ]);
        m3.set_memory(
            MemoryModuleType::UnreachableTongueTargets,
            MemoryValue::EntityList(vec![prey.id()]),
        );
        fill_nearby(&mut world, &mut m3);
        FrogAttackablesSensor.do_tick(&mut m3, &mut world);
        assert!(!m3.has_memory_value(MemoryModuleType::NearestAttackable));
    }

    #[test]
    fn warden_prefers_players() {
        let owner = entity(1);
        let player = entity(10);
        let zombie = entity(11);
        let mut world = MockWorld::new(owner)
            .at(owner, 0.0, 0.0, 0.0)
            .at(zombie, 1.0, 0.0, 0.0)
            .at(player, 5.0, 0.0, 0.0)
            .alive(zombie)
            .alive(player);
        world.etype.insert(player, EntityType::Player);
        world.etype.insert(zombie, EntityType::Zombie);
        world.nearby.insert(owner, vec![zombie, player]);
        let mut m = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestAttackable,
        ]);
        WardenEntitySensor.do_tick(&mut m, &mut world);
        // Player preferred even though zombie is closer.
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestAttackable),
            Some(&MemoryValue::Entity(player.id()))
        );
        // No targetable entities → erased.
        let mut world_none = MockWorld::new(owner);
        world_none.can_target.insert((owner, player), false);
        WardenEntitySensor.do_tick(&mut m, &mut world_none);
        assert!(!m.has_memory_value(MemoryModuleType::NearestAttackable));
    }

    #[test]
    fn breeze_excludes_creative_and_spectator() {
        let owner = entity(1);
        let player = entity(10);
        let creative = entity(11);
        let spectator = entity(12);
        let mut world = MockWorld::new(owner)
            .at(owner, 0.0, 0.0, 0.0)
            .at(player, 2.0, 0.0, 0.0)
            .at(creative, 3.0, 0.0, 0.0)
            .at(spectator, 4.0, 0.0, 0.0)
            .alive(player)
            .alive(creative)
            .alive(spectator);
        for e in [player, creative, spectator] {
            world.etype.insert(e, EntityType::Player);
        }
        world.creative.insert(creative, true);
        world.spectator.insert(spectator, true);
        world.nearby.insert(owner, vec![player, creative, spectator]);
        let mut m = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestAttackable,
        ]);
        BreezeAttackEntitySensor.do_tick(&mut m, &mut world);
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestAttackable),
            Some(&MemoryValue::Entity(player.id()))
        );
    }

    #[test]
    fn mob_sensor_detects_and_expires() {
        let owner = entity(1);
        let other = entity(10);
        let mut world = MockWorld::new(owner).at(owner, 0.0, 0.0, 0.0).at(other, 5.0, 0.0, 0.0).alive(other);
        world.nearby.insert(owner, vec![other]);
        world.scared_by.insert((owner, other), true);
        let mut m = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::DangerDetectedRecently,
        ]);
        let mut sensor = MobSensor::armadillo_scare_detected();
        fill_nearby(&mut world, &mut m);
        sensor.do_tick(&mut m, &mut world);
        assert_eq!(
            m.get_memory(MemoryModuleType::DangerDetectedRecently),
            Some(&MemoryValue::Bool(true))
        );
        // Not ready to stay rolled up → cleared.
        world.stay_rolled.insert(owner, false);
        sensor.do_tick(&mut m, &mut world);
        assert!(!m.has_memory_value(MemoryModuleType::DangerDetectedRecently));
    }

    #[test]
    fn nearest_item_sensor_finds_wanted_visible_item() {
        let owner = entity(1);
        let item_entity = entity(10);
        let far_item = entity(11);
        let item = ItemId::new("minecraft:diamond");
        let mut world = MockWorld::new(owner)
            .at(owner, 0.0, 0.0, 0.0)
            .at(item_entity, 5.0, 0.0, 0.0)
            .at(far_item, 40.0, 0.0, 0.0);
        world.items_near.insert(owner, vec![item_entity, far_item]);
        world.item_of.insert(item_entity, item.clone());
        world.item_of.insert(far_item, item.clone());
        world.wants.insert((owner, item.clone()), true);
        let mut m = memories(&[MemoryModuleType::NearestVisibleWantedItem]);
        NearestItemSensor.do_tick(&mut m, &mut world);
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestVisibleWantedItem),
            Some(&MemoryValue::Entity(item_entity.id()))
        );
        // Not wanted → erased.
        let mut world_none = MockWorld::new(owner);
        NearestItemSensor.do_tick(&mut m, &mut world_none);
        assert!(!m.has_memory_value(MemoryModuleType::NearestVisibleWantedItem));
    }

    #[test]
    fn adult_sensors_match_mc_predicates() {
        let owner = entity(1);
        let same_adult = entity(10);
        let same_baby = entity(11);
        let other_adult = entity(12);
        let mut world = MockWorld::new(owner)
            .at(owner, 0.0, 0.0, 0.0)
            .at(same_adult, 2.0, 0.0, 0.0)
            .at(same_baby, 3.0, 0.0, 0.0)
            .at(other_adult, 4.0, 0.0, 0.0)
            .alive(same_adult)
            .alive(same_baby)
            .alive(other_adult);
        world.etype.insert(owner, EntityType::Cow);
        world.etype.insert(same_adult, EntityType::Cow);
        world.etype.insert(same_baby, EntityType::Cow);
        world.etype.insert(other_adult, EntityType::Sheep);
        world.baby.insert(same_baby, true);
        world.nearby.insert(owner, vec![same_adult, same_baby, other_adult]);
        let mut m = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestVisibleAdult,
        ]);
        fill_nearby(&mut world, &mut m);
        AdultSensor::new().do_tick(&mut m, &mut world);
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestVisibleAdult),
            Some(&MemoryValue::Entity(same_adult.id()))
        );
        // Any-type: first followable-friendly adult — the cow, same as above.
        AdultSensorAnyType::new().do_tick(&mut m, &mut world);
        assert_eq!(
            m.get_memory(MemoryModuleType::NearestVisibleAdult),
            Some(&MemoryValue::Entity(same_adult.id()))
        );
    }

    #[test]
    fn villager_babies_sensor_collects_visible_babies() {
        let owner = entity(1);
        let baby = entity(10);
        let adult = entity(11);
        let mut world = MockWorld::new(owner)
            .at(owner, 0.0, 0.0, 0.0)
            .at(baby, 2.0, 0.0, 0.0)
            .at(adult, 3.0, 0.0, 0.0)
            .alive(baby)
            .alive(adult);
        world.etype.insert(baby, EntityType::Villager);
        world.etype.insert(adult, EntityType::Villager);
        world.baby.insert(baby, true);
        world.nearby.insert(owner, vec![baby, adult]);
        let mut m = memories(&[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::VisibleVillagerBabies,
        ]);
        fill_nearby(&mut world, &mut m);
        VillagerBabiesSensor.do_tick(&mut m, &mut world);
        assert_eq!(
            m.get_memory(MemoryModuleType::VisibleVillagerBabies),
            Some(&MemoryValue::EntityList(vec![baby.id()]))
        );
    }

    #[test]
    fn is_in_water_and_dummy_sensors() {
        let owner = entity(1);
        let mut world = MockWorld::new(owner);
        world.in_water.insert(owner, true);
        let mut m = memories(&[MemoryModuleType::IsInWater]);
        IsInWaterSensor.do_tick(&mut m, &mut world);
        assert_eq!(m.get_memory(MemoryModuleType::IsInWater), Some(&MemoryValue::Unit));
        let mut world_dry = MockWorld::new(owner);
        IsInWaterSensor.do_tick(&mut m, &mut world_dry);
        assert!(!m.has_memory_value(MemoryModuleType::IsInWater));
        // Dummy requires nothing and writes nothing.
        let mut m2 = BrainMemories::new();
        DummySensor.do_tick(&mut m2, &mut world);
        assert!(m2.is_empty());
    }

    #[test]
    fn remember_positives_matches_mc_counter() {
        // MC: counter starts 0; pass sets to n; fail decrements and returns >= 0.
        let mut pred = remember_positives(3, |a: &i32, b: &i32| a == b);
        assert!(pred(&1, &1)); // pass → counter 3, true
        assert!(pred(&1, &2)); // 2
        assert!(pred(&1, &2)); // 1
        assert!(pred(&1, &2)); // 0 → true
        assert!(!pred(&1, &2)); // -1 → false
        assert!(pred(&1, &1)); // pass → back to 3
        assert!(pred(&1, &2)); // 2
        assert!(pred(&1, &2)); // 1
        assert!(pred(&1, &2)); // 0
        assert!(!pred(&1, &2)); // -1
    }

    #[test]
    fn sensor_type_registry_ids_match_mc_order() {
        let ids: Vec<&'static str> = (0..24)
            .map(|i| {
                let st = match i {
                    0 => SensorType::Dummy,
                    1 => SensorType::NearestItems,
                    2 => SensorType::NearestLivingEntities,
                    3 => SensorType::NearestPlayers,
                    4 => SensorType::NearestBed,
                    5 => SensorType::HurtBy,
                    6 => SensorType::VillagerHostiles,
                    7 => SensorType::VillagerBabies,
                    8 => SensorType::SecondaryPois,
                    9 => SensorType::GolemDetected,
                    10 => SensorType::ArmadilloScareDetected,
                    11 => SensorType::PiglinSpecificSensor,
                    12 => SensorType::PiglinBruteSpecificSensor,
                    13 => SensorType::HoglinSpecificSensor,
                    14 => SensorType::NearestAdult,
                    15 => SensorType::NearestAdultAnyType,
                    16 => SensorType::AxolotlAttackables,
                    17 => SensorType::FoodTemptations,
                    18 => SensorType::FrogTemptations,
                    19 => SensorType::NautilusTemptations,
                    20 => SensorType::FrogAttackables,
                    21 => SensorType::IsInWater,
                    22 => SensorType::WardenEntitySensor,
                    _ => SensorType::BreezeAttackEntitySensor,
                };
                st.name()
            })
            .collect();
        assert_eq!(
            ids,
            vec![
                "dummy",
                "nearest_items",
                "nearest_living_entities",
                "nearest_players",
                "nearest_bed",
                "hurt_by",
                "villager_hostiles",
                "villager_babies",
                "secondary_pois",
                "golem_detected",
                "armadillo_scare_detected",
                "piglin_specific_sensor",
                "piglin_brute_specific_sensor",
                "hoglin_specific_sensor",
                "nearest_adult",
                "nearest_adult_any_type",
                "axolotl_attackables",
                "food_temptations",
                "frog_temptations",
                "nautilus_temptations",
                "frog_attackables",
                "is_in_water",
                "warden_entity_sensor",
                "breeze_attack_entity_sensor",
            ]
        );
    }
}
