use crate::source::SoundSource;
use std::collections::HashMap;

/// A single playable sound entry with volume/pitch variance.
#[derive(Clone)]
pub struct SoundEntry {
    pub wav_data: Vec<u8>,
    pub volume: f32,
    pub pitch: f32,
    pub weight: u32,
}

/// MC SoundManager equivalent — maps SoundEvent to weighted sound alternatives.
pub struct SoundRegistry {
    entries: HashMap<crate::sounds::SoundEvent, Vec<SoundEntry>>,
}

impl SoundRegistry {
    pub fn new() -> Self {
        let mut entries: HashMap<crate::sounds::SoundEvent, Vec<SoundEntry>> = HashMap::new();
        for event in crate::sounds::SoundEvent::ALL {
            let wav = crate::sounds::generate_wav(event);
            entries.insert(
                event,
                vec![SoundEntry {
                    wav_data: wav,
                    volume: 1.0,
                    pitch: 1.0,
                    weight: 1,
                }],
            );
        }
        Self { entries }
    }

    /// Pick a random entry (weighted) for the given event.
    pub fn pick(&self, event: crate::sounds::SoundEvent, rng: &mut impl FnMut() -> f32) -> Option<&SoundEntry> {
        let list = self.entries.get(&event)?;
        let total: u32 = list.iter().map(|e| e.weight).sum();
        let mut roll = (rng() * total as f32) as u32;
        for entry in list {
            if roll < entry.weight {
                return Some(entry);
            }
            roll -= entry.weight;
        }
        list.last()
    }

    /// MC `SoundSource` for an event (the category whose options slider and
    /// `/playsound <source>` channel govern it). Mirrors how vanilla callers
    /// pick the source when playing each sound (e.g. `SoundSource.BLOCKS` for
    /// block sounds, `SoundSource.PLAYERS` for player sounds).
    pub fn category_of(event: crate::sounds::SoundEvent) -> SoundSource {
        use crate::sounds::SoundEvent::*;
        match event {
            BlockBreak | BlockPlace | BlockStep | Explosion
            | RespawnAnchorCharge | RespawnAnchorSetSpawn
            | BellRing | BellResonate => SoundSource::Blocks,
            PlayerHurt | PlayerDeath => SoundSource::Players,
            EntityHurt | EntityDeath => SoundSource::Hostile,
            AmbientRain | Thunder => SoundSource::Weather,
            UiClick => SoundSource::Ui,
            MusicGame => SoundSource::Music,
            RaidHorn => SoundSource::Hostile,
            Splash | BowShoot | Teleport | ItemUse => SoundSource::Players,
            // MC BrushItem plays `item.brush.brushing.*` with SoundSource.BLOCKS,
            // and the cartography table plays its take-result with BLOCKS too.
            BrushGeneric | BrushSand | BrushGravel => SoundSource::Blocks,
            DecoratedPotInsert | DecoratedPotInsertFail => SoundSource::Blocks,
            CartographyTableTakeResult => SoundSource::Blocks,
            // MC `item.book.put` / `item.book.page_turn` are BLOCKS-source
            // on the lectern (LecternBlock plays them via `playSound` with
            // SoundSource.BLOCKS).
            BookPut | BookPageTurn => SoundSource::Blocks,
        }
    }
}
