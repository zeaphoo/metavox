//! Density function system — 1:1 port of Minecraft's DensityFunction DAG.
//!
//! Every density function maps (x, y, z) → f64 and can be composed with
//! arithmetic operators to form a directed acyclic graph. The final density
//! drives block placement: positive = solid, negative = air/fluid.

use crate::noise::{BlendedNoise, NormalNoise};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

// ── Core trait ──────────────────────────────────────────────────────

pub trait DensityFunction: Send + Sync {
    fn compute(&self, ctx: &DensityContext) -> f64;
    fn min_value(&self) -> f64;
    fn max_value(&self) -> f64;
}

/// Evaluation context — block coordinates.
#[derive(Clone, Copy, Debug)]
pub struct DensityContext {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl DensityContext {
    pub fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }
}

/// Trait alias for shared density function references.
pub type DfRef = Arc<dyn DensityFunction>;

// ── Cell-based evaluator (NoiseChunk) ───────────────────────────────

thread_local! {
    /// Thread-local cache for density function evaluations.
    static DF_CACHE: RefCell<HashMap<(usize, i32, i32, i32), f64>> = RefCell::new(HashMap::new());
    static DF_CACHE_2D: RefCell<HashMap<(usize, i32, i32), f64>> = RefCell::new(HashMap::new());
    /// Pre-filled per-chunk interpolation grids, one per `Interpolated` node id.
    /// Exactly like MC's `NoiseChunk`: one 5×5×49 cell-corner grid covers the
    /// whole 16×16 chunk (cells of 4×4×8), and all 16 columns share it — a
    /// per-column grid (the old layout) rebuilt the same corners once per
    /// column, wasting ~4× the corner evaluations and, with the 5×5 base
    /// columns, ~9× the total work per chunk.
    static DF_GRIDS: RefCell<HashMap<usize, ChunkGrid>> = RefCell::new(HashMap::new());
}

/// MC `NoiseChunk` grid geometry (worldgen NoiseSettings default):
/// cellWidth = 4, cellHeight = 8, height = 384, minY = -64.
const CELL_XZ: i32 = 4;
const CELL_Y: i32 = 8;
/// MC `cellNoiseMinY = floorDiv(minY, cellHeight)`.
const CELL_NOISE_MIN_Y: i32 = crate::MIN_Y / CELL_Y;
/// MC `cellCountY + 1 = floorDiv(height, cellHeight) + 1` corner rows.
const GRID_Y_CELLS: usize = (crate::WORLD_HEIGHT / CELL_Y + 1) as usize;

/// MC `NoiseChunk.NoiseInterpolator` — one chunk's cell-corner grid for a
/// single `Interpolated` node. The inner DAG is evaluated once per corner
/// (5×5×49 for the whole 16×16 chunk), then every block sample is a cheap
/// array-indexed trilinear lerp — no per-cell HashMap.
struct ChunkGrid {
    /// Chunk coordinates the grid covers.
    chunk_x: i32,
    chunk_z: i32,
    /// Cell index of the grid's min corner in X and Z.
    min_cell_x: i32,
    min_cell_z: i32,
    cell_xz: i32,
    cell_y: i32,
    nx: usize,
    nz: usize,
    ny: usize,
    data: Vec<f64>,
}

impl ChunkGrid {
    /// Fill the grid for the 16-block chunk at (chunk_x, chunk_z).
    fn fill(inner: &DfRef, cell_xz: i32, cell_y: i32, chunk_x: i32, chunk_z: i32) -> Self {
        let min_cell_x = chunk_x * (16 / cell_xz);
        let min_cell_z = chunk_z * (16 / cell_xz);
        let nx = (16 / cell_xz + 1) as usize;
        let nz = nx;
        let ny = GRID_Y_CELLS;
        let mut data = Vec::with_capacity(nx * nz * ny);
        for yi in 0..ny {
            let block_y = (yi as i32 + CELL_NOISE_MIN_Y) * cell_y;
            for zi in 0..nz {
                let block_z = (min_cell_z + zi as i32) * cell_xz;
                for xi in 0..nx {
                    let block_x = (min_cell_x + xi as i32) * cell_xz;
                    data.push(inner.compute(&DensityContext::new(block_x, block_y, block_z)));
                }
            }
        }
        Self {
            chunk_x,
            chunk_z,
            min_cell_x,
            min_cell_z,
            cell_xz,
            cell_y,
            nx,
            nz,
            ny,
            data,
        }
    }

