//! Template pool loader — parses `worldgen/template_pool/*.json` for weighted
//! random structure element selection.
//!
//! A [`TemplatePool`] contains weighted [`StructurePoolElement`]s and a fallback
//! pool name. When the jigsaw system needs a piece, it picks an element
//! according to weights and loads the corresponding structure NBT.

use std::collections::HashMap;
use std::io;
use std::path::Path;

use serde_json::Value;

/// `projection` field: how the template is projected onto terrain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    Rigid,
    TerrainMatching,
}

/// A single weighted entry in a template pool.
#[derive(Clone, Debug)]
pub struct StructurePoolElement {
    /// Relative path under `data/minecraft/structure/` (e.g. `"minecraft:village/plains/town_centers/plains_fountain_01"`).
    pub location: String,
    /// Processor list name (e.g. `"minecraft:mossify_20_percent"`) or empty.
    pub processors: String,
    pub projection: Projection,
    pub weight: i32,
}

/// A template pool.
#[derive(Clone, Debug)]
pub struct TemplatePool {
    pub name: String,
    pub elements: Vec<StructurePoolElement>,
    pub fallback: String,
}

/// Loaded template pools, indexable by name.
#[derive(Clone, Debug, Default)]
pub struct TemplatePoolData {
    pools: HashMap<String, TemplatePool>,
}

impl TemplatePoolData {
    /// Load all template pools from `data_dir/worldgen/template_pool/`.
    pub fn load(data_dir: &Path) -> io::Result<Self> {
        let pool_dir = data_dir.join("worldgen").join("template_pool");
        let mut pools = HashMap::new();

        fn walk(dir: &Path, pools: &mut HashMap<String, TemplatePool>) -> io::Result<()> {
            if !dir.is_dir() {
                return Ok(());
            }
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, pools)?;
                } else if path.extension().and_then(|e| e.to_str()) == Some("json") {
                    if let Some(pool) = load_pool_file(&path) {
                        pools.insert(pool.name.clone(), pool);
                    }
                }
            }
            Ok(())
        }

        walk(&pool_dir, &mut pools)?;
        Ok(Self { pools })
    }

    pub fn get(&self, name: &str) -> Option<&TemplatePool> {
        self.pools.get(name)
    }

    pub fn len(&self) -> usize {
        self.pools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pools.is_empty()
    }
}

fn load_pool_file(path: &Path) -> Option<TemplatePool> {
    let text = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;

    // Derive the pool name from the path relative to template_pool/.
    let pool_name = path_to_pool_name(path)?;

    let elements = v["elements"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|el| parse_element(el))
                .collect()
        })
        .unwrap_or_default();

    let fallback = v["fallback"]
        .as_str()
        .unwrap_or("minecraft:empty")
        .to_string();

    Some(TemplatePool { name: pool_name, elements, fallback })
}

fn path_to_pool_name(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let parent = path.parent()?;
    // Walk up to find "template_pool" in the path, then build the namespace:path/name.
    let components: Vec<_> = parent
        .components()
        .map(|c| c.as_os_str().to_str().unwrap_or(""))
        .collect();

    let mut ns_path = String::new();
    let mut in_pool = false;
    for comp in &components {
        if *comp == "template_pool" {
            in_pool = true;
            continue;
        }
        if in_pool && !comp.is_empty() {
            if !ns_path.is_empty() {
                ns_path.push('/');
            }
            ns_path.push_str(comp);
        }
    }
    if !ns_path.is_empty() {
        ns_path.push('/');
    }
    ns_path.push_str(stem);

    Some(format!("minecraft:{}", ns_path))
}

fn parse_element(el: &Value) -> Option<StructurePoolElement> {
    let inner = &el["element"];
    let element_type = inner["element_type"].as_str().unwrap_or("");
    if element_type != "minecraft:legacy_single_pool_element"
        && element_type != "minecraft:single_pool_element"
        && element_type != "minecraft:list_pool_element"
    {
        // Skip unsupported element types for now (empty_pool_element, feature_pool_element).
        return None;
    }

    let location = inner["location"].as_str()?.to_string();
    let projection = match inner["projection"].as_str().unwrap_or("rigid") {
        "terrain_matching" => Projection::TerrainMatching,
        _ => Projection::Rigid,
    };
    let processors = inner
        .get("processors")
        .and_then(|p| p.as_str())
        .unwrap_or("")
        .to_string();
    let weight = el["weight"].as_i64().unwrap_or(1) as i32;

    Some(StructurePoolElement { location, processors, projection, weight })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_village_plains_town_centers() {
        let data_dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../.links/minecraft_client_1.21.11/data/minecraft"
        );
        let pools = TemplatePoolData::load(Path::new(data_dir)).expect("load pools");
        // Village plains town_centers should have elements.
        let tc = pools.get("minecraft:village/plains/town_centers");
        assert!(tc.is_some(), "should find village/plains/town_centers");
        let tc = tc.unwrap();
        assert!(!tc.elements.is_empty());
        assert_eq!(tc.fallback, "minecraft:empty");

        // Find the fountain element.
        let fountain = tc.elements.iter().find(|e| e.location.contains("fountain"));
        assert!(fountain.is_some(), "should have a fountain element");

        // Empty pool exists and has no elements.
        let empty = pools.get("minecraft:empty");
        assert!(empty.is_some());
        assert!(empty.unwrap().elements.is_empty());
    }

    #[test]
    fn pool_name_from_path() {
        // Test the naming logic with the igloo bottom nbt path.
        // The pool JSON is at template_pool/village/plains/town_centers.json
        // so the name should be minecraft:village/plains/town_centers
        let data_dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../.links/minecraft_client_1.21.11/data/minecraft"
        );
        let pools = TemplatePoolData::load(Path::new(data_dir)).expect("load pools");
        assert!(pools.len() > 50, "should have many pools, got {}", pools.len());
    }
}
