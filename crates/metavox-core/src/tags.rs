//! Item tag registry — loads `data/minecraft/tags/item/*.json`.

use crate::item::ItemId;
use metavox_data::{FileToIdConverter, ResourceManager};
use std::collections::{HashMap, HashSet};

/// Maps tag names (e.g. "minecraft:planks") to sets of item IDs.
#[derive(Clone, Debug)]
pub struct TagRegistry {
    tags: HashMap<String, HashSet<ItemId>>,
}

impl TagRegistry {
    pub fn empty() -> Self {
        Self {
            tags: HashMap::new(),
        }
    }

    /// Register a single item under a tag (manual/testing use).
    pub fn add(&mut self, tag: &str, item: ItemId) {
        self.tags.entry(tag.to_string()).or_default().insert(item);
    }

    /// MC TagLoader.load() + build(): multi-pack aware, supports `replace`,
    /// recursively resolves #tag references.
    pub fn from_resources(rm: &ResourceManager) -> Self {
        let converter = FileToIdConverter::json("tags/item");
        let stacks = converter.list_matching_stacks(rm);

        // Phase 1: collect raw entries per tag (low→high pack order, replace clears).
        let mut raw: HashMap<String, Vec<String>> = HashMap::new();
        for (file_id, resources) in &stacks {
            let logical_id = converter.file_to_id(file_id);
            let tag_name = logical_id.to_string();
            for resource in resources {
                let Ok(content) = resource.read_to_string() else { continue };
                let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) else { continue };
                let replace = json.get("replace").and_then(|v| v.as_bool()).unwrap_or(false);
                if replace {
                    raw.remove(&tag_name);
                }
                let entries = raw.entry(tag_name.clone()).or_default();
                if let Some(values) = json.get("values").and_then(|v| v.as_array()) {
                    for val in values {
                        if let Some(s) = val.as_str() {
                            entries.push(s.to_string());
                        }
                    }
                }
            }
        }

        // Phase 2: resolve #tag references recursively.
        let mut tags: HashMap<String, HashSet<ItemId>> = HashMap::new();
        for tag_name in raw.keys() {
            let mut items = HashSet::new();
            Self::resolve_tag(tag_name, &raw, &mut items, &mut HashSet::new());
            tags.insert(tag_name.clone(), items);
        }

        tracing::info!("Loaded {} item tags", tags.len());
        Self { tags }
    }

    fn resolve_tag(
        tag_name: &str,
        raw: &HashMap<String, Vec<String>>,
        items: &mut HashSet<ItemId>,
        visited: &mut HashSet<String>,
    ) {
        if !visited.insert(tag_name.to_string()) {
            return;
        }
        if let Some(entries) = raw.get(tag_name) {
            for entry in entries {
                if let Some(ref_tag) = entry.strip_prefix('#') {
                    Self::resolve_tag(ref_tag, raw, items, visited);
                } else {
                    items.insert(ItemId::new(entry));
                }
            }
        }
    }

    /// Check if an item belongs to a tag.
    pub fn contains(&self, tag: &str, item: &ItemId) -> bool {
        self.tags.get(tag).map(|set| set.contains(item)).unwrap_or(false)
    }

    /// Get all items in a tag.
    pub fn items_in(&self, tag: &str) -> Option<&HashSet<ItemId>> {
        self.tags.get(tag)
    }
}
