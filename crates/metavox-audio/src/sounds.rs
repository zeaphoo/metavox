/// Core sound events (subset of MC's ~1800 SoundEvents).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoundEvent {
    BlockBreak,
    BlockPlace,
    BlockStep,
    PlayerHurt,
    PlayerDeath,
    EntityHurt,
    EntityDeath,
    AmbientRain,
    Thunder,
    Explosion,
    UiClick,
    MusicGame,
    /// Liquid splash / potion throw / bottle empty (MC `entity.generic.splash`).
    Splash,
    /// Bow / crossbow / trident / fishing-bobber launch (MC `entity.arrow.shoot`).
    BowShoot,
    /// Teleport poof (MC `item.chorus_fruit.teleport`).
    Teleport,
    /// Generic item-use whoosh (spyglass, crossbow loading, boat paddle, ...).
    ItemUse,
    /// Glowstone placed into a respawn anchor (MC `block.respawn_anchor.charge`).
    RespawnAnchorCharge,
    /// Respawn point set on a respawn anchor (MC `block.respawn_anchor.set_spawn`).
    RespawnAnchorSetSpawn,
    /// Bell rung (MC `block.bell.use`).
    BellRing,
    /// Bell resonates near raiders (MC `block.bell.resonate`).
    BellResonate,
    /// Raid start horn (MC `event.raid.horn`).
    RaidHorn,
    /// Brushing generic (MC `item.brush.brushing.generic`).
    BrushGeneric,
    /// Brushing sand (MC `item.brush.brushing.sand`).
    BrushSand,
    /// Brushing gravel (MC `item.brush.brushing.gravel`).
    BrushGravel,
    /// Pot inserted item (MC `block.decorated_pot.insert`).
    DecoratedPotInsert,
    /// Pot insert failed (MC `block.decorated_pot.insert_fail`).
    DecoratedPotInsertFail,
    /// Map taken from the cartography table (MC `ui.cartography_table.take_result`).
    CartographyTableTakeResult,
    /// Book placed into a lectern (MC `item.book.put`).
    BookPut,
    /// Lectern page turned (MC `item.book.page_turn`).
    BookPageTurn,
}

impl SoundEvent {
    pub const ALL: [Self; 29] = [
        Self::BlockBreak,
        Self::BlockPlace,
        Self::BlockStep,
        Self::PlayerHurt,
        Self::PlayerDeath,
        Self::EntityHurt,
        Self::EntityDeath,
        Self::AmbientRain,
        Self::Thunder,
        Self::Explosion,
        Self::UiClick,
        Self::MusicGame,
        Self::Splash,
        Self::BowShoot,
        Self::Teleport,
        Self::ItemUse,
        Self::RespawnAnchorCharge,
        Self::RespawnAnchorSetSpawn,
        Self::BellRing,
        Self::BellResonate,
        Self::RaidHorn,
        Self::BrushGeneric,
        Self::BrushSand,
        Self::BrushGravel,
        Self::DecoratedPotInsert,
        Self::DecoratedPotInsertFail,
        Self::CartographyTableTakeResult,
        Self::BookPut,
        Self::BookPageTurn,
    ];
}

const SAMPLE_RATE: u32 = 44100;

