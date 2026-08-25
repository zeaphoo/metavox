//! MC 1.21.11 `NaturalSpawner.SpawnState` — the per-tick spawn bookkeeping
//! that gates natural spawning:
//!
//! - per-category global counts (`mobCategoryCounts`) with the
//!   `canSpawnForCategoryGlobal` 289-chunk cap;
//! - the `PotentialCalculator` spawn-cost energy budget (`spawnPotential`);
//! - the per-player chunk-local caps (`LocalMobCapCalculator`), which for the
//!   single-player integrated server collapses to one player's counts.

use metavox_entity::{EntityType, MobCategory};

/// `NaturalSpawner.MAGIC_NUMBER` = (int) Math.pow(17.0, 2.0) = 17².
pub const MAGIC_NUMBER: i32 = 17 * 17;

/// `ChunkMap.playerIsCloseEnoughForSpawning` compares squared distance to
/// 16384.0 (128 blocks), using the chunk-center block coordinate.
pub const PLAYER_SPAWN_DISTANCE_SQ: f64 = 128.0 * 128.0;

fn cat_index(c: MobCategory) -> Option<usize> {
    match c {
        MobCategory::Monster => Some(0),
        MobCategory::Creature => Some(1),
        MobCategory::Ambient => Some(2),
        MobCategory::Axolotls => Some(3),
        MobCategory::UndergroundWaterCreature => Some(4),
        MobCategory::WaterCreature => Some(5),
        MobCategory::WaterAmbient => Some(6),
        MobCategory::Misc => None,
    }
}

/// MC `PotentialCalculator` — a list of point charges whose 1/r falloff is
/// summed against a candidate charge.
#[derive(Default)]
pub struct PotentialCalculator {
    charges: Vec<([i32; 3], f64)>,
}

impl PotentialCalculator {
    pub fn new() -> Self {
        Self::default()
    }

    /// MC `addCharge(pos, charge)` — 0 charges are ignored.
    pub fn add_charge(&mut self, pos: [i32; 3], charge: f64) {
        if charge != 0.0 {
            self.charges.push((pos, charge));
        }
    }

    /// MC `getPotentialEnergyChange(pos, charge)`:
    /// `sum(charge_i / sqrt(distSqr(pos_i, pos))) * charge`, with a charge at
    /// the same position contributing `+Infinity`.
    pub fn get_potential_energy_change(&self, pos: [i32; 3], charge: f64) -> f64 {
        if charge == 0.0 {
            return 0.0;
        }
        let mut sum = 0.0;
        for (p, c) in &self.charges {
            let dx = (p[0] - pos[0]) as f64;
            let dy = (p[1] - pos[1]) as f64;
            let dz = (p[2] - pos[2]) as f64;
            let d2 = dx * dx + dy * dy + dz * dz;
            if d2 == 0.0 {
                return f64::INFINITY;
            }
            sum += c / d2.sqrt();
        }
        sum * charge
    }
}

/// Single-player `LocalMobCapCalculator` (`ChunkMap.getPlayersCloseForSpawning`
/// + `MobCounts`). `addMob` only counts a mob when its chunk's center is
/// within 128 blocks of the player; `canSpawn` returns false when the player
/// is not near the chunk at all (no players → no spawning in MC).
pub struct LocalMobCap {
    player_pos: [f64; 3],
    counts: [i32; 7],
}

impl LocalMobCap {
    pub fn new(player_pos: [f64; 3]) -> Self {
        Self {
            player_pos,
            counts: [0; 7],
        }
    }

    /// MC `ChunkMap.playerIsCloseEnoughForSpawning`: chunk-center block
    /// coordinate (SectionPos.sectionToBlockCoord(cx, 8)) vs. the player
    /// position, `euclideanDistanceSquared < 16384`.
    fn player_near(&self, chunk_pos: (i32, i32)) -> bool {
        let cx = chunk_pos.0 * 16 + 8;
        let cz = chunk_pos.1 * 16 + 8;
        let dx = cx as f64 - self.player_pos[0];
        let dz = cz as f64 - self.player_pos[2];
        dx * dx + dz * dz < PLAYER_SPAWN_DISTANCE_SQ
    }

