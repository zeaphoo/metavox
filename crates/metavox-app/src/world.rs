//! World save/load system.
//!
//! Maps to Minecraft's `LevelSummary`, `LevelStorage`, and save directory structure.

use std::fs;
use std::path::PathBuf;

use metavox_render::chunk::{ChunkColumn, ChunkWorld};
use serde::{Deserialize, Serialize};

/// Game mode variants — matches MC's `GameType` enum.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum GameMode {
    #[default]
    Survival,
    Creative,
    Adventure,
    Spectator,
}

impl GameMode {
    /// Cycle to the next game mode (for debug/UI).
    pub fn next(self) -> Self {
        match self {
            GameMode::Survival => GameMode::Creative,
            GameMode::Creative => GameMode::Adventure,
            GameMode::Adventure => GameMode::Spectator,
            GameMode::Spectator => GameMode::Survival,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            GameMode::Survival => "Survival",
            GameMode::Creative => "Creative",
            GameMode::Adventure => "Adventure",
            GameMode::Spectator => "Spectator",
        }
    }

    /// MC's `GameType.getId()` — used for NBT serialization.
    pub fn id(self) -> i32 {
        match self {
            GameMode::Survival => 0,
            GameMode::Creative => 1,
            GameMode::Adventure => 2,
            GameMode::Spectator => 3,
        }
    }

    /// MC's `GameType.byId()` — parse from NBT.
    pub fn from_id(id: i32) -> Self {
        match id {
            1 => GameMode::Creative,
            2 => GameMode::Adventure,
            3 => GameMode::Spectator,
            _ => GameMode::Survival,
        }
    }

    /// Whether the player can fly (Creative/Spectator).
    pub fn can_fly(self) -> bool {
        matches!(self, GameMode::Creative | GameMode::Spectator)
    }

    /// Whether the player has gravity (Survival/Adventure).
    pub fn has_gravity(self) -> bool {
        matches!(self, GameMode::Survival | GameMode::Adventure)
    }

    /// Whether blocks can be broken/placed (not Spectator).
    pub fn can_interact(self) -> bool {
        !matches!(self, GameMode::Spectator)
    }

    /// Whether blocks are consumed from inventory (Survival only).
    pub fn consumes_blocks(self) -> bool {
        matches!(self, GameMode::Survival)
    }
}

/// Difficulty variants.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Difficulty {
    Peaceful,
    Easy,
    Normal,
    Hard,
}

impl Difficulty {
    pub fn next(self) -> Self {
        match self {
            Difficulty::Peaceful => Difficulty::Easy,
            Difficulty::Easy => Difficulty::Normal,
            Difficulty::Normal => Difficulty::Hard,
            Difficulty::Hard => Difficulty::Peaceful,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Peaceful => "Peaceful",
            Difficulty::Easy => "Easy",
            Difficulty::Normal => "Normal",
            Difficulty::Hard => "Hard",
        }
    }
}

/// Saved world metadata stored in `level.dat`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LevelData {
    pub name: String,
    pub seed: u64,
    pub game_mode: GameMode,
    pub difficulty: Difficulty,
    pub allow_commands: bool,
    pub last_played: u64,
    pub version: String,
    #[serde(default = "default_day_time")]
    pub day_time: f64,
    #[serde(default)]
    pub raining: bool,
    #[serde(default)]
    pub thundering: bool,
    #[serde(default = "default_weather_time")]
    pub rain_time: i32,
    #[serde(default = "default_weather_time")]
    pub thunder_time: i32,
}

fn default_day_time() -> f64 {
    6000.0
}

fn default_weather_time() -> i32 {
    0
}

/// Summary of a saved world, used for the world selection list.
#[derive(Clone, Debug)]
pub struct LevelSummary {
    pub name: String,
    pub seed: u64,
    pub game_mode: GameMode,
    pub last_played: u64,
    pub directory_name: String,
}

// ── NBT level.dat support ───────────────────────────────────────────

