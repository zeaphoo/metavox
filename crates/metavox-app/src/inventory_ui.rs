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
    /// The cursor stack was dropped on a non-slot area — MC
    /// `AbstractContainerScreen` slotId -999. The game layer returns it to
    /// the inventory (the engine has no screen-level item-entity spawn).
    DropCarried,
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
    recipe_book: &mut crate::recipe_book::RecipeBook,
    tags: &TagRegistry,
    recipe_book_open: &mut bool,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    // One-shot diagnostics: `METAVOX_DEBUG_UI=1` prints this frame's UI
    // readiness so texture/slot issues can be told apart from the log.
    if std::env::var("METAVOX_DEBUG_UI").is_ok() {
        let non_empty = container
            .container
            .slots
            .iter()
            .filter(|s| !s.item.is_empty())
            .count();
        eprintln!(
            "[UI] inventory_screen: slots={} non_empty={} carried={} icons={} gui={}",
            container.container.slots.len(),
            non_empty,
            !container.container.carried.is_empty(),
            icons.is_some(),
            gui.is_some(),
        );
    }
    let mut action = InventoryAction::None;

    egui::CentralPanel::default()
        .frame(egui::Frame {
            fill: Color32::from_rgba_premultiplied(0, 0, 0, 160),
            ..Default::default()
        })
        .show(ctx, |ui| {
            // MC `AbstractContainerScreen`: any click on a non-slot area with
            // items on the cursor drops the carried stack (slotId -999).
            // Registered before the slot widgets so they stay on top and
            // consume their own clicks; the game layer returns the stack to
            // the inventory (no screen-level item-entity spawn in the engine).
            let outside = ui.interact(
                ui.max_rect(),
                ui.id().with("inventory_outside"),
                egui::Sense::click(),
            );
            // Number-key SWAP / offhand swap read the hovered slot; clear it
            // and let `render_slot` set it for this frame.
            container.container.hovered_slot = None;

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
                    item_registry,
                    icons,
                );
            }

            // Draw the vanilla inventory background (MC `InventoryScreen`
            // blits `textures/gui/container/inventory.png` 176×166 from the
            // 256×256 sheet), falling back to the beveled egui panel.
            let panel_rect = Rect::from_min_size(Pos2::new(px, py), egui::vec2(panel_w, panel_h));
            // egui-drawn panel (MC-style bevel); no external texture.
            let _ = gui;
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
                    render_slot(ui, &mut container.container, slot_idx, sx, sy, item_registry, icons);
                }
            }

            // Crafting result (right of 2x2)
            let result_x = craft_x + 2.0 * (SLOT_SIZE + SLOT_GAP) + 12.0;
            let result_y = craft_y + SLOT_SIZE / 2.0 + SLOT_GAP / 2.0;
            let had_result = !container.container.slots[PlayerContainer::RESULT_SLOT].is_empty();
            render_slot(ui, &mut container.container, PlayerContainer::RESULT_SLOT, result_x, result_y, item_registry, icons);

            // Armor slots (left column, top)
            let armor_x = px + 8.0;
            let armor_y = py + 18.0;
            // Armor empty-slot ghosts (MC `ArmorSlot.getNoItemIcon` — the
            // vanilla outline sprite; here the matching leather piece is
            // drawn dimmed so the slot type is still readable).
            let armor_ghost = [
                "minecraft:leather_helmet",
                "minecraft:leather_chestplate",
                "minecraft:leather_leggings",
                "minecraft:leather_boots",
            ];
            for i in 0..4 {
                let sy = armor_y + i as f32 * (SLOT_SIZE + SLOT_GAP);
                let slot_idx = PlayerContainer::ARMOR_START + i;
                render_slot(ui, &mut container.container, slot_idx, armor_x, sy, item_registry, icons);
                if container.container.slots[slot_idx].is_empty() {
                    let ghost_rect = Rect::from_min_size(
                        Pos2::new(armor_x + 1.0, sy + 1.0),
                        egui::vec2(SLOT_SIZE - 2.0, SLOT_SIZE - 2.0),
                    );
                    let ghost_drawn = icons
                        .map(|ic| {
                            ic.draw_tinted(
                                ui,
                                armor_ghost[i],
                                ghost_rect,
                                Color32::from_rgba_unmultiplied(110, 110, 110, 120),
                            )
                        })
                        .unwrap_or(false);
                    if !ghost_drawn {
                        ui.painter().text(
                            Pos2::new(armor_x + SLOT_SIZE / 2.0, sy + SLOT_SIZE / 2.0),
                            egui::Align2::CENTER_CENTER,
                            ["H", "C", "L", "F"][i],
                            egui::FontId::monospace(8.0),
                            Color32::from_rgb(100, 100, 100),
                        );
                    }
                }
            }

            // MC `InventoryScreen`: player model preview (26,8)-(75,78).
            draw_player_preview(
                ui,
                Rect::from_min_size(
                    Pos2::new(px + 26.0, py + 8.0),
                    egui::vec2(49.0, 70.0),
                ),
            );

            // Offhand slot (below armor)
            let offhand_y = armor_y + 4.0 * (SLOT_SIZE + SLOT_GAP) + 4.0;
            render_slot(ui, &mut container.container, PlayerContainer::OFFHAND_SLOT, armor_x, offhand_y, item_registry, icons);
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
                icons,
            );

            render_carried(ui, &container.container, icons);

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

            // MC `-999`: forward the outside-slot click like any other — the
            // server menu returns the cursor stack to the inventory.
            if outside.clicked() && !container.container.carried.is_empty() {
                container.container.clicked(-999, 0, ClickType::Pickup);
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
    icons: Option<&crate::item_icons::ItemIcons>,
) {
    for row in 0..3 {
        for col in 0..9 {
            let slot_idx = inv_start + row * 9 + col;
            let sx = x + col as f32 * (SLOT_SIZE + SLOT_GAP);
            let sy = y + row as f32 * (SLOT_SIZE + SLOT_GAP);
            render_slot(ui, container, slot_idx, sx, sy, item_registry, icons);
        }
    }
    let hotbar_y = y + 3.0 * (SLOT_SIZE + SLOT_GAP) + 4.0;
    for col in 0..9 {
        let slot_idx = hotbar_start + col;
        let sx = x + col as f32 * (SLOT_SIZE + SLOT_GAP);
        render_slot(ui, container, slot_idx, sx, hotbar_y, item_registry, icons);
    }
}