/// Curated MC sound-id → builtin event map (the engine's playable subset).
///
/// Used as the fallback for [`crate::engine::AudioEngine::play_id`] and by
/// `metavox-app::command::mc_sound_to_event`: an exact registry id wins, and
/// only ids without a playable asset sample fall through to this map so the
/// 29 builtin generated buffers still produce audio.
pub fn builtin_for_mc_id(id: &str) -> Option<SoundEvent> {
    Some(match id {
        "entity.generic.explode" | "entity.creeper.primed" => SoundEvent::Explosion,
        "block.anvil.break" | "block.anvil.place" | "block.anvil.use" | "block.stone.place"
        | "block.grass.place" | "block.wood.place" | "block.sand.place" | "block.netherite_block.place"
        | "block.metal.place" | "block.glass.place" | "block.wool.place" | "block.gravel.place" => {
            SoundEvent::BlockPlace
        }
        "block.anvil.destroy" | "block.stone.break" | "block.grass.break" | "block.wood.break"
        | "block.sand.break" | "block.glass.break" | "block.wool.break" | "block.gravel.break" => {
            SoundEvent::BlockBreak
        }
        "block.stone.step" | "block.grass.step" | "block.wood.step" | "block.sand.step"
        | "block.gravel.step" => SoundEvent::BlockStep,
        "entity.player.hurt" | "entity.player.hurt_on_fire" | "entity.player.hurt_drown" => {
            SoundEvent::PlayerHurt
        }
        "entity.player.death" => SoundEvent::PlayerDeath,
        "entity.generic.hurt" => SoundEvent::EntityHurt,
        "entity.generic.death" => SoundEvent::EntityDeath,
        "entity.generic.splash" | "entity.player.splash" => SoundEvent::Splash,
        "entity.arrow.shoot" => SoundEvent::BowShoot,
        "item.chorus_fruit.teleport" | "entity.enderman.teleport" => SoundEvent::Teleport,
        "entity.player.levelup" | "block.note_block.pling" => SoundEvent::UiClick,
        "music.game" | "music.creative" | "music.overworld.generic" => SoundEvent::MusicGame,
        "weather.rain" | "weather.rain.above" => SoundEvent::AmbientRain,
        "entity.lightning_bolt.thunder" | "entity.lightning_bolt.impact" => SoundEvent::Thunder,
        "entity.witch.throw" | "entity.splash_potion.break" | "entity.potion.break" => {
            SoundEvent::Splash
        }
        "ui.button.click" | "ui.button.hover" => SoundEvent::UiClick,
        "block.bell.use" => SoundEvent::BellRing,
        "block.bell.resonate" => SoundEvent::BellResonate,
        "event.raid.horn" => SoundEvent::RaidHorn,
        "item.brush.brushing.generic" => SoundEvent::BrushGeneric,
        "item.brush.brushing.sand" => SoundEvent::BrushSand,
        "item.brush.brushing.gravel" => SoundEvent::BrushGravel,
        "block.decorated_pot.insert" => SoundEvent::DecoratedPotInsert,
        "block.decorated_pot.insert_fail" => SoundEvent::DecoratedPotInsertFail,
        "ui.cartography_table.take_result" => SoundEvent::CartographyTableTakeResult,
        "item.book.put" => SoundEvent::BookPut,
        "item.book.page_turn" => SoundEvent::BookPageTurn,
        // MC `ambient.cave` plays random `ambient/cave/cave1..14.ogg` whooshes
        // at ~0.7 volume; proxy with the builtin item-use whoosh until real
        // cave assets are present in the asset dir.
        "ambient.cave" => SoundEvent::ItemUse,
        // Every other `music.*` id (biome tracks like `music.overworld.forest`)
        // falls back to the single builtin generated track until real music
        // assets are loaded.
        id if id.starts_with("music.") => SoundEvent::MusicGame,
        _ => return None,
    })
}

