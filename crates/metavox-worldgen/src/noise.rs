//! Minecraft-compatible noise synthesis — 1:1 ports of the Java implementations.
//!
//! Based on the Minecraft 1.21.11 codebase:
//! - `ImprovedNoise` → 3D Perlin noise with gradient vectors
//! - `PerlinNoise` → fractal summation over octaves (modern + legacy paths)
//! - `NormalNoise` → two PerlinNoise instances combined with value scaling
//! - `BlendedNoise` → three PerlinNoise instances blended (min/max/main)
//!
//! All algorithms match the Java implementations exactly, including the
//! permutation-table shuffle, gradient dot products, smoothstep
//! interpolation, octave scaling factors, and — critically — the random
//! stream derivation (see `random.rs`). Given the same seed, every noise
//! value is bit-identical to the game.

use crate::random::{PositionalRandomFactory, RandomSource};

// ── Math helpers (exact ports of net.minecraft.util.Mth) ──────────────

/// Exact `Mth.floor(double)` → i32.
#[inline]
pub fn floor(d: f64) -> i32 {
    let i = d as i32;
    if d < i as f64 { i - 1 } else { i }
}

/// Exact `Mth.lfloor(double)` → i64.
#[inline]
pub fn lfloor(d: f64) -> i64 {
    let i = d as i64;
    if d < i as f64 { i - 1 } else { i }
}

/// Exact `Mth.ceil(double)` → i32.
#[inline]
pub fn ceil(d: f64) -> i32 {
    let i = d as i32;
    if d > i as f64 { i + 1 } else { i }
}

/// Exact `Mth.ceil(float)` → i32.
#[inline]
pub fn ceil_f32(f: f32) -> i32 {
    let i = f as i32;
    if f > i as f32 { i + 1 } else { i }
}

/// `Mth.SIN_SCALE` — the sine-table index scale (`65536 / (2π)`).
const SIN_SCALE: f64 = 10430.378350470453;

/// Build the 65536-entry sine table exactly as `Mth`'s static initializer:
/// `SIN[i] = (float) Math.sin((double) i / 10430.378350470453)`.
fn build_sin_table() -> [f32; 65536] {
    let mut tab = [0.0f32; 65536];
    let mut i = 0usize;
    while i < 65536 {
        tab[i] = ((i as f64) / SIN_SCALE).sin() as f32;
        i += 1;
    }
    tab
}

/// Shared accessor for the lazily-built sine table.
#[inline]
fn sin_table() -> &'static [f32; 65536] {
    static TABLE: std::sync::OnceLock<[f32; 65536]> = std::sync::OnceLock::new();
    TABLE.get_or_init(build_sin_table)
}

/// Exact `Mth.sin(double)` — table lookup, returns f32.
#[inline]
pub fn fast_sin(d: f64) -> f32 {
    sin_table()[((d * SIN_SCALE) as i64 & 65535) as usize]
}

/// Exact `Mth.cos(double)` — `SIN[(int)(d * SIN_SCALE + 16384) & 65535]`.
#[inline]
pub fn fast_cos(d: f64) -> f32 {
    sin_table()[((d * SIN_SCALE + 16384.0) as i64 & 65535) as usize]
}

/// `Mth.smoothstep(double)`.
#[inline]
pub fn smoothstep(d: f64) -> f64 {
    d * d * d * (d * (d * 6.0 - 15.0) + 10.0)
}

/// `Mth.lerp(double, double, double)`.
#[inline]
pub fn lerp(delta: f64, a: f64, b: f64) -> f64 {
    a + delta * (b - a)
}

/// `Mth.lerp2`.
#[inline]
pub fn lerp2(d0: f64, d1: f64, d2: f64, d3: f64, d4: f64, d5: f64) -> f64 {
    lerp(d1, lerp(d0, d2, d3), lerp(d0, d4, d5))
}

