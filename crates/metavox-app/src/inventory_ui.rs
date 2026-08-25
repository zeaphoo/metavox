//! Inventory and container screens rendered with egui.
//!
//! Mirrors MC's `InventoryScreen`, `AbstractContainerScreen` slot grid,
//! tooltip, and interaction model.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui};

use crate::container::{ClickType, Container, PlayerContainer};
use metavox_core::item::{ItemId, ItemStack};
use metavox_core::recipe::RecipeManager;
use metavox_core::tags::TagRegistry;

pub const SLOT_SIZE: f32 = 18.0;
const SLOT_GAP: f32 = 0.0;
const PANEL_PADDING: f32 = 8.0;

const PANEL_BG: Color32 = Color32::from_rgb(198, 198, 198);
const PANEL_BORDER_LIGHT: Color32 = Color32::from_rgb(255, 255, 255);
const PANEL_BORDER_DARK: Color32 = Color32::from_rgb(85, 85, 85);
const SLOT_BG: Color32 = Color32::from_rgb(139, 139, 139);
const SLOT_BORDER_LIGHT: Color32 = Color32::from_rgb(55, 55, 55);
const SLOT_BORDER_DARK: Color32 = Color32::from_rgb(255, 255, 255);
pub const SLOT_HOVER: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 128);
pub const TEXT_DARK: Color32 = Color32::from_rgb(64, 64, 64);

/// Result of rendering an inventory screen.
pub enum InventoryAction {
    /// Nothing happened, keep open.
    None,
    /// Close the inventory (Esc or E pressed).
    Close,
    /// The "Creative" button was clicked — open `AppScreen::CreativeInventory`
    /// (MC `InventoryScreen` button only shows in creative; the routing pass
    /// checks the game mode).
    OpenCreative,
    /// A crafting result was taken: (item id, count) pairs for the
    /// ITEM_CRAFTED stat (MC `ItemStack.onCraftedBy`).
    Crafted(Vec<(String, i32)>),
}

