//! Surface system — 1:1 port of Minecraft 1.21.11's `SurfaceSystem` +
//! `SurfaceRules` + `BiomeManager` biome zoom.
//!
//! The terrain fill pass lays down stone / fluid / air from the density
//! function. The surface system then scans each 16×16 column top-down, tracks
//! "stone depth", and rewrites the top layer of stone into biome-appropriate
//! blocks (grass, dirt, sand, terracotta, snow, bedrock, deepslate, …) by
//! evaluating the `surface_rule` tree from `noise_settings/overworld.json`.
//!
//! Bit-exactness notes:
//! - Surface noises are seeded via `random.fromHashOf("minecraft:<id>")`.
//! - `vertical_gradient` uses `random.fromHashOf(name).forkPositional().at(x,y,z)`.
//! - `getSurfaceDepth` uses `random.at(x,0,z).nextDouble()`.
//! - Biome lookup uses `BiomeManager.getBiome` (zoom/fiddle, SHA-256 seed).
//! - Condition results are pure functions of position, so the Java lazy-cache
//!   is unnecessary here — recomputing yields identical results.

use crate::blocks;
use crate::noise::{NoiseParameters, NormalNoise};
use crate::random::{PositionalRandomFactory, RandomSource};
use crate::simplex::{cold_enough_to_snow, BiomeClimate, TemperatureModifier};
use metavox_core::block::BlockId;
use serde_json::Value;
use std::collections::HashMap;

// ── Block name → id ─────────────────────────────────────────────────

/// Map a registry block name (e.g. `minecraft:grass_block`) to a `BlockId`.
pub fn block_by_name(name: &str) -> BlockId {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    match n {
        "air" => blocks::AIR,
        "stone" => blocks::STONE,
        "dirt" => blocks::DIRT,
        "grass_block" => blocks::GRASS_BLOCK,
        "water" => blocks::WATER,
        "bedrock" => blocks::BEDROCK,
        "sand" => blocks::SAND,
        "gravel" => blocks::GRAVEL,
        "calcite" => blocks::CALCITE,
        "coarse_dirt" => blocks::COARSE_DIRT,
        "deepslate" => blocks::DEEPSLATE,
        "ice" => blocks::ICE,
        "mud" => blocks::MUD,
        "mycelium" => blocks::MYCELIUM,
        "orange_terracotta" => blocks::ORANGE_TERRACOTTA,
        "packed_ice" => blocks::PACKED_ICE,
        "podzol" => blocks::PODZOL,
        "powder_snow" => blocks::POWDER_SNOW,
        "red_sand" => blocks::RED_SAND,
        "red_sandstone" => blocks::RED_SANDSTONE,
        "sandstone" => blocks::SANDSTONE,
        "snow_block" => blocks::SNOW_BLOCK,
        "terracotta" => blocks::TERRACOTTA,
        "white_terracotta" => blocks::WHITE_TERRACOTTA,
        "yellow_terracotta" => blocks::YELLOW_TERRACOTTA,
        "brown_terracotta" => blocks::BROWN_TERRACOTTA,
        "red_terracotta" => blocks::RED_TERRACOTTA,
        "light_gray_terracotta" => blocks::LIGHT_GRAY_TERRACOTTA,
        "lava" => blocks::LAVA,
        // Nether blocks
        "netherrack" => blocks::NETHERRACK,
        "soul_sand" => blocks::SOUL_SAND,
        "soul_soil" => blocks::SOUL_SOIL,
        "basalt" => blocks::BASALT,
        "blackstone" => blocks::BLACKSTONE,
        "crimson_nylium" => blocks::CRIMSON_NYLIUM,
        "warped_nylium" => blocks::WARPED_NYLIUM,
        "nether_wart_block" => blocks::NETHER_WART_BLOCK,
        "warped_wart_block" => blocks::WARPED_WART_BLOCK,
        "end_stone" => blocks::END_STONE,
        other => panic!("unknown surface block: {other}"),
    }
}

// ── Biome climate table ─────────────────────────────────────────────