/// `Mth.lerp3`.
#[inline]
pub fn lerp3(
    d0: f64, d1: f64, d2: f64,
    d3: f64, d4: f64, d5: f64, d6: f64,
    d7: f64, d8: f64, d9: f64, d10: f64,
) -> f64 {
    lerp(d2, lerp2(d0, d1, d3, d4, d5, d6), lerp2(d0, d1, d7, d8, d9, d10))
}

/// `Mth.clampedLerp(double, double, double)` — note Java arg order is
/// (lerp amount, a, b) where the amount is clamped to [0,1].
#[inline]
pub fn clamped_lerp(t: f64, a: f64, b: f64) -> f64 {
    if t < 0.0 { a } else if t > 1.0 { b } else { lerp(t, a, b) }
}

/// `Mth.inverseLerp(value, from, to) = (value - from) / (to - from)`.
#[inline]
pub fn inverse_lerp(d0: f64, d1: f64, d2: f64) -> f64 {
    (d0 - d1) / (d2 - d1)
}

/// `Mth.map(value, fromMin, fromMax, toMin, toMax)`.
#[inline]
pub fn map(d0: f64, d1: f64, d2: f64, d3: f64, d4: f64) -> f64 {
    lerp(inverse_lerp(d0, d1, d2), d3, d4)
}

/// `Mth.clampedMap(value, fromMin, fromMax, toMin, toMax)`.
#[inline]
pub fn clamped_map(d0: f64, d1: f64, d2: f64, d3: f64, d4: f64) -> f64 {
    clamped_lerp(inverse_lerp(d0, d1, d2), d3, d4)
}

/// `Mth.quantize(value, step) = floor(value / step) * step`.
#[inline]
pub fn quantize(d0: f64, i: i32) -> i32 {
    floor(d0 / i as f64) * i
}

// ── Gradient vectors (exact copy of SimplexNoise.GRADIENT) ───────────

const GRADIENT: [[i32; 3]; 16] = [
    [1, 1, 0], [-1, 1, 0], [1, -1, 0], [-1, -1, 0],
    [1, 0, 1], [-1, 0, 1], [1, 0, -1], [-1, 0, -1],
    [0, 1, 1], [0, -1, 1], [0, 1, -1], [0, -1, -1],
    [1, 1, 0], [0, -1, 1], [-1, 1, 0], [0, -1, -1],
];

/// `SimplexNoise.dot(int[], double, double, double)`.
#[inline]
fn grad_dot(grad_idx: usize, x: f64, y: f64, z: f64) -> f64 {
    let g = &GRADIENT[grad_idx & 15];
    g[0] as f64 * x + g[1] as f64 * y + g[2] as f64 * z
}

// ── ImprovedNoise ────────────────────────────────────────────────────

/// 3D Perlin improved noise — matches `ImprovedNoise`.
#[derive(Clone)]
pub struct ImprovedNoise {
    p: [u8; 256],
    pub xo: f64,
    pub yo: f64,
    pub zo: f64,
}

impl ImprovedNoise {
    /// `new ImprovedNoise(RandomSource)` — draws xo/yo/zo then shuffles the
    /// permutation table from the same stream.
    pub fn new(random: &mut dyn RandomSource) -> Self {
        let xo = random.next_double() * 256.0;
        let yo = random.next_double() * 256.0;
        let zo = random.next_double() * 256.0;

        let mut p = [0u8; 256];
        for i in 0..256 {
            p[i] = i as u8;
        }
        for i in 0..256 {
            let j = random.next_int_bounded(256 - i as i32) as usize;
            p.swap(i, i + j);
        }

        Self { p, xo, yo, zo }
    }

    /// `p(int)` — permutation lookup.
    #[inline]
    fn perm(&self, i: i32) -> usize {
        (self.p[(i & 255) as usize] & 255) as usize
    }

