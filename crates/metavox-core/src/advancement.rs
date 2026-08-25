//! Advancement system — MC Advancement + PlayerAdvancements equivalent.

use metavox_data::{FileToIdConverter, ResourceManager};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Deserialize)]
pub struct AdvancementDisplay {
    pub title: TextComponent,
    pub description: TextComponent,
    pub icon: Option<IconDef>,
    pub background: Option<String>,
    #[serde(default)]
    pub show_toast: bool,
    #[serde(default)]
    pub announce_to_chat: bool,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum TextComponent {
    Translate { translate: String },
    Plain(String),
}

impl TextComponent {
    pub fn text(&self) -> &str {
        match self {
            TextComponent::Translate { translate } => translate,
            TextComponent::Plain(s) => s,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct IconDef {
    pub id: String,
    #[serde(default = "default_count")]
    pub count: i32,
}

fn default_count() -> i32 {
    1
}

#[derive(Debug, Clone, Deserialize)]
pub struct CriterionDef {
    pub trigger: String,
    pub conditions: Option<serde_json::Value>,
}

/// MC `AdvancementRewards` — `{"experience": .., "loot": [..],
/// "recipes": [..], "function": ".."}`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AdvancementRewards {
    /// MC `AdvancementRewards.experience` — XP points granted on completion
    /// (`ServerPlayer.giveExperiencePoints`).
    #[serde(default, rename = "experience")]
    pub xp: i32,
    /// MC `AdvancementRewards.loot` — loot tables rolled on completion.
    #[serde(default)]
    pub loot: Vec<String>,
    /// MC `AdvancementRewards.recipes` — recipes unlocked on completion.
    #[serde(default)]
    pub recipes: Vec<String>,
    /// MC `AdvancementRewards.function` — a function run on completion.
    #[serde(default)]
    pub function: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AdvancementDef {
    pub parent: Option<String>,
    #[serde(default)]
    pub criteria: HashMap<String, CriterionDef>,
    pub display: Option<AdvancementDisplay>,
    #[serde(default)]
    pub requirements: Vec<Vec<String>>,
    pub rewards: Option<AdvancementRewards>,
}

/// A loaded advancement with its resolved tree position.
#[derive(Debug, Clone)]
pub struct Advancement {
    pub id: String,
    pub parent: Option<String>,
    pub display: Option<AdvancementDisplay>,
    pub criteria: HashMap<String, CriterionDef>,
    /// DNF: outer = AND, inner = OR.
    pub requirements: Vec<Vec<String>>,
    pub rewards: AdvancementRewards,
    pub children: Vec<String>,
}

/// Trigger types we actively evaluate — every registry id in MC
/// `CriteriaTriggers` (1.21.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    AllayDropItemOnBlock,
    AnyBlockUse,
    AvoidVibration,
    BeeNestDestroyed,
    BredAnimals,
    BrewedPotion,
    ChangedDimension,
    ChanneledLightning,
    ConstructBeacon,
    ConsumeItem,
    CrafterRecipeCrafted,
    CuredZombieVillager,
    DefaultBlockUse,
    EffectsChanged,
    EnchantedItem,
    EnterBlock,
    EntityHurtPlayer,
    EntityKilledPlayer,
    FallAfterExplosion,
    FallFromHeight,
    FilledBucket,
    FishingRodHooked,
    HeroOfTheVillage,
    Impossible,
    InventoryChanged,
    ItemDurabilityChanged,
    ItemUsedOnBlock,
    KilledByArrow,
    KillMobNearSculkCatalyst,
    Levitation,
    LightningStrike,
    Location,
    NetherTravel,
    PlacedBlock,
    PlayerGeneratesContainerLoot,
    PlayerHurtEntity,
    PlayerInteractedWithEntity,
    PlayerKilledEntity,
    PlayerShearedEquipment,
    RecipeCrafted,
    RecipeUnlocked,
    RideEntityInLava,
    ShotCrossbow,
    SleptInBed,
    SlideDownBlock,
    SpearMobs,
    StartedRiding,
    SummonedEntity,
    TameAnimal,
    TargetHit,
    ThrownItemPickedUpByEntity,
    ThrownItemPickedUpByPlayer,
    Tick,
    Trade,
    UsedEnderEye,
    UsedTotem,
    UsingItem,
    VoluntaryExile,
    Other,
}

impl TriggerKind {
    /// Registry id lookup — MC `CriteriaTriggers` field → registry id.
    pub fn from_str(s: &str) -> Self {
        match s {
            "minecraft:allay_drop_item_on_block" => Self::AllayDropItemOnBlock,
            "minecraft:any_block_use" => Self::AnyBlockUse,
            "minecraft:avoid_vibration" => Self::AvoidVibration,
            "minecraft:bee_nest_destroyed" => Self::BeeNestDestroyed,
            "minecraft:bred_animals" => Self::BredAnimals,
            "minecraft:brewed_potion" => Self::BrewedPotion,
            "minecraft:changed_dimension" => Self::ChangedDimension,
            "minecraft:channeled_lightning" => Self::ChanneledLightning,
            "minecraft:construct_beacon" => Self::ConstructBeacon,
            "minecraft:consume_item" => Self::ConsumeItem,
            "minecraft:crafter_recipe_crafted" => Self::CrafterRecipeCrafted,
            "minecraft:cured_zombie_villager" => Self::CuredZombieVillager,
            "minecraft:default_block_use" => Self::DefaultBlockUse,
            "minecraft:effects_changed" => Self::EffectsChanged,
            "minecraft:enchanted_item" => Self::EnchantedItem,
            "minecraft:enter_block" => Self::EnterBlock,
            "minecraft:entity_hurt_player" => Self::EntityHurtPlayer,
            "minecraft:entity_killed_player" => Self::EntityKilledPlayer,
            "minecraft:fall_after_explosion" => Self::FallAfterExplosion,
            "minecraft:fall_from_height" => Self::FallFromHeight,
            "minecraft:filled_bucket" => Self::FilledBucket,
            "minecraft:fishing_rod_hooked" => Self::FishingRodHooked,
            "minecraft:hero_of_the_village" => Self::HeroOfTheVillage,
            "minecraft:impossible" => Self::Impossible,
            "minecraft:inventory_changed" => Self::InventoryChanged,
            "minecraft:item_durability_changed" => Self::ItemDurabilityChanged,
            "minecraft:item_used_on_block" => Self::ItemUsedOnBlock,
            "minecraft:killed_by_arrow" => Self::KilledByArrow,
            "minecraft:kill_mob_near_sculk_catalyst" => Self::KillMobNearSculkCatalyst,
            "minecraft:levitation" => Self::Levitation,
            "minecraft:lightning_strike" => Self::LightningStrike,
            "minecraft:location" => Self::Location,
            "minecraft:nether_travel" => Self::NetherTravel,
            "minecraft:placed_block" => Self::PlacedBlock,
            "minecraft:player_generates_container_loot" => Self::PlayerGeneratesContainerLoot,
            "minecraft:player_hurt_entity" => Self::PlayerHurtEntity,
            "minecraft:player_interacted_with_entity" => Self::PlayerInteractedWithEntity,
            "minecraft:player_killed_entity" => Self::PlayerKilledEntity,
            "minecraft:player_sheared_equipment" => Self::PlayerShearedEquipment,
            "minecraft:recipe_crafted" => Self::RecipeCrafted,
            "minecraft:recipe_unlocked" => Self::RecipeUnlocked,
            "minecraft:ride_entity_in_lava" => Self::RideEntityInLava,
            "minecraft:shot_crossbow" => Self::ShotCrossbow,
            "minecraft:slept_in_bed" => Self::SleptInBed,
            "minecraft:slide_down_block" => Self::SlideDownBlock,
            "minecraft:spear_mobs" => Self::SpearMobs,
            "minecraft:started_riding" => Self::StartedRiding,
            "minecraft:summoned_entity" => Self::SummonedEntity,
            "minecraft:tame_animal" => Self::TameAnimal,
            "minecraft:target_hit" => Self::TargetHit,
            "minecraft:thrown_item_picked_up_by_entity" => Self::ThrownItemPickedUpByEntity,
            "minecraft:thrown_item_picked_up_by_player" => Self::ThrownItemPickedUpByPlayer,
            "minecraft:tick" => Self::Tick,
            "minecraft:villager_trade" => Self::Trade,
            "minecraft:used_ender_eye" => Self::UsedEnderEye,
            "minecraft:used_totem" => Self::UsedTotem,
            "minecraft:using_item" => Self::UsingItem,
            "minecraft:voluntary_exile" => Self::VoluntaryExile,
            _ => Self::Other,
        }
    }
}

/// Manages all loaded advancements and per-player progress.
pub struct AdvancementManager {
    pub advancements: HashMap<String, Advancement>,
    /// Root advancements (no parent) — entry points for each tab.
    pub roots: Vec<String>,
}

impl AdvancementManager {
    pub fn empty() -> Self {
        Self {
            advancements: HashMap::new(),
            roots: Vec::new(),
        }
    }

    /// MC ServerAdvancementManager: scan advancement/**/*.json via FileToIdConverter.
    pub fn from_resources(rm: &ResourceManager) -> Self {
        let converter = FileToIdConverter::json("advancement");
        let map = converter.list_matching(rm);
        let mut defs: HashMap<String, AdvancementDef> = HashMap::new();

        for (file_id, resource) in &map {
            let logical_id = converter.file_to_id(file_id);
            let id = logical_id.to_string();
            let Ok(content) = resource.read_to_string() else { continue };
            if let Ok(def) = serde_json::from_str::<AdvancementDef>(&content) {
                defs.insert(id, def);
            }
        }

        Self::build_from_defs(defs)
    }

    fn build_from_defs(defs: HashMap<String, AdvancementDef>) -> Self {
        let mut advancements: HashMap<String, Advancement> = HashMap::new();
        for (id, def) in &defs {
            advancements.insert(
                id.clone(),
                Advancement {
                    id: id.clone(),
                    parent: def.parent.clone(),
                    display: def.display.clone(),
                    criteria: def.criteria.clone(),
                    requirements: if def.requirements.is_empty() {
                        def.criteria.keys().map(|k| vec![k.clone()]).collect()
                    } else {
                        def.requirements.clone()
                    },
                    rewards: def.rewards.clone().unwrap_or_default(),
                    children: Vec::new(),
                },
            );
        }

        let ids: Vec<String> = advancements.keys().cloned().collect();
        for id in &ids {
            if let Some(parent) = advancements[id].parent.clone() {
                if let Some(p) = advancements.get_mut(&parent) {
                    p.children.push(id.clone());
                }
            }
        }

        let roots: Vec<String> = advancements
            .values()
            .filter(|a| a.parent.is_none())
            .map(|a| a.id.clone())
            .collect();

        tracing::info!("Loaded {} advancements", advancements.len());
        Self { advancements, roots }
    }
}

/// Per-player advancement progress (MC PlayerAdvancements).
pub struct PlayerAdvancements {
    /// Criteria that have been granted: advancement_id → set of criterion names.
    pub progress: HashMap<String, HashSet<String>>,
    /// Fully completed advancements.
    pub completed: HashSet<String>,
    /// Recipes unlocked through advancement rewards.
    pub unlocked_recipes: HashSet<String>,
}

impl Default for PlayerAdvancements {
    fn default() -> Self {
        Self {
            progress: HashMap::new(),
            completed: HashSet::new(),
            unlocked_recipes: HashSet::new(),
        }
    }
}

/// Result of granting a criterion.
pub struct GrantResult {
    /// Advancement was fully completed this tick.
    pub newly_completed: Vec<String>,
    /// Recipes unlocked from rewards.
    pub unlocked_recipes: Vec<String>,
    /// XP points from completed advancements' rewards (MC
    /// `AdvancementRewards.experience` — `giveExperiencePoints`).
    pub xp: i32,
    /// Loot table ids from completed advancements' rewards (rolled on
    /// completion, MC `AdvancementRewards.loot`).
    pub loot: Vec<String>,
    /// Function id from completed advancements' rewards (run on completion,
    /// MC `AdvancementRewards.function`).
    pub function: Option<String>,
    /// (advancement id, criterion) pairs actually granted — the server
    /// forwards these to the client for toasts (MC advancement packets).
    pub granted: Vec<(String, String)>,
}

/// Engine-side view of an event the advancement triggers evaluate: entity
/// type id (`minecraft:` form), optional baby/variant, the held item, the
/// event position, the player position, and the block/biome/dimension at
/// the event position. Fields that cannot be evaluated are left `None` and
/// their predicates are skipped (best effort).
#[derive(Clone, Copy)]
pub struct MatchCtx<'a> {
    pub entity_type: &'a str,
    pub baby: Option<bool>,
    pub variant: Option<&'a str>,
    pub item: Option<&'a str>,
    pub pos: Option<[f64; 3]>,
    pub player_pos: Option<[f64; 3]>,
    pub block: Option<&'a str>,
    pub biome: Option<&'a str>,
    pub dimension: Option<&'a str>,
    /// The direct attacker entity type for damage predicates (MC
    /// `DamageSourcePredicate.direct_entity`).
    pub attacker: Option<&'a str>,
}

impl<'a> MatchCtx<'a> {
    /// All-empty context (entity type is the empty string — only
    /// entity predicates without a `type` field can match).
    pub fn blank() -> Self {
        Self {
            entity_type: "",
            baby: None,
            variant: None,
            item: None,
            pos: None,
            player_pos: None,
            block: None,
            biome: None,
            dimension: None,
            attacker: None,
        }
    }
}

// ── Condition-matching helpers (MC *Predicate JSON shapes) ────────────

/// Strip the `minecraft:` namespace from a registry id.
fn strip_ns(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// MC `MinMaxBounds` — `{"min": .., "max": ..}` or a plain exact number.
fn minmax_matches(mm: &Value, value: f64) -> bool {
    if let Some(v) = mm.as_f64() {
        return value == v;
    }
    if let Some(min) = mm.get("min").and_then(|v| v.as_f64()) {
        if value < min {
            return false;
        }
    }
    if let Some(max) = mm.get("max").and_then(|v| v.as_f64()) {
        if value > max {
            return false;
        }
    }
    true
}

/// Best-effort tag membership (`#minecraft:tag`). Covers the entity/item
/// tags the vanilla advancements test against; unknown tags fall back to a
/// substring check so singular/plural id pairs still match.
fn tag_matches(tag: &str, id: &str) -> bool {
    let path = strip_ns(id);
    match strip_ns(tag) {
        "raiders" => matches!(path, "pillager" | "ravager" | "vindicator" | "witch"),
        "skeletons" => matches!(path, "skeleton" | "stray" | "wither_skeleton" | "bogged"),
        "zombies" => matches!(
            path,
            "zombie" | "husk" | "drowned" | "zombie_villager" | "zombified_piglin"
        ),
        "undead" => matches!(
            path,
            "skeleton"
                | "stray"
                | "wither_skeleton"
                | "bogged"
                | "zombie"
                | "husk"
                | "drowned"
                | "zombie_villager"
                | "zombified_piglin"
                | "wither"
                | "phantom"
                | "skeleton_horse"
                | "zombie_horse"
                | "zoglin"
        ),
        "arthropod" => matches!(path, "spider" | "cave_spider" | "bee" | "silverfish" | "endermite"),
        "illager" => matches!(path, "evoker" | "illusioner" | "pillager" | "ravager" | "vindicator" | "witch"),
        "fishes" => matches!(path, "cod" | "salmon" | "tropical_fish" | "pufferfish"),
        "logs" => {
            path.ends_with("_log")
                || path.ends_with("_stem")
                || matches!(path, "log" | "crimson_stem" | "warped_stem")
        }
        "planks" => path.ends_with("_planks"),
        "wool" => path.ends_with("_wool"),
        "beehives" => path == "bee_nest" || path == "beehive",
        "sniffer_food" => path == "torchflower_seeds",
        "wolf_food" => matches!(
            path,
            "beef"
                | "chicken"
                | "cooked_beef"
                | "cooked_chicken"
                | "cooked_mutton"
                | "cooked_porkchop"
                | "cooked_rabbit"
                | "mutton"
                | "porkchop"
                | "rabbit"
                | "rotten_flesh"
                | "cod"
                | "cooked_cod"
                | "salmon"
                | "cooked_salmon"
                | "tropical_fish"
                | "pufferfish"
                | "rabbit_stew"
        ),
        "cat_food" => path == "cod" || path == "salmon",
        "fox_food" => path == "sweet_berries" || path == "glow_berries",
        "horse_food" => matches!(
            path,
            "wheat" | "sugar" | "hay_block" | "apple" | "carrot" | "golden_carrot"
                | "golden_apple" | "enchanted_golden_apple"
        ),
        "pig_food" => matches!(path, "carrot" | "potato" | "beetroot"),
        "axolotl_food" => path == "tropical_fish_bucket",
        "frog_food" => path == "slime_ball",
        "camel_food" => path == "cactus",
        "armadillo_food" => path == "spider_eye",
        "bee_food" => matches!(
            path,
            "dandelion"
                | "poppy"
                | "blue_orchid"
                | "allium"
                | "azure_bluet"
                | "red_tulip"
                | "orange_tulip"
                | "white_tulip"
                | "pink_tulip"
                | "oxeye_daisy"
                | "cornflower"
                | "lily_of_the_valley"
                | "wither_rose"
                | "sunflower"
                | "lilac"
                | "rose_bush"
                | "peony"
                | "torchflower"
                | "pitcher_plant"
        ),
        "chicken_food" => matches!(
            path,
            "wheat_seeds" | "melon_seeds" | "pumpkin_seeds" | "beetroot_seeds" | "torchflower_seeds"
        ),
        "rabbit_food" => matches!(path, "dandelion" | "carrot" | "golden_carrot"),
        "llama_food" => path == "wheat" || path == "hay_block",
        "piglin_safe_armor" => matches!(
            path,
            "golden_helmet" | "golden_chestplate" | "golden_leggings" | "golden_boots"
        ),
        _ => path.contains(strip_ns(tag)) || strip_ns(tag).contains(path),
    }
}

/// A `type` reference: a plain id or a `#tag`.
fn type_matches(t: &str, entity_type: &str) -> bool {
    if let Some(tag) = t.strip_prefix('#') {
        tag_matches(tag, entity_type)
    } else {
        strip_ns(t) == strip_ns(entity_type)
    }
}

/// MC `ItemPredicate` — `{"items": "id" | "#tag" | [ids]}`; an empty
/// predicate matches anything.
fn item_pred_matches(pred: &Value, item: &str) -> bool {
    let Some(items) = pred.get("items") else {
        return true;
    };
    match items {
        Value::String(s) => item_ref_matches(s, item),
        Value::Array(arr) => arr
            .iter()
            .any(|v| v.as_str().map(|s| item_ref_matches(s, item)).unwrap_or(false)),
        _ => true,
    }
}

fn item_ref_matches(r: &str, item: &str) -> bool {
    if let Some(tag) = r.strip_prefix('#') {
        tag_matches(tag, item)
    } else {
        strip_ns(r) == strip_ns(item)
    }
}

/// MC `BlockPredicate` — a plain id string or `{"blocks": id | [ids]}`.
fn block_pred_matches(pred: &Value, block: &str) -> bool {
    match pred {
        Value::String(s) => block_ref_matches(s, block),
        Value::Object(_) => match pred.get("blocks") {
            Some(Value::String(s)) => block_ref_matches(s, block),
            Some(Value::Array(arr)) => arr.iter().any(|v| {
                v.as_str()
                    .map(|s| block_ref_matches(s, block))
                    .unwrap_or(false)
            }),
            _ => true,
        },
        _ => true,
    }
}

fn block_ref_matches(r: &str, block: &str) -> bool {
    if let Some(tag) = r.strip_prefix('#') {
        tag_matches(tag, block)
    } else {
        strip_ns(r) == strip_ns(block)
    }
}

/// MC `DistancePredicate` — `{"x"/"y"/"z"/"horizontal"/"absolute": MinMaxBounds}`
/// over the vector `to - from`.
fn distance_pred_matches(pred: &Value, from: [f64; 3], to: [f64; 3]) -> bool {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    if let Some(mm) = pred.get("x") {
        if !minmax_matches(mm, d[0]) {
            return false;
        }
    }
    if let Some(mm) = pred.get("y") {
        if !minmax_matches(mm, d[1]) {
            return false;
        }
    }
    if let Some(mm) = pred.get("z") {
        if !minmax_matches(mm, d[2]) {
            return false;
        }
    }
    if let Some(mm) = pred.get("horizontal") {
        if !minmax_matches(mm, (d[0] * d[0] + d[2] * d[2]).sqrt()) {
            return false;
        }
    }
    if let Some(mm) = pred.get("absolute") {
        if !minmax_matches(mm, (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()) {
            return false;
        }
    }
    true
}

fn location_has_evaluable(loc: &Value) -> bool {
    loc.get("position").is_some()
        || loc.get("biomes").is_some()
        || loc.get("biome").is_some()
        || loc.get("dimension").is_some()
        || loc.get("block").is_some()
}

/// MC `LocationPredicate` — position/biomes/dimension/block (light,
/// structures, fluid and smokey are not evaluable from engine data).
fn location_pred_matches(loc: &Value, ctx: &MatchCtx) -> bool {
    if let Some(pos) = loc.get("position") {
        let Some(p) = ctx.pos.or(ctx.player_pos) else {
            return false;
        };
        if let Some(mm) = pos.get("x") {
            if !minmax_matches(mm, p[0]) {
                return false;
            }
        }
        if let Some(mm) = pos.get("y") {
            if !minmax_matches(mm, p[1]) {
                return false;
            }
        }
        if let Some(mm) = pos.get("z") {
            if !minmax_matches(mm, p[2]) {
                return false;
            }
        }
    }
    if let Some(biomes) = loc.get("biomes").or_else(|| loc.get("biome")) {
        let Some(b) = ctx.biome else {
            return false;
        };
        let ok = match biomes {
            Value::String(s) => biome_ref_matches(s, b),
            Value::Array(arr) => arr
                .iter()
                .any(|v| v.as_str().map(|s| biome_ref_matches(s, b)).unwrap_or(false)),
            _ => true,
        };
        if !ok {
            return false;
        }
    }
    if let Some(d) = loc.get("dimension").and_then(|v| v.as_str()) {
        if ctx
            .dimension
            .map(|dd| strip_ns(dd) == strip_ns(d))
            .unwrap_or(false)
            == false
        {
            return false;
        }
    }
    if let Some(b) = loc.get("block") {
        let Some(block) = ctx.block else {
            return false;
        };
        if !block_pred_matches(b, block) {
            return false;
        }
    }
    true
}

fn biome_ref_matches(r: &str, biome: &str) -> bool {
    if let Some(tag) = r.strip_prefix('#') {
        tag_matches(tag, biome)
    } else {
        strip_ns(r) == strip_ns(biome)
    }
}

/// MC `EntityPredicate` — `type`, `flags.is_baby`, cat variant and
/// location/distance are evaluable; equipment/nbt/components/type_specific
/// are skipped. A predicate with nothing evaluable matches (best effort).
fn entity_pred_matches(pred: &Value, ctx: &MatchCtx) -> bool {
    if let Some(t) = pred.get("type").and_then(|v| v.as_str()) {
        if !type_matches(t, ctx.entity_type) {
            return false;
        }
    }
    if let Some(baby) = pred
        .get("flags")
        .and_then(|f| f.get("is_baby"))
        .and_then(|v| v.as_bool())
    {
        if ctx.baby != Some(baby) {
            return false;
        }
    }
    if let Some(v) = pred
        .get("components")
        .and_then(|c| c.get("minecraft:cat/variant"))
        .and_then(|v| v.as_str())
    {
        if let Some(cv) = ctx.variant {
            if strip_ns(cv) != strip_ns(v) {
                return false;
            }
        }
    }
    if let Some(loc) = pred.get("location") {
        if location_has_evaluable(loc) && !location_pred_matches(loc, ctx) {
            return false;
        }
    }
    if let Some(d) = pred.get("distance") {
        let (Some(epos), Some(ppos)) = (ctx.pos, ctx.player_pos) else {
            return false;
        };
        if !distance_pred_matches(d, epos, ppos) {
            return false;
        }
    }
    true
}

/// Whether a loot condition's predicate contains fields this engine can
/// actually evaluate (used to keep `inverted` conditions honest).
fn condition_is_evaluable(c: &Value) -> bool {
    match c.get("condition").and_then(|v| v.as_str()) {
        Some("minecraft:entity_properties") => c
            .get("predicate")
            .map(|p| {
                p.get("type").is_some()
                    || p.get("flags").is_some()
                    || p.get("components").is_some()
                    || p.get("location").is_some()
                    || p.get("distance").is_some()
            })
            .unwrap_or(false),
        Some("minecraft:location_check") => {
            c.get("predicate").and_then(|p| p.get("block")).is_some()
        }
        Some("minecraft:match_tool") => {
            c.get("predicate").and_then(|p| p.get("items")).is_some()
        }
        Some("minecraft:block_state_property") => c.get("block").is_some(),
        _ => false,
    }
}

/// One loot condition (MC `LootItemCondition`) inside a ContextAwarePredicate.
fn eval_loot_condition(c: &Value, ctx: &MatchCtx) -> bool {
    match c.get("condition").and_then(|v| v.as_str()) {
        Some("minecraft:entity_properties") => {
            let pred = c.get("predicate").unwrap_or(&Value::Null);
            entity_pred_matches(pred, ctx)
        }
        Some("minecraft:inverted") => match c.get("term") {
            Some(t) if condition_is_evaluable(t) => !eval_loot_condition(t, ctx),
            _ => true,
        },
        Some("minecraft:location_check") => {
            let pred = c.get("predicate").unwrap_or(&Value::Null);
            if let Some(b) = pred.get("block") {
                let Some(block) = ctx.block else {
                    return false;
                };
                if !block_pred_matches(b, block) {
                    return false;
                }
            }
            true
        }
        Some("minecraft:match_tool") => {
            let pred = c.get("predicate").unwrap_or(&Value::Null);
            match ctx.item {
                Some(item) => item_pred_matches(pred, item),
                None => false,
            }
        }
        Some("minecraft:block_state_property") => match ctx.block {
            Some(b) => c
                .get("block")
                .map(|bl| block_pred_matches(bl, b))
                .unwrap_or(true),
            None => false,
        },
        _ => true,
    }
}

/// A `ContextAwarePredicate` — a list of loot conditions (all must match),
/// or a bare EntityPredicate object.
fn eval_condition_list(cond: &Value, ctx: &MatchCtx) -> bool {
    match cond {
        Value::Array(arr) => arr.iter().all(|c| eval_loot_condition(c, ctx)),
        _ => entity_pred_matches(cond, ctx),
    }
}

/// MC `KilledByArrowTrigger`/`ChanneledLightningTrigger` `victims`: a list
/// of ContextAwarePredicate groups; each group must match a distinct victim.
fn victims_groups_match(victims: &Value, types: &[&str]) -> bool {
    let Some(groups) = victims.as_array() else {
        return false;
    };
    let mut remaining: Vec<&str> = types.to_vec();
    for group in groups {
        let Some(conds) = group.as_array() else {
            return false;
        };
        let Some(idx) = remaining.iter().position(|t| {
            let ctx = MatchCtx {
                entity_type: t,
                ..MatchCtx::blank()
            };
            conds.iter().all(|c| eval_loot_condition(c, &ctx))
        }) else {
            return false;
        };
        remaining.remove(idx);
    }
    true
}

/// A single ContextAwarePredicate against any of several entity types.
fn entity_list_any_matches(cond: &Value, types: &[&str]) -> bool {
    types.iter().any(|t| {
        let ctx = MatchCtx {
            entity_type: t,
            ..MatchCtx::blank()
        };
        eval_condition_list(cond, &ctx)
    })
}

/// MC `DamagePredicate` — `dealt`/`blocked` bounds plus `type.tags`
/// (damage-source tag ids) and `type.direct_entity.type` (the attacker) are
/// evaluable; other source predicates are skipped.
fn damage_pred_matches(
    pred: &Value,
    ctx: &MatchCtx,
    dealt: f64,
    blocked: Option<bool>,
    source_tags: &[&str],
) -> bool {
    if let Some(mm) = pred.get("dealt") {
        if !minmax_matches(mm, dealt) {
            return false;
        }
    }
    if let Some(b) = pred.get("blocked").and_then(|v| v.as_bool()) {
        if blocked != Some(b) {
            return false;
        }
    }
    if let Some(dt) = pred.get("type") {
        if let Some(de) = dt.get("direct_entity").and_then(|v| v.get("type")).and_then(|v| v.as_str()) {
            if let Some(a) = ctx.attacker {
                if !type_matches(de, a) {
                    return false;
                }
            }
        }
        if let Some(tags) = dt.get("tags").and_then(|v| v.as_array()) {
            for tag in tags {
                let id = tag.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let expected = tag.get("expected").and_then(|v| v.as_bool()).unwrap_or(true);
                if source_tags.contains(&id) != expected {
                    return false;
                }
            }
        }
    }
    true
}

impl PlayerAdvancements {
    /// Grant a single criterion for an advancement.
    /// Returns newly completed advancements and unlocked recipes.
    pub fn grant_criterion(
        &mut self,
        manager: &AdvancementManager,
        advancement_id: &str,
        criterion: &str,
    ) -> GrantResult {
        let mut result = GrantResult {
            newly_completed: Vec::new(),
            unlocked_recipes: Vec::new(),
            xp: 0,
            loot: Vec::new(),
            function: None,
            granted: Vec::new(),
        };

        if self.completed.contains(advancement_id) {
            return result;
        }

        let entry = self.progress.entry(advancement_id.to_string()).or_default();
        entry.insert(criterion.to_string());

        // Check if requirements are met (DNF: all outer groups must have at least one inner met).
        if let Some(adv) = manager.advancements.get(advancement_id) {
            if self.is_complete(adv) {
                self.completed.insert(advancement_id.to_string());
                result.newly_completed.push(advancement_id.to_string());
                // MC `AdvancementRewards.grant` — recipes, then xp/loot/
                // function (all accumulated for the server to apply).
                for recipe in &adv.rewards.recipes {
                    if self.unlocked_recipes.insert(recipe.clone()) {
                        result.unlocked_recipes.push(recipe.clone());
                    }
                }
                result.xp += adv.rewards.xp;
                result.loot.extend(adv.rewards.loot.clone());
                result.function = adv.rewards.function.clone();
            }
        }

        result
    }

    /// Check if all requirement groups are satisfied.
    fn is_complete(&self, adv: &Advancement) -> bool {
        let granted = match self.progress.get(&adv.id) {
            Some(g) => g,
            None => return false,
        };
        adv.requirements.iter().all(|group| {
            group.iter().any(|c| granted.contains(c))
        })
    }

    /// Generic candidate scan + condition eval + grant for one trigger kind.
    fn fire_trigger(
        &mut self,
        manager: &AdvancementManager,
        kind: TriggerKind,
        eval: impl Fn(&Value) -> bool,
    ) -> GrantResult {
        let mut result = GrantResult {
            newly_completed: Vec::new(),
            unlocked_recipes: Vec::new(),
            xp: 0,
            loot: Vec::new(),
            function: None,
            granted: Vec::new(),
        };

        let candidates: Vec<(String, String)> = manager
            .advancements
            .iter()
            .filter(|(_, adv)| !self.completed.contains(&adv.id))
            .flat_map(|(id, adv)| {
                adv.criteria.iter().filter_map(move |(name, crit)| {
                    if TriggerKind::from_str(&crit.trigger) == kind {
                        Some((id.clone(), name.clone()))
                    } else {
                        None
                    }
                })
            })
            .collect();

        for (adv_id, crit_name) in candidates {
            let already = self
                .progress
                .get(&adv_id)
                .map(|s| s.contains(&crit_name))
                .unwrap_or(false);
            if already {
                continue;
            }
            let matches = match manager.advancements.get(&adv_id).and_then(|a| a.criteria.get(&crit_name)) {
                Some(crit) => match &crit.conditions {
                    None => true,
                    Some(cond) => eval(cond),
                },
                None => false,
            };
            if !matches {
                continue;
            }
            let r = self.grant_criterion(manager, &adv_id, &crit_name);
            result.granted.push((adv_id.clone(), crit_name.clone()));
            result.newly_completed.extend(r.newly_completed);
            result.unlocked_recipes.extend(r.unlocked_recipes);
            result.xp += r.xp;
            result.loot.extend(r.loot);
            if r.function.is_some() {
                result.function = r.function;
            }
        }

        result
    }

    /// Fire inventory_changed trigger: check all advancements with this trigger.
    pub fn on_inventory_changed(
        &mut self,
        manager: &AdvancementManager,
        inventory_items: &[crate::item::ItemId],
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::InventoryChanged, |cond| {
            // Parse conditions.items[].items (MC InventoryChangeTrigger
            // item predicates; each must be present in the inventory).
            let Some(items_arr) = cond.get("items").and_then(|v| v.as_array()) else {
                return true;
            };
            items_arr.iter().all(|pred| {
                inventory_items
                    .iter()
                    .any(|item| item_pred_matches(pred, &item.0))
            })
        })
    }

    /// Fire recipe_unlocked trigger.
    pub fn on_recipe_unlocked(
        &mut self,
        manager: &AdvancementManager,
        recipe: &str,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::RecipeUnlocked, |cond| {
            cond.get("recipe")
                .and_then(|r| r.as_str())
                .map(|r| strip_ns(r) == strip_ns(recipe))
                .unwrap_or(false)
        })
    }

    /// Fire tick trigger (advancements that complete on any tick).
    pub fn on_tick(&mut self, manager: &AdvancementManager) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::Tick, |_| true)
    }

