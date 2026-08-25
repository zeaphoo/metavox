//! Loot table system — simplified version of MC's `loot_table/blocks/*.json`.
//!
//! Handles the common block drop patterns:
//! - Simple drop (block drops itself)
//! - Alternative drop (silk touch → block, otherwise → item)
//! - Fortune bonus (ore drops multiply with fortune)

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;

/// MC `EnchantWithLevelsFunction` — the dropped stack is enchanted with a
/// uniform level in `min_levels..=max_levels`, restricted to `options`
/// (empty = `#minecraft:on_random_loot`). The worldgen crate only parses
/// and carries the spec; the app layer applies it with its enchantment
/// registry (server `loot_enchant_levels`).
#[derive(Debug, Clone, PartialEq)]
pub struct EnchantWithLevels {
    pub min_levels: i32,
    pub max_levels: i32,
    pub options: Vec<String>,
}

/// A loot table entry.
#[derive(Debug, Clone)]
pub enum LootEntry {
    /// Drop a specific item.
    Item {
        name: String,
        /// Fortune multiplier formula (None = no fortune bonus).
        fortune: Option<FortuneFormula>,
        /// Weight for random selection (MC `LootPoolEntryContainer.weight`).
        weight: i32,
        /// `enchant_with_levels` spec (None = plain drop).
        enchant: Option<EnchantWithLevels>,
    },
    /// Alternative entries — first matching condition wins.
    Alternatives(Vec<LootAlternative>),
}

/// An alternative entry with a condition.
#[derive(Debug, Clone)]
pub struct LootAlternative {
    /// Condition type.
    pub condition: LootCondition,
    /// Item to drop if condition matches.
    pub item: String,
    /// Fortune multiplier formula.
    pub fortune: Option<FortuneFormula>,
    /// `enchant_with_levels` spec (None = plain drop).
    pub enchant: Option<EnchantWithLevels>,
}

/// Loot condition types.
#[derive(Debug, Clone, PartialEq)]
pub enum LootCondition {
    /// Always true.
    Always,
    /// Requires silk touch enchantment.
    SilkTouch,
    /// Survives explosion (random chance).
    SurvivesExplosion,
}

/// Fortune bonus formulas.
#[derive(Debug, Clone, PartialEq)]
pub enum FortuneFormula {
    /// Ore drops: chance to multiply (fortune level dependent).
    OreDrops,
    /// Uniform bonus: add 0 to fortune level extra drops.
    UniformBonus,
}

/// A loot pool.
#[derive(Debug, Clone)]
pub struct LootPool {
    /// Number of rolls.
    pub rolls: i32,
    /// Entries in this pool.
    pub entries: Vec<LootEntry>,
}

/// A complete loot table for a block.
#[derive(Debug, Clone)]
pub struct LootTable {
    /// Pools in this table.
    pub pools: Vec<LootPool>,
}

impl LootTable {
    /// Get the drops for this block given tool enchantments.
    /// Returns a list of (item_id, count) pairs.
    pub fn get_drops(&self, silk_touch: bool, fortune_level: i32) -> Vec<(String, i32)> {
        self.get_drops_with_enchant(silk_touch, fortune_level)
            .into_iter()
            .map(|(item, count, _)| (item, count))
            .collect()
    }

    /// Like `get_drops`, but each drop also carries its entry's
    /// `enchant_with_levels` spec (None = plain drop) so the caller with an
    /// enchantment registry can apply `EnchantWithLevelsFunction` (MC
    /// `LootTable.getRandomItems` → `ItemStack.applyComponents` chain).
    pub fn get_drops_with_enchant(
        &self,
        silk_touch: bool,
        fortune_level: i32,
    ) -> Vec<(String, i32, Option<EnchantWithLevels>)> {
        let mut drops = Vec::new();

        for pool in &self.pools {
            for _ in 0..pool.rolls {
                for entry in &pool.entries {
                    if let Some(drop) =
                        self.resolve_entry(entry, silk_touch, fortune_level)
                    {
                        drops.push(drop);
                    }
                }
            }
        }

        drops
    }