    /// `sampleAndLerp`.
    fn sample_and_lerp(
        &self,
        ix: i32, iy: i32, iz: i32,
        dx: f64, dy: f64, dz: f64,
        dy_full: f64,
    ) -> f64 {
        let p0 = self.perm(ix);
        let p1 = self.perm(ix + 1);

        let p00 = self.perm(p0 as i32 + iy);
        let p01 = self.perm(p0 as i32 + iy + 1);
        let p10 = self.perm(p1 as i32 + iy);
        let p11 = self.perm(p1 as i32 + iy + 1);

        let v000 = grad_dot(self.perm(p00 as i32 + iz), dx, dy, dz);
        let v100 = grad_dot(self.perm(p10 as i32 + iz), dx - 1.0, dy, dz);
        let v010 = grad_dot(self.perm(p01 as i32 + iz), dx, dy - 1.0, dz);
        let v110 = grad_dot(self.perm(p11 as i32 + iz), dx - 1.0, dy - 1.0, dz);
        let v001 = grad_dot(self.perm(p00 as i32 + iz + 1), dx, dy, dz - 1.0);
        let v101 = grad_dot(self.perm(p10 as i32 + iz + 1), dx - 1.0, dy, dz - 1.0);
        let v011 = grad_dot(self.perm(p01 as i32 + iz + 1), dx, dy - 1.0, dz - 1.0);
        let v111 = grad_dot(self.perm(p11 as i32 + iz + 1), dx - 1.0, dy - 1.0, dz - 1.0);

        let sx = smoothstep(dx);
        let sy = smoothstep(dy_full);
        let sz = smoothstep(dz);

        lerp3(sx, sy, sz, v000, v100, v010, v110, v001, v101, v011, v111)
    }

    /// `noise(double, double, double)`.
    pub fn noise(&self, x: f64, y: f64, z: f64) -> f64 {
        self.noise_with_params(x, y, z, 0.0, 0.0)
    }

    /// `noise(double, double, double, double, double)` with y-clamping.
    pub fn noise_with_params(
        &self,
        x: f64, y: f64, z: f64,
        y_clamp_interval: f64,
        y_clamp_cutoff: f64,
    ) -> f64 {
        let wx = x + self.xo;
        let wy = y + self.yo;
        let wz = z + self.zo;

        let ix = floor(wx);
        let iy = floor(wy);
        let iz = floor(wz);

        let dx = wx - ix as f64;
        let dy = wy - iy as f64;
        let dz = wz - iz as f64;

        let dy_alt = if y_clamp_interval != 0.0 {
            let cutoff = if y_clamp_cutoff >= 0.0 && y_clamp_cutoff < dy {
                y_clamp_cutoff
            } else {
                dy
            };
            floor(cutoff / y_clamp_interval + 1.0000000116860974e-7) as f64 * y_clamp_interval
        } else {
            0.0
        };

        self.sample_and_lerp(ix, iy, iz, dx, dy - dy_alt, dz, dy)
    }
}

// ── PerlinNoise ──────────────────────────────────────────────────────

/// Fractal Perlin noise — matches `PerlinNoise`.
#[derive(Clone)]
pub struct PerlinNoise {
    noise_levels: Vec<Option<ImprovedNoise>>,
    first_octave: i32,
    amplitudes: Vec<f64>,
    lowest_freq_input_factor: f64,
    lowest_freq_value_factor: f64,
    max_value: f64,
}

/// `PerlinNoise.wrap(double)` — ROUND_OFF = 33554432 (2^25).
const ROUND_OFF: f64 = 33_554_432.0;

#[inline]
pub fn perlin_wrap(d: f64) -> f64 {
    d - (lfloor(d / ROUND_OFF + 0.5) as f64) * ROUND_OFF
}

impl PerlinNoise {
    /// Modern path — `PerlinNoise.create(RandomSource, int, DoubleList)`.
    /// Octaves are derived positionally via `forkPositional().fromHashOf("octave_N")`.
    pub fn create(random: &mut dyn RandomSource, first_octave: i32, amplitudes: &[f64]) -> Self {
        Self::build(random, first_octave, amplitudes, true)
    }