/// Base temperature + modifier for every overworld-relevant biome, from
/// `data/minecraft/worldgen/biome/*.json`.
pub fn biome_climate(name: &str) -> BiomeClimate {
    let (t, m) = match name {
        "badlands" => (2.0f32, TemperatureModifier::None),
        "bamboo_jungle" => (0.95, TemperatureModifier::None),
        "basalt_deltas" => (2.0, TemperatureModifier::None),
        "beach" => (0.8, TemperatureModifier::None),
        "birch_forest" => (0.6, TemperatureModifier::None),
        "cherry_grove" => (0.5, TemperatureModifier::None),
        "cold_ocean" => (0.5, TemperatureModifier::None),
        "crimson_forest" => (2.0, TemperatureModifier::None),
        "dark_forest" => (0.7, TemperatureModifier::None),
        "deep_cold_ocean" => (0.5, TemperatureModifier::None),
        "deep_dark" => (0.8, TemperatureModifier::None),
        "deep_frozen_ocean" => (0.5, TemperatureModifier::Frozen),
        "deep_lukewarm_ocean" => (0.5, TemperatureModifier::None),
        "deep_ocean" => (0.5, TemperatureModifier::None),
        "desert" => (2.0, TemperatureModifier::None),
        "dripstone_caves" => (0.8, TemperatureModifier::None),
        "end_barrens" => (0.5, TemperatureModifier::None),
        "end_highlands" => (0.5, TemperatureModifier::None),
        "end_midlands" => (0.5, TemperatureModifier::None),
        "eroded_badlands" => (2.0, TemperatureModifier::None),
        "flower_forest" => (0.7, TemperatureModifier::None),
        "forest" => (0.7, TemperatureModifier::None),
        "frozen_ocean" => (0.0, TemperatureModifier::Frozen),
        "frozen_peaks" => (-0.7, TemperatureModifier::None),
        "frozen_river" => (0.0, TemperatureModifier::None),
        "grove" => (-0.2, TemperatureModifier::None),
        "ice_spikes" => (0.0, TemperatureModifier::None),
        "jagged_peaks" => (-0.7, TemperatureModifier::None),
        "jungle" => (0.95, TemperatureModifier::None),
        "lukewarm_ocean" => (0.5, TemperatureModifier::None),
        "lush_caves" => (0.5, TemperatureModifier::None),
        "mangrove_swamp" => (0.8, TemperatureModifier::None),
        "meadow" => (0.5, TemperatureModifier::None),
        "mushroom_fields" => (0.9, TemperatureModifier::None),
        "nether_wastes" => (2.0, TemperatureModifier::None),
        "ocean" => (0.5, TemperatureModifier::None),
        "old_growth_birch_forest" => (0.6, TemperatureModifier::None),
        "old_growth_pine_taiga" => (0.3, TemperatureModifier::None),
        "old_growth_spruce_taiga" => (0.25, TemperatureModifier::None),
        "pale_garden" => (0.7, TemperatureModifier::None),
        "plains" => (0.8, TemperatureModifier::None),
        "river" => (0.5, TemperatureModifier::None),
        "savanna" => (2.0, TemperatureModifier::None),
        "savanna_plateau" => (2.0, TemperatureModifier::None),
        "small_end_islands" => (0.5, TemperatureModifier::None),
        "snowy_beach" => (0.05, TemperatureModifier::None),
        "snowy_plains" => (0.0, TemperatureModifier::None),
        "snowy_slopes" => (-0.3, TemperatureModifier::None),
        "snowy_taiga" => (-0.5, TemperatureModifier::None),
        "soul_sand_valley" => (2.0, TemperatureModifier::None),
        "sparse_jungle" => (0.95, TemperatureModifier::None),
        "stony_peaks" => (1.0, TemperatureModifier::None),
        "stony_shore" => (0.2, TemperatureModifier::None),
        "sunflower_plains" => (0.8, TemperatureModifier::None),
        "swamp" => (0.8, TemperatureModifier::None),
        "taiga" => (0.25, TemperatureModifier::None),
        "the_end" => (0.5, TemperatureModifier::None),
        "the_void" => (0.5, TemperatureModifier::None),
        "warm_ocean" => (0.5, TemperatureModifier::None),
        "warped_forest" => (2.0, TemperatureModifier::None),
        "windswept_forest" => (0.2, TemperatureModifier::None),
        "windswept_gravelly_hills" => (0.2, TemperatureModifier::None),
        "windswept_hills" => (0.2, TemperatureModifier::None),
        "windswept_savanna" => (2.0, TemperatureModifier::None),
        "wooded_badlands" => (2.0, TemperatureModifier::None),
        _ => (0.5, TemperatureModifier::None),
    };
    BiomeClimate { base_temperature: t, modifier: m }
}

// ── BiomeManager zoom / fiddle ──────────────────────────────────────

/// `LinearCongruentialGenerator.next(long, long)`.
#[inline]
fn lcg_next(mut i: i64, j: i64) -> i64 {
    i = i.wrapping_mul(i.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407));
    i.wrapping_add(j)
}

/// `BiomeManager.getFiddle`.
#[inline]
fn get_fiddle(i: i64) -> f64 {
    let d0 = (i >> 24).rem_euclid(1024) as f64 / 1024.0;
    (d0 - 0.5) * 0.9
}

/// `BiomeManager.getFiddledDistance`.
fn fiddled_distance(seed: i64, j: i32, k: i32, l: i32, d0: f64, d1: f64, d2: f64) -> f64 {
    let mut i1 = lcg_next(seed, j as i64);
    i1 = lcg_next(i1, k as i64);
    i1 = lcg_next(i1, l as i64);
    i1 = lcg_next(i1, j as i64);
    i1 = lcg_next(i1, k as i64);
    i1 = lcg_next(i1, l as i64);
    let d3 = get_fiddle(i1);
    i1 = lcg_next(i1, seed);
    let d4 = get_fiddle(i1);
    i1 = lcg_next(i1, seed);
    let d5 = get_fiddle(i1);
    let a = d2 + d5;
    let b = d1 + d4;
    let c = d0 + d3;
    a * a + b * b + c * c
}

/// `BiomeManager.obfuscateSeed` — Guava `Hashing.sha256().hashLong(seed).asLong()`.
pub fn obfuscate_seed(seed: i64) -> i64 {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(seed.to_le_bytes());
    let hash = h.finalize();
    i64::from_le_bytes(hash[0..8].try_into().unwrap())
}

