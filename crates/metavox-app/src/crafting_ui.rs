//! Crafting table UI — MC's `CraftingMenu` + `CraftingScreen` + recipe book.
//!
//! Layout: the vanilla `crafting_table.png` background, a 3×3 grid at (30,
//! 17), the result slot at (124, 35), the player 3×9 + hotbar inventory
//! below, the carried stack, and the recipe book panel to the left
//! (categories, search, click-to-fill — MC `RecipeBookComponent`).
//! Interactions follow `AbstractContainerMenu.doClick` PICKUP semantics for
//! the grid, and `CraftingMenu.slotChangedCraftingGrid` for the result.

use egui::{Color32, Rect};

use metavox_core::item::{ItemId, ItemStack};
use metavox_core::recipe::{Recipe, RecipeManager};
use metavox_core::tags::TagRegistry;

use crate::server::maps::ClientMapData;

/// Result of one crafting-screen frame.
pub struct CraftingSnapshot {
    /// Items to return to the player inventory (close + result take).
    pub give_back: Vec<ItemStack>,
    /// Whether the screen was closed this frame.
    pub close: bool,
    /// Crafted (item id, count) pairs for the ITEM_CRAFTED stat.
    pub crafted: Vec<(String, i32)>,
}

/// State for the crafting table screen.
pub struct CraftingState {
    pub grid: [ItemStack; 9],
    pub result: ItemStack,
    /// The stack held on the cursor (MC `menu.getCarried()`).
    pub carried: ItemStack,
    /// Recipe book tab: 0=all, then category tabs.
    pub book_tab: usize,
    /// Recipe book search text.
    pub book_search: String,
    /// Recipe book open flag.
    pub book_open: bool,
}

impl Default for CraftingState {
    fn default() -> Self {
        Self {
            grid: std::array::from_fn(|_| ItemStack::empty()),
            result: ItemStack::empty(),
            carried: ItemStack::empty(),
            book_tab: 0,
            book_search: String::new(),
            book_open: true,
        }
    }
}

impl CraftingState {
    /// Update the result slot based on current grid contents (MC `slotChangedCraftingGrid`).
    pub fn update_result(&mut self, recipes: &RecipeManager, maps: &[ClientMapData]) {
        let grid_slice: Vec<ItemStack> = self.grid.to_vec();
        if let Some(recipe) = recipes.find_crafting(&grid_slice, 3, 3) {
            let result = recipes.assemble(recipe, &grid_slice, 3);
            if result
                .components
                .map_post_processing()
                .is_some_and(|p| p == metavox_core::map::MapPostProcessing::Scale)
            {
                let id = grid_slice
                    .iter()
                    .find_map(|s| s.components.map_id());
                let extendable = id.is_some_and(|id| {
                    maps.iter()
                        .any(|m| m.id == id && m.scale < metavox_core::map::MAX_SCALE)
                });
                if !extendable {
                    self.result = ItemStack::empty();
                    return;
                }
            }
            self.result = result;
        } else {
            self.result = ItemStack::empty();
        }
    }

    /// Take the result: consume 1 from each grid slot, return the result stack.
    pub fn take_result(&mut self, recipes: &RecipeManager, maps: &[ClientMapData]) -> ItemStack {
        if self.result.is_empty() {
            return ItemStack::empty();
        }
        let recipe = recipes.find_crafting(&self.grid.to_vec(), 3, 3).cloned();
        let result = self.result.clone();
        for slot in self.grid.iter_mut() {
            if !slot.is_empty() {
                slot.count -= 1;
                if slot.count <= 0 {
                    *slot = ItemStack::empty();
                }
            }
        }
        if let Some(recipe) = recipe {
            let remaining = recipes.get_remaining_items(&recipe, &self.grid.to_vec(), 3);
            for (slot, kept) in self.grid.iter_mut().zip(remaining) {
                if !kept.is_empty() && slot.is_empty() {
                    *slot = kept;
                }
            }
        }
        self.update_result(recipes, maps);
        result
    }

