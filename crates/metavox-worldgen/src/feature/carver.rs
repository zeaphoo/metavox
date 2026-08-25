//! World carvers — 1:1 port of `net.minecraft.world.level.levelgen.carver`.
//!
//! Caves and canyons are carved into a chunk by carvers that *originate* from
//! any of the 17×17 chunks around it. Each origin chunk contributes its biome
//! (→ carver list), a seeded RNG (`setLargeFeatureSeed(seed + carverIndex,
//! originCX, originCZ)`), and a start position inside itself; the carver then
//! writes only into the central chunk. Carving is therefore a pure function of
//! `(cx, cz, seed)` — the origin chunks' terrain is never read, only their
//! biomes.
//!
//! Two RNG streams are used (see `random::CarverRng`):
//! - the *parent* loop (`carve`, `isStartChunk`, radius/angle draws) uses
//!   [`WorldgenRandom`] (Java-Random style bits);
//! - the *tunnel* sub-loops (`createTunnel`, `doCarve`) use a raw
//!   [`XoroshiroRandomSource`] built from `RandomSource.create(seed)`.
//!
//! The carve state (air / water / lava) for each removed block comes from the
//! [`NoiseBasedAquifer`], exactly as in `WorldCarver.getCarveState`.

use std::collections::HashSet;
use std::collections::HashMap;
use std::path::Path;

use metavox_core::block::BlockId;
use serde_json::Value;

use crate::aquifer::NoiseBasedAquifer;
use crate::blocks;
use crate::feature::data::overworld_biome_order;
use crate::feature::placement::{FloatProvider, HeightProvider, VerticalAnchor};
use crate::noise::{fast_cos, fast_sin, floor};
use crate::random::{CarverRng, WorldgenRandom, XoroshiroRandomSource};
use crate::surface::ColumnBuffer;
use crate::worldgen_data::DEFAULT_DATA_DIR;
use crate::{MIN_Y, WORLD_HEIGHT};

/// `WorldCarver.getRange()`.
const RANGE: i32 = 4;
/// `CaveWorldCarver.getCaveBound()`.
const CAVE_BOUND: i32 = 15;
/// `CaveWorldCarver.getYScale()`.
const CAVE_Y_SCALE: f64 = 1.0;
/// Top Y margin left uncarved when not upgrading (`isUpgrading() ? 0 : 7`).
const TOP_MARGIN: i32 = 7;

/// The `#minecraft:overworld_carver_replaceables` tag expanded to metavox IDs.
/// Blocks we don't model (granite, tuff, moss, suspicious sand/gravel, raw ore
/// blocks, …) are simply absent — they never occur in metavox terrain.
const CARVER_REPLACEABLE: &[BlockId] = &[
    blocks::STONE,
    blocks::DIRT,
    blocks::GRASS_BLOCK,
    blocks::WATER,
    blocks::SAND,
    blocks::GRAVEL,
    blocks::CALCITE,
    blocks::COARSE_DIRT,
    blocks::DEEPSLATE,
    blocks::MUD,
    blocks::MYCELIUM,
    blocks::ORANGE_TERRACOTTA,
    blocks::PACKED_ICE,
    blocks::PODZOL,
    blocks::POWDER_SNOW,
    blocks::RED_SAND,
    blocks::RED_SANDSTONE,
    blocks::SANDSTONE,
    blocks::SNOW_BLOCK,
    blocks::TERRACOTTA,
    blocks::WHITE_TERRACOTTA,
    blocks::YELLOW_TERRACOTTA,
    blocks::BROWN_TERRACOTTA,
    blocks::RED_TERRACOTTA,
    blocks::LIGHT_GRAY_TERRACOTTA,
    blocks::IRON_ORE,
    blocks::DEEPSLATE_IRON_ORE,
    blocks::COPPER_ORE,
    blocks::DEEPSLATE_COPPER_ORE,
];

/// `WorldCarver.canReplaceBlock` for the overworld carver-replaceables tag.
#[inline]
fn is_carver_replaceable(id: BlockId) -> bool {
    CARVER_REPLACEABLE.contains(&id)
}

// ── Configuration ─────────────────────────────────────────────────────

/// `CaveCarverConfiguration`.
#[derive(Clone, Debug)]
pub struct CaveConfig {
    pub probability: f32,
    pub y: HeightProvider,
    pub y_scale: FloatProvider,
    pub lava_level: VerticalAnchor,
    pub horizontal_radius_multiplier: FloatProvider,
    pub vertical_radius_multiplier: FloatProvider,
    pub floor_level: FloatProvider,
}

