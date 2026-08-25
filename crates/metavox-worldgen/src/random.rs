//! Bit-exact port of Minecraft 1.21.11's random number generation.
//!
//! Based on:
//! - `net.minecraft.world.level.levelgen.Xoroshiro128PlusPlus`
//! - `net.minecraft.world.level.levelgen.RandomSupport`
//! - `net.minecraft.world.level.levelgen.XoroshiroRandomSource`
//! - `net.minecraft.util.Mth.getSeed`
//!
//! Every operation reproduces Java's exact semantics (wrapping 64-bit
//! arithmetic, unsigned shifts, Lemire bounded-int rejection, MD5-128
//! string hashing) so that a given seed yields the identical random
//! stream — and therefore identical noise and terrain — as the game.

use md5::{Digest, Md5};

// ── Constants (exact values from RandomSupport / XoroshiroRandomSource) ──

/// `RandomSupport.GOLDEN_RATIO_64`.
pub const GOLDEN_RATIO_64: i64 = -7046029254386353131;
/// `RandomSupport.SILVER_RATIO_64`.
pub const SILVER_RATIO_64: i64 = 7640891576956012809;

const STAFFORD_C1: i64 = -4658895280553007687;
const STAFFORD_C2: i64 = -7723592293110705685;

/// `XoroshiroRandomSource.FLOAT_UNIT`.
const FLOAT_UNIT: f32 = 5.9604645e-8;
/// `XoroshiroRandomSource.DOUBLE_UNIT`.
const DOUBLE_UNIT: f64 = 1.1102230246251565e-16;

// ── RandomSource / PositionalRandomFactory traits ─────────────────────

/// Mirrors `net.minecraft.util.RandomSource`.
pub trait RandomSource {
    fn next_long(&mut self) -> i64;
    fn next_int(&mut self) -> i32;
    fn next_int_bounded(&mut self, bound: i32) -> i32;
    fn next_double(&mut self) -> f64;
    #[allow(dead_code)]
    fn next_float(&mut self) -> f32;
    #[allow(dead_code)]
    fn next_boolean(&mut self) -> bool;
    fn consume_count(&mut self, count: i32);
    fn fork(&mut self) -> Box<dyn RandomSource>;
    fn fork_positional(&mut self) -> Box<dyn PositionalRandomFactory>;
}

/// Mirrors `net.minecraft.world.level.levelgen.PositionalRandomFactory`.
pub trait PositionalRandomFactory {
    fn at(&self, x: i32, y: i32, z: i32) -> Box<dyn RandomSource>;
    fn from_hash_of(&self, s: &str) -> Box<dyn RandomSource>;
    #[allow(dead_code)]
    fn from_seed(&self, seed: i64) -> Box<dyn RandomSource>;
}

// ── Mth.getSeed ───────────────────────────────────────────────────────

/// Exact port of `Mth.getSeed(int, int, int)`.
///
/// Java: `l = (long)(x*3129871) ^ (long)z*116129781L ^ (long)y;`
///       `l = l*l*42317861L + l*11L;`
/// The first product is a wrapping 32-bit multiply, then sign-extended.
pub fn get_seed(x: i32, y: i32, z: i32) -> i64 {
    let mut l = ((x.wrapping_mul(3129871)) as i64)
        ^ ((z as i64).wrapping_mul(116129781))
        ^ (y as i64);
    l = l
        .wrapping_mul(l)
        .wrapping_mul(42317861)
        .wrapping_add(l.wrapping_mul(11));
    l
}

// ── RandomSupport ─────────────────────────────────────────────────────

/// A 128-bit seed pair — mirrors `RandomSupport.Seed128bit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seed128 {
    pub lo: i64,
    pub hi: i64,
}

impl Seed128 {
    pub fn new(lo: i64, hi: i64) -> Self {
        Self { lo, hi }
    }

    pub fn xor(self, lo: i64, hi: i64) -> Self {
        Self {
            lo: self.lo ^ lo,
            hi: self.hi ^ hi,
        }
    }

    /// `mixed()` — apply `mixStafford13` to both halves.
    pub fn mixed(self) -> Self {
        Self {
            lo: mix_stafford13(self.lo),
            hi: mix_stafford13(self.hi),
        }
    }
}

