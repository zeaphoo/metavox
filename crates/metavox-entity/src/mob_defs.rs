//! Per-type mob definitions — MC 1.21.11 `EntityType` registrations,
//! attribute suppliers, and classification flags, transcribed 1:1 from the
//! decompiled client sources.
//!
//! Ported sources:
//! - `ai/attributes/DefaultAttributes.java` — the authoritative
//!   `EntityType -> AttributeSupplier` map (which `createAttributes` chain
//!   each living type uses).
//! - Each mob class's `createAttributes()` / `createMobAttributes()` /
//!   `createAnimalAttributes()` / `createMonsterAttributes()` /
//!   `createBaseHorseAttributes()` / `createBaseChestedHorseAttributes()` /
//!   `createLivingAttributes()` chain — exact `.add(...)` values.
//! - `EntityType.java` registrations — `MobCategory` and `fireImmune()`.
//! - `MobCategory.java` — already ported as [`crate::MobCategory`] in
//!   `persistence.rs`; this module reuses that type instead of redefining it.
//! - `Mob.getMaxSpawnClusterSize()` (+ overrides), `Mob.xpReward` /
//!   `getBaseExperienceReward` overrides, `Mob.canBeLeashed()`
//!   (`!(this instanceof Enemy)`) + overrides, and the per-class
//!   `BABY_SCALE` / `LivingEntity.DEFAULT_BABY_SCALE` constants.
//!
//! ## MC-source facts that may surprise
//!
//! - MC 1.21.11 has **no `MobType`** anymore: the old
//!   `Mob.getMobType()` (UNDEAD / ARTHROPOD / ILLAGER / AQUATIC) is gone.
//!   Classification is data-driven via entity-type tags
//!   (`data/minecraft/tags/entity_type/{undead,arthropod,illager,aquatic}.json`)
//!   consumed by the Smite / Bane of Arthropods / Impaling enchantments.
//!   The flags here transcribe those tag files.
//! - `EntityType.Builder.maxSpawnClusterSize` no longer exists; the cluster
//!   size moved to `Mob.getMaxSpawnClusterSize()` (default **4**).
//! - Several mobs do **not** set `MAX_HEALTH` at all (strider, panda,
//!   phantom, slime, wandering trader): they get the `Attributes.MAX_HEALTH`
//!   default of 20.0 from `Attributes.java`.
//! - `WanderingTrader` uses bare `Mob.createMobAttributes()` in 1.21.11, so
//!   its movement speed is the raw attribute default **0.7** (it walks via
//!   goal speed modifiers, not the attribute).
//! - 1.21.11 registers `Attributes.BURNING_TIME` (default 1.0, used by
//!   `LivingEntity.igniteForTicks`) but **no mob sets it**; likewise no mob
//!   overrides `GRAVITY`, `WATER_MOVEMENT_EFFICIENCY`, `SCALE` or
//!   `STEP_HEIGHT` outside the entries below (strider lava/water speed is
//!   code-driven in `Strider`, not attribute-driven).
//! - Attribute values are written with the exact Java `double` literals
//!   (e.g. `0.30000001192092896` = `(double) 0.3F`, `0.3` = `0.3D` — these
//!   are different values and both appear in the source).
//! - Slime / Magma Cube record only their *base* supplier; health, speed and
//!   damage are re-scaled at runtime by `Slime.setSize` (see docs on the
//!   table entries). Horse / Donkey / Mule / Skeleton Horse randomize
//!   attributes at spawn (`AbstractHorse.randomizeAttributes`); the base
//!   values below are the pre-randomization supplier values.

use crate::{AttributeId, EntityType, MobCategory};

/// Attribute supplier inheritance — mirrors which MC `create*Attributes`
/// static method the type's entry in `DefaultAttributes.SUPPLIERS` builds on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AttributeChain {
    /// `LivingEntity.createLivingAttributes()` — all attributes at their
    /// `Attributes.java` defaults.
    Living,
    /// `Mob.createMobAttributes()` = living + `FOLLOW_RANGE 16`.
    Mob,
    /// `Animal.createAnimalAttributes()` = mob + `TEMPT_RANGE 10`.
    Animal,
    /// `Monster.createMonsterAttributes()` = mob + `ATTACK_DAMAGE 2`
    /// (attribute default).
    Monster,
    /// `AbstractHorse.createBaseHorseAttributes()` = animal +
    /// `JUMP_STRENGTH 0.7`, `MAX_HEALTH 53`, `MOVEMENT_SPEED 0.225F`,
    /// `STEP_HEIGHT 1`, `SAFE_FALL_DISTANCE 6`, `FALL_DAMAGE_MULTIPLIER 0.5`.
    BaseHorse,
    /// `AbstractChestedHorse.createBaseChestedHorseAttributes()` = base
    /// horse + `MOVEMENT_SPEED 0.175F`, `JUMP_STRENGTH 0.5`.
    BaseChestedHorse,
}

impl AttributeChain {
    /// Resolve a chain-inherited value (explicit adds from the chain's own
    /// static method, last add wins), or `None` if the chain does not set it.
    fn value(self, id: AttributeId) -> Option<f64> {
        match self {
            AttributeChain::Living => None,
            AttributeChain::Mob => match id {
                AttributeId::FollowRange => Some(16.0),
                _ => None,
            },
            AttributeChain::Animal => match id {
                AttributeId::FollowRange => Some(16.0),
                AttributeId::TemptRange => Some(10.0),
                _ => None,
            },
            AttributeChain::Monster => match id {
                AttributeId::FollowRange => Some(16.0),
                AttributeId::AttackDamage => Some(2.0),
                _ => None,
            },
            AttributeChain::BaseHorse => match id {
                AttributeId::FollowRange => Some(16.0),
                AttributeId::TemptRange => Some(10.0),
                AttributeId::JumpStrength => Some(0.7),
                AttributeId::MaxHealth => Some(53.0),
                AttributeId::MovementSpeed => Some(0.224_999_994_039_535_52),
                AttributeId::StepHeight => Some(1.0),
                AttributeId::SafeFallDistance => Some(6.0),
                AttributeId::FallDamageMultiplier => Some(0.5),
                _ => None,
            },
            AttributeChain::BaseChestedHorse => match id {
                AttributeId::FollowRange => Some(16.0),
                AttributeId::TemptRange => Some(10.0),
                AttributeId::MaxHealth => Some(53.0),
                AttributeId::StepHeight => Some(1.0),
                AttributeId::SafeFallDistance => Some(6.0),
                AttributeId::FallDamageMultiplier => Some(0.5),
                // Chested overrides (added after the base horse values).
                AttributeId::MovementSpeed => Some(0.174_999_997_019_767_76),
                AttributeId::JumpStrength => Some(0.5),
                _ => None,
            },
        }
    }
}

/// MC base experience reward — `Mob.xpReward` / the
/// `getBaseExperienceReward(ServerLevel)` overrides.
///
/// Notes: `Mob.getBaseExperienceReward` returns `xpReward`, plus `1 +
/// rand(3)` per worn equipment slot with drop chance <= 1.0 when
/// `xpReward > 0`. `Animal` / `AgeableWaterCreature` / `WaterAnimal`
/// override it to `1 + rand(3)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XpReward {
    /// No XP (LivingEntity default 0 / `xpReward` never raised).
    Zero,
    /// Fixed `xpReward` set in the constructor (MC `Monster` base is 5).
    Fixed(i32),
    /// `1 + random.nextInt(3)` — Animal / water-creature families.
    /// (Chicken as a chicken-jockey drops 10 instead.)
    AnimalRandom,
    /// Slime family: `xpReward = size`, set by `Slime.setSize`.
    SlimeSize,
    /// Player: `min(experienceLevel * 7, 100)`, 0 with keep-inventory or in
    /// spectator.
    PlayerLevel,
}

/// MC `Mob.canBeLeashed()` — 1.21.11 default is `!(this instanceof Enemy)`,
/// with per-class overrides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeashRule {
    Allowed,
    Denied,
    /// State-dependent: wolf (`!isAngry`), nautilus (`!isAggravated`),
    /// zombie nautilus (`!isAggravated && !isMobControlled`), camel husk
    /// (`!isMobControlled`), zombie horse (`isTamed || !isMobControlled`).
    Conditional,
}

/// One row of the mob table.
///
/// `attributes` holds only the `.add(...)` calls the type's own
/// `createAttributes` chain contributes **on top of** `chain`, in source
/// order. Duplicate adds keep the last value, exactly like
/// `AttributeSupplier.Builder` (see e.g. elder guardian / zombified piglin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MobDef {
    /// `MobCategory` from the `EntityType` registration.
    pub category: MobCategory,
    /// `EntityType.Builder.fireImmune()` flag (plus class overrides — see
    /// entry docs; Creaking is fire-immune while heart-bound even though the
    /// registration flag is false).
    pub fire_immune: bool,
    /// Entity-type tag `minecraft:undead` (MC 1.21.11 replacement for
    /// `MobType.UNDEAD`).
    pub undead: bool,
    /// Entity-type tag `minecraft:arthropod`.
    pub arthropod: bool,
    /// Entity-type tag `minecraft:illager`.
    pub illager: bool,
    /// Entity-type tag `minecraft:aquatic`.
    pub aquatic: bool,
    pub xp: XpReward,
    /// Baby dimensions scale: `LivingEntity.DEFAULT_BABY_SCALE` is 0.5;
    /// per-class `BABY_SCALE` overrides are noted in the entry doc. 1.0 for
    /// types without a baby form.
    pub baby_scale: f32,
    pub leash: LeashRule,
    /// `Mob.getMaxSpawnClusterSize()` — default 4, overrides noted.
    pub max_spawn_cluster_size: u32,
    chain: AttributeChain,
    /// Explicit `.add(attribute, value)` calls (or bare `.add(attribute)`
    /// which registers the attribute at its `Attributes.java` default), in
    /// MC source order.
    attributes: &'static [(AttributeId, f64)],
}