/// `BiomeManager.getBiome` corner selection — returns the noise-biome cell
/// (quart coords) that the given block position resolves to.
pub fn biome_cell(zoom_seed: i64, x: i32, y: i32, z: i32) -> (i32, i32, i32) {
    let i = x - 2;
    let j = y - 2;
    let k = z - 2;
    let l = i >> 2;
    let i1 = j >> 2;
    let j1 = k >> 2;
    let d0 = (i & 3) as f64 / 4.0;
    let d1 = (j & 3) as f64 / 4.0;
    let d2 = (k & 3) as f64 / 4.0;
    let mut k1 = 0i32;
    let mut d3 = f64::INFINITY;
    for n in 0..8i32 {
        let fx = (n & 4) == 0;
        let fy = (n & 2) == 0;
        let fz = (n & 1) == 0;
        let i2 = if fx { l } else { l + 1 };
        let j2 = if fy { i1 } else { i1 + 1 };
        let k2 = if fz { j1 } else { j1 + 1 };
        let d4 = if fx { d0 } else { d0 - 1.0 };
        let d5 = if fy { d1 } else { d1 - 1.0 };
        let d6 = if fz { d2 } else { d2 - 1.0 };
        let d7 = fiddled_distance(zoom_seed, i2, j2, k2, d4, d5, d6);
        if d3 > d7 {
            k1 = n;
            d3 = d7;
        }
    }
    let rl = if (k1 & 4) == 0 { l } else { l + 1 };
    let rl2 = if (k1 & 2) == 0 { i1 } else { i1 + 1 };
    let ri3 = if (k1 & 1) == 0 { j1 } else { j1 + 1 };
    (rl, rl2, ri3)
}

// ── Vertical anchor ─────────────────────────────────────────────────

/// `VerticalAnchor` — resolves to an absolute Y given the dimension bounds.
#[derive(Clone, Copy, Debug)]
pub enum VAnchor {
    Absolute(i32),
    AboveBottom(i32),
    BelowTop(i32),
}

impl VAnchor {
    fn parse(v: &Value) -> Self {
        if let Some(y) = v.get("absolute").and_then(|a| a.as_i64()) {
            VAnchor::Absolute(y as i32)
        } else if let Some(o) = v.get("above_bottom").and_then(|a| a.as_i64()) {
            VAnchor::AboveBottom(o as i32)
        } else if let Some(o) = v.get("below_top").and_then(|a| a.as_i64()) {
            VAnchor::BelowTop(o as i32)
        } else {
            panic!("unknown vertical anchor: {v}");
        }
    }

    /// `resolveY(WorldGenerationContext)`.
    fn resolve_y(&self, min_y: i32, height: i32) -> i32 {
        match self {
            VAnchor::Absolute(y) => *y,
            VAnchor::AboveBottom(off) => min_y + off,
            // genDepth - 1 + minGenY - offset
            VAnchor::BelowTop(off) => min_y + height - 1 - off,
        }
    }
}

/// `Mth.map(value, oldLow, oldHigh, newLow, newHigh)`.
#[inline]
fn map(value: f64, old_low: f64, old_high: f64, new_low: f64, new_high: f64) -> f64 {
    new_low + (value - old_low) * (new_high - new_low) / (old_high - old_low)
}

// ── Surface rules (parsed tree) ─────────────────────────────────────

/// A material condition (`SurfaceRules.ConditionSource`).
#[derive(Clone, Debug)]
pub enum Condition {
    StoneDepth {
        offset: i32,
        add_surface_depth: bool,
        secondary_depth_range: i32,
        ceiling: bool,
    },
    Not(Box<Condition>),
    YAbove {
        anchor: VAnchor,
        surface_depth_multiplier: i32,
        add_stone_depth: bool,
    },
    Water {
        offset: i32,
        surface_depth_multiplier: i32,
        add_stone_depth: bool,
    },
    Biome(Vec<String>),
    NoiseThreshold {
        noise: String,
        min: f64,
        max: f64,
    },
    VerticalGradient {
        random_name: String,
        true_below: VAnchor,
        false_above: VAnchor,
    },
    Steep,
    Hole,
    AbovePreliminarySurface,
    Temperature,
}

/// A material rule (`SurfaceRules.RuleSource`).
#[derive(Clone, Debug)]
pub enum Rule {
    Sequence(Vec<Rule>),
    Condition { if_true: Condition, then_run: Box<Rule> },
    Block(BlockId),
    Bandlands,
}

fn parse_condition(v: &Value) -> Condition {
    let ty = v["type"].as_str().expect("condition type");
    match ty {
        "minecraft:stone_depth" => Condition::StoneDepth {
            offset: v["offset"].as_i64().unwrap() as i32,
            add_surface_depth: v["add_surface_depth"].as_bool().unwrap(),
            secondary_depth_range: v["secondary_depth_range"].as_i64().unwrap() as i32,
            ceiling: v["surface_type"].as_str().unwrap() == "ceiling",
        },
        "minecraft:not" => Condition::Not(Box::new(parse_condition(&v["invert"]))),
        "minecraft:y_above" => Condition::YAbove {
            anchor: VAnchor::parse(&v["anchor"]),
            surface_depth_multiplier: v["surface_depth_multiplier"].as_i64().unwrap() as i32,
            add_stone_depth: v["add_stone_depth"].as_bool().unwrap(),
        },
        "minecraft:water" => Condition::Water {
            offset: v["offset"].as_i64().unwrap() as i32,
            surface_depth_multiplier: v["surface_depth_multiplier"].as_i64().unwrap() as i32,
            add_stone_depth: v["add_stone_depth"].as_bool().unwrap(),
        },
        "minecraft:biome" => Condition::Biome(
            v["biome_is"]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| b.as_str().unwrap().to_string())
                .collect(),
        ),
        "minecraft:noise_threshold" => Condition::NoiseThreshold {
            noise: v["noise"].as_str().unwrap().to_string(),
            min: v["min_threshold"].as_f64().unwrap(),
            max: v["max_threshold"].as_f64().unwrap(),
        },
        "minecraft:vertical_gradient" => Condition::VerticalGradient {
            random_name: v["random_name"].as_str().unwrap().to_string(),
            true_below: VAnchor::parse(&v["true_at_and_below"]),
            false_above: VAnchor::parse(&v["false_at_and_above"]),
        },
        "minecraft:steep" => Condition::Steep,
        "minecraft:hole" => Condition::Hole,
        "minecraft:above_preliminary_surface" => Condition::AbovePreliminarySurface,
        "minecraft:temperature" => Condition::Temperature,
        other => panic!("unknown surface condition: {other}"),
    }
}

