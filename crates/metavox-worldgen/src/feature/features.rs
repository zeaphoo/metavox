//! Configured/placed feature data model and the placement drivers for the
//! non-tree vegetation features (`simple_block`, `random_patch`, `flower`,
//! `random_selector`, `no_op`). Trees live in [`crate::feature::tree`].
//!
//! The model mirrors MC's registry structure: biomes reference registered
//! *placed* features by id; a placed feature pairs a *configured* feature
//! (by id or inline) with a placement-modifier chain; `random_patch` and
//! `random_selector` nest further placed features (by id or inline).

use metavox_core::block::BlockId;

use crate::blocks;
use crate::feature::blocks as fb;
use crate::feature::placement::{BlockPredicate, IntProvider, run_placement, PlacementCtx, PlacementModifier};
use crate::feature::provider::StateProvider;
use crate::feature::region::{DecorWrite, DecorationRegion};
use crate::feature::tree::{self, TreeConfig};
use crate::random::WorldgenRandom;
use std::collections::HashMap;

/// Reference to a configured feature: a registered id or an inline definition.
#[derive(Clone, Debug)]
pub enum CfRef {
    Id(usize),
    Inline(Box<ConfiguredFeature>),
}

/// Reference to a placed feature: a registered id or an inline definition.
#[derive(Clone, Debug)]
pub enum PfRef {
    Id(usize),
    Inline(Box<PlacedFeatureDef>),
}

/// A placed feature: a configured feature plus its placement-modifier chain.
#[derive(Clone, Debug)]
pub struct PlacedFeatureDef {
    pub feature: CfRef,
    pub placement: Vec<PlacementModifier>,
}

/// A configured feature.
#[derive(Clone, Debug)]
pub enum ConfiguredFeature {
    /// `minecraft:simple_block`.
    SimpleBlock { to_place: StateProvider },
    /// `minecraft:random_patch` and `minecraft:flower` (identical logic).
    RandomPatch { feature: PfRef, tries: i32, xz_spread: i32, y_spread: i32 },
    /// `minecraft:random_selector`.
    RandomSelector { default: PfRef, features: Vec<(f32, PfRef)> },
    /// `minecraft:tree`.
    Tree(TreeConfig),
    /// `minecraft:ore`.
    Ore(crate::feature::ore::OreConfig),
    /// `minecraft:simple_random_selector` — equal-weight random choice.
    SimpleRandomSelector { features: Vec<PfRef> },
    /// `minecraft:disk` — places a disk-shaped patch of blocks (sand/clay/gravel).
    Disk { half_height: i32, radius: IntProvider, state: StateProvider, target: BlockPredicate },
    /// `minecraft:freeze_top_layer` — places snow/ice in cold biomes.
    FreezeTopLayer,
    /// `minecraft:seagrass` — places seagrass or tall seagrass underwater.
    Seagrass { probability: f32 },
    /// `minecraft:kelp` — places kelp columns underwater.
    Kelp,
    /// `minecraft:spring_feature` — water/lava springs in caves and mountains.
    Spring { state: BlockId, rock_count: i32, hole_count: i32, requires_block_below: bool, valid_blocks: Vec<BlockId> },
    /// `minecraft:huge_brown_mushroom` / `minecraft:huge_red_mushroom`.
    HugeMushroom { cap: BlockId, stem: BlockId, radius: i32 },
    /// `minecraft:no_op`.
    NoOp,
    /// A feature type we haven't ported yet (or one that references unmodelled
    /// blocks). It still occupies a `FeatureSorter` index — so every other
    /// feature keeps its exact `featureIndex` and RNG stream — but places
    /// nothing. Safe because `setFeatureSeed` reseeds per feature.
    Unsupported,
}

/// Everything the decoration pass needs: the registered feature tables, the
/// per-biome feature lists, and the `FeatureSorter` global per-step ordering.
pub struct DecorationData {
    /// Registered configured features (index = id).
    pub configured: Vec<ConfiguredFeature>,
    /// Registered placed features (index = id).
    pub placed: Vec<PlacedFeatureDef>,
    /// Biome name → step → list of registered placed-feature ids.
    pub biome_features: HashMap<&'static str, Vec<Vec<usize>>>,
    /// `FeatureSorter` output: step → ordered placed-feature ids. The position
    /// of an id in this list is the `featureIndex` used by `setFeatureSeed`.
    pub features_per_step: Vec<Vec<usize>>,
}

