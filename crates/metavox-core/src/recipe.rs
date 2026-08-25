//! Recipe system — MC RecipeManager + matching engine.
//!
//! Loads vanilla recipe JSONs and implements MC's exact matching algorithms:
//! - Shaped: trimmed grid + mirror check
//! - Shapeless: bipartite max-matching

use crate::item::{ItemId, ItemStack};
use crate::tags::TagRegistry;
use metavox_data::{FileToIdConverter, ResourceManager};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Ingredient {
    Item(ItemId),
    Tag(String),
    Any(Vec<Ingredient>),
    Empty,
}

impl Ingredient {
    pub fn test(&self, stack: &ItemStack, tags: &TagRegistry) -> bool {
        if stack.is_empty() {
            return matches!(self, Ingredient::Empty);
        }
        match self {
            Ingredient::Item(id) => stack.item == *id,
            Ingredient::Tag(tag) => tags.contains(tag, &stack.item),
            Ingredient::Any(list) => list.iter().any(|i| i.test(stack, tags)),
            Ingredient::Empty => false,
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Ingredient::Empty)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecipeType {
    Crafting,
    Smelting,
    Blasting,
    Smoking,
    CampfireCooking,
    Stonecutting,
    SmithingTransform,
}

#[derive(Debug, Clone)]
pub enum Recipe {
    Shaped {
        width: u8,
        height: u8,
        pattern: Vec<Ingredient>,
        result: ItemStack,
        group: String,
    },
    Shapeless {
        ingredients: Vec<Ingredient>,
        result: ItemStack,
        group: String,
    },
    Smelting {
        input: Ingredient,
        result: ItemStack,
        xp: f32,
        time: u32,
    },
    Blasting {
        input: Ingredient,
        result: ItemStack,
        xp: f32,
        time: u32,
    },
    Smoking {
        input: Ingredient,
        result: ItemStack,
        xp: f32,
        time: u32,
    },
    CampfireCooking {
        input: Ingredient,
        result: ItemStack,
        xp: f32,
        time: u32,
    },
    Stonecutting {
        input: Ingredient,
        result: ItemStack,
    },
    SmithingTransform {
        template: Ingredient,
        base: Ingredient,
        addition: Ingredient,
        result: ItemStack,
    },
    /// MC `DecoratedPotRecipe` (custom/special recipe, `crafting_decorated_pot`):
    /// four items in the 3×3 diamond slots, each in `#decorated_pot_ingredients`,
    /// assemble into a decorated_pot carrying the `pot_decorations` component.
    DecoratedPot { group: String },
    /// MC `MapCloningRecipe` (custom/special recipe, `crafting_special_mapcloning`):
    /// exactly one filled map plus any number of empty maps and nothing else;
    /// assemble copies the filled map with count = empty maps + 1 (all share
    /// the same map data).
    MapCloning { group: String },
    /// MC `MapExtendingRecipe` (shaped special recipe, `crafting_special_mapextending`):
    /// the 8-paper ring around a filled map; assemble returns the filled map
    /// with `MapPostProcessing::SCALE` (consumed by `onCraftedPostProcess`).
    MapExtending {
        group: String,
        width: u8,
        height: u8,
        pattern: Vec<Ingredient>,
    },
    /// MC `BookCloningRecipe` (custom/special recipe, `crafting_special_bookcloning`):
    /// exactly one written book (has WRITTEN_BOOK_CONTENT) plus ≥ 1 item in
    /// `#book_cloning_target` (1.21.11: writable_book only); assemble copies
    /// the written book with count = targets and generation+1 (EMPTY when
    /// generation ≥ 2 — `tryCraftCopy`); the original written book stays in
    /// the grid (`getRemainingItems`).
    BookCloning { group: String },
}

impl Recipe {
    pub fn recipe_type(&self) -> RecipeType {
        match self {
            Recipe::Shaped { .. } | Recipe::Shapeless { .. } | Recipe::DecoratedPot { .. }
            | Recipe::MapCloning { .. } | Recipe::MapExtending { .. }
            | Recipe::BookCloning { .. } => RecipeType::Crafting,
            Recipe::Smelting { .. } => RecipeType::Smelting,
            Recipe::Blasting { .. } => RecipeType::Blasting,
            Recipe::Smoking { .. } => RecipeType::Smoking,
            Recipe::CampfireCooking { .. } => RecipeType::CampfireCooking,
            Recipe::Stonecutting { .. } => RecipeType::Stonecutting,
            Recipe::SmithingTransform { .. } => RecipeType::SmithingTransform,
        }
    }

    pub fn result(&self) -> &ItemStack {
        match self {
            Recipe::Shaped { result, .. }
            | Recipe::Shapeless { result, .. }
            | Recipe::Smelting { result, .. }
            | Recipe::Blasting { result, .. }
            | Recipe::Smoking { result, .. }
            | Recipe::CampfireCooking { result, .. }
            | Recipe::Stonecutting { result, .. }
            | Recipe::SmithingTransform { result, .. } => result,
            // MC `CustomRecipe.getResultItem()` → EMPTY: the pot's result is
            // assembled per-grid via `RecipeManager::assemble`. The map
            // specials and book cloning likewise assemble from the grid
            // (MapExtending is a ShapedRecipe whose JSON result is never used).
            Recipe::DecoratedPot { .. }
            | Recipe::MapCloning { .. }
            | Recipe::MapExtending { .. }
            | Recipe::BookCloning { .. } => {
                static EMPTY: std::sync::OnceLock<ItemStack> = std::sync::OnceLock::new();
                EMPTY.get_or_init(ItemStack::empty)
            }
        }
    }

    /// MC's `AbstractCookingRecipe.cookingTime()` (default 200 for non-cooking types).
    pub fn cooking_time(&self) -> u32 {
        match self {
            Recipe::Smelting { time, .. }
            | Recipe::Blasting { time, .. }
            | Recipe::Smoking { time, .. }
            | Recipe::CampfireCooking { time, .. } => *time,
            _ => 200,
        }
    }

    /// MC's `AbstractCookingRecipe.experience()` (0 for non-cooking types).
    pub fn experience(&self) -> f32 {
        match self {
            Recipe::Smelting { xp, .. }
            | Recipe::Blasting { xp, .. }
            | Recipe::Smoking { xp, .. }
            | Recipe::CampfireCooking { xp, .. } => *xp,
            _ => 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RecipeManager {
    pub recipes: Vec<(String, Recipe)>,
    by_type: HashMap<RecipeType, Vec<usize>>,
    pub tags: TagRegistry,
}

impl RecipeManager {
    pub fn empty() -> Self {
        Self {
            recipes: Vec::new(),
            by_type: HashMap::new(),
            tags: TagRegistry::empty(),
        }
    }

    /// Insert a single recipe, keeping the type index consistent.
    pub fn add(&mut self, id: &str, recipe: Recipe) {
        let idx = self.recipes.len();
        self.by_type.entry(recipe.recipe_type()).or_default().push(idx);
        self.recipes.push((id.to_string(), recipe));
    }

    /// MC RecipeManager.prepare(): scan recipe/*.json via FileToIdConverter.
    pub fn from_resources(rm: &ResourceManager, tags: TagRegistry) -> Self {
        let converter = FileToIdConverter::json("recipe");
        let map = converter.list_matching(rm);
        let mut recipes: Vec<(String, Recipe)> = Vec::new();

        for (file_id, resource) in &map {
            let logical_id = converter.file_to_id(file_id);
            let id = logical_id.to_string();
            let Ok(content) = resource.read_to_string() else { continue };
            if let Some(recipe) = Self::parse_recipe(&content) {
                recipes.push((id, recipe));
            }
        }

        let mut by_type: HashMap<RecipeType, Vec<usize>> = HashMap::new();
        for (i, (_, recipe)) in recipes.iter().enumerate() {
            by_type.entry(recipe.recipe_type()).or_default().push(i);
        }

        tracing::info!("Loaded {} recipes", recipes.len());
        Self { recipes, by_type, tags }
    }

    fn parse_recipe(json_str: &str) -> Option<Recipe> {
        let json: serde_json::Value = serde_json::from_str(json_str).ok()?;
        let rtype = json.get("type")?.as_str()?;

        match rtype {
            "minecraft:crafting_shaped" => Self::parse_shaped(&json),
            "minecraft:crafting_shapeless" => Self::parse_shapeless(&json),
            "minecraft:smelting" => Self::parse_cooking(&json, RecipeType::Smelting),
            "minecraft:blasting" => Self::parse_cooking(&json, RecipeType::Blasting),
            "minecraft:smoking" => Self::parse_cooking(&json, RecipeType::Smoking),
            "minecraft:campfire_cooking" => Self::parse_cooking(&json, RecipeType::CampfireCooking),
            "minecraft:stonecutting" => Self::parse_stonecutting(&json),
            "minecraft:smithing_transform" => Self::parse_smithing(&json),
            "minecraft:crafting_decorated_pot" => Some(Recipe::DecoratedPot { group: String::new() }),
            "minecraft:crafting_special_mapcloning" => Some(Recipe::MapCloning { group: String::new() }),
            "minecraft:crafting_special_mapextending" => {
                // MC `MapExtendingRecipe` hardcodes the pattern in the
                // constructor (`ShapedRecipePattern.of(# = paper, x = filled_map,
                // "###","#x#","###")`) — the JSON carries no key/pattern.
                let paper = Ingredient::Item(ItemId::new("minecraft:paper"));
                let filled = Ingredient::Item(ItemId::new("minecraft:filled_map"));
                Some(Recipe::MapExtending {
                    group: String::new(),
                    width: 3,
                    height: 3,
                    pattern: vec![
                        paper.clone(), paper.clone(), paper.clone(),
                        paper.clone(), filled, paper.clone(),
                        paper.clone(), paper.clone(), paper,
                    ],
                })
            }
            "minecraft:crafting_special_bookcloning" => Some(Recipe::BookCloning { group: String::new() }),
            _ => None,
        }
    }

    fn parse_ingredient(val: &serde_json::Value) -> Ingredient {
        match val {
            serde_json::Value::String(s) => {
                if let Some(tag) = s.strip_prefix('#') {
                    Ingredient::Tag(tag.to_string())
                } else {
                    Ingredient::Item(ItemId::new(s))
                }
            }
            serde_json::Value::Object(obj) => {
                if let Some(id) = obj.get("id").and_then(|v| v.as_str()) {
                    Ingredient::Item(ItemId::new(id))
                } else if let Some(tag) = obj.get("tag").and_then(|v| v.as_str()) {
                    Ingredient::Tag(tag.to_string())
                } else {
                    Ingredient::Empty
                }
            }
            serde_json::Value::Array(arr) => {
                let items: Vec<Ingredient> = arr.iter().map(Self::parse_ingredient).collect();
                if items.len() == 1 {
                    items.into_iter().next().unwrap()
                } else {
                    Ingredient::Any(items)
                }
            }
            _ => Ingredient::Empty,
        }
    }

    fn parse_result(val: &serde_json::Value) -> ItemStack {
        match val {
            serde_json::Value::String(s) => ItemStack::new(ItemId::new(s), 1),
            serde_json::Value::Object(obj) => {
                let id = obj.get("id").and_then(|v| v.as_str()).unwrap_or("minecraft:air");
                let count = obj.get("count").and_then(|v| v.as_i64()).unwrap_or(1) as i32;
                ItemStack::new(ItemId::new(id), count)
            }
            _ => ItemStack::empty(),
        }
    }

    fn parse_shaped(json: &serde_json::Value) -> Option<Recipe> {
        let pattern_arr = json.get("pattern")?.as_array()?;
        let key_map = json.get("key").and_then(|k| k.as_object());
        let result = Self::parse_result(json.get("result")?);
        let group = json.get("group").and_then(|g| g.as_str()).unwrap_or("").to_string();

        let height = pattern_arr.len() as u8;
        let width = pattern_arr.first()?.as_str()?.len() as u8;

        let mut pattern = Vec::with_capacity((width as usize) * (height as usize));
        for row in pattern_arr {
            let row_str = row.as_str()?;
            for ch in row_str.chars() {
                if ch == ' ' {
                    pattern.push(Ingredient::Empty);
                } else {
                    let ing = key_map
                        .and_then(|m| m.get(&ch.to_string()))
                        .map(Self::parse_ingredient)
                        .unwrap_or(Ingredient::Empty);
                    pattern.push(ing);
                }
            }
        }

        Some(Recipe::Shaped {
            width,
            height,
            pattern,
            result,
            group,
        })
    }

    fn parse_shapeless(json: &serde_json::Value) -> Option<Recipe> {
        let ingredients_arr = json.get("ingredients")?.as_array()?;
        let result = Self::parse_result(json.get("result")?);
        let group = json.get("group").and_then(|g| g.as_str()).unwrap_or("").to_string();

        let ingredients: Vec<Ingredient> = ingredients_arr.iter().map(Self::parse_ingredient).collect();

        Some(Recipe::Shapeless {
            ingredients,
            result,
            group,
        })
    }

    fn parse_cooking(json: &serde_json::Value, rtype: RecipeType) -> Option<Recipe> {
        let ingredient = Self::parse_ingredient(json.get("ingredient")?);
        let result = Self::parse_result(json.get("result")?);
        let xp = json.get("experience").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        // MC serializer defaults: smelting 200, campfire 600, blasting/smoking 100.
        let default_time = match rtype {
            RecipeType::Smelting => 200,
            RecipeType::CampfireCooking => 600,
            _ => 100,
        };
        let time = json.get("cookingtime").and_then(|v| v.as_u64()).unwrap_or(default_time) as u32;

        Some(match rtype {
            RecipeType::Smelting => Recipe::Smelting { input: ingredient, result, xp, time },
            RecipeType::Blasting => Recipe::Blasting { input: ingredient, result, xp, time },
            RecipeType::Smoking => Recipe::Smoking { input: ingredient, result, xp, time },
            RecipeType::CampfireCooking => Recipe::CampfireCooking { input: ingredient, result, xp, time },
            _ => return None,
        })
    }

    fn parse_stonecutting(json: &serde_json::Value) -> Option<Recipe> {
        let input = Self::parse_ingredient(json.get("ingredient")?);
        let result = Self::parse_result(json.get("result")?);
        Some(Recipe::Stonecutting { input, result })
    }

    fn parse_smithing(json: &serde_json::Value) -> Option<Recipe> {
        let template = json.get("template").map(Self::parse_ingredient).unwrap_or(Ingredient::Empty);
        let base = Self::parse_ingredient(json.get("base")?);
        let addition = Self::parse_ingredient(json.get("addition")?);
        let result = Self::parse_result(json.get("result")?);
        Some(Recipe::SmithingTransform {
            template,
            base,
            addition,
            result,
        })
    }

    // ── Matching ──────────────────────────────────────────────────

    /// Find a crafting recipe matching the given grid (MC CraftingMenu.slotChangedCraftingGrid).
    pub fn find_crafting(&self, grid: &[ItemStack], width: u8, height: u8) -> Option<&Recipe> {
        let indices = self.by_type.get(&RecipeType::Crafting)?;
        for &idx in indices {
            let (_, recipe) = &self.recipes[idx];
            if self.matches_crafting(recipe, grid, width, height) {
                return Some(recipe);
            }
        }
        None
    }

    fn matches_crafting(&self, recipe: &Recipe, grid: &[ItemStack], width: u8, height: u8) -> bool {
        match recipe {
            Recipe::Shaped {
                width: rw,
                height: rh,
                pattern,
                ..
            } => self.matches_shaped(pattern, *rw, *rh, grid, width, height),
            Recipe::Shapeless { ingredients, .. } => {
                self.matches_shapeless(ingredients, grid, width, height)
            }
            // MC `DecoratedPotRecipe.matches`: a 3×3 grid with exactly four
            // items in the diamond slots (1,0)/(0,1)/(2,1)/(1,2), each in
            // `#decorated_pot_ingredients`.
            Recipe::DecoratedPot { .. } => {
                if width != 3 || height != 3 {
                    return false;
                }
                let count = grid
                    .iter()
                    .take(9)
                    .filter(|s| !s.is_empty())
                    .count();
                if count != 4 {
                    return false;
                }
                for (x, y) in [(1usize, 0usize), (0, 1), (2, 1), (1, 2)] {
                    let stack = &grid[x + y * 3];
                    if stack.is_empty()
                        || !self
                            .tags
                            .contains("minecraft:decorated_pot_ingredients", &stack.item)
                    {
                        return false;
                    }
                }
                true
            }
            // MC `MapCloningRecipe.matches`: ≥ 2 items, exactly one filled
            // map (has MAP_ID) + ≥ 1 empty map, no other items.
            Recipe::MapCloning { .. } => {
                if grid
                    .iter()
                    .take(9)
                    .filter(|s| !s.is_empty())
                    .count()
                    < 2
                {
                    return false;
                }
                let mut filled = 0;
                let mut empty_maps = 0;
                for s in grid.iter().take(9) {
                    if s.is_empty() {
                        continue;
                    }
                    if s.components.map_id().is_some() {
                        filled += 1;
                    } else if s.item.0 == "minecraft:map" {
                        empty_maps += 1;
                    } else {
                        return false;
                    }
                }
                filled == 1 && empty_maps >= 1
            }
            // MC `MapExtendingRecipe.matches`: the shaped paper ring plus the
            // data checks (saved data exists, not an exploration map,
            // scale < 4) — the data gates live in the app layer, which owns
            // the map store (crafting_ui applies them before showing the result).
            Recipe::MapExtending { width: rw, height: rh, pattern, .. } => {
                self.matches_shaped(pattern, *rw, *rh, grid, width, height)
            }
            // MC `BookCloningRecipe.matches`: ≥ 2 items, exactly one stack
            // carrying WRITTEN_BOOK_CONTENT, every other item in
            // `#book_cloning_target` (1.21.11: writable_book).
            Recipe::BookCloning { .. } => {
                if grid
                    .iter()
                    .take(9)
                    .filter(|s| !s.is_empty())
                    .count()
                    < 2
                {
                    return false;
                }
                let mut written = false;
                let mut targets = false;
                for s in grid.iter().take(9) {
                    if s.is_empty() {
                        continue;
                    }
                    if s.components.written_book().is_some() {
                        if written {
                            return false;
                        }
                        written = true;
                    } else {
                        if !self
                            .tags
                            .contains("minecraft:book_cloning_target", &s.item)
                        {
                            return false;
                        }
                        targets = true;
                    }
                }
                written && targets
            }
            _ => false,
        }
    }

    /// MC `Recipe.assemble` — build the result stack for a matched recipe.
    /// The special pot recipe produces a decorated_pot carrying its four
    /// diamond-slot items as the `pot_decorations` component.
    pub fn assemble(&self, recipe: &Recipe, grid: &[ItemStack], width: u8) -> ItemStack {
        match recipe {
            Recipe::DecoratedPot { .. } => {
                // MC `DecoratedPotRecipe.assemble`: back (1,0), left (0,1),
                // right (2,1), front (1,2).
                let item_at = |x: usize, y: usize| -> Option<crate::item::ItemId> {
                    let stack = &grid[x + y * width as usize];
                    if stack.is_empty() {
                        None
                    } else {
                        Some(stack.item.clone())
                    }
                };
                let decorations = crate::component::PotDecorationsComponent {
                    back: item_at(1, 0),
                    left: item_at(0, 1),
                    right: item_at(2, 1),
                    front: item_at(1, 2),
                };
                let mut pot = ItemStack::new(ItemId::new("minecraft:decorated_pot"), 1);
                pot.components.set(
                    crate::component::ComponentType::PotDecorations,
                    crate::component::ComponentValue::PotDecorations(decorations),
                );
                pot
            }
            // MC `MapCloningRecipe.assemble`: `filledMap.copyWithCount(emptyMaps + 1)`.
            Recipe::MapCloning { .. } => {
                let mut filled: Option<ItemStack> = None;
                let mut empty_maps = 0;
                for s in grid.iter().take(9) {
                    if s.is_empty() {
                        continue;
                    }
                    if s.components.map_id().is_some() {
                        if filled.is_some() {
                            return ItemStack::empty();
                        }
                        filled = Some(s.clone());
                    } else {
                        empty_maps += 1;
                    }
                }
                match filled {
                    Some(mut f) if empty_maps >= 1 => {
                        f.count = empty_maps + 1;
                        f
                    }
                    _ => ItemStack::empty(),
                }
            }
            // MC `MapExtendingRecipe.assemble`: `findFilledMap().copyWithCount(1)`
            // + `MAP_POST_PROCESSING = SCALE` (applied by the server's
            // `onCraftedPostProcess` when the crafted stack is synced).
            Recipe::MapExtending { .. } => match grid.iter().find(|s| s.components.map_id().is_some()) {
                Some(f) => {
                    let mut r = f.clone();
                    r.count = 1;
                    r.components.set(
                        crate::component::ComponentType::MapPostProcessing,
                        crate::component::ComponentValue::MapPostProcessing(
                            crate::map::MapPostProcessing::Scale,
                        ),
                    );
                    r
                }
                None => ItemStack::empty(),
            },
            // MC `BookCloningRecipe.assemble`: the written book
            // `copyWithCount(i)` (i = target count) with
            // `WrittenBookContent.tryCraftCopy()` — null (→ EMPTY) when
            // generation ≥ 2 ("copies of copies cannot be copied").
            Recipe::BookCloning { .. } => {
                let mut written: Option<ItemStack> = None;
                let mut targets = 0;
                for s in grid.iter().take(9) {
                    if s.is_empty() {
                        continue;
                    }
                    if s.components.written_book().is_some() {
                        if written.is_some() {
                            return ItemStack::empty();
                        }
                        written = Some(s.clone());
                    } else {
                        if !self
                            .tags
                            .contains("minecraft:book_cloning_target", &s.item)
                        {
                            return ItemStack::empty();
                        }
                        targets += 1;
                    }
                }
                match written {
                    Some(mut w) if targets >= 1 => {
                        let gen = w
                            .components
                            .written_book()
                            .map(|c| c.generation)
                            .unwrap_or(0);
                        if gen >= 2 {
                            return ItemStack::empty();
                        }
                        w.count = targets;
                        if let Some(crate::component::ComponentValue::WrittenBookContent(
                            content,
                        )) = w.components.get(crate::component::ComponentType::WrittenBookContent)
                        {
                            let mut copy = content.clone();
                            copy.generation += 1;
                            w.components.set(
                                crate::component::ComponentType::WrittenBookContent,
                                crate::component::ComponentValue::WrittenBookContent(copy),
                            );
                        }
                        w
                    }
                    _ => ItemStack::empty(),
                }
            }
            _ => recipe.result().clone(),
        }
    }

    /// MC `Recipe.getRemainingItems` — per-grid-slot stacks that survive
    /// crafting. All recipes consume their input except `BookCloningRecipe`,
    /// which keeps the original written book (the cloning template).
    pub fn get_remaining_items(&self, recipe: &Recipe, grid: &[ItemStack], _width: u8) -> Vec<ItemStack> {
        match recipe {
            Recipe::BookCloning { .. } => grid
                .iter()
                .map(|s| {
                    if s.components.written_book().is_some() {
                        let mut kept = s.clone();
                        kept.count = 1;
                        kept
                    } else {
                        ItemStack::empty()
                    }
                })
                .collect(),
            _ => vec![ItemStack::empty(); grid.len()],
        }
    }

    /// MC ShapedRecipePattern.matches — trim grid, check dimensions, try normal + mirror.
    fn matches_shaped(
        &self,
        pattern: &[Ingredient],
        rw: u8,
        rh: u8,
        grid: &[ItemStack],
        gw: u8,
        gh: u8,
    ) -> bool {
        // Trim grid to bounding box of non-empty slots.
        let (trim_w, trim_h, off_x, off_y) = Self::trim_grid(grid, gw, gh);
        if trim_w == 0 || trim_h == 0 {
            return false;
        }
        if trim_w != rw || trim_h != rh {
            return false;
        }

        // Count non-empty ingredients for fast-fail.
        let recipe_count = pattern.iter().filter(|i| !i.is_empty()).count();
        let grid_count = grid
            .iter()
            .take((gw as usize) * (gh as usize))
            .filter(|s| !s.is_empty())
            .count();
        if recipe_count != grid_count {
            return false;
        }

        // Try normal match.
        if self.matches_shaped_at(pattern, rw, grid, gw, off_x, off_y, false) {
            return true;
        }
        // Try mirrored.
        self.matches_shaped_at(pattern, rw, grid, gw, off_x, off_y, true)
    }

    fn matches_shaped_at(
        &self,
        pattern: &[Ingredient],
        rw: u8,
        grid: &[ItemStack],
        gw: u8,
        off_x: u8,
        off_y: u8,
        mirror: bool,
    ) -> bool {
        let rh = (pattern.len() as u8) / rw;
        for y in 0..rh {
            for x in 0..rw {
                let px = if mirror { rw - 1 - x } else { x };
                let ing = &pattern[(px + y * rw) as usize];
                let gx = off_x + x;
                let gy = off_y + y;
                let stack = &grid[(gx + gy * gw) as usize];
                if ing.is_empty() {
                    if !stack.is_empty() {
                        return false;
                    }
                } else if !ing.test(stack, &self.tags) {
                    return false;
                }
            }
        }
        true
    }

    /// MC ShapelessRecipe.matches — bipartite matching (augmenting path).
    fn matches_shapeless(
        &self,
        ingredients: &[Ingredient],
        grid: &[ItemStack],
        gw: u8,
        gh: u8,
    ) -> bool {
        let items: Vec<&ItemStack> = grid
            .iter()
            .take((gw as usize) * (gh as usize))
            .filter(|s| !s.is_empty())
            .collect();

        if items.len() != ingredients.len() {
            return false;
        }
        if items.is_empty() {
            return ingredients.is_empty();
        }

        let n = ingredients.len();
        // match_item[i] = which ingredient index claims item i.
        let mut match_item: Vec<Option<usize>> = vec![None; n];

        for j in 0..n {
            let mut visited = vec![false; n];
            if !self.augment_path(j, ingredients, &items, &mut match_item, &mut visited) {
                return false;
            }
        }
        true
    }

    fn augment_path(
        &self,
        j: usize,
        ingredients: &[Ingredient],
        items: &[&ItemStack],
        match_item: &mut [Option<usize>],
        visited: &mut [bool],
    ) -> bool {
        for i in 0..items.len() {
            if visited[i] || !ingredients[j].test(items[i], &self.tags) {
                continue;
            }
            visited[i] = true;
            if match_item[i].is_none()
                || self.augment_path(match_item[i].unwrap(), ingredients, items, match_item, visited)
            {
                match_item[i] = Some(j);
                return true;
            }
        }
        false
    }

    /// Find a smelting/blasting/smoking/campfire recipe for the given input.
    pub fn find_cooking(&self, input: &ItemStack, rtype: RecipeType) -> Option<&Recipe> {
        self.find_cooking_with_id(input, rtype).map(|(_, recipe)| recipe)
    }

    /// Like `find_cooking`, but also returns the recipe id (MC's
    /// `RecipeHolder.id()`) — needed for the furnace `recipesUsed` map.
    pub fn find_cooking_with_id<'a>(
        &'a self,
        input: &ItemStack,
        rtype: RecipeType,
    ) -> Option<(&'a str, &'a Recipe)> {
        let indices = self.by_type.get(&rtype)?;
        for &idx in indices {
            let (id, recipe) = &self.recipes[idx];
            let ing = match recipe {
                Recipe::Smelting { input: i, .. }
                | Recipe::Blasting { input: i, .. }
                | Recipe::Smoking { input: i, .. }
                | Recipe::CampfireCooking { input: i, .. } => i,
                _ => continue,
            };
            if ing.test(input, &self.tags) {
                return Some((id.as_str(), recipe));
            }
        }
        None
    }

    /// Look up a recipe by its id (MC's `RecipeManager.byKey`).
    pub fn recipe_by_id(&self, id: &str) -> Option<(&str, &Recipe)> {
        self.recipes
            .iter()
            .find(|(rid, _)| rid.as_str() == id)
            .map(|(id, recipe)| (id.as_str(), recipe))
    }

    /// Find all stonecutting recipes for the given input.
    pub fn find_stonecutting(&self, input: &ItemStack) -> Vec<&Recipe> {
        let mut results = Vec::new();
        if let Some(indices) = self.by_type.get(&RecipeType::Stonecutting) {
            for &idx in indices {
                let (_, recipe) = &self.recipes[idx];
                if let Recipe::Stonecutting { input: ing, .. } = recipe {
                    if ing.test(input, &self.tags) {
                        results.push(recipe);
                    }
                }
            }
        }
        results
    }

    /// Trim a grid to the bounding box of non-empty slots.
    /// Returns (width, height, offset_x, offset_y).
    fn trim_grid(grid: &[ItemStack], gw: u8, gh: u8) -> (u8, u8, u8, u8) {
        let mut min_x = gw;
        let mut min_y = gh;
        let mut max_x = 0_u8;
        let mut max_y = 0_u8;

        for y in 0..gh {
            for x in 0..gw {
                if !grid[(x + y * gw) as usize].is_empty() {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }

        if max_x < min_x || max_y < min_y {
            return (0, 0, 0, 0);
        }
        (max_x - min_x + 1, max_y - min_y + 1, min_x, min_y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::{ComponentType, ComponentValue, PotDecorationsComponent};

    fn pot_manager() -> RecipeManager {
        let mut manager = RecipeManager::empty();
        manager.add("minecraft:decorated_pot", Recipe::DecoratedPot { group: String::new() });
        for tag_item in [
            "minecraft:brick",
            "minecraft:angler_pottery_sherd",
            "minecraft:archer_pottery_sherd",
        ] {
            manager
                .tags
                .add("minecraft:decorated_pot_ingredients", ItemId::new(tag_item));
        }
        manager
    }

    fn grid3(placements: &[(usize, &str)]) -> Vec<ItemStack> {
        let mut grid = vec![ItemStack::empty(); 9];
        for &(i, id) in placements {
            grid[i] = ItemStack::new(ItemId::new(id), 1);
        }
        grid
    }

    #[test]
    fn decorated_pot_recipe_parses_special_type() {
        let recipe = RecipeManager::parse_recipe(
            r#"{"type":"minecraft:crafting_decorated_pot","group":""}"#,
        )
        .expect("special pot recipe parses");
        assert!(matches!(recipe, Recipe::DecoratedPot { .. }));
        assert_eq!(recipe.recipe_type(), RecipeType::Crafting);
        assert!(recipe.result().is_empty());
    }

    #[test]
    fn decorated_pot_matches_diamond_slots_only() {
        let manager = pot_manager();
        // MC `DecoratedPotRecipe.matches`: back (1,0), left (0,1), right
        // (2,1), front (1,2) — the diamond, not the corners.
        let diamond = grid3(&[(1, "minecraft:brick"), (3, "minecraft:angler_pottery_sherd"), (5, "minecraft:archer_pottery_sherd"), (7, "minecraft:brick")]);
        assert!(manager.find_crafting(&diamond, 3, 3).is_some());

        // Same four items in the corners do not match.
        let corners = grid3(&[(0, "minecraft:brick"), (2, "minecraft:angler_pottery_sherd"), (6, "minecraft:archer_pottery_sherd"), (8, "minecraft:brick")]);
        assert!(manager.find_crafting(&corners, 3, 3).is_none());

        // Four items but one outside the diamond does not match.
        let misplaced = grid3(&[(1, "minecraft:brick"), (3, "minecraft:angler_pottery_sherd"), (5, "minecraft:archer_pottery_sherd"), (0, "minecraft:brick")]);
        assert!(manager.find_crafting(&misplaced, 3, 3).is_none());

        // A non-tag item in a diamond slot does not match.
        let bad_item = grid3(&[(1, "minecraft:dirt"), (3, "minecraft:angler_pottery_sherd"), (5, "minecraft:archer_pottery_sherd"), (7, "minecraft:brick")]);
        assert!(manager.find_crafting(&bad_item, 3, 3).is_none());

        // 2×2 grids never match.
        let small = grid3(&[(1, "minecraft:brick"), (3, "minecraft:brick")]);
        assert!(manager.find_crafting(&small, 2, 2).is_none());
    }

    #[test]
    fn decorated_pot_assemble_builds_component() {
        let manager = pot_manager();
        let grid = grid3(&[(1, "minecraft:brick"), (3, "minecraft:angler_pottery_sherd"), (5, "minecraft:archer_pottery_sherd"), (7, "minecraft:brick")]);
        let recipe = manager
            .find_crafting(&grid, 3, 3)
            .expect("diamond grid matches");
        let pot = manager.assemble(recipe, &grid, 3);
        assert_eq!(pot.item.0, "minecraft:decorated_pot");
        let d = match pot
            .components
            .get(ComponentType::PotDecorations)
            .expect("pot carries the pot_decorations component")
        {
            ComponentValue::PotDecorations(d) => d,
            _ => panic!("wrong component value"),
        };
        assert_eq!(d.back.as_ref().map(|i| i.0.as_str()), Some("minecraft:brick"));
        assert_eq!(d.left.as_ref().map(|i| i.0.as_str()), Some("minecraft:angler_pottery_sherd"));
        assert_eq!(d.right.as_ref().map(|i| i.0.as_str()), Some("minecraft:archer_pottery_sherd"));
        assert_eq!(d.front.as_ref().map(|i| i.0.as_str()), Some("minecraft:brick"));
    }

    #[test]
    fn decorated_pot_component_roundtrips_serde() {
        let d = PotDecorationsComponent {
            back: Some(ItemId::new("minecraft:brick")),
            left: None,
            right: Some(ItemId::new("minecraft:archer_pottery_sherd")),
            front: Some(ItemId::new("minecraft:brick")),
        };
        let json = serde_json::to_string(&d).unwrap();
        let back: PotDecorationsComponent = serde_json::from_str(&json).unwrap();
        assert_eq!(back, d);
        assert!(!back.is_empty());
        assert!(PotDecorationsComponent::default().is_empty());
    }

    fn book_manager() -> RecipeManager {
        let mut manager = RecipeManager::empty();
        manager.add(
            "minecraft:book_cloning",
            Recipe::BookCloning { group: String::new() },
        );
        manager
            .tags
            .add("minecraft:book_cloning_target", ItemId::new("minecraft:writable_book"));
        manager
    }

    fn written_book(pages: Vec<&str>, generation: i32) -> ItemStack {
        let mut stack = ItemStack::new(ItemId::new("minecraft:written_book"), 1);
        stack.components.set(
            ComponentType::WrittenBookContent,
            ComponentValue::WrittenBookContent(crate::component::WrittenBookContentComponent {
                title: "Test".to_string(),
                filtered_title: None,
                author: "Player".to_string(),
                generation,
                pages: pages
                    .into_iter()
                    .map(|p| crate::component::WrittenBookPage {
                        text: p.to_string(),
                        filtered: None,
                    })
                    .collect(),
                resolved: true,
            }),
        );
        stack
    }

    fn written_at(idx: usize, generation: i32) -> Vec<ItemStack> {
        let mut grid = vec![ItemStack::empty(); 9];
        grid[idx] = written_book(vec!["page one"], generation);
        grid
    }

    #[test]
    fn book_cloning_recipe_parses_special_type() {
        let recipe = RecipeManager::parse_recipe(
            r#"{"type":"minecraft:crafting_special_bookcloning","category":"misc"}"#,
        )
        .expect("special book cloning recipe parses");
        assert!(matches!(recipe, Recipe::BookCloning { .. }));
        assert_eq!(recipe.recipe_type(), RecipeType::Crafting);
        assert!(recipe.result().is_empty());
    }

    #[test]
    fn book_cloning_matches_written_plus_targets() {
        let manager = book_manager();
        // MC `BookCloningRecipe.matches`: written book + ≥ 1 target.
        let mut grid = written_at(0, 0);
        grid[1] = ItemStack::new(ItemId::new("minecraft:writable_book"), 1);
        grid[2] = ItemStack::new(ItemId::new("minecraft:writable_book"), 1);
        assert!(manager.find_crafting(&grid, 3, 3).is_some());

        // A plain book is NOT in #book_cloning_target in 1.21.11.
        let mut grid = written_at(0, 0);
        grid[1] = ItemStack::new(ItemId::new("minecraft:book"), 1);
        assert!(manager.find_crafting(&grid, 3, 3).is_none());

        // A single written book is not enough (ingredientCount < 2).
        assert!(manager.find_crafting(&written_at(0, 0), 3, 3).is_none());

        // Two written books never match.
        let mut grid = written_at(0, 0);
        grid[1] = written_book(vec!["second"], 0);
        assert!(manager.find_crafting(&grid, 3, 3).is_none());

        // A random item alongside the written book does not match.
        let mut grid = written_at(0, 0);
        grid[1] = ItemStack::new(ItemId::new("minecraft:dirt"), 1);
        assert!(manager.find_crafting(&grid, 3, 3).is_none());
    }

    #[test]
    fn book_cloning_assemble_copies_with_generation_gate() {
        let manager = book_manager();
        let mut grid = written_at(0, 0);
        grid[1] = ItemStack::new(ItemId::new("minecraft:writable_book"), 1);
        grid[2] = ItemStack::new(ItemId::new("minecraft:writable_book"), 1);
        let recipe = manager
            .find_crafting(&grid, 3, 3)
            .expect("cloning grid matches");
        let copy = manager.assemble(recipe, &grid, 3);
        assert_eq!(copy.item.0, "minecraft:written_book");
        // MC `copyWithCount(i)` — count equals the number of targets.
        assert_eq!(copy.count, 2);
        let content = copy.components.written_book().expect("copy carries content");
        assert_eq!(content.generation, 1);
        assert_eq!(content.pages.len(), 1);

        // Generation 2 originals cannot be copied (`tryCraftCopy` → null).
        let mut grid = written_at(0, 2);
        grid[1] = ItemStack::new(ItemId::new("minecraft:writable_book"), 1);
        let recipe = manager
            .find_crafting(&grid, 3, 3)
            .expect("cloning grid matches");
        assert!(manager.assemble(recipe, &grid, 3).is_empty());
    }

    #[test]
    fn book_cloning_keeps_original_in_grid() {
        let manager = book_manager();
        let mut grid = written_at(0, 0);
        grid[1] = ItemStack::new(ItemId::new("minecraft:writable_book"), 1);
        let recipe = manager
            .find_crafting(&grid, 3, 3)
            .expect("cloning grid matches");
        let remaining = manager.get_remaining_items(recipe, &grid, 3);
        // MC `getRemainingItems`: the original written book survives,
        // everything else is consumed.
        assert_eq!(remaining.len(), 9);
        assert!(!remaining[0].is_empty());
        assert_eq!(remaining[0].item.0, "minecraft:written_book");
        assert_eq!(remaining[0].count, 1);
        for (i, r) in remaining.iter().enumerate().skip(1) {
            assert!(r.is_empty(), "slot {i} should be consumed");
        }
        // Non-cloning recipes keep nothing.
        let pot_manager = pot_manager();
        let mut pot_grid = grid3(&[(1, "minecraft:brick"), (3, "minecraft:brick"), (5, "minecraft:brick"), (7, "minecraft:brick")]);
        let pot_recipe = pot_manager
            .find_crafting(&pot_grid, 3, 3)
            .expect("pot grid matches");
        let pot_remaining = pot_manager.get_remaining_items(pot_recipe, &pot_grid, 3);
        assert!(pot_remaining.iter().all(ItemStack::is_empty));
    }
}