fn parse_rule(v: &Value) -> Rule {
    let ty = v["type"].as_str().expect("rule type");
    match ty {
        "minecraft:sequence" => Rule::Sequence(
            v["sequence"].as_array().unwrap().iter().map(parse_rule).collect(),
        ),
        "minecraft:condition" => Rule::Condition {
            if_true: parse_condition(&v["if_true"]),
            then_run: Box::new(parse_rule(&v["then_run"])),
        },
        "minecraft:block" => Rule::Block(block_by_name(v["result_state"]["Name"].as_str().unwrap())),
        "minecraft:bandlands" => Rule::Bandlands,
        other => panic!("unknown surface rule: {other}"),
    }
}

/// Parse the `surface_rule` tree from a noise-settings JSON object.
pub fn parse_surface_rule(v: &Value) -> Rule {
    parse_rule(v)
}

// ── Surface system ──────────────────────────────────────────────────

/// `SurfaceSystem` — holds the surface noises, clay bands, and random factory.
pub struct SurfaceSystem {
    pub sea_level: i32,
    pub min_y: i32,
    pub height: i32,
    pub default_block: BlockId,
    clay_bands: Vec<BlockId>,
    clay_bands_offset: NormalNoise,
    surface: NormalNoise,
    surface_secondary: NormalNoise,
    /// noise_threshold noises keyed by registry id without namespace.
    threshold_noises: HashMap<String, NormalNoise>,
    #[allow(dead_code)]
    badlands_pillar: NormalNoise,
    #[allow(dead_code)]
    badlands_pillar_roof: NormalNoise,
    #[allow(dead_code)]
    badlands_surface: NormalNoise,
    #[allow(dead_code)]
    iceberg_pillar: NormalNoise,
    #[allow(dead_code)]
    iceberg_pillar_roof: NormalNoise,
    #[allow(dead_code)]
    iceberg_surface: NormalNoise,
    /// `RandomState.random` — the main positional factory.
    noise_random: Box<dyn PositionalRandomFactory>,
    /// Precomputed `vertical_gradient` factories keyed by random_name.
    gradient_factories: HashMap<String, Box<dyn PositionalRandomFactory>>,
}

fn load_noise_params(data_dir: &std::path::Path, id: &str) -> NoiseParameters {
    let path = data_dir.join("noise").join(format!("{id}.json"));
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing noise params {}: {e}", path.display()));
    let v: Value = serde_json::from_str(&text).expect("invalid noise params JSON");
    NoiseParameters {
        first_octave: v["firstOctave"].as_i64().unwrap() as i32,
        amplitudes: v["amplitudes"].as_array().unwrap().iter().map(|a| a.as_f64().unwrap()).collect(),
    }
}

fn make_noise(random: &dyn PositionalRandomFactory, data_dir: &std::path::Path, id: &str) -> NormalNoise {
    let params = load_noise_params(data_dir, id);
    let mut rng = random.from_hash_of(&format!("minecraft:{id}"));
    NormalNoise::create(&mut *rng, params)
}

impl SurfaceSystem {
    /// Build the surface system from the main positional factory and data dir.
    /// `gradient_names` are the `random_name`s used by vertical_gradient rules.
    pub fn new(
        noise_random: Box<dyn PositionalRandomFactory>,
        data_dir: &std::path::Path,
        sea_level: i32,
        min_y: i32,
        height: i32,
        gradient_names: &[String],
        default_block: BlockId,
    ) -> Self {
        let clay_bands_offset = make_noise(&*noise_random, data_dir, "clay_bands_offset");
        let surface = make_noise(&*noise_random, data_dir, "surface");
        let surface_secondary = make_noise(&*noise_random, data_dir, "surface_secondary");

        let mut threshold_noises = HashMap::new();
        for id in ["surface", "surface_swamp", "calcite", "gravel", "ice", "packed_ice", "powder_snow"] {
            threshold_noises.insert(id.to_string(), make_noise(&*noise_random, data_dir, id));
        }

        let badlands_pillar = make_noise(&*noise_random, data_dir, "badlands_pillar");
        let badlands_pillar_roof = make_noise(&*noise_random, data_dir, "badlands_pillar_roof");
        let badlands_surface = make_noise(&*noise_random, data_dir, "badlands_surface");
        let iceberg_pillar = make_noise(&*noise_random, data_dir, "iceberg_pillar");
        let iceberg_pillar_roof = make_noise(&*noise_random, data_dir, "iceberg_pillar_roof");
        let iceberg_surface = make_noise(&*noise_random, data_dir, "iceberg_surface");

        // Clay bands: generateBands(noiseRandom.fromHashOf("minecraft:clay_bands")).
        let mut bands_rng = noise_random.from_hash_of("minecraft:clay_bands");
        let clay_bands = generate_bands(&mut *bands_rng);

        let mut gradient_factories = HashMap::new();
        for name in gradient_names {
            gradient_factories.insert(name.clone(), noise_random.from_hash_of(name).fork_positional());
        }

        Self {
            sea_level,
            min_y,
            height,
            default_block,
            clay_bands,
            clay_bands_offset,
            surface,
            surface_secondary,
            threshold_noises,
            badlands_pillar,
            badlands_pillar_roof,
            badlands_surface,
            iceberg_pillar,
            iceberg_pillar_roof,
            iceberg_surface,
            noise_random,
            gradient_factories,
        }
    }

