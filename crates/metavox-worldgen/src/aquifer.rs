//! Aquifer system — 1:1 port of `net.minecraft.world.level.levelgen.Aquifer`.
//!
//! The `NoiseBasedAquifer` decides, for any block whose final density is
//! non-positive, whether it is air, water, or lava. It models the water table
//! as a sparse grid of "aquifer cells", each with a fluid level and type, and
//! blends between neighbouring cells using pressure calculations driven by the
//! `barrier` noise. This is what produces flooded cave floors, dry caves above
//! the water table, and lava below `y = -54`.
//!
//! The port follows the Java exactly, including the grid indexing, the
//! nearest-four-cell selection, the `similarity`/`calculatePressure` math, and
//! the random aquifer-cell jitter drawn from the `minecraft:aquifer` positional
//! random factory.

use metavox_core::block::BlockId;

use crate::blocks;
use crate::density::{DensityContext, DfRef};
use crate::noise::{clamped_map, map, quantize};
use crate::random::{PositionalRandomFactory, RandomSource, XoroshiroRandomSource};
use crate::worldgen_data::NoiseRouter;
use crate::{MIN_Y, SEA_LEVEL, WORLD_HEIGHT};

/// `DimensionType.WAY_BELOW_MIN_Y = MIN_Y << 4`.
pub const WAY_BELOW_MIN_Y: i32 = MIN_Y << 4;

/// `Aquifer.NoiseBasedAquifer.FLOWING_UPDATE_SIMULARITY =
/// similarity(10², 12²) = 1 - (144 - 100) / 25`.
const FLOWING_UPDATE_SIMULARITY: f64 = 1.0 - (144.0 - 100.0) / 25.0;

/// `Aquifer.NoiseBasedAquifer.SURFACE_SAMPLING_OFFSETS_IN_CHUNKS`.
const SURFACE_SAMPLING_OFFSETS: [[i32; 2]; 13] = [
    [0, 0],
    [-2, -1],
    [-1, -1],
    [0, -1],
    [1, -1],
    [-3, 0],
    [-2, 0],
    [-1, 0],
    [1, 0],
    [-2, 1],
    [-1, 1],
    [0, 1],
    [1, 1],
];

/// `Aquifer.FluidStatus` — a fluid level and the block that fills below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FluidStatus {
    pub fluid_level: i32,
    pub fluid_type: BlockId,
}

impl FluidStatus {
    /// `FluidStatus.at(y)` — the fluid block if `y` is below the level, else air.
    #[inline]
    pub fn at(&self, y: i32) -> BlockId {
        if y < self.fluid_level {
            self.fluid_type
        } else {
            blocks::AIR
        }
    }
}

// ── Grid helpers (exact ports of the private static methods) ─────────

#[inline]
fn grid_x(i: i32) -> i32 {
    i >> 4
}
#[inline]
fn from_grid_x(i: i32, j: i32) -> i32 {
    (i << 4) + j
}
#[inline]
fn grid_y(i: i32) -> i32 {
    i.div_euclid(12)
}
#[inline]
fn from_grid_y(i: i32, j: i32) -> i32 {
    i * 12 + j
}
#[inline]
fn grid_z(i: i32) -> i32 {
    i >> 4
}
#[inline]
fn from_grid_z(i: i32, j: i32) -> i32 {
    (i << 4) + j
}

/// `Aquifer.NoiseBasedAquifer.similarity(i, j) = 1 - (j - i) / 25`.
#[inline]
fn similarity(i: i32, j: i32) -> f64 {
    1.0 - (j - i) as f64 / 25.0
}

/// `Aquifer.NoiseBasedAquifer.adjustSurfaceLevel(i) = i + 8`.
#[inline]
fn adjust_surface_level(i: i32) -> i32 {
    i + 8
}

