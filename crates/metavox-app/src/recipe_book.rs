//! Client-side recipe unlock tracking — MC `PlayerRecipeBook`.
//!
//! MC unlocks a recipe when the player first picks up one of its
//! ingredients (advancement `inventory_changed` criteria). We mirror that:
//! on every inventory change, any not-yet-unlocked recipe with a matching
//! ingredient becomes unlocked, and a `RecipeToast` is shown.

use std::collections::HashSet;

use metavox_core::item::{ItemId, ItemStack};
use metavox_core::recipe::{Ingredient, Recipe, RecipeManager};
use metavox_core::tags::TagRegistry;

pub struct RecipeBook {
    unlocked: HashSet<String>,
    /// Recipe book UI tab (0 = All, then category tabs).
    tab: usize,
    /// Recipe book search text.
    search: String,
}

impl RecipeBook {
    pub fn new() -> Self {
        Self {
            unlocked: HashSet::new(),
            tab: 0,
            search: String::new(),
        }
    }

    /// Selected recipe book category tab.
    pub fn tab(&self) -> usize {
        self.tab
    }

    pub fn set_tab(&mut self, tab: usize) {
        self.tab = tab;
    }

    /// Recipe book search text.
    pub fn search_text(&self) -> &str {
        &self.search
    }

    pub fn search_text_mut(&mut self) -> &mut String {
        &mut self.search
    }

    /// Used by the future RecipeBookScreen (GAP 5.1).
    #[allow(dead_code)]
    pub fn unlocked_count(&self) -> usize {
        self.unlocked.len()
    }

    /// All unlocked recipe ids, sorted for stable display in the recipe book.
    pub fn unlocked_ids(&self) -> Vec<String> {
        let mut v: Vec<String> = self.unlocked.iter().cloned().collect();
        v.sort();
        v
    }

    #[allow(dead_code)]
    pub fn is_unlocked(&self, id: &str) -> bool {
        self.unlocked.contains(id)
    }

    /// MC `ServerRecipeBook.add` — unlock a recipe by id (used by `/recipe
    /// give` and advancement rewards).
    pub fn unlock(&mut self, id: &str) -> bool {
        self.unlocked.insert(id.to_string())
    }

    /// MC `inventoryChanged` trigger: unlock every recipe whose ingredients
    /// the player now carries. Returns the number of newly unlocked recipes.
    pub fn on_inventory_changed(
        &mut self,
        manager: &RecipeManager,
        items: &[ItemId],
    ) -> usize {
        let mut newly = 0usize;
        for (id, recipe) in &manager.recipes {
            if self.unlocked.contains(id) {
                continue;
            }
            let ingredients = recipe_ingredients(recipe);
            if ingredients.is_empty() {
                continue;
            }
            let matches = items.iter().any(|item| {
                let stack = ItemStack::new(item.clone(), 1);
                ingredients.iter().any(|ing| ing.test(&stack, &manager.tags))
            });
            if matches {
                self.unlocked.insert(id.clone());
                newly += 1;
            }
        }
        newly
    }
}

impl Default for RecipeBook {
    fn default() -> Self {
        Self::new()
    }
}

/// Pick a concrete item id that satisfies `ing` (used when the recipe book
/// fills a crafting grid from a recipe's ingredients). Tag ingredients
/// resolve to the first tagged item, matching MC's creative-menu lookup.
pub fn ingredient_sample(ing: &Ingredient, tags: &TagRegistry) -> Option<ItemId> {
    match ing {
        Ingredient::Item(id) => Some(id.clone()),
        Ingredient::Tag(tag) => tags.items_in(tag).and_then(|s| s.iter().next()).cloned(),
        Ingredient::Any(list) => list.iter().find_map(|i| ingredient_sample(i, tags)),
        Ingredient::Empty => None,
    }
}

/// All non-empty ingredients of a recipe (any variant).
fn recipe_ingredients(recipe: &Recipe) -> Vec<Ingredient> {
    let mut out = Vec::new();
    match recipe {
        Recipe::Shaped { pattern, .. } => {
            for ing in pattern {
                if !ing.is_empty() {
                    out.push(ing.clone());
                }
            }
        }
        Recipe::Shapeless { ingredients, .. } => {
            for ing in ingredients {
                if !ing.is_empty() {
                    out.push(ing.clone());
                }
            }
        }
        Recipe::Smelting { input, .. }
        | Recipe::Blasting { input, .. }
        | Recipe::Smoking { input, .. }
        | Recipe::CampfireCooking { input, .. }
        | Recipe::Stonecutting { input, .. } => {
            if !input.is_empty() {
                out.push(input.clone());
            }
        }
        Recipe::SmithingTransform {
            template,
            base,
            addition,
            ..
        } => {
            for ing in [template, base, addition] {
                if !ing.is_empty() {
                    out.push(ing.clone());
                }
            }
        }
        // MC unlocks the special pot recipe when the player picks up any
        // `#decorated_pot_ingredients` item.
        Recipe::DecoratedPot { .. } => {
            out.push(Ingredient::Tag("minecraft:decorated_pot_ingredients".to_string()));
        }
        // MC `SpecialRecipe.getIngredients()` is empty for the map
        // cloning/extending and book cloning recipes; nothing unlocks them.
        Recipe::MapCloning { .. }
        | Recipe::MapExtending { .. }
        | Recipe::BookCloning { .. } => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager_with_shaped() -> RecipeManager {
        let mut manager = RecipeManager::empty();
        manager.add(
            "minecraft:planks_from_oak",
            Recipe::Shapeless {
                ingredients: vec![Ingredient::Item(ItemId::new("minecraft:oak_log"))],
                result: ItemStack::new(ItemId::new("minecraft:oak_planks"), 4),
                group: String::new(),
            },
        );
        manager.add(
            "minecraft:stick",
            Recipe::Shaped {
                width: 1,
                height: 2,
                pattern: vec![
                    Ingredient::Tag("minecraft:planks".to_string()),
                    Ingredient::Tag("minecraft:planks".to_string()),
                ],
                result: ItemStack::new(ItemId::new("minecraft:stick"), 4),
                group: String::new(),
            },
        );
        manager
    }

    #[test]
    fn unlock_on_matching_item() {
        let manager = manager_with_shaped();
        let mut book = RecipeBook::new();
        let n = book.on_inventory_changed(&manager, &[ItemId::new("minecraft:oak_log")]);
        assert_eq!(n, 1);
        assert!(book.is_unlocked("minecraft:planks_from_oak"));
        assert!(!book.is_unlocked("minecraft:stick"));
    }

    #[test]
    fn no_double_unlock() {
        let manager = manager_with_shaped();
        let mut book = RecipeBook::new();
        book.on_inventory_changed(&manager, &[ItemId::new("minecraft:oak_log")]);
        let n = book.on_inventory_changed(&manager, &[ItemId::new("minecraft:oak_log")]);
        assert_eq!(n, 0);
        assert_eq!(book.unlocked_count(), 1);
    }

    #[test]
    fn unrelated_item_unlocks_nothing() {
        let manager = manager_with_shaped();
        let mut book = RecipeBook::new();
        let n = book.on_inventory_changed(&manager, &[ItemId::new("minecraft:dirt")]);
        assert_eq!(n, 0);
    }

    #[test]
    fn tag_ingredient_unlocks_via_tag_registry() {
        let mut manager = manager_with_shaped();
        manager.tags.add("minecraft:planks", ItemId::new("minecraft:oak_planks"));
        let mut book = RecipeBook::new();
        let n = book.on_inventory_changed(&manager, &[ItemId::new("minecraft:oak_planks")]);
        assert_eq!(n, 1);
        assert!(book.is_unlocked("minecraft:stick"));
    }
}