    /// `getSurfaceDepth(int, int)`.
    fn get_surface_depth(&self, x: i32, z: i32) -> i32 {
        let d0 = self.surface.get_value(x as f64, 0.0, z as f64);
        let mut r = self.noise_random.at(x, 0, z);
        (d0 * 2.75 + 3.0 + r.next_double() * 0.25) as i32
    }

    /// `getSurfaceSecondary(int, int)`.
    fn get_surface_secondary(&self, x: i32, z: i32) -> f64 {
        self.surface_secondary.get_value(x as f64, 0.0, z as f64)
    }

    /// `getBand(int, int, int)`.
    fn get_band(&self, x: i32, y: i32, z: i32) -> BlockId {
        let l = (self.clay_bands_offset.get_value(x as f64, 0.0, z as f64) * 4.0).round() as i32;
        let len = self.clay_bands.len() as i32;
        self.clay_bands[((y + l + len).rem_euclid(len)) as usize]
    }

    fn threshold_noise(&self, id: &str) -> &NormalNoise {
        let key = id.strip_prefix("minecraft:").unwrap_or(id);
        self.threshold_noises.get(key).expect("threshold noise")
    }
}

/// `SurfaceSystem.generateBands`.
fn generate_bands(r: &mut dyn RandomSource) -> Vec<BlockId> {
    let mut bands = vec![blocks::TERRACOTTA; 192];
    let mut i = 0i32;
    while i < bands.len() as i32 {
        i += r.next_int_bounded(5) + 1;
        if i < bands.len() as i32 {
            bands[i as usize] = blocks::ORANGE_TERRACOTTA;
        }
    }
    make_bands(r, &mut bands, 1, blocks::YELLOW_TERRACOTTA);
    make_bands(r, &mut bands, 2, blocks::BROWN_TERRACOTTA);
    make_bands(r, &mut bands, 1, blocks::RED_TERRACOTTA);
    let count = r.next_int_bounded(15 - 9 + 1) + 9; // nextIntBetweenInclusive(9, 15)
    let mut j = 0;
    let mut k = 0i32;
    while j < count && k < bands.len() as i32 {
        bands[k as usize] = blocks::WHITE_TERRACOTTA;
        if k - 1 > 0 && r.next_boolean() {
            bands[(k - 1) as usize] = blocks::LIGHT_GRAY_TERRACOTTA;
        }
        if k + 1 < bands.len() as i32 && r.next_boolean() {
            bands[(k + 1) as usize] = blocks::LIGHT_GRAY_TERRACOTTA;
        }
        j += 1;
        k += r.next_int_bounded(16) + 4;
    }
    bands
}

/// `SurfaceSystem.makeBands`.
fn make_bands(r: &mut dyn RandomSource, bands: &mut [BlockId], span: i32, block: BlockId) {
    let j = r.next_int_bounded(15 - 6 + 1) + 6; // nextIntBetweenInclusive(6, 15)
    for _ in 0..j {
        let l = span + r.next_int_bounded(3);
        let i1 = r.next_int_bounded(bands.len() as i32);
        let mut j1 = 0;
        while i1 + j1 < bands.len() as i32 && j1 < l {
            bands[(i1 + j1) as usize] = block;
            j1 += 1;
        }
    }
}

// ── Surface context + evaluation ────────────────────────────────────

/// Mutable per-column / per-block evaluation state (`SurfaceRules.Context`).
///
/// Mirrors MC's `Context` caching: the four preliminary-surface corners are
/// computed once per chunk cell (`preliminarySurfaceCache`), while
/// `minSurfaceLevel` and `surfaceSecondary` are recomputed only when the
/// column (blockX/blockZ) changes.
pub struct SurfaceContext<'a> {
    sys: &'a SurfaceSystem,
    // per-column
    block_x: i32,
    block_z: i32,
    surface_depth: i32,
    /// `preliminarySurfaceCache` — the 4 corner levels for this chunk cell.
    prelim_corners: [i32; 4],
    /// Cached `minSurfaceLevel` for the current column.
    min_surface_level: i32,
    /// Cached `surfaceSecondary` for the current column.
    surface_secondary: f64,
    // per-block
    block_y: i32,
    water_height: i32,
    stone_depth_below: i32,
    stone_depth_above: i32,
    biome: &'static str,
    // shared lookups
    heightmap: &'a [i32; 256],
    biome_at: &'a dyn Fn(i32, i32, i32) -> &'static str,
}

