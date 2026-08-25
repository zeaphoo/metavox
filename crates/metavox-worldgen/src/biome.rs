//! Biome assignment — 1:1 port of Minecraft 1.21.11's `Climate`,
//! `MultiNoiseBiomeSource`, and `OverworldBiomeBuilder`.
//!
//! A biome is chosen per 4×4×4 biome cell by sampling six climate parameters
//! (temperature, humidity, continentalness, erosion, depth, weirdness) from the
//! noise router, quantizing them, and finding the nearest `ParameterPoint` in
//! the `OverworldBiomeBuilder` table under a squared-distance metric.
//!
//! Bit-exactness notes:
//! - Climate coordinates are quantized as `(long)(f * 10000.0F)` in **f32**.
//! - The sampler casts each density value to **f32** before quantizing.
//! - `fitness` is a sum of squared i64 distances (exact integer arithmetic).
//! - Nearest-neighbour search uses `findValueBruteForce` semantics: scan in
//!   insertion order, keeping the first entry with a *strictly* smaller
//!   distance. The game uses an R-tree that only differs on exact distance
//!   ties — and there the game itself is non-deterministic (a thread-local
//!   last-result cache plus multithreaded chunk gen), so brute force is an
//!   equally valid canonical choice.

use crate::density::{DensityContext, DfRef};

// ── Climate primitives ──────────────────────────────────────────────

/// `Climate.quantizeCoord` — `(long)(f * 10000.0F)` in f32.
#[inline]
pub fn quantize_coord(f: f32) -> i64 {
    (f * 10000.0f32) as i64
}

/// `Climate.unquantizeCoord` — `(float)i / 10000.0F`.
#[allow(dead_code)]
#[inline]
pub fn unquantize_coord(i: i64) -> f32 {
    i as f32 / 10000.0f32
}

/// `Mth.square` for longs.
#[inline]
fn square(x: i64) -> i64 {
    x * x
}

/// `Climate.Parameter` — an inclusive quantized range `[min, max]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub min: i64,
    pub max: i64,
}

impl Parameter {
    /// `Climate.Parameter.point`.
    pub fn point(f: f32) -> Self {
        Self::span(f, f)
    }

    /// `Climate.Parameter.span(float, float)`.
    pub fn span(f0: f32, f1: f32) -> Self {
        if f0 > f1 {
            panic!("min > max: {f0} {f1}");
        }
        Self { min: quantize_coord(f0), max: quantize_coord(f1) }
    }

    /// `Climate.Parameter.span(Parameter, Parameter)` — merge two ranges.
    pub fn span_params(a: Parameter, b: Parameter) -> Self {
        if a.min > b.max {
            panic!("min > max: {a:?} {b:?}");
        }
        Self { min: a.min, max: b.max }
    }

    /// `Climate.Parameter.distance(long)` — distance from a value to the range.
    #[inline]
    pub fn distance(&self, i: i64) -> i64 {
        let j = i - self.max;
        let k = self.min - i;
        if j > 0 { j } else { k.max(0) }
    }
}

/// `Climate.TargetPoint` — six quantized climate values for a biome cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetPoint {
    pub temperature: i64,
    pub humidity: i64,
    pub continentalness: i64,
    pub erosion: i64,
    pub depth: i64,
    pub weirdness: i64,
}

impl TargetPoint {
    /// `Climate.TargetPoint.toParameterArray` — appends a trailing 0 (offset axis).
    #[allow(dead_code)]
    fn to_parameter_array(&self) -> [i64; 7] {
        [
            self.temperature,
            self.humidity,
            self.continentalness,
            self.erosion,
            self.depth,
            self.weirdness,
            0,
        ]
    }
}

/// `Climate.parameters(...)` — build a `ParameterPoint`, quantizing the offset.
pub fn parameters(
    temperature: Parameter,
    humidity: Parameter,
    continentalness: Parameter,
    erosion: Parameter,
    depth: Parameter,
    weirdness: Parameter,
    offset: f32,
) -> ParameterPoint {
    ParameterPoint {
        temperature,
        humidity,
        continentalness,
        erosion,
        depth,
        weirdness,
        offset: quantize_coord(offset),
    }
}

/// `Climate.ParameterPoint` — a target region in climate space, mapped to a biome.
#[derive(Clone, Copy, Debug)]
pub struct ParameterPoint {
    pub temperature: Parameter,
    pub humidity: Parameter,
    pub continentalness: Parameter,
    pub erosion: Parameter,
    pub depth: Parameter,
    pub weirdness: Parameter,
    pub offset: i64,
}

impl ParameterPoint {
    /// `Climate.ParameterPoint.fitness` — squared distance to a target point.
    pub fn fitness(&self, t: &TargetPoint) -> i64 {
        square(self.temperature.distance(t.temperature))
            + square(self.humidity.distance(t.humidity))
            + square(self.continentalness.distance(t.continentalness))
            + square(self.erosion.distance(t.erosion))
            + square(self.depth.distance(t.depth))
            + square(self.weirdness.distance(t.weirdness))
            + square(self.offset)
    }

    /// `Climate.ParameterPoint.parameterSpace` — the 7 axes (offset as a range).
    #[allow(dead_code)]
    fn parameter_space(&self) -> [Parameter; 7] {
        [
            self.temperature,
            self.humidity,
            self.continentalness,
            self.erosion,
            self.depth,
            self.weirdness,
            Parameter { min: self.offset, max: self.offset },
        ]
    }
}

// ── Sampler ─────────────────────────────────────────────────────────

/// `Climate.Sampler` — samples the six climate parameters from the noise router.
///
/// Wiring (from `RandomState`): temperature=router.temperature,
/// humidity=router.vegetation, continentalness=router.continents,
/// erosion=router.erosion, depth=router.depth, weirdness=router.ridges.
/// Cap on the `Sampler.y_flat` memo (~48 B/entry → 262k ≈ 12 MB).
const SAMPLER_Y_FLAT_CAP: usize = 262_144;

pub struct Sampler {
    temperature: DfRef,
    humidity: DfRef,
    continentalness: DfRef,
    erosion: DfRef,
    depth: DfRef,
    weirdness: DfRef,
    /// Memo of the five Y-independent climate parameters per quart `(i, k)`.
    ///
    /// Vanilla overworld/nether climate noises all have `y_scale: 0.0` (or are
    /// constants / `flat_cache`-wrapped), so temperature, humidity,
    /// continentalness, erosion and weirdness are functions of `(i, k)` only.
    /// Only `depth` varies with Y (its `y_clamped_gradient` is what selects
    /// underground biomes). Caching the five means a biome lookup at any depth
    /// costs one depth evaluation + the parameter search after the first touch
    /// of `(i, k)` — the ore-filter case (256 candidates over the same XZ
    /// cells) drops from ~6 noise evaluations per candidate to ~1.
    y_flat: std::cell::RefCell<std::collections::HashMap<(i32, i32), [i64; 5]>>,
}

impl Sampler {
    pub fn new(
        temperature: DfRef,
        humidity: DfRef,
        continentalness: DfRef,
        erosion: DfRef,
        depth: DfRef,
        weirdness: DfRef,
    ) -> Self {
        Self {
            temperature,
            humidity,
            continentalness,
            erosion,
            depth,
            weirdness,
            y_flat: std::cell::RefCell::new(std::collections::HashMap::new()),
        }
    }

