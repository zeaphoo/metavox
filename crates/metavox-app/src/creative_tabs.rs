//! Creative mode tabs — the full 1.21.11 tab definitions.
//!
//! Data was extracted mechanically from the decompiled
//! `CreativeModeTabs.java` (every `accept(...)` call, in source order,
//! resolved to `minecraft:id` via `Items.java`/`Blocks.java`) and packaged
//! as `data/creative_tabs.json`. This module only loads and exposes it.

use serde::Deserialize;
use std::cmp::Ordering;

/// Row of the tab strip (MC `CreativeModeTab.Row`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabRow {
    Top,
    Bottom,
}

/// Tab type (MC `CreativeModeTab.Type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabKind {
    Category,
    Hotbar,
    Search,
    Inventory,
}

/// One creative list entry (MC `CreativeModeTab` item + component variant).
#[derive(Debug, Clone)]
pub struct CreativeItemEntry {
    /// Item id (`minecraft:oak_log`).
    pub id: String,
    /// Component variant of the stack (potions, fireworks, stews, …); `None`
    /// for plain stacks.
    pub variant: Option<CreativeVariant>,
}

/// Component variants of creative entries (1.21.11). Mirrors the generator
/// helpers in `CreativeModeTabs` (`generatePotionEffectTypes`,
/// `generateFireworksAllDurations`, `generateSuspiciousStews`,
/// `generateInstrumentTypes`, `generateOminousBottles`,
/// `generateEnchantmentBookTypes…`, `LightBlock`, `generatePresetPaintings`).
#[derive(Debug, Clone)]
pub enum CreativeVariant {
    /// potion=… — `POTION_CONTENTS` (`generatePotionEffectTypes`).
    Potion(String),
    /// flight:N — `FIREWORKS` (flight duration, no explosions).
    Firework(i32),
    /// from:<flower item> — `SUSPICIOUS_STEW_EFFECTS` (flower registry order).
    SuspiciousStew(String),
    /// ench <id> max — `STORED_ENCHANTMENTS` max-level book.
    EnchantedBook(String),
    /// amplifier:N — `OMINOUS_BOTTLE_AMPLIFIER`.
    Ominous(i32),
    /// instrument=<id> — `INSTRUMENT` (goat horns).
    GoatHorn(String),
    /// variant=<id> — `PAINTING_VARIANT` (paintings).
    Painting(String),
    /// Test block mode (accepted values: start/log/fail/accept).
    TestBlock(String),
    /// light level widget (15..0).
    Light(i32),
    /// The ominous banner (patterns + custom name) — approximated as plain.
    OminousBanner,
}

/// Parse a variant note produced by the tab extraction (see
/// `data/creative_tabs.json`). Unknown/raw notes map to `None` (plain stack).
pub fn parse_variant(id: &str, note: &Option<String>) -> Option<CreativeVariant> {
    let note = note.as_deref()?;
    if let Some(p) = note.strip_prefix("potion=") {
        return Some(CreativeVariant::Potion(p.to_string()));
    }
    if let Some(f) = note.strip_prefix("flight:") {
        if let Ok(n) = f.trim().parse::<i32>() {
            return Some(CreativeVariant::Firework(n));
        }
    }
    if let Some(fl) = note.strip_prefix("from:") {
        return Some(CreativeVariant::SuspiciousStew(fl.to_string()));
    }
    if let Some(amp) = note.strip_prefix("amplifier:") {
        if let Ok(n) = amp.parse::<i32>() {
            return Some(CreativeVariant::Ominous(n));
        }
    }
    if let Some(ins) = note.strip_prefix("instrument=") {
        return Some(CreativeVariant::GoatHorn(ins.to_string()));
    }
    if let Some(var) = note.strip_prefix("variant=") {
        return Some(CreativeVariant::Painting(var.to_string()));
    }
    if let Some(ench) = note.strip_prefix("ench ") {
        // `ench <name> max(PARENT_ONLY)` / `ench <name> all(SEARCH_ONLY)`.
        let name = ench.split(' ').next().unwrap_or("").trim().to_string();
        return Some(CreativeVariant::EnchantedBook(name));
    }
    if let Some(m) = note.strip_prefix("mode=") {
        return Some(CreativeVariant::TestBlock(m.trim().to_string()));
    }
    if note.starts_with("level:") {
        if let Ok(n) = note.trim_start_matches("level:").parse::<i32>() {
            return Some(CreativeVariant::Light(n));
        }
    }
    if note.starts_with("OMINOUS_banner") {
        return Some(CreativeVariant::OminousBanner);
    }
    None
}

