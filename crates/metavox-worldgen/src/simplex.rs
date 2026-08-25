//! Legacy (java.util.Random LCG) PRNG + simplex noise, used only for the
//! biome temperature adjustment (`Biome.TEMPERATURE_NOISE` and friends).
//!
//! The surface system's `temperature` condition (`coldEnoughToSnow`) depends
//! on a height-adjusted biome temperature that uses `PerlinSimplexNoise`
//! seeded from fixed legacy seeds (1234 / 3456 / 2345). These are entirely
//! separate from the Xoroshiro stream used for terrain.
//!
//! Ports:
//! - `net.minecraft.world.level.levelgen.LegacyRandomSource` (+ `BitRandomSource`)
//! - `net.minecraft.world.level.levelgen.WorldgenRandom` (delegates to the
//!   wrapped LegacyRandomSource, so it is equivalent for generation purposes)
//! - `net.minecraft.world.level.levelgen.synth.SimplexNoise`
//! - `net.minecraft.world.level.levelgen.synth.PerlinSimplexNoise`

const MODULUS_MASK: i64 = 281_474_976_710_655; // (1<<48)-1
const MULTIPLIER: i64 = 25_214_903_917;
const INCREMENT: i64 = 11;

const FLOAT_MULTIPLIER: f32 = 5.9604645e-8;
const DOUBLE_MULTIPLIER: f64 = 1.1102230246251565e-16;

/// Exact port of `LegacyRandomSource` (java.util.Random LCG).
#[derive(Clone, Debug)]
pub struct LegacyRandomSource {
    seed: i64,
}

impl LegacyRandomSource {
    pub fn new(seed: i64) -> Self {
        let mut s = Self { seed: 0 };
        s.set_seed(seed);
        s
    }

    /// `setSeed(long)` — `(i ^ MULTIPLIER) & MODULUS_MASK`.
    pub fn set_seed(&mut self, i: i64) {
        self.seed = (i ^ MULTIPLIER) & MODULUS_MASK;
    }

    /// `next(int bits)` — one LCG step, returning the top `bits` bits.
    pub fn next(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT)) & MODULUS_MASK;
        (self.seed >> (48 - bits)) as i32
    }

    /// `nextInt()` = `next(32)`.
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    /// `nextInt(int bound)` — `BitRandomSource` default (java.util.Random).
    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "Bound must be positive");
        if (bound & (bound - 1)) == 0 {
            // power of two
            ((bound as i64 * self.next(31) as i64) >> 31) as i32
        } else {
            let mut j = self.next(31);
            let mut k = j % bound;
            while j - k + (bound - 1) < 0 {
                j = self.next(31);
                k = j % bound;
            }
            k
        }
    }

    /// `nextLong()` = `(next(32) << 32) + next(32)`.
    pub fn next_long(&mut self) -> i64 {
        let i = self.next(32) as i64;
        let j = self.next(32) as i64;
        (i << 32) + j
    }

    /// `nextDouble()` = `((next(26) << 27) + next(27)) * DOUBLE_MULTIPLIER`.
    pub fn next_double(&mut self) -> f64 {
        let i = self.next(26) as i64;
        let j = self.next(27) as i64;
        (((i << 27) + j) as f64) * DOUBLE_MULTIPLIER
    }

    /// `nextFloat()` = `next(24) * FLOAT_MULTIPLIER`.
    #[allow(dead_code)]
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * FLOAT_MULTIPLIER
    }

    /// `consumeCount(int)` — `RandomSource` default: `nextInt()` per count.
    pub fn consume_count(&mut self, count: i32) {
        for _ in 0..count {
            self.next_int();
        }
    }
}

/// `Mth.floor(double)` — floor to int.
#[inline]
fn floor(d: f64) -> i32 {
    let i = d as i32;
    if d < i as f64 { i - 1 } else { i }
}

const GRADIENT: [[i32; 3]; 16] = [
    [1, 1, 0],
    [-1, 1, 0],
    [1, -1, 0],
    [-1, -1, 0],
    [1, 0, 1],
    [-1, 0, 1],
    [1, 0, -1],
    [-1, 0, -1],
    [0, 1, 1],
    [0, -1, 1],
    [0, 1, -1],
    [0, -1, -1],
    [1, 1, 0],
    [0, -1, 1],
    [-1, 1, 0],
    [0, -1, -1],
];

