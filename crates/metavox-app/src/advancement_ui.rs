//! Advancement screen UI — MC AdvancementsScreen equivalent.

use std::collections::HashMap;

use metavox_core::advancement::{AdvancementManager, PlayerAdvancements};

/// Toast notification for a completed advancement (MC shows the title only).
pub struct AdvancementToast {
    pub title: String,
    pub time_remaining: f32,
}

/// MC `SystemToast` — generic two-line toast (title + description), used
/// e.g. for "Local Game Hosted".
pub struct SystemToast {
    pub title: String,
    pub description: String,
    pub time_remaining: f32,
}

/// MC `RecipeToast` — shown when new recipes are unlocked.
pub struct RecipeToast {
    pub time_remaining: f32,
}

/// MC tutorial step toast (title + key-hint description).
pub struct TutorialToast {
    pub title: String,
    pub description: String,
    pub time_remaining: f32,
}

/// MC `NowPlayingToast` — shown when game music starts (musicToast option).
pub struct NowPlayingToast {
    pub track: String,
    pub time_remaining: f32,
}

/// MC `AdvancementTabType` — the four tab strips around the 234x113 tree
/// window: ABOVE/BELOW run horizontally (28x32, max 8 per strip), LEFT/RIGHT
/// run vertically (32x28, max 5). Positions are relative to the window.
#[derive(Clone, Copy)]
enum TabType {
    Above,
    Below,
    Left,
    Right,
}

impl TabType {
    const ALL: [TabType; 4] = [TabType::Above, TabType::Below, TabType::Left, TabType::Right];

    fn size(self) -> (f32, f32) {
        match self {
            TabType::Above | TabType::Below => (28.0, 32.0),
            TabType::Left | TabType::Right => (32.0, 28.0),
        }
    }

    fn max(self) -> usize {
        match self {
            TabType::Above | TabType::Below => 8,
            TabType::Left | TabType::Right => 5,
        }
    }

    /// MC `AdvancementTabType.getX(index)`.
    fn x(self, index: usize) -> f32 {
        let (w, _) = self.size();
        match self {
            TabType::Above | TabType::Below => (w + 4.0) * index as f32,
            TabType::Left => -w + 4.0,
            TabType::Right => 248.0,
        }
    }

    /// MC `AdvancementTabType.getY(index)`.
    fn y(self, index: usize) -> f32 {
        let (_, h) = self.size();
        match self {
            TabType::Above => -h + 4.0,
            TabType::Below => 136.0,
            TabType::Left | TabType::Right => h * index as f32,
        }
    }

    /// MC `AdvancementTabType.drawIcon` icon offset inside the tab.
    fn icon_offset(self) -> egui::Vec2 {
        match self {
            TabType::Above => egui::vec2(6.0, 9.0),
            TabType::Below => egui::vec2(6.0, 6.0),
            TabType::Left => egui::vec2(10.0, 5.0),
            TabType::Right => egui::vec2(6.0, 5.0),
        }
    }

    /// MC `AdvancementTab.create` tab-type assignment: index cycles through
    /// ABOVE (8), BELOW (8), LEFT (5), RIGHT (5).
    fn for_index(index: usize) -> Option<(TabType, usize)> {
        let mut i = index;
        for ty in Self::ALL {
            if i < ty.max() {
                return Some((ty, i));
            }
            i -= ty.max();
        }
        None
    }
}

/// MC widget spacing — node grid unit = 28px horizontal, 24px vertical
/// (`AdvancementWidget.x = display.getX() * 28`, frame 26x26).
const NODE_X: f32 = 28.0;
const NODE_Y: f32 = 24.0;
const WIDGET: f32 = 26.0;
/// MC tree window size (`AdvancementsScreen` content area).
const WINDOW_W: f32 = 234.0;
const WINDOW_H: f32 = 113.0;
/// Completed-frame gold (MC `advancements/box_obtained` border).
const GOLD: egui::Color32 = egui::Color32::from_rgb(255, 169, 25);
/// Uncompleted-frame gray (MC `advancements/box_unobtained` border).
const GRAY: egui::Color32 = egui::Color32::from_rgb(120, 120, 120);