/// Generate a 16-bit mono PCM WAV file in memory for the given event.
pub fn generate_wav(event: SoundEvent) -> Vec<u8> {
    let samples: Vec<f32> = match event {
        // Break/place/step: MC records are short impact transients with a
        // material resonance — a resonant band-pass on noise ("chunk hit")
        // reads as a "clack" instead of a raw white-noise burst.
        SoundEvent::BlockBreak => resonant_noise(0.06, 950.0, 0.9, 30.0),
        SoundEvent::BlockPlace => resonant_noise(0.05, 480.0, 1.3, 22.0),
        SoundEvent::BlockStep => resonant_noise(0.028, 260.0, 2.2, 70.0),
        SoundEvent::PlayerHurt => sine_sweep(200.0, 100.0, 0.1),
        SoundEvent::PlayerDeath => sine_sweep(300.0, 50.0, 0.5),
        SoundEvent::EntityHurt => square_wave(150.0, 0.06),
        SoundEvent::EntityDeath => square_sweep(200.0, 60.0, 0.3),
        SoundEvent::AmbientRain => filtered_noise_loop(2.0, 800.0),
        SoundEvent::Thunder => resonant_noise(1.2, 70.0, 0.5, 4.5),
        SoundEvent::Explosion => resonant_noise(1.6, 95.0, 0.6, 3.2),
        SoundEvent::UiClick => sine_tone(1000.0, 0.03),
        SoundEvent::MusicGame => piano_melody(),
        SoundEvent::Splash => sine_sweep(900.0, 300.0, 0.18),
        SoundEvent::BowShoot => resonant_noise(0.14, 1400.0, 0.8, 20.0),
        SoundEvent::Teleport => square_sweep(500.0, 1200.0, 0.2),
        SoundEvent::ItemUse => resonant_noise(0.1, 700.0, 1.0, 18.0),
        SoundEvent::RespawnAnchorCharge => resonant_noise(0.18, 260.0, 1.2, 8.0),
        SoundEvent::RespawnAnchorSetSpawn => square_sweep(700.0, 400.0, 0.25),
        SoundEvent::BellRing => bell_tone(0.5),
        SoundEvent::BellResonate => bell_tone(0.8),
        SoundEvent::RaidHorn => horn_tone(1.2),
        // Brush: scratchy granular hisses, sand/gravel a bit coarser than generic.
        SoundEvent::BrushGeneric => scratch_noise(0.08, 2400.0),
        SoundEvent::BrushSand => scratch_noise(0.08, 1700.0),
        SoundEvent::BrushGravel => scratch_noise(0.08, 1200.0),
        // Pot insert: hollow clack; fail: duller, shorter thud.
        SoundEvent::DecoratedPotInsert => pot_clack(0.12, 900.0),
        SoundEvent::DecoratedPotInsertFail => pot_clack(0.07, 500.0),
        // Map taken: light papery shuffle.
        SoundEvent::CartographyTableTakeResult => scratch_noise(0.18, 3000.0),
        // Book put: papery settle; page turn: quicker swish.
        SoundEvent::BookPut => scratch_noise(0.15, 1800.0),
        SoundEvent::BookPageTurn => scratch_noise(0.1, 2600.0),
    };
    encode_wav(&samples)
}

/// MC bell — a bright inharmonic strike with a long decay (the bell's partials
/// are far from a harmonic series, ~1.2/2.1/3.2 × the strike fundamental).
fn bell_tone(duration: f32) -> Vec<f32> {
    let n = (SAMPLE_RATE as f32 * duration) as usize;
    let partials = [(1.0, 1.0), (1.9, 0.5), (3.0, 0.28), (5.1, 0.12)];
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let env = (-t * 7.0).exp();
            let mut v = 0.0;
            for (mult, amp) in partials {
                let f = 720.0 * mult;
                v += (t * f * 2.0 * std::f32::consts::PI).sin() * amp;
            }
            v * env * 0.4
        })
        .collect()
}

/// MC raid horn — a rough sawtooth swell held for ~1 second.
fn horn_tone(duration: f32) -> Vec<f32> {
    let n = (SAMPLE_RATE as f32 * duration) as usize;
    let mut seed: u64 = 4242;
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let frac = t / duration;
            let freq = 130.0 + 20.0 * frac;
            let phase = (t * freq).fract();
            let saw = 2.0 * phase - 1.0;
            let bright = (t * freq * 4.0 * 2.0 * std::f32::consts::PI).sin() * 0.3;
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let grit = ((seed >> 33) as f32 / u32::MAX as f32) * 2.0 - 1.0;
            let env = 0.15 + 0.85 * (1.0 - frac);
            (saw * 0.5 + bright + grit * 0.05) * env * 0.45
        })
        .collect()
}

