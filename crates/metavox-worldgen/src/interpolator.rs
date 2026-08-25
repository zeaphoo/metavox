//! NoiseInterpolator — 1:1 port of `NoiseChunk.NoiseInterpolator`.
//!
//! Minecraft evaluates the expensive density DAG only at cell corners
//! (a 4×4×8 grid), then trilinearly interpolates for every block inside
//! each cell. This struct pre-fills the corner grid for a chunk column once,
//! then answers per-block queries with a cheap trilinear lookup.
//!
//! It produces bit-identical values to the `Interpolated` density node:
//! both evaluate the same inner function at the same corner positions and
//! combine them with the same `Mth.lerp3` ordering. The only difference is
//! that this struct caches the whole corner grid up front (fast path) while
//! `Interpolated` looks corners up lazily (reference path).

use crate::density::{DensityContext, DfRef};

/// `Mth.lerp(delta, start, end) = start + delta * (end - start)`.
#[inline]
fn lerp(delta: f64, start: f64, end: f64) -> f64 {
    start + delta * (end - start)
}

/// `Mth.lerp2(d0, d1, d2, d3, d4, d5) = lerp(d1, lerp(d0,d2,d3), lerp(d0,d4,d5))`.
#[inline]
fn lerp2(d0: f64, d1: f64, d2: f64, d3: f64, d4: f64, d5: f64) -> f64 {
    lerp(d1, lerp(d0, d2, d3), lerp(d0, d4, d5))
}

/// `Mth.lerp3` — trilinear interpolation with Minecraft's exact argument
/// ordering: (xFrac, yFrac, zFrac, n000, n100, n010, n110, n001, n101, n011, n111).
/// Corner naming is nXYZ where X = x index, Y = y index, Z = z index.
#[inline]
#[allow(clippy::too_many_arguments)]
fn lerp3(
    d0: f64,
    d1: f64,
    d2: f64,
    n000: f64,
    n100: f64,
    n010: f64,
    n110: f64,
    n001: f64,
    n101: f64,
    n011: f64,
    n111: f64,
) -> f64 {
    lerp(d2, lerp2(d0, d1, n000, n100, n010, n110), lerp2(d0, d1, n001, n101, n011, n111))
}

/// Pre-filled cell-corner grid + trilinear sampler for one chunk column.
pub struct NoiseInterpolator {
    cell_width: i32,
    cell_height: i32,
    first_cell_x: i32,
    first_cell_z: i32,
    cell_noise_min_y: i32,
    /// Number of X (and Z) corners: cell_count_xz + 1.
    nx: usize,
    /// Number of Z corners: cell_count_xz + 1.
    nz: usize,
    /// Corner values indexed by `xi + zi*nx + yi*nx*nz`.
    corners: Vec<f64>,
}

impl NoiseInterpolator {
    /// Build and fill the interpolator for a chunk column.
    ///
    /// * `inner` — the density function wrapped by the Interpolated marker
    ///   (i.e. the DAG *below* the interpolation point).
    /// * `chunk_min_block_x/z` — the chunk's minimum block coordinates.
    /// * `cell_count_xz` — cells per chunk edge (16 / cellWidth = 4).
    /// * `min_y`, `height` — the noise settings' minY and height.
    /// * `cell_width`, `cell_height` — 4 and 8 for the overworld.
    pub fn new(
        inner: &DfRef,
        chunk_min_block_x: i32,
        chunk_min_block_z: i32,
        cell_count_xz: i32,
        min_y: i32,
        height: i32,
        cell_width: i32,
        cell_height: i32,
    ) -> Self {
        // Match NoiseChunk: firstCellX = floorDiv(minBlockX, cellWidth), etc.
        let first_cell_x = chunk_min_block_x.div_euclid(cell_width);
        let first_cell_z = chunk_min_block_z.div_euclid(cell_width);
        let cell_count_y = height.div_euclid(cell_height);
        let cell_noise_min_y = min_y.div_euclid(cell_height);

        let nx = (cell_count_xz + 1) as usize;
        let nz = (cell_count_xz + 1) as usize;
        let ny = (cell_count_y + 1) as usize;

        let mut corners = vec![0.0f64; nx * nz * ny];
        for yi in 0..ny {
            let block_y = (yi as i32 + cell_noise_min_y) * cell_height;
            for zi in 0..nz {
                let block_z = (first_cell_z + zi as i32) * cell_width;
                for xi in 0..nx {
                    let block_x = (first_cell_x + xi as i32) * cell_width;
                    corners[xi + zi * nx + yi * nx * nz] =
                        inner.compute(&DensityContext::new(block_x, block_y, block_z));
                }
            }
        }

        Self {
            cell_width,
            cell_height,
            first_cell_x,
            first_cell_z,
            cell_noise_min_y,
            nx,
            nz,
            corners,
        }
    }