/// `CanyonCarverConfiguration.CanyonShapeConfiguration`.
#[derive(Clone, Debug)]
pub struct CanyonShapeConfig {
    pub distance_factor: FloatProvider,
    pub thickness: FloatProvider,
    pub width_smoothness: i32,
    pub horizontal_radius_factor: FloatProvider,
    pub vertical_radius_default_factor: f32,
    pub vertical_radius_center_factor: f32,
}

/// `CanyonCarverConfiguration`.
#[derive(Clone, Debug)]
pub struct CanyonConfig {
    pub probability: f32,
    pub y: HeightProvider,
    pub y_scale: FloatProvider,
    pub lava_level: VerticalAnchor,
    pub vertical_rotation: FloatProvider,
    pub shape: CanyonShapeConfig,
}

/// `ConfiguredWorldCarver` — a carver type bound to its config.
#[derive(Clone, Debug)]
pub enum ConfiguredCarver {
    Cave(CaveConfig),
    Canyon(CanyonConfig),
}

impl ConfiguredCarver {
    /// `ConfiguredWorldCarver.isStartChunk`.
    pub fn is_start_chunk(&self, rng: &mut WorldgenRandom) -> bool {
        let probability = match self {
            Self::Cave(c) => c.probability,
            Self::Canyon(c) => c.probability,
        };
        rng.next_float() <= probability
    }
}

// ── Config loading ────────────────────────────────────────────────────

/// `FloatProvider.CODEC` — a bare number (constant) or a `{ type, ... }` object.
fn parse_float_provider(v: &Value) -> Option<FloatProvider> {
    match v {
        Value::Number(n) => Some(FloatProvider::Constant(n.as_f64()? as f32)),
        Value::Object(_) => match v["type"].as_str()? {
            "minecraft:constant" => Some(FloatProvider::Constant(v["value"].as_f64()? as f32)),
            "minecraft:uniform" => Some(FloatProvider::Uniform {
                min_inclusive: v["min_inclusive"].as_f64()? as f32,
                max_exclusive: v["max_exclusive"].as_f64()? as f32,
            }),
            "minecraft:trapezoid" => Some(FloatProvider::Trapezoid {
                min: v["min"].as_f64()? as f32,
                max: v["max"].as_f64()? as f32,
                plateau: v["plateau"].as_f64().unwrap_or(0.0) as f32,
            }),
            _ => None,
        },
        _ => None,
    }
}

/// `VerticalAnchor.CODEC` — one of `absolute`, `above_bottom`, `below_top`.
fn parse_vertical_anchor(v: &Value) -> Option<VerticalAnchor> {
    if let Some(y) = v["absolute"].as_i64() {
        return Some(VerticalAnchor::Absolute(y as i32));
    }
    if let Some(o) = v["above_bottom"].as_i64() {
        return Some(VerticalAnchor::AboveBottom(o as i32));
    }
    if let Some(o) = v["below_top"].as_i64() {
        return Some(VerticalAnchor::BelowTop(o as i32));
    }
    None
}

/// `HeightProvider.CODEC` — a bare anchor (constant) or a `{ type, ... }` object.
fn parse_height_provider(v: &Value) -> Option<HeightProvider> {
    match v {
        Value::Object(_) if v["type"].as_str().is_none() => {
            Some(HeightProvider::Constant(parse_vertical_anchor(v)?))
        }
        Value::Object(_) => match v["type"].as_str()? {
            "minecraft:constant" => Some(HeightProvider::Constant(parse_vertical_anchor(&v["value"])?)),
            "minecraft:uniform" => Some(HeightProvider::Uniform {
                min_inclusive: parse_vertical_anchor(&v["min_inclusive"])?,
                max_inclusive: parse_vertical_anchor(&v["max_inclusive"])?,
            }),
            "minecraft:trapezoid" => Some(HeightProvider::Trapezoid {
                min_inclusive: parse_vertical_anchor(&v["min_inclusive"])?,
                max_inclusive: parse_vertical_anchor(&v["max_inclusive"])?,
                plateau: v["plateau"].as_i64().unwrap_or(0) as i32,
            }),
            _ => None,
        },
        _ => None,
    }
}

/// Parse the shared `CarverConfiguration` fields plus the cave-specific ones.
fn parse_cave_config(config: &Value) -> Option<CaveConfig> {
    Some(CaveConfig {
        probability: config["probability"].as_f64()? as f32,
        y: parse_height_provider(&config["y"])?,
        y_scale: parse_float_provider(&config["yScale"])?,
        lava_level: parse_vertical_anchor(&config["lava_level"])?,
        horizontal_radius_multiplier: parse_float_provider(&config["horizontal_radius_multiplier"])?,
        vertical_radius_multiplier: parse_float_provider(&config["vertical_radius_multiplier"])?,
        floor_level: parse_float_provider(&config["floor_level"])?,
    })
}

