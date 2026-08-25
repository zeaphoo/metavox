//! MC 1.21.11 entity variant registries and spawn-selection logic —
//! transcribed from the decompiled client.
//!
//! 1.21.11 replaced the old hardcoded variant enums/weighted tables with the
//! data-driven `Variant<T>` system: registries of variant values, each
//! carrying a `SpawnPrioritySelectors` list of (condition, priority) pairs.
//! Spawn selection is `VariantUtils.selectVariantToSpawn` →
//! `PriorityProvider.pick` (`net.minecraft.world.entity.variant`):
//!
//! - `PriorityProvider.select` unpacks every (variant, selector) pair,
//!   stable-sorts by priority descending, then keeps exactly the entries at
//!   the highest priority whose condition passes (a `null` condition is
//!   `alwaysTrue`).
//! - `PriorityProvider.pick` picks uniformly from the survivors
//!   (`Util.getRandomSafe` = `list.get(random.nextInt(list.size()))`).
//!
//! The spawn-condition types come from `SpawnConditions.bootstrap`:
//! `structure` ([`SpawnCondition::Structure`], MC `StructureCheck`),
//! `moon_brightness` ([`SpawnCondition::MoonBrightness`], MC
//! `MoonBrightnessCheck`) and `biome` ([`SpawnCondition::Biome`], MC
//! `BiomeCheck`). Biome/structure tag references are pre-resolved against
//! the vanilla datapack (`data/minecraft/tags/worldgen/...`).
//!
//! Registries mirrored here: `CAT_VARIANT` (CatVariants), `FROG_VARIANT`
//! (FrogVariants), `WOLF_VARIANT` + `WOLF_SOUND_VARIANT` (WolfVariants /
//! WolfSoundVariants), `COW_VARIANT` (CowVariants), plus the code enums that
//! were *not* converted to the data-driven system: `Axolotl.Variant`,
//! `Rabbit.Variant`, `Parrot.Variant`, `MushroomCow.Variant` (the old
//! `Mooshroom.Type`), `Fox.Variant`, `TropicalFish` patterns, `Slime` size
//! roll, `Creeper` charged state, `VillagerType`, `VillagerProfession` and
//! `PaintingVariant`.
//!
//! Note on cat spawn weights: pre-1.21.6 `Cat` had weighted variant rolls;
//! in 1.21.11 there is no weight table at all — `Cat.finalizeSpawn` calls
//! `VariantUtils.selectVariantToSpawn` and every non-`all_black` variant is
//! an equally weighted priority-0 fallback (`CatVariants.bootstrap`).

use crate::{JavaRandom, JavaRandomLcg};

// ---------------------------------------------------------------------------
// SpawnCondition — MC `SpawnCondition` implementations
// ---------------------------------------------------------------------------

/// MC `DimensionType.MOON_BRIGHTNESS_PER_PHASE` indexed by
/// `MoonPhase.index()` (FULL_MOON .. WAXING_GIBBOUS).
pub const MOON_BRIGHTNESS_PER_PHASE: [f64; 8] =
    [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];

/// A spawn condition from the `minecraft:spawn_condition_type` registry
/// (MC `SpawnConditions.bootstrap`: `structure`, `moon_brightness`, `biome`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpawnCondition {
    /// MC `BiomeCheck(HolderSet<Biome>)` — tag references resolved to the
    /// plain biome list.
    Biome(&'static [&'static str]),
    /// MC `StructureCheck(HolderSet<Structure>)` — tag references resolved;
    /// matches when the spawn position lies inside a piece of one of these
    /// structures (MC `structureManager().getStructureWithPieceAt`).
    Structure(&'static [&'static str]),
    /// MC `MoonBrightnessCheck(MinMaxBounds.Doubles)` — inclusive range
    /// tested against `MOON_BRIGHTNESS_PER_PHASE[moonPhase.index()]`.
    MoonBrightness { min: f64, max: f64 },
}

impl SpawnCondition {
    /// MC `SpawnCondition.test(SpawnContext)`.
    pub fn test(&self, context: &SpawnContext<'_>) -> bool {
        match self {
            SpawnCondition::Biome(biomes) => biomes.contains(&context.biome),
            SpawnCondition::Structure(structures) => context
                .structures_at_pos
                .iter()
                .any(|s| structures.contains(s)),
            SpawnCondition::MoonBrightness { min, max } => {
                context.moon_brightness >= *min && context.moon_brightness <= *max
            }
        }
    }
}

/// MC `PriorityProvider.Selector` — optional condition + priority.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Selector {
    /// `None` = MC `Optional.empty()` condition = `SelectorCondition.alwaysTrue()`.
    pub condition: Option<SpawnCondition>,
    pub priority: i32,
}

impl Selector {
    /// MC `SpawnPrioritySelectors.single(condition, priority)`.
    pub const fn single(condition: SpawnCondition, priority: i32) -> Self {
        Selector {
            condition: Some(condition),
            priority,
        }
    }

    /// MC `SpawnPrioritySelectors.fallback(priority)` — the always-true
    /// selector (`PriorityProvider.alwaysTrue`).
    pub const fn fallback(priority: i32) -> Self {
        Selector {
            condition: None,
            priority,
        }
    }
}

/// The facts a spawn-condition check reads — MC
/// `SpawnContext(pos, level, environmentAttributes, biome)` reduced to what
/// the three vanilla conditions consume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnContext<'a> {
    /// MC `SpawnContext.biome` — plain biome name (e.g. `"grove"`).
    pub biome: &'a str,
    /// Registry names of the structures whose pieces contain the spawn
    /// position (the `StructureCheck` input).
    pub structures_at_pos: &'a [&'a str],
    /// `DimensionType.MOON_BRIGHTNESS_PER_PHASE[moonPhase.index()]` (the
    /// `MoonBrightnessCheck` input).
    pub moon_brightness: f64,
}

// ---------------------------------------------------------------------------
// VariantEntry / VariantRegistry — registry contents
// ---------------------------------------------------------------------------

/// Cow model discriminator — MC `CowVariant.ModelType`
/// (`NORMAL`, `COLD`, `WARM`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CowModelType {
    Normal,
    Cold,
    Warm,
}

impl CowModelType {
    /// MC `ModelType.getSerializedName()`.
    pub fn name(self) -> &'static str {
        match self {
            CowModelType::Normal => "normal",
            CowModelType::Cold => "cold",
            CowModelType::Warm => "warm",
        }
    }
}

/// Per-variant asset info. Cat/frog/cow variants have one texture (MC
/// `ClientAsset.ResourceTexture`); wolves have three (MC
/// `WolfVariant.AssetInfo`: wild/tame/angry).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VariantAsset {
    Texture(&'static str),
    Wolf {
        wild: &'static str,
        tame: &'static str,
        angry: &'static str,
    },
    Cow {
        model: CowModelType,
        texture: &'static str,
    },
}

/// One entry of a variant registry — MC registry insertion order is the id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantEntry {
    /// Raw registry id (bootstrap registration order).
    pub id: i32,
    /// Registry name without namespace (e.g. `"tabby"`).
    pub name: &'static str,
    pub asset: VariantAsset,
    /// MC `spawn_conditions` (`SpawnPrioritySelectors`), declaration order.
    pub selectors: &'static [Selector],
}

impl VariantEntry {
    /// Full registry name — MC `Identifier.withDefaultNamespace`
    /// (e.g. `"minecraft:tabby"`).
    pub fn registry_name(&self) -> String {
        format!("minecraft:{}", self.name)
    }

    /// Primary texture (the wolf wild texture for [`VariantAsset::Wolf`]).
    pub fn texture(&self) -> &'static str {
        match self.asset {
            VariantAsset::Texture(t) => t,
            VariantAsset::Wolf { wild, .. } => wild,
            VariantAsset::Cow { texture, .. } => texture,
        }
    }
}

/// A built-in variant registry — MC `Registries.CAT_VARIANT` etc. with the
/// vanilla bootstrap contents.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantRegistry {
    /// MC registry key without namespace (e.g. `"cat_variant"`).
    pub key: &'static str,
    pub entries: &'static [VariantEntry],
    /// MC default key (`Cat.DEFAULT_VARIANT`, `Frog.DEFAULT_VARIANT`, ...).
    pub default_name: &'static str,
}

impl VariantRegistry {
    /// MC `Registry.get(ResourceKey)` lookup by plain name.
    pub fn by_name(&self, name: &str) -> Option<&'static VariantEntry> {
        self.entries.iter().find(|e| e.name == name)
    }

    /// MC `Registry.byId` lookup (insertion order id).
    pub fn by_id(&self, id: i32) -> Option<&'static VariantEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// MC `VariantUtils.getDefaultOrAny(registryAccess, defaultKey)` — the
    /// default entry, or the first entry when the default key is missing.
    pub fn default_variant(&self) -> &'static VariantEntry {
        self.by_name(self.default_name)
            .unwrap_or(&self.entries[0])
    }

    /// MC `VariantUtils.selectVariantToSpawn(spawnContext, registryKey)` →
    /// `PriorityProvider.pick(listElements, Holder::value, random, context)`.
    pub fn select_variant_to_spawn(
        &self,
        context: &SpawnContext<'_>,
        random: &mut impl JavaRandom,
    ) -> Option<&'static VariantEntry> {
        priority_pick(self.entries, context, random)
    }
}

// ---------------------------------------------------------------------------
// PriorityProvider.select / pick — the selection engine
// ---------------------------------------------------------------------------

/// The random surface variant selection needs. `next_float` is required by
/// `TropicalFish.finalizeSpawn` (MC `nextFloat() < 0.9D`) and the slime size
/// roll; `next_int` covers `Util.getRandom`/`Util.getRandomSafe` and
/// `Registry.getRandom`.
pub trait VariantRandom {
    /// Java `nextInt(bound)` — uniform in `0..bound`.
    fn next_int(&mut self, bound: i32) -> i32;
    /// Java `nextFloat()` — uniform in `[0, 1)`.
    fn next_float(&mut self) -> f32;
    /// Java `nextBoolean()` — one LCG step, same top bit as `nextInt(2)`.
    fn next_boolean(&mut self) -> bool {
        self.next_int(2) == 0
    }
}

impl VariantRandom for JavaRandomLcg {
    fn next_int(&mut self, bound: i32) -> i32 {
        JavaRandom::next_int(self, bound)
    }
    fn next_float(&mut self) -> f32 {
        JavaRandomLcg::next_float(self)
    }
}

/// MC `PriorityProvider.select(stream, function, context)` transcribed:
/// unpack every (entry, selector) pair in registry order, stable-sort by
/// priority descending (Java `ArrayList.sort` is TimSort — stable), then
/// walk once keeping exactly the entries at the highest passing priority:
///
/// ```java
/// int i = Integer.MIN_VALUE;
/// while (iterator.hasNext()) {
///     UnpackedEntry e = iterator.next();
///     if (e.priority < i) iterator.remove();
///     else if (e.condition.test(context)) i = e.priority;
///     else iterator.remove();
/// }
/// ```
pub fn priority_select<'a>(
    entries: &'a [VariantEntry],
    context: &SpawnContext<'_>,
) -> Vec<&'a VariantEntry> {
    let mut unpacked: Vec<(&'a VariantEntry, i32, Option<SpawnCondition>)> = Vec::new();
    for entry in entries {
        for selector in entry.selectors {
            unpacked.push((entry, selector.priority, selector.condition));
        }
    }
    unpacked.sort_by(|a, b| b.1.cmp(&a.1));

    let mut best = i32::MIN;
    let mut i = 0;
    while i < unpacked.len() {
        let (_, priority, condition) = unpacked[i];
        if priority < best {
            unpacked.remove(i);
        } else if condition.map_or(true, |c| c.test(context)) {
            best = priority;
            i += 1;
        } else {
            unpacked.remove(i);
        }
    }
    unpacked.into_iter().map(|(entry, _, _)| entry).collect()
}