impl DecorationData {
    fn resolve_cf<'a>(r: &'a CfRef, data: &'a DecorationData) -> &'a ConfiguredFeature {
        match r {
            CfRef::Id(i) => &data.configured[*i],
            CfRef::Inline(cf) => cf,
        }
    }

    fn resolve_pf<'a>(r: &'a PfRef, data: &'a DecorationData) -> &'a PlacedFeatureDef {
        match r {
            PfRef::Id(i) => &data.placed[*i],
            PfRef::Inline(pf) => pf,
        }
    }

    /// Whether a biome (by name) lists a registered placed feature anywhere in
    /// its feature steps — mirrors `BiomeGenerationSettings.hasFeature`.
    pub fn biome_has_feature(&self, biome: &str, placed_id: usize) -> bool {
        self.biome_features
            .get(biome)
            .map(|steps| steps.iter().any(|s| s.contains(&placed_id)))
            .unwrap_or(false)
    }

    /// Place a registered placed feature (top-level, with biome check). This is
    /// the entry point the decorator calls per feature index.
    pub fn place_top(
        &self,
        placed_id: usize,
        region: &mut DecorationRegion,
        writes: &mut Vec<DecorWrite>,
        rng: &mut WorldgenRandom,
        origin: (i32, i32, i32),
        biome_at: &dyn Fn(i32, i32, i32) -> &'static str,
    ) -> bool {
        let placed = &self.placed[placed_id];
        let has = |biome: &str, id: usize| self.biome_has_feature(biome, id);
        place_placed(
            placed,
            Some(placed_id),
            self,
            region,
            writes,
            rng,
            origin,
            biome_at,
            &has,
        )
    }
}

pub(crate) fn set_block(
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    x: i32,
    y: i32,
    z: i32,
    block: BlockId,
) {
    if region.set_block(x, y, z, block) {
        writes.push(DecorWrite { x, y, z, block });
    }
}

/// `PlacedFeature.placeWithContext` — run the placement chain from `origin`,
/// then place the configured feature at every surviving position.
fn place_placed(
    placed: &PlacedFeatureDef,
    placed_id: Option<usize>,
    data: &DecorationData,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    origin: (i32, i32, i32),
    biome_at: &dyn Fn(i32, i32, i32) -> &'static str,
    biome_has_feature: &dyn Fn(&str, usize) -> bool,
) -> bool {
    let positions = {
        let ctx = PlacementCtx {
            region: &*region,
            biome_at,
            biome_has_feature,
            top_feature_id: placed_id,
        };
        run_placement(&placed.placement, &ctx, rng, origin)
    };
    let cf = DecorationData::resolve_cf(&placed.feature, data);
    let mut any = false;
    for pos in positions {
        if place_configured(cf, data, region, writes, rng, pos, biome_at, biome_has_feature) {
            any = true;
        }
    }
    any
}