/// Parse the canyon-specific configuration (shared fields + `shape`).
fn parse_canyon_config(config: &Value) -> Option<CanyonConfig> {
    let shape = &config["shape"];
    Some(CanyonConfig {
        probability: config["probability"].as_f64()? as f32,
        y: parse_height_provider(&config["y"])?,
        y_scale: parse_float_provider(&config["yScale"])?,
        lava_level: parse_vertical_anchor(&config["lava_level"])?,
        vertical_rotation: parse_float_provider(&config["vertical_rotation"])?,
        shape: CanyonShapeConfig {
            distance_factor: parse_float_provider(&shape["distance_factor"])?,
            thickness: parse_float_provider(&shape["thickness"])?,
            width_smoothness: shape["width_smoothness"].as_i64()? as i32,
            horizontal_radius_factor: parse_float_provider(&shape["horizontal_radius_factor"])?,
            vertical_radius_default_factor: shape["vertical_radius_default_factor"].as_f64()? as f32,
            vertical_radius_center_factor: shape["vertical_radius_center_factor"].as_f64()? as f32,
        },
    })
}

/// Parse a `configured_carver/<name>.json` file into a [`ConfiguredCarver`].
fn parse_configured_carver(v: &Value) -> Option<ConfiguredCarver> {
    let config = &v["config"];
    match v["type"].as_str()? {
        "minecraft:cave" => Some(ConfiguredCarver::Cave(parse_cave_config(config)?)),
        "minecraft:canyon" => Some(ConfiguredCarver::Canyon(parse_canyon_config(config)?)),
        _ => None,
    }
}

fn read_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("invalid JSON {}: {e}", path.display()))
}

/// The loaded carver set: the configured carvers plus, for each overworld
/// biome, the indices (into `carvers`) of the carvers it runs — mirroring
/// `BiomeGenerationSettings.getCarvers()`.
pub struct CarverData {
    pub carvers: Vec<ConfiguredCarver>,
    biome_carvers: HashMap<&'static str, Vec<usize>>,
}

impl CarverData {
    /// Load the overworld carver set from a vanilla `worldgen` data directory.
    pub fn load(data_dir: &Path) -> Self {
        // The three overworld configured carvers, in registry order.
        let names = ["cave", "cave_extra_underground", "canyon"];
        let mut carvers = Vec::new();
        let mut index_by_name: HashMap<String, usize> = HashMap::new();
        for name in &names {
            let v = read_json(&data_dir.join("configured_carver").join(format!("{name}.json")));
            let carver = parse_configured_carver(&v)
                .unwrap_or_else(|| panic!("unsupported configured carver {name}"));
            index_by_name.insert(name.to_string(), carvers.len());
            carvers.push(carver);
        }

        // Each overworld biome's `carvers` list, mapped to indices.
        let mut biome_carvers: HashMap<&'static str, Vec<usize>> = HashMap::new();
        for biome in overworld_biome_order() {
            let v = read_json(&data_dir.join("biome").join(format!("{biome}.json")));
            let mut indices = Vec::new();
            match &v["carvers"] {
                Value::Array(arr) => {
                    for c in arr {
                        if let Some(n) = c.as_str() {
                            let key = n.strip_prefix("minecraft:").unwrap_or(n);
                            if let Some(&ci) = index_by_name.get(key) {
                                indices.push(ci);
                            }
                        }
                    }
                }
                Value::String(s) => {
                    let key = s.strip_prefix("minecraft:").unwrap_or(s);
                    if let Some(&ci) = index_by_name.get(key) {
                        indices.push(ci);
                    }
                }
                _ => {}
            }
            biome_carvers.insert(biome, indices);
        }

        Self { carvers, biome_carvers }
    }

    /// Load using the default vanilla data directory.
    pub fn from_default() -> Self {
        Self::load(Path::new(DEFAULT_DATA_DIR))
    }

    /// The carver indices a biome runs (`BiomeGenerationSettings.getCarvers()`).
    pub fn carvers_for_biome(&self, biome: &str) -> &[usize] {
        self.biome_carvers.get(biome).map(|v| v.as_slice()).unwrap_or(&[])
    }
}

// ── Carve-skip checkers ───────────────────────────────────────────────

/// The per-carver "should this block be skipped" predicate passed to
/// `carveEllipsoid` (a `WorldCarver.CarveSkipChecker`).
enum Skip<'a> {
    Cave { floor_level: f64 },
    Canyon { width_factors: &'a [f32] },
}

impl Skip<'_> {
    #[inline]
    fn should_skip(&self, d8: f64, d10: f64, d9: f64, y: i32) -> bool {
        match self {
            Self::Cave { floor_level } => cave_should_skip(d8, d10, d9, *floor_level),
            Self::Canyon { width_factors } => canyon_should_skip(width_factors, d8, d10, d9, y),
        }
    }
}

