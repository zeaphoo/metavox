use crate::registry::SoundRegistry;
use crate::sound_defs::{load_from_asset_dir, SoundDefinition, SoundSampleRef};
use crate::sounds::{builtin_for_mc_id, SoundEvent};
use crate::source::SoundSource;
use rodio::{OutputStream, OutputStreamHandle, Sample, Sink, Source};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;

const MAX_VOICES: usize = 64;
/// MC SoundEngine underwater approximation: all sounds play at half gain when
/// the listener's camera is in water (the real client low-passes the audio
/// stream instead; halving the master gain is the documented approximation).
const UNDERWATER_GAIN: f32 = 0.5;

/// MC SoundEngine equivalent — manages playback with 3D positional audio.
pub struct AudioEngine {
    _stream: OutputStream,
    handle: OutputStreamHandle,
    registry: SoundRegistry,
    /// Per-category gains (`/playsound <source>`, options sliders).
    volumes: HashMap<SoundSource, f32>,
    /// Sound events loaded from `assets/minecraft/sounds.json` (1837 events
    /// in 1.21.11) with their weighted sample lists and subtitles.
    sound_defs: HashMap<String, SoundDefinition>,
    /// Loaded sample bytes keyed by file name (`dig/stone1` → bytes).
    samples: HashMap<String, Vec<u8>>,
    listener_pos: [f32; 3],
    listener_forward: [f32; 3],
    underwater: bool,
    rng_state: u64,
    next_id: u32,
    active_sinks: Vec<(u32, ActiveSound)>,
    looping_sinks: Vec<(u32, Sink)>,
}

impl AudioEngine {
    pub fn new() -> Option<Self> {
        let (stream, handle) = OutputStream::try_default().ok()?;
        let mut volumes = HashMap::new();
        for src in SoundSource::ALL {
            volumes.insert(src, 1.0);
        }
        let mut engine = Self {
            _stream: stream,
            handle,
            registry: SoundRegistry::new(),
            volumes,
            sound_defs: HashMap::new(),
            samples: HashMap::new(),
            listener_pos: [0.0; 3],
            listener_forward: [0.0, 0.0, -1.0],
            underwater: false,
            rng_state: 42,
            next_id: 0,
            active_sinks: Vec::with_capacity(MAX_VOICES),
            looping_sinks: Vec::new(),
        };
        engine.load_asset_sounds();
        Some(engine)
    }