/// Raw JSON form of a tab (mirrors `data/creative_tabs.json`).
#[derive(Debug, Clone, Deserialize)]
struct RawCreativeTab {
    key: String,
    title: String,
    icon: String,
    #[serde(rename = "row")]
    row: TabRow,
    column: usize,
    aligned_right: bool,
    kind: TabKind,
    items: Vec<(String, Option<String>)>,
}

/// One creative tab.
#[derive(Debug, Clone)]
pub struct CreativeTabDef {
    /// Registry key (`building_blocks`, …).
    pub key: String,
    /// Display title.
    pub title: String,
    /// Icon item id (`minecraft:bricks`).
    pub icon: String,
    pub row: TabRow,
    pub column: usize,
    pub aligned_right: bool,
    pub kind: TabKind,
    /// Ordered item list (MC `accept` order).
    pub items: Vec<CreativeItemEntry>,
}

/// The full tab registry (MC `CreativeModeTabs.tabs()`), in registration
/// order — the strip render order.
#[derive(Debug, Clone)]
pub struct CreativeTabs {
    pub tabs: Vec<CreativeTabDef>,
}

impl CreativeTabs {
    /// Load the embedded vanilla 1.21.11 tab definitions.
    pub fn load() -> Self {
        let raw = include_str!("../data/creative_tabs.json");
        let v: serde_json::Value = serde_json::from_str(raw).expect("creative_tabs.json");
        let raw_tabs: Vec<RawCreativeTab> = v
            .get("tabs")
            .and_then(|t| serde_json::from_value(t.clone()).ok())
            .unwrap_or_default();
        let tabs = raw_tabs
            .into_iter()
            .map(|raw| CreativeTabDef {
                key: raw.key,
                title: raw.title,
                icon: raw.icon,
                row: raw.row,
                column: raw.column,
                aligned_right: raw.aligned_right,
                kind: raw.kind,
                items: raw
                    .items
                    .into_iter()
                    .map(|(id, note)| {
                        let variant = parse_variant(&id, &note);
                        CreativeItemEntry { id, variant }
                    })
                    .collect(),
            })
            .collect();
        Self { tabs }
    }

    /// Tabs that should be displayed. The OP tab is hidden unless the
    /// player may use game master blocks (MC `CreativeModeTab.shouldDisplay`
    /// + `creative_handler.hasPermissions` — `canUseGameMasterBlocks
    /// && displayOperatorCreativeTab`); the engine has no permission system,
    /// so callers pass `false` unless they expose operator privileges.
    pub fn visible_tabs(&self, include_op: bool) -> Vec<&CreativeTabDef> {
        self.tabs
            .iter()
            .filter(|t| t.kind != TabKind::Hotbar && (include_op || t.key != "op_blocks"))
            .collect()
    }

    /// Items for the search page: union of all category tabs' entries, keeping
    /// component variants (MC `search` = every non-search tab's
    /// `getSearchTabDisplayItems()` — a set of (type, component) stacks, so
    /// distinct variants such as firework flights and potion types are kept;
    /// identical entries are collapsed).
    pub fn search_entries(&self) -> Vec<&CreativeItemEntry> {
        let mut out: Vec<&CreativeItemEntry> = Vec::new();
        for t in &self.tabs {
            if t.kind != TabKind::Category {
                continue;
            }
            for entry in &t.items {
                // Collapse identical (id, variant) pairs.
                let dup = out
                    .iter()
                    .any(|e| e.id == entry.id && variant_eq(&e.variant, &entry.variant));
                if !dup {
                    out.push(entry);
                }
            }
        }
        out
    }
}