/// `CaveWorldCarver.shouldSkip`.
#[inline]
fn cave_should_skip(d0: f64, d1: f64, d2: f64, floor_level: f64) -> bool {
    if d1 <= floor_level {
        true
    } else {
        d0 * d0 + d1 * d1 + d2 * d2 >= 1.0
    }
}

/// `CanyonWorldCarver.shouldSkip`.
#[inline]
fn canyon_should_skip(afloat: &[f32], d0: f64, d1: f64, d2: f64, y: i32) -> bool {
    let j = (y - MIN_Y) as usize;
    (d0 * d0 + d2 * d2) * afloat[j - 1] as f64 + d1 * d1 / 6.0 >= 1.0
}

// ── Core carving ──────────────────────────────────────────────────────

/// `WorldCarver.carveEllipsoid`.
///
/// Carves an ellipsoid centered at `(d0, d1, d2)` with horizontal radius `d3`
/// and vertical radius `d4` into the central chunk `(center_cx, center_cz)`.
/// Returns whether any block was actually carved.
#[allow(clippy::too_many_arguments)]
fn carve_ellipsoid(
    col: &mut ColumnBuffer,
    aquifer: &mut NoiseBasedAquifer,
    mask: &mut HashSet<(i32, i32, i32)>,
    lava_level_y: i32,
    center_cx: i32,
    center_cz: i32,
    d0: f64,
    d1: f64,
    d2: f64,
    d3: f64,
    d4: f64,
    skip: &Skip<'_>,
) -> bool {
    let mid_x = (center_cx * 16 + 8) as f64;
    let mid_z = (center_cz * 16 + 8) as f64;
    let d7 = 16.0 + d3 * 2.0;
    if !((d0 - mid_x).abs() <= d7 && (d2 - mid_z).abs() <= d7) {
        return false;
    }

    let min_x = center_cx * 16;
    let min_z = center_cz * 16;
    let k = (floor(d0 - d3) - min_x - 1).max(0);
    let l = (floor(d0 + d3) - min_x).min(15);
    let i1 = (floor(d1 - d4) - 1).max(MIN_Y + 1);
    let k1 = (floor(d1 + d4) + 1).min(MIN_Y + WORLD_HEIGHT - 1 - TOP_MARGIN);
    let l1 = (floor(d2 - d3) - min_z - 1).max(0);
    let i2 = (floor(d2 + d3) - min_z).min(15);

    let mut flag = false;
    for j2 in k..=l {
        let k2 = min_x + j2;
        let d8 = (k2 as f64 + 0.5 - d0) / d3;
        for l2 in l1..=i2 {
            let i3 = min_z + l2;
            let d9 = (i3 as f64 + 0.5 - d2) / d3;
            if d8 * d8 + d9 * d9 < 1.0 {
                // `MutableBoolean` — whether grass/mycelium was hit in this column.
                let mut surface: Option<BlockId> = None;
                let mut j3 = k1;
                while j3 > i1 {
                    let d10 = (j3 as f64 - 0.5 - d1) / d4;
                    if !skip.should_skip(d8, d10, d9, j3) && !mask.contains(&(j2, j3, l2)) {
                        mask.insert((j2, j3, l2));
                        flag |= carve_block(col, aquifer, lava_level_y, k2, j3, i3, &mut surface);
                    }
                    j3 -= 1;
                }
            }
        }
    }
    flag
}

/// `WorldCarver.carveBlock`.
///
/// Replaces the block at `(x, y, z)` with its carve state (air/water/lava from
/// the aquifer, or lava below `lava_level_y`). When a grass/mycelium block has
/// been seen in this column, exposed dirt below is turned back into that top
/// material (an approximation of `CarvingContext.topMaterial`, which is exact
/// in practice because grass/mycelium only occur where they *are* the top
/// material).
fn carve_block(
    col: &mut ColumnBuffer,
    aquifer: &mut NoiseBasedAquifer,
    lava_level_y: i32,
    x: i32,
    y: i32,
    z: i32,
    surface: &mut Option<BlockId>,
) -> bool {
    let lx = (x & 15) as usize;
    let lz = (z & 15) as usize;
    let blockstate = col.get(lx, lz, y);
    if blockstate == blocks::GRASS_BLOCK || blockstate == blocks::MYCELIUM {
        *surface = Some(blockstate);
    }
    if !is_carver_replaceable(blockstate) {
        return false;
    }
    // `getCarveState`.
    let carve_state = if y <= lava_level_y {
        Some(blocks::LAVA)
    } else {
        aquifer.compute_substance(x, y, z, 0.0)
    };
    let new_block = match carve_state {
        Some(b) => b,
        None => return false,
    };
    col.set(lx, lz, y, new_block);
    if let Some(top) = *surface {
        if y - 1 >= col.min_y && col.get(lx, lz, y - 1) == blocks::DIRT {
            col.set(lx, lz, y - 1, top);
        }
    }
    true
}

