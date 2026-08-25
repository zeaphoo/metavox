//! Default mob drops — MC 1.21.11 entity loot tables, transcribed from the
//! datapack JSON.
//!
//! ## Sources
//!
//! - `data/minecraft/loot_table/entities/*.json` (92 files) — each mob's
//!   `getDefaultLootTable()` content (MC `Mob.getDefaultLootTable` returns
//!   `EntityType.getDefaultLootTable` = `minecraft:entities/<id>`).
//! - `data/minecraft/loot_table/entities/sheep/*.json` (16 color files) —
//!   the per-color wool tables selected by `sheep.json`'s alternatives pool.
//! - `data/minecraft/loot_table/charged_creeper/*.json` — the mob heads a
//!   charged creeper explosion drops (creeper / skeleton / wither skeleton /
//!   zombie / piglin).
//! - `data/minecraft/tags/item/creeper_drop_music_discs.json` — the 12 music
//!   discs a skeleton kill can drop from a creeper.
//! - The looting function is `minecraft:enchanted_count_increase` in 1.21.11
//!   JSON (the modern id of the historical `minecraft:looting_enchantment`).
//!
//! XP is NOT part of loot tables — it lives in [`crate::XpReward`]
//! (`mob_defs`); nothing here duplicates it.
//!
//! ## Approximations (documented, intentional)
//!
//! The compiled table flattens MC's loot machinery into
//! [`DropEntry`] rows. Where MC is richer than the flat model, the entry
//! records a [`DropConditions`] flag instead and the divergence is listed
//! here:
//!
//! 1. **Pool rolls** — every pool is `rolls: 1` except the witch's first
//!    pool (`uniform(1..3)` rolls of a weighted 6-item selection). All pools
//!    are flattened to one entry per item; the witch pool therefore appears
//!    as its six candidate items (stick at weight 2), not as "1-3 weighted
//!    draws".
//! 2. **Looting** — MC rolls `uniform(min..max)` per looting level
//!    (`enchanted_count_increase`). The flat table stores the *expected*
//!    extra per level in [`DropEntry::looting_scale`] = `(min + max) / 2`
//!    (0.5 for the ubiquitous 0..1 range, 1.5 for the breeze rod's 1..2).
//!    The function's `limit` field (tipped arrows only) becomes
//!    [`DropEntry::looting_cap`].
//! 3. **Weighted-choice pools** (`minecraft:empty` siblings included) are
//!    approximated as independent chances `weight / total_weight`:
//!    polar bear cod 0.75 / salmon 0.25, guardian cod 0.4 / crystals 0.4 /
//!    nothing 0.2, elder guardian cod 0.6 / crystals 0.4, elder guardian
//!    tide trim 0.2 (empty weight 4 vs template weight 1).
//! 4. **`minecraft:loot_table` references** — guardian / elder guardian
//!    reference `minecraft:gameplay/fishing/fish` (rare, player-kill only);
//!    that table is cod 60% / salmon 25% / tropical 2% / pufferfish 13%, so
//!    the reference is approximated as `minecraft:cod`. The sheep
//!    alternatives pool (16 color subtables, each "1 wool of that color when
//!    not sheared") is approximated as a single `minecraft:white_wool` entry
//!    gated by [`DropConditions::not_sheared`].
//! 5. **`minecraft:tag` entries** — the creeper's
//!    `#creeper_drop_music_discs` entry is a tag with `expand: true`: the
//!    pool rolls exactly one uniform child (`LootPool.addRandomItem`), so it
//!    is modeled as a single entry with [`DropEntry::one_of`] resolving to
//!    one of the 12 discs, gated by [`DropConditions::attacker_is_skeleton`].
//! 6. **Charged creeper heads** — `charged_creeper/*.json` are folded into
//!    the five victim mobs as extra entries gated by
//!    [`DropConditions::only_charged_creeper`] (this is the piglin's only
//!    drop — its own table has no pools).
//! 7. **`furnace_smelt`** — MC smelts the drop when the mob is on fire OR
//!    the direct attacker's mainhand has `#smelts_loot`; the flat table
//!    records [`DropEntry::smelt_when_on_fire`] and leaves the smelting
//!    enchantment check to the caller. [`roll_drops`] applies the fire half
//!    (raw item -> cooked item).
//! 8. **`set_potion`** — the bogged / parched / stray tipped arrows record
//!    their potion id in [`DropEntry::potion`].
//! 9. **`set_ominous_bottle_amplifier`** — the pillager captain's bottle
//!    amplifier roll (0..4) is a data component, not an item/count; it is
//!    not modeled (the bottle itself is).
//! 10. **Empty tables** — 29 mobs have a table file with no pools (bat,
//!     fox, wolf, wither, ender dragon, ...); [`default_drops`] returns an
//!     empty slice for them and for types with no table at all. Code-driven
//!     drops outside loot tables (fox held items, goat horns, equipment)
//!     are out of scope here.
//!
//! ## RNG parity
//!
//! [`roll_drops`] goes through the crate's [`JavaRandom`] trait
//! (`java.util.Random` semantics), matching MC's `LootTable` rolls
//! (`RandomSupport.nextInt` inclusive bounds).

use crate::{EntityType, JavaRandom};

// ---------------------------------------------------------------------------
// Conditions
// ---------------------------------------------------------------------------

/// MC `random_chance_with_enchanted_bonus` condition:
///
/// ```json
/// { "condition": "minecraft:random_chance_with_enchanted_bonus",
///   "enchantment": "minecraft:looting",
///   "unenchanted_chance": U,
///   "enchanted_chance": { "type": "minecraft:linear",
///                         "base": B, "per_level_above_first": P } }
/// ```
///
/// Chance is `U` without looting, else `B + P * (level - 1)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LootingBonusChance {
    /// `unenchanted_chance` (looting level 0).
    pub unenchanted: f32,
    /// `enchanted_chance.base` (looting level 1).
    pub base: f32,
    /// `enchanted_chance.per_level_above_first`.
    pub per_level_above_first: f32,
}

impl LootingBonusChance {
    /// MC's chance at the given looting level.
    pub const fn chance_at(self, looting: i32) -> f32 {
        if looting <= 0 {
            self.unenchanted
        } else {
            self.base + self.per_level_above_first * (looting - 1) as f32
        }
    }
}

/// Zombie family rare drop (iron / carrot / potato), wither skeleton skull,
/// guardian fish: `unenchanted_chance 0.025`, linear `0.035 + 0.01/level`.
const RARE_025: LootingBonusChance = LootingBonusChance {
    unenchanted: 0.025,
    base: 0.035,
    per_level_above_first: 0.01,
};

/// `killed_by_player` gate — MC `minecraft:killed_by_player` pool condition.
const KILLED_BY_PLAYER: DropConditions = DropConditions {
    killed_by_player: true,
    ..DropConditions::NONE
};

/// Skeleton-family tipped arrow pool: `killed_by_player` only.
const KILLED_BY_PLAYER_SKELETON_RARE: DropConditions = KILLED_BY_PLAYER;

/// Zombie / husk / zombie villager rare pool:
/// `killed_by_player` + `random_chance_with_enchanted_bonus` 0.025/0.035/0.01.
const ZOMBIE_RARE: DropConditions = DropConditions {
    killed_by_player: true,
    looting_chance: Some(RARE_025),
    ..DropConditions::NONE
};

/// Cod / salmon / tropical fish / pufferfish bone meal pool:
/// `random_chance` 0.05.
const CHANCE_005: DropConditions = DropConditions {
    chance: 0.05,
    ..DropConditions::NONE
};

/// Creeper music disc pool: attacker `type: #minecraft:skeletons`.
const SKELETON_KILLER: DropConditions = DropConditions {
    attacker_is_skeleton: true,
    ..DropConditions::NONE
};

/// Charged creeper head entries (`charged_creeper/*.json`).
const CHARGED_CREEPER: DropConditions = DropConditions {
    only_charged_creeper: true,
    ..DropConditions::NONE
};

