//! Placement modifiers (`PlacementModifier`) — the "where do I try to place"
//! half of a placed feature. Ported 1:1 from
//! `net.minecraft.world.level.levelgen.placement`.
//!
//! The pipeline mirrors `PlacedFeature.placeWithContext`: start from a single
//! origin position and flat-map each modifier's `getPositions` over the stream.

use metavox_core::block::BlockId;

use crate::feature::blocks as fb;
use crate::feature::region::{DecorationRegion, HeightmapKind};
use crate::random::{CarverRng, WorldgenRandom};
use crate::simplex::biome_info_noise;

/// `IntProvider` — a random-or-constant integer source.
#[derive(Clone, Debug)]
pub enum IntProvider {
    /// `minecraft:constant` (or a bare JSON number).
    Constant(i32),
    /// `minecraft:uniform` — `nextIntBetweenInclusive(min, max)`.
    Uniform { min: i32, max: i32 },
    /// `minecraft:weighted_list` — `WeightedList.getRandomOrThrow`.
    WeightedList(Vec<(i32, i32)>),
}

impl IntProvider {
    /// `IntProvider.sample(RandomSource)`.
    pub fn sample(&self, rng: &mut WorldgenRandom) -> i32 {
        match self {
            Self::Constant(v) => *v,
            Self::Uniform { min, max } => rng.next_int_between_inclusive(*min, *max),
            Self::WeightedList(entries) => {
                let total: i32 = entries.iter().map(|(w, _)| *w).sum();
                let mut i = rng.next_int_bounded(total);
                for (w, v) in entries {
                    i -= w;
                    if i < 0 {
                        return *v;
                    }
                }
                entries.last().map(|&(_, v)| v).unwrap_or(0)
            }
        }
    }
}

/// `FloatProvider` — a random-or-constant float source (carver radii, yScale).
#[derive(Clone, Copy, Debug)]
pub enum FloatProvider {
    /// `minecraft:constant` (or a bare JSON number).
    Constant(f32),
    /// `minecraft:uniform` — `Mth.randomBetween(min, max)`.
    Uniform { min_inclusive: f32, max_exclusive: f32 },
    /// `minecraft:trapezoid` — `min + nextFloat*f2 + nextFloat*f1`.
    Trapezoid { min: f32, max: f32, plateau: f32 },
}

impl FloatProvider {
    /// `FloatProvider.sample(RandomSource)`.
    pub fn sample(&self, rng: &mut impl CarverRng) -> f32 {
        match self {
            Self::Constant(v) => *v,
            Self::Uniform { min_inclusive, max_exclusive } => {
                // `Mth.randomBetween(rng, min, max) = min + nextFloat*(max-min)`.
                min_inclusive + rng.draw_float() * (max_exclusive - min_inclusive)
            }
            Self::Trapezoid { min, max, plateau } => {
                let f = max - min;
                let f1 = (f - plateau) / 2.0;
                let f2 = f - f1;
                min + rng.draw_float() * f2 + rng.draw_float() * f1
            }
        }
    }
}

/// `VerticalAnchor` — a height resolved against the world's vertical range.
#[derive(Clone, Copy, Debug)]
pub enum VerticalAnchor {
    /// `absolute` — a fixed Y.
    Absolute(i32),
    /// `above_bottom` — `min_gen_y + offset`.
    AboveBottom(i32),
    /// `below_top` — `min_gen_y + gen_depth - 1 - offset`.
    BelowTop(i32),
}

impl VerticalAnchor {
    /// `VerticalAnchor.resolveY(WorldGenerationContext)`.
    pub fn resolve_y(self) -> i32 {
        match self {
            Self::Absolute(y) => y,
            Self::AboveBottom(offset) => crate::MIN_Y + offset,
            Self::BelowTop(offset) => crate::MIN_Y + crate::WORLD_HEIGHT - 1 - offset,
        }
    }
}

