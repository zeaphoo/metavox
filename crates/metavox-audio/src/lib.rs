pub mod ambient;
pub mod engine;
pub mod json;
pub mod mc_sound_ids;
pub mod music;
pub mod registry;
pub mod sound_defs;
pub mod sounds;
pub mod source;

pub use ambient::{AmbientContext, AmbientSoundManager};
pub use engine::{AudioEngine, LoopingHandle, PlayHandle};
pub use mc_sound_ids::{is_registered, ALL_SOUND_IDS};
pub use music::{MusicContext, MusicManager, MusicSituation};
pub use registry::SoundRegistry;
pub use sound_defs::{SoundDefinition, SoundSampleRef};
pub use sounds::{builtin_for_mc_id, SoundEvent};
pub use source::SoundSource;

/// How a `/playsound` id resolves to something the engine can play.
///
/// The full vanilla registry (all 1837 ids) wins on an exact match — the
/// engine plays the id through [`AudioEngine::play_id`] (weighted asset
/// selection, falling back to the curated builtin map). Ids outside the
/// registry fall back to the curated builtin [`SoundEvent`] mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayableSound {
    /// One of the engine's 29 builtin events.
    Builtin(SoundEvent),
    /// An exact id from the vanilla sound registry (e.g. `entity.villager.ambient`).
    Registered(String),
}