impl MobDef {
    /// Resolve the base attribute value exactly as MC's
    /// `AttributeSupplier.getValue` would for the built supplier: explicit
    /// adds (last wins) > chain adds > `Attributes.java` default.
    pub fn attribute(&self, id: AttributeId) -> f64 {
        for (added, value) in self.attributes.iter().rev() {
            if *added == id {
                return *value;
            }
        }
        if let Some(value) = self.chain.value(id) {
            return value;
        }
        id.default_value()
    }

    pub fn max_health(&self) -> f64 {
        self.attribute(AttributeId::MaxHealth)
    }

    pub fn movement_speed(&self) -> f64 {
        self.attribute(AttributeId::MovementSpeed)
    }

    pub fn flying_speed(&self) -> f64 {
        self.attribute(AttributeId::FlyingSpeed)
    }

    pub fn attack_damage(&self) -> f64 {
        self.attribute(AttributeId::AttackDamage)
    }

    pub fn follow_range(&self) -> f64 {
        self.attribute(AttributeId::FollowRange)
    }

    pub fn jump_strength(&self) -> f64 {
        self.attribute(AttributeId::JumpStrength)
    }
}

macro_rules! def {
    (
        $category:expr, $chain:expr, [$($attrs:expr),*],
        fire = $fire:expr, undead = $undead:expr, arthro = $arthro:expr,
        illager = $illager:expr, aquatic = $aquatic:expr, xp = $xp:expr,
        baby = $baby:expr, leash = $leash:expr, cluster = $cluster:expr
    ) => {
        MobDef {
            category: $category,
            fire_immune: $fire,
            undead: $undead,
            arthropod: $arthro,
            illager: $illager,
            aquatic: $aquatic,
            xp: $xp,
            baby_scale: $baby,
            leash: $leash,
            max_spawn_cluster_size: $cluster,
            chain: $chain,
            attributes: &[$($attrs),*],
        }
    };
}

/// The full table — every living `EntityType` in MC 1.21.11 (all 92 entries
/// of `DefaultAttributes.SUPPLIERS`), in `EntityType` registration order.
static MOB_DEFS: &[(EntityType, MobDef)] = &[
    // ── CREATURE / passive mobs ─────────────────────────────────────────
    // Allay.createAttributes: mob + hp 20, flying 0.1F, speed 0.1F, dmg 2.
    (
        EntityType::Allay,
        def!(
            MobCategory::Creature, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 20.0), (AttributeId::FlyingSpeed, 0.100_000_001_490_116_12),
             (AttributeId::MovementSpeed, 0.100_000_001_490_116_12), (AttributeId::AttackDamage, 2.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Zero, baby = 1.0, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Armadillo: animal + hp 12, speed 0.14. BABY_SCALE 0.6.
    (
        EntityType::Armadillo,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 12.0), (AttributeId::MovementSpeed, 0.14)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.6, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // ArmorStand: living attributes + STEP_HEIGHT 0. Not a Mob (no leash).
    (
        EntityType::ArmorStand,
        def!(
            MobCategory::Misc, AttributeChain::Living,
            [(AttributeId::StepHeight, 0.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Zero, baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Axolotl: animal + hp 14, speed 1.0, dmg 2, step 1. canBeLeashed=true.
    (
        EntityType::Axolotl,
        def!(
            MobCategory::Axolotls, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 14.0), (AttributeId::MovementSpeed, 1.0),
             (AttributeId::AttackDamage, 2.0), (AttributeId::StepHeight, 1.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Bat: mob + hp 6. AmbientCreature.canBeLeashed=false.
    (
        EntityType::Bat,
        def!(
            MobCategory::Ambient, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 6.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Zero, baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Bee: animal + hp 10, flying 0.6F, speed 0.3F, dmg 2. Arthropod tag.
    (
        EntityType::Bee,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 10.0), (AttributeId::FlyingSpeed, 0.600_000_023_841_857_9),
             (AttributeId::MovementSpeed, 0.300_000_011_920_928_96), (AttributeId::AttackDamage, 2.0)],
            fire = false, undead = false, arthro = true, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Blaze: monster + dmg 6, speed 0.23F, follow 48. fireImmune registration.
    (
        EntityType::Blaze,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::AttackDamage, 6.0), (AttributeId::MovementSpeed, 0.230_000_004_172_325_13),
             (AttributeId::FollowRange, 48.0)],
            fire = true, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(10), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Bogged: AbstractSkeleton (speed 0.25) + hp 16.
    (
        EntityType::Bogged,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MovementSpeed, 0.25), (AttributeId::MaxHealth, 16.0)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Breeze: mob + speed 0.63F, hp 30, follow 24, dmg 3.
    (
        EntityType::Breeze,
        def!(
            MobCategory::Monster, AttributeChain::Mob,
            [(AttributeId::MovementSpeed, 0.629_999_995_231_628_4), (AttributeId::MaxHealth, 30.0),
             (AttributeId::FollowRange, 24.0), (AttributeId::AttackDamage, 3.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(10), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Camel: base horse + hp 32, speed 0.09F, jump 0.42F, step 1.5.
    // BABY_SCALE 0.45.
    (
        EntityType::Camel,
        def!(
            MobCategory::Creature, AttributeChain::BaseHorse,
            [(AttributeId::MaxHealth, 32.0), (AttributeId::MovementSpeed, 0.090_000_003_576_278_69),
             (AttributeId::JumpStrength, 0.419_999_986_886_978_15), (AttributeId::StepHeight, 1.5)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.45, leash = LeashRule::Allowed, cluster = 6
        ),
    ),
    // CamelHusk: DefaultAttributes maps it to Camel.createAttributes.
    // In the `zombies` tag (undead); canBeLeashed = !isMobControlled.
    (
        EntityType::CamelHusk,
        def!(
            MobCategory::Monster, AttributeChain::BaseHorse,
            [(AttributeId::MaxHealth, 32.0), (AttributeId::MovementSpeed, 0.090_000_003_576_278_69),
             (AttributeId::JumpStrength, 0.419_999_986_886_978_15), (AttributeId::StepHeight, 1.5)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.45, leash = LeashRule::Conditional, cluster = 6
        ),
    ),
    // Cat: animal + hp 10, speed 0.3F, dmg 3.
    (
        EntityType::Cat,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 10.0), (AttributeId::MovementSpeed, 0.300_000_011_920_928_96),
             (AttributeId::AttackDamage, 3.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // CaveSpider.createCaveSpider: Spider (hp 16, speed 0.3F) + hp 12
    // (duplicate MAX_HEALTH add — last wins, matching the supplier builder).
    (
        EntityType::CaveSpider,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 16.0), (AttributeId::MovementSpeed, 0.300_000_011_920_928_96),
             (AttributeId::MaxHealth, 12.0)],
            fire = false, undead = false, arthro = true, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Chicken: animal + hp 4, speed 0.25.
    (
        EntityType::Chicken,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 4.0), (AttributeId::MovementSpeed, 0.25)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Cod: AbstractFish = mob + hp 3. WaterAnimal.canBeLeashed=false.
    // Cluster = max school size = 8 (AbstractFish default).
    (
        EntityType::Cod,
        def!(
            MobCategory::WaterAmbient, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 3.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 1.0, leash = LeashRule::Denied, cluster = 8
        ),
    ),
    // CopperGolem: mob + speed 0.2F, step 1, hp 12. Category MISC.
    (
        EntityType::CopperGolem,
        def!(
            MobCategory::Misc, AttributeChain::Mob,
            [(AttributeId::MovementSpeed, 0.200_000_002_980_232_24), (AttributeId::StepHeight, 1.0),
             (AttributeId::MaxHealth, 12.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Zero, baby = 1.0, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Cow (AbstractCow.createAttributes, also used by Mooshroom):
    // animal + hp 10, speed 0.2F.
    (
        EntityType::Cow,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 10.0), (AttributeId::MovementSpeed, 0.200_000_002_980_232_24)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Creaking: monster + hp 1 (damage goes through its heart block),
    // speed 0.4F, dmg 3, follow 32, step 1.0625. xpReward forced to 0.
    // Creaking.fireImmune() = isHeartBound() || super (registration flag
    // is false).
    (
        EntityType::Creaking,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 1.0), (AttributeId::MovementSpeed, 0.400_000_005_960_464_5),
             (AttributeId::AttackDamage, 3.0), (AttributeId::FollowRange, 32.0),
             (AttributeId::StepHeight, 1.062_5)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(0), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Creeper: monster + speed 0.25.
    (
        EntityType::Creeper,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MovementSpeed, 0.25)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Dolphin: mob + hp 10, speed 1.2F, dmg 3. BABY_SCALE 0.65.
    // AgeableWaterCreature.canBeLeashed=false but Dolphin overrides true.
    (
        EntityType::Dolphin,
        def!(
            MobCategory::WaterCreature, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 10.0), (AttributeId::MovementSpeed, 1.200_000_047_683_715_8),
             (AttributeId::AttackDamage, 3.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 0.65, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Donkey: base chested horse, no extra adds.
    (
        EntityType::Donkey,
        def!(
            MobCategory::Creature, AttributeChain::BaseChestedHorse,
            [],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 6
        ),
    ),
    // Drowned: Zombie.createAttributes + step 1. Baby zombies get the
    // "baby" speed modifier (+0.5 ADD_MULTIPLIED_BASE) and drop 2.5x XP.
    (
        EntityType::Drowned,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::FollowRange, 35.0), (AttributeId::MovementSpeed, 0.230_000_004_172_325_13),
             (AttributeId::AttackDamage, 3.0), (AttributeId::Armor, 2.0),
             (AttributeId::SpawnReinforcements, 0.0), (AttributeId::StepHeight, 1.0)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 0.5, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // ElderGuardian: Guardian (dmg 6, speed 0.5, hp 30) then
    // speed 0.3F, dmg 8, hp 80 (duplicate adds, last wins). xpReward 10
    // inherited from Guardian.
    (
        EntityType::ElderGuardian,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::AttackDamage, 6.0), (AttributeId::MovementSpeed, 0.5),
             (AttributeId::MaxHealth, 30.0), (AttributeId::MovementSpeed, 0.300_000_011_920_928_96),
             (AttributeId::AttackDamage, 8.0), (AttributeId::MaxHealth, 80.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::Fixed(10), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // EnderMan: monster + hp 40, speed 0.3F, dmg 7, follow 64, step 1.
    (
        EntityType::Enderman,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 40.0), (AttributeId::MovementSpeed, 0.300_000_011_920_928_96),
             (AttributeId::AttackDamage, 7.0), (AttributeId::FollowRange, 64.0),
             (AttributeId::StepHeight, 1.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Endermite: monster + hp 8, speed 0.25, dmg 2. xpReward 3.
    (
        EntityType::Endermite,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 8.0), (AttributeId::MovementSpeed, 0.25),
             (AttributeId::AttackDamage, 2.0)],
            fire = false, undead = false, arthro = true, illager = false, aquatic = false,
            xp = XpReward::Fixed(3), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // EnderDragon: mob + hp 200, camera distance 16. Death XP (12000) is
    // spawned directly, not via getExperienceReward.
    (
        EntityType::EnderDragon,
        def!(
            MobCategory::Monster, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 200.0), (AttributeId::CameraDistance, 16.0)],
            fire = true, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Zero, baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Evoker: monster + speed 0.5, follow 12, hp 24. xpReward 10.
    (
        EntityType::Evoker,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MovementSpeed, 0.5), (AttributeId::FollowRange, 12.0),
             (AttributeId::MaxHealth, 24.0)],
            fire = false, undead = false, arthro = false, illager = true, aquatic = false,
            xp = XpReward::Fixed(10), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Fox: animal + speed 0.3F, hp 10, dmg 2, SAFE_FALL_DISTANCE 5,
    // follow 32.
    (
        EntityType::Fox,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MovementSpeed, 0.300_000_011_920_928_96), (AttributeId::MaxHealth, 10.0),
             (AttributeId::AttackDamage, 2.0), (AttributeId::SafeFallDistance, 5.0),
             (AttributeId::FollowRange, 32.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Frog: animal + speed 1.0, hp 10, dmg 10, step 1.
    (
        EntityType::Frog,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MovementSpeed, 1.0), (AttributeId::MaxHealth, 10.0),
             (AttributeId::AttackDamage, 10.0), (AttributeId::StepHeight, 1.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Ghast: mob + hp 10, follow 100, camera distance 8, flying 0.06.
    // Cluster override 1.
    (
        EntityType::Ghast,
        def!(
            MobCategory::Monster, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 10.0), (AttributeId::FollowRange, 100.0),
             (AttributeId::CameraDistance, 8.0), (AttributeId::FlyingSpeed, 0.06)],
            fire = true, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 1
        ),
    ),
    // HappyGhast: animal + hp 20, TEMPT_RANGE 16 (overrides the animal
    // default 10), flying 0.05, speed 0.05, follow 16, camera distance 8.
    // BABY_SCALE 0.2375. Cluster override 1.
    (
        EntityType::HappyGhast,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 20.0), (AttributeId::TemptRange, 16.0),
             (AttributeId::FlyingSpeed, 0.05), (AttributeId::MovementSpeed, 0.05),
             (AttributeId::FollowRange, 16.0), (AttributeId::CameraDistance, 8.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.2375, leash = LeashRule::Allowed, cluster = 1
        ),
    ),
    // Giant: monster + hp 100, speed 0.5, dmg 50, camera distance 16.
    (
        EntityType::Giant,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 100.0), (AttributeId::MovementSpeed, 0.5),
             (AttributeId::AttackDamage, 50.0), (AttributeId::CameraDistance, 16.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // GlowSquid: GlowSquid.createAttributes resolves to Squid's
    // (mob + hp 10).
    (
        EntityType::GlowSquid,
        def!(
            MobCategory::UndergroundWaterCreature, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 10.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 1.0, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Goat: animal + hp 10, speed 0.2F, dmg 2.
    (
        EntityType::Goat,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 10.0), (AttributeId::MovementSpeed, 0.200_000_002_980_232_24),
             (AttributeId::AttackDamage, 2.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Guardian: monster + dmg 6, speed 0.5, hp 30. xpReward 10.
    (
        EntityType::Guardian,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::AttackDamage, 6.0), (AttributeId::MovementSpeed, 0.5),
             (AttributeId::MaxHealth, 30.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::Fixed(10), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Hoglin: monster + hp 40, speed 0.3F, knockback resistance 0.6F,
    // attack knockback 1, dmg 6. canBeLeashed overridden true.
    // getBaseExperienceReward returns xpReward (no equipment bonus);
    // xpReward drops to 3 while zombifying.
    (
        EntityType::Hoglin,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 40.0), (AttributeId::MovementSpeed, 0.300_000_011_920_928_96),
             (AttributeId::KnockbackResistance, 0.600_000_023_841_857_9),
             (AttributeId::AttackKnockback, 1.0), (AttributeId::AttackDamage, 6.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Horse: base horse attributes with no extra adds. At spawn
    // randomizeAttributes re-rolls: hp = 15 + rand(8) + rand(9) (15..30),
    // speed = (0.45F + 3 x rand x 0.3) x 0.25 (0.1125..0.3375),
    // jump = 0.4F + 3 x rand x 0.2 (0.4..1.0).
    (
        EntityType::Horse,
        def!(
            MobCategory::Creature, AttributeChain::BaseHorse,
            [],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 6
        ),
    ),
    // Husk: DefaultAttributes maps it to Zombie.createAttributes.
    (
        EntityType::Husk,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::FollowRange, 35.0), (AttributeId::MovementSpeed, 0.230_000_004_172_325_13),
             (AttributeId::AttackDamage, 3.0), (AttributeId::Armor, 2.0),
             (AttributeId::SpawnReinforcements, 0.0)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 0.5, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Illusioner: monster + speed 0.5, follow 18, hp 32.
    (
        EntityType::Illusioner,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MovementSpeed, 0.5), (AttributeId::FollowRange, 18.0),
             (AttributeId::MaxHealth, 32.0)],
            fire = false, undead = false, arthro = false, illager = true, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // IronGolem: mob + hp 100, speed 0.25, knockback resistance 1, dmg 15,
    // step 1. Category MISC.
    (
        EntityType::IronGolem,
        def!(
            MobCategory::Misc, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 100.0), (AttributeId::MovementSpeed, 0.25),
             (AttributeId::KnockbackResistance, 1.0), (AttributeId::AttackDamage, 15.0),
             (AttributeId::StepHeight, 1.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Zero, baby = 1.0, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Llama.createAttributes = createBaseChestedHorseAttributes, no adds.
    (
        EntityType::Llama,
        def!(
            MobCategory::Creature, AttributeChain::BaseChestedHorse,
            [],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 6
        ),
    ),
    // MagmaCube: monster + speed 0.2F. Health/speed/damage/armor scale with
    // size at runtime (Slime.setSize: hp = size^2, speed = 0.2 + 0.1*size,
    // dmg = size; MagmaCube additionally sets armor = size*3).
    (
        EntityType::MagmaCube,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MovementSpeed, 0.200_000_002_980_232_24)],
            fire = true, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::SlimeSize, baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Mannequin: DefaultAttributes maps it to LivingEntity.createLivingAttributes
    // (extends Avatar, which extends LivingEntity). All defaults.
    (
        EntityType::Mannequin,
        def!(
            MobCategory::Misc, AttributeChain::Living,
            [],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Zero, baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Mooshroom: DefaultAttributes maps it to Cow.createAttributes.
    (
        EntityType::Mooshroom,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 10.0), (AttributeId::MovementSpeed, 0.200_000_002_980_232_24)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Mule: base chested horse, no extra adds.
    (
        EntityType::Mule,
        def!(
            MobCategory::Creature, AttributeChain::BaseChestedHorse,
            [],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 6
        ),
    ),
    // Nautilus (AbstractNautilus.createAttributes): animal + hp 15,
    // speed 1.0, dmg 3, knockback resistance 0.3F. canBeLeashed =
    // !isAggravated.
    (
        EntityType::Nautilus,
        def!(
            MobCategory::WaterCreature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 15.0), (AttributeId::MovementSpeed, 1.0),
             (AttributeId::AttackDamage, 3.0), (AttributeId::KnockbackResistance, 0.300_000_011_920_928_96)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Conditional, cluster = 4
        ),
    ),
    // Ocelot: animal + hp 10, speed 0.3F, dmg 3.
    (
        EntityType::Ocelot,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 10.0), (AttributeId::MovementSpeed, 0.300_000_011_920_928_96),
             (AttributeId::AttackDamage, 3.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Panda: animal + speed 0.15F, dmg 6. No MAX_HEALTH add -> attribute
    // default 20. canBeLeashed overridden false.
    (
        EntityType::Panda,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MovementSpeed, 0.150_000_005_960_464_48), (AttributeId::AttackDamage, 6.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Parched: AbstractSkeleton (speed 0.25) + hp 16.
    (
        EntityType::Parched,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MovementSpeed, 0.25), (AttributeId::MaxHealth, 16.0)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Parrot: animal + hp 6, flying 0.4F, speed 0.2F, dmg 3.
    (
        EntityType::Parrot,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 6.0), (AttributeId::FlyingSpeed, 0.400_000_005_960_464_5),
             (AttributeId::MovementSpeed, 0.200_000_002_980_232_24), (AttributeId::AttackDamage, 3.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Phantom: MC `Phantom.createAttributes` = monster chain + ATTACK_DAMAGE
    // 6 + FOLLOW_RANGE 64 (hp 20 attribute default). xpReward 5.
    (
        EntityType::Phantom,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 20.0), (AttributeId::AttackDamage, 6.0),
             (AttributeId::FollowRange, 64.0)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Pig: animal + hp 10, speed 0.25.
    (
        EntityType::Pig,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 10.0), (AttributeId::MovementSpeed, 0.25)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Piglin: monster + hp 16, speed 0.35F, dmg 5. Baby form exists
    // (BABY_DIMENSIONS 0.5). getBaseExperienceReward returns xpReward
    // directly (no equipment bonus).
    (
        EntityType::Piglin,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 16.0), (AttributeId::MovementSpeed, 0.349_999_994_039_535_5),
             (AttributeId::AttackDamage, 5.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 0.5, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // PiglinBrute: monster + hp 50, speed 0.35F, dmg 7, follow 12. xp 20.
    (
        EntityType::PiglinBrute,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 50.0), (AttributeId::MovementSpeed, 0.349_999_994_039_535_5),
             (AttributeId::AttackDamage, 7.0), (AttributeId::FollowRange, 12.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(20), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Pillager: monster + speed 0.35F, hp 24, dmg 5, follow 32.
    // Cluster override 1.
    (
        EntityType::Pillager,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MovementSpeed, 0.349_999_994_039_535_5), (AttributeId::MaxHealth, 24.0),
             (AttributeId::AttackDamage, 5.0), (AttributeId::FollowRange, 32.0)],
            fire = false, undead = false, arthro = false, illager = true, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 1
        ),
    ),
    // PolarBear: animal + hp 30, follow 20, speed 0.25, dmg 6.
    (
        EntityType::PolarBear,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 30.0), (AttributeId::FollowRange, 20.0),
             (AttributeId::MovementSpeed, 0.25), (AttributeId::AttackDamage, 6.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Pufferfish: AbstractFish = mob + hp 3. Cluster 8 (AbstractFish).
    (
        EntityType::Pufferfish,
        def!(
            MobCategory::WaterAmbient, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 3.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 1.0, leash = LeashRule::Denied, cluster = 8
        ),
    ),
    // Rabbit: animal + hp 3, speed 0.3F, dmg 3.
    (
        EntityType::Rabbit,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 3.0), (AttributeId::MovementSpeed, 0.300_000_011_920_928_96),
             (AttributeId::AttackDamage, 3.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Ravager: monster + hp 100, speed 0.3D, knockback resistance 0.75,
    // dmg 12, attack knockback 1.5, follow 32, step 1. xpReward 20.
    (
        EntityType::Ravager,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 100.0), (AttributeId::MovementSpeed, 0.3),
             (AttributeId::KnockbackResistance, 0.75), (AttributeId::AttackDamage, 12.0),
             (AttributeId::AttackKnockback, 1.5), (AttributeId::FollowRange, 32.0),
             (AttributeId::StepHeight, 1.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(20), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Salmon: AbstractFish = mob + hp 3. Max school size override 5.
    (
        EntityType::Salmon,
        def!(
            MobCategory::WaterAmbient, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 3.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 1.0, leash = LeashRule::Denied, cluster = 5
        ),
    ),
    // Sheep: animal + hp 8, speed 0.23F.
    (
        EntityType::Sheep,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 8.0), (AttributeId::MovementSpeed, 0.230_000_004_172_325_13)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Shulker: mob + hp 30. fireImmune registration.
    (
        EntityType::Shulker,
        def!(
            MobCategory::Monster, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 30.0)],
            fire = true, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Silverfish: monster + hp 8, speed 0.25, dmg 1.
    (
        EntityType::Silverfish,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 8.0), (AttributeId::MovementSpeed, 0.25),
             (AttributeId::AttackDamage, 1.0)],
            fire = false, undead = false, arthro = true, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Skeleton: AbstractSkeleton = monster + speed 0.25 (hp 20 default).
    (
        EntityType::Skeleton,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MovementSpeed, 0.25)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // SkeletonHorse: base horse + hp 15, speed 0.2F. Jump is re-rolled at
    // spawn (0.4..1.0). In the `skeletons` tag (undead).
    (
        EntityType::SkeletonHorse,
        def!(
            MobCategory::Creature, AttributeChain::BaseHorse,
            [(AttributeId::MaxHealth, 15.0), (AttributeId::MovementSpeed, 0.200_000_002_980_232_24)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 6
        ),
    ),
    // Slime: DefaultAttributes maps it to bare Monster.createMonsterAttributes.
    // setSize(size) re-scales: hp = size^2, speed = 0.2 + 0.1*size,
    // dmg = size, xpReward = size.
    (
        EntityType::Slime,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::SlimeSize, baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Sniffer: animal + speed 0.1F, hp 14.
    (
        EntityType::Sniffer,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MovementSpeed, 0.100_000_001_490_116_12), (AttributeId::MaxHealth, 14.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // SnowGolem: mob + hp 4, speed 0.2F. Category MISC.
    (
        EntityType::SnowGolem,
        def!(
            MobCategory::Misc, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 4.0), (AttributeId::MovementSpeed, 0.200_000_002_980_232_24)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Zero, baby = 1.0, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Spider: monster + hp 16, speed 0.3F.
    (
        EntityType::Spider,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 16.0), (AttributeId::MovementSpeed, 0.300_000_011_920_928_96)],
            fire = false, undead = false, arthro = true, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Squid: mob + hp 10. canBeLeashed overridden true (WaterAnimal default
    // is false).
    (
        EntityType::Squid,
        def!(
            MobCategory::WaterCreature, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 10.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 1.0, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Stray: DefaultAttributes maps it to AbstractSkeleton.createAttributes.
    (
        EntityType::Stray,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MovementSpeed, 0.25)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Strider: animal + speed 0.175F. No MAX_HEALTH add -> default 20.
    // fireImmune registration; lava/water speed behaviour is code-driven in
    // Strider (warm blocks / suffocation), not attribute-driven.
    (
        EntityType::Strider,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MovementSpeed, 0.174_999_997_019_767_76)],
            fire = true, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Tadpole: animal + speed 1.0, hp 6. Cluster 8 (AbstractFish).
    (
        EntityType::Tadpole,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MovementSpeed, 1.0), (AttributeId::MaxHealth, 6.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 1.0, leash = LeashRule::Denied, cluster = 8
        ),
    ),
    // TraderLlama: DefaultAttributes maps it to Llama.createAttributes
    // (= base chested horse).
    (
        EntityType::TraderLlama,
        def!(
            MobCategory::Creature, AttributeChain::BaseChestedHorse,
            [],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Allowed, cluster = 6
        ),
    ),
    // TropicalFish: AbstractFish = mob + hp 3. Cluster = school size = 8.
    (
        EntityType::TropicalFish,
        def!(
            MobCategory::WaterAmbient, AttributeChain::Mob,
            [(AttributeId::MaxHealth, 3.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 1.0, leash = LeashRule::Denied, cluster = 8
        ),
    ),
    // Turtle: animal + hp 30, speed 0.25, step 1. BABY_SCALE 0.3.
    // canBeLeashed overridden false.
    (
        EntityType::Turtle,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 30.0), (AttributeId::MovementSpeed, 0.25),
             (AttributeId::StepHeight, 1.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 0.3, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Vex: monster + hp 14, dmg 4. fireImmune registration. xpReward 3.
    (
        EntityType::Vex,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 14.0), (AttributeId::AttackDamage, 4.0)],
            fire = true, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(3), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Villager: mob + speed 0.5. Category MISC. AbstractVillager.canBeLeashed=false.
    (
        EntityType::Villager,
        def!(
            MobCategory::Misc, AttributeChain::Mob,
            [(AttributeId::MovementSpeed, 0.5)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Zero, baby = 0.5, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Vindicator: monster + speed 0.35F, follow 12, hp 24, dmg 5.
    (
        EntityType::Vindicator,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MovementSpeed, 0.349_999_994_039_535_5), (AttributeId::FollowRange, 12.0),
             (AttributeId::MaxHealth, 24.0), (AttributeId::AttackDamage, 5.0)],
            fire = false, undead = false, arthro = false, illager = true, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // WanderingTrader: bare Mob.createMobAttributes — movement speed is the
    // attribute default 0.7 in 1.21.11 (unlike Villager's 0.5).
    (
        EntityType::WanderingTrader,
        def!(
            MobCategory::Creature, AttributeChain::Mob,
            [],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Zero, baby = 0.5, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Warden: monster + hp 500, speed 0.3F, knockback resistance 1,
    // attack knockback 1.5, dmg 30, follow 24. fireImmune registration.
    (
        EntityType::Warden,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 500.0), (AttributeId::MovementSpeed, 0.300_000_011_920_928_96),
             (AttributeId::KnockbackResistance, 1.0), (AttributeId::AttackKnockback, 1.5),
             (AttributeId::AttackDamage, 30.0), (AttributeId::FollowRange, 24.0)],
            fire = true, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Witch: monster + hp 26, speed 0.25.
    (
        EntityType::Witch,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 26.0), (AttributeId::MovementSpeed, 0.25)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // WitherBoss: monster + hp 300, speed 0.6F, flying 0.6F, follow 40,
    // armor 4. xpReward 50.
    (
        EntityType::Wither,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 300.0), (AttributeId::MovementSpeed, 0.600_000_023_841_857_9),
             (AttributeId::FlyingSpeed, 0.600_000_023_841_857_9), (AttributeId::FollowRange, 40.0),
             (AttributeId::Armor, 4.0)],
            fire = true, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(50), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // WitherSkeleton: AbstractSkeleton = monster + speed 0.25; `finalizeSpawn`
    // raises AttackDamage to 4.0 (vs the 2.0 Monster default).
    // fireImmune registration.
    (
        EntityType::WitherSkeleton,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MovementSpeed, 0.25), (AttributeId::AttackDamage, 4.0)],
            fire = true, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Wolf: animal + speed 0.3F, hp 8, dmg 4. canBeLeashed = !isAngry.
    // Cluster override 8.
    (
        EntityType::Wolf,
        def!(
            MobCategory::Creature, AttributeChain::Animal,
            [(AttributeId::MovementSpeed, 0.300_000_011_920_928_96), (AttributeId::MaxHealth, 8.0),
             (AttributeId::AttackDamage, 4.0)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Conditional, cluster = 8
        ),
    ),
    // Zoglin: monster + hp 40, speed 0.3F, knockback resistance 0.6F,
    // attack knockback 1, dmg 6. canBeLeashed overridden true.
    (
        EntityType::Zoglin,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::MaxHealth, 40.0), (AttributeId::MovementSpeed, 0.300_000_011_920_928_96),
             (AttributeId::KnockbackResistance, 0.600_000_023_841_857_9),
             (AttributeId::AttackKnockback, 1.0), (AttributeId::AttackDamage, 6.0)],
            fire = true, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 1.0, leash = LeashRule::Allowed, cluster = 4
        ),
    ),
    // Zombie: monster + follow 35, speed 0.23F, dmg 3, armor 2,
    // SPAWN_REINFORCEMENTS_CHANCE (registered at its 0.0 attribute default).
    // Baby zombies: dimensions scale 0.5, "baby" speed modifier
    // +0.5 ADD_MULTIPLIED_BASE, XP x 2.5.
    (
        EntityType::Zombie,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::FollowRange, 35.0), (AttributeId::MovementSpeed, 0.230_000_004_172_325_13),
             (AttributeId::AttackDamage, 3.0), (AttributeId::Armor, 2.0),
             (AttributeId::SpawnReinforcements, 0.0)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 0.5, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // ZombieHorse: base horse + hp 25. canBeLeashed =
    // isTamed || !isMobControlled.
    (
        EntityType::ZombieHorse,
        def!(
            MobCategory::Monster, AttributeChain::BaseHorse,
            [(AttributeId::MaxHealth, 25.0)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Conditional, cluster = 6
        ),
    ),
    // ZombieNautilus: AbstractNautilus + speed 1.1F (duplicate MOVEMENT_SPEED
    // add, last wins). canBeLeashed = !isAggravated && !isMobControlled.
    (
        EntityType::ZombieNautilus,
        def!(
            MobCategory::Monster, AttributeChain::Animal,
            [(AttributeId::MaxHealth, 15.0), (AttributeId::MovementSpeed, 1.0),
             (AttributeId::AttackDamage, 3.0), (AttributeId::KnockbackResistance, 0.300_000_011_920_928_96),
             (AttributeId::MovementSpeed, 1.100_000_023_841_858)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = true,
            xp = XpReward::AnimalRandom, baby = 0.5, leash = LeashRule::Conditional, cluster = 4
        ),
    ),
    // ZombieVillager: DefaultAttributes maps it to Zombie.createAttributes.
    (
        EntityType::ZombieVillager,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::FollowRange, 35.0), (AttributeId::MovementSpeed, 0.230_000_004_172_325_13),
             (AttributeId::AttackDamage, 3.0), (AttributeId::Armor, 2.0),
             (AttributeId::SpawnReinforcements, 0.0)],
            fire = false, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 0.5, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // ZombifiedPiglin: Zombie.createAttributes + SPAWN_REINFORCEMENTS 0.0,
    // speed 0.23F, dmg 5 (duplicates keep the last value).
    (
        EntityType::ZombifiedPiglin,
        def!(
            MobCategory::Monster, AttributeChain::Monster,
            [(AttributeId::FollowRange, 35.0), (AttributeId::MovementSpeed, 0.230_000_004_172_325_13),
             (AttributeId::AttackDamage, 3.0), (AttributeId::Armor, 2.0),
             (AttributeId::SpawnReinforcements, 0.0), (AttributeId::SpawnReinforcements, 0.0),
             (AttributeId::MovementSpeed, 0.230_000_004_172_325_13), (AttributeId::AttackDamage, 5.0)],
            fire = true, undead = true, arthro = false, illager = false, aquatic = false,
            xp = XpReward::Fixed(5), baby = 0.5, leash = LeashRule::Denied, cluster = 4
        ),
    ),
    // Player: LivingEntity.createLivingAttributes + ATTACK_DAMAGE 1,
    // MOVEMENT_SPEED 0.1F, then the player-only attributes at their
    // Attributes.java defaults (bare adds): ATTACK_SPEED 4, LUCK 0,
    // BLOCK_BREAK_SPEED 1, SUBMERGED_MINING_SPEED 0.2, SNEAKING_SPEED 0.3,
    // MINING_EFFICIENCY 0, SWEEPING_DAMAGE_RATIO 0, plus explicit
    // BLOCK_INTERACTION_RANGE 4.5, ENTITY_INTERACTION_RANGE 3 and the two
    // waypoint ranges at 6.0E7.
    (
        EntityType::Player,
        def!(
            MobCategory::Misc, AttributeChain::Living,
            [(AttributeId::AttackDamage, 1.0), (AttributeId::MovementSpeed, 0.100_000_001_490_116_12),
             (AttributeId::AttackSpeed, 4.0), (AttributeId::Luck, 0.0),
             (AttributeId::BlockInteractionRange, 4.5), (AttributeId::EntityInteractionRange, 3.0),
             (AttributeId::BlockBreakSpeed, 1.0), (AttributeId::SubmergedMiningSpeed, 0.2),
             (AttributeId::SneakingSpeed, 0.3), (AttributeId::MiningEfficiency, 0.0),
             (AttributeId::SweepingDamageRatio, 0.0),
             (AttributeId::WaypointTransmitRange, 6.0e7), (AttributeId::WaypointReceiveRange, 6.0e7)],
            fire = false, undead = false, arthro = false, illager = false, aquatic = false,
            xp = XpReward::PlayerLevel, baby = 1.0, leash = LeashRule::Denied, cluster = 4
        ),
    ),
];

/// Number of living types with a [`MobDef`] (= the size of
/// `DefaultAttributes.SUPPLIERS`).
pub const MOB_DEF_COUNT: usize = MOB_DEFS.len();

/// Look up the definition of a living entity type. Non-living types
/// (boats, minecarts, projectiles, items, displays, ...) return `None`.
pub fn mob_def(t: EntityType) -> Option<&'static MobDef> {
    MOB_DEFS.iter().find(|(ty, _)| *ty == t).map(|(_, def)| def)
}

/// All `(EntityType, MobDef)` rows, in registration order.
pub fn all_mob_defs() -> &'static [(EntityType, MobDef)] {
    MOB_DEFS
}

/// Entity-type tag `minecraft:undead` membership (MC 1.21.11's replacement
/// for `MobType.UNDEAD` — used by Smite and inverted healing/harm).
pub fn is_undead(t: EntityType) -> bool {
    mob_def(t).is_some_and(|def| def.undead)
}

/// Entity-type tag `minecraft:arthropod` membership (Bane of Arthropods).
pub fn is_arthropod(t: EntityType) -> bool {
    mob_def(t).is_some_and(|def| def.arthropod)
}

/// `EntityType.fireImmune` registration flag (or class override — Creaking
/// is additionally fire-immune while heart-bound).
pub fn is_fire_immune(t: EntityType) -> bool {
    mob_def(t).is_some_and(|def| def.fire_immune)
}

/// `MobCategory` from the `EntityType` registration; `None` for non-living
/// types.
pub fn category(t: EntityType) -> Option<MobCategory> {
    mob_def(t).map(|def| def.category)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EntityType as T;

    /// Every `EntityType` variant (157 in MC 1.21.11), in enum order.
    const ALL_TYPES: [T; 157] = [
        T::AcaciaBoat, T::AcaciaChestBoat, T::Allay, T::AreaEffectCloud, T::Armadillo,
        T::ArmorStand, T::Arrow, T::Axolotl, T::BambooChestRaft, T::BambooRaft,
        T::Bat, T::Bee, T::BirchBoat, T::BirchChestBoat, T::Blaze,
        T::BlockDisplay, T::Bogged, T::Breeze, T::BreezeWindCharge, T::Camel,
        T::CamelHusk, T::Cat, T::CaveSpider, T::CherryBoat, T::CherryChestBoat,
        T::ChestMinecart, T::Chicken, T::Cod, T::CopperGolem, T::CommandBlockMinecart,
        T::Cow, T::Creaking, T::Creeper, T::DarkOakBoat, T::DarkOakChestBoat,
        T::Dolphin, T::Donkey, T::DragonFireball, T::Drowned, T::Egg,
        T::ElderGuardian, T::Enderman, T::Endermite, T::EnderDragon, T::EnderPearl,
        T::EndCrystal, T::Evoker, T::EvokerFangs, T::ExperienceBottle, T::ExperienceOrb,
        T::EyeOfEnder, T::FallingBlock, T::Fireball, T::FireworkRocket, T::Fox,
        T::Frog, T::FurnaceMinecart, T::Ghast, T::HappyGhast, T::Giant,
        T::GlowItemFrame, T::GlowSquid, T::Goat, T::Guardian, T::Hoglin,
        T::HopperMinecart, T::Horse, T::Husk, T::Illusioner, T::Interaction,
        T::IronGolem, T::Item, T::ItemDisplay, T::ItemFrame, T::JungleBoat,
        T::JungleChestBoat, T::LeashKnot, T::LightningBolt, T::Llama, T::LlamaSpit,
        T::MagmaCube, T::MangroveBoat, T::MangroveChestBoat, T::Mannequin, T::Marker,
        T::Minecart, T::Mooshroom, T::Mule, T::Nautilus, T::OakBoat,
        T::OakChestBoat, T::Ocelot, T::OminousItemSpawner, T::Painting, T::PaleOakBoat,
        T::PaleOakChestBoat, T::Panda, T::Parched, T::Parrot, T::Phantom,
        T::Pig, T::Piglin, T::PiglinBrute, T::Pillager, T::PolarBear,
        T::SplashPotion, T::LingeringPotion, T::Pufferfish, T::Rabbit, T::Ravager,
        T::Salmon, T::Sheep, T::Shulker, T::ShulkerBullet, T::Silverfish,
        T::Skeleton, T::SkeletonHorse, T::Slime, T::SmallFireball, T::Sniffer,
        T::Snowball, T::SnowGolem, T::SpawnerMinecart, T::SpectralArrow, T::Spider,
        T::SpruceBoat, T::SpruceChestBoat, T::Squid, T::Stray, T::Strider,
        T::Tadpole, T::TextDisplay, T::Tnt, T::TntMinecart, T::TraderLlama,
        T::Trident, T::TropicalFish, T::Turtle, T::Vex, T::Villager,
        T::Vindicator, T::WanderingTrader, T::Warden, T::WindCharge, T::Witch,
        T::Wither, T::WitherSkeleton, T::WitherSkull, T::Wolf, T::Zoglin,
        T::Zombie, T::ZombieHorse, T::ZombieNautilus, T::ZombieVillager, T::ZombifiedPiglin,
        T::Player, T::FishingBobber,
    ];

    /// The exact living set = `DefaultAttributes.SUPPLIERS` keys.
    const LIVING_TYPES: [T; 92] = [
        T::Allay, T::Armadillo, T::ArmorStand, T::Axolotl, T::Bat, T::Bee, T::Blaze,
        T::Bogged, T::Breeze, T::Camel, T::CamelHusk, T::Cat, T::CaveSpider, T::Chicken,
        T::Cod, T::CopperGolem, T::Cow, T::Creaking, T::Creeper, T::Dolphin, T::Donkey,
        T::Drowned, T::ElderGuardian, T::Enderman, T::Endermite, T::EnderDragon,
        T::Evoker, T::Fox, T::Frog, T::Ghast, T::HappyGhast, T::Giant, T::GlowSquid,
        T::Goat, T::Guardian, T::Hoglin, T::Horse, T::Husk, T::Illusioner, T::IronGolem,
        T::Llama, T::MagmaCube, T::Mannequin, T::Mooshroom, T::Mule, T::Nautilus,
        T::Ocelot, T::Panda, T::Parched, T::Parrot, T::Phantom, T::Pig, T::Piglin,
        T::PiglinBrute, T::Pillager, T::PolarBear, T::Pufferfish, T::Rabbit, T::Ravager,
        T::Salmon, T::Sheep, T::Shulker, T::Silverfish, T::Skeleton, T::SkeletonHorse,
        T::Slime, T::Sniffer, T::SnowGolem, T::Spider, T::Squid, T::Stray, T::Strider,
        T::Tadpole, T::TraderLlama, T::TropicalFish, T::Turtle, T::Vex, T::Villager,
        T::Vindicator, T::WanderingTrader, T::Warden, T::Witch, T::Wither,
        T::WitherSkeleton, T::Wolf, T::Zoglin, T::Zombie, T::ZombieHorse,
        T::ZombieNautilus, T::ZombieVillager, T::ZombifiedPiglin, T::Player,
    ];

    #[test]
    fn table_covers_exactly_the_living_types() {
        assert_eq!(MOB_DEF_COUNT, 92);
        assert_eq!(MOB_DEFS.len(), LIVING_TYPES.len());
        for (ty, _) in MOB_DEFS {
            assert!(LIVING_TYPES.contains(ty), "unexpected entry {ty:?}");
        }
        for ty in ALL_TYPES {
            let is_living = LIVING_TYPES.contains(&ty);
            assert_eq!(
                mob_def(ty).is_some(),
                is_living,
                "mob_def presence mismatch for {ty:?}"
            );
        }
        // Keys are unique.
        for (i, (a, _)) in MOB_DEFS.iter().enumerate() {
            for (b, _) in &MOB_DEFS[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn non_living_types_have_no_def() {
        for ty in [
            T::OakBoat, T::Minecart, T::Item, T::Arrow, T::Fireball, T::Tnt,
            T::ExperienceOrb, T::FishingBobber, T::Painting, T::LeashKnot,
            T::LightningBolt, T::Marker, T::BreezeWindCharge, T::EvokerFangs,
            T::ShulkerBullet, T::WitherSkull, T::EndCrystal,
        ] {
            assert!(mob_def(ty).is_none(), "{ty:?} should have no MobDef");
        }
    }

    #[test]
    fn zombie_values() {
        let def = mob_def(T::Zombie).unwrap();
        assert_eq!(def.max_health(), 20.0); // attribute default
        assert_eq!(def.movement_speed(), 0.230_000_004_172_325_13);
        assert_eq!(def.attribute(AttributeId::Armor), 2.0);
        assert_eq!(def.attack_damage(), 3.0);
        assert_eq!(def.follow_range(), 35.0);
        assert_eq!(def.attribute(AttributeId::SpawnReinforcements), 0.0);
        assert!(def.undead && !def.fire_immune);
        assert_eq!(def.category, MobCategory::Monster);
        assert_eq!(def.baby_scale, 0.5);
        assert_eq!(def.xp, XpReward::Fixed(5));
    }

    #[test]
    fn skeleton_family_values() {
        for ty in [T::Skeleton, T::Stray, T::WitherSkeleton] {
            let def = mob_def(ty).unwrap();
            assert_eq!(def.max_health(), 20.0);
            assert_eq!(def.movement_speed(), 0.25);
            assert!(def.undead);
        }
        assert_eq!(mob_def(T::Bogged).unwrap().max_health(), 16.0);
        assert_eq!(mob_def(T::Parched).unwrap().max_health(), 16.0);
        assert!(mob_def(T::WitherSkeleton).unwrap().fire_immune);
        assert!(!mob_def(T::Skeleton).unwrap().fire_immune);
    }

    #[test]
    fn creeper_and_enderman_values() {
        let creeper = mob_def(T::Creeper).unwrap();
        assert_eq!(creeper.max_health(), 20.0);
        assert_eq!(creeper.movement_speed(), 0.25);
        let enderman = mob_def(T::Enderman).unwrap();
        assert_eq!(enderman.max_health(), 40.0);
        assert_eq!(enderman.movement_speed(), 0.300_000_011_920_928_96);
        assert_eq!(enderman.attack_damage(), 7.0);
        assert_eq!(enderman.follow_range(), 64.0);
        assert_eq!(enderman.attribute(AttributeId::StepHeight), 1.0);
    }

    #[test]
    fn horse_base_and_camel_values() {
        let horse = mob_def(T::Horse).unwrap();
        assert_eq!(horse.max_health(), 53.0);
        assert_eq!(horse.movement_speed(), 0.224_999_994_039_535_52);
        assert_eq!(horse.jump_strength(), 0.7);
        assert_eq!(horse.attribute(AttributeId::SafeFallDistance), 6.0);
        assert_eq!(horse.attribute(AttributeId::FallDamageMultiplier), 0.5);
        let camel = mob_def(T::Camel).unwrap();
        assert_eq!(camel.max_health(), 32.0);
        assert_eq!(camel.movement_speed(), 0.090_000_003_576_278_69);
        assert_eq!(camel.jump_strength(), 0.419_999_986_886_978_15);
        assert_eq!(camel.attribute(AttributeId::StepHeight), 1.5);
        let donkey = mob_def(T::Donkey).unwrap();
        assert_eq!(donkey.movement_speed(), 0.174_999_997_019_767_76);
        assert_eq!(donkey.jump_strength(), 0.5);
        assert_eq!(donkey.max_health(), 53.0);
    }

    #[test]
    fn blaze_strider_warden_fire_and_speed() {
        let blaze = mob_def(T::Blaze).unwrap();
        assert!(blaze.fire_immune);
        assert_eq!(blaze.attack_damage(), 6.0);
        assert_eq!(blaze.follow_range(), 48.0);
        let strider = mob_def(T::Strider).unwrap();
        assert!(strider.fire_immune);
        assert_eq!(strider.max_health(), 20.0); // not explicitly set
        assert_eq!(strider.movement_speed(), 0.174_999_997_019_767_76);
        let warden = mob_def(T::Warden).unwrap();
        assert!(warden.fire_immune);
        assert_eq!(warden.max_health(), 500.0);
        assert_eq!(warden.attack_damage(), 30.0);
        assert_eq!(warden.attribute(AttributeId::AttackKnockback), 1.5);
        assert_eq!(warden.attribute(AttributeId::KnockbackResistance), 1.0);
        assert_eq!(warden.follow_range(), 24.0);
    }

    #[test]
    fn bosses_and_giants() {
        let wither = mob_def(T::Wither).unwrap();
        assert_eq!(wither.max_health(), 300.0);
        assert_eq!(wither.flying_speed(), 0.600_000_023_841_857_9);
        assert_eq!(wither.attribute(AttributeId::Armor), 4.0);
        assert!(wither.undead && wither.fire_immune);
        assert_eq!(wither.xp, XpReward::Fixed(50));
        let dragon = mob_def(T::EnderDragon).unwrap();
        assert_eq!(dragon.max_health(), 200.0);
        assert_eq!(dragon.attribute(AttributeId::CameraDistance), 16.0);
        assert!(dragon.fire_immune && !dragon.undead);
        let giant = mob_def(T::Giant).unwrap();
        assert_eq!(giant.max_health(), 100.0);
        assert_eq!(giant.attack_damage(), 50.0);
    }

    #[test]
    fn player_values() {
        let player = mob_def(T::Player).unwrap();
        assert_eq!(player.max_health(), 20.0); // attribute default
        assert_eq!(player.movement_speed(), 0.100_000_001_490_116_12);
        assert_eq!(player.attack_damage(), 1.0);
        assert_eq!(player.attribute(AttributeId::AttackSpeed), 4.0);
        assert_eq!(player.attribute(AttributeId::BlockInteractionRange), 4.5);
        assert_eq!(player.attribute(AttributeId::EntityInteractionRange), 3.0);
        assert_eq!(player.attribute(AttributeId::WaypointTransmitRange), 6.0e7);
        assert_eq!(player.xp, XpReward::PlayerLevel);
        assert_eq!(player.category, MobCategory::Misc);
    }

    #[test]
    fn chain_defaults_fill_unlisted_attributes() {
        // Phantom: MC createAttributes adds dmg 6 + follow 64 to the monster
        // chain (hp 20 attribute default).
        let phantom = mob_def(T::Phantom).unwrap();
        assert_eq!(phantom.max_health(), 20.0);
        assert_eq!(phantom.attack_damage(), 6.0);
        assert_eq!(phantom.follow_range(), 64.0);
        // Slime: bare monster chain -> hp 20 / dmg 2 defaults, follow 16.
        let slime = mob_def(T::Slime).unwrap();
        assert_eq!(slime.max_health(), 20.0);
        assert_eq!(slime.attack_damage(), 2.0);
        assert_eq!(slime.follow_range(), 16.0);
        // Creeper: monster chain attack damage default 2.
        assert_eq!(mob_def(T::Creeper).unwrap().attack_damage(), 2.0);
        // Wandering trader: bare mob chain -> speed is the attribute
        // default 0.7, follow range 16.
        let trader = mob_def(T::WanderingTrader).unwrap();
        assert_eq!(trader.movement_speed(), 0.7);
        assert_eq!(trader.follow_range(), 16.0);
        // Allay: mob chain -> follow range 16 (no animal tempt range).
        assert_eq!(mob_def(T::Allay).unwrap().follow_range(), 16.0);
        // Panda never adds MAX_HEALTH -> attribute default 20.
        assert_eq!(mob_def(T::Panda).unwrap().max_health(), 20.0);
        // Animal chain tempt range 10 unless overridden (HappyGhast: 16).
        assert_eq!(mob_def(T::Cow).unwrap().attribute(AttributeId::TemptRange), 10.0);
        assert_eq!(
            mob_def(T::HappyGhast).unwrap().attribute(AttributeId::TemptRange),
            16.0
        );
    }

    #[test]
    fn duplicate_adds_keep_last_value() {
        // Cave spider: MAX_HEALTH 16 (spider) then 12.
        assert_eq!(mob_def(T::CaveSpider).unwrap().max_health(), 12.0);
        // Elder guardian: guardian values then overrides.
        let elder = mob_def(T::ElderGuardian).unwrap();
        assert_eq!(elder.max_health(), 80.0);
        assert_eq!(elder.attack_damage(), 8.0);
        assert_eq!(elder.movement_speed(), 0.300_000_011_920_928_96);
        // Zombie nautilus: MOVEMENT_SPEED 1.0 then 1.1F.
        assert_eq!(
            mob_def(T::ZombieNautilus).unwrap().movement_speed(),
            1.100_000_023_841_858
        );
        // Zombified piglin: dmg 3 then 5.
        assert_eq!(mob_def(T::ZombifiedPiglin).unwrap().attack_damage(), 5.0);
    }

    #[test]
    fn undead_set_matches_tag() {
        let expected = [
            T::Skeleton, T::Stray, T::WitherSkeleton, T::SkeletonHorse, T::Bogged, T::Parched,
            T::ZombieHorse, T::CamelHusk, T::Zombie, T::ZombieVillager, T::ZombifiedPiglin,
            T::Zoglin, T::Drowned, T::Husk, T::ZombieNautilus, T::Wither, T::Phantom,
        ];
        for ty in ALL_TYPES {
            assert_eq!(is_undead(ty), expected.contains(&ty), "undead mismatch {ty:?}");
        }
    }

    #[test]
    fn arthropod_set_matches_tag() {
        let expected = [T::Bee, T::Endermite, T::Silverfish, T::Spider, T::CaveSpider];
        for ty in ALL_TYPES {
            assert_eq!(
                is_arthropod(ty),
                expected.contains(&ty),
                "arthropod mismatch {ty:?}"
            );
        }
    }

    #[test]
    fn illager_set_matches_tag() {
        let expected = [T::Evoker, T::Illusioner, T::Pillager, T::Vindicator];
        for ty in LIVING_TYPES {
            let def = mob_def(ty).unwrap();
            assert_eq!(def.illager, expected.contains(&ty), "illager mismatch {ty:?}");
        }
    }

    #[test]
    fn aquatic_set_matches_tag() {
        let expected = [
            T::Turtle, T::Axolotl, T::Guardian, T::ElderGuardian, T::Cod, T::Pufferfish,
            T::Salmon, T::TropicalFish, T::Dolphin, T::Squid, T::GlowSquid, T::Tadpole,
            T::Nautilus, T::ZombieNautilus,
        ];
        for ty in ALL_TYPES {
            let got = mob_def(ty).is_some_and(|def| def.aquatic);
            assert_eq!(got, expected.contains(&ty), "aquatic mismatch {ty:?}");
        }
    }

    #[test]
    fn fire_immune_set_matches_registrations() {
        let expected = [
            T::Blaze, T::EnderDragon, T::Ghast, T::MagmaCube, T::Shulker, T::Strider, T::Vex,
            T::Warden, T::Wither, T::WitherSkeleton, T::Zoglin, T::ZombifiedPiglin,
        ];
        for ty in ALL_TYPES {
            assert_eq!(
                is_fire_immune(ty),
                expected.contains(&ty),
                "fire immune mismatch {ty:?}"
            );
        }
    }

    #[test]
    fn category_counts() {
        let mut monster = 0;
        let mut creature = 0;
        let mut misc = 0;
        let mut other = 0;
        for ty in LIVING_TYPES {
            match category(ty).unwrap() {
                MobCategory::Monster => monster += 1,
                MobCategory::Creature => creature += 1,
                MobCategory::Misc => misc += 1,
                _ => other += 1,
            }
        }
        assert_eq!(monster, 44); // incl. camel_husk & zombie_horse (MONSTER in 1.21.11)
        assert_eq!(creature, 31);
        assert_eq!(misc, 7); // armor_stand, copper/iron/snow golem, mannequin, villager, player
        assert_eq!(other, 10); // bat, axolotl, glow_squid, dolphin, squid, nautilus, 4 fish
        // Single-member categories.
        assert_eq!(category(T::Bat), Some(MobCategory::Ambient));
        assert_eq!(category(T::Axolotl), Some(MobCategory::Axolotls));
        assert_eq!(
            category(T::GlowSquid),
            Some(MobCategory::UndergroundWaterCreature)
        );
        assert_eq!(category(T::Cod), Some(MobCategory::WaterAmbient));
        // Category metadata (MobCategory.java).
        assert_eq!(MobCategory::Monster.max_instances_per_chunk(), 70);
        assert_eq!(MobCategory::Creature.max_instances_per_chunk(), 10);
        assert_eq!(MobCategory::WaterAmbient.despawn_distance(), 64);
        assert_eq!(MobCategory::Monster.despawn_distance(), 128);
        assert!(!MobCategory::Monster.is_friendly());
        assert!(MobCategory::Creature.is_persistent());
        assert!(!MobCategory::Monster.is_persistent());
    }

    #[test]
    fn xp_rewards() {
        assert_eq!(mob_def(T::Blaze).unwrap().xp, XpReward::Fixed(10));
        assert_eq!(mob_def(T::Evoker).unwrap().xp, XpReward::Fixed(10));
        assert_eq!(mob_def(T::PiglinBrute).unwrap().xp, XpReward::Fixed(20));
        assert_eq!(mob_def(T::Ravager).unwrap().xp, XpReward::Fixed(20));
        assert_eq!(mob_def(T::Endermite).unwrap().xp, XpReward::Fixed(3));
        assert_eq!(mob_def(T::Vex).unwrap().xp, XpReward::Fixed(3));
        assert_eq!(mob_def(T::Creaking).unwrap().xp, XpReward::Fixed(0));
        assert_eq!(mob_def(T::Slime).unwrap().xp, XpReward::SlimeSize);
        assert_eq!(mob_def(T::MagmaCube).unwrap().xp, XpReward::SlimeSize);
        assert_eq!(mob_def(T::Cow).unwrap().xp, XpReward::AnimalRandom);
        assert_eq!(mob_def(T::Villager).unwrap().xp, XpReward::Zero);
        assert_eq!(mob_def(T::IronGolem).unwrap().xp, XpReward::Zero);
        assert_eq!(mob_def(T::Allay).unwrap().xp, XpReward::Zero);
    }

    #[test]
    fn baby_scales() {
        // LivingEntity.DEFAULT_BABY_SCALE = 0.5 and per-class BABY_SCALE
        // overrides.
        assert_eq!(mob_def(T::Zombie).unwrap().baby_scale, 0.5);
        assert_eq!(mob_def(T::Piglin).unwrap().baby_scale, 0.5);
        assert_eq!(mob_def(T::Wolf).unwrap().baby_scale, 0.5);
        assert_eq!(mob_def(T::Turtle).unwrap().baby_scale, 0.3);
        assert_eq!(mob_def(T::Camel).unwrap().baby_scale, 0.45);
        assert_eq!(mob_def(T::CamelHusk).unwrap().baby_scale, 0.45);
        assert_eq!(mob_def(T::Dolphin).unwrap().baby_scale, 0.65);
        assert_eq!(mob_def(T::Armadillo).unwrap().baby_scale, 0.6);
        assert_eq!(mob_def(T::HappyGhast).unwrap().baby_scale, 0.2375);
        assert_eq!(mob_def(T::Skeleton).unwrap().baby_scale, 1.0);
        assert_eq!(mob_def(T::Player).unwrap().baby_scale, 1.0);
    }

    #[test]
    fn leash_rules() {
        // Mob default: !(this instanceof Enemy).
        assert_eq!(mob_def(T::Zombie).unwrap().leash, LeashRule::Denied);
        assert_eq!(mob_def(T::Spider).unwrap().leash, LeashRule::Denied);
        assert_eq!(mob_def(T::Ghast).unwrap().leash, LeashRule::Denied); // Enemy
        assert_eq!(mob_def(T::Slime).unwrap().leash, LeashRule::Denied); // Enemy
        assert_eq!(mob_def(T::EnderDragon).unwrap().leash, LeashRule::Denied);
        // Overrides.
        assert_eq!(mob_def(T::Hoglin).unwrap().leash, LeashRule::Allowed);
        assert_eq!(mob_def(T::Zoglin).unwrap().leash, LeashRule::Allowed);
        assert_eq!(mob_def(T::Squid).unwrap().leash, LeashRule::Allowed);
        assert_eq!(mob_def(T::Dolphin).unwrap().leash, LeashRule::Allowed);
        assert_eq!(mob_def(T::Axolotl).unwrap().leash, LeashRule::Allowed);
        assert_eq!(mob_def(T::Wolf).unwrap().leash, LeashRule::Conditional);
        assert_eq!(mob_def(T::Nautilus).unwrap().leash, LeashRule::Conditional);
        assert_eq!(mob_def(T::ZombieNautilus).unwrap().leash, LeashRule::Conditional);
        assert_eq!(mob_def(T::CamelHusk).unwrap().leash, LeashRule::Conditional);
        assert_eq!(mob_def(T::ZombieHorse).unwrap().leash, LeashRule::Conditional);
        assert_eq!(mob_def(T::Villager).unwrap().leash, LeashRule::Denied);
        assert_eq!(mob_def(T::WanderingTrader).unwrap().leash, LeashRule::Denied);
        assert_eq!(mob_def(T::Bat).unwrap().leash, LeashRule::Denied);
        assert_eq!(mob_def(T::Turtle).unwrap().leash, LeashRule::Denied);
        assert_eq!(mob_def(T::Panda).unwrap().leash, LeashRule::Denied);
        assert_eq!(mob_def(T::Cod).unwrap().leash, LeashRule::Denied);
        assert_eq!(mob_def(T::Tadpole).unwrap().leash, LeashRule::Denied);
        assert_eq!(mob_def(T::IronGolem).unwrap().leash, LeashRule::Allowed);
        assert_eq!(mob_def(T::ArmorStand).unwrap().leash, LeashRule::Denied);
        assert_eq!(mob_def(T::Player).unwrap().leash, LeashRule::Denied);
    }

    #[test]
    fn spawn_cluster_sizes() {
        assert_eq!(mob_def(T::Zombie).unwrap().max_spawn_cluster_size, 4); // Mob default
        assert_eq!(mob_def(T::Ghast).unwrap().max_spawn_cluster_size, 1);
        assert_eq!(mob_def(T::Pillager).unwrap().max_spawn_cluster_size, 1);
        assert_eq!(mob_def(T::HappyGhast).unwrap().max_spawn_cluster_size, 1);
        assert_eq!(mob_def(T::Wolf).unwrap().max_spawn_cluster_size, 8);
        assert_eq!(mob_def(T::Cod).unwrap().max_spawn_cluster_size, 8);
        assert_eq!(mob_def(T::TropicalFish).unwrap().max_spawn_cluster_size, 8);
        assert_eq!(mob_def(T::Pufferfish).unwrap().max_spawn_cluster_size, 8);
        assert_eq!(mob_def(T::Tadpole).unwrap().max_spawn_cluster_size, 8);
        assert_eq!(mob_def(T::Salmon).unwrap().max_spawn_cluster_size, 5);
        for ty in [T::Horse, T::Donkey, T::Mule, T::Llama, T::TraderLlama,
                   T::SkeletonHorse, T::ZombieHorse, T::Camel, T::CamelHusk] {
            assert_eq!(
                mob_def(ty).unwrap().max_spawn_cluster_size,
                6,
                "AbstractHorse cluster override for {ty:?}"
            );
        }
    }

    #[test]
    fn helpers_agree_with_defs() {
        for (ty, def) in MOB_DEFS {
            assert_eq!(is_undead(*ty), def.undead);
            assert_eq!(is_arthropod(*ty), def.arthropod);
            assert_eq!(is_fire_immune(*ty), def.fire_immune);
            assert_eq!(category(*ty), Some(def.category));
        }
    }

    #[test]
    fn every_def_resolves_sane_attributes() {
        for (ty, def) in MOB_DEFS {
            assert!(def.max_health() >= 1.0, "{ty:?} max_health");
            assert!(def.movement_speed() >= 0.0, "{ty:?} movement_speed");
            assert!(def.follow_range() > 0.0, "{ty:?} follow_range");
        }
    }
}