/// Render the advancement screen (L key).
/// Returns true if the screen should close.
pub fn render_advancement_screen(
    ctx: &egui::Context,
    manager: &AdvancementManager,
    progress: &PlayerAdvancements,
    selected_tab: &mut Option<String>,
) -> bool {
    let mut close = false;

    egui::CentralPanel::default().show(ctx, |ui| {
        ui.vertical_centered(|ui| {
            ui.heading("Advancements");
            ui.add_space(4.0);
        });

        // Tab roots: roots with a display become tabs (MC `AdvancementTab.create`).
        let tab_roots: Vec<String> = manager
            .roots
            .iter()
            .filter(|id| {
                manager
                    .advancements
                    .get(*id)
                    .and_then(|a| a.display.as_ref())
                    .is_some()
            })
            .cloned()
            .collect();

        // If no tab selected, pick the first root with display.
        if selected_tab.is_none() {
            *selected_tab = tab_roots.first().cloned();
        }
        let Some(tab_root) = selected_tab.clone() else {
            return;
        };
        if !manager.advancements.contains_key(&tab_root) {
            *selected_tab = tab_roots.first().cloned();
            return;
        }

        // The tree window (MC 234x113) plus the tab strips around it.
        let (window_rect, _) = ui.allocate_exact_size(
            egui::vec2(WINDOW_W, WINDOW_H),
            egui::Sense::hover(),
        );
        // Tabs stick out of the window edges — draw them with the panel-wide
        // painter; the tree content is clipped to the window.
        let painter = ui.painter();
        painter.rect_filled(window_rect, 2.0, egui::Color32::from_rgb(24, 24, 26));
        painter.rect_stroke(
            window_rect,
            2.0,
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(60, 60, 64)),
        );

        // Tab strip: one tab per root, positioned by its tab type.
        for (idx, root_id) in tab_roots.iter().enumerate() {
            let Some((ty, ty_index)) = TabType::for_index(idx) else {
                break;
            };
            let (tw, th) = ty.size();
            let tab_rect = egui::Rect::from_min_size(
                window_rect.min + egui::vec2(ty.x(ty_index), ty.y(ty_index)),
                egui::vec2(tw, th),
            );
            let selected = selected_tab.as_deref() == Some(root_id.as_str());
            let bg = if selected {
                egui::Color32::from_rgb(96, 96, 104)
            } else {
                egui::Color32::from_rgb(48, 48, 52)
            };
            painter.rect_filled(tab_rect, 2.0, bg);
            if selected {
                painter.rect_stroke(tab_rect, 2.0, egui::Stroke::new(1.0_f32, GOLD));
            }
            let adv = &manager.advancements[root_id];
            if let Some(display) = &adv.display {
                let icon_rect = egui::Rect::from_min_size(
                    tab_rect.min + ty.icon_offset(),
                    egui::vec2(16.0, 16.0),
                );
                let icon = display.icon.clone();
                if let Some(icon) = icon {
                    draw_item_icon(&painter, icon_rect, &icon.id, icon.count);
                } else {
                    painter.rect_filled(icon_rect, 2.0, GRAY);
                }
                let title = display.title.text().rsplit('.').next().unwrap_or(root_id).to_string();
                let resp = ui.interact(
                    tab_rect,
                    egui::Id::new(("adv_tab", idx)),
                    egui::Sense::click(),
                );
                if resp.clicked() {
                    *selected_tab = Some(root_id.clone());
                }
                if resp.hovered() {
                    resp.on_hover_text(title);
                }
            }
        }

        ui.separator();

        // Tree layout inside the selected tab (MC `AdvancementTab.drawContents`
        // — node grid centered in the 234x113 window).
        let mut positions: HashMap<String, (i32, i32)> = HashMap::new();
        layout_tree(manager, progress, &tab_root, 0, 0, &mut positions);

        let visible: Vec<&(i32, i32)> = positions
            .iter()
            .filter(|(id, _)| tree_node_visible(manager, progress, id))
            .map(|(_, p)| p)
            .collect();
        if let Some(first) = visible.first() {
            let (mut min_x, mut min_y, mut max_x, mut max_y) =
                (first.0, first.1, first.0, first.1);
            for p in &visible {
                min_x = min_x.min(p.0);
                min_y = min_y.min(p.1);
                max_x = max_x.max(p.0);
                max_y = max_y.max(p.1);
            }
            // MC: scrollX = 117 - (maxX + minX)/2, scrollY = 56 - (maxY + minY)/2
            // (pixel-space bounds).
            let origin = window_rect.min
                + egui::vec2(
                    WINDOW_W / 2.0 - (min_x + max_x) as f32 * NODE_X / 2.0,
                    WINDOW_H / 2.0 - (min_y + max_y) as f32 * NODE_Y / 2.0,
                );

            // Connectivity lines first (MC draws them behind the widgets).
            let painter = ui.painter();
            let tree_painter = painter.with_clip_rect(window_rect);
            for (id, pos) in &positions {
                if !tree_node_visible(manager, progress, id) {
                    continue;
                }
                let Some(adv) = manager.advancements.get(id) else { continue };
                let center = origin + egui::vec2(pos.0 as f32 * NODE_X + WIDGET / 2.0, pos.1 as f32 * NODE_Y + WIDGET / 2.0);
                for child in &adv.children {
                    let Some(&cpos) = positions.get(child) else { continue };
                    if !tree_node_visible(manager, progress, child) {
                        continue;
                    }
                    let ccenter = origin
                        + egui::vec2(cpos.0 as f32 * NODE_X + WIDGET / 2.0, cpos.1 as f32 * NODE_Y + WIDGET / 2.0);
                    tree_painter.line_segment(
                        [center, ccenter],
                        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(90, 90, 95)),
                    );
                }
            }

            // Widgets.
            for (id, pos) in &positions {
                if !tree_node_visible(manager, progress, id) {
                    continue;
                }
                let Some(adv) = manager.advancements.get(id) else { continue };
                let rect = egui::Rect::from_min_size(
                    origin + egui::vec2(pos.0 as f32 * NODE_X, pos.1 as f32 * NODE_Y),
                    egui::vec2(WIDGET, WIDGET),
                );
                let done = progress.is_completed(id);
                let frac = progress.progress_fraction(adv);
                let frame = if done { GOLD } else { GRAY };
                tree_painter.rect_filled(rect, 2.0, egui::Color32::from_rgb(38, 38, 42));
                tree_painter.rect_stroke(rect, 2.0, egui::Stroke::new(1.5_f32, frame));
                if let Some(display) = &adv.display {
                    if let Some(icon) = &display.icon {
                        draw_item_icon(&tree_painter, rect.shrink(5.0), &icon.id, icon.count);
                    }
                    let title = display
                        .title
                        .text()
                        .rsplit('.')
                        .next()
                        .unwrap_or(id)
                        .to_string();
                    let desc = display
                        .description
                        .text()
                        .rsplit('.')
                        .next()
                        .unwrap_or("")
                        .to_string();
                    let resp = ui.interact(
                        rect,
                        egui::Id::new(("adv_widget", id)),
                        egui::Sense::hover(),
                    );
                    if resp.hovered() {
                        resp.on_hover_text(format!("{title}\n{desc}"));
                    }
                }
                // Progress bar (MC `AdvancementWidget` bar under the icon).
                if !done && frac > 0.0 {
                    let bar = egui::Rect::from_min_size(
                        egui::pos2(rect.min.x + 2.0, rect.max.y - 4.0),
                        egui::vec2((WIDGET - 4.0) * frac, 2.0),
                    );
                    tree_painter.rect_filled(bar, 0.0, egui::Color32::from_rgb(255, 200, 100));
                }
            }
        }

        ui.separator();
        ui.horizontal(|ui| {
            let completed = progress.completed.len();
            let total = manager.advancements.len();
            ui.label(format!("Progress: {completed}/{total}"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close (L)").clicked() {
                    close = true;
                }
            });
        });
    });

    close
}

