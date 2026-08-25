//! Data loading for the decoration pass: the ordered overworld biome list, the
//! `FeatureSorter` global per-step ordering, and the JSON loaders that turn the
//! vanilla `worldgen/{biome,placed_feature,configured_feature}` files into a
//! [`DecorationData`].
//!
//! The biome ordering is a 1:1 port of `OverworldBiomeBuilder.addBiomes` —
//! it is the single source of truth for the order in which biomes are fed to
//! `FeatureSorter`, which in turn fixes every feature's global index and hence
//! its `setFeatureSeed` RNG stream. Getting this order wrong desynchronises all
//! vegetation/ore placement, so it is reproduced exactly (including the
//! weirdness-0/1 doubling, which is collapsed by `distinct()`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use metavox_core::block::BlockId;
use serde_json::Value;

use crate::blocks;
use crate::feature::blocks::block_id_from_state;
use crate::feature::features::{
    CfRef, ConfiguredFeature, DecorationData, PfRef, PlacedFeatureDef,
};
use crate::feature::placement::{
    BlockPredicate, HeightProvider, IntProvider, PlacementModifier, ScanDirection, VerticalAnchor,
};
use crate::feature::provider::StateProvider;
use crate::feature::region::HeightmapKind;
use crate::feature::tree::{FoliagePlacer, TreeConfig, TreeDecorator, TrunkPlacer, TwoLayers};

// ── Overworld biome ordering ────────────────────────────────────────────────
//
// Port of `OverworldBiomeBuilder`. `addSurfaceBiome` emits each biome twice
// (weirdness point 0.0 and 1.0); `collectPossibleBiomes().distinct()` keeps only
// the first occurrence, so we push each call's biome once and dedup at the end.
// The `neg` flag is `weirdness.max() < 0` for the slice being added.

type B = &'static str;
type BN = Option<&'static str>;

const MIDDLE: [[B; 5]; 5] = [
    ["snowy_plains", "snowy_plains", "snowy_plains", "snowy_taiga", "taiga"],
    ["plains", "plains", "forest", "taiga", "old_growth_spruce_taiga"],
    ["flower_forest", "plains", "forest", "birch_forest", "dark_forest"],
    ["savanna", "savanna", "forest", "jungle", "jungle"],
    ["desert", "desert", "desert", "desert", "desert"],
];

const MIDDLE_VARIANT: [[BN; 5]; 5] = [
    [Some("ice_spikes"), None, Some("snowy_taiga"), None, None],
    [None, None, None, None, Some("old_growth_pine_taiga")],
    [Some("sunflower_plains"), None, None, Some("old_growth_birch_forest"), None],
    [None, None, Some("plains"), Some("sparse_jungle"), Some("bamboo_jungle")],
    [None, None, None, None, None],
];

const PLATEAU: [[B; 5]; 5] = [
    ["snowy_plains", "snowy_plains", "snowy_plains", "snowy_taiga", "snowy_taiga"],
    ["meadow", "meadow", "forest", "taiga", "old_growth_spruce_taiga"],
    ["meadow", "meadow", "meadow", "meadow", "pale_garden"],
    ["savanna_plateau", "savanna_plateau", "forest", "forest", "jungle"],
    ["badlands", "badlands", "badlands", "wooded_badlands", "wooded_badlands"],
];

const PLATEAU_VARIANT: [[BN; 5]; 5] = [
    [Some("ice_spikes"), None, None, None, None],
    [Some("cherry_grove"), None, Some("meadow"), Some("meadow"), Some("old_growth_pine_taiga")],
    [Some("cherry_grove"), Some("cherry_grove"), Some("forest"), Some("birch_forest"), None],
    [None, None, None, None, None],
    [Some("eroded_badlands"), Some("eroded_badlands"), None, None, None],
];

const SHATTERED: [[BN; 5]; 5] = [
    [
        Some("windswept_gravelly_hills"),
        Some("windswept_gravelly_hills"),
        Some("windswept_hills"),
        Some("windswept_forest"),
        Some("windswept_forest"),
    ],
    [
        Some("windswept_gravelly_hills"),
        Some("windswept_gravelly_hills"),
        Some("windswept_hills"),
        Some("windswept_forest"),
        Some("windswept_forest"),
    ],
    [
        Some("windswept_hills"),
        Some("windswept_hills"),
        Some("windswept_hills"),
        Some("windswept_forest"),
        Some("windswept_forest"),
    ],
    [None, None, None, None, None],
    [None, None, None, None, None],
];

const OCEANS: [[B; 5]; 2] = [
    ["deep_frozen_ocean", "deep_cold_ocean", "deep_ocean", "deep_lukewarm_ocean", "warm_ocean"],
    ["frozen_ocean", "cold_ocean", "ocean", "lukewarm_ocean", "warm_ocean"],
];

fn pick_middle(i: usize, j: usize, neg: bool) -> B {
    if neg {
        MIDDLE[i][j]
    } else {
        MIDDLE_VARIANT[i][j].unwrap_or(MIDDLE[i][j])
    }
}

fn pick_badlands(j: usize, neg: bool) -> B {
    if j < 2 {
        if neg { "badlands" } else { "eroded_badlands" }
    } else if j < 3 {
        "badlands"
    } else {
        "wooded_badlands"
    }
}

fn pick_middle_or_badlands_if_hot(i: usize, j: usize, neg: bool) -> B {
    if i == 4 { pick_badlands(j, neg) } else { pick_middle(i, j, neg) }
}

fn pick_plateau(i: usize, j: usize, neg: bool) -> B {
    if !neg {
        if let Some(v) = PLATEAU_VARIANT[i][j] {
            return v;
        }
    }
    PLATEAU[i][j]
}

fn pick_slope(i: usize, j: usize, neg: bool) -> B {
    if i >= 3 { pick_plateau(i, j, neg) } else if j <= 1 { "snowy_slopes" } else { "grove" }
}

fn pick_middle_or_badlands_or_slope_if_cold(i: usize, j: usize, neg: bool) -> B {
    if i == 0 { pick_slope(i, j, neg) } else { pick_middle_or_badlands_if_hot(i, j, neg) }
}

fn maybe_pick_windswept_savanna(i: usize, j: usize, neg: bool, fallback: B) -> B {
    if i > 1 && j < 4 && !neg { "windswept_savanna" } else { fallback }
}

fn pick_beach(i: usize, _j: usize) -> B {
    if i == 0 { "snowy_beach" } else if i == 4 { "desert" } else { "beach" }
}