/// Exact port of `RandomSupport.mixStafford13(long)`.
pub fn mix_stafford13(mut i: i64) -> i64 {
    i = (i ^ ((i as u64) >> 30) as i64).wrapping_mul(STAFFORD_C1);
    i = (i ^ ((i as u64) >> 27) as i64).wrapping_mul(STAFFORD_C2);
    i ^ ((i as u64) >> 31) as i64
}

/// `upgradeSeedTo128bitUnmixed(long)`.
pub fn upgrade_seed_to_128bit_unmixed(i: i64) -> Seed128 {
    let lo = i ^ SILVER_RATIO_64;
    let hi = lo.wrapping_add(GOLDEN_RATIO_64);
    Seed128::new(lo, hi)
}

/// `upgradeSeedTo128bit(long)` — unmixed then `mixed()`.
pub fn upgrade_seed_to_128bit(i: i64) -> Seed128 {
    upgrade_seed_to_128bit_unmixed(i).mixed()
}

/// `seedFromHashOf(String)` — MD5-128 of the UTF-8 bytes, read as two
/// big-endian longs (`Longs.fromBytes`).
pub fn seed_from_hash_of(s: &str) -> Seed128 {
    let digest = Md5::digest(s.as_bytes());
    let lo = i64::from_be_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ]);
    let hi = i64::from_be_bytes([
        digest[8], digest[9], digest[10], digest[11], digest[12], digest[13], digest[14],
        digest[15],
    ]);
    Seed128::new(lo, hi)
}

// ── Xoroshiro128PlusPlus ──────────────────────────────────────────────

/// Exact port of `Xoroshiro128PlusPlus`.
#[derive(Clone, Debug)]
pub struct Xoroshiro128PlusPlus {
    seed_lo: i64,
    seed_hi: i64,
}

impl Xoroshiro128PlusPlus {
    pub fn new(seed_lo: i64, seed_hi: i64) -> Self {
        let (mut lo, mut hi) = (seed_lo, seed_hi);
        if (lo | hi) == 0 {
            lo = GOLDEN_RATIO_64;
            hi = SILVER_RATIO_64;
        }
        Self {
            seed_lo: lo,
            seed_hi: hi,
        }
    }

    pub fn from_seed128(seed: Seed128) -> Self {
        Self::new(seed.lo, seed.hi)
    }

    /// Exact port of `nextLong()`.
    pub fn next_long(&mut self) -> i64 {
        let i = self.seed_lo;
        let mut j = self.seed_hi;
        let k = i.wrapping_add(j).rotate_left(17).wrapping_add(i);
        j ^= i;
        self.seed_lo = i.rotate_left(49) ^ j ^ (j << 21);
        self.seed_hi = j.rotate_left(28);
        k
    }
}

// ── XoroshiroRandomSource ─────────────────────────────────────────────

/// Exact port of `XoroshiroRandomSource`.
#[derive(Clone, Debug)]
pub struct XoroshiroRandomSource {
    rng: Xoroshiro128PlusPlus,
}

impl XoroshiroRandomSource {
    /// `new XoroshiroRandomSource(long)` — upgrades the 64-bit seed.
    pub fn new(seed: i64) -> Self {
        Self {
            rng: Xoroshiro128PlusPlus::from_seed128(upgrade_seed_to_128bit(seed)),
        }
    }

    /// Raw constructor from a 128-bit seed (no upgrade) — used by
    /// `fork()`, `forkPositional()`, and the positional factory.
    pub fn from_seed128(seed: Seed128) -> Self {
        Self {
            rng: Xoroshiro128PlusPlus::from_seed128(seed),
        }
    }

    /// `nextBits(int)` — `nextLong() >>> (64 - bits)`.
    fn next_bits(&mut self, bits: u32) -> u64 {
        (self.rng.next_long() as u64) >> (64 - bits)
    }
}

impl RandomSource for XoroshiroRandomSource {
    fn next_long(&mut self) -> i64 {
        self.rng.next_long()
    }

    /// `(int) nextLong()` — low 32 bits.
    fn next_int(&mut self) -> i32 {
        self.rng.next_long() as i32
    }