    /// MC `PlayerTrigger.LOCATION` — fired periodically with the player
    /// position; conditions are the `player` ContextAwarePredicate.
    pub fn on_location(&mut self, manager: &AdvancementManager, ctx: &MatchCtx) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::Location, |cond| {
            match cond.get("player") {
                None => true,
                Some(p) => eval_condition_list(p, ctx),
            }
        })
    }

    /// MC `KilledTrigger` for `player_killed_entity` — entity conditions
    /// plus an unevaluable `killing_blow` (damage-source) predicate.
    pub fn on_player_killed_entity(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::PlayerKilledEntity, |cond| {
            if let Some(entity) = cond.get("entity") {
                if !eval_condition_list(entity, ctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `KilledTrigger` for `entity_killed_player` — the killer's
    /// entity conditions.
    pub fn on_entity_killed_player(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::EntityKilledPlayer, |cond| {
            if let Some(entity) = cond.get("entity") {
                if !eval_condition_list(entity, ctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `EnterBlockTrigger` — the block the player's feet entered.
    pub fn on_enter_block(&mut self, manager: &AdvancementManager, block: &str) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::EnterBlock, |cond| {
            match cond.get("block") {
                Some(b) => block_pred_matches(b, block),
                None => true,
            }
        })
    }

    /// MC `EnchantedItemTrigger` — item + experience levels spent.
    pub fn on_enchanted_item(
        &mut self,
        manager: &AdvancementManager,
        item: &str,
        levels: i32,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::EnchantedItem, |cond| {
            if let Some(pred) = cond.get("item") {
                if !item_pred_matches(pred, item) {
                    return false;
                }
            }
            if let Some(mm) = cond.get("levels") {
                if !minmax_matches(mm, levels as f64) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `FilledBucketTrigger` — the resulting filled bucket item.
    pub fn on_filled_bucket(&mut self, manager: &AdvancementManager, item: &str) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::FilledBucket, |cond| {
            match cond.get("item") {
                Some(pred) => item_pred_matches(pred, item),
                None => true,
            }
        })
    }

    /// MC `BrewedPotionTrigger` — the brewed potion registry id.
    pub fn on_brewed_potion(&mut self, manager: &AdvancementManager, potion: &str) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::BrewedPotion, |cond| {
            match cond.get("potion").and_then(|v| v.as_str()) {
                None => true,
                Some(p) => strip_ns(p) == strip_ns(potion),
            }
        })
    }

    /// MC `ConstructBeaconTrigger` — the beacon level.
    pub fn on_construct_beacon(
        &mut self,
        manager: &AdvancementManager,
        level: i32,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::ConstructBeacon, |cond| {
            match cond.get("level") {
                None => true,
                Some(mm) => minmax_matches(mm, level as f64),
            }
        })
    }

    /// MC `UsedEnderEyeTrigger` — horizontal distance to the stronghold
    /// (MC matches the squared distance; sqrt is equivalent).
    pub fn on_used_ender_eye(
        &mut self,
        manager: &AdvancementManager,
        distance: f64,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::UsedEnderEye, |cond| {
            match cond.get("distance") {
                None => true,
                Some(mm) => minmax_matches(mm, distance),
            }
        })
    }

    /// MC `SummonedEntityTrigger` — the summoned entity.
    pub fn on_summoned_entity(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::SummonedEntity, |cond| {
            if let Some(entity) = cond.get("entity") {
                if !eval_condition_list(entity, ctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `BredAnimalsTrigger` — either parent/partner pairing matches and
    /// the child (when specified) matches.
    pub fn on_bred_animals(
        &mut self,
        manager: &AdvancementManager,
        parent: &str,
        partner: &str,
        child: Option<&str>,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::BredAnimals, |cond| {
            let child_ok = match cond.get("child") {
                None => true,
                Some(c) => match child {
                    Some(ct) => {
                        let cctx = MatchCtx {
                            entity_type: ct,
                            ..MatchCtx::blank()
                        };
                        eval_condition_list(c, &cctx)
                    }
                    None => false,
                },
            };
            if !child_ok {
                return false;
            }
            let pctx = MatchCtx {
                entity_type: parent,
                ..MatchCtx::blank()
            };
            let nctx = MatchCtx {
                entity_type: partner,
                ..MatchCtx::blank()
            };
            let parent_matches = |t: &MatchCtx| match cond.get("parent") {
                None => true,
                Some(p) => eval_condition_list(p, t),
            };
            let partner_matches = |t: &MatchCtx| match cond.get("partner") {
                None => true,
                Some(p) => eval_condition_list(p, t),
            };
            (parent_matches(&pctx) && partner_matches(&nctx))
                || (parent_matches(&nctx) && partner_matches(&pctx))
        })
    }

    /// MC `PlayerTrigger.SLEPT_IN_BED` — no conditions.
    pub fn on_slept_in_bed(&mut self, manager: &AdvancementManager) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::SleptInBed, |_| true)
    }

    /// MC `CuredZombieVillagerTrigger` — no conditions in the vanilla data.
    pub fn on_cured_zombie_villager(&mut self, manager: &AdvancementManager) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::CuredZombieVillager, |_| true)
    }

    /// MC `TradeTrigger` — the villager and the traded item.
    pub fn on_villager_trade(
        &mut self,
        manager: &AdvancementManager,
        villager: &str,
        item: &str,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::Trade, |cond| {
            if let Some(v) = cond.get("villager") {
                let vctx = MatchCtx {
                    entity_type: villager,
                    ..MatchCtx::blank()
                };
                if !eval_condition_list(v, &vctx) {
                    return false;
                }
            }
            if let Some(pred) = cond.get("item") {
                if !item_pred_matches(pred, item) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `ItemDurabilityTrigger` — durability = max − new damage,
    /// delta = old damage − new damage.
    pub fn on_item_durability_changed(
        &mut self,
        manager: &AdvancementManager,
        item: &str,
        max_damage: i32,
        new_damage: i32,
        old_damage: i32,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::ItemDurabilityChanged, |cond| {
            if let Some(pred) = cond.get("item") {
                if !item_pred_matches(pred, item) {
                    return false;
                }
            }
            if let Some(mm) = cond.get("durability") {
                if !minmax_matches(mm, (max_damage - new_damage) as f64) {
                    return false;
                }
            }
            if let Some(mm) = cond.get("delta") {
                if !minmax_matches(mm, (old_damage - new_damage) as f64) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `LevitationTrigger` — distance from the effect source and the
    /// levitation duration (ctx.pos = source position).
    pub fn on_levitation(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
        duration: i32,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::Levitation, |cond| {
            if let Some(d) = cond.get("distance") {
                let (Some(from), Some(to)) = (ctx.pos, ctx.player_pos) else {
                    return false;
                };
                if !distance_pred_matches(d, from, to) {
                    return false;
                }
            }
            if let Some(mm) = cond.get("duration") {
                if !minmax_matches(mm, duration as f64) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `ChangeDimensionTrigger` — `from`/`to` dimension keys.
    pub fn on_changed_dimension(
        &mut self,
        manager: &AdvancementManager,
        from: Option<&str>,
        to: Option<&str>,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::ChangedDimension, |cond| {
            if let Some(f) = cond.get("from").and_then(|v| v.as_str()) {
                if from.map(|ff| strip_ns(ff) == strip_ns(f)).unwrap_or(false) == false {
                    return false;
                }
            }
            if let Some(t) = cond.get("to").and_then(|v| v.as_str()) {
                if to.map(|tt| strip_ns(tt) == strip_ns(t)).unwrap_or(false) == false {
                    return false;
                }
            }
            true
        })
    }

    /// MC `TameAnimalTrigger` — the tamed animal.
    pub fn on_tame_animal(&mut self, manager: &AdvancementManager, ctx: &MatchCtx) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::TameAnimal, |cond| {
            if let Some(entity) = cond.get("entity") {
                if !eval_condition_list(entity, ctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `UsedTotemTrigger` — the totem item used.
    pub fn on_used_totem(&mut self, manager: &AdvancementManager, item: &str) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::UsedTotem, |cond| {
            match cond.get("item") {
                Some(pred) => item_pred_matches(pred, item),
                None => true,
            }
        })
    }

    /// MC `DistanceTrigger.NETHER_TRAVEL` — distance from the portal entry
    /// (ctx.pos) to the exit (ctx.player_pos).
    pub fn on_nether_travel(&mut self, manager: &AdvancementManager, ctx: &MatchCtx) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::NetherTravel, |cond| {
            match cond.get("distance") {
                None => true,
                Some(d) => {
                    let (Some(from), Some(to)) = (ctx.pos, ctx.player_pos) else {
                        return false;
                    };
                    distance_pred_matches(d, from, to)
                }
            }
        })
    }

    /// MC `FishingRodHookedTrigger` — rod, hooked entity and caught items.
    pub fn on_fishing_rod_hooked(
        &mut self,
        manager: &AdvancementManager,
        rod: &str,
        hooked: Option<&str>,
        items: &[String],
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::FishingRodHooked, |cond| {
            if let Some(pred) = cond.get("rod") {
                if !item_pred_matches(pred, rod) {
                    return false;
                }
            }
            if let Some(e) = cond.get("entity") {
                match hooked {
                    Some(ht) => {
                        let ctx = MatchCtx {
                            entity_type: ht,
                            ..MatchCtx::blank()
                        };
                        if !eval_condition_list(e, &ctx) {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
            if let Some(pred) = cond.get("item") {
                if !items.iter().any(|i| item_pred_matches(pred, i)) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `ChanneledLightningTrigger` — victims struck by the channeled bolt.
    pub fn on_channeled_lightning(
        &mut self,
        manager: &AdvancementManager,
        victims: &[String],
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::ChanneledLightning, |cond| {
            match cond.get("victims") {
                None => true,
                Some(v) => {
                    let types: Vec<&str> = victims.iter().map(|s| s.as_str()).collect();
                    victims_groups_match(v, &types)
                }
            }
        })
    }

    /// MC `ShotCrossbowTrigger` — the fired weapon.
    pub fn on_shot_crossbow(&mut self, manager: &AdvancementManager, item: &str) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::ShotCrossbow, |cond| {
            match cond.get("item") {
                Some(pred) => item_pred_matches(pred, item),
                None => true,
            }
        })
    }

    /// MC `KilledByArrowTrigger` — victims killed by one arrow volley and
    /// the weapon it was fired from.
    pub fn on_killed_by_arrow(
        &mut self,
        manager: &AdvancementManager,
        victims: &[String],
        fired_from_weapon: Option<&str>,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::KilledByArrow, |cond| {
            if let Some(w) = cond.get("fired_from_weapon") {
                match fired_from_weapon {
                    Some(item) => {
                        if !item_pred_matches(w, item) {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
            if let Some(v) = cond.get("victims") {
                let types: Vec<&str> = victims.iter().map(|s| s.as_str()).collect();
                if !victims_groups_match(v, &types) {
                    return false;
                }
            }
            if let Some(mm) = cond.get("unique_entity_types") {
                let unique: HashSet<&str> = victims.iter().map(|s| s.as_str()).collect();
                if !minmax_matches(mm, unique.len() as f64) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `PlayerTrigger.RAID_WIN` — hero of the village, no conditions.
    pub fn on_hero_of_the_village(&mut self, manager: &AdvancementManager) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::HeroOfTheVillage, |_| true)
    }

    /// MC `PlayerTrigger.RAID_OMEN` — voluntary exile, no conditions.
    pub fn on_voluntary_exile(&mut self, manager: &AdvancementManager) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::VoluntaryExile, |_| true)
    }

    /// MC `SlideDownBlockTrigger` — the block slid down (honey block).
    pub fn on_slide_down_block(&mut self, manager: &AdvancementManager, block: &str) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::SlideDownBlock, |cond| {
            match cond.get("block") {
                Some(b) => block_pred_matches(b, block),
                None => true,
            }
        })
    }

    /// MC `BeeNestDestroyedTrigger` — block, tool item and bees inside.
    pub fn on_bee_nest_destroyed(
        &mut self,
        manager: &AdvancementManager,
        block: &str,
        item: Option<&str>,
        bees_inside: i32,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::BeeNestDestroyed, |cond| {
            if let Some(b) = cond.get("block") {
                if !block_pred_matches(b, block) {
                    return false;
                }
            }
            if let Some(pred) = cond.get("item") {
                match item {
                    Some(i) => {
                        if !item_pred_matches(pred, i) {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
            if let Some(mm) = cond.get("num_bees_inside") {
                if !minmax_matches(mm, bees_inside as f64) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `TargetBlockTrigger` — signal strength + projectile distance.
    pub fn on_target_hit(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
        signal_strength: i32,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::TargetHit, |cond| {
            if let Some(mm) = cond.get("signal_strength") {
                if !minmax_matches(mm, signal_strength as f64) {
                    return false;
                }
            }
            if let Some(p) = cond.get("projectile") {
                if !eval_condition_list(p, ctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `ItemUsedOnLocationTrigger.ITEM_USED_ON_BLOCK` — the block and
    /// held item (ctx.block / ctx.item).
    pub fn on_item_used_on_block(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::ItemUsedOnBlock, |cond| {
            match cond.get("location") {
                None => true,
                Some(loc) => eval_condition_list(loc, ctx),
            }
        })
    }

    /// MC `ItemUsedOnLocationTrigger.PLACED_BLOCK` — the placed block and
    /// the item it was placed from.
    pub fn on_placed_block(&mut self, manager: &AdvancementManager, ctx: &MatchCtx) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::PlacedBlock, |cond| {
            match cond.get("location") {
                None => true,
                Some(loc) => eval_condition_list(loc, ctx),
            }
        })
    }

    /// MC `DefaultBlockInteractionTrigger` — a default (no-item) block use.
    pub fn on_default_block_use(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::DefaultBlockUse, |cond| {
            match cond.get("location") {
                None => true,
                Some(loc) => eval_condition_list(loc, ctx),
            }
        })
    }

    /// MC `AnyBlockInteractionTrigger` — any block interaction.
    pub fn on_any_block_use(&mut self, manager: &AdvancementManager, ctx: &MatchCtx) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::AnyBlockUse, |cond| {
            match cond.get("location") {
                None => true,
                Some(loc) => eval_condition_list(loc, ctx),
            }
        })
    }

    /// MC `LootTableTrigger` — the container loot table id.
    pub fn on_player_generates_container_loot(
        &mut self,
        manager: &AdvancementManager,
        loot_table: &str,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::PlayerGeneratesContainerLoot, |cond| {
            match cond.get("loot_table").and_then(|v| v.as_str()) {
                None => false,
                Some(l) => strip_ns(l) == strip_ns(loot_table),
            }
        })
    }

    /// MC `PickedUpItemTrigger` (entity variant) — the picked-up item and
    /// the throwing entity.
    pub fn on_thrown_item_picked_up_by_entity(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::ThrownItemPickedUpByEntity, |cond| {
            if let Some(pred) = cond.get("item") {
                match ctx.item {
                    Some(i) => {
                        if !item_pred_matches(pred, i) {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
            if let Some(e) = cond.get("entity") {
                if !eval_condition_list(e, ctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `PickedUpItemTrigger` (player variant).
    pub fn on_thrown_item_picked_up_by_player(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::ThrownItemPickedUpByPlayer, |cond| {
            if let Some(pred) = cond.get("item") {
                match ctx.item {
                    Some(i) => {
                        if !item_pred_matches(pred, i) {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
            if let Some(e) = cond.get("entity") {
                if !eval_condition_list(e, ctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `StartRidingTrigger` — no conditions.
    pub fn on_started_riding(&mut self, manager: &AdvancementManager) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::StartedRiding, |_| true)
    }

    /// MC `LightningStrikeTrigger` — the bolt (ctx = lightning entity, with
    /// distance to the player) and any bystanders.
    pub fn on_lightning_strike(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
        bystanders: &[String],
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::LightningStrike, |cond| {
            if let Some(l) = cond.get("lightning") {
                if !eval_condition_list(l, ctx) {
                    return false;
                }
            }
            if let Some(b) = cond.get("bystander") {
                let types: Vec<&str> = bystanders.iter().map(|s| s.as_str()).collect();
                if !entity_list_any_matches(b, &types) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `UsingItemTrigger` — the item the player started using.
    pub fn on_using_item(&mut self, manager: &AdvancementManager, item: &str) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::UsingItem, |cond| {
            if let Some(pred) = cond.get("item") {
                if !item_pred_matches(pred, item) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `DistanceTrigger.FALL_FROM_HEIGHT` — fall start position
    /// (ctx.pos), landing position (ctx.player_pos) and player conditions.
    pub fn on_fall_from_height(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::FallFromHeight, |cond| {
            if let Some(sp) = cond.get("start_position") {
                if !location_pred_matches(sp, ctx) {
                    return false;
                }
            }
            if let Some(d) = cond.get("distance") {
                let (Some(from), Some(to)) = (ctx.pos, ctx.player_pos) else {
                    return false;
                };
                if !distance_pred_matches(d, from, to) {
                    return false;
                }
            }
            if let Some(p) = cond.get("player") {
                let pctx = MatchCtx {
                    entity_type: "minecraft:player",
                    pos: ctx.player_pos,
                    ..*ctx
                };
                if !eval_condition_list(p, &pctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `DistanceTrigger.RIDE_ENTITY_IN_LAVA` — ridden distance.
    pub fn on_ride_entity_in_lava(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::RideEntityInLava, |cond| {
            if let Some(d) = cond.get("distance") {
                let (Some(from), Some(to)) = (ctx.pos, ctx.player_pos) else {
                    return false;
                };
                if !distance_pred_matches(d, from, to) {
                    return false;
                }
            }
            if let Some(p) = cond.get("player") {
                let pctx = MatchCtx {
                    entity_type: "minecraft:player",
                    pos: ctx.player_pos,
                    ..*ctx
                };
                if !eval_condition_list(p, &pctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `KilledTrigger.KILL_MOB_NEAR_SCULK_CATALYST` — like
    /// `player_killed_entity` (no conditions in the vanilla data).
    pub fn on_kill_mob_near_sculk_catalyst(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::KillMobNearSculkCatalyst, |cond| {
            if let Some(entity) = cond.get("entity") {
                if !eval_condition_list(entity, ctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `ItemUsedOnLocationTrigger.ALLAY_DROP_ITEM_ON_BLOCK` — the block
    /// and item an allay dropped.
    pub fn on_allay_drop_item_on_block(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::AllayDropItemOnBlock, |cond| {
            match cond.get("location") {
                None => true,
                Some(loc) => eval_condition_list(loc, ctx),
            }
        })
    }

    /// MC `PlayerTrigger.AVOID_VIBRATION` — no conditions.
    pub fn on_avoid_vibration(&mut self, manager: &AdvancementManager) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::AvoidVibration, |_| true)
    }

    /// MC `RecipeCraftedTrigger` — the recipe id + ingredient item
    /// predicates (each must match a distinct ingredient).
    pub fn on_recipe_crafted(
        &mut self,
        manager: &AdvancementManager,
        recipe: &str,
        ingredients: &[String],
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::RecipeCrafted, |cond| {
            if let Some(r) = cond.get("recipe_id").and_then(|v| v.as_str()) {
                if strip_ns(r) != strip_ns(recipe) {
                    return false;
                }
            }
            if let Some(list) = cond.get("ingredients").and_then(|v| v.as_array()) {
                let mut remaining: Vec<&String> = ingredients.iter().collect();
                for pred in list {
                    let Some(idx) = remaining
                        .iter()
                        .position(|i| item_pred_matches(pred, i))
                    else {
                        return false;
                    };
                    remaining.remove(idx);
                }
            }
            true
        })
    }

    /// MC `RecipeCraftedTrigger.CRAFTER_RECIPE_CRAFTED` — same shape.
    pub fn on_crafter_recipe_crafted(
        &mut self,
        manager: &AdvancementManager,
        recipe: &str,
        ingredients: &[String],
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::CrafterRecipeCrafted, |cond| {
            if let Some(r) = cond.get("recipe_id").and_then(|v| v.as_str()) {
                if strip_ns(r) != strip_ns(recipe) {
                    return false;
                }
            }
            if let Some(list) = cond.get("ingredients").and_then(|v| v.as_array()) {
                let mut remaining: Vec<&String> = ingredients.iter().collect();
                for pred in list {
                    let Some(idx) = remaining
                        .iter()
                        .position(|i| item_pred_matches(pred, i))
                    else {
                        return false;
                    };
                    remaining.remove(idx);
                }
            }
            true
        })
    }

    /// MC `FallAfterExplosionTrigger` — fall distance and explosion cause.
    pub fn on_fall_after_explosion(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::FallAfterExplosion, |cond| {
            if let Some(sp) = cond.get("start_position") {
                if !location_pred_matches(sp, ctx) {
                    return false;
                }
            }
            if let Some(d) = cond.get("distance") {
                let (Some(from), Some(to)) = (ctx.pos, ctx.player_pos) else {
                    return false;
                };
                if !distance_pred_matches(d, from, to) {
                    return false;
                }
            }
            if let Some(c) = cond.get("cause") {
                if !eval_condition_list(c, ctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `PlayerInteractTrigger.PLAYER_INTERACTED_WITH_ENTITY` — the
    /// interacted entity and held item.
    pub fn on_player_interacted_with_entity(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::PlayerInteractedWithEntity, |cond| {
            if let Some(e) = cond.get("entity") {
                if !eval_condition_list(e, ctx) {
                    return false;
                }
            }
            if let Some(pred) = cond.get("item") {
                match ctx.item {
                    Some(i) => {
                        if !item_pred_matches(pred, i) {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
            if let Some(p) = cond.get("player") {
                let pctx = MatchCtx {
                    entity_type: "minecraft:player",
                    pos: ctx.player_pos,
                    ..*ctx
                };
                if !eval_condition_list(p, &pctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `PlayerInteractTrigger.PLAYER_SHEARED_EQUIPMENT` — same shape as
    /// `player_interacted_with_entity`.
    pub fn on_player_sheared_equipment(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::PlayerShearedEquipment, |cond| {
            if let Some(e) = cond.get("entity") {
                if !eval_condition_list(e, ctx) {
                    return false;
                }
            }
            if let Some(pred) = cond.get("item") {
                match ctx.item {
                    Some(i) => {
                        if !item_pred_matches(pred, i) {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
            true
        })
    }

    /// MC `ConsumeItemTrigger` — the fully consumed item.
    pub fn on_consume_item(&mut self, manager: &AdvancementManager, item: &str) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::ConsumeItem, |cond| {
            match cond.get("item") {
                Some(pred) => item_pred_matches(pred, item),
                None => true,
            }
        })
    }

    /// MC `EffectsChangedTrigger` — the player's active effects
    /// (`(effect id, amplifier, duration)` triples) and the source entity.
    pub fn on_effects_changed(
        &mut self,
        manager: &AdvancementManager,
        effects: &[(String, i32, i32)],
        ctx: &MatchCtx,
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::EffectsChanged, |cond| {
            if let Some(map) = cond.get("effects") {
                let Some(obj) = map.as_object() else {
                    return true;
                };
                for (id, pred) in obj {
                    let Some((_, amp, dur)) =
                        effects.iter().find(|(e, _, _)| strip_ns(e) == strip_ns(id))
                    else {
                        return false;
                    };
                    if let Some(mm) = pred.get("amplifier") {
                        if !minmax_matches(mm, *amp as f64) {
                            return false;
                        }
                    }
                    if let Some(mm) = pred.get("duration") {
                        if !minmax_matches(mm, *dur as f64) {
                            return false;
                        }
                    }
                }
            }
            if let Some(src) = cond.get("source") {
                if !eval_condition_list(src, ctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `SpearMobsTrigger` — the number of mobs killed by one trident.
    pub fn on_spear_mobs(&mut self, manager: &AdvancementManager, count: i32) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::SpearMobs, |cond| {
            match cond.get("count") {
                None => true,
                Some(mm) => minmax_matches(mm, count as f64),
            }
        })
    }

    /// MC `PlayerHurtEntityTrigger` — damage dealt to an entity and the
    /// victim (damage-source tags from `source_tags`, e.g.
    /// `minecraft:is_projectile`).
    pub fn on_player_hurt_entity(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
        dealt: f64,
        source_tags: &[&str],
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::PlayerHurtEntity, |cond| {
            if let Some(d) = cond.get("damage") {
                if !damage_pred_matches(d, ctx, dealt, None, source_tags) {
                    return false;
                }
            }
            if let Some(e) = cond.get("entity") {
                if !eval_condition_list(e, ctx) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `EntityHurtPlayerTrigger` — damage taken by the player.
    pub fn on_entity_hurt_player(
        &mut self,
        manager: &AdvancementManager,
        ctx: &MatchCtx,
        dealt: f64,
        source_tags: &[&str],
    ) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::EntityHurtPlayer, |cond| {
            if let Some(d) = cond.get("damage") {
                if !damage_pred_matches(d, ctx, dealt, None, source_tags) {
                    return false;
                }
            }
            true
        })
    }

    /// MC `ImpossibleTrigger` — never fires; used for the root criteria of
    /// hidden challenge tabs (e.g. `nether/root` in older versions).
    pub fn on_impossible(&mut self, manager: &AdvancementManager) -> GrantResult {
        self.fire_trigger(manager, TriggerKind::Impossible, |_| false)
    }

    pub fn is_completed(&self, advancement_id: &str) -> bool {
        self.completed.contains(advancement_id)
    }

    /// Progress fraction for an advancement [0, 1].
    pub fn progress_fraction(&self, adv: &Advancement) -> f32 {
        if self.completed.contains(&adv.id) {
            return 1.0;
        }
        let granted = match self.progress.get(&adv.id) {
            Some(g) => g,
            None => return 0.0,
        };
        let total = adv.requirements.len();
        if total == 0 {
            return 0.0;
        }
        let met = adv
            .requirements
            .iter()
            .filter(|group| group.iter().any(|c| granted.contains(c)))
            .count();
        met as f32 / total as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager_with_rewards() -> AdvancementManager {
        let mut criteria = HashMap::new();
        criteria.insert(
            "done".to_string(),
            CriterionDef { trigger: "minecraft:tick".to_string(), conditions: None },
        );
        let defs = HashMap::from([(
            "minecraft:test/root".to_string(),
            AdvancementDef {
                parent: None,
                criteria,
                display: None,
                requirements: Vec::new(),
                rewards: Some(AdvancementRewards {
                    xp: 100,
                    loot: vec!["minecraft:chests/simple_chest".to_string()],
                    recipes: vec!["minecraft:stick".to_string()],
                    function: Some("minecraft:test/on_complete".to_string()),
                }),
            },
        )]);
        AdvancementManager::build_from_defs(defs)
    }

    #[test]
    fn test_rewards_json_shape() {
        // MC AdvancementRewards JSON: experience/loot/recipes/function.
        let def: AdvancementDef = serde_json::from_str(
            r#"{"criteria": {}, "rewards": {"experience": 50, "loot": ["a"], "recipes": ["b"], "function": "c"}}"#,
        )
        .unwrap();
        let rewards = def.rewards.unwrap();
        assert_eq!(rewards.xp, 50);
        assert_eq!(rewards.loot, vec!["a".to_string()]);
        assert_eq!(rewards.recipes, vec!["b".to_string()]);
        assert_eq!(rewards.function.as_deref(), Some("c"));
        // All fields optional.
        let empty: AdvancementDef =
            serde_json::from_str(r#"{"criteria": {}, "rewards": {}}"#).unwrap();
        assert_eq!(empty.rewards.unwrap().xp, 0);
    }

    #[test]
    fn test_grant_result_carries_rewards() {
        let manager = manager_with_rewards();
        let mut pa = PlayerAdvancements::default();
        let r = pa.grant_criterion(&manager, "minecraft:test/root", "done");
        assert_eq!(r.newly_completed, vec!["minecraft:test/root".to_string()]);
        assert_eq!(r.xp, 100);
        assert_eq!(r.loot, vec!["minecraft:chests/simple_chest".to_string()]);
        assert_eq!(r.function.as_deref(), Some("minecraft:test/on_complete"));
        assert_eq!(r.unlocked_recipes, vec!["minecraft:stick".to_string()]);

        // Already-completed advancements grant nothing new.
        let r2 = pa.grant_criterion(&manager, "minecraft:test/root", "done");
        assert!(r2.newly_completed.is_empty());
        assert_eq!(r2.xp, 0);
        assert!(r2.loot.is_empty());
        assert!(r2.function.is_none());
        assert!(r2.unlocked_recipes.is_empty());
    }

    #[test]
    fn test_fire_trigger_accumulates_rewards() {
        let manager = manager_with_rewards();
        let mut pa = PlayerAdvancements::default();
        // The root completes via the tick trigger.
        let r = pa.on_tick(&manager);
        assert_eq!(r.newly_completed, vec!["minecraft:test/root".to_string()]);
        assert_eq!(r.xp, 100);
        assert_eq!(r.loot, vec!["minecraft:chests/simple_chest".to_string()]);
        assert_eq!(r.function.as_deref(), Some("minecraft:test/on_complete"));
        assert!(pa.is_completed("minecraft:test/root"));
    }
}