/// MC `PriorityProvider.pick` → `Util.getRandomSafe(list, random)`:
/// uniform pick from [`priority_select`] survivors, `None` when empty.
pub fn priority_pick<'a>(
    entries: &'a [VariantEntry],
    context: &SpawnContext<'_>,
    random: &mut impl JavaRandom,
) -> Option<&'a VariantEntry> {
    let list = priority_select(entries, context);
    if list.is_empty() {
        None
    } else {
        Some(list[random.next_int(list.len() as i32) as usize])
    }
}

// ---------------------------------------------------------------------------
// Biome tag contents — resolved from the vanilla datapack
// ---------------------------------------------------------------------------

/// MC `BiomeTags.SPAWNS_WARM_VARIANT_FROGS` — `desert`, `warm_ocean`,
/// `#is_jungle`, `#is_savanna`, `#is_nether`, `#is_badlands`,
/// `mangrove_swamp` (nested tags inlined).
pub const SPAWNS_WARM_VARIANT_FROGS: &[&str] = &[
    "desert",
    "warm_ocean",
    "bamboo_jungle",
    "jungle",
    "sparse_jungle",
    "savanna",
    "savanna_plateau",
    "windswept_savanna",
    "nether_wastes",
    "soul_sand_valley",
    "crimson_forest",
    "warped_forest",
    "basalt_deltas",
    "badlands",
    "eroded_badlands",
    "wooded_badlands",
    "mangrove_swamp",
];

/// MC `BiomeTags.SPAWNS_COLD_VARIANT_FROGS` — snowy/frozen biomes, `grove`,
/// `deep_dark` and `#is_end` (nested tag inlined).
pub const SPAWNS_COLD_VARIANT_FROGS: &[&str] = &[
    "snowy_plains",
    "ice_spikes",
    "frozen_peaks",
    "jagged_peaks",
    "snowy_slopes",
    "frozen_ocean",
    "deep_frozen_ocean",
    "grove",
    "deep_dark",
    "frozen_river",
    "snowy_taiga",
    "snowy_beach",
    "the_end",
    "end_highlands",
    "end_midlands",
    "small_end_islands",
    "end_barrens",
];

/// MC `BiomeTags.SPAWNS_WARM_VARIANT_FARM_ANIMALS` (cow/pig/chicken warm).
pub const SPAWNS_WARM_VARIANT_FARM_ANIMALS: &[&str] = &[
    "desert",
    "warm_ocean",
    "bamboo_jungle",
    "jungle",
    "sparse_jungle",
    "savanna",
    "savanna_plateau",
    "windswept_savanna",
    "nether_wastes",
    "soul_sand_valley",
    "crimson_forest",
    "warped_forest",
    "basalt_deltas",
    "badlands",
    "eroded_badlands",
    "wooded_badlands",
    "mangrove_swamp",
    "deep_lukewarm_ocean",
    "lukewarm_ocean",
];

/// MC `BiomeTags.SPAWNS_COLD_VARIANT_FARM_ANIMALS` (cow/pig/chicken cold).
pub const SPAWNS_COLD_VARIANT_FARM_ANIMALS: &[&str] = &[
    "snowy_plains",
    "ice_spikes",
    "frozen_peaks",
    "jagged_peaks",
    "snowy_slopes",
    "frozen_ocean",
    "deep_frozen_ocean",
    "grove",
    "deep_dark",
    "frozen_river",
    "snowy_taiga",
    "snowy_beach",
    "the_end",
    "end_highlands",
    "end_midlands",
    "small_end_islands",
    "end_barrens",
    "cold_ocean",
    "deep_cold_ocean",
    "old_growth_pine_taiga",
    "old_growth_spruce_taiga",
    "taiga",
    "windswept_forest",
    "windswept_gravelly_hills",
    "windswept_hills",
    "stony_peaks",
];

/// MC `BiomeTags.SPAWNS_WHITE_RABBITS`.
pub const SPAWNS_WHITE_RABBITS: &[&str] = &[
    "snowy_plains",
    "ice_spikes",
    "frozen_ocean",
    "snowy_taiga",
    "frozen_river",
    "snowy_beach",
    "frozen_peaks",
    "jagged_peaks",
    "snowy_slopes",
    "grove",
];

/// MC `BiomeTags.SPAWNS_GOLD_RABBITS`.
pub const SPAWNS_GOLD_RABBITS: &[&str] = &["desert"];

/// MC `BiomeTags.SPAWNS_SNOW_FOXES`.
pub const SPAWNS_SNOW_FOXES: &[&str] = &[
    "snowy_plains",
    "ice_spikes",
    "frozen_ocean",
    "snowy_taiga",
    "frozen_river",
    "snowy_beach",
    "frozen_peaks",
    "jagged_peaks",
    "snowy_slopes",
    "grove",
];

/// MC `BiomeTags.IS_SAVANNA`.
pub const IS_SAVANNA: &[&str] = &["savanna", "savanna_plateau", "windswept_savanna"];
/// MC `BiomeTags.IS_JUNGLE`.
pub const IS_JUNGLE: &[&str] = &["bamboo_jungle", "jungle", "sparse_jungle"];
/// MC `BiomeTags.IS_BADLANDS`.
pub const IS_BADLANDS: &[&str] = &["badlands", "eroded_badlands", "wooded_badlands"];

/// MC `BiomeTags.SNOW_GOLEM_MELTS` — snow golems take 1.0 fire damage per
/// tick in these biomes (`SnowGolem.aiStep`).
pub const SNOW_GOLEM_MELTS: &[&str] = &[
    "badlands",
    "basalt_deltas",
    "crimson_forest",
    "desert",
    "eroded_badlands",
    "nether_wastes",
    "savanna",
    "savanna_plateau",
    "soul_sand_valley",
    "warped_forest",
    "windswept_savanna",
    "wooded_badlands",
];

/// MC `StructureTags.CATS_SPAWN_AS_BLACK` (structure tag) — swamp hut only.
pub const CATS_SPAWN_AS_BLACK: &[&str] = &["swamp_hut"];

// ---------------------------------------------------------------------------
// CatVariant — MC `CatVariants.bootstrap`
// ---------------------------------------------------------------------------

static CAT_VARIANT_ENTRIES: &[VariantEntry] = &[
    VariantEntry {
        id: 0,
        name: "tabby",
        asset: VariantAsset::Texture("entity/cat/tabby"),
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 1,
        name: "black",
        asset: VariantAsset::Texture("entity/cat/black"),
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 2,
        name: "red",
        asset: VariantAsset::Texture("entity/cat/red"),
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 3,
        name: "siamese",
        asset: VariantAsset::Texture("entity/cat/siamese"),
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 4,
        name: "british_shorthair",
        asset: VariantAsset::Texture("entity/cat/british_shorthair"),
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 5,
        name: "calico",
        asset: VariantAsset::Texture("entity/cat/calico"),
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 6,
        name: "persian",
        asset: VariantAsset::Texture("entity/cat/persian"),
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 7,
        name: "ragdoll",
        asset: VariantAsset::Texture("entity/cat/ragdoll"),
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 8,
        name: "white",
        asset: VariantAsset::Texture("entity/cat/white"),
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 9,
        name: "jellie",
        asset: VariantAsset::Texture("entity/cat/jellie"),
        selectors: &[Selector::fallback(0)],
    },
    // MC CatVariants.bootstrap ALL_BLACK: StructureCheck(CATS_SPAWN_AS_BLACK)
    // priority 1, MoonBrightnessCheck(atLeast(0.9)) priority 0.
    VariantEntry {
        id: 10,
        name: "all_black",
        asset: VariantAsset::Texture("entity/cat/all_black"),
        selectors: &[
            Selector::single(SpawnCondition::Structure(CATS_SPAWN_AS_BLACK), 1),
            Selector::single(
                SpawnCondition::MoonBrightness {
                    min: 0.9,
                    max: f64::INFINITY,
                },
                0,
            ),
        ],
    },
];

/// MC `Registries.CAT_VARIANT` with the `CatVariants.bootstrap` contents.
/// `Cat.DEFAULT_VARIANT` = `CatVariants.BLACK`.
pub const CAT_VARIANTS: VariantRegistry = VariantRegistry {
    key: "cat_variant",
    entries: CAT_VARIANT_ENTRIES,
    default_name: "black",
};

// ---------------------------------------------------------------------------
// FrogVariant — MC `FrogVariants.bootstrap` + TemperatureVariants
// ---------------------------------------------------------------------------

/// MC `TemperatureVariants.TEMPERATE/WARM/COLD` identifiers.
pub const TEMPERATE: &str = "temperate";
pub const WARM: &str = "warm";
pub const COLD: &str = "cold";

static FROG_VARIANT_ENTRIES: &[VariantEntry] = &[
    VariantEntry {
        id: 0,
        name: TEMPERATE,
        asset: VariantAsset::Texture("entity/frog/temperate_frog"),
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 1,
        name: WARM,
        asset: VariantAsset::Texture("entity/frog/warm_frog"),
        selectors: &[Selector::single(
            SpawnCondition::Biome(SPAWNS_WARM_VARIANT_FROGS),
            1,
        )],
    },
    VariantEntry {
        id: 2,
        name: COLD,
        asset: VariantAsset::Texture("entity/frog/cold_frog"),
        selectors: &[Selector::single(
            SpawnCondition::Biome(SPAWNS_COLD_VARIANT_FROGS),
            1,
        )],
    },
];

/// MC `Registries.FROG_VARIANT` with the `FrogVariants.bootstrap` contents.
/// `Frog.DEFAULT_VARIANT` = `FrogVariants.TEMPERATE`.
pub const FROG_VARIANTS: VariantRegistry = VariantRegistry {
    key: "frog_variant",
    entries: FROG_VARIANT_ENTRIES,
    default_name: TEMPERATE,
};

// ---------------------------------------------------------------------------
// WolfVariant — MC `WolfVariants.bootstrap` (+ WolfSoundVariants)
// ---------------------------------------------------------------------------

static WOLF_VARIANT_ENTRIES: &[VariantEntry] = &[
    VariantEntry {
        id: 0,
        name: "pale",
        asset: VariantAsset::Wolf {
            wild: "entity/wolf/wolf",
            tame: "entity/wolf/wolf_tame",
            angry: "entity/wolf/wolf_angry",
        },
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 1,
        name: "spotted",
        asset: VariantAsset::Wolf {
            wild: "entity/wolf/wolf_spotted",
            tame: "entity/wolf/wolf_spotted_tame",
            angry: "entity/wolf/wolf_spotted_angry",
        },
        selectors: &[Selector::single(SpawnCondition::Biome(IS_SAVANNA), 1)],
    },
    VariantEntry {
        id: 2,
        name: "snowy",
        asset: VariantAsset::Wolf {
            wild: "entity/wolf/wolf_snowy",
            tame: "entity/wolf/wolf_snowy_tame",
            angry: "entity/wolf/wolf_snowy_angry",
        },
        selectors: &[Selector::single(SpawnCondition::Biome(&["grove"]), 1)],
    },
    VariantEntry {
        id: 3,
        name: "black",
        asset: VariantAsset::Wolf {
            wild: "entity/wolf/wolf_black",
            tame: "entity/wolf/wolf_black_tame",
            angry: "entity/wolf/wolf_black_angry",
        },
        selectors: &[Selector::single(
            SpawnCondition::Biome(&["old_growth_pine_taiga"]),
            1,
        )],
    },
    VariantEntry {
        id: 4,
        name: "ashen",
        asset: VariantAsset::Wolf {
            wild: "entity/wolf/wolf_ashen",
            tame: "entity/wolf/wolf_ashen_tame",
            angry: "entity/wolf/wolf_ashen_angry",
        },
        selectors: &[Selector::single(SpawnCondition::Biome(&["snowy_taiga"]), 1)],
    },
    VariantEntry {
        id: 5,
        name: "rusty",
        asset: VariantAsset::Wolf {
            wild: "entity/wolf/wolf_rusty",
            tame: "entity/wolf/wolf_rusty_tame",
            angry: "entity/wolf/wolf_rusty_angry",
        },
        selectors: &[Selector::single(SpawnCondition::Biome(IS_JUNGLE), 1)],
    },
    VariantEntry {
        id: 6,
        name: "woods",
        asset: VariantAsset::Wolf {
            wild: "entity/wolf/wolf_woods",
            tame: "entity/wolf/wolf_woods_tame",
            angry: "entity/wolf/wolf_woods_angry",
        },
        selectors: &[Selector::single(SpawnCondition::Biome(&["forest"]), 1)],
    },
    VariantEntry {
        id: 7,
        name: "chestnut",
        asset: VariantAsset::Wolf {
            wild: "entity/wolf/wolf_chestnut",
            tame: "entity/wolf/wolf_chestnut_tame",
            angry: "entity/wolf/wolf_chestnut_angry",
        },
        selectors: &[Selector::single(
            SpawnCondition::Biome(&["old_growth_spruce_taiga"]),
            1,
        )],
    },
    VariantEntry {
        id: 8,
        name: "striped",
        asset: VariantAsset::Wolf {
            wild: "entity/wolf/wolf_striped",
            tame: "entity/wolf/wolf_striped_tame",
            angry: "entity/wolf/wolf_striped_angry",
        },
        selectors: &[Selector::single(SpawnCondition::Biome(IS_BADLANDS), 1)],
    },
];