    /// Exact port of `nextInt(int)` — Lemire's method with rejection.
    fn next_int_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "Bound must be positive");
        let b = bound as u64;
        let mut j = (self.next_int() as u32) as u64;
        let mut k = j * b;
        let mut l = k & 0xFFFF_FFFF;
        if l < b {
            // Integer.remainderUnsigned(~bound + 1, bound) == (-bound) as unsigned % bound
            let i1 = (bound.wrapping_neg() as u32 as u64) % b;
            while l < i1 {
                j = (self.next_int() as u32) as u64;
                k = j * b;
                l = k & 0xFFFF_FFFF;
            }
        }
        (k >> 32) as i32
    }

    /// `nextDouble()` — `nextBits(53) * DOUBLE_UNIT`.
    fn next_double(&mut self) -> f64 {
        self.next_bits(53) as f64 * DOUBLE_UNIT
    }

    /// `nextFloat()` — `nextBits(24) * FLOAT_UNIT`.
    fn next_float(&mut self) -> f32 {
        self.next_bits(24) as f32 * FLOAT_UNIT
    }

    /// `nextBoolean()` — `(nextLong() & 1) != 0`.
    fn next_boolean(&mut self) -> bool {
        (self.rng.next_long() & 1) != 0
    }

    fn consume_count(&mut self, count: i32) {
        for _ in 0..count {
            self.rng.next_long();
        }
    }

    /// `fork()` — new source from two `nextLong()`s.
    fn fork(&mut self) -> Box<dyn RandomSource> {
        let lo = self.rng.next_long();
        let hi = self.rng.next_long();
        Box::new(XoroshiroRandomSource::from_seed128(Seed128::new(lo, hi)))
    }

    /// `forkPositional()` — positional factory from two `nextLong()`s.
    fn fork_positional(&mut self) -> Box<dyn PositionalRandomFactory> {
        let lo = self.rng.next_long();
        let hi = self.rng.next_long();
        Box::new(XoroshiroPositionalRandomFactory::new(lo, hi))
    }
}

// ── XoroshiroPositionalRandomFactory ──────────────────────────────────

/// Exact port of `XoroshiroRandomSource.XoroshiroPositionalRandomFactory`.
#[derive(Clone, Debug)]
pub struct XoroshiroPositionalRandomFactory {
    seed_lo: i64,
    seed_hi: i64,
}

impl XoroshiroPositionalRandomFactory {
    pub fn new(seed_lo: i64, seed_hi: i64) -> Self {
        Self { seed_lo, seed_hi }
    }
}

impl PositionalRandomFactory for XoroshiroPositionalRandomFactory {
    /// `at(x, y, z)` — `Mth.getSeed ^ seedLo`, keeping `seedHi`.
    fn at(&self, x: i32, y: i32, z: i32) -> Box<dyn RandomSource> {
        let l = get_seed(x, y, z);
        Box::new(XoroshiroRandomSource::from_seed128(Seed128::new(
            l ^ self.seed_lo,
            self.seed_hi,
        )))
    }

    /// `fromHashOf(String)` — MD5 seed XOR'd with the factory seed.
    fn from_hash_of(&self, s: &str) -> Box<dyn RandomSource> {
        let hashed = seed_from_hash_of(s);
        Box::new(XoroshiroRandomSource::from_seed128(
            hashed.xor(self.seed_lo, self.seed_hi),
        ))
    }

    /// `fromSeed(long)` — `seed ^ seedLo`, `seed ^ seedHi`.
    fn from_seed(&self, seed: i64) -> Box<dyn RandomSource> {
        Box::new(XoroshiroRandomSource::from_seed128(Seed128::new(
            seed ^ self.seed_lo,
            seed ^ self.seed_hi,
        )))
    }
}

// ── LegacyRandomSource (Java's LCG Random) ───────────────────────────

const LCG_MULT: i64 = 0x5DEECE66D;
const LCG_ADD: i64 = 0xB;
const LCG_MASK: i64 = (1i64 << 48) - 1;

/// Port of `net.minecraft.world.level.levelgen.LegacyRandomSource`.
pub struct LegacyRandomSource {
    seed: i64,
}