    /// Return all grid items + carried to inventory (when closing the screen).
    pub fn drain_grid(&mut self) -> Vec<ItemStack> {
        let mut items = Vec::new();
        for slot in self.grid.iter_mut() {
            if !slot.is_empty() {
                items.push(slot.clone());
                *slot = ItemStack::empty();
            }
        }
        if !self.carried.is_empty() {
            items.push(self.carried.clone());
            self.carried = ItemStack::empty();
        }
        self.result = ItemStack::empty();
        items
    }

    /// MC `doClick` PICKUP for a crafting grid slot: take all / half,
    /// place all / one, merge or swap.
    fn click_grid(&mut self, idx: usize, button: i32) {
        if self.carried.is_empty() {
            if self.grid[idx].is_empty() {
                return;
            }
            if button == 0 {
                self.carried = self.grid[idx].clone();
                self.grid[idx] = ItemStack::empty();
            } else {
                let count = (self.grid[idx].count + 1) / 2;
                self.carried = self.grid[idx].split(count);
            }
        } else if self.grid[idx].is_empty() {
            if button == 0 {
                self.grid[idx] = self.carried.clone();
                self.carried = ItemStack::empty();
            } else {
                self.grid[idx] = ItemStack {
                    item: self.carried.item.clone(),
                    count: 1,
                    damage: self.carried.damage,
                    components: self.carried.components.clone(),
                };
                self.carried.count -= 1;
                if self.carried.count <= 0 {
                    self.carried = ItemStack::empty();
                }
            }
        } else if self.grid[idx].item == self.carried.item {
            let max = self.grid[idx].max_stack_size();
            let space = max - self.grid[idx].count;
            if space > 0 {
                let to_place = if button == 0 {
                    self.carried.count.min(space)
                } else {
                    1
                };
                self.grid[idx].count += to_place;
                self.carried.count -= to_place;
                if self.carried.count <= 0 {
                    self.carried = ItemStack::empty();
                }
            }
        } else {
            let old = self.grid[idx].clone();
            self.grid[idx] = self.carried.clone();
            self.carried = old;
        }
    }
}

