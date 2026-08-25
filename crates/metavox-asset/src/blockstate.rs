//! Blockstate definition parsing — maps to `assets/minecraft/blockstates/*.json`.
//!
//! Handles both `variants` and `multipart` formats,
//! resolving state properties to concrete model+rotation combinations.

use serde::Deserialize;
use std::collections::HashMap;

// ── JSON structures ────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum BlockStateJson {
    Variants {
        variants: HashMap<String, VariantValue>,
    },
    Multipart {
        multipart: Vec<MultipartEntry>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum VariantValue {
    Single(ModelRef),
    Multiple(Vec<ModelRef>),
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelRef {
    pub model: String,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default)]
    pub uvlock: bool,
    #[serde(default)]
    pub weight: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct MultipartEntry {
    pub apply: ModelRef,
    #[serde(default)]
    pub when: Option<WhenCondition>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum WhenCondition {
    And(HashMap<String, String>),
    Or(Vec<HashMap<String, String>>),
}

// ── Resolved block state ───────────────────────────────────────────────

/// A resolved blockstate: given property values, returns the list of models to render.
#[derive(Debug, Clone)]
pub struct ResolvedBlockState {
    /// Model references to render for this block state.
    /// For `variants`, this is typically one model (possibly with random selection).
    /// For `multipart`, this may be multiple models rendered together.
    pub models: Vec<ModelRef>,
}

/// Parses and resolves a blockstate JSON file.
pub struct BlockStateResolver;

impl BlockStateResolver {
    /// Parse a blockstate file and resolve for the given property values.
    ///
    /// `properties` is a map like `{"facing": "east", "half": "bottom"}`.
    /// For stateless blocks, pass an empty map.
    pub fn resolve(
        json: &BlockStateJson,
        properties: &HashMap<String, String>,
    ) -> ResolvedBlockState {
        match json {
            BlockStateJson::Variants { variants } => {
                Self::resolve_variants(variants, properties)
            }
            BlockStateJson::Multipart { multipart } => {
                Self::resolve_multipart(multipart, properties)
            }
        }
    }

    fn resolve_variants(
        variants: &HashMap<String, VariantValue>,
        properties: &HashMap<String, String>,
    ) -> ResolvedBlockState {
        // Build the state key string, e.g. "facing=east,half=bottom"
        let state_key = Self::build_state_key(properties);

        // Find matching variant
        let value = variants
            .get(&state_key)
            .or_else(|| variants.get("")) // fallback to empty key
            .cloned();

        let models = match value {
            Some(VariantValue::Single(m)) => vec![m],
            Some(VariantValue::Multiple(list)) => {
                // For random selection, just pick the first one for deterministic rendering.
                // A full implementation would use block position hash.
                vec![list.into_iter().next().unwrap()]
            }
            None => vec![],
        };

        ResolvedBlockState { models }
    }

    fn resolve_multipart(
        multipart: &[MultipartEntry],
        properties: &HashMap<String, String>,
    ) -> ResolvedBlockState {
        let mut models = Vec::new();

        for entry in multipart {
            let matches = match &entry.when {
                None => true,
                Some(WhenCondition::And(conds)) => Self::check_conditions(conds, properties),
                Some(WhenCondition::Or(cond_list)) => {
                    cond_list.iter().any(|c| Self::check_conditions(c, properties))
                }
            };

            if matches {
                models.push(entry.apply.clone());
            }
        }

        ResolvedBlockState { models }
    }

    fn build_state_key(properties: &HashMap<String, String>) -> String {
        let mut keys: Vec<_> = properties.iter().collect();
        keys.sort_by_key(|(k, _)| *k);
        keys.iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect::<Vec<_>>()
            .join(",")
    }

    fn check_conditions(
        conditions: &HashMap<String, String>,
        properties: &HashMap<String, String>,
    ) -> bool {
        conditions.iter().all(|(key, val)| {
            properties.get(key) == Some(val)
        })
    }
}
