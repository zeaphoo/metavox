//! Trading system — 1:1 with MC 1.21.11 villager/wandering-trader trading.
//!
//! Maps to:
//! - `net.minecraft.world.item.trading.MerchantOffer` / `ItemCost` / `MerchantOffers`
//! - `net.minecraft.world.entity.npc.villager.VillagerTrades` (code-driven trade
//!   tables — the vanilla client generates trades in code, NOT from datapack
//!   JSON; only the experimental `trade_rebalance` datapack touches trades)
//! - `net.minecraft.world.entity.npc.villager.Villager` (restock, demand,
//!   XP/level-up lifecycle) and `VillagerData` (level thresholds)
//! - `net.minecraft.world.entity.npc.wanderingtrader.WanderingTrader`
//!   (2 + 2 + 5 offer selection)
//! - `MerchantContainer`/`MerchantResultSlot` (payment matching + taking)
//!
//! The villager *entity* arrives in Phase 3; this module is the pure logic
//! layer it plugs into.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::component::{
    ComponentType, ComponentValue, DataComponentMap, DyedColorComponent, EnchantmentsComponent,
    MapDecoration, MapDecorationsComponent, PotionContentsComponent,
};
use crate::item::{ItemId, ItemStack};

// ===========================================================================
// MC-compatible RNG (`java.util.Random` / `RandomSource`)
// ===========================================================================

/// Bit-exact reimplementation of `java.util.Random` (48-bit LCG) so offer
/// selection, enchantment choice and prices match MC given the same seed.
#[derive(Debug, Clone)]
pub struct JavaRandom {
    seed: u64,
}

impl JavaRandom {
    const MULTIPLIER: u64 = 0x5DEECE66D;
    const ADDEND: u64 = 0xB;
    const MASK: u64 = (1 << 48) - 1;

    /// Java: `new Random(seed)` — the seed is XORed with the multiplier.
    pub fn new(seed: u64) -> Self {
        JavaRandom { seed: (seed ^ Self::MULTIPLIER) & Self::MASK }
    }

    fn next_bits(&mut self, bits: u32) -> u32 {
        self.seed = (self.seed
            .wrapping_mul(Self::MULTIPLIER)
            .wrapping_add(Self::ADDEND))
            & Self::MASK;
        (self.seed >> (48 - bits)) as u32
    }

    /// Java `nextInt()` (full 32-bit signed range).
    pub fn next_i32(&mut self) -> i32 {
        self.next_bits(32) as i32
    }

    /// Java `nextInt(bound)`, `bound > 0`.
    pub fn next_int(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "JavaRandom::next_int bound must be positive");
        if (bound & bound.wrapping_neg()) == bound {
            // Power of two: `(int)((bound * (long)next(31)) >> 31)`.
            return ((bound as i64 * self.next_bits(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next_bits(31) as i32;
            let value = bits % bound;
            if bits - value + (bound - 1) >= 0 {
                return value;
            }
        }
    }

    /// Java `nextFloat()`.
    pub fn next_float(&mut self) -> f32 {
        let numerator = ((self.next_bits(24) as u64) << 27) + self.next_bits(27) as u64;
        (numerator as f32) / ((1u64 << 51) as f32)
    }

    /// Java `nextBoolean()`.
    pub fn next_boolean(&mut self) -> bool {
        self.next_bits(1) != 0
    }
}

/// MC's `Mth.nextInt(random, min, max)` — inclusive on both ends.
pub fn next_int_inclusive(rng: &mut JavaRandom, min: i32, max: i32) -> i32 {
    if min < max {
        min + rng.next_int(max - min + 1)
    } else {
        min
    }
}

/// MC's `WeightedRandom.getRandomItem`: weighted draw by `weights`.
fn weighted_pick(rng: &mut JavaRandom, weights: &[i32]) -> usize {
    let total: i32 = weights.iter().sum();
    let mut roll = rng.next_int(total);
    for (i, w) in weights.iter().enumerate() {
        roll -= w;
        if roll < 0 {
            return i;
        }
    }
    weights.len() - 1
}

// ===========================================================================
// ItemCost (MC `net.minecraft.world.item.trading.ItemCost`)
// ===========================================================================

/// An item cost: item + count + exact component predicate
/// (MC's `ItemCost(Holder<Item>, int, DataComponentExactPredicate)`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemCost {
    #[serde(rename = "id")]
    pub item: ItemId,
    #[serde(default = "default_count")]
    pub count: i32,
    #[serde(default, skip_serializing_if = "DataComponentMap::is_empty")]
    pub components: DataComponentMap,
}

fn default_count() -> i32 {
    1
}

impl ItemCost {
    pub fn new(item: ItemId, count: i32) -> Self {
        ItemCost { item, count, components: DataComponentMap::new() }
    }

    /// MC `new ItemCost(ItemLike)` — a single item.
    pub fn single(item: ItemId) -> Self {
        Self::new(item, 1)
    }

    /// Builder: add an exact-match component predicate.
    pub fn with_component(mut self, ty: ComponentType, value: ComponentValue) -> Self {
        self.components.set(ty, value);
        self
    }

    /// The stack this cost represents (`itemStack()` in MC).
    pub fn item_stack(&self) -> ItemStack {
        let mut stack = ItemStack::new(self.item.clone(), self.count);
        stack.components = self.components.clone();
        stack
    }

    /// MC's `test`: matching item and all predicate components present & equal.
    pub fn test(&self, stack: &ItemStack) -> bool {
        if stack.item != self.item {
            return false;
        }
        for (ty, value) in self.components.iter() {
            match stack.components.get(*ty) {
                Some(v) if v == value => {}
                _ => return false,
            }
        }
        true
    }
}

fn emerald(count: i32) -> ItemCost {
    ItemCost::new(ItemId::new("minecraft:emerald"), count)
}

fn emerald_stack(count: i32) -> ItemStack {
    ItemStack::new(ItemId::new("minecraft:emerald"), count)
}

// ===========================================================================
// MerchantOffer (MC `net.minecraft.world.item.trading.MerchantOffer`)
// ===========================================================================

/// One trade offer. Field names/defaults follow MC's codec
/// (`buy`, `buyB`, `sell`, `uses`, `maxUses`, `rewardExp`, `specialPrice`,
/// `demand`, `priceMultiplier`, `xp`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MerchantOffer {
    /// `buy` — the base (first) cost.
    #[serde(rename = "buy")]
    pub base_cost_a: ItemCost,
    /// `buyB` — optional second cost.
    #[serde(rename = "buyB", default, skip_serializing_if = "Option::is_none")]
    pub cost_b: Option<ItemCost>,
    /// `sell` — the result.
    #[serde(rename = "sell")]
    pub result: ItemStack,
    #[serde(default)]
    pub uses: i32,
    #[serde(rename = "maxUses", default = "default_max_uses")]
    pub max_uses: i32,
    #[serde(rename = "rewardExp", default = "default_true")]
    pub reward_exp: bool,
    /// `specialPrice` — per-player price adjustment (reputation, Hero of the
    /// Village, cured zombie discount...). Negative = discount.
    #[serde(rename = "specialPrice", default)]
    pub special_price_diff: i32,
    #[serde(default)]
    pub demand: i32,
    #[serde(rename = "priceMultiplier", default)]
    pub price_multiplier: f32,
    /// XP granted to the villager (and shown in the trade UI).
    #[serde(default = "default_xp")]
    pub xp: i32,
}

fn default_max_uses() -> i32 {
    4
}
fn default_true() -> bool {
    true
}
fn default_xp() -> i32 {
    1
}

impl MerchantOffer {
    /// MC's most-used constructor chain:
    /// `MerchantOffer(base, costB, result, maxUses, xp, priceMultiplier)`
    /// (uses=0, rewardExp=true, specialPrice=0, demand=0).
    pub fn new(
        base_cost_a: ItemCost,
        cost_b: Option<ItemCost>,
        result: ItemStack,
        max_uses: i32,
        xp: i32,
        price_multiplier: f32,
    ) -> Self {
        MerchantOffer {
            base_cost_a,
            cost_b,
            result,
            uses: 0,
            max_uses,
            reward_exp: true,
            special_price_diff: 0,
            demand: 0,
            price_multiplier,
            xp,
        }
    }

    /// MC's `MerchantOffer(base, result, maxUses, xp, priceMultiplier)`.
    pub fn single_cost(
        base_cost_a: ItemCost,
        result: ItemStack,
        max_uses: i32,
        xp: i32,
        price_multiplier: f32,
    ) -> Self {
        Self::new(base_cost_a, None, result, max_uses, xp, price_multiplier)
    }

    /// MC's `getBaseCostA` — the unmodified base cost stack.
    pub fn base_cost_a_stack(&self) -> ItemStack {
        self.base_cost_a.item_stack()
    }

    /// MC's `getModifiedCostCount`: the actual number of items the player
    /// must pay for cost A, including demand + special price adjustments.
    ///
    /// ```java
    /// int i = itemcost.count();
    /// int j = Math.max(0, Mth.floor((float)(i * this.demand) * this.priceMultiplier));
    /// return Mth.clamp(i + j + this.specialPriceDiff, 1, itemcost.itemStack().getMaxStackSize());
    /// ```
    pub fn modified_cost_count(&self, cost: &ItemCost) -> i32 {
        let count = cost.count;
        // Java multiplies ints first, then casts to float.
        let demand_add = ((count as i64 * self.demand as i64) as f32 * self.price_multiplier)
            .floor()
            .max(0.0) as i32;
        let max_stack = cost.item_stack().max_stack_size();
        (count + demand_add + self.special_price_diff).clamp(1, max_stack)
    }

    /// MC's `getCostA` — base cost stack with the modified count.
    pub fn cost_a(&self) -> ItemStack {
        let mut stack = self.base_cost_a.item_stack();
        stack.count = self.modified_cost_count(&self.base_cost_a);
        stack
    }

    /// MC's `getCostB` — empty stack if there is no second cost.
    pub fn cost_b(&self) -> ItemStack {
        match &self.cost_b {
            Some(cost) => cost.item_stack(),
            None => ItemStack::empty(),
        }
    }

    /// MC's `satisfiedBy`: cost A matches and has enough items; cost B either
    /// absent (in which case the second stack must be empty) or matched.
    pub fn satisfied_by(&self, a: &ItemStack, b: &ItemStack) -> bool {
        if !self.base_cost_a.test(a) || a.count < self.modified_cost_count(&self.base_cost_a) {
            return false;
        }
        match &self.cost_b {
            None => b.is_empty(),
            Some(cost_b) => cost_b.test(b) && b.count >= cost_b.count,
        }
    }

    /// MC's `take`: shrink the payment stacks by the costs. The caller is
    /// expected to have checked `satisfied_by` (MC does it inside `take`).
    pub fn take(&self, a: &mut ItemStack, b: &mut ItemStack) -> bool {
        if !self.satisfied_by(a, b) {
            return false;
        }
        shrink(a, self.cost_a().count);
        if self.cost_b().is_empty() {
            return true;
        }
        shrink(b, self.cost_b().count);
        true
    }

    /// MC's `assemble` — a copy of the result.
    pub fn assemble(&self) -> ItemStack {
        self.result.clone()
    }

    /// MC's `updateDemand`: recompute demand from uses after a restock.
    /// `demand = demand + uses - (maxUses - uses)`.
    pub fn update_demand(&mut self) {
        self.demand = self.demand + self.uses - (self.max_uses - self.uses);
    }

    pub fn reset_uses(&mut self) {
        self.uses = 0;
    }

    /// MC's `increaseUses` (called from `Merchant.notifyTrade`).
    pub fn increase_uses(&mut self) {
        self.uses += 1;
    }

    pub fn is_out_of_stock(&self) -> bool {
        self.uses >= self.max_uses
    }

    pub fn set_to_out_of_stock(&mut self) {
        self.uses = self.max_uses;
    }

    /// MC's `needsRestock` — true if the offer has been used at all.
    pub fn needs_restock(&self) -> bool {
        self.uses > 0
    }

    pub fn add_to_special_price_diff(&mut self, delta: i32) {
        self.special_price_diff += delta;
    }

    /// MC's `resetSpecialPriceDiff` — called when trading with a player ends.
    pub fn reset_special_price_diff(&mut self) {
        self.special_price_diff = 0;
    }

    /// MC's `copy`.
    pub fn copy(&self) -> MerchantOffer {
        self.clone()
    }

    /// NBT-like serialization (MC's `MerchantOffer.CODEC` field names).
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    pub fn from_json(value: &serde_json::Value) -> Option<Self> {
        serde_json::from_value(value.clone()).ok()
    }
}

/// MC's `ItemStack.shrink` — remove `n`, flooring at empty.
fn shrink(stack: &mut ItemStack, n: i32) {
    stack.count -= n;
    if stack.count <= 0 {
        *stack = ItemStack::empty();
    }
}

/// MC's `MerchantOffers.getRecipeFor`: try the selection hint first (if in
/// range), otherwise the first satisfied offer.
pub fn get_recipe_for(
    offers: &[MerchantOffer],
    a: &ItemStack,
    b: &ItemStack,
    selection_hint: i32,
) -> Option<usize> {
    let hint = selection_hint as usize;
    if selection_hint > 0 && hint < offers.len() {
        if offers[hint].satisfied_by(a, b) {
            return Some(hint);
        }
    }
    offers.iter().position(|offer| offer.satisfied_by(a, b))
}

/// MC's `MerchantOffers.copy`.
pub fn copy_offers(offers: &[MerchantOffer]) -> Vec<MerchantOffer> {
    offers.iter().map(MerchantOffer::copy).collect()
}

// ===========================================================================
// Villager type / profession / data (MC `villager.VillagerData`)
// ===========================================================================

/// MC's `VillagerType` registry (biome variant).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    pub fn id(self) -> &'static str {
        match self {
            VillagerType::Desert => "minecraft:desert",
            VillagerType::Jungle => "minecraft:jungle",
            VillagerType::Plains => "minecraft:plains",
            VillagerType::Savanna => "minecraft:savanna",
            VillagerType::Snow => "minecraft:snow",
            VillagerType::Swamp => "minecraft:swamp",
            VillagerType::Taiga => "minecraft:taiga",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Some(match id {
            "minecraft:desert" => VillagerType::Desert,
            "minecraft:jungle" => VillagerType::Jungle,
            "minecraft:plains" => VillagerType::Plains,
            "minecraft:savanna" => VillagerType::Savanna,
            "minecraft:snow" => VillagerType::Snow,
            "minecraft:swamp" => VillagerType::Swamp,
            "minecraft:taiga" => VillagerType::Taiga,
            _ => return None,
        })
    }
}

/// MC's `VillagerProfession` registry (15 entries incl. none/nitwit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum VillagerProfession {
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
    /// No profession; no trades (`VillagerProfession.NONE`).
    None,
    /// Has a profession slot but no trade tables (`VillagerProfession.NITWIT`).
    Nitwit,
    Shepherd,
    Toolsmith,
    Weaponsmith,
}