    /// Try to load `sounds.json` + `lang/en_us.json` + referenced sample
    /// files from the vanilla asset dir (same discovery as `metavox-data`:
    /// `$METAVOX_ASSETS`, then the workspace `.links/...` extraction, then a
    /// CWD-relative path). When `sounds.json` is absent the engine keeps the
    /// 29 builtin events and the full 1837-id registry (definitions and
    /// samples are simply empty, so `play_id` falls back to builtin sounds).
    fn load_asset_sounds(&mut self) {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(dir) = std::env::var("METAVOX_ASSETS") {
            candidates.push(PathBuf::from(dir));
        }
        candidates.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../.links/minecraft_client_1.21.11/assets/minecraft"),
        );
        candidates.push(PathBuf::from("../.links/minecraft_client_1.21.11/assets/minecraft"));
        for dir in candidates {
            let loaded = load_from_asset_dir(&dir);
            if !loaded.is_empty() {
                self.sound_defs = loaded.definitions;
                self.samples = loaded.samples;
                break;
            }
        }
    }

    /// Number of sound events loaded from assets (0 when the asset dir has no
    /// sounds.json; 1837 for vanilla 1.21.11).
    pub fn asset_event_count(&self) -> usize {
        self.sound_defs.len()
    }

    /// Number of sample files loaded from assets (0 without the sound pack).
    pub fn asset_sample_count(&self) -> usize {
        self.samples.len()
    }

    /// Resolved subtitle text for a registered event id, if any.
    pub fn subtitle_for_id(&self, id: &str) -> Option<&str> {
        let id = id.strip_prefix("minecraft:").unwrap_or(id);
        self.sound_defs.get(id).and_then(|d| d.subtitle.as_deref())
    }

    fn next_float(&mut self) -> f32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1);
        (self.rng_state >> 33) as f32 / u32::MAX as f32
    }

    /// MC SoundEngine.setCategoryVolume — set volume for a category [0,1].
    pub fn set_category_volume(&mut self, source: SoundSource, vol: f32) {
        self.volumes.insert(source, vol.clamp(0.0, 1.0));
    }

    /// MC SoundEngine.updateSource — update listener position and orientation
    /// each frame (`forward` is the camera's normalized look vector).
    pub fn set_listener(&mut self, pos: [f32; 3], forward: [f32; 3]) {
        self.listener_pos = pos;
        let len = (forward[0] * forward[0] + forward[1] * forward[1] + forward[2] * forward[2])
            .sqrt()
            .max(1e-6);
        self.listener_forward = [forward[0] / len, forward[1] / len, forward[2] / len];
        // MC `SoundEngine.updateSource` re-applies distance attenuation every
        // frame; volumes of already-playing sounds follow the listener.
        for (_, a) in &self.active_sinks {
            let vol = match a.pos {
                Some(p) => self.attenuation(a.base_vol, p),
                None => a.base_vol,
            };
            a.sink.set_volume(vol);
        }
    }

    /// Underwater state of the listener (MC: sound is low-passed while the
    /// camera is in water; we approximate with a 0.5× master gain).
    pub fn set_underwater(&mut self, underwater: bool) {
        self.underwater = underwater;
    }

    /// Effective master gain, including the underwater muffling factor.
    fn master_gain(&self) -> f32 {
        *self.volumes.get(&SoundSource::Master).unwrap_or(&1.0) * if self.underwater { UNDERWATER_GAIN } else { 1.0 }
    }

    /// Category volume for an event's MC SoundSource.
    fn category_gain(&self, source: SoundSource) -> f32 {
        *self.volumes.get(&source).unwrap_or(&1.0)
    }

    /// MC SoundEngine.play — play a sound event at a world position with
    /// linear distance attenuation (MC `SoundEvent.getRange(volume)`:
    /// `max(volume, 1) * 16` blocks) and L/R panning by horizontal angle
    /// from the listener (MC `SoundEngine.getSource` / OpenAL pan).
    pub fn play(&mut self, event: SoundEvent, pos: [f32; 3], volume: f32, pitch: f32) {
        self.cleanup_finished();

        if self.active_sinks.len() + self.looping_sinks.len() >= MAX_VOICES {
            return;
        }

        let source_cat = SoundRegistry::category_of(event);
        let final_vol = (volume * self.master_gain() * self.category_gain(source_cat)).clamp(0.0, 1.0);
        if final_vol < 0.001 {
            return;
        }

        let rng_val = self.next_float();
        let entry = self.registry.pick(event, &mut || rng_val);
        let Some(entry) = entry else { return };
        let data = entry.wav_data.clone();

        let pan = self.pan_for(pos);
        self.spawn(&data, final_vol, pitch * entry.pitch, entry.volume, pan, Some(pos));
    }

    /// Play a non-positional sound (UI, music). Returns a handle so callers
    /// (e.g. the music manager) can detect when the sound finishes.
    pub fn play_ui(&mut self, event: SoundEvent, volume: f32, pitch: f32) -> Option<PlayHandle> {
        let source_cat = SoundRegistry::category_of(event);
        let final_vol = (volume * self.master_gain() * self.category_gain(source_cat)).clamp(0.0, 1.0);
        if final_vol < 0.001 {
            return None;
        }
        let rng_val = self.next_float();
        let entry = self.registry.pick(event, &mut || rng_val)?;
        let data = entry.wav_data.clone();
        self.spawn(&data, final_vol, pitch * entry.pitch, entry.volume, None, None)
            .map(|id| PlayHandle { id })
    }

    /// Play any registered MC sound id (from the full sounds.json registry)
    /// at a world position with an explicit MC SoundSource category. When the
    /// registry has no playable sample for the id (no sound pack loaded), the
    /// curated builtin map is the fallback; unplayable ids are skipped, which
    /// matches MC's behavior for sound events whose assets are missing.
    /// Returns true if a sound actually started.
    pub fn play_id(
        &mut self,
        id: &str,
        source: SoundSource,
        pos: [f32; 3],
        volume: f32,
        pitch: f32,
    ) -> bool {
        let id = id.strip_prefix("minecraft:").unwrap_or(id);
        let final_vol = (volume * self.master_gain() * self.category_gain(source)).clamp(0.0, 1.0);
        if final_vol < 0.001 {
            return false;
        }
        // 1) Exact registry match with loaded sample bytes.
        let roll = self.next_float();
        let picked = self
            .sound_defs
            .get(id)
            .and_then(|def| self.pick_available(def, roll));
        if let Some((data, entry_vol_r, entry_pitch_r)) = picked {
            let entry_vol = Self::sample_range(entry_vol_r, self.next_float());
            let entry_pitch = Self::sample_range(entry_pitch_r, self.next_float());
            let pan = self.pan_for(pos);
            return self.spawn(&data, final_vol, pitch * entry_pitch, entry_vol, pan, Some(pos)).is_some();
        }
        // 2) Fall back to the curated builtin mapping.
        if let Some(event) = builtin_for_mc_id(id) {
            let cat = SoundRegistry::category_of(event);
            let vol = (volume * self.master_gain() * self.category_gain(cat)).clamp(0.0, 1.0);
            if vol < 0.001 {
                return false;
            }
            let rng_val = self.next_float();
            if let Some(entry) = self.registry.pick(event, &mut || rng_val) {
                let data = entry.wav_data.clone();
                let pan = self.pan_for(pos);
                return self.spawn(&data, vol, pitch * entry.pitch, entry.volume, pan, Some(pos)).is_some();
            }
        }
        false
    }

    /// Play a registered music track non-positionally (MC `MusicManager`
    /// plays `SimpleSoundInstance.forMusic` at the listener). Returns a
    /// handle that turns inactive when the track finishes.
    pub fn play_track(&mut self, id: &str, volume: f32) -> Option<PlayHandle> {
        let id = id.strip_prefix("minecraft:").unwrap_or(id);
        let final_vol = (volume * self.master_gain() * self.category_gain(SoundSource::Music))
            .clamp(0.0, 1.0);
        if final_vol < 0.001 {
            return None;
        }
        let roll = self.next_float();
        let picked = self
            .sound_defs
            .get(id)
            .and_then(|def| self.pick_available(def, roll));
        if let Some((data, entry_vol_r, entry_pitch_r)) = picked {
            let entry_vol = Self::sample_range(entry_vol_r, self.next_float());
            let entry_pitch = Self::sample_range(entry_pitch_r, self.next_float());
            return self
                .spawn(&data, final_vol, entry_pitch, entry_vol, None, None)
                .map(|id| PlayHandle { id });
        }
        if let Some(event) = builtin_for_mc_id(id) {
            let rng_val = self.next_float();
            if let Some(entry) = self.registry.pick(event, &mut || rng_val) {
                let data = entry.wav_data.clone();
                return self
                    .spawn(&data, final_vol, entry.pitch, entry.volume, None, None)
                    .map(|id| PlayHandle { id });
            }
        }
        None
    }

    /// True while the one-shot sound behind `handle` is still playing
    /// (MC `SoundManager.isActive` — the music manager uses this to know
    /// when a track has finished).
    pub fn is_active(&self, handle: PlayHandle) -> bool {
        self.active_sinks.iter().any(|(id, a)| *id == handle.id && !a.sink.empty())
            || self.looping_sinks.iter().any(|(id, _)| *id == handle.id)
    }

    /// Stop a one-shot sound early.
    pub fn stop(&mut self, handle: PlayHandle) {
        if let Some(idx) = self.active_sinks.iter().position(|(id, _)| *id == handle.id) {
            self.active_sinks[idx].1.sink.stop();
            self.active_sinks.swap_remove(idx);
        }
    }

    /// Play looping ambient sound, returns a handle to stop it later.
    pub fn play_looping(&mut self, event: SoundEvent, volume: f32) -> Option<LoopingHandle> {
        let cat = SoundRegistry::category_of(event);
        self.play_looping_with_source(event, cat, volume)
    }

    /// Play a looping sound with an explicit MC SoundSource category.
    pub fn play_looping_with_source(
        &mut self,
        event: SoundEvent,
        source: SoundSource,
        volume: f32,
    ) -> Option<LoopingHandle> {
        let final_vol = (volume * self.master_gain() * self.category_gain(source)).clamp(0.0, 1.0);
        if final_vol < 0.001 {
            return None;
        }
        let rng_val = self.next_float();
        let entry = self.registry.pick(event, &mut || rng_val)?;
        let data = entry.wav_data.clone();
        self.spawn_looping(&data, final_vol, entry.volume)
    }

    /// Play a registered sound id as a loop (registry sample if loaded,
    /// builtin fallback otherwise), with an explicit category.
    pub fn play_looping_id(
        &mut self,
        id: &str,
        source: SoundSource,
        volume: f32,
    ) -> Option<LoopingHandle> {
        let id = id.strip_prefix("minecraft:").unwrap_or(id);
        let final_vol = (volume * self.master_gain() * self.category_gain(source)).clamp(0.0, 1.0);
        if final_vol < 0.001 {
            return None;
        }
        let roll = self.next_float();
        let picked = self
            .sound_defs
            .get(id)
            .and_then(|def| self.pick_available(def, roll));
        if let Some((data, entry_vol_r, _)) = picked {
            let entry_vol = Self::sample_range(entry_vol_r, self.next_float());
            return self.spawn_looping(&data, final_vol, entry_vol);
        }
        if let Some(event) = builtin_for_mc_id(id) {
            let rng_val = self.next_float();
            if let Some(entry) = self.registry.pick(event, &mut || rng_val) {
                let data = entry.wav_data.clone();
                return self.spawn_looping(&data, final_vol, entry.volume);
            }
        }
        None
    }

    /// Stop a looping sound by handle.
    pub fn stop_looping(&mut self, handle: LoopingHandle) {
        if let Some(idx) = self.looping_sinks.iter().position(|(id, _)| *id == handle.id) {
            self.looping_sinks[idx].1.stop();
            self.looping_sinks.swap_remove(idx);
        }
    }

    // ── internals ────────────────────────────────────────────────────────

    /// Weighted pick among the definition's samples that have loaded bytes.
    /// `roll` is a pre-drawn [0,1) value so this needs no `&mut self`. Returns
    /// the volume/pitch *ranges* (MC `SampledFloat`); the caller draws a value
    /// from each range per playback, exactly like MC `Sound.getVolume` /
    /// `Sound.getPitch` sample a `RandomSource`.
    fn pick_available(&self, def: &SoundDefinition, roll: f32) -> Option<(Vec<u8>, (f32, f32), (f32, f32))> {
        let avail: Vec<&SoundSampleRef> = def
            .sounds
            .iter()
            .filter(|s| self.samples.contains_key(&s.name))
            .collect();
        if avail.is_empty() {
            return None;
        }
        let total: u32 = avail.iter().map(|s| s.weight.max(1)).sum();
        let mut r = roll * total as f32;
        for s in &avail {
            if r < s.weight.max(1) as f32 {
                return Some((self.samples.get(&s.name)?.clone(), s.volume, s.pitch));
            }
            r -= s.weight.max(1) as f32;
        }
        let s = avail.last()?;
        Some((self.samples.get(&s.name)?.clone(), s.volume, s.pitch))
    }

    /// Draw a value from an MC `SampledFloat` range with a [0,1) roll.
    fn sample_range(r: (f32, f32), roll: f32) -> f32 {
        r.0 + roll * (r.1 - r.0)
    }

    /// MC `SoundEngine.getSource` L/R pan gains for `pos` relative to the
    /// listener: lateral offset by horizontal angle from the view direction,
    /// constant-power pair (equal loudness when centered).
    fn pan_for(&self, pos: [f32; 3]) -> Option<(f32, f32)> {
        let dx = pos[0] - self.listener_pos[0];
        let dz = pos[2] - self.listener_pos[2];
        // Right = forward × up (y-up, right-handed).
        let rx = -self.listener_forward[2];
        let rz = self.listener_forward[0];
        let lateral = dx * rx + dz * rz;
        let ahead = dx * self.listener_forward[0] + dz * self.listener_forward[2];
        let horiz = (lateral * lateral + ahead * ahead).sqrt();
        if horiz < 1e-4 {
            return Some((0.7071, 0.7071));
        }
        let angle = lateral.atan2(ahead).sin().clamp(-1.0, 1.0);
        let theta = (angle + 1.0) * std::f32::consts::FRAC_PI_4;
        Some((theta.cos(), theta.sin()))
    }

    /// Spawn a one-shot sink. `pan` is applied only when the decoded stream
    /// is mono (all builtin WAVs are; stereo ogg files play without pan).
    fn spawn(
        &mut self,
        data: &[u8],
        final_vol: f32,
        pitch: f32,
        entry_vol: f32,
        pan: Option<(f32, f32)>,
        pos: Option<[f32; 3]>,
    ) -> Option<u32> {
        self.cleanup_finished();
        if self.active_sinks.len() + self.looping_sinks.len() >= MAX_VOICES {
            return None;
        }
        let cursor = Cursor::new(data.to_vec());
        let decoder = rodio::Decoder::new(cursor).ok()?;
        let sink = Sink::try_new(&self.handle).ok()?;
        let base_vol = (final_vol * entry_vol).clamp(0.0, 1.0);
        // MC linear distance attenuation applied at spawn and re-applied each
        // `set_listener` (gain = 1 - d/range).
        let vol = match pos {
            Some(p) => self.attenuation(base_vol, p),
            None => base_vol,
        };
        sink.set_volume(vol);
        let final_pitch = pitch.clamp(0.5, 2.0);
        sink.set_speed(final_pitch);
        match pan {
            Some((l, r)) if decoder.channels() == 1 => {
                sink.append(PannedSource::new(decoder, l, r));
            }
            _ => sink.append(decoder),
        }
        let id = self.next_id;
        self.next_id += 1;
        self.active_sinks.push((
            id,
            ActiveSound {
                sink,
                pos,
                base_vol,
                range: ATTENUATION_DISTANCE * final_vol.max(1.0),
            },
        ));
        Some(id)
    }

    /// MC OpenAL linear attenuation: gain = base * (1 - distance/range),
    /// clipped to 0 past the range.
    fn attenuation(&self, base: f32, pos: [f32; 3]) -> f32 {
        let dx = pos[0] - self.listener_pos[0];
        let dy = pos[1] - self.listener_pos[1];
        let dz = pos[2] - self.listener_pos[2];
        let d = (dx * dx + dy * dy + dz * dz).sqrt();
        (base * (1.0 - d / ATTENUATION_DISTANCE)).clamp(0.0, 1.0)
    }

    fn spawn_looping(&mut self, data: &[u8], final_vol: f32, entry_vol: f32) -> Option<LoopingHandle> {
        let cursor = Cursor::new(data.to_vec());
        let decoder = rodio::Decoder::new(cursor).ok()?;
        let sink = Sink::try_new(&self.handle).ok()?;
        sink.set_volume((final_vol * entry_vol).clamp(0.0, 1.0));
        sink.append(decoder.repeat_infinite());
        let id = self.next_id;
        self.next_id += 1;
        self.looping_sinks.push((id, sink));
        Some(LoopingHandle { id })
    }

    fn cleanup_finished(&mut self) {
        self.active_sinks.retain(|(_, a)| !a.sink.empty());
    }
}

