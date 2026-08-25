//! Potion registry + brewing — mirrors MC `Potion` / `Potions` /
//! `PotionContents` / `PotionBrewing` (1.21.11).
//!
//! Two layers:
//! - [`PotionRegistry`] — the potion definitions (MC `BuiltInRegistries.POTION`,
//!   bootstrapped by `Potions.java`). `from_resources` additionally loads
//!   `data/<ns>/potion/*.json` through the standard [`FileToIdConverter`]
//!   discovery used by `recipe.rs`, letting datapacks override or extend the
//!   builtin table (vanilla 1.21.11 ships no `potion/` data directory, so
//!   the builtin registry — an exact mirror of `Potions.java` — is what
//!   vanilla actually uses).
//! - [`PotionBrewing`] — the brewing stand mix tables (MC
//!   `PotionBrewing.addVanillaMixes`): container transforms
//!   (potion → splash → lingering), potion mixes, and the `addStartMix`
//!   expansions (water + ingredient → mundane, awkward + ingredient → potion).
//!
//! [`FileToIdConverter`]: metavox_data::FileToIdConverter

use metavox_data::{FileToIdConverter, ResourceManager};
use std::collections::HashMap;

/// MC `BrewingStandBlockEntity` brew duration: `PotionBrewing.BREWING_TIME_SECONDS` * 20.
pub const BREWING_TIME_TICKS: u32 = 20 * 20;

/// One effect entry of a potion — the datapack/codec form of MC
/// `MobEffectInstance` (`id` + `Details` fields).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PotionEffect {
    /// Effect registry id, e.g. `minecraft:regeneration`.
    pub id: String,
    /// 0-based amplifier (MC codec default 0).
    pub amplifier: i32,
    /// Duration in ticks (MC codec default 0).
    pub duration: i32,
    /// MC `ambient` (default false).
    pub ambient: bool,
    /// MC `show_particles` (default true).
    pub visible: bool,
    /// MC `show_icon` (defaults to `show_particles` in the codec).
    pub show_icon: bool,
}

impl PotionEffect {
    pub fn new(id: &str, duration: i32, amplifier: i32) -> Self {
        Self {
            id: id.to_string(),
            amplifier,
            duration,
            ambient: false,
            visible: true,
            show_icon: true,
        }
    }
}

/// MC `Potion` — a named bundle of effect instances.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PotionDef {
    /// Registry id, e.g. `minecraft:long_night_vision`.
    pub id: String,
    /// MC `Potion.name` — the tooltip/name stem (`long_night_vision` has
    /// name `night_vision`).
    pub name: String,
    pub effects: Vec<PotionEffect>,
}

impl PotionDef {
    /// MC `Potion.hasInstantEffects` — true if any contained effect is
    /// instantenous (`InstantHealth` / `InstantDamage` / `Saturation`).
    pub fn has_instant_effects(&self) -> bool {
        self.effects.iter().any(|e| is_instant_effect_id(&e.id))
    }
}

/// MC `MobEffect.isInstantenous` for the three `InstantenousMobEffect`s.
/// (Duplicated here because `metavox-core` cannot depend on
/// `metavox-entity` where `EffectType` lives.)
pub fn is_instant_effect_id(id: &str) -> bool {
    matches!(
        id,
        "minecraft:instant_health" | "minecraft:instant_damage" | "minecraft:saturation"
    )
}

// ---------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------

/// Potion registry — MC `BuiltInRegistries.POTION` + datapack overrides.
/// Lookup is by the id stored in `PotionContentsComponent.potion`
/// (e.g. `minecraft:water`).
#[derive(Clone, Debug, Default)]
pub struct PotionRegistry {
    potions: Vec<PotionDef>,
    by_id: HashMap<String, usize>,
}

impl PotionRegistry {
    pub fn empty() -> Self {
        Self::default()
    }

    /// The vanilla builtin table — exact mirror of `Potions.java` (1.21.11).
    pub fn builtin() -> Self {
        let mut reg = Self::empty();
        macro_rules! potion {
            ($reg:ident, $id:expr, $name:expr $(, ($eid:expr, $dur:expr, $amp:expr))* $(,)?) => {
                $reg.register(PotionDef {
                    id: $id.to_string(),
                    name: $name.to_string(),
                    effects: vec![$(PotionEffect::new($eid, $dur, $amp)),*],
                });
            };
        }
        potion!(reg, "minecraft:water", "water");
        potion!(reg, "minecraft:mundane", "mundane");
        potion!(reg, "minecraft:thick", "thick");
        potion!(reg, "minecraft:awkward", "awkward");
        potion!(reg, "minecraft:night_vision", "night_vision", ("minecraft:night_vision", 3600, 0));
        potion!(reg, "minecraft:long_night_vision", "night_vision", ("minecraft:night_vision", 9600, 0));
        potion!(reg, "minecraft:invisibility", "invisibility", ("minecraft:invisibility", 3600, 0));
        potion!(reg, "minecraft:long_invisibility", "invisibility", ("minecraft:invisibility", 9600, 0));
        potion!(reg, "minecraft:leaping", "leaping", ("minecraft:jump_boost", 3600, 0));
        potion!(reg, "minecraft:long_leaping", "leaping", ("minecraft:jump_boost", 9600, 0));
        potion!(reg, "minecraft:strong_leaping", "leaping", ("minecraft:jump_boost", 1800, 1));
        potion!(reg, "minecraft:fire_resistance", "fire_resistance", ("minecraft:fire_resistance", 3600, 0));
        potion!(reg, "minecraft:long_fire_resistance", "fire_resistance", ("minecraft:fire_resistance", 9600, 0));
        potion!(reg, "minecraft:swiftness", "swiftness", ("minecraft:speed", 3600, 0));
        potion!(reg, "minecraft:long_swiftness", "swiftness", ("minecraft:speed", 9600, 0));
        potion!(reg, "minecraft:strong_swiftness", "swiftness", ("minecraft:speed", 1800, 1));
        potion!(reg, "minecraft:slowness", "slowness", ("minecraft:slowness", 1800, 0));
        potion!(reg, "minecraft:long_slowness", "slowness", ("minecraft:slowness", 4800, 0));
        potion!(reg, "minecraft:strong_slowness", "slowness", ("minecraft:slowness", 400, 3));
        potion!(reg, "minecraft:turtle_master", "turtle_master",
            ("minecraft:slowness", 400, 3), ("minecraft:resistance", 400, 2));
        potion!(reg, "minecraft:long_turtle_master", "turtle_master",
            ("minecraft:slowness", 800, 3), ("minecraft:resistance", 800, 2));
        potion!(reg, "minecraft:strong_turtle_master", "turtle_master",
            ("minecraft:slowness", 400, 5), ("minecraft:resistance", 400, 3));
        potion!(reg, "minecraft:water_breathing", "water_breathing", ("minecraft:water_breathing", 3600, 0));
        potion!(reg, "minecraft:long_water_breathing", "water_breathing", ("minecraft:water_breathing", 9600, 0));
        potion!(reg, "minecraft:healing", "healing", ("minecraft:instant_health", 1, 0));
        potion!(reg, "minecraft:strong_healing", "healing", ("minecraft:instant_health", 1, 1));
        potion!(reg, "minecraft:harming", "harming", ("minecraft:instant_damage", 1, 0));
        potion!(reg, "minecraft:strong_harming", "harming", ("minecraft:instant_damage", 1, 1));
        potion!(reg, "minecraft:poison", "poison", ("minecraft:poison", 900, 0));
        potion!(reg, "minecraft:long_poison", "poison", ("minecraft:poison", 1800, 0));
        potion!(reg, "minecraft:strong_poison", "poison", ("minecraft:poison", 432, 1));
        potion!(reg, "minecraft:regeneration", "regeneration", ("minecraft:regeneration", 900, 0));
        potion!(reg, "minecraft:long_regeneration", "regeneration", ("minecraft:regeneration", 1800, 0));
        potion!(reg, "minecraft:strong_regeneration", "regeneration", ("minecraft:regeneration", 450, 1));
        potion!(reg, "minecraft:strength", "strength", ("minecraft:strength", 3600, 0));
        potion!(reg, "minecraft:long_strength", "strength", ("minecraft:strength", 9600, 0));
        potion!(reg, "minecraft:strong_strength", "strength", ("minecraft:strength", 1800, 1));
        potion!(reg, "minecraft:weakness", "weakness", ("minecraft:weakness", 1800, 0));
        potion!(reg, "minecraft:long_weakness", "weakness", ("minecraft:weakness", 4800, 0));
        potion!(reg, "minecraft:luck", "luck", ("minecraft:luck", 6000, 0));
        potion!(reg, "minecraft:slow_falling", "slow_falling", ("minecraft:slow_falling", 1800, 0));
        potion!(reg, "minecraft:long_slow_falling", "slow_falling", ("minecraft:slow_falling", 4800, 0));
        potion!(reg, "minecraft:wind_charged", "wind_charged", ("minecraft:wind_charged", 3600, 0));
        potion!(reg, "minecraft:weaving", "weaving", ("minecraft:weaving", 3600, 0));
        potion!(reg, "minecraft:oozing", "oozing", ("minecraft:oozing", 3600, 0));
        potion!(reg, "minecraft:infested", "infested", ("minecraft:infested", 3600, 0));
        reg
    }

    /// MC datapack load path (same discovery pattern as
    /// `RecipeManager::from_resources`): start from the builtin registry
    /// (`Potions.java`) and overlay every `potion/*.json` found in the data
    /// packs. Vanilla 1.21.11 ships no `potion/` directory, so this returns
    /// the builtin table unchanged for the vanilla pack; datapacks can add
    /// or override potions.
    pub fn from_resources(rm: &ResourceManager) -> Self {
        let mut reg = Self::builtin();

        let converter = FileToIdConverter::json("potion");
        let map = converter.list_matching(rm);
        let mut loaded = 0usize;
        for (file_id, resource) in &map {
            let logical_id = converter.file_to_id(file_id);
            let id = logical_id.to_string();
            let Ok(content) = resource.read_to_string() else { continue };
            if let Some(def) = Self::parse_potion(&id, &content) {
                reg.register(def);
                loaded += 1;
            }
        }
        if loaded > 0 {
            tracing::info!("Loaded {} potion overrides/additions from data", loaded);
        }
        reg
    }

    /// Parse one `potion/*.json` (MC `Potion` codec: optional `name`,
    /// `effects` list of `MobEffectInstance` codec objects).
    fn parse_potion(id: &str, json_str: &str) -> Option<PotionDef> {
        let json: serde_json::Value = serde_json::from_str(json_str).ok()?;
        // MC 1.21.x potion JSON: { "name": ..., "effects": [...] }
        // (`name` is optional; pre-1.21 datapacks may omit it).
        let name = json
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                id.rsplit_once(':').map(|(_, p)| p.to_string()).unwrap_or_default()
            });
        let effects_arr = json.get("effects").and_then(|v| v.as_array())?;
        let mut effects = Vec::new();
        for e in effects_arr {
            effects.push(Self::parse_effect_instance(e)?);
        }
        Some(PotionDef { id: id.to_string(), name, effects })
    }

    /// MC `MobEffectInstance` codec: `id` (or legacy `effect`), plus the
    /// `Details` fields with their codec defaults (amplifier 0, duration 0,
    /// ambient false, show_particles true, show_icon = show_particles).
    fn parse_effect_instance(e: &serde_json::Value) -> Option<PotionEffect> {
        let id = e
            .get("id")
            .or_else(|| e.get("effect"))
            .and_then(|v| v.as_str())?
            .to_string();
        let amplifier = e.get("amplifier").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let duration = e.get("duration").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let ambient = e.get("ambient").and_then(|v| v.as_bool()).unwrap_or(false);
        let visible = e.get("show_particles").and_then(|v| v.as_bool()).unwrap_or(true);
        let show_icon = e.get("show_icon").and_then(|v| v.as_bool()).unwrap_or(visible);
        Some(PotionEffect { id, amplifier, duration, ambient, visible, show_icon })
    }

    /// Insert or replace a potion by id (datapack override semantics).
    pub fn register(&mut self, def: PotionDef) {
        if let Some(&idx) = self.by_id.get(&def.id) {
            self.potions[idx] = def;
        } else {
            let idx = self.potions.len();
            self.by_id.insert(def.id.clone(), idx);
            self.potions.push(def);
        }
    }

    /// Lookup by the id stored in `PotionContentsComponent.potion`
    /// (`minecraft:water`, `minecraft:healing`, ...). `minecraft:empty`
    /// (no potion, e.g. default tipped arrow) resolves to `None`.
    pub fn get(&self, id: &str) -> Option<&PotionDef> {
        if id == "minecraft:empty" {
            return None;
        }
        self.by_id.get(id).map(|&idx| &self.potions[idx])
    }

    pub fn len(&self) -> usize {
        self.potions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.potions.is_empty()
    }

    pub fn potions(&self) -> &[PotionDef] {
        &self.potions
    }
}

// ---------------------------------------------------------------------------
// Brewing — MC `PotionBrewing`
// ---------------------------------------------------------------------------

/// MC `PotionBrewing.Mix<Potion>` — potion + ingredient → potion.
#[derive(Clone, Debug, PartialEq)]
pub struct PotionMix {
    pub from: String,
    pub ingredient: String,
    pub to: String,
}

/// MC `PotionBrewing.Mix<Item>` — container item transform
/// (potion item + ingredient → other potion item, potion unchanged).
#[derive(Clone, Debug, PartialEq)]
pub struct ContainerMix {
    pub from: String,
    pub ingredient: String,
    pub to: String,
}

/// Result of a successful [`PotionBrewing::brew`].
#[derive(Clone, Debug, PartialEq)]
pub struct BrewOutput {
    /// Item of the resulting bottle stack (MC `PotionContents.createItemStack`).
    pub item: String,
    /// Potion id carried by the resulting stack.
    pub potion: String,
}

/// MC `PotionBrewing` — the brewing stand recipe tables.
#[derive(Clone, Debug, Default)]
pub struct PotionBrewing {
    /// MC `containers` — bottle items accepted by the stand's bottle slots.
    pub containers: Vec<String>,
    pub potion_mixes: Vec<PotionMix>,
    pub container_mixes: Vec<ContainerMix>,
}

impl PotionBrewing {
    /// MC `PotionBrewing.EMPTY`.
    pub fn empty() -> Self {
        Self::default()
    }

    /// MC `PotionBrewing.bootstrap` → `addVanillaMixes` (exact order and
    /// contents of the decompiled method, including `addStartMix` expansion
    /// into WATER→MUNDANE + AWKWARD→target pairs).
    pub fn vanilla() -> Self {
        let mut b = Self::empty();
        b.add_container("minecraft:potion");
        b.add_container("minecraft:splash_potion");
        b.add_container("minecraft:lingering_potion");
        b.add_container_recipe("minecraft:potion", "minecraft:gunpowder", "minecraft:splash_potion");
        b.add_container_recipe(
            "minecraft:splash_potion",
            "minecraft:dragon_breath",
            "minecraft:lingering_potion",
        );
        b.add_mix("minecraft:water", "minecraft:glowstone_dust", "minecraft:thick");
        b.add_mix("minecraft:water", "minecraft:redstone", "minecraft:mundane");
        b.add_mix("minecraft:water", "minecraft:nether_wart", "minecraft:awkward");
        b.add_start_mix("minecraft:breeze_rod", "minecraft:wind_charged");
        b.add_start_mix("minecraft:slime_block", "minecraft:oozing");
        b.add_start_mix("minecraft:stone", "minecraft:infested");
        b.add_start_mix("minecraft:cobweb", "minecraft:weaving");
        b.add_mix("minecraft:awkward", "minecraft:golden_carrot", "minecraft:night_vision");
        b.add_mix("minecraft:night_vision", "minecraft:redstone", "minecraft:long_night_vision");
        b.add_mix(
            "minecraft:night_vision",
            "minecraft:fermented_spider_eye",
            "minecraft:invisibility",
        );
        b.add_mix(
            "minecraft:long_night_vision",
            "minecraft:fermented_spider_eye",
            "minecraft:long_invisibility",
        );
        b.add_mix("minecraft:invisibility", "minecraft:redstone", "minecraft:long_invisibility");
        b.add_start_mix("minecraft:magma_cream", "minecraft:fire_resistance");
        b.add_mix("minecraft:fire_resistance", "minecraft:redstone", "minecraft:long_fire_resistance");
        b.add_start_mix("minecraft:rabbit_foot", "minecraft:leaping");
        b.add_mix("minecraft:leaping", "minecraft:redstone", "minecraft:long_leaping");
        b.add_mix("minecraft:leaping", "minecraft:glowstone_dust", "minecraft:strong_leaping");
        b.add_mix("minecraft:leaping", "minecraft:fermented_spider_eye", "minecraft:slowness");
        b.add_mix("minecraft:long_leaping", "minecraft:fermented_spider_eye", "minecraft:long_slowness");
        b.add_mix("minecraft:slowness", "minecraft:redstone", "minecraft:long_slowness");
        b.add_mix("minecraft:slowness", "minecraft:glowstone_dust", "minecraft:strong_slowness");
        b.add_mix("minecraft:awkward", "minecraft:turtle_helmet", "minecraft:turtle_master");
        b.add_mix("minecraft:turtle_master", "minecraft:redstone", "minecraft:long_turtle_master");
        b.add_mix(
            "minecraft:turtle_master",
            "minecraft:glowstone_dust",
            "minecraft:strong_turtle_master",
        );
        b.add_mix("minecraft:swiftness", "minecraft:fermented_spider_eye", "minecraft:slowness");
        b.add_mix(
            "minecraft:long_swiftness",
            "minecraft:fermented_spider_eye",
            "minecraft:long_slowness",
        );
        b.add_start_mix("minecraft:sugar", "minecraft:swiftness");
        b.add_mix("minecraft:swiftness", "minecraft:redstone", "minecraft:long_swiftness");
        b.add_mix("minecraft:swiftness", "minecraft:glowstone_dust", "minecraft:strong_swiftness");
        b.add_mix("minecraft:awkward", "minecraft:pufferfish", "minecraft:water_breathing");
        b.add_mix(
            "minecraft:water_breathing",
            "minecraft:redstone",
            "minecraft:long_water_breathing",
        );
        b.add_start_mix("minecraft:glistering_melon_slice", "minecraft:healing");
        b.add_mix("minecraft:healing", "minecraft:glowstone_dust", "minecraft:strong_healing");
        b.add_mix("minecraft:healing", "minecraft:fermented_spider_eye", "minecraft:harming");
        b.add_mix(
            "minecraft:strong_healing",
            "minecraft:fermented_spider_eye",
            "minecraft:strong_harming",
        );
        b.add_mix("minecraft:harming", "minecraft:glowstone_dust", "minecraft:strong_harming");
        b.add_mix("minecraft:poison", "minecraft:fermented_spider_eye", "minecraft:harming");
        b.add_mix("minecraft:long_poison", "minecraft:fermented_spider_eye", "minecraft:harming");
        b.add_mix(
            "minecraft:strong_poison",
            "minecraft:fermented_spider_eye",
            "minecraft:strong_harming",
        );
        b.add_start_mix("minecraft:spider_eye", "minecraft:poison");
        b.add_mix("minecraft:poison", "minecraft:redstone", "minecraft:long_poison");
        b.add_mix("minecraft:poison", "minecraft:glowstone_dust", "minecraft:strong_poison");
        b.add_start_mix("minecraft:ghast_tear", "minecraft:regeneration");
        b.add_mix("minecraft:regeneration", "minecraft:redstone", "minecraft:long_regeneration");
        b.add_mix(
            "minecraft:regeneration",
            "minecraft:glowstone_dust",
            "minecraft:strong_regeneration",
        );
        b.add_start_mix("minecraft:blaze_powder", "minecraft:strength");
        b.add_mix("minecraft:strength", "minecraft:redstone", "minecraft:long_strength");
        b.add_mix("minecraft:strength", "minecraft:glowstone_dust", "minecraft:strong_strength");
        b.add_mix("minecraft:water", "minecraft:fermented_spider_eye", "minecraft:weakness");
        b.add_mix("minecraft:weakness", "minecraft:redstone", "minecraft:long_weakness");
        b.add_mix("minecraft:awkward", "minecraft:phantom_membrane", "minecraft:slow_falling");
        b.add_mix("minecraft:slow_falling", "minecraft:redstone", "minecraft:long_slow_falling");
        b
    }

    /// MC `Builder.addContainer`.
    pub fn add_container(&mut self, item: &str) {
        self.containers.push(item.to_string());
    }

    /// MC `Builder.addContainerRecipe`.
    pub fn add_container_recipe(&mut self, from: &str, ingredient: &str, to: &str) {
        self.container_mixes.push(ContainerMix {
            from: from.to_string(),
            ingredient: ingredient.to_string(),
            to: to.to_string(),
        });
    }

    /// MC `Builder.addMix`.
    pub fn add_mix(&mut self, from: &str, ingredient: &str, to: &str) {
        self.potion_mixes.push(PotionMix {
            from: from.to_string(),
            ingredient: ingredient.to_string(),
            to: to.to_string(),
        });
    }

    /// MC `Builder.addStartMix` — expands into
    /// `WATER + ingredient → MUNDANE` and `AWKWARD + ingredient → potion`.
    pub fn add_start_mix(&mut self, ingredient: &str, to: &str) {
        self.add_mix("minecraft:water", ingredient, "minecraft:mundane");
        self.add_mix("minecraft:awkward", ingredient, to);
    }

    /// MC `isIngredient` — valid in the stand's ingredient slot.
    pub fn is_ingredient(&self, item: &str) -> bool {
        self.is_container_ingredient(item) || self.is_potion_ingredient(item)
    }

    /// MC `isContainerIngredient`.
    pub fn is_container_ingredient(&self, item: &str) -> bool {
        self.container_mixes.iter().any(|m| m.ingredient == item)
    }

    /// MC `isPotionIngredient`.
    pub fn is_potion_ingredient(&self, item: &str) -> bool {
        self.potion_mixes.iter().any(|m| m.ingredient == item)
    }

    /// MC `isBrewablePotion` — potion appears as a mix output (used for the
    /// creative inventory / advancement checks).
    pub fn is_brewable_potion(&self, potion: &str) -> bool {
        self.potion_mixes.iter().any(|m| m.to == potion)
    }

    /// MC `isContainer` — item accepted in the bottle slots.
    pub fn is_container(&self, item: &str) -> bool {
        self.containers.iter().any(|c| c == item)
    }

    /// MC `hasMix` — can this bottle stack + ingredient produce anything?
    /// (Brewing stand fuel/progress gate.)
    pub fn has_mix(&self, bottle_item: &str, bottle_potion: Option<&str>, ingredient: &str) -> bool {
        if !self.is_container(bottle_item) {
            return false;
        }
        self.has_container_mix(bottle_item, ingredient)
            || self.has_potion_mix(bottle_potion, ingredient)
    }

    /// MC `hasContainerMix`.
    pub fn has_container_mix(&self, bottle_item: &str, ingredient: &str) -> bool {
        self.container_mixes
            .iter()
            .any(|m| m.from == bottle_item && m.ingredient == ingredient)
    }

    /// MC `hasPotionMix`.
    pub fn has_potion_mix(&self, bottle_potion: Option<&str>, ingredient: &str) -> bool {
        let Some(potion) = bottle_potion else { return false };
        self.potion_mixes
            .iter()
            .any(|m| m.from == potion && m.ingredient == ingredient)
    }

    /// MC `PotionBrewing.mix(ingredient, bottle)` — apply one brewing step.
    ///
    /// Container mixes transform the *item* and keep the potion
    /// (potion + gunpowder → splash potion of the same potion); potion mixes
    /// transform the *potion* and keep the item (awkward + glistering melon
    /// → potion of healing). Returns `None` when nothing changes.
    pub fn brew(
        &self,
        bottle_item: &str,
        bottle_potion: Option<&str>,
        ingredient: &str,
    ) -> Option<BrewOutput> {
        if ingredient.is_empty() {
            return None;
        }
        let Some(potion) = bottle_potion else { return None };

        // Container mixes first (MC iterates containerMixes before potionMixes).
        for m in &self.container_mixes {
            if m.from == bottle_item && m.ingredient == ingredient {
                return Some(BrewOutput { item: m.to.clone(), potion: potion.to_string() });
            }
        }
        for m in &self.potion_mixes {
            if m.from == potion && m.ingredient == ingredient {
                return Some(BrewOutput { item: bottle_item.to_string(), potion: m.to.clone() });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_data::{Identifier, MemoryPackResources, PackType};
    use std::sync::Arc;

    // ── Registry: builtin parity with Potions.java ────────────────────

    #[test]
    fn test_builtin_registry_size_and_lookup() {
        let reg = PotionRegistry::builtin();
        assert_eq!(reg.len(), 46, "Potions.java registers 46 potions");
        let water = reg.get("minecraft:water").unwrap();
        assert!(water.effects.is_empty());
        assert_eq!(water.name, "water");
        let healing = reg.get("minecraft:healing").unwrap();
        assert_eq!(healing.effects.len(), 1);
        assert_eq!(healing.effects[0].id, "minecraft:instant_health");
        assert_eq!(healing.effects[0].duration, 1);
        assert_eq!(healing.effects[0].amplifier, 0);
        let strong_healing = reg.get("minecraft:strong_healing").unwrap();
        assert_eq!(strong_healing.effects[0].amplifier, 1);
        // Long/strong name stems match MC Potion(name, ...).
        assert_eq!(reg.get("minecraft:long_night_vision").unwrap().name, "night_vision");
        assert_eq!(reg.get("minecraft:strong_swiftness").unwrap().name, "swiftness");
        // Unknown / empty ids.
        assert!(reg.get("minecraft:empty").is_none());
        assert!(reg.get("minecraft:nope").is_none());
    }

    #[test]
    fn test_builtin_potion_effects_match_mc() {
        let reg = PotionRegistry::builtin();
        // Spot-check durations/amplifiers against Potions.java.
        let check = |id: &str, effect: &str, duration: i32, amplifier: i32| {
            let def = reg.get(id).unwrap_or_else(|| panic!("{id}"));
            assert!(
                def.effects
                    .iter()
                    .any(|e| e.id == effect && e.duration == duration && e.amplifier == amplifier),
                "{id}: expected {effect} d={duration} a={amplifier}, got {:?}",
                def.effects
            );
        };
        check("minecraft:night_vision", "minecraft:night_vision", 3600, 0);
        check("minecraft:long_night_vision", "minecraft:night_vision", 9600, 0);
        check("minecraft:strong_leaping", "minecraft:jump_boost", 1800, 1);
        check("minecraft:strong_slowness", "minecraft:slowness", 400, 3);
        check("minecraft:strong_poison", "minecraft:poison", 432, 1);
        check("minecraft:strong_regeneration", "minecraft:regeneration", 450, 1);
        check("minecraft:luck", "minecraft:luck", 6000, 0);
        // Turtle Master carries two effects.
        let tm = reg.get("minecraft:turtle_master").unwrap();
        assert_eq!(tm.effects.len(), 2);
        check("minecraft:turtle_master", "minecraft:slowness", 400, 3);
        check("minecraft:turtle_master", "minecraft:resistance", 400, 2);
    }

    #[test]
    fn test_has_instant_effects() {
        let reg = PotionRegistry::builtin();
        assert!(reg.get("minecraft:healing").unwrap().has_instant_effects());
        assert!(reg.get("minecraft:harming").unwrap().has_instant_effects());
        assert!(!reg.get("minecraft:poison").unwrap().has_instant_effects());
        assert!(!reg.get("minecraft:water").unwrap().has_instant_effects());
    }

    // ── Registry: data-driven loading (recipe.rs pattern) ─────────────

    fn fixture_manager() -> ResourceManager {
        let mut pack = MemoryPackResources::new("test_pack");
        // Datapack override: stronger swiftness.
        pack.insert(
            PackType::ServerData,
            Identifier::new("minecraft", "potion/swiftness.json"),
            br#"{"name": "swiftness", "effects": [
                {"id": "minecraft:speed", "amplifier": 2, "duration": 7200}
            ]}"#,
        );
        // Datapack addition: a custom potion with full flag set.
        pack.insert(
            PackType::ServerData,
            Identifier::new("minecraft", "potion/hero.json"),
            br#"{"name": "hero", "effects": [
                {"id": "minecraft:hero_of_the_village", "amplifier": 0, "duration": 400,
                 "ambient": true, "show_particles": false}
            ]}"#,
        );
        ResourceManager::new(PackType::ServerData, vec![Arc::new(pack)])
    }

    #[test]
    fn test_from_resources_overrides_and_adds() {
        let reg = PotionRegistry::from_resources(&fixture_manager());
        // Override took effect.
        let swift = reg.get("minecraft:swiftness").unwrap();
        assert_eq!(swift.effects.len(), 1);
        assert_eq!(swift.effects[0].amplifier, 2);
        assert_eq!(swift.effects[0].duration, 7200);
        // Addition is present; builtin count + 1.
        assert_eq!(reg.len(), 47);
        let hero = reg.get("minecraft:hero").unwrap();
        assert_eq!(hero.name, "hero");
        let e = &hero.effects[0];
        assert_eq!(e.id, "minecraft:hero_of_the_village");
        assert!(e.ambient);
        assert!(!e.visible);
        // show_icon defaults to show_particles per the MC codec.
        assert!(!e.show_icon);
        // Untouched builtins survive.
        assert_eq!(reg.get("minecraft:awkward").unwrap().effects.len(), 0);
    }

    #[test]
    fn test_from_resources_empty_falls_back_to_builtin() {
        // No potion data at all -> exactly the builtin table (this is the
        // vanilla 1.21.11 situation: no data/minecraft/potion directory).
        let pack = MemoryPackResources::new("empty_pack");
        let rm = ResourceManager::new(PackType::ServerData, vec![Arc::new(pack)]);
        let reg = PotionRegistry::from_resources(&rm);
        assert_eq!(reg.len(), 46);
        assert!(reg.get("minecraft:water").is_some());
    }

    #[test]
    fn test_from_resources_real_data_if_available() {
        // Mirrors recipe.rs integration: when the vanilla data root exists,
        // loading must succeed. Vanilla ships no potion JSONs, so the result
        // equals the builtin table.
        let Ok(root) = metavox_data::discover_vanilla_root() else { return };
        let repo = metavox_data::PackRepository::with_vanilla(root);
        let rm = ResourceManager::from_repository(&repo, PackType::ServerData);
        let reg = PotionRegistry::from_resources(&rm);
        assert!(reg.len() >= 46);
        assert!(reg.get("minecraft:water").is_some());
        assert!(reg.get("minecraft:strong_harming").is_some());
    }

    // ── Brewing tables ────────────────────────────────────────────────

    #[test]
    fn test_vanilla_brewing_tables() {
        let b = PotionBrewing::vanilla();
        assert_eq!(b.containers.len(), 3);
        assert!(b.is_container("minecraft:potion"));
        assert!(b.is_container("minecraft:splash_potion"));
        assert!(b.is_container("minecraft:lingering_potion"));
        assert!(!b.is_container("minecraft:glass_bottle"));
        // Ingredient classification (MC isIngredient).
        assert!(b.is_ingredient("minecraft:nether_wart"));
        assert!(b.is_ingredient("minecraft:gunpowder"));
        assert!(b.is_ingredient("minecraft:dragon_breath"));
        assert!(!b.is_ingredient("minecraft:dirt"));
        assert!(b.is_potion_ingredient("minecraft:redstone"));
        assert!(b.is_container_ingredient("minecraft:gunpowder"));
        // addStartMix expanded both halves.
        assert!(b.has_potion_mix(Some("minecraft:water"), "minecraft:sugar"));
        assert!(b.has_potion_mix(Some("minecraft:awkward"), "minecraft:sugar"));
    }

    #[test]
    fn test_brew_base_chain() {
        let b = PotionBrewing::vanilla();
        // water + nether wart -> awkward
        let out = b.brew("minecraft:potion", Some("minecraft:water"), "minecraft:nether_wart").unwrap();
        assert_eq!(out.item, "minecraft:potion");
        assert_eq!(out.potion, "minecraft:awkward");
        // awkward + glistering melon -> healing
        let out = b.brew("minecraft:potion", Some("minecraft:awkward"), "minecraft:glistering_melon_slice").unwrap();
        assert_eq!(out.potion, "minecraft:healing");
        // healing + glowstone -> strong healing
        let out = b.brew("minecraft:potion", Some("minecraft:healing"), "minecraft:glowstone_dust").unwrap();
        assert_eq!(out.potion, "minecraft:strong_healing");
        // healing + fermented spider eye -> harming
        let out = b
            .brew("minecraft:potion", Some("minecraft:healing"), "minecraft:fermented_spider_eye")
            .unwrap();
        assert_eq!(out.potion, "minecraft:harming");
    }

    #[test]
    fn test_brew_full_chains() {
        let b = PotionBrewing::vanilla();
        // awkward + sugar -> swiftness; + redstone -> long; splash form too.
        let out = b.brew("minecraft:potion", Some("minecraft:awkward"), "minecraft:sugar").unwrap();
        assert_eq!(out.potion, "minecraft:swiftness");
        let out = b.brew("minecraft:potion", Some("minecraft:swiftness"), "minecraft:redstone").unwrap();
        assert_eq!(out.potion, "minecraft:long_swiftness");
        let out = b
            .brew("minecraft:splash_potion", Some("minecraft:swiftness"), "minecraft:glowstone_dust")
            .unwrap();
        assert_eq!(out.item, "minecraft:splash_potion");
        assert_eq!(out.potion, "minecraft:strong_swiftness");
        // awkward + blaze powder -> strength (addStartMix).
        let out = b.brew("minecraft:potion", Some("minecraft:awkward"), "minecraft:blaze_powder").unwrap();
        assert_eq!(out.potion, "minecraft:strength");
        // water + fermented spider eye -> weakness (direct from water).
        let out = b
            .brew("minecraft:potion", Some("minecraft:water"), "minecraft:fermented_spider_eye")
            .unwrap();
        assert_eq!(out.potion, "minecraft:weakness");
        // 1.21 trail effects: awkward + breeze rod -> wind charged.
        let out = b.brew("minecraft:potion", Some("minecraft:awkward"), "minecraft:breeze_rod").unwrap();
        assert_eq!(out.potion, "minecraft:wind_charged");
    }

    #[test]
    fn test_brew_container_transform_keeps_potion() {
        let b = PotionBrewing::vanilla();
        // potion (any contents) + gunpowder -> splash of the same potion.
        let out = b.brew("minecraft:potion", Some("minecraft:healing"), "minecraft:gunpowder").unwrap();
        assert_eq!(out.item, "minecraft:splash_potion");
        assert_eq!(out.potion, "minecraft:healing");
        // splash + dragon breath -> lingering of the same potion.
        let out = b
            .brew("minecraft:splash_potion", Some("minecraft:healing"), "minecraft:dragon_breath")
            .unwrap();
        assert_eq!(out.item, "minecraft:lingering_potion");
        assert_eq!(out.potion, "minecraft:healing");
    }

    #[test]
    fn test_brew_no_mix_returns_none() {
        let b = PotionBrewing::vanilla();
        // Wrong ingredient.
        assert!(b.brew("minecraft:potion", Some("minecraft:water"), "minecraft:dirt").is_none());
        // No potion contents (MC Optional.empty -> unchanged).
        assert!(b.brew("minecraft:potion", None, "minecraft:nether_wart").is_none());
        // Empty ingredient (MC returns the bottle unchanged).
        assert!(b.brew("minecraft:potion", Some("minecraft:water"), "").is_none());
        // Terminal potion with no further mix.
        assert!(b.brew("minecraft:potion", Some("minecraft:luck"), "minecraft:redstone").is_none());
        // has_mix gate matches brew results.
        assert!(b.has_mix("minecraft:potion", Some("minecraft:water"), "minecraft:nether_wart"));
        assert!(!b.has_mix("minecraft:glass_bottle", Some("minecraft:water"), "minecraft:nether_wart"));
        assert!(b.has_mix("minecraft:potion", Some("minecraft:healing"), "minecraft:gunpowder"));
    }

    #[test]
    fn test_is_brewable_potion() {
        let b = PotionBrewing::vanilla();
        assert!(b.is_brewable_potion("minecraft:awkward"));
        assert!(b.is_brewable_potion("minecraft:healing"));
        assert!(!b.is_brewable_potion("minecraft:luck")); // never a mix output
        assert!(!b.is_brewable_potion("minecraft:water"));
    }
}
