//! Data-driven world generation — loads Minecraft 1.21.11's density-function
//! DAG and noise parameters straight from the vanilla data files, reproducing
//! the exact `RandomState` wiring so a given seed yields bit-identical terrain.
//!
//! In 1.21 the overworld router is not hardcoded in Java: it lives in
//! `data/minecraft/worldgen/noise_settings/overworld.json` plus the referenced
//! `density_function/**` and `noise/**` files. This module parses that data and
//! builds the same DAG the game builds, with the same per-noise seeding:
//!
//! - `random = XoroshiroRandomSource(seed).forkPositional()`
//! - each `NormalNoise` = `NormalNoise.create(random.fromHashOf("minecraft:<id>"), params)`
//! - the `old_blended_noise` = `BlendedNoise(random.fromHashOf("minecraft:terrain"), …)`
//!
//! Because every noise is seeded independently from its registry id, creation
//! order does not matter — matching the game exactly.

use crate::density::*;
use crate::noise::{BlendedNoise, NoiseParameters, NormalNoise};
use crate::random::{PositionalRandomFactory, RandomSource, XoroshiroRandomSource};
use crate::spline::{Spline, SplineDf};
use crate::surface::{self, Rule, SurfaceSystem};
use metavox_data::{Identifier, ResourceManager};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Default location of the vanilla worldgen data, resolved at compile time
/// relative to this crate's manifest directory.
pub const DEFAULT_DATA_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../.links/minecraft_client_1.21.11/data/minecraft/worldgen"
);

/// Loads and caches noises and density functions from the vanilla data files.
pub struct WorldgenData {
    data_dir: PathBuf,
    rm: Option<Arc<ResourceManager>>,
    seed: i64,
    /// `RandomState.random` — the positional factory all noises derive from.
    random: Box<dyn PositionalRandomFactory>,
    /// Noise id (without namespace) → constructed `NormalNoise`.
    noises: HashMap<String, NormalNoise>,
    /// Full reference string (e.g. `minecraft:overworld/continents`) → DAG node.
    dfs: HashMap<String, DfRef>,
    /// Monotonic id source for cache-keyed nodes (`Interpolated`, `CacheOnce`).
    next_id: usize,
}

impl WorldgenData {
    /// Create a loader for the given world seed using the default data dir.
    pub fn new(seed: i64) -> Self {
        Self::with_data_dir(seed, PathBuf::from(DEFAULT_DATA_DIR))
    }

    /// Create a loader for the given world seed and an explicit data dir.
    pub fn with_data_dir(seed: i64, data_dir: PathBuf) -> Self {
        // RandomState: `settings.getRandomSource().newInstance(seed).forkPositional()`
        let mut src = XoroshiroRandomSource::new(seed);
        let random = src.fork_positional();
        Self {
            data_dir,
            rm: None,
            seed,
            random,
            noises: HashMap::new(),
            dfs: HashMap::new(),
            next_id: 0,
        }
    }

    /// Create a loader backed by a ResourceManager (MC RegistryDataLoader pattern).
    pub fn with_resources(seed: i64, rm: Arc<ResourceManager>) -> Self {
        let mut src = XoroshiroRandomSource::new(seed);
        let random = src.fork_positional();
        Self {
            data_dir: PathBuf::from(DEFAULT_DATA_DIR),
            rm: Some(rm),
            seed,
            random,
            noises: HashMap::new(),
            dfs: HashMap::new(),
            next_id: 0,
        }
    }