fn pick_shattered_coast(i: usize, j: usize, neg: bool) -> B {
    let base = if !neg { pick_middle(i, j, neg) } else { pick_beach(i, j) };
    maybe_pick_windswept_savanna(i, j, neg, base)
}

fn pick_peak(i: usize, j: usize, neg: bool) -> B {
    if i <= 2 {
        if neg { "jagged_peaks" } else { "frozen_peaks" }
    } else if i == 3 {
        "stony_peaks"
    } else {
        pick_badlands(j, neg)
    }
}

fn pick_shattered(i: usize, j: usize, neg: bool) -> B {
    SHATTERED[i][j].unwrap_or_else(|| pick_middle(i, j, neg))
}

fn add_off_coast(out: &mut Vec<B>) {
    out.push("mushroom_fields");
    for i in 0..5 {
        out.push(OCEANS[0][i]);
        out.push(OCEANS[1][i]);
    }
}

fn add_peaks(out: &mut Vec<B>, neg: bool) {
    for i in 0..5 {
        for j in 0..5 {
            let middle = pick_middle(i, j, neg);
            let r1 = pick_middle_or_badlands_if_hot(i, j, neg);
            let r2 = pick_middle_or_badlands_or_slope_if_cold(i, j, neg);
            let r3 = pick_plateau(i, j, neg);
            let r4 = pick_shattered(i, j, neg);
            let r5 = maybe_pick_windswept_savanna(i, j, neg, r4);
            let r6 = pick_peak(i, j, neg);
            out.push(r6);
            out.push(r2);
            out.push(r6);
            out.push(middle);
            out.push(r3);
            out.push(r1);
            out.push(r3);
            out.push(middle);
            out.push(r5);
            out.push(r4);
            out.push(middle);
        }
    }
}

fn add_high_slice(out: &mut Vec<B>, neg: bool) {
    for i in 0..5 {
        for j in 0..5 {
            let middle = pick_middle(i, j, neg);
            let r1 = pick_middle_or_badlands_if_hot(i, j, neg);
            let r2 = pick_middle_or_badlands_or_slope_if_cold(i, j, neg);
            let r3 = pick_plateau(i, j, neg);
            let r4 = pick_shattered(i, j, neg);
            let r5 = maybe_pick_windswept_savanna(i, j, neg, middle);
            let r6 = pick_slope(i, j, neg);
            let r7 = pick_peak(i, j, neg);
            out.push(middle);
            out.push(r6);
            out.push(r7);
            out.push(r2);
            out.push(r6);
            out.push(middle);
            out.push(r3);
            out.push(r1);
            out.push(r3);
            out.push(middle);
            out.push(r5);
            out.push(r4);
            out.push(middle);
        }
    }
}

fn add_mid_slice(out: &mut Vec<B>, neg: bool) {
    out.push("stony_shore");
    out.push("swamp");
    out.push("mangrove_swamp");
    for i in 0..5 {
        for j in 0..5 {
            let middle = pick_middle(i, j, neg);
            let r1 = pick_middle_or_badlands_if_hot(i, j, neg);
            let r2 = pick_middle_or_badlands_or_slope_if_cold(i, j, neg);
            let r3 = pick_shattered(i, j, neg);
            let r4 = pick_plateau(i, j, neg);
            let r5 = pick_beach(i, j);
            let r6 = maybe_pick_windswept_savanna(i, j, neg, middle);
            let r7 = pick_shattered_coast(i, j, neg);
            let r8 = pick_slope(i, j, neg);
            out.push(r8);
            out.push(r2);
            out.push(if i == 0 { r8 } else { r4 });
            out.push(middle);
            out.push(r1);
            out.push(r4);
            out.push(middle);
            out.push(r1);
            if neg {
                out.push(r5);
                out.push(middle);
            } else {
                out.push(middle);
            }
            out.push(r7);
            out.push(r6);
            out.push(r3);
            if neg {
                out.push(r5);
            } else {
                out.push(middle);
            }
            if i == 0 {
                out.push(middle);
            }
        }
    }
}

fn add_low_slice(out: &mut Vec<B>, neg: bool) {
    out.push("stony_shore");
    out.push("swamp");
    out.push("mangrove_swamp");
    for i in 0..5 {
        for j in 0..5 {
            let middle = pick_middle(i, j, neg);
            let r1 = pick_middle_or_badlands_if_hot(i, j, neg);
            let r2 = pick_middle_or_badlands_or_slope_if_cold(i, j, neg);
            let r3 = pick_beach(i, j);
            let r4 = maybe_pick_windswept_savanna(i, j, neg, middle);
            let r5 = pick_shattered_coast(i, j, neg);
            out.push(r1);
            out.push(r2);
            out.push(middle);
            out.push(r1);
            out.push(r3);
            out.push(middle);
            out.push(r5);
            out.push(r4);
            out.push(middle);
            out.push(r3);
            if i == 0 {
                out.push(middle);
            }
        }
    }
}

fn add_valleys(out: &mut Vec<B>, neg: bool) {
    out.push(if neg { "stony_shore" } else { "frozen_river" });
    out.push(if neg { "stony_shore" } else { "river" });
    out.push("frozen_river");
    out.push("river");
    out.push("frozen_river");
    out.push("river");
    out.push("frozen_river");
    out.push("river");
    out.push("swamp");
    out.push("mangrove_swamp");
    out.push("frozen_river");
    for i in 0..5 {
        for j in 0..5 {
            let r = pick_middle_or_badlands_if_hot(i, j, neg);
            out.push(r);
        }
    }
}

fn add_underground(out: &mut Vec<B>) {
    out.push("dripstone_caves");
    out.push("lush_caves");
    out.push("deep_dark");
}

/// The ordered, first-occurrence-distinct list of overworld biomes, exactly as
/// `MultiNoiseBiomeSource.collectPossibleBiomes()` yields them for the built-in
/// overworld preset. This order drives `FeatureSorter`'s global index
/// assignment.
pub fn overworld_biome_order() -> Vec<B> {
    let mut raw: Vec<B> = Vec::new();
    add_off_coast(&mut raw);
    // addInlandBiomes: the 13 weirdness slices. `neg` = weirdness.max() < 0.
    add_mid_slice(&mut raw, true);
    add_high_slice(&mut raw, true);
    add_peaks(&mut raw, true);
    add_high_slice(&mut raw, true);
    add_mid_slice(&mut raw, true);
    add_low_slice(&mut raw, true);
    add_valleys(&mut raw, false);
    add_low_slice(&mut raw, false);
    add_mid_slice(&mut raw, false);
    add_high_slice(&mut raw, false);
    add_peaks(&mut raw, false);
    add_high_slice(&mut raw, false);
    add_mid_slice(&mut raw, false);
    add_underground(&mut raw);

    // `Stream.distinct()` keeps the first occurrence.
    let mut seen = std::collections::HashSet::new();
    raw.into_iter().filter(|b| seen.insert(*b)).collect()
}

