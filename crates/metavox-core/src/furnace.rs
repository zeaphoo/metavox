//! Furnace block entity — MC `AbstractFurnaceBlockEntity` equivalent.
//!
//! 1:1 with the decompiled `AbstractFurnaceBlockEntity` / `FurnaceBlockEntity`
//! / `SmokerBlockEntity` / `BlastFurnaceBlockEntity`:
//! - Progress advances by exactly 1 per tick; the total comes from the recipe's
//!   `cookingTime` (vanilla smoker/blast recipes carry 100) — no speed factor
//!   is applied to progress.
//! - Smoker/blast furnace halve fuel burn duration (`getBurnDuration / 2`).
//! - `recipesUsed` is keyed by recipe id (MC `RecipesUsed` map) and grants XP
//!   via `award_used_recipes_and_pop_experience` with MC's floor + random
//!   remainder rounding.

use std::collections::HashMap;

use crate::block_entity::{items_from_json, items_to_json, BlockEntityData, BlockEntityType};
use crate::fuel;
use crate::item::{ItemId, ItemStack};
use crate::recipe::{Recipe, RecipeManager, RecipeType};

/// State of a single furnace block entity (also covers smoker/blast furnace
/// via the `recipe_type`).
#[derive(Clone)]
pub struct FurnaceBlockEntity {
    pub entity_type: BlockEntityType,
    pub recipe_type: RecipeType,
    /// MC's `litTimeRemaining`.
    pub lit_time: u32,
    /// MC's `litTotalTime`.
    pub lit_total: u32,
    /// MC's `cookingTimer` (progress in ticks).
    pub cook_time: u32,
    /// MC's `cookingTotalTime`.
    pub cook_total: u32,
    pub items: Vec<ItemStack>,
    /// MC's `recipesUsed`: recipe id -> times used (for XP/recipe awarding).
    pub recipes_used: HashMap<String, u32>,
}

impl FurnaceBlockEntity {
    pub const SLOT_INPUT: usize = 0;
    pub const SLOT_FUEL: usize = 1;
    pub const SLOT_RESULT: usize = 2;
    /// MC's `BURN_TIME_STANDARD = 200` ticks per smelt with standard fuel,
    /// and the default total cook time when no recipe matches.
    pub const DEFAULT_COOK_TIME: u32 = 200;
    /// MC's `BURN_COOL_SPEED = 2`: progress lost per tick while cold.
    pub const BURN_COOL_SPEED: u32 = 2;

    pub fn new(entity_type: BlockEntityType, recipe_type: RecipeType) -> Self {
        Self {
            entity_type,
            recipe_type,
            lit_time: 0,
            lit_total: 0,
            cook_time: 0,
            // MC's DEFAULT_COOKING_TOTAL_TIME = 0; populated by `set_item`
            // (MC `setItem`) and refreshed after each completed smelt.
            cook_total: 0,
            items: vec![ItemStack::empty(); 3],
            recipes_used: HashMap::new(),
        }
    }

    pub fn furnace() -> Self {
        Self::new(BlockEntityType::Furnace, RecipeType::Smelting)
    }
    pub fn smoker() -> Self {
        Self::new(BlockEntityType::Smoker, RecipeType::Smoking)
    }
    pub fn blast_furnace() -> Self {
        Self::new(BlockEntityType::BlastFurnace, RecipeType::Blasting)
    }

    pub fn input(&self) -> &ItemStack {
        &self.items[Self::SLOT_INPUT]
    }
    pub fn fuel_item(&self) -> &ItemStack {
        &self.items[Self::SLOT_FUEL]
    }
    pub fn result(&self) -> &ItemStack {
        &self.items[Self::SLOT_RESULT]
    }

    pub fn is_lit(&self) -> bool {
        self.lit_time > 0
    }