/// All the gates an entry can carry — a flat approximation of MC's loot
/// condition JSON (pool-level and entry-level conditions are merged).
///
/// `chance` and `looting_chance` are probability gates; the rest are
/// entity/kill-state flags. [`DropConditions::NONE`] passes unconditionally.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropConditions {
    /// MC `minecraft:killed_by_player` — drops only on player kills.
    pub killed_by_player: bool,
    /// MC `minecraft:random_chance`; `1.0` = always.
    pub chance: f32,
    /// MC `minecraft:random_chance_with_enchanted_bonus` (rare drops that
    /// scale with the looting level).
    pub looting_chance: Option<LootingBonusChance>,
    /// MC `type_specific: { type: "minecraft:slime", size: 1 }` — small
    /// slimes only (the only slime size that drops slimeballs).
    pub only_small_size: bool,
    /// MC `type_specific: { type: "minecraft:slime", size: { min: 2 } }` —
    /// medium/large magma cubes only (magma cream).
    pub at_least_medium_size: bool,
    /// MC `inverted(damage_source_properties { source_entity: frog })` —
    /// drops only when NOT eaten by a frog (slime ball / magma cream).
    pub not_killed_by_frog: bool,
    /// MC `damage_source_properties { source_entity: { type: frog, ... } }`
    /// — drops only when eaten by a frog. `Some("any")` for any variant
    /// (small slime ball); `Some("warm"|"cold"|"temperate")` selects the
    /// frog variant (magma cube froglights).
    pub killer_frog_variant: Option<&'static str>,
    /// MC `entity_properties(attacker, type: #minecraft:skeletons)` —
    /// creeper music discs.
    pub attacker_is_skeleton: bool,
    /// MC `type_specific: { type: "minecraft:raider", is_captain: true }` —
    /// pillager ominous bottle.
    pub is_captain: bool,
    /// MC `flags.is_baby && vehicle: chicken` — baby zombie chicken-jockey
    /// music disc.
    pub is_baby_riding_chicken: bool,
    /// MC `vehicle: { type: "minecraft:camel_husk" }` — husk rabbit's foot.
    pub riding_camel_husk: bool,
    /// MC `vehicle: { type: "minecraft:zombie_horse" }` — zombie red
    /// mushroom.
    pub riding_zombie_horse: bool,
    /// MC `damage_source_properties { direct_entity: fireball,
    /// is_projectile }` — ghast music disc (deflected fireball kill).
    pub killed_by_fireball: bool,
    /// MC `damage_source_properties { tags: [is_lightning] }` — turtle bowl.
    pub killed_by_lightning: bool,
    /// MC `type_specific: { type: "minecraft:sheep", sheared: false }` —
    /// wool drops only while the sheep still has it.
    pub not_sheared: bool,
    /// Head drops from `charged_creeper/*.json` — only when the mob dies to
    /// a charged creeper explosion.
    pub only_charged_creeper: bool,
}

impl DropConditions {
    /// No gates at all — always passes.
    pub const NONE: DropConditions = DropConditions {
        killed_by_player: false,
        chance: 1.0,
        looting_chance: None,
        only_small_size: false,
        at_least_medium_size: false,
        not_killed_by_frog: false,
        killer_frog_variant: None,
        attacker_is_skeleton: false,
        is_captain: false,
        is_baby_riding_chicken: false,
        riding_camel_husk: false,
        riding_zombie_horse: false,
        killed_by_fireball: false,
        killed_by_lightning: false,
        not_sheared: false,
        only_charged_creeper: false,
    };

    /// Combined probability at a looting level (`chance` times the looting
    /// bonus chance when present).
    pub const fn chance_at(&self, looting: i32) -> f32 {
        match self.looting_chance {
            None => self.chance,
            Some(bonus) => self.chance * bonus.chance_at(looting),
        }
    }
}

/// The kill context a loot roll runs under — mirrors the loot-context
/// parameters MC threads through `dropFromLootTable` (`ATTACKING_ENTITY`,
/// `DIRECT_ATTACKING_ENTITY`, `DAMAGE_SOURCE`). Defaults match the old
/// behavior where no kill attribution was tracked.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KillState {
    /// Attacker is in `#minecraft:skeletons` (creeper music discs).
    pub attacker_is_skeleton: bool,
    /// Attacker is a powered creeper (`charged_creeper/*.json` heads).
    pub only_charged_creeper: bool,
    /// Damage source is lightning (turtle bowl).
    pub killed_by_lightning: bool,
    /// Damage source is a fireball (ghast music disc).
    pub killed_by_fireball: bool,
}

// ---------------------------------------------------------------------------
// Entries
// ---------------------------------------------------------------------------

/// One flattened drop row — an item entry of an entity loot table pool.
///
/// `min..=max` is the pool's `minecraft:set_count` uniform range (1..=1 when
/// the JSON has no count function). Counts can legitimately be negative in
/// MC data (wither skeleton coal `-1..1`, spider eye `-1..1`, magma cream
/// `-2..1`); MC discards non-positive stacks and so does [`roll_entry`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropEntry {
    /// Namespaced item id (`minecraft:leather`, ...).
    pub item: &'static str,
    /// `set_count` uniform minimum (inclusive).
    pub min: i32,
    /// `set_count` uniform maximum (inclusive).
    pub max: i32,
    /// Expected extra items per looting level — the mean of the JSON
    /// `enchanted_count_increase` uniform range (`(min + max) / 2`). `0.0`
    /// when the entry has no looting function.
    pub looting_scale: f32,
    /// MC `enchanted_count_increase.limit` — caps the total count after
    /// looting is applied. `0` = no limit (only the three tipped-arrow
    /// entries set it, to 1).
    pub looting_cap: i32,
    /// Entry carries a `minecraft:furnace_smelt` function: the drop becomes
    /// its cooked variant when the mob is on fire (or the killer's weapon
    /// has `#smelts_loot` — caller's responsibility).
    pub smelt_when_on_fire: bool,
    /// `minecraft:set_potion` payload (bogged / parched / stray tipped
    /// arrows), e.g. `Some("minecraft:poison")`.
    pub potion: Option<&'static str>,
    /// MC tag entry with `expand: true` — the pool rolls exactly one child
    /// uniform from this list (`LootPool.addRandomItem` weighted pick). The
    /// resolved item replaces [`DropEntry::item`] (which is then just a
    /// placeholder). Only the creeper music-disc tag uses it.
    pub one_of: Option<&'static [&'static str]>,
    /// The entry's (merged pool + entry) condition gates.
    pub conditions: DropConditions,
}

impl DropEntry {
    /// Plain entry: `set_count` range + looting scale, no extras.
    const fn new(item: &'static str, min: i32, max: i32, looting_scale: f32) -> Self {
        DropEntry {
            item,
            min,
            max,
            looting_scale,
            looting_cap: 0,
            smelt_when_on_fire: false,
            potion: None,
            one_of: None,
            conditions: DropConditions::NONE,
        }
    }

    /// Attach condition gates.
    const fn cond(mut self, conditions: DropConditions) -> Self {
        self.conditions = conditions;
        self
    }

    /// Add the `minecraft:furnace_smelt` function flag.
    const fn smelt(mut self) -> Self {
        self.smelt_when_on_fire = true;
        self
    }

    /// Add a `minecraft:set_potion` payload.
    const fn potion(mut self, potion: &'static str) -> Self {
        self.potion = Some(potion);
        self
    }

    /// Add the `enchanted_count_increase` `limit` cap.
    const fn cap(mut self, looting_cap: i32) -> Self {
        self.looting_cap = looting_cap;
        self
    }

    /// MC tag `expand: true` pool: one uniform child from `pool`.
    const fn one_of(mut self, pool: &'static [&'static str]) -> Self {
        self.one_of = Some(pool);
        self
    }
}

// ---------------------------------------------------------------------------
// Per-mob tables — `loot_table/entities/<name>.json` transcription order
// follows the pools/entries of each JSON file.
// ---------------------------------------------------------------------------

/// `blaze.json` — blaze rod, player kills only.
const BLAZE_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:blaze_rod", 0, 1, 0.5).cond(KILLED_BY_PLAYER)];

/// `bogged.json` — arrow + bone pools, plus a player-kill poison tipped
/// arrow (`set_potion minecraft:poison`, looting limit 1).
const BOGGED_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:arrow", 0, 2, 0.5),
    DropEntry::new("minecraft:bone", 0, 2, 0.5),
    DropEntry::new("minecraft:tipped_arrow", 0, 1, 0.5)
        .cap(1)
        .potion("minecraft:poison")
        .cond(KILLED_BY_PLAYER_SKELETON_RARE),
];

/// `breeze.json` — breeze rod 1-2, +1-2 per looting level (scale 1.5),
/// player kills only.
const BREEZE_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:breeze_rod", 1, 2, 1.5).cond(KILLED_BY_PLAYER)];

/// `camel_husk.json` — rotten flesh 2-3.
const CAMEL_HUSK_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:rotten_flesh", 2, 3, 0.5)];

/// `cat.json` — string 0-2 (no looting function).
const CAT_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:string", 0, 2, 0.0)];

/// `cave_spider.json` — string pool + player-kill spider eye pool.
const CAVE_SPIDER_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:string", 0, 2, 0.5),
    DropEntry::new("minecraft:spider_eye", -1, 1, 0.5).cond(KILLED_BY_PLAYER),
];

/// `chicken.json` — feathers + raw chicken (smelts when burning).
const CHICKEN_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:feather", 0, 2, 0.5),
    DropEntry::new("minecraft:chicken", 1, 1, 0.5).smelt(),
];

/// `cod.json` — always 1 cod (smelts), 5% bone meal.
const COD_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:cod", 1, 1, 0.0).smelt(),
    DropEntry::new("minecraft:bone_meal", 1, 1, 0.0).cond(CHANCE_005),
];

/// `copper_golem.json` — copper ingots 1-3.
const COPPER_GOLEM_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:copper_ingot", 1, 3, 0.5)];

/// `cow.json` — leather 0-2 + beef 1-3 (smelts).
const COW_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:leather", 0, 2, 0.5),
    DropEntry::new("minecraft:beef", 1, 3, 0.5).smelt(),
];

/// The 12 discs of `tags/item/creeper_drop_music_discs.json`
/// (`#creeper_drop_music_discs`, `expand: true`).
const CREEPER_DISCS: [&str; 12] = [
    "minecraft:music_disc_13",
    "minecraft:music_disc_cat",
    "minecraft:music_disc_blocks",
    "minecraft:music_disc_chirp",
    "minecraft:music_disc_far",
    "minecraft:music_disc_mall",
    "minecraft:music_disc_mellohi",
    "minecraft:music_disc_stal",
    "minecraft:music_disc_strad",
    "minecraft:music_disc_ward",
    "minecraft:music_disc_11",
    "minecraft:music_disc_wait",
];