impl<'a> SurfaceContext<'a> {
    fn update_xz(&mut self, x: i32, z: i32) {
        self.block_x = x;
        self.block_z = z;
        self.surface_depth = self.sys.get_surface_depth(x, z);
        // `getSurfaceSecondary` — cached per column (lastUpdateXZ in MC).
        self.surface_secondary = self.sys.get_surface_secondary(x, z);
        // `getMinSurfaceLevel` — cached per column; lerps the chunk-cell corners.
        let dx = ((x & 15) as f32 / 16.0f32) as f64;
        let dz = ((z & 15) as f32 / 16.0f32) as f64;
        let c = &self.prelim_corners;
        // Mth.lerp2(dx, dz, c0, c1, c2, c3) = lerp(dz, lerp(dx,c0,c1), lerp(dx,c2,c3))
        let x0 = c[0] as f64 + dx * (c[1] as f64 - c[0] as f64);
        let x1 = c[2] as f64 + dx * (c[3] as f64 - c[2] as f64);
        let l = (x0 + dz * (x1 - x0)).floor() as i32;
        self.min_surface_level = l + self.surface_depth - 8;
    }

    fn update_y(&mut self, stone_above: i32, stone_below: i32, water_height: i32, x: i32, y: i32, z: i32) {
        self.block_y = y;
        self.water_height = water_height;
        self.stone_depth_below = stone_below;
        self.stone_depth_above = stone_above;
        self.biome = (self.biome_at)(x, y, z);
    }

    fn get_min_surface_level(&self) -> i32 {
        self.min_surface_level
    }

    fn is_steep(&self) -> bool {
        let i = (self.block_x & 15) as usize;
        let j = (self.block_z & 15) as usize;
        let h = |x: usize, z: usize| self.heightmap[z * 16 + x];
        let k = j.saturating_sub(1);
        let l = (j + 1).min(15);
        let i1 = h(i, k);
        let j1 = h(i, l);
        if j1 >= i1 + 4 {
            return true;
        }
        let k1 = i.saturating_sub(1);
        let l1 = (i + 1).min(15);
        let i2 = h(k1, j);
        let j2 = h(l1, j);
        i2 >= j2 + 4
    }

    fn cold_enough_to_snow(&self) -> bool {
        let climate = biome_climate(self.biome);
        cold_enough_to_snow(&climate, self.block_x, self.block_y, self.block_z, self.sys.sea_level)
    }

    fn test(&self, c: &Condition) -> bool {
        match c {
            Condition::StoneDepth { offset, add_surface_depth, secondary_depth_range, ceiling } => {
                let i = if *ceiling { self.stone_depth_below } else { self.stone_depth_above };
                let j = if *add_surface_depth { self.surface_depth } else { 0 };
                let k = if *secondary_depth_range == 0 {
                    0
                } else {
                    let s = self.surface_secondary;
                    map(s, -1.0, 1.0, 0.0, *secondary_depth_range as f64) as i32
                };
                i <= 1 + offset + j + k
            }
            Condition::Not(inner) => !self.test(inner),
            Condition::YAbove { anchor, surface_depth_multiplier, add_stone_depth } => {
                let y = self.block_y + if *add_stone_depth { self.stone_depth_above } else { 0 };
                y >= anchor.resolve_y(self.sys.min_y, self.sys.height)
                    + self.surface_depth * surface_depth_multiplier
            }
            Condition::Water { offset, surface_depth_multiplier, add_stone_depth } => {
                self.water_height == i32::MIN
                    || self.block_y
                        + (if *add_stone_depth { self.stone_depth_above } else { 0 })
                        >= self.water_height + offset + self.surface_depth * surface_depth_multiplier
            }
            Condition::Biome(list) => list.iter().any(|b| b == self.biome),
            Condition::NoiseThreshold { noise, min, max } => {
                let n = self.sys.threshold_noise(noise);
                let d0 = n.get_value(self.block_x as f64, 0.0, self.block_z as f64);
                d0 >= *min && d0 <= *max
            }
            Condition::VerticalGradient { random_name, true_below, false_above } => {
                let i = true_below.resolve_y(self.sys.min_y, self.sys.height);
                let j = false_above.resolve_y(self.sys.min_y, self.sys.height);
                let k = self.block_y;
                if k <= i {
                    true
                } else if k >= j {
                    false
                } else {
                    let d0 = map(k as f64, i as f64, j as f64, 1.0, 0.0);
                    let factory = self.sys.gradient_factories.get(random_name).expect("gradient factory");
                    let mut rs = factory.at(self.block_x, k, self.block_z);
                    (rs.next_float() as f64) < d0
                }
            }
            Condition::Steep => self.is_steep(),
            Condition::Hole => self.surface_depth <= 0,
            Condition::AbovePreliminarySurface => self.block_y >= self.get_min_surface_level(),
            Condition::Temperature => self.cold_enough_to_snow(),
        }
    }

    /// `SurfaceRule.tryApply` — evaluate the rule tree at the current block.
    fn try_apply(&self, rule: &Rule) -> Option<BlockId> {
        match rule {
            Rule::Sequence(rules) => {
                for r in rules {
                    if let Some(b) = self.try_apply(r) {
                        return Some(b);
                    }
                }
                None
            }
            Rule::Condition { if_true, then_run } => {
                if self.test(if_true) { self.try_apply(then_run) } else { None }
            }
            Rule::Block(b) => Some(*b),
            Rule::Bandlands => Some(self.sys.get_band(self.block_x, self.block_y, self.block_z)),
        }
    }
}