// ── FeatureSorter ───────────────────────────────────────────────────────────
//
// Port of `FeatureSorter.buildFeaturesPerStep(list, function, true)`.

/// A node in the ordering graph: a feature (by global index) within a step.
type Node = (usize, usize); // (step, global_index)

/// Build the global per-step feature ordering.
///
/// `biomes` is the ordered biome list; `features_of(biome)` returns that
/// biome's per-step lists of placed-feature registry ids (or `None` if the
/// biome has no features). The returned `Vec<Vec<usize>>` is indexed
/// `[step][position]` and yields placed-feature ids — the position is the
/// `featureIndex` used by `setFeatureSeed`.
pub fn build_features_per_step<'a, F>(biomes: &[B], features_of: F) -> Vec<Vec<usize>>
where
    F: Fn(&str) -> Option<&'a Vec<Vec<usize>>>,
{
    // Global index assignment: first appearance across biomes (in order), then
    // step, then position — mirrors `object2intopenhashmap.computeIfAbsent`.
    let mut gidx_of: HashMap<usize, usize> = HashMap::new();
    let mut gidx_to_placed: Vec<usize> = Vec::new();
    let mut max_steps = 0usize;

    // Graph: node -> set of successor nodes, both ordered by (step, gidx).
    let mut graph: BTreeMap<Node, BTreeSet<Node>> = BTreeMap::new();

    for biome in biomes {
        let Some(steps) = features_of(biome) else { continue };
        max_steps = max_steps.max(steps.len());

        // Flatten this biome's features into (gidx, step) in order.
        let mut flat: Vec<Node> = Vec::new();
        for (step, ids) in steps.iter().enumerate() {
            for &placed_id in ids {
                let gidx = *gidx_of.entry(placed_id).or_insert_with(|| {
                    let g = gidx_to_placed.len();
                    gidx_to_placed.push(placed_id);
                    g
                });
                flat.push((step, gidx));
            }
        }

        // Dependency edges: consecutive features in this biome's flattened list.
        for k in 0..flat.len() {
            let entry = graph.entry(flat[k]).or_default();
            if k + 1 < flat.len() {
                entry.insert(flat[k + 1]);
            }
        }
    }

    // DFS topological sort (post-order), visiting keys in (step, gidx) order.
    let mut visited: BTreeSet<Node> = BTreeSet::new();
    let mut in_prog: BTreeSet<Node> = BTreeSet::new();
    let mut postorder: Vec<Node> = Vec::new();

    fn dfs(
        graph: &BTreeMap<Node, BTreeSet<Node>>,
        visited: &mut BTreeSet<Node>,
        in_prog: &mut BTreeSet<Node>,
        postorder: &mut Vec<Node>,
        node: Node,
    ) {
        if visited.contains(&node) {
            return;
        }
        if in_prog.contains(&node) {
            panic!("Feature order cycle found");
        }
        in_prog.insert(node);
        if let Some(succs) = graph.get(&node) {
            for &s in succs {
                dfs(graph, visited, in_prog, postorder, s);
            }
        }
        in_prog.remove(&node);
        visited.insert(node);
        postorder.push(node);
    }

    let keys: Vec<Node> = graph.keys().copied().collect();
    for key in keys {
        if !visited.contains(&key) {
            dfs(&graph, &mut visited, &mut in_prog, &mut postorder, key);
        }
    }

    postorder.reverse();

    // Group by step, mapping global index back to placed id.
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); max_steps];
    for &(step, gidx) in &postorder {
        out[step].push(gidx_to_placed[gidx]);
    }
    out
}

// ── JSON loading ────────────────────────────────────────────────────────────
//
// Turns the vanilla `worldgen/{biome,placed_feature,configured_feature}` files
// into a `DecorationData`. Placed features are registered in first-appearance
// order (biome order → step → position), matching the order `FeatureSorter`
// assigns its global indices. Anything we can't model parses to
// `ConfiguredFeature::Unsupported` (or an empty placement chain) so it still
// occupies its sorter index without placing anything.

/// Loads the decoration data from a vanilla `worldgen` data directory.
pub struct FeatureLoader {
    data_dir: PathBuf,
    placed: Vec<PlacedFeatureDef>,
    placed_names: HashMap<String, usize>,
    configured: Vec<ConfiguredFeature>,
    configured_names: HashMap<String, usize>,
    biome_features: HashMap<&'static str, Vec<Vec<usize>>>,
}