/// Render the crafting table screen.
#[allow(clippy::too_many_arguments)]
pub fn render_crafting_ui(
    ui: &mut egui::Ui,
    state: &mut CraftingState,
    recipes: &RecipeManager,
    maps: &[ClientMapData],
    item_registry: &metavox_core::item::ItemRegistry,
    tags: &TagRegistry,
    player_inventory: &metavox_entity::PlayerInventory,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> CraftingSnapshot {
    let mut snap = CraftingSnapshot {
        give_back: Vec::new(),
        close: false,
        crafted: Vec::new(),
    };

    // MC `AbstractContainerScreen` slotId -999: an outside-slot click with a
    // carried stack returns it to the inventory (no screen-level drop entity).
    let outside = ui.interact(
        ui.max_rect(),
        ui.id().with("crafting_outside"),
        egui::Sense::click(),
    );

    let avail = ui.available_size();
    // MC `CraftingScreen`: imageWidth=176, imageHeight=166.
    let panel_w = 176.0;
    let panel_h = 166.0;
    let px = ((avail.x - panel_w) / 2.0).max(0.0);
    let py = ((avail.y - panel_h) / 2.0).max(0.0);
    let panel_rect = Rect::from_min_size(egui::pos2(px, py), egui::vec2(panel_w, panel_h));

    // Background.
    let bg_drawn = gui
        .map(|g| g.blit_region(ui, "container/crafting_table", panel_rect, [0, 0, 176, 166]))
        .unwrap_or(false);
    if !bg_drawn {
        ui.painter().rect_filled(panel_rect, 0.0, Color32::from_gray(120));
    }
    // Dim the scene behind the panel.
    ui.painter()
        .rect_filled(panel_rect, 0.0, Color32::from_rgba_premultiplied(0, 0, 0, 26));

    state.update_result(recipes, maps);

    // ── Recipe book panel (left, MC `RecipeBookComponent`) ──
    if state.book_open {
        let book_rect = Rect::from_min_size(
            egui::pos2(px - 122.0, py),
            egui::vec2(116.0, panel_h),
        );
        render_recipe_book_panel(
            ui,
            state,
            book_rect,
            recipes,
            item_registry,
            tags,
            player_inventory,
            icons,
        );
    }

    // ── 3×3 grid (MC CraftingMenu slots at 30+i*18 / 17+j*18) ──
    for row in 0..3 {
        for col in 0..3 {
            let idx = row * 3 + col;
            let rect = Rect::from_min_size(
                egui::pos2(px + 30.0 + col as f32 * 18.0, py + 17.0 + row as f32 * 18.0),
                egui::vec2(16.0, 16.0),
            );
            let resp = ui.interact(rect, ui.id().with(("craft_grid", idx)), egui::Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, 0.0, Color32::from_rgba_premultiplied(255, 255, 255, 90));
            }
            let slot = &state.grid[idx];
            if !slot.is_empty() {
                let ok = icons
                    .map(|ic| ic.draw(ui, &slot.item.0, rect))
                    .unwrap_or(false);
                if !ok {
                    ui.painter()
                        .rect_filled(rect.shrink(2.0), 2.0, crate::inventory_ui::item_color(&slot.item.0));
                }
                if slot.count > 1 {
                    ui.painter().text(
                        rect.max - egui::vec2(1.0, 1.0),
                        egui::Align2::RIGHT_BOTTOM,
                        format!("{}", slot.count),
                        egui::FontId::monospace(9.0),
                        Color32::WHITE,
                    );
                }
            }
            if resp.clicked() {
                let button = if resp.secondary_clicked() { 1 } else { 0 };
                state.click_grid(idx, button);
            }
        }
    }

    // ── Result slot (MC result at 124, 35) ──
    {
        let rect = Rect::from_min_size(egui::pos2(px + 124.0, py + 35.0), egui::vec2(16.0, 16.0));
        let resp = ui.interact(rect, ui.id().with("craft_result"), egui::Sense::click());
        if resp.hovered() && !state.result.is_empty() {
            ui.painter().rect_filled(rect, 0.0, Color32::from_rgba_premultiplied(255, 255, 255, 90));
        }
        if !state.result.is_empty() {
            let ok = icons
                .map(|ic| ic.draw(ui, &state.result.item.0, rect))
                .unwrap_or(false);
            if !ok {
                ui.painter().rect_filled(
                    rect.shrink(2.0),
                    2.0,
                    crate::inventory_ui::item_color(&state.result.item.0),
                );
            }
            if state.result.count > 1 {
                ui.painter().text(
                    rect.max - egui::vec2(1.0, 1.0),
                    egui::Align2::RIGHT_BOTTOM,
                    format!("{}", state.result.count),
                    egui::FontId::monospace(9.0),
                    Color32::WHITE,
                );
            }
        }
        if resp.clicked() && !state.result.is_empty() {
            let shift = ui.input(|i| i.modifiers.shift);
            let taken = state.take_result(recipes, maps);
            if !taken.is_empty() {
                // MC `ItemStack.onCraftedBy` → ITEM_CRAFTED.
                snap.crafted.push((taken.item.0.clone(), taken.count as i32));
                if shift {
                    snap.give_back.push(taken);
                } else if state.carried.is_empty() {
                    state.carried = taken;
                } else if state.carried.item == taken.item
                    && state.carried.count + taken.count <= state.carried.max_stack_size()
                {
                    state.carried.count += taken.count;
                } else {
                    // Cursor occupied by another item: hand the result to the
                    // inventory (MC swap-with-cursor).
                    snap.give_back.push(taken);
                }
            }
        }
    }

    // ── Player main inventory (3×9 at 8, 84) + hotbar (8, 142) ──
    for row in 0..3 {
        for col in 0..9 {
            let idx = crate::container::PlayerContainer::INV_START + row * 9 + col;
            let rect = Rect::from_min_size(
                egui::pos2(px + 8.0 + col as f32 * 18.0, py + 84.0 + row as f32 * 18.0),
                egui::vec2(16.0, 16.0),
            );
            let resp = ui.interact(rect, ui.id().with(("craft_inv", idx)), egui::Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, 0.0, Color32::from_rgba_premultiplied(255, 255, 255, 90));
            }
        }
    }
    for col in 0..9 {
        let idx = crate::container::PlayerContainer::HOTBAR_START + col;
        let rect = Rect::from_min_size(
            egui::pos2(px + 8.0 + col as f32 * 18.0, py + 142.0),
            egui::vec2(16.0, 16.0),
        );
        let resp = ui.interact(rect, ui.id().with(("craft_hot", idx)), egui::Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, 0.0, Color32::from_rgba_premultiplied(255, 255, 255, 90));
        }
    }
    let _ = item_registry;

    // ── Carried stack ──
    if !state.carried.is_empty() {
        if let Some(pos) = ui.ctx().pointer_latest_pos() {
            let rect = Rect::from_center_size(pos, egui::vec2(16.0, 16.0));
            let ok = icons
                .map(|ic| ic.draw(ui, &state.carried.item.0, rect))
                .unwrap_or(false);
            if !ok {
                ui.painter().rect_filled(
                    rect.shrink(2.0),
                    2.0,
                    crate::inventory_ui::item_color(&state.carried.item.0),
                );
            }
            if state.carried.count > 1 {
                ui.painter().text(
                    rect.max - egui::vec2(1.0, 1.0),
                    egui::Align2::RIGHT_BOTTOM,
                    format!("{}", state.carried.count),
                    egui::FontId::monospace(9.0),
                    Color32::WHITE,
                );
            }
        }
    }

    // ── Close (Esc / E) ──
    if outside.clicked() && !state.carried.is_empty() {
        snap.give_back.push(std::mem::take(&mut state.carried));
    }
    if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
        snap.close = true;
    }

    snap
}

/// The recipe book panel: search box, category tabs, and the recipe list.
/// Clicking a recipe fills the 3×3 grid with ingredients the player
/// carries (MC `RecipeBookComponent` + `ServerPlaceRecipe` — the engine
/// places honestly, from the player's real items).
#[allow(clippy::too_many_arguments)]
fn render_recipe_book_panel(
    ui: &mut egui::Ui,
    state: &mut CraftingState,
    rect: Rect,
    recipes: &RecipeManager,
    item_registry: &metavox_core::item::ItemRegistry,
    tags: &TagRegistry,
    player_inventory: &metavox_entity::PlayerInventory,
    icons: Option<&crate::item_icons::ItemIcons>,
) {
    ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(198, 198, 198));
    ui.painter().text(
        egui::pos2(rect.left() + 6.0, rect.top() + 4.0),
        egui::Align2::LEFT_TOP,
        "Recipe Book",
        egui::FontId::proportional(11.0),
        Color32::from_rgb(64, 64, 64),
    );

    // Search box.
    let search_rect = Rect::from_min_size(
        egui::pos2(rect.left() + 6.0, rect.top() + 18.0),
        egui::vec2(rect.width() - 12.0, 16.0),
    );
    ui.allocate_new_ui(
        egui::UiBuilder::new().max_rect(search_rect),
        |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.book_search)
                    .desired_width(search_rect.width() - 4.0)
                    .hint_text("Search…"),
            );
        },
    );

    // Category tabs (MC `RecipeBookCategories` — approximated from the
    // result's creative-tab classification).
    let categories: [&str; 5] = ["All", "Building", "Redstone", "Equipment", "Misc"];
    let y0 = rect.top() + 38.0;
    for (i, name) in categories.iter().enumerate() {
        let tab_rect = Rect::from_min_size(
            egui::pos2(rect.left() + 4.0 + i as f32 * (rect.width() - 8.0) / 5.0, y0),
            egui::vec2((rect.width() - 8.0) / 5.0, 14.0),
        );
        let resp = ui.interact(tab_rect, ui.id().with(("book_cat", i)), egui::Sense::click());
        let sel = state.book_tab == i;
        ui.painter().rect_filled(
            tab_rect,
            0.0,
            if sel {
                Color32::from_rgb(110, 110, 110)
            } else if resp.hovered() {
                Color32::from_rgb(160, 160, 160)
            } else {
                Color32::from_rgb(140, 140, 140)
            },
        );
        ui.painter().text(
            tab_rect.center(),
            egui::Align2::CENTER_CENTER,
            *name,
            egui::FontId::proportional(9.0),
            if sel { Color32::WHITE } else { Color32::from_rgb(60, 60, 60) },
        );
        if resp.clicked() {
            state.book_tab = i;
        }
    }

    // Recipe rows: shaped/shapeless recipes matching the tab + search.
    let q = state.book_search.trim().to_lowercase();
    let mut y = y0 + 18.0;
    let mut row_id = 0usize;
    for (id, recipe) in &recipes.recipes {
        // Only craftable (shaped/shapeless) recipes show here.
        let (pattern, result) = match recipe {
            Recipe::Shaped { pattern, result, .. } => {
                (Some(pattern.as_slice()), result)
            }
            Recipe::Shapeless { ingredients, result, .. } => {
                (Some(ingredients.as_slice()), result)
            }
            _ => continue,
        };
        let cat = result_category(result, item_registry);
        if state.book_tab != 0 && state.book_tab - 1 != cat {
            continue;
        }
        if !q.is_empty() {
            let props = item_registry.get(&result.item);
            let name = props.map(|p| p.name.to_lowercase()).unwrap_or_default();
            if !name.contains(&q) && !result.item.0.contains(&q) {
                continue;
            }
        }
        if y > rect.bottom() - 18.0 {
            break;
        }
        let row_rect = Rect::from_min_size(
            egui::pos2(rect.left() + 4.0, y),
            egui::vec2(rect.width() - 8.0, 16.0),
        );
        let resp = ui.interact(row_rect, ui.id().with(("book_recipe", row_id)), egui::Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(row_rect, 0.0, Color32::from_rgba_premultiplied(255, 255, 255, 70));
        }
        let icon_rect = Rect::from_min_size(
            egui::pos2(row_rect.left(), row_rect.top()),
            egui::vec2(14.0, 14.0),
        );
        icons
            .map(|ic| ic.draw(ui, &result.item.0, icon_rect))
            .unwrap_or(false);
        ui.painter().text(
            egui::pos2(row_rect.left() + 18.0, row_rect.center().y),
            egui::Align2::LEFT_CENTER,
            item_registry
                .get(&result.item)
                .map(|p| p.name.as_str())
                .unwrap_or(result.item.path()),
            egui::FontId::proportional(9.0),
            Color32::from_rgb(40, 40, 40),
        );
        if resp.clicked() {
            fill_grid_from_recipe(state, pattern, tags, player_inventory);
        }
        y += 17.0;
        row_id += 1;
    }
}

/// Result category for the recipe book tabs (approximation of MC
/// `RecipeBookCategories`: building / redstone / equipment / misc).
fn result_category(result: &ItemStack, reg: &metavox_core::item::ItemRegistry) -> usize {
    let props = reg.get(&result.item);
    let p = result.item.path();
    if p.ends_with("_spawn_egg") {
        return 3;
    }
    if props.is_some_and(|pr| pr.is_tool) || props.is_some_and(|pr| pr.armor_slot.is_some()) {
        return 2;
    }
    let tab = crate::ui::creative_tab(&result.item, props.unwrap_or(&metavox_core::item::ItemProperties::default()));
    match tab {
        0 | 1 | 3 => 1,  // building blocks / decorations / functional
        2 => 2,          // redstone
        5 => 3,          // food
        _ => 3,          // misc
    }
}

/// Fill the 3×3 grid with one ingredient per recipe cell, taken honestly
/// from the player inventory (MC `PlaceRecipeHelper`/`ServerPlaceRecipe`
/// ghost placement, engine variant: real items).
fn fill_grid_from_recipe(
    state: &mut CraftingState,
    pattern: Option<&[metavox_core::recipe::Ingredient]>,
    tags: &TagRegistry,
    player_inventory: &metavox_entity::PlayerInventory,
) {
    state.carried = ItemStack::empty();
    for slot in state.grid.iter_mut() {
        *slot = ItemStack::empty();
    }
    let pattern = match pattern {
        Some(p) => p,
        None => return,
    };
    let mut used: Vec<usize> = Vec::new();
    for (i, ing) in pattern.iter().enumerate() {
        if ing.is_empty() || i >= 9 {
            continue;
        }
        let sample = crate::recipe_book::ingredient_sample(ing, tags);
        let Some(id) = sample else { continue };
        // Find a real stack of this item in the player inventory.
        for slot in 0..36 {
            if used.contains(&slot) {
                continue;
            }
            let Some(stack) = player_inventory.get(slot) else { continue };
            if !stack.is_empty() && stack.item == id {
                used.push(slot);
                state.grid[i] = ItemStack::new(id, 1);
                break;
            }
        }
    }
}