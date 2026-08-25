//! Structure generator — places structure blocks during world generation.
//!
//! Connects [`super::StructurePlacementData`] (where structures spawn) with
//! [`super::template::StructureTemplate`] (what blocks to place).
//!
//! For jigsaw structures the full recursive expansion is not yet ported; simple
//! structures (igloo, desert_pyramid, jungle_pyramid, swamp_hut, shipwreck,
//! ocean_ruin) are placed via their NBT templates.

use std::collections::HashMap;
use std::io;
use std::path::Path;

use serde_json::Value;

use super::template::StructureTemplate;
use crate::feature::features::set_block;
use crate::feature::region::{DecorationRegion, DecorWrite};
use crate::worldgen_data::DEFAULT_DATA_DIR;

/// A loaded structure config from `worldgen/structure/*.json`.
#[derive(Clone, Debug)]
pub struct StructureConfig {
    /// Internal type name (e.g. "igloo", "jigsaw", "desert_pyramid").
    pub structure_type: String,
    /// Biome tag (e.g. "#minecraft:has_structure/igloo").
    pub biomes: String,
    /// Generation step: "surface_structures", "underground_structures", etc.
    pub step: String,
    /// For jigsaw types: the start pool.
    pub start_pool: Option<String>,
}

/// Collection of loaded structure configs, indexed by name.
#[derive(Clone, Debug, Default)]
pub struct StructureConfigData {
    configs: HashMap<String, StructureConfig>,
}

impl StructureConfigData {
    pub fn load(data_dir: &Path) -> io::Result<Self> {
        let struct_dir = data_dir.join("worldgen").join("structure");
        let mut configs = HashMap::new();
        if let Ok(entries) = std::fs::read_dir(&struct_dir) {
            for entry in entries {
                let entry = entry?;
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                if let Some((name, cfg)) = load_structure_config(&path) {
                    configs.insert(name, cfg);
                }
            }
        }
        Ok(Self { configs })
    }

    pub fn from_default() -> Self {
        Self::load(Path::new(DEFAULT_DATA_DIR)).unwrap_or_default()
    }

    pub fn get(&self, name: &str) -> Option<&StructureConfig> {
        self.configs.get(name)
    }

    pub fn len(&self) -> usize {
        self.configs.len()
    }
}

fn load_structure_config(path: &Path) -> Option<(String, StructureConfig)> {
    let name = path.file_stem()?.to_str()?.to_string();
    let text = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;

    let structure_type = v["type"]
        .as_str()
        .unwrap_or("")
        .trim_start_matches("minecraft:")
        .to_string();
    let biomes = v["biomes"].as_str().unwrap_or("").to_string();
    let step = v["step"].as_str().unwrap_or("surface_structures").to_string();
    let start_pool = v["start_pool"]
        .as_str()
        .map(|s| s.trim_start_matches("minecraft:").to_string());

    Some((name, StructureConfig { structure_type, biomes, step, start_pool }))
}

/// Maps structure type names to their NBT template paths.
///
/// Simple structures have known template files. Jigsaw structures use template
/// pools (not yet ported for generation).
pub fn template_paths_for_structure(
    structure_type: &str,
    structure_name: &str,
    data_dir: &Path,
) -> Vec<std::path::PathBuf> {
    let base = data_dir.join("structure");
    match structure_type {
        "igloo" => {
            let mut v = Vec::new();
            for part in &["bottom", "top", "middle"] {
                let p = base.join(format!("igloo/{part}.nbt"));
                if p.exists() {
                    v.push(p);
                }
            }
            v
        }
        "desert_pyramid" => {
            let p = base.join("desert_pyramid.nbt");
            if !p.exists() {
                // Check for parts
                return glob_nbt(&base, "desert_pyramid");
            }
            vec![p]
        }
        "jungle_temple" => {
            let p = base.join("jungle_temple.nbt");
            if !p.exists() {
                return glob_nbt(&base, "jungle_temple");
            }
            vec![p]
        }
        "swamp_hut" => {
            let p = base.join("swamp_hut.nbt");
            if p.exists() { vec![p] } else { glob_nbt(&base, "swamp_hut") }
        }
        "shipwreck" => {
            glob_nbt(&base, "shipwreck")
        }
        "ocean_ruin" => {
            // ocean_ruin_cold or ocean_ruin_warm — try both.
            let mut v = glob_nbt(&base, "underwater_ruin");
            if v.is_empty() {
                v = glob_nbt(&base, "ocean_ruin");
            }
            v
        }
        "pillager_outpost" => {
            glob_nbt(&base, "pillager_outpost")
        }
        _ => {
            // Try the structure name as a directory.
            let dir = base.join(structure_name);
            if dir.is_dir() {
                glob_nbt(&base, structure_name)
            } else {
                Vec::new()
            }
        }
    }
}

fn glob_nbt(base: &Path, dir_name: &str) -> Vec<std::path::PathBuf> {
    let dir = base.join(dir_name);
    let mut paths = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("nbt") {
                paths.push(p);
            }
        }
    }
    paths.sort();
    paths
}

/// Place a simple structure into the given region.
///
/// Returns the number of blocks placed (0 if no templates were found).
pub fn place_simple_structure(
    structure_type: &str,
    structure_name: &str,
    origin_x: i32,
    origin_y: i32,
    origin_z: i32,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    data_dir: &Path,
) -> usize {
    let template_paths = template_paths_for_structure(structure_type, structure_name, data_dir);
    if template_paths.is_empty() {
        return 0;
    }

    let mut total_placed = 0usize;
    for tp in &template_paths {
        let Ok(tmpl) = StructureTemplate::load(tp) else { continue };
        let (palette_ids, _unresolved) = tmpl.resolve_palette();

        for &(x, y, z, state_idx) in &tmpl.blocks {
            let idx = state_idx as usize;
            if idx >= palette_ids.len() {
                continue;
            }
            let block = palette_ids[idx];
            if block.0 == 0 {
                continue; // skip air
            }
            let wx = origin_x + x;
            let wy = origin_y + y;
            let wz = origin_z + z;
            set_block(region, writes, wx, wy, wz, block);
            total_placed += 1;
        }
    }
    total_placed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_structure_configs() {
        let data_dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../.links/minecraft_client_1.21.11/data/minecraft"
        );
        let cfgs = StructureConfigData::load(Path::new(data_dir)).expect("load configs");
        assert!(cfgs.len() >= 30, "should have many configs, got {}", cfgs.len());

        let igloo = cfgs.get("igloo").expect("igloo config");
        assert_eq!(igloo.structure_type, "igloo");
        assert!(igloo.biomes.contains("has_structure/igloo"));
        assert_eq!(igloo.step, "surface_structures");
        assert!(igloo.start_pool.is_none());

        let village = cfgs.get("village_plains").expect("village_plains config");
        assert_eq!(village.structure_type, "jigsaw");
        assert!(village.start_pool.is_some());
    }

    #[test]
    fn template_paths_for_igloo() {
        let data_dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../.links/minecraft_client_1.21.11/data/minecraft"
        );
        let paths = template_paths_for_structure("igloo", "igloo", Path::new(data_dir));
        assert_eq!(paths.len(), 3, "igloo should have 3 parts: bottom, middle, top");
    }

    #[test]
    fn template_paths_for_shipwreck() {
        let data_dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../.links/minecraft_client_1.21.11/data/minecraft"
        );
        let paths = template_paths_for_structure("shipwreck", "shipwreck", Path::new(data_dir));
        assert!(!paths.is_empty(), "shipwreck should have template files");
    }
}