impl LevelData {
    pub fn to_nbt(&self) -> crate::nbt::NbtCompound {
        use crate::nbt::NbtTag;
        let mut data = crate::nbt::NbtCompound::new();
        data.insert("LevelName".into(), NbtTag::String(self.name.clone()));
        data.insert("DayTime".into(), NbtTag::Long(self.day_time as i64));
        data.insert("SpawnX".into(), NbtTag::Int(0));
        data.insert("SpawnY".into(), NbtTag::Int(64));
        data.insert("SpawnZ".into(), NbtTag::Int(0));
        data.insert("raining".into(), NbtTag::Byte(self.raining as i8));
        data.insert("thundering".into(), NbtTag::Byte(self.thundering as i8));
        data.insert("rainTime".into(), NbtTag::Int(self.rain_time));
        data.insert("thunderTime".into(), NbtTag::Int(self.thunder_time));
        data.insert("GameType".into(), NbtTag::Int(self.game_mode.id()));
        data.insert(
            "Difficulty".into(),
            NbtTag::Byte(match self.difficulty {
                Difficulty::Peaceful => 0,
                Difficulty::Easy => 1,
                Difficulty::Normal => 2,
                Difficulty::Hard => 3,
            }),
        );
        data.insert("LastPlayed".into(), NbtTag::Long(self.last_played as i64));
        data.insert("version".into(), NbtTag::Int(19133));
        data.insert("DataVersion".into(), NbtTag::Int(crate::anvil::DATA_VERSION));

        let mut version = crate::nbt::NbtCompound::new();
        version.insert("Name".into(), NbtTag::String(crate::anvil::MC_VERSION_NAME.into()));
        version.insert("Id".into(), NbtTag::Int(crate::anvil::DATA_VERSION));
        version.insert("Snapshot".into(), NbtTag::Byte(0));
        version.insert("Series".into(), NbtTag::String("main".into()));
        data.insert("Version".into(), NbtTag::Compound(version));

        // MC 1.21 stores the seed at Data.WorldGenSettings.seed.
        let mut wgs = crate::nbt::NbtCompound::new();
        wgs.insert("seed".into(), NbtTag::Long(self.seed as i64));
        wgs.insert("generate_features".into(), NbtTag::Byte(1));
        wgs.insert("bonus_chest".into(), NbtTag::Byte(0));
        data.insert("WorldGenSettings".into(), NbtTag::Compound(wgs));

        let mut root = crate::nbt::NbtCompound::new();
        root.insert("Data".into(), NbtTag::Compound(data));
        root
    }

    pub fn from_nbt(root: &crate::nbt::NbtCompound) -> Option<Self> {
        let data = root.get("Data")?.as_compound()?;

        let name = data.get("LevelName")?.as_string()?.to_string();
        let seed = data
            .get("WorldGenSettings")
            .and_then(|t| t.as_compound())
            .and_then(|wgs| wgs.get("seed"))
            .and_then(|t| t.as_long())? as u64;
        let day_time = data
            .get("DayTime")
            .and_then(|t| t.as_long())
            .unwrap_or(6000) as f64;
        let raining = data
            .get("raining")
            .and_then(|t| t.as_byte())
            .unwrap_or(0)
            != 0;
        let thundering = data
            .get("thundering")
            .and_then(|t| t.as_byte())
            .unwrap_or(0)
            != 0;
        let rain_time = data.get("rainTime").and_then(|t| t.as_int()).unwrap_or(0);
        let thunder_time = data
            .get("thunderTime")
            .and_then(|t| t.as_int())
            .unwrap_or(0);
        let game_type = data.get("GameType").and_then(|t| t.as_int()).unwrap_or(0);
        let game_mode = GameMode::from_id(game_type);
        let diff_byte = data
            .get("Difficulty")
            .and_then(|t| t.as_byte())
            .unwrap_or(2);
        let difficulty = match diff_byte {
            0 => Difficulty::Peaceful,
            1 => Difficulty::Easy,
            3 => Difficulty::Hard,
            _ => Difficulty::Normal,
        };
        let last_played = data
            .get("LastPlayed")
            .and_then(|t| t.as_long())
            .unwrap_or(0) as u64;

        Some(LevelData {
            name,
            seed,
            game_mode,
            difficulty,
            allow_commands: false,
            last_played,
            version: "0.1.0".to_string(),
            day_time,
            raining,
            thundering,
            rain_time,
            thunder_time,
        })
    }
}