/// `ConfiguredFeature.place` — dispatch on the feature type.
fn place_configured(
    cf: &ConfiguredFeature,
    data: &DecorationData,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    pos: (i32, i32, i32),
    biome_at: &dyn Fn(i32, i32, i32) -> &'static str,
    biome_has_feature: &dyn Fn(&str, usize) -> bool,
) -> bool {
    match cf {
        ConfiguredFeature::SimpleBlock { to_place } => {
            place_simple_block(to_place, region, writes, rng, pos)
        }
        ConfiguredFeature::RandomPatch { feature, tries, xz_spread, y_spread } => {
            place_random_patch(
                feature, *tries, *xz_spread, *y_spread, data, region, writes, rng, pos,
                biome_at, biome_has_feature,
            )
        }
        ConfiguredFeature::RandomSelector { default, features } => {
            place_random_selector(
                default, features, data, region, writes, rng, pos, biome_at, biome_has_feature,
            )
        }
        ConfiguredFeature::SimpleRandomSelector { features } => {
            place_simple_random_selector(
                features, data, region, writes, rng, pos, biome_at, biome_has_feature,
            )
        }
        ConfiguredFeature::Disk { half_height, radius, state, target } => {
            place_disk(*half_height, radius, state, target, region, writes, rng, pos)
        }
        ConfiguredFeature::FreezeTopLayer => {
            place_freeze_top_layer(region, writes, pos, biome_at)
        }
        ConfiguredFeature::Seagrass { probability } => {
            place_seagrass(*probability, region, writes, rng, pos)
        }
        ConfiguredFeature::Kelp => {
            place_kelp(region, writes, rng, pos)
        }
        ConfiguredFeature::Spring { state, rock_count, hole_count, requires_block_below, valid_blocks } => {
            place_spring(*state, *rock_count, *hole_count, *requires_block_below, valid_blocks, region, writes, pos)
        }
        ConfiguredFeature::HugeMushroom { cap, stem, radius } => {
            place_huge_mushroom(*cap, *stem, *radius, region, writes, rng, pos)
        }
        ConfiguredFeature::Tree(config) => tree::place_tree(config, region, writes, rng, pos),
        ConfiguredFeature::Ore(config) => {
            crate::feature::ore::place_ore(config, region, writes, rng, pos)
        }
        ConfiguredFeature::NoOp => true,
        ConfiguredFeature::Unsupported => false,
    }
}

/// `SimpleBlockFeature.place`.
fn place_simple_block(
    to_place: &StateProvider,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    pos: (i32, i32, i32),
) -> bool {
    let (x, y, z) = pos;
    let state = to_place.get_state(rng, x, y, z);
    let below = region.get_block(x, y - 1, z);
    if !fb::can_survive_on(state, below) {
        return false;
    }
    if fb::is_double_plant(state) {
        // `DoublePlantBlock`: needs air above, then `placeAt` sets both halves.
        if region.get_block(x, y + 1, z).0 != blocks::AIR.0 {
            return false;
        }
        let lower = fb::double_plant_lower(state);
        let upper = fb::double_plant_upper(lower);
        set_block(region, writes, x, y, z, lower);
        set_block(region, writes, x, y + 1, z, upper);
    } else {
        set_block(region, writes, x, y, z, state);
    }
    true
}

/// `RandomPatchFeature.place` (also `FlowerFeature`, which is identical).
fn place_random_patch(
    feature: &PfRef,
    tries: i32,
    xz_spread: i32,
    y_spread: i32,
    data: &DecorationData,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    pos: (i32, i32, i32),
    biome_at: &dyn Fn(i32, i32, i32) -> &'static str,
    biome_has_feature: &dyn Fn(&str, usize) -> bool,
) -> bool {
    let placed = DecorationData::resolve_pf(feature, data);
    let j = xz_spread + 1;
    let k = y_spread + 1;
    let mut count = 0;
    for _ in 0..tries {
        let ox = rng.next_int_bounded(j) - rng.next_int_bounded(j);
        let oy = rng.next_int_bounded(k) - rng.next_int_bounded(k);
        let oz = rng.next_int_bounded(j) - rng.next_int_bounded(j);
        let p = (pos.0 + ox, pos.1 + oy, pos.2 + oz);
        // Inner placed features use `PlacedFeature.place` (no biome check).
        if place_placed(
            placed, None, data, region, writes, rng, p, biome_at, biome_has_feature,
        ) {
            count += 1;
        }
    }
    count > 0
}

/// `RandomSelectorFeature.place`.
fn place_random_selector(
    default: &PfRef,
    features: &[(f32, PfRef)],
    data: &DecorationData,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    pos: (i32, i32, i32),
    biome_at: &dyn Fn(i32, i32, i32) -> &'static str,
    biome_has_feature: &dyn Fn(&str, usize) -> bool,
) -> bool {
    for (chance, pf) in features {
        if rng.next_float() < *chance {
            let placed = DecorationData::resolve_pf(pf, data);
            return place_placed(
                placed, None, data, region, writes, rng, pos, biome_at, biome_has_feature,
            );
        }
    }
    let placed = DecorationData::resolve_pf(default, data);
    place_placed(
        placed, None, data, region, writes, rng, pos, biome_at, biome_has_feature,
    )
}