/// `WorldCarver.canReach`. `(x, z)` is the current tunnel position, `step` the
/// current index and `end` the tunnel's end index.
#[inline]
fn can_reach(mid_x: f64, mid_z: f64, x: f64, z: f64, step: i32, end: i32, thickness: f32) -> bool {
    let d4 = x - mid_x;
    let d5 = z - mid_z;
    let d6 = (end - step) as f64;
    let d7 = (thickness + 2.0 + 16.0) as f64;
    d4 * d4 + d5 * d5 - d6 * d6 <= d7 * d7
}

// ── Cave carver ───────────────────────────────────────────────────────

/// `CaveWorldCarver.getThickness`.
fn get_thickness(rng: &mut impl CarverRng) -> f32 {
    let mut f = rng.draw_float() * 2.0 + rng.draw_float();
    if rng.draw_int_bounded(10) == 0 {
        f *= rng.draw_float() * rng.draw_float() * 3.0 + 1.0;
    }
    f
}

/// `CaveWorldCarver.createRoom`.
#[allow(clippy::too_many_arguments)]
fn create_room(
    col: &mut ColumnBuffer,
    aquifer: &mut NoiseBasedAquifer,
    mask: &mut HashSet<(i32, i32, i32)>,
    lava_level_y: i32,
    center_cx: i32,
    center_cz: i32,
    d0: f64,
    d1: f64,
    d2: f64,
    f: f32,
    d3: f64,
    skip: &Skip<'_>,
) {
    let d4 = 1.5 + (fast_sin(1.5707963705062866) * f) as f64;
    let d5 = d4 * d3;
    carve_ellipsoid(col, aquifer, mask, lava_level_y, center_cx, center_cz, d0 + 1.0, d1, d2, d4, d5, skip);
}

/// `CaveWorldCarver.createTunnel`.
///
/// `f` = thickness, `f1` = horizontal angle, `f2` = vertical angle, `d5` =
/// yScale. The tunnel RNG is a fresh raw [`XoroshiroRandomSource`] from `seed`.
#[allow(clippy::too_many_arguments)]
fn create_tunnel(
    col: &mut ColumnBuffer,
    aquifer: &mut NoiseBasedAquifer,
    mask: &mut HashSet<(i32, i32, i32)>,
    lava_level_y: i32,
    center_cx: i32,
    center_cz: i32,
    seed: i64,
    mut d0: f64,
    mut d1: f64,
    mut d2: f64,
    d3: f64,
    d4: f64,
    f: f32,
    mut f1: f32,
    mut f2: f32,
    j: i32,
    k: i32,
    d5: f64,
    skip: &Skip<'_>,
) {
    let mut trng = XoroshiroRandomSource::new(seed);
    let l = trng.draw_int_bounded(k / 2) + k / 4;
    let flag = trng.draw_int_bounded(6) == 0;
    let mut f3 = 0.0f32;
    let mut f4 = 0.0f32;
    let mid_x = (center_cx * 16 + 8) as f64;
    let mid_z = (center_cz * 16 + 8) as f64;

    let mut i1 = j;
    while i1 < k {
        let d6 = 1.5 + (fast_sin((std::f32::consts::PI * i1 as f32 / k as f32) as f64) * f) as f64;
        let d7 = d6 * d5;
        let f5 = fast_cos(f2 as f64);
        d0 += (fast_cos(f1 as f64) * f5) as f64;
        d1 += fast_sin(f2 as f64) as f64;
        d2 += (fast_sin(f1 as f64) * f5) as f64;
        f2 *= if flag { 0.92 } else { 0.7 };
        f2 += f4 * 0.1;
        f1 += f3 * 0.1;
        f4 *= 0.9;
        f3 *= 0.75;
        f4 += (trng.draw_float() - trng.draw_float()) * trng.draw_float() * 2.0;
        f3 += (trng.draw_float() - trng.draw_float()) * trng.draw_float() * 4.0;

        if i1 == l && f > 1.0 {
            // Branch into two sub-tunnels. Argument draw order matches Java:
            // seed then thickness for each call, first recursion fully between.
            let seed_a = trng.draw_long();
            let thick_a = trng.draw_float() * 0.5 + 0.5;
            create_tunnel(
                col, aquifer, mask, lava_level_y, center_cx, center_cz, seed_a, d0, d1, d2,
                d3, d4, thick_a, f1 - 1.5707964, f2 / 3.0, i1, k, 1.0, skip,
            );
            let seed_b = trng.draw_long();
            let thick_b = trng.draw_float() * 0.5 + 0.5;
            create_tunnel(
                col, aquifer, mask, lava_level_y, center_cx, center_cz, seed_b, d0, d1, d2,
                d3, d4, thick_b, f1 + 1.5707964, f2 / 3.0, i1, k, 1.0, skip,
            );
            return;
        }

        if trng.draw_int_bounded(4) != 0 {
            if !can_reach(mid_x, mid_z, d0, d2, i1, k, f) {
                return;
            }
            carve_ellipsoid(col, aquifer, mask, lava_level_y, center_cx, center_cz, d0, d1, d2, d6 * d3, d7 * d4, skip);
        }
        i1 += 1;
    }
}