// ── Column scan (buildSurface) ──────────────────────────────────────

/// MC `Heightmap.Types` predicate by ordinal. The ordinal order must match
/// `feature::region::HeightmapKind`:
/// 0 WorldSurface, 1 WorldSurfaceWg, 2 OceanFloor, 3 OceanFloorWg,
/// 4 MotionBlocking, 5 MotionBlockingNoLeaves.
#[inline]
pub fn heightmap_matches(kind: usize, id: BlockId) -> bool {
    let blocks_motion = !is_air(id) && !is_fluid(id) && !blocks::is_plant(id);
    match kind {
        0 | 1 => !is_air(id),
        2 | 3 => blocks_motion,
        4 => blocks_motion || is_fluid(id),
        5 => (blocks_motion || is_fluid(id)) && !blocks::is_leaves(id),
        _ => false,
    }
}

/// A full 16×16×height column buffer (Y-major within each XZ column).
/// Index: `(lz*16 + lx) * height + (y - min_y)`.
impl Clone for ColumnBuffer {
    fn clone(&self) -> Self {
        let heightmaps = self.heightmaps.lock().unwrap().clone();
        Self {
            blocks: self.blocks.clone(),
            min_y: self.min_y,
            height: self.height,
            heightmaps: std::sync::Mutex::new(heightmaps),
        }
    }
}

pub struct ColumnBuffer {
    pub blocks: Vec<BlockId>,
    pub min_y: i32,
    pub height: i32,
    /// MC `Heightmap` storage: all six kinds × 256 XZ positions, kind-major
    /// (`map[kind * 256 + lz*16 + lx]` = first-available = topmost match + 1,
    /// or `min_y` when nothing matches). Lazily materialized by
    /// `compute_heightmaps`; a `Mutex` (rather than `RefCell`) so columns can
    /// be shared read-only across generation workers as `Arc<ColumnBuffer>`
    /// while decoration regions still update heightmaps incrementally (MC
    /// `Heightmap.update`) on their private copies. Clones of a materialized
    /// map copy the 6 KB array.
    heightmaps: std::sync::Mutex<Option<Box<[i32; 1536]>>>,
}

impl ColumnBuffer {
    pub fn new(min_y: i32, height: i32) -> Self {
        Self {
            blocks: vec![blocks::AIR; 16 * 16 * height as usize],
            min_y,
            height,
            heightmaps: std::sync::Mutex::new(None),
        }
    }
    #[inline]
    pub fn idx(&self, lx: usize, lz: usize, y: i32) -> usize {
        (lz * 16 + lx) * self.height as usize + (y - self.min_y) as usize
    }
    #[inline]
    pub fn get(&self, lx: usize, lz: usize, y: i32) -> BlockId {
        self.blocks[self.idx(lx, lz, y)]
    }
    #[inline]
    pub fn set(&mut self, lx: usize, lz: usize, y: i32, b: BlockId) {
        let i = self.idx(lx, lz, y);
        self.blocks[i] = b;
    }

    /// Materialize all six heightmaps in one top-down pass per XZ position
    /// (idempotent). Air above the surface is skipped with a single test — no
    /// predicate matches air, so the six-kind loop only runs below the first
    /// non-air block.
    pub fn compute_heightmaps(&self) {
        let mut guard = self.heightmaps.lock().unwrap();
        if guard.is_some() {
            return;
        }
        let mut map = Box::new([self.min_y; 1536]);
        for lz in 0..16usize {
            for lx in 0..16usize {
                let pos = lz * 16 + lx;
                let mut missing = 0b111111u8;
                let mut y = self.min_y + self.height - 1;
                while y >= self.min_y && missing != 0 {
                    let id = self.get(lx, lz, y);
                    if !is_air(id) {
                        for ki in 0..6usize {
                            if missing & (1 << ki) != 0 && heightmap_matches(ki, id) {
                                map[ki * 256 + pos] = y + 1;
                                missing &= !(1 << ki);
                            }
                        }
                    }
                    y -= 1;
                }
            }
        }
        *guard = Some(map);
    }

    /// `Heightmap#getFirstAvailable - 1` — the topmost Y whose block matches
    /// kind `ki` at XZ position `pos` (0-based), or `min_y - 1` if none.
    #[inline]
    pub fn heightmap(&self, ki: usize, pos: usize) -> i32 {
        self.compute_heightmaps();
        self.heightmaps.lock().unwrap().as_ref().map_or(self.min_y - 1, |m| m[ki * 256 + pos] - 1)
    }

    /// MC `Heightmap.update` after `set(lx, lz, wy, block)`: O(1) amortized —
    /// only when the write touches the current topmost match does it rescan.
    pub fn update_heightmap_after_set(&self, lx: usize, lz: usize, wy: i32, block: BlockId) {
        let mut guard = self.heightmaps.lock().unwrap();
        let Some(map) = guard.as_mut() else {
            return; // not materialized — a later build reads the fresh blocks
        };
        let pos = lz * 16 + lx;
        for ki in 0..6usize {
            let first = map[ki * 256 + pos]; // firstAvailable
            if wy >= first - 1 {
                if heightmap_matches(ki, block) {
                    if wy >= first {
                        map[ki * 256 + pos] = wy + 1;
                    }
                } else if wy == first - 1 {
                    let mut y = wy - 1;
                    while y >= self.min_y && !heightmap_matches(ki, self.get(lx, lz, y)) {
                        y -= 1;
                    }
                    map[ki * 256 + pos] = y + 1;
                }
            }
        }
    }
}