    /// Trilinear interpolation at a block position. Must lie in the chunk;
    /// positions outside the fixed grid fall back through `Interpolated`'s
    /// lazy path instead (never hit by the chunk fill loop).
    #[inline]
    fn sample(&self, x: i32, y: i32, z: i32) -> Option<f64> {
        let cx = x.div_euclid(self.cell_xz) - self.min_cell_x;
        let cz = z.div_euclid(self.cell_xz) - self.min_cell_z;
        let cy = y.div_euclid(self.cell_y) - CELL_NOISE_MIN_Y;
        if cx < 0 || cz < 0 || cy < 0 || cx as usize + 1 >= self.nx || cz as usize + 1 >= self.nz || cy as usize + 1 >= self.ny {
            return None;
        }
        let fx = x.rem_euclid(self.cell_xz) as f64 / self.cell_xz as f64;
        let fy = y.rem_euclid(self.cell_y) as f64 / self.cell_y as f64;
        let fz = z.rem_euclid(self.cell_xz) as f64 / self.cell_xz as f64;

        let idx = |xi: usize, yi: usize, zi: usize| -> f64 {
            self.data[xi + zi * self.nx + yi * self.nx * self.nz]
        };
        let cxi = cx as usize;
        let cyi = cy as usize;
        let czi = cz as usize;

        // Same arithmetic order as the lazy path / Mth.lerp3 (x, then y, then z).
        let v000 = idx(cxi, cyi, czi);
        let v100 = idx(cxi + 1, cyi, czi);
        let v010 = idx(cxi, cyi + 1, czi);
        let v110 = idx(cxi + 1, cyi + 1, czi);
        let v001 = idx(cxi, cyi, czi + 1);
        let v101 = idx(cxi + 1, cyi, czi + 1);
        let v011 = idx(cxi, cyi + 1, czi + 1);
        let v111 = idx(cxi + 1, cyi + 1, czi + 1);

        let x00 = v000 + fx * (v100 - v000);
        let x01 = v001 + fx * (v101 - v001);
        let x10 = v010 + fx * (v110 - v010);
        let x11 = v011 + fx * (v111 - v011);
        let y0 = x00 + fy * (x10 - x00);
        let y1 = x01 + fy * (x11 - x01);
        Some(y0 + fz * (y1 - y0))
    }
}

/// An "interpolated" density function — evaluates on a 4×4×8 cell grid
/// and uses trilinear interpolation for positions within cells.
/// This matches Minecraft's NoiseChunk + Interpolated wrapper.
pub struct Interpolated {
    inner: DfRef,
    /// Cell size for XZ (horizontal) — Minecraft uses 4.
    cell_xz: i32,
    /// Cell size for Y (vertical) — Minecraft uses 8.
    cell_y: i32,
    /// Unique id for cache keying.
    id: usize,
}

impl Interpolated {
    pub fn new(inner: DfRef, cell_xz: i32, cell_y: i32, id: usize) -> DfRef {
        Arc::new(Self { inner, cell_xz, cell_y, id })
    }

    pub fn new_default(inner: DfRef, id: usize) -> DfRef {
        Self::new(inner, 4, 8, id)
    }
}

impl DensityFunction for Interpolated {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        // MC NoiseChunk: the interpolated node samples the chunk's pre-filled
        // cell grid. Key the grid by node id + the 16-block chunk containing
        // (x, z); all 16 columns of a chunk share one grid.
        let chunk_x = ctx.x.div_euclid(16);
        let chunk_z = ctx.z.div_euclid(16);
        // Fast path: a read-only borrow + lookup covers ~98k of every ~99k
        // samples (the grid is built once per chunk, then only hit). The old
        // code took a `borrow_mut` + `Entry` on every single block sample,
        // which dominated the fill phase (~26 ms/column).
        let fast = DF_GRIDS.with(|grids| {
            match grids.borrow().get(&self.id) {
                Some(grid) if grid.chunk_x == chunk_x && grid.chunk_z == chunk_z => grid.sample(ctx.x, ctx.y, ctx.z),
                _ => None,
            }
        });
        match fast {
            Some(v) => v,
            None => {
                // Grid missing (first sample in this chunk): build it.
                let v = DF_GRIDS.with(|grids| {
                    let mut grids = grids.borrow_mut();
                    let entry = grids.entry(self.id);
                    let grid = match entry {
                        std::collections::hash_map::Entry::Occupied(e) if e.get().chunk_x == chunk_x && e.get().chunk_z == chunk_z => e.into_mut(),
                        std::collections::hash_map::Entry::Occupied(mut e) => {
                            e.insert(ChunkGrid::fill(&self.inner, self.cell_xz, self.cell_y, chunk_x, chunk_z));
                            e.into_mut()
                        }
                        std::collections::hash_map::Entry::Vacant(v) => {
                            v.insert(ChunkGrid::fill(&self.inner, self.cell_xz, self.cell_y, chunk_x, chunk_z))
                        }
                    };
                    grid.sample(ctx.x, ctx.y, ctx.z)
                });
                match v {
                    Some(v) => v,
            // Out of the fixed grid (never in column generation): fall back to
            // the lazy per-cell cache used for arbitrary standalone queries.
            None => {
                let cell_x = ctx.x.div_euclid(self.cell_xz);
                let cell_y = ctx.y.div_euclid(self.cell_y);
                let cell_z = ctx.z.div_euclid(self.cell_xz);

                let fx = ctx.x.rem_euclid(self.cell_xz) as f64 / self.cell_xz as f64;
                let fy = ctx.y.rem_euclid(self.cell_y) as f64 / self.cell_y as f64;
                let fz = ctx.z.rem_euclid(self.cell_xz) as f64 / self.cell_xz as f64;

                let v000 = self.cached_sample(cell_x, cell_y, cell_z);
                let v100 = self.cached_sample(cell_x + 1, cell_y, cell_z);
                let v010 = self.cached_sample(cell_x, cell_y + 1, cell_z);
                let v110 = self.cached_sample(cell_x + 1, cell_y + 1, cell_z);
                let v001 = self.cached_sample(cell_x, cell_y, cell_z + 1);
                let v101 = self.cached_sample(cell_x + 1, cell_y, cell_z + 1);
                let v011 = self.cached_sample(cell_x, cell_y + 1, cell_z + 1);
                let v111 = self.cached_sample(cell_x + 1, cell_y + 1, cell_z + 1);

                        let x00 = v000 + fx * (v100 - v000);
                        let x01 = v001 + fx * (v101 - v001);
                        let x10 = v010 + fx * (v110 - v010);
                        let x11 = v011 + fx * (v111 - v011);
                        let y0 = x00 + fy * (x10 - x00);
                        let y1 = x01 + fy * (x11 - x01);
                        y0 + fz * (y1 - y0)
                    }
                }
            }
        }
    }

    fn min_value(&self) -> f64 { self.inner.min_value() }
    fn max_value(&self) -> f64 { self.inner.max_value() }
}

