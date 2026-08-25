//! MC `MusicManager` equivalent — situational music selection.
//!
//! Mirrors `net/minecraft/client/sounds/MusicManager.java`:
//! - tracks play fully, then `isActive` goes false and the delay re-rolls to
//!   `random(minDelay, maxDelay)` (overworld/game music: 12000–24000 ticks;
//!   menu music: 20–600 ticks);
//! - while no track plays, every tick the delay is `min(delay, new random)`
//!   and counted down (MC line-for-line behavior);
//! - the track is gated on the MUSIC category volume — at 0 nothing starts
//!   (MC fades and `stopPlaying`s; we just hold at a 100-tick retry);
//! - track choice is situational: menu / creative / underwater / nether /
//!   end / overworld-biome (`music.overworld.<biome>`, default `music.game`).

use crate::engine::AudioEngine;
use crate::engine::PlayHandle;

/// Initial delay in ticks before the first track (MC `STARTING_DELAY`).
const STARTING_DELAY: u32 = 100;
/// Ticks before re-attempting to start a track when the music volume is 0.
const MUTED_RETRY_DELAY: u32 = 100;

/// Situational music contexts (MC `Minecraft.getSituationalMusic()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicSituation {
    Menu,
    Creative,
    UnderWater,
    Overworld,
    Nether,
    End,
}

/// Per-tick context for the music manager.
#[derive(Clone, Copy, Debug)]
pub struct MusicContext<'a> {
    /// MUSIC category volume from the options screen [0,1].
    pub volume: f32,
    pub situation: MusicSituation,
    /// Current biome id (`biome_at`), used for overworld track selection.
    pub biome: Option<&'a str>,
}

/// MC `MusicManager` — tick-driven, handles one track at a time.
pub struct MusicManager {
    rng_state: u64,
    next_song_delay: u32,
    current: Option<PlayHandle>,
}

impl MusicManager {
    pub fn new() -> Self {
        Self {
            rng_state: 0x9E3779B97F4A7C15,
            next_song_delay: STARTING_DELAY,
            current: None,
        }
    }

    fn next_float(&mut self) -> f32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1);
        (self.rng_state >> 33) as f32 / u32::MAX as f32
    }

    fn next_int(&mut self, min: u32, max: u32) -> u32 {
        if max <= min {
            return min;
        }
        min + (self.next_float() * (max - min) as f32) as u32
    }

    /// MC `Music.minDelay/maxDelay` per situation.
    fn delays(&self, situation: MusicSituation) -> (u32, u32) {
        match situation {
            // MC `Musics.MENU`: 20–600 ticks.
            MusicSituation::Menu => (20, 600),
            // MC `createGameMusic`: 12000–24000 ticks (10–20 minutes).
            _ => (12000, 24000),
        }
    }

    /// MC `Minecraft.getSituationalMusic()` → track id.
    fn track_for(&self, ctx: &MusicContext) -> &'static str {
        match ctx.situation {
            MusicSituation::Menu => "music.menu",
            MusicSituation::Creative => "music.creative",
            MusicSituation::UnderWater => "music.under_water",
            MusicSituation::End => "music.end",
            MusicSituation::Nether => match ctx.biome {
                Some(b) => match b {
                    "basalt_deltas" | "minecraft:basalt_deltas" => "music.nether.basalt_deltas",
                    "crimson_forest" | "minecraft:crimson_forest" => "music.nether.crimson_forest",
                    "soul_sand_valley" | "minecraft:soul_sand_valley" => {
                        "music.nether.soul_sand_valley"
                    }
                    "warped_forest" | "minecraft:warped_forest" => "music.nether.warped_forest",
                    _ => "music.nether.nether_wastes",
                },
                None => "music.nether.nether_wastes",
            },
            MusicSituation::Overworld => match ctx.biome {
                Some(b) => {
                    let b = b.strip_prefix("minecraft:").unwrap_or(b);
                    // 1.21.11 `music.overworld.*` biome tracks (MC
                    // `Biome#getBackgroundMusic`); other biomes fall back to
                    // `music.game`. Without the sound pack, `music.*` ids
                    // fall back to the builtin generated track.
                    let track = match b {
                        "badlands" => "music.overworld.badlands",
                        "bamboo_jungle" => "music.overworld.bamboo_jungle",
                        "cherry_grove" => "music.overworld.cherry_grove",
                        "deep_dark" => "music.overworld.deep_dark",
                        "desert" => "music.overworld.desert",
                        "dripstone_caves" => "music.overworld.dripstone_caves",
                        "flower_forest" => "music.overworld.flower_forest",
                        "forest" => "music.overworld.forest",
                        "frozen_peaks" => "music.overworld.frozen_peaks",
                        "grove" => "music.overworld.grove",
                        "jagged_peaks" => "music.overworld.jagged_peaks",
                        "jungle" => "music.overworld.jungle",
                        "lush_caves" => "music.overworld.lush_caves",
                        "meadow" => "music.overworld.meadow",
                        "old_growth_taiga" => "music.overworld.old_growth_taiga",
                        "snowy_slopes" => "music.overworld.snowy_slopes",
                        "sparse_jungle" => "music.overworld.sparse_jungle",
                        "stony_peaks" => "music.overworld.stony_peaks",
                        "swamp" => "music.overworld.swamp",
                        _ => "music.game",
                    };
                    track
                }
                None => "music.game",
            },
        }
    }

    /// One game tick (1/20 s). Returns true when a new track started this
    /// tick (MC uses the return to show the "Now Playing" toast).
    pub fn tick(&mut self, engine: &mut AudioEngine, ctx: &MusicContext) -> bool {
        // Track finished on its own (MC `isActive` false → clear + re-roll).
        if let Some(handle) = self.current {
            if !engine.is_active(handle) {
                self.current = None;
                let (min, max) = self.delays(ctx.situation);
                self.next_song_delay = self.next_int(min, max);
            }
        }

        // Music volume at 0: MC fades out and stops; nothing may start.
        if ctx.volume <= 0.0001 {
            if let Some(handle) = self.current.take() {
                engine.stop(handle);
            }
            self.next_song_delay = self.next_song_delay.min(MUTED_RETRY_DELAY);
            return false;
        }

        let (min, max) = self.delays(ctx.situation);
        if self.current.is_none() {
            // MC: delay = min(delay, random(min,max)) every tick, then count
            // down and start at <= 0.
            self.next_song_delay = self.next_song_delay.min(self.next_int(min, max));
            if self.next_song_delay == 0 {
                let track = self.track_for(ctx);
                if let Some(handle) = engine.play_track(track, 1.0) {
                    self.current = Some(handle);
                    // MC `startPlaying` sets the delay to MAX_VALUE.
                    self.next_song_delay = u32::MAX;
                    return true;
                }
                // Couldn't start (e.g. no audio backend buffer): retry soon.
                self.next_song_delay = MUTED_RETRY_DELAY;
                return false;
            }
            self.next_song_delay -= 1;
        }
        false
    }
}

impl Default for MusicManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overworld_track_selection_matches_1_21_11_biome_tracks() {
        let m = MusicManager::new();
        let ctx = |biome: Option<&'static str>| MusicContext {
            volume: 1.0,
            situation: MusicSituation::Overworld,
            biome,
        };
        assert_eq!(m.track_for(&ctx(Some("forest"))), "music.overworld.forest");
        assert_eq!(m.track_for(&ctx(Some("minecraft:badlands"))), "music.overworld.badlands");
        assert_eq!(m.track_for(&ctx(Some("plains"))), "music.game");
        assert_eq!(m.track_for(&ctx(Some("deep_dark"))), "music.overworld.deep_dark");
        assert_eq!(m.track_for(&ctx(None)), "music.game");
        let n = MusicContext {
            volume: 1.0,
            situation: MusicSituation::Nether,
            biome: Some("crimson_forest"),
        };
        assert_eq!(m.track_for(&n), "music.nether.crimson_forest");
    }

    #[test]
    fn delay_ranges() {
        let mut m = MusicManager::new();
        assert_eq!(m.delays(MusicSituation::Menu), (20, 600));
        assert_eq!(m.delays(MusicSituation::Overworld), (12000, 24000));
        for _ in 0..100 {
            let d = m.next_int(12000, 24000);
            assert!((12000..=24000).contains(&d));
        }
    }
}