/// `creeper.json` — gunpowder pool + skeleton-killer music disc tag pool;
/// plus the `charged_creeper/creeper.json` head.
const CREEPER_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:gunpowder", 0, 2, 0.5),
    // The `#creeper_drop_music_discs` tag entry (`rolls: 1`, `expand: true`)
    // picks exactly one uniform disc — see `DropEntry::one_of`.
    DropEntry::new(CREEPER_DISCS[0], 1, 1, 0.0)
        .cond(SKELETON_KILLER)
        .one_of(&CREEPER_DISCS),
    DropEntry::new("minecraft:creeper_head", 1, 1, 0.0).cond(CHARGED_CREEPER),
];

/// `dolphin.json` — raw cod 0-1 (smelts).
const DOLPHIN_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:cod", 0, 1, 0.5).smelt()];

/// `donkey.json` — leather 0-2.
const DONKEY_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:leather", 0, 2, 0.5)];

/// `drowned.json` — rotten flesh pool + rare copper ingot
/// (`killed_by_player` + 0.11 / 0.13+0.02 chance).
const DROWNED_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:rotten_flesh", 0, 2, 0.5),
    DropEntry::new("minecraft:copper_ingot", 1, 1, 0.0).cond(DropConditions {
        killed_by_player: true,
        looting_chance: Some(LootingBonusChance {
            unenchanted: 0.11,
            base: 0.13,
            per_level_above_first: 0.02,
        }),
        ..DropConditions::NONE
    }),
];

/// `elder_guardian.json` — prismarine shard pool; weighted fish pool
/// (cod 0.6 / crystals 0.4); guaranteed wet sponge on player kills; rare
/// `gameplay/fishing/fish` reference approximated as cod; tide armor trim
/// 1-in-5 (empty weight 4).
const ELDER_GUARDIAN_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:prismarine_shard", 0, 2, 0.5),
    DropEntry::new("minecraft:cod", 1, 1, 0.5).smelt().cond(DropConditions {
        chance: 0.6,
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:prismarine_crystals", 1, 1, 0.5).cond(DropConditions {
        chance: 0.4,
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:wet_sponge", 1, 1, 0.0).cond(KILLED_BY_PLAYER),
    DropEntry::new("minecraft:cod", 1, 1, 0.0).smelt().cond(DropConditions {
        killed_by_player: true,
        looting_chance: Some(RARE_025),
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:tide_armor_trim_smithing_template", 1, 1, 0.0).cond(DropConditions {
        chance: 0.2,
        ..DropConditions::NONE
    }),
];

/// `enderman.json` — ender pearl 0-1.
const ENDERMAN_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:ender_pearl", 0, 1, 0.5)];

/// `evoker.json` — guaranteed totem + player-kill emerald pool.
const EVOKER_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:totem_of_undying", 1, 1, 0.0),
    DropEntry::new("minecraft:emerald", 0, 1, 0.5).cond(KILLED_BY_PLAYER),
];

/// `ghast.json` — ghast tear + gunpowder pools, plus the music disc dropped
/// only when a (player-attributed) fireball kills the ghast.
const GHAST_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:ghast_tear", 0, 1, 0.5),
    DropEntry::new("minecraft:gunpowder", 0, 2, 0.5),
    DropEntry::new("minecraft:music_disc_tears", 1, 1, 0.0).cond(DropConditions {
        killed_by_player: true,
        killed_by_fireball: true,
        ..DropConditions::NONE
    }),
];

/// `glow_squid.json` — glow ink sac 1-3.
const GLOW_SQUID_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:glow_ink_sac", 1, 3, 0.5)];

/// `guardian.json` — prismarine shard pool; weighted fish pool
/// (cod 0.4 / crystals 0.4 / nothing 0.2); rare `gameplay/fishing/fish`
/// reference approximated as cod.
const GUARDIAN_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:prismarine_shard", 0, 2, 0.5),
    DropEntry::new("minecraft:cod", 1, 1, 0.5).smelt().cond(DropConditions {
        chance: 0.4,
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:prismarine_crystals", 1, 1, 0.5).cond(DropConditions {
        chance: 0.4,
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:cod", 1, 1, 0.0).smelt().cond(DropConditions {
        killed_by_player: true,
        looting_chance: Some(RARE_025),
        ..DropConditions::NONE
    }),
];

/// `hoglin.json` — porkchops 2-4 (smelt) + leather 0-1.
const HOGLIN_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:porkchop", 2, 4, 0.5).smelt(),
    DropEntry::new("minecraft:leather", 0, 1, 0.5),
];

/// `horse.json` — leather 0-2.
const HORSE_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:leather", 0, 2, 0.5)];

/// `husk.json` — rotten flesh pool; rabbit's foot only while riding a camel
/// husk; zombie-family rare pool (iron / carrot / potato).
const HUSK_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:rotten_flesh", 0, 2, 0.5),
    DropEntry::new("minecraft:rabbit_foot", 0, 1, 0.5).cond(DropConditions {
        riding_camel_husk: true,
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:iron_ingot", 1, 1, 0.0).cond(ZOMBIE_RARE),
    DropEntry::new("minecraft:carrot", 1, 1, 0.0).cond(ZOMBIE_RARE),
    DropEntry::new("minecraft:potato", 1, 1, 0.0).smelt().cond(ZOMBIE_RARE),
];

/// `iron_golem.json` — poppies 0-2 + iron ingots 3-5 (no looting on either).
const IRON_GOLEM_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:poppy", 0, 2, 0.0),
    DropEntry::new("minecraft:iron_ingot", 3, 5, 0.0),
];

/// `llama.json` — leather 0-2.
const LLAMA_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:leather", 0, 2, 0.5)];

/// `magma_cube.json` — magma cream (medium+ cubes not killed by a frog) or a
/// froglight matching the eating frog's variant.
const MAGMA_CUBE_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:magma_cream", -2, 1, 0.5).cond(DropConditions {
        at_least_medium_size: true,
        not_killed_by_frog: true,
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:pearlescent_froglight", 1, 1, 0.0).cond(DropConditions {
        killer_frog_variant: Some("warm"),
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:verdant_froglight", 1, 1, 0.0).cond(DropConditions {
        killer_frog_variant: Some("cold"),
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:ochre_froglight", 1, 1, 0.0).cond(DropConditions {
        killer_frog_variant: Some("temperate"),
        ..DropConditions::NONE
    }),
];

/// `mooshroom.json` — same shape as cow (leather + beef).
const MOOSHROOM_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:leather", 0, 2, 0.5),
    DropEntry::new("minecraft:beef", 1, 3, 0.5).smelt(),
];

/// `mule.json` — leather 0-2.
const MULE_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:leather", 0, 2, 0.5)];

/// `nautilus.json` — rare nautilus shell (player kills,
/// 0.05 / 0.06+0.01 chance).
const NAUTILUS_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:nautilus_shell", 1, 1, 0.0).cond(
    DropConditions {
        killed_by_player: true,
        looting_chance: Some(LootingBonusChance {
            unenchanted: 0.05,
            base: 0.06, // JSON `0.060000002` is f32 0.06
            per_level_above_first: 0.01,
        }),
        ..DropConditions::NONE
    },
)];

/// `panda.json` — exactly 1 bamboo.
const PANDA_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:bamboo", 1, 1, 0.0)];

/// `parched.json` — arrow + bone pools, plus a player-kill weakness tipped
/// arrow (`set_potion minecraft:weakness`, looting limit 1).
const PARCHED_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:arrow", 0, 2, 0.5),
    DropEntry::new("minecraft:bone", 0, 2, 0.5),
    DropEntry::new("minecraft:tipped_arrow", 0, 1, 0.5)
        .cap(1)
        .potion("minecraft:weakness")
        .cond(KILLED_BY_PLAYER_SKELETON_RARE),
];

/// `parrot.json` — feathers 1-2.
const PARROT_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:feather", 1, 2, 0.5)];

/// `phantom.json` — phantom membrane, player kills only.
const PHANTOM_DROPS: &[DropEntry] =
    &[DropEntry::new("minecraft:phantom_membrane", 0, 1, 0.5).cond(KILLED_BY_PLAYER)];

/// `pig.json` — porkchops 1-3 (smelt).
const PIG_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:porkchop", 1, 3, 0.5).smelt()];

/// `piglin.json` has no pools; the piglin's only loot is the
/// `charged_creeper/piglin.json` head.
const PIGLIN_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:piglin_head", 1, 1, 0.0).cond(CHARGED_CREEPER)];

/// `pillager.json` — ominous bottle, raid captains only (the
/// `set_ominous_bottle_amplifier` roll is a data component, not modeled).
const PILLAGER_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:ominous_bottle", 1, 1, 0.0).cond(DropConditions {
    is_captain: true,
    ..DropConditions::NONE
})];

/// `polar_bear.json` — weighted fish pool: cod 0.75 / salmon 0.25 (both
/// smelt, 0-2 + looting).
const POLAR_BEAR_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:cod", 0, 2, 0.5).smelt().cond(DropConditions {
        chance: 0.75,
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:salmon", 0, 2, 0.5).smelt().cond(DropConditions {
        chance: 0.25,
        ..DropConditions::NONE
    }),
];