/// `CaveWorldCarver.carve`.
fn carve_cave(
    col: &mut ColumnBuffer,
    aquifer: &mut NoiseBasedAquifer,
    mask: &mut HashSet<(i32, i32, i32)>,
    rng: &mut WorldgenRandom,
    config: &CaveConfig,
    origin_cx: i32,
    origin_cz: i32,
    center_cx: i32,
    center_cz: i32,
) {
    let lava_level_y = config.lava_level.resolve_y();
    let i = (RANGE * 2 - 1) * 16;
    let a = rng.next_int_bounded(CAVE_BOUND);
    let b = rng.next_int_bounded(a + 1);
    let j = rng.next_int_bounded(b + 1);

    for _ in 0..j {
        let d0 = (origin_cx * 16 + rng.next_int_bounded(16)) as f64;
        let d1 = config.y.sample(rng) as f64;
        let d2 = (origin_cz * 16 + rng.next_int_bounded(16)) as f64;
        let d3 = config.horizontal_radius_multiplier.sample(rng) as f64;
        let d4 = config.vertical_radius_multiplier.sample(rng) as f64;
        let d5 = config.floor_level.sample(rng) as f64;
        let skip = Skip::Cave { floor_level: d5 };
        let mut l = 1;

        if rng.next_int_bounded(4) == 0 {
            let d6 = config.y_scale.sample(rng) as f64;
            let f = 1.0 + rng.next_float() * 6.0;
            create_room(col, aquifer, mask, lava_level_y, center_cx, center_cz, d0, d1, d2, f, d6, &skip);
            l += rng.next_int_bounded(4);
        }

        for _ in 0..l {
            let f1 = rng.next_float() * 6.2831855;
            let f = (rng.next_float() - 0.5) / 4.0;
            let f2 = get_thickness(rng);
            let j1 = i - rng.next_int_bounded(i / 4);
            create_tunnel(
                col, aquifer, mask, lava_level_y, center_cx, center_cz, rng.next_long(),
                d0, d1, d2, d3, d4, f2, f1, f, 0, j1, CAVE_Y_SCALE, &skip,
            );
        }
    }
}

// ── Canyon carver ─────────────────────────────────────────────────────

/// `CanyonWorldCarver.initWidthFactors` — a `WORLD_HEIGHT`-long table of
/// squared width factors.
fn init_width_factors(rng: &mut impl CarverRng, width_smoothness: i32) -> Vec<f32> {
    let mut afloat = vec![0.0f32; WORLD_HEIGHT as usize];
    let mut f = 1.0f32;
    for j in 0..WORLD_HEIGHT as usize {
        if j == 0 || rng.draw_int_bounded(width_smoothness) == 0 {
            f = 1.0 + rng.draw_float() * rng.draw_float();
        }
        afloat[j] = f * f;
    }
    afloat
}

/// `CanyonWorldCarver.updateVerticalRadius`.
fn update_vertical_radius(
    shape: &CanyonShapeConfig,
    rng: &mut impl CarverRng,
    d0: f64,
    k: f32,
    l: f32,
) -> f64 {
    let f2 = 1.0 - (0.5 - l / k).abs() * 2.0;
    let f3 = shape.vertical_radius_default_factor + shape.vertical_radius_center_factor * f2;
    // `Mth.randomBetween(rng, 0.75, 1.0)`.
    f3 as f64 * d0 * (0.75 + rng.draw_float() * 0.25) as f64
}