/// Structural equality of `Option<CreativeVariant>` (Variant is not `Eq`).
fn variant_eq(a: &Option<CreativeVariant>, b: &Option<CreativeVariant>) -> bool {
    use CreativeVariant::*;
    match (a, b) {
        (None, None) => true,
        (Some(Potion(x)), Some(Potion(y))) => x == y,
        (Some(Firework(x)), Some(Firework(y))) => x == y,
        (Some(SuspiciousStew(x)), Some(SuspiciousStew(y))) => x == y,
        (Some(EnchantedBook(x)), Some(EnchantedBook(y))) => x == y,
        (Some(Ominous(x)), Some(Ominous(y))) => x == y,
        (Some(GoatHorn(x)), Some(GoatHorn(y))) => x == y,
        (Some(Painting(x)), Some(Painting(y))) => x == y,
        (Some(TestBlock(x)), Some(TestBlock(y))) => x == y,
        (Some(Light(x)), Some(Light(y))) => x == y,
        (Some(OminousBanner), Some(OminousBanner)) => true,
        _ => false,
    }
}

/// Max level per enchantment (1.21.11 `data/minecraft/enchantment/*.json`),
/// for the creative enchanted-book entries.
pub fn enchant_max_level(id: &str) -> i32 {
    match id {
        "aqua_affinity" | "binding_curse" | "channeling" | "flame" | "infinity"
        | "mending" | "multishot" | "silk_touch" | "vanishing_curse" => 1,
        "fire_aspect" | "frost_walker" | "knockback" | "looting" | "punch" => 2,
        "depth_strider" | "fortune" | "loyalty" | "luck_of_the_sea" | "lunge"
        | "lure" | "quick_charge" | "respiration" | "riptide" | "soul_speed"
        | "sweeping_edge" | "swift_sneak" | "thorns" | "unbreaking" | "wind_burst"
        | "density" => 3,
        "blast_protection" | "breach" | "feather_falling" | "fire_protection"
        | "piercing" | "projectile_protection" | "protection" => 4,
        _ => 5, // bane_of_arthropods, efficiency, impaling, power, sharpness, smite
    }
}

/// Potion liquid color (RGB), for the creative potion item icons
/// (MC `PotionContents.getColor` — the first effect's color).
pub fn potion_liquid_color(potion: &str) -> Option<u32> {
    let c = match potion.trim_start_matches("minecraft:") {
        "water" => 0x385DC6,
        "mundane" => 0x385DC6,
        "thick" => 0x58506B,
        "awkward" => 0x826B71,
        "night_vision" | "long_night_vision" => 0x1F1FA1,
        "invisibility" | "long_invisibility" => 0x7F8392,
        "leaping" | "long_leaping" | "strong_leaping" => 0x22FF4C,
        "fire_resistance" | "long_fire_resistance" => 0xE49A3A,
        "swiftness" | "long_swiftness" | "strong_swiftness" => 0x7CAFC6,
        "slowness" | "long_slowness" | "strong_slowness" => 0x5A6C81,
        "turtle_master" | "long_turtle_master" | "strong_turtle_master" => 0x586A5E,
        "water_breathing" | "long_water_breathing" => 0x2E5299,
        "healing" | "strong_healing" => 0xF82423,
        "harming" | "strong_harming" => 0x430A09,
        "poison" | "long_poison" | "strong_poison" => 0x4E9331,
        "regeneration" | "long_regeneration" | "strong_regeneration" => 0xCD5CAB,
        "strength" | "long_strength" | "strong_strength" => 0x932423,
        "weakness" | "long_weakness" => 0x484D48,
        "luck" => 0x339900,
        "slow_falling" | "long_slow_falling" => 0xC5C6C5,
        "wind_charged" => 0x8DE5FF,
        "weaving" => 0x5BA86B,
        "oozing" => 0x8BDB8B,
        "infested" => 0x89536B,
        _ => return None,
    };
    Some(c)
}