impl Interpolated {
    fn cached_sample(&self, cell_x: i32, cell_y: i32, cell_z: i32) -> f64 {
        let key = (self.id, cell_x, cell_y, cell_z);
        DF_CACHE.with(|cache| {
            let cache = cache.borrow();
            if let Some(&v) = cache.get(&key) {
                return v;
            }
            drop(cache);
            let v = self.inner.compute(&DensityContext::new(
                cell_x * self.cell_xz,
                cell_y * self.cell_y,
                cell_z * self.cell_xz,
            ));
            DF_CACHE.with(|cache| {
                cache.borrow_mut().insert(key, v);
            });
            v
        })
    }
}

/// Clear all density function caches. Call at the start of each chunk generation.
pub fn clear_df_caches() {
    DF_CACHE.with(|c| c.borrow_mut().clear());
    DF_CACHE_2D.with(|c| c.borrow_mut().clear());
    DF_GRIDS.with(|c| c.borrow_mut().clear());
}

// ── Leaf functions ──────────────────────────────────────────────────

/// Constant value.
pub struct Constant {
    value: f64,
}

impl Constant {
    pub fn new(value: f64) -> DfRef {
        Arc::new(Self { value })
    }
}

impl DensityFunction for Constant {
    fn compute(&self, _ctx: &DensityContext) -> f64 {
        self.value
    }
    fn min_value(&self) -> f64 { self.value }
    fn max_value(&self) -> f64 { self.value }
}

/// Wraps a NormalNoise with coordinate scaling.
pub struct NoiseDensity {
    noise: NormalNoise,
    xz_scale: f64,
    y_scale: f64,
}

impl NoiseDensity {
    pub fn new(noise: NormalNoise, xz_scale: f64, y_scale: f64) -> DfRef {
        Arc::new(Self { noise, xz_scale, y_scale })
    }
}

impl DensityFunction for NoiseDensity {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.noise.get_value(
            ctx.x as f64 * self.xz_scale,
            ctx.y as f64 * self.y_scale,
            ctx.z as f64 * self.xz_scale,
        )
    }
    fn min_value(&self) -> f64 { -self.noise.max_value() }
    fn max_value(&self) -> f64 { self.noise.max_value() }
}

/// Y-clamped gradient: maps Y from [from_y, to_y] to [from_val, to_val].
pub struct YClampedGradient {
    from_y: i32,
    to_y: i32,
    from_val: f64,
    to_val: f64,
}

impl YClampedGradient {
    pub fn new(from_y: i32, to_y: i32, from_val: f64, to_val: f64) -> DfRef {
        Arc::new(Self { from_y, to_y, from_val, to_val })
    }
}

impl DensityFunction for YClampedGradient {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let t = ((ctx.y - self.from_y) as f64 / (self.to_y - self.from_y) as f64)
            .clamp(0.0, 1.0);
        self.from_val + t * (self.to_val - self.from_val)
    }
    fn min_value(&self) -> f64 { self.from_val.min(self.to_val) }
    fn max_value(&self) -> f64 { self.from_val.max(self.to_val) }
}

// ── Composed functions ──────────────────────────────────────────────

/// a + b
pub struct Add {
    a: DfRef,
    b: DfRef,
}

impl Add {
    pub fn new(a: DfRef, b: DfRef) -> DfRef { Arc::new(Self { a, b }) }
}

impl DensityFunction for Add {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.a.compute(ctx) + self.b.compute(ctx)
    }
    fn min_value(&self) -> f64 { self.a.min_value() + self.b.min_value() }
    fn max_value(&self) -> f64 { self.a.max_value() + self.b.max_value() }
}

/// a * b
pub struct Mul {
    a: DfRef,
    b: DfRef,
}