/// Render the player inventory screen (E key).
/// Returns the action taken.
///
/// `recipes` / `recipe_book` / `tags` / `recipe_book_open` drive the 2×2
/// crafting result (MC `slotChangedCraftingGrid`) and the recipe book
/// overlay (MC `RecipeBookComponent`).
pub fn render_inventory_screen(
    ctx: &egui::Context,
    container: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    recipes: &RecipeManager,
    recipe_book: &crate::recipe_book::RecipeBook,
    tags: &TagRegistry,
    recipe_book_open: &mut bool,
) -> InventoryAction {
    let mut action = InventoryAction::None;

    egui::CentralPanel::default()
        .frame(egui::Frame {
            fill: Color32::from_rgba_premultiplied(0, 0, 0, 160),
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();

            // Panel dimensions
            let panel_w = 176.0;
            let panel_h = 166.0;
            let px = (avail.x - panel_w) / 2.0;
            let py = (avail.y - panel_h) / 2.0;

            // Recipe book overlay (MC RecipeBookComponent) to the left.
            if *recipe_book_open {
                render_recipe_book(
                    ui,
                    Rect::from_min_size(
                        Pos2::new(px - 122.0, py),
                        egui::vec2(116.0, panel_h),
                    ),
                    container,
                    recipes,
                    recipe_book,
                    tags,
                );
            }

            // Draw panel background with MC-style bevel
            let panel_rect = Rect::from_min_size(Pos2::new(px, py), egui::vec2(panel_w, panel_h));
            draw_panel(ui, panel_rect);

            // Title + recipe book toggle button (MC's book icon).
            ui.painter().text(
                Pos2::new(px + 8.0, py + 6.0),
                egui::Align2::LEFT_TOP,
                "Inventory",
                egui::FontId::proportional(12.0),
                TEXT_DARK,
            );
            let book_rect = Rect::from_min_size(
                Pos2::new(px + panel_w - 16.0, py + 4.0),
                egui::vec2(12.0, 12.0),
            );
            if ui
                .interact(book_rect, ui.id().with("recipe_book_toggle"), Sense::click())
                .clicked()
            {
                *recipe_book_open = !*recipe_book_open;
            }
            ui.painter().rect_stroke(
                book_rect,
                1.0,
                Stroke::new(1.0, if *recipe_book_open { Color32::WHITE } else { TEXT_DARK }),
            );
            ui.painter().text(
                book_rect.center(),
                egui::Align2::CENTER_CENTER,
                "📕",
                egui::FontId::proportional(10.0),
                TEXT_DARK,
            );

            // 2x2 crafting result (MC `slotChangedCraftingGrid`): recompute
            // whenever the result slot is empty and a recipe matches.
            let grid: Vec<ItemStack> =
                (0..4).map(|i| container.container.slots[i].item.clone()).collect();
            if container.container.slots[PlayerContainer::RESULT_SLOT].is_empty() {
                if let Some(recipe) = recipes.find_crafting(&grid, 2, 2) {
                    container.container.slots[PlayerContainer::RESULT_SLOT].item =
                        recipes.assemble(recipe, &grid, 2);
                }
            }

            // Crafting 2x2 (top-right area)
            let craft_x = px + 98.0;
            let craft_y = py + 18.0;
            for row in 0..2 {
                for col in 0..2 {
                    let slot_idx = row * 2 + col;
                    let sx = craft_x + col as f32 * (SLOT_SIZE + SLOT_GAP);
                    let sy = craft_y + row as f32 * (SLOT_SIZE + SLOT_GAP);
                    render_slot(ui, &mut container.container, slot_idx, sx, sy, item_registry);
                }
            }

            // Crafting result (right of 2x2)
            let result_x = craft_x + 2.0 * (SLOT_SIZE + SLOT_GAP) + 12.0;
            let result_y = craft_y + SLOT_SIZE / 2.0 + SLOT_GAP / 2.0;
            let had_result = !container.container.slots[PlayerContainer::RESULT_SLOT].is_empty();
            render_slot(ui, &mut container.container, PlayerContainer::RESULT_SLOT, result_x, result_y, item_registry);

            // Armor slots (left column, top)
            let armor_x = px + 8.0;
            let armor_y = py + 18.0;
            let armor_labels = ["H", "C", "L", "F"];
            for i in 0..4 {
                let sy = armor_y + i as f32 * (SLOT_SIZE + SLOT_GAP);
                let slot_idx = PlayerContainer::ARMOR_START + i;
                render_slot(ui, &mut container.container, slot_idx, armor_x, sy, item_registry);
                // Slot type hint
                if container.container.slots[slot_idx].is_empty() {
                    ui.painter().text(
                        Pos2::new(armor_x + SLOT_SIZE / 2.0, sy + SLOT_SIZE / 2.0),
                        egui::Align2::CENTER_CENTER,
                        armor_labels[i],
                        egui::FontId::monospace(8.0),
                        Color32::from_rgb(100, 100, 100),
                    );
                }
            }

            // Offhand slot (below armor)
            let offhand_y = armor_y + 4.0 * (SLOT_SIZE + SLOT_GAP) + 4.0;
            render_slot(ui, &mut container.container, PlayerContainer::OFFHAND_SLOT, armor_x, offhand_y, item_registry);
            if container.container.slots[PlayerContainer::OFFHAND_SLOT].is_empty() {
                ui.painter().text(
                    Pos2::new(armor_x + SLOT_SIZE / 2.0, offhand_y + SLOT_SIZE / 2.0),
                    egui::Align2::CENTER_CENTER,
                    "O",
                    egui::FontId::monospace(8.0),
                    Color32::from_rgb(100, 100, 100),
                );
            }

            // Main inventory (3 rows of 9)
            let inv_x = px + 8.0;
            let inv_y = py + 84.0;
            render_player_slots(
                ui,
                &mut container.container,
                PlayerContainer::INV_START,
                PlayerContainer::HOTBAR_START,
                inv_x,
                inv_y,
                item_registry,
            );

            render_carried(ui, &container.container);

            // Creative-mode shortcut button (MC `InventoryScreen` shows the
            // green "Creative" button on the left of the panel; the routing
            // pass only surfaces it in creative game mode).
            let btn_rect = Rect::from_min_size(
                Pos2::new(px + 8.0, py + panel_h + 8.0),
                egui::vec2(70.0, 14.0),
            );
            let btn_resp = ui.interact(btn_rect, ui.id().with("creative_button"), Sense::click());
            if ui.is_rect_visible(btn_rect) {
                let fill = if btn_resp.hovered() {
                    Color32::from_rgb(90, 130, 90)
                } else {
                    Color32::from_rgb(60, 96, 60)
                };
                ui.painter().rect_filled(btn_rect, 2.0, fill);
                ui.painter().text(
                    btn_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Creative",
                    egui::FontId::proportional(10.0),
                    Color32::WHITE,
                );
            }
            if btn_resp.clicked() {
                action = InventoryAction::OpenCreative;
            }

            // MC continuous crafting: the player took the result → consume
            // one from each grid slot, then recompute (MC `takeResult`).
            if had_result && container.container.slots[PlayerContainer::RESULT_SLOT].is_empty() {
                let grid_taken = (0..4).any(|i| !container.container.slots[i].is_empty());
                if grid_taken {
                    for i in 0..4 {
                        let slot = &mut container.container.slots[i];
                        if !slot.item.is_empty() {
                            slot.item.count -= 1;
                            if slot.item.count <= 0 {
                                slot.item = ItemStack::empty();
                            }
                        }
                    }
                    if let Some(recipe) = recipes.find_crafting(&grid, 2, 2) {
                        let result = recipes.assemble(recipe, &grid, 2);
                        container.container.slots[PlayerContainer::RESULT_SLOT].item = result.clone();
                        if !result.is_empty() {
                            if let InventoryAction::None = action {
                                action = InventoryAction::Crafted(vec![(
                                    result.item.0.clone(),
                                    result.count as i32,
                                )]);
                            }
                        }
                    }
                }
            }
        });

    // Esc closes inventory
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        action = InventoryAction::Close;
    }

    action
}