/// `CanyonWorldCarver.doCarve`.
#[allow(clippy::too_many_arguments)]
fn do_carve(
    col: &mut ColumnBuffer,
    aquifer: &mut NoiseBasedAquifer,
    mask: &mut HashSet<(i32, i32, i32)>,
    lava_level_y: i32,
    center_cx: i32,
    center_cz: i32,
    seed: i64,
    mut d0: f64,
    mut d1: f64,
    mut d2: f64,
    f: f32,
    mut f1: f32,
    mut f2: f32,
    j: i32,
    k: i32,
    d3: f64,
    shape: &CanyonShapeConfig,
) {
    let mut trng = XoroshiroRandomSource::new(seed);
    let afloat = init_width_factors(&mut trng, shape.width_smoothness);
    let skip = Skip::Canyon { width_factors: &afloat };
    let mut f3 = 0.0f32;
    let mut f4 = 0.0f32;
    let mid_x = (center_cx * 16 + 8) as f64;
    let mid_z = (center_cz * 16 + 8) as f64;

    let mut l = j;
    while l < k {
        let mut d4 = 1.5 + (fast_sin((l as f32 * std::f32::consts::PI / k as f32) as f64) * f) as f64;
        let mut d5 = d4 * d3;
        d4 *= shape.horizontal_radius_factor.sample(&mut trng) as f64;
        d5 = update_vertical_radius(shape, &mut trng, d5, k as f32, l as f32);
        let f5 = fast_cos(f2 as f64);
        let f6 = fast_sin(f2 as f64);
        d0 += (fast_cos(f1 as f64) * f5) as f64;
        d1 += f6 as f64;
        d2 += (fast_sin(f1 as f64) * f5) as f64;
        f2 *= 0.7;
        f2 += f4 * 0.05;
        f1 += f3 * 0.05;
        f4 *= 0.8;
        f3 *= 0.5;
        f4 += (trng.draw_float() - trng.draw_float()) * trng.draw_float() * 2.0;
        f3 += (trng.draw_float() - trng.draw_float()) * trng.draw_float() * 4.0;

        if trng.draw_int_bounded(4) != 0 {
            if !can_reach(mid_x, mid_z, d0, d2, l, k, f) {
                return;
            }
            carve_ellipsoid(col, aquifer, mask, lava_level_y, center_cx, center_cz, d0, d1, d2, d4, d5, &skip);
        }
        l += 1;
    }
}

/// `CanyonWorldCarver.carve`.
fn carve_canyon(
    col: &mut ColumnBuffer,
    aquifer: &mut NoiseBasedAquifer,
    mask: &mut HashSet<(i32, i32, i32)>,
    rng: &mut WorldgenRandom,
    config: &CanyonConfig,
    origin_cx: i32,
    origin_cz: i32,
    center_cx: i32,
    center_cz: i32,
) {
    let lava_level_y = config.lava_level.resolve_y();
    let i = (RANGE * 2 - 1) * 16;
    let d0 = (origin_cx * 16 + rng.next_int_bounded(16)) as f64;
    let j = config.y.sample(rng);
    let d1 = (origin_cz * 16 + rng.next_int_bounded(16)) as f64;
    let f = rng.next_float() * 6.2831855;
    let f1 = config.vertical_rotation.sample(rng);
    let d2 = config.y_scale.sample(rng) as f64;
    let f2 = config.shape.thickness.sample(rng);
    let k = (i as f32 * config.shape.distance_factor.sample(rng)) as i32;

    do_carve(
        col, aquifer, mask, lava_level_y, center_cx, center_cz, rng.next_long(),
        d0, j as f64, d1, f2, f, f1, 0, k, d2, &config.shape,
    );
}

// ── Driver ────────────────────────────────────────────────────────────

/// Dispatch a single configured carver's `carve` for one origin chunk.
#[allow(clippy::too_many_arguments)]
fn carve_carver(
    carver: &ConfiguredCarver,
    col: &mut ColumnBuffer,
    aquifer: &mut NoiseBasedAquifer,
    mask: &mut HashSet<(i32, i32, i32)>,
    rng: &mut WorldgenRandom,
    origin_cx: i32,
    origin_cz: i32,
    center_cx: i32,
    center_cz: i32,
) {
    match carver {
        ConfiguredCarver::Cave(config) => {
            carve_cave(col, aquifer, mask, rng, config, origin_cx, origin_cz, center_cx, center_cz);
        }
        ConfiguredCarver::Canyon(config) => {
            carve_canyon(col, aquifer, mask, rng, config, origin_cx, origin_cz, center_cx, center_cz);
        }
    }
}