/// Skip hidden advancements that aren't started (MC shows them only once
/// progress exists).
fn tree_node_visible(
    manager: &AdvancementManager,
    progress: &PlayerAdvancements,
    id: &str,
) -> bool {
    let Some(adv) = manager.advancements.get(id) else {
        return false;
    };
    if let Some(display) = &adv.display {
        if display.hidden
            && !progress.is_completed(id)
            && !progress.progress.contains_key(id)
        {
            return false;
        }
    }
    true
}

/// MC `AdvancementTree` grid layout: the parent sits at (x, y) and its
/// children form a centered row one unit below, subtrees never overlapping.
fn layout_tree(
    manager: &AdvancementManager,
    progress: &PlayerAdvancements,
    node_id: &str,
    x: i32,
    y: i32,
    positions: &mut HashMap<String, (i32, i32)>,
) {
    positions.insert(node_id.to_string(), (x, y));
    let Some(adv) = manager.advancements.get(node_id) else {
        return;
    };
    let children: Vec<String> = adv
        .children
        .iter()
        .filter(|c| tree_node_visible(manager, progress, c))
        .cloned()
        .collect();
    if children.is_empty() {
        return;
    }
    let total: i32 = children.iter().map(|c| subtree_width(manager, progress, c)).sum();
    let mut cx = x - total / 2;
    for child in &children {
        let w = subtree_width(manager, progress, child);
        layout_tree(manager, progress, child, cx + w / 2, y + 1, positions);
        cx += w;
    }
}