const SQRT_3: f64 = 1.7320508075688772; // Math.sqrt(3.0)
const F2: f64 = 0.5 * (SQRT_3 - 1.0);
const G2: f64 = (3.0 - SQRT_3) / 6.0;

/// Exact port of `synth.SimplexNoise` (2D path only — the 3D path is unused
/// by the temperature noises, but included for completeness).
pub struct SimplexNoise {
    p: [i32; 512],
    pub xo: f64,
    pub yo: f64,
    pub zo: f64,
}

impl SimplexNoise {
    pub fn new(random: &mut LegacyRandomSource) -> Self {
        let xo = random.next_double() * 256.0;
        let yo = random.next_double() * 256.0;
        let zo = random.next_double() * 256.0;

        let mut p = [0i32; 512];
        for i in 0..256 {
            p[i] = i as i32;
        }
        for i in 0..256 {
            let j = random.next_int_bounded(256 - i as i32) as usize;
            let k = p[i];
            p[i] = p[j + i];
            p[j + i] = k;
        }
        Self { p, xo, yo, zo }
    }

    #[inline]
    fn p(&self, i: i32) -> i32 {
        self.p[(i & 255) as usize]
    }

    #[inline]
    fn dot(g: &[i32; 3], x: f64, y: f64, z: f64) -> f64 {
        g[0] as f64 * x + g[1] as f64 * y + g[2] as f64 * z
    }

    #[inline]
    fn corner(gi: i32, x: f64, y: f64, z: f64, t0: f64) -> f64 {
        let mut t = t0 - x * x - y * y - z * z;
        if t < 0.0 {
            0.0
        } else {
            t *= t;
            t * t * Self::dot(&GRADIENT[gi as usize], x, y, z)
        }
    }

    /// 2D simplex noise — `getValue(double, double)`.
    pub fn get_value_2d(&self, x: f64, y: f64) -> f64 {
        let s = (x + y) * F2;
        let i = floor(x + s);
        let j = floor(y + s);
        let t = (i + j) as f64 * G2;
        let x0 = i as f64 - t;
        let y0 = j as f64 - t;
        let dx = x - x0;
        let dy = y - y0;

        let (i1, j1) = if dx > dy { (1i32, 0i32) } else { (0i32, 1i32) };

        let x1 = dx - i1 as f64 + G2;
        let y1 = dy - j1 as f64 + G2;
        let x2 = dx - 1.0 + 2.0 * G2;
        let y2 = dy - 1.0 + 2.0 * G2;

        let ii = i & 255;
        let jj = j & 255;
        let g0 = self.p(ii + self.p(jj)) % 12;
        let g1 = self.p(ii + i1 + self.p(jj + j1)) % 12;
        let g2 = self.p(ii + 1 + self.p(jj + 1)) % 12;

        let n0 = Self::corner(g0, dx, dy, 0.0, 0.5);
        let n1 = Self::corner(g1, x1, y1, 0.0, 0.5);
        let n2 = Self::corner(g2, x2, y2, 0.0, 0.5);

        70.0 * (n0 + n1 + n2)
    }