    /// Roll a single random entry — MC `LootPool.getRandomItems`: one entry
    /// per roll, weighted by each entry's `weight` (archaeology semantics).
    /// Returns the picked item id, or None when the pool has no entries.
    pub fn roll(&self, next_float: &mut dyn FnMut() -> f64) -> Option<String> {
        let pool = self.pools.first()?;
        let mut total = 0i64;
        for entry in &pool.entries {
            if let LootEntry::Item { weight, .. } = entry {
                total += *weight as i64;
            }
        }
        if total <= 0 {
            return None;
        }
        let mut pick = next_float() * total as f64;
        for entry in &pool.entries {
            if let LootEntry::Item { name, weight, .. } = entry {
                pick -= *weight as f64;
                if pick < 0.0 {
                    return Some(name.clone());
                }
            }
        }
        None
    }

    fn resolve_entry(
        &self,
        entry: &LootEntry,
        silk_touch: bool,
        fortune_level: i32,
    ) -> Option<(String, i32, Option<EnchantWithLevels>)> {
        match entry {
            LootEntry::Item { name, fortune, enchant, .. } => {
                let count = self.apply_fortune(fortune.as_ref(), fortune_level);
                Some((name.clone(), count, enchant.clone()))
            }
            LootEntry::Alternatives(alts) => {
                for alt in alts {
                    let matches = match alt.condition {
                        LootCondition::Always => true,
                        LootCondition::SilkTouch => silk_touch,
                        LootCondition::SurvivesExplosion => true, // Simplified: always survives
                    };

                    if matches {
                        let count = self.apply_fortune(alt.fortune.as_ref(), fortune_level);
                        return Some((alt.item.clone(), count, alt.enchant.clone()));
                    }
                }
                None
            }
        }
    }

    fn apply_fortune(&self, fortune: Option<&FortuneFormula>, fortune_level: i32) -> i32 {
        if fortune_level <= 0 {
            return 1;
        }

        match fortune {
            Some(FortuneFormula::OreDrops) => {
                // MC's ore_drops formula: chance to multiply drops.
                // Simplified: fortune level gives chance for 2x, 3x, 4x drops.
                // At fortune 3: ~20% for 2x, ~20% for 3x, ~20% for 4x, ~40% for 1x.
                // For determinism, use a simple formula: 1 + (fortune_level / 2)
                1 + fortune_level / 2
            }
            Some(FortuneFormula::UniformBonus) => {
                // Add 0 to fortune_level extra drops.
                1 + fortune_level
            }
            None => 1,
        }
    }
}

/// JSON deserialization structures.
#[derive(Deserialize)]
struct LootTableJson {
    #[serde(default)]
    pools: Vec<LootPoolJson>,
}

#[derive(Deserialize)]
struct LootPoolJson {
    #[serde(default = "default_rolls")]
    rolls: f64,
    #[serde(default)]
    entries: Vec<LootEntryJson>,
}

fn default_rolls() -> f64 {
    1.0
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum LootEntryJson {
    #[serde(rename = "minecraft:item")]
    Item {
        name: String,
        #[serde(default)]
        functions: Vec<LootFunctionJson>,
        #[serde(default)]
        conditions: Vec<LootConditionJson>,
        #[serde(default = "default_weight")]
        weight: i32,
    },
    #[serde(rename = "minecraft:alternatives")]
    Alternatives {
        children: Vec<LootEntryJson>,
    },
}

fn default_weight() -> i32 {
    1
}

#[derive(Deserialize)]
struct LootFunctionJson {
    function: String,
    #[serde(default)]
    formula: Option<String>,
    /// `enchant_with_levels` — a plain number (MC constant) or
    /// `{"min": 5, "max": 20}` (MC `UniformGenerator`).
    #[serde(default)]
    levels: Option<LevelsJson>,
    /// `enchant_with_levels` — enchantment id list or a single `#tag`
    /// reference (optional; absent = `#minecraft:on_random_loot`).
    #[serde(default)]
    options: Option<OptionsJson>,
}

/// MC `UniformGenerator`: a constant or a min/max range.
#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum LevelsJson {
    Exact(f64),
    Bounds { min: Option<i32>, max: Option<i32> },
}