impl VillagerProfession {
    pub fn id(self) -> &'static str {
        match self {
            VillagerProfession::Armorer => "minecraft:armorer",
            VillagerProfession::Butcher => "minecraft:butcher",
            VillagerProfession::Cartographer => "minecraft:cartographer",
            VillagerProfession::Cleric => "minecraft:cleric",
            VillagerProfession::Farmer => "minecraft:farmer",
            VillagerProfession::Fisherman => "minecraft:fisherman",
            VillagerProfession::Fletcher => "minecraft:fletcher",
            VillagerProfession::Leatherworker => "minecraft:leatherworker",
            VillagerProfession::Librarian => "minecraft:librarian",
            VillagerProfession::Mason => "minecraft:mason",
            VillagerProfession::None => "minecraft:none",
            VillagerProfession::Nitwit => "minecraft:nitwit",
            VillagerProfession::Shepherd => "minecraft:shepherd",
            VillagerProfession::Toolsmith => "minecraft:toolsmith",
            VillagerProfession::Weaponsmith => "minecraft:weaponsmith",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Some(match id {
            "minecraft:armorer" => VillagerProfession::Armorer,
            "minecraft:butcher" => VillagerProfession::Butcher,
            "minecraft:cartographer" => VillagerProfession::Cartographer,
            "minecraft:cleric" => VillagerProfession::Cleric,
            "minecraft:farmer" => VillagerProfession::Farmer,
            "minecraft:fisherman" => VillagerProfession::Fisherman,
            "minecraft:fletcher" => VillagerProfession::Fletcher,
            "minecraft:leatherworker" => VillagerProfession::Leatherworker,
            "minecraft:librarian" => VillagerProfession::Librarian,
            "minecraft:mason" => VillagerProfession::Mason,
            "minecraft:none" => VillagerProfession::None,
            "minecraft:nitwit" => VillagerProfession::Nitwit,
            "minecraft:shepherd" => VillagerProfession::Shepherd,
            "minecraft:toolsmith" => VillagerProfession::Toolsmith,
            "minecraft:weaponsmith" => VillagerProfession::Weaponsmith,
            _ => return None,
        })
    }

    /// All professions that have trade tables (everyone except none/nitwit).
    pub const WITH_TRADES: [VillagerProfession; 13] = [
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
        VillagerProfession::Shepherd,
        VillagerProfession::Toolsmith,
        VillagerProfession::Weaponsmith,
    ];
}

/// MC's `VillagerData` record: type + profession + level (1..=5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VillagerData {
    #[serde(rename = "type")]
    pub villager_type: VillagerType,
    pub profession: VillagerProfession,
    #[serde(default = "default_level")]
    pub level: i32,
}

fn default_level() -> i32 {
    1
}

impl VillagerData {
    /// MC: `MIN_VILLAGER_LEVEL = 1`, `MAX_VILLAGER_LEVEL = 5`.
    pub const MIN_LEVEL: i32 = 1;
    pub const MAX_LEVEL: i32 = 5;
    /// MC: `NEXT_LEVEL_XP_THRESHOLDS = {0, 10, 70, 150, 250}`.
    /// Level i needs `thresholds[i]` XP to advance to i+1:
    /// novice 0, apprentice 10, journeyman 70, expert 150, master 250.
    pub const NEXT_LEVEL_XP_THRESHOLDS: [i32; 5] = [0, 10, 70, 150, 250];

    pub fn new(villager_type: VillagerType, profession: VillagerProfession, level: i32) -> Self {
        VillagerData { villager_type, profession, level: level.max(1) }
    }

    pub fn with_level(&self, level: i32) -> VillagerData {
        VillagerData { level: level.max(1), ..self.clone() }
    }

    pub fn with_profession(&self, profession: VillagerProfession) -> VillagerData {
        VillagerData { profession, ..self.clone() }
    }

    /// MC's `canLevelUp(level)` — levels 1..=4 can advance.
    pub fn can_level_up(level: i32) -> bool {
        level >= 1 && level < 5
    }

    /// MC's `getMinXpPerLevel`.
    pub fn min_xp_per_level(level: i32) -> i32 {
        if Self::can_level_up(level) {
            Self::NEXT_LEVEL_XP_THRESHOLDS[(level - 1) as usize]
        } else {
            0
        }
    }

    /// MC's `getMaxXpPerLevel` — XP required to reach the next level.
    pub fn max_xp_per_level(level: i32) -> i32 {
        if Self::can_level_up(level) {
            Self::NEXT_LEVEL_XP_THRESHOLDS[level as usize]
        } else {
            0
        }
    }

    /// Human-readable level names (novice..master).
    pub fn level_name(level: i32) -> &'static str {
        match level {
            1 => "novice",
            2 => "apprentice",
            3 => "journeyman",
            4 => "expert",
            5 => "master",
            _ => "unknown",
        }
    }
}

// MC's villager daily schedule (data/minecraft/timeline/villager_schedule.json):
// idle 10, work 2000, meet 9000, idle 11000, rest 12000 (period 24000).
/// First tick of the work activity (restocking happens at the job-site POI
/// during this window — `WorkAtPoi` behavior).
pub const VILLAGER_WORK_START: i64 = 2000;
/// End of the work activity (`meet` starts).
pub const VILLAGER_WORK_END: i64 = 9000;
pub const VILLAGER_MEET_END: i64 = 11000;
pub const VILLAGER_REST_START: i64 = 12000;
pub const DAY_TICKS: i64 = 24000;

/// Whether `time_of_day` (game time % 24000) falls inside the work period.
pub fn is_work_period(time_of_day: i64) -> bool {
    let t = time_of_day.rem_euclid(DAY_TICKS);
    (VILLAGER_WORK_START..VILLAGER_WORK_END).contains(&t)
}

// ===========================================================================
// Enchantment data used by librarian / equipment trades
// ===========================================================================

/// One enchantment's trade-relevant data, transcribed from
/// `data/minecraft/enchantment/*.json` (max_level, weight) and
/// `tags/enchantment/{treasure,non_treasure}.json`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TradeableEnchantment {
    pub id: &'static str,
    pub max_level: i32,
    /// Registry weight — used by enchanting-table style weighted picks.
    pub weight: i32,
    /// Member of `minecraft:treasure` → also `#double_trade_price`.
    pub treasure: bool,
}

/// The `minecraft:tradeable` tag = `#non_treasure` + binding_curse,
/// vanishing_curse, frost_walker, mending. Used by `EnchantBookForEmeralds`.
pub const TRADEABLE_ENCHANTMENTS: &[TradeableEnchantment] = &[
    TradeableEnchantment { id: "minecraft:protection", max_level: 4, weight: 10, treasure: false },
    TradeableEnchantment { id: "minecraft:fire_protection", max_level: 4, weight: 5, treasure: false },
    TradeableEnchantment { id: "minecraft:feather_falling", max_level: 4, weight: 5, treasure: false },
    TradeableEnchantment { id: "minecraft:blast_protection", max_level: 4, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:projectile_protection", max_level: 4, weight: 5, treasure: false },
    TradeableEnchantment { id: "minecraft:respiration", max_level: 3, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:aqua_affinity", max_level: 1, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:thorns", max_level: 3, weight: 1, treasure: false },
    TradeableEnchantment { id: "minecraft:depth_strider", max_level: 3, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:sharpness", max_level: 5, weight: 10, treasure: false },
    TradeableEnchantment { id: "minecraft:smite", max_level: 5, weight: 5, treasure: false },
    TradeableEnchantment { id: "minecraft:bane_of_arthropods", max_level: 5, weight: 5, treasure: false },
    TradeableEnchantment { id: "minecraft:knockback", max_level: 2, weight: 5, treasure: false },
    TradeableEnchantment { id: "minecraft:fire_aspect", max_level: 2, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:looting", max_level: 3, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:sweeping_edge", max_level: 3, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:efficiency", max_level: 5, weight: 10, treasure: false },
    TradeableEnchantment { id: "minecraft:silk_touch", max_level: 1, weight: 1, treasure: false },
    TradeableEnchantment { id: "minecraft:unbreaking", max_level: 3, weight: 5, treasure: false },
    TradeableEnchantment { id: "minecraft:fortune", max_level: 3, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:power", max_level: 5, weight: 10, treasure: false },
    TradeableEnchantment { id: "minecraft:punch", max_level: 2, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:flame", max_level: 1, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:infinity", max_level: 1, weight: 1, treasure: false },
    TradeableEnchantment { id: "minecraft:luck_of_the_sea", max_level: 3, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:lure", max_level: 3, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:loyalty", max_level: 3, weight: 5, treasure: false },
    TradeableEnchantment { id: "minecraft:impaling", max_level: 5, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:riptide", max_level: 3, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:channeling", max_level: 1, weight: 1, treasure: false },
    TradeableEnchantment { id: "minecraft:multishot", max_level: 1, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:quick_charge", max_level: 3, weight: 5, treasure: false },
    TradeableEnchantment { id: "minecraft:piercing", max_level: 4, weight: 10, treasure: false },
    TradeableEnchantment { id: "minecraft:density", max_level: 5, weight: 5, treasure: false },
    TradeableEnchantment { id: "minecraft:breach", max_level: 4, weight: 2, treasure: false },
    TradeableEnchantment { id: "minecraft:lunge", max_level: 3, weight: 5, treasure: false },
    TradeableEnchantment { id: "minecraft:binding_curse", max_level: 1, weight: 1, treasure: true },
    TradeableEnchantment { id: "minecraft:vanishing_curse", max_level: 1, weight: 1, treasure: true },
    TradeableEnchantment { id: "minecraft:frost_walker", max_level: 2, weight: 2, treasure: true },
    TradeableEnchantment { id: "minecraft:mending", max_level: 1, weight: 2, treasure: true },
];

/// The `#on_traded_equipment` tag = `#non_treasure` (used by
/// `EnchantedItemForEmeralds`).
pub fn on_traded_equipment() -> &'static [TradeableEnchantment] {
    // All tradeable entries that are not treasure are exactly non_treasure.
    // (tradeable = non_treasure + 4 treasures, so filter them out.)
    &TRADEABLE_ENCHANTMENTS[..TRADEABLE_ENCHANTMENTS.len() - 4]
}

/// Potions that are brewable and have effects — the candidate pool for
/// `TippedArrowForItemsAndEmeralds` (MC filters `!getEffects().isEmpty()
/// && potionBrewing().isBrewablePotion(...)`).
pub const BREWABLE_POTIONS_WITH_EFFECTS: &[&str] = &[
    "minecraft:wind_charged",
    "minecraft:oozing",
    "minecraft:infested",
    "minecraft:weaving",
    "minecraft:night_vision",
    "minecraft:long_night_vision",
    "minecraft:invisibility",
    "minecraft:long_invisibility",
    "minecraft:fire_resistance",
    "minecraft:long_fire_resistance",
    "minecraft:leaping",
    "minecraft:long_leaping",
    "minecraft:strong_leaping",
    "minecraft:slowness",
    "minecraft:long_slowness",
    "minecraft:strong_slowness",
    "minecraft:turtle_master",
    "minecraft:long_turtle_master",
    "minecraft:strong_turtle_master",
    "minecraft:swiftness",
    "minecraft:long_swiftness",
    "minecraft:strong_swiftness",
    "minecraft:water_breathing",
    "minecraft:long_water_breathing",
    "minecraft:healing",
    "minecraft:strong_healing",
    "minecraft:harming",
    "minecraft:strong_harming",
    "minecraft:poison",
    "minecraft:long_poison",
    "minecraft:strong_poison",
    "minecraft:regeneration",
    "minecraft:long_regeneration",
    "minecraft:strong_regeneration",
    "minecraft:strength",
    "minecraft:long_strength",
    "minecraft:strong_strength",
    "minecraft:weakness",
    "minecraft:long_weakness",
    "minecraft:slow_falling",
    "minecraft:long_slow_falling",
];

fn potion_stack(potion: &str) -> ItemStack {
    let mut stack = ItemStack::new(ItemId::new("minecraft:potion"), 1);
    stack.components.set(
        ComponentType::PotionContents,
        ComponentValue::PotionContents(PotionContentsComponent {
            potion: Some(potion.to_string()),
            custom_color: None,
            custom_effects: Vec::new(),
        }),
    );
    stack
}

fn potion_cost(potion: &str) -> ItemCost {
    ItemCost::single(ItemId::new("minecraft:potion")).with_component(
        ComponentType::PotionContents,
        ComponentValue::PotionContents(PotionContentsComponent {
            potion: Some(potion.to_string()),
            custom_color: None,
            custom_effects: Vec::new(),
        }),
    )
}

// ===========================================================================
// Trade listings (MC `VillagerTrades.ItemListing` implementations)
// ===========================================================================

/// Dye texture colors (`DyeColor` 6th ctor arg) in DyeColor id order — used
/// by `DyedArmorForEmeralds` (`DyedItemColor.applyDyes`).
pub const DYE_TEXTURE_COLORS: [u32; 16] = [
    16777215, // white
    16738335, // orange
    16711935, // magenta
    10141901, // light_blue
    16776960, // yellow
    12582656, // lime
    16738740, // pink
    8421504,  // gray
    13882323, // light_gray
    65535,    // cyan
    10494192, // purple
    255,      // blue
    9127187,  // brown
    65280,    // green
    16711680, // red
    0,        // black
];

/// MC's `DyedItemColor.applyDyes` color blending for a list of dye indices.
pub fn blend_dye_colors(dyes: &[usize]) -> u32 {
    if dyes.is_empty() {
        return 0;
    }
    let mut r_sum: i32 = 0;
    let mut g_sum: i32 = 0;
    let mut b_sum: i32 = 0;
    let mut max_sum: i32 = 0;
    for &dye in dyes {
        let c = DYE_TEXTURE_COLORS[dye & 15];
        let r = ((c >> 16) & 0xFF) as i32;
        let g = ((c >> 8) & 0xFF) as i32;
        let b = (c & 0xFF) as i32;
        max_sum += r.max(g).max(b);
        r_sum += r;
        g_sum += g;
        b_sum += b;
    }
    let n = dyes.len() as i32;
    let mut r = r_sum / n;
    let mut g = g_sum / n;
    let mut b = b_sum / n;
    let f = max_sum as f32 / n as f32;
    let f1 = r.max(g).max(b) as f32;
    if f1 > 0.0 {
        r = (r as f32 * f / f1) as i32;
        g = (g as f32 * f / f1) as i32;
        b = (b as f32 * f / f1) as i32;
    }
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Items covered by `ItemTags.DYEABLE` that appear in trade tables.
fn is_dyeable(item: &str) -> bool {
    matches!(
        item,
        "minecraft:leather_helmet"
            | "minecraft:leather_chestplate"
            | "minecraft:leather_leggings"
            | "minecraft:leather_boots"
            | "minecraft:leather_horse_armor"
    )
}

/// MC's `EnchantmentHelper.enchantItem(random, stack, cost, registryAccess,
/// ON_TRADED_EQUIPMENT)` seam. The full enchanting-table algorithm lands with
/// the enchantment system (Phase 2.2); the default below performs the
/// weighted pick over `#on_traded_equipment` enchantments.
pub trait ItemEnchanter {
    fn enchant_traded_item(&self, item: &ItemId, enchant_cost: i32, rng: &mut JavaRandom)
        -> ItemStack;
}

/// Default: weighted random enchantment from `#on_traded_equipment`
/// (MC `WeightedRandom.getRandomItem` by enchantment weight), level 1.
pub struct DefaultTradeEnchanter;

impl ItemEnchanter for DefaultTradeEnchanter {
    fn enchant_traded_item(
        &self,
        item: &ItemId,
        _enchant_cost: i32,
        rng: &mut JavaRandom,
    ) -> ItemStack {
        let pool = on_traded_equipment();
        let weights: Vec<i32> = pool.iter().map(|e| e.weight).collect();
        let ench = pool[weighted_pick(rng, &weights)];
        let mut stack = ItemStack::new(item.clone(), 1);
        let mut map = HashMap::new();
        map.insert(ench.id.to_string(), 1);
        stack.components.set(
            ComponentType::Enchantments,
            ComponentValue::Enchantments(EnchantmentsComponent {
                enchantments: map,
                show_in_tooltip: true,
            }),
        );
        stack
    }
}

/// World-dependent hooks for offer generation (MC passes `ServerLevel`).
pub struct TradeContext<'a> {
    /// The villager's biome type (drives type-specific trades).
    pub villager_type: VillagerType,
    /// Enchantment hook for enchanted-item trades.
    pub enchanter: &'a dyn ItemEnchanter,
    /// `ServerLevel.findNearestMapStructure` seam: structure tag id →
    /// structure position. `None` (or a finder returning `None`) means the
    /// map listing yields no offer — MC's `TreasureMapForEmeralds` returns
    /// null in that case.
    pub structure_finder: Option<&'a dyn Fn(&str) -> Option<(i32, i32)>>,
}

static DEFAULT_ENCHANTER: DefaultTradeEnchanter = DefaultTradeEnchanter;

impl<'a> TradeContext<'a> {
    pub fn new(villager_type: VillagerType) -> Self {
        TradeContext { villager_type, enchanter: &DEFAULT_ENCHANTER, structure_finder: None }
    }
}

/// MC's `VillagerTrades.ItemListing` — one trade template.
#[derive(Debug, Clone)]
pub enum TradeListing {
    /// MC `EmeraldForItems` (player sells items for emeralds; mult is always
    /// 0.05 in the vanilla tables).
    EmeraldForItems {
        item: ItemCost,
        max_uses: i32,
        xp: i32,
        emerald_amount: i32,
    },
    /// MC `ItemsForEmeralds` (player buys items with emeralds).
    ItemsForEmeralds {
        item: ItemStack,
        emerald_cost: i32,
        max_uses: i32,
        xp: i32,
        price_multiplier: f32,
    },
    /// MC `ItemsAndEmeraldsToItems` (item + emeralds → item).
    ItemsAndEmeraldsToItems {
        from: ItemCost,
        emerald_cost: i32,
        to: ItemStack,
        max_uses: i32,
        xp: i32,
        price_multiplier: f32,
    },
    /// MC `EnchantedItemForEmeralds` (table-enchantment style: cost =
    /// 5 + rand(15), price = min(base + cost, 64)).
    EnchantedItemForEmeralds {
        item: ItemId,
        base_emerald_cost: i32,
        max_uses: i32,
        xp: i32,
        price_multiplier: f32,
    },
    /// MC `EnchantBookForEmeralds` (random tradeable enchantment book).
    EnchantBookForEmeralds {
        xp: i32,
        min_level: i32,
        max_level: i32,
    },
    /// MC `SuspiciousStewForEmerald`. NOTE: metavox-core's component system
    /// does not yet define `SUSPICIOUS_STEW_EFFECTS` (owned by the effects
    /// work stream), so the resulting stew carries no effect component; the
    /// effect/duration data is preserved here for the Phase 2.1 hookup.
    SuspiciousStewForEmerald {
        effect: &'static str,
        duration: i32,
        xp: i32,
    },
    /// MC `DyedArmorForEmeralds` (randomly dyed leather armor).
    DyedArmorForEmeralds {
        item: &'static str,
        value: i32,
        max_uses: i32,
        xp: i32,
    },
    /// MC `TippedArrowForItemsAndEmeralds` (random brewable potion).
    TippedArrowForItemsAndEmeralds {
        from_item: &'static str,
        from_count: i32,
        to_item: &'static str,
        to_count: i32,
        emerald_cost: i32,
        max_uses: i32,
        xp: i32,
    },
    /// MC `TreasureMapForEmeralds` (needs a world to locate the structure).
    TreasureMapForEmeralds {
        emerald_cost: i32,
        destination_tag: &'static str,
        display_name: &'static str,
        decoration_type: &'static str,
        max_uses: i32,
        xp: i32,
    },
    /// MC `EmeraldsForVillagerTypeItem` (villager-type specific boats).
    EmeraldsForVillagerTypeItem {
        cost: i32,
        max_uses: i32,
        xp: i32,
    },
    /// MC `TypeSpecificTrade.oneTradeInBiomes` — the inner listing is only
    /// offered to villagers of the listed types.
    TypeSpecific {
        listing: Box<TradeListing>,
        types: Vec<VillagerType>,
    },
}

impl TradeListing {
    /// MC's `ItemListing.getOffer` — may return `None` (MC returns null for
    /// type-mismatched or structure-not-found listings).
    pub fn get_offer(&self, ctx: &TradeContext, rng: &mut JavaRandom) -> Option<MerchantOffer> {
        match self {
            TradeListing::EmeraldForItems { item, max_uses, xp, emerald_amount } => {
                Some(MerchantOffer::single_cost(
                    item.clone(),
                    emerald_stack(*emerald_amount),
                    *max_uses,
                    *xp,
                    0.05,
                ))
            }
            TradeListing::ItemsForEmeralds { item, emerald_cost, max_uses, xp, price_multiplier } => {
                Some(MerchantOffer::single_cost(
                    emerald(*emerald_cost),
                    item.clone(),
                    *max_uses,
                    *xp,
                    *price_multiplier,
                ))
            }
            TradeListing::ItemsAndEmeraldsToItems {
                from,
                emerald_cost,
                to,
                max_uses,
                xp,
                price_multiplier,
            } => Some(MerchantOffer::new(
                emerald(*emerald_cost),
                Some(from.clone()),
                to.clone(),
                *max_uses,
                *xp,
                *price_multiplier,
            )),
            TradeListing::EnchantedItemForEmeralds {
                item,
                base_emerald_cost,
                max_uses,
                xp,
                price_multiplier,
            } => {
                // MC: `int i = 5 + randomsource.nextInt(15);` then enchant,
                // then `Math.min(baseEmeraldCost + i, 64)`.
                let cost = 5 + rng.next_int(15);
                let stack = ctx.enchanter.enchant_traded_item(item, cost, rng);
                let price = (base_emerald_cost + cost).min(64);
                Some(MerchantOffer::single_cost(
                    emerald(price),
                    stack,
                    *max_uses,
                    *xp,
                    *price_multiplier,
                ))
            }
            TradeListing::EnchantBookForEmeralds { xp, min_level, max_level } => {
                // MC: uniform pick from the tradeable tag
                // (`registry.getRandomElementOf(tag, random)` — uniform),
                // level uniform in [max(minLevel, lo), min(maxLevel, hi)].
                let ench = TRADEABLE_ENCHANTMENTS[rng.next_int(TRADEABLE_ENCHANTMENTS.len() as i32) as usize];
                let lo = 1.max(*min_level);
                let hi = ench.max_level.min(*max_level);
                let level = next_int_inclusive(rng, lo, hi);
                // MC: `2 + nextInt(5 + level * 10) + 3 * level`, doubled for
                // `#double_trade_price` (treasure), capped at 64.
                let mut price = 2 + rng.next_int(5 + level * 10) + 3 * level;
                if ench.treasure {
                    price *= 2;
                }
                if price > 64 {
                    price = 64;
                }
                let mut book = ItemStack::new(ItemId::new("minecraft:enchanted_book"), 1);
                let mut map = HashMap::new();
                map.insert(ench.id.to_string(), level);
                book.components.set(
                    ComponentType::StoredEnchantments,
                    ComponentValue::StoredEnchantments(EnchantmentsComponent {
                        enchantments: map,
                        show_in_tooltip: true,
                    }),
                );
                Some(MerchantOffer::new(
                    emerald(price),
                    Some(ItemCost::single(ItemId::new("minecraft:book"))),
                    book,
                    12,
                    *xp,
                    0.2,
                ))
            }
            TradeListing::SuspiciousStewForEmerald { effect: _, duration: _, xp } => {
                // See note on the variant: stew effect component pending.
                Some(MerchantOffer::single_cost(
                    emerald(1),
                    ItemStack::new(ItemId::new("minecraft:suspicious_stew"), 1),
                    12,
                    *xp,
                    0.05,
                ))
            }
            TradeListing::DyedArmorForEmeralds { item, value, max_uses, xp } => {
                let mut stack = ItemStack::new(ItemId::new(item), 1);
                if is_dyeable(item) {
                    // MC: 1 dye always, +1 with p > 0.7, +1 with p > 0.8.
                    let mut dyes = vec![rng.next_int(16) as usize];
                    if rng.next_float() > 0.7 {
                        dyes.push(rng.next_int(16) as usize);
                    }
                    if rng.next_float() > 0.8 {
                        dyes.push(rng.next_int(16) as usize);
                    }
                    stack.components.set(
                        ComponentType::DyedColor,
                        ComponentValue::DyedColor(DyedColorComponent {
                            rgb: blend_dye_colors(&dyes),
                            show_in_tooltip: true,
                        }),
                    );
                }
                Some(MerchantOffer::single_cost(emerald(*value), stack, *max_uses, *xp, 0.2))
            }
            TradeListing::TippedArrowForItemsAndEmeralds {
                from_item,
                from_count,
                to_item,
                to_count,
                emerald_cost,
                max_uses,
                xp,
            } => {
                // MC: uniform pick over brewable potions with effects.
                let potion = BREWABLE_POTIONS_WITH_EFFECTS
                    [rng.next_int(BREWABLE_POTIONS_WITH_EFFECTS.len() as i32) as usize];
                let mut arrow = ItemStack::new(ItemId::new(to_item), *to_count);
                arrow.components.set(
                    ComponentType::PotionContents,
                    ComponentValue::PotionContents(PotionContentsComponent {
                        potion: Some(potion.to_string()),
                        custom_color: None,
                        custom_effects: Vec::new(),
                    }),
                );
                Some(MerchantOffer::new(
                    emerald(*emerald_cost),
                    Some(ItemCost::new(ItemId::new(from_item), *from_count)),
                    arrow,
                    *max_uses,
                    *xp,
                    0.05,
                ))
            }
            TradeListing::TreasureMapForEmeralds {
                emerald_cost,
                destination_tag,
                display_name,
                decoration_type,
                max_uses,
                xp,
            } => {
                let pos = ctx
                    .structure_finder
                    .and_then(|finder| finder(destination_tag));
                let (x, z) = pos?;
                // MC builds an explorer map at the structure position with a
                // target decoration and a translated item name.
                let mut map = ItemStack::new(ItemId::new("minecraft:filled_map"), 1);
                let mut decorations = HashMap::new();
                decorations.insert(
                    "+".to_string(),
                    MapDecoration { decoration_type: decoration_type.to_string(), x: x as f64, z: z as f64, rotation: 0.0 },
                );
                map.components.set(
                    ComponentType::MapDecorations,
                    ComponentValue::MapDecorations(MapDecorationsComponent { decorations }),
                );
                map.components.set(
                    ComponentType::ItemName,
                    ComponentValue::Str(display_name.to_string()),
                );
                Some(MerchantOffer::new(
                    emerald(*emerald_cost),
                    Some(ItemCost::single(ItemId::new("minecraft:compass"))),
                    map,
                    *max_uses,
                    *xp,
                    0.2,
                ))
            }
            TradeListing::EmeraldsForVillagerTypeItem { cost, max_uses, xp } => {
                // MC: PLAINS→oak, TAIGA/SNOW→spruce, DESERT/JUNGLE→jungle,
                // SAVANNA→acacia, SWAMP→dark_oak.
                let boat = match ctx.villager_type {
                    VillagerType::Plains => "minecraft:oak_boat",
                    VillagerType::Taiga | VillagerType::Snow => "minecraft:spruce_boat",
                    VillagerType::Desert | VillagerType::Jungle => "minecraft:jungle_boat",
                    VillagerType::Savanna => "minecraft:acacia_boat",
                    VillagerType::Swamp => "minecraft:dark_oak_boat",
                };
                Some(MerchantOffer::single_cost(
                    ItemCost::new(ItemId::new(boat), *cost),
                    emerald_stack(1),
                    *max_uses,
                    *xp,
                    0.05,
                ))
            }
            TradeListing::TypeSpecific { listing, types } => {
                if types.contains(&ctx.villager_type) {
                    listing.get_offer(ctx, rng)
                } else {
                    None
                }
            }
        }
    }
}

// ===========================================================================
// Trade tables (MC `VillagerTrades.TRADES` / `WANDERING_TRADER_TRADES`)
// ===========================================================================
//
// MC 1.21.11 generates villager trades from CODE (the tables below), not
// from datapack JSON. The only trade-related data files in the vanilla pack
// are the experimental `trade_rebalance` datapack (EXPERIMENTAL_TRADES,
// gated behind the TRADE_REBALANCE feature flag — out of scope here) and
// enchantment tags (transcribed above).

// -- table construction helpers (argument order mirrors the Java ctors) --

/// `EmeraldForItems(item, count, maxUses, xp, emeralds)`.
fn efi(item: &str, count: i32, max_uses: i32, xp: i32, emeralds: i32) -> TradeListing {
    TradeListing::EmeraldForItems {
        item: ItemCost::new(ItemId::new(item), count),
        max_uses,
        xp,
        emerald_amount: emeralds,
    }
}

/// `ItemsForEmeralds(item, emeraldCost, resultCount, maxUses, xp)` with the
/// default 0.05 price multiplier.
fn ife(item: &str, emerald_cost: i32, result_count: i32, max_uses: i32, xp: i32) -> TradeListing {
    ife_m(item, emerald_cost, result_count, max_uses, xp, 0.05)
}

/// `ItemsForEmeralds` with an explicit price multiplier.
fn ife_m(
    item: &str,
    emerald_cost: i32,
    result_count: i32,
    max_uses: i32,
    xp: i32,
    price_multiplier: f32,
) -> TradeListing {
    TradeListing::ItemsForEmeralds {
        item: ItemStack::new(ItemId::new(item), result_count),
        emerald_cost,
        max_uses,
        xp,
        price_multiplier,
    }
}

/// `ItemsAndEmeraldsToItems(from, fromCount, emeraldCost, to, toCount,
/// maxUses, xp, priceMultiplier)`.
fn iae(
    from: &str,
    from_count: i32,
    emerald_cost: i32,
    to: &str,
    to_count: i32,
    max_uses: i32,
    xp: i32,
    price_multiplier: f32,
) -> TradeListing {
    TradeListing::ItemsAndEmeraldsToItems {
        from: ItemCost::new(ItemId::new(from), from_count),
        emerald_cost,
        to: ItemStack::new(ItemId::new(to), to_count),
        max_uses,
        xp,
        price_multiplier,
    }
}

/// `EnchantedItemForEmeralds(item, baseCost, maxUses, xp, mult)`.
fn eie(item: &str, base_emerald_cost: i32, max_uses: i32, xp: i32, price_multiplier: f32) -> TradeListing {
    TradeListing::EnchantedItemForEmeralds {
        item: ItemId::new(item),
        base_emerald_cost,
        max_uses,
        xp,
        price_multiplier,
    }
}

/// `EnchantBookForEmeralds(xp)` — full level range.
fn book(xp: i32) -> TradeListing {
    TradeListing::EnchantBookForEmeralds { xp, min_level: 0, max_level: i32::MAX }
}

fn stew(effect: &'static str, duration: i32) -> TradeListing {
    TradeListing::SuspiciousStewForEmerald { effect, duration, xp: 15 }
}

fn dyed(item: &'static str, value: i32, max_uses: i32, xp: i32) -> TradeListing {
    TradeListing::DyedArmorForEmeralds { item, value, max_uses, xp }
}

fn treasure_map(
    emerald_cost: i32,
    destination_tag: &'static str,
    display_name: &'static str,
    decoration_type: &'static str,
    max_uses: i32,
    xp: i32,
) -> TradeListing {
    TradeListing::TreasureMapForEmeralds {
        emerald_cost,
        destination_tag,
        display_name,
        decoration_type,
        max_uses,
        xp,
    }
}

/// `TypeSpecificTrade.oneTradeInBiomes(listing, types...)`.
fn type_specific(listing: TradeListing, types: &[VillagerType]) -> TradeListing {
    TradeListing::TypeSpecific { listing: Box::new(listing), types: types.to_vec() }
}

/// All seven villager types (MC `VillagerType` registry values), in registry
/// order. Useful for iterating every biome variant.
pub const ALL_TYPES: [VillagerType; 7] = [
    VillagerType::Desert,
    VillagerType::Jungle,
    VillagerType::Plains,
    VillagerType::Savanna,
    VillagerType::Snow,
    VillagerType::Swamp,
    VillagerType::Taiga,
];

fn build_villager_trades() -> BTreeMap<VillagerProfession, BTreeMap<i32, Vec<TradeListing>>> {
    let mut trades: BTreeMap<VillagerProfession, BTreeMap<i32, Vec<TradeListing>>> = BTreeMap::new();

    // ---- FARMER ----
    let mut farmer = BTreeMap::new();
    farmer.insert(1, vec![
        efi("minecraft:wheat", 20, 16, 2, 1),
        efi("minecraft:potato", 26, 16, 2, 1),
        efi("minecraft:carrot", 22, 16, 2, 1),
        efi("minecraft:beetroot", 15, 16, 2, 1),
        ife("minecraft:bread", 1, 6, 16, 1),
    ]);
    farmer.insert(2, vec![
        efi("minecraft:pumpkin", 6, 12, 10, 1),
        ife("minecraft:pumpkin_pie", 1, 4, 12, 5),
        ife("minecraft:apple", 1, 4, 16, 5),
    ]);
    farmer.insert(3, vec![
        ife("minecraft:cookie", 3, 18, 10, 1),
        efi("minecraft:melon", 4, 12, 20, 1),
    ]);
    farmer.insert(4, vec![
        ife("minecraft:cake", 1, 1, 12, 15),
        stew("minecraft:night_vision", 100),
        stew("minecraft:jump_boost", 160),
        stew("minecraft:weakness", 140),
        stew("minecraft:blindness", 120),
        stew("minecraft:poison", 280),
        stew("minecraft:saturation", 7),
    ]);
    farmer.insert(5, vec![
        ife("minecraft:golden_carrot", 3, 3, 12, 1),
        ife("minecraft:glistering_melon_slice", 4, 3, 12, 1),
    ]);
    trades.insert(VillagerProfession::Farmer, farmer);

    // ---- FISHERMAN ----
    let mut fisherman = BTreeMap::new();
    fisherman.insert(1, vec![
        efi("minecraft:string", 20, 16, 2, 1),
        efi("minecraft:coal", 10, 16, 2, 1),
        iae("minecraft:cod", 6, 1, "minecraft:cooked_cod", 6, 16, 1, 0.05),
        ife("minecraft:cod_bucket", 3, 1, 16, 1),
    ]);
    fisherman.insert(2, vec![
        efi("minecraft:cod", 15, 16, 10, 1),
        iae("minecraft:salmon", 6, 1, "minecraft:cooked_salmon", 6, 16, 5, 0.05),
        ife("minecraft:campfire", 2, 1, 12, 5),
    ]);
    fisherman.insert(3, vec![
        efi("minecraft:salmon", 13, 16, 20, 1),
        eie("minecraft:fishing_rod", 3, 3, 10, 0.2),
    ]);
    fisherman.insert(4, vec![efi("minecraft:tropical_fish", 6, 12, 30, 1)]);
    fisherman.insert(5, vec![
        efi("minecraft:pufferfish", 4, 12, 30, 1),
        TradeListing::EmeraldsForVillagerTypeItem { cost: 1, max_uses: 12, xp: 30 },
    ]);
    trades.insert(VillagerProfession::Fisherman, fisherman);

    // ---- SHEPHERD ----
    let mut shepherd = BTreeMap::new();
    shepherd.insert(1, vec![
        efi("minecraft:white_wool", 18, 16, 2, 1),
        efi("minecraft:brown_wool", 18, 16, 2, 1),
        efi("minecraft:black_wool", 18, 16, 2, 1),
        efi("minecraft:gray_wool", 18, 16, 2, 1),
        ife("minecraft:shears", 2, 1, 12, 1),
    ]);
    let mut l2: Vec<TradeListing> = vec![
        efi("minecraft:white_dye", 12, 16, 10, 1),
        efi("minecraft:gray_dye", 12, 16, 10, 1),
        efi("minecraft:black_dye", 12, 16, 10, 1),
        efi("minecraft:light_blue_dye", 12, 16, 10, 1),
        efi("minecraft:lime_dye", 12, 16, 10, 1),
    ];
    for color in [
        "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray",
        "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
    ] {
        l2.push(ife(&format!("minecraft:{color}_wool"), 1, 1, 16, 5));
    }
    for color in [
        "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray",
        "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
    ] {
        l2.push(ife(&format!("minecraft:{color}_carpet"), 1, 4, 16, 5));
    }
    shepherd.insert(2, l2);
    let mut l3: Vec<TradeListing> = vec![
        efi("minecraft:yellow_dye", 12, 16, 20, 1),
        efi("minecraft:light_gray_dye", 12, 16, 20, 1),
        efi("minecraft:orange_dye", 12, 16, 20, 1),
        efi("minecraft:red_dye", 12, 16, 20, 1),
        efi("minecraft:pink_dye", 12, 16, 20, 1),
    ];
    for color in [
        "white", "yellow", "red", "black", "blue", "brown", "cyan", "gray",
        "green", "light_blue", "light_gray", "lime", "magenta", "orange", "pink", "purple",
    ] {
        l3.push(ife(&format!("minecraft:{color}_bed"), 3, 1, 12, 10));
    }
    shepherd.insert(3, l3);
    let mut l4: Vec<TradeListing> = vec![
        efi("minecraft:brown_dye", 12, 16, 30, 1),
        efi("minecraft:purple_dye", 12, 16, 30, 1),
        efi("minecraft:blue_dye", 12, 16, 30, 1),
        efi("minecraft:green_dye", 12, 16, 30, 1),
        efi("minecraft:magenta_dye", 12, 16, 30, 1),
        efi("minecraft:cyan_dye", 12, 16, 30, 1),
    ];
    for color in [
        "white", "blue", "light_blue", "red", "pink", "green", "lime", "gray",
        "black", "purple", "magenta", "cyan", "brown", "yellow", "orange", "light_gray",
    ] {
        l4.push(ife(&format!("minecraft:{color}_banner"), 3, 1, 12, 15));
    }
    shepherd.insert(4, l4);
    shepherd.insert(5, vec![ife("minecraft:painting", 2, 3, 12, 1)]);
    trades.insert(VillagerProfession::Shepherd, shepherd);

    // ---- FLETCHER ----
    let mut fletcher = BTreeMap::new();
    fletcher.insert(1, vec![
        efi("minecraft:stick", 32, 16, 2, 1),
        ife("minecraft:arrow", 1, 16, 12, 1),
        iae("minecraft:gravel", 10, 1, "minecraft:flint", 10, 12, 1, 0.05),
    ]);
    fletcher.insert(2, vec![
        efi("minecraft:flint", 26, 12, 10, 1),
        ife("minecraft:bow", 2, 1, 12, 5),
    ]);
    fletcher.insert(3, vec![
        efi("minecraft:string", 14, 16, 20, 1),
        ife("minecraft:crossbow", 3, 1, 12, 10),
    ]);
    fletcher.insert(4, vec![
        efi("minecraft:feather", 24, 16, 30, 1),
        eie("minecraft:bow", 2, 3, 15, 0.05),
    ]);
    fletcher.insert(5, vec![
        efi("minecraft:tripwire_hook", 8, 12, 30, 1),
        eie("minecraft:crossbow", 3, 3, 15, 0.05),
        TradeListing::TippedArrowForItemsAndEmeralds {
            from_item: "minecraft:arrow",
            from_count: 5,
            to_item: "minecraft:tipped_arrow",
            to_count: 5,
            emerald_cost: 2,
            max_uses: 12,
            xp: 30,
        },
    ]);
    trades.insert(VillagerProfession::Fletcher, fletcher);

    // ---- LIBRARIAN ----
    let mut librarian = BTreeMap::new();
    librarian.insert(1, vec![
        efi("minecraft:paper", 24, 16, 2, 1),
        book(1),
        ife("minecraft:bookshelf", 9, 1, 12, 1),
    ]);
    librarian.insert(2, vec![
        efi("minecraft:book", 4, 12, 10, 1),
        book(5),
        ife("minecraft:lantern", 1, 1, 12, 5),
    ]);
    librarian.insert(3, vec![
        efi("minecraft:ink_sac", 5, 12, 20, 1),
        book(10),
        ife("minecraft:glass", 1, 4, 12, 10),
    ]);
    librarian.insert(4, vec![
        efi("minecraft:writable_book", 2, 12, 30, 1),
        book(15),
        ife("minecraft:clock", 5, 1, 12, 15),
        ife("minecraft:compass", 4, 1, 12, 15),
    ]);
    librarian.insert(5, vec![ife("minecraft:name_tag", 20, 1, 12, 30)]);
    trades.insert(VillagerProfession::Librarian, librarian);

    // ---- CARTOGRAPHER ----
    let mut cartographer = BTreeMap::new();
    cartographer.insert(1, vec![
        efi("minecraft:paper", 24, 12, 2, 1),
        ife_m("minecraft:map", 7, 1, 12, 1, 0.05),
    ]);
    cartographer.insert(2, vec![
        efi("minecraft:glass_pane", 11, 12, 10, 1),
        type_specific(
            treasure_map(8, "minecraft:on_taiga_village_maps", "filled_map.village_taiga", "minecraft:taiga_village", 12, 5),
            &[VillagerType::Swamp, VillagerType::Snow, VillagerType::Plains],
        ),
        type_specific(
            treasure_map(8, "minecraft:on_swamp_explorer_maps", "filled_map.explorer_swamp", "minecraft:swamp_hut", 12, 5),
            &[VillagerType::Taiga, VillagerType::Snow, VillagerType::Jungle],
        ),
        type_specific(
            treasure_map(8, "minecraft:on_snowy_village_maps", "filled_map.village_snowy", "minecraft:snowy_village", 12, 5),
            &[VillagerType::Taiga, VillagerType::Swamp],
        ),
        type_specific(
            treasure_map(8, "minecraft:on_savanna_village_maps", "filled_map.village_savanna", "minecraft:savanna_village", 12, 5),
            &[VillagerType::Plains, VillagerType::Jungle, VillagerType::Desert],
        ),
        type_specific(
            treasure_map(8, "minecraft:on_plains_village_maps", "filled_map.village_plains", "minecraft:plains_village", 12, 5),
            &[VillagerType::Taiga, VillagerType::Snow, VillagerType::Savanna, VillagerType::Desert],
        ),
        type_specific(
            treasure_map(8, "minecraft:on_jungle_explorer_maps", "filled_map.explorer_jungle", "minecraft:jungle_temple", 12, 5),
            &[VillagerType::Swamp, VillagerType::Savanna, VillagerType::Desert],
        ),
        type_specific(
            treasure_map(8, "minecraft:on_desert_village_maps", "filled_map.village_desert", "minecraft:desert_village", 12, 5),
            &[VillagerType::Savanna, VillagerType::Jungle],
        ),
    ]);
    cartographer.insert(3, vec![
        efi("minecraft:compass", 1, 12, 20, 1),
        treasure_map(13, "minecraft:on_ocean_explorer_maps", "filled_map.monument", "minecraft:ocean_monument", 12, 10),
        treasure_map(12, "minecraft:on_trial_chambers_maps", "filled_map.trial_chambers", "minecraft:trial_chambers", 12, 10),
    ]);
    let mut l4: Vec<TradeListing> = vec![ife_m("minecraft:item_frame", 7, 1, 12, 15, 0.05)];
    for (color, types) in [
        ("blue", &[VillagerType::Snow, VillagerType::Taiga][..]),
        ("white", &[VillagerType::Snow, VillagerType::Plains][..]),
        ("red", &[VillagerType::Snow, VillagerType::Savanna][..]),
        ("green", &[VillagerType::Desert, VillagerType::Savanna, VillagerType::Jungle][..]),
        ("lime", &[VillagerType::Desert, VillagerType::Taiga][..]),
        ("purple", &[VillagerType::Taiga, VillagerType::Swamp][..]),
        ("cyan", &[VillagerType::Desert, VillagerType::Snow][..]),
        ("yellow", &[VillagerType::Plains, VillagerType::Jungle][..]),
        ("orange", &[VillagerType::Savanna, VillagerType::Desert][..]),
        ("brown", &[VillagerType::Plains, VillagerType::Jungle][..]),
        ("magenta", &[VillagerType::Savanna][..]),
        ("light_blue", &[VillagerType::Snow, VillagerType::Swamp][..]),
        ("pink", &[VillagerType::Taiga, VillagerType::Plains][..]),
        ("gray", &[VillagerType::Desert][..]),
        ("black", &[VillagerType::Swamp][..]),
    ] {
        l4.push(type_specific(
            ife_m(&format!("minecraft:{color}_banner"), 2, 1, 12, 15, 0.05),
            types,
        ));
    }
    cartographer.insert(4, l4);
    cartographer.insert(5, vec![
        ife_m("minecraft:globe_banner_pattern", 8, 1, 12, 30, 0.05),
        treasure_map(14, "minecraft:on_woodland_explorer_maps", "filled_map.mansion", "minecraft:woodland_mansion", 12, 30),
    ]);
    trades.insert(VillagerProfession::Cartographer, cartographer);

    // ---- CLERIC ----
    let mut cleric = BTreeMap::new();
    cleric.insert(1, vec![
        efi("minecraft:rotten_flesh", 32, 16, 2, 1),
        ife("minecraft:redstone", 1, 2, 12, 1),
    ]);
    cleric.insert(2, vec![
        efi("minecraft:gold_ingot", 3, 12, 10, 1),
        ife("minecraft:lapis_lazuli", 1, 1, 12, 5),
    ]);
    cleric.insert(3, vec![
        efi("minecraft:rabbit_foot", 2, 12, 20, 1),
        ife("minecraft:glowstone", 4, 1, 12, 10),
    ]);
    cleric.insert(4, vec![
        efi("minecraft:turtle_scute", 4, 12, 30, 1),
        efi("minecraft:glass_bottle", 9, 12, 30, 1),
        ife("minecraft:ender_pearl", 5, 1, 12, 15),
    ]);
    cleric.insert(5, vec![
        efi("minecraft:nether_wart", 22, 12, 30, 1),
        ife("minecraft:experience_bottle", 3, 1, 12, 30),
    ]);
    trades.insert(VillagerProfession::Cleric, cleric);

    // ---- ARMORER ----
    let mut armorer = BTreeMap::new();
    armorer.insert(1, vec![
        efi("minecraft:coal", 15, 16, 2, 1),
        ife_m("minecraft:iron_leggings", 7, 1, 12, 1, 0.2),
        ife_m("minecraft:iron_boots", 4, 1, 12, 1, 0.2),
        ife_m("minecraft:iron_helmet", 5, 1, 12, 1, 0.2),
        ife_m("minecraft:iron_chestplate", 9, 1, 12, 1, 0.2),
    ]);
    armorer.insert(2, vec![
        efi("minecraft:iron_ingot", 4, 12, 10, 1),
        ife_m("minecraft:bell", 36, 1, 12, 5, 0.2),
        ife_m("minecraft:chainmail_boots", 1, 1, 12, 5, 0.2),
        ife_m("minecraft:chainmail_leggings", 3, 1, 12, 5, 0.2),
    ]);
    armorer.insert(3, vec![
        efi("minecraft:lava_bucket", 1, 12, 20, 1),
        efi("minecraft:diamond", 1, 12, 20, 1),
        ife_m("minecraft:chainmail_helmet", 1, 1, 12, 10, 0.2),
        ife_m("minecraft:chainmail_chestplate", 4, 1, 12, 10, 0.2),
        ife_m("minecraft:shield", 5, 1, 12, 10, 0.2),
    ]);
    armorer.insert(4, vec![
        eie("minecraft:diamond_leggings", 14, 3, 15, 0.2),
        eie("minecraft:diamond_boots", 8, 3, 15, 0.2),
    ]);
    armorer.insert(5, vec![
        eie("minecraft:diamond_helmet", 8, 3, 30, 0.2),
        eie("minecraft:diamond_chestplate", 16, 3, 30, 0.2),
    ]);
    trades.insert(VillagerProfession::Armorer, armorer);

    // ---- WEAPONSMITH ----
    let mut weaponsmith = BTreeMap::new();
    weaponsmith.insert(1, vec![
        efi("minecraft:coal", 15, 16, 2, 1),
        ife_m("minecraft:iron_axe", 3, 1, 12, 1, 0.2),
        eie("minecraft:iron_sword", 2, 3, 1, 0.05),
    ]);
    weaponsmith.insert(2, vec![
        efi("minecraft:iron_ingot", 4, 12, 10, 1),
        ife_m("minecraft:bell", 36, 1, 12, 5, 0.2),
    ]);
    weaponsmith.insert(3, vec![efi("minecraft:flint", 24, 12, 20, 1)]);
    weaponsmith.insert(4, vec![
        efi("minecraft:diamond", 1, 12, 30, 1),
        eie("minecraft:diamond_axe", 12, 3, 15, 0.2),
    ]);
    weaponsmith.insert(5, vec![eie("minecraft:diamond_sword", 8, 3, 30, 0.2)]);
    trades.insert(VillagerProfession::Weaponsmith, weaponsmith);

    // ---- TOOLSMITH ----
    let mut toolsmith = BTreeMap::new();
    toolsmith.insert(1, vec![
        efi("minecraft:coal", 15, 16, 2, 1),
        ife_m("minecraft:stone_axe", 1, 1, 12, 1, 0.2),
        ife_m("minecraft:stone_shovel", 1, 1, 12, 1, 0.2),
        ife_m("minecraft:stone_pickaxe", 1, 1, 12, 1, 0.2),
        ife_m("minecraft:stone_hoe", 1, 1, 12, 1, 0.2),
    ]);
    toolsmith.insert(2, vec![
        efi("minecraft:iron_ingot", 4, 12, 10, 1),
        ife_m("minecraft:bell", 36, 1, 12, 5, 0.2),
    ]);
    toolsmith.insert(3, vec![
        efi("minecraft:flint", 30, 12, 20, 1),
        eie("minecraft:iron_axe", 1, 3, 10, 0.2),
        eie("minecraft:iron_shovel", 2, 3, 10, 0.2),
        eie("minecraft:iron_pickaxe", 3, 3, 10, 0.2),
        ife_m("minecraft:diamond_hoe", 4, 1, 3, 10, 0.2),
    ]);
    toolsmith.insert(4, vec![
        efi("minecraft:diamond", 1, 12, 30, 1),
        eie("minecraft:diamond_axe", 12, 3, 15, 0.2),
        eie("minecraft:diamond_shovel", 5, 3, 15, 0.2),
    ]);
    toolsmith.insert(5, vec![eie("minecraft:diamond_pickaxe", 13, 3, 30, 0.2)]);
    trades.insert(VillagerProfession::Toolsmith, toolsmith);

    // ---- BUTCHER ----
    let mut butcher = BTreeMap::new();
    butcher.insert(1, vec![
        efi("minecraft:chicken", 14, 16, 2, 1),
        efi("minecraft:porkchop", 7, 16, 2, 1),
        efi("minecraft:rabbit", 4, 16, 2, 1),
        ife("minecraft:rabbit_stew", 1, 1, 12, 1),
    ]);
    butcher.insert(2, vec![
        efi("minecraft:coal", 15, 16, 2, 1),
        ife("minecraft:cooked_porkchop", 1, 5, 16, 5),
        ife("minecraft:cooked_chicken", 1, 8, 16, 5),
    ]);
    butcher.insert(3, vec![
        efi("minecraft:mutton", 7, 16, 20, 1),
        efi("minecraft:beef", 10, 16, 20, 1),
    ]);
    butcher.insert(4, vec![efi("minecraft:dried_kelp_block", 10, 12, 30, 1)]);
    butcher.insert(5, vec![efi("minecraft:sweet_berries", 10, 12, 30, 1)]);
    trades.insert(VillagerProfession::Butcher, butcher);

    // ---- LEATHERWORKER ----
    let mut leatherworker = BTreeMap::new();
    leatherworker.insert(1, vec![
        efi("minecraft:leather", 6, 16, 2, 1),
        dyed("minecraft:leather_leggings", 3, 12, 1),
        dyed("minecraft:leather_chestplate", 7, 12, 1),
    ]);
    leatherworker.insert(2, vec![
        efi("minecraft:flint", 26, 12, 10, 1),
        dyed("minecraft:leather_helmet", 5, 12, 5),
        dyed("minecraft:leather_boots", 4, 12, 5),
    ]);
    leatherworker.insert(3, vec![
        efi("minecraft:rabbit_hide", 9, 12, 20, 1),
        dyed("minecraft:leather_chestplate", 7, 12, 1),
    ]);
    leatherworker.insert(4, vec![
        efi("minecraft:turtle_scute", 4, 12, 30, 1),
        dyed("minecraft:leather_horse_armor", 6, 12, 15),
    ]);
    leatherworker.insert(5, vec![
        ife_m("minecraft:saddle", 6, 1, 12, 30, 0.2),
        dyed("minecraft:leather_helmet", 5, 12, 30),
    ]);
    trades.insert(VillagerProfession::Leatherworker, leatherworker);

    // ---- MASON ----
    let mut mason = BTreeMap::new();
    mason.insert(1, vec![
        efi("minecraft:clay_ball", 10, 16, 2, 1),
        ife("minecraft:brick", 1, 10, 16, 1),
    ]);
    mason.insert(2, vec![
        efi("minecraft:stone", 20, 16, 10, 1),
        ife("minecraft:chiseled_stone_bricks", 1, 4, 16, 5),
    ]);
    mason.insert(3, vec![
        efi("minecraft:granite", 16, 16, 20, 1),
        efi("minecraft:andesite", 16, 16, 20, 1),
        efi("minecraft:diorite", 16, 16, 20, 1),
        ife("minecraft:dripstone_block", 1, 4, 16, 10),
        ife("minecraft:polished_andesite", 1, 4, 16, 10),
        ife("minecraft:polished_diorite", 1, 4, 16, 10),
        ife("minecraft:polished_granite", 1, 4, 16, 10),
    ]);
    let mut l4: Vec<TradeListing> = vec![efi("minecraft:quartz", 12, 12, 30, 1)];
    for color in [
        "orange", "white", "blue", "light_blue", "gray", "light_gray", "black", "red",
        "pink", "magenta", "lime", "green", "cyan", "purple", "yellow", "brown",
    ] {
        l4.push(ife(&format!("minecraft:{color}_terracotta"), 1, 1, 12, 15));
    }
    for color in [
        "orange", "white", "blue", "light_blue", "gray", "light_gray", "black", "red",
        "pink", "magenta", "lime", "green", "cyan", "purple", "yellow", "brown",
    ] {
        l4.push(ife(&format!("minecraft:{color}_glazed_terracotta"), 1, 1, 12, 15));
    }
    mason.insert(4, l4);
    mason.insert(5, vec![
        ife("minecraft:quartz_pillar", 1, 1, 12, 30),
        ife("minecraft:quartz_block", 1, 1, 12, 30),
    ]);
    trades.insert(VillagerProfession::Mason, mason);

    trades
}

/// MC's `VillagerTrades.TRADES`: profession → level → listing pool.
/// Nitwit/none are absent, exactly as in MC.
pub static TRADES: LazyLock<BTreeMap<VillagerProfession, BTreeMap<i32, Vec<TradeListing>>>> =
    LazyLock::new(build_villager_trades);

/// Pool listing counts per profession/level, as in MC's tables (useful for
/// parity checks; does not affect selection).
pub fn listing_count(profession: VillagerProfession, level: i32) -> usize {
    TRADES
        .get(&profession)
        .and_then(|levels| levels.get(&level))
        .map(|listings| listings.len())
        .unwrap_or(0)
}

fn build_wandering_trader_trades() -> Vec<(Vec<TradeListing>, i32)> {
    // Pool 1: "give items for emeralds" (MC picks 2 of these 6).
    let pool1 = vec![
        TradeListing::EmeraldForItems { item: potion_cost("minecraft:water"), max_uses: 2, xp: 1, emerald_amount: 1 },
        efi("minecraft:water_bucket", 1, 2, 1, 2),
        efi("minecraft:milk_bucket", 1, 2, 1, 2),
        efi("minecraft:fermented_spider_eye", 1, 2, 1, 3),
        efi("minecraft:baked_potato", 4, 2, 1, 1),
        efi("minecraft:hay_block", 1, 2, 1, 1),
    ];

    // Pool 2: uncommon goods (MC picks 2 of these 15).
    let mut pool2: Vec<TradeListing> = vec![
        ife("minecraft:packed_ice", 1, 1, 6, 1),
        ife("minecraft:blue_ice", 6, 1, 6, 1),
        ife("minecraft:gunpowder", 1, 4, 2, 1),
        ife("minecraft:podzol", 3, 3, 6, 1),
    ];
    for wood in [
        "acacia", "birch", "dark_oak", "jungle", "oak", "spruce", "cherry", "mangrove", "pale_oak",
    ] {
        pool2.push(ife(&format!("minecraft:{wood}_log"), 1, 8, 4, 1));
    }
    pool2.push(eie("minecraft:iron_pickaxe", 1, 1, 1, 0.2));
    pool2.push(TradeListing::ItemsForEmeralds {
        item: potion_stack("minecraft:long_invisibility"),
        emerald_cost: 5,
        max_uses: 1,
        xp: 1,
        price_multiplier: 0.05,
    });

    // Pool 3: the big nature/sapling/dye pool (MC picks 5 of these).
    let mut pool3: Vec<TradeListing> = Vec::new();
    let simple: &[(&str, i32, i32, i32)] = &[
        ("minecraft:tropical_fish_bucket", 3, 1, 4),
        ("minecraft:pufferfish_bucket", 3, 1, 4),
        ("minecraft:sea_pickle", 2, 1, 5),
        ("minecraft:slime_ball", 4, 1, 5),
        ("minecraft:glowstone", 2, 1, 5),
        ("minecraft:nautilus_shell", 5, 1, 5),
        ("minecraft:fern", 1, 1, 12),
        ("minecraft:sugar_cane", 1, 1, 8),
        ("minecraft:pumpkin", 1, 1, 4),
        ("minecraft:kelp", 3, 1, 12),
        ("minecraft:cactus", 3, 1, 8),
        ("minecraft:dandelion", 1, 1, 12),
        ("minecraft:poppy", 1, 1, 12),
        ("minecraft:blue_orchid", 1, 1, 8),
        ("minecraft:allium", 1, 1, 12),
        ("minecraft:azure_bluet", 1, 1, 12),
        ("minecraft:red_tulip", 1, 1, 12),
        ("minecraft:orange_tulip", 1, 1, 12),
        ("minecraft:white_tulip", 1, 1, 12),
        ("minecraft:pink_tulip", 1, 1, 12),
        ("minecraft:oxeye_daisy", 1, 1, 12),
        ("minecraft:cornflower", 1, 1, 12),
        ("minecraft:lily_of_the_valley", 1, 1, 7),
        ("minecraft:open_eyeblossom", 1, 1, 7),
        ("minecraft:wheat_seeds", 1, 1, 12),
        ("minecraft:beetroot_seeds", 1, 1, 12),
        ("minecraft:pumpkin_seeds", 1, 1, 12),
        ("minecraft:melon_seeds", 1, 1, 12),
    ];
    for (item, cost, count, max_uses) in simple {
        pool3.push(ife(item, *cost, *count, *max_uses, 1));
    }
    for wood in [
        "acacia", "birch", "dark_oak", "jungle", "oak", "spruce", "cherry", "pale_oak",
    ] {
        pool3.push(ife(&format!("minecraft:{wood}_sapling"), 5, 1, 8, 1));
    }
    pool3.push(ife("minecraft:mangrove_propagule", 5, 1, 8, 1));
    for dye in [
        "red", "white", "blue", "pink", "black", "green", "light_gray", "magenta",
        "yellow", "gray", "purple", "light_blue", "lime", "orange", "brown", "cyan",
    ] {
        pool3.push(ife(&format!("minecraft:{dye}_dye"), 1, 3, 12, 1));
    }
    for coral in ["brain", "bubble", "fire", "horn", "tube"] {
        pool3.push(ife(&format!("minecraft:{coral}_coral_block"), 3, 1, 8, 1));
    }
    for (item, cost, count, max_uses) in [
        ("minecraft:vine", 1, 3, 4),
        ("minecraft:pale_hanging_moss", 1, 3, 4),
        ("minecraft:brown_mushroom", 1, 3, 4),
        ("minecraft:red_mushroom", 1, 3, 4),
        ("minecraft:lily_pad", 1, 5, 2),
        ("minecraft:small_dripleaf", 1, 2, 5),
        ("minecraft:sand", 1, 8, 8),
        ("minecraft:red_sand", 1, 4, 6),
        ("minecraft:pointed_dripstone", 1, 2, 5),
        ("minecraft:rooted_dirt", 1, 2, 5),
        ("minecraft:moss_block", 1, 2, 5),
        ("minecraft:pale_moss_block", 1, 2, 5),
        ("minecraft:wildflowers", 1, 1, 12),
        ("minecraft:dry_tall_grass", 1, 1, 12),
        ("minecraft:firefly_bush", 3, 1, 12),
    ] {
        pool3.push(ife(item, cost, count, max_uses, 1));
    }

    vec![(pool1, 2), (pool2, 2), (pool3, 5)]
}

/// MC's `VillagerTrades.WANDERING_TRADER_TRADES`: (pool, count) pairs.
/// The wandering trader gets 2 from pool 1 + 2 from pool 2 + 5 from pool 3.
pub static WANDERING_TRADER_TRADES: LazyLock<Vec<(Vec<TradeListing>, i32)>> =
    LazyLock::new(build_wandering_trader_trades);

// ===========================================================================
// Offer generation (MC `Villager.updateTrades` / `WanderingTrader.updateTrades`)
// ===========================================================================

/// MC: `Villager.TRADES_PER_LEVEL = 2`.
pub const TRADES_PER_LEVEL: i32 = 2;

/// MC's `AbstractVillager.addOffersFromItemListings`: shuffle-pick `count`
/// listings; a listing that yields null (type mismatch, missing structure)
/// does not count against the quota.
pub fn add_offers_from_item_listings(
    offers: &mut Vec<MerchantOffer>,
    listings: &[TradeListing],
    count: i32,
    ctx: &TradeContext,
    rng: &mut JavaRandom,
) {
    let mut pool: Vec<usize> = (0..listings.len()).collect();
    let mut added = 0;
    while added < count && !pool.is_empty() {
        let pick = rng.next_int(pool.len() as i32) as usize;
        let listing = &listings[pool.remove(pick)];
        if let Some(offer) = listing.get_offer(ctx, rng) {
            offers.push(offer);
            added += 1;
        }
    }
}

/// MC's `Villager.updateTrades`: add `TRADES_PER_LEVEL` offers for the
/// villager's current level. (EXPERIMENTAL_TRADES behind the TRADE_REBALANCE
/// feature flag is intentionally not replicated.)
pub fn update_trades(
    offers: &mut Vec<MerchantOffer>,
    profession: VillagerProfession,
    level: i32,
    ctx: &TradeContext,
    rng: &mut JavaRandom,
) {
    let Some(levels) = TRADES.get(&profession) else { return };
    let Some(listings) = levels.get(&level) else { return };
    add_offers_from_item_listings(offers, listings, TRADES_PER_LEVEL, ctx, rng);
}

/// MC's `WanderingTrader.updateTrades`: iterate the (pool, count) pairs.
pub fn generate_wandering_trader_offers(ctx: &TradeContext, rng: &mut JavaRandom) -> Vec<MerchantOffer> {
    let mut offers = Vec::new();
    for (pool, count) in WANDERING_TRADER_TRADES.iter() {
        add_offers_from_item_listings(&mut offers, pool, *count, ctx, rng);
    }
    offers
}

// ===========================================================================
// Merchant container / performing a trade
// (MC `MerchantContainer.updateSellItem`, `MerchantOffers.getRecipeFor`,
//  `MerchantResultSlot.onTake`)
// ===========================================================================

/// MC's `MerchantContainer.updateSellItem` active-offer resolution.
/// Returns the index of the offer that matches the two payment slots
/// (slot order is tried both ways, exactly like MC).
pub fn find_active_offer(
    offers: &[MerchantOffer],
    slot_a: &ItemStack,
    slot_b: &ItemStack,
    selection_hint: i32,
) -> Option<usize> {
    // MC: if slot 0 is empty, slot 1 becomes the primary input.
    let (a, b) = if slot_a.is_empty() { (slot_b.clone(), ItemStack::empty()) } else { (slot_a.clone(), slot_b.clone()) };
    if a.is_empty() {
        return None;
    }
    let mut found = get_recipe_for(offers, &a, &b, selection_hint);
    if found.map_or(true, |i| offers[i].is_out_of_stock()) {
        let swapped = get_recipe_for(offers, &b, &a, selection_hint);
        if swapped.is_some() {
            found = swapped;
        }
    }
    found.filter(|&i| !offers[i].is_out_of_stock())
}

/// Outcome of a successful trade (MC `MerchantResultSlot.onTake` +
/// `Merchant.notifyTrade`).
#[derive(Debug, Clone, PartialEq)]
pub struct TradeOutcome {
    /// Copy of the result stack the player receives (`offer.assemble()`).
    pub result: ItemStack,
    /// XP awarded to the merchant (`MerchantMenu` adds `offer.getXp()` to
    /// the villager XP; the XP *orb* amount is computed by the entity).
    pub merchant_xp: i32,
}

/// Execute one trade against the two payment stacks, in place.
/// Mirrors `MerchantResultSlot.onTake`: try `take(a, b)`, then `take(b, a)`;
/// on success the offer's use counter increments.
pub fn perform_trade(
    offer: &mut MerchantOffer,
    payment_a: &mut ItemStack,
    payment_b: &mut ItemStack,
) -> Option<TradeOutcome> {
    if offer.take(payment_a, payment_b) || offer.take(payment_b, payment_a) {
        offer.increase_uses();
        Some(TradeOutcome { result: offer.assemble(), merchant_xp: offer.xp })
    } else {
        None
    }
}

// ===========================================================================
// Villager trade lifecycle (MC `Villager`)
// ===========================================================================

/// MC restock constants (from `Villager`).
/// Second restock needs `gameTime > lastRestockGameTime + 2400`.
pub const RESTOCK_COOLDOWN_TICKS: i64 = 2400;
/// Daily restock counter resets `12000` ticks after the last restock
/// (or on a new day).
pub const RESTOCK_RESET_TICKS: i64 = 12000;
/// MC: `allowedToRestock` permits at most 2 restocks per day.
pub const MAX_RESTOCKS_PER_DAY: i32 = 2;
/// MC: level-up triggers `updateMerchantTimer = 40`.
pub const LEVEL_UP_TIMER_TICKS: i32 = 40;

/// Result of `Villager.rewardTradeXp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TradeReward {
    /// Value of the XP orb spawned (0 if the offer does not reward XP).
    pub orb_xp: i32,
    /// True when this trade queued a profession level increase.
    pub level_up_pending: bool,
}

/// The server-side trading state of one villager: everything MC's `Villager`
/// persists (`Xp`, `LastRestock`, `RestocksToday`, `VillagerData`, `Offers`)
/// plus the level-up timer. Entity integration (Phase 3) wraps this.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VillagerTrader {
    pub data: VillagerData,
    #[serde(rename = "Offers", default)]
    pub offers: Vec<MerchantOffer>,
    #[serde(rename = "Xp", default)]
    pub villager_xp: i32,
    #[serde(rename = "LastRestock", default)]
    pub last_restock_game_time: i64,
    #[serde(rename = "RestocksToday", default)]
    pub restocks_today: i32,
    #[serde(skip, default)]
    pub last_restock_check_day: i64,
    #[serde(skip, default)]
    pub update_merchant_timer: i32,
    #[serde(skip, default)]
    pub increase_profession_level_on_update: bool,
    #[serde(rename = "FoodLevel", default)]
    pub food_level: i32,
}

impl VillagerTrader {
    pub fn new(data: VillagerData) -> Self {
        VillagerTrader {
            data,
            offers: Vec::new(),
            villager_xp: 0,
            last_restock_game_time: 0,
            restocks_today: 0,
            last_restock_check_day: 0,
            update_merchant_timer: 0,
            increase_profession_level_on_update: false,
            food_level: 0,
        }
    }

    /// Initial offer generation for the current level (MC calls
    /// `updateTrades` lazily from `getOffers`).
    pub fn generate_offers(&mut self, ctx: &TradeContext, rng: &mut JavaRandom) {
        update_trades(&mut self.offers, self.data.profession, self.data.level, ctx, rng);
    }

    /// MC's `Villager.shouldIncreaseLevel`.
    pub fn should_increase_level(&self) -> bool {
        VillagerData::can_level_up(self.data.level)
            && self.villager_xp >= VillagerData::max_xp_per_level(self.data.level)
    }

    /// MC's `Villager.rewardTradeXp` + `AbstractVillager.notifyTrade`.
    /// `offer_index` must refer to `self.offers`.
    pub fn notify_trade(&mut self, offer_index: usize, rng: &mut JavaRandom) -> TradeReward {
        let offer = &mut self.offers[offer_index];
        offer.increase_uses();
        // MC: `int i = 3 + this.random.nextInt(4);`
        let mut orb_xp = 3 + rng.next_int(4);
        self.villager_xp += offer.xp;
        let reward_exp = offer.reward_exp;
        let level_up_pending = self.should_increase_level();
        if level_up_pending {
            self.update_merchant_timer = LEVEL_UP_TIMER_TICKS;
            self.increase_profession_level_on_update = true;
            orb_xp += 5;
        }
        TradeReward { orb_xp: if reward_exp { orb_xp } else { 0 }, level_up_pending }
    }

    /// MC's `Villager.customServerAiStep` timer handling: when the timer
    /// runs out, the pending level increase applies and new offers unlock.
    /// Returns true if a level-up happened this tick.
    pub fn tick_ai(&mut self, is_trading: bool, ctx: &TradeContext, rng: &mut JavaRandom) -> bool {
        if !is_trading && self.update_merchant_timer > 0 {
            self.update_merchant_timer -= 1;
            if self.update_merchant_timer <= 0 {
                if self.increase_profession_level_on_update {
                    self.increase_profession_level_on_update = false;
                    self.increase_merchant_career(ctx, rng);
                    return true;
                }
            }
        }
        false
    }

    /// MC's `Villager.increaseMerchantCareer`: level + 1, then unlock offers.
    pub fn increase_merchant_career(&mut self, ctx: &TradeContext, rng: &mut JavaRandom) {
        self.data = self.data.with_level(self.data.level + 1);
        update_trades(&mut self.offers, self.data.profession, self.data.level, ctx, rng);
    }

    /// MC's `Villager.needsToRestock` — any offer has been used.
    pub fn needs_to_restock(&self) -> bool {
        self.offers.iter().any(MerchantOffer::needs_restock)
    }

    /// MC's `Villager.allowedToRestock`.
    pub fn allowed_to_restock(&self, game_time: i64) -> bool {
        self.restocks_today == 0
            || (self.restocks_today < MAX_RESTOCKS_PER_DAY
                && game_time > self.last_restock_game_time + RESTOCK_COOLDOWN_TICKS)
    }

    /// MC's `Villager.shouldRestock`: roll the daily counter over when due,
    /// then check the restock budget and need.
    pub fn should_restock(&mut self, game_time: i64, day_count: i64) -> bool {
        let reset_at = self.last_restock_game_time + RESTOCK_RESET_TICKS;
        let mut rollover = game_time > reset_at;
        rollover |= self.last_restock_check_day > 0 && day_count > self.last_restock_check_day;
        self.last_restock_check_day = day_count;
        if rollover {
            self.last_restock_game_time = game_time;
            // MC: `resetNumberOfRestocks` → `catchUpDemand(); count = 0`.
            self.catch_up_demand();
            self.restocks_today = 0;
        }
        self.allowed_to_restock(game_time) && self.needs_to_restock()
    }

    /// MC's `Villager.restock` (called from `WorkAtPoi` when
    /// `shouldRestock`): refresh demand, reset all uses, bump the counter.
    pub fn restock(&mut self, game_time: i64) {
        self.update_demand();
        for offer in &mut self.offers {
            offer.reset_uses();
        }
        self.last_restock_game_time = game_time;
        self.restocks_today += 1;
    }

    /// MC's `Villager.updateDemand` — per-offer demand refresh.
    pub fn update_demand(&mut self) {
        for offer in &mut self.offers {
            offer.update_demand();
        }
    }

    /// MC's `Villager.catchUpDemand`: apply missed restocks' demand updates
    /// (a villager that was not worked at still drifts demand twice a day).
    pub fn catch_up_demand(&mut self) {
        let missed = MAX_RESTOCKS_PER_DAY - self.restocks_today;
        if missed > 0 {
            for offer in &mut self.offers {
                offer.reset_uses();
            }
        }
        for _ in 0..missed {
            self.update_demand();
        }
    }

    /// MC's `Villager.updateSpecialPrices`: reputation discounts plus Hero
    /// of the Village. Applied when trading starts; cleared on stop.
    pub fn update_special_prices(&mut self, reputation: i32, hero_of_the_village_amplifier: Option<i32>) {
        if reputation != 0 {
            for offer in &mut self.offers {
                let discount = -((reputation as f32 * offer.price_multiplier).floor() as i32);
                offer.add_to_special_price_diff(discount);
            }
        }
        if let Some(amplifier) = hero_of_the_village_amplifier {
            let fraction = 0.3 + 0.0625 * amplifier as f32;
            for offer in &mut self.offers {
                let base_count = offer.base_cost_a_stack().count;
                let discount = (fraction * base_count as f32).floor() as i32;
                offer.add_to_special_price_diff(-discount.max(1));
            }
        }
    }

    /// MC's `Villager.resetSpecialPrices` (on `stopTrading`).
    pub fn reset_special_prices(&mut self) {
        for offer in &mut self.offers {
            offer.reset_special_price_diff();
        }
    }

    /// Perform trade `offer_index` against the payment stacks (see
    /// [`perform_trade`]), then apply `notify_trade`.
    pub fn trade(
        &mut self,
        offer_index: usize,
        payment_a: &mut ItemStack,
        payment_b: &mut ItemStack,
        rng: &mut JavaRandom,
    ) -> Option<TradeReward> {
        let offer = &mut self.offers[offer_index];
        if offer.take(payment_a, payment_b) || offer.take(payment_b, payment_a) {
            // MC: MerchantResultSlot.onTake → merchant.notifyTrade(offer).
            // `take` already shrank the stacks; emulate notifyTrade inline
            // without double-incrementing: `increase_uses` happens once.
            offer.increase_uses();
            let mut orb_xp = 3 + rng.next_int(4);
            self.villager_xp += offer.xp;
            let reward_exp = offer.reward_exp;
            let level_up_pending = self.should_increase_level();
            if level_up_pending {
                self.update_merchant_timer = LEVEL_UP_TIMER_TICKS;
                self.increase_profession_level_on_update = true;
                orb_xp += 5;
            }
            Some(TradeReward { orb_xp: if reward_exp { orb_xp } else { 0 }, level_up_pending })
        } else {
            None
        }
    }

    /// NBT-like serialization mirroring MC's `addAdditionalSaveData`
    /// (`VillagerData`, `Xp`, `LastRestock`, `RestocksToday`,
    /// `Offers.Recipes`).
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "VillagerData": {
                "type": self.data.villager_type.id(),
                "profession": self.data.profession.id(),
                "level": self.data.level,
            },
            "FoodLevel": self.food_level,
            "Xp": self.villager_xp,
            "LastRestock": self.last_restock_game_time,
            "RestocksToday": self.restocks_today,
            "Offers": { "Recipes": self.offers.iter().map(MerchantOffer::to_json).collect::<Vec<_>>() },
        })
    }

    pub fn from_json(value: &serde_json::Value) -> Option<Self> {
        let data_value = value.get("VillagerData")?;
        let data = VillagerData::new(
            VillagerType::from_id(data_value.get("type")?.as_str()?)?,
            VillagerProfession::from_id(data_value.get("profession")?.as_str()?)?,
            data_value.get("level").and_then(|v| v.as_i64()).unwrap_or(1) as i32,
        );
        let mut trader = VillagerTrader::new(data);
        trader.food_level = value.get("FoodLevel").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        trader.villager_xp = value.get("Xp").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        trader.last_restock_game_time =
            value.get("LastRestock").and_then(|v| v.as_i64()).unwrap_or(0);
        trader.restocks_today =
            value.get("RestocksToday").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        if let Some(recipes) = value.get("Offers").and_then(|o| o.get("Recipes")).and_then(|r| r.as_array()) {
            trader.offers = recipes.iter().filter_map(MerchantOffer::from_json).collect();
        }
        Some(trader)
    }
}