    /// Legacy path — `createLegacyForBlendedNoise(RandomSource, IntStream)`.
    /// `octaves` is the sorted set of octave indices (e.g. -15..=0).
    pub fn create_legacy_for_blended_noise(random: &mut dyn RandomSource, octaves: &[i32]) -> Self {
        let min = *octaves.iter().min().expect("need some octaves");
        let max = *octaves.iter().max().expect("need some octaves");
        // Java makeAmplitudes: firstOctave = -(-firstInt()) = firstInt() = min.
        let first_octave = min;
        let len = (max - min + 1) as usize;
        let mut amplitudes = vec![0.0f64; len];
        for &o in octaves {
            amplitudes[(o - min) as usize] = 1.0;
        }
        Self::build(random, first_octave, &amplitudes, false)
    }

    /// Shared constructor — mirrors the protected `PerlinNoise(...)` with the
    /// `flag` (modern vs legacy) branch.
    fn build(
        random: &mut dyn RandomSource,
        first_octave: i32,
        amplitudes: &[f64],
        modern: bool,
    ) -> Self {
        let len = amplitudes.len();
        let neg_first = (-first_octave) as usize;
        let mut noise_levels: Vec<Option<ImprovedNoise>> = vec![None; len];

        if modern {
            let factory: Box<dyn PositionalRandomFactory> = random.fork_positional();
            for k in 0..len {
                if amplitudes[k] != 0.0 {
                    let l = first_octave + k as i32;
                    let mut src = factory.from_hash_of(&format!("octave_{}", l));
                    noise_levels[k] = Some(ImprovedNoise::new(src.as_mut()));
                }
            }
        } else {
            // Legacy: draw ImprovedNoise instances sequentially from the same
            // source. The noise at index `neg_first` (octave 0) is created
            // first, then indices descend toward 0.
            let first_noise = ImprovedNoise::new(random);
            if neg_first < len && amplitudes[neg_first] != 0.0 {
                noise_levels[neg_first] = Some(first_noise);
            }
            for k in (0..neg_first).rev() {
                if k < len {
                    if amplitudes[k] != 0.0 {
                        noise_levels[k] = Some(ImprovedNoise::new(random));
                    } else {
                        random.consume_count(262);
                    }
                } else {
                    random.consume_count(262);
                }
            }
        }

        // Java: j = -firstOctave; lowestFreqInputFactor = pow(2, -j) = 2^firstOctave.
        let lowest_freq_input_factor = 2.0f64.powi(first_octave);
        let lowest_freq_value_factor =
            2.0f64.powi(len as i32 - 1) / (2.0f64.powi(len as i32) - 1.0);
        let max_value = Self::edge_value_static(&noise_levels, amplitudes, lowest_freq_value_factor, 2.0);

        Self {
            noise_levels,
            first_octave,
            amplitudes: amplitudes.to_vec(),
            lowest_freq_input_factor,
            lowest_freq_value_factor,
            max_value,
        }
    }

    fn edge_value_static(
        noise_levels: &[Option<ImprovedNoise>],
        amplitudes: &[f64],
        lowest_freq_value_factor: f64,
        d0: f64,
    ) -> f64 {
        let mut sum = 0.0;
        let mut factor = lowest_freq_value_factor;
        for i in 0..noise_levels.len() {
            if noise_levels[i].is_some() {
                sum += amplitudes[i] * d0 * factor;
            }
            factor /= 2.0;
        }
        sum
    }

    /// `maxValue()`.
    pub fn max_value(&self) -> f64 {
        self.max_value
    }

    /// `maxBrokenValue(double)` = edgeValue(d0 + 2.0).
    pub fn max_broken_value(&self, d0: f64) -> f64 {
        Self::edge_value_static(
            &self.noise_levels,
            &self.amplitudes,
            self.lowest_freq_value_factor,
            d0 + 2.0,
        )
    }

    /// `getOctaveNoise(int)` = noiseLevels[len - 1 - i].
    pub fn get_octave_noise(&self, i: usize) -> Option<&ImprovedNoise> {
        self.noise_levels[self.noise_levels.len() - 1 - i].as_ref()
    }