    /// 3D simplex noise — `getValue(double, double, double)`.
    pub fn get_value_3d(&self, x: f64, y: f64, z: f64) -> f64 {
        let s = (x + y + z) * 0.3333333333333333;
        let i = floor(x + s);
        let j = floor(y + s);
        let k = floor(z + s);
        let t = (i + j + k) as f64 * 0.16666666666666666;
        let x0 = i as f64 - t;
        let y0 = j as f64 - t;
        let z0 = k as f64 - t;
        let dx = x - x0;
        let dy = y - y0;
        let dz = z - z0;

        let (b0, b1, b2, b3, b4, b5): (i32, i32, i32, i32, i32, i32) = if dx >= dy {
            if dy >= dz {
                (1, 0, 0, 1, 1, 0)
            } else if dx >= dz {
                (1, 0, 0, 1, 0, 1)
            } else {
                (0, 0, 1, 1, 0, 1)
            }
        } else if dy < dz {
            (0, 0, 1, 0, 1, 1)
        } else if dx < dz {
            (0, 1, 0, 0, 1, 1)
        } else {
            (0, 1, 0, 1, 1, 0)
        };

        let x1 = dx - b0 as f64 + 0.16666666666666666;
        let y1 = dy - b1 as f64 + 0.16666666666666666;
        let z1 = dz - b2 as f64 + 0.16666666666666666;
        let x2 = dx - b3 as f64 + 0.3333333333333333;
        let y2 = dy - b4 as f64 + 0.3333333333333333;
        let z2 = dz - b5 as f64 + 0.3333333333333333;
        let x3 = dx - 1.0 + 0.5;
        let y3 = dy - 1.0 + 0.5;
        let z3 = dz - 1.0 + 0.5;

        let ii = i & 255;
        let jj = j & 255;
        let kk = k & 255;
        let g0 = self.p(ii + self.p(jj + self.p(kk))) % 12;
        let g1 = self.p(ii + b0 + self.p(jj + b1 + self.p(kk + b2))) % 12;
        let g2 = self.p(ii + b3 + self.p(jj + b4 + self.p(kk + b5))) % 12;
        let g3 = self.p(ii + 1 + self.p(jj + 1 + self.p(kk + 1))) % 12;

        let n0 = Self::corner(g0, dx, dy, dz, 0.6);
        let n1 = Self::corner(g1, x1, y1, z1, 0.6);
        let n2 = Self::corner(g2, x2, y2, z2, 0.6);
        let n3 = Self::corner(g3, x3, y3, z3, 0.6);

        32.0 * (n0 + n1 + n2 + n3)
    }
}

/// Exact port of `synth.PerlinSimplexNoise`.
pub struct PerlinSimplexNoise {
    /// `noiseLevels` — `None` entries correspond to skipped octaves.
    levels: Vec<Option<SimplexNoise>>,
    highest_freq_input_factor: f64,
    highest_freq_value_factor: f64,
}

impl PerlinSimplexNoise {
    /// `octaves` is the sorted set of octave indices (e.g. `[0]`, `[-2,-1,0]`).
    pub fn new(random: &mut LegacyRandomSource, octaves: &[i32]) -> Self {
        let mut sorted: Vec<i32> = octaves.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert!(!sorted.is_empty(), "Need some octaves!");

        let first = sorted[0];
        let last = *sorted.last().unwrap();
        let i = -first; // -firstInt()
        let j = last; // lastInt()
        let k = i + j + 1;
        assert!(k >= 1, "Total number of octaves needs to be >= 1");

        let base = SimplexNoise::new(random);
        let mut levels: Vec<Option<SimplexNoise>> = (0..k).map(|_| None).collect();

        // Octave 0 lives at index j and is the `base` noise.
        if j >= 0 && j < k && sorted.contains(&0) {
            levels[j as usize] = Some(base);
        }

        // Negative octaves occupy indices j+1 .. k-1 and are seeded from the
        // original `random` stream (skipping unused octaves with consumeCount).
        for i1 in (j + 1)..k {
            if i1 >= 0 && sorted.contains(&(last - i1)) {
                levels[i1 as usize] = Some(SimplexNoise::new(random));
            } else {
                random.consume_count(262);
            }
        }

        // Positive octaves occupy indices j-1 .. 0 and are seeded from a
        // WorldgenRandom derived from the base noise's value at its own offset.
        if j > 0 {
            let seed = {
                let base_ref = levels[j as usize].as_ref().unwrap();
                (base_ref.get_value_3d(base_ref.xo, base_ref.yo, base_ref.zo) * 9.223372036854776e18) as i64
            };
            let mut worldgen = LegacyRandomSource::new(seed);
            let mut k1 = last - 1;
            while k1 >= 0 {
                if k1 < k && sorted.contains(&(last - k1)) {
                    levels[k1 as usize] = Some(SimplexNoise::new(&mut worldgen));
                } else {
                    worldgen.consume_count(262);
                }
                k1 -= 1;
            }
        }

        Self {
            levels,
            highest_freq_input_factor: 2.0f64.powi(j),
            highest_freq_value_factor: 1.0 / (2.0f64.powi(k) - 1.0),
        }
    }