/// Read level.dat: try NBT (GZIP) first, fall back to JSON.
fn read_level_dat(path: &std::path::Path) -> Option<LevelData> {
    let bytes = fs::read(path).ok()?;
    // Try NBT (starts with gzip magic 0x1f 0x8b)
    if bytes.len() > 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        if let Ok((_, mut root)) = crate::nbt::read_nbt_gzip(&bytes) {
            // MC `DataFixerUpper.update`: migrate old save formats to the
            // current data version before reading; rewrite when changed.
            let df = crate::datafixer::level_dat_fixer();
            let before = crate::datafixer::data_version(&root);
            let after = df.fix(before, &mut root);
            if after != before {
                tracing::info!(
                    "Migrated level.dat data version {before} → {after} (data fixer)"
                );
                let _ = write_raw_level_dat(path, &root);
            }
            if let Some(level) = LevelData::from_nbt(&root) {
                return Some(level);
            }
        }
    }
    // Fall back to JSON
    let text = String::from_utf8(bytes).ok()?;
    serde_json::from_str(&text).ok()
}

/// Write an NBT root as GZIP level.dat, atomically replacing any existing
/// file (MC `Util.safeReplaceFile`: current → `level.dat_old`, temp → current).
fn write_raw_level_dat(path: &std::path::Path, root: &crate::nbt::NbtCompound) -> std::io::Result<()> {
    let data = crate::nbt::write_nbt_gzip("", root)?;

    let dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let tmp = dir.join("level.dat_tmp");
    fs::write(&tmp, data)?;
    if path.exists() {
        fs::rename(path, dir.join("level.dat_old"))?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Write level.dat as GZIP NBT, atomically replacing any existing file
/// (MC's `Util.safeReplaceFile`: current → `level.dat_old`, temp → current).
fn write_level_dat(path: &std::path::Path, level: &LevelData) -> std::io::Result<()> {
    let root = level.to_nbt();
    write_raw_level_dat(path, &root)
}

/// Manages world save directories under `~/.metavox/saves/`.
pub struct WorldManager {
    saves_dir: PathBuf,
}

/// The game directory (`~/.metavox`), analogous to MC's `.minecraft`.
pub fn game_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".metavox")
}

fn default_saves_dir() -> PathBuf {
    game_dir().join("saves")
}

impl WorldManager {
    pub fn new() -> Self {
        let saves_dir = default_saves_dir();
        let _ = fs::create_dir_all(&saves_dir);
        Self { saves_dir }
    }