#[inline]
fn is_air(b: BlockId) -> bool {
    b.0 == blocks::AIR.0
}
#[inline]
fn is_fluid(b: BlockId) -> bool {
    blocks::is_fluid(b)
}
/// `SurfaceSystem.isStone` — not air and not fluid.
#[inline]
fn is_stone(b: BlockId) -> bool {
    !is_air(b) && !is_fluid(b)
}

impl SurfaceSystem {
    /// `SurfaceSystem.buildSurface` — rewrite the top layer of a filled column.
    ///
    /// `heightmap` is WORLD_SURFACE_WG (topmost non-air Y) per (lx,lz).
    /// `preliminary` returns the preliminary surface level at a block (x,z).
    /// `biome_at` resolves the biome at a block position (BiomeManager.getBiome).
    pub fn build_surface(
        &self,
        rule: &Rule,
        col: &mut ColumnBuffer,
        heightmap: &[i32; 256],
        chunk_x: i32,
        chunk_z: i32,
        preliminary: &dyn Fn(i32, i32) -> i32,
        biome_at: &dyn Fn(i32, i32, i32) -> &'static str,
    ) {
        let min_y = self.min_y;
        // `preliminarySurfaceCache` — the whole chunk lies in one surface cell,
        // so the four corner levels are computed once and reused for every column.
        let ci = chunk_x >> 4;
        let cj = chunk_z >> 4;
        let prelim_corners = [
            preliminary(ci << 4, cj << 4),
            preliminary((ci + 1) << 4, cj << 4),
            preliminary(ci << 4, (cj + 1) << 4),
            preliminary((ci + 1) << 4, (cj + 1) << 4),
        ];
        for lx in 0..16usize {
            for lz in 0..16usize {
                let wx = chunk_x + lx as i32;
                let wz = chunk_z + lz as i32;
                let top = heightmap[lz * 16 + lx] + 1;

                let mut ctx = SurfaceContext {
                    sys: self,
                    block_x: wx,
                    block_z: wz,
                    surface_depth: 0,
                    prelim_corners,
                    min_surface_level: 0,
                    surface_secondary: 0.0,
                    block_y: 0,
                    water_height: i32::MIN,
                    stone_depth_below: 0,
                    stone_depth_above: 0,
                    biome: "plains",
                    heightmap,
                    biome_at,
                };
                ctx.update_xz(wx, wz);

                let mut stone_above = 0i32;
                let mut water_height = i32::MIN;
                let mut k2 = i32::MAX;

                let mut y = top.min(min_y + self.height - 1);
                while y >= min_y {
                    let b = col.get(lx, lz, y);
                    if is_air(b) {
                        stone_above = 0;
                        water_height = i32::MIN;
                    } else if is_fluid(b) {
                        if water_height == i32::MIN {
                            water_height = y + 1;
                        }
                    } else {
                        if k2 >= y {
                            k2 = min_y - 1; // WAY_BELOW_MIN_Y
                            let mut j3 = y - 1;
                            while j3 >= min_y - 1 {
                                let below = if j3 < min_y { blocks::AIR } else { col.get(lx, lz, j3) };
                                if !is_stone(below) {
                                    k2 = j3 + 1;
                                    break;
                                }
                                j3 -= 1;
                            }
                        }
                        stone_above += 1;
                        let stone_below = y - k2 + 1;
                        ctx.update_y(stone_above, stone_below, water_height, wx, y, wz);
                        if b == self.default_block {
                            if let Some(nb) = ctx.try_apply(rule) {
                                col.set(lx, lz, y, nb);
                            }
                        }
                    }
                    y -= 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biome_zoom_golden_vs_java() {
        // Golden values from BiomeZoomGolden.java (authoritative JDK run).
        let zs = obfuscate_seed(12345);
        assert_eq!(zs, 293737985876514017i64, "obfuscateSeed(12345)");

        let cases: [(i32, i32, i32, i32, i32, i32); 7] = [
            (0, 64, 0, -1, 16, -1),
            (10, 70, 10, 2, 17, 2),
            (-5, 40, 7, -1, 9, 2),
            (100, 80, 200, 24, 20, 50),
            (33, -20, 17, 8, -5, 3),
            (8, 63, 8, 1, 15, 1),
            (123, 45, -67, 30, 11, -18),
        ];
        for (x, y, z, ex, ey, ez) in cases {
            let got = biome_cell(zs, x, y, z);
            assert_eq!(got, (ex, ey, ez), "biome_cell @ ({x},{y},{z})");
        }
    }

    #[test]
    fn vertical_anchor_resolution() {
        // overworld: min_y=-64, height=384.
        assert_eq!(VAnchor::Absolute(97).resolve_y(-64, 384), 97);
        assert_eq!(VAnchor::AboveBottom(0).resolve_y(-64, 384), -64);
        assert_eq!(VAnchor::AboveBottom(5).resolve_y(-64, 384), -59);
        assert_eq!(VAnchor::BelowTop(0).resolve_y(-64, 384), 319);
    }
}