/// `pufferfish.json` — always 1 pufferfish, 5% bone meal.
const PUFFERFISH_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:pufferfish", 1, 1, 0.0),
    DropEntry::new("minecraft:bone_meal", 1, 1, 0.0).cond(CHANCE_005),
];

/// `rabbit.json` — hide + raw rabbit (smelt) pools; rare rabbit's foot
/// (player kills, 0.1 / 0.13+0.03 chance).
const RABBIT_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:rabbit_hide", 0, 1, 0.5),
    DropEntry::new("minecraft:rabbit", 1, 1, 0.5).smelt(),
    DropEntry::new("minecraft:rabbit_foot", 1, 1, 0.0).cond(DropConditions {
        killed_by_player: true,
        looting_chance: Some(LootingBonusChance {
            unenchanted: 0.1,
            base: 0.13,
            per_level_above_first: 0.03,
        }),
        ..DropConditions::NONE
    }),
];

/// `ravager.json` — always 1 saddle.
const RAVAGER_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:saddle", 1, 1, 0.0)];

/// `salmon.json` — always 1 salmon (smelts), 5% bone meal.
const SALMON_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:salmon", 1, 1, 0.0).smelt(),
    DropEntry::new("minecraft:bone_meal", 1, 1, 0.0).cond(CHANCE_005),
];

/// `sheep.json` — mutton pool plus the per-color wool alternatives pool.
/// The 16 `sheep/<color>.json` tables are each "1 wool of that color"; the
/// flat table approximates them as one white wool entry gated on the sheep
/// not being sheared.
const SHEEP_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:mutton", 1, 2, 0.5).smelt(),
    DropEntry::new("minecraft:white_wool", 1, 1, 0.0).cond(DropConditions {
        not_sheared: true,
        ..DropConditions::NONE
    }),
];

/// `shulker.json` — shulker shell, 0.5 / 0.5625+0.0625 chance (no
/// `killed_by_player` gate in 1.21.11).
const SHULKER_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:shulker_shell", 1, 1, 0.0).cond(
    DropConditions {
        looting_chance: Some(LootingBonusChance {
            unenchanted: 0.5,
            base: 0.5625,
            per_level_above_first: 0.0625,
        }),
        ..DropConditions::NONE
    },
)];

/// `skeleton.json` — arrow + bone pools; plus the `charged_creeper` skull.
const SKELETON_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:arrow", 0, 2, 0.5),
    DropEntry::new("minecraft:bone", 0, 2, 0.5),
    DropEntry::new("minecraft:skeleton_skull", 1, 1, 0.0).cond(CHARGED_CREEPER),
];

/// `skeleton_horse.json` — bone 0-2.
const SKELETON_HORSE_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:bone", 0, 2, 0.5)];

/// `slime.json` — small slimes (size 1) only: 0-2 slimeballs when not eaten
/// by a frog, exactly 1 when eaten by one.
const SLIME_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:slime_ball", 0, 2, 0.5).cond(DropConditions {
        only_small_size: true,
        not_killed_by_frog: true,
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:slime_ball", 1, 1, 0.0).cond(DropConditions {
        only_small_size: true,
        killer_frog_variant: Some("any"),
        ..DropConditions::NONE
    }),
];

/// `snow_golem.json` — snowballs 0-15 (no looting).
const SNOW_GOLEM_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:snowball", 0, 15, 0.0)];

/// `spider.json` — string pool + player-kill spider eye pool.
const SPIDER_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:string", 0, 2, 0.5),
    DropEntry::new("minecraft:spider_eye", -1, 1, 0.5).cond(KILLED_BY_PLAYER),
];

/// `squid.json` — ink sacs 1-3.
const SQUID_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:ink_sac", 1, 3, 0.5)];

/// `stray.json` — arrow + bone pools, plus a player-kill slowness tipped
/// arrow (`set_potion minecraft:slowness`, looting limit 1).
const STRAY_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:arrow", 0, 2, 0.5),
    DropEntry::new("minecraft:bone", 0, 2, 0.5),
    DropEntry::new("minecraft:tipped_arrow", 0, 1, 0.5)
        .cap(1)
        .potion("minecraft:slowness")
        .cond(KILLED_BY_PLAYER_SKELETON_RARE),
];

/// `strider.json` — string 2-5.
const STRIDER_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:string", 2, 5, 0.5)];

/// `trader_llama.json` — leather 0-2.
const TRADER_LLAMA_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:leather", 0, 2, 0.5)];

/// `tropical_fish.json` — always 1 tropical fish, 5% bone meal.
const TROPICAL_FISH_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:tropical_fish", 1, 1, 0.0),
    DropEntry::new("minecraft:bone_meal", 1, 1, 0.0).cond(CHANCE_005),
];

/// `turtle.json` — seagrass 0-2; a bowl only when killed by lightning.
const TURTLE_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:seagrass", 0, 2, 0.5),
    DropEntry::new("minecraft:bowl", 1, 1, 0.0).cond(DropConditions {
        killed_by_lightning: true,
        ..DropConditions::NONE
    }),
];

/// `vindicator.json` — player-kill emeralds 0-1.
const VINDICATOR_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:emerald", 0, 1, 0.5).cond(KILLED_BY_PLAYER)];

/// `warden.json` — always 1 sculk catalyst.
const WARDEN_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:sculk_catalyst", 1, 1, 0.0)];

/// `witch.json` — pool 0 rolls `uniform(1..3)` times over a weighted
/// selection (stick weight 2, others weight 1): flattened to the six
/// candidate items. Pool 1 is redstone 4-8.
const WITCH_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:glowstone_dust", 0, 2, 0.5),
    DropEntry::new("minecraft:sugar", 0, 2, 0.5),
    DropEntry::new("minecraft:spider_eye", 0, 2, 0.5),
    DropEntry::new("minecraft:glass_bottle", 0, 2, 0.5),
    DropEntry::new("minecraft:gunpowder", 0, 2, 0.5),
    DropEntry::new("minecraft:stick", 0, 2, 0.5),
    DropEntry::new("minecraft:redstone", 4, 8, 0.5),
];

/// `wither_skeleton.json` — coal -1..1 + bone pools; rare skull on player
/// kills; plus the `charged_creeper` skull.
const WITHER_SKELETON_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:coal", -1, 1, 0.5),
    DropEntry::new("minecraft:bone", 0, 2, 0.5),
    DropEntry::new("minecraft:wither_skeleton_skull", 1, 1, 0.0).cond(ZOMBIE_RARE),
    DropEntry::new("minecraft:wither_skeleton_skull", 1, 1, 0.0).cond(CHARGED_CREEPER),
];

/// `zoglin.json` — rotten flesh 1-3.
const ZOGLIN_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:rotten_flesh", 1, 3, 0.5)];

/// `zombie.json` — rotten flesh pool; red mushroom while riding a zombie
/// horse; zombie-family rare pool; baby chicken-jockey music disc; plus the
/// `charged_creeper` head.
const ZOMBIE_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:rotten_flesh", 0, 2, 0.5),
    DropEntry::new("minecraft:red_mushroom", 0, 1, 0.5).cond(DropConditions {
        riding_zombie_horse: true,
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:iron_ingot", 1, 1, 0.0).cond(ZOMBIE_RARE),
    DropEntry::new("minecraft:carrot", 1, 1, 0.0).cond(ZOMBIE_RARE),
    DropEntry::new("minecraft:potato", 1, 1, 0.0).smelt().cond(ZOMBIE_RARE),
    DropEntry::new("minecraft:music_disc_lava_chicken", 1, 1, 0.0).cond(DropConditions {
        killed_by_player: true,
        is_baby_riding_chicken: true,
        ..DropConditions::NONE
    }),
    DropEntry::new("minecraft:zombie_head", 1, 1, 0.0).cond(CHARGED_CREEPER),
];

/// `zombie_horse.json` — rotten flesh 2-3.
const ZOMBIE_HORSE_DROPS: &[DropEntry] = &[DropEntry::new("minecraft:rotten_flesh", 2, 3, 0.5)];

/// `zombie_nautilus.json` — rotten flesh 0-3, player kills only.
const ZOMBIE_NAUTILUS_DROPS: &[DropEntry] =
    &[DropEntry::new("minecraft:rotten_flesh", 0, 3, 0.5).cond(KILLED_BY_PLAYER)];

/// `zombie_villager.json` — rotten flesh pool + zombie-family rare pool.
const ZOMBIE_VILLAGER_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:rotten_flesh", 0, 2, 0.5),
    DropEntry::new("minecraft:iron_ingot", 1, 1, 0.0).cond(ZOMBIE_RARE),
    DropEntry::new("minecraft:carrot", 1, 1, 0.0).cond(ZOMBIE_RARE),
    DropEntry::new("minecraft:potato", 1, 1, 0.0).smelt().cond(ZOMBIE_RARE),
];