    pub fn with_saves_dir(saves_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&saves_dir);
        Self { saves_dir }
    }

    pub fn saves_dir(&self) -> &std::path::Path {
        &self.saves_dir
    }

    /// MC's `FileUtil.findAvailableName` — returns a directory name that doesn't
    /// collide with existing saves. Appends " (1)", " (2)", etc. on collision.
    pub fn find_available_name(&self, name: &str) -> String {
        let sanitized = sanitize_dir_name(name);
        if !self.saves_dir.join(&sanitized).exists() {
            return sanitized;
        }
        let base = strip_copy_suffix(&sanitized);
        for i in 1u32.. {
            let candidate = format!("{} ({})", base, i);
            if !self.saves_dir.join(&candidate).exists() {
                return candidate;
            }
        }
        unreachable!()
    }

    /// The `region/` directory holding a world's Anvil `.mca` files.
    pub fn region_dir(&self, dir_name: &str) -> PathBuf {
        self.saves_dir.join(dir_name).join("region")
    }

    /// List all saved worlds by scanning the saves directory.
    pub fn list_worlds(&self) -> Vec<LevelSummary> {
        let mut worlds = Vec::new();

        let Ok(entries) = fs::read_dir(&self.saves_dir) else {
            return worlds;
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let level_dat = path.join("level.dat");
            if !level_dat.exists() {
                continue;
            }

            if let Some(level) = read_level_dat(&level_dat) {
                let dir_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                worlds.push(LevelSummary {
                    name: level.name,
                    seed: level.seed,
                    game_mode: level.game_mode,
                    last_played: level.last_played,
                    directory_name: dir_name,
                });
            }
        }

        worlds.sort_by(|a, b| b.last_played.cmp(&a.last_played));
        worlds
    }

    /// Create a new world directory and save metadata.
    pub fn create_world(
        &self,
        name: &str,
        seed: u64,
        game_mode: GameMode,
    ) -> Option<LevelSummary> {
        let dir_name = self.find_available_name(name);

        let world_dir = self.saves_dir.join(&dir_name);
        if let Err(e) = fs::create_dir_all(world_dir.join("region")) {
            tracing::error!("Failed to create world dir: {e}");
            return None;
        }

        let now = current_timestamp();

        let level = LevelData {
            name: name.to_string(),
            seed,
            game_mode,
            difficulty: Difficulty::Normal,
            allow_commands: false,
            last_played: now,
            version: env!("CARGO_PKG_VERSION").to_string(),
            day_time: 6000.0,
            raining: false,
            thundering: false,
            rain_time: 0,
            thunder_time: 0,
        };

        if let Err(e) = write_level_dat(&world_dir.join("level.dat"), &level) {
            tracing::error!("Failed to write level.dat: {e}");
            return None;
        }

        Some(LevelSummary {
            name: name.to_string(),
            seed,
            game_mode,
            last_played: now,
            directory_name: dir_name,
        })
    }

    /// Update the last_played timestamp for a world.
    pub fn touch_world(&self, dir_name: &str) {
        let path = self.saves_dir.join(dir_name).join("level.dat");
        if let Some(mut level) = read_level_dat(&path) {
            level.last_played = current_timestamp();
            let _ = write_level_dat(&path, &level);
        }
    }

    /// Delete a world directory.
    pub fn delete_world(&self, dir_name: &str) -> bool {
        let path = self.saves_dir.join(dir_name);
        if path.exists() {
            fs::remove_dir_all(&path).is_ok()
        } else {
            false
        }
    }

    /// Rename a world: renames the save directory and updates the stored
    /// level name (MC `EditWorldScreen` rename). Fails if the new directory
    /// name collides with an existing save or the directory is missing.
    pub fn rename_world(&self, old: &str, new_name: &str) -> Result<(), String> {
        let new_name = new_name.trim();
        if new_name.is_empty() {
            return Err("World name cannot be empty".into());
        }
        let old_path = self.saves_dir.join(old);
        if !old_path.is_dir() {
            return Err(format!("World '{}' not found", old));
        }
        let sanitized = sanitize_dir_name(new_name);
        if sanitized != old && self.saves_dir.join(&sanitized).exists() {
            return Err(format!("A world named '{}' already exists", sanitized));
        }
        let new_path = self.saves_dir.join(&sanitized);
        fs::rename(&old_path, &new_path)
            .map_err(|e| format!("Failed to rename directory: {e}"))?;

        // Update LevelName inside level.dat (MC `LevelStorage` rename).
        let level_dat = new_path.join("level.dat");
        if let Some(bytes) = fs::read(&level_dat).ok() {
            if let Ok((_, mut root)) = crate::nbt::read_nbt_gzip(&bytes) {
                if let Some(crate::nbt::NbtTag::Compound(data)) = root.get_mut("Data") {
                    data.insert("LevelName".into(), crate::nbt::NbtTag::String(new_name.to_string()));
                    let _ = write_raw_level_dat(&level_dat, &root);
                }
            }
        }
        Ok(())
    }

    /// Save all dirty columns of a chunk world to Anvil region files.
    pub fn save_world(&self, dir_name: &str, world: &ChunkWorld) {
        save_world_to(&self.saves_dir, dir_name, world);
    }

    /// Load all chunk columns for a world from Anvil region files.
    pub fn load_world(&self, dir_name: &str) -> Option<ChunkWorld> {
        let region_dir = self.saves_dir.join(dir_name).join("region");
        if !region_dir.exists() {
            return None;
        }

        let storage = crate::region::RegionFileStorage::new(&region_dir);
        let mut columns = Vec::new();
        for (cx, cz, data) in storage.read_all_chunks() {
            match crate::nbt::read_nbt(&data) {
                Ok((_, nbt)) => match crate::anvil::chunk_from_nbt(&nbt) {
                    Some(col) => columns.push(col),
                    None => tracing::error!("Failed to decode chunk ({}, {})", cx, cz),
                },
                Err(e) => tracing::error!("Failed to parse chunk ({}, {}): {e}", cx, cz),
            }
        }

        if columns.is_empty() {
            None
        } else {
            Some(ChunkWorld::new(columns))
        }
    }
}