    /// Overworld defaults: cellWidth = 4, cellHeight = 8, full 16-block chunk.
    pub fn overworld(inner: &DfRef, chunk_min_block_x: i32, chunk_min_block_z: i32) -> Self {
        Self::new(inner, chunk_min_block_x, chunk_min_block_z, 4, -64, 384, 4, 8)
    }

    #[inline]
    fn corner(&self, xi: i32, yi: i32, zi: i32) -> f64 {
        self.corners[xi as usize + zi as usize * self.nx + yi as usize * self.nx * self.nz]
    }

    /// Trilinearly interpolate the density at a block position.
    ///
    /// The position must lie within the chunk column this interpolator was
    /// built for (block_x/z in [chunk_min, chunk_min + 16], block_y in
    /// [min_y, min_y + height]).
    pub fn sample(&self, block_x: i32, block_y: i32, block_z: i32) -> f64 {
        let origin_x = self.first_cell_x * self.cell_width;
        let origin_y = self.cell_noise_min_y * self.cell_height;
        let origin_z = self.first_cell_z * self.cell_width;

        let rel_x = block_x - origin_x;
        let rel_y = block_y - origin_y;
        let rel_z = block_z - origin_z;

        let cx = rel_x.div_euclid(self.cell_width);
        let cy = rel_y.div_euclid(self.cell_height);
        let cz = rel_z.div_euclid(self.cell_width);

        let fx = rel_x.rem_euclid(self.cell_width) as f64 / self.cell_width as f64;
        let fy = rel_y.rem_euclid(self.cell_height) as f64 / self.cell_height as f64;
        let fz = rel_z.rem_euclid(self.cell_width) as f64 / self.cell_width as f64;

        let n000 = self.corner(cx, cy, cz);
        let n100 = self.corner(cx + 1, cy, cz);
        let n010 = self.corner(cx, cy + 1, cz);
        let n110 = self.corner(cx + 1, cy + 1, cz);
        let n001 = self.corner(cx, cy, cz + 1);
        let n101 = self.corner(cx + 1, cy, cz + 1);
        let n011 = self.corner(cx, cy + 1, cz + 1);
        let n111 = self.corner(cx + 1, cy + 1, cz + 1);

        lerp3(fx, fy, fz, n000, n100, n010, n110, n001, n101, n011, n111)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::density::{Add, Constant, DensityFunction, Interpolated, MulConstant, YClampedGradient};
    use crate::noise::{NoiseParameters, NormalNoise};
    use crate::random::XoroshiroRandomSource;

    /// A smooth, deterministic inner function (no noise) for exact checks.
    fn poly_inner() -> DfRef {
        // f(x,y,z) = 0.001*x + 0.002*y + 0.003*z + 0.5 (linear → trilinear is exact)
        struct Poly;
        impl DensityFunction for Poly {
            fn compute(&self, ctx: &DensityContext) -> f64 {
                0.001 * ctx.x as f64 + 0.002 * ctx.y as f64 + 0.003 * ctx.z as f64 + 0.5
            }
            fn min_value(&self) -> f64 { f64::NEG_INFINITY }
            fn max_value(&self) -> f64 { f64::INFINITY }
        }
        std::sync::Arc::new(Poly)
    }

    #[test]
    fn corners_match_direct_evaluation() {
        let inner = poly_inner();
        let interp = NoiseInterpolator::overworld(&inner, 0, 0);
        // Corner (0,0,0) → block (0, -64, 0)
        let expected = inner.compute(&DensityContext::new(0, -64, 0));
        assert_eq!(interp.corner(0, 0, 0), expected);
        // Corner (4, 48, 4) → block (16, -64 + 48*8 = 320, 16)
        let expected = inner.compute(&DensityContext::new(16, 320, 16));
        assert_eq!(interp.corner(4, 48, 4), expected);
    }

    #[test]
    fn linear_function_reproduced_exactly() {
        // Trilinear interpolation of a linear function is exact everywhere.
        let inner = poly_inner();
        let interp = NoiseInterpolator::overworld(&inner, 0, 0);
        for &x in &[0, 1, 2, 3, 5, 8, 13, 15] {
            for &y in &[-64, -63, -60, -56, 0, 1, 63, 100, 318, 319] {
                for &z in &[0, 1, 7, 9, 14, 15] {
                    let got = interp.sample(x, y, z);
                    let want = inner.compute(&DensityContext::new(x, y, z));
                    assert!(
                        (got - want).abs() < 1e-12,
                        "mismatch at ({x},{y},{z}): {got} vs {want}"
                    );
                }
            }
        }
    }

    #[test]
    fn matches_interpolated_node() {
        // The fast grid path must be bit-identical to the reference
        // `Interpolated` density node over a real (noisy) inner function.
        let mut random = XoroshiroRandomSource::new(1234);
        let noise = NormalNoise::create(&mut random, NoiseParameters {
            first_octave: -8,
            amplitudes: vec![1.0, 1.0, 2.0, 2.0, 1.0],
        });
        let noise_df: DfRef = crate::density::NoiseDensity::new(noise, 0.25, 0.125);
        let inner: DfRef = Add::new(MulConstant::new(noise_df, 3.0), Constant::new(0.1));

        let interp_node = Interpolated::new_default(inner.clone(), 999);
        let grid = NoiseInterpolator::overworld(&inner, -16, -32);

        for x in -16..=-1 {
            for z in -32..=-17 {
                for y in (-64..=-64 + 383).step_by(7) {
                    let a = grid.sample(x, y, z);
                    let b = interp_node.compute(&DensityContext::new(x, y, z));
                    assert_eq!(a, b, "bit-exact mismatch at ({x},{y},{z}): {a} vs {b}");
                }
            }
        }
    }

    #[test]
    fn trilinear_midpoint_matches_hand_computed() {
        // Build a tiny grid (1 cell in each axis) with known corner values and
        // verify the center equals the hand-computed trilinear average.
        struct Corners;
        impl DensityFunction for Corners {
            // Value depends only on which corner is being sampled.
            fn compute(&self, ctx: &DensityContext) -> f64 {
                // corners are at x∈{0,4}, y∈{-64,-56}, z∈{0,4}
                let xi = (ctx.x / 4) as f64;
                let yi = ((ctx.y + 64) / 8) as f64;
                let zi = (ctx.z / 4) as f64;
                // distinct value per corner: v = 1*xi + 2*yi + 4*zi
                xi + 2.0 * yi + 4.0 * zi
            }
            fn min_value(&self) -> f64 { 0.0 }
            fn max_value(&self) -> f64 { 7.0 }
        }
        let inner: DfRef = std::sync::Arc::new(Corners);
        // 1 cell: cell_count_xz = 1 → nx = nz = 2; height 8 → ny = 2.
        let interp = NoiseInterpolator::new(&inner, 0, 0, 1, -64, 8, 4, 8);
        // Center of the single cell: (2, -60, 2) → fractions (0.5, 0.5, 0.5).
        // Corners: n000=0, n100=1, n010=2, n110=3, n001=4, n101=5, n011=6, n111=7.
        // Trilinear at (0.5,0.5,0.5) = average = 3.5.
        let got = interp.sample(2, -60, 2);
        assert!((got - 3.5).abs() < 1e-12, "center = {got}, want 3.5");
    }

    #[test]
    fn y_gradient_interpolates() {
        // A pure Y gradient should interpolate linearly in Y.
        let inner: DfRef = YClampedGradient::new(-64, 320, 1.5, -1.5);
        let interp = NoiseInterpolator::overworld(&inner, 0, 0);
        for y in -64..=319 {
            let got = interp.sample(0, y, 0);
            let want = inner.compute(&DensityContext::new(0, y, 0));
            assert!(
                (got - want).abs() < 1e-9,
                "y={y}: {got} vs {want}"
            );
        }
    }
}