    /// `Climate.Sampler.sample(i, j, k)` — `i,j,k` are quart (biome-cell) coords.
    /// Converts to block coords (`<< 2`), evaluates each density function, casts
    /// to f32 and quantizes.
    pub fn sample(&self, i: i32, j: i32, k: i32) -> TargetPoint {
        // The five Y-independent params are cached per (i, k); only depth is
        // evaluated fresh at the query's Y. Values are bit-identical to
        // evaluating every function at (i<<2, j<<2, k<<2) because the five
        // DAGs ignore Y (`y_scale: 0.0` / flat-cache / constant).
        let [temperature, humidity, continentalness, erosion, weirdness] = {
            let mut cache = self.y_flat.borrow_mut();
            if let Some(&v) = cache.get(&(i, k)) {
                v
            } else {
                let ctx = DensityContext::new(i << 2, 0, k << 2);
                let v = [
                    quantize_coord(self.temperature.compute(&ctx) as f32),
                    quantize_coord(self.humidity.compute(&ctx) as f32),
                    quantize_coord(self.continentalness.compute(&ctx) as f32),
                    quantize_coord(self.erosion.compute(&ctx) as f32),
                    quantize_coord(self.weirdness.compute(&ctx) as f32),
                ];
                // Bound long-session growth; the streaming frontier stays warm.
                if cache.len() > SAMPLER_Y_FLAT_CAP {
                    cache.clear();
                }
                cache.insert((i, k), v);
                v
            }
        };
        let depth = quantize_coord(
            self.depth.compute(&DensityContext::new(i << 2, j << 2, k << 2)) as f32,
        );
        TargetPoint {
            temperature,
            humidity,
            continentalness,
            erosion,
            depth,
            weirdness,
        }
    }
}

// ── ParameterList (nearest-neighbour search) ────────────────────────

/// `Climate.ParameterList<Holder<Biome>>` — the biome lookup table.
pub struct ParameterList {
    values: Vec<(ParameterPoint, &'static str)>,
}

impl ParameterList {
    pub fn new(values: Vec<(ParameterPoint, &'static str)>) -> Self {
        assert!(!values.is_empty(), "Need at least one value to build the search tree.");
        Self { values }
    }

    pub fn values(&self) -> &[(ParameterPoint, &'static str)] {
        &self.values
    }

    /// `Climate.ParameterList.findValue` — the biome whose parameter point is
    /// nearest to the target. Uses brute-force scan with `findValueBruteForce`
    /// tie-breaking (first strictly-smaller wins); see module docs.
    pub fn find_value(&self, target: &TargetPoint) -> &'static str {
        let mut iter = self.values.iter();
        let (first_pp, first_b) = iter.next().expect("non-empty parameter list");
        let mut best_d = first_pp.fitness(target);
        let mut best = *first_b;
        for (pp, b) in iter {
            let d = pp.fitness(target);
            if d < best_d {
                best_d = d;
                best = *b;
            }
        }
        best
    }
}

// ── MultiNoiseBiomeSource ───────────────────────────────────────────

/// `MultiNoiseBiomeSource` — resolves a biome from climate via a parameter list.
pub struct MultiNoiseBiomeSource {
    parameters: ParameterList,
}

impl MultiNoiseBiomeSource {
    /// The overworld preset (`MultiNoiseBiomeSourceParameterList.Preset.OVERWORLD`).
    pub fn overworld() -> Self {
        Self { parameters: OverworldBiomeBuilder::new().build() }
    }

    /// The nether preset (`MultiNoiseBiomeSourceParameterList.Preset.NETHER`).
    pub fn nether() -> Self {
        Self { parameters: NetherBiomeBuilder::build() }
    }

    pub fn parameters(&self) -> &ParameterList {
        &self.parameters
    }

    /// `MultiNoiseBiomeSource.getNoiseBiome(i, j, k, sampler)`.
    pub fn get_noise_biome(&self, i: i32, j: i32, k: i32, sampler: &Sampler) -> &'static str {
        self.parameters.find_value(&sampler.sample(i, j, k))
    }
}

// ── OverworldBiomeBuilder ───────────────────────────────────────────

// Weirdness slice boundaries (`OverworldBiomeBuilder` constants).
const VALLEY_SIZE: f32 = 0.05;
const LOW_START: f32 = 0.26666668;
const HIGH_START: f32 = 0.4;
const HIGH_END: f32 = 0.93333334;
const PEAK_START: f32 = 0.56666666;
const PEAK_END: f32 = 0.7666667;

// Biome registry names.
const BADLANDS: &str = "badlands";
const BAMBOO_JUNGLE: &str = "bamboo_jungle";
const BEACH: &str = "beach";
const BIRCH_FOREST: &str = "birch_forest";
const CHERRY_GROVE: &str = "cherry_grove";
const COLD_OCEAN: &str = "cold_ocean";
const DARK_FOREST: &str = "dark_forest";
const DEEP_COLD_OCEAN: &str = "deep_cold_ocean";
const DEEP_DARK: &str = "deep_dark";
const DEEP_FROZEN_OCEAN: &str = "deep_frozen_ocean";
const DEEP_LUKEWARM_OCEAN: &str = "deep_lukewarm_ocean";
const DEEP_OCEAN: &str = "deep_ocean";
const DESERT: &str = "desert";
const DRIPSTONE_CAVES: &str = "dripstone_caves";
const ERODED_BADLANDS: &str = "eroded_badlands";
const FLOWER_FOREST: &str = "flower_forest";
const FOREST: &str = "forest";
const FROZEN_OCEAN: &str = "frozen_ocean";
const FROZEN_PEAKS: &str = "frozen_peaks";
const FROZEN_RIVER: &str = "frozen_river";
const GROVE: &str = "grove";
const ICE_SPIKES: &str = "ice_spikes";
const JAGGED_PEAKS: &str = "jagged_peaks";
const JUNGLE: &str = "jungle";
const LUKEWARM_OCEAN: &str = "lukewarm_ocean";
const LUSH_CAVES: &str = "lush_caves";
const MANGROVE_SWAMP: &str = "mangrove_swamp";
const MEADOW: &str = "meadow";
const MUSHROOM_FIELDS: &str = "mushroom_fields";
const OCEAN: &str = "ocean";
const OLD_GROWTH_BIRCH_FOREST: &str = "old_growth_birch_forest";
const OLD_GROWTH_PINE_TAIGA: &str = "old_growth_pine_taiga";
const OLD_GROWTH_SPRUCE_TAIGA: &str = "old_growth_spruce_taiga";
const PALE_GARDEN: &str = "pale_garden";
const PLAINS: &str = "plains";
const RIVER: &str = "river";
const SAVANNA: &str = "savanna";
const SAVANNA_PLATEAU: &str = "savanna_plateau";
const SNOWY_BEACH: &str = "snowy_beach";
const SNOWY_PLAINS: &str = "snowy_plains";
const SNOWY_SLOPES: &str = "snowy_slopes";
const SNOWY_TAIGA: &str = "snowy_taiga";
const SPARSE_JUNGLE: &str = "sparse_jungle";
const STONY_PEAKS: &str = "stony_peaks";
const STONY_SHORE: &str = "stony_shore";
const SUNFLOWER_PLAINS: &str = "sunflower_plains";
const SWAMP: &str = "swamp";
const TAIGA: &str = "taiga";
const WARM_OCEAN: &str = "warm_ocean";
const WINDSWEPT_FOREST: &str = "windswept_forest";
const WINDSWEPT_GRAVELLY_HILLS: &str = "windswept_gravelly_hills";
const WINDSWEPT_HILLS: &str = "windswept_hills";
const WINDSWEPT_SAVANNA: &str = "windswept_savanna";
const WOODED_BADLANDS: &str = "wooded_badlands";

// Nether biomes.
const BASALT_DELTAS: &str = "basalt_deltas";
const CRIMSON_FOREST: &str = "crimson_forest";
const NETHER_WASTES: &str = "nether_wastes";
const SOUL_SAND_VALLEY: &str = "soul_sand_valley";
const WARPED_FOREST: &str = "warped_forest";

// End biomes.
const THE_END: &str = "the_end";
const END_HIGHLANDS: &str = "end_highlands";
const END_MIDLANDS: &str = "end_midlands";
const SMALL_END_ISLANDS: &str = "small_end_islands";
const END_BARRENS: &str = "end_barrens";

/// Per-biome water tint, from the `water_color` field of MC's biome JSON
/// (`data/minecraft/worldgen/biome/*.json`). Biomes not listed use the default
/// `0x3F76E4`.
pub fn water_color(biome: &str) -> [u8; 3] {
    let hex: u32 = match biome {
        CHERRY_GROVE => 0x5DB7EF,
        COLD_OCEAN | DEEP_COLD_OCEAN | SNOWY_BEACH | SNOWY_TAIGA => 0x3D57D6,
        DEEP_FROZEN_OCEAN | FROZEN_OCEAN | FROZEN_RIVER => 0x3938C9,
        DEEP_LUKEWARM_OCEAN | LUKEWARM_OCEAN => 0x45ADF2,
        MANGROVE_SWAMP => 0x3A7A6A,
        MEADOW => 0x0E4ECF,
        PALE_GARDEN => 0x76889D,
        SWAMP => 0x617B64,
        WARM_OCEAN => 0x43D5EE,
        _ => 0x3F76E4,
    };
    [((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8]
}

/// Temperature and downfall for each biome (from MC biome JSON `temperature`/`downfall`).
pub fn biome_climate(biome: &str) -> (f64, f64) {
    match biome {
        BADLANDS | ERODED_BADLANDS | WOODED_BADLANDS | DESERT | SAVANNA | SAVANNA_PLATEAU | WINDSWEPT_SAVANNA => (2.0, 0.0),
        BAMBOO_JUNGLE | JUNGLE => (0.95, 0.9),
        SPARSE_JUNGLE => (0.95, 0.8),
        MUSHROOM_FIELDS => (0.9, 1.0),
        STONY_PEAKS => (1.0, 0.3),
        PLAINS | SUNFLOWER_PLAINS | BEACH | DEEP_DARK | DRIPSTONE_CAVES => (0.8, 0.4),
        SWAMP | MANGROVE_SWAMP => (0.8, 0.9),
        DARK_FOREST | FLOWER_FOREST | FOREST | PALE_GARDEN => (0.7, 0.8),
        BIRCH_FOREST | OLD_GROWTH_BIRCH_FOREST => (0.6, 0.6),
        CHERRY_GROVE | MEADOW | COLD_OCEAN | DEEP_COLD_OCEAN | DEEP_FROZEN_OCEAN | DEEP_LUKEWARM_OCEAN | DEEP_OCEAN | LUKEWARM_OCEAN | LUSH_CAVES | OCEAN | RIVER | WARM_OCEAN => (0.5, 0.5),
        OLD_GROWTH_PINE_TAIGA => (0.3, 0.8),
        TAIGA | OLD_GROWTH_SPRUCE_TAIGA => (0.25, 0.8),
        WINDSWEPT_FOREST | WINDSWEPT_GRAVELLY_HILLS | WINDSWEPT_HILLS | STONY_SHORE => (0.2, 0.3),
        SNOWY_BEACH => (0.05, 0.3),
        FROZEN_OCEAN | FROZEN_RIVER | ICE_SPIKES | SNOWY_PLAINS => (0.0, 0.5),
        GROVE => (-0.2, 0.8),
        SNOWY_SLOPES => (-0.3, 0.9),
        SNOWY_TAIGA => (-0.5, 0.4),
        FROZEN_PEAKS | JAGGED_PEAKS => (-0.7, 0.9),
        // Nether biomes — all temperature 2.0, downfall 0.0.
        BASALT_DELTAS | CRIMSON_FOREST | NETHER_WASTES | SOUL_SAND_VALLEY | WARPED_FOREST => (2.0, 0.0),
        // End biomes — all temperature 0.5, downfall 0.5.
        THE_END | END_HIGHLANDS | END_MIDLANDS | SMALL_END_ISLANDS | END_BARRENS => (0.5, 0.5),
        _ => (0.5, 0.5),
    }
}

/// Grass color modifier per biome (from MC `effects.grass_color_modifier`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GrassColorModifier {
    None,
    DarkForest,
    Swamp,
}

pub fn grass_color_modifier(biome: &str) -> GrassColorModifier {
    match biome {
        DARK_FOREST => GrassColorModifier::DarkForest,
        SWAMP | MANGROVE_SWAMP => GrassColorModifier::Swamp,
        _ => GrassColorModifier::None,
    }
}

/// Per-biome grass color override (from MC `effects.grass_color`).
pub fn grass_color_override(biome: &str) -> Option<u32> {
    match biome {
        BADLANDS | ERODED_BADLANDS | WOODED_BADLANDS => Some(0x90814D),
        CHERRY_GROVE => Some(0xB6DB61),
        PALE_GARDEN => Some(0x778272),
        _ => None,
    }
}

/// Per-biome foliage color override (from MC `effects.foliage_color`).
pub fn foliage_color_override(biome: &str) -> Option<u32> {
    match biome {
        BADLANDS | ERODED_BADLANDS | WOODED_BADLANDS => Some(0x9E814D),
        CHERRY_GROVE => Some(0xB6DB61),
        MANGROVE_SWAMP => Some(0x8DB127),
        PALE_GARDEN => Some(0x878D76),
        SWAMP => Some(0x6A7039),
        _ => None,
    }
}

/// Port of `ColorMapColorUtil.get(temp, downfall, pixels, fallback)`.
/// `pixels` is a 256×256 colormap loaded as a flat array (index = y*256+x).
pub fn colormap_sample(temp: f64, downfall: f64, pixels: &[u32]) -> [u8; 3] {
    let t = temp.clamp(0.0, 1.0);
    let d = (downfall * t).clamp(0.0, 1.0);
    let j = ((1.0 - t) * 255.0) as usize;
    let k = ((1.0 - d) * 255.0) as usize;
    let idx = (k << 8) | j;
    let argb = if idx < pixels.len() { pixels[idx] } else { 0 };
    [((argb >> 16) & 0xFF) as u8, ((argb >> 8) & 0xFF) as u8, (argb & 0xFF) as u8]
}

/// Per-biome sky color (from MC `attributes."minecraft:visual/sky_color"`).
pub fn sky_color(biome: &str) -> [u8; 3] {
    let hex: u32 = match biome {
        BADLANDS | DESERT | ERODED_BADLANDS | SAVANNA | SAVANNA_PLATEAU | WINDSWEPT_SAVANNA | WOODED_BADLANDS => 0x6EB1FF,
        BAMBOO_JUNGLE | JUNGLE | MUSHROOM_FIELDS | SPARSE_JUNGLE => 0x77A8FF,
        BIRCH_FOREST | OLD_GROWTH_BIRCH_FOREST => 0x7AA5FF,
        CHERRY_GROVE | COLD_OCEAN | DEEP_COLD_OCEAN | DEEP_FROZEN_OCEAN | DEEP_LUKEWARM_OCEAN | DEEP_OCEAN | LUKEWARM_OCEAN | LUSH_CAVES | MEADOW | OCEAN | RIVER | WARM_OCEAN => 0x7BA4FF,
        OLD_GROWTH_PINE_TAIGA => 0x7CA3FF,
        OLD_GROWTH_SPRUCE_TAIGA | TAIGA => 0x7DA3FF,
        STONY_SHORE | WINDSWEPT_FOREST | WINDSWEPT_GRAVELLY_HILLS | WINDSWEPT_HILLS => 0x7DA2FF,
        DARK_FOREST | FLOWER_FOREST | FOREST => 0x79A6FF,
        FROZEN_OCEAN | FROZEN_RIVER | ICE_SPIKES | SNOWY_BEACH | SNOWY_PLAINS => 0x7FA1FF,
        GROVE => 0x81A0FF,
        SNOWY_SLOPES => 0x829FFF,
        SNOWY_TAIGA => 0x839EFF,
        FROZEN_PEAKS | JAGGED_PEAKS => 0x859DFF,
        STONY_PEAKS => 0x76A8FF,
        PALE_GARDEN => 0xB9B9B9,
        _ => 0x78A7FF,
    };
    [((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8]
}

/// Per-biome fog color (from MC `attributes."minecraft:visual/fog_color"`).
/// Default is the overworld dimension_type value `#c0d8ff`.
pub fn fog_color(biome: &str) -> [u8; 3] {
    let hex: u32 = match biome {
        PALE_GARDEN => 0x817770,
        BASALT_DELTAS => 0x685F70,
        CRIMSON_FOREST => 0x330303,
        NETHER_WASTES => 0x330808,
        SOUL_SAND_VALLEY => 0x1B4745,
        WARPED_FOREST => 0x1A051A,
        // End biomes — all use the End dimension fog color.
        THE_END | END_HIGHLANDS | END_MIDLANDS | SMALL_END_ISLANDS | END_BARRENS => 0xA080A0,
        _ => 0xC0D8FF,
    };
    [((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8]
}

/// Per-biome water fog color (from MC `attributes."minecraft:visual/water_fog_color"`).
/// Default is `#050533`.
pub fn water_fog_color(biome: &str) -> [u8; 3] {
    let hex: u32 = match biome {
        CHERRY_GROVE => 0x5DB7EF,
        DEEP_LUKEWARM_OCEAN | LUKEWARM_OCEAN => 0x041633,
        MANGROVE_SWAMP => 0x4D7A60,
        PALE_GARDEN => 0x556980,
        SWAMP => 0x232317,
        WARM_OCEAN => 0x041F33,
        _ => 0x050533,
    };
    [((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8]
}

/// Per-biome water fog end distance. Default 96.0; swamp/mangrove ×0.85.
pub fn water_fog_end_distance(biome: &str) -> f32 {
    match biome {
        SWAMP | MANGROVE_SWAMP => 96.0 * 0.85,
        _ => 96.0,
    }
}

type Biome = &'static str;

/// `OverworldBiomeBuilder` — builds the overworld climate→biome parameter table.
pub struct OverworldBiomeBuilder {
    full_range: Parameter,
    temperatures: [Parameter; 5],
    humidities: [Parameter; 5],
    erosions: [Parameter; 7],
    frozen_range: Parameter,
    unfrozen_range: Parameter,
    mushroom_fields_continentalness: Parameter,
    deep_ocean_continentalness: Parameter,
    ocean_continentalness: Parameter,
    coast_continentalness: Parameter,
    #[allow(dead_code)]
    inland_continentalness: Parameter,
    near_inland_continentalness: Parameter,
    mid_inland_continentalness: Parameter,
    far_inland_continentalness: Parameter,
    oceans: [[Biome; 5]; 2],
    middle_biomes: [[Biome; 5]; 5],
    middle_biomes_variant: [[Option<Biome>; 5]; 5],
    plateau_biomes: [[Biome; 5]; 5],
    plateau_biomes_variant: [[Option<Biome>; 5]; 5],
    shattered_biomes: [[Option<Biome>; 5]; 5],
}

impl OverworldBiomeBuilder {
    pub fn new() -> Self {
        let full_range = Parameter::span(-1.0, 1.0);
        let temperatures = [
            Parameter::span(-1.0, -0.45),
            Parameter::span(-0.45, -0.15),
            Parameter::span(-0.15, 0.2),
            Parameter::span(0.2, 0.55),
            Parameter::span(0.55, 1.0),
        ];
        let humidities = [
            Parameter::span(-1.0, -0.35),
            Parameter::span(-0.35, -0.1),
            Parameter::span(-0.1, 0.1),
            Parameter::span(0.1, 0.3),
            Parameter::span(0.3, 1.0),
        ];
        let erosions = [
            Parameter::span(-1.0, -0.78),
            Parameter::span(-0.78, -0.375),
            Parameter::span(-0.375, -0.2225),
            Parameter::span(-0.2225, 0.05),
            Parameter::span(0.05, 0.45),
            Parameter::span(0.45, 0.55),
            Parameter::span(0.55, 1.0),
        ];
        Self {
            full_range,
            frozen_range: temperatures[0],
            unfrozen_range: Parameter::span_params(temperatures[1], temperatures[4]),
            mushroom_fields_continentalness: Parameter::span(-1.2, -1.05),
            deep_ocean_continentalness: Parameter::span(-1.05, -0.455),
            ocean_continentalness: Parameter::span(-0.455, -0.19),
            coast_continentalness: Parameter::span(-0.19, -0.11),
            inland_continentalness: Parameter::span(-0.11, 0.55),
            near_inland_continentalness: Parameter::span(-0.11, 0.03),
            mid_inland_continentalness: Parameter::span(0.03, 0.3),
            far_inland_continentalness: Parameter::span(0.3, 1.0),
            oceans: [
                [DEEP_FROZEN_OCEAN, DEEP_COLD_OCEAN, DEEP_OCEAN, DEEP_LUKEWARM_OCEAN, WARM_OCEAN],
                [FROZEN_OCEAN, COLD_OCEAN, OCEAN, LUKEWARM_OCEAN, WARM_OCEAN],
            ],
            middle_biomes: [
                [SNOWY_PLAINS, SNOWY_PLAINS, SNOWY_PLAINS, SNOWY_TAIGA, TAIGA],
                [PLAINS, PLAINS, FOREST, TAIGA, OLD_GROWTH_SPRUCE_TAIGA],
                [FLOWER_FOREST, PLAINS, FOREST, BIRCH_FOREST, DARK_FOREST],
                [SAVANNA, SAVANNA, FOREST, JUNGLE, JUNGLE],
                [DESERT, DESERT, DESERT, DESERT, DESERT],
            ],
            middle_biomes_variant: [
                [Some(ICE_SPIKES), None, Some(SNOWY_TAIGA), None, None],
                [None, None, None, None, Some(OLD_GROWTH_PINE_TAIGA)],
                [Some(SUNFLOWER_PLAINS), None, None, Some(OLD_GROWTH_BIRCH_FOREST), None],
                [None, None, Some(PLAINS), Some(SPARSE_JUNGLE), Some(BAMBOO_JUNGLE)],
                [None, None, None, None, None],
            ],
            plateau_biomes: [
                [SNOWY_PLAINS, SNOWY_PLAINS, SNOWY_PLAINS, SNOWY_TAIGA, SNOWY_TAIGA],
                [MEADOW, MEADOW, FOREST, TAIGA, OLD_GROWTH_SPRUCE_TAIGA],
                [MEADOW, MEADOW, MEADOW, MEADOW, PALE_GARDEN],
                [SAVANNA_PLATEAU, SAVANNA_PLATEAU, FOREST, FOREST, JUNGLE],
                [BADLANDS, BADLANDS, BADLANDS, WOODED_BADLANDS, WOODED_BADLANDS],
            ],
            plateau_biomes_variant: [
                [Some(ICE_SPIKES), None, None, None, None],
                [Some(CHERRY_GROVE), None, Some(MEADOW), Some(MEADOW), Some(OLD_GROWTH_PINE_TAIGA)],
                [Some(CHERRY_GROVE), Some(CHERRY_GROVE), Some(FOREST), Some(BIRCH_FOREST), None],
                [None, None, None, None, None],
                [Some(ERODED_BADLANDS), Some(ERODED_BADLANDS), None, None, None],
            ],
            shattered_biomes: [
                [
                    Some(WINDSWEPT_GRAVELLY_HILLS),
                    Some(WINDSWEPT_GRAVELLY_HILLS),
                    Some(WINDSWEPT_HILLS),
                    Some(WINDSWEPT_FOREST),
                    Some(WINDSWEPT_FOREST),
                ],
                [
                    Some(WINDSWEPT_GRAVELLY_HILLS),
                    Some(WINDSWEPT_GRAVELLY_HILLS),
                    Some(WINDSWEPT_HILLS),
                    Some(WINDSWEPT_FOREST),
                    Some(WINDSWEPT_FOREST),
                ],
                [
                    Some(WINDSWEPT_HILLS),
                    Some(WINDSWEPT_HILLS),
                    Some(WINDSWEPT_HILLS),
                    Some(WINDSWEPT_FOREST),
                    Some(WINDSWEPT_FOREST),
                ],
                [None, None, None, None, None],
                [None, None, None, None, None],
            ],
            temperatures,
            humidities,
            erosions,
        }
    }

    /// `OverworldBiomeBuilder.addBiomes` — emit every (parameter-point, biome) pair.
    pub fn build(&self) -> ParameterList {
        let mut values: Vec<(ParameterPoint, Biome)> = Vec::new();
        let mut consumer = |pp: ParameterPoint, b: Biome| values.push((pp, b));
        self.add_off_coast_biomes(&mut consumer);
        self.add_inland_biomes(&mut consumer);
        self.add_underground_biomes(&mut consumer);
        ParameterList::new(values)
    }

    fn add_off_coast_biomes(&self, c: &mut impl FnMut(ParameterPoint, Biome)) {
        self.add_surface_biome(
            c,
            self.full_range,
            self.full_range,
            self.mushroom_fields_continentalness,
            self.full_range,
            self.full_range,
            0.0,
            MUSHROOM_FIELDS,
        );
        for i in 0..self.temperatures.len() {
            let t = self.temperatures[i];
            self.add_surface_biome(c, t, self.full_range, self.deep_ocean_continentalness, self.full_range, self.full_range, 0.0, self.oceans[0][i]);
            self.add_surface_biome(c, t, self.full_range, self.ocean_continentalness, self.full_range, self.full_range, 0.0, self.oceans[1][i]);
        }
    }

    fn add_inland_biomes(&self, c: &mut impl FnMut(ParameterPoint, Biome)) {
        self.add_mid_slice(c, Parameter::span(-1.0, -HIGH_END));
        self.add_high_slice(c, Parameter::span(-HIGH_END, -PEAK_END));
        self.add_peaks(c, Parameter::span(-PEAK_END, -PEAK_START));
        self.add_high_slice(c, Parameter::span(-PEAK_START, -HIGH_START));
        self.add_mid_slice(c, Parameter::span(-HIGH_START, -LOW_START));
        self.add_low_slice(c, Parameter::span(-LOW_START, -VALLEY_SIZE));
        self.add_valleys(c, Parameter::span(-VALLEY_SIZE, VALLEY_SIZE));
        self.add_low_slice(c, Parameter::span(VALLEY_SIZE, LOW_START));
        self.add_mid_slice(c, Parameter::span(LOW_START, HIGH_START));
        self.add_high_slice(c, Parameter::span(HIGH_START, PEAK_START));
        self.add_peaks(c, Parameter::span(PEAK_START, PEAK_END));
        self.add_high_slice(c, Parameter::span(PEAK_END, HIGH_END));
        self.add_mid_slice(c, Parameter::span(HIGH_END, 1.0));
    }

    fn add_peaks(&self, c: &mut impl FnMut(ParameterPoint, Biome), pv: Parameter) {
        for i in 0..self.temperatures.len() {
            let t = self.temperatures[i];
            for j in 0..self.humidities.len() {
                let h = self.humidities[j];
                let middle = self.pick_middle_biome(i, j, pv);
                let middle_or_badlands = self.pick_middle_biome_or_badlands_if_hot(i, j, pv);
                let middle_or_badlands_or_slope = self.pick_middle_biome_or_badlands_if_hot_or_slope_if_cold(i, j, pv);
                let plateau = self.pick_plateau_biome(i, j, pv);
                let shattered = self.pick_shattered_biome(i, j, pv);
                let windswept = self.maybe_pick_windswept_savanna_biome(i, j, pv, shattered);
                let peak = self.pick_peak_biome(i, j, pv);

                self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.far_inland_continentalness), self.erosions[0], pv, 0.0, peak);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.near_inland_continentalness), self.erosions[1], pv, 0.0, middle_or_badlands_or_slope);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), self.erosions[1], pv, 0.0, peak);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.near_inland_continentalness), Parameter::span_params(self.erosions[2], self.erosions[3]), pv, 0.0, middle);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), self.erosions[2], pv, 0.0, plateau);
                self.add_surface_biome(c, t, h, self.mid_inland_continentalness, self.erosions[3], pv, 0.0, middle_or_badlands);
                self.add_surface_biome(c, t, h, self.far_inland_continentalness, self.erosions[3], pv, 0.0, plateau);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.far_inland_continentalness), self.erosions[4], pv, 0.0, middle);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.near_inland_continentalness), self.erosions[5], pv, 0.0, windswept);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), self.erosions[5], pv, 0.0, shattered);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.far_inland_continentalness), self.erosions[6], pv, 0.0, middle);
            }
        }
    }

    fn add_high_slice(&self, c: &mut impl FnMut(ParameterPoint, Biome), pv: Parameter) {
        for i in 0..self.temperatures.len() {
            let t = self.temperatures[i];
            for j in 0..self.humidities.len() {
                let h = self.humidities[j];
                let middle = self.pick_middle_biome(i, j, pv);
                let middle_or_badlands = self.pick_middle_biome_or_badlands_if_hot(i, j, pv);
                let middle_or_badlands_or_slope = self.pick_middle_biome_or_badlands_if_hot_or_slope_if_cold(i, j, pv);
                let plateau = self.pick_plateau_biome(i, j, pv);
                let shattered = self.pick_shattered_biome(i, j, pv);
                let windswept = self.maybe_pick_windswept_savanna_biome(i, j, pv, middle);
                let slope = self.pick_slope_biome(i, j, pv);
                let peak = self.pick_peak_biome(i, j, pv);

                self.add_surface_biome(c, t, h, self.coast_continentalness, Parameter::span_params(self.erosions[0], self.erosions[1]), pv, 0.0, middle);
                self.add_surface_biome(c, t, h, self.near_inland_continentalness, self.erosions[0], pv, 0.0, slope);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), self.erosions[0], pv, 0.0, peak);
                self.add_surface_biome(c, t, h, self.near_inland_continentalness, self.erosions[1], pv, 0.0, middle_or_badlands_or_slope);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), self.erosions[1], pv, 0.0, slope);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.near_inland_continentalness), Parameter::span_params(self.erosions[2], self.erosions[3]), pv, 0.0, middle);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), self.erosions[2], pv, 0.0, plateau);
                self.add_surface_biome(c, t, h, self.mid_inland_continentalness, self.erosions[3], pv, 0.0, middle_or_badlands);
                self.add_surface_biome(c, t, h, self.far_inland_continentalness, self.erosions[3], pv, 0.0, plateau);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.far_inland_continentalness), self.erosions[4], pv, 0.0, middle);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.near_inland_continentalness), self.erosions[5], pv, 0.0, windswept);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), self.erosions[5], pv, 0.0, shattered);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.far_inland_continentalness), self.erosions[6], pv, 0.0, middle);
            }
        }
    }

    fn add_mid_slice(&self, c: &mut impl FnMut(ParameterPoint, Biome), pv: Parameter) {
        self.add_surface_biome(c, self.full_range, self.full_range, self.coast_continentalness, Parameter::span_params(self.erosions[0], self.erosions[2]), pv, 0.0, STONY_SHORE);
        self.add_surface_biome(c, Parameter::span_params(self.temperatures[1], self.temperatures[2]), self.full_range, Parameter::span_params(self.near_inland_continentalness, self.far_inland_continentalness), self.erosions[6], pv, 0.0, SWAMP);
        self.add_surface_biome(c, Parameter::span_params(self.temperatures[3], self.temperatures[4]), self.full_range, Parameter::span_params(self.near_inland_continentalness, self.far_inland_continentalness), self.erosions[6], pv, 0.0, MANGROVE_SWAMP);

        for i in 0..self.temperatures.len() {
            let t = self.temperatures[i];
            for j in 0..self.humidities.len() {
                let h = self.humidities[j];
                let middle = self.pick_middle_biome(i, j, pv);
                let middle_or_badlands = self.pick_middle_biome_or_badlands_if_hot(i, j, pv);
                let middle_or_badlands_or_slope = self.pick_middle_biome_or_badlands_if_hot_or_slope_if_cold(i, j, pv);
                let shattered = self.pick_shattered_biome(i, j, pv);
                let plateau = self.pick_plateau_biome(i, j, pv);
                let beach = self.pick_beach_biome(i, j);
                let windswept = self.maybe_pick_windswept_savanna_biome(i, j, pv, middle);
                let shattered_coast = self.pick_shattered_coast_biome(i, j, pv);
                let slope = self.pick_slope_biome(i, j, pv);

                self.add_surface_biome(c, t, h, Parameter::span_params(self.near_inland_continentalness, self.far_inland_continentalness), self.erosions[0], pv, 0.0, slope);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.near_inland_continentalness, self.mid_inland_continentalness), self.erosions[1], pv, 0.0, middle_or_badlands_or_slope);
                self.add_surface_biome(c, t, h, self.far_inland_continentalness, self.erosions[1], pv, 0.0, if i == 0 { slope } else { plateau });
                self.add_surface_biome(c, t, h, self.near_inland_continentalness, self.erosions[2], pv, 0.0, middle);
                self.add_surface_biome(c, t, h, self.mid_inland_continentalness, self.erosions[2], pv, 0.0, middle_or_badlands);
                self.add_surface_biome(c, t, h, self.far_inland_continentalness, self.erosions[2], pv, 0.0, plateau);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.near_inland_continentalness), self.erosions[3], pv, 0.0, middle);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), self.erosions[3], pv, 0.0, middle_or_badlands);
                if pv.max < 0 {
                    self.add_surface_biome(c, t, h, self.coast_continentalness, self.erosions[4], pv, 0.0, beach);
                    self.add_surface_biome(c, t, h, Parameter::span_params(self.near_inland_continentalness, self.far_inland_continentalness), self.erosions[4], pv, 0.0, middle);
                } else {
                    self.add_surface_biome(c, t, h, Parameter::span_params(self.coast_continentalness, self.far_inland_continentalness), self.erosions[4], pv, 0.0, middle);
                }
                self.add_surface_biome(c, t, h, self.coast_continentalness, self.erosions[5], pv, 0.0, shattered_coast);
                self.add_surface_biome(c, t, h, self.near_inland_continentalness, self.erosions[5], pv, 0.0, windswept);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), self.erosions[5], pv, 0.0, shattered);
                if pv.max < 0 {
                    self.add_surface_biome(c, t, h, self.coast_continentalness, self.erosions[6], pv, 0.0, beach);
                } else {
                    self.add_surface_biome(c, t, h, self.coast_continentalness, self.erosions[6], pv, 0.0, middle);
                }
                if i == 0 {
                    self.add_surface_biome(c, t, h, Parameter::span_params(self.near_inland_continentalness, self.far_inland_continentalness), self.erosions[6], pv, 0.0, middle);
                }
            }
        }
    }

    fn add_low_slice(&self, c: &mut impl FnMut(ParameterPoint, Biome), pv: Parameter) {
        self.add_surface_biome(c, self.full_range, self.full_range, self.coast_continentalness, Parameter::span_params(self.erosions[0], self.erosions[2]), pv, 0.0, STONY_SHORE);
        self.add_surface_biome(c, Parameter::span_params(self.temperatures[1], self.temperatures[2]), self.full_range, Parameter::span_params(self.near_inland_continentalness, self.far_inland_continentalness), self.erosions[6], pv, 0.0, SWAMP);
        self.add_surface_biome(c, Parameter::span_params(self.temperatures[3], self.temperatures[4]), self.full_range, Parameter::span_params(self.near_inland_continentalness, self.far_inland_continentalness), self.erosions[6], pv, 0.0, MANGROVE_SWAMP);

        for i in 0..self.temperatures.len() {
            let t = self.temperatures[i];
            for j in 0..self.humidities.len() {
                let h = self.humidities[j];
                let middle = self.pick_middle_biome(i, j, pv);
                let middle_or_badlands = self.pick_middle_biome_or_badlands_if_hot(i, j, pv);
                let middle_or_badlands_or_slope = self.pick_middle_biome_or_badlands_if_hot_or_slope_if_cold(i, j, pv);
                let beach = self.pick_beach_biome(i, j);
                let windswept = self.maybe_pick_windswept_savanna_biome(i, j, pv, middle);
                let shattered_coast = self.pick_shattered_coast_biome(i, j, pv);

                self.add_surface_biome(c, t, h, self.near_inland_continentalness, Parameter::span_params(self.erosions[0], self.erosions[1]), pv, 0.0, middle_or_badlands);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), Parameter::span_params(self.erosions[0], self.erosions[1]), pv, 0.0, middle_or_badlands_or_slope);
                self.add_surface_biome(c, t, h, self.near_inland_continentalness, Parameter::span_params(self.erosions[2], self.erosions[3]), pv, 0.0, middle);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), Parameter::span_params(self.erosions[2], self.erosions[3]), pv, 0.0, middle_or_badlands);
                self.add_surface_biome(c, t, h, self.coast_continentalness, Parameter::span_params(self.erosions[3], self.erosions[4]), pv, 0.0, beach);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.near_inland_continentalness, self.far_inland_continentalness), self.erosions[4], pv, 0.0, middle);
                self.add_surface_biome(c, t, h, self.coast_continentalness, self.erosions[5], pv, 0.0, shattered_coast);
                self.add_surface_biome(c, t, h, self.near_inland_continentalness, self.erosions[5], pv, 0.0, windswept);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), self.erosions[5], pv, 0.0, middle);
                self.add_surface_biome(c, t, h, self.coast_continentalness, self.erosions[6], pv, 0.0, beach);
                if i == 0 {
                    self.add_surface_biome(c, t, h, Parameter::span_params(self.near_inland_continentalness, self.far_inland_continentalness), self.erosions[6], pv, 0.0, middle);
                }
            }
        }
    }

    fn add_valleys(&self, c: &mut impl FnMut(ParameterPoint, Biome), pv: Parameter) {
        self.add_surface_biome(c, self.frozen_range, self.full_range, self.coast_continentalness, Parameter::span_params(self.erosions[0], self.erosions[1]), pv, 0.0, if pv.max < 0 { STONY_SHORE } else { FROZEN_RIVER });
        self.add_surface_biome(c, self.unfrozen_range, self.full_range, self.coast_continentalness, Parameter::span_params(self.erosions[0], self.erosions[1]), pv, 0.0, if pv.max < 0 { STONY_SHORE } else { RIVER });
        self.add_surface_biome(c, self.frozen_range, self.full_range, self.near_inland_continentalness, Parameter::span_params(self.erosions[0], self.erosions[1]), pv, 0.0, FROZEN_RIVER);
        self.add_surface_biome(c, self.unfrozen_range, self.full_range, self.near_inland_continentalness, Parameter::span_params(self.erosions[0], self.erosions[1]), pv, 0.0, RIVER);
        self.add_surface_biome(c, self.frozen_range, self.full_range, Parameter::span_params(self.coast_continentalness, self.far_inland_continentalness), Parameter::span_params(self.erosions[2], self.erosions[5]), pv, 0.0, FROZEN_RIVER);
        self.add_surface_biome(c, self.unfrozen_range, self.full_range, Parameter::span_params(self.coast_continentalness, self.far_inland_continentalness), Parameter::span_params(self.erosions[2], self.erosions[5]), pv, 0.0, RIVER);
        self.add_surface_biome(c, self.frozen_range, self.full_range, self.coast_continentalness, self.erosions[6], pv, 0.0, FROZEN_RIVER);
        self.add_surface_biome(c, self.unfrozen_range, self.full_range, self.coast_continentalness, self.erosions[6], pv, 0.0, RIVER);
        self.add_surface_biome(c, Parameter::span_params(self.temperatures[1], self.temperatures[2]), self.full_range, Parameter::span_params(self.inland_continentalness, self.far_inland_continentalness), self.erosions[6], pv, 0.0, SWAMP);
        self.add_surface_biome(c, Parameter::span_params(self.temperatures[3], self.temperatures[4]), self.full_range, Parameter::span_params(self.inland_continentalness, self.far_inland_continentalness), self.erosions[6], pv, 0.0, MANGROVE_SWAMP);
        self.add_surface_biome(c, self.frozen_range, self.full_range, Parameter::span_params(self.inland_continentalness, self.far_inland_continentalness), self.erosions[6], pv, 0.0, FROZEN_RIVER);

        for i in 0..self.temperatures.len() {
            let t = self.temperatures[i];
            for j in 0..self.humidities.len() {
                let h = self.humidities[j];
                let middle_or_badlands = self.pick_middle_biome_or_badlands_if_hot(i, j, pv);
                self.add_surface_biome(c, t, h, Parameter::span_params(self.mid_inland_continentalness, self.far_inland_continentalness), Parameter::span_params(self.erosions[0], self.erosions[1]), pv, 0.0, middle_or_badlands);
            }
        }
    }

    fn add_underground_biomes(&self, c: &mut impl FnMut(ParameterPoint, Biome)) {
        self.add_underground_biome(c, self.full_range, self.full_range, Parameter::span(0.8, 1.0), self.full_range, self.full_range, 0.0, DRIPSTONE_CAVES);
        self.add_underground_biome(c, self.full_range, Parameter::span(0.7, 1.0), self.full_range, self.full_range, self.full_range, 0.0, LUSH_CAVES);
        self.add_bottom_biome(c, self.full_range, self.full_range, self.full_range, Parameter::span_params(self.erosions[0], self.erosions[1]), self.full_range, 0.0, DEEP_DARK);
    }

    // ── pick helpers ────────────────────────────────────────────────

    fn pick_middle_biome(&self, i: usize, j: usize, pv: Parameter) -> Biome {
        if pv.max < 0 {
            self.middle_biomes[i][j]
        } else {
            self.middle_biomes_variant[i][j].unwrap_or(self.middle_biomes[i][j])
        }
    }

    fn pick_middle_biome_or_badlands_if_hot(&self, i: usize, j: usize, pv: Parameter) -> Biome {
        if i == 4 { self.pick_badlands_biome(j, pv) } else { self.pick_middle_biome(i, j, pv) }
    }

    fn pick_middle_biome_or_badlands_if_hot_or_slope_if_cold(&self, i: usize, j: usize, pv: Parameter) -> Biome {
        if i == 0 { self.pick_slope_biome(i, j, pv) } else { self.pick_middle_biome_or_badlands_if_hot(i, j, pv) }
    }

    fn maybe_pick_windswept_savanna_biome(&self, i: usize, j: usize, pv: Parameter, biome: Biome) -> Biome {
        if i > 1 && j < 4 && pv.max >= 0 { WINDSWEPT_SAVANNA } else { biome }
    }

    fn pick_shattered_coast_biome(&self, i: usize, j: usize, pv: Parameter) -> Biome {
        let biome = if pv.max >= 0 { self.pick_middle_biome(i, j, pv) } else { self.pick_beach_biome(i, j) };
        self.maybe_pick_windswept_savanna_biome(i, j, pv, biome)
    }

    fn pick_beach_biome(&self, i: usize, _j: usize) -> Biome {
        if i == 0 { SNOWY_BEACH } else if i == 4 { DESERT } else { BEACH }
    }

    fn pick_badlands_biome(&self, i: usize, pv: Parameter) -> Biome {
        if i < 2 {
            if pv.max < 0 { BADLANDS } else { ERODED_BADLANDS }
        } else if i < 3 {
            BADLANDS
        } else {
            WOODED_BADLANDS
        }
    }

    fn pick_plateau_biome(&self, i: usize, j: usize, pv: Parameter) -> Biome {
        if pv.max >= 0 {
            if let Some(v) = self.plateau_biomes_variant[i][j] {
                return v;
            }
        }
        self.plateau_biomes[i][j]
    }

    fn pick_peak_biome(&self, i: usize, j: usize, pv: Parameter) -> Biome {
        if i <= 2 {
            if pv.max < 0 { JAGGED_PEAKS } else { FROZEN_PEAKS }
        } else if i == 3 {
            STONY_PEAKS
        } else {
            self.pick_badlands_biome(j, pv)
        }
    }

    fn pick_slope_biome(&self, i: usize, j: usize, pv: Parameter) -> Biome {
        if i >= 3 { self.pick_plateau_biome(i, j, pv) } else if j <= 1 { SNOWY_SLOPES } else { GROVE }
    }

    fn pick_shattered_biome(&self, i: usize, j: usize, pv: Parameter) -> Biome {
        self.shattered_biomes[i][j].unwrap_or_else(|| self.pick_middle_biome(i, j, pv))
    }

    // ── emitters ────────────────────────────────────────────────────

    /// `addSurfaceBiome` — emits two points at depth 0.0 and 1.0.
    fn add_surface_biome(
        &self,
        c: &mut impl FnMut(ParameterPoint, Biome),
        t: Parameter,
        h: Parameter,
        cont: Parameter,
        e: Parameter,
        pv: Parameter,
        offset: f32,
        biome: Biome,
    ) {
        c(parameters(t, h, cont, e, Parameter::point(0.0), pv, offset), biome);
        c(parameters(t, h, cont, e, Parameter::point(1.0), pv, offset), biome);
    }

    /// `addUndergroundBiome` — one point at depth span(0.2, 0.9).
    fn add_underground_biome(
        &self,
        c: &mut impl FnMut(ParameterPoint, Biome),
        t: Parameter,
        h: Parameter,
        cont: Parameter,
        e: Parameter,
        pv: Parameter,
        offset: f32,
        biome: Biome,
    ) {
        c(parameters(t, h, cont, e, Parameter::span(0.2, 0.9), pv, offset), biome);
    }

    /// `addBottomBiome` — one point at depth point(1.1).
    fn add_bottom_biome(
        &self,
        c: &mut impl FnMut(ParameterPoint, Biome),
        t: Parameter,
        h: Parameter,
        cont: Parameter,
        e: Parameter,
        pv: Parameter,
        offset: f32,
        biome: Biome,
    ) {
        c(parameters(t, h, cont, e, Parameter::point(1.1), pv, offset), biome);
    }
}

/// `MultiNoiseBiomeSourceParameterList.Preset.NETHER` — the 5 Nether biome
/// parameter points, hardcoded in the Java source.
pub struct NetherBiomeBuilder;

impl NetherBiomeBuilder {
    pub fn build() -> ParameterList {
        ParameterList::new(vec![
            (parameters(Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), 0.0), NETHER_WASTES),
            (parameters(Parameter::point(0.0), Parameter::point(-0.5), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), 0.0), SOUL_SAND_VALLEY),
            (parameters(Parameter::point(0.4), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), 0.0), CRIMSON_FOREST),
            (parameters(Parameter::point(0.0), Parameter::point(0.5), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), 0.375), WARPED_FOREST),
            (parameters(Parameter::point(-0.5), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), Parameter::point(0.0), 0.175), BASALT_DELTAS),
        ])
    }
}

/// `TheEndBiomeSource` — selects End biomes based on distance from center
/// and the erosion noise (end_islands density function).
pub struct TheEndBiomeSource {
    erosion: DfRef,
}

impl TheEndBiomeSource {
    pub fn new(erosion: DfRef) -> Self {
        Self { erosion }
    }

    /// `TheEndBiomeSource.getNoiseBiome(i, j, k, sampler)`.
    /// `i, j, k` are quart (biome-cell) coordinates.
    pub fn get_noise_biome(&self, i: i32, j: i32, k: i32) -> &'static str {
        let l = i << 2; // QuartPos.toBlock
        let j1 = k << 2;
        let k1 = l >> 4; // SectionPos.blockToSectionCoord
        let l1 = j1 >> 4;

        // Within 64 chunks of center → the_end.
        if (k1 as i64) * (k1 as i64) + (l1 as i64) * (l1 as i64) <= 4096 {
            return THE_END;
        }

        // Sample erosion at (chunkX*2+1)*8, y, (chunkZ*2+1)*8.
        let i2 = (k1 * 2 + 1) * 8;
        let j2 = (l1 * 2 + 1) * 8;
        let ctx = crate::density::DensityContext::new(i2, j << 2, j2);
        let d0 = self.erosion.compute(&ctx);

        if d0 > 0.25 {
            END_HIGHLANDS
        } else if d0 >= -0.0625 {
            END_MIDLANDS
        } else if d0 < -0.21875 {
            SMALL_END_ISLANDS
        } else {
            END_BARRENS
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worldgen_data::WorldgenData;

    /// Golden path: the parameter table must have exactly the same number of
    /// points as the game's `OverworldBiomeBuilder` (verified against the Java
    /// reference `tests/parity/McBiome.java`).
    #[test]
    fn table_size_matches_java() {
        let list = OverworldBiomeBuilder::new().build();
        assert_eq!(list.values().len(), 7593, "parameter-point count must match the game");
    }

    /// Bit-exact check of the whole biome pipeline (climate sampling → f32
    /// quantization → nearest-parameter-point search) against the Java
    /// reference. The golden file lists, for a wide grid of biome cells at
    /// three depths, the six quantized climate values and the resolved biome.
    #[test]
    fn golden_biomes_vs_java() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/parity/golden_biomes.txt");
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("missing golden file {path} (regenerate with `java McBiome`): {e}"));

        let mut data = WorldgenData::new(12345);
        let router = data.load_router("overworld");
        let sampler = Sampler::new(
            router.temperature.clone(),
            router.vegetation.clone(),
            router.continents.clone(),
            router.erosion.clone(),
            router.depth.clone(),
            router.ridges.clone(),
        );
        let source = MultiNoiseBiomeSource::overworld();

        let mut checked = 0usize;
        for line in text.lines() {
            let (key, val) = line.split_once('=').expect("key=value line");
            if key == "table_size" {
                assert_eq!(val.parse::<usize>().unwrap(), source.parameters().values().len());
                continue;
            }
            let (kind, coords) = key.split_once('_').expect("kind_i_j_k");
            // coords = "i_j_k" — split from the right to tolerate negative i/k.
            let mut it = coords.rsplit('_');
            let k: i32 = it.next().unwrap().parse().unwrap();
            let j: i32 = it.next().unwrap().parse().unwrap();
            let i: i32 = it.next().unwrap().parse().unwrap();
            match kind {
                "climate" => {
                    let tp = sampler.sample(i, j, k);
                    let got = [tp.temperature, tp.humidity, tp.continentalness, tp.erosion, tp.depth, tp.weirdness];
                    let exp: Vec<i64> = val.split(',').map(|s| s.parse().unwrap()).collect();
                    assert_eq!(got.as_slice(), exp.as_slice(), "climate @ cell ({i},{j},{k})");
                }
                "biome" => {
                    let got = source.get_noise_biome(i, j, k, &sampler);
                    assert_eq!(got, val, "biome @ cell ({i},{j},{k})");
                    checked += 1;
                }
                _ => panic!("unknown golden line kind: {kind}"),
            }
        }
        assert_eq!(checked, 867, "expected 867 biome samples in golden file");
    }
}