impl Mul {
    pub fn new(a: DfRef, b: DfRef) -> DfRef { Arc::new(Self { a, b }) }
}

impl DensityFunction for Mul {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.a.compute(ctx) * self.b.compute(ctx)
    }
    fn min_value(&self) -> f64 {
        // Conservative: the product range is [a_min*b_min, a_max*b_max] crossed
        let am = self.a.min_value(); let a_max = self.a.max_value();
        let bm = self.b.min_value(); let b_max = self.b.max_value();
        (am * bm).min(am * b_max).min(a_max * bm).min(a_max * b_max)
    }
    fn max_value(&self) -> f64 {
        let am = self.a.min_value(); let a_max = self.a.max_value();
        let bm = self.b.min_value(); let b_max = self.b.max_value();
        (am * bm).max(am * b_max).max(a_max * bm).max(a_max * b_max)
    }
}

/// Mul by constant — more efficient, computed at construction.
pub struct MulConstant {
    inner: DfRef,
    constant: f64,
    min_val: f64,
    max_val: f64,
}

impl MulConstant {
    pub fn new(inner: DfRef, constant: f64) -> DfRef {
        let (min_val, max_val) = if constant >= 0.0 {
            (inner.min_value() * constant, inner.max_value() * constant)
        } else {
            (inner.max_value() * constant, inner.min_value() * constant)
        };
        Arc::new(Self { inner, constant, min_val, max_val })
    }
}

impl DensityFunction for MulConstant {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.inner.compute(ctx) * self.constant
    }
    fn min_value(&self) -> f64 { self.min_val }
    fn max_value(&self) -> f64 { self.max_val }
}

/// min(a, b)
pub struct Min {
    a: DfRef,
    b: DfRef,
}

impl Min {
    pub fn new(a: DfRef, b: DfRef) -> DfRef { Arc::new(Self { a, b }) }
}

impl DensityFunction for Min {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.a.compute(ctx).min(self.b.compute(ctx))
    }
    fn min_value(&self) -> f64 { self.a.min_value().min(self.b.min_value()) }
    fn max_value(&self) -> f64 { self.a.max_value().min(self.b.max_value()) }
}

/// max(a, b)
pub struct Max {
    a: DfRef,
    b: DfRef,
}

impl Max {
    pub fn new(a: DfRef, b: DfRef) -> DfRef { Arc::new(Self { a, b }) }
}

impl DensityFunction for Max {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.a.compute(ctx).max(self.b.compute(ctx))
    }
    fn min_value(&self) -> f64 { self.a.min_value().max(self.b.min_value()) }
    fn max_value(&self) -> f64 { self.a.max_value().max(self.b.max_value()) }
}

/// Clamp: clamp(input, min, max)
pub struct Clamp {
    input: DfRef,
    clamp_min: f64,
    clamp_max: f64,
}

impl Clamp {
    pub fn new(input: DfRef, clamp_min: f64, clamp_max: f64) -> DfRef {
        Arc::new(Self { input, clamp_min, clamp_max })
    }
}

impl DensityFunction for Clamp {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.input.compute(ctx).clamp(self.clamp_min, self.clamp_max)
    }
    fn min_value(&self) -> f64 {
        self.input.min_value().max(self.clamp_min).min(self.clamp_max)
    }
    fn max_value(&self) -> f64 {
        self.input.max_value().min(self.clamp_max).max(self.clamp_min)
    }
}

/// Range choice: if min_inclusive <= input < max_exclusive → in_range, else out_of_range
pub struct RangeChoice {
    input: DfRef,
    min_inclusive: f64,
    max_exclusive: f64,
    when_in_range: DfRef,
    when_out_of_range: DfRef,
}

impl RangeChoice {
    pub fn new(
        input: DfRef, min: f64, max: f64,
        in_range: DfRef, out_of_range: DfRef,
    ) -> DfRef {
        Arc::new(Self { input, min_inclusive: min, max_exclusive: max, when_in_range: in_range, when_out_of_range: out_of_range })
    }
}

impl DensityFunction for RangeChoice {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let v = self.input.compute(ctx);
        if v >= self.min_inclusive && v < self.max_exclusive {
            self.when_in_range.compute(ctx)
        } else {
            self.when_out_of_range.compute(ctx)
        }
    }
    fn min_value(&self) -> f64 {
        self.when_in_range.min_value().min(self.when_out_of_range.min_value())
    }
    fn max_value(&self) -> f64 {
        self.when_in_range.max_value().max(self.when_out_of_range.max_value())
    }
}

/// Square: value * value, preserving sign (like Mth.square).
/// Matches DensityFunctions.square().
pub struct Square {
    argument: DfRef,
}

impl Square {
    pub fn new(argument: DfRef) -> DfRef { Arc::new(Self { argument }) }
}

impl DensityFunction for Square {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let v = self.argument.compute(ctx);
        v * v
    }
    fn min_value(&self) -> f64 {
        let a = self.argument.min_value();
        let b = self.argument.max_value();
        if a <= 0.0 && b >= 0.0 { 0.0 } else { (a * a).min(b * b) }
    }
    fn max_value(&self) -> f64 {
        (self.argument.min_value().abs()).max(self.argument.max_value().abs()).powi(2)
    }
}

/// Squeeze: transforms density to sharpen terrain transitions.
/// f(x) = x + clamp(x, -1, 1) * (abs(x) * -0.3)
/// Actually: x / (abs(x) * 0.3 + 1)  -- approximates Minecraft's squeeze
/// Minecraft's actual squeeze: value / (1.0 - 0.3 * (1.0 - abs(value))^2) but only for |x| < 1
pub struct Squeeze {
    argument: DfRef,
}

impl Squeeze {
    pub fn new(argument: DfRef) -> DfRef { Arc::new(Self { argument }) }
}

impl DensityFunction for Squeeze {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let d0 = self.argument.compute(ctx);
        let d2 = d0.clamp(-1.0, 1.0);
        d2 / 2.0 - d2 * d2 * d2 / 24.0
    }
    fn min_value(&self) -> f64 {
        let a = self.argument.min_value().clamp(-1.0, 1.0);
        let b = self.argument.max_value().clamp(-1.0, 1.0);
        (a / 2.0 - a * a * a / 24.0).min(b / 2.0 - b * b * b / 24.0)
    }
    fn max_value(&self) -> f64 {
        let a = self.argument.min_value().clamp(-1.0, 1.0);
        let b = self.argument.max_value().clamp(-1.0, 1.0);
        (a / 2.0 - a * a * a / 24.0).max(b / 2.0 - b * b * b / 24.0)
    }
}

/// Shifted noise — matches `DensityFunctions.ShiftedNoise`.
/// Samples a noise at (x*xz_scale + shift_x, y*y_scale + shift_y, z*xz_scale + shift_z),
/// where the shifts are themselves density functions. Note the shift values are
/// added directly (NOT multiplied by the scale), exactly as in Minecraft.
pub struct ShiftedNoise {
    shift_x: DfRef,
    shift_y: DfRef,
    shift_z: DfRef,
    xz_scale: f64,
    y_scale: f64,
    noise: NormalNoise,
}

impl ShiftedNoise {
    pub fn new(
        noise: &NormalNoise,
        shift_x: DfRef,
        shift_y: DfRef,
        shift_z: DfRef,
        xz_scale: f64,
        y_scale: f64,
    ) -> DfRef {
        Arc::new(Self {
            shift_x,
            shift_y,
            shift_z,
            xz_scale,
            y_scale,
            noise: noise.clone(),
        })
    }

    /// No shifts — samples at (x*xz_scale, 0, z*xz_scale).
    pub fn unshifted(noise: &NormalNoise, xz_scale: f64) -> DfRef {
        Self::new(
            noise,
            Constant::new(0.0),
            Constant::new(0.0),
            Constant::new(0.0),
            xz_scale,
            0.0,
        )
    }

    /// 2D shift (shift_y = 0, y_scale = 0) — the common overworld case.
    pub fn with_shifts(noise: &NormalNoise, shift_x: DfRef, shift_z: DfRef, xz_scale: f64) -> DfRef {
        Self::new(noise, shift_x, Constant::new(0.0), shift_z, xz_scale, 0.0)
    }
}

impl DensityFunction for ShiftedNoise {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let d0 = ctx.x as f64 * self.xz_scale + self.shift_x.compute(ctx);
        let d1 = ctx.y as f64 * self.y_scale + self.shift_y.compute(ctx);
        let d2 = ctx.z as f64 * self.xz_scale + self.shift_z.compute(ctx);
        self.noise.get_value(d0, d1, d2)
    }
    fn min_value(&self) -> f64 { -self.noise.max_value() }
    fn max_value(&self) -> f64 { self.noise.max_value() }
}

// ── More composed functions needed for overworld terrain ────────────

/// quarter_negative: if x >= 0 → x, else → x * 0.25
pub struct QuarterNegative {
    argument: DfRef,
}

impl QuarterNegative {
    pub fn new(argument: DfRef) -> DfRef { Arc::new(Self { argument }) }
}

impl DensityFunction for QuarterNegative {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let v = self.argument.compute(ctx);
        if v >= 0.0 { v } else { v * 0.25 }
    }
    fn min_value(&self) -> f64 {
        let m = self.argument.min_value();
        if m >= 0.0 { m } else { m * 0.25 }
    }
    fn max_value(&self) -> f64 {
        let m = self.argument.max_value();
        if m >= 0.0 { m } else { m }
    }
}

/// half_negative: if x >= 0 → x, else → x * 0.5
pub struct HalfNegative {
    argument: DfRef,
}

impl HalfNegative {
    pub fn new(argument: DfRef) -> DfRef { Arc::new(Self { argument }) }
}

impl DensityFunction for HalfNegative {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let v = self.argument.compute(ctx);
        if v >= 0.0 { v } else { v * 0.5 }
    }
    fn min_value(&self) -> f64 {
        let m = self.argument.min_value();
        if m >= 0.0 { m } else { m * 0.5 }
    }
    fn max_value(&self) -> f64 {
        let m = self.argument.max_value();
        if m >= 0.0 { m } else { m }
    }
}