/// Render the 3×9 player main inventory + 9 hotbar slots.
pub fn render_player_slots(
    ui: &mut Ui,
    container: &mut Container,
    inv_start: usize,
    hotbar_start: usize,
    x: f32,
    y: f32,
    item_registry: &metavox_core::item::ItemRegistry,
) {
    for row in 0..3 {
        for col in 0..9 {
            let slot_idx = inv_start + row * 9 + col;
            let sx = x + col as f32 * (SLOT_SIZE + SLOT_GAP);
            let sy = y + row as f32 * (SLOT_SIZE + SLOT_GAP);
            render_slot(ui, container, slot_idx, sx, sy, item_registry);
        }
    }
    let hotbar_y = y + 3.0 * (SLOT_SIZE + SLOT_GAP) + 4.0;
    for col in 0..9 {
        let slot_idx = hotbar_start + col;
        let sx = x + col as f32 * (SLOT_SIZE + SLOT_GAP);
        render_slot(ui, container, slot_idx, sx, hotbar_y, item_registry);
    }
}

/// Draw the carried (cursor) item stack after all slots.
pub fn render_carried(ui: &Ui, container: &Container) {
    if !container.carried.is_empty() {
        if let Some(pos) = ui.ctx().pointer_latest_pos() {
            let icon_rect = Rect::from_center_size(pos, egui::vec2(SLOT_SIZE - 2.0, SLOT_SIZE - 2.0));
            let color = item_color(&container.carried.item.0);
            ui.painter().rect_filled(icon_rect, 2.0, color);
            if container.carried.count > 1 {
                ui.painter().text(
                    icon_rect.max - egui::vec2(1.0, 1.0),
                    egui::Align2::RIGHT_BOTTOM,
                    format!("{}", container.carried.count),
                    egui::FontId::monospace(9.0),
                    Color32::WHITE,
                );
            }
        }
    }
}