/// `SimpleRandomSelectorFeature.place` — picks one feature at random from a
/// list (equal weight). Mirrors `getRandom` → pick a random PfRef.
fn place_simple_random_selector(
    features: &[PfRef],
    data: &DecorationData,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    pos: (i32, i32, i32),
    biome_at: &dyn Fn(i32, i32, i32) -> &'static str,
    biome_has_feature: &dyn Fn(&str, usize) -> bool,
) -> bool {
    if features.is_empty() {
        return false;
    }
    let idx = rng.next_int_bounded(features.len() as i32) as usize;
    let placed = DecorationData::resolve_pf(&features[idx], data);
    place_placed(
        placed, None, data, region, writes, rng, pos, biome_at, biome_has_feature,
    )
}

/// `DiskFeature.place` — iterates positions within a cylinder and places the
/// state provider wherever the target predicate matches. Radius is sampled once
/// from the `IntProvider`.
fn place_disk(
    half_height: i32,
    radius: &IntProvider,
    state: &StateProvider,
    target: &BlockPredicate,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    pos: (i32, i32, i32),
) -> bool {
    let r = radius.sample(rng) as f64;
    let r_sq = r * r + 0.5; // MC adds 0.5 to the squared radius check
    let mut placed = false;
    for dy in -half_height..=half_height {
        for dx in -(r as i32)..=r as i32 {
            for dz in -(r as i32)..=r as i32 {
                if (dx as f64) * (dx as f64) + (dz as f64) * (dz as f64) <= r_sq {
                    let wx = pos.0 + dx;
                    let wy = pos.1 + dy;
                    let wz = pos.2 + dz;
                    if target.test(region, wx, wy, wz) {
                        let b = state.get_state(rng, wx, wy, wz);
                        if b.0 != blocks::UNMODELED.0 {
                            set_block(region, writes, wx, wy, wz, b);
                        }
                        placed = true;
                    }
                }
            }
        }
    }
    placed
}

/// `SnowAndFreezeFeature.place` — for each column in the 16×16 area rooted at
/// `pos`, replaces surface water with ice and places snow on solid surfaces in
/// cold biomes (temperature < 0.15).
fn place_freeze_top_layer(
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    pos: (i32, i32, i32),
    biome_at: &dyn Fn(i32, i32, i32) -> &'static str,
) -> bool {
    let mut any = false;
    // The feature origin lands at some position; iterate the 16×16 area from
    // the origin x/z (the chunk it sits in).
    let base_x = pos.0 & !15;
    let base_z = pos.2 & !15;
    for dx in 0..16 {
        for dz in 0..16 {
            let wx = base_x + dx;
            let wz = base_z + dz;
            let biome = biome_at(wx, pos.1, wz);
            let (temp, _) = crate::biome::biome_climate(biome);
            if temp >= 0.15 {
                continue;
            }
            // Get the topmost motion-blocking block. `get_height` already returns
            // the y of the top matching block, or min_y-1 if none.
            let surface = region.get_height(
                crate::feature::region::HeightmapKind::MotionBlocking, wx, wz,
            );
            if surface < region.min_y() {
                continue;
            }
            // Water at the surface → freeze to ice.
            let surface_block = region.get_block(wx, surface, wz);
            if surface_block.0 == blocks::WATER.0 {
                set_block(region, writes, wx, surface, wz, blocks::ICE);
                any = true;
            }
            // Place snow on top of the surface block if air is above it.
            let above = region.get_block(wx, surface + 1, wz);
            if above.0 == blocks::AIR.0
                && fb::is_valid_plant_ground(surface_block)
            {
                set_block(region, writes, wx, surface + 1, wz, blocks::SNOW);
                any = true;
            }
        }
    }
    any
}

/// `SeagrassFeature.place` — places seagrass or tall seagrass at `pos` if the
/// block above is water. With `probability` chance, places tall seagrass.
fn place_seagrass(
    probability: f32,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    pos: (i32, i32, i32),
) -> bool {
    let (x, y, z) = pos;
    // Must be water above the placement position.
    if region.get_block(x, y + 1, z).0 != blocks::WATER.0 {
        return false;
    }
    if rng.next_float() < probability {
        // Tall seagrass: place lower + upper.
        set_block(region, writes, x, y, z, blocks::TALL_SEAGRASS_LOWER);
        set_block(region, writes, x, y + 1, z, blocks::TALL_SEAGRASS_UPPER);
    } else {
        set_block(region, writes, x, y, z, blocks::SEAGRASS);
    }
    true
}