    /// MC's `AbstractFurnaceBlockEntity.serverTick` — advance one tick.
    /// Needs recipe access, so the world layer calls this instead of the
    /// generic `tick()`. Returns true when MC would call `setChanged`
    /// (fuel ignited, item smelted, or lit state changed — the `LIT` block
    /// state update itself is the world layer's job).
    pub fn server_tick(&mut self, recipes: &RecipeManager) -> bool {
        let was_lit = self.is_lit();
        let mut changed = false;

        if self.is_lit() {
            self.lit_time -= 1;
        }

        let input = self.items[Self::SLOT_INPUT].clone();
        let fuel_stack = self.items[Self::SLOT_FUEL].clone();
        let has_input = !input.is_empty();
        let has_fuel = !fuel_stack.is_empty();

        if !self.is_lit() && (!has_fuel || !has_input) {
            // MC: unlit and nothing to do — progress cools at BURN_COOL_SPEED.
            if self.cook_time > 0 {
                self.cook_time = self
                    .cook_time
                    .saturating_sub(Self::BURN_COOL_SPEED)
                    .min(self.cook_total);
            }
        } else {
            let recipe: Option<(&str, &Recipe)> = if has_input {
                recipes.find_cooking_with_id(&input, self.recipe_type)
            } else {
                None
            };

            if !self.is_lit() && self.can_burn(recipe.map(|(_, r)| r)) {
                // Ignite fuel (MC: `litTimeRemaining = getBurnDuration(fuel)`).
                self.lit_time = self.get_burn_duration(&fuel_stack);
                self.lit_total = self.lit_time;
                if self.is_lit() {
                    changed = true;
                    if has_fuel {
                        let item = fuel_stack.item.clone();
                        self.items[Self::SLOT_FUEL].count -= 1;
                        if self.items[Self::SLOT_FUEL].is_empty() {
                            // MC: `item.getCraftingRemainder()` (buckets stay behind).
                            self.items[Self::SLOT_FUEL] = Self::crafting_remainder(&item);
                        }
                    }
                }
            }

            if self.is_lit() && self.can_burn(recipe.map(|(_, r)| r)) {
                // MC: exactly one progress tick; the recipe's cookingTime is the total.
                self.cook_time += 1;
                if self.cook_time == self.cook_total {
                    self.cook_time = 0;
                    self.cook_total = Self::get_total_cook_time(&input, recipes, self.recipe_type);
                    if self.burn(recipe.map(|(_, r)| r)) {
                        if let Some((id, _)) = recipe {
                            self.set_recipe_used(id);
                        }
                    }
                    changed = true;
                }
            } else {
                // MC: not burning or input no longer smeltable → reset progress.
                self.cook_time = 0;
            }
        }

        if was_lit != self.is_lit() {
            changed = true;
        }
        changed
    }

    /// MC's `getBurnDuration`: smoker/blast furnace halve the fuel duration
    /// (`FurnaceBlockEntity` uses it unchanged).
    pub fn get_burn_duration(&self, stack: &ItemStack) -> u32 {
        let base = fuel::burn_duration(&stack.item);
        match self.entity_type {
            BlockEntityType::Smoker | BlockEntityType::BlastFurnace => base / 2,
            _ => base,
        }
    }

    /// MC's `Item.getCraftingRemainder`: buckets leave an empty bucket behind
    /// when consumed as fuel.
    fn crafting_remainder(consumed: &ItemId) -> ItemStack {
        let id = consumed.0.as_str();
        let buckets = [
            "minecraft:lava_bucket",
            "minecraft:water_bucket",
            "minecraft:milk_bucket",
            "minecraft:cod_bucket",
            "minecraft:salmon_bucket",
            "minecraft:tropical_fish_bucket",
            "minecraft:pufferfish_bucket",
            "minecraft:axolotl_bucket",
            "minecraft:tadpole_bucket",
            "minecraft:powder_snow_bucket",
        ];
        if buckets.contains(&id) {
            ItemStack::new(ItemId::new("minecraft:bucket"), 1)
        } else {
            ItemStack::empty()
        }
    }

    /// MC's `AbstractFurnaceBlockEntity.canBurn`.
    fn can_burn(&self, recipe: Option<&Recipe>) -> bool {
        let input = &self.items[Self::SLOT_INPUT];
        if input.is_empty() {
            return false;
        }
        let Some(recipe) = recipe else {
            return false;
        };
        let output = recipe.result();
        if output.is_empty() {
            return false;
        }
        let result = &self.items[Self::SLOT_RESULT];
        if result.is_empty() {
            return true;
        }
        if !Self::same_item_same_components(result, output) {
            return false;
        }
        // MC: `count < maxStackSize(container) && count < count.maxStackSize`,
        // else fall back to the output's own max stack size.
        if result.count < ItemStack::MAX_STACK_SIZE && result.count < result.max_stack_size() {
            true
        } else {
            result.count < output.max_stack_size()
        }
    }