    /// Read a worldgen JSON file. Uses RM when available, falls back to data_dir.
    /// `relative` is relative to the worldgen dir, e.g. "noise/ridge.json".
    fn read_worldgen_json(&self, relative: &str) -> String {
        if let Some(rm) = &self.rm {
            let id = Identifier::new("minecraft", format!("worldgen/{relative}"));
            let res = rm.get_resource(&id)
                .unwrap_or_else(|| panic!("missing resource: {id}"));
            res.read_to_string()
                .unwrap_or_else(|e| panic!("failed to read {id}: {e}"))
        } else {
            let path = self.data_dir.join(relative);
            std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("missing worldgen file {}: {e}", path.display()))
        }
    }

    pub fn resource_manager(&self) -> Option<&Arc<ResourceManager>> {
        self.rm.as_ref()
    }

    fn next_id(&mut self) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    // ── Noise registry ───────────────────────────────────────────────

    /// Get (or build) the `NormalNoise` for a registry id like `minecraft:ridge`.
    /// Seeded via `random.fromHashOf("minecraft:<id>")`, exactly as `Noises.instantiate`.
    fn get_noise(&mut self, id: &str) -> NormalNoise {
        let key = id.strip_prefix("minecraft:").unwrap_or(id).to_string();
        if let Some(n) = self.noises.get(&key) {
            return n.clone();
        }
        let text = self.read_worldgen_json(&format!("noise/{key}.json"));
        let v: Value = serde_json::from_str(&text).expect("invalid noise params JSON");
        let first_octave = v["firstOctave"].as_i64().expect("firstOctave") as i32;
        let amplitudes: Vec<f64> = v["amplitudes"]
            .as_array()
            .expect("amplitudes")
            .iter()
            .map(|a| a.as_f64().expect("amplitude"))
            .collect();
        let params = NoiseParameters { first_octave, amplitudes };
        let mut rng = self.random.from_hash_of(&format!("minecraft:{key}"));
        let noise = NormalNoise::create(&mut *rng, params);
        self.noises.insert(key, noise.clone());
        noise
    }

    // ── Density-function loading ─────────────────────────────────────

    /// Resolve a string reference (e.g. `minecraft:overworld/continents`,
    /// `minecraft:y`, `minecraft:shift_x`) to a DAG node, memoized.
    fn resolve_ref(&mut self, s: &str) -> DfRef {
        if let Some(df) = self.dfs.get(s) {
            return df.clone();
        }
        let rel = s.strip_prefix("minecraft:").unwrap_or(s);
        let df = self.load_df_file(rel);
        self.dfs.insert(s.to_string(), df.clone());
        df
    }

    /// Load and parse `density_function/<rel>.json`.
    fn load_df_file(&mut self, rel: &str) -> DfRef {
        let text = self.read_worldgen_json(&format!("density_function/{rel}.json"));
        let v: Value = serde_json::from_str(&text).expect("invalid density function JSON");
        self.parse_df(&v)
    }

    /// Parse a density function from its JSON representation. Handles numbers
    /// (constants), strings (references) and objects (typed nodes).
    fn parse_df(&mut self, v: &Value) -> DfRef {
        match v {
            Value::Number(n) => Constant::new(n.as_f64().expect("number")),
            Value::String(s) => self.resolve_ref(s),
            Value::Object(obj) => {
                let ty = obj["type"].as_str().expect("density function type");
                match ty {
                    "minecraft:add" => Add::new(self.parse_df(&obj["argument1"]), self.parse_df(&obj["argument2"])),
                    "minecraft:mul" => Mul::new(self.parse_df(&obj["argument1"]), self.parse_df(&obj["argument2"])),
                    "minecraft:min" => Min::new(self.parse_df(&obj["argument1"]), self.parse_df(&obj["argument2"])),
                    "minecraft:max" => Max::new(self.parse_df(&obj["argument1"]), self.parse_df(&obj["argument2"])),

                    "minecraft:noise" => {
                        let noise = self.get_noise(obj["noise"].as_str().expect("noise id"));
                        let xz = obj["xz_scale"].as_f64().expect("xz_scale");
                        let y = obj["y_scale"].as_f64().expect("y_scale");
                        NoiseDensity::new(noise, xz, y)
                    }

                    "minecraft:shifted_noise" => {
                        let noise = self.get_noise(obj["noise"].as_str().expect("noise id"));
                        let sx = self.parse_df(&obj["shift_x"]);
                        let sy = self.parse_df(&obj["shift_y"]);
                        let sz = self.parse_df(&obj["shift_z"]);
                        let xz = obj["xz_scale"].as_f64().expect("xz_scale");
                        let y = obj["y_scale"].as_f64().expect("y_scale");
                        ShiftedNoise::new(&noise, sx, sy, sz, xz, y)
                    }

                    "minecraft:old_blended_noise" => {
                        let xz = obj["xz_scale"].as_f64().expect("xz_scale");
                        let y = obj["y_scale"].as_f64().expect("y_scale");
                        let xzf = obj["xz_factor"].as_f64().expect("xz_factor");
                        let yf = obj["y_factor"].as_f64().expect("y_factor");
                        let smear = obj["smear_scale_multiplier"].as_f64().expect("smear_scale_multiplier");
                        // RandomState re-seeds the blended noise from "minecraft:terrain".
                        let mut rng = self.random.from_hash_of("minecraft:terrain");
                        let noise = BlendedNoise::new(&mut *rng, xz, y, xzf, yf, smear);
                        BlendedNoiseDf::new(noise)
                    }

                    "minecraft:weird_scaled_sampler" => {
                        let input = self.parse_df(&obj["input"]);
                        let noise = self.get_noise(obj["noise"].as_str().expect("noise id"));
                        let mapper = match obj["rarity_value_mapper"].as_str().expect("rarity_value_mapper") {
                            "type_1" => RarityValueMapper::Type1,
                            "type_2" => RarityValueMapper::Type2,
                            other => panic!("unknown rarity_value_mapper: {other}"),
                        };
                        WeirdScaledSampler::new(input, noise, mapper)
                    }

                    "minecraft:shift_a" => ShiftA::new(self.get_noise(obj["argument"].as_str().expect("noise id"))),
                    "minecraft:shift_b" => ShiftB::new(self.get_noise(obj["argument"].as_str().expect("noise id"))),

                    "minecraft:y_clamped_gradient" => {
                        let from_y = obj["from_y"].as_i64().expect("from_y") as i32;
                        let to_y = obj["to_y"].as_i64().expect("to_y") as i32;
                        let from_v = obj["from_value"].as_f64().expect("from_value");
                        let to_v = obj["to_value"].as_f64().expect("to_value");
                        YClampedGradient::new(from_y, to_y, from_v, to_v)
                    }

                    "minecraft:range_choice" => {
                        let input = self.parse_df(&obj["input"]);
                        let min = obj["min_inclusive"].as_f64().expect("min_inclusive");
                        let max = obj["max_exclusive"].as_f64().expect("max_exclusive");
                        let in_range = self.parse_df(&obj["when_in_range"]);
                        let out_range = self.parse_df(&obj["when_out_of_range"]);
                        RangeChoice::new(input, min, max, in_range, out_range)
                    }

                    "minecraft:clamp" => {
                        let input = self.parse_df(&obj["input"]);
                        let min = obj["min"].as_f64().expect("min");
                        let max = obj["max"].as_f64().expect("max");
                        Clamp::new(input, min, max)
                    }

                    // Realized as actual trilinear interpolation over the 4×8×4
                    // cell grid, exactly as NoiseChunk wires the marker.
                    "minecraft:interpolated" => {
                        let inner = self.parse_df(&obj["argument"]);
                        let id = self.next_id();
                        Interpolated::new_default(inner, id)
                    }

                    "minecraft:cache_once" => {
                        let inner = self.parse_df(&obj["argument"]);
                        let id = self.next_id();
                        CacheOnce::new(inner, id)
                    }
                    "minecraft:cache_2d" => {
                        let inner = self.parse_df(&obj["argument"]);
                        let id = self.next_id();
                        Cache2d::new(inner, id)
                    }
                    "minecraft:flat_cache" => {
                        let inner = self.parse_df(&obj["argument"]);
                        let id = self.next_id();
                        FlatCache::new(inner, id)
                    }

                    "minecraft:blend_alpha" => BlendAlpha::new(),
                    "minecraft:blend_offset" => BlendOffset::new(),
                    "minecraft:blend_density" => BlendDensity::new(self.parse_df(&obj["argument"])),

                    "minecraft:end_islands" => EndIslandDensityFunction::new(self.seed),

                    "minecraft:spline" => {
                        let spline = self.parse_spline(&obj["spline"]);
                        SplineDf::new(spline)
                    }

                    "minecraft:abs" => Abs::new(self.parse_df(&obj["argument"])),
                    "minecraft:square" => Square::new(self.parse_df(&obj["argument"])),
                    "minecraft:cube" => Cube::new(self.parse_df(&obj["argument"])),
                    "minecraft:half_negative" => HalfNegative::new(self.parse_df(&obj["argument"])),
                    "minecraft:quarter_negative" => QuarterNegative::new(self.parse_df(&obj["argument"])),
                    "minecraft:invert" => Invert::new(self.parse_df(&obj["argument"])),
                    "minecraft:squeeze" => Squeeze::new(self.parse_df(&obj["argument"])),

                    "minecraft:find_top_surface" => {
                        let density = self.parse_df(&obj["density"]);
                        let upper = self.parse_df(&obj["upper_bound"]);
                        let lower = obj["lower_bound"].as_i64().expect("lower_bound") as i32;
                        let cell = obj["cell_height"].as_i64().expect("cell_height") as i32;
                        FindTopSurface::new(density, upper, lower, cell)
                    }

                    other => panic!("unknown density function type: {other}"),
                }
            }
            _ => panic!("invalid density function value: {v}"),
        }
    }

    /// Parse a cubic spline. A spline is either a numeric constant or a
    /// multipoint `{ coordinate, points: [{location, value, derivative}] }`
    /// where each `value` is recursively a spline. All control values are f32.
    fn parse_spline(&mut self, v: &Value) -> Spline {
        match v {
            Value::Number(n) => Spline::constant(n.as_f64().expect("spline constant") as f32),
            Value::Object(_) => {
                let coordinate = self.parse_df(&v["coordinate"]);
                let points = v["points"].as_array().expect("spline points");
                let mut locations = Vec::with_capacity(points.len());
                let mut values = Vec::with_capacity(points.len());
                let mut derivatives = Vec::with_capacity(points.len());
                for p in points {
                    locations.push(p["location"].as_f64().expect("location") as f32);
                    derivatives.push(p["derivative"].as_f64().expect("derivative") as f32);
                    values.push(self.parse_spline(&p["value"]));
                }
                Spline::multipoint(coordinate, locations, values, derivatives)
            }
            _ => panic!("invalid spline value: {v}"),
        }
    }

    // ── Router assembly ──────────────────────────────────────────────

    /// Load the full noise router from `noise_settings/<settings>.json`.
    pub fn load_router(&mut self, settings: &str) -> NoiseRouter {
        let text = self.read_worldgen_json(&format!("noise_settings/{settings}.json"));
        let v: Value = serde_json::from_str(&text).expect("invalid noise settings JSON");
        let r = &v["noise_router"];
        NoiseRouter {
            barrier: self.parse_df(&r["barrier"]),
            continents: self.parse_df(&r["continents"]),
            depth: self.parse_df(&r["depth"]),
            erosion: self.parse_df(&r["erosion"]),
            final_density: self.parse_df(&r["final_density"]),
            fluid_level_floodedness: self.parse_df(&r["fluid_level_floodedness"]),
            fluid_level_spread: self.parse_df(&r["fluid_level_spread"]),
            lava: self.parse_df(&r["lava"]),
            preliminary_surface_level: self.parse_df(&r["preliminary_surface_level"]),
            ridges: self.parse_df(&r["ridges"]),
            temperature: self.parse_df(&r["temperature"]),
            vegetation: self.parse_df(&r["vegetation"]),
            vein_gap: self.parse_df(&r["vein_gap"]),
            vein_ridged: self.parse_df(&r["vein_ridged"]),
            vein_toggle: self.parse_df(&r["vein_toggle"]),
        }
    }

    /// Build the surface system from `noise_settings/<settings>.json`.
    /// Returns the `SurfaceSystem` and the parsed surface `Rule` tree.
    pub fn build_surface_system(&self, settings: &str, sea_level: i32, min_y: i32, height: i32) -> (SurfaceSystem, Rule) {
        let text = self.read_worldgen_json(&format!("noise_settings/{settings}.json"));
        let v: Value = serde_json::from_str(&text).expect("invalid noise settings JSON");
        let rule = surface::parse_surface_rule(&v["surface_rule"]);
        let mut gradient_names = Vec::new();
        collect_gradient_names(&rule, &mut gradient_names);
        // Parse default_block from noise settings (e.g. "minecraft:netherrack").
        let default_block = v["default_block"]["Name"]
            .as_str()
            .map(|n| surface::block_by_name(n))
            .unwrap_or(metavox_core::block::BlockId(1)); // stone fallback
        // SurfaceSystem.noiseRandom = RandomState.random (the same factory).
        // Recreate from seed since the trait isn't Clone.
        let mut src = XoroshiroRandomSource::new(self.seed);
        let random = src.fork_positional();
        let sys = SurfaceSystem::new(
            random,
            &self.data_dir,
            sea_level,
            min_y,
            height,
            &gradient_names,
            default_block,
        );
        (sys, rule)
    }
}

/// The full overworld noise router — all 15 density-function fields from
/// `noise_settings/overworld.json`.
pub struct NoiseRouter {
    pub barrier: DfRef,
    pub continents: DfRef,
    pub depth: DfRef,
    pub erosion: DfRef,
    pub final_density: DfRef,
    pub fluid_level_floodedness: DfRef,
    pub fluid_level_spread: DfRef,
    pub lava: DfRef,
    pub preliminary_surface_level: DfRef,
    pub ridges: DfRef,
    pub temperature: DfRef,
    pub vegetation: DfRef,
    pub vein_gap: DfRef,
    pub vein_ridged: DfRef,
    pub vein_toggle: DfRef,
}

/// Recursively collect `random_name`s from `vertical_gradient` conditions.
fn collect_gradient_names(rule: &Rule, names: &mut Vec<String>) {
    match rule {
        Rule::Sequence(rules) => {
            for r in rules {
                collect_gradient_names(r, names);
            }
        }
        Rule::Condition { if_true, then_run } => {
            collect_gradient_names_cond(if_true, names);
            collect_gradient_names(then_run, names);
        }
        Rule::Block(_) | Rule::Bandlands => {}
    }
}

fn collect_gradient_names_cond(cond: &surface::Condition, names: &mut Vec<String>) {
    use surface::Condition;
    match cond {
        Condition::VerticalGradient { random_name, .. } => {
            if !names.contains(random_name) {
                names.push(random_name.clone());
            }
        }
        Condition::Not(inner) => collect_gradient_names_cond(inner, names),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::density::DensityContext;

    #[test]
    fn loads_overworld_router() {
        let mut data = WorldgenData::new(42);
        let router = data.load_router("overworld");
        // final_density must be evaluable at a sample of blocks without panicking.
        for x in [0, 5, 10] {
            for z in [0, 7] {
                for y in [-64, 0, 64, 128] {
                    let v = router.final_density.compute(&DensityContext::new(x, y, z));
                    assert!(v.is_finite(), "final_density must be finite, got {v}");
                }
            }
        }
    }

    #[test]
    fn terrain_varies_with_position() {
        let mut data = WorldgenData::new(42);
        let router = data.load_router("overworld");
        // Sample a column and confirm density changes with height (terrain exists).
        let mut values = Vec::new();
        for y in (-64..=200).step_by(8) {
            values.push(router.final_density.compute(&DensityContext::new(100, y, 100)));
        }
        let distinct: std::collections::HashSet<i64> =
            values.iter().map(|v| v.to_bits() as i64).collect();
        assert!(distinct.len() > 3, "density should vary with height, got {} distinct", distinct.len());
    }

    /// Bit-exact check of the `RandomState` noise wiring against the Java
    /// reference (`tests/parity/McRef.java`, run with a JDK). Values are the
    /// verbatim doubles Java prints for seed 12345.
    #[test]
    fn golden_noise_seeding_vs_java() {
        use crate::noise::{BlendedNoise, NoiseParameters, NormalNoise};
        use crate::random::XoroshiroRandomSource;

        let noise_dir = std::path::Path::new(DEFAULT_DATA_DIR).join("noise");
        let load_params = |id: &str| -> NoiseParameters {
            let text = std::fs::read_to_string(noise_dir.join(format!("{id}.json"))).unwrap();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            NoiseParameters {
                first_octave: v["firstOctave"].as_i64().unwrap() as i32,
                amplitudes: v["amplitudes"].as_array().unwrap().iter().map(|a| a.as_f64().unwrap()).collect(),
            }
        };

        // random = XoroshiroRandomSource(seed).forkPositional()
        let mut src = XoroshiroRandomSource::new(12345);
        let random = src.fork_positional();

        let expected_nn = |id: &str, x: i32, y: i32, z: i32| -> f64 {
            match (id, x, y, z) {
                ("ridge", 100, 64, 100) => -0.9306705878871057,
                ("ridge", 0, 0, 0) => 0.1754419660718595,
                ("ridge", -50, 30, 200) => 0.33693060575825523,
                ("continentalness", 100, 64, 100) => 0.03258062972840565,
                ("continentalness", 0, 0, 0) => -0.40261597149058864,
                ("continentalness", -50, 30, 200) => 5.773683859183197E-4,
                ("offset", 100, 64, 100) => 0.31021050769669156,
                ("offset", 0, 0, 0) => -0.5371543448408922,
                ("offset", -50, 30, 200) => -0.28353144748124626,
                ("jagged", 100, 64, 100) => 0.46059348904117453,
                ("jagged", 0, 0, 0) => 0.46085890825792514,
                ("jagged", -50, 30, 200) => 0.4716472874398982,
                ("erosion", 100, 64, 100) => -0.4153081007438838,
                ("erosion", 0, 0, 0) => -0.7345684011563401,
                ("erosion", -50, 30, 200) => -0.6213299104079123,
                ("temperature", 100, 64, 100) => -0.2688709760763569,
                ("temperature", 0, 0, 0) => -0.02473449901678134,
                ("temperature", -50, 30, 200) => -0.19142658880075053,
                ("vegetation", 100, 64, 100) => 0.5295559129495911,
                ("vegetation", 0, 0, 0) => 0.6802474455197168,
                ("vegetation", -50, 30, 200) => -0.08549532141360287,
                _ => unreachable!(),
            }
        };

        for id in ["ridge", "continentalness", "offset", "jagged", "erosion", "temperature", "vegetation"] {
            let mut rng = random.from_hash_of(&format!("minecraft:{id}"));
            let noise = NormalNoise::create(&mut *rng, load_params(id));
            for (x, y, z) in [(100, 64, 100), (0, 0, 0), (-50, 30, 200)] {
                let got = noise.get_value(x as f64, y as f64, z as f64);
                assert_eq!(got, expected_nn(id, x, y, z), "NormalNoise {id} @ ({x},{y},{z})");
            }
        }

        // BlendedNoise re-seeded from "minecraft:terrain".
        let mut terrain_rng = random.from_hash_of("minecraft:terrain");
        let blended = BlendedNoise::new(&mut *terrain_rng, 0.25, 0.125, 80.0, 160.0, 8.0);
        for (x, y, z, exp) in [
            (10i32, 70i32, 10i32, -0.12124792096946496f64),
            (0, 0, 0, -0.12566864434717037),
            (33, -20, 17, 0.6832201277491043),
        ] {
            assert_eq!(blended.compute(x, y, z), exp, "BlendedNoise @ ({x},{y},{z})");
        }

        // ShiftA / ShiftB from the offset noise.
        let mut off_rng = random.from_hash_of("minecraft:offset");
        let offset = NormalNoise::create(&mut *off_rng, load_params("offset"));
        for (x, z, exp_a, exp_b) in [
            (100i32, 100i32, 1.5544892255245049f64, -2.5154387079143703f64),
            (0, 0, -2.148617379363569, -2.148617379363569),
            (-50, 200, -0.35079936413180973, -0.28879031904028085),
        ] {
            let sa = offset.get_value(x as f64 * 0.25, 0.0, z as f64 * 0.25) * 4.0;
            let sb = offset.get_value(z as f64 * 0.25, x as f64 * 0.25, 0.0) * 4.0;
            assert_eq!(sa, exp_a, "ShiftA @ ({x},{z})");
            assert_eq!(sb, exp_b, "ShiftB @ ({x},{z})");
        }
    }

    /// Full-pipeline bit-exact check of `final_density` against the Java DAG
    /// reference (`tests/parity/McDag.java`), which builds the same router from
    /// the vanilla JSON and realizes `interpolated` as trilinear interpolation
    /// exactly as NoiseChunk does. Seed 12345. Values are verbatim Java output.
    #[test]
    fn golden_final_density_vs_java() {
        let mut data = WorldgenData::new(12345);
        let router = data.load_router("overworld");
        let fd = &router.final_density;

        // Raw density column at (10, y, 10), every 4 blocks.
        let expected: &[(i32, f64)] = &[
            (-64, 0.037482421875),
            (-60, 0.0409104243876793),
            (-56, 0.04433746190195562),
            (-52, 0.05478047123051144),
            (-48, 0.0652114609554319),
            (-44, 0.0770891630635474),
            (-40, 0.08894484672127734),
            (-36, 0.08629668694883828),
            (-32, 0.08364729484701039),
            (-28, 0.07863952942182056),
            (-24, 0.07362775879790306),
            (-20, 0.06484460197432143),
            (-16, 0.05605132914771125),
            (-12, 0.047270997964630385),
            (-8, 0.03848333344243393),
            (-4, 0.029752593664443137),
            (0, 0.021017306067393562),
            (4, 0.014990332703918629),
            (8, 0.008962269515776073),
            (12, 0.008480441610715555),
            (16, 0.007998609767354425),
            (20, 0.0047662078832789515),
            (24, 0.0015337063914586035),
            (28, 0.0013589719142720969),
            (32, 0.0011842373541005571),
            (36, 0.016795657830094016),
            (40, 0.03239888912333734),
            (44, 0.023543647048726368),
            (48, 0.014684706089322638),
            (52, -0.030085159993070088),
            (56, -0.07473433316447593),
            (60, -0.13198552516340387),
            (64, -0.18834681378617285),
            (68, -0.2267725498916822),
            (72, -0.26445142271926864),
            (76, -0.3032652650772648),
            (80, -0.3409492538197381),
            (84, -0.3772296979280995),
            (88, -0.4120845724328967),
            (92, -0.4517134168686107),
        ];
        for &(y, exp) in expected {
            let got = fd.compute(&DensityContext::new(10, y, 10));
            assert_eq!(got, exp, "final_density @ (10,{y},10)");
        }
        // Saturated regions: squeeze clamps to a constant above the terrain.
        for y in (96..=252).step_by(4) {
            let got = fd.compute(&DensityContext::new(10, y, 10));
            assert_eq!(got, -0.4583333333333333, "final_density @ (10,{y},10)");
        }
        for y in (256..=316).step_by(4) {
            let got = fd.compute(&DensityContext::new(10, y, 10));
            assert_eq!(got, -0.02499479166666667, "final_density @ (10,{y},10)");
        }

        // Surface heights (topmost y with density > 0) over an 8x8 column grid.
        let cols = [0i32, 3, 7, 11, 16, 23, 31, 40];
        let surf: [[i32; 8]; 8] = [
            [48, 50, 50, 49, 47, 20, 33, 46],
            [50, 50, 50, 48, 44, 27, 42, 46],
            [50, 51, 50, 49, 37, 32, 46, 47],
            [47, 49, 50, 46, 33, 37, 47, 47],
            [46, 46, 26, 31, 33, 49, 48, 47],
            [29, 32, 34, 41, 52, 51, 49, 47],
            [46, 47, 48, 50, 51, 50, 48, 48],
            [51, 51, 51, 51, 50, 49, 47, 47],
        ];
        for (i, &cx) in cols.iter().enumerate() {
            for (j, &cz) in cols.iter().enumerate() {
                let mut top = -64 + 384 - 1;
                let mut surface = -64;
                while top > -64 {
                    if fd.compute(&DensityContext::new(cx, top, cz)) > 0.0 {
                        surface = top;
                        break;
                    }
                    top -= 1;
                }
                assert_eq!(surface, surf[i][j], "surface @ ({cx},{cz})");
            }
        }
    }
}