/// `HeightProvider` — samples a Y for the `height_range` placement modifier.
#[derive(Clone, Copy, Debug)]
pub enum HeightProvider {
    /// `minecraft:constant` (or a bare anchor).
    Constant(VerticalAnchor),
    /// `minecraft:uniform` — `randomBetweenInclusive(min, max)`.
    Uniform { min_inclusive: VerticalAnchor, max_inclusive: VerticalAnchor },
    /// `minecraft:trapezoid` — triangular/trapezoidal distribution.
    Trapezoid {
        min_inclusive: VerticalAnchor,
        max_inclusive: VerticalAnchor,
        plateau: i32,
    },
}

impl HeightProvider {
    /// `HeightProvider.sample(RandomSource, WorldGenerationContext)`.
    pub fn sample(&self, rng: &mut WorldgenRandom) -> i32 {
        match self {
            Self::Constant(anchor) => anchor.resolve_y(),
            Self::Uniform { min_inclusive, max_inclusive } => {
                let i = min_inclusive.resolve_y();
                let j = max_inclusive.resolve_y();
                if i > j {
                    i
                } else {
                    rng.next_int_between_inclusive(i, j)
                }
            }
            Self::Trapezoid { min_inclusive, max_inclusive, plateau } => {
                let i = min_inclusive.resolve_y();
                let j = max_inclusive.resolve_y();
                if i > j {
                    return i;
                }
                let k = j - i;
                if *plateau >= k {
                    rng.next_int_between_inclusive(i, j)
                } else {
                    let l = (k - *plateau) / 2;
                    let i1 = k - l;
                    i + rng.next_int_between_inclusive(0, i1)
                        + rng.next_int_between_inclusive(0, l)
                }
            }
        }
    }
}

/// `BlockPredicate` — a spatial block test used by `BlockPredicateFilter`.
#[derive(Clone, Debug)]
pub enum BlockPredicate {
    /// `minecraft:matching_blocks` — block at `pos + offset` is one of `blocks`.
    MatchingBlocks { offset: [i32; 3], blocks: Vec<BlockId> },
    /// `minecraft:would_survive` — `state.canSurvive(level, pos + offset)`.
    WouldSurvive { offset: [i32; 3], state: BlockId },
    /// `minecraft:true` — always passes.
    True,
}

impl BlockPredicate {
    /// `BlockPredicate.test(WorldGenLevel, BlockPos)`.
    pub fn test(&self, region: &DecorationRegion, x: i32, y: i32, z: i32) -> bool {
        match self {
            Self::MatchingBlocks { offset, blocks } => {
                let b = region.get_block(x + offset[0], y + offset[1], z + offset[2]);
                blocks.contains(&b)
            }
            Self::WouldSurvive { offset, state } => {
                let px = x + offset[0];
                let py = y + offset[1];
                let pz = z + offset[2];
                fb::can_survive_on(*state, region.get_block(px, py - 1, pz))
            }
            Self::True => true,
        }
    }
}

/// `PlacementModifier`.
#[derive(Clone, Debug)]
pub enum PlacementModifier {
    /// `minecraft:count` — emit `count.sample()` copies of each position.
    Count(IntProvider),
    /// `minecraft:in_square` — offset x/z by `nextInt(16)` within the chunk.
    InSquare,
    /// `minecraft:heightmap` — snap y to the given heightmap's top block.
    Heightmap(HeightmapKind),
    /// `minecraft:height_range` — replace y with a sampled `HeightProvider` value.
    HeightRange(HeightProvider),
    /// `minecraft:surface_water_depth_filter`.
    SurfaceWaterDepthFilter { max_water_depth: i32 },
    /// `minecraft:block_predicate_filter`.
    BlockPredicateFilter(BlockPredicate),
    /// `minecraft:biome` — keep only positions whose biome has the top feature.
    BiomeFilter,
    /// `minecraft:rarity_filter` — keep with probability `1/chance`.
    RarityFilter { chance: i32 },
    /// `minecraft:noise_threshold_count`.
    NoiseThresholdCount { noise_level: f64, below_noise: i32, above_noise: i32 },
    /// `minecraft:random_offset` — offset x/z (and optionally y) randomly.
    RandomOffset { xz_spread: i32, y_spread: i32 },
    /// `minecraft:count_on_every_layer` — emit `count` copies per Y layer.
    CountOnEveryLayer { count: IntProvider, allow_chance: Option<IntProvider> },
    /// `minecraft:environment_scan` — scan from origin until `target_condition`
    /// matches, then emit the position below.
    EnvironmentScan { direction: ScanDirection, max_steps: i32, target: BlockPredicate, allowed: Option<BlockPredicate> },
}