    /// MC `LocalMobCapCalculator.addMob(chunkPos, category)` — increments the
    /// player's count for every mob whose chunk is near the player.
    pub fn add_mob(&mut self, chunk_pos: (i32, i32), category: MobCategory) {
        if !self.player_near(chunk_pos) {
            return;
        }
        if let Some(i) = cat_index(category) {
            self.counts[i] += 1;
        }
    }

    /// MC `LocalMobCapCalculator.canSpawn(category, chunkPos)`.
    pub fn can_spawn(&self, category: MobCategory, chunk_pos: (i32, i32)) -> bool {
        if !self.player_near(chunk_pos) {
            return false;
        }
        let Some(i) = cat_index(category) else {
            return false;
        };
        self.counts[i] < category.max_instances_per_chunk()
    }
}

/// MC `NaturalSpawner.SpawnState`. The rough biome is read per call via
/// `biome_at` (mirroring `getRoughBiome` on the chunk's noise biome).
pub struct SpawnState {
    pub spawnable_chunk_count: i32,
    pub counts: [i32; 7],
    pub potential: PotentialCalculator,
    pub local_cap: LocalMobCap,
    last_checked_pos: Option<[i32; 3]>,
    last_checked_type: Option<EntityType>,
    last_charge: f64,
}

impl SpawnState {
    /// MC `NaturalSpawner.createState`: counts every non-MISC entity (skipping
    /// persistence-required mobs, pre-filtered by the caller), seeds the
    /// PotentialCalculator with their biome spawn-cost charges, and seeds the
    /// per-player chunk-local caps.
    #[allow(clippy::too_many_arguments)]
    pub fn create_state(
        spawnable_chunk_count: i32,
        player_pos: [f64; 3],
        entities: &[(metavox_entity::Entity, metavox_entity::EntityType, [f64; 3])],
        is_mob: impl Fn(metavox_entity::Entity) -> bool,
        biome_at: impl Fn(i32, i32, i32) -> String,
    ) -> Self {
        let mut potential = PotentialCalculator::new();
        let mut local_cap = LocalMobCap::new(player_pos);
        let mut counts = [0i32; 7];
        for (e, ty, pos) in entities {
            if ty.category() == MobCategory::Misc {
                continue;
            }
            let bp = [pos[0] as i32, pos[1] as i32, pos[2] as i32];
            if is_mob(*e) {
                local_cap.add_mob((bp[0] >> 4, bp[2] >> 4), ty.category());
            }
            let biome = biome_at(bp[0], bp[1], bp[2]);
            if let Some(cost) = metavox_entity::spawn_cost(&biome, *ty) {
                potential.add_charge(bp, cost.charge);
            }
            if let Some(i) = cat_index(ty.category()) {
                counts[i] += 1;
            }
        }
        Self {
            spawnable_chunk_count,
            counts,
            potential,
            local_cap,
            last_checked_pos: None,
            last_checked_type: None,
            last_charge: 0.0,
        }
    }

    /// MC `canSpawnForCategoryGlobal`:
    /// `count < maxInstancesPerChunk * spawnableChunkCount / 289`.
    pub fn can_spawn_for_category_global(&self, category: MobCategory) -> bool {
        let Some(i) = cat_index(category) else {
            return false;
        };
        let cap = category.max_instances_per_chunk() * self.spawnable_chunk_count / MAGIC_NUMBER;
        self.counts[i] < cap
    }

    /// MC `canSpawnForCategoryLocal(category, chunkPos)`.
    pub fn can_spawn_for_category_local(
        &self,
        category: MobCategory,
        chunk_pos: (i32, i32),
    ) -> bool {
        self.local_cap.can_spawn(category, chunk_pos)
    }

    /// MC `SpawnState.canSpawn(entityType, blockpos, chunk)` — the spawn-cost
    /// energy-budget predicate passed into `spawnCategoryForPosition`.
    pub fn can_spawn(&mut self, entity: EntityType, pos: [i32; 3], biome: &str) -> bool {
        self.last_checked_pos = Some(pos);
        self.last_checked_type = Some(entity);
        let Some(cost) = metavox_entity::spawn_cost(biome, entity) else {
            self.last_charge = 0.0;
            return true;
        };
        self.last_charge = cost.charge;
        let change = self.potential.get_potential_energy_change(pos, cost.charge);
        change <= cost.energy_budget
    }

