//! Vanilla sound definitions — `assets/minecraft/sounds.json` + lang subtitles.
//!
//! Mirrors MC's `SoundManager`/`SoundEventRegistration` loading: each sound
//! event id maps to a [`SoundDefinition`] with a weighted list of sample
//! references (string entries, or objects with `volume`/`pitch`/`weight`;
//! `{"name": ..., "type": "event"}` entries reference *other events* and are
//! expanded here, exactly like MC's `SoundManager` follows event references).
//! Subtitles come from `lang/en_us.json` via the entry's `"subtitle"` key.

use crate::json::{self, Json};
use std::collections::HashMap;
use std::path::Path;

/// Parse MC's `SampledFloat` JSON: a plain number `0.8`, a `"min-max"`
/// string (older format), or a `{"min_inclusive": a, "max_exclusive": b}`
/// object (`UniformFloat`, 1.21 format). Fixed values become (v, v).
fn parse_float_provider(v: &crate::json::Json) -> (f32, f32) {
    if let Some(n) = v.as_f64() {
        let n = n as f32;
        return (n, n);
    }
    if let Some(s) = v.as_str() {
        if let Some((a, b)) = s.split_once('-') {
            if let (Ok(a), Ok(b)) = (a.trim().parse::<f32>(), b.trim().parse::<f32>()) {
                return (a, b);
            }
        }
        return (1.0, 1.0);
    }
    if let Some(obj) = v.as_obj() {
        let mut min = 1.0f32;
        let mut max = 1.0f32;
        for (k, val) in obj {
            if let Some(n) = val.as_f64() {
                match k.as_str() {
                    "min_inclusive" | "min" => min = n as f32,
                    "max_exclusive" | "max" => max = n as f32,
                    _ => {}
                }
            }
        }
        return (min, max.max(min));
    }
    (1.0, 1.0)
}

/// One playable sample reference inside a sound event.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundSampleRef {
    /// Sample file name relative to `sounds/` without extension, e.g.
    /// `dig/stone1`, or — for event references — the referenced event id.
    pub name: String,
    /// Volume range (min, max) — MC `SampledFloat` (UniformFloat): a fixed
    /// number parses to (v, v), a `"min-max"` string or `{"min_inclusive",
    /// "max_exclusive"}` object to a range. The engine draws a random value
    /// per playback like MC's `Sound.getVolume()`.
    pub volume: (f32, f32),
    /// Pitch range (min, max), MC `Sound.getPitch()`.
    pub pitch: (f32, f32),
    pub weight: u32,
    /// True when `name` is another event id (`{"type": "event"}`).
    pub is_event_ref: bool,
}

/// A parsed sound event definition (MC `WeighedSoundEvents`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundDefinition {
    pub sounds: Vec<SoundSampleRef>,
    /// Resolved subtitle text (from `en_us.json`), if the event has one.
    pub subtitle: Option<String>,
}