/// Direction of search for `EnvironmentScan` placement.
#[derive(Clone, Copy, Debug)]
pub enum ScanDirection {
    Up,
    Down,
}

/// Context a placement modifier reads from. `biome_at` resolves the biome name
/// at a block position; `biome_has_feature` reports whether a biome (by name)
/// lists the currently-placing placed feature (by its global id).
pub struct PlacementCtx<'a> {
    pub region: &'a DecorationRegion,
    pub biome_at: &'a dyn Fn(i32, i32, i32) -> &'static str,
    pub biome_has_feature: &'a dyn Fn(&str, usize) -> bool,
    /// Global id of the placed feature currently being placed (for `BiomeFilter`).
    pub top_feature_id: Option<usize>,
}

impl PlacementModifier {
    /// `PlacementModifier.getPositions` — append this modifier's output for a
    /// single input position to `out`.
    pub fn get_positions(
        &self,
        ctx: &PlacementCtx<'_>,
        rng: &mut WorldgenRandom,
        pos: (i32, i32, i32),
        out: &mut Vec<(i32, i32, i32)>,
    ) {
        let (x, y, z) = pos;
        let region = ctx.region;
        match self {
            Self::Count(provider) => {
                let n = provider.sample(rng);
                for _ in 0..n {
                    out.push(pos);
                }
            }
            Self::InSquare => {
                let nx = rng.next_int_bounded(16) + x;
                let nz = rng.next_int_bounded(16) + z;
                out.push((nx, y, nz));
            }
            Self::Heightmap(kind) => {
                // `get_height` is `getFirstAvailable - 1`; MC emits `getFirstAvailable`.
                let k = region.get_height(*kind, x, z) + 1;
                if k > region.min_y() {
                    out.push((x, k, z));
                }
            }
            Self::HeightRange(provider) => {
                out.push((x, provider.sample(rng), z));
            }
            Self::SurfaceWaterDepthFilter { max_water_depth } => {
                let ocean = region.get_height(HeightmapKind::OceanFloor, x, z);
                let surface = region.get_height(HeightmapKind::WorldSurface, x, z);
                if surface - ocean <= *max_water_depth {
                    out.push(pos);
                }
            }
            Self::BlockPredicateFilter(predicate) => {
                if predicate.test(region, x, y, z) {
                    out.push(pos);
                }
            }
            Self::BiomeFilter => {
                if let Some(id) = ctx.top_feature_id {
                    let biome = (ctx.biome_at)(x, y, z);
                    if (ctx.biome_has_feature)(biome, id) {
                        out.push(pos);
                    }
                }
            }
            Self::RarityFilter { chance } => {
                if rng.next_float() < 1.0 / *chance as f32 {
                    out.push(pos);
                }
            }
            Self::NoiseThresholdCount { noise_level, below_noise, above_noise } => {
                let d = biome_info_noise().get_value(x as f64 / 200.0, z as f64 / 200.0, false);
                let n = if d < *noise_level { *below_noise } else { *above_noise };
                for _ in 0..n {
                    out.push(pos);
                }
            }
            Self::RandomOffset { xz_spread, y_spread } => {
                let ox = if *xz_spread > 0 { rng.next_int_bounded(*xz_spread) - rng.next_int_bounded(*xz_spread) } else { 0 };
                let oz = if *xz_spread > 0 { rng.next_int_bounded(*xz_spread) - rng.next_int_bounded(*xz_spread) } else { 0 };
                let oy = if *y_spread > 0 { rng.next_int_bounded(*y_spread) - rng.next_int_bounded(*y_spread) } else { 0 };
                out.push((x + ox, y + oy, z + oz));
            }
            Self::CountOnEveryLayer { count, allow_chance } => {
                let c = count.sample(rng);
                let min_y = region.min_y();
                let max_y = min_y + region.height();
                for ly in min_y..max_y {
                    if let Some(ref chance) = allow_chance {
                        let chance_val = chance.sample(rng);
                        if rng.next_int_bounded(chance_val) != 0 {
                            continue;
                        }
                    }
                    for _ in 0..c {
                        out.push((x, ly, z));
                    }
                }
            }
            Self::EnvironmentScan { direction, max_steps, target, allowed } => {
                let dy: i32 = match direction {
                    ScanDirection::Up => 1,
                    ScanDirection::Down => -1,
                };
                let mut cy = y;
                for _ in 0..*max_steps {
                    cy += dy;
                    // Stop if we leave the world.
                    if cy < region.min_y() || cy >= region.min_y() + region.height() {
                        break;
                    }
                    // If an `allowed` filter is set, the scan must stay within
                    // matching blocks; exit if we leave the allowed zone.
                    if let Some(ref allow) = allowed {
                        if !allow.test(region, x, cy, z) {
                            break;
                        }
                    }
                    if target.test(region, x, cy, z) {
                        // MC emits the position *before* the matching block
                        // (i.e. the last position that matched `allowed`).
                        out.push((x, cy - dy, z));
                        break;
                    }
                }
            }
        }
    }
}