/// Render the recipe book panel (MC `RecipeBookComponent`) listing unlocked
/// recipes that fit the 2×2 grid; clicking one fills the grid with
/// ingredients the player actually carries.
pub fn render_recipe_book(
    ui: &mut Ui,
    rect: Rect,
    container: &mut PlayerContainer,
    recipes: &RecipeManager,
    recipe_book: &crate::recipe_book::RecipeBook,
    tags: &TagRegistry,
) {
    // Book background panel.
    ui.painter().rect_filled(rect, 0.0, PANEL_BG);
    ui.painter().hline(rect.left()..=rect.right(), rect.top(), Stroke::new(2.0, PANEL_BORDER_LIGHT));
    ui.painter().vline(rect.left(), rect.top()..=rect.bottom(), Stroke::new(2.0, PANEL_BORDER_LIGHT));
    ui.painter().hline(rect.left()..=rect.right(), rect.bottom(), Stroke::new(2.0, PANEL_BORDER_DARK));
    ui.painter().vline(rect.right(), rect.top()..=rect.bottom(), Stroke::new(2.0, PANEL_BORDER_DARK));

    ui.painter().text(
        Pos2::new(rect.left() + 6.0, rect.top() + 4.0),
        egui::Align2::LEFT_TOP,
        "Recipe Book",
        egui::FontId::proportional(11.0),
        TEXT_DARK,
    );

    // Recipes that fit a 2×2 grid.
    let unlocked = recipe_book.unlocked_ids();
    let grid_empty = (0..4).all(|i| container.container.slots[i].is_empty());
    let mut y = rect.top() + 20.0;
    let mut placed = 0usize;
    for id in &unlocked {
        if y > rect.bottom() - 12.0 {
            break;
        }
        let Some((_, recipe)) = recipes.recipes.iter().find(|(rid, _)| rid == id) else {
            continue;
        };
        let fits = match recipe {
            metavox_core::recipe::Recipe::Shaped { width, height, .. } => {
                *width <= 2 && *height <= 2
            }
            metavox_core::recipe::Recipe::Shapeless { ingredients, .. } => ingredients.len() <= 4,
            _ => false,
        };
        if !fits {
            continue;
        }
        let (result, pattern) = match recipe {
            metavox_core::recipe::Recipe::Shaped { pattern, result, .. } => (result, Some(pattern)),
            metavox_core::recipe::Recipe::Shapeless { ingredients, result, .. } => {
                (result, None)
            }
            _ => continue,
        };
        let row_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 4.0, y),
            egui::vec2(rect.width() - 8.0, 16.0),
        );
        let hovered = ui.rect_contains_pointer(row_rect);
        if hovered {
            ui.painter().rect_filled(row_rect, 0.0, SLOT_HOVER);
        }
        ui.painter().text(
            Pos2::new(rect.left() + 6.0, y + 1.0),
            egui::Align2::LEFT_TOP,
            format!("{}", result.item.path()),
            egui::FontId::proportional(9.0),
            TEXT_DARK,
        );
        ui.painter().text(
            Pos2::new(rect.right() - 6.0, y + 1.0),
            egui::Align2::RIGHT_TOP,
            format!("x{}", result.count),
            egui::FontId::proportional(9.0),
            TEXT_DARK,
        );
        if grid_empty && hovered && ui.input(|i| i.pointer.any_click()) {
            // Fill the 2×2 grid from the recipe using items the player
            // actually carries (no ghost items — honest crafting).
            let mut fill: Vec<Option<ItemStack>> = Vec::new();
            let mut consume_from = |container: &PlayerContainer, id: &ItemId| -> Option<ItemStack> {
                for s in &container.container.slots {
                    if !s.item.is_empty() && s.item.item == *id {
                        return Some(ItemStack::new(id.clone(), 1));
                    }
                }
                None
            };
            match pattern {
                Some(pat) => {
                    for ing in pat {
                        let sample = crate::recipe_book::ingredient_sample(ing, tags)
                            .and_then(|id| consume_from(container, &id));
                        fill.push(sample);
                    }
                }
                None => {
                    if let metavox_core::recipe::Recipe::Shapeless { ingredients, .. } = recipe {
                        for ing in ingredients {
                            let sample = crate::recipe_book::ingredient_sample(ing, tags)
                                .and_then(|id| consume_from(container, &id));
                            fill.push(sample);
                        }
                    }
                }
            }
            // Shaped patterns are row-major width×height; the 2×2 grid is
            // left-aligned like MC's recipe book placement.
            for (i, item) in fill.into_iter().enumerate() {
                if i < 4 {
                    container.container.slots[i].item = item.unwrap_or_default();
                }
            }
        }
        y += 16.0;
        placed += 1;
    }
    if placed == 0 {
        ui.painter().text(
            Pos2::new(rect.center().x, y + 4.0),
            egui::Align2::CENTER_TOP,
            "No recipes",
            egui::FontId::proportional(9.0),
            Color32::from_rgb(100, 100, 100),
        );
    }
}