impl LevelsJson {
    /// MC `UniformGenerator.getInt(random)` — uniform min..=max.
    fn into_spec(self, options: Vec<String>) -> EnchantWithLevels {
        match self {
            LevelsJson::Exact(v) => {
                let lvl = v.max(1.0).floor() as i32;
                EnchantWithLevels { min_levels: lvl, max_levels: lvl, options }
            }
            LevelsJson::Bounds { min, max } => {
                let min = min.unwrap_or(1);
                let max = max.unwrap_or(min).max(min);
                EnchantWithLevels { min_levels: min, max_levels: max, options }
            }
        }
    }
}

/// `options` — an id list or a single `#tag` reference.
#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum OptionsJson {
    List(Vec<String>),
    One(String),
}

#[derive(Deserialize)]
struct LootConditionJson {
    condition: String,
}

/// Loaded loot table data for all blocks.
pub struct LootTableData {
    /// Per-block loot tables, keyed by block ID (e.g. "minecraft:stone").
    pub tables: HashMap<String, LootTable>,
    /// Archaeology loot tables, keyed by full table id
    /// (e.g. "minecraft:archaeology/desert_pyramid").
    pub archaeology: HashMap<String, LootTable>,
    /// All loot tables by full resource id (MC `LootDataManager` registry) —
    /// blocks, chests, entities, gameplay, ... for `/drop loot` lookups.
    pub by_name: HashMap<String, LootTable>,
}

impl LootTableData {
    /// Load loot tables from vanilla JSON files (blocks + archaeology + all
    /// other `loot_table/` subdirectories).
    pub fn load(data_path: &Path) -> Self {
        let loot_dir = data_path.join("minecraft").join("loot_table").join("blocks");
        let mut tables = HashMap::new();

        if let Ok(entries) = std::fs::read_dir(&loot_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().map(|e| e == "json").unwrap_or(false) {
                    if let Some(table) = load_loot_table(&path) {
                        let block_id = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(|s| format!("minecraft:{}", s))
                            .unwrap_or_default();
                        tables.insert(block_id, table);
                    }
                }
            }
        }

        // Archaeology tables (brush loot): `loot_table/archaeology/*.json`.
        let mut archaeology = HashMap::new();
        let arch_dir = data_path.join("minecraft").join("loot_table").join("archaeology");
        if let Ok(entries) = std::fs::read_dir(&arch_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().map(|e| e == "json").unwrap_or(false) {
                    if let Some(table) = load_loot_table(&path) {
                        let key = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(|s| format!("minecraft:archaeology/{}", s))
                            .unwrap_or_default();
                        archaeology.insert(key, table);
                    }
                }
            }
        }

        // Everything else — `loot_table/<category>/<path>.json` keyed by full
        // resource id (MC `LootDataManager`): chests, entities, gameplay, ...
        let mut by_name: HashMap<String, LootTable> = HashMap::new();
        for (k, v) in &tables {
            by_name.insert(k.clone(), v.clone());
        }
        for (k, v) in &archaeology {
            by_name.insert(k.clone(), v.clone());
        }
        let category_dir = data_path.join("minecraft").join("loot_table");
        if let Ok(categories) = std::fs::read_dir(&category_dir) {
            for cat in categories.flatten() {
                let cat_path = cat.path();
                let Some(cat_name) = cat.file_name().to_str().map(|s| s.to_string()) else {
                    continue;
                };
                if cat_name == "blocks" || cat_name == "archaeology" || !cat_path.is_dir() {
                    continue;
                }
                walk_loot_dir(&cat_path, &cat_name, &mut by_name);
            }
        }

        LootTableData { tables, archaeology, by_name }
    }

    /// Get the loot table for a block.
    pub fn get(&self, block_id: &str) -> Option<&LootTable> {
        self.tables.get(block_id)
    }

    /// Get drops for a block.
    pub fn get_drops(&self, block_id: &str, silk_touch: bool, fortune_level: i32) -> Vec<(String, i32)> {
        self.tables
            .get(block_id)
            .map(|t| t.get_drops(silk_touch, fortune_level))
            .unwrap_or_default()
    }

    /// Roll one item from an archaeology table (MC `BrushableBlockEntity`
    /// loot — one entry per table, weighted random).
    pub fn roll_archaeology(
        &self,
        table_id: &str,
        next_float: &mut dyn FnMut() -> f64,
    ) -> Option<String> {
        self.archaeology
            .get(table_id)
            .and_then(|t| t.roll(next_float))
    }
}

