//! A fast 64-bit hasher for `[i32; 3]` section keys (FNV-1a over the 12 raw
//! bytes). The occlusion BFS and the draw loops do tens of thousands of
//! HashMap lookups per frame; `RandomState`'s SipHash-13 costs several × more
//! per lookup on these fixed-size integer keys. Keys are opaque coordinates,
//! so a non-cryptographic hash is fine (no adversarial input).

use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
pub struct FastHasher(u64);

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 { 0xcbf29ce484222325 } else { self.0 };
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        self.0 = h;
    }

    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.write(&i.to_le_bytes());
    }
}

/// `BuildHasher` for `HashMap`/`HashSet` with [`FastHasher`].
pub type FastBuildHasher = BuildHasherDefault<FastHasher>;

/// A `HashMap` with the fast hasher.
pub type FastMap<K, V> = std::collections::HashMap<K, V, FastBuildHasher>;

/// A `HashSet` with the fast hasher.
pub type FastSet<T> = std::collections::HashSet<T, FastBuildHasher>;