/// Render a single slot and handle click interactions.
pub fn render_slot(
    ui: &mut Ui,
    container: &mut Container,
    slot_idx: usize,
    x: f32,
    y: f32,
    item_registry: &metavox_core::item::ItemRegistry,
) {
    let rect = Rect::from_min_size(Pos2::new(x, y), egui::vec2(SLOT_SIZE, SLOT_SIZE));
    let response = ui.interact(rect, ui.id().with(slot_idx), Sense::click());

    // Slot background
    ui.painter().rect_filled(rect, 0.0, SLOT_BG);
    // Inset border (dark top-left, light bottom-right)
    ui.painter().hline(rect.left()..=rect.right(), rect.top(), Stroke::new(1.0, SLOT_BORDER_LIGHT));
    ui.painter().vline(rect.left(), rect.top()..=rect.bottom(), Stroke::new(1.0, SLOT_BORDER_LIGHT));
    ui.painter().hline(rect.left()..=rect.right(), rect.bottom(), Stroke::new(1.0, SLOT_BORDER_DARK));
    ui.painter().vline(rect.right(), rect.top()..=rect.bottom(), Stroke::new(1.0, SLOT_BORDER_DARK));

    // Hover highlight
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, SLOT_HOVER);
    }

    // Item icon
    if let Some(slot) = container.get_slot(slot_idx) {
        if !slot.is_empty() {
            let inset = rect.shrink(2.0);
            let color = item_color(&slot.item.item.0);
            ui.painter().rect_filled(inset, 2.0, color);

            if slot.item.count > 1 {
                ui.painter().text(
                    rect.max - egui::vec2(2.0, 1.0),
                    egui::Align2::RIGHT_BOTTOM,
                    format!("{}", slot.item.count),
                    egui::FontId::monospace(9.0),
                    Color32::WHITE,
                );
            }
        }
    }

    // Handle clicks
    if response.clicked() {
        let button = if ui.input(|i| i.modifiers.shift) {
            container.clicked(slot_idx as i32, 0, ClickType::QuickMove);
            return;
        } else if response.secondary_clicked() {
            1
        } else {
            0
        };
        container.clicked(slot_idx as i32, button, ClickType::Pickup);
    } else if response.secondary_clicked() {
        container.clicked(slot_idx as i32, 1, ClickType::Pickup);
    } else if response.middle_clicked() {
        container.clicked(slot_idx as i32, 2, ClickType::Clone);
    }

    // Tooltip on hover (MC only shows it with an empty carried item).
    if response.hovered() && container.carried.is_empty() {
        if let Some(slot) = container.get_slot(slot_idx) {
            if !slot.is_empty() {
                if let Some(pos) = ui.ctx().pointer_latest_pos() {
                    let lines = crate::tooltip::tooltip_lines(&slot.item, item_registry);
                    crate::tooltip::draw_tooltip(ui.ctx(), &lines, pos);
                }
            }
        }
    }
}

/// Draw a MC-style panel with beveled border.
pub fn draw_panel(ui: &Ui, rect: Rect) {
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, PANEL_BG);
    // Light border (top-left)
    painter.hline(rect.left()..=rect.right(), rect.top(), Stroke::new(2.0, PANEL_BORDER_LIGHT));
    painter.vline(rect.left(), rect.top()..=rect.bottom(), Stroke::new(2.0, PANEL_BORDER_LIGHT));
    // Dark border (bottom-right)
    painter.hline(rect.left()..=rect.right(), rect.bottom(), Stroke::new(2.0, PANEL_BORDER_DARK));
    painter.vline(rect.right(), rect.top()..=rect.bottom(), Stroke::new(2.0, PANEL_BORDER_DARK));
}

/// Deterministic color from item ID for placeholder rendering.
pub fn item_color(id: &str) -> Color32 {
    let mut hash: u32 = 0;
    for b in id.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(b as u32);
    }
    let r = ((hash >> 16) & 0xFF) as u8;
    let g = ((hash >> 8) & 0xFF) as u8;
    let b = (hash & 0xFF) as u8;
    Color32::from_rgb(r.max(60), g.max(60), b.max(60))
}

/// Minimal GUI entity preview (MC GUI screens render the mob with
/// `EntityRenderDispatcher` — the engine has no GUI mob renderer, so a 2D
/// colored rounded-rect "entity" icon + name label stand in for the model;
/// e.g. the villager beside the merchant trade list). `at` is the icon's
/// top-left corner in the screen's absolute coordinates.
pub fn draw_entity_preview(ui: &egui::Ui, kind: &str, at: Pos2, size: f32) {
    let rect = Rect::from_min_size(at, egui::vec2(size, size));
    let color = match kind {
        "villager" => Color32::from_rgb(160, 110, 80),
        "wandering_trader" => Color32::from_rgb(140, 90, 190),
        "player" => Color32::from_rgb(90, 160, 90),
        _ => Color32::from_rgb(140, 140, 140),
    };
    ui.painter().rect_filled(rect, size * 0.25, color);
    ui.painter()
        .rect_stroke(rect, size * 0.25, Stroke::new(1.0, Color32::from_rgb(40, 40, 40)));
    // "Head" hint dot so the icon reads as a creature facing the viewer.
    ui.painter().circle_filled(
        rect.center_top() + egui::vec2(0.0, size * 0.22),
        size * 0.12,
        Color32::from_rgb(60, 50, 45),
    );
    ui.painter().text(
        egui::Pos2::new(rect.center().x, rect.bottom() + 4.0),
        egui::Align2::CENTER_TOP,
        kind,
        egui::FontId::proportional(9.0),
        TEXT_DARK,
    );
}