/// Recursively load every `loot_table/<category>/<path>.json` under `dir`
/// into `by_name` keyed by full resource id (MC `LootDataManager`).
fn walk_loot_dir(dir: &std::path::Path, prefix: &str, by_name: &mut HashMap<String, LootTable>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let next = format!("{prefix}/{}", path.file_name().and_then(|s| s.to_str()).unwrap_or(""));
                walk_loot_dir(&path, &next, by_name);
            } else if path.extension().map(|e| e == "json").unwrap_or(false) {
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let key = format!("minecraft:{prefix}/{stem}");
                if let Some(table) = load_loot_table(&path) {
                    by_name.insert(key, table);
                }
            }
        }
    }
}

fn load_loot_table(path: &Path) -> Option<LootTable> {
    let content = std::fs::read_to_string(path).ok()?;
    let json: LootTableJson = serde_json::from_str(&content).ok()?;

    let pools = json
        .pools
        .into_iter()
        .map(|p| {
            let entries = p.entries.into_iter().filter_map(convert_entry).collect();
            LootPool {
                rolls: p.rolls as i32,
                entries,
            }
        })
        .collect();

    Some(LootTable { pools })
}

/// Extract the `minecraft:enchant_with_levels` spec from an entry's function
/// list (MC `EnchantWithLevelsFunction`); None when the function is absent.
fn parse_enchant(functions: &[LootFunctionJson]) -> Option<EnchantWithLevels> {
    functions.iter().find_map(|f| {
        if f.function != "minecraft:enchant_with_levels" {
            return None;
        }
        let options = match &f.options {
            Some(OptionsJson::List(l)) => l.clone(),
            Some(OptionsJson::One(s)) => vec![s.clone()],
            None => Vec::new(),
        };
        Some(match &f.levels {
            Some(levels) => levels.clone().into_spec(options),
            None => EnchantWithLevels { min_levels: 1, max_levels: 1, options },
        })
    })
}