fn sanitize_dir_name(name: &str) -> String {
    let s = name
        .to_lowercase()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect::<String>();
    let s = s.trim().to_string();
    if s.is_empty() { "new_world".to_string() } else { s }
}

/// Strip a trailing " (N)" copy suffix if present (MC's COPY_COUNTER_PATTERN).
fn strip_copy_suffix(s: &str) -> &str {
    if let Some(paren) = s.rfind(" (") {
        if s.ends_with(')') {
            let inner = &s[paren + 2..s.len() - 1];
            if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()) {
                return &s[..paren];
            }
        }
    }
    s
}

fn current_timestamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anvil::{SECTION_Y_MAX, SECTION_Y_MIN};
    use metavox_core::block::{BlockId, BlockState};
    use metavox_render::chunk::ChunkSection;

    fn test_level(seed: u64) -> LevelData {
        LevelData {
            name: "Test World".to_string(),
            seed,
            game_mode: GameMode::Survival,
            difficulty: Difficulty::Normal,
            allow_commands: false,
            last_played: 12345,
            version: "0.1.0".to_string(),
            day_time: 6000.0,
            raining: false,
            thundering: false,
            rain_time: 0,
            thunder_time: 0,
        }
    }

    #[test]
    fn level_dat_seed_roundtrip() {
        let level = test_level(0xDEADBEEF);
        let root = level.to_nbt();

        // MC 1.21 layout: DataVersion + Version + WorldGenSettings.seed inside Data.
        let data = root["Data"].as_compound().unwrap();
        assert_eq!(data["DataVersion"].as_int().unwrap(), crate::anvil::DATA_VERSION);
        let version = data["Version"].as_compound().unwrap();
        assert_eq!(version["Name"].as_string().unwrap(), crate::anvil::MC_VERSION_NAME);
        assert_eq!(version["Id"].as_int().unwrap(), crate::anvil::DATA_VERSION);
        let wgs = data["WorldGenSettings"].as_compound().unwrap();
        assert_eq!(wgs["seed"].as_long().unwrap(), 0xDEADBEEF_u64 as i64);

        let back = LevelData::from_nbt(&root).unwrap();
        assert_eq!(back.seed, 0xDEADBEEF);
        assert_eq!(back.name, "Test World");
        assert_eq!(back.game_mode, GameMode::Survival);
    }

    #[test]
    fn level_dat_atomic_write_creates_old() {
        let dir = std::env::temp_dir().join("metavox_test_leveldat");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("level.dat");

        write_level_dat(&path, &test_level(1)).unwrap();
        assert!(path.exists());
        assert!(!dir.join("level.dat_old").exists());

        // Second write moves the first file to level.dat_old.
        write_level_dat(&path, &test_level(2)).unwrap();
        assert!(path.exists());
        assert!(dir.join("level.dat_old").exists());
        assert!(!dir.join("level.dat_tmp").exists());

        // Current file holds the newest seed.
        let bytes = fs::read(&path).unwrap();
        let (_, root) = crate::nbt::read_nbt_gzip(&bytes).unwrap();
        assert_eq!(LevelData::from_nbt(&root).unwrap().seed, 2);

        let _ = fs::remove_dir_all(&dir);
    }

    fn test_column(cx: i32, cz: i32) -> ChunkColumn {
        let mut sections = Vec::new();
        for cy in SECTION_Y_MIN..=SECTION_Y_MAX {
            sections.push(ChunkSection::filled(
                BlockState::AIR,
                [cx * 16, cy * 16, cz * 16],
            ));
        }
        let mut col = ChunkColumn::new(sections, cx, cz);
        col.dirty = true;
        col
    }

    #[test]
    fn anvil_save_load_roundtrip() {
        let saves = std::env::temp_dir().join("metavox_test_saves");
        let _ = fs::remove_dir_all(&saves);
        fs::create_dir_all(&saves).unwrap();
        let mgr = WorldManager { saves_dir: saves.clone() };

        // Build a world with one column containing a stone floor + a diamond.
        let mut col = test_column(2, -3);
        for i in 0..256 {
            col.sections_mut()[4].blocks[i] = BlockState { block_id: BlockId(1), state_data: 0 };
        }
        col.set_block_at(2 * 16 + 5, 70, -3 * 16 + 7, BlockState { block_id: BlockId(65), state_data: 0 });
        let world = ChunkWorld::new(vec![col]);

        mgr.save_world("roundtrip", &world);

        // Region file must exist under region/.
        assert!(saves.join("roundtrip/region").exists());

        let loaded = mgr.load_world("roundtrip").unwrap();
        assert_eq!(loaded.column_count(), 1);
        let lcol = loaded.get_column(2, -3).unwrap();
        assert_eq!(lcol.block_at(2 * 16, 0, -3 * 16).block_id.0, 1);
        assert_eq!(lcol.block_at(2 * 16 + 5, 70, -3 * 16 + 7).block_id.0, 65);
        // All 24 sections rebuilt so edits work anywhere.
        assert_eq!(lcol.sections().len(), 24);

        let _ = fs::remove_dir_all(&saves);
    }

    #[test]
    fn load_world_missing_region_is_none() {
        let saves = std::env::temp_dir().join("metavox_test_saves_empty");
        let _ = fs::remove_dir_all(&saves);
        fs::create_dir_all(&saves).unwrap();
        let mgr = WorldManager { saves_dir: saves.clone() };
        assert!(mgr.load_world("does_not_exist").is_none());
        let _ = fs::remove_dir_all(&saves);
    }

    #[test]
    fn strip_copy_suffix_cases() {
        assert_eq!(strip_copy_suffix("new world"), "new world");
        assert_eq!(strip_copy_suffix("new world (1)"), "new world");
        assert_eq!(strip_copy_suffix("new world (23)"), "new world");
        assert_eq!(strip_copy_suffix("world (1) (2)"), "world (1)");
        assert_eq!(strip_copy_suffix("hello ()"), "hello ()");
        assert_eq!(strip_copy_suffix("hello (abc)"), "hello (abc)");
    }

    #[test]
    fn sanitize_preserves_spaces_and_parens() {
        assert_eq!(sanitize_dir_name("New World"), "new world");
        assert_eq!(sanitize_dir_name("My World (1)"), "my world (1)");
        assert_eq!(sanitize_dir_name("a/b\\c:d"), "a_b_c_d");
        assert_eq!(sanitize_dir_name("  "), "new_world");
    }

    #[test]
    fn find_available_name_dedup() {
        let saves = std::env::temp_dir().join("metavox_test_dedup");
        let _ = fs::remove_dir_all(&saves);
        fs::create_dir_all(&saves).unwrap();
        let mgr = WorldManager { saves_dir: saves.clone() };

        assert_eq!(mgr.find_available_name("New World"), "new world");

        fs::create_dir_all(saves.join("new world")).unwrap();
        assert_eq!(mgr.find_available_name("New World"), "new world (1)");

        fs::create_dir_all(saves.join("new world (1)")).unwrap();
        assert_eq!(mgr.find_available_name("New World"), "new world (2)");

        // If the user types a name that already has a suffix, strip it first.
        fs::create_dir_all(saves.join("new world (2)")).unwrap();
        assert_eq!(mgr.find_available_name("New World (2)"), "new world (3)");

        let _ = fs::remove_dir_all(&saves);
    }
}

/// MC `MinecraftServer.saveAllChunks` — write all dirty columns of `world`
/// to `<saves_dir>/<dir_name>/region/`. Free function so the server thread
/// (`/save-all`) can save without a `WorldManager`.
pub fn save_world_to(saves_dir: &std::path::Path, dir_name: &str, world: &ChunkWorld) {
    let region_dir = saves_dir.join(dir_name).join("region");
    let _ = fs::create_dir_all(&region_dir);
    let mut storage = crate::region::RegionFileStorage::new(&region_dir);

    for column in world.columns() {
        if !column.dirty {
            continue;
        }
        let nbt = crate::anvil::chunk_to_nbt(column);
        let data = crate::nbt::write_nbt("", &nbt);
        if let Err(e) = storage.write_chunk(column.cx(), column.cz(), &data) {
            tracing::error!("Failed to save chunk {}.{}: {e}", column.cx(), column.cz());
        }
    }
}
