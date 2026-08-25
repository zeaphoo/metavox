//! Minimal data fixer framework — mirrors MC's `DataFixer` / `DataFixerUpper`.
//!
//! MC upgrades old save formats through a chain of named `Fix`es keyed by
//! `data_version`. This engine's save format is NBT (`crate::nbt::NbtTag`,
//! which has no serde impl), so fixes operate directly on the NBT
//! `NbtCompound` tree instead of MC's `Dynamic<NbtOps>` JSON bridge.

use crate::nbt::{NbtCompound, NbtTag};

/// A single named schema upgrade, applied when the data's version is `from`.
/// Mirrors MC `DataFix` (`addFix(versionKey, rules, name)`).
pub struct Fix {
    /// Data version this fix upgrades from.
    pub from: i32,
    /// Data version this fix upgrades to.
    pub to: i32,
    /// MC-style fix name, e.g. `"block_state_id_remap"`.
    pub name: String,
    /// The rewrite, operating on the root NBT compound (the `level.dat` root
    /// with the `Data` tag). `Send + Sync` so the fixer can be shared.
    apply: Box<dyn Fn(&mut NbtCompound) + Send + Sync>,
}

impl std::fmt::Debug for Fix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fix")
            .field("from", &self.from)
            .field("to", &self.to)
            .field("name", &self.name)
            .finish()
    }
}

/// Schema version ladder — MC `DataFixerUpper` (subset).
pub struct DataFixer {
    /// The engine's current data version (MC `SharedConstants.getCurrentVersion()`
    /// → the `DataVersion` tag the engine writes).
    current_version: i32,
    fixes: Vec<Fix>,
}

impl Default for DataFixer {
    fn default() -> Self {
        Self::new()
    }
}

impl DataFixer {
    pub fn new() -> Self {
        Self {
            current_version: crate::anvil::DATA_VERSION,
            fixes: Vec::new(),
        }
    }

    /// MC `DataFixerUpper.register` — add a fix to the ladder.
    pub fn register(&mut self, fix: Fix) {
        self.fixes.push(fix);
    }

    /// The engine's current data version.
    pub fn current_version(&self) -> i32 {
        self.current_version
    }

    /// MC `DataFixer.update` — chain every fix whose `from` matches the
    /// data's current version until the data is current. Returns the new
    /// version. Unknown/absent versions are treated as 0 (MC's
    /// `DataFixTypes` default `UNKNOWN → VERSION_0`).
    pub fn fix(&self, from_version: i32, data: &mut NbtCompound) -> i32 {
        let mut version = if from_version < 0 { 0 } else { from_version };
        // MC applies at most one fix per version step; loop until no
        // registered fix upgrades the current version (safety: fixes must
        // strictly advance the version, so this always terminates).
        loop {
            let next = self
                .fixes
                .iter()
                .filter(|f| f.from == version && f.to > version)
                .min_by_key(|f| f.to);
            match next {
                Some(fix) => {
                    (fix.apply)(data);
                    version = fix.to;
                }
                None => break,
            }
        }
        version
    }
}

// ── Helpers over the engine's level.dat NBT layout ─────────────────────────

/// Read `Data.DataVersion` from a level.dat NBT root (0 when missing — the
/// engine's oldest saves predate the tag, like MC's first versions).
pub fn data_version(root: &NbtCompound) -> i32 {
    root.get("Data")
        .and_then(|d| d.as_compound())
        .and_then(|d| d.get("DataVersion"))
        .and_then(|t| t.as_int())
        .unwrap_or(0)
}

fn data_mut<'a>(root: &'a mut NbtCompound) -> &'a mut NbtCompound {
    root.entry("Data".to_string())
        .or_insert_with(|| NbtTag::Compound(NbtCompound::new()));
    match root.get_mut("Data") {
        Some(NbtTag::Compound(d)) => d,
        _ => unreachable!("Data tag normalized to compound"),
    }
}

/// The engine's registered save-format fixes — MC `DataFixers` registry
/// (subset covering this engine's level.dat schema changes).
pub fn level_dat_fixer() -> DataFixer {
    let mut df = DataFixer::new();

    // Fix 0→1 `seed_relocate`: pre-1.18-style saves wrote the world seed
    // directly at `Data.seed`; the engine reads it from
    // `Data.WorldGenSettings.seed` (MC `WorldGenSettings` layout).
    df.register(Fix {
        from: 0,
        to: 1,
        name: "seed_relocate".to_string(),
        apply: Box::new(|root| {
            let data = data_mut(root);
            let old_seed = data.remove("seed");
            let wgs = data
                .entry("WorldGenSettings".to_string())
                .or_insert_with(|| NbtTag::Compound(NbtCompound::new()));
            if let NbtTag::Compound(wgs) = wgs {
                if !wgs.contains_key("seed") {
                    if let Some(NbtTag::Long(s)) = old_seed {
                        wgs.insert("seed".to_string(), NbtTag::Long(s));
                    }
                }
            }
        }),
    });

    // Fix 1→2 `game_type_normalize`: MC's `LevelDataFix` family normalizes
    // the `GameType` tag to an int (older saves stored a byte).
    df.register(Fix {
        from: 1,
        to: 2,
        name: "game_type_normalize".to_string(),
        apply: Box::new(|root| {
            let data = data_mut(root);
            let game_type = data.remove("GameType");
            match game_type {
                Some(NbtTag::Byte(b)) => {
                    data.insert("GameType".to_string(), NbtTag::Int(b as i32));
                }
                Some(other) => {
                    data.insert("GameType".to_string(), other);
                }
                None => {}
            }
        }),
    });

    // Fix 2→3 `version_tag_update`: stamp the engine's current data version
    // and the MC-style `Version` compound (Name/Id/Snapshot/Series) so the
    // save reports itself as current — MC `VersionData` sync.
    df.register(Fix {
        from: 2,
        to: 3,
        name: "version_tag_update".to_string(),
        apply: Box::new(|root| {
            let data = data_mut(root);
            data.insert(
                "DataVersion".to_string(),
                NbtTag::Int(crate::anvil::DATA_VERSION),
            );
            let mut version = NbtCompound::new();
            version.insert(
                "Name".to_string(),
                NbtTag::String(crate::anvil::MC_VERSION_NAME.to_string()),
            );
            version.insert("Id".to_string(), NbtTag::Int(crate::anvil::DATA_VERSION));
            version.insert("Snapshot".to_string(), NbtTag::Byte(0));
            version.insert("Series".to_string(), NbtTag::String("main".to_string()));
            data.insert("Version".to_string(), NbtTag::Compound(version));
        }),
    });

    df
}

#[cfg(test)]
mod tests {
    use super::*;

    fn old_root() -> NbtCompound {
        let mut data = NbtCompound::new();
        data.insert("LevelName".into(), NbtTag::String("Old".into()));
        data.insert("seed".into(), NbtTag::Long(1234));
        data.insert("GameType".into(), NbtTag::Byte(1));
        let mut root = NbtCompound::new();
        root.insert("Data".into(), NbtTag::Compound(data));
        root
    }

    #[test]
    fn missing_version_upgrades_to_current() {
        let mut root = old_root();
        let df = level_dat_fixer();
        let v = df.fix(data_version(&root), &mut root);
        assert_eq!(v, 3);
        let data = root["Data"].as_compound().unwrap();
        assert_eq!(data["DataVersion"].as_int().unwrap(), crate::anvil::DATA_VERSION);
        // Seed moved into WorldGenSettings.
        let wgs = data["WorldGenSettings"].as_compound().unwrap();
        assert_eq!(wgs["seed"].as_long().unwrap(), 1234);
        // GameType normalized to int.
        assert_eq!(data["GameType"].as_int().unwrap(), 1);
        let version = data["Version"].as_compound().unwrap();
        assert_eq!(version["Name"].as_string().unwrap(), crate::anvil::MC_VERSION_NAME);
    }

    #[test]
    fn current_saves_are_noops() {
        let root = crate::world::LevelData {
            name: "Cur".into(),
            seed: 7,
            game_mode: crate::world::GameMode::Survival,
            difficulty: crate::world::Difficulty::Normal,
            allow_commands: false,
            last_played: 0,
            version: "0.1.0".into(),
            day_time: 6000.0,
            raining: false,
            thundering: false,
            rain_time: 0,
            thunder_time: 0,
        }
        .to_nbt();
        let df = level_dat_fixer();
        let mut root = root;
        let v = df.fix(data_version(&root), &mut root);
        // Already-current saves report the engine version and change nothing.
        assert_eq!(v, crate::anvil::DATA_VERSION);
        // Modern layout unchanged: seed stays in WorldGenSettings, no `seed` key.
        let data = root["Data"].as_compound().unwrap();
        assert!(!data.contains_key("seed"));
        assert_eq!(data["GameType"].as_int().unwrap(), 0);
    }
}