fn convert_entry(json: LootEntryJson) -> Option<LootEntry> {
    match json {
        LootEntryJson::Item {
            name,
            functions,
            conditions,
            weight,
        } => {
            let fortune = functions.iter().find_map(|f| {
                if f.function == "minecraft:apply_bonus" {
                    match f.formula.as_deref() {
                        Some("minecraft:ore_drops") => Some(FortuneFormula::OreDrops),
                        Some("minecraft:uniform_bonus_count") => Some(FortuneFormula::UniformBonus),
                        _ => None,
                    }
                } else {
                    None
                }
            });
            let enchant = parse_enchant(&functions);

            // Check for silk touch condition.
            let has_silk_touch = conditions.iter().any(|c| c.condition == "minecraft:match_tool");

            if has_silk_touch {
                // This is a silk touch alternative — wrap in Alternatives.
                Some(LootEntry::Alternatives(vec![
                    LootAlternative {
                        condition: LootCondition::SilkTouch,
                        item: name.clone(),
                        fortune: None,
                        enchant: None,
                    },
                    LootAlternative {
                        condition: LootCondition::Always,
                        item: name,
                        fortune,
                        enchant,
                    },
                ]))
            } else {
                Some(LootEntry::Item { name, fortune, weight, enchant })
            }
        }
        LootEntryJson::Alternatives { children } => {
            let alts: Vec<LootAlternative> = children
                .into_iter()
                .filter_map(|child| {
                    if let LootEntryJson::Item {
                        name,
                        functions,
                        conditions,
                        ..
                    } = child
                    {
                        let condition = if conditions.iter().any(|c| c.condition == "minecraft:match_tool") {
                            LootCondition::SilkTouch
                        } else {
                            LootCondition::Always
                        };

                        let fortune = functions.iter().find_map(|f| {
                            if f.function == "minecraft:apply_bonus" {
                                match f.formula.as_deref() {
                                    Some("minecraft:ore_drops") => Some(FortuneFormula::OreDrops),
                                    Some("minecraft:uniform_bonus_count") => Some(FortuneFormula::UniformBonus),
                                    _ => None,
                                }
                            } else {
                                None
                            }
                        });
                        let enchant = parse_enchant(&functions);

                        Some(LootAlternative {
                            condition,
                            item: name,
                            fortune,
                            enchant,
                        })
                    } else {
                        None
                    }
                })
                .collect();

            if alts.is_empty() {
                None
            } else {
                Some(LootEntry::Alternatives(alts))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simple_drop() {
        let table = LootTable {
            pools: vec![LootPool {
                rolls: 1,
                entries: vec![LootEntry::Item {
                    name: "minecraft:dirt".to_string(),
                    fortune: None,
                    weight: 1,
                    enchant: None,
                }],
            }],
        };

        let drops = table.get_drops(false, 0);
        assert_eq!(drops, vec![("minecraft:dirt".to_string(), 1)]);
    }

    #[test]
    fn test_roll_weighted() {
        let table = LootTable {
            pools: vec![LootPool {
                rolls: 1,
                entries: vec![
                    LootEntry::Item { name: "minecraft:a".to_string(), fortune: None, weight: 1, enchant: None },
                    LootEntry::Item { name: "minecraft:b".to_string(), fortune: None, weight: 3, enchant: None },
                ],
            }],
        };
        // next_float = 0.0 → pick a; 0.5*4 = 2.0 → b; 0.999 → b.
        let mut floats = [0.0f64, 0.5, 0.999];
        let mut next = || {
            let f = floats[0];
            floats.rotate_left(1);
            f
        };
        assert_eq!(table.roll(&mut next), Some("minecraft:a".to_string()));
        assert_eq!(table.roll(&mut next), Some("minecraft:b".to_string()));
        assert_eq!(table.roll(&mut next), Some("minecraft:b".to_string()));
    }

    #[test]
    fn test_archaeology_tables_load() {
        let data_path = Path::new("../../../.links/minecraft_client_1.21.11/data");
        let data = LootTableData::load(data_path);
        for key in [
            "minecraft:archaeology/desert_pyramid",
            "minecraft:archaeology/desert_well",
            "minecraft:archaeology/ocean_ruin_cold",
            "minecraft:archaeology/ocean_ruin_warm",
            "minecraft:archaeology/trail_ruins_common",
            "minecraft:archaeology/trail_ruins_rare",
        ] {
            assert!(data.archaeology.contains_key(key), "missing {key}");
        }
        // desert_pyramid: 8 unweighted entries → any roll returns one of them.
        let mut floats = [0.0f64; 8];
        let mut next = || {
            let f = floats[0];
            floats.rotate_left(1);
            f
        };
        let item = data
            .roll_archaeology("minecraft:archaeology/desert_pyramid", &mut next)
            .expect("desert_pyramid rolls an item");
        assert!(item.starts_with("minecraft:"));
    }

    #[test]
    fn test_silk_touch_alternative() {
        let table = LootTable {
            pools: vec![LootPool {
                rolls: 1,
                entries: vec![LootEntry::Alternatives(vec![
                    LootAlternative {
                        condition: LootCondition::SilkTouch,
                        item: "minecraft:stone".to_string(),
                        fortune: None,
                        enchant: None,
                    },
                    LootAlternative {
                        condition: LootCondition::Always,
                        item: "minecraft:cobblestone".to_string(),
                        fortune: None,
                        enchant: None,
                    },
                ])],
            }],
        };

        // Without silk touch: drops cobblestone.
        let drops = table.get_drops(false, 0);
        assert_eq!(drops, vec![("minecraft:cobblestone".to_string(), 1)]);

        // With silk touch: drops stone.
        let drops = table.get_drops(true, 0);
        assert_eq!(drops, vec![("minecraft:stone".to_string(), 1)]);
    }

    #[test]
    fn test_fortune_ore_drops() {
        let table = LootTable {
            pools: vec![LootPool {
                rolls: 1,
                entries: vec![LootEntry::Item {
                    name: "minecraft:coal".to_string(),
                    fortune: Some(FortuneFormula::OreDrops),
                    weight: 1,
                    enchant: None,
                }],
            }],
        };

        // No fortune: 1 drop.
        let drops = table.get_drops(false, 0);
        assert_eq!(drops, vec![("minecraft:coal".to_string(), 1)]);

        // Fortune 3: 1 + 3/2 = 2 drops (simplified formula).
        let drops = table.get_drops(false, 3);
        assert_eq!(drops, vec![("minecraft:coal".to_string(), 2)]);
    }

    #[test]
    fn test_enchant_with_levels_parsed() {
        // `gameplay/fishing/treasure.json` — a bow/fishing-rod entry carries
        // `enchant_with_levels` with levels {"min": 5, "max": 20} and no
        // options (→ `#minecraft:on_random_loot`).
        let data_path = Path::new("../../../.links/minecraft_client_1.21.11/data");
        let data = LootTableData::load(data_path);
        let table = data
            .by_name
            .get("minecraft:gameplay/fishing/treasure")
            .expect("fishing treasure table");
        let drops = table.get_drops_with_enchant(false, 0);
        let enchanted = drops
            .iter()
            .filter(|(_, _, e)| e.is_some())
            .collect::<Vec<_>>();
        assert!(
            !enchanted.is_empty(),
            "fishing treasure should parse enchant_with_levels entries"
        );
        for (_, _, spec) in &drops {
            if let Some(spec) = spec {
                assert!(spec.min_levels >= 1 && spec.max_levels >= spec.min_levels);
            }
        }
        // Plain drops still flow through the plain API.
        assert_eq!(drops.len(), table.get_drops(false, 0).len());
    }

    #[test]
    fn test_load_vanilla_loot_tables() {
        let data_path = Path::new("../../../.links/minecraft_client_1.21.11/data");
        let data = LootTableData::load(data_path);

        // Check dirt.
        let dirt_drops = data.get_drops("minecraft:dirt", false, 0);
        assert!(!dirt_drops.is_empty(), "dirt should have drops");
        assert_eq!(dirt_drops[0].0, "minecraft:dirt");

        // Check stone (silk touch alternative).
        let stone_no_silk = data.get_drops("minecraft:stone", false, 0);
        assert!(!stone_no_silk.is_empty(), "stone should have drops");
        assert_eq!(stone_no_silk[0].0, "minecraft:cobblestone");

        let stone_silk = data.get_drops("minecraft:stone", true, 0);
        assert_eq!(stone_silk[0].0, "minecraft:stone");

        // Check coal ore.
        let coal_drops = data.get_drops("minecraft:coal_ore", false, 0);
        assert!(!coal_drops.is_empty(), "coal ore should have drops");
        assert_eq!(coal_drops[0].0, "minecraft:coal");
    }
}