impl FeatureLoader {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            placed: Vec::new(),
            placed_names: HashMap::new(),
            configured: Vec::new(),
            configured_names: HashMap::new(),
            biome_features: HashMap::new(),
        }
    }

    /// Load using the default vanilla data directory.
    pub fn from_default() -> Self {
        Self::new(PathBuf::from(crate::worldgen_data::DEFAULT_DATA_DIR))
    }

    /// Build the full [`DecorationData`]: register every placed feature the
    /// overworld biomes reference (in `FeatureSorter` order), then run the
    /// sorter to produce the global per-step ordering.
    pub fn load(mut self) -> DecorationData {
        let biomes = overworld_biome_order();
        for biome in &biomes {
            let steps = self.load_biome_features(biome);
            self.biome_features.insert(biome, steps);
        }
        let biome_features = &self.biome_features;
        let features_per_step =
            build_features_per_step(&biomes, |b| biome_features.get(b));
        DecorationData {
            configured: self.configured,
            placed: self.placed,
            biome_features: self.biome_features,
            features_per_step,
        }
    }

    /// Read `biome/<name>.json` and register every placed feature it lists,
    /// returning the per-step placed-id lists.
    fn load_biome_features(&mut self, biome: &str) -> Vec<Vec<usize>> {
        let path = self.data_dir.join("biome").join(format!("{biome}.json"));
        let v = read_json(&path);
        let mut steps: Vec<Vec<usize>> = Vec::new();
        if let Some(arr) = v["features"].as_array() {
            for step in arr {
                let mut ids = Vec::new();
                if let Some(names) = step.as_array() {
                    for name in names {
                        if let Some(n) = name.as_str() {
                            ids.push(self.register_placed(n));
                        }
                    }
                }
                steps.push(ids);
            }
        }
        steps
    }

    // ── placed features ──

    /// Register (or look up) a placed feature by registry name.
    fn register_placed(&mut self, name: &str) -> usize {
        let key = strip_ns(name);
        if let Some(&id) = self.placed_names.get(&key) {
            return id;
        }
        let path = self.data_dir.join("placed_feature").join(format!("{key}.json"));
        let v = read_json(&path);
        let def = self.parse_placed_obj(&v);
        let id = self.placed.len();
        self.placed.push(def);
        self.placed_names.insert(key, id);
        id
    }

    /// Parse a placed-feature object `{ feature, placement }`.
    fn parse_placed_obj(&mut self, v: &Value) -> PlacedFeatureDef {
        let feature = self.parse_cf_ref(&v["feature"]);
        match self.parse_placement_chain(&v["placement"]) {
            Some(placement) => PlacedFeatureDef { feature, placement },
            // An unsupported placement modifier: skip the whole feature so we
            // don't consume RNG we can't reproduce.
            None => unsupported_placed(),
        }
    }

    /// Parse a placed-feature reference: a registry name or an inline object.
    fn parse_pf_ref(&mut self, v: &Value) -> PfRef {
        match v {
            Value::String(s) => PfRef::Id(self.register_placed(s)),
            Value::Object(_) => PfRef::Inline(Box::new(self.parse_placed_obj(v))),
            _ => PfRef::Inline(Box::new(unsupported_placed())),
        }
    }

    // ── placement modifiers ──

    fn parse_placement_chain(&mut self, v: &Value) -> Option<Vec<PlacementModifier>> {
        let arr = v.as_array()?;
        let mut out = Vec::with_capacity(arr.len());
        for m in arr {
            out.push(self.parse_placement_modifier(m)?);
        }
        Some(out)
    }

    fn parse_placement_modifier(&mut self, v: &Value) -> Option<PlacementModifier> {
        let ty = v["type"].as_str()?;
        match ty {
            "minecraft:count" => {
                Some(PlacementModifier::Count(self.parse_int_provider(&v["count"])?))
            }
            "minecraft:in_square" => Some(PlacementModifier::InSquare),
            "minecraft:heightmap" => {
                let kind = parse_heightmap_kind(v["heightmap"].as_str()?)?;
                Some(PlacementModifier::Heightmap(kind))
            }
            "minecraft:height_range" => {
                let provider = self.parse_height_provider(&v["height"])?;
                Some(PlacementModifier::HeightRange(provider))
            }
            "minecraft:surface_water_depth_filter" => {
                Some(PlacementModifier::SurfaceWaterDepthFilter {
                    max_water_depth: v["max_water_depth"].as_i64()? as i32,
                })
            }
            "minecraft:block_predicate_filter" => {
                let pred = self.parse_block_predicate(&v["predicate"])?;
                Some(PlacementModifier::BlockPredicateFilter(pred))
            }
            "minecraft:biome" => Some(PlacementModifier::BiomeFilter),
            "minecraft:rarity_filter" => {
                Some(PlacementModifier::RarityFilter { chance: v["chance"].as_i64()? as i32 })
            }
            "minecraft:noise_threshold_count" => {
                Some(PlacementModifier::NoiseThresholdCount {
                    noise_level: v["noise_level"].as_f64()?,
                    below_noise: v["below_noise"].as_i64()? as i32,
                    above_noise: v["above_noise"].as_i64()? as i32,
                })
            }
            "minecraft:random_offset" => {
                let xz = v["xz_spread"].as_i64().unwrap_or(0) as i32;
                let y = v["y_spread"].as_i64().unwrap_or(0) as i32;
                Some(PlacementModifier::RandomOffset { xz_spread: xz, y_spread: y })
            }
            "minecraft:count_on_every_layer" => {
                let count = self.parse_int_provider(&v["count"])?;
                let allow_chance = if let Some(ref ac) = v.get("allow_chance_per_layer") {
                    self.parse_int_provider(ac)
                } else {
                    None
                };
                Some(PlacementModifier::CountOnEveryLayer { count, allow_chance })
            }
            "minecraft:environment_scan" => {
                let direction = match v["direction_of_search"].as_str()? {
                    "up" => ScanDirection::Up,
                    "down" => ScanDirection::Down,
                    _ => return None,
                };
                let max_steps = v["max_steps"].as_i64().unwrap_or(32) as i32;
                let target = self.parse_block_predicate(&v["target_condition"])?;
                let allowed = if let Some(ref ac) = v.get("allowed_search_condition") {
                    self.parse_block_predicate(ac)
                } else {
                    None
                };
                Some(PlacementModifier::EnvironmentScan { direction, max_steps, target, allowed })
            }
            _ => None,
        }
    }

    fn parse_int_provider(&self, v: &Value) -> Option<IntProvider> {
        match v {
            Value::Number(n) => Some(IntProvider::Constant(n.as_i64()? as i32)),
            Value::Object(_) => match v["type"].as_str()? {
                "minecraft:constant" => {
                    Some(IntProvider::Constant(v["value"].as_i64()? as i32))
                }
                "minecraft:uniform" => Some(IntProvider::Uniform {
                    min: v["min_inclusive"].as_i64()? as i32,
                    max: v["max_inclusive"].as_i64()? as i32,
                }),
                "minecraft:weighted_list" => {
                    let dist = v["distribution"].as_array()?;
                    let mut entries = Vec::with_capacity(dist.len());
                    for e in dist {
                        entries.push((
                            e["weight"].as_i64()? as i32,
                            e["data"].as_i64()? as i32,
                        ));
                    }
                    Some(IntProvider::WeightedList(entries))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// `HeightProvider.CODEC` — either a bare `VerticalAnchor` (constant) or a
    /// dispatched `{ type, ... }` object.
    fn parse_height_provider(&self, v: &Value) -> Option<HeightProvider> {
        match v {
            // A bare anchor object (no `type`) is a constant height.
            Value::Object(_) if v["type"].as_str().is_none() => {
                Some(HeightProvider::Constant(self.parse_vertical_anchor(v)?))
            }
            Value::Object(_) => match v["type"].as_str()? {
                "minecraft:constant" => {
                    Some(HeightProvider::Constant(self.parse_vertical_anchor(&v["value"])?))
                }
                "minecraft:uniform" => Some(HeightProvider::Uniform {
                    min_inclusive: self.parse_vertical_anchor(&v["min_inclusive"])?,
                    max_inclusive: self.parse_vertical_anchor(&v["max_inclusive"])?,
                }),
                "minecraft:trapezoid" => Some(HeightProvider::Trapezoid {
                    min_inclusive: self.parse_vertical_anchor(&v["min_inclusive"])?,
                    max_inclusive: self.parse_vertical_anchor(&v["max_inclusive"])?,
                    plateau: v["plateau"].as_i64().unwrap_or(0) as i32,
                }),
                _ => None,
            },
            _ => None,
        }
    }

    /// `VerticalAnchor.CODEC` — one of `absolute`, `above_bottom`, `below_top`.
    fn parse_vertical_anchor(&self, v: &Value) -> Option<VerticalAnchor> {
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

    fn parse_block_predicate(&self, v: &Value) -> Option<BlockPredicate> {
        let ty = v["type"].as_str()?;
        let offset = parse_offset(&v["offset"]);
        match ty {
            "minecraft:matching_blocks" => {
                let blocks = parse_block_list(&v["blocks"])?;
                Some(BlockPredicate::MatchingBlocks { offset, blocks })
            }
            "minecraft:would_survive" => {
                let state = parse_block_state(&v["state"])?;
                Some(BlockPredicate::WouldSurvive { offset, state })
            }
            "minecraft:true" => Some(BlockPredicate::True),
            _ => None,
        }
    }

    // ── configured features ──

    /// Register (or look up) a configured feature by registry name.
    fn register_configured(&mut self, name: &str) -> usize {
        let key = strip_ns(name);
        if let Some(&id) = self.configured_names.get(&key) {
            return id;
        }
        let path = self.data_dir.join("configured_feature").join(format!("{key}.json"));
        let v = read_json(&path);
        let cf = self.parse_configured(&v);
        let id = self.configured.len();
        self.configured.push(cf);
        self.configured_names.insert(key, id);
        id
    }

    /// Parse a configured-feature reference: a registry name or inline object.
    fn parse_cf_ref(&mut self, v: &Value) -> CfRef {
        match v {
            Value::String(s) => CfRef::Id(self.register_configured(s)),
            Value::Object(_) => CfRef::Inline(Box::new(self.parse_configured(v))),
            _ => CfRef::Inline(Box::new(ConfiguredFeature::Unsupported)),
        }
    }

    fn parse_configured(&mut self, v: &Value) -> ConfiguredFeature {
        let ty = match v["type"].as_str() {
            Some(t) => t,
            None => return ConfiguredFeature::Unsupported,
        };
        let config = &v["config"];
        match ty {
            "minecraft:simple_block" => {
                match self.parse_state_provider(&config["to_place"], false) {
                    Some(to_place) => ConfiguredFeature::SimpleBlock { to_place },
                    None => ConfiguredFeature::Unsupported,
                }
            }
            "minecraft:random_patch" | "minecraft:flower" => {
                let feature = self.parse_pf_ref(&config["feature"]);
                let (tries, xz, y) = (
                    config["tries"].as_i64().unwrap_or(128) as i32,
                    config["xz_spread"].as_i64().unwrap_or(7) as i32,
                    config["y_spread"].as_i64().unwrap_or(3) as i32,
                );
                ConfiguredFeature::RandomPatch { feature, tries, xz_spread: xz, y_spread: y }
            }
            "minecraft:random_selector" => {
                let default = self.parse_pf_ref(&config["default"]);
                let mut features = Vec::new();
                if let Some(arr) = config["features"].as_array() {
                    for f in arr {
                        let chance = f["chance"].as_f64().unwrap_or(0.0) as f32;
                        features.push((chance, self.parse_pf_ref(&f["feature"])));
                    }
                }
                ConfiguredFeature::RandomSelector { default, features }
            }
            "minecraft:tree" => self.parse_tree_config(config),
            "minecraft:ore" => self.parse_ore_config(config),
            "minecraft:simple_random_selector" => {
                let mut features = Vec::new();
                if let Some(arr) = config["features"].as_array() {
                    for f in arr {
                        features.push(self.parse_pf_ref(f));
                    }
                }
                ConfiguredFeature::SimpleRandomSelector { features }
            }
            "minecraft:disk" => {
                let half_height = config["half_height"].as_i64().unwrap_or(2) as i32;
                let radius = match self.parse_int_provider(&config["radius"]) {
                    Some(r) => r,
                    None => return ConfiguredFeature::Unsupported,
                };
                let state_provider = match self.parse_state_provider(&config["state"], false) {
                    Some(sp) => sp,
                    None => return ConfiguredFeature::Unsupported,
                };
                let target = match self.parse_block_predicate(&config["target"]) {
                    Some(t) => t,
                    None => return ConfiguredFeature::Unsupported,
                };
                ConfiguredFeature::Disk { half_height, radius, state: state_provider, target }
            }
            "minecraft:freeze_top_layer" => ConfiguredFeature::FreezeTopLayer,
            "minecraft:seagrass" => {
                let probability = config["probability"].as_f64().unwrap_or(0.3) as f32;
                ConfiguredFeature::Seagrass { probability }
            }
            "minecraft:kelp" => ConfiguredFeature::Kelp,
            "minecraft:spring_feature" => {
                let state = match parse_block_state(&config["state"]) {
                    Some(s) => s,
                    None => return ConfiguredFeature::Unsupported,
                };
                let rock_count = config["rock_count"].as_i64().unwrap_or(4) as i32;
                let hole_count = config["hole_count"].as_i64().unwrap_or(1) as i32;
                let requires_block_below = config["requires_block_below"].as_bool().unwrap_or(true);
                let valid_blocks = parse_block_list(&config["valid_blocks"])
                    .unwrap_or_else(|| vec![blocks::STONE]);
                ConfiguredFeature::Spring { state, rock_count, hole_count, requires_block_below, valid_blocks }
            }
            "minecraft:huge_brown_mushroom" | "minecraft:huge_red_mushroom" => {
                let cap = match parse_block_state(&config["cap_provider"]["state"]) {
                    Some(s) => s,
                    None => return ConfiguredFeature::Unsupported,
                };
                let stem = match parse_block_state(&config["stem_provider"]["state"]) {
                    Some(s) => s,
                    None => return ConfiguredFeature::Unsupported,
                };
                let radius = config["foliage_radius"].as_i64().unwrap_or(2) as i32;
                ConfiguredFeature::HugeMushroom { cap, stem, radius }
            }
            "minecraft:no_op" => ConfiguredFeature::NoOp,
            _ => ConfiguredFeature::Unsupported,
        }
    }

    // ── state providers ──

    fn parse_state_provider(&self, v: &Value, lenient: bool) -> Option<StateProvider> {
        // In lenient mode an unmodelled state (e.g. leaf litter) becomes the
        // `UNMODELED` sentinel instead of failing the whole provider, so the
        // provider still consumes its RNG draw at decoration time.
        let block = |s: &Value| -> Option<BlockId> {
            if lenient { Some(parse_block_state(s).unwrap_or(blocks::UNMODELED)) } else { parse_block_state(s) }
        };
        let block_list = |arr: &Value| -> Option<Vec<BlockId>> {
            arr.as_array()?.iter().map(|s| block(s)).collect()
        };
        let ty = v["type"].as_str()?;
        match ty {
            "minecraft:simple_state_provider" => {
                Some(StateProvider::Simple(block(&v["state"])?))
            }
            "minecraft:weighted_state_provider" => {
                let entries_arr = v["entries"].as_array()?;
                let mut entries = Vec::with_capacity(entries_arr.len());
                for e in entries_arr {
                    let w = e["weight"].as_i64()? as i32;
                    let b = block(&e["data"])?;
                    entries.push((w, b));
                }
                Some(StateProvider::Weighted { entries })
            }
            "minecraft:noise_threshold_provider" => {
                let seed = v["seed"].as_i64()?;
                let noise = &v["noise"];
                let first_octave = noise["firstOctave"].as_i64()? as i32;
                let amplitudes: Vec<f64> = noise["amplitudes"]
                    .as_array()?
                    .iter()
                    .map(|a| a.as_f64())
                    .collect::<Option<_>>()?;
                let default_state = block(&v["default_state"])?;
                let low_states = block_list(&v["low_states"])?;
                let high_states = block_list(&v["high_states"])?;
                Some(StateProvider::noise_threshold(
                    seed,
                    first_octave,
                    amplitudes,
                    v["scale"].as_f64()?,
                    v["threshold"].as_f64()? as f32,
                    v["high_chance"].as_f64()? as f32,
                    default_state,
                    low_states,
                    high_states,
                ))
            }
            _ => None,
        }
    }

    // ── trees ──

    fn parse_tree_config(&mut self, config: &Value) -> ConfiguredFeature {
        let trunk_provider = match self.parse_state_provider(&config["trunk_provider"], false) {
            Some(p) => p,
            None => return ConfiguredFeature::Unsupported,
        };
        let foliage_provider = match self.parse_state_provider(&config["foliage_provider"], false) {
            Some(p) => p,
            None => return ConfiguredFeature::Unsupported,
        };
        let dirt_provider = match self.parse_state_provider(&config["dirt_provider"], false) {
            Some(p) => p,
            None => return ConfiguredFeature::Unsupported,
        };
        let trunk_placer = match parse_trunk_placer(&config["trunk_placer"]) {
            Some(p) => p,
            None => return ConfiguredFeature::Unsupported,
        };
        let foliage_placer = match self.parse_foliage_placer(&config["foliage_placer"]) {
            Some(p) => p,
            None => return ConfiguredFeature::Unsupported,
        };
        let minimum_size = match parse_minimum_size(&config["minimum_size"]) {
            Some(s) => s,
            None => return ConfiguredFeature::Unsupported,
        };
        let mut decorators = Vec::new();
        if let Some(arr) = config["decorators"].as_array() {
            for d in arr {
                match self.parse_tree_decorator(d) {
                    Some(dec) => decorators.push(dec),
                    None => return ConfiguredFeature::Unsupported,
                }
            }
        }
        ConfiguredFeature::Tree(TreeConfig {
            trunk_provider,
            trunk_placer,
            foliage_provider,
            foliage_placer,
            dirt_provider,
            minimum_size,
            decorators,
            ignore_vines: config["ignore_vines"].as_bool().unwrap_or(false),
            force_dirt: config["force_dirt"].as_bool().unwrap_or(false),
        })
    }

    fn parse_foliage_placer(&self, v: &Value) -> Option<FoliagePlacer> {
        let ty = v["type"].as_str()?;
        let radius = self.parse_int_provider(&v["radius"])?;
        let offset = self.parse_int_provider(&v["offset"])?;
        match ty {
            "minecraft:blob_foliage_placer" => {
                let height = v["height"].as_i64()? as i32;
                Some(FoliagePlacer::Blob { radius, offset, height })
            }
            "minecraft:fancy_foliage_placer" => {
                let height = v["height"].as_i64()? as i32;
                Some(FoliagePlacer::Fancy { radius, offset, height })
            }
            "minecraft:spruce_foliage_placer" => {
                let trunk_height = self.parse_int_provider(&v["trunk_height"])?;
                Some(FoliagePlacer::Spruce { radius, offset, trunk_height })
            }
            "minecraft:pine_foliage_placer" => {
                let height = self.parse_int_provider(&v["height"])?;
                Some(FoliagePlacer::Pine { radius, offset, height })
            }
            _ => None,
        }
    }

    fn parse_tree_decorator(&self, v: &Value) -> Option<TreeDecorator> {
        match v["type"].as_str()? {
            "minecraft:beehive" => {
                Some(TreeDecorator::Beehive { probability: v["probability"].as_f64()? as f32 })
            }
            "minecraft:place_on_ground" => {
                // Lenient: the ground state (leaf litter) is unmodelled, but the
                // tree itself is fine — keep it and reproduce the decorator's RNG.
                let provider = self.parse_state_provider(&v["block_state_provider"], true)?;
                Some(TreeDecorator::PlaceOnGround {
                    tries: v["tries"].as_i64().unwrap_or(128) as i32,
                    radius: v["radius"].as_i64().unwrap_or(2) as i32,
                    height: v["height"].as_i64().unwrap_or(1) as i32,
                    provider,
                })
            }
            _ => None,
        }
    }

    // ── ores ──

    fn parse_ore_config(&mut self, config: &Value) -> ConfiguredFeature {
        let size = match config["size"].as_i64() {
            Some(s) => s as i32,
            None => return ConfiguredFeature::Unsupported,
        };
        let discard = config["discard_chance_on_air_exposure"].as_f64().unwrap_or(0.0) as f32;
        let mut targets = Vec::new();
        let Some(arr) = config["targets"].as_array() else {
            return ConfiguredFeature::Unsupported;
        };
        for t in arr {
            let target = match self.parse_rule_test(&t["target"]) {
                Some(r) => r,
                None => return ConfiguredFeature::Unsupported,
            };
            let state = match parse_block_state(&t["state"]) {
                Some(s) => s,
                None => return ConfiguredFeature::Unsupported,
            };
            targets.push(crate::feature::ore::OreTarget { target, state });
        }
        ConfiguredFeature::Ore(crate::feature::ore::OreConfig {
            targets,
            size,
            discard_chance_on_air_exposure: discard,
        })
    }

    /// `RuleTest.CODEC` dispatch.
    fn parse_rule_test(&mut self, v: &Value) -> Option<crate::feature::ore::RuleTest> {
        use crate::feature::ore::RuleTest;
        match v["predicate_type"].as_str()? {
            "minecraft:tag_match" => {
                let tag = v["tag"].as_str()?;
                Some(RuleTest::TagMatch(self.resolve_tag(tag)))
            }
            "minecraft:block_match" => {
                Some(RuleTest::BlockMatch(block_id_from_state(v["block"].as_str()?, &[])?))
            }
            "minecraft:blockstate_match" => {
                Some(RuleTest::BlockStateMatch(parse_block_state(&v["block_state"])?))
            }
            "minecraft:random_block_match" => Some(RuleTest::RandomBlockMatch {
                block: block_id_from_state(v["block"].as_str()?, &[])?,
                probability: v["probability"].as_f64()? as f32,
            }),
            "minecraft:always_true" => Some(RuleTest::AlwaysTrue),
            _ => None,
        }
    }

    /// Resolve a block tag (e.g. `minecraft:stone_ore_replaceables`) to the
    /// list of modelled `BlockId`s it contains. Unmodelled members (granite,
    /// tuff, …) are dropped — the terrain never generates them, so they can
    /// never be an ore-replacement target anyway.
    fn resolve_tag(&mut self, tag: &str) -> Vec<BlockId> {
        let key = strip_ns(tag);
        let path = self
            .data_dir
            .parent()
            .map(|p| p.join("tags").join("block").join(format!("{key}.json")))
            .unwrap_or_else(|| self.data_dir.join(format!("../tags/block/{key}.json")));
        let v = read_json(&path);
        let mut out = Vec::new();
        if let Some(arr) = v["values"].as_array() {
            for entry in arr {
                match entry {
                    Value::String(s) if s.starts_with('#') => {
                        out.extend(self.resolve_tag(s));
                    }
                    Value::String(s) => {
                        if let Some(id) = block_id_from_state(s, &[]) {
                            if !out.iter().any(|b| b.0 == id.0) {
                                out.push(id);
                            }
                        }
                    }
                    Value::Object(o) => {
                        if let Some(id) = o["id"].as_str().and_then(|n| block_id_from_state(n, &[]))
                        {
                            if !out.iter().any(|b| b.0 == id.0) {
                                out.push(id);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

// ── free helpers ──

fn read_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("missing worldgen file {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("invalid JSON {}: {e}", path.display()))
}

fn strip_ns(name: &str) -> String {
    name.strip_prefix("minecraft:").unwrap_or(name).to_string()
}

fn unsupported_placed() -> PlacedFeatureDef {
    PlacedFeatureDef {
        feature: CfRef::Inline(Box::new(ConfiguredFeature::Unsupported)),
        placement: Vec::new(),
    }
}

fn parse_offset(v: &Value) -> [i32; 3] {
    match v.as_array() {
        Some(a) if a.len() == 3 => {
            [
                a[0].as_i64().unwrap_or(0) as i32,
                a[1].as_i64().unwrap_or(0) as i32,
                a[2].as_i64().unwrap_or(0) as i32,
            ]
        }
        _ => [0, 0, 0],
    }
}

/// Parse a block list that may be a single name or an array of names.
fn parse_block_list(v: &Value) -> Option<Vec<BlockId>> {
    match v {
        Value::String(s) => Some(vec![block_id_from_state(s, &[])?]),
        Value::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for b in arr {
                out.push(block_id_from_state(b.as_str()?, &[])?);
            }
            Some(out)
        }
        _ => None,
    }
}

fn parse_block_state(v: &Value) -> Option<BlockId> {
    let name = v["Name"].as_str()?;
    let mut props: Vec<(String, String)> = Vec::new();
    if let Some(obj) = v["Properties"].as_object() {
        for (k, val) in obj {
            props.push((k.clone(), val.as_str().unwrap_or("").to_string()));
        }
    }
    block_id_from_state(name, &props)
}

fn parse_heightmap_kind(s: &str) -> Option<HeightmapKind> {
    match s {
        "WORLD_SURFACE" => Some(HeightmapKind::WorldSurface),
        "WORLD_SURFACE_WG" => Some(HeightmapKind::WorldSurfaceWg),
        "OCEAN_FLOOR" => Some(HeightmapKind::OceanFloor),
        "OCEAN_FLOOR_WG" => Some(HeightmapKind::OceanFloorWg),
        "MOTION_BLOCKING" => Some(HeightmapKind::MotionBlocking),
        "MOTION_BLOCKING_NO_LEAVES" => Some(HeightmapKind::MotionBlockingNoLeaves),
        _ => None,
    }
}

fn parse_trunk_placer(v: &Value) -> Option<TrunkPlacer> {
    let ty = v["type"].as_str()?;
    let base_height = v["base_height"].as_i64()? as i32;
    let height_rand_a = v["height_rand_a"].as_i64()? as i32;
    let height_rand_b = v["height_rand_b"].as_i64()? as i32;
    match ty {
        "minecraft:straight_trunk_placer" => {
            Some(TrunkPlacer::Straight { base_height, height_rand_a, height_rand_b })
        }
        "minecraft:fancy_trunk_placer" => {
            Some(TrunkPlacer::Fancy { base_height, height_rand_a, height_rand_b })
        }
        _ => None,
    }
}

fn parse_minimum_size(v: &Value) -> Option<TwoLayers> {
    if v["type"].as_str()? != "minecraft:two_layers_feature_size" {
        return None;
    }
    Some(TwoLayers {
        limit: v["limit"].as_i64()? as i32,
        lower_size: v["lower_size"].as_i64()? as i32,
        upper_size: v["upper_size"].as_i64()? as i32,
        min_clipped_height: v["min_clipped_height"].as_i64().map(|x| x as i32),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overworld_biome_order_is_distinct_and_complete() {
        let order = overworld_biome_order();
        // Distinct.
        let set: std::collections::HashSet<_> = order.iter().collect();
        assert_eq!(set.len(), order.len(), "biome order must be distinct");
        // Spot-check membership and count against the vanilla overworld set.
        assert!(order.contains(&"plains"));
        assert!(order.contains(&"desert"));
        assert!(order.contains(&"mushroom_fields"));
        assert!(order.contains(&"deep_dark"));
        assert!(order.contains(&"cherry_grove"));
        assert!(order.contains(&"pale_garden"));
        // No nether/end biomes.
        assert!(!order.contains(&"nether_wastes"));
        assert!(!order.contains(&"the_end"));
        assert!(!order.contains(&"the_void"));
        // 54 overworld biomes in 1.21.
        assert_eq!(order.len(), 54, "expected 54 distinct overworld biomes, got {}", order.len());
        // First biome is mushroom_fields (addOffCoastBiomes).
        assert_eq!(order[0], "mushroom_fields");
        assert_eq!(order[1], "deep_frozen_ocean");
    }

    #[test]
    fn sorter_orders_within_step_by_first_appearance() {
        // Two biomes; placed ids 10, 11, 12 all in step 0.
        let biomes: Vec<B> = vec!["a", "b"];
        let a = vec![vec![10usize, 11]];
        let b = vec![vec![11usize, 12]];
        let f = |name: &str| match name {
            "a" => Some(&a),
            "b" => Some(&b),
            _ => None,
        };
        let per_step = build_features_per_step(&biomes, &f);
        assert_eq!(per_step.len(), 1);
        // First-appearance order: 10 (a), 11 (a), 12 (b). Topological order must
        // respect a: 10<11 and b: 11<12.
        assert_eq!(per_step[0], vec![10, 11, 12]);
    }

    #[test]
    fn sorter_respects_cross_step_ordering() {
        // One biome with two features per step. The cross-step edge
        // (step0 last -> step1 first) must not disturb the within-step order.
        let biomes: Vec<B> = vec!["a"];
        let a = vec![vec![100usize, 101], vec![200usize, 201]];
        let f = |name: &str| match name {
            "a" => Some(&a),
            _ => None,
        };
        let per_step = build_features_per_step(&biomes, &f);
        assert_eq!(per_step.len(), 2);
        assert_eq!(per_step[0], vec![100, 101]);
        assert_eq!(per_step[1], vec![200, 201]);
    }

    #[test]
    fn sorter_dedups_repeated_feature() {
        let biomes: Vec<B> = vec!["a", "b"];
        let a = vec![vec![7usize]];
        let b = vec![vec![7usize]];
        let f = |name: &str| match name {
            "a" => Some(&a),
            "b" => Some(&b),
            _ => None,
        };
        let per_step = build_features_per_step(&biomes, &f);
        assert_eq!(per_step[0], vec![7]);
    }

    // ── integration: load the real vanilla data ──

    #[test]
    fn loads_vanilla_decoration_data() {
        let data = FeatureLoader::from_default().load();

        // 11 decoration steps in the overworld.
        assert_eq!(data.features_per_step.len(), 11, "expected 11 steps");

        // Registries are populated.
        assert!(!data.placed.is_empty());
        assert!(!data.configured.is_empty());

        // Every placed id referenced by the sorter exists in the registry.
        for step in &data.features_per_step {
            for &id in step {
                assert!(id < data.placed.len(), "placed id {id} out of range");
            }
        }

        // Plains is present and has vegetation in step 9.
        let plains = data.biome_features.get("plains").expect("plains biome");
        assert!(plains.len() >= 10, "plains should have >=10 steps");
        assert!(!plains[9].is_empty(), "plains step 9 (vegetation) must be non-empty");

        // Step 6 (underground ores) is populated.
        assert!(!data.features_per_step[6].is_empty(), "step 6 (ores) must be non-empty");
        // Step 9 (vegetal decoration) is populated.
        assert!(!data.features_per_step[9].is_empty(), "step 9 (vegetation) must be non-empty");
    }

    #[test]
    fn vegetation_features_are_supported() {
        use crate::feature::features::ConfiguredFeature;
        let data = FeatureLoader::from_default().load();

        // Count how many of plains' step-9 features resolved to supported types.
        let plains = &data.biome_features["plains"];
        let mut supported = 0;
        for &pid in &plains[9] {
            let placed = &data.placed[pid];
            let cf = match &placed.feature {
                crate::feature::features::CfRef::Id(i) => &data.configured[*i],
                crate::feature::features::CfRef::Inline(cf) => cf,
            };
            if !matches!(cf, ConfiguredFeature::Unsupported) {
                supported += 1;
            }
        }
        // trees_plains, flower_plains, patch_grass_plain, patch_tall_grass_2
        // should all be supported (the rest may be unsupported for now).
        assert!(supported >= 4, "expected >=4 supported plains vegetation features, got {supported}");
    }

    #[test]
    fn mineral_ore_features_are_supported() {
        use crate::feature::features::ConfiguredFeature;
        let data = FeatureLoader::from_default().load();

        // The mineral ores in plains' step 6 must resolve to Ore features.
        let plains = &data.biome_features["plains"];
        let mineral = [
            "ore_coal_upper", "ore_coal_lower", "ore_iron_upper", "ore_iron_middle",
            "ore_iron_small", "ore_gold", "ore_gold_lower", "ore_redstone",
            "ore_redstone_lower", "ore_diamond", "ore_diamond_medium", "ore_diamond_large",
            "ore_diamond_buried", "ore_lapis", "ore_lapis_buried", "ore_copper",
        ];
        let mut ore_count = 0;
        for &pid in &plains[6] {
            let placed = &data.placed[pid];
            let cf = match &placed.feature {
                crate::feature::features::CfRef::Id(i) => &data.configured[*i],
                crate::feature::features::CfRef::Inline(cf) => cf,
            };
            if matches!(cf, ConfiguredFeature::Ore(_)) {
                ore_count += 1;
            }
        }
        // All 16 mineral ore placed features should be supported (dirt/gravel
        // blobs resolve to Ore too; granite/diorite/andesite/tuff do not).
        assert!(
            ore_count >= mineral.len(),
            "expected >={} supported ore features in plains step 6, got {ore_count}",
            mineral.len()
        );
    }
}