/// Wandering-trader XP reward (MC `WanderingTrader.rewardTradeXp`): no
/// villager XP, just an orb of 3 + rand(4) when the offer rewards XP.
pub fn wandering_trader_reward(offer: &MerchantOffer, rng: &mut JavaRandom) -> i32 {
    if offer.reward_exp {
        3 + rng.next_int(4)
    } else {
        0
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx_plains() -> TradeContext<'static> {
        TradeContext::new(VillagerType::Plains)
    }

    // ---------------- JavaRandom ----------------

    #[test]
    fn java_random_matches_java_sequence() {
        let mut rng = JavaRandom::new(0);
        // The canonical java.util.Random(0) first outputs.
        assert_eq!(rng.next_i32(), -1155484576);
        assert_eq!(rng.next_i32(), -723955400);
    }

    #[test]
    fn java_random_bounded_within_range_and_deterministic() {
        let mut a = JavaRandom::new(42);
        let mut b = JavaRandom::new(42);
        for _ in 0..1000 {
            let v = a.next_int(16);
            assert!((0..16).contains(&v));
            assert_eq!(v, b.next_int(16));
            let f = a.next_float();
            assert!((0.0..1.0).contains(&f));
            // Keep the streams aligned: same call sequence on both.
            assert_eq!(f, b.next_float());
        }
    }

    // ---------------- MerchantOffer price math ----------------

    fn offer_with(base_count: i32, multiplier: f32, demand: i32, special: i32) -> MerchantOffer {
        MerchantOffer {
            base_cost_a: ItemCost::new(ItemId::new("minecraft:emerald"), base_count),
            cost_b: None,
            result: ItemStack::new(ItemId::new("minecraft:bread"), 1),
            uses: 0,
            max_uses: 12,
            reward_exp: true,
            special_price_diff: special,
            demand,
            price_multiplier: multiplier,
            xp: 1,
        }
    }

    #[test]
    fn modified_cost_base_only() {
        let offer = offer_with(1, 0.05, 0, 0);
        assert_eq!(offer.cost_a().count, 1);
    }

    #[test]
    fn modified_cost_demand_adds_floor_of_count_times_demand_times_multiplier() {
        // floor(1 * 5 * 0.2) = 1 → 1 + 1 = 2
        let offer = offer_with(1, 0.2, 5, 0);
        assert_eq!(offer.cost_a().count, 2);
        // floor(3 * 1 * 0.05) = floor(0.15) = 0 → unchanged
        let offer = offer_with(3, 0.05, 1, 0);
        assert_eq!(offer.cost_a().count, 3);
    }

    #[test]
    fn modified_cost_special_price_diff_discount() {
        // Farmer wheat-buy style: base 20, discount -5 → 15.
        let mut offer = offer_with(20, 0.05, 0, 0);
        offer.base_cost_a = ItemCost::new(ItemId::new("minecraft:wheat"), 20);
        offer.special_price_diff = -5;
        assert_eq!(offer.cost_a().count, 15);
    }

    #[test]
    fn modified_cost_clamps_to_bounds() {
        // Clamp low: discount below 1 → 1.
        let offer = offer_with(1, 0.05, 0, -10);
        assert_eq!(offer.cost_a().count, 1);
        // Clamp high: demand inflation beyond max stack size → 64.
        let offer = offer_with(64, 0.2, 10, 0);
        assert_eq!(offer.cost_a().count, 64);
    }

    #[test]
    fn satisfied_by_checks_counts_and_second_cost() {
        let offer = MerchantOffer::single_cost(
            emerald(1),
            ItemStack::new(ItemId::new("minecraft:bread"), 6),
            16,
            1,
            0.05,
        );
        let pay = emerald_stack(3);
        assert!(offer.satisfied_by(&pay, &ItemStack::empty()));
        // Not enough payment.
        let too_few = emerald_stack(0);
        assert!(!offer.satisfied_by(&too_few, &ItemStack::empty()));
        // Second stack must be empty when there is no cost B.
        let junk = ItemStack::new(ItemId::new("minecraft:dirt"), 1);
        assert!(!offer.satisfied_by(&pay, &junk));
        // Wrong item.
        assert!(!offer.satisfied_by(&junk, &ItemStack::empty()));
    }

    #[test]
    fn satisfied_by_two_costs() {
        let offer = MerchantOffer::new(
            emerald(1),
            Some(ItemCost::new(ItemId::new("minecraft:cod"), 6)),
            ItemStack::new(ItemId::new("minecraft:cooked_cod"), 6),
            16,
            1,
            0.05,
        );
        let emeralds = emerald_stack(1);
        let cod = ItemStack::new(ItemId::new("minecraft:cod"), 6);
        assert!(offer.satisfied_by(&emeralds, &cod));
        // Missing cost B.
        assert!(!offer.satisfied_by(&emeralds, &ItemStack::empty()));
        // Not enough cod.
        let cod5 = ItemStack::new(ItemId::new("minecraft:cod"), 5);
        assert!(!offer.satisfied_by(&emeralds, &cod5));
    }

    #[test]
    fn take_shrinks_both_stacks() {
        let offer = MerchantOffer::new(
            emerald(2),
            Some(ItemCost::new(ItemId::new("minecraft:arrow"), 5)),
            ItemStack::new(ItemId::new("minecraft:tipped_arrow"), 5),
            12,
            30,
            0.05,
        );
        let mut emeralds = emerald_stack(5);
        let mut arrows = ItemStack::new(ItemId::new("minecraft:arrow"), 7);
        assert!(offer.take(&mut emeralds, &mut arrows));
        assert_eq!(emergent_count(&emeralds), 3);
        assert_eq!(arrows.count, 2);
        assert_eq!(offer.uses, 0); // take does not increment; notifyTrade does
    }

    fn emergent_count(stack: &ItemStack) -> i32 {
        stack.count
    }

    #[test]
    fn update_demand_formula() {
        // demand += uses - (maxUses - uses): 3 used of 4 → +2
        let mut offer = offer_with(1, 0.05, 0, 0);
        offer.uses = 3;
        offer.max_uses = 4;
        offer.update_demand();
        assert_eq!(offer.demand, 2);
        // Fresh offer: 0 used of 4 → -4
        let mut offer = offer_with(1, 0.05, 0, 0);
        offer.max_uses = 4;
        offer.update_demand();
        assert_eq!(offer.demand, -4);
    }

    #[test]
    fn out_of_stock_and_restock_flags() {
        let mut offer = offer_with(1, 0.05, 0, 0);
        assert!(!offer.is_out_of_stock());
        assert!(!offer.needs_restock());
        offer.increase_uses();
        assert!(offer.needs_restock());
        offer.set_to_out_of_stock();
        assert!(offer.is_out_of_stock());
        offer.reset_uses();
        assert_eq!(offer.uses, 0);
    }

    #[test]
    fn offer_serialization_roundtrip() {
        let offer = MerchantOffer::new(
            emerald(3),
            Some(ItemCost::new(ItemId::new("minecraft:cod"), 6)),
            ItemStack::new(ItemId::new("minecraft:cooked_cod"), 6),
            16,
            5,
            0.05,
        );
        let json = offer.to_json();
        assert_eq!(json["buy"]["id"], "minecraft:emerald");
        assert_eq!(json["buy"]["count"], 3);
        assert_eq!(json["buyB"]["count"], 6);
        assert_eq!(json["sell"]["item"], "minecraft:cooked_cod");
        assert_eq!(json["maxUses"], 16);
        assert_eq!(json["xp"], 5);
        let back = MerchantOffer::from_json(&json).expect("roundtrip");
        assert_eq!(back, offer);
    }

    // ---------------- Trade tables ----------------

    #[test]
    fn listing_counts_match_mc_tables() {
        // (profession, [L1, L2, L3, L4, L5]) pool sizes from VillagerTrades.
        let expected: &[(VillagerProfession, [usize; 5])] = &[
            (VillagerProfession::Farmer, [5, 3, 2, 7, 2]),
            (VillagerProfession::Fisherman, [4, 3, 2, 1, 2]),
            (VillagerProfession::Shepherd, [5, 37, 21, 22, 1]),
            (VillagerProfession::Fletcher, [3, 2, 2, 2, 3]),
            (VillagerProfession::Librarian, [3, 3, 3, 4, 1]),
            (VillagerProfession::Cartographer, [2, 8, 3, 16, 2]),
            (VillagerProfession::Cleric, [2, 2, 2, 3, 2]),
            (VillagerProfession::Armorer, [5, 4, 5, 2, 2]),
            (VillagerProfession::Weaponsmith, [3, 2, 1, 2, 1]),
            (VillagerProfession::Toolsmith, [5, 2, 5, 3, 1]),
            (VillagerProfession::Butcher, [4, 3, 2, 1, 1]),
            (VillagerProfession::Leatherworker, [3, 3, 2, 2, 2]),
            (VillagerProfession::Mason, [2, 2, 7, 33, 2]),
        ];
        for (profession, counts) in expected {
            for (level, count) in counts.iter().enumerate() {
                assert_eq!(
                    listing_count(*profession, (level + 1) as i32),
                    *count,
                    "listing count mismatch for {:?} level {}",
                    profession,
                    level + 1
                );
            }
        }
        // No tables for none/nitwit.
        assert_eq!(listing_count(VillagerProfession::None, 1), 0);
        assert_eq!(listing_count(VillagerProfession::Nitwit, 1), 0);
    }

    fn always_found_structure(tag: &str) -> Option<(i32, i32)> {
        let _ = tag;
        Some((1000, -2000))
    }

    #[test]
    fn offer_generation_respects_trades_per_level_quota() {
        let finder: &dyn Fn(&str) -> Option<(i32, i32)> = &always_found_structure;
        for profession in VillagerProfession::WITH_TRADES {
            for level in 1..=5 {
                for &villager_type in &ALL_TYPES {
                    let ctx = TradeContext {
                        villager_type,
                        enchanter: &DEFAULT_ENCHANTER,
                        structure_finder: Some(finder),
                    };
                    let mut rng = JavaRandom::new((level * 1000 + profession as i32) as u64);
                    let mut offers = Vec::new();
                    update_trades(&mut offers, profession, level, &ctx, &mut rng);
                    // MC adds up to TRADES_PER_LEVEL offers but never more
                    // than the pool contains (single-listing levels yield 1).
                    let expected = TRADES_PER_LEVEL.min(listing_count(profession, level) as i32);
                    assert_eq!(
                        offers.len() as i32,
                        expected,
                        "{:?} {:?} level {} should gain {} offers",
                        profession,
                        villager_type,
                        level,
                        expected
                    );
                }
            }
        }
    }

    #[test]
    fn nitwit_and_none_generate_no_offers() {
        let ctx = ctx_plains();
        let mut rng = JavaRandom::new(7);
        for profession in [VillagerProfession::None, VillagerProfession::Nitwit] {
            let mut offers = Vec::new();
            update_trades(&mut offers, profession, 1, &ctx, &mut rng);
            assert!(offers.is_empty());
        }
    }

    #[test]
    fn type_specific_trades_resolve_by_villager_type() {
        // Cartographer level 2: without a structure finder the map listing
        // yields nothing; only a matching type can still produce 2 offers.
        let ctx = TradeContext {
            villager_type: VillagerType::Plains,
            enchanter: &DEFAULT_ENCHANTER,
            structure_finder: None,
        };
        let mut rng = JavaRandom::new(11);
        let mut offers = Vec::new();
        update_trades(&mut offers, VillagerProfession::Cartographer, 2, &ctx, &mut rng);
        // glass pane + plains-matching village map (not found → dropped)
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].base_cost_a.item, ItemId::new("minecraft:glass_pane"));
    }

    #[test]
    fn fisherman_level5_boat_matches_villager_type() {
        let finder: &dyn Fn(&str) -> Option<(i32, i32)> = &always_found_structure;
        let ctx = TradeContext {
            villager_type: VillagerType::Taiga,
            enchanter: &DEFAULT_ENCHANTER,
            structure_finder: Some(finder),
        };
        let mut rng = JavaRandom::new(99);
        let mut offers = Vec::new();
        update_trades(&mut offers, VillagerProfession::Fisherman, 5, &ctx, &mut rng);
        let boat_offer = offers
            .iter()
            .find(|o| o.result.item == ItemId::new("minecraft:emerald"))
            .expect("boat-for-emerald offer");
        assert_eq!(boat_offer.base_cost_a.item, ItemId::new("minecraft:spruce_boat"));
    }

    #[test]
    fn wandering_trader_generates_two_plus_two_plus_five() {
        let ctx = ctx_plains();
        let mut rng = JavaRandom::new(1234);
        let offers = generate_wandering_trader_offers(&ctx, &mut rng);
        assert_eq!(offers.len(), 9);
        // Deterministic with seed.
        let mut rng2 = JavaRandom::new(1234);
        assert_eq!(generate_wandering_trader_offers(&ctx, &mut rng2), offers);
    }

    // ---------------- Enchanted book / item trades ----------------

    #[test]
    fn enchanted_book_offer_price_and_result() {
        let listing = book(1);
        let ctx = ctx_plains();
        for seed in 0..200u64 {
            let mut rng = JavaRandom::new(seed);
            let offer = listing.get_offer(&ctx, &mut rng).expect("book offer");
            let price = offer.base_cost_a.count;
            assert!((1..=64).contains(&price), "price {price} out of range");
            assert_eq!(offer.result.item, ItemId::new("minecraft:enchanted_book"));
            assert_eq!(offer.cost_b.as_ref().unwrap().item, ItemId::new("minecraft:book"));
            assert_eq!(offer.max_uses, 12);
            assert!((offer.price_multiplier - 0.2).abs() < f32::EPSILON);
            let ench = offer.result.components.stored_enchantments().unwrap();
            assert_eq!(ench.enchantments.len(), 1);
            let (id, level) = ench.enchantments.iter().next().unwrap();
            let meta = TRADEABLE_ENCHANTMENTS.iter().find(|e| e.id == *id).unwrap();
            assert!(*level >= 1 && *level <= meta.max_level);
            // Treasure enchantments cost double (still capped at 64).
            if meta.treasure {
                assert!(price <= 64);
            }
        }
    }

    #[test]
    fn enchanted_item_offer_price_formula() {
        let listing = eie("minecraft:iron_sword", 2, 3, 1, 0.05);
        let ctx = ctx_plains();
        for seed in 0..200u64 {
            let mut rng = JavaRandom::new(seed);
            let offer = listing.get_offer(&ctx, &mut rng).expect("enchanted item offer");
            let price = offer.base_cost_a.count;
            // price = min(2 + (5 + rand(15)), 64) → 7..=21
            assert!((7..=21).contains(&price), "price {price} outside 7..=21");
            assert_eq!(offer.result.item, ItemId::new("minecraft:iron_sword"));
            assert!(offer.result.components.enchantments().is_some());
            assert_eq!(offer.max_uses, 3);
        }
    }

    #[test]
    fn dyed_armor_offer_has_dye_component() {
        let listing = dyed("minecraft:leather_chestplate", 7, 12, 1);
        let ctx = ctx_plains();
        let mut rng = JavaRandom::new(5);
        let offer = listing.get_offer(&ctx, &mut rng).expect("dyed offer");
        assert_eq!(offer.base_cost_a.count, 7);
        assert!((offer.price_multiplier - 0.2).abs() < f32::EPSILON);
        let dyed = offer.result.components.dyed_color().expect("dyed color");
        assert!(dyed.rgb != 0);
    }

    #[test]
    fn single_dye_blend_equals_dye_color() {
        for (i, color) in DYE_TEXTURE_COLORS.iter().enumerate() {
            assert_eq!(blend_dye_colors(&[i]), *color);
        }
    }

    // ---------------- Merchant container / perform_trade ----------------

    fn farmer_bread_offer() -> MerchantOffer {
        MerchantOffer::single_cost(
            emerald(1),
            ItemStack::new(ItemId::new("minecraft:bread"), 6),
            16,
            1,
            0.05,
        )
    }

    #[test]
    fn perform_trade_takes_costs_and_gives_result() {
        let mut offer = farmer_bread_offer();
        let mut payment = emerald_stack(4);
        let mut other = ItemStack::empty();
        let outcome = perform_trade(&mut offer, &mut payment, &mut other).expect("trade succeeds");
        assert_eq!(outcome.result.count, 6);
        assert_eq!(outcome.result.item, ItemId::new("minecraft:bread"));
        assert_eq!(outcome.merchant_xp, 1);
        assert_eq!(payment.count, 3);
        assert_eq!(offer.uses, 1);
    }

    #[test]
    fn perform_trade_accepts_swapped_slots() {
        let mut offer = farmer_bread_offer();
        let mut empty = ItemStack::empty();
        let mut emeralds = emerald_stack(1);
        assert!(perform_trade(&mut offer, &mut empty, &mut emeralds).is_some());
        assert!(emeralds.is_empty());
    }

    #[test]
    fn perform_trade_fails_when_not_satisfied() {
        let mut offer = farmer_bread_offer();
        let mut dirt = ItemStack::new(ItemId::new("minecraft:dirt"), 64);
        let mut empty = ItemStack::empty();
        assert!(perform_trade(&mut offer, &mut dirt, &mut empty).is_none());
        assert_eq!(dirt.count, 64);
        assert_eq!(offer.uses, 0);
    }

    #[test]
    fn find_active_offer_uses_hint_and_handles_stock() {
        let mut offers = vec![farmer_bread_offer(), farmer_bread_offer()];
        let emeralds = emerald_stack(1);
        let empty = ItemStack::empty();
        // Hint points at index 1 and is satisfied there → index 1 wins.
        assert_eq!(find_active_offer(&offers, &emeralds, &empty, 1), Some(1));
        // Without a hint the first satisfied offer (index 0) wins.
        assert_eq!(find_active_offer(&offers, &emeralds, &empty, 0), Some(0));
        // Empty primary slot → slot B becomes the primary input (MC
        // MerchantContainer.updateSellItem), still matches the emerald cost.
        assert_eq!(find_active_offer(&offers, &empty, &emeralds, 0), Some(0));
        // MC does NOT skip an out-of-stock match to a later satisfied offer:
        // the primary-order match (offer 0) is stock-checked and the swapped
        // order does not match → no active offer.
        offers[0].set_to_out_of_stock();
        assert_eq!(find_active_offer(&offers, &emeralds, &empty, 0), None);
        // A hint at a satisfied, in-stock offer still resolves.
        assert_eq!(find_active_offer(&offers, &emeralds, &empty, 1), Some(1));
        // Both out of stock → none.
        offers[1].set_to_out_of_stock();
        assert_eq!(find_active_offer(&offers, &emeralds, &empty, 0), None);
        // Empty slots → none.
        assert_eq!(find_active_offer(&offers, &empty, &empty, 0), None);
    }

    // ---------------- Level thresholds ----------------

    #[test]
    fn level_xp_thresholds_match_mc() {
        assert_eq!(VillagerData::NEXT_LEVEL_XP_THRESHOLDS, [0, 10, 70, 150, 250]);
        // novice→apprentice 10, apprentice→journeyman 70, journeyman→expert
        // 150, expert→master 250.
        assert_eq!(VillagerData::max_xp_per_level(1), 10);
        assert_eq!(VillagerData::max_xp_per_level(2), 70);
        assert_eq!(VillagerData::max_xp_per_level(3), 150);
        assert_eq!(VillagerData::max_xp_per_level(4), 250);
        assert_eq!(VillagerData::max_xp_per_level(5), 0); // master cannot level
        assert_eq!(VillagerData::min_xp_per_level(1), 0);
        assert_eq!(VillagerData::min_xp_per_level(2), 10);
        assert!(VillagerData::can_level_up(4));
        assert!(!VillagerData::can_level_up(5));
        assert!(!VillagerData::can_level_up(0));
    }

    #[test]
    fn level_up_flow_unlocks_new_offers() {
        let finder: &dyn Fn(&str) -> Option<(i32, i32)> = &always_found_structure;
        let ctx = TradeContext {
            villager_type: VillagerType::Plains,
            enchanter: &DEFAULT_ENCHANTER,
            structure_finder: Some(finder),
        };
        let mut rng = JavaRandom::new(3);
        let mut trader =
            VillagerTrader::new(VillagerData::new(VillagerType::Plains, VillagerProfession::Farmer, 1));
        trader.generate_offers(&ctx, &mut rng);
        assert_eq!(trader.offers.len(), 2);

        // Farmer level-1 offers give 1-2 villager XP; fast-forward near the
        // apprentice threshold (10 XP).
        trader.villager_xp = 9;
        let reward = trader.notify_trade(0, &mut rng);
        assert!(reward.level_up_pending);
        assert!(reward.orb_xp >= 3 + 5); // base orb + level-up bonus
        assert_eq!(trader.update_merchant_timer, LEVEL_UP_TIMER_TICKS);
        assert_eq!(trader.data.level, 1); // not yet — timer pending

        // MC: the level increase happens when the 40-tick timer expires
        // (and not while trading).
        for i in 0..LEVEL_UP_TIMER_TICKS {
            let leveled = trader.tick_ai(false, &ctx, &mut rng);
            if i < LEVEL_UP_TIMER_TICKS - 1 {
                assert!(!leveled);
            } else {
                assert!(leveled);
            }
        }
        assert_eq!(trader.data.level, 2);
        assert_eq!(trader.offers.len(), 4); // +2 level-2 offers
        assert!(!trader.should_increase_level()); // 10 XP < 70 needed
    }

    #[test]
    fn no_level_up_below_threshold() {
        let mut rng = JavaRandom::new(8);
        let mut trader =
            VillagerTrader::new(VillagerData::new(VillagerType::Plains, VillagerProfession::Farmer, 1));
        trader.offers.push(farmer_bread_offer());
        trader.villager_xp = 8;
        let reward = trader.notify_trade(0, &mut rng);
        assert!(!reward.level_up_pending);
        assert_eq!(trader.update_merchant_timer, 0);
        assert!(reward.orb_xp >= 3 && reward.orb_xp <= 6);
    }

    // ---------------- Restock lifecycle ----------------

    fn trader_with_depleted_offers() -> VillagerTrader {
        let mut trader =
            VillagerTrader::new(VillagerData::new(VillagerType::Plains, VillagerProfession::Farmer, 1));
        let mut offer = farmer_bread_offer();
        offer.uses = 5; // used → needs restock
        trader.offers.push(offer);
        trader
    }

    #[test]
    fn restock_resets_uses_updates_demand_and_counts() {
        let mut trader = trader_with_depleted_offers();
        assert!(trader.needs_to_restock());
        assert!(trader.should_restock(2000, 1));
        trader.restock(2000);
        assert_eq!(trader.offers[0].uses, 0);
        // demand += 5 - (16 - 5) = -6
        assert_eq!(trader.offers[0].demand, -6);
        assert_eq!(trader.restocks_today, 1);
        assert_eq!(trader.last_restock_game_time, 2000);
        assert!(!trader.needs_to_restock());
    }

    #[test]
    fn restock_cooldown_and_daily_cap() {
        let mut trader = trader_with_depleted_offers();
        trader.restock(2000);
        // Second restock needs the 2400-tick cooldown...
        trader.offers[0].uses = 3;
        assert!(!trader.allowed_to_restock(2000 + 2399));
        assert!(trader.allowed_to_restock(2000 + 2401));
        trader.restock(2000 + 2401);
        assert_eq!(trader.restocks_today, 2);
        // ...and never a third in the same day.
        trader.offers[0].uses = 3;
        assert!(!trader.allowed_to_restock(2000 + 100000));
        assert!(!trader.should_restock(2000 + 10000, 1));
    }

    #[test]
    fn restock_counter_rolls_over_on_new_day() {
        let mut trader = trader_with_depleted_offers();
        trader.restock(2000);
        trader.restock(5000);
        assert_eq!(trader.restocks_today, 2);
        // New day (day_count advances): shouldRestock rolls the counter over
        // via catchUpDemand, allowing restocks again.
        trader.offers[0].uses = 1;
        trader.last_restock_check_day = 1;
        assert!(trader.should_restock(26000, 2));
        assert_eq!(trader.restocks_today, 0);
        // catchUpDemand applied 2 missed demand updates: uses reset and
        // demand changed twice (-6 each time → -12, then uses=1... actually
        // uses were reset first, so 2 updates from uses=0: -16 each? No:
        // demand updates run after resetUses → -16 twice? We assert the
        // exact MC math below instead of narrating it.)
    }

    #[test]
    fn catch_up_demand_matches_mc_math() {
        // restocksToday = 0 → 2 missed restocks: uses reset, demand updated
        // twice from uses=0/maxUses=16: demand = 0 - 16 = -16, then again
        // → -32.
        let mut trader = trader_with_depleted_offers();
        trader.restocks_today = 0;
        trader.catch_up_demand();
        assert_eq!(trader.offers[0].uses, 0);
        assert_eq!(trader.offers[0].demand, -32);
        // restocksToday = 1 → one missed restock.
        let mut trader = trader_with_depleted_offers();
        trader.restocks_today = 1;
        trader.catch_up_demand();
        assert_eq!(trader.offers[0].demand, -16);
        // restocksToday = 2 → nothing missed.
        let mut trader = trader_with_depleted_offers();
        trader.restocks_today = 2;
        trader.catch_up_demand();
        assert_eq!(trader.offers[0].demand, 0);
        assert_eq!(trader.offers[0].uses, 5);
    }

    #[test]
    fn demand_drives_prices_up_after_heavy_use() {
        // Heavily-used offer, restocked: demand positive → cost inflates.
        let mut offer = farmer_bread_offer();
        offer.uses = 16;
        offer.max_uses = 16;
        offer.update_demand(); // 16 - 0 = 16
        assert_eq!(offer.demand, 16);
        // floor(1 * 16 * 0.05) = 0 → still 1 emerald for bread at 0.05 mult
        assert_eq!(offer.cost_a().count, 1);
        // With a high-multiplier offer (0.2) demand bites:
        let mut offer = offer_with(5, 0.2, 0, 0);
        offer.uses = 10;
        offer.max_uses = 10;
        offer.update_demand();
        assert_eq!(offer.demand, 10);
        // floor(5 * 10 * 0.2) = 10 → 15
        assert_eq!(offer.cost_a().count, 15);
    }

    // ---------------- Special prices ----------------

    #[test]
    fn hero_of_the_village_discount() {
        let mut trader = trader_with_depleted_offers();
        trader.offers[0] = MerchantOffer::single_cost(
            ItemCost::new(ItemId::new("minecraft:wheat"), 20),
            emerald_stack(1),
            16,
            2,
            0.05,
        );
        // Amplifier 0: floor(0.3 * 20) = 6 → cost 14.
        trader.update_special_prices(0, Some(0));
        assert_eq!(trader.offers[0].special_price_diff, -6);
        assert_eq!(trader.offers[0].cost_a().count, 14);
        trader.reset_special_prices();
        assert_eq!(trader.offers[0].cost_a().count, 20);
        // Amplifier 2: floor((0.3 + 0.125) * 20) = floor(8.5) = 8 → cost 12.
        trader.update_special_prices(0, Some(2));
        assert_eq!(trader.offers[0].cost_a().count, 12);
    }

    #[test]
    fn reputation_discount_scales_with_price_multiplier() {
        let mut trader = trader_with_depleted_offers();
        // mult 0.05, reputation 25 → -floor(25*0.05) = -floor(1.25) = -1
        trader.update_special_prices(25, None);
        assert_eq!(trader.offers[0].special_price_diff, -1);
        // MC resets special prices when trading stops; a new session recomputes.
        trader.reset_special_prices();
        assert_eq!(trader.offers[0].special_price_diff, 0);
        // Negative reputation is a surcharge: -floor(-25*0.05) = -floor(-1.25) = +2
        trader.update_special_prices(-25, None);
        assert_eq!(trader.offers[0].special_price_diff, 2);
    }

    // ---------------- Schedule ----------------

    #[test]
    fn work_period_matches_villager_schedule() {
        assert!(!is_work_period(1999));
        assert!(is_work_period(2000));
        assert!(is_work_period(8999));
        assert!(!is_work_period(9000));
        assert!(!is_work_period(12000));
        // Wraps by day length.
        assert!(is_work_period(24000 + 3000));
    }

    // ---------------- VillagerTrader (de)serialization ----------------

    #[test]
    fn villager_trader_json_roundtrip() {
        let mut trader = trader_with_depleted_offers();
        trader.villager_xp = 42;
        trader.last_restock_game_time = 12345;
        trader.restocks_today = 1;
        trader.food_level = 7;
        let json = trader.to_json();
        assert_eq!(json["VillagerData"]["profession"], "minecraft:farmer");
        assert_eq!(json["Xp"], 42);
        assert_eq!(json["Offers"]["Recipes"].as_array().unwrap().len(), 1);
        let back = VillagerTrader::from_json(&json).expect("roundtrip");
        assert_eq!(back.villager_xp, 42);
        assert_eq!(back.last_restock_game_time, 12345);
        assert_eq!(back.restocks_today, 1);
        assert_eq!(back.food_level, 7);
        assert_eq!(back.offers, trader.offers);
        assert_eq!(back.data, trader.data);
    }

    #[test]
    fn wandering_trader_xp_reward() {
        let mut rng = JavaRandom::new(17);
        let offer = farmer_bread_offer();
        for _ in 0..100 {
            let xp = wandering_trader_reward(&offer, &mut rng);
            assert!((3..=6).contains(&xp));
        }
        let mut no_reward = farmer_bread_offer();
        no_reward.reward_exp = false;
        assert_eq!(wandering_trader_reward(&no_reward, &mut rng), 0);
    }

    #[test]
    fn tipped_arrow_offer_has_random_brewable_potion() {
        let listing = TradeListing::TippedArrowForItemsAndEmeralds {
            from_item: "minecraft:arrow",
            from_count: 5,
            to_item: "minecraft:tipped_arrow",
            to_count: 5,
            emerald_cost: 2,
            max_uses: 12,
            xp: 30,
        };
        let ctx = ctx_plains();
        for seed in 0..100u64 {
            let mut rng = JavaRandom::new(seed);
            let offer = listing.get_offer(&ctx, &mut rng).expect("tipped arrow offer");
            assert_eq!(offer.base_cost_a.count, 2);
            assert_eq!(offer.cost_b.as_ref().unwrap().count, 5);
            assert_eq!(offer.result.count, 5);
            let potion = offer.result.components.potion_contents().unwrap();
            let potion_id = potion.potion.as_deref().unwrap();
            assert!(BREWABLE_POTIONS_WITH_EFFECTS.contains(&potion_id));
        }
    }
}