    /// `getValue(double, double, double)`.
    pub fn get_value(&self, x: f64, y: f64, z: f64) -> f64 {
        self.get_value_with_params(x, y, z, 0.0, 0.0, false)
    }

    /// `getValue(double, double, double, double, double, boolean)`.
    pub fn get_value_with_params(
        &self,
        x: f64, y: f64, z: f64,
        y_clamp_interval: f64,
        y_clamp_cutoff: f64,
        invert_y: bool,
    ) -> f64 {
        let mut sum = 0.0;
        let mut freq = self.lowest_freq_input_factor;
        let mut amp_factor = self.lowest_freq_value_factor;

        for i in 0..self.noise_levels.len() {
            if let Some(ref noise) = self.noise_levels[i] {
                let wy = if invert_y { -noise.yo } else { perlin_wrap(y * freq) };
                let d8 = noise.noise_with_params(
                    perlin_wrap(x * freq),
                    wy,
                    perlin_wrap(z * freq),
                    y_clamp_interval * freq,
                    y_clamp_cutoff * freq,
                );
                sum += self.amplitudes[i] * d8 * amp_factor;
            }
            freq *= 2.0;
            amp_factor /= 2.0;
        }

        sum
    }

    #[allow(dead_code)]
    pub fn first_octave(&self) -> i32 {
        self.first_octave
    }
}

// ── NormalNoise ──────────────────────────────────────────────────────

/// `NormalNoise.NoiseParameters`.
#[derive(Clone, Debug)]
pub struct NoiseParameters {
    pub first_octave: i32,
    pub amplitudes: Vec<f64>,
}

/// INPUT_FACTOR — matches `NormalNoise.INPUT_FACTOR`.
const INPUT_FACTOR: f64 = 1.0181268882175227;

/// Normal noise combining two PerlinNoise layers — matches `NormalNoise`.
#[derive(Clone)]
pub struct NormalNoise {
    value_factor: f64,
    first: PerlinNoise,
    second: PerlinNoise,
    max_value: f64,
    pub parameters: NoiseParameters,
}

/// `NormalNoise.expectedDeviation(int)`.
pub fn expected_deviation(octave_span: i32) -> f64 {
    0.1 * (1.0 + 1.0 / (octave_span + 1) as f64)
}

impl NormalNoise {
    /// `NormalNoise.create(RandomSource, NoiseParameters)` — modern path.
    /// Both PerlinNoise layers draw a `forkPositional` from the same source.
    pub fn create(random: &mut dyn RandomSource, params: NoiseParameters) -> Self {
        let first = PerlinNoise::create(random, params.first_octave, &params.amplitudes);
        let second = PerlinNoise::create(random, params.first_octave, &params.amplitudes);

        let mut min_idx = i32::MAX;
        let mut max_idx = i32::MIN;
        for (i, &amp) in params.amplitudes.iter().enumerate() {
            if amp != 0.0 {
                min_idx = min_idx.min(i as i32);
                max_idx = max_idx.max(i as i32);
            }
        }
        let value_factor = 0.16666666666666666 / expected_deviation(max_idx - min_idx);
        let max_value = (first.max_value() + second.max_value()) * value_factor;

        Self { value_factor, first, second, max_value, parameters: params }
    }

    /// `getValue(double, double, double)`.
    pub fn get_value(&self, x: f64, y: f64, z: f64) -> f64 {
        (self.first.get_value(x, y, z)
            + self.second.get_value(x * INPUT_FACTOR, y * INPUT_FACTOR, z * INPUT_FACTOR))
            * self.value_factor
    }

    /// `maxValue()`.
    pub fn max_value(&self) -> f64 {
        self.max_value
    }
}

// ── BlendedNoise ─────────────────────────────────────────────────────