/// Invert: 1.0 / value (reciprocal, matching Minecraft's INVERT)
pub struct Invert {
    argument: DfRef,
}

impl Invert {
    pub fn new(argument: DfRef) -> DfRef { Arc::new(Self { argument }) }
}

impl DensityFunction for Invert {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let v = self.argument.compute(ctx);
        1.0 / v
    }
    fn min_value(&self) -> f64 {
        let a = self.argument.min_value();
        let b = self.argument.max_value();
        if a <= 0.0 && b >= 0.0 {
            f64::NEG_INFINITY
        } else if b < 0.0 {
            1.0 / b
        } else {
            1.0 / a
        }
    }
    fn max_value(&self) -> f64 {
        let a = self.argument.min_value();
        let b = self.argument.max_value();
        if a <= 0.0 && b >= 0.0 {
            f64::INFINITY
        } else if b < 0.0 {
            1.0 / a
        } else {
            1.0 / b
        }
    }
}

/// Abs: absolute value
pub struct Abs {
    argument: DfRef,
}

impl Abs {
    pub fn new(argument: DfRef) -> DfRef { Arc::new(Self { argument }) }
}

impl DensityFunction for Abs {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.argument.compute(ctx).abs()
    }
    fn min_value(&self) -> f64 {
        let a = self.argument.min_value();
        let b = self.argument.max_value();
        if a <= 0.0 && b >= 0.0 { 0.0 } else { a.abs().min(b.abs()) }
    }
    fn max_value(&self) -> f64 {
        self.argument.min_value().abs().max(self.argument.max_value().abs())
    }
}

/// Cube: value * value * value (matches DensityFunctions CUBE mapped op).
pub struct Cube {
    argument: DfRef,
}

impl Cube {
    pub fn new(argument: DfRef) -> DfRef { Arc::new(Self { argument }) }
}

impl DensityFunction for Cube {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let v = self.argument.compute(ctx);
        v * v * v
    }
    fn min_value(&self) -> f64 {
        let a = self.argument.min_value();
        let b = self.argument.max_value();
        (a * a * a).min(b * b * b)
    }
    fn max_value(&self) -> f64 {
        let a = self.argument.min_value();
        let b = self.argument.max_value();
        (a * a * a).max(b * b * b)
    }
}

/// Rarity value mapper for `WeirdScaledSampler`.
/// Matches `DensityFunctions.WeirdScaledSampler.RarityValueMapper`.
#[derive(Clone, Copy)]
pub enum RarityValueMapper {
    /// type_1 — getSpaghettiRarity3D, maxRarity 2.0.
    Type1,
    /// type_2 — getSphaghettiRarity2D, maxRarity 3.0.
    Type2,
}

impl RarityValueMapper {
    fn map(&self, d0: f64) -> f64 {
        match self {
            // getSpaghettiRarity3D
            RarityValueMapper::Type1 => {
                if d0 < -0.5 { 0.75 } else if d0 < 0.0 { 1.0 } else if d0 < 0.5 { 1.5 } else { 2.0 }
            }
            // getSphaghettiRarity2D
            RarityValueMapper::Type2 => {
                if d0 < -0.75 { 0.5 } else if d0 < -0.5 { 0.75 } else if d0 < 0.5 { 1.0 } else if d0 < 0.75 { 2.0 } else { 3.0 }
            }
        }
    }

    fn max_rarity(&self) -> f64 {
        match self {
            RarityValueMapper::Type1 => 2.0,
            RarityValueMapper::Type2 => 3.0,
        }
    }
}

/// Weird scaled sampler — matches `DensityFunctions.WeirdScaledSampler`.
/// Maps the input through a rarity function, then samples a noise at
/// position / rarity, scaled by rarity. Used for cave spaghetti/entrances.
pub struct WeirdScaledSampler {
    input: DfRef,
    noise: NormalNoise,
    mapper: RarityValueMapper,
}

impl WeirdScaledSampler {
    pub fn new(input: DfRef, noise: NormalNoise, mapper: RarityValueMapper) -> DfRef {
        Arc::new(Self { input, noise, mapper })
    }
}

impl DensityFunction for WeirdScaledSampler {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let d0 = self.input.compute(ctx);
        let d1 = self.mapper.map(d0);
        d1 * self.noise.get_value(
            ctx.x as f64 / d1,
            ctx.y as f64 / d1,
            ctx.z as f64 / d1,
        ).abs()
    }
    fn min_value(&self) -> f64 { 0.0 }
    fn max_value(&self) -> f64 { self.mapper.max_rarity() * self.noise.max_value() }
}

/// ShiftA — matches `DensityFunctions.ShiftA` (a `ShiftNoise` over the offset
/// noise): `offset.getValue(x*0.25, 0, z*0.25) * 4`.
pub struct ShiftA {
    noise: NormalNoise,
}

impl ShiftA {
    pub fn new(noise: NormalNoise) -> DfRef { Arc::new(Self { noise }) }
}