    /// `getValue(double, double, boolean useOffset)`.
    pub fn get_value(&self, x: f64, y: f64, use_offset: bool) -> f64 {
        let mut acc = 0.0;
        let mut input_factor = self.highest_freq_input_factor;
        let mut value_factor = self.highest_freq_value_factor;
        for level in &self.levels {
            if let Some(noise) = level {
                let ox = if use_offset { noise.xo } else { 0.0 };
                let oy = if use_offset { noise.yo } else { 0.0 };
                acc += noise.get_value_2d(x * input_factor + ox, y * input_factor + oy) * value_factor;
            }
            input_factor /= 2.0;
            value_factor *= 2.0;
        }
        acc
    }
}

// ── Fixed biome-temperature noises (Biome.java static fields) ─────────

use std::sync::OnceLock;

fn temperature_noise() -> &'static PerlinSimplexNoise {
    static N: OnceLock<PerlinSimplexNoise> = OnceLock::new();
    N.get_or_init(|| {
        let mut r = LegacyRandomSource::new(1234);
        PerlinSimplexNoise::new(&mut r, &[0])
    })
}

fn frozen_temperature_noise() -> &'static PerlinSimplexNoise {
    static N: OnceLock<PerlinSimplexNoise> = OnceLock::new();
    N.get_or_init(|| {
        let mut r = LegacyRandomSource::new(3456);
        PerlinSimplexNoise::new(&mut r, &[-2, -1, 0])
    })
}

pub fn biome_info_noise() -> &'static PerlinSimplexNoise {
    static N: OnceLock<PerlinSimplexNoise> = OnceLock::new();
    N.get_or_init(|| {
        let mut r = LegacyRandomSource::new(2345);
        PerlinSimplexNoise::new(&mut r, &[0])
    })
}

/// `Biome.TemperatureModifier` — only NONE and FROZEN occur in the overworld.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemperatureModifier {
    None,
    Frozen,
}

impl TemperatureModifier {
    pub fn from_str(s: &str) -> Self {
        match s {
            "frozen" => TemperatureModifier::Frozen,
            _ => TemperatureModifier::None,
        }
    }

    /// `modifyTemperature(BlockPos, float base)`.
    pub fn modify_temperature(&self, x: i32, z: i32, base: f32) -> f32 {
        match self {
            TemperatureModifier::None => base,
            TemperatureModifier::Frozen => {
                let d0 = frozen_temperature_noise().get_value(x as f64 * 0.05, z as f64 * 0.05, false) * 7.0;
                let d1 = biome_info_noise().get_value(x as f64 * 0.2, z as f64 * 0.2, false);
                let d2 = d0 + d1;
                if d2 < 0.3 {
                    let d3 = biome_info_noise().get_value(x as f64 * 0.09, z as f64 * 0.09, false);
                    if d3 < 0.8 {
                        return 0.2;
                    }
                }
                base
            }
        }
    }
}

/// Static biome climate data (base temperature + modifier), loaded from
/// `data/minecraft/worldgen/biome/*.json`.
pub struct BiomeClimate {
    pub base_temperature: f32,
    pub modifier: TemperatureModifier,
}

/// `Biome.getHeightAdjustedTemperature` + `coldEnoughToSnow`.
///
/// `sea_level` is the dimension sea level (63 for the overworld).
pub fn cold_enough_to_snow(climate: &BiomeClimate, x: i32, y: i32, z: i32, sea_level: i32) -> bool {
    !warm_enough_to_rain(climate, x, y, z, sea_level)
}

/// `Biome.warmEnoughToRain` — `getTemperature(pos, seaLevel) >= 0.15F`.
pub fn warm_enough_to_rain(climate: &BiomeClimate, x: i32, y: i32, z: i32, sea_level: i32) -> bool {
    get_temperature(climate, x, y, z, sea_level) >= 0.15
}