/// A playing one-shot sound. The world position and base volume are kept so
/// `set_listener` can re-apply MC's linear distance attenuation
/// (`SoundEngine.updateSource` → OpenAL `AL_LINEAR_DISTANCE`: gain = 1 - d/r,
/// clipped to 0 at distance r) as the listener moves — the old code computed
/// the volume once at spawn, so every sound played equally loud regardless of
/// distance and never faded while approaching/receding.
struct ActiveSound {
    sink: Sink,
    pos: Option<[f32; 3]>,
    base_vol: f32,
    range: f32,
}

/// MC `SoundEvent.getRange(volume)`: `max(volume, 1) * attenuationDistance`,
/// with the vanilla attenuation distance of 16 blocks.
const ATTENUATION_DISTANCE: f32 = 16.0;

/// Handle to a one-shot sound (used to detect completion, MC `isActive`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayHandle {
    id: u32,
}

#[derive(Clone, Copy)]
pub struct LoopingHandle {
    id: u32,
}

/// Converts a mono source into a stereo source with constant-power L/R gains
/// (the MC `SoundEngine.getSource` / OpenAL directional pan). Sources that are
/// already stereo are played unmodified by the engine.
struct PannedSource<S, T> {
    inner: S,
    left_gain: f32,
    right_gain: f32,
    /// One pending input sample awaiting its right-channel output. Each input
    /// sample must produce a full L/R *frame* (two output samples) to match
    /// `channels() == 2` — the previous implementation emitted only one sample
    /// per input (alternating gains), so the rodio mixer interleaved *adjacent
    /// input samples* into one frame: playback ran at half speed with the left
    /// and right channels carrying different samples → every 3D sound (block
    /// breaking, footsteps, entities) came out as noise.
    pending: Option<T>,
    emit_right: bool,
}

impl<S, T> PannedSource<S, T> {
    fn new(inner: S, left_gain: f32, right_gain: f32) -> Self {
        Self {
            inner,
            left_gain,
            right_gain,
            pending: None,
            emit_right: false,
        }
    }
}

impl<S, T> Iterator for PannedSource<S, T>
where
    S: Source<Item = T>,
    T: Sample,
{
    type Item = T;

    fn next(&mut self) -> Option<T> {
        if self.emit_right {
            self.emit_right = false;
            let sample = self.pending.take()?;
            return Some(sample.amplify(self.right_gain));
        }
        let sample = self.inner.next()?;
        self.pending = Some(sample);
        self.emit_right = true;
        Some(sample.amplify(self.left_gain))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let (l, h) = self.inner.size_hint();
        (l.saturating_mul(2), h.map(|h| h.saturating_mul(2)))
    }
}

impl<S, T> Source for PannedSource<S, T>
where
    S: Source<Item = T>,
    T: Sample,
{
    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }

    fn channels(&self) -> u16 {
        2
    }

    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<std::time::Duration> {
        self.inner.total_duration()
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    /// Each mono input sample must produce a full L/R frame: two output
    /// samples (left = sample * left_gain, right = sample * right_gain).
    /// The old implementation emitted one sample per input (alternating
    /// gains), so the mixer interleaved adjacent input samples into one
    /// frame — half-speed, channels-swapped playback that sounded like noise.
    #[test]
    fn panned_source_emits_full_lr_frames() {
        let src = SamplesBuffer::new(1, 44100, vec![1.0f32, 2.0, 3.0, 4.0]);
        let mut ps = PannedSource::new(src, 0.5, 0.25);
        let out: Vec<f32> = ps.by_ref().collect();
        assert_eq!(out.len(), 8, "4 mono samples must become 8 stereo samples");
        let samples = [1.0f32, 2.0, 3.0, 4.0];
        for i in 0..4 {
            assert!((out[i * 2] - samples[i] * 0.5).abs() < 1e-5, "frame {i} left");
            assert!((out[i * 2 + 1] - samples[i] * 0.25).abs() < 1e-5, "frame {i} right");
        }
    }

    /// The channel count must match the emitted frame size (2 samples/frame).
    #[test]
    fn panned_source_reports_two_channels() {
        let src = SamplesBuffer::new(1, 44100, vec![1.0f32, 2.0, 3.0]);
        let ps = PannedSource::new(src, 0.5, 0.5);
        assert_eq!(ps.channels(), 2);
    }
}