/// The overworld global fluid picker (`NoiseBasedChunkGenerator.createFluidPicker`):
/// lava below `min(-54, seaLevel)`, the default fluid (water) above.
#[inline]
fn global_fluid(y: i32) -> FluidStatus {
    if y < (-54).min(SEA_LEVEL) {
        FluidStatus { fluid_level: -54, fluid_type: blocks::LAVA }
    } else {
        FluidStatus { fluid_level: SEA_LEVEL, fluid_type: blocks::WATER }
    }
}

/// `OverworldBiomeBuilder.isDeepDarkRegion(erosion, depth, ctx)`.
#[inline]
fn is_deep_dark_region(erosion: &DfRef, depth: &DfRef, ctx: &DensityContext) -> bool {
    erosion.compute(ctx) < -0.22499999403953552 && depth.compute(ctx) > 0.8999999761581421
}

/// `NoiseBasedAquifer` — the per-chunk aquifer. Created for a single chunk
/// column; `compute_substance` may then be called for any block in that column.
pub struct NoiseBasedAquifer {
    barrier: DfRef,
    fluid_level_floodedness: DfRef,
    fluid_level_spread: DfRef,
    lava: DfRef,
    erosion: DfRef,
    depth: DfRef,
    preliminary_surface_level: DfRef,
    positional: Box<dyn PositionalRandomFactory>,
    aquifer_cache: Vec<Option<FluidStatus>>,
    /// Jittered aquifer-cell center per grid node, `None` until first drawn.
    aquifer_location_cache: Vec<Option<(i32, i32, i32)>>,
    should_schedule_fluid_update: bool,
    skip_sampling_above_y: i32,
    min_grid_x: i32,
    min_grid_y: i32,
    min_grid_z: i32,
    grid_size_x: i32,
    grid_size_z: i32,
}

impl NoiseBasedAquifer {
    /// Build the aquifer for the chunk column at `(chunk_cx, chunk_cz)`.
    /// Mirrors the `NoiseBasedAquifer` constructor.
    pub fn new(seed: i64, chunk_cx: i32, chunk_cz: i32, router: &NoiseRouter) -> Self {
        let min_gen_y = MIN_Y;
        let gen_depth = WORLD_HEIGHT;

        // `RandomState.aquiferRandom = random.fromHashOf("minecraft:aquifer").forkPositional()`.
        let random = XoroshiroRandomSource::new(seed).fork_positional();
        let positional = random.from_hash_of("minecraft:aquifer").fork_positional();

        let min_block_x = chunk_cx * 16;
        let max_block_x = chunk_cx * 16 + 15;
        let min_block_z = chunk_cz * 16;
        let max_block_z = chunk_cz * 16 + 15;

        let min_grid_x = grid_x(min_block_x - 5);
        let k = grid_x(max_block_x - 5) + 1;
        let grid_size_x = k - min_grid_x + 1;
        let min_grid_y = grid_y(min_gen_y + 1) - 1;
        let l = grid_y(min_gen_y + gen_depth + 1) + 1;
        let grid_size_y = l - min_grid_y + 1;
        let min_grid_z = grid_z(min_block_z - 5);
        let j1 = grid_z(max_block_z - 5) + 1;
        let grid_size_z = j1 - min_grid_z + 1;
        let total = (grid_size_x * grid_size_y * grid_size_z) as usize;

        // `maxPreliminarySurfaceLevel` over the grid footprint, then
        // `skipSamplingAboveY`.
        let x0 = from_grid_x(min_grid_x, 0);
        let z0 = from_grid_z(min_grid_z, 0);
        let x1 = from_grid_x(k, 9);
        let z1 = from_grid_z(j1, 9);
        let max_prelim = Self::max_preliminary_surface_level_df(
            &router.preliminary_surface_level,
            x0,
            z0,
            x1,
            z1,
        );
        let l1 = adjust_surface_level(max_prelim);
        let i2 = grid_y(l1 + 12) + 1;
        let skip_sampling_above_y = from_grid_y(i2, 11) - 1;

        Self {
            barrier: router.barrier.clone(),
            fluid_level_floodedness: router.fluid_level_floodedness.clone(),
            fluid_level_spread: router.fluid_level_spread.clone(),
            lava: router.lava.clone(),
            erosion: router.erosion.clone(),
            depth: router.depth.clone(),
            preliminary_surface_level: router.preliminary_surface_level.clone(),
            positional,
            aquifer_cache: vec![None; total],
            aquifer_location_cache: vec![None; total],
            should_schedule_fluid_update: false,
            skip_sampling_above_y,
            min_grid_x,
            min_grid_y,
            min_grid_z,
            grid_size_x,
            grid_size_z,
        }
    }