    /// MC's `AbstractFurnaceBlockEntity.burn`. Includes the wet-sponge
    /// special case: smelting a wet sponge with an empty bucket in the fuel
    /// slot turns the bucket into a water bucket.
    fn burn(&mut self, recipe: Option<&Recipe>) -> bool {
        let Some(recipe) = recipe else { return false };
        if !self.can_burn(Some(recipe)) {
            return false;
        }
        let output = recipe.result().clone();
        let input = self.items[Self::SLOT_INPUT].clone();

        if self.items[Self::SLOT_RESULT].is_empty() {
            self.items[Self::SLOT_RESULT] = output.clone();
        } else if Self::same_item_same_components(&self.items[Self::SLOT_RESULT], &output) {
            // MC: `itemstack2.grow(1)` (cooking recipes yield single items).
            self.items[Self::SLOT_RESULT].count += 1;
        }

        if input.item.0 == "minecraft:wet_sponge"
            && !self.items[Self::SLOT_FUEL].is_empty()
            && self.items[Self::SLOT_FUEL].item.0 == "minecraft:bucket"
        {
            self.items[Self::SLOT_FUEL] =
                ItemStack::new(ItemId::new("minecraft:water_bucket"), 1);
        }

        self.items[Self::SLOT_INPUT].count -= 1;
        if self.items[Self::SLOT_INPUT].is_empty() {
            self.items[Self::SLOT_INPUT] = ItemStack::empty();
        }
        true
    }

    /// MC's `setItem` (server side): when the input stack changes kind,
    /// recompute the total cook time and reset progress.
    pub fn set_item(&mut self, slot: usize, stack: ItemStack, recipes: &RecipeManager) {
        let old = self.items[slot].clone();
        let same_kind = !stack.is_empty() && Self::same_item_same_components(&old, &stack);
        self.items[slot] = stack;
        // MC: `itemstack.limitSize(getMaxStackSize(itemstack))` — stacks are
        // assumed pre-sized by the caller.
        if slot == Self::SLOT_INPUT && !same_kind {
            let input = self.items[Self::SLOT_INPUT].clone();
            self.cook_total = Self::get_total_cook_time(&input, recipes, self.recipe_type);
            self.cook_time = 0;
        }
    }

    /// MC's `canPlaceItem`: input slot accepts anything, result slot nothing,
    /// fuel slot accepts fuel, plus an empty bucket unless one is already in.
    pub fn can_place_item(&self, slot: usize, stack: &ItemStack) -> bool {
        match slot {
            Self::SLOT_RESULT => false,
            Self::SLOT_INPUT => true,
            _ => {
                let current = &self.items[Self::SLOT_FUEL];
                fuel::is_fuel(&stack.item)
                    || (stack.item.0 == "minecraft:bucket"
                        && current.item.0 != "minecraft:bucket")
            }
        }
    }

    /// MC's `canTakeItemThroughFace`: from below, the fuel slot only releases
    /// an empty or water bucket (so the sponge-drying bucket can be pulled out).
    pub fn can_take_item_through_face(&self, slot: usize, stack: &ItemStack, face_down: bool) -> bool {
        if face_down && slot == Self::SLOT_FUEL {
            matches!(stack.item.0.as_str(), "minecraft:water_bucket" | "minecraft:bucket")
        } else {
            true
        }
    }

