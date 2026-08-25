//! Mob spawning system — mirrors MC's `NaturalSpawner` + `MobSpawnSettings`.
//!
//! Loads biome spawn data from vanilla JSON and implements the mob cap
//! and spawn attempt algorithms.

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;

/// Mob categories with their max instances per chunk (MC's `MobCategory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MobCategory {
    Monster,
    Creature,
    Ambient,
    Axolotls,
    UndergroundWaterCreature,
    WaterCreature,
    WaterAmbient,
    Misc,
}

impl MobCategory {
    /// Max instances per chunk (MC's `getMaxInstancesPerChunk()`).
    pub fn max_instances_per_chunk(self) -> i32 {
        match self {
            MobCategory::Monster => 70,
            MobCategory::Creature => 10,
            MobCategory::Ambient => 15,
            MobCategory::Axolotls => 5,
            MobCategory::UndergroundWaterCreature => 5,
            MobCategory::WaterCreature => 5,
            MobCategory::WaterAmbient => 20,
            MobCategory::Misc => -1,
        }
    }

    /// Whether this category is friendly (MC's `isFriendly()`).
    pub fn is_friendly(self) -> bool {
        match self {
            MobCategory::Monster => false,
            MobCategory::Misc => true,
            _ => true,
        }
    }

    /// Whether this category is persistent (MC's `isPersistent()`).
    pub fn is_persistent(self) -> bool {
        match self {
            MobCategory::Creature | MobCategory::Misc => true,
            _ => false,
        }
    }

    /// Despawn distance in blocks (MC's `getDespawnDistance()`).
    pub fn despawn_distance(self) -> i32 {
        match self {
            MobCategory::WaterAmbient => 64,
            _ => 128,
        }
    }

    /// Parse from JSON key string.
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "monster" => Some(MobCategory::Monster),
            "creature" => Some(MobCategory::Creature),
            "ambient" => Some(MobCategory::Ambient),
            "axolotls" => Some(MobCategory::Axolotls),
            "underground_water_creature" => Some(MobCategory::UndergroundWaterCreature),
            "water_creature" => Some(MobCategory::WaterCreature),
            "water_ambient" => Some(MobCategory::WaterAmbient),
            "misc" => Some(MobCategory::Misc),
            _ => None,
        }
    }

    /// All spawning categories (excludes MISC, mirrors MC's `SPAWNING_CATEGORIES`).
    pub fn spawning_categories() -> &'static [MobCategory] {
        &[
            MobCategory::Monster,
            MobCategory::Creature,
            MobCategory::Ambient,
            MobCategory::Axolotls,
            MobCategory::UndergroundWaterCreature,
            MobCategory::WaterCreature,
            MobCategory::WaterAmbient,
        ]
    }
}

/// A single spawn entry (MC's `MobSpawnSettings.SpawnerData`).
#[derive(Debug, Clone)]
pub struct SpawnerData {
    /// Entity type ID (e.g. "minecraft:cow").
    pub entity_type: String,
    /// Spawn weight (higher = more common).
    pub weight: i32,
    /// Minimum group size.
    pub min_count: i32,
    /// Maximum group size.
    pub max_count: i32,
}

/// Mob spawn settings for a biome (MC's `MobSpawnSettings`).
#[derive(Debug, Clone, Default)]
pub struct MobSpawnSettings {
    /// Probability of creature spawning during chunk generation (MC's `creature_spawn_probability`).
    pub creature_probability: f32,
    /// Spawners per category.
    pub spawners: HashMap<MobCategory, Vec<SpawnerData>>,
}

impl MobSpawnSettings {
    /// Get spawners for a category.
    pub fn get_mobs(&self, category: MobCategory) -> &[SpawnerData] {
        self.spawners.get(&category).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// Pick a random spawner from a category using weighted selection.
    /// Returns None if the category has no spawners.
    pub fn get_random_spawner(&self, category: MobCategory, rng: &mut impl rand::Rng) -> Option<&SpawnerData> {
        let spawners = self.get_mobs(category);
        if spawners.is_empty() {
            return None;
        }

        let total_weight: i32 = spawners.iter().map(|s| s.weight).sum();
        if total_weight <= 0 {
            return None;
        }

        let mut roll = rng.gen_range(0..total_weight);
        for spawner in spawners {
            roll -= spawner.weight;
            if roll < 0 {
                return Some(spawner);
            }
        }

        spawners.last()
    }
}

/// JSON deserialization structures.
#[derive(Deserialize)]
struct BiomeSpawnersJson {
    #[serde(default)]
    spawners: HashMap<String, Vec<SpawnerDataJson>>,
    #[serde(default = "default_creature_probability")]
    creature_spawn_probability: f32,
}

fn default_creature_probability() -> f32 {
    0.1
}

#[derive(Deserialize)]
struct SpawnerDataJson {
    #[serde(rename = "type")]
    entity_type: String,
    weight: i32,
    #[serde(rename = "minCount")]
    min_count: i32,
    #[serde(rename = "maxCount")]
    max_count: i32,
}

/// Loaded mob spawn data for all biomes.
pub struct MobSpawnData {
    /// Per-biome spawn settings, keyed by biome ID (e.g. "minecraft:plains").
    pub biomes: HashMap<String, MobSpawnSettings>,
}

impl MobSpawnData {
    /// Load mob spawn data from vanilla biome JSONs.
    pub fn load(data_path: &Path) -> Self {
        let biome_dir = data_path.join("minecraft").join("worldgen").join("biome");
        let mut biomes = HashMap::new();

        if let Ok(entries) = std::fs::read_dir(&biome_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().map(|e| e == "json").unwrap_or(false) {
                    if let Some(settings) = load_biome_spawners(&path) {
                        let biome_id = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(|s| format!("minecraft:{}", s))
                            .unwrap_or_default();
                        biomes.insert(biome_id, settings);
                    }
                }
            }
        }

        MobSpawnData { biomes }
    }

    /// Get spawn settings for a biome.
    pub fn get(&self, biome_id: &str) -> Option<&MobSpawnSettings> {
        self.biomes.get(biome_id)
    }
}

fn load_biome_spawners(path: &Path) -> Option<MobSpawnSettings> {
    let content = std::fs::read_to_string(path).ok()?;
    let json: BiomeSpawnersJson = serde_json::from_str(&content).ok()?;

    let mut spawners: HashMap<MobCategory, Vec<SpawnerData>> = HashMap::new();

    for (category_str, entries) in json.spawners {
        if let Some(category) = MobCategory::from_str(&category_str) {
            let data: Vec<SpawnerData> = entries
                .into_iter()
                .map(|e| SpawnerData {
                    entity_type: e.entity_type,
                    weight: e.weight,
                    min_count: e.min_count,
                    max_count: e.max_count,
                })
                .collect();
            if !data.is_empty() {
                spawners.insert(category, data);
            }
        }
    }

    Some(MobSpawnSettings {
        creature_probability: json.creature_spawn_probability,
        spawners,
    })
}

/// Mob cap calculator (MC's `NaturalSpawner.SpawnState`).
pub struct MobCapCalculator {
    /// Number of spawnable chunks (within spawn distance).
    spawnable_chunk_count: i32,
    /// Current mob counts per category.
    counts: HashMap<MobCategory, i32>,
}

impl MobCapCalculator {
    /// MC's MAGIC_NUMBER = 17^2 = 289.
    const MAGIC_NUMBER: i32 = 289;

    pub fn new(spawnable_chunk_count: i32) -> Self {
        MobCapCalculator {
            spawnable_chunk_count,
            counts: HashMap::new(),
        }
    }

    /// Check if spawning is allowed for a category (global cap).
    /// Mirrors MC's `canSpawnForCategoryGlobal()`.
    pub fn can_spawn_global(&self, category: MobCategory) -> bool {
        let max = category.max_instances_per_chunk() * self.spawnable_chunk_count / Self::MAGIC_NUMBER;
        let current = self.counts.get(&category).copied().unwrap_or(0);
        current < max
    }

    /// Add a mob to the count.
    pub fn add_mob(&mut self, category: MobCategory) {
        *self.counts.entry(category).or_insert(0) += 1;
    }

    /// Get current count for a category.
    pub fn count(&self, category: MobCategory) -> i32 {
        self.counts.get(&category).copied().unwrap_or(0)
    }
}