    /// `NoiseChunk.preliminarySurfaceLevel(x, z)` — the preliminary surface
    /// level snapped to quart resolution.
    fn preliminary_surface_level(&self, x: i32, z: i32) -> i32 {
        let k = (x >> 2) << 2;
        let l = (z >> 2) << 2;
        let ctx = DensityContext::new(k, 0, l);
        self.preliminary_surface_level.compute(&ctx).floor() as i32
    }

    /// `NoiseChunk.maxPreliminarySurfaceLevel(x0, z0, x1, z1)` — max over the
    /// rectangle at 4-block strides.
    fn max_preliminary_surface_level_df(
        prelim: &DfRef,
        x0: i32,
        z0: i32,
        x1: i32,
        z1: i32,
    ) -> i32 {
        let mut max = i32::MIN;
        let mut z = z0;
        while z <= z1 {
            let mut x = x0;
            while x <= x1 {
                let k = (x >> 2) << 2;
                let l = (z >> 2) << 2;
                let ctx = DensityContext::new(k, 0, l);
                let v = prelim.compute(&ctx).floor() as i32;
                if v > max {
                    max = v;
                }
                x += 4;
            }
            z += 4;
        }
        max
    }

    #[inline]
    fn get_index(&self, i: i32, j: i32, k: i32) -> usize {
        let l = i - self.min_grid_x;
        let i1 = j - self.min_grid_y;
        let j1 = k - self.min_grid_z;
        ((i1 * self.grid_size_z + j1) * self.grid_size_x + l) as usize
    }