/// `KelpFeature.place` — places a kelp column starting at `pos`, growing upward
/// through water until hitting a non-water block (max 26 blocks). Random height.
fn place_kelp(
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    pos: (i32, i32, i32),
) -> bool {
    let (x, y, z) = pos;
    // Top block at `pos` must be water.
    if region.get_block(x, y + 1, z).0 != blocks::WATER.0 {
        return false;
    }
    // MC uses `Mth.randomBetween(random, 1, 25)` for kelp age, which limits
    // maximum column height. We sample a random height 1..25.
    let height = rng.next_int_bounded(25) + 1;
    let mut cy = y;
    for _ in 0..height {
        if region.get_block(x, cy, z).0 == blocks::WATER.0 {
            set_block(region, writes, x, cy, z, blocks::KELP_PLANT);
        } else {
            break;
        }
        cy += 1;
    }
    // The base at `y` is always set (not fluid).
    if region.get_block(x, y, z).0 != blocks::WATER.0 {
        return false;
    }
    set_block(region, writes, x, y, z, blocks::KELP);
    true
}

/// `SpringFeature.place` — places a water or lava spring at `pos` if the
/// surrounding blocks satisfy the rock/hole counts.
fn place_spring(
    state: BlockId,
    rock_count: i32,
    hole_count: i32,
    requires_block_below: bool,
    valid_blocks: &[BlockId],
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    pos: (i32, i32, i32),
) -> bool {
    let (x, y, z) = pos;
    // Block below must be in valid_blocks if required.
    if requires_block_below && !valid_blocks.contains(&region.get_block(x, y - 1, z)) {
        return false;
    }
    // The placement position must be air or water (replaceable by the spring).
    let cur = region.get_block(x, y, z);
    if cur.0 != blocks::AIR.0 && !blocks::is_fluid(cur) {
        return false;
    }
    let mut rocks = 0;
    let mut holes = 0;
    // Check the 4 horizontal neighbors (MC checks 6: 4 sides + up/down).
    for (dx, dy, dz) in &[(1,0,0), (-1,0,0), (0,0,1), (0,0,-1)] {
        let b = region.get_block(x + dx, y + dy, z + dz);
        if valid_blocks.contains(&b) {
            rocks += 1;
        } else if b.0 == blocks::AIR.0 {
            holes += 1;
        }
    }
    if rocks >= rock_count && holes >= hole_count {
        set_block(region, writes, x, y, z, state);
        true
    } else {
        false
    }
}

/// `HugeBrownMushroomFeature` / `HugeRedMushroomFeature` — places a stem and cap
/// at `pos`. Stem height is 3–7 blocks (random); cap is a dome of the given radius.
fn place_huge_mushroom(
    cap: BlockId,
    stem: BlockId,
    radius: i32,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    pos: (i32, i32, i32),
) -> bool {
    let (x, y, z) = pos;
    let stem_height = rng.next_int_bounded(5) + 3; // 3..=7
    // Place stem.
    for dy in 0..stem_height {
        let wy = y + dy;
        let cur = region.get_block(x, wy, z);
        if cur.0 == blocks::AIR.0 || fb::is_tree_replaceable(cur) {
            set_block(region, writes, x, wy, z, stem);
        }
    }
    // Place cap: dome centered at (x, y + stem_height - 1, z).
    let cap_base = y + stem_height - 1;
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            let dist_sq = dx * dx + dz * dz;
            let r_sq = radius * radius;
            if dist_sq > r_sq {
                continue;
            }
            // Dome height: more blocks near center taper off near edge.
            let cap_y = if dist_sq <= (radius - 1).max(1).pow(2) {
                cap_base + 1 // full two-layer center
            } else {
                cap_base // one layer at edge
            };
            for dy in cap_base..=cap_y {
                let wx = x + dx;
                let wz = z + dz;
                let cur = region.get_block(wx, dy, wz);
                if cur.0 == blocks::AIR.0 || fb::is_tree_replaceable(cur) {
                    set_block(region, writes, wx, dy, wz, cap);
                }
            }
        }
    }
    true
}