/// Calculate the number of spawnable chunks within spawn distance.
/// Mirrors MC's chunk counting for mob caps.
pub fn count_spawnable_chunks(_center_cx: i32, _center_cz: i32, radius: i32) -> i32 {
    // MC uses an inscribed square within the radius.
    // SPAWN_DISTANCE_CHUNK = 8, INSCRIBED_SQUARE_SPAWN_DISTANCE_CHUNK = floor(8 / sqrt(2)) = 5
    let inscribed = (radius as f64 / std::f64::consts::SQRT_2).floor() as i32;
    let mut count = 0;
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            // Check if within the inscribed square.
            if dx.abs() <= inscribed && dz.abs() <= inscribed {
                count += 1;
            }
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    #[test]
    fn test_mob_category_values() {
        assert_eq!(MobCategory::Monster.max_instances_per_chunk(), 70);
        assert_eq!(MobCategory::Creature.max_instances_per_chunk(), 10);
        assert_eq!(MobCategory::Ambient.max_instances_per_chunk(), 15);
        assert_eq!(MobCategory::WaterAmbient.despawn_distance(), 64);
        assert_eq!(MobCategory::Monster.despawn_distance(), 128);
        assert!(!MobCategory::Monster.is_friendly());
        assert!(MobCategory::Creature.is_friendly());
        assert!(MobCategory::Creature.is_persistent());
        assert!(!MobCategory::Monster.is_persistent());
    }

    #[test]
    fn test_mob_cap_calculator() {
        // With 289 spawnable chunks, monster cap = 70 * 289 / 289 = 70
        let mut calc = MobCapCalculator::new(289);
        assert!(calc.can_spawn_global(MobCategory::Monster));

        for _ in 0..70 {
            calc.add_mob(MobCategory::Monster);
        }
        assert!(!calc.can_spawn_global(MobCategory::Monster));

        // Creature cap = 10 * 289 / 289 = 10
        let mut calc2 = MobCapCalculator::new(289);
        for _ in 0..10 {
            calc2.add_mob(MobCategory::Creature);
        }
        assert!(!calc2.can_spawn_global(MobCategory::Creature));
    }

    #[test]
    fn test_count_spawnable_chunks() {
        // Radius 8: inscribed square is 5, so (2*5+1)^2 = 121 chunks
        let count = count_spawnable_chunks(0, 0, 8);
        assert_eq!(count, 121);
    }

    #[test]
    fn test_load_plains_spawners() {
        let data_path = Path::new("../../../.links/minecraft_client_1.21.11/data");
        let data = MobSpawnData::load(data_path);

        let plains = data.get("minecraft:plains").expect("plains biome should exist");

        // Plains should have creature spawners.
        let creatures = plains.get_mobs(MobCategory::Creature);
        assert!(!creatures.is_empty(), "plains should have creature spawners");

        // Check for cow.
        let cow = creatures.iter().find(|s| s.entity_type == "minecraft:cow");
        assert!(cow.is_some(), "plains should have cow spawner");
        let cow = cow.unwrap();
        assert_eq!(cow.weight, 8);
        assert_eq!(cow.min_count, 4);
        assert_eq!(cow.max_count, 4);

        // Check for monster spawners.
        let monsters = plains.get_mobs(MobCategory::Monster);
        assert!(!monsters.is_empty(), "plains should have monster spawners");

        // Zombie should have weight 90.
        let zombie = monsters.iter().find(|s| s.entity_type == "minecraft:zombie");
        assert!(zombie.is_some(), "plains should have zombie spawner");
        assert_eq!(zombie.unwrap().weight, 90);
    }

    #[test]
    fn test_weighted_selection() {
        let settings = MobSpawnSettings {
            creature_probability: 0.1,
            spawners: {
                let mut m = HashMap::new();
                m.insert(
                    MobCategory::Creature,
                    vec![
                        SpawnerData {
                            entity_type: "minecraft:cow".to_string(),
                            weight: 8,
                            min_count: 4,
                            max_count: 4,
                        },
                        SpawnerData {
                            entity_type: "minecraft:pig".to_string(),
                            weight: 10,
                            min_count: 4,
                            max_count: 4,
                        },
                    ],
                );
                m
            },
        };

        // With a deterministic RNG, verify weighted selection works.
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let mut cow_count = 0;
        let mut pig_count = 0;

        for _ in 0..1000 {
            if let Some(spawner) = settings.get_random_spawner(MobCategory::Creature, &mut rng) {
                match spawner.entity_type.as_str() {
                    "minecraft:cow" => cow_count += 1,
                    "minecraft:pig" => pig_count += 1,
                    _ => {}
                }
            }
        }

        // Pig has weight 10, cow has weight 8, so pig should be more common.
        assert!(pig_count > cow_count, "pig (weight 10) should spawn more than cow (weight 8)");
        // Total should be 1000.
        assert_eq!(cow_count + pig_count, 1000);
    }
}