    /// MC `SpawnState.afterSpawn(mob, chunk)` — charges the position (using
    /// the cached last charge when this mob is exactly the one just checked),
    /// bumps the global count, and seeds the chunk-local caps.
    pub fn after_spawn(
        &mut self,
        entity: EntityType,
        pos: [i32; 3],
        chunk_pos: (i32, i32),
        biome: &str,
    ) {
        let charge = if self.last_checked_pos == Some(pos) && self.last_checked_type == Some(entity) {
            self.last_charge
        } else {
            metavox_entity::spawn_cost(biome, entity)
                .map(|c| c.charge)
                .unwrap_or(0.0)
        };
        self.potential.add_charge(pos, charge);
        let category = entity.category();
        if let Some(i) = cat_index(category) {
            self.counts[i] += 1;
        }
        self.local_cap.add_mob(chunk_pos, category);
    }
}

impl Default for SpawnState {
    fn default() -> Self {
        Self {
            spawnable_chunk_count: 0,
            counts: [0; 7],
            potential: PotentialCalculator::new(),
            local_cap: LocalMobCap::new([0.0; 3]),
            last_checked_pos: None,
            last_checked_type: None,
            last_charge: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_entity::MobCategory;

    #[test]
    fn potential_calculator_sums_inverse_sqrt_charges() {
        let mut pc = PotentialCalculator::new();
        pc.add_charge([0, 0, 0], 4.0);
        pc.add_charge([10, 0, 0], 4.0);
        // distSqr to [10,0,0] = 100 → 4/10 = 0.4; to [0,0,0] = 0 → +Inf.
        let e = pc.get_potential_energy_change([10, 0, 0], 1.0);
        assert_eq!(e, f64::INFINITY);
        // A point away from both charges: [5,0,0] → 4/5 + 4/5 = 1.6, × charge 2 = 3.2.
        let e2 = pc.get_potential_energy_change([5, 0, 0], 2.0);
        assert!((e2 - 3.2).abs() < 1e-9);
        // Zero charge is ignored entirely.
        assert_eq!(pc.get_potential_energy_change([5, 0, 0], 0.0), 0.0);
    }

    #[test]
    fn potential_calculator_ignores_zero_charges() {
        let mut pc = PotentialCalculator::new();
        pc.add_charge([0, 0, 0], 0.0);
        assert_eq!(pc.get_potential_energy_change([1, 0, 0], 1.0), 0.0);
    }

    #[test]
    fn local_mob_cap_gates_on_player_distance_and_category_cap() {
        // Player at world origin; chunk (0,0) center (8, 8) is within 128.
        let mut cap = LocalMobCap::new([0.0, 0.0, 0.0]);
        assert!(cap.can_spawn(MobCategory::Monster, (0, 0)));
        // Chunk (8, 8) center (136, 136) is > 128 away → no spawning.
        assert!(!cap.can_spawn(MobCategory::Monster, (8, 8)));
        // addMob for the far chunk does not count.
        cap.add_mob((8, 8), MobCategory::Monster);
        assert!(cap.can_spawn(MobCategory::Monster, (0, 0)));
        // Fill the monster cap (70) with near mobs → canSpawn flips false.
        for _ in 0..70 {
            cap.add_mob((0, 0), MobCategory::Monster);
        }
        assert!(!cap.can_spawn(MobCategory::Monster, (0, 0)));
        // Creature cap (10) is independent.
        assert!(cap.can_spawn(MobCategory::Creature, (0, 0)));
    }

    #[test]
    fn global_cap_uses_289_magic_number() {
        let mut state = SpawnState::default();
        state.spawnable_chunk_count = 289;
        // Monster cap = 70 * 289 / 289 = 70.
        state.counts[0] = 69;
        assert!(state.can_spawn_for_category_global(MobCategory::Monster));
        state.counts[0] = 70;
        assert!(!state.can_spawn_for_category_global(MobCategory::Monster));
    }
}
