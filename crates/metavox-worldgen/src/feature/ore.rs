//! `OreFeature` — a 1:1 port of the ellipsoidal ore-vein placer
//! (`net.minecraft.world.level.levelgen.feature.OreFeature`), plus its
//! configuration (`OreConfiguration`) and target predicates (`RuleTest`).
//!
//! The RNG stream is reproduced exactly: one `nextFloat` (vein angle), two
//! `nextInt(3)` (vein Y jitter), then one `nextDouble` per vein point, then —
//! per candidate block, per target — the `RuleTest.test` draw (only for
//! `random_block_match`) followed by the `shouldSkipAirCheck` draw (only when
//! `0 < discard_chance < 1`).

use std::collections::HashSet;

use metavox_core::block::BlockId;

use crate::blocks;
use crate::feature::region::{DecorWrite, DecorationRegion, HeightmapKind};
use crate::noise::{ceil_f32, fast_sin, floor, lerp};
use crate::random::WorldgenRandom;

/// `RuleTest` — the predicate deciding whether a block may be replaced by an
/// ore's target state.
#[derive(Clone, Debug)]
pub enum RuleTest {
    /// `minecraft:tag_match` — block is one of the tag's members.
    TagMatch(Vec<BlockId>),
    /// `minecraft:block_match` — block matches.
    BlockMatch(BlockId),
    /// `minecraft:blockstate_match` — exact state match (states are collapsed
    /// to blocks here, so this is a block match).
    BlockStateMatch(BlockId),
    /// `minecraft:random_block_match` — block matches and `nextFloat() < p`.
    RandomBlockMatch { block: BlockId, probability: f32 },
    /// `minecraft:always_true`.
    AlwaysTrue,
}

impl RuleTest {
    /// `RuleTest.test(BlockState, RandomSource)`.
    pub fn test(&self, block: BlockId, rng: &mut WorldgenRandom) -> bool {
        match self {
            Self::TagMatch(ids) => ids.iter().any(|id| id.0 == block.0),
            Self::BlockMatch(id) | Self::BlockStateMatch(id) => id.0 == block.0,
            Self::RandomBlockMatch { block: id, probability } => {
                id.0 == block.0 && rng.next_float() < *probability
            }
            Self::AlwaysTrue => true,
        }
    }
}

/// `OreConfiguration.TargetBlockState`.
#[derive(Clone, Debug)]
pub struct OreTarget {
    pub target: RuleTest,
    pub state: BlockId,
}

/// `OreConfiguration`.
#[derive(Clone, Debug)]
pub struct OreConfig {
    pub targets: Vec<OreTarget>,
    pub size: i32,
    pub discard_chance_on_air_exposure: f32,
}

/// `OreFeature.place`.
pub fn place_ore(
    config: &OreConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    origin: (i32, i32, i32),
) -> bool {
    let (ox, oy, oz) = origin;
    let f: f32 = rng.next_float() * std::f32::consts::PI;
    let f1: f32 = config.size as f32 / 8.0;
    let i = ceil_f32((config.size as f32 / 16.0 * 2.0 + 1.0) / 2.0);
    let d0 = ox as f64 + (f as f64).sin() * f1 as f64;
    let d1 = ox as f64 - (f as f64).sin() * f1 as f64;
    let d2 = oz as f64 + (f as f64).cos() * f1 as f64;
    let d3 = oz as f64 - (f as f64).cos() * f1 as f64;
    let d4 = (oy + rng.next_int_bounded(3) - 2) as f64;
    let d5 = (oy + rng.next_int_bounded(3) - 2) as f64;
    let j = ox - ceil_f32(f1) - i;
    let k = oy - 2 - i;
    let l = oz - ceil_f32(f1) - i;
    let i1 = 2 * (ceil_f32(f1) + i);
    let j1 = 2 * (2 + i);

    let mut k1 = j;
    while k1 <= j + i1 {
        let mut l1 = l;
        while l1 <= l + i1 {
            // `getHeight` returns `getFirstAvailable` = `get_height + 1`.
            if k <= region.get_height(HeightmapKind::OceanFloorWg, k1, l1) + 1 {
                return do_place(
                    config, region, writes, rng, d0, d1, d2, d3, d4, d5, j, k, l, i1, j1,
                );
            }
            l1 += 1;
        }
        k1 += 1;
    }
    false
}