/// Blended min/max/main noise — matches `BlendedNoise`.
///
/// Built from three legacy-path PerlinNoise instances (min/max: octaves
/// -15..=0, main: octaves -7..=0) drawn sequentially from one source.
#[derive(Clone)]
pub struct BlendedNoise {
    min_limit_noise: PerlinNoise,
    max_limit_noise: PerlinNoise,
    main_noise: PerlinNoise,
    xz_multiplier: f64,
    y_multiplier: f64,
    xz_factor: f64,
    y_factor: f64,
    smear_scale_multiplier: f64,
    max_value: f64,
}

impl BlendedNoise {
    /// `new BlendedNoise(RandomSource, xzScale, yScale, xzFactor, yFactor, smearScaleMultiplier)`.
    pub fn new(
        random: &mut dyn RandomSource,
        xz_scale: f64,
        y_scale: f64,
        xz_factor: f64,
        y_factor: f64,
        smear_scale_multiplier: f64,
    ) -> Self {
        let min_limit_noise =
            PerlinNoise::create_legacy_for_blended_noise(random, &(-15..=0).collect::<Vec<_>>());
        let max_limit_noise =
            PerlinNoise::create_legacy_for_blended_noise(random, &(-15..=0).collect::<Vec<_>>());
        let main_noise =
            PerlinNoise::create_legacy_for_blended_noise(random, &(-7..=0).collect::<Vec<_>>());

        let xz_multiplier = 684.412 * xz_scale;
        let y_multiplier = 684.412 * y_scale;
        let max_value = min_limit_noise.max_broken_value(y_multiplier);

        Self {
            min_limit_noise,
            max_limit_noise,
            main_noise,
            xz_multiplier,
            y_multiplier,
            xz_factor,
            y_factor,
            smear_scale_multiplier,
            max_value,
        }
    }

    /// `compute(FunctionContext)` — the exact three-loop blend.
    pub fn compute(&self, block_x: i32, block_y: i32, block_z: i32) -> f64 {
        let d0 = block_x as f64 * self.xz_multiplier;
        let d1 = block_y as f64 * self.y_multiplier;
        let d2 = block_z as f64 * self.xz_multiplier;
        let d3 = d0 / self.xz_factor;
        let d4 = d1 / self.y_factor;
        let d5 = d2 / self.xz_factor;
        let d6 = self.y_multiplier * self.smear_scale_multiplier;
        let d7 = d6 / self.y_factor;

        let mut d8 = 0.0;
        let mut d9 = 0.0;
        let mut d10 = 0.0;
        let mut d11 = 1.0;

        for i in 0..8 {
            if let Some(noise) = self.main_noise.get_octave_noise(i) {
                d10 += noise.noise_with_params(
                    perlin_wrap(d3 * d11),
                    perlin_wrap(d4 * d11),
                    perlin_wrap(d5 * d11),
                    d7 * d11,
                    d4 * d11,
                ) / d11;
            }
            d11 /= 2.0;
        }

        let d12 = (d10 / 10.0 + 1.0) / 2.0;
        let flag1 = d12 >= 1.0;
        let flag2 = d12 <= 0.0;

        d11 = 1.0;
        for j in 0..16 {
            let d13 = perlin_wrap(d0 * d11);
            let d14 = perlin_wrap(d1 * d11);
            let d15 = perlin_wrap(d2 * d11);
            let d16 = d6 * d11;

            if !flag1 {
                if let Some(noise) = self.min_limit_noise.get_octave_noise(j) {
                    d8 += noise.noise_with_params(d13, d14, d15, d16, d1 * d11) / d11;
                }
            }
            if !flag2 {
                if let Some(noise) = self.max_limit_noise.get_octave_noise(j) {
                    d9 += noise.noise_with_params(d13, d14, d15, d16, d1 * d11) / d11;
                }
            }
            d11 /= 2.0;
        }

        clamped_lerp(d12, d8 / 512.0, d9 / 512.0) / 128.0
    }

    /// `minValue()` = -maxValue().
    pub fn min_value(&self) -> f64 {
        -self.max_value
    }