/// Run the full placement chain from a single origin, returning every position
/// that survives all modifiers (in stream order). Mirrors
/// `PlacedFeature.placeWithContext`'s flat-map fold.
pub fn run_placement(
    modifiers: &[PlacementModifier],
    ctx: &PlacementCtx<'_>,
    rng: &mut WorldgenRandom,
    origin: (i32, i32, i32),
) -> Vec<(i32, i32, i32)> {
    let mut positions = vec![origin];
    for m in modifiers {
        let mut next = Vec::new();
        for pos in &positions {
            m.get_positions(ctx, rng, *pos, &mut next);
        }
        positions = next;
    }
    positions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks;
    use crate::surface::ColumnBuffer;
    use crate::{MIN_Y, WORLD_HEIGHT};

    fn flat_region(surface_y: i32) -> DecorationRegion {
        let mut cols = Vec::new();
        for _ in 0..9 {
            let mut c = ColumnBuffer::new(MIN_Y, WORLD_HEIGHT);
            for lx in 0..16usize {
                for lz in 0..16usize {
                    c.set(lx, lz, surface_y, blocks::GRASS_BLOCK);
                }
            }
            cols.push(c);
        }
        DecorationRegion::new(0, 0, cols)
    }

    fn ctx<'a>(
        region: &'a DecorationRegion,
        has: &'a dyn Fn(&str, usize) -> bool,
    ) -> PlacementCtx<'a> {
        PlacementCtx {
            region,
            biome_at: &|_, _, _| "plains",
            biome_has_feature: has,
            top_feature_id: Some(0),
        }
    }

    #[test]
    fn in_square_stays_within_chunk() {
        let region = flat_region(64);
        let has = |_: &str, _: usize| true;
        let c = ctx(&region, &has);
        let mut rng = WorldgenRandom::new(1);
        let mods = vec![PlacementModifier::InSquare];
        for _ in 0..100 {
            let ps = run_placement(&mods, &c, &mut rng, (0, 64, 0));
            assert_eq!(ps.len(), 1);
            let (x, _, z) = ps[0];
            assert!((0..16).contains(&x) && (0..16).contains(&z));
        }
    }

    #[test]
    fn heightmap_snaps_to_surface() {
        let region = flat_region(70);
        let has = |_: &str, _: usize| true;
        let c = ctx(&region, &has);
        let mut rng = WorldgenRandom::new(1);
        let mods = vec![PlacementModifier::Heightmap(HeightmapKind::WorldSurfaceWg)];
        let ps = run_placement(&mods, &c, &mut rng, (3, MIN_Y, 5));
        assert_eq!(ps, vec![(3, 71, 5)]);
    }

    #[test]
    fn count_emits_n_copies() {
        let region = flat_region(64);
        let has = |_: &str, _: usize| true;
        let c = ctx(&region, &has);
        let mut rng = WorldgenRandom::new(1);
        let mods = vec![PlacementModifier::Count(IntProvider::Constant(5))];
        let ps = run_placement(&mods, &c, &mut rng, (0, 64, 0));
        assert_eq!(ps.len(), 5);
    }

    #[test]
    fn rarity_filter_passes_deterministically() {
        let region = flat_region(64);
        let has = |_: &str, _: usize| true;
        let c = ctx(&region, &has);
        let mut rng = WorldgenRandom::new(99);
        let mods = vec![PlacementModifier::RarityFilter { chance: 1 }];
        let ps = run_placement(&mods, &c, &mut rng, (0, 64, 0));
        assert_eq!(ps.len(), 1);
    }

    #[test]
    fn biome_filter_uses_has_feature() {
        let region = flat_region(64);
        let yes = |_: &str, _: usize| true;
        let no = |_: &str, _: usize| false;
        let cy = ctx(&region, &yes);
        let cn = ctx(&region, &no);
        let mut rng = WorldgenRandom::new(1);
        let mods = vec![PlacementModifier::BiomeFilter];
        assert_eq!(run_placement(&mods, &cy, &mut rng, (0, 64, 0)).len(), 1);
        assert_eq!(run_placement(&mods, &cn, &mut rng, (0, 64, 0)).len(), 0);
    }

    #[test]
    fn surface_water_depth_filter() {
        let region = flat_region(64);
        let has = |_: &str, _: usize| true;
        let c = ctx(&region, &has);
        let mut rng = WorldgenRandom::new(1);
        let mods = vec![PlacementModifier::SurfaceWaterDepthFilter { max_water_depth: 0 }];
        assert_eq!(run_placement(&mods, &c, &mut rng, (0, 64, 0)).len(), 1);
    }

    #[test]
    fn vertical_anchor_resolution() {
        // MIN_Y = -64, WORLD_HEIGHT = 384 -> top = 319.
        assert_eq!(VerticalAnchor::Absolute(136).resolve_y(), 136);
        assert_eq!(VerticalAnchor::AboveBottom(0).resolve_y(), -64);
        assert_eq!(VerticalAnchor::AboveBottom(80).resolve_y(), 16);
        assert_eq!(VerticalAnchor::BelowTop(0).resolve_y(), 319);
    }

    #[test]
    fn uniform_height_within_bounds() {
        let hp = HeightProvider::Uniform {
            min_inclusive: VerticalAnchor::Absolute(0),
            max_inclusive: VerticalAnchor::Absolute(160),
        };
        let mut rng = WorldgenRandom::new(1);
        for _ in 0..200 {
            let y = hp.sample(&mut rng);
            assert!((0..=160).contains(&y), "uniform sample {y} out of range");
        }
    }

    #[test]
    fn trapezoid_height_within_bounds() {
        let hp = HeightProvider::Trapezoid {
            min_inclusive: VerticalAnchor::Absolute(-64),
            max_inclusive: VerticalAnchor::Absolute(320),
            plateau: 0,
        };
        let mut rng = WorldgenRandom::new(1);
        for _ in 0..200 {
            let y = hp.sample(&mut rng);
            assert!((-64..=320).contains(&y), "trapezoid sample {y} out of range");
        }
    }

    #[test]
    fn height_range_replaces_y() {
        let region = flat_region(64);
        let has = |_: &str, _: usize| true;
        let c = ctx(&region, &has);
        let mut rng = WorldgenRandom::new(1);
        let hp = HeightProvider::Constant(VerticalAnchor::Absolute(42));
        let mods = vec![PlacementModifier::HeightRange(hp)];
        let ps = run_placement(&mods, &c, &mut rng, (3, 64, 5));
        assert_eq!(ps, vec![(3, 42, 5)]);
    }
}