impl DensityFunction for ShiftA {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.noise.get_value(ctx.x as f64 * 0.25, 0.0, ctx.z as f64 * 0.25) * 4.0
    }
    fn min_value(&self) -> f64 { -self.noise.max_value() * 4.0 }
    fn max_value(&self) -> f64 { self.noise.max_value() * 4.0 }
}

/// ShiftB — matches `DensityFunctions.ShiftB`: `offset.getValue(z*0.25, x*0.25, 0) * 4`.
pub struct ShiftB {
    noise: NormalNoise,
}

impl ShiftB {
    pub fn new(noise: NormalNoise) -> DfRef { Arc::new(Self { noise }) }
}

impl DensityFunction for ShiftB {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.noise.get_value(ctx.z as f64 * 0.25, ctx.x as f64 * 0.25, 0.0) * 4.0
    }
    fn min_value(&self) -> f64 { -self.noise.max_value() * 4.0 }
    fn max_value(&self) -> f64 { self.noise.max_value() * 4.0 }
}

/// FindTopSurface — matches `DensityFunctions.FindTopSurface`. Scans downward
/// from `floor(upperBound / cellHeight) * cellHeight` in `cellHeight` steps and
/// returns the first Y where `density > 0`, else `lowerBound`.
pub struct FindTopSurface {
    density: DfRef,
    upper_bound: DfRef,
    lower_bound: i32,
    cell_height: i32,
}

impl FindTopSurface {
    pub fn new(density: DfRef, upper_bound: DfRef, lower_bound: i32, cell_height: i32) -> DfRef {
        Arc::new(Self { density, upper_bound, lower_bound, cell_height })
    }
}

impl DensityFunction for FindTopSurface {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let i = crate::noise::floor(self.upper_bound.compute(ctx) / self.cell_height as f64)
            * self.cell_height;
        if i <= self.lower_bound {
            return self.lower_bound as f64;
        }
        let mut j = i;
        while j >= self.lower_bound {
            if self.density.compute(&DensityContext::new(ctx.x, j, ctx.z)) > 0.0 {
                return j as f64;
            }
            j -= self.cell_height;
        }
        self.lower_bound as f64
    }
    fn min_value(&self) -> f64 { self.lower_bound as f64 }
    fn max_value(&self) -> f64 { (self.lower_bound as f64).max(self.upper_bound.max_value()) }
}

/// BlendDensity — matches `DensityFunctions.BlendDensity`. With an empty
/// `Blender` (a freshly generated world), `blendDensity(ctx, d0)` returns `d0`
/// unchanged, so this is an identity wrapper around its input.
pub struct BlendDensity {
    inner: DfRef,
}

impl BlendDensity {
    pub fn new(inner: DfRef) -> DfRef { Arc::new(Self { inner }) }
}

impl DensityFunction for BlendDensity {
    fn compute(&self, ctx: &DensityContext) -> f64 { self.inner.compute(ctx) }
    fn min_value(&self) -> f64 { f64::NEG_INFINITY }
    fn max_value(&self) -> f64 { f64::INFINITY }
}

/// BlendAlpha — matches `DensityFunctions.BlendAlpha.INSTANCE`, the constant
/// 1.0 used when there is no old terrain to blend with.
pub struct BlendAlpha;

impl BlendAlpha {
    pub fn new() -> DfRef { Arc::new(Self) }
}

impl DensityFunction for BlendAlpha {
    fn compute(&self, _ctx: &DensityContext) -> f64 { 1.0 }
    fn min_value(&self) -> f64 { 1.0 }
    fn max_value(&self) -> f64 { 1.0 }
}

/// BlendOffset — returns 0.0 for simplicity.
pub struct BlendOffset;

impl BlendOffset {
    pub fn new() -> DfRef { Arc::new(Self) }
}

impl DensityFunction for BlendOffset {
    fn compute(&self, _ctx: &DensityContext) -> f64 { 0.0 }
    fn min_value(&self) -> f64 { 0.0 }
    fn max_value(&self) -> f64 { 1.0 }
}

/// CacheOnce — delegates to inner, with thread-local single-eval cache.
pub struct CacheOnce {
    inner: DfRef,
    id: usize,
}

impl CacheOnce {
    pub fn new(inner: DfRef, id: usize) -> DfRef { Arc::new(Self { inner, id }) }
}

impl DensityFunction for CacheOnce {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let key = (self.id, ctx.x, ctx.y, ctx.z);
        DF_CACHE.with(|cache| {
            if let Some(&v) = cache.borrow().get(&key) {
                return v;
            }
            drop(cache.borrow());
            let v = self.inner.compute(ctx);
            DF_CACHE.with(|cache| {
                cache.borrow_mut().insert(key, v);
            });
            v
        })
    }
    fn min_value(&self) -> f64 { self.inner.min_value() }
    fn max_value(&self) -> f64 { self.inner.max_value() }
}

/// FlatCache — 2D memoization keyed by `(x, z)`, matching `NoiseChunk.FlatCache`
/// (which ignores `y` and precomputes on the chunk's quart grid). The wrapped
/// function is y-independent, so caching by `(x, z)` is value-identical to
/// direct evaluation — just far cheaper.
pub struct FlatCache {
    inner: DfRef,
    id: usize,
}