/// `zombified_piglin.json` — rotten flesh + gold nugget pools; rare gold
/// ingot on player kills.
const ZOMBIFIED_PIGLIN_DROPS: &[DropEntry] = &[
    DropEntry::new("minecraft:rotten_flesh", 0, 1, 0.5),
    DropEntry::new("minecraft:gold_nugget", 0, 1, 0.5),
    DropEntry::new("minecraft:gold_ingot", 1, 1, 0.0).cond(ZOMBIE_RARE),
];

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// The mob's `getDefaultLootTable()` entries, flattened (see module docs for
/// the approximations). Empty slice for mobs whose table has no pools or
/// that have no table at all.
pub fn default_drops(t: EntityType) -> &'static [DropEntry] {
    match t {
        EntityType::Blaze => BLAZE_DROPS,
        EntityType::Bogged => BOGGED_DROPS,
        EntityType::Breeze => BREEZE_DROPS,
        EntityType::CamelHusk => CAMEL_HUSK_DROPS,
        EntityType::Cat => CAT_DROPS,
        EntityType::CaveSpider => CAVE_SPIDER_DROPS,
        EntityType::Chicken => CHICKEN_DROPS,
        EntityType::Cod => COD_DROPS,
        EntityType::CopperGolem => COPPER_GOLEM_DROPS,
        EntityType::Cow => COW_DROPS,
        EntityType::Creeper => CREEPER_DROPS,
        EntityType::Dolphin => DOLPHIN_DROPS,
        EntityType::Donkey => DONKEY_DROPS,
        EntityType::Drowned => DROWNED_DROPS,
        EntityType::ElderGuardian => ELDER_GUARDIAN_DROPS,
        EntityType::Enderman => ENDERMAN_DROPS,
        EntityType::Evoker => EVOKER_DROPS,
        EntityType::Ghast => GHAST_DROPS,
        EntityType::GlowSquid => GLOW_SQUID_DROPS,
        EntityType::Guardian => GUARDIAN_DROPS,
        EntityType::Hoglin => HOGLIN_DROPS,
        EntityType::Horse => HORSE_DROPS,
        EntityType::Husk => HUSK_DROPS,
        EntityType::IronGolem => IRON_GOLEM_DROPS,
        EntityType::Llama => LLAMA_DROPS,
        EntityType::MagmaCube => MAGMA_CUBE_DROPS,
        EntityType::Mooshroom => MOOSHROOM_DROPS,
        EntityType::Mule => MULE_DROPS,
        EntityType::Nautilus => NAUTILUS_DROPS,
        EntityType::Panda => PANDA_DROPS,
        EntityType::Parched => PARCHED_DROPS,
        EntityType::Parrot => PARROT_DROPS,
        EntityType::Phantom => PHANTOM_DROPS,
        EntityType::Pig => PIG_DROPS,
        EntityType::Piglin => PIGLIN_DROPS,
        EntityType::Pillager => PILLAGER_DROPS,
        EntityType::PolarBear => POLAR_BEAR_DROPS,
        EntityType::Pufferfish => PUFFERFISH_DROPS,
        EntityType::Rabbit => RABBIT_DROPS,
        EntityType::Ravager => RAVAGER_DROPS,
        EntityType::Salmon => SALMON_DROPS,
        EntityType::Sheep => SHEEP_DROPS,
        EntityType::Shulker => SHULKER_DROPS,
        EntityType::Skeleton => SKELETON_DROPS,
        EntityType::SkeletonHorse => SKELETON_HORSE_DROPS,
        EntityType::Slime => SLIME_DROPS,
        EntityType::SnowGolem => SNOW_GOLEM_DROPS,
        EntityType::Spider => SPIDER_DROPS,
        EntityType::Squid => SQUID_DROPS,
        EntityType::Stray => STRAY_DROPS,
        EntityType::Strider => STRIDER_DROPS,
        EntityType::TraderLlama => TRADER_LLAMA_DROPS,
        EntityType::TropicalFish => TROPICAL_FISH_DROPS,
        EntityType::Turtle => TURTLE_DROPS,
        EntityType::Vindicator => VINDICATOR_DROPS,
        EntityType::Warden => WARDEN_DROPS,
        EntityType::Witch => WITCH_DROPS,
        EntityType::WitherSkeleton => WITHER_SKELETON_DROPS,
        EntityType::Zoglin => ZOGLIN_DROPS,
        EntityType::Zombie => ZOMBIE_DROPS,
        EntityType::ZombieHorse => ZOMBIE_HORSE_DROPS,
        EntityType::ZombieNautilus => ZOMBIE_NAUTILUS_DROPS,
        EntityType::ZombieVillager => ZOMBIE_VILLAGER_DROPS,
        EntityType::ZombifiedPiglin => ZOMBIFIED_PIGLIN_DROPS,
        // 29 mobs have table files without pools; every other type has no
        // entity loot table at all.
        _ => &[],
    }
}

/// The mob's default loot table id (`Mob.getDefaultLootTable`), or `None`
/// for types without an `entities/<id>.json` datapack file.
pub fn loot_table_id(t: EntityType) -> Option<&'static str> {
    ENTITY_LOOT_TABLES
        .iter()
        .find(|(ty, _)| *ty == t)
        .map(|(_, id)| *id)
}

/// Static `(EntityType, loot table id)` pairs for all 92 datapack files.
const ENTITY_LOOT_TABLES: &[(EntityType, &str)] = &[
    (EntityType::Allay, "minecraft:entities/allay"),
    (EntityType::Armadillo, "minecraft:entities/armadillo"),
    (EntityType::ArmorStand, "minecraft:entities/armor_stand"),
    (EntityType::Axolotl, "minecraft:entities/axolotl"),
    (EntityType::Bat, "minecraft:entities/bat"),
    (EntityType::Bee, "minecraft:entities/bee"),
    (EntityType::Blaze, "minecraft:entities/blaze"),
    (EntityType::Bogged, "minecraft:entities/bogged"),
    (EntityType::Breeze, "minecraft:entities/breeze"),
    (EntityType::Camel, "minecraft:entities/camel"),
    (EntityType::CamelHusk, "minecraft:entities/camel_husk"),
    (EntityType::Cat, "minecraft:entities/cat"),
    (EntityType::CaveSpider, "minecraft:entities/cave_spider"),
    (EntityType::Chicken, "minecraft:entities/chicken"),
    (EntityType::Cod, "minecraft:entities/cod"),
    (EntityType::CopperGolem, "minecraft:entities/copper_golem"),
    (EntityType::Cow, "minecraft:entities/cow"),
    (EntityType::Creaking, "minecraft:entities/creaking"),
    (EntityType::Creeper, "minecraft:entities/creeper"),
    (EntityType::Dolphin, "minecraft:entities/dolphin"),
    (EntityType::Donkey, "minecraft:entities/donkey"),
    (EntityType::Drowned, "minecraft:entities/drowned"),
    (EntityType::ElderGuardian, "minecraft:entities/elder_guardian"),
    (EntityType::EnderDragon, "minecraft:entities/ender_dragon"),
    (EntityType::Enderman, "minecraft:entities/enderman"),
    (EntityType::Endermite, "minecraft:entities/endermite"),
    (EntityType::Evoker, "minecraft:entities/evoker"),
    (EntityType::Fox, "minecraft:entities/fox"),
    (EntityType::Frog, "minecraft:entities/frog"),
    (EntityType::Ghast, "minecraft:entities/ghast"),
    (EntityType::Giant, "minecraft:entities/giant"),
    (EntityType::GlowSquid, "minecraft:entities/glow_squid"),
    (EntityType::Goat, "minecraft:entities/goat"),
    (EntityType::Guardian, "minecraft:entities/guardian"),
    (EntityType::HappyGhast, "minecraft:entities/happy_ghast"),
    (EntityType::Hoglin, "minecraft:entities/hoglin"),
    (EntityType::Horse, "minecraft:entities/horse"),
    (EntityType::Husk, "minecraft:entities/husk"),
    (EntityType::Illusioner, "minecraft:entities/illusioner"),
    (EntityType::IronGolem, "minecraft:entities/iron_golem"),
    (EntityType::Llama, "minecraft:entities/llama"),
    (EntityType::MagmaCube, "minecraft:entities/magma_cube"),
    (EntityType::Mannequin, "minecraft:entities/mannequin"),
    (EntityType::Mooshroom, "minecraft:entities/mooshroom"),
    (EntityType::Mule, "minecraft:entities/mule"),
    (EntityType::Nautilus, "minecraft:entities/nautilus"),
    (EntityType::Ocelot, "minecraft:entities/ocelot"),
    (EntityType::Panda, "minecraft:entities/panda"),
    (EntityType::Parched, "minecraft:entities/parched"),
    (EntityType::Parrot, "minecraft:entities/parrot"),
    (EntityType::Phantom, "minecraft:entities/phantom"),
    (EntityType::Pig, "minecraft:entities/pig"),
    (EntityType::Piglin, "minecraft:entities/piglin"),
    (EntityType::PiglinBrute, "minecraft:entities/piglin_brute"),
    (EntityType::Pillager, "minecraft:entities/pillager"),
    (EntityType::Player, "minecraft:entities/player"),
    (EntityType::PolarBear, "minecraft:entities/polar_bear"),
    (EntityType::Pufferfish, "minecraft:entities/pufferfish"),
    (EntityType::Rabbit, "minecraft:entities/rabbit"),
    (EntityType::Ravager, "minecraft:entities/ravager"),
    (EntityType::Salmon, "minecraft:entities/salmon"),
    (EntityType::Sheep, "minecraft:entities/sheep"),
    (EntityType::Shulker, "minecraft:entities/shulker"),
    (EntityType::Silverfish, "minecraft:entities/silverfish"),
    (EntityType::Skeleton, "minecraft:entities/skeleton"),
    (EntityType::SkeletonHorse, "minecraft:entities/skeleton_horse"),
    (EntityType::Slime, "minecraft:entities/slime"),
    (EntityType::Sniffer, "minecraft:entities/sniffer"),
    (EntityType::SnowGolem, "minecraft:entities/snow_golem"),
    (EntityType::Spider, "minecraft:entities/spider"),
    (EntityType::Squid, "minecraft:entities/squid"),
    (EntityType::Stray, "minecraft:entities/stray"),
    (EntityType::Strider, "minecraft:entities/strider"),
    (EntityType::Tadpole, "minecraft:entities/tadpole"),
    (EntityType::TraderLlama, "minecraft:entities/trader_llama"),
    (EntityType::TropicalFish, "minecraft:entities/tropical_fish"),
    (EntityType::Turtle, "minecraft:entities/turtle"),
    (EntityType::Vex, "minecraft:entities/vex"),
    (EntityType::Villager, "minecraft:entities/villager"),
    (EntityType::Vindicator, "minecraft:entities/vindicator"),
    (EntityType::WanderingTrader, "minecraft:entities/wandering_trader"),
    (EntityType::Warden, "minecraft:entities/warden"),
    (EntityType::Witch, "minecraft:entities/witch"),
    (EntityType::Wither, "minecraft:entities/wither"),
    (EntityType::WitherSkeleton, "minecraft:entities/wither_skeleton"),
    (EntityType::Wolf, "minecraft:entities/wolf"),
    (EntityType::Zoglin, "minecraft:entities/zoglin"),
    (EntityType::Zombie, "minecraft:entities/zombie"),
    (EntityType::ZombieHorse, "minecraft:entities/zombie_horse"),
    (EntityType::ZombieNautilus, "minecraft:entities/zombie_nautilus"),
    (EntityType::ZombieVillager, "minecraft:entities/zombie_villager"),
    (EntityType::ZombifiedPiglin, "minecraft:entities/zombified_piglin"),
];