/// `Biome.getHeightAdjustedTemperature(BlockPos, int seaLevel)`.
fn get_temperature(climate: &BiomeClimate, x: i32, y: i32, z: i32, sea_level: i32) -> f32 {
    let f = climate.modifier.modify_temperature(x, z, climate.base_temperature);
    let j = sea_level + 17;
    if y > j {
        let f1 = (temperature_noise().get_value(x as f32 as f64 / 8.0, z as f32 as f64 / 8.0, false) * 8.0) as f32;
        f - (f1 + y as f32 - j as f32) * 0.05 / 40.0
    } else {
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_random_golden() {
        // java.util.Random(1234) stream, generated via the JDK (authoritative).
        let mut r = LegacyRandomSource::new(1234);
        let expected = [
            -1517918040i32,
            1115789266,
            -208917030,
            1019800440,
            -611652875,
        ];
        for e in expected {
            assert_eq!(r.next_int(), e);
        }

        // java.util.Random(42) nextDouble stream, generated via the JDK.
        let mut r2 = LegacyRandomSource::new(42);
        assert_eq!(r2.next_double(), 0.7275636800328681f64);
        assert_eq!(r2.next_double(), 0.6832234717598454f64);
        assert_eq!(r2.next_double(), 0.30871945533265976f64);
    }

    #[test]
    fn legacy_next_double_range() {
        let mut r = LegacyRandomSource::new(42);
        for _ in 0..1000 {
            let d = r.next_double();
            assert!((0.0..1.0).contains(&d));
        }
    }

    #[test]
    fn legacy_bounded_range() {
        let mut r = LegacyRandomSource::new(7);
        for bound in [1, 2, 3, 4, 7, 100, 256] {
            for _ in 0..500 {
                let v = r.next_int_bounded(bound);
                assert!(v >= 0 && v < bound);
            }
        }
    }

    #[test]
    fn simplex_deterministic() {
        let mut r = LegacyRandomSource::new(1234);
        let n = PerlinSimplexNoise::new(&mut r, &[0]);
        let a = n.get_value(10.0, 20.0, false);
        let mut r2 = LegacyRandomSource::new(1234);
        let n2 = PerlinSimplexNoise::new(&mut r2, &[0]);
        let b = n2.get_value(10.0, 20.0, false);
        assert_eq!(a.to_bits(), b.to_bits());
        assert!(a.abs() <= 1.0);
    }

    #[test]
    fn simplex_golden_vs_java() {
        // Golden values generated by compiling and running the exact Java
        // algorithm (java.util.Random + decompiled SimplexNoise/PerlinSimplexNoise).
        let pts: [(f64, f64, f64); 7] = [
            (0.0, 0.0, 0.0),
            (1.0, 1.0, -0.8928152969943598),
            (10.0, 20.0, 0.0969945518343849),
            (-5.0, 7.0, -0.012279858843361214),
            (100.5, 200.25, 0.2159583868418504),
            (8.0, 8.0, 0.6488656853952397),
            (0.05, 0.2, -0.7655465559684334),
        ];
        let temp = temperature_noise();
        for &(x, y, expected) in &pts {
            let got = temp.get_value(x, y, false);
            assert_eq!(got, expected, "TEMPERATURE_NOISE at ({x},{y})");
        }

        let frozen_pts: [(f64, f64, f64); 7] = [
            (0.0, 0.0, 0.0),
            (1.0, 1.0, 0.33315185644851275),
            (10.0, 20.0, 0.0218469103085058),
            (-5.0, 7.0, -0.08112344527971087),
            (100.5, 200.25, -0.10733886046653371),
            (8.0, 8.0, -0.020565191119198967),
            (0.05, 0.2, 0.15388456328034006),
        ];
        let frozen = frozen_temperature_noise();
        for &(x, y, expected) in &frozen_pts {
            let got = frozen.get_value(x, y, false);
            assert_eq!(got, expected, "FROZEN_TEMPERATURE_NOISE at ({x},{y})");
        }

        let info_pts: [(f64, f64, f64); 7] = [
            (0.0, 0.0, 0.0),
            (1.0, 1.0, 0.4648274367622214),
            (10.0, 20.0, -0.04849727591719245),
            (-5.0, 7.0, 0.4402677190754995),
            (100.5, 200.25, 0.33812242423083344),
            (8.0, 8.0, 5.151455622545677e-7),
            (0.05, 0.2, 0.15010788317322846),
        ];
        let info = biome_info_noise();
        for &(x, y, expected) in &info_pts {
            let got = info.get_value(x, y, false);
            assert_eq!(got, expected, "BIOME_INFO_NOISE at ({x},{y})");
        }
    }
}