impl LegacyRandomSource {
    pub fn new(seed: i64) -> Self {
        Self { seed: (seed ^ LCG_MULT) & LCG_MASK }
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(LCG_MULT).wrapping_add(LCG_ADD)) & LCG_MASK;
        (self.seed >> (48 - bits)) as i32
    }
}

impl RandomSource for LegacyRandomSource {
    fn next_long(&mut self) -> i64 {
        let hi = self.next(32) as i64;
        let lo = self.next(32) as i64;
        (hi << 32) | (lo & 0xFFFFFFFF)
    }

    fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    fn next_int_bounded(&mut self, bound: i32) -> i32 {
        // Java's Random.nextInt(bound) for power-of-2 and general case.
        if bound <= 0 {
            panic!("bound must be positive");
        }
        if (bound & (bound - 1)) == 0 {
            // Power of 2
            ((bound as i64 * self.next(31) as i64) >> 31) as i32
        } else {
            loop {
                let bits = self.next(31);
                let val = bits % bound;
                if bits - val + (bound - 1) >= 0 {
                    return val;
                }
            }
        }
    }

    fn next_double(&mut self) -> f64 {
        let hi = self.next(26) as i64;
        let lo = self.next(27) as i64;
        ((hi << 27) + lo) as f64 * DOUBLE_UNIT
    }

    fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * FLOAT_UNIT
    }

    fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }

    fn consume_count(&mut self, count: i32) {
        for _ in 0..count {
            self.next(1);
        }
    }

    fn fork(&mut self) -> Box<dyn RandomSource> {
        Box::new(LegacyRandomSource::new(self.next_long()))
    }

    fn fork_positional(&mut self) -> Box<dyn PositionalRandomFactory> {
        Box::new(LegacyPositionalRandomFactory { seed: self.next_long() })
    }
}

/// Port of `LegacyRandomSource.LegacyPositionalRandomFactory`.
pub struct LegacyPositionalRandomFactory {
    seed: i64,
}

/// Java's `String.hashCode()`.
fn java_string_hash(s: &str) -> i32 {
    let mut h: i32 = 0;
    for b in s.bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as i32);
    }
    h
}

impl PositionalRandomFactory for LegacyPositionalRandomFactory {
    fn at(&self, x: i32, y: i32, z: i32) -> Box<dyn RandomSource> {
        let l = get_seed(x, y, z);
        Box::new(LegacyRandomSource::new(l ^ self.seed))
    }

    fn from_hash_of(&self, s: &str) -> Box<dyn RandomSource> {
        let hash = java_string_hash(s) as i64;
        Box::new(LegacyRandomSource::new(hash ^ self.seed))
    }

    fn from_seed(&self, seed: i64) -> Box<dyn RandomSource> {
        Box::new(LegacyRandomSource::new(seed ^ self.seed))
    }
}

// ── WorldgenRandom (feature decoration RNG) ──────────────────────────

/// Port of `net.minecraft.world.level.levelgen.WorldgenRandom` as used for
/// biome decoration: it wraps an `XoroshiroRandomSource` but exposes the
/// Java-`Random` (`BitRandomSource`) API on top. Every draw goes through
/// `next(bits) = (int)(xoroshiro.nextLong() >>> (64 - bits))`, and the
/// higher-level methods (`nextInt`, `nextDouble`, …) are the `BitRandomSource`
/// default implementations built on `next(bits)`.
///
/// `setSeed` re-seeds the wrapped Xoroshiro via `upgradeSeedTo128bit`, exactly
/// like `XoroshiroRandomSource.setSeed`.
pub struct WorldgenRandom {
    rng: Xoroshiro128PlusPlus,
}

impl WorldgenRandom {
    /// Create with an initial seed (MC constructs with a unique seed, then
    /// immediately calls `setDecorationSeed`, so the initial value is moot).
    pub fn new(seed: i64) -> Self {
        Self {
            rng: Xoroshiro128PlusPlus::from_seed128(upgrade_seed_to_128bit(seed)),
        }
    }

    /// `XoroshiroRandomSource.setSeed` — rebuild state from `upgradeSeedTo128bit`.
    pub fn set_seed(&mut self, seed: i64) {
        self.rng = Xoroshiro128PlusPlus::from_seed128(upgrade_seed_to_128bit(seed));
    }