/// All 92 entity loot table filenames (without `.json`) present in
/// `data/minecraft/loot_table/entities/` in MC 1.21.11.
pub const ENTITY_TABLE_NAMES: [&str; 92] = [
    "allay", "armadillo", "armor_stand", "axolotl", "bat", "bee", "blaze", "bogged", "breeze",
    "camel", "camel_husk", "cat", "cave_spider", "chicken", "cod", "copper_golem", "cow",
    "creaking", "creeper", "dolphin", "donkey", "drowned", "elder_guardian", "ender_dragon",
    "enderman", "endermite", "evoker", "fox", "frog", "ghast", "giant", "glow_squid", "goat",
    "guardian", "happy_ghast", "hoglin", "horse", "husk", "illusioner", "iron_golem", "llama",
    "magma_cube", "mannequin", "mooshroom", "mule", "nautilus", "ocelot", "panda", "parched",
    "parrot", "phantom", "pig", "piglin", "piglin_brute", "pillager", "player", "polar_bear",
    "pufferfish", "rabbit", "ravager", "salmon", "sheep", "shulker", "silverfish", "skeleton",
    "skeleton_horse", "slime", "sniffer", "snow_golem", "spider", "squid", "stray", "strider",
    "tadpole", "trader_llama", "tropical_fish", "turtle", "vex", "villager", "vindicator",
    "wandering_trader", "warden", "witch", "wither", "wither_skeleton", "wolf", "zoglin",
    "zombie", "zombie_horse", "zombie_nautilus", "zombie_villager", "zombified_piglin",
];

// ---------------------------------------------------------------------------
// Rolling
// ---------------------------------------------------------------------------