    /// `NoiseBasedAquifer.computeSubstance(ctx, density)`.
    ///
    /// Returns `None` when the block should stay solid (stone), or
    /// `Some(block)` for the fluid/air to place.
    pub fn compute_substance(&mut self, x: i32, y: i32, z: i32, d0: f64) -> Option<BlockId> {
        if d0 > 0.0 {
            self.should_schedule_fluid_update = false;
            return None;
        }
        let global = global_fluid(y);
        if y > self.skip_sampling_above_y {
            self.should_schedule_fluid_update = false;
            return Some(global.at(y));
        }
        if global.at(y) == blocks::LAVA {
            self.should_schedule_fluid_update = false;
            return Some(blocks::LAVA);
        }

        let l = grid_x(x - 5);
        let i1 = grid_y(y + 1);
        let j1 = grid_z(z - 5);
        let mut k1 = i32::MAX; // smallest squared distance
        let mut l1 = i32::MAX; // 2nd
        let mut i2 = i32::MAX; // 3rd
        let mut j2 = i32::MAX; // 4th
        let mut k2 = 0usize; // index of smallest
        let mut l2 = 0usize; // index of 2nd
        let mut i3 = 0usize; // index of 3rd
        let mut j3 = 0usize; // index of 4th

        for k3 in 0..=1i32 {
            for l3 in -1..=1i32 {
                for i4 in 0..=1i32 {
                    let j4 = l + k3;
                    let k4 = i1 + l3;
                    let l4 = j1 + i4;
                    let i5 = self.get_index(j4, k4, l4);
                    let center = match self.aquifer_location_cache[i5] {
                        Some(c) => c,
                        None => {
                            let mut rs = self.positional.at(j4, k4, l4);
                            let c = (
                                from_grid_x(j4, rs.next_int_bounded(10)),
                                from_grid_y(k4, rs.next_int_bounded(9)),
                                from_grid_z(l4, rs.next_int_bounded(10)),
                            );
                            self.aquifer_location_cache[i5] = Some(c);
                            c
                        }
                    };
                    let l5 = center.0 - x;
                    let i6 = center.1 - y;
                    let j6 = center.2 - z;
                    let k6 = l5 * l5 + i6 * i6 + j6 * j6;
                    if k1 >= k6 {
                        j3 = i3;
                        i3 = l2;
                        l2 = k2;
                        k2 = i5;
                        j2 = i2;
                        i2 = l1;
                        l1 = k1;
                        k1 = k6;
                    } else if l1 >= k6 {
                        j3 = i3;
                        i3 = l2;
                        l2 = i5;
                        j2 = i2;
                        i2 = l1;
                        l1 = k6;
                    } else if i2 >= k6 {
                        j3 = i3;
                        i3 = i5;
                        j2 = i2;
                        i2 = k6;
                    } else if j2 >= k6 {
                        j3 = i5;
                        j2 = k6;
                    }
                }
            }
        }

        let status1 = self.get_aquifer_status(k2);
        let d1 = similarity(k1, l1);
        let blockstate = status1.at(y);
        let blockstate1 = blockstate;

        if d1 <= 0.0 {
            if d1 >= FLOWING_UPDATE_SIMULARITY {
                let status2 = self.get_aquifer_status(l2);
                self.should_schedule_fluid_update = status1 != status2;
            } else {
                self.should_schedule_fluid_update = false;
            }
            return Some(blockstate1);
        }
        if blockstate == blocks::WATER && global_fluid(y - 1).at(y - 1) == blocks::LAVA {
            self.should_schedule_fluid_update = true;
            return Some(blockstate1);
        }

        let mut barrier_noise: f64 = f64::NAN;
        let ctx = DensityContext::new(x, y, z);
        let status3 = self.get_aquifer_status(l2);
        let d2 = d1 * self.calculate_pressure(&ctx, &mut barrier_noise, status1, status3);
        if d0 + d2 > 0.0 {
            self.should_schedule_fluid_update = false;
            return None;
        }

        let status4 = self.get_aquifer_status(i3);
        let d3 = similarity(k1, i2);
        let mut d4;
        if d3 > 0.0 {
            d4 = d1 * d3 * self.calculate_pressure(&ctx, &mut barrier_noise, status1, status4);
            if d0 + d4 > 0.0 {
                self.should_schedule_fluid_update = false;
                return None;
            }
        }
        d4 = similarity(l1, i2);
        if d4 > 0.0 {
            let d5 = d1 * d4 * self.calculate_pressure(&ctx, &mut barrier_noise, status3, status4);
            if d0 + d5 > 0.0 {
                self.should_schedule_fluid_update = false;
                return None;
            }
        }

        let flag = status1 != status3;
        let flag1 = d4 >= FLOWING_UPDATE_SIMULARITY && status3 != status4;
        let flag2 = d3 >= FLOWING_UPDATE_SIMULARITY && status1 != status4;
        if !flag && !flag1 && !flag2 {
            self.should_schedule_fluid_update = d3 >= FLOWING_UPDATE_SIMULARITY
                && similarity(k1, j2) >= FLOWING_UPDATE_SIMULARITY
                && status1 != self.get_aquifer_status(j3);
        } else {
            self.should_schedule_fluid_update = true;
        }
        Some(blockstate1)
    }

    /// `NoiseBasedAquifer.shouldScheduleFluidUpdate()`.
    #[inline]
    pub fn should_schedule_fluid_update(&self) -> bool {
        self.should_schedule_fluid_update
    }