/// Width of a subtree in grid columns (1 for a leaf).
fn subtree_width(
    manager: &AdvancementManager,
    progress: &PlayerAdvancements,
    node_id: &str,
) -> i32 {
    let Some(adv) = manager.advancements.get(node_id) else {
        return 1;
    };
    let children: Vec<&String> = adv
        .children
        .iter()
        .filter(|c| tree_node_visible(manager, progress, c))
        .collect();
    if children.is_empty() {
        1
    } else {
        children
            .iter()
            .map(|c| subtree_width(manager, progress, c))
            .sum()
    }
}

/// Simple item icon (colored square based on item type + count text) — the
/// engine has no item sprite atlas, so advancement icons render like the
/// hotbar placeholders.
fn draw_item_icon(painter: &egui::Painter, rect: egui::Rect, id: &str, count: i32) {
    painter.rect_filled(rect, 2.0, item_color(id));
    if count > 1 {
        painter.text(
            rect.max,
            egui::Align2::RIGHT_BOTTOM,
            count.to_string(),
            egui::FontId::monospace(10.0),
            egui::Color32::WHITE,
        );
    }
}

/// Deterministic color from item ID for placeholder rendering.
fn item_color(id: &str) -> egui::Color32 {
    let mut hash: u32 = 0;
    for b in id.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(b as u32);
    }
    let r = ((hash >> 16) & 0xFF) as u8;
    let g = ((hash >> 8) & 0xFF) as u8;
    let b = (hash & 0xFF) as u8;
    egui::Color32::from_rgb(r.max(60), g.max(60), b.max(60))
}