fn sine_tone(freq: f32, duration: f32) -> Vec<f32> {
    let n = (SAMPLE_RATE as f32 * duration) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let env = 1.0 - t / duration;
            (t * freq * 2.0 * std::f32::consts::PI).sin() * env * 0.5
        })
        .collect()
}

fn sine_sweep(f_start: f32, f_end: f32, duration: f32) -> Vec<f32> {
    let n = (SAMPLE_RATE as f32 * duration) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let frac = t / duration;
            let freq = f_start + (f_end - f_start) * frac;
            let env = 1.0 - frac;
            (t * freq * 2.0 * std::f32::consts::PI).sin() * env * 0.5
        })
        .collect()
}

fn square_wave(freq: f32, duration: f32) -> Vec<f32> {
    let n = (SAMPLE_RATE as f32 * duration) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let env = 1.0 - t / duration;
            let phase = (t * freq).fract();
            let val = if phase < 0.5 { 0.3 } else { -0.3 };
            val * env
        })
        .collect()
}

fn square_sweep(f_start: f32, f_end: f32, duration: f32) -> Vec<f32> {
    let n = (SAMPLE_RATE as f32 * duration) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let frac = t / duration;
            let freq = f_start + (f_end - f_start) * frac;
            let env = 1.0 - frac;
            let phase = (t * freq).fract();
            let val = if phase < 0.5 { 0.3 } else { -0.3 };
            val * env
        })
        .collect()
}

fn noise_burst(duration: f32, cutoff: f32) -> Vec<f32> {
    let n = (SAMPLE_RATE as f32 * duration) as usize;
    let mut seed: u64 = 12345;
    let rc = 1.0 / (2.0 * std::f32::consts::PI * cutoff);
    let dt = 1.0 / SAMPLE_RATE as f32;
    let alpha = dt / (rc + dt);
    let mut prev = 0.0_f32;
    (0..n)
        .map(|i| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let raw = ((seed >> 33) as f32 / u32::MAX as f32) * 2.0 - 1.0;
            prev = prev + alpha * (raw - prev);
            let env = 1.0 - i as f32 / n as f32;
            prev * env * 0.5
        })
        .collect()
}

/// A short impact "clack": white noise shaped by a resonant band-pass
/// (Chamberlin state-variable filter at `freq` with resonance `q`) and a
/// fast exponential decay. MC's break/place/step recordings are exactly this
/// shape — a transient + material resonance — and a plain low-passed noise
/// burst (the previous implementation) read as featureless white noise.
fn resonant_noise(duration: f32, freq: f32, q: f32, decay_rate: f32) -> Vec<f32> {
    let n = (SAMPLE_RATE as f32 * duration) as usize;
    let mut seed: u64 = 4242;
    let dt = 1.0 / SAMPLE_RATE as f32;
    let f = 2.0 * (std::f32::consts::PI * freq * dt).sin();
    let mut low = 0.0_f32;
    let mut high = 0.0_f32;
    let mut band = 0.0_f32;
    (0..n)
        .map(|i| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let raw = ((seed >> 33) as f32 / u32::MAX as f32) * 2.0 - 1.0;
            // Chamberlin SVF band-pass.
            low += f * band;
            high = raw - low - q * band;
            band = f * high + band;
            let t = i as f32 / n as f32;
            // Sharp attack (noise has full amplitude at t=0), fast decay.
            let env = (-t * decay_rate).exp() * (1.0 - t * 0.7);
            band * env * 0.5
        })
        .collect()
}