/// MC `furnace_smelt` result for the raw drops that carry the function.
/// Unknown items smelt to themselves (MC drops the input unchanged when no
/// smelting recipe exists).
pub fn smelted_item(item: &'static str) -> &'static str {
    match item {
        "minecraft:beef" => "minecraft:cooked_beef",
        "minecraft:chicken" => "minecraft:cooked_chicken",
        "minecraft:porkchop" => "minecraft:cooked_porkchop",
        "minecraft:mutton" => "minecraft:cooked_mutton",
        "minecraft:rabbit" => "minecraft:cooked_rabbit",
        "minecraft:cod" => "minecraft:cooked_cod",
        "minecraft:salmon" => "minecraft:cooked_salmon",
        "minecraft:potato" => "minecraft:baked_potato",
        _ => item,
    }
}

/// The kill-state assumptions [`roll_entry`] runs under. State-gated entries
/// that need something special (captain, baby jockey, charged creeper, ...)
/// pass only when the corresponding [`KillState`] flag is set; the common
/// defaults do:
///
/// - killed by a player (`killed_by_player` gates pass),
/// - sheep still has its wool (`not_sheared` passes),
/// - slime/magma-cube size gates (`only_small_size`, `at_least_medium_size`)
///   resolve against the `slime_size` argument (pass 1 for other mobs),
/// - no frog, fireball, lightning or skeleton involvement.
fn passes_default_state(c: &DropConditions, slime_size: i32, kill: &KillState) -> bool {
    !c.is_captain
        && !c.is_baby_riding_chicken
        && !c.riding_camel_husk
        && !c.riding_zombie_horse
        && (!c.attacker_is_skeleton || kill.attacker_is_skeleton)
        && (!c.killed_by_fireball || kill.killed_by_fireball)
        && (!c.killed_by_lightning || kill.killed_by_lightning)
        && (!c.only_charged_creeper || kill.only_charged_creeper)
        && (!c.at_least_medium_size || slime_size >= 2)
        && (!c.only_small_size || slime_size == 1)
        && c.killer_frog_variant.is_none()
    // `killed_by_player`, `not_sheared`, `not_killed_by_frog` are assumed
    // true. Non-slime mobs pass size 1.
}

/// Probability gate for a chance-based condition, using `rng` (resolution
/// 1/1,000,000 — every MC loot chance in these tables is exactly
/// representable at 4 decimal places).
fn chance_passes(p: f32, rng: &mut dyn JavaRandom) -> bool {
    if p >= 1.0 {
        return true;
    }
    let scaled = (p * 1_000_000.0) as i32;
    rng.next_int(1_000_000) < scaled
}

/// Roll one loot entry, mirroring MC's order: conditions -> `set_count` ->
/// `enchanted_count_increase` (approximated by the expected scale, see
/// module docs) -> cap -> `furnace_smelt`. Returns `None` when the entry
/// drops nothing this kill.
pub fn roll_entry(
    entry: &DropEntry,
    looting: i32,
    on_fire: bool,
    slime_size: i32,
    kill: &KillState,
    rng: &mut dyn JavaRandom,
) -> Option<(&'static str, i32)> {
    if !passes_default_state(&entry.conditions, slime_size, kill) {
        return None;
    }
    if !chance_passes(entry.conditions.chance_at(looting), rng) {
        return None;
    }
    // `set_count` uniform range (inclusive), MC `RandomSupport.nextInt`.
    let mut count = entry.min + rng.next_int(entry.max - entry.min + 1);
    // `enchanted_count_increase`: expected `looting_scale` per level.
    if looting > 0 && entry.looting_scale > 0.0 {
        let expected = entry.looting_scale * looting as f32;
        let mut extra = expected.floor() as i32;
        let frac = expected - expected.floor();
        if frac > 0.0 && chance_passes(frac, rng) {
            extra += 1;
        }
        count += extra;
    }
    // The function's `limit` caps the total stack count.
    if entry.looting_cap > 0 {
        count = count.min(entry.looting_cap);
    }
    if count <= 0 {
        return None;
    }
    // MC `LootPool.addRandomItem`: an expanded tag entry picks one uniform
    // child per roll (`getRandomItem` weighted draw), replacing the item.
    let base = if let Some(pool) = entry.one_of {
        pool[(rng.next_int(pool.len() as i32) as usize)]
    } else {
        entry.item
    };
    let item = if on_fire && entry.smelt_when_on_fire {
        smelted_item(base)
    } else {
        base
    };
    Some((item, count))
}

/// Roll a mob's whole default loot table (see [`roll_entry`] for the
/// per-entry semantics and the module docs for the assumptions). Entries
/// that roll to zero are omitted, matching MC's empty-stack discard.
pub fn roll_drops(
    t: EntityType,
    looting: i32,
    on_fire: bool,
    slime_size: i32,
    kill: &KillState,
    rng: &mut dyn JavaRandom,
) -> Vec<(&'static str, i32)> {
    let mut out = Vec::new();
    for entry in default_drops(t) {
        if let Some(drop) = roll_entry(entry, looting, on_fire, slime_size, kill, rng) {
            out.push(drop);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::JavaRandomLcg;

    /// The 63 `entities/*.json` files that actually contain pools (the other
    /// 29 are `type` + `random_sequence` only and roll nothing).
    const TABLES_WITH_POOLS: [&str; 63] = [
        "blaze", "bogged", "breeze", "camel_husk", "cat", "cave_spider", "chicken", "cod",
        "copper_golem", "cow", "creeper", "dolphin", "donkey", "drowned", "elder_guardian",
        "enderman", "evoker", "ghast", "glow_squid", "guardian", "hoglin", "horse", "husk",
        "iron_golem", "llama", "magma_cube", "mooshroom", "mule", "nautilus", "panda", "parched",
        "parrot", "phantom", "pig", "pillager", "polar_bear", "pufferfish", "rabbit", "ravager",
        "salmon", "sheep", "shulker", "skeleton", "skeleton_horse", "slime", "snow_golem",
        "spider", "squid", "stray", "strider", "trader_llama", "tropical_fish", "turtle",
        "vindicator", "warden", "witch", "wither_skeleton", "zoglin", "zombie", "zombie_horse",
        "zombie_nautilus", "zombie_villager", "zombified_piglin",
    ];

    fn find<'a>(drops: &'a [DropEntry], item: &str) -> &'a DropEntry {
        drops
            .iter()
            .find(|e| e.item == item)
            .unwrap_or_else(|| panic!("no drop entry for {item}"))
    }

    #[test]
    fn coverage_every_entity_table_is_transcribed() {
        // Every datapack file maps to an EntityType.
        for name in ENTITY_TABLE_NAMES {
            let t = EntityType::from_id(name)
                .unwrap_or_else(|| panic!("EntityType::from_id failed for {name}"));
            assert_eq!(
                EntityType::from_id(&format!("minecraft:{name}")),
                Some(t),
                "prefixed lookup for {name}"
            );
            let pooled = TABLES_WITH_POOLS.contains(&name);
            if t == EntityType::Piglin {
                // Own table is empty; the charged-creeper head entry stands
                // in for the `charged_creeper/piglin.json` table.
                assert!(!pooled);
                assert_eq!(default_drops(t).len(), 1);
                assert!(default_drops(t)[0].conditions.only_charged_creeper);
                continue;
            }
            assert_eq!(
                !default_drops(t).is_empty(),
                pooled,
                "drop presence mismatch for {name}"
            );
        }
        // Vice versa: nothing drops that has no table, and loot table ids
        // exist exactly for the 92 datapack files.
        for t in EntityType::all().iter().copied() {
            let name = t.id().strip_prefix("minecraft:").unwrap();
            let has_file = ENTITY_TABLE_NAMES.contains(&name);
            assert_eq!(loot_table_id(t).is_some(), has_file, "loot_table_id {name}");
            if has_file {
                assert_eq!(
                    loot_table_id(t),
                    Some(&*format!("minecraft:entities/{name}")),
                    "table id for {name}"
                );
            }
            if t == EntityType::Piglin {
                continue; // charged-creeper head only
            }
            if !default_drops(t).is_empty() {
                assert!(
                    TABLES_WITH_POOLS.contains(&name),
                    "{name} has drops but no pools file"
                );
            }
        }
        assert_eq!(ENTITY_LOOT_TABLES.len(), 92);
    }

    #[test]
    fn zombie_drops() {
        let drops = default_drops(EntityType::Zombie);
        assert_eq!(drops.len(), 7);
        let flesh = find(drops, "minecraft:rotten_flesh");
        assert_eq!((flesh.min, flesh.max), (0, 2));
        assert_eq!(flesh.looting_scale, 0.5);
        assert_eq!(flesh.conditions, DropConditions::NONE);
        for rare in ["minecraft:iron_ingot", "minecraft:carrot", "minecraft:potato"] {
            let e = find(drops, rare);
            assert_eq!((e.min, e.max), (1, 1), "{rare}");
            assert!(e.conditions.killed_by_player, "{rare}");
            assert_eq!(
                e.conditions.looting_chance,
                Some(LootingBonusChance {
                    unenchanted: 0.025,
                    base: 0.035,
                    per_level_above_first: 0.01,
                }),
                "{rare}"
            );
        }
        assert!(find(drops, "minecraft:potato").smelt_when_on_fire);
        assert!(find(drops, "minecraft:red_mushroom").conditions.riding_zombie_horse);
        assert!(find(drops, "minecraft:music_disc_lava_chicken")
            .conditions
            .is_baby_riding_chicken);
        assert!(find(drops, "minecraft:zombie_head").conditions.only_charged_creeper);
    }

    #[test]
    fn cow_drops() {
        let drops = default_drops(EntityType::Cow);
        assert_eq!(drops.len(), 2);
        let leather = find(drops, "minecraft:leather");
        assert_eq!((leather.min, leather.max, leather.looting_scale), (0, 2, 0.5));
        let beef = find(drops, "minecraft:beef");
        assert_eq!((beef.min, beef.max, beef.looting_scale), (1, 3, 0.5));
        assert!(beef.smelt_when_on_fire);
    }

    #[test]
    fn chicken_drops() {
        let drops = default_drops(EntityType::Chicken);
        assert_eq!(drops.len(), 2);
        assert_eq!((find(drops, "minecraft:feather").min, find(drops, "minecraft:feather").max), (0, 2));
        let raw = find(drops, "minecraft:chicken");
        assert_eq!((raw.min, raw.max), (1, 1));
        assert!(raw.smelt_when_on_fire);
    }

    #[test]
    fn creeper_drops() {
        let drops = default_drops(EntityType::Creeper);
        // Gunpowder + the one-of music disc tag pool + charged-creeper head.
        assert_eq!(drops.len(), 3);
        let gp = find(drops, "minecraft:gunpowder");
        assert_eq!((gp.min, gp.max, gp.looting_scale), (0, 2, 0.5));
        let disc = drops
            .iter()
            .find(|e| e.item.starts_with("minecraft:music_disc_"))
            .expect("disc pool entry");
        assert_eq!(disc.one_of, Some(&CREEPER_DISCS[..]));
        assert_eq!(disc.conditions, SKELETON_KILLER);
        assert_eq!(find(drops, "minecraft:creeper_head").conditions, CHARGED_CREEPER);
    }

    #[test]
    fn skeleton_and_stray_drops() {
        let skel = default_drops(EntityType::Skeleton);
        assert_eq!((find(skel, "minecraft:arrow").min, find(skel, "minecraft:arrow").max), (0, 2));
        assert_eq!((find(skel, "minecraft:bone").min, find(skel, "minecraft:bone").max), (0, 2));
        let stray = default_drops(EntityType::Stray);
        let tipped = find(stray, "minecraft:tipped_arrow");
        assert_eq!(tipped.potion, Some("minecraft:slowness"));
        assert_eq!(tipped.looting_cap, 1);
        assert!(tipped.conditions.killed_by_player);
        let bogged = find(default_drops(EntityType::Bogged), "minecraft:tipped_arrow");
        assert_eq!(bogged.potion, Some("minecraft:poison"));
        let parched = find(default_drops(EntityType::Parched), "minecraft:tipped_arrow");
        assert_eq!(parched.potion, Some("minecraft:weakness"));
    }

    #[test]
    fn blaze_drops() {
        let drops = default_drops(EntityType::Blaze);
        assert_eq!(drops.len(), 1);
        let rod = &drops[0];
        assert_eq!(rod.item, "minecraft:blaze_rod");
        assert_eq!((rod.min, rod.max, rod.looting_scale), (0, 1, 0.5));
        assert!(rod.conditions.killed_by_player);
        assert!(!rod.smelt_when_on_fire);
    }

    #[test]
    fn witch_drops_multi_pool_approximation() {
        // Pool 0 rolls uniform(1..3) times over 6 weighted items (stick w2);
        // the flat table keeps all six candidates plus the redstone pool.
        let drops = default_drops(EntityType::Witch);
        assert_eq!(drops.len(), 7);
        for item in [
            "minecraft:glowstone_dust",
            "minecraft:sugar",
            "minecraft:spider_eye",
            "minecraft:glass_bottle",
            "minecraft:gunpowder",
            "minecraft:stick",
        ] {
            let e = find(drops, item);
            assert_eq!((e.min, e.max, e.looting_scale), (0, 2, 0.5), "{item}");
        }
        assert_eq!((find(drops, "minecraft:redstone").min, find(drops, "minecraft:redstone").max), (4, 8));
    }

    #[test]
    fn sheep_drops_wool_approximation() {
        // MC: mutton pool + alternatives pool selecting one of 16
        // `sheep/<color>` tables (1 wool each, only while not sheared).
        let drops = default_drops(EntityType::Sheep);
        assert_eq!(drops.len(), 2);
        let mutton = find(drops, "minecraft:mutton");
        assert_eq!((mutton.min, mutton.max, mutton.looting_scale), (1, 2, 0.5));
        assert!(mutton.smelt_when_on_fire);
        let wool = find(drops, "minecraft:white_wool");
        assert_eq!((wool.min, wool.max), (1, 1));
        assert!(wool.conditions.not_sheared);
    }

    #[test]
    fn wither_skeleton_drops() {
        let drops = default_drops(EntityType::WitherSkeleton);
        assert_eq!(drops.len(), 4);
        let coal = find(drops, "minecraft:coal");
        assert_eq!((coal.min, coal.max, coal.looting_scale), (-1, 1, 0.5));
        assert_eq!((find(drops, "minecraft:bone").min, find(drops, "minecraft:bone").max), (0, 2));
        let skulls: Vec<&DropEntry> = drops
            .iter()
            .filter(|e| e.item == "minecraft:wither_skeleton_skull")
            .collect();
        assert_eq!(skulls.len(), 2);
        assert!(skulls.iter().any(|e| e.conditions.killed_by_player
            && e.conditions.looting_chance == Some(RARE_025)));
        assert!(skulls.iter().any(|e| e.conditions.only_charged_creeper));
    }

    #[test]
    fn enderman_drops() {
        let drops = default_drops(EntityType::Enderman);
        assert_eq!(drops.len(), 1);
        let pearl = &drops[0];
        assert_eq!(pearl.item, "minecraft:ender_pearl");
        assert_eq!((pearl.min, pearl.max, pearl.looting_scale), (0, 1, 0.5));
        assert_eq!(pearl.conditions, DropConditions::NONE);
    }

    #[test]
    fn slime_and_magma_cube_size_gates() {
        let slime = default_drops(EntityType::Slime);
        assert_eq!(slime.len(), 2);
        assert!(slime.iter().all(|e| e.conditions.only_small_size));
        assert_eq!(
            (find(slime, "minecraft:slime_ball").min, find(slime, "minecraft:slime_ball").max),
            (0, 2)
        );
        assert_eq!(slime[1].conditions.killer_frog_variant, Some("any"));
        let magma = default_drops(EntityType::MagmaCube);
        assert_eq!(magma.len(), 4);
        let cream = find(magma, "minecraft:magma_cream");
        assert_eq!((cream.min, cream.max), (-2, 1));
        assert!(cream.conditions.at_least_medium_size && cream.conditions.not_killed_by_frog);
        assert_eq!(
            find(magma, "minecraft:pearlescent_froglight").conditions.killer_frog_variant,
            Some("warm")
        );
    }

    #[test]
    fn breeze_looting_scale() {
        // 1.21.11's only non-0..1 looting range: uniform(1..2) per level.
        let rod = &default_drops(EntityType::Breeze)[0];
        assert_eq!(rod.item, "minecraft:breeze_rod");
        assert_eq!((rod.min, rod.max), (1, 2));
        assert_eq!(rod.looting_scale, 1.5);
    }

    #[test]
    fn empty_tables_drop_nothing() {
        for t in [
            EntityType::Bat,
            EntityType::Fox,
            EntityType::Wolf,
            EntityType::Wither,
            EntityType::EnderDragon,
            EntityType::Villager,
            EntityType::Player,
            EntityType::ArmorStand,
            EntityType::Goat,
            EntityType::Sniffer,
        ] {
            assert!(default_drops(t).is_empty(), "{t:?} should drop nothing");
            assert!(loot_table_id(t).is_some(), "{t:?} still has a table file");
        }
        // Types without any table file at all.
        for t in [EntityType::Arrow, EntityType::Tnt, EntityType::Minecart] {
            assert!(default_drops(t).is_empty());
            assert!(loot_table_id(t).is_none());
        }
    }

    #[test]
    fn looting_bonus_chance_math() {
        // MC: unenchanted when level 0, else base + per * (level - 1).
        assert_eq!(RARE_025.chance_at(0), 0.025);
        assert_eq!(RARE_025.chance_at(1), 0.035);
        let three = RARE_025.chance_at(3);
        assert!((three - 0.055).abs() < 1e-6, "{three}");
        let shulker = find(default_drops(EntityType::Shulker), "minecraft:shulker_shell");
        let bonus = shulker.conditions.looting_chance.unwrap();
        assert!((bonus.chance_at(0) - 0.5).abs() < 1e-6);
        assert!((bonus.chance_at(1) - 0.5625).abs() < 1e-6);
        assert!((bonus.chance_at(2) - 0.625).abs() < 1e-6);
    }

    #[test]
    fn roll_drops_cow_bounds_and_smelting() {
        let mut rng = JavaRandomLcg::new(42);
        for _ in 0..200 {
            // Leather can roll 0, and MC (and this roller) discards empty
            // stacks, so expect 1-2 entries.
            let raw = roll_drops(EntityType::Cow, 0, false, 1, &KillState::default(), &mut rng);
            assert!((1..=2).contains(&raw.len()), "entries {}", raw.len());
            for (item, count) in &raw {
                match *item {
                    "minecraft:leather" => assert!((0..=2).contains(count), "leather {count}"),
                    "minecraft:beef" => assert!((1..=3).contains(count), "beef {count}"),
                    other => panic!("unexpected drop {other}"),
                }
            }
            // Beef (min 1) is always present.
            assert!(raw.iter().any(|(i, _)| *i == "minecraft:beef"));
            let cooked = roll_drops(EntityType::Cow, 0, true, 1, &KillState::default(), &mut rng);
            assert!(cooked.iter().any(|(i, _)| *i == "minecraft:cooked_beef"));
            assert!(!cooked.iter().any(|(i, _)| *i == "minecraft:beef"));
        }
    }

    #[test]
    fn roll_drops_deterministic_for_same_seed() {
        let mut a = JavaRandomLcg::new(7);
        let mut b = JavaRandomLcg::new(7);
        assert_eq!(
            roll_drops(EntityType::Witch, 2, false, 1, &KillState::default(), &mut a),
            roll_drops(EntityType::Witch, 2, false, 1, &KillState::default(), &mut b)
        );
    }

    #[test]
    fn roll_drops_looting_raises_counts() {
        let trials = 4000;
        let mean = |looting: i32| {
            let mut rng = JavaRandomLcg::new(1234);
            let mut total = 0;
            for _ in 0..trials {
                for (item, count) in roll_drops(EntityType::ZombifiedPiglin, looting, false, 1, &KillState::default(), &mut rng) {
                    if item == "minecraft:gold_nugget" {
                        total += count;
                    }
                }
            }
            total as f64 / trials as f64
        };
        let plain = mean(0);
        let looted = mean(3);
        assert!((0.3..0.7).contains(&plain), "plain mean {plain}");
        // +0.5/level expectation: looting III adds ~1.5 on average.
        assert!((looted - plain - 1.5).abs() < 0.15, "looted {looted} vs plain {plain}");
    }

    #[test]
    fn roll_creeper_disc_one_of() {
        let mut rng = JavaRandomLcg::new(1);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..1200 {
            let roll = roll_drops(
                EntityType::Creeper,
                0,
                false,
                1,
                &KillState {
                    attacker_is_skeleton: true,
                    ..KillState::default()
                },
                &mut rng,
            );
            let discs: Vec<_> = roll
                .iter()
                .filter(|(i, _)| i.starts_with("minecraft:music_disc_"))
                .collect();
            assert_eq!(discs.len(), 1, "exactly one disc per skeleton kill");
            seen.insert(discs[0].0);
        }
        assert_eq!(seen.len(), 12, "all 12 discs reachable");
        // Without a skeleton killer the disc pool never rolls.
        let roll = roll_drops(EntityType::Creeper, 0, false, 1, &KillState::default(), &mut rng);
        assert!(!roll.iter().any(|(i, _)| i.starts_with("minecraft:music_disc_")));
    }

    #[test]
    fn roll_drops_skips_state_gated_entries() {
        let mut rng = JavaRandomLcg::new(99);
        for _ in 0..50 {
            // Charged-creeper heads, captain bottles and jockey discs never
            // roll under the default assumptions.
            for t in [
                EntityType::Creeper,
                EntityType::Pillager,
                EntityType::Zombie,
                EntityType::Ghast,
                EntityType::Turtle,
            ] {
                let drops = roll_drops(t, 3, false, 1, &KillState::default(), &mut rng);
                assert!(!drops.iter().any(|(i, _)| i.contains("head")
                    || i.contains("skull")
                    || *i == "minecraft:ominous_bottle"
                    || *i == "minecraft:music_disc_lava_chicken"
                    || *i == "minecraft:music_disc_tears"
                    || *i == "minecraft:bowl"));
            }
            // Small-slime assumption: slime balls can roll.
            let slime = roll_drops(EntityType::Slime, 0, false, 1, &KillState::default(), &mut rng);
            assert!(slime.iter().all(|(i, _)| *i == "minecraft:slime_ball"));
            // MC `slime.json` pool gate: only size-1 slimes drop slime balls.
            let big_slime = roll_drops(EntityType::Slime, 0, false, 4, &KillState::default(), &mut rng);
            assert!(big_slime.is_empty());
            // MC `magma_cube.json`: magma cream needs size >= 2.
            let small_cube = roll_drops(EntityType::MagmaCube, 0, false, 1, &KillState::default(), &mut rng);
            assert!(small_cube.is_empty());
            let cream = roll_drops(EntityType::MagmaCube, 0, false, 2, &KillState::default(), &mut rng);
            assert!(cream.iter().all(|(i, _)| *i == "minecraft:magma_cream"));
        }
    }

    #[test]
    fn roll_entry_negative_min_can_yield_nothing() {
        // Wither skeleton coal -1..1: rolls of -1 AND 0 are discarded
        // (non-positive stacks), so 2/3 of rolls yield nothing.
        let coal = find(default_drops(EntityType::WitherSkeleton), "minecraft:coal");
        let mut rng = JavaRandomLcg::new(5);
        let mut zeros = 0;
        for _ in 0..3000 {
            if roll_entry(coal, 0, false, 1, &KillState::default(), &mut rng).is_none() {
                zeros += 1;
            }
        }
        assert!(zeros > 1800 && zeros < 2200, "discarded {zeros}/3000");
    }
}