    /// `NoiseBasedAquifer.calculatePressure`. `barrier_noise` is the memoized
    /// barrier-noise sample (the Java `MutableDouble`, NaN until first use).
    fn calculate_pressure(
        &self,
        ctx: &DensityContext,
        barrier_noise: &mut f64,
        a: FluidStatus,
        b: FluidStatus,
    ) -> f64 {
        let i = ctx.y;
        let bs_a = a.at(i);
        let bs_b = b.at(i);
        let lava_water = (bs_a == blocks::LAVA && bs_b == blocks::WATER)
            || (bs_a == blocks::WATER && bs_b == blocks::LAVA);
        if lava_water {
            return 2.0;
        }
        let j = (a.fluid_level - b.fluid_level).abs();
        if j == 0 {
            return 0.0;
        }
        let d0 = 0.5 * (a.fluid_level + b.fluid_level) as f64;
        let d1 = i as f64 + 0.5 - d0;
        let d2 = j as f64 / 2.0;
        let d9 = d2 - d1.abs();
        let d11 = if d1 > 0.0 {
            let d10 = 0.0 + d9;
            if d10 > 0.0 {
                d10 / 1.5
            } else {
                d10 / 2.5
            }
        } else {
            let d10 = 3.0 + d9;
            if d10 > 0.0 {
                d10 / 3.0
            } else {
                d10 / 10.0
            }
        };
        let d12 = if (-2.0..=2.0).contains(&d11) {
            if barrier_noise.is_nan() {
                let d14 = self.barrier.compute(ctx);
                *barrier_noise = d14;
                d14
            } else {
                *barrier_noise
            }
        } else {
            0.0
        };
        2.0 * (d12 + d11)
    }

    /// `NoiseBasedAquifer.getAquiferStatus(gridIndex)`.
    fn get_aquifer_status(&mut self, index: usize) -> FluidStatus {
        if let Some(s) = self.aquifer_cache[index] {
            return s;
        }
        let (x, y, z) = self.aquifer_location_cache[index]
            .expect("aquifer location must be drawn before status");
        let s = self.compute_fluid(x, y, z);
        self.aquifer_cache[index] = Some(s);
        s
    }

    /// `NoiseBasedAquifer.computeFluid(x, y, z)`.
    fn compute_fluid(&mut self, x: i32, y: i32, z: i32) -> FluidStatus {
        let global = global_fluid(y);
        let mut l = i32::MAX;
        let i1 = y + 12;
        let j1 = y - 12;
        let mut flag = false;
        for off in &SURFACE_SAMPLING_OFFSETS {
            let i2 = x + off[0] * 16;
            let j2 = z + off[1] * 16;
            let k2 = self.preliminary_surface_level(i2, j2);
            let l2 = adjust_surface_level(k2);
            let flag1 = off[0] == 0 && off[1] == 0;
            if flag1 && j1 > l2 {
                return global;
            }
            let flag2 = i1 > l2;
            if flag2 || flag1 {
                let s1 = global_fluid(l2);
                if s1.at(l2) != blocks::AIR {
                    if flag1 {
                        flag = true;
                    }
                    if flag2 {
                        return s1;
                    }
                }
            }
            l = l.min(k2);
        }
        let i3 = self.compute_surface_level(x, y, z, global, l, flag);
        FluidStatus { fluid_level: i3, fluid_type: self.compute_fluid_type(x, y, z, global, i3) }
    }

    /// `NoiseBasedAquifer.computeSurfaceLevel`.
    fn compute_surface_level(
        &self,
        x: i32,
        y: i32,
        z: i32,
        global: FluidStatus,
        min_surface: i32,
        flag: bool,
    ) -> i32 {
        let ctx = DensityContext::new(x, y, z);
        let (d0, d1) = if is_deep_dark_region(&self.erosion, &self.depth, &ctx) {
            (-1.0, -1.0)
        } else {
            let depth_below_surface = min_surface + 8 - y;
            let d2 = if flag {
                clamped_map(depth_below_surface as f64, 0.0, 64.0, 1.0, 0.0)
            } else {
                0.0
            };
            let d3 = self
                .fluid_level_floodedness
                .compute(&ctx)
                .clamp(-1.0, 1.0);
            let d4 = map(d2, 1.0, 0.0, -0.3, 0.8);
            let d5 = map(d2, 1.0, 0.0, -0.8, 0.4);
            (d3 - d5, d3 - d4)
        };
        if d1 > 0.0 {
            global.fluid_level
        } else if d0 > 0.0 {
            self.compute_randomized_fluid_surface_level(x, y, z, min_surface)
        } else {
            WAY_BELOW_MIN_Y
        }
    }

    /// `NoiseBasedAquifer.computeRandomizedFluidSurfaceLevel`.
    fn compute_randomized_fluid_surface_level(
        &self,
        x: i32,
        y: i32,
        z: i32,
        min_surface: i32,
    ) -> i32 {
        let i1 = x.div_euclid(16);
        let j1 = y.div_euclid(40);
        let k1 = z.div_euclid(16);
        let l1 = j1 * 40 + 20;
        let ctx = DensityContext::new(i1, j1, k1);
        let d0 = self.fluid_level_spread.compute(&ctx) * 10.0;
        let i2 = quantize(d0, 3);
        let j2 = l1 + i2;
        min_surface.min(j2)
    }

    /// `NoiseBasedAquifer.computeFluidType`.
    fn compute_fluid_type(
        &self,
        x: i32,
        y: i32,
        z: i32,
        global: FluidStatus,
        fluid_level: i32,
    ) -> BlockId {
        let mut blockstate = global.fluid_type;
        if fluid_level <= -10 && fluid_level != WAY_BELOW_MIN_Y && global.fluid_type != blocks::LAVA
        {
            let i1 = x.div_euclid(64);
            let j1 = y.div_euclid(40);
            let k1 = z.div_euclid(64);
            let ctx = DensityContext::new(i1, j1, k1);
            let d0 = self.lava.compute(&ctx);
            if d0.abs() > 0.3 {
                blockstate = blocks::LAVA;
            }
        }
        blockstate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fluid_status_at_level_boundary() {
        let water = FluidStatus { fluid_level: 63, fluid_type: blocks::WATER };
        assert_eq!(water.at(62), blocks::WATER);
        assert_eq!(water.at(63), blocks::AIR);
        assert_eq!(water.at(100), blocks::AIR);
    }

    #[test]
    fn global_fluid_picker_splits_at_lava_level() {
        // Below min(-54, 63) = -54 -> lava; at/above -> water.
        assert_eq!(global_fluid(-55).fluid_type, blocks::LAVA);
        assert_eq!(global_fluid(-55).fluid_level, -54);
        assert_eq!(global_fluid(-54).fluid_type, blocks::WATER);
        assert_eq!(global_fluid(0).fluid_type, blocks::WATER);
        assert_eq!(global_fluid(0).fluid_level, SEA_LEVEL);
    }

    #[test]
    fn grid_helpers_match_java() {
        // gridY uses floorDiv (rounds toward negative infinity).
        assert_eq!(grid_y(-63), -6); // floorDiv(-63, 12) = -6
        assert_eq!(grid_y(-64), -6); // floorDiv(-64, 12) = -6 (=-5.33 -> -6)
        assert_eq!(grid_y(-65), -6); // floorDiv(-65, 12) = -6 (=-5.4 -> -6)
        assert_eq!(grid_y(-73), -7); // floorDiv(-73, 12) = -7
        assert_eq!(grid_y(321), 26);
        // gridX/gridZ are arithmetic >>4.
        assert_eq!(grid_x(-5), -1);
        assert_eq!(grid_x(10), 0);
        assert_eq!(from_grid_y(-7, 11), -73);
    }

    #[test]
    fn similarity_and_constants() {
        assert!((FLOWING_UPDATE_SIMULARITY - (-0.76)).abs() < 1e-12);
        assert_eq!(WAY_BELOW_MIN_Y, -1024);
        assert!((similarity(100, 144) - FLOWING_UPDATE_SIMULARITY).abs() < 1e-12);
        assert!((similarity(0, 0) - 1.0).abs() < 1e-12);
    }
}