/// Suspicious stew effect for the flower item used in the creative entries
/// (MC `FlowerBlock.getEffects` + the 1.21.11 flower registry order):
/// returns (mob effect id, duration ticks).
pub fn stew_effect_for(flower: &str) -> Option<(&'static str, i32)> {
    let effect = match flower {
        "dandelion" | "blue_orchid" => ("minecraft:saturation", 140),
        "torchflower" | "poppy" => ("minecraft:night_vision", 2000),
        "allium" => ("minecraft:fire_resistance", 1200),
        "azure_bluet" => ("minecraft:blindness", 4400),
        "red_tulip" | "orange_tulip" | "white_tulip" | "pink_tulip" => {
            ("minecraft:weakness", 2800)
        }
        "oxeye_daisy" => ("minecraft:regeneration", 2800),
        "cornflower" => ("minecraft:jump_boost", 2000),
        "wither_rose" => ("minecraft:wither", 2800),
        "lily_of_the_valley" | "open_eyeblossom" => ("minecraft:blindness", 4400),
        "closed_eyeblossom" => ("minecraft:nausea", 2800),
        _ => return None,
    };
    Some(effect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_all_fourteen_tabs() {
        let tabs = CreativeTabs::load();
        assert_eq!(tabs.tabs.len(), 14);
        assert_eq!(tabs.tabs[0].key, "building_blocks");
        assert_eq!(tabs.tabs[0].icon, "minecraft:bricks");
        assert_eq!(tabs.tabs[0].column, 0);
        assert!(!tabs.tabs[0].items.is_empty());
        assert_eq!(
            tabs.tabs[0].items[0].id.as_str(),
            "minecraft:oak_log"
        );
        assert!(tabs.tabs[0].items[0].variant.is_none());
        // Registration order: building, colored, natural, functional, redstone.
        assert_eq!(tabs.tabs[4].key, "redstone_blocks");
        assert_eq!(tabs.tabs[6].kind, TabKind::Search);
        assert_eq!(tabs.tabs[13].kind, TabKind::Inventory);
        // Variant parsing.
        let firework = tabs
            .tabs
            .iter()
            .find(|t| t.key == "tools_and_utilities")
            .and_then(|t| t.items.iter().find(|e| e.id == "minecraft:firework_rocket"))
            .expect("firework entry");
        assert!(matches!(firework.variant, Some(CreativeVariant::Firework(1))));
        let ench = tabs
            .tabs
            .iter()
            .find(|t| t.key == "ingredients")
            .and_then(|t| t.items.iter().find(|e| e.variant.is_some()))
            .expect("ench entry");
        assert!(matches!(ench.variant, Some(CreativeVariant::EnchantedBook(_))));
    }

    #[test]
    fn search_collects_category_items() {
        let tabs = CreativeTabs::load();
        let s = tabs.search_entries();
        assert!(s.iter().any(|e| e.id == "minecraft:stone"));
        assert!(s.iter().any(|e| e.id == "minecraft:diamond_pickaxe"));
        assert!(s.iter().any(|e| e.id == "minecraft:golden_apple"));
        assert!(s.len() > 1000);
        // Variants are preserved on the search page (firework flights,
        // potions, …).
        let fireworks: Vec<_> = s
            .iter()
            .filter(|e| e.id == "minecraft:firework_rocket")
            .collect();
        assert_eq!(fireworks.len(), 3, "flight 1/2/3 kept");
    }

    #[test]
    fn visible_tabs_excludes_hotbar() {
        let tabs = CreativeTabs::load();
        let v = tabs.visible_tabs(true);
        assert_eq!(v.len(), 13);
        assert!(v.iter().all(|t| t.kind != TabKind::Hotbar));
        // OP tab is gated off without operator permission.
        let v2 = tabs.visible_tabs(false);
        assert_eq!(v2.len(), 12);
        assert!(v2.iter().all(|t| t.key != "op_blocks"));
    }
}