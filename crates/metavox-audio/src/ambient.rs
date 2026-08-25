//! MC `AmbientSoundManager` equivalent — cave ambience + biome ambience.
//!
//! Mirrors the vanilla `AmbientSoundManager` (`nextAmbientSoundTime` re-rolls
//! to `random(120..=200)` ticks ≈ 6–10 s while the player has air above and
//! is not underwater; when underground, a cave sound plays with a 10% chance
//! per roll) plus the biome ambient loop handler (`BiomeAmbientSoundsHandler`:
//! the biome's `ambient.loop` sound plays while the player is in that biome
//! and not underwater).

use crate::engine::AudioEngine;
use crate::engine::LoopingHandle;
use crate::source::SoundSource;

/// Chance per 120–200-tick roll that a cave sound plays (MC: 0.1).
const CAVE_SOUND_CHANCE: f32 = 0.1;
/// MC `AmbientSoundManager.getRandomSoundTime()`: `nextInt(80) + 120`.
const CAVE_ROLL_MIN: u32 = 120;
const CAVE_ROLL_RANGE: u32 = 80;

/// Marker id used for overworld forest-ish biome loops, which have no real
/// 1.21 loop track — the engine plays a low-volume builtin proxy instead.
const FOREST_LOOP_PROXY: &str = "__forest_loop_proxy__";

/// Per-tick context for ambient sounds.
#[derive(Clone, Copy, Debug)]
pub struct AmbientContext<'a> {
    pub player_pos: [f32; 3],
    /// Camera/player in water (MC `LocalPlayer.isUnderWater`).
    pub underwater: bool,
    /// Player Y below the heightmap (approximation of MC's cave test:
    /// brightness < 7 and a solid block within ~10 blocks).
    pub underground: bool,
    /// Current biome id (may be None before the world generator is ready).
    pub biome: Option<&'a str>,
}

/// MC `AmbientSoundManager` — cave ticks + biome ambient loop.
pub struct AmbientSoundManager {
    rng_state: u64,
    next_ambient_time: u32,
    biome_loop: Option<LoopingHandle>,
}

impl AmbientSoundManager {
    pub fn new() -> Self {
        Self {
            rng_state: 0x123456789ABCDEF,
            next_ambient_time: CAVE_ROLL_MIN,
            biome_loop: None,
        }
    }

    fn next_float(&mut self) -> f32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1);
        (self.rng_state >> 33) as f32 / u32::MAX as f32
    }

    fn next_int(&mut self, min: u32, range: u32) -> u32 {
        min + (self.next_float() * range as f32) as u32
    }

    /// One game tick (1/20 s). Plays cave sounds and maintains the biome
    /// ambient loop.
    pub fn tick(&mut self, engine: &mut AudioEngine, ctx: &AmbientContext) {
        // ── Cave ambience ────────────────────────────────────────────────
        if self.next_ambient_time == 0 {
            // MC resets the timer on every roll, regardless of outcome.
            self.next_ambient_time = self.next_int(CAVE_ROLL_MIN, CAVE_ROLL_RANGE);
            if !ctx.underwater && ctx.underground && self.next_float() < CAVE_SOUND_CHANCE {
                let pitch = 0.8 + self.next_float() * 0.2;
                // MC `ambient.cave` at 0.7 volume / 0.8–1.0 pitch,
                // SoundSource.AMBIENT. Falls back to the builtin whoosh
                // proxy when the cave oggs are not loaded.
                engine.play_id("ambient.cave", SoundSource::Ambient, ctx.player_pos, 0.7, pitch);
            }
        } else {
            self.next_ambient_time -= 1;
        }

        // ── Biome ambience ───────────────────────────────────────────────
        let loop_id = ctx
            .biome
            .map(|b| b.strip_prefix("minecraft:").unwrap_or(b))
            .and_then(biome_loop_id);
        let desired = loop_id.is_some() && !ctx.underwater;
        match (desired, self.biome_loop.is_some()) {
            (true, false) => {
                let id = loop_id.unwrap();
                let handle = if id == FOREST_LOOP_PROXY {
                    // No real overworld loop track in 1.21 — proxy with the
                    // builtin filtered-noise buffer at a low volume.
                    engine.play_looping_with_source(
                        crate::sounds::SoundEvent::AmbientRain,
                        SoundSource::Ambient,
                        0.1,
                    )
                } else {
                    // Real nether biome loops (`ambient.<biome>.loop`).
                    engine.play_looping_id(id, SoundSource::Ambient, 1.0)
                };
                if let Some(h) = handle {
                    self.biome_loop = Some(h);
                }
            }
            (false, true) => {
                if let Some(h) = self.biome_loop.take() {
                    engine.stop_looping(h);
                }
            }
            _ => {}
        }
    }
}

impl Default for AmbientSoundManager {
    fn default() -> Self {
        Self::new()
    }
}

/// The ambient loop id for a biome, if it has one. Nether biomes use their
/// real `ambient.<biome>.loop` events; forest-ish overworld biomes use the
/// proxy marker (MC removed overworld ambient loops in 1.16 — kept here per
/// the metavox gap doc which asks for forest/plains loop ambience).
fn biome_loop_id(biome: &str) -> Option<&'static str> {
    match biome {
        "basalt_deltas" => Some("ambient.basalt_deltas.loop"),
        "crimson_forest" => Some("ambient.crimson_forest.loop"),
        "nether_wastes" => Some("ambient.nether_wastes.loop"),
        "soul_sand_valley" => Some("ambient.soul_sand_valley.loop"),
        "warped_forest" => Some("ambient.warped_forest.loop"),
        "forest" | "birch_forest" | "dark_forest" | "flower_forest" | "old_growth_birch_forest"
        | "old_growth_pine_taiga" | "old_growth_spruce_taiga" | "plains" | "sunflower_plains"
        | "meadow" | "cherry_grove" | "taiga" | "snowy_taiga" | "jungle" | "bamboo_jungle"
        | "sparse_jungle" | "swamp" | "mangrove_swamp" => Some(FOREST_LOOP_PROXY),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_id_mapping() {
        assert_eq!(biome_loop_id("forest"), Some(FOREST_LOOP_PROXY));
        assert_eq!(biome_loop_id("plains"), Some(FOREST_LOOP_PROXY));
        assert_eq!(biome_loop_id("basalt_deltas"), Some("ambient.basalt_deltas.loop"));
        assert_eq!(biome_loop_id("ocean"), None);
    }

    #[test]
    fn cave_timer_stays_in_range() {
        let mut m = AmbientSoundManager::new();
        for _ in 0..200 {
            let v = m.next_int(CAVE_ROLL_MIN, CAVE_ROLL_RANGE);
            assert!((CAVE_ROLL_MIN..CAVE_ROLL_MIN + CAVE_ROLL_RANGE).contains(&v));
        }
    }
}