    /// `WorldgenRandom.next(int)` for a non-Legacy source:
    /// `(int)(nextLong() >>> (64 - bits))`.
    #[inline]
    fn next(&mut self, bits: u32) -> i32 {
        (self.rng.next_long() as u64 >> (64 - bits)) as i32
    }

    /// `BitRandomSource.nextInt()`.
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    /// `BitRandomSource.nextInt(int)` — Java `Random.nextInt(bound)`.
    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "Bound must be positive");
        if (bound & (bound - 1)) == 0 {
            ((bound as i64 * self.next(31) as i64) >> 31) as i32
        } else {
            loop {
                let j = self.next(31);
                let k = j % bound;
                if j - k + (bound - 1) >= 0 {
                    return k;
                }
            }
        }
    }

    /// `BitRandomSource.nextLong()` — `(next(32) << 32) + next(32)` (wrapping).
    pub fn next_long(&mut self) -> i64 {
        let hi = self.next(32) as i64;
        let lo = self.next(32) as i64;
        (hi << 32).wrapping_add(lo)
    }

    /// `BitRandomSource.nextBoolean()`.
    pub fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }

    /// `BitRandomSource.nextFloat()`.
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * FLOAT_UNIT
    }

    /// `BitRandomSource.nextDouble()`.
    pub fn next_double(&mut self) -> f64 {
        let hi = self.next(26) as i64;
        let lo = self.next(27) as i64;
        ((hi << 27) + lo) as f64 * DOUBLE_UNIT
    }

    /// `nextIntBetweenInclusive(min, max)`.
    pub fn next_int_between_inclusive(&mut self, min: i32, max: i32) -> i32 {
        self.next_int_bounded(max - min + 1) + min
    }

    /// `WorldgenRandom.setDecorationSeed(seed, blockX, blockZ)` — returns the
    /// decoration seed.
    pub fn set_decoration_seed(&mut self, seed: i64, block_x: i32, block_z: i32) -> i64 {
        self.set_seed(seed);
        let l = self.next_long() | 1;
        let i1 = self.next_long() | 1;
        let j1 = (block_x as i64).wrapping_mul(l).wrapping_add((block_z as i64).wrapping_mul(i1)) ^ seed;
        self.set_seed(j1);
        j1
    }

    /// `WorldgenRandom.setFeatureSeed(decorationSeed, featureIndex, step)`.
    pub fn set_feature_seed(&mut self, decoration_seed: i64, feature_index: i32, step: i32) {
        let l = decoration_seed
            .wrapping_add(feature_index as i64)
            .wrapping_add(10000i64.wrapping_mul(step as i64));
        self.set_seed(l);
    }

    /// `WorldgenRandom.setLargeFeatureSeed(seed, chunkX, chunkZ)` — used by
    /// carvers and structures. Unlike `setDecorationSeed` the two draws are NOT
    /// ORed with 1 and combine as `j*l ^ k*i1 ^ i`.
    pub fn set_large_feature_seed(&mut self, seed: i64, chunk_x: i32, chunk_z: i32) {
        self.set_seed(seed);
        let l = self.next_long();
        let i1 = self.next_long();
        let j1 = (chunk_x as i64).wrapping_mul(l) ^ (chunk_z as i64).wrapping_mul(i1) ^ seed;
        self.set_seed(j1);
    }
}

/// The subset of random operations the carver / float-provider math needs.
///
/// Implemented by both [`WorldgenRandom`] (the parent carve loop, Java-Random
/// style bit stream) and [`XoroshiroRandomSource`] (the tunnel/canyon sub-loops,
/// raw xoroshiro stream). The two produce different sequences from the same
/// seed, so carver code must be explicit about which one it draws from — this
/// trait lets the shared math stay generic while each call site picks its RNG.
///
/// Methods are named `draw_*` (not `next_*`) so they never collide with the
/// [`RandomSource`] trait methods that `XoroshiroRandomSource` also implements.
pub trait CarverRng {
    fn draw_float(&mut self) -> f32;
    fn draw_int_bounded(&mut self, bound: i32) -> i32;
    fn draw_long(&mut self) -> i64;
}

impl CarverRng for WorldgenRandom {
    #[inline]
    fn draw_float(&mut self) -> f32 {
        WorldgenRandom::next_float(self)
    }
    #[inline]
    fn draw_int_bounded(&mut self, bound: i32) -> i32 {
        WorldgenRandom::next_int_bounded(self, bound)
    }
    #[inline]
    fn draw_long(&mut self) -> i64 {
        WorldgenRandom::next_long(self)
    }
}

impl CarverRng for XoroshiroRandomSource {
    #[inline]
    fn draw_float(&mut self) -> f32 {
        <XoroshiroRandomSource as RandomSource>::next_float(self)
    }
    #[inline]
    fn draw_int_bounded(&mut self, bound: i32) -> i32 {
        <XoroshiroRandomSource as RandomSource>::next_int_bounded(self, bound)
    }
    #[inline]
    fn draw_long(&mut self) -> i64 {
        <XoroshiroRandomSource as RandomSource>::next_long(self)
    }
}

// ── Tests ─────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mix_stafford13() {
        // mixStafford13(0) == 0 (each step keeps 0).
        assert_eq!(mix_stafford13(0), 0);
        // Deterministic & non-trivial for a non-zero input.
        let a = mix_stafford13(1);
        let b = mix_stafford13(1);
        assert_eq!(a, b);
        assert_ne!(a, 1);
    }

    #[test]
    fn test_upgrade_seed_deterministic() {
        let s1 = upgrade_seed_to_128bit(42);
        let s2 = upgrade_seed_to_128bit(42);
        assert_eq!(s1, s2);
        let s3 = upgrade_seed_to_128bit(43);
        assert_ne!(s1, s3);
    }

    #[test]
    fn test_seed_from_hash_of() {
        // MD5("octave_0") is a fixed 128-bit value; ensure stable & non-zero.
        let a = seed_from_hash_of("octave_0");
        let b = seed_from_hash_of("octave_0");
        assert_eq!(a, b);
        assert!((a.lo | a.hi) != 0);
        assert_ne!(seed_from_hash_of("octave_0"), seed_from_hash_of("octave_1"));
    }

    #[test]
    fn test_xoroshiro_zero_state_fallback() {
        // (0,0) must be replaced by the golden/silver constants, not stay stuck at 0.
        let mut rng = Xoroshiro128PlusPlus::new(0, 0);
        let v = rng.next_long();
        assert_ne!(v, 0);
        // Deterministic.
        let mut rng2 = Xoroshiro128PlusPlus::new(0, 0);
        assert_eq!(rng2.next_long(), v);
    }

    #[test]
    fn test_xoroshiro_deterministic_stream() {
        let mut a = XoroshiroRandomSource::new(12345);
        let mut b = XoroshiroRandomSource::new(12345);
        for _ in 0..64 {
            assert_eq!(a.next_long(), b.next_long());
        }
    }

    #[test]
    fn test_next_double_range() {
        let mut rng = XoroshiroRandomSource::new(999);
        for _ in 0..1000 {
            let d = rng.next_double();
            assert!((0.0..1.0).contains(&d), "next_double {d} out of [0,1)");
        }
    }

    #[test]
    fn test_next_float_range() {
        let mut rng = XoroshiroRandomSource::new(777);
        for _ in 0..1000 {
            let f = rng.next_float();
            assert!((0.0..1.0).contains(&f), "next_float {f} out of [0,1)");
        }
    }

    #[test]
    fn test_next_int_bounded_range() {
        let mut rng = XoroshiroRandomSource::new(31337);
        for bound in [1, 2, 3, 7, 100, 256, i32::MAX] {
            for _ in 0..200 {
                let v = rng.next_int_bounded(bound);
                assert!(v >= 0 && v < bound, "bounded {v} not in [0,{bound})");
            }
        }
    }

    #[test]
    fn test_get_seed_deterministic() {
        assert_eq!(get_seed(1, 2, 3), get_seed(1, 2, 3));
        assert_ne!(get_seed(1, 2, 3), get_seed(3, 2, 1));
    }

    #[test]
    fn test_positional_factory_at_deterministic() {
        let f = XoroshiroPositionalRandomFactory::new(111, 222);
        let mut a = f.at(4, 5, 6);
        let mut b = f.at(4, 5, 6);
        assert_eq!(a.next_long(), b.next_long());

        // Different position → different stream (overwhelmingly likely).
        let mut fresh = f.at(4, 5, 6);
        let mut c = f.at(4, 5, 7);
        assert_ne!(fresh.next_long(), c.next_long());
    }

    #[test]
    fn test_fork_positional_octave_derivation() {
        // The exact derivation used by PerlinNoise.create:
        //   factory = random.fork_positional()
        //   octave l -> ImprovedNoise(factory.from_hash_of("octave_" + l))
        // Ensure two forks from the same parent state give identical octaves.
        let mut parent_a = XoroshiroRandomSource::new(2024);
        let mut parent_b = XoroshiroRandomSource::new(2024);
        let fa = parent_a.fork_positional();
        let fb = parent_b.fork_positional();
        let mut oa = fa.from_hash_of("octave_-3");
        let mut ob = fb.from_hash_of("octave_-3");
        assert_eq!(oa.next_long(), ob.next_long());
    }

    // ── Golden values from the real Java implementation ───────────────
    // Generated by tests/parity/McRef.java (javac McRef.java && java McRef).
    // These assert bit-exact parity with Minecraft's PRNG.

    #[test]
    fn golden_mix_stafford13() {
        assert_eq!(mix_stafford13(1), 6238072747940578789);
        assert_eq!(mix_stafford13(42), -6387817139659442654);
    }

    #[test]
    fn golden_upgrade_seed() {
        let s = upgrade_seed_to_128bit(42);
        assert_eq!(s.lo, 6720814022939733433);
        assert_eq!(s.hi, -2851323883594622011);
    }

    #[test]
    fn golden_xoroshiro_stream() {
        let expected: [i64; 8] = [
            -8118485274630516485,
            8241557746459281790,
            4143755034716878659,
            1226499899398695337,
            -8052343703659247148,
            3531070785145858642,
            1108557117547011729,
            -3481306480006774438,
        ];
        let mut rng = XoroshiroRandomSource::new(12345);
        for &e in &expected {
            assert_eq!(rng.next_long(), e);
        }
    }

    #[test]
    fn golden_next_double_float_bounded() {
        let mut rng = XoroshiroRandomSource::new(999);
        assert_eq!(rng.next_double(), 0.8479378461299445f64);
        assert_eq!(rng.next_float(), 0.87141395f32);
        assert_eq!(rng.next_int_bounded(256), 188);
    }

    #[test]
    fn golden_get_seed() {
        assert_eq!(get_seed(4, 5, 6), -5174502251309764894);
    }

    #[test]
    fn golden_octave_derivation() {
        // forkPositional from seed 2024, then fromHashOf("octave_-3").
        let mut parent = XoroshiroRandomSource::new(2024);
        let factory = parent.fork_positional();
        let mut octave = factory.from_hash_of("octave_-3");
        assert_eq!(octave.next_long(), -445671101934181582);
    }

    #[test]
    fn golden_worldgen_random_decoration() {
        // Golden values from the real Java implementation (target/parity/McWgRef.java):
        // worldSeed=12345, chunk (3,-2) → blockX=48, blockZ=-32.
        let mut rng = WorldgenRandom::new(0);
        let dec_seed = rng.set_decoration_seed(12345, 48, -32);
        assert_eq!(dec_seed, -5778620028567011383);

        // Feature index 5, step 9 (vegetation).
        rng.set_feature_seed(dec_seed, 5, 9);
        assert_eq!(rng.next_int(), -1895560090);
        assert_eq!(rng.next_int_bounded(16), 2);
        assert_eq!(rng.next_int_bounded(7), 0);
        assert_eq!(rng.next_long(), -7049022446934621100);
        assert!(rng.next_boolean());
        assert_eq!(rng.next_float(), 0.07538736);
        assert_eq!(rng.next_double(), 0.2841780322680786);
        assert_eq!(rng.next_int_bounded(2), 1);

        // Re-seeding to a different feature is deterministic.
        rng.set_feature_seed(dec_seed, 0, 9);
        assert_eq!(rng.next_int(), -1281286306);
        assert_eq!(rng.next_double(), 0.6022657389424835);
    }
}