/// Render toast notifications (top-right corner overlay) — MC
/// `ToastComponent` stack: advancement, recipe, tutorial, now-playing and
/// system toasts share the same stack (max 3 visible).
pub fn render_toasts(
    ctx: &egui::Context,
    advancement_toasts: &mut Vec<AdvancementToast>,
    system_toasts: &mut Vec<SystemToast>,
    recipe_toasts: &mut Vec<RecipeToast>,
    tutorial_toasts: &mut Vec<TutorialToast>,
    now_playing_toasts: &mut Vec<NowPlayingToast>,
    dt: f32,
) {
    advancement_toasts.retain_mut(|t| {
        t.time_remaining -= dt;
        t.time_remaining > 0.0
    });
    system_toasts.retain_mut(|t| {
        t.time_remaining -= dt;
        t.time_remaining > 0.0
    });
    recipe_toasts.retain_mut(|t| {
        t.time_remaining -= dt;
        t.time_remaining > 0.0
    });
    tutorial_toasts.retain_mut(|t| {
        t.time_remaining -= dt;
        t.time_remaining > 0.0
    });
    now_playing_toasts.retain_mut(|t| {
        t.time_remaining -= dt;
        t.time_remaining > 0.0
    });

    // Flatten into (header, body, alpha) rows in MC stack order.
    let mut rows: Vec<(String, String, u8)> = Vec::new();
    for t in advancement_toasts.iter() {
        rows.push((
            "Advancement Complete!".to_string(),
            t.title.clone(),
            (t.time_remaining.min(1.0) * 255.0) as u8,
        ));
    }
    for t in recipe_toasts.iter() {
        rows.push((
            "New Recipes Unlocked!".to_string(),
            "Check your recipe book".to_string(),
            (t.time_remaining.min(1.0) * 255.0) as u8,
        ));
    }
    for t in tutorial_toasts.iter() {
        rows.push((
            t.title.clone(),
            t.description.clone(),
            (t.time_remaining.min(1.0) * 255.0) as u8,
        ));
    }
    for t in now_playing_toasts.iter() {
        rows.push((
            "Now Playing".to_string(),
            t.track.clone(),
            (t.time_remaining.min(1.0) * 255.0) as u8,
        ));
    }
    for t in system_toasts.iter() {
        rows.push((
            t.title.clone(),
            t.description.clone(),
            (t.time_remaining.min(1.0) * 255.0) as u8,
        ));
    }

    if rows.is_empty() {
        return;
    }

    let screen = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("toast_stack"),
    ));
    let mut y = screen.min.y + 8.0;

    for (header, body, alpha) in rows.iter().take(3) {
        let rect = egui::Rect::from_min_size(
            egui::pos2(screen.max.x - 220.0, y),
            egui::vec2(210.0, 40.0),
        );
        painter.rect_filled(rect, 4.0, egui::Color32::from_rgba_unmultiplied(30, 30, 30, *alpha));
        painter.text(
            egui::pos2(rect.min.x + 8.0, rect.min.y + 12.0),
            egui::Align2::LEFT_CENTER,
            header,
            egui::FontId::proportional(11.0),
            egui::Color32::from_rgba_unmultiplied(255, 215, 0, *alpha),
        );
        painter.text(
            egui::pos2(rect.min.x + 8.0, rect.min.y + 28.0),
            egui::Align2::LEFT_CENTER,
            body,
            egui::FontId::proportional(13.0),
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, *alpha),
        );
        y += 46.0;
    }
}

/// MC `AdvancementToast` slide animation: toasts slide in from the right
/// edge over 6 ticks (0.3 s at 20 tps) and slide back out over the final 6
/// ticks of their lifetime (`Toast.animationTick` → `getVisibility`).
/// Keyed by toast content so a re-added toast restarts its slide.
static TOAST_AGES: std::sync::Mutex<Option<std::collections::HashMap<u64, f32>>> =
    std::sync::Mutex::new(None);

