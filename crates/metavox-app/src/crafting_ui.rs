//! Crafting table UI — MC CraftingMenu equivalent (3x3 grid + result).

use metavox_core::item::ItemStack;
use metavox_core::recipe::RecipeManager;

use crate::server::maps::ClientMapData;

/// State for the crafting table screen.
pub struct CraftingState {
    pub grid: [ItemStack; 9],
    pub result: ItemStack,
}

impl Default for CraftingState {
    fn default() -> Self {
        Self {
            grid: std::array::from_fn(|_| ItemStack::empty()),
            result: ItemStack::empty(),
        }
    }
}

impl CraftingState {
    /// Update the result slot based on current grid contents (MC slotChangedCraftingGrid).
    pub fn update_result(&mut self, recipes: &RecipeManager, maps: &[ClientMapData]) {
        let grid_slice: Vec<ItemStack> = self.grid.to_vec();
        if let Some(recipe) = recipes.find_crafting(&grid_slice, 3, 3) {
            let result = recipes.assemble(recipe, &grid_slice, 3);
            // MC `MapExtendingRecipe.matches`: the extending recipe keeps
            // matching only while the map's scale is below 4 (MAX_SCALE).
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
        // MC `Recipe.getRemainingItems` — the original written book survives
        // book cloning (it is the template, not the material).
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

    /// Return all grid items to inventory (when closing the screen).
    pub fn drain_grid(&mut self) -> Vec<ItemStack> {
        let mut items = Vec::new();
        for slot in self.grid.iter_mut() {
            if !slot.is_empty() {
                items.push(slot.clone());
                *slot = ItemStack::empty();
            }
        }
        self.result = ItemStack::empty();
        items
    }
}

/// Render the crafting table UI using egui.
/// Returns (items to give back to player, close_requested, crafted item ids
/// in the shape of ("minecraft:id", count) — MC `ITEM_CRAFTED`).
pub fn render_crafting_ui(
    ui: &mut egui::Ui,
    state: &mut CraftingState,
    recipes: &RecipeManager,
    maps: &[ClientMapData],
) -> (Vec<ItemStack>, bool, Vec<(String, i32)>) {
    let mut give_back = Vec::new();
    let mut close = false;
    let mut crafted: Vec<(String, i32)> = Vec::new();

    ui.vertical_centered(|ui| {
        ui.heading("Crafting Table");
        ui.add_space(8.0);

        // Keep the result preview in sync with the grid (the special
        // decorated-pot recipe's result is assembled from the grid contents).
        state.update_result(recipes, maps);

        ui.horizontal(|ui| {
            // 3x3 grid
            ui.vertical(|ui| {
                for row in 0..3 {
                    ui.horizontal(|ui| {
                        for col in 0..3 {
                            let idx = row * 3 + col;
                            let slot = &mut state.grid[idx];
                            let label = if slot.is_empty() {
                                "[ ]".to_string()
                            } else {
                                format!("[{} x{}]", slot.item.path(), slot.count)
                            };
                            if ui.button(label).clicked() {
                                // Left click: place/remove item (simplified)
                            }
                        }
                    });
                }
            });

            ui.add_space(16.0);
            ui.label("→");
            ui.add_space(16.0);

            // Result slot
            ui.vertical(|ui| {
                let label = if state.result.is_empty() {
                    "[ ]".to_string()
                } else {
                    format!("[{} x{}]", state.result.item.path(), state.result.count)
                };
                if ui.button(label).clicked() && !state.result.is_empty() {
                    let taken = state.take_result(recipes, maps);
                    if !taken.is_empty() {
                        // MC `ItemStack.onCraftedBy` (ItemStack.java:746):
                        // ITEM_CRAFTED += result count.
                        crafted.push((taken.item.0.clone(), taken.count as i32));
                        give_back.push(taken);
                    }
                }
            });
        });

        ui.add_space(8.0);
        if ui.button("Close").clicked() {
            give_back.extend(state.drain_grid());
            close = true;
        }
    });

    (give_back, close, crafted)
}