    /// MC's `getSlotsForFace` (hopper access): up = input, down = result +
    /// fuel, sides = fuel.
    pub fn slots_for_face(face_down: bool, face_up: bool) -> &'static [usize] {
        if face_down {
            &[Self::SLOT_RESULT, Self::SLOT_FUEL]
        } else if face_up {
            &[Self::SLOT_INPUT]
        } else {
            &[Self::SLOT_FUEL]
        }
    }

    /// MC's `setRecipeUsed`: count uses per recipe id.
    pub fn set_recipe_used(&mut self, recipe_id: &str) {
        *self.recipes_used.entry(recipe_id.to_string()).or_insert(0) += 1;
    }

    /// MC's `awardUsedRecipesAndPopExperience` /
    /// `getRecipesToAwardAndPopExperience`: award accumulated recipe uses,
    /// spawn the experience, and clear the map. `random` supplies one
    /// `nextFloat()` per entry (MC's `level.random`), used for the fractional
    /// XP remainder. Returns the total XP orb value.
    pub fn award_used_recipes_and_pop_experience(
        &mut self,
        recipes: &RecipeManager,
        mut random: impl FnMut() -> f32,
    ) -> i32 {
        let mut total = 0;
        // MC iterates in map order; sort for determinism.
        let mut entries: Vec<(String, u32)> = self.recipes_used.drain().collect();
        entries.sort();
        for (id, count) in entries {
            // MC: `recipeAccess().byKey(key).ifPresent(...)` — unknown recipe
            // ids award nothing.
            if let Some((_, recipe)) = recipes.recipe_by_id(&id) {
                total += Self::create_experience(count, recipe.experience(), &mut random);
            }
        }
        total
    }

    /// MC's `AbstractFurnaceBlockEntity.createExperience`:
    /// `floor(count * xp)` full orbs, plus one more with probability equal to
    /// the fractional remainder.
    fn create_experience(count: u32, xp: f32, random: &mut impl FnMut() -> f32) -> i32 {
        let value = count as f32 * xp;
        let mut orbs = value.floor() as i32;
        let frac = value.fract();
        if frac != 0.0 && random() < frac {
            orbs += 1;
        }
        orbs
    }

    fn get_total_cook_time(
        input: &ItemStack,
        recipes: &RecipeManager,
        recipe_type: RecipeType,
    ) -> u32 {
        recipes
            .find_cooking(input, recipe_type)
            .map(Recipe::cooking_time)
            .unwrap_or(Self::DEFAULT_COOK_TIME)
    }

    /// Approximation of MC's `ItemStack.isSameItemSameComponents`.
    fn same_item_same_components(a: &ItemStack, b: &ItemStack) -> bool {
        a.item == b.item && a.damage == b.damage && a.components.same_components(&b.components)
    }

    /// Progress fraction [0,1] for UI rendering.
    pub fn cook_progress(&self) -> f32 {
        if self.cook_total == 0 {
            return 0.0;
        }
        self.cook_time as f32 / self.cook_total as f32
    }

    /// Fuel remaining fraction [0,1] for UI flame icon.
    pub fn fuel_progress(&self) -> f32 {
        if self.lit_total == 0 {
            return 0.0;
        }
        self.lit_time as f32 / self.lit_total as f32
    }
}

impl BlockEntityData for FurnaceBlockEntity {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn entity_type(&self) -> BlockEntityType {
        self.entity_type
    }
    /// MC's `saveAdditional` field names (1.21.11).
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": format!("{:?}", self.entity_type),
            "Items": items_to_json(&self.items),
            "cooking_time_spent": self.cook_time,
            "cooking_total_time": self.cook_total,
            "lit_time_remaining": self.lit_time,
            "lit_total_time": self.lit_total,
            "RecipesUsed": serde_json::to_value(&self.recipes_used).unwrap(),
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.cook_time =
            value.get("cooking_time_spent").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        self.cook_total =
            value.get("cooking_total_time").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        self.lit_time =
            value.get("lit_time_remaining").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        self.lit_total =
            value.get("lit_total_time").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if let Some(items) = value.get("Items") {
            items_from_json(items, &mut self.items);
        }
        self.recipes_used.clear();
        if let Some(obj) = value.get("RecipesUsed").and_then(|v| v.as_object()) {
            for (id, count) in obj {
                if let Some(n) = count.as_u64() {
                    self.recipes_used.insert(id.clone(), n as u32);
                }
            }
        }
    }
}

/// Backwards-compatible alias used by metavox-app.
pub type FurnaceState = FurnaceBlockEntity;

impl Default for FurnaceBlockEntity {
    fn default() -> Self {
        Self::furnace()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::Ingredient;

    fn iron_smelting() -> RecipeManager {
        let mut rm = RecipeManager::empty();
        rm.add(
            "minecraft:iron_ingot_from_smelting",
            Recipe::Smelting {
                input: Ingredient::Item(ItemId::new("minecraft:iron_ore")),
                result: ItemStack::new(ItemId::new("minecraft:iron_ingot"), 1),
                xp: 0.7,
                time: 200,
            },
        );
        rm
    }

    fn blasting_iron() -> RecipeManager {
        let mut rm = RecipeManager::empty();
        rm.add(
            "minecraft:iron_ingot_from_blasting",
            Recipe::Blasting {
                input: Ingredient::Item(ItemId::new("minecraft:iron_ore")),
                result: ItemStack::new(ItemId::new("minecraft:iron_ingot"), 1),
                xp: 0.7,
                time: 100,
            },
        );
        rm
    }

    #[test]
    fn smelt_roundtrip() {
        let rm = iron_smelting();
        let mut f = FurnaceBlockEntity::furnace();
        // MC: inserting through `setItem` computes the total cook time.
        f.set_item(
            FurnaceBlockEntity::SLOT_INPUT,
            ItemStack::new(ItemId::new("minecraft:iron_ore"), 1),
            &rm,
        );
        assert_eq!(f.cook_total, 200);
        f.items[FurnaceBlockEntity::SLOT_FUEL] = ItemStack::new(ItemId::new("minecraft:coal"), 1);

        f.server_tick(&rm);
        assert!(f.is_lit());
        assert_eq!(f.lit_total, 1600);
        // Coal consumed on ignition.
        assert!(f.fuel_item().is_empty());
        assert_eq!(f.cook_time, 1);

        for _ in 1..200 {
            f.server_tick(&rm);
        }
        // After 200 ticks total the ore is smelted.
        assert!(f.input().is_empty());
        assert_eq!(f.result().item.0.as_str(), "minecraft:iron_ingot");
        assert_eq!(f.result().count, 1);
        assert_eq!(f.cook_time, 0);
        assert_eq!(f.recipes_used.get("minecraft:iron_ingot_from_smelting"), Some(&1));
    }

    /// Blast furnace: recipe cookingTime 100 → done in exactly 100 ticks,
    /// progress advancing by 1 per tick (no double-applied speed).
    #[test]
    fn blast_furnace_cooks_in_recipe_time() {
        let rm = blasting_iron();
        let mut f = FurnaceBlockEntity::blast_furnace();
        f.set_item(
            FurnaceBlockEntity::SLOT_INPUT,
            ItemStack::new(ItemId::new("minecraft:iron_ore"), 1),
            &rm,
        );
        assert_eq!(f.cook_total, 100);
        f.items[FurnaceBlockEntity::SLOT_FUEL] = ItemStack::new(ItemId::new("minecraft:coal"), 1);

        for _ in 0..99 {
            f.server_tick(&rm);
        }
        assert_eq!(f.cook_time, 99);
        assert!(!f.input().is_empty(), "input must not be consumed early");
        assert!(f.result().is_empty(), "must not finish before 100 ticks");

        f.server_tick(&rm);
        assert!(f.input().is_empty());
        assert_eq!(f.result().item.0.as_str(), "minecraft:iron_ingot");
        assert_eq!(f.result().count, 1);
    }

    /// Smoker: recipe cookingTime 100, and fuel burns half as long (MC
    /// SmokerBlockEntity.getBurnDuration = super / 2).
    #[test]
    fn smoker_recipe_time_and_halved_fuel() {
        let mut rm = RecipeManager::empty();
        rm.add(
            "minecraft:cooked_beef_from_smoking",
            Recipe::Smoking {
                input: Ingredient::Item(ItemId::new("minecraft:beef")),
                result: ItemStack::new(ItemId::new("minecraft:cooked_beef"), 1),
                xp: 0.35,
                time: 100,
            },
        );
        let mut f = FurnaceBlockEntity::smoker();
        f.set_item(
            FurnaceBlockEntity::SLOT_INPUT,
            ItemStack::new(ItemId::new("minecraft:beef"), 1),
            &rm,
        );
        assert_eq!(f.cook_total, 100);
        f.items[FurnaceBlockEntity::SLOT_FUEL] =
            ItemStack::new(ItemId::new("minecraft:coal"), 1);

        f.server_tick(&rm);
        assert_eq!(f.lit_total, 800, "smoker halves coal burn time (1600/2)");

        for _ in 1..100 {
            f.server_tick(&rm);
        }
        assert_eq!(f.result().item.0.as_str(), "minecraft:cooked_beef");
        assert!(f.input().is_empty());
    }

    #[test]
    fn lava_bucket_leaves_empty_bucket() {
        let rm = iron_smelting();
        let mut f = FurnaceBlockEntity::furnace();
        f.items[FurnaceBlockEntity::SLOT_INPUT] =
            ItemStack::new(ItemId::new("minecraft:iron_ore"), 1);
        f.items[FurnaceBlockEntity::SLOT_FUEL] =
            ItemStack::new(ItemId::new("minecraft:lava_bucket"), 1);

        f.server_tick(&rm);
        assert_eq!(f.lit_total, 20000);
        assert_eq!(f.fuel_item().item.0.as_str(), "minecraft:bucket");
        assert_eq!(f.fuel_item().count, 1);
    }

    #[test]
    fn unlit_cools_down_by_two() {
        let rm = iron_smelting();
        let mut f = FurnaceBlockEntity::furnace();
        f.set_item(
            FurnaceBlockEntity::SLOT_INPUT,
            ItemStack::new(ItemId::new("minecraft:iron_ore"), 1),
            &rm,
        );
        f.cook_time = 10;

        f.server_tick(&rm); // no fuel → cool down at 2/tick
        assert!(!f.is_lit());
        assert_eq!(f.cook_time, 8);
    }

    /// MC: lit but input not smeltable → progress resets to 0 (else branch).
    #[test]
    fn lit_but_unsmeltable_resets_progress() {
        let rm = iron_smelting();
        let mut f = FurnaceBlockEntity::furnace();
        f.lit_time = 100;
        f.lit_total = 200;
        f.cook_time = 50;
        // Fuel present but input has no recipe.
        f.items[FurnaceBlockEntity::SLOT_INPUT] =
            ItemStack::new(ItemId::new("minecraft:dirt"), 1);
        f.items[FurnaceBlockEntity::SLOT_FUEL] =
            ItemStack::new(ItemId::new("minecraft:coal"), 1);

        f.server_tick(&rm);
        assert_eq!(f.cook_time, 0);
    }

    /// MC `setItem`: changing the input kind resets progress and recomputes
    /// the total; adding more of the same item does not.
    #[test]
    fn input_change_resets_progress() {
        let rm = iron_smelting();
        let mut f = FurnaceBlockEntity::furnace();
        f.items[FurnaceBlockEntity::SLOT_INPUT] =
            ItemStack::new(ItemId::new("minecraft:iron_ore"), 1);
        f.cook_time = 42;
        f.cook_total = 200;

        // Same kind → no reset.
        f.set_item(
            FurnaceBlockEntity::SLOT_INPUT,
            ItemStack::new(ItemId::new("minecraft:iron_ore"), 2),
            &rm,
        );
        assert_eq!(f.cook_time, 42);

        // Different kind → reset + recompute total.
        f.set_item(
            FurnaceBlockEntity::SLOT_INPUT,
            ItemStack::new(ItemId::new("minecraft:dirt"), 1),
            &rm,
        );
        assert_eq!(f.cook_time, 0);
        assert_eq!(f.cook_total, FurnaceBlockEntity::DEFAULT_COOK_TIME);
    }

    /// MC wet-sponge special case: an empty bucket in the fuel slot becomes a
    /// water bucket when the sponge finishes smelting.
    #[test]
    fn wet_sponge_fills_bucket() {
        let mut rm = RecipeManager::empty();
        rm.add(
            "minecraft:sponge_from_smelting",
            Recipe::Smelting {
                input: Ingredient::Item(ItemId::new("minecraft:wet_sponge")),
                result: ItemStack::new(ItemId::new("minecraft:sponge"), 1),
                xp: 0.15,
                time: 200,
            },
        );
        let mut f = FurnaceBlockEntity::furnace();
        f.set_item(
            FurnaceBlockEntity::SLOT_INPUT,
            ItemStack::new(ItemId::new("minecraft:wet_sponge"), 1),
            &rm,
        );
        f.items[FurnaceBlockEntity::SLOT_FUEL] =
            ItemStack::new(ItemId::new("minecraft:bucket"), 1);
        // Bucket alone is not fuel: pre-heat the furnace and skip to just
        // before completion.
        f.lit_time = 200;
        f.lit_total = 200;
        f.cook_time = 199;

        f.server_tick(&rm);
        assert_eq!(f.result().item.0.as_str(), "minecraft:sponge");
        assert_eq!(f.fuel_item().item.0.as_str(), "minecraft:water_bucket");
        assert_eq!(f.fuel_item().count, 1);
    }

    #[test]
    fn can_place_item_rules() {
        let f = FurnaceBlockEntity::furnace();
        let coal = ItemStack::new(ItemId::new("minecraft:coal"), 1);
        let dirt = ItemStack::new(ItemId::new("minecraft:dirt"), 1);
        let bucket = ItemStack::new(ItemId::new("minecraft:bucket"), 1);

        assert!(f.can_place_item(FurnaceBlockEntity::SLOT_INPUT, &dirt));
        assert!(!f.can_place_item(FurnaceBlockEntity::SLOT_RESULT, &dirt));
        assert!(f.can_place_item(FurnaceBlockEntity::SLOT_FUEL, &coal));
        assert!(!f.can_place_item(FurnaceBlockEntity::SLOT_FUEL, &dirt));
        // Empty bucket is allowed once (MC nuance), not twice.
        assert!(f.can_place_item(FurnaceBlockEntity::SLOT_FUEL, &bucket));
        let mut f2 = FurnaceBlockEntity::furnace();
        f2.items[FurnaceBlockEntity::SLOT_FUEL] = bucket.clone();
        assert!(!f2.can_place_item(FurnaceBlockEntity::SLOT_FUEL, &bucket));
    }

    /// MC XP: floor(count * xp) plus the fractional remainder with the given
    /// probability. 2 uses at 0.7 = 1.4 → 1, or 2 if the roll lands under 0.4.
    #[test]
    fn recipes_used_xp_accumulation() {
        let rm = iron_smelting();
        let mut f = FurnaceBlockEntity::furnace();
        f.set_recipe_used("minecraft:iron_ingot_from_smelting");
        f.set_recipe_used("minecraft:iron_ingot_from_smelting");
        assert_eq!(f.recipes_used.get("minecraft:iron_ingot_from_smelting"), Some(&2));

        // Roll above the 0.4 fraction → floor only.
        let xp = f.award_used_recipes_and_pop_experience(&rm, || 0.9);
        assert_eq!(xp, 1);
        assert!(f.recipes_used.is_empty());

        // Roll below the fraction → rounds up.
        f.set_recipe_used("minecraft:iron_ingot_from_smelting");
        f.set_recipe_used("minecraft:iron_ingot_from_smelting");
        let xp = f.award_used_recipes_and_pop_experience(&rm, || 0.1);
        assert_eq!(xp, 2);

        // Unknown recipe ids award nothing (MC: byKey lookup fails).
        f.set_recipe_used("minecraft:missing");
        let xp = f.award_used_recipes_and_pop_experience(&rm, || 0.0);
        assert_eq!(xp, 0);
    }

    #[test]
    fn furnace_state_roundtrip_json() {
        let mut f = FurnaceBlockEntity::blast_furnace();
        f.lit_time = 75;
        f.lit_total = 800;
        f.cook_time = 33;
        f.cook_total = 100;
        f.items[FurnaceBlockEntity::SLOT_INPUT] =
            ItemStack::new(ItemId::new("minecraft:iron_ore"), 3);
        f.set_recipe_used("minecraft:iron_ingot_from_blasting");
        let json = f.to_json();

        let mut loaded = FurnaceBlockEntity::blast_furnace();
        loaded.from_json(&json);
        assert_eq!(loaded.lit_time, 75);
        assert_eq!(loaded.lit_total, 800);
        assert_eq!(loaded.cook_time, 33);
        assert_eq!(loaded.cook_total, 100);
        assert_eq!(loaded.input().count, 3);
        assert_eq!(loaded.recipes_used.get("minecraft:iron_ingot_from_blasting"), Some(&1));
    }
}