    /// `maxValue()`.
    pub fn max_value(&self) -> f64 {
        self.max_value
    }
}

// ── Tests ─────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random::XoroshiroRandomSource;

    #[test]
    fn test_floor() {
        assert_eq!(floor(3.7), 3);
        assert_eq!(floor(-3.7), -4);
        assert_eq!(floor(0.0), 0);
        assert_eq!(floor(-0.1), -1);
    }

    #[test]
    fn test_perlin_wrap() {
        assert!((perlin_wrap(100.0) - 100.0).abs() < 0.01);
        assert!((perlin_wrap(0.0)).abs() < 0.01);
        assert!((perlin_wrap(-100.0) + 100.0).abs() < 0.01);
    }

    #[test]
    fn test_improved_noise_deterministic() {
        let mut a = XoroshiroRandomSource::new(12345);
        let mut b = XoroshiroRandomSource::new(12345);
        let na = ImprovedNoise::new(&mut a);
        let nb = ImprovedNoise::new(&mut b);
        assert_eq!(na.xo, nb.xo);
        assert_eq!(na.noise(1.5, 2.5, 3.5), nb.noise(1.5, 2.5, 3.5));
    }

    #[test]
    fn test_normal_noise_deterministic() {
        let params = NoiseParameters { first_octave: -3, amplitudes: vec![1.0, 1.0, 1.0, 0.0] };
        let mut a = XoroshiroRandomSource::new(42);
        let mut b = XoroshiroRandomSource::new(42);
        let na = NormalNoise::create(&mut a, params.clone());
        let nb = NormalNoise::create(&mut b, params);
        let va = na.get_value(100.0, 64.0, 100.0);
        let vb = nb.get_value(100.0, 64.0, 100.0);
        assert_eq!(va, vb);
        assert!(va.is_finite());
    }

    #[test]
    fn test_blended_noise_deterministic() {
        let mut a = XoroshiroRandomSource::new(7);
        let mut b = XoroshiroRandomSource::new(7);
        let na = BlendedNoise::new(&mut a, 0.25, 0.125, 80.0, 160.0, 8.0);
        let nb = BlendedNoise::new(&mut b, 0.25, 0.125, 80.0, 160.0, 8.0);
        let va = na.compute(10, 70, 10);
        let vb = nb.compute(10, 70, 10);
        assert_eq!(va, vb);
        assert!(va.is_finite());
    }

    // ── Golden values from the real Java implementation ───────────────
    // Generated by tests/parity/McRef.java (javac McRef.java && java McRef).
    // These assert bit-exact parity with Minecraft's noise synthesis.

    #[test]
    fn golden_improved_noise() {
        let mut rng = XoroshiroRandomSource::new(12345);
        let n = ImprovedNoise::new(&mut rng);
        assert_eq!(n.xo, 143.3333840378114f64);
        assert_eq!(n.noise(1.5, 2.5, 3.5), 0.029951554848292344f64);
        assert_eq!(n.noise_with_params(10.25, 20.5, 30.75, 4.0, 2.0), 0.4648864643945857f64);
    }

    #[test]
    fn golden_normal_noise() {
        let mut rng = XoroshiroRandomSource::new(42);
        let params = NoiseParameters { first_octave: -3, amplitudes: vec![1.0, 1.0, 1.0, 0.0] };
        let n = NormalNoise::create(&mut rng, params);
        assert_eq!(n.get_value(100.0, 64.0, 100.0), -0.130193643534237f64);
        assert_eq!(n.max_value(), 4.666666666666667f64);
    }

    #[test]
    fn golden_blended_noise() {
        let mut rng = XoroshiroRandomSource::new(7);
        let n = BlendedNoise::new(&mut rng, 0.25, 0.125, 80.0, 160.0, 8.0);
        assert_eq!(n.compute(10, 70, 10), -0.12264048244453239f64);
        assert_eq!(n.compute(0, 0, 0), -0.0563673262739552f64);
        assert_eq!(n.max_value(), 87.55150000000002f64);
    }
}