fn toast_key(header: &str, body: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in format!("{header}\x00{body}").bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Render toast notifications with MC's slide in/out animation (a drop-in
/// replacement for `render_toasts` — same signature plus `dt`): each row
/// starts fully off-screen right and eases in during its first 0.3 s, then
/// eases back out during the last 0.3 s of its lifetime.
pub fn render_toasts_animated(
    ctx: &egui::Context,
    advancement_toasts: &mut Vec<AdvancementToast>,
    system_toasts: &mut Vec<SystemToast>,
    recipe_toasts: &mut Vec<RecipeToast>,
    tutorial_toasts: &mut Vec<TutorialToast>,
    now_playing_toasts: &mut Vec<NowPlayingToast>,
    dt: f32,
) {
    advancement_toasts.retain_mut(|t| {
        t.time_remaining -= dt;
        t.time_remaining > 0.0
    });
    system_toasts.retain_mut(|t| {
        t.time_remaining -= dt;
        t.time_remaining > 0.0
    });
    recipe_toasts.retain_mut(|t| {
        t.time_remaining -= dt;
        t.time_remaining > 0.0
    });
    tutorial_toasts.retain_mut(|t| {
        t.time_remaining -= dt;
        t.time_remaining > 0.0
    });
    now_playing_toasts.retain_mut(|t| {
        t.time_remaining -= dt;
        t.time_remaining > 0.0
    });

    // Flatten into (header, body, remaining, alpha) rows in MC stack order.
    let mut rows: Vec<(String, String, f32, u8)> = Vec::new();
    for t in advancement_toasts.iter() {
        rows.push((
            "Advancement Complete!".to_string(),
            t.title.clone(),
            t.time_remaining,
            (t.time_remaining.min(1.0) * 255.0) as u8,
        ));
    }
    for t in recipe_toasts.iter() {
        rows.push((
            "New Recipes Unlocked!".to_string(),
            "Check your recipe book".to_string(),
            t.time_remaining,
            (t.time_remaining.min(1.0) * 255.0) as u8,
        ));
    }
    for t in tutorial_toasts.iter() {
        rows.push((
            t.title.clone(),
            t.description.clone(),
            t.time_remaining,
            (t.time_remaining.min(1.0) * 255.0) as u8,
        ));
    }
    for t in now_playing_toasts.iter() {
        rows.push((
            "Now Playing".to_string(),
            t.track.clone(),
            t.time_remaining,
            (t.time_remaining.min(1.0) * 255.0) as u8,
        ));
    }
    for t in system_toasts.iter() {
        rows.push((
            t.title.clone(),
            t.description.clone(),
            t.time_remaining,
            (t.time_remaining.min(1.0) * 255.0) as u8,
        ));
    }

    if rows.is_empty() {
        return;
    }

    // Track each toast's age; prune entries that disappeared this frame.
    const SLIDE: f32 = 0.3; // MC: 6 ticks of slide animation
    let mut guard = TOAST_AGES.lock().unwrap();
    let ages = guard.get_or_insert_with(Default::default);
    let keys: Vec<u64> = rows.iter().map(|(h, b, _, _)| toast_key(h, b)).collect();
    ages.retain(|k, _| keys.contains(k));
    for key in &keys {
        *ages.entry(*key).or_insert(0.0) += dt;
    }

    let screen = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("toast_stack_animated"),
    ));
    let mut y = screen.min.y + 8.0;

    for ((header, body, remaining, alpha), key) in rows.iter().take(3).zip(keys.iter()) {
        let age = ages[key];
        // Entry: 0 → 1 over the first 6 ticks; exit: 1 → 0 over the last
        // 6 ticks of the toast's lifetime (MC `getVisibility`).
        let entry = (age / SLIDE).clamp(0.0, 1.0);
        let exit = ((SLIDE - remaining) / SLIDE).clamp(0.0, 1.0);
        let slide = entry * (1.0 - exit);
        // Slide horizontally: fully off-screen right when slide = 0.
        let rect = egui::Rect::from_min_size(
            egui::pos2(screen.max.x - 220.0 + (1.0 - slide) * 220.0, y),
            egui::vec2(210.0, 40.0),
        );
        let alpha = (*alpha as f32 * (0.4 + 0.6 * slide)) as u8;
        painter.rect_filled(rect, 4.0, egui::Color32::from_rgba_unmultiplied(30, 30, 30, alpha));
        painter.text(
            egui::pos2(rect.min.x + 8.0, rect.min.y + 12.0),
            egui::Align2::LEFT_CENTER,
            header,
            egui::FontId::proportional(11.0),
            egui::Color32::from_rgba_unmultiplied(255, 215, 0, alpha),
        );
        painter.text(
            egui::pos2(rect.min.x + 8.0, rect.min.y + 28.0),
            egui::Align2::LEFT_CENTER,
            body,
            egui::FontId::proportional(13.0),
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
        );
        y += 46.0;
    }
}