/// `NoiseBasedChunkGenerator.applyCarvers` — carve the central chunk column
/// `(cx, cz)` in place, using carvers originating from the 17×17 neighborhood.
///
/// `data` supplies the configured carvers and each biome's carver list;
/// `biome_at_cell` resolves the biome at a quart (cell) position.
pub fn apply_carvers_to_column(
    col: &mut ColumnBuffer,
    aquifer: &mut NoiseBasedAquifer,
    seed: i64,
    cx: i32,
    cz: i32,
    data: &CarverData,
    biome_at_cell: &dyn Fn(i32, i32, i32) -> &'static str,
) {
    let mut mask: HashSet<(i32, i32, i32)> = HashSet::new();
    let mut rng = WorldgenRandom::new(seed);

    for dx in -8..=8i32 {
        for dz in -8..=8i32 {
            let ox = cx + dx;
            let oz = cz + dz;
            // `carverBiome` samples the biome at the origin chunk's min-block
            // corner at quart resolution: `QuartPos.fromBlock(ox*16) = ox*4`.
            let biome = biome_at_cell(ox * 4, 0, oz * 4);
            let indices = data.carvers_for_biome(biome);
            for (l, &ci) in indices.iter().enumerate() {
                let Some(carver) = data.carvers.get(ci) else { continue };
                rng.set_large_feature_seed(seed + l as i64, ox, oz);
                if carver.is_start_chunk(&mut rng) {
                    carve_carver(carver, col, aquifer, &mut mask, &mut rng, ox, oz, cx, cz);
                }
            }
        }
    }
}

// ── Tests ─────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cave_skip_floor_and_sphere() {
        // Below the floor level -> always skip.
        assert!(cave_should_skip(0.0, -0.5, 0.0, -0.4));
        // Inside the unit sphere above the floor -> don't skip.
        assert!(!cave_should_skip(0.0, 0.0, 0.0, -1.0));
        // Outside the unit sphere -> skip.
        assert!(cave_should_skip(1.0, 0.0, 0.0, -1.0));
    }

    #[test]
    fn canyon_skip_uses_width_factors() {
        let afloat = vec![1.0f32; WORLD_HEIGHT as usize];
        let y = MIN_Y + 1; // j = 1 -> afloat[0]
        // On-axis (d0=d2=0) with small d1 -> not skipped.
        assert!(!canyon_should_skip(&afloat, 0.0, 0.0, 0.0, y));
        // Far off-axis -> skipped.
        assert!(canyon_should_skip(&afloat, 2.0, 0.0, 0.0, y));
    }

    #[test]
    fn can_reach_boundary() {
        // At the chunk center with a long remaining path, reachability holds.
        assert!(can_reach(8.0, 8.0, 8.0, 8.0, 0, 100, 2.0));
        // Far from center with little path left -> unreachable.
        assert!(!can_reach(8.0, 8.0, 200.0, 8.0, 99, 100, 2.0));
    }

    #[test]
    fn replaceable_set_membership() {
        assert!(is_carver_replaceable(blocks::STONE));
        assert!(is_carver_replaceable(blocks::GRASS_BLOCK));
        assert!(is_carver_replaceable(blocks::IRON_ORE));
        // Coal/gold/etc. ores are NOT carver-replaceable (faithful to MC).
        assert!(!is_carver_replaceable(blocks::COAL_ORE));
        assert!(!is_carver_replaceable(blocks::DIAMOND_ORE));
        assert!(!is_carver_replaceable(blocks::AIR));
        assert!(!is_carver_replaceable(blocks::BEDROCK));
    }

    #[test]
    fn width_factors_length_and_first_entry() {
        let mut rng = XoroshiroRandomSource::new(42);
        let afloat = init_width_factors(&mut rng, 3);
        assert_eq!(afloat.len(), WORLD_HEIGHT as usize);
        // j == 0 always redraws, so afloat[0] = (1 + f*f)^2 >= 1.
        assert!(afloat[0] >= 1.0);
    }

    #[test]
    fn carvers_carve_solid_stone() {
        use crate::worldgen_data::WorldgenData;

        let seed = 12345i64;
        let mut data = WorldgenData::new(seed);
        let router = data.load_router("overworld");
        let carvers = CarverData::from_default();

        // Scan a grid of chunks; each starts as solid stone so any non-stone
        // block (air/water/lava) can only have been produced by a carver.
        let mut carved_total = 0usize;
        'outer: for cz in -24..=24i32 {
            for cx in -24..=24i32 {
                let mut col = ColumnBuffer::new(MIN_Y, WORLD_HEIGHT);
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        for y in MIN_Y..(MIN_Y + WORLD_HEIGHT) {
                            col.set(lx, lz, y, blocks::STONE);
                        }
                    }
                }
                let mut aquifer = NoiseBasedAquifer::new(seed, cx, cz, &router);
                apply_carvers_to_column(
                    &mut col,
                    &mut aquifer,
                    seed,
                    cx,
                    cz,
                    &carvers,
                    &|_, _, _| "plains",
                );
                let carved = col.blocks.iter().filter(|b| b.0 != blocks::STONE.0).count();
                carved_total += carved;
                if carved_total > 0 {
                    break 'outer;
                }
            }
        }
        assert!(carved_total > 0, "carvers should remove stone in at least one chunk");
    }
}