/// `OreFeature.doPlace`.
#[allow(clippy::too_many_arguments)]
fn do_place(
    config: &OreConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    d0: f64,
    d1: f64,
    d2: f64,
    d3: f64,
    d4: f64,
    d5: f64,
    i: i32,
    j: i32,
    k: i32,
    l: i32,
    i1: i32,
) -> bool {
    let mut j1 = 0i32;
    let mut placed: HashSet<i64> = HashSet::new();
    let k1 = config.size;
    let mut adouble = vec![0.0f64; (k1 * 4) as usize];

    for l1 in 0..k1 {
        let f = l1 as f32 / k1 as f32;
        let d6 = lerp(f as f64, d0, d1);
        let d7 = lerp(f as f64, d4, d5);
        let d8 = lerp(f as f64, d2, d3);
        let d9 = rng.next_double() * k1 as f64 / 16.0;
        let sin = fast_sin((std::f32::consts::PI * f) as f64);
        let d10 = (((sin + 1.0f32) as f64) * d9 + 1.0) / 2.0;
        adouble[(l1 * 4) as usize] = d6;
        adouble[(l1 * 4 + 1) as usize] = d7;
        adouble[(l1 * 4 + 2) as usize] = d8;
        adouble[(l1 * 4 + 3) as usize] = d10;
    }

    // Prune vein points whose spheres are fully contained in another's.
    for l1 in 0..k1 - 1 {
        if adouble[(l1 * 4 + 3) as usize] > 0.0 {
            for i2 in l1 + 1..k1 {
                if adouble[(i2 * 4 + 3) as usize] > 0.0 {
                    let d6 = adouble[(l1 * 4) as usize] - adouble[(i2 * 4) as usize];
                    let d7 = adouble[(l1 * 4 + 1) as usize] - adouble[(i2 * 4 + 1) as usize];
                    let d8 = adouble[(l1 * 4 + 2) as usize] - adouble[(i2 * 4 + 2) as usize];
                    let d9 = adouble[(l1 * 4 + 3) as usize] - adouble[(i2 * 4 + 3) as usize];
                    if d9 * d9 > d6 * d6 + d7 * d7 + d8 * d8 {
                        if d9 > 0.0 {
                            adouble[(i2 * 4 + 3) as usize] = -1.0;
                        } else {
                            adouble[(l1 * 4 + 3) as usize] = -1.0;
                        }
                    }
                }
            }
        }
    }

    for i2 in 0..k1 {
        let d6 = adouble[(i2 * 4 + 3) as usize];
        if d6 >= 0.0 {
            let d7 = adouble[(i2 * 4) as usize];
            let d8 = adouble[(i2 * 4 + 1) as usize];
            let d9 = adouble[(i2 * 4 + 2) as usize];
            let j2 = floor(d7 - d6).max(i);
            let k2 = floor(d8 - d6).max(j);
            let l2 = floor(d9 - d6).max(k);
            let i3 = floor(d7 + d6).max(j2);
            let j3 = floor(d8 + d6).max(k2);
            let k3 = floor(d9 + d6).max(l2);

            for l3 in j2..=i3 {
                let d11 = (l3 as f64 + 0.5 - d7) / d6;
                if d11 * d11 < 1.0 {
                    for i4 in k2..=j3 {
                        let d12 = (i4 as f64 + 0.5 - d8) / d6;
                        if d11 * d11 + d12 * d12 < 1.0 {
                            for j4 in l2..=k3 {
                                let d13 = (j4 as f64 + 0.5 - d9) / d6;
                                if d11 * d11 + d12 * d12 + d13 * d13 < 1.0
                                    && !is_outside_build_height(i4)
                                {
                                    let k4 = (l3 - i) as i64
                                        + (i4 - j) as i64 * l as i64
                                        + (j4 - k) as i64 * l as i64 * i1 as i64;
                                    if placed.insert(k4) {
                                        let blockstate = region.get_block(l3, i4, j4);
                                        for target in &config.targets {
                                            if can_place_ore(
                                                blockstate, region, rng, config, target, l3, i4, j4,
                                            ) {
                                                if region.set_block(l3, i4, j4, target.state) {
                                                    writes.push(DecorWrite {
                                                        x: l3,
                                                        y: i4,
                                                        z: j4,
                                                        block: target.state,
                                                    });
                                                }
                                                j1 += 1;
                                                break;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    j1 > 0
}

/// `OreFeature.canPlaceOre`.
fn can_place_ore(
    blockstate: BlockId,
    region: &DecorationRegion,
    rng: &mut WorldgenRandom,
    config: &OreConfig,
    target: &OreTarget,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    if !target.target.test(blockstate, rng) {
        return false;
    }
    if should_skip_air_check(rng, config.discard_chance_on_air_exposure) {
        return true;
    }
    !is_adjacent_to_air(region, x, y, z)
}

/// `OreFeature.shouldSkipAirCheck`.
fn should_skip_air_check(rng: &mut WorldgenRandom, f: f32) -> bool {
    if f <= 0.0 {
        true
    } else if f >= 1.0 {
        false
    } else {
        rng.next_float() >= f
    }
}

/// `Feature.isAdjacentToAir` — any of the six neighbors is air.
fn is_adjacent_to_air(region: &DecorationRegion, x: i32, y: i32, z: i32) -> bool {
    for (dx, dy, dz) in
        [(0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)]
    {
        if region.get_block(x + dx, y + dy, z + dz).0 == blocks::AIR.0 {
            return true;
        }
    }
    false
}

/// `LevelHeightAccessor.isOutsideBuildHeight(int)`.
fn is_outside_build_height(y: i32) -> bool {
    y < crate::MIN_Y || y > crate::MIN_Y + crate::WORLD_HEIGHT - 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::ColumnBuffer;
    use crate::{MIN_Y, WORLD_HEIGHT};

    /// A 3×3 region of solid stone with a flat top at `surface_y`.
    fn stone_region(surface_y: i32) -> DecorationRegion {
        let mut cols = Vec::new();
        for _ in 0..9 {
            let mut c = ColumnBuffer::new(MIN_Y, WORLD_HEIGHT);
            for lx in 0..16usize {
                for lz in 0..16usize {
                    for y in MIN_Y..=surface_y {
                        c.set(lx, lz, y, blocks::STONE);
                    }
                }
            }
            cols.push(c);
        }
        DecorationRegion::new(0, 0, cols)
    }

    fn coal_config() -> OreConfig {
        OreConfig {
            targets: vec![OreTarget {
                target: RuleTest::TagMatch(vec![blocks::STONE]),
                state: blocks::COAL_ORE,
            }],
            size: 17,
            discard_chance_on_air_exposure: 0.0,
        }
    }

    #[test]
    fn ore_places_in_stone() {
        let mut region = stone_region(64);
        let mut writes = Vec::new();
        let mut rng = WorldgenRandom::new(12345);
        let ok = place_ore(&coal_config(), &mut region, &mut writes, &mut rng, (8, 32, 8));
        assert!(ok, "ore should place in solid stone");
        assert!(writes.iter().all(|w| w.block == blocks::COAL_ORE));
        assert!(!writes.is_empty());
        // All placed blocks were stone before.
        for w in &writes {
            assert!(w.y <= 64, "ore must not replace above the surface");
        }
    }

    #[test]
    fn ore_deterministic_for_same_seed() {
        let run = || {
            let mut region = stone_region(64);
            let mut writes = Vec::new();
            let mut rng = WorldgenRandom::new(999);
            place_ore(&coal_config(), &mut region, &mut writes, &mut rng, (8, 32, 8));
            writes
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn ore_rejected_in_air() {
        // Origin far above the surface: the bounding-box heightmap check fails.
        let mut region = stone_region(64);
        let mut writes = Vec::new();
        let mut rng = WorldgenRandom::new(12345);
        let ok = place_ore(&coal_config(), &mut region, &mut writes, &mut rng, (8, 200, 8));
        assert!(!ok, "ore must not place when the whole vein is above ground");
        assert!(writes.is_empty());
    }

    #[test]
    fn discard_chance_one_avoids_air_exposed() {
        // A vein placed right at the surface: with discard_chance = 1.0 every
        // air-adjacent candidate is discarded, so blocks touching the surface
        // never become ore.
        let config = OreConfig {
            targets: vec![OreTarget {
                target: RuleTest::TagMatch(vec![blocks::STONE]),
                state: blocks::DIAMOND_ORE,
            }],
            size: 8,
            discard_chance_on_air_exposure: 1.0,
        };
        let mut region = stone_region(64);
        let mut writes = Vec::new();
        let mut rng = WorldgenRandom::new(7);
        place_ore(&config, &mut region, &mut writes, &mut rng, (8, 64, 8));
        // No placed ore block may be adjacent to air (the surface is at 64).
        for w in &writes {
            assert!(
                !is_adjacent_to_air(&region, w.x, w.y, w.z),
                "discard_chance=1.0 must never place air-adjacent ore"
            );
        }
    }

    #[test]
    fn rule_test_random_block_match_draws_only_on_match() {
        let rt = RuleTest::RandomBlockMatch { block: blocks::STONE, probability: 0.5 };

        // Non-matching block: no draw. The RNG stays at its first value.
        let mut a = WorldgenRandom::new(1);
        assert!(!rt.test(blocks::DIRT, &mut a));
        let mut fresh = WorldgenRandom::new(1);
        assert_eq!(a.next_float().to_bits(), fresh.next_float().to_bits());

        // Matching block: exactly one draw, so the next read is the 2nd float.
        let mut b = WorldgenRandom::new(1);
        let _ = rt.test(blocks::STONE, &mut b);
        let mut fresh2 = WorldgenRandom::new(1);
        let _ = fresh2.next_float();
        assert_eq!(b.next_float().to_bits(), fresh2.next_float().to_bits());
    }
}