/// MC `Registries.WOLF_VARIANT` with the `WolfVariants.bootstrap` contents.
/// `WolfVariants.DEFAULT` = `PALE`.
pub const WOLF_VARIANTS: VariantRegistry = VariantRegistry {
    key: "wolf_variant",
    entries: WOLF_VARIANT_ENTRIES,
    default_name: "pale",
};

/// MC `WolfSoundVariants.SoundSet` — `(identifier, soundEventSuffix)`.
pub const WOLF_SOUND_VARIANTS: [(&str, &str); 7] = [
    ("classic", ""),
    ("puglin", "_puglin"),
    ("sad", "_sad"),
    ("angry", "_angry"),
    ("grumpy", "_grumpy"),
    ("big", "_big"),
    ("cute", "_cute"),
];

/// MC `WolfSoundVariants.pickRandomSoundVariant` —
/// `registry.getRandom(random).orElseThrow()`: uniform over the bootstrap
/// registration order ([`WOLF_SOUND_VARIANTS`]).
pub fn pick_random_wolf_sound_variant(random: &mut impl JavaRandom) -> &'static str {
    WOLF_SOUND_VARIANTS[random.next_int(WOLF_SOUND_VARIANTS.len() as i32) as usize].0
}

// ---------------------------------------------------------------------------
// CowVariant — MC `CowVariants.bootstrap`
// ---------------------------------------------------------------------------

static COW_VARIANT_ENTRIES: &[VariantEntry] = &[
    VariantEntry {
        id: 0,
        name: TEMPERATE,
        asset: VariantAsset::Cow {
            model: CowModelType::Normal,
            texture: "entity/cow/temperate_cow",
        },
        selectors: &[Selector::fallback(0)],
    },
    VariantEntry {
        id: 1,
        name: WARM,
        asset: VariantAsset::Cow {
            model: CowModelType::Warm,
            texture: "entity/cow/warm_cow",
        },
        selectors: &[Selector::single(
            SpawnCondition::Biome(SPAWNS_WARM_VARIANT_FARM_ANIMALS),
            1,
        )],
    },
    VariantEntry {
        id: 2,
        name: COLD,
        asset: VariantAsset::Cow {
            model: CowModelType::Cold,
            texture: "entity/cow/cold_cow",
        },
        selectors: &[Selector::single(
            SpawnCondition::Biome(SPAWNS_COLD_VARIANT_FARM_ANIMALS),
            1,
        )],
    },
];

/// MC `Registries.COW_VARIANT` with the `CowVariants.bootstrap` contents.
/// `CowVariants.DEFAULT` = `TEMPERATE`.
pub const COW_VARIANTS: VariantRegistry = VariantRegistry {
    key: "cow_variant",
    entries: COW_VARIANT_ENTRIES,
    default_name: TEMPERATE,
};

// ---------------------------------------------------------------------------
// Axolotl.Variant — MC `Axolotl.Variant` enum + spawn/breed logic
// ---------------------------------------------------------------------------

/// MC `Axolotl.Variant` — `LUCY(0, "lucy", true), WILD(1, "wild", true),
/// GOLD(2, "gold", true), CYAN(3, "cyan", true), BLUE(4, "blue", false)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AxolotlVariant {
    Lucy,
    Wild,
    Gold,
    Cyan,
    Blue,
}

impl AxolotlVariant {
    /// MC `Axolotl.Variant.DEFAULT` = `LUCY`.
    pub const DEFAULT: AxolotlVariant = AxolotlVariant::Lucy;

    /// MC declaration order.
    pub const VALUES: [AxolotlVariant; 5] = [
        AxolotlVariant::Lucy,
        AxolotlVariant::Wild,
        AxolotlVariant::Gold,
        AxolotlVariant::Cyan,
        AxolotlVariant::Blue,
    ];

    /// MC `Variant.getId()`.
    pub fn id(self) -> i32 {
        match self {
            AxolotlVariant::Lucy => 0,
            AxolotlVariant::Wild => 1,
            AxolotlVariant::Gold => 2,
            AxolotlVariant::Cyan => 3,
            AxolotlVariant::Blue => 4,
        }
    }

    /// MC `Variant.getName()` / `getSerializedName()`.
    pub fn name(self) -> &'static str {
        match self {
            AxolotlVariant::Lucy => "lucy",
            AxolotlVariant::Wild => "wild",
            AxolotlVariant::Gold => "gold",
            AxolotlVariant::Cyan => "cyan",
            AxolotlVariant::Blue => "blue",
        }
    }

    /// MC `Variant.common` — blue is the only rare variant.
    pub fn is_common(self) -> bool {
        self != AxolotlVariant::Blue
    }

    /// MC `Variant.byId` — `ByIdMap.continuous(..., OutOfBoundsStrategy.ZERO)`
    /// (out-of-range ids map to `LUCY`).
    pub fn by_id(id: i32) -> AxolotlVariant {
        Self::VALUES
            .iter()
            .copied()
            .find(|v| v.id() == id)
            .unwrap_or(AxolotlVariant::Lucy)
    }

    /// MC `Variant.getCommonSpawnVariant` — uniform over the common variants
    /// (`values()` filtered by `common == true`, declaration order).
    pub fn get_common_spawn_variant(random: &mut impl VariantRandom) -> AxolotlVariant {
        Self::get_spawn_variant(random, true)
    }

    /// MC `Variant.getRareSpawnVariant` — uniform over the rare variants
    /// (only `BLUE` in vanilla).
    pub fn get_rare_spawn_variant(random: &mut impl VariantRandom) -> AxolotlVariant {
        Self::get_spawn_variant(random, false)
    }

    /// MC `Variant.getSpawnVariant(random, common)` — filter `values()` by
    /// the `common` flag, then `Util.getRandom(array, random)`.
    pub fn get_spawn_variant(random: &mut impl VariantRandom, common: bool) -> AxolotlVariant {
        let matching: Vec<AxolotlVariant> = Self::VALUES
            .iter()
            .copied()
            .filter(|v| v.is_common() == common)
            .collect();
        matching[random.next_int(matching.len() as i32) as usize]
    }
}

/// MC `Axolotl.useRareVariant` — `random.nextInt(1200) == 0`.
pub fn axolotl_use_rare_variant(random: &mut impl VariantRandom) -> bool {
    random.next_int(1200) == 0
}

/// MC `Axolotl.getBreedOffspring` variant roll: 1/1200 rare (blue), else a
/// random parent's variant.
pub fn axolotl_offspring_variant(
    random: &mut impl VariantRandom,
    parent_a: AxolotlVariant,
    parent_b: AxolotlVariant,
) -> AxolotlVariant {
    if axolotl_use_rare_variant(random) {
        AxolotlVariant::get_rare_spawn_variant(random)
    } else if random.next_boolean() {
        parent_a
    } else {
        parent_b
    }
}

/// MC `Axolotl.AxolotlGroupData` — two pre-rolled common variants plus the
/// `AgeableMobGroupData.groupSize` counter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AxolotlGroupData {
    pub types: Vec<AxolotlVariant>,
    pub group_size: i32,
}

impl AxolotlGroupData {
    /// MC `new AxolotlGroupData(Variant...)` (`AgeableMobGroupData(false)` →
    /// `groupSize` starts at 0 and is increased by the spawner per member).
    pub fn new(types: Vec<AxolotlVariant>) -> Self {
        AxolotlGroupData {
            types,
            group_size: 0,
        }
    }

    /// MC `AgeableMobGroupData.increaseGroupSizeByOne`.
    pub fn increase_group_size_by_one(&mut self) {
        self.group_size += 1;
    }

    /// MC `AxolotlGroupData.getVariant` —
    /// `types[random.nextInt(types.length)]`.
    pub fn get_variant(&self, random: &mut impl VariantRandom) -> AxolotlVariant {
        self.types[random.next_int(self.types.len() as i32) as usize]
    }
}

/// MC `Axolotl.finalizeSpawn` variant logic (the `BUCKET` reason early-out
/// is handled by callers): reuse the group data when present (baby when the
/// group already has >= 2 members), otherwise roll two fresh common
/// variants. Returns the picked variant, the (possibly new) group data and
/// whether this member spawns as a baby (`setAge(-24000)`).
pub fn axolotl_finalize_spawn_variant(
    random: &mut impl VariantRandom,
    group_data: Option<AxolotlGroupData>,
) -> (AxolotlVariant, AxolotlGroupData, bool) {
    let mut is_baby = false;
    let group = match group_data {
        Some(group) => {
            if group.group_size >= 2 {
                is_baby = true;
            }
            group
        }
        None => AxolotlGroupData::new(vec![
            AxolotlVariant::get_common_spawn_variant(random),
            AxolotlVariant::get_common_spawn_variant(random),
        ]),
    };
    let variant = group.get_variant(random);
    (variant, group, is_baby)
}

// ---------------------------------------------------------------------------
// Rabbit.Variant — MC `Rabbit.Variant` enum + getRandomRabbitVariant
// ---------------------------------------------------------------------------

/// MC `Rabbit.Variant` — `BROWN(0), WHITE(1), BLACK(2), WHITE_SPLOTCHED(3),
/// GOLD(4), SALT(5), EVIL(99)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RabbitVariant {
    Brown,
    White,
    Black,
    WhiteSplotched,
    Gold,
    Salt,
    Evil,
}

impl RabbitVariant {
    /// MC `Rabbit.Variant.DEFAULT` = `BROWN`.
    pub const DEFAULT: RabbitVariant = RabbitVariant::Brown;

    pub const VALUES: [RabbitVariant; 7] = [
        RabbitVariant::Brown,
        RabbitVariant::White,
        RabbitVariant::Black,
        RabbitVariant::WhiteSplotched,
        RabbitVariant::Gold,
        RabbitVariant::Salt,
        RabbitVariant::Evil,
    ];

    /// MC `Variant.id()`.
    pub fn id(self) -> i32 {
        match self {
            RabbitVariant::Brown => 0,
            RabbitVariant::White => 1,
            RabbitVariant::Black => 2,
            RabbitVariant::WhiteSplotched => 3,
            RabbitVariant::Gold => 4,
            RabbitVariant::Salt => 5,
            RabbitVariant::Evil => 99,
        }
    }

    /// MC `Variant.getSerializedName()`.
    pub fn name(self) -> &'static str {
        match self {
            RabbitVariant::Brown => "brown",
            RabbitVariant::White => "white",
            RabbitVariant::Black => "black",
            RabbitVariant::WhiteSplotched => "white_splotched",
            RabbitVariant::Gold => "gold",
            RabbitVariant::Salt => "salt",
            RabbitVariant::Evil => "evil",
        }
    }

    /// MC `Variant.byId` — `ByIdMap.sparse(..., DEFAULT)` (unknown ids map
    /// to `BROWN`).
    pub fn by_id(id: i32) -> RabbitVariant {
        Self::VALUES
            .iter()
            .copied()
            .find(|v| v.id() == id)
            .unwrap_or(RabbitVariant::Brown)
    }
}

/// MC `Rabbit.getRandomRabbitVariant(level, pos)`:
///
/// ```java
/// int i = level.getRandom().nextInt(100);
/// return biome.is(SPAWNS_WHITE_RABBITS)
///     ? (i < 80 ? WHITE : WHITE_SPLOTCHED)
///     : (biome.is(SPAWNS_GOLD_RABBITS)
///         ? GOLD
///         : (i < 50 ? BROWN : (i < 90 ? SALT : BLACK)));
/// ```
pub fn get_random_rabbit_variant(
    biome: &str,
    random: &mut impl VariantRandom,
) -> RabbitVariant {
    let i = random.next_int(100);
    if SPAWNS_WHITE_RABBITS.contains(&biome) {
        if i < 80 {
            RabbitVariant::White
        } else {
            RabbitVariant::WhiteSplotched
        }
    } else if SPAWNS_GOLD_RABBITS.contains(&biome) {
        RabbitVariant::Gold
    } else if i < 50 {
        RabbitVariant::Brown
    } else if i < 90 {
        RabbitVariant::Salt
    } else {
        RabbitVariant::Black
    }
}

// ---------------------------------------------------------------------------
// Parrot.Variant — MC `Parrot.Variant` enum
// ---------------------------------------------------------------------------

/// MC `Parrot.Variant` — `RED_BLUE(0), BLUE(1), GREEN(2), YELLOW_BLUE(3),
/// GRAY(4)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParrotVariant {
    RedBlue,
    Blue,
    Green,
    YellowBlue,
    Gray,
}

impl ParrotVariant {
    /// MC `Parrot.Variant.DEFAULT` = `RED_BLUE`.
    pub const DEFAULT: ParrotVariant = ParrotVariant::RedBlue;

    pub const VALUES: [ParrotVariant; 5] = [
        ParrotVariant::RedBlue,
        ParrotVariant::Blue,
        ParrotVariant::Green,
        ParrotVariant::YellowBlue,
        ParrotVariant::Gray,
    ];

    /// MC `Variant.getId()`.
    pub fn id(self) -> i32 {
        match self {
            ParrotVariant::RedBlue => 0,
            ParrotVariant::Blue => 1,
            ParrotVariant::Green => 2,
            ParrotVariant::YellowBlue => 3,
            ParrotVariant::Gray => 4,
        }
    }

    /// MC `Variant.getSerializedName()`.
    pub fn name(self) -> &'static str {
        match self {
            ParrotVariant::RedBlue => "red_blue",
            ParrotVariant::Blue => "blue",
            ParrotVariant::Green => "green",
            ParrotVariant::YellowBlue => "yellow_blue",
            ParrotVariant::Gray => "gray",
        }
    }

    /// MC `Variant.byId` — `ByIdMap.continuous(..., OutOfBoundsStrategy.CLAMP)`.
    pub fn by_id(id: i32) -> ParrotVariant {
        Self::VALUES[id.clamp(0, Self::VALUES.len() as i32 - 1) as usize]
    }

    /// MC `Parrot.finalizeSpawn` —
    /// `setVariant(Util.getRandom(Variant.values(), random))`.
    pub fn random_spawn_variant(random: &mut impl VariantRandom) -> ParrotVariant {
        Self::VALUES[random.next_int(Self::VALUES.len() as i32) as usize]
    }
}

// ---------------------------------------------------------------------------
// MushroomCow.Variant — MC `MushroomCow.Variant` (the old Mooshroom.Type)
// ---------------------------------------------------------------------------

/// MC `MushroomCow.Variant` (1.21.11 rename of `Mooshroom.Type`) —
/// `RED("red", 0, red mushroom block), BROWN("brown", 1, brown mushroom)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MushroomCowVariant {
    Red,
    Brown,
}

impl MushroomCowVariant {
    /// MC `MushroomCow.Variant.DEFAULT` = `RED`.
    pub const DEFAULT: MushroomCowVariant = MushroomCowVariant::Red;

    pub const VALUES: [MushroomCowVariant; 2] =
        [MushroomCowVariant::Red, MushroomCowVariant::Brown];

    /// MC `Variant.id()`.
    pub fn id(self) -> i32 {
        match self {
            MushroomCowVariant::Red => 0,
            MushroomCowVariant::Brown => 1,
        }
    }

    /// MC `Variant.getSerializedName()`.
    pub fn name(self) -> &'static str {
        match self {
            MushroomCowVariant::Red => "red",
            MushroomCowVariant::Brown => "brown",
        }
    }

    /// MC `Variant.byId` — `ByIdMap.continuous(..., OutOfBoundsStrategy.CLAMP)`.
    pub fn by_id(id: i32) -> MushroomCowVariant {
        Self::VALUES[id.clamp(0, 1) as usize]
    }
}

/// MC `MushroomCow.getOffspringVariant`: same-variant parents flip to the
/// other colour with probability 1/1024; otherwise a random parent's variant.
pub fn mushroom_cow_offspring_variant(
    random: &mut impl VariantRandom,
    parent_a: MushroomCowVariant,
    parent_b: MushroomCowVariant,
) -> MushroomCowVariant {
    if parent_a == parent_b && random.next_int(1024) == 0 {
        match parent_a {
            MushroomCowVariant::Brown => MushroomCowVariant::Red,
            MushroomCowVariant::Red => MushroomCowVariant::Brown,
        }
    } else if random.next_boolean() {
        parent_a
    } else {
        parent_b
    }
}

// ---------------------------------------------------------------------------
// Fox.Variant — MC `Fox.Variant` enum
// ---------------------------------------------------------------------------

/// MC `Fox.Variant` — `RED(0, "red"), SNOW(1, "snow")`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FoxVariant {
    Red,
    Snow,
}

impl FoxVariant {
    /// MC `Fox.Variant.DEFAULT` = `RED`.
    pub const DEFAULT: FoxVariant = FoxVariant::Red;

    pub const VALUES: [FoxVariant; 2] = [FoxVariant::Red, FoxVariant::Snow];

    /// MC `Variant.getId()`.
    pub fn id(self) -> i32 {
        match self {
            FoxVariant::Red => 0,
            FoxVariant::Snow => 1,
        }
    }

    /// MC `Variant.getSerializedName()`.
    pub fn name(self) -> &'static str {
        match self {
            FoxVariant::Red => "red",
            FoxVariant::Snow => "snow",
        }
    }

    /// MC `Variant.byId` — `ByIdMap.continuous(..., OutOfBoundsStrategy.ZERO)`
    /// (out-of-range ids map to `RED`).
    pub fn by_id(id: i32) -> FoxVariant {
        Self::VALUES
            .iter()
            .copied()
            .find(|v| v.id() == id)
            .unwrap_or(FoxVariant::Red)
    }

    /// MC `Variant.byBiome` — `SPAWNS_SNOW_FOXES` biome ⇒ `SNOW`, else `RED`.
    pub fn by_biome(biome: &str) -> FoxVariant {
        if SPAWNS_SNOW_FOXES.contains(&biome) {
            FoxVariant::Snow
        } else {
            FoxVariant::Red
        }
    }
}

// ---------------------------------------------------------------------------
// TropicalFish — MC `TropicalFish` patterns, packing and spawn generation
// ---------------------------------------------------------------------------

/// MC `TropicalFish.Base` — `SMALL(0), LARGE(1)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TropicalFishBase {
    Small,
    Large,
}

impl TropicalFishBase {
    pub fn id(self) -> i32 {
        match self {
            TropicalFishBase::Small => 0,
            TropicalFishBase::Large => 1,
        }
    }
}

/// MC `TropicalFish.Pattern` — declaration order with
/// `packedId = base.id | patternIndex << 8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TropicalFishPattern {
    Kob,
    Sunstreak,
    Snooper,
    Dasher,
    Brinely,
    Spotty,
    Flopper,
    Stripey,
    Glitter,
    Blockfish,
    Betty,
    Clayfish,
}

impl TropicalFishPattern {
    pub const VALUES: [TropicalFishPattern; 12] = [
        TropicalFishPattern::Kob,
        TropicalFishPattern::Sunstreak,
        TropicalFishPattern::Snooper,
        TropicalFishPattern::Dasher,
        TropicalFishPattern::Brinely,
        TropicalFishPattern::Spotty,
        TropicalFishPattern::Flopper,
        TropicalFishPattern::Stripey,
        TropicalFishPattern::Glitter,
        TropicalFishPattern::Blockfish,
        TropicalFishPattern::Betty,
        TropicalFishPattern::Clayfish,
    ];

    /// MC `Pattern.getSerializedName()`.
    pub fn name(self) -> &'static str {
        match self {
            TropicalFishPattern::Kob => "kob",
            TropicalFishPattern::Sunstreak => "sunstreak",
            TropicalFishPattern::Snooper => "snooper",
            TropicalFishPattern::Dasher => "dasher",
            TropicalFishPattern::Brinely => "brinely",
            TropicalFishPattern::Spotty => "spotty",
            TropicalFishPattern::Flopper => "flopper",
            TropicalFishPattern::Stripey => "stripey",
            TropicalFishPattern::Glitter => "glitter",
            TropicalFishPattern::Blockfish => "blockfish",
            TropicalFishPattern::Betty => "betty",
            TropicalFishPattern::Clayfish => "clayfish",
        }
    }

    /// MC `Pattern.base()`.
    pub fn base(self) -> TropicalFishBase {
        match self {
            TropicalFishPattern::Kob
            | TropicalFishPattern::Sunstreak
            | TropicalFishPattern::Snooper
            | TropicalFishPattern::Dasher
            | TropicalFishPattern::Brinely
            | TropicalFishPattern::Spotty => TropicalFishBase::Small,
            TropicalFishPattern::Flopper
            | TropicalFishPattern::Stripey
            | TropicalFishPattern::Glitter
            | TropicalFishPattern::Blockfish
            | TropicalFishPattern::Betty
            | TropicalFishPattern::Clayfish => TropicalFishBase::Large,
        }
    }

    /// MC `Pattern.getPackedId()` — `base.id | index << 8`.
    pub fn packed_id(self) -> i32 {
        let index = match self {
            TropicalFishPattern::Kob | TropicalFishPattern::Flopper => 0,
            TropicalFishPattern::Sunstreak | TropicalFishPattern::Stripey => 1,
            TropicalFishPattern::Snooper | TropicalFishPattern::Glitter => 2,
            TropicalFishPattern::Dasher | TropicalFishPattern::Blockfish => 3,
            TropicalFishPattern::Brinely | TropicalFishPattern::Betty => 4,
            TropicalFishPattern::Spotty | TropicalFishPattern::Clayfish => 5,
        };
        self.base().id() | index << 8
    }

    /// MC `Pattern.byId` — `ByIdMap.sparse(..., KOB)` (unknown ids map to
    /// `KOB`).
    pub fn by_id(id: i32) -> TropicalFishPattern {
        Self::VALUES
            .iter()
            .copied()
            .find(|p| p.packed_id() == id)
            .unwrap_or(TropicalFishPattern::Kob)
    }
}

/// MC `DyeColor` — `(id, name)` for the 16 colours in declaration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DyeColor {
    White,
    Orange,
    Magenta,
    LightBlue,
    Yellow,
    Lime,
    Pink,
    Gray,
    LightGray,
    Cyan,
    Purple,
    Blue,
    Brown,
    Green,
    Red,
    Black,
}

impl DyeColor {
    pub const VALUES: [DyeColor; 16] = [
        DyeColor::White,
        DyeColor::Orange,
        DyeColor::Magenta,
        DyeColor::LightBlue,
        DyeColor::Yellow,
        DyeColor::Lime,
        DyeColor::Pink,
        DyeColor::Gray,
        DyeColor::LightGray,
        DyeColor::Cyan,
        DyeColor::Purple,
        DyeColor::Blue,
        DyeColor::Brown,
        DyeColor::Green,
        DyeColor::Red,
        DyeColor::Black,
    ];