/// MC brush — short scratchy bursts: band-limited noise with a rising-falling
/// envelope and a few bright transients, much drier than `noise_burst`.
fn scratch_noise(duration: f32, cutoff: f32) -> Vec<f32> {
    let n = (SAMPLE_RATE as f32 * duration) as usize;
    let mut seed: u64 = 777;
    let rc = 1.0 / (2.0 * std::f32::consts::PI * cutoff);
    let dt = 1.0 / SAMPLE_RATE as f32;
    let alpha = dt / (rc + dt);
    let mut prev = 0.0_f32;
    (0..n)
        .map(|i| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let raw = ((seed >> 33) as f32 / u32::MAX as f32) * 2.0 - 1.0;
            prev = prev + alpha * (raw - prev);
            let t = i as f32 / n as f32;
            // Sharp attack, fast decay — a bristle scrape.
            let env = (1.0 - t) * (1.0 - t) * (1.0 + t * 2.0);
            prev * env * 0.55
        })
        .collect()
}

/// MC decorated-pot insert — hollow ceramic clack (short damped sine partials).
fn pot_clack(duration: f32, freq: f32) -> Vec<f32> {
    let n = (SAMPLE_RATE as f32 * duration) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let env = (-t * 28.0).exp() * (1.0 - t / duration).max(0.0);
            let v = (t * freq * 2.0 * std::f32::consts::PI).sin()
                + (t * freq * 2.7 * 2.0 * std::f32::consts::PI).sin() * 0.4;
            v * env * 0.5
        })
        .collect()
}

fn filtered_noise_loop(duration: f32, cutoff: f32) -> Vec<f32> {
    let n = (SAMPLE_RATE as f32 * duration) as usize;
    let mut seed: u64 = 98765;
    let rc = 1.0 / (2.0 * std::f32::consts::PI * cutoff);
    let dt = 1.0 / SAMPLE_RATE as f32;
    let alpha = dt / (rc + dt);
    let mut prev = 0.0_f32;
    (0..n)
        .map(|_| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let raw = ((seed >> 33) as f32 / u32::MAX as f32) * 2.0 - 1.0;
            prev = prev + alpha * (raw - prev);
            prev * 0.15
        })
        .collect()
}

fn piano_melody() -> Vec<f32> {
    // Simple C major arpeggio sequence (C4 E4 G4 C5) with decay envelopes.
    let notes = [261.63, 329.63, 392.0, 523.25, 392.0, 329.63];
    let note_dur = 0.5_f32;
    let total = note_dur * notes.len() as f32;
    let n = (SAMPLE_RATE as f32 * total) as usize;
    let mut samples = vec![0.0_f32; n];
    for (idx, &freq) in notes.iter().enumerate() {
        let start = (idx as f32 * note_dur * SAMPLE_RATE as f32) as usize;
        let note_n = (note_dur * SAMPLE_RATE as f32) as usize;
        for i in 0..note_n {
            if start + i >= n {
                break;
            }
            let t = i as f32 / SAMPLE_RATE as f32;
            let env = (-t * 4.0).exp();
            samples[start + i] += (t * freq * 2.0 * std::f32::consts::PI).sin() * env * 0.25;
        }
    }
    samples
}

fn encode_wav(samples: &[f32]) -> Vec<u8> {
    let data_len = samples.len() * 2;
    let file_len = 36 + data_len;
    let mut buf = Vec::with_capacity(44 + data_len);

    // RIFF header
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(file_len as u32).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    // fmt chunk
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16_u32.to_le_bytes());
    buf.extend_from_slice(&1_u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1_u16.to_le_bytes()); // mono
    buf.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    buf.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    buf.extend_from_slice(&2_u16.to_le_bytes()); // block align
    buf.extend_from_slice(&16_u16.to_le_bytes()); // bits per sample
    // data chunk
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&(data_len as u32).to_le_bytes());
    for &s in samples {
        let clamped = s.clamp(-1.0, 1.0);
        let pcm = (clamped * 32767.0) as i16;
        buf.extend_from_slice(&pcm.to_le_bytes());
    }
    buf
}