/// Draw the carried (cursor) item stack after all slots.
pub fn render_carried(ui: &Ui, container: &Container, icons: Option<&crate::item_icons::ItemIcons>) {
    if !container.carried.is_empty() {
        if let Some(pos) = ui.ctx().pointer_latest_pos() {
            let icon_rect = Rect::from_center_size(pos, egui::vec2(SLOT_SIZE - 2.0, SLOT_SIZE - 2.0));
            let tint = crate::item_icons::ItemIcons::potion_tint(&container.carried);
            let icon_ok = icons
                .map(|ic| match tint {
                    Some(t) => ic.draw_tinted(ui, &container.carried.item.0, icon_rect, t),
                    None => ic.draw(ui, &container.carried.item.0, icon_rect),
                })
                .unwrap_or(false);
            if !icon_ok {
                let color = item_color(&container.carried.item.0);
                ui.painter().rect_filled(icon_rect, 2.0, color);
            }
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
/// ingredients the player actually carries. Includes the search box and
/// category tabs (MC `RecipeBookCategories`, approximated via the result's
/// creative-tab classification).
#[allow(clippy::too_many_arguments)]
pub fn render_recipe_book(
    ui: &mut Ui,
    rect: Rect,
    container: &mut PlayerContainer,
    recipes: &RecipeManager,
    recipe_book: &mut crate::recipe_book::RecipeBook,
    tags: &TagRegistry,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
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

    // Search box (MC `SearchBox`).
    let search_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 5.0, rect.top() + 17.0),
        egui::vec2(rect.width() - 10.0, 16.0),
    );
    ui.allocate_new_ui(
        egui::UiBuilder::new().max_rect(search_rect),
        |ui| {
            ui.add(
                egui::TextEdit::singleline(recipe_book.search_text_mut())
                    .desired_width(search_rect.width() - 4.0)
                    .hint_text("Search…"),
            );
        },
    );

    // Category tabs (mapped from result classification via the creative tabs).
    let categories: [&str; 5] = ["All", "Building", "Redstone", "Equipment", "Misc"];
    let tab_h = 13.0f32;
    let tab_w = (rect.width() - 8.0) / 5.0;
    let mut y = rect.top() + 36.0;
    for (i, name) in categories.iter().enumerate() {
        let tab_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 4.0 + i as f32 * tab_w, y),
            egui::vec2(tab_w, tab_h),
        );
        let resp = ui.interact(tab_rect, ui.id().with(("book_cat", i)), Sense::click());
        let sel = recipe_book.tab() == i;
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
            egui::FontId::proportional(8.0),
            if sel { Color32::WHITE } else { TEXT_DARK },
        );
        if resp.clicked() {
            recipe_book.set_tab(i);
        }
    }

    // Recipes that fit a 2×2 grid.
    y += tab_h + 4.0;
    let unlocked = recipe_book.unlocked_ids();
    let q = recipe_book.search_text().trim().to_lowercase();
    let grid_empty = (0..4).all(|i| container.container.slots[i].is_empty());
    let mut placed = 0usize;
    for id in &unlocked {
        if y > rect.bottom() - 14.0 {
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
            metavox_core::recipe::Recipe::Shaped { pattern, result, .. } => {
                (result, Some(pattern.as_slice()))
            }
            metavox_core::recipe::Recipe::Shapeless { ingredients, result, .. } => {
                (result, Some(ingredients.as_slice()))
            }
            _ => continue,
        };
        // Search filter.
        if !q.is_empty() {
            let props = item_registry.get(&result.item);
            let name = props.map(|p| p.name.to_lowercase()).unwrap_or_default();
            if !name.contains(&q) && !result.item.0.to_lowercase().contains(&q) {
                continue;
            }
        }
        // Category filter (0 = All).
        if recipe_book.tab() != 0 {
            if recipe_category(result, item_registry) + 1 != recipe_book.tab() {
                continue;
            }
        }
        let row_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 4.0, y),
            egui::vec2(rect.width() - 8.0, 16.0),
        );
        let resp = ui.interact(row_rect, ui.id().with(("book_recipe", placed)), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(row_rect, 0.0, SLOT_HOVER);
        }
        // Icon + name.
        let icon_rect = Rect::from_min_size(
            Pos2::new(row_rect.left(), row_rect.top()),
            egui::vec2(14.0, 14.0),
        );
        icons.map(|ic| ic.draw(ui, &result.item.0, icon_rect)).unwrap_or(false);
        ui.painter().text(
            Pos2::new(row_rect.left() + 18.0, y + 1.0),
            egui::Align2::LEFT_TOP,
            item_registry
                .get(&result.item)
                .map(|p| p.name.as_str())
                .unwrap_or(result.item.path()),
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
        if grid_empty && resp.clicked() {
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
            if let Some(p) = pattern {
                for ing in p {
                    let sample = crate::recipe_book::ingredient_sample(ing, tags)
                        .and_then(|id| consume_from(container, &id));
                    fill.push(sample);
                }
            }
            // Shaped patterns are row-major width×height; the 2×2 grid is
            // left-aligned like MC's recipe book placement.
            for (i, item) in fill.iter().enumerate() {
                if i < 4 {
                    container.container.slots[i].item =
                        item.clone().unwrap_or_default();
                }
            }
            // Forward the fill to the server (MC `ServerboundPlaceRecipePacket`
            // → `ServerPlaceRecipe` moves the ingredients authoritatively).
            container.container.pending_recipe_grid = Some(fill);
        }
        y += 17.0;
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

/// Recipe book category of a result (MC `RecipeBookCategories`
/// approximation shared with the crafting table book).
fn recipe_category(result: &metavox_core::item::ItemStack, reg: &metavox_core::item::ItemRegistry) -> usize {
    let props = reg.get(&result.item);
    if props.is_some_and(|pr| pr.is_tool) || props.is_some_and(|pr| pr.armor_slot.is_some()) {
        return 2; // equipment
    }
    let tab = crate::ui::creative_tab(
        &result.item,
        props.unwrap_or(&metavox_core::item::ItemProperties::default()),
    );
    match tab {
        0 | 1 | 3 => 1, // building blocks / decorations / functional
        2 => 2,         // redstone
        _ => 3,         // misc
    }
}

/// Draw a single slot and handle click interactions.
pub fn render_slot(
    ui: &mut Ui,
    container: &mut Container,
    slot_idx: usize,
    x: f32,
    y: f32,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
) {
    let rect = Rect::from_min_size(Pos2::new(x, y), egui::vec2(SLOT_SIZE, SLOT_SIZE));
    let response = ui.interact(rect, ui.id().with(slot_idx), Sense::click_and_drag());

    // Slot base + inset border, drawn by egui (MC-style: no external texture
    // needed). The panel background is egui-drawn too, so the slot frame is
    // always visible regardless of any texture upload.
    ui.painter().rect_filled(rect, 0.0, SLOT_BG);
    ui.painter().hline(rect.left()..=rect.right(), rect.top(), Stroke::new(1.0, SLOT_BORDER_LIGHT));
    ui.painter().vline(rect.left(), rect.top()..=rect.bottom(), Stroke::new(1.0, SLOT_BORDER_LIGHT));
    ui.painter().hline(rect.left()..=rect.right(), rect.bottom(), Stroke::new(1.0, SLOT_BORDER_DARK));
    ui.painter().vline(rect.right(), rect.top()..=rect.bottom(), Stroke::new(1.0, SLOT_BORDER_DARK));

    // Hover highlight + hovered-slot tracking (number-key SWAP / offhand swap).
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, SLOT_HOVER);
        container.hovered_slot = Some(slot_idx);
    }

    // Item icon — real vanilla texture when available, else the flat
    // deterministic color stand-in.
    if let Some(slot) = container.get_slot(slot_idx) {
        if !slot.is_empty() {
            let inset = rect.shrink(2.0);
            let tint = crate::item_icons::ItemIcons::potion_tint(&slot.item);
            let icon_ok = icons
                .map(|ic| match tint {
                    Some(t) => ic.draw_tinted(ui, &slot.item.item.0, inset, t),
                    None => ic.draw(ui, &slot.item.item.0, inset),
                })
                .unwrap_or(false);
            if !icon_ok {
                let color = item_color(&slot.item.item.0);
                ui.painter().rect_filled(inset, 2.0, color);
            }

            // MC `GuiGraphics.renderItemCooldown`: a translucent band covering
            // the bottom `16 * percent` of the slot (0x7FFFFFFF = white@50%).
            if let Some(pct) = cooldown_percent(&slot.item, item_registry, &container.cooldowns) {
                let top = rect.top() + (16.0 * (1.0 - pct)).floor();
                let bottom = (top + (16.0 * pct).ceil()).min(rect.bottom());
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        Pos2::new(rect.left(), top),
                        Pos2::new(rect.right(), bottom),
                    ),
                    0.0,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 127),
                );
            }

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

    // Handle clicks / drags (MC `AbstractContainerScreen` + `doClick`).
    // Double-click collects all matching items (PICKUP_ALL).
    if response.double_clicked() {
        container.clicked(slot_idx as i32, 0, ClickType::PickupAll);
        return;
    }
    // QUICK_CRAFT drag: begin on the source slot while the cursor holds
    // items, add target slots while the pointer is over them, distribute on
    // release. Left-drag = split evenly (MC mode 0), right-drag = one per
    // slot (MC mode 1); egui drags are button-agnostic, so the mode comes
    // from the button held on the frame the drag starts.
    if (response.drag_started()
        || response.drag_started_by(egui::PointerButton::Secondary))
        && !container.carried.is_empty()
    {
        let mode: u8 = if response.drag_started_by(egui::PointerButton::Secondary) {
            1
        } else {
            0
        };
        container.clicked(
            slot_idx as i32,
            Container::quick_craft_button(mode, 0),
            ClickType::QuickCraft,
        );
        return;
    }
    if container.is_dragging() {
        if response.drag_stopped() || response.drag_stopped_by(egui::PointerButton::Secondary) {
            container.clicked(
                slot_idx as i32,
                Container::quick_craft_button(container.drag_mode(), 2),
                ClickType::QuickCraft,
            );
        } else if ui.rect_contains_pointer(rect) {
            container.clicked(
                slot_idx as i32,
                Container::quick_craft_button(container.drag_mode(), 1),
                ClickType::QuickCraft,
            );
        }
        return;
    }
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