impl FlatCache {
    pub fn new(inner: DfRef, id: usize) -> DfRef { Arc::new(Self { inner, id }) }
}

impl DensityFunction for FlatCache {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let key = (self.id, ctx.x, ctx.z);
        let cached = DF_CACHE_2D.with(|cache| cache.borrow().get(&key).copied());
        if let Some(v) = cached {
            return v;
        }
        let v = self.inner.compute(ctx);
        DF_CACHE_2D.with(|cache| {
            cache.borrow_mut().insert(key, v);
        });
        v
    }
    fn min_value(&self) -> f64 { self.inner.min_value() }
    fn max_value(&self) -> f64 { self.inner.max_value() }
}

/// Cache2d — 2D memoization keyed by `(x, z)`, matching `NoiseChunk.Cache2D`
/// (MC keeps only the last `(x, z)`; a full memo is a superset with identical
/// values). The wrapped function is y-independent.
pub struct Cache2d {
    inner: DfRef,
    id: usize,
}

impl Cache2d {
    pub fn new(inner: DfRef, id: usize) -> DfRef { Arc::new(Self { inner, id }) }
}

impl DensityFunction for Cache2d {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        let key = (self.id, ctx.x, ctx.z);
        let cached = DF_CACHE_2D.with(|cache| cache.borrow().get(&key).copied());
        if let Some(v) = cached {
            return v;
        }
        let v = self.inner.compute(ctx);
        DF_CACHE_2D.with(|cache| {
            cache.borrow_mut().insert(key, v);
        });
        v
    }
    fn min_value(&self) -> f64 { self.inner.min_value() }
    fn max_value(&self) -> f64 { self.inner.max_value() }
}

/// Y density function — simply returns the Y coordinate.
pub struct YDensity;

impl YDensity {
    pub fn new() -> DfRef { Arc::new(Self) }
}

impl DensityFunction for YDensity {
    fn compute(&self, ctx: &DensityContext) -> f64 { ctx.y as f64 }
    fn min_value(&self) -> f64 { -64.0 }
    fn max_value(&self) -> f64 { 320.0 }
}

/// BlendedNoise density node — wraps the real three-PerlinNoise
/// `noise::BlendedNoise` (min/max/main blend) as a `DensityFunction`.
/// Matches Minecraft's `BlendedNoise` (a `DensityFunction.SimpleFunction`).
pub struct BlendedNoiseDf {
    noise: BlendedNoise,
}

impl BlendedNoiseDf {
    pub fn new(noise: BlendedNoise) -> DfRef {
        Arc::new(Self { noise })
    }
}

impl DensityFunction for BlendedNoiseDf {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.noise.compute(ctx.x, ctx.y, ctx.z)
    }
    fn min_value(&self) -> f64 { self.noise.min_value() }
    fn max_value(&self) -> f64 { self.noise.max_value() }
}

/// EndIslandDensityFunction — matches `DensityFunctions.EndIslandDensityFunction`.
/// Generates the End's floating island terrain using a SimplexNoise.
pub struct EndIslandDensityFunction {
    island_noise: crate::simplex::SimplexNoise,
}

impl EndIslandDensityFunction {
    pub fn new(seed: i64) -> DfRef {
        let mut rng = crate::simplex::LegacyRandomSource::new(seed);
        rng.consume_count(17292);
        let island_noise = crate::simplex::SimplexNoise::new(&mut rng);
        Arc::new(Self { island_noise })
    }

    fn get_height_value(&self, i: i32, j: i32) -> f32 {
        let k = i / 2;
        let l = j / 2;
        let i1 = i % 2;
        let j1 = j % 2;
        let mut f = 100.0 - ((i * i + j * j) as f32).sqrt() * 8.0;
        f = f.clamp(-100.0, 80.0);

        for k1 in -12..=12 {
            for l1 in -12..=12 {
                let i2 = (k + k1) as i64;
                let j2 = (l + l1) as i64;
                if i2 * i2 + j2 * j2 > 4096
                    && self.island_noise.get_value_2d(i2 as f64, j2 as f64) < -0.9
                {
                    let f1 =
                        ((i2.unsigned_abs() as f32) * 3439.0 + (j2.unsigned_abs() as f32) * 147.0)
                            % 13.0
                            + 9.0;
                    let f2 = (i1 - k1 * 2) as f32;
                    let f3 = (j1 - l1 * 2) as f32;
                    let mut f4 = 100.0 - (f2 * f2 + f3 * f3).sqrt() * f1;
                    f4 = f4.clamp(-100.0, 80.0);
                    f = f.max(f4);
                }
            }
        }
        f
    }
}

impl DensityFunction for EndIslandDensityFunction {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        (self.get_height_value(ctx.x / 8, ctx.z / 8) as f64 - 8.0) / 128.0
    }
    fn min_value(&self) -> f64 { -0.84375 }
    fn max_value(&self) -> f64 { 0.5625 }
}