    /// MC `DyeColor.getId()`.
    pub fn id(self) -> i32 {
        Self::VALUES.iter().position(|c| *c == self).unwrap() as i32
    }

    /// MC `DyeColor.getName()`.
    pub fn name(self) -> &'static str {
        match self {
            DyeColor::White => "white",
            DyeColor::Orange => "orange",
            DyeColor::Magenta => "magenta",
            DyeColor::LightBlue => "light_blue",
            DyeColor::Yellow => "yellow",
            DyeColor::Lime => "lime",
            DyeColor::Pink => "pink",
            DyeColor::Gray => "gray",
            DyeColor::LightGray => "light_gray",
            DyeColor::Cyan => "cyan",
            DyeColor::Purple => "purple",
            DyeColor::Blue => "blue",
            DyeColor::Brown => "brown",
            DyeColor::Green => "green",
            DyeColor::Red => "red",
            DyeColor::Black => "black",
        }
    }

    /// MC `DyeColor.byId` — `ByIdMap.continuous(..., ZERO)` (out-of-range
    /// maps to `WHITE`).
    pub fn by_id(id: i32) -> DyeColor {
        Self::VALUES
            .iter()
            .copied()
            .find(|c| c.id() == id)
            .unwrap_or(DyeColor::White)
    }
}

/// MC `TropicalFish.Variant` record — `(pattern, baseColor, patternColor)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TropicalFishVariant {
    pub pattern: TropicalFishPattern,
    pub base_color: DyeColor,
    pub pattern_color: DyeColor,
}

/// MC `TropicalFish.DEFAULT_VARIANT` — `new Variant(KOB, WHITE, WHITE)`.
pub const TROPICAL_FISH_DEFAULT_VARIANT: TropicalFishVariant = TropicalFishVariant {
    pattern: TropicalFishPattern::Kob,
    base_color: DyeColor::White,
    pattern_color: DyeColor::White,
};

/// MC `TropicalFish.COMMON_VARIANTS` — the 22 predefined variants, in
/// declaration order (also the `predefined` tooltip-name indices).
pub const TROPICAL_FISH_COMMON_VARIANTS: &[TropicalFishVariant] = &[
    TropicalFishVariant { pattern: TropicalFishPattern::Stripey, base_color: DyeColor::Orange, pattern_color: DyeColor::Gray },
    TropicalFishVariant { pattern: TropicalFishPattern::Flopper, base_color: DyeColor::Gray, pattern_color: DyeColor::Gray },
    TropicalFishVariant { pattern: TropicalFishPattern::Flopper, base_color: DyeColor::Gray, pattern_color: DyeColor::Blue },
    TropicalFishVariant { pattern: TropicalFishPattern::Clayfish, base_color: DyeColor::White, pattern_color: DyeColor::Gray },
    TropicalFishVariant { pattern: TropicalFishPattern::Sunstreak, base_color: DyeColor::Blue, pattern_color: DyeColor::Gray },
    TropicalFishVariant { pattern: TropicalFishPattern::Kob, base_color: DyeColor::Orange, pattern_color: DyeColor::White },
    TropicalFishVariant { pattern: TropicalFishPattern::Spotty, base_color: DyeColor::Pink, pattern_color: DyeColor::LightBlue },
    TropicalFishVariant { pattern: TropicalFishPattern::Blockfish, base_color: DyeColor::Purple, pattern_color: DyeColor::Yellow },
    TropicalFishVariant { pattern: TropicalFishPattern::Clayfish, base_color: DyeColor::White, pattern_color: DyeColor::Red },
    TropicalFishVariant { pattern: TropicalFishPattern::Spotty, base_color: DyeColor::White, pattern_color: DyeColor::Yellow },
    TropicalFishVariant { pattern: TropicalFishPattern::Glitter, base_color: DyeColor::White, pattern_color: DyeColor::Gray },
    TropicalFishVariant { pattern: TropicalFishPattern::Clayfish, base_color: DyeColor::White, pattern_color: DyeColor::Orange },
    TropicalFishVariant { pattern: TropicalFishPattern::Dasher, base_color: DyeColor::Cyan, pattern_color: DyeColor::Pink },
    TropicalFishVariant { pattern: TropicalFishPattern::Brinely, base_color: DyeColor::Lime, pattern_color: DyeColor::LightBlue },
    TropicalFishVariant { pattern: TropicalFishPattern::Betty, base_color: DyeColor::Red, pattern_color: DyeColor::White },
    TropicalFishVariant { pattern: TropicalFishPattern::Snooper, base_color: DyeColor::Gray, pattern_color: DyeColor::Red },
    TropicalFishVariant { pattern: TropicalFishPattern::Blockfish, base_color: DyeColor::Red, pattern_color: DyeColor::White },
    TropicalFishVariant { pattern: TropicalFishPattern::Flopper, base_color: DyeColor::White, pattern_color: DyeColor::Yellow },
    TropicalFishVariant { pattern: TropicalFishPattern::Kob, base_color: DyeColor::Red, pattern_color: DyeColor::White },
    TropicalFishVariant { pattern: TropicalFishPattern::Sunstreak, base_color: DyeColor::Gray, pattern_color: DyeColor::White },
    TropicalFishVariant { pattern: TropicalFishPattern::Dasher, base_color: DyeColor::Cyan, pattern_color: DyeColor::Yellow },
    TropicalFishVariant { pattern: TropicalFishPattern::Flopper, base_color: DyeColor::Yellow, pattern_color: DyeColor::Yellow },
];

impl TropicalFishVariant {
    /// MC `new Variant(int packedId)`.
    pub fn from_packed_id(packed: i32) -> Self {
        TropicalFishVariant {
            pattern: TropicalFishPattern::by_id(packed & 0xFFFF),
            base_color: DyeColor::by_id((packed >> 16) & 0xFF),
            pattern_color: DyeColor::by_id((packed >> 24) & 0xFF),
        }
    }

    /// MC `TropicalFish.packVariant(pattern, baseColor, patternColor)` —
    /// `pattern.getPackedId() & 0xFFFF | (base & 0xFF) << 16
    /// | (patternColor & 0xFF) << 24`.
    pub fn packed_id(self) -> i32 {
        (self.pattern.packed_id() & 0xFFFF)
            | ((self.base_color.id() & 0xFF) << 16)
            | ((self.pattern_color.id() & 0xFF) << 24)
    }
}

/// MC `TropicalFish.finalizeSpawn` variant generation. With no group data:
/// 90% chance (`nextFloat() < 0.9D`) of a uniform `COMMON_VARIANTS` pick
/// (which starts a school), otherwise a fully random pattern + two random
/// colours (and `isSchool = false`). Returns the variant and whether the
/// fish is schooling.
pub fn tropical_fish_spawn_variant(
    random: &mut impl VariantRandom,
    group_variant: Option<TropicalFishVariant>,
) -> (TropicalFishVariant, bool) {
    if let Some(variant) = group_variant {
        return (variant, true);
    }
    if (random.next_float() as f64) < 0.9 {
        let variant =
            TROPICAL_FISH_COMMON_VARIANTS[random.next_int(TROPICAL_FISH_COMMON_VARIANTS.len() as i32) as usize];
        (variant, true)
    } else {
        let pattern =
            TropicalFishPattern::VALUES[random.next_int(TropicalFishPattern::VALUES.len() as i32) as usize];
        let base = DyeColor::VALUES[random.next_int(DyeColor::VALUES.len() as i32) as usize];
        let pattern_color = DyeColor::VALUES[random.next_int(DyeColor::VALUES.len() as i32) as usize];
        (
            TropicalFishVariant {
                pattern,
                base_color: base,
                pattern_color,
            },
            false,
        )
    }
}

// ---------------------------------------------------------------------------
// Slime size / Creeper charged — non-registry variant state
// ---------------------------------------------------------------------------

/// MC `Slime.finalizeSpawn` size roll:
///
/// ```java
/// int i = random.nextInt(3);
/// if (i < 2 && random.nextFloat() < 0.5F * difficulty.getSpecialMultiplier()) ++i;
/// int j = 1 << i;
/// this.setSize(j, true);
/// ```
pub fn slime_spawn_size(random: &mut impl VariantRandom, special_multiplier: f64) -> i32 {
    let mut i = random.next_int(3);
    if i < 2 && (random.next_float() as f64) < 0.5 * special_multiplier {
        i += 1;
    }
    1 << i
}

/// MC `Slime.addAdditionalSaveData` stores `Size` as `getSize() - 1`.
pub fn slime_saved_size(size: i32) -> i32 {
    size - 1
}

/// MC `Slime.readAdditionalSaveData` — `setSize(getIntOr("Size", 0) + 1)`.
pub fn slime_size_from_saved(saved: i32) -> i32 {
    saved + 1
}

/// MC `Creeper` charged-creeper save tag (`putBoolean("powered", ...)`).
pub const CREEPER_TAG_POWERED: &str = "powered";

// ---------------------------------------------------------------------------
// VillagerType / VillagerProfession — MC `VillagerType` / `VillagerProfession`
// ---------------------------------------------------------------------------

/// MC `VillagerType` registry keys (bootstrap order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VillagerType {
    Desert,
    Jungle,
    Plains,
    Savanna,
    Snow,
    Swamp,
    Taiga,
}

impl VillagerType {
    pub const VALUES: [VillagerType; 7] = [
        VillagerType::Desert,
        VillagerType::Jungle,
        VillagerType::Plains,
        VillagerType::Savanna,
        VillagerType::Snow,
        VillagerType::Swamp,
        VillagerType::Taiga,
    ];

    /// MC registry name without namespace.
    pub fn name(self) -> &'static str {
        match self {
            VillagerType::Desert => "desert",
            VillagerType::Jungle => "jungle",
            VillagerType::Plains => "plains",
            VillagerType::Savanna => "savanna",
            VillagerType::Snow => "snow",
            VillagerType::Swamp => "swamp",
            VillagerType::Taiga => "taiga",
        }
    }
}

/// MC `VillagerType.BY_BIOME` (HashMap built in the class initializer).
/// Entries transcribed in MC insertion order.
pub const VILLAGER_TYPE_BY_BIOME: &[(&str, VillagerType)] = &[
    ("badlands", VillagerType::Desert),
    ("desert", VillagerType::Desert),
    ("eroded_badlands", VillagerType::Desert),
    ("wooded_badlands", VillagerType::Desert),
    ("bamboo_jungle", VillagerType::Jungle),
    ("jungle", VillagerType::Jungle),
    ("sparse_jungle", VillagerType::Jungle),
    ("savanna_plateau", VillagerType::Savanna),
    ("savanna", VillagerType::Savanna),
    ("windswept_savanna", VillagerType::Savanna),
    ("deep_frozen_ocean", VillagerType::Snow),
    ("frozen_ocean", VillagerType::Snow),
    ("frozen_river", VillagerType::Snow),
    ("ice_spikes", VillagerType::Snow),
    ("snowy_beach", VillagerType::Snow),
    ("snowy_taiga", VillagerType::Snow),
    ("snowy_plains", VillagerType::Snow),
    ("grove", VillagerType::Snow),
    ("snowy_slopes", VillagerType::Snow),
    ("frozen_peaks", VillagerType::Snow),
    ("jagged_peaks", VillagerType::Snow),
    ("swamp", VillagerType::Swamp),
    ("mangrove_swamp", VillagerType::Swamp),
    ("old_growth_spruce_taiga", VillagerType::Taiga),
    ("old_growth_pine_taiga", VillagerType::Taiga),
    ("windswept_gravelly_hills", VillagerType::Taiga),
    ("windswept_hills", VillagerType::Taiga),
    ("taiga", VillagerType::Taiga),
    ("windswept_forest", VillagerType::Taiga),
];