/// MC `InventoryScreen.renderEntityInInventoryFollowsMouse` equivalent:
/// an egui-drawn player figure (head, torso, arms, legs) centered in the
/// preview rect ((26,8)-(75,78) relative to the panel, 49×70), tilting
/// slightly toward the cursor like the vanilla 3D model does.
pub fn draw_player_preview(ui: &Ui, rect: Rect) {
    let c = rect.center();
    let mut offset = 0.0f32;
    if let Some(mp) = ui.ctx().pointer_hover_pos() {
        let dx = (mp.x - c.x) / rect.width();
        offset = dx * 2.0; // MC: yaw = atan(dx/40)*20 -> small horizontal tilt
    }
    let x = c.x + offset;
    let y0 = rect.top() + 2.0;
    let s = 2.0f32; // 8px model cells at 2× (vanilla preview ~30 units for a 0.6-wide model)
    let skin = Color32::from_rgb(0xC9, 0x8E, 0x63);
    let shirt = Color32::from_rgb(0x2F, 0x6F, 0xD6);
    let pants = Color32::from_rgb(0x3F, 0x4F, 0x8F);
    let p = ui.painter();
    let leg_l = Rect::from_min_size(Pos2::new(x - 8.0 * s, y0 + 20.0 * s), egui::vec2(4.0 * s, 12.0 * s));
    let leg_r = Rect::from_min_size(Pos2::new(x + 4.0 * s, y0 + 20.0 * s), egui::vec2(4.0 * s, 12.0 * s));
    let arm_l = Rect::from_min_size(Pos2::new(x - 12.0 * s, y0 + 8.0 * s), egui::vec2(4.0 * s, 12.0 * s));
    let arm_r = Rect::from_min_size(Pos2::new(x + 8.0 * s, y0 + 8.0 * s), egui::vec2(4.0 * s, 12.0 * s));
    let torso = Rect::from_min_size(Pos2::new(x - 4.0 * s, y0 + 8.0 * s), egui::vec2(8.0 * s, 12.0 * s));
    let head = Rect::from_min_size(Pos2::new(x - 4.0 * s, y0), egui::vec2(8.0 * s, 8.0 * s));
    p.rect_filled(leg_l, 0.0, pants);
    p.rect_filled(leg_r, 0.0, pants);
    p.rect_filled(arm_l, 0.0, shirt);
    p.rect_filled(arm_r, 0.0, shirt);
    p.rect_filled(torso, 0.0, shirt);
    p.rect_filled(head, 0.0, skin);
    // Face hint (MC model has eye pixels).
    p.rect_filled(
        Rect::from_min_size(Pos2::new(x + 0.5 * s, y0 + 4.0 * s), egui::vec2(2.0 * s, 2.0 * s)),
        0.0,
        Color32::from_rgb(60, 60, 80),
    );
    // Outline so the figure reads on the beveled panel.
    p.rect_stroke(head, 0.0, Stroke::new(1.0, Color32::from_gray(70)));
    p.rect_stroke(torso, 0.0, Stroke::new(1.0, Color32::from_gray(70)));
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

/// MC `ItemCooldowns.getCooldownPercent`: the remaining fraction for a stack,
/// resolved through its `UseCooldown` component group (item id by default).
/// Returns `None` when the stack is not on cooldown.
pub fn cooldown_percent(
    item: &ItemStack,
    item_registry: &metavox_core::item::ItemRegistry,
    cooldowns: &[(String, i32, i32)],
) -> Option<f32> {
    if item.is_empty() || cooldowns.is_empty() {
        return None;
    }
    let group = item_registry
        .get(&item.item)
        .and_then(|p| p.default_components.use_cooldown())
        .and_then(|c| c.cooldown_group.clone())
        .unwrap_or_else(|| item.item.0.clone());
    cooldowns
        .iter()
        .find(|(g, _, _)| *g == group)
        .map(|(_, remaining, total)| {
            if *total <= 0 {
                0.0
            } else {
                (*remaining as f32 / *total as f32).clamp(0.0, 1.0)
            }
        })
        .filter(|p| *p > 0.0)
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
