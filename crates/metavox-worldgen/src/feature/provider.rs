//! Block-state providers (`BlockStateProvider`), the "which block do I place"
//! half of a feature. Ported 1:1 from
//! `net.minecraft.world.level.levelgen.feature.stateproviders`.

use std::sync::Arc;

use metavox_core::block::BlockId;

use crate::blocks;
use crate::noise::{NoiseParameters, NormalNoise};
use crate::random::{LegacyRandomSource, WorldgenRandom};

/// A block-state provider. `get_state` mirrors `BlockStateProvider.getState`.
///
/// `NoiseThreshold` precomputes its `NormalNoise` at load time (MC builds it in
/// the provider constructor from `WorldgenRandom(LegacyRandomSource(seed))`).
#[derive(Clone)]
pub enum StateProvider {
    /// `minecraft:simple_state_provider` — a single fixed state.
    Simple(BlockId),
    /// `minecraft:weighted_state_provider` — `(weight, state)` entries chosen
    /// via `WeightedList.getRandomOrThrow` (one `nextInt(totalWeight)`).
    Weighted { entries: Vec<(i32, BlockId)> },
    /// `minecraft:noise_threshold_provider` — a noise field picks between a
    /// low set, a high set, and a default state.
    NoiseThreshold {
        noise: Arc<NormalNoise>,
        scale: f64,
        threshold: f32,
        high_chance: f32,
        default_state: BlockId,
        low_states: Vec<BlockId>,
        high_states: Vec<BlockId>,
    },
}

impl std::fmt::Debug for StateProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Simple(b) => f.debug_tuple("Simple").field(b).finish(),
            Self::Weighted { entries } => f.debug_struct("Weighted").field("entries", entries).finish(),
            Self::NoiseThreshold { scale, threshold, high_chance, default_state, .. } => f
                .debug_struct("NoiseThreshold")
                .field("scale", scale)
                .field("threshold", threshold)
                .field("high_chance", high_chance)
                .field("default_state", default_state)
                .finish(),
        }
    }
}

impl StateProvider {
    /// Build a `NoiseThreshold` provider, constructing the noise exactly as MC
    /// does: `NormalNoise.create(new WorldgenRandom(new LegacyRandomSource(seed)), params)`.
    /// The `WorldgenRandom` wrapper delegates to the LCG, so seeding a bare
    /// `LegacyRandomSource` yields the identical stream.
    pub fn noise_threshold(
        seed: i64,
        first_octave: i32,
        amplitudes: Vec<f64>,
        scale: f64,
        threshold: f32,
        high_chance: f32,
        default_state: BlockId,
        low_states: Vec<BlockId>,
        high_states: Vec<BlockId>,
    ) -> Self {
        let mut legacy = LegacyRandomSource::new(seed);
        let noise = NormalNoise::create(
            &mut legacy,
            NoiseParameters { first_octave, amplitudes },
        );
        Self::NoiseThreshold {
            noise: Arc::new(noise),
            scale,
            threshold,
            high_chance,
            default_state,
            low_states,
            high_states,
        }
    }

    /// `BlockStateProvider.getState(random, pos)`.
    pub fn get_state(&self, rng: &mut WorldgenRandom, x: i32, y: i32, z: i32) -> BlockId {
        match self {
            Self::Simple(b) => *b,
            Self::Weighted { entries } => {
                let total: i32 = entries.iter().map(|(w, _)| *w).sum();
                let mut i = rng.next_int_bounded(total);
                for (w, b) in entries {
                    i -= w;
                    if i < 0 {
                        return *b;
                    }
                }
                entries.last().map(|(_, b)| *b).unwrap_or(blocks::AIR)
            }
            Self::NoiseThreshold {
                noise,
                scale,
                threshold,
                high_chance,
                default_state,
                low_states,
                high_states,
            } => {
                let d = noise.get_value(
                    x as f64 * scale,
                    y as f64 * scale,
                    z as f64 * scale,
                );
                if d < *threshold as f64 {
                    // `Util.getRandom(lowStates, random)`
                    low_states[rng.next_int_bounded(low_states.len() as i32) as usize]
                } else if rng.next_float() < *high_chance {
                    high_states[rng.next_int_bounded(high_states.len() as i32) as usize]
                } else {
                    *default_state
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_provider_returns_fixed_state() {
        let p = StateProvider::Simple(blocks::SHORT_GRASS);
        let mut rng = WorldgenRandom::new(1);
        assert_eq!(p.get_state(&mut rng, 0, 0, 0), blocks::SHORT_GRASS);
    }

    #[test]
    fn weighted_provider_matches_weighted_list_walk() {
        // weights 19/1 → 95% first entry. Reproduce WeightedList.Flat: a flat
        // array where entry e occupies `weight` slots, indexed by nextInt(total).
        let p = StateProvider::Weighted {
            entries: vec![(19, blocks::DANDELION), (1, blocks::POPPY)],
        };
        let mut rng = WorldgenRandom::new(42);
        let mut dan = 0;
        let mut pop = 0;
        for _ in 0..1000 {
            match p.get_state(&mut rng, 0, 0, 0) {
                b if b == blocks::DANDELION => dan += 1,
                b if b == blocks::POPPY => pop += 1,
                _ => panic!("unexpected state"),
            }
        }
        assert!(dan > pop * 5, "dandelion should dominate ({dan} vs {pop})");
    }

    #[test]
    fn weighted_provider_deterministic() {
        let mk = || StateProvider::Weighted {
            entries: vec![(1, blocks::DANDELION), (2, blocks::POPPY), (3, blocks::CORNFLOWER)],
        };
        let (p1, p2) = (mk(), mk());
        let (mut r1, mut r2) = (WorldgenRandom::new(7), WorldgenRandom::new(7));
        for _ in 0..64 {
            assert_eq!(p1.get_state(&mut r1, 1, 2, 3), p2.get_state(&mut r2, 1, 2, 3));
        }
    }
}