/// MC `VillagerType.byBiome(Holder<Biome>)` — biome key lookup in
/// [`VILLAGER_TYPE_BY_BIOME`], defaulting to `PLAINS` (also the fallback for
/// biomes without a registry key).
pub fn villager_type_by_biome(biome: &str) -> VillagerType {
    VILLAGER_TYPE_BY_BIOME
        .iter()
        .find(|(b, _)| *b == biome)
        .map(|(_, t)| *t)
        .unwrap_or(VillagerType::Plains)
}

/// MC `VillagerProfession` registry keys (declaration order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VillagerProfession {
    None,
    Armorer,
    Butcher,
    Cartographer,
    Cleric,
    Farmer,
    Fisherman,
    Fletcher,
    Leatherworker,
    Librarian,
    Mason,
    Nitwit,
    Shepherd,
    Toolsmith,
    Weaponsmith,
}

impl VillagerProfession {
    pub const VALUES: [VillagerProfession; 15] = [
        VillagerProfession::None,
        VillagerProfession::Armorer,
        VillagerProfession::Butcher,
        VillagerProfession::Cartographer,
        VillagerProfession::Cleric,
        VillagerProfession::Farmer,
        VillagerProfession::Fisherman,
        VillagerProfession::Fletcher,
        VillagerProfession::Leatherworker,
        VillagerProfession::Librarian,
        VillagerProfession::Mason,
        VillagerProfession::Nitwit,
        VillagerProfession::Shepherd,
        VillagerProfession::Toolsmith,
        VillagerProfession::Weaponsmith,
    ];

    /// MC registry name without namespace.
    pub fn name(self) -> &'static str {
        match self {
            VillagerProfession::None => "none",
            VillagerProfession::Armorer => "armorer",
            VillagerProfession::Butcher => "butcher",
            VillagerProfession::Cartographer => "cartographer",
            VillagerProfession::Cleric => "cleric",
            VillagerProfession::Farmer => "farmer",
            VillagerProfession::Fisherman => "fisherman",
            VillagerProfession::Fletcher => "fletcher",
            VillagerProfession::Leatherworker => "leatherworker",
            VillagerProfession::Librarian => "librarian",
            VillagerProfession::Mason => "mason",
            VillagerProfession::Nitwit => "nitwit",
            VillagerProfession::Shepherd => "shepherd",
            VillagerProfession::Toolsmith => "toolsmith",
            VillagerProfession::Weaponsmith => "weaponsmith",
        }
    }

    /// Lookup by registry name.
    pub fn by_name(name: &str) -> Option<VillagerProfession> {
        Self::VALUES.iter().copied().find(|p| p.name() == name)
    }
}

// ---------------------------------------------------------------------------
// PaintingVariant — MC `PaintingVariants.bootstrap`
// ---------------------------------------------------------------------------

/// One entry of MC `Registries.PAINTING_VARIANT` (bootstrap order = raw id).
/// `show_author` is `false` for the entries registered with the `false`
/// flag (`WITHER`, `EARTH`, `WIND`, `WATER`, `FIRE`); the MC `title` is
/// always present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaintingVariantEntry {
    pub id: i32,
    pub name: &'static str,
    /// MC `PaintingVariant.width` (blocks).
    pub width: i32,
    /// MC `PaintingVariant.height` (blocks).
    pub height: i32,
    /// MC author-text optional (the `register(..., false)` entries).
    pub show_author: bool,
}

impl PaintingVariantEntry {
    /// MC `PaintingVariant.area()` — `width * height`.
    pub fn area(&self) -> i32 {
        self.width * self.height
    }

    /// MC `PaintingVariant.assetId` — the registry identifier itself.
    pub fn registry_name(&self) -> String {
        format!("minecraft:{}", self.name)
    }
}

/// MC `PaintingVariants.bootstrap` — all 51 vanilla paintings in
/// registration order with `(width, height)` and the author flag.
pub const PAINTING_VARIANTS: &[PaintingVariantEntry] = &[
    PaintingVariantEntry { id: 0, name: "kebab", width: 1, height: 1, show_author: true },
    PaintingVariantEntry { id: 1, name: "aztec", width: 1, height: 1, show_author: true },
    PaintingVariantEntry { id: 2, name: "alban", width: 1, height: 1, show_author: true },
    PaintingVariantEntry { id: 3, name: "aztec2", width: 1, height: 1, show_author: true },
    PaintingVariantEntry { id: 4, name: "bomb", width: 1, height: 1, show_author: true },
    PaintingVariantEntry { id: 5, name: "plant", width: 1, height: 1, show_author: true },
    PaintingVariantEntry { id: 6, name: "wasteland", width: 1, height: 1, show_author: true },
    PaintingVariantEntry { id: 7, name: "pool", width: 2, height: 1, show_author: true },
    PaintingVariantEntry { id: 8, name: "courbet", width: 2, height: 1, show_author: true },
    PaintingVariantEntry { id: 9, name: "sea", width: 2, height: 1, show_author: true },
    PaintingVariantEntry { id: 10, name: "sunset", width: 2, height: 1, show_author: true },
    PaintingVariantEntry { id: 11, name: "creebet", width: 2, height: 1, show_author: true },
    PaintingVariantEntry { id: 12, name: "wanderer", width: 1, height: 2, show_author: true },
    PaintingVariantEntry { id: 13, name: "graham", width: 1, height: 2, show_author: true },
    PaintingVariantEntry { id: 14, name: "match", width: 2, height: 2, show_author: true },
    PaintingVariantEntry { id: 15, name: "bust", width: 2, height: 2, show_author: true },
    PaintingVariantEntry { id: 16, name: "stage", width: 2, height: 2, show_author: true },
    PaintingVariantEntry { id: 17, name: "void", width: 2, height: 2, show_author: true },
    PaintingVariantEntry { id: 18, name: "skull_and_roses", width: 2, height: 2, show_author: true },
    PaintingVariantEntry { id: 19, name: "wither", width: 2, height: 2, show_author: false },
    PaintingVariantEntry { id: 20, name: "fighters", width: 4, height: 2, show_author: true },
    PaintingVariantEntry { id: 21, name: "pointer", width: 4, height: 4, show_author: true },
    PaintingVariantEntry { id: 22, name: "pigscene", width: 4, height: 4, show_author: true },
    PaintingVariantEntry { id: 23, name: "burning_skull", width: 4, height: 4, show_author: true },
    PaintingVariantEntry { id: 24, name: "skeleton", width: 4, height: 3, show_author: true },
    PaintingVariantEntry { id: 25, name: "earth", width: 2, height: 2, show_author: false },
    PaintingVariantEntry { id: 26, name: "wind", width: 2, height: 2, show_author: false },
    PaintingVariantEntry { id: 27, name: "water", width: 2, height: 2, show_author: false },
    PaintingVariantEntry { id: 28, name: "fire", width: 2, height: 2, show_author: false },
    PaintingVariantEntry { id: 29, name: "donkey_kong", width: 4, height: 3, show_author: true },
    PaintingVariantEntry { id: 30, name: "baroque", width: 2, height: 2, show_author: true },
    PaintingVariantEntry { id: 31, name: "humble", width: 2, height: 2, show_author: true },
    PaintingVariantEntry { id: 32, name: "meditative", width: 1, height: 1, show_author: true },
    PaintingVariantEntry { id: 33, name: "prairie_ride", width: 1, height: 2, show_author: true },
    PaintingVariantEntry { id: 34, name: "unpacked", width: 4, height: 4, show_author: true },
    PaintingVariantEntry { id: 35, name: "backyard", width: 3, height: 4, show_author: true },
    PaintingVariantEntry { id: 36, name: "bouquet", width: 3, height: 3, show_author: true },
    PaintingVariantEntry { id: 37, name: "cavebird", width: 3, height: 3, show_author: true },
    PaintingVariantEntry { id: 38, name: "changing", width: 4, height: 2, show_author: true },
    PaintingVariantEntry { id: 39, name: "cotan", width: 3, height: 3, show_author: true },
    PaintingVariantEntry { id: 40, name: "endboss", width: 3, height: 3, show_author: true },
    PaintingVariantEntry { id: 41, name: "fern", width: 3, height: 3, show_author: true },
    PaintingVariantEntry { id: 42, name: "finding", width: 4, height: 2, show_author: true },
    PaintingVariantEntry { id: 43, name: "lowmist", width: 4, height: 2, show_author: true },
    PaintingVariantEntry { id: 44, name: "orb", width: 4, height: 4, show_author: true },
    PaintingVariantEntry { id: 45, name: "owlemons", width: 3, height: 3, show_author: true },
    PaintingVariantEntry { id: 46, name: "passage", width: 4, height: 2, show_author: true },
    PaintingVariantEntry { id: 47, name: "pond", width: 3, height: 4, show_author: true },
    PaintingVariantEntry { id: 48, name: "sunflowers", width: 3, height: 3, show_author: true },
    PaintingVariantEntry { id: 49, name: "tides", width: 3, height: 3, show_author: true },
    PaintingVariantEntry { id: 50, name: "dennis", width: 3, height: 3, show_author: true },
];

/// Lookup a painting variant by registry name.
pub fn painting_variant_by_name(name: &str) -> Option<&'static PaintingVariantEntry> {
    PAINTING_VARIANTS.iter().find(|p| p.name == name)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Scripted RNG so selection paths are pin-testable.
    struct ScriptedRng {
        ints: Vec<i32>,
        floats: Vec<f32>,
        int_calls: usize,
        float_calls: usize,
    }

    impl ScriptedRng {
        fn new(ints: Vec<i32>, floats: Vec<f32>) -> Self {
            ScriptedRng {
                ints,
                floats,
                int_calls: 0,
                float_calls: 0,
            }
        }
    }

    impl VariantRandom for ScriptedRng {
        fn next_int(&mut self, _bound: i32) -> i32 {
            let v = self.ints[self.int_calls % self.ints.len()];
            self.int_calls += 1;
            v
        }
        fn next_float(&mut self) -> f32 {
            let v = self.floats[self.float_calls % self.floats.len()];
            self.float_calls += 1;
            v
        }
    }

    // The selection engine (`priority_pick`, `select_variant_to_spawn`,
    // `pick_random_wolf_sound_variant`) is generic over `JavaRandom`; reuse the
    // scripted ints so `int_calls` counts both entry points.
    impl JavaRandom for ScriptedRng {
        fn next_int(&mut self, bound: i32) -> i32 {
            VariantRandom::next_int(self, bound)
        }
    }

    fn ctx(biome: &'static str) -> SpawnContext<'static> {
        SpawnContext {
            biome,
            structures_at_pos: &[],
            moon_brightness: 0.0,
        }
    }

    // ── PriorityProvider.select / pick engine ─────────────────────────────

    #[test]
    fn priority_select_keeps_highest_passing_priority() {
        // Frog-style registry in a warm biome: warm (priority 1) beats
        // temperate (fallback priority 0); cold fails its biome check.
        let selected = priority_select(FROG_VARIANTS.entries, &ctx("desert"));
        assert_eq!(selected, vec![FROG_VARIANTS.by_name("warm").unwrap()]);

        // Temperate biome (e.g. plains): only the fallback matches.
        let selected = priority_select(FROG_VARIANTS.entries, &ctx("plains"));
        assert_eq!(selected, vec![FROG_VARIANTS.by_name("temperate").unwrap()]);

        // End biome -> cold frog (the #is_end expansion).
        let selected = priority_select(FROG_VARIANTS.entries, &ctx("end_highlands"));
        assert_eq!(selected, vec![FROG_VARIANTS.by_name("cold").unwrap()]);
    }

    #[test]
    fn priority_select_survivors_share_top_priority() {
        // All same-priority entries survive when all conditions pass.
        static FALLBACKS: &[VariantEntry] = &[
            VariantEntry { id: 0, name: "a", asset: VariantAsset::Texture("a"), selectors: &[Selector::fallback(0)] },
            VariantEntry { id: 1, name: "b", asset: VariantAsset::Texture("b"), selectors: &[Selector::fallback(0)] },
            VariantEntry { id: 2, name: "c", asset: VariantAsset::Texture("c"), selectors: &[Selector::fallback(0)] },
        ];
        let selected = priority_select(FALLBACKS, &ctx("plains"));
        assert_eq!(selected.len(), 3);
        // Registry order is preserved (stable sort).
        assert_eq!(
            selected.iter().map(|e| e.name).collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
    }

    #[test]
    fn priority_select_is_empty_when_nothing_matches() {
        static ONLY_BIOME: &[VariantEntry] = &[VariantEntry {
            id: 0,
            name: "x",
            asset: VariantAsset::Texture("x"),
            selectors: &[Selector::single(SpawnCondition::Biome(&["grove"]), 1)],
        }];
        assert!(priority_select(ONLY_BIOME, &ctx("plains")).is_empty());
        assert_eq!(priority_pick(ONLY_BIOME, &ctx("plains"), &mut ScriptedRng::new(vec![0], vec![])), None);
    }

    #[test]
    fn cat_all_black_structure_priority_beats_full_moon() {
        // Swamp hut + full moon: the structure selector (priority 1) wins
        // outright; no other variant survives.
        let context = SpawnContext {
            biome: "swamp",
            structures_at_pos: &["swamp_hut"],
            moon_brightness: 1.0,
        };
        let selected = priority_select(CAT_VARIANTS.entries, &context);
        assert_eq!(selected, vec![CAT_VARIANTS.by_name("all_black").unwrap()]);
    }

    #[test]
    fn cat_all_black_joins_pool_on_full_moon() {
        // Full moon (brightness 1.0 >= 0.9), no structure: all_black's
        // priority-0 selector passes alongside the ten fallbacks -> 11
        // equally weighted candidates.
        let context = SpawnContext {
            biome: "plains",
            structures_at_pos: &[],
            moon_brightness: MOON_BRIGHTNESS_PER_PHASE[0],
        };
        let selected = priority_select(CAT_VARIANTS.entries, &context);
        assert_eq!(selected.len(), 11);
        assert!(selected.contains(&CAT_VARIANTS.by_name("all_black").unwrap()));
    }

    #[test]
    fn cat_default_pool_is_ten_without_moon_or_structure() {
        // Gibbous moon (0.75 < 0.9): only the ten fallback variants.
        let context = SpawnContext {
            biome: "plains",
            structures_at_pos: &[],
            moon_brightness: MOON_BRIGHTNESS_PER_PHASE[1],
        };
        let selected = priority_select(CAT_VARIANTS.entries, &context);
        assert_eq!(selected.len(), 10);
        assert!(!selected.contains(&CAT_VARIANTS.by_name("all_black").unwrap()));
    }

    #[test]
    fn wolf_biome_variant_selection() {
        let snowy = WOLF_VARIANTS.select_variant_to_spawn(&ctx("grove"), &mut ScriptedRng::new(vec![0], vec![]));
        assert_eq!(snowy.unwrap().name, "snowy");

        let black = WOLF_VARIANTS.select_variant_to_spawn(
            &ctx("old_growth_pine_taiga"),
            &mut ScriptedRng::new(vec![0], vec![]),
        );
        assert_eq!(black.unwrap().name, "black");

        let striped = WOLF_VARIANTS.select_variant_to_spawn(&ctx("eroded_badlands"), &mut ScriptedRng::new(vec![0], vec![]));
        assert_eq!(striped.unwrap().name, "striped");

        // Unmatched biome -> pale fallback only.
        let pale = WOLF_VARIANTS.select_variant_to_spawn(&ctx("plains"), &mut ScriptedRng::new(vec![0], vec![]));
        assert_eq!(pale.unwrap().name, "pale");
    }

    #[test]
    fn cow_variant_temperate_warm_cold() {
        assert_eq!(
            COW_VARIANTS.select_variant_to_spawn(&ctx("plains"), &mut ScriptedRng::new(vec![0], vec![])).unwrap().name,
            "temperate"
        );
        assert_eq!(
            COW_VARIANTS.select_variant_to_spawn(&ctx("desert"), &mut ScriptedRng::new(vec![0], vec![])).unwrap().name,
            "warm"
        );
        assert_eq!(
            COW_VARIANTS.select_variant_to_spawn(&ctx("taiga"), &mut ScriptedRng::new(vec![0], vec![])).unwrap().name,
            "cold"
        );
        // Model types match CowVariants.bootstrap.
        assert_eq!(COW_VARIANTS.by_name("temperate").unwrap().asset, VariantAsset::Cow { model: CowModelType::Normal, texture: "entity/cow/temperate_cow" });
        assert_eq!(COW_VARIANTS.by_name("warm").unwrap().asset, VariantAsset::Cow { model: CowModelType::Warm, texture: "entity/cow/warm_cow" });
        assert_eq!(COW_VARIANTS.by_name("cold").unwrap().asset, VariantAsset::Cow { model: CowModelType::Cold, texture: "entity/cow/cold_cow" });
    }

    #[test]
    fn registry_defaults_match_mc() {
        assert_eq!(CAT_VARIANTS.default_variant().name, "black");
        assert_eq!(FROG_VARIANTS.default_variant().name, "temperate");
        assert_eq!(WOLF_VARIANTS.default_variant().name, "pale");
        assert_eq!(COW_VARIANTS.default_variant().name, "temperate");
        assert_eq!(CAT_VARIANTS.by_id(10).unwrap().name, "all_black");
        assert_eq!(CAT_VARIANTS.by_name("tabby").unwrap().registry_name(), "minecraft:tabby");
    }

    #[test]
    fn wolf_sound_variant_pick_is_uniform_over_seven() {
        let mut rng = ScriptedRng::new(vec![0, 3, 6], vec![]);
        assert_eq!(pick_random_wolf_sound_variant(&mut rng), "classic");
        assert_eq!(pick_random_wolf_sound_variant(&mut rng), "angry");
        assert_eq!(pick_random_wolf_sound_variant(&mut rng), "cute");
        assert_eq!(WOLF_SOUND_VARIANTS.len(), 7);
        assert_eq!(WOLF_SOUND_VARIANTS[1], ("puglin", "_puglin"));
    }

    // ── Axolotl ────────────────────────────────────────────────────────────

    #[test]
    fn axolotl_variant_table_matches_mc() {
        let expected = [(0, "lucy", true), (1, "wild", true), (2, "gold", true), (3, "cyan", true), (4, "blue", false)];
        for (i, (id, name, common)) in expected.iter().enumerate() {
            let v = AxolotlVariant::VALUES[i];
            assert_eq!(v.id(), *id);
            assert_eq!(v.name(), *name);
            assert_eq!(v.is_common(), *common);
            assert_eq!(AxolotlVariant::by_id(*id), v);
        }
        assert_eq!(AxolotlVariant::DEFAULT, AxolotlVariant::Lucy);
        // ByIdMap OutOfBoundsStrategy.ZERO -> Lucy for unknown ids.
        assert_eq!(AxolotlVariant::by_id(7), AxolotlVariant::Lucy);
        assert_eq!(AxolotlVariant::by_id(-1), AxolotlVariant::Lucy);
    }

    #[test]
    fn axolotl_common_and_rare_spawn_variants() {
        // Common pool is lucy/wild/gold/cyan in declaration order.
        let mut rng = ScriptedRng::new(vec![0, 1, 2, 3], vec![]);
        assert_eq!(AxolotlVariant::get_common_spawn_variant(&mut rng), AxolotlVariant::Lucy);
        assert_eq!(AxolotlVariant::get_common_spawn_variant(&mut rng), AxolotlVariant::Wild);
        assert_eq!(AxolotlVariant::get_common_spawn_variant(&mut rng), AxolotlVariant::Gold);
        assert_eq!(AxolotlVariant::get_common_spawn_variant(&mut rng), AxolotlVariant::Cyan);
        // Rare pool contains only blue.
        let mut rng = ScriptedRng::new(vec![0], vec![]);
        assert_eq!(AxolotlVariant::get_rare_spawn_variant(&mut rng), AxolotlVariant::Blue);
    }

    #[test]
    fn axolotl_breed_rare_chance_is_one_in_1200() {
        let mut rng = ScriptedRng::new(vec![1199], vec![]);
        assert!(!axolotl_use_rare_variant(&mut rng));
        let mut rng = ScriptedRng::new(vec![0], vec![]);
        assert!(axolotl_use_rare_variant(&mut rng));

        // Rare path -> blue; otherwise a random parent.
        let mut rng = ScriptedRng::new(vec![0, 0], vec![]);
        assert_eq!(
            axolotl_offspring_variant(&mut rng, AxolotlVariant::Gold, AxolotlVariant::Cyan),
            AxolotlVariant::Blue
        );
        let mut rng = ScriptedRng::new(vec![500, 1], vec![]);
        assert_eq!(
            axolotl_offspring_variant(&mut rng, AxolotlVariant::Gold, AxolotlVariant::Cyan),
            AxolotlVariant::Cyan
        );
    }

    #[test]
    fn axolotl_finalize_spawn_group_logic() {
        // No group data: two common variants rolled, one picked.
        let mut rng = ScriptedRng::new(vec![1, 2, 0], vec![]);
        let (variant, group, is_baby) = axolotl_finalize_spawn_variant(&mut rng, None);
        assert_eq!(group.types, vec![AxolotlVariant::Wild, AxolotlVariant::Gold]);
        assert_eq!(variant, AxolotlVariant::Wild);
        assert!(!is_baby);

        // Existing group at size 2 -> baby member (setAge(-24000)).
        let mut rng = ScriptedRng::new(vec![1], vec![]);
        let existing = AxolotlGroupData {
            types: vec![AxolotlVariant::Lucy, AxolotlVariant::Blue],
            group_size: 2,
        };
        let (variant, group, is_baby) = axolotl_finalize_spawn_variant(&mut rng, Some(existing));
        assert_eq!(variant, AxolotlVariant::Blue);
        assert!(is_baby);
        assert_eq!(group.group_size, 2);

        // Group size counter mirrors increaseGroupSizeByOne.
        let mut group = AxolotlGroupData::new(vec![AxolotlVariant::Lucy]);
        group.increase_group_size_by_one();
        assert_eq!(group.group_size, 1);
    }

    // ── Rabbit ─────────────────────────────────────────────────────────────

    #[test]
    fn rabbit_variant_table_and_by_id() {
        let expected = [(0, "brown"), (1, "white"), (2, "black"), (3, "white_splotched"), (4, "gold"), (5, "salt"), (99, "evil")];
        for (i, (id, name)) in expected.iter().enumerate() {
            assert_eq!(RabbitVariant::VALUES[i].id(), *id);
            assert_eq!(RabbitVariant::VALUES[i].name(), *name);
            assert_eq!(RabbitVariant::by_id(*id), RabbitVariant::VALUES[i]);
        }
        assert_eq!(RabbitVariant::DEFAULT, RabbitVariant::Brown);
        // ByIdMap.sparse falls back to DEFAULT for unknown ids.
        assert_eq!(RabbitVariant::by_id(6), RabbitVariant::Brown);
        assert_eq!(RabbitVariant::by_id(98), RabbitVariant::Brown);
        assert_eq!(RabbitVariant::by_id(99), RabbitVariant::Evil);
    }

    #[test]
    fn rabbit_biome_weighted_spawn_logic() {
        // White biomes: 80% white, 20% white_splotched.
        let mut rng = ScriptedRng::new(vec![79], vec![]);
        assert_eq!(get_random_rabbit_variant("snowy_plains", &mut rng), RabbitVariant::White);
        let mut rng = ScriptedRng::new(vec![80], vec![]);
        assert_eq!(get_random_rabbit_variant("grove", &mut rng), RabbitVariant::WhiteSplotched);

        // Desert: always gold (the roll is still consumed first).
        let mut rng = ScriptedRng::new(vec![42], vec![]);
        assert_eq!(get_random_rabbit_variant("desert", &mut rng), RabbitVariant::Gold);
        assert_eq!(rng.int_calls, 1);

        // Default biomes: <50 brown, <90 salt, else black.
        let mut rng = ScriptedRng::new(vec![49], vec![]);
        assert_eq!(get_random_rabbit_variant("plains", &mut rng), RabbitVariant::Brown);
        let mut rng = ScriptedRng::new(vec![50], vec![]);
        assert_eq!(get_random_rabbit_variant("plains", &mut rng), RabbitVariant::Salt);
        let mut rng = ScriptedRng::new(vec![89], vec![]);
        assert_eq!(get_random_rabbit_variant("plains", &mut rng), RabbitVariant::Salt);
        let mut rng = ScriptedRng::new(vec![90], vec![]);
        assert_eq!(get_random_rabbit_variant("plains", &mut rng), RabbitVariant::Black);
    }

    // ── Parrot / MushroomCow / Fox ────────────────────────────────────────

    #[test]
    fn parrot_variants_and_clamp_by_id() {
        let expected = [(0, "red_blue"), (1, "blue"), (2, "green"), (3, "yellow_blue"), (4, "gray")];
        for (i, (id, name)) in expected.iter().enumerate() {
            assert_eq!(ParrotVariant::VALUES[i].id(), *id);
            assert_eq!(ParrotVariant::VALUES[i].name(), *name);
        }
        assert_eq!(ParrotVariant::DEFAULT, ParrotVariant::RedBlue);
        // ByIdMap OutOfBoundsStrategy.CLAMP.
        assert_eq!(ParrotVariant::by_id(9), ParrotVariant::Gray);
        assert_eq!(ParrotVariant::by_id(-3), ParrotVariant::RedBlue);
        // finalizeSpawn picks uniformly over values().
        let mut rng = ScriptedRng::new(vec![4, 0], vec![]);
        assert_eq!(ParrotVariant::random_spawn_variant(&mut rng), ParrotVariant::Gray);
        assert_eq!(ParrotVariant::random_spawn_variant(&mut rng), ParrotVariant::RedBlue);
    }

    #[test]
    fn mushroom_cow_variants_and_offspring() {
        assert_eq!(MushroomCowVariant::Red.id(), 0);
        assert_eq!(MushroomCowVariant::Brown.id(), 1);
        assert_eq!(MushroomCowVariant::Red.name(), "red");
        assert_eq!(MushroomCowVariant::DEFAULT, MushroomCowVariant::Red);
        assert_eq!(MushroomCowVariant::by_id(5), MushroomCowVariant::Brown); // CLAMP

        // Different parents: no mutation roll (1/1024); only the boolean parent
        // pick consumes one int call.
        let mut rng = ScriptedRng::new(vec![1], vec![]);
        assert_eq!(
            mushroom_cow_offspring_variant(&mut rng, MushroomCowVariant::Red, MushroomCowVariant::Brown),
            MushroomCowVariant::Brown
        );
        assert_eq!(rng.int_calls, 1);

        // Same parents: 1/1024 mutation flips the colour.
        let mut rng = ScriptedRng::new(vec![0, 0], vec![]);
        assert_eq!(
            mushroom_cow_offspring_variant(&mut rng, MushroomCowVariant::Brown, MushroomCowVariant::Brown),
            MushroomCowVariant::Red
        );
        // Non-mutation: boolean parent pick.
        let mut rng = ScriptedRng::new(vec![1023, 0], vec![]);
        assert_eq!(
            mushroom_cow_offspring_variant(&mut rng, MushroomCowVariant::Red, MushroomCowVariant::Red),
            MushroomCowVariant::Red
        );
    }

    #[test]
    fn fox_variants_by_biome() {
        assert_eq!(FoxVariant::Red.id(), 0);
        assert_eq!(FoxVariant::Snow.id(), 1);
        assert_eq!(FoxVariant::DEFAULT, FoxVariant::Red);
        // ByIdMap OutOfBoundsStrategy.ZERO.
        assert_eq!(FoxVariant::by_id(9), FoxVariant::Red);

        assert_eq!(FoxVariant::by_biome("snowy_taiga"), FoxVariant::Snow);
        assert_eq!(FoxVariant::by_biome("grove"), FoxVariant::Snow);
        assert_eq!(FoxVariant::by_biome("taiga"), FoxVariant::Red);
        assert_eq!(FoxVariant::by_biome("plains"), FoxVariant::Red);
    }

    // ── Tropical fish ──────────────────────────────────────────────────────

    #[test]
    fn tropical_fish_pattern_packed_ids_match_mc() {
        // packedId = base.id | index << 8 (small base 0, large base 1).
        let expected = [
            (TropicalFishPattern::Kob, 0),
            (TropicalFishPattern::Sunstreak, 256),
            (TropicalFishPattern::Snooper, 512),
            (TropicalFishPattern::Dasher, 768),
            (TropicalFishPattern::Brinely, 1024),
            (TropicalFishPattern::Spotty, 1280),
            (TropicalFishPattern::Flopper, 1),
            (TropicalFishPattern::Stripey, 257),
            (TropicalFishPattern::Glitter, 513),
            (TropicalFishPattern::Blockfish, 769),
            (TropicalFishPattern::Betty, 1025),
            (TropicalFishPattern::Clayfish, 1281),
        ];
        for (pattern, packed) in expected {
            assert_eq!(pattern.packed_id(), packed, "{}", pattern.name());
            assert_eq!(TropicalFishPattern::by_id(packed), pattern);
        }
        // ByIdMap.sparse fallback -> KOB.
        assert_eq!(TropicalFishPattern::by_id(4242), TropicalFishPattern::Kob);
    }

    #[test]
    fn tropical_fish_packing_round_trip() {
        // packVariant: packedId & 0xFFFF | base<<16 | patternColor<<24.
        let variant = TropicalFishVariant {
            pattern: TropicalFishPattern::Stripey,
            base_color: DyeColor::Orange,
            pattern_color: DyeColor::Gray,
        };
        let packed = variant.packed_id();
        assert_eq!(packed, 257 | (1 << 16) | (7 << 24));
        assert_eq!(TropicalFishVariant::from_packed_id(packed), variant);

        // Default variant KOB/WHITE/WHITE packs to 0.
        assert_eq!(TROPICAL_FISH_DEFAULT_VARIANT.packed_id(), 0);

        // Common variant list matches MC (spot-check first/last + length).
        assert_eq!(TROPICAL_FISH_COMMON_VARIANTS.len(), 22);
        assert_eq!(TROPICAL_FISH_COMMON_VARIANTS[0], variant);
        assert_eq!(
            TROPICAL_FISH_COMMON_VARIANTS[21],
            TropicalFishVariant {
                pattern: TropicalFishPattern::Flopper,
                base_color: DyeColor::Yellow,
                pattern_color: DyeColor::Yellow,
            }
        );
    }

    #[test]
    fn tropical_fish_spawn_generation_paths() {
        // Group data present -> reuse, still schooling.
        let (variant, school) = tropical_fish_spawn_variant(
            &mut ScriptedRng::new(vec![], vec![]),
            Some(TROPICAL_FISH_DEFAULT_VARIANT),
        );
        assert_eq!(variant, TROPICAL_FISH_DEFAULT_VARIANT);
        assert!(school);

        // nextFloat < 0.9 -> common variant (index from nextInt(22)).
        let mut rng = ScriptedRng::new(vec![21], vec![0.89]);
        let (variant, school) = tropical_fish_spawn_variant(&mut rng, None);
        assert_eq!(variant, TROPICAL_FISH_COMMON_VARIANTS[21]);
        assert!(school);

        // nextFloat >= 0.9 (as a double) -> random pattern + colours, not
        // schooling. NOTE: 0.9f itself casts to 0.89999997... < 0.9, so use
        // 0.95 to actually clear the gate.
        let mut rng = ScriptedRng::new(vec![11, 15, 0], vec![0.95]);
        let (variant, school) = tropical_fish_spawn_variant(&mut rng, None);
        assert_eq!(variant.pattern, TropicalFishPattern::Clayfish);
        assert_eq!(variant.base_color, DyeColor::Black);
        assert_eq!(variant.pattern_color, DyeColor::White);
        assert!(!school);
    }

    // ── Slime / creeper ────────────────────────────────────────────────────

    #[test]
    fn slime_spawn_size_roll() {
        // i = nextInt(3); i < 2 && nextFloat < 0.5*mult -> i+1; size = 1<<i.
        let mut rng = ScriptedRng::new(vec![0], vec![0.4]);
        assert_eq!(slime_spawn_size(&mut rng, 1.0), 2); // 0 -> bumped to 1
        let mut rng = ScriptedRng::new(vec![0], vec![0.6]);
        assert_eq!(slime_spawn_size(&mut rng, 1.0), 1); // float fails
        let mut rng = ScriptedRng::new(vec![2], vec![0.0]);
        assert_eq!(slime_spawn_size(&mut rng, 1.0), 4); // i=2 never bumped
        // Save/load offset: stored = size - 1, load = stored + 1.
        assert_eq!(slime_saved_size(4), 3);
        assert_eq!(slime_size_from_saved(0), 1);
        assert_eq!(slime_size_from_saved(slime_saved_size(8)), 8);
    }

    #[test]
    fn creeper_charged_tag_name() {
        assert_eq!(CREEPER_TAG_POWERED, "powered");
    }

    // ── Villager / painting ────────────────────────────────────────────────

    #[test]
    fn villager_type_by_biome_matches_mc_map() {
        // Every BY_BIOME entry resolves to its mapped type.
        for (biome, expected) in VILLAGER_TYPE_BY_BIOME {
            assert_eq!(villager_type_by_biome(biome), *expected, "{biome}");
        }
        // Unknown biome -> PLAINS (MC byBiome default).
        assert_eq!(villager_type_by_biome("plains"), VillagerType::Plains);
        assert_eq!(villager_type_by_biome("the_void"), VillagerType::Plains);
        assert_eq!(VILLAGER_TYPE_BY_BIOME.len(), 29);
    }

    #[test]
    fn villager_profession_registry_names() {
        assert_eq!(VillagerProfession::VALUES.len(), 15);
        assert_eq!(VillagerProfession::None.name(), "none");
        assert_eq!(VillagerProfession::Weaponsmith.name(), "weaponsmith");
        assert_eq!(VillagerProfession::by_name("mason"), Some(VillagerProfession::Mason));
        assert_eq!(VillagerProfession::by_name("nope"), None);
    }

    #[test]
    fn painting_variants_match_bootstrap() {
        assert_eq!(PAINTING_VARIANTS.len(), 51);
        // Registration order spot checks (ids = insertion order).
        assert_eq!(PAINTING_VARIANTS[0].name, "kebab");
        assert_eq!(PAINTING_VARIANTS[50].name, "dennis");
        assert_eq!(painting_variant_by_name("pointer").unwrap().area(), 16);
        assert_eq!(painting_variant_by_name("skeleton").unwrap().area(), 12);
        assert_eq!(painting_variant_by_name("bouquet").unwrap().area(), 9);
        // The five `register(..., false)` entries hide the author text.
        let no_author: Vec<&str> = PAINTING_VARIANTS
            .iter()
            .filter(|p| !p.show_author)
            .map(|p| p.name)
            .collect();
        assert_eq!(no_author, vec!["wither", "earth", "wind", "water", "fire"]);
        // asset id = the registry identifier.
        assert_eq!(
            painting_variant_by_name("kebab").unwrap().registry_name(),
            "minecraft:kebab"
        );
    }

    // ── RNG parity for the JavaRandomLcg bridge ────────────────────────────

    #[test]
    fn lcg_bridge_matches_java_next_float_and_int() {
        // Reference: java.util.Random(42): nextFloat()=0.7275636..., nextInt(22)=18.
        let mut rng = JavaRandomLcg::new(42);
        let f = VariantRandom::next_float(&mut rng);
        assert!((f - 0.727_563_7).abs() < 1e-6);
        let mut rng = JavaRandomLcg::new(42);
        assert_eq!(VariantRandom::next_int(&mut rng, 22), 18);
    }
}
