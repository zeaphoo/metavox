//! MC `SpawnGroupData` hierarchy (1.21.11) — the per-spawn-group state the
//! natural / chunk-generation spawners thread through every member's
//! `finalizeSpawn`. Each enum variant mirrors a Java subclass; the spawner
//! creates one instance per spawn group (lazily, at the first member's
//! `finalizeSpawn`) and reuses it for every subsequent member, so group-wide
//! rolls (ageable baby chance, zombie baby flag, spider effect) are shared.
//!
//! Sources: `net.minecraft.world.entity.SpawnGroupData` (empty marker
//! interface), `AgeableMob.AgeableMobGroupData`, `Zombie.ZombieGroupData`,
//! `Spider.SpiderEffectsGroupData`,
//! `AbstractSchoolingFish.SchoolSpawnGroupData`, `Axolotl.AxolotlGroupData`.

#![allow(dead_code)]

use crate::{AxolotlGroupData, EffectType, Entity, JavaRandom};

/// MC `SpawnGroupData` — one of the Java implementations threaded through
/// `finalizeSpawn` by the spawners.
#[derive(Clone, Debug)]
pub enum SpawnGroupData {
    /// MC `AgeableMob.AgeableMobGroupData`.
    Ageable(AgeableMobGroupData),
    /// MC `Zombie.ZombieGroupData`.
    Zombie(ZombieGroupData),
    /// MC `Spider.SpiderEffectsGroupData`.
    SpiderEffects(SpiderEffectsGroupData),
    /// MC `AbstractSchoolingFish.SchoolSpawnGroupData`.
    School(SchoolSpawnGroupData),
    /// MC `Axolotl.AxolotlGroupData` (`extends AgeableMobGroupData`).
    Axolotl(AxolotlGroupData),
}

/// MC `AgeableMob.AgeableMobGroupData` — `groupSize` is shared across the
/// group; `AgeableMob.finalizeSpawn` (AgeableMob.java:33-40) rolls a baby for
/// every member after the first (`groupSize > 0`) with
/// `nextFloat() <= babySpawnChance`, then increments the counter.
#[derive(Clone, Debug)]
pub struct AgeableMobGroupData {
    group_size: i32,
    should_spawn_baby: bool,
    baby_spawn_chance: f32,
}

impl AgeableMobGroupData {
    /// MC `new AgeableMobGroupData(boolean)` → `(flag, 0.05F)`.
    pub fn new(should_spawn_baby: bool) -> Self {
        AgeableMobGroupData::new_with_chance(should_spawn_baby, 0.05)
    }

    /// MC `new AgeableMobGroupData(boolean, float)`.
    pub fn new_with_chance(should_spawn_baby: bool, baby_spawn_chance: f32) -> Self {
        AgeableMobGroupData {
            group_size: 0,
            should_spawn_baby,
            baby_spawn_chance,
        }
    }

    /// MC `getGroupSize()`.
    pub fn group_size(&self) -> i32 {
        self.group_size
    }

    /// MC `increaseGroupSizeByOne()` — called by `finalizeSpawn` after the
    /// baby roll so the first member of a group is never a baby.
    pub fn increase_group_size_by_one(&mut self) {
        self.group_size += 1;
    }

    /// MC `isShouldSpawnBaby()`.
    pub fn is_should_spawn_baby(&self) -> bool {
        self.should_spawn_baby
    }

    /// MC `getBabySpawnChance()`.
    pub fn baby_spawn_chance(&self) -> f32 {
        self.baby_spawn_chance
    }
}

/// MC `Zombie.ZombieGroupData` (1.21.11, no longer extends
/// `AgeableMobGroupData`): `isBaby` is rolled once when the data is created
/// (`getSpawnAsBabyOdds(random)` = `nextFloat() < 0.05F`) and shared by the
/// whole group; fresh data has `canSpawnJockey = true`.
#[derive(Clone, Copy, Debug)]
pub struct ZombieGroupData {
    pub is_baby: bool,
    pub can_spawn_jockey: bool,
}

impl ZombieGroupData {
    pub fn new(is_baby: bool, can_spawn_jockey: bool) -> Self {
        ZombieGroupData {
            is_baby,
            can_spawn_jockey,
        }
    }
}

/// MC `Spider.SpiderEffectsGroupData` — the effect is rolled once when the
/// data is created (HARD difficulty, `nextFloat() < 0.1 × specialMultiplier`)
/// and applied to every spider of the group.
#[derive(Clone, Copy, Debug)]
pub struct SpiderEffectsGroupData {
    pub effect: Option<EffectType>,
}

impl SpiderEffectsGroupData {
    pub fn new() -> Self {
        SpiderEffectsGroupData { effect: None }
    }

    /// MC `setRandomEffect(RandomSource)` (Spider.java:232-245): `i =
    /// nextInt(5)` — SPEED (i≤1), STRENGTH (i≤2), REGENERATION (i≤3),
    /// INVISIBILITY (i≤4).
    pub fn set_random_effect(&mut self, random: &mut impl JavaRandom) {
        let i = random.next_int(5);
        self.effect = Some(if i <= 1 {
            EffectType::Speed
        } else if i <= 2 {
            EffectType::Strength
        } else if i <= 3 {
            EffectType::Regeneration
        } else {
            EffectType::Invisibility
        });
    }
}

/// MC `AbstractSchoolingFish.SchoolSpawnGroupData` (AbstractSchoolingFish.
/// java:119-126) — `leader` is the first member of the school (the data is
/// created with `this` as leader); later members `startFollowing(leader)`.
/// Never constructed in metavox: schooling fish have no mob props/AI yet, so
/// no `finalizeSpawn` reaches this variant.
#[derive(Clone, Copy, Debug)]
pub struct SchoolSpawnGroupData {
    pub leader: Entity,
}

impl SchoolSpawnGroupData {
    pub fn new(leader: Entity) -> Self {
        SchoolSpawnGroupData { leader }
    }
}