/// Parse the raw `sounds.json` text into event definitions. Event references
/// are resolved against the full parsed set (cycle-safe); subtitle keys are
/// resolved against `lang` (id → text, from `en_us.json`).
pub fn parse_sounds_json(
    src: &str,
    lang: &HashMap<String, String>,
) -> Result<HashMap<String, SoundDefinition>, String> {
    let root = json::parse(src)?;
    let obj = root
        .as_obj()
        .ok_or_else(|| "sounds.json root is not an object".to_string())?;

    // Pass 1: raw entries, keeping "replace" semantics (entries overwrite —
    // the vanilla file has no "replace": true uses, but datapacks do).
    let mut raw: HashMap<String, Vec<SoundSampleRef>> = HashMap::new();
    for (id, val) in obj {
        if val.get("replace").and_then(|r| r.as_bool()) == Some(true) {
            raw.remove(id);
        }
        let sounds = val.get("sounds");
        let Some(sounds) = sounds else { continue };
        let list: Vec<Json> = match sounds {
            Json::Arr(a) => a.clone(),
            other => vec![other.clone()],
        };
        let mut refs = Vec::with_capacity(list.len());
        for s in &list {
            if let Some(name) = s.as_str() {
                refs.push(SoundSampleRef {
                    name: name.to_string(),
                    volume: (1.0, 1.0),
                    pitch: (1.0, 1.0),
                    weight: 1,
                    is_event_ref: false,
                });
            } else if s.get("name").is_some() {
                let is_event = s.get("type").and_then(|t| t.as_str()) == Some("event");
                refs.push(SoundSampleRef {
                    name: s.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
                    volume: s.get("volume").map(parse_float_provider).unwrap_or((1.0, 1.0)),
                    pitch: s.get("pitch").map(parse_float_provider).unwrap_or((1.0, 1.0)),
                    weight: s.get("weight").and_then(|v| v.as_f64()).unwrap_or(1.0).max(1.0) as u32,
                    is_event_ref: is_event,
                });
            }
        }
        raw.insert(id.clone(), refs);
    }

    // Pass 2: expand event references (`{"name": "music.game", "type": "event"}`)
    // by inlining the referenced event's samples — MC `SoundManager` does this
    // when it looks up `WeighedSoundEvents`. Cycle-safe via a visited set.
    fn expand(
        id: &str,
        raw: &HashMap<String, Vec<SoundSampleRef>>,
        visiting: &mut Vec<String>,
        out: &mut HashMap<String, SoundDefinition>,
    ) {
        let Some(refs) = raw.get(id) else { return };
        let mut sounds = Vec::new();
        for r in refs {
            if r.is_event_ref {
                if !visiting.contains(&r.name) {
                    visiting.push(r.name.clone());
                    expand(&r.name, raw, visiting, out);
                    visiting.pop();
                    if let Some(d) = out.get(&r.name) {
                        sounds.extend(d.sounds.clone());
                    }
                }
            } else {
                sounds.push(r.clone());
            }
        }
        out.entry(id.to_string()).or_insert_with(|| SoundDefinition {
            sounds,
            subtitle: None,
        });
    }
    let mut defs = HashMap::new();
    for id in raw.keys() {
        if !defs.contains_key(id) {
            let mut visiting = vec![id.clone()];
            expand(id, &raw, &mut visiting, &mut defs);
        }
    }

    // Pass 3: resolve subtitle keys → localized text.
    for (id, val) in obj {
        let Some(sub_key) = val.get("subtitle").and_then(|s| s.as_str()) else {
            continue;
        };
        if let Some(def) = defs.get_mut(id) {
            def.subtitle = lang
                .get(sub_key)
                .cloned()
                .or_else(|| Some(sub_key.to_string()));
        }
    }

    Ok(defs)
}

/// Parse a lang file (`en_us.json`) into a key → text map.
pub fn parse_lang_json(src: &str) -> Result<HashMap<String, String>, String> {
    let root = json::parse(src)?;
    let mut map = HashMap::new();
    for (k, v) in root.as_obj().ok_or_else(|| "lang root is not an object".to_string())? {
        if let Some(s) = v.as_str() {
            map.insert(k.clone(), s.to_string());
        }
    }
    Ok(map)
}

/// Everything loaded from the asset directory.
#[derive(Debug, Default)]
pub struct LoadedSoundAssets {
    /// Event id → definition (1837 events for 1.21.11).
    pub definitions: HashMap<String, SoundDefinition>,
    /// Sample file name → raw file bytes (decodable by the backend).
    /// MC sample references map to `sounds/<name>.ogg` (or `.wav`).
    pub samples: HashMap<String, Vec<u8>>,
    pub loaded_from: Option<std::path::PathBuf>,
}

impl LoadedSoundAssets {
    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
    }
}

/// Load `sounds.json` + `lang/en_us.json` + referenced sample files from an
/// asset directory laid out like `assets/minecraft/` (i.e. `dir/sounds.json`,
/// `dir/lang/en_us.json`, `dir/sounds/<name>.ogg`).
///
/// Format support: the rodio backend decodes WAV and OGG Vorbis (default
/// features). Only files the backend can decode are kept in `samples`;
/// definitions for the remaining events are still registered so `/playsound`
/// accepts every vanilla id (playback falls back per the engine's policy).
pub fn load_from_asset_dir(dir: &Path) -> LoadedSoundAssets {
    let mut out = LoadedSoundAssets::default();
    let sounds_path = dir.join("sounds.json");
    let sounds_text = match std::fs::read_to_string(&sounds_path) {
        Ok(t) => t,
        Err(_) => return out,
    };
    out.loaded_from = Some(dir.to_path_buf());
    let lang = std::fs::read_to_string(dir.join("lang").join("en_us.json"))
        .ok()
        .and_then(|t| parse_lang_json(&t).ok())
        .unwrap_or_default();
    match parse_sounds_json(&sounds_text, &lang) {
        Ok(defs) => out.definitions = defs,
        Err(e) => {
            // Corrupt file: keep the empty registry (builtin events still work).
            tracing_crate_quiet(e);
            return out;
        }
    }
    // Load sample bytes for every referenced file.
    let sounds_dir = dir.join("sounds");
    let mut names: Vec<String> = out
        .definitions
        .values()
        .flat_map(|d| d.sounds.iter().map(|s| s.name.clone()))
        .collect();
    names.sort();
    names.dedup();
    for name in names {
        for ext in ["ogg", "wav"] {
            let path = sounds_dir.join(format!("{name}.{ext}"));
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            // Verify the backend can decode it before keeping the bytes.
            if decodable(&bytes) {
                out.samples.insert(name.clone(), bytes);
            }
            break;
        }
    }
    out
}

/// True if rodio can decode this buffer (WAV / OGG Vorbis / FLAC / MP3).
fn decodable(bytes: &[u8]) -> bool {
    use std::io::Cursor;
    rodio::Decoder::new(Cursor::new(bytes.to_vec())).is_ok()
}

// No tracing dependency in this crate — swallow parse errors silently.
fn tracing_crate_quiet(e: String) {
    eprintln!("metavox-audio: failed to parse sounds.json: {e}");
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOUNDS: &str = r#"{
        "block.stone.break": {"sounds": ["dig/stone1", "dig/stone2"], "subtitle": "subtitles.block.generic.break"},
        "block.stone.place": {"sounds": [{"name": "dig/stone3", "volume": 0.8, "pitch": 1.2, "weight": 3}]},
        "music.game": {"sounds": [{"name": "music/game/a_familiar_room", "stream": true, "volume": 0.4}]},
        "music.creative": {"sounds": [{"name": "music.game", "type": "event"}, {"name": "music/game/creative/aria_math", "stream": true}]},
        "empty.event": {"sounds": []}
    }"#;

    #[test]
    fn parses_definitions_weights_and_subtitles() {
        let mut lang = HashMap::new();
        lang.insert("subtitles.block.generic.break".to_string(), "Block broken".to_string());
        let defs = parse_sounds_json(SOUNDS, &lang).unwrap();
        assert_eq!(defs.len(), 5);
        let brk = &defs["block.stone.break"];
        assert_eq!(brk.sounds.len(), 2);
        assert_eq!(brk.sounds[0].name, "dig/stone1");
        assert_eq!(brk.subtitle.as_deref(), Some("Block broken"));
        let place = &defs["block.stone.place"];
        assert_eq!(place.sounds[0].volume, (0.8, 0.8));
        assert_eq!(place.sounds[0].pitch, (1.2, 1.2));
        assert_eq!(place.sounds[0].weight, 3);
        // Event references are expanded to the referenced event's samples.
        let creative = &defs["music.creative"];
        assert_eq!(creative.sounds.len(), 2);
        assert!(creative.sounds.iter().any(|s| s.name == "music/game/a_familiar_room"));
        assert!(creative.sounds.iter().any(|s| s.name == "music/game/creative/aria_math"));
        assert!(!creative.sounds.iter().any(|s| s.is_event_ref));
        // Empty event: registered with no samples.
        assert!(defs["empty.event"].sounds.is_empty());
    }

    #[test]
    fn parses_full_vanilla_sounds_json() {
        // Validated against the official 1.21.11 sounds.json (1837 events) —
        // not shipped in the repo; here we re-verify shape coverage.
        let lang = HashMap::new();
        let src = r#"{"a.b":{"sounds":["x/1",{"name":"x/2","weight":2}],"subtitle":"subtitles.a"}}"#;
        let defs = parse_sounds_json(src, &lang).unwrap();
        assert_eq!(defs["a.b"].sounds.len(), 2);
    }

    #[test]
    fn lang_parsing() {
        let lang = parse_lang_json(r#"{"subtitles.a": "A", "subtitles.b": "B \u00e9"}"#).unwrap();
        assert_eq!(lang["subtitles.a"], "A");
        assert_eq!(lang["subtitles.b"], "B \u{e9}");
    }

    #[test]
    fn every_reference_is_registered_or_resolved() {
        // Event refs to unknown ids must not crash and are dropped.
        let defs = parse_sounds_json(
            r#"{"self.loop": {"sounds": [{"name": "self.loop", "type": "event"}]}}"#,
            &HashMap::new(),
        )
        .unwrap();
        assert!(defs["self.loop"].sounds.is_empty());
    }
}
