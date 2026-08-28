//! MC-style inventory item icons — rendered from the vanilla 1.21.11 assets.
//!
//! Maps to `net.minecraft.client.renderer.item.ItemStackRenderer` icon path:
//! every item has an `assets/minecraft/items/<id>.json` model binding
//! (`ItemModelDefinition`), which names a block or item model; the model's
//! parent chain yields concrete texture references (`item/generated`
//! → `layer0`, block models → `particle`/`all`/`up` …). This module resolves
//! each item to a single texture, decodes its PNG, and packs all icons into
//! one egui `ColorImage` atlas uploaded once to the GPU (NEAREST filtering,
//! exactly like MC's pixel-art scaling).
//!
//! Roughly mirroring:
//! - `ItemModelHoldingResolver` / `ItemModel.GetTopItemModelResolver`
//!   (model binding → concrete model)
//! - the model parent-chain texture merge (MC `ModelBakery`/`BlockModel`
//!   parent resolution)
//! - `TextureAtlas` stitcher (icon packing) — this side keeps UV rects per
//!   item instead of baking into the block atlas, because egui owns its own
//!   texture space.
//!
//! Known v1 simplifications (documented for the 1:1 parity tracker):
//! - biome tints (`items/grass_block.json` `tints`), leather-armor overlay
//!   tints, glint and damage-overlay variants are not applied (plain base
//!   textures only).
//! - generated `builtin/entity` items without a usable texture fall back to
//!   the per-id `textures/item/<id>.png` probe, then to a flat fallback color.

use std::collections::HashMap;

use egui::{Color32, ColorImage, pos2, TextureHandle, TextureOptions};
use metavox_asset::texture::{decode_png, first_frame};
use metavox_asset::AssetSystem;
use serde_json::Value;

/// Atlas width in pixels (icons are mostly 16×16; a few are 32–64).
const ATLAS_WIDTH: u32 = 1024;

/// A single item's icon region inside the shared atlas.
#[derive(Debug, Clone, Copy)]
pub struct IconEntry {
    /// Normalized UV rect (u0, v0, u1, v1).
    pub uv: [f32; 4],
    /// Native pixel size of the icon inside the atlas.
    pub size: [u32; 2],
}

/// The shared inventory icon atlas.
pub struct ItemIcons {
    /// Raw RGBA pixels of the full atlas (built CPU-side in `build`).
    pub pixels: Vec<u8>,
    atlas_size: [u32; 2],
    /// Uploaded GPU texture (created on first `upload`).
    handle: Option<TextureHandle>,
    /// item id path (no namespace) → icon region / fallback.
    entries: HashMap<String, IconEntry>,
}

impl ItemIcons {
    /// Resolve icons for the given item id paths (no namespace, e.g.
    /// `"iron_pickaxe"`). Missing icons get no entry (callers fall back to a
    /// flat color). Pure CPU work; `upload` must be called once with an
    /// egui context to create the GPU texture.
    pub fn build(assets: &AssetSystem, ids: &[String]) -> Self {
        // First pass: resolve every icon's texture path + pixel data.
        let mut resolved: Vec<(String, metavox_asset::texture::ImageData)> = Vec::new();
        for id in ids {
            if let Some(tex_path) = resolve_icon_texture(assets, id) {
                if let Ok(raw) = assets.read(&format!("textures/{tex_path}.png")) {
                    if let Ok(img) = decode_png(&raw) {
                        let img = first_frame(img);
                        if img.width > 0 && img.height > 0 {
                            resolved.push((id.clone(), img));
                            continue;
                        }
                    }
                }
            }
            // Fallback probe: a directly-named per-item texture.
            if let Ok(raw) = assets.read(&format!("textures/item/{id}.png")) {
                if let Ok(img) = decode_png(&raw) {
                    let img = first_frame(img);
                    if img.width > 0 && img.height > 0 {
                        resolved.push((id.clone(), img));
                    }
                }
            }
        }

        // Second pass: lay out icons into rows (simple row packing), then
        // copy pixels and compute UVs directly from the computed offsets.
        // `layout` = (id, image, x, y).
        let mut layout: Vec<(String, metavox_asset::texture::ImageData, u32, u32)> = Vec::new();
        let mut x = 0u32;
        let mut y = 0u32;
        let mut row_h = 0u32;
        for (id, img) in resolved {
            let w = img.width;
            let h = img.height;
            if x > 0 && x + w > ATLAS_WIDTH {
                // Wrap to the next row.
                x = 0;
                y += row_h;
                row_h = 0;
            }
            layout.push((id, img, x, y));
            x += w;
            row_h = row_h.max(h);
        }
        let atlas_h = next_pow2((y + row_h).max(16));

        let mut pixels = vec![0u8; (ATLAS_WIDTH * atlas_h * 4) as usize];
        let mut entries = HashMap::new();
        for (id, img, ix, iy) in layout {
            let w = img.width;
            let h = img.height;
            for row_y in 0..h {
                let src = (row_y * w * 4) as usize;
                let src_end = src + (w * 4) as usize;
                let dst = (((iy + row_y) * ATLAS_WIDTH + ix) * 4) as usize;
                pixels[dst..dst + (w * 4) as usize].copy_from_slice(&img.data[src..src_end]);
            }
            let uv = [
                ix as f32 / ATLAS_WIDTH as f32,
                iy as f32 / atlas_h as f32,
                (ix + w) as f32 / ATLAS_WIDTH as f32,
                (iy + h) as f32 / atlas_h as f32,
            ];
            entries.insert(id, IconEntry { uv, size: [w, h] });
        }

        tracing::info!(
            "Built item icon atlas: {} icons, {}x{} px",
            entries.len(),
            ATLAS_WIDTH,
            atlas_h
        );

        ItemIcons {
            pixels,
            atlas_size: [ATLAS_WIDTH, atlas_h],
            handle: None,
            entries,
        }
    }

    /// Upload the atlas to the GPU via egui. Call once after `build`.
    pub fn upload(&mut self, ctx: &egui::Context) {
        if self.handle.is_some() {
            return;
        }
        let size = [self.atlas_size[0] as usize, self.atlas_size[1] as usize];
        // Official egui path: ColorImage::from_rgba_unmultiplied does the
        // documented premultiply+sRGB conversion for image data.
        let image = ColorImage::from_rgba_unmultiplied(size, &self.pixels);
        self.handle = Some(ctx.load_texture(
            "item_icons",
            image,
            TextureOptions::NEAREST,
        ));
    }

    /// MC potion liquid tint (from `POTION_CONTENTS`) for a stack.
    pub fn potion_tint(stack: &metavox_core::item::ItemStack) -> Option<egui::Color32> {
        use metavox_core::component::ComponentType;
        let potion = match stack.components.get(ComponentType::PotionContents) {
            Some(metavox_core::component::ComponentValue::PotionContents(pc)) => {
                pc.potion.as_deref()
            }
            _ => None,
        }?;
        let rgb = crate::creative_tabs::potion_liquid_color(potion)?;
        Some(Color32::from_rgb(
            ((rgb >> 16) & 0xFF) as u8,
            ((rgb >> 8) & 0xFF) as u8,
            (rgb & 0xFF) as u8,
        ))
    }

    /// Number of icons packed into the atlas.
    pub fn icon_count(&self) -> usize {
        self.entries.len()
    }

    /// Atlas pixel size (width, height).
    pub fn atlas_size(&self) -> [u32; 2] {
        self.atlas_size
    }

    /// Normalized UV rect for an item path, if the icon was resolved.
    pub fn icon_uv(&self, id_path: &str) -> Option<[f32; 4]> {
        // Atlas keys are stored without the `minecraft:` namespace (from the
        // `items/*.json` file names); callers often pass the full namespaced
        // id, so strip it before lookup.
        let key = id_path.trim_start_matches("minecraft:");
        self.entries.get(key).map(|e| e.uv)
    }

    pub fn entries(&self) -> &std::collections::HashMap<String, IconEntry> {
        &self.entries
    }

    /// GPU texture id once uploaded.
    pub fn texture_id(&self) -> Option<egui::TextureId> {
        self.handle.as_ref().map(|h| h.id())
    }

    /// Draw an item's icon centered into `rect` (NEAREST-filtered). Returns
    /// true if a real icon was drawn; callers fall back to a flat color.
    pub fn draw(&self, ui: &egui::Ui, id_path: &str, rect: egui::Rect) -> bool {
        self.draw_tinted(ui, id_path, rect, Color32::WHITE)
    }

    /// Draw with a multiplicative tint (potion liquid colors, …); `WHITE` is
    /// the identity tint.
    pub fn draw_tinted(
        &self,
        ui: &egui::Ui,
        id_path: &str,
        rect: egui::Rect,
        tint: Color32,
    ) -> bool {
        let (Some(tex), Some(uv)) = (self.texture_id(), self.icon_uv(id_path)) else {
            return false;
        };
        let uv_rect = egui::Rect::from_min_max(pos2(uv[0], uv[1]), pos2(uv[2], uv[3]));
        ui.painter().image(tex, rect, uv_rect, tint);
        true
    }
}

/// Smallest power of two >= `n` (egui/wgpu-safe atlas size).
fn next_pow2(n: u32) -> u32 {
    if n <= 1 {
        return 1;
    }
    n.next_power_of_two()
}

/// Resolve an item id path to its icon texture path (e.g. `"block/stone"`,
/// `"item/iron_pickaxe"`), following `items/<id>.json` → model → parent
/// chain → preferred texture variable.
///
/// The item binding JSON is a tree of model selectors (`minecraft:model`,
/// `minecraft:select`, `minecraft:condition`, `minecraft:range_dispatch`,
/// `minecraft:special` with a `base`). We collect every concrete model
/// reference (`minecraft:block/…` / `minecraft:item/…`) depth-first and try
/// each in order, falling back to suffix-based overrides for the generated
/// family icons (banners, beds, shulker boxes, chests, heads, conduit).
fn resolve_icon_texture(assets: &AssetSystem, id_path: &str) -> Option<String> {
    // 1. All concrete model references from the binding tree.
    let raw = assets.read(&format!("items/{id_path}.json")).ok()?;
    let v: Value = serde_json::from_slice(&raw).ok()?;
    let mut tiles = Vec::new();
    collect_model_tiles(&v, &mut tiles);

    // 2. Try each tile through the model parent-chain resolver.
    for tile in &tiles {
        if let Some(tex) = resolve_tile_texture(assets, tile) {
            return Some(tex);
        }
    }

    // 3. Suffix overrides for generated/special family icons.
    if let Some(tex) = override_texture(assets, id_path) {
        return Some(tex);
    }

    // 4. Direct per-id probe.
    if assets.exists(&format!("textures/item/{id_path}.png")) {
        return Some(format!("item/{id_path}"));
    }
    None
}

/// Depth-first collection of `minecraft:block/…` / `minecraft:item/…`
/// strings inside the item binding JSON (captures `model`, `base`, and
/// every nested case entry).
fn collect_model_tiles(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => {
            if let Some(rest) = s.strip_prefix("minecraft:block/") {
                out.push(format!("block/{rest}"));
            } else if let Some(rest) = s.strip_prefix("minecraft:item/") {
                out.push(format!("item/{rest}"));
            }
        }
        Value::Array(a) => {
            for e in a {
                collect_model_tiles(e, out);
            }
        }
        Value::Object(o) => {
            for val in o.values() {
                collect_model_tiles(val, out);
            }
        }
        _ => {}
    }
}

/// Try a single tile (`block/x` / `item/x`) through the model parent chain.
fn resolve_tile_texture(assets: &AssetSystem, tile: &str) -> Option<String> {
    let textures = collect_model_textures(assets, tile)?;
    // Layer variables come first for item models; a block parent chain can
    // still contribute `top`/`side` etc., so both families are always tried.
    let vars: &[&str] = &[
        "layer0", "layer1", "particle", "all", "up", "top", "end", "side",
        "north", "east", "south", "west", "front", "back",
    ];
    for var in vars {
        if let Some(t) = textures.get(*var) {
            if let Some(tex) = resolve_ref(t, &textures) {
                let tex_path = tex.strip_prefix("minecraft:").unwrap_or(&tex).to_string();
                if assets.exists(&format!("textures/{tex_path}.png")) {
                    return Some(tex_path);
                }
            }
        }
    }
    None
}

/// Suffix-based overrides for items whose icons MC generates at runtime
/// (`special` model kinds: banners, beds, shulker boxes, chests, heads,
/// conduit). Each maps to the vanilla base texture — the same visual anchor
/// the game uses before overlays.
fn override_texture(assets: &AssetSystem, id_path: &str) -> Option<String> {
    // Clock/compass: the frame textures are named with a numeric suffix.
    if id_path == "clock" {
        return probe(assets, "item/clock_00");
    }
    if id_path == "compass" {
        return probe(assets, "item/compass_00");
    }
    if id_path == "recovery_compass" {
        return probe(assets, "item/recovery_compass_00");
    }
    // Banners carry their color in the pattern, not per-color textures.
    if id_path.ends_with("_banner") {
        return probe(assets, "entity/banner_base");
    }
    // Beds: per-color entity texture.
    if let Some(color) = id_path.strip_suffix("_bed") {
        return probe(assets, &format!("entity/bed/{color}"));
    }
    // Shulker boxes all share the base shulker texture.
    if id_path.ends_with("shulker_box") {
        return probe(assets, "entity/shulker/shulker");
    }
    // Chests (single/copper/trapped/ender map to their entity textures).
    if id_path == "chest" {
        return probe(assets, "entity/chest/normal");
    }
    if id_path == "copper_chest" {
        return probe(assets, "entity/chest/copper");
    }
    if id_path == "trapped_chest" {
        return probe(assets, "entity/chest/trapped");
    }
    if id_path == "ender_chest" {
        return probe(assets, "entity/chest/ender");
    }
    if id_path == "shield" {
        return probe(assets, "entity/shield_base");
    }
    // Skull/head items: the mob's entity face texture.
    if id_path == "creeper_head" {
        return probe(assets, "entity/creeper/creeper");
    }
    if id_path == "zombie_head" {
        return probe(assets, "entity/zombie/zombie");
    }
    if id_path == "skeleton_skull" {
        return probe(assets, "entity/skeleton/skeleton");
    }
    if id_path == "wither_skeleton_skull" {
        return probe(assets, "entity/wither/wither_skeleton");
    }
    if id_path == "piglin_head" {
        return probe(assets, "entity/piglin/piglin");
    }
    if id_path == "dragon_head" {
        return probe(assets, "entity/enderdragon/dragon");
    }
    // Dripleaf plants: item model inherits the block parent's top texture.
    if id_path == "big_dripleaf" {
        return probe(assets, "block/big_dripleaf_top");
    }
    if id_path == "small_dripleaf" {
        return probe(assets, "block/small_dripleaf_top");
    }
    // Conduit.
    if id_path == "conduit" {
        return probe(assets, "entity/conduit/base");
    }
    None
}

fn probe(assets: &AssetSystem, tex_path: &str) -> Option<String> {
    if assets.exists(&format!("textures/{tex_path}.png")) {
        Some(tex_path.to_string())
    } else {
        None
    }
}

/// Walk `models/<tile>.json` and merge texture variables along the parent
/// chain (parents first, child overrides — MC `BlockModel` inheritance).
fn collect_model_textures(
    assets: &AssetSystem,
    tile: &str,
) -> Option<HashMap<String, String>> {
    let path = if tile.starts_with("block/") || tile.starts_with("item/") {
        format!("models/{tile}.json")
    } else {
        format!("models/{tile}.json")
    };
    let raw = assets.read(&path).ok()?;
    let v: Value = serde_json::from_slice(&raw).ok()?;

    let mut merged = HashMap::new();
    // Parents first.
    if let Some(parent) = v.get("parent").and_then(|p| p.as_str()) {
        let ptile = parent.strip_prefix("minecraft:").unwrap_or(parent).to_string();
        if let Some(m) = collect_model_textures(assets, &ptile) {
            merged.extend(m);
        }
    }
    // Child overrides.
    if let Some(tex) = v.get("textures").and_then(|t| t.as_object()) {
        for (k, val) in tex {
            if let Some(s) = val.as_str() {
                merged.insert(k.clone(), s.to_string());
            }
        }
    }
    Some(merged)
}

/// Resolve a `#variable` texture reference chain to a concrete path.
fn resolve_ref<'a>(mut cur: &'a str, textures: &'a HashMap<String, String>) -> Option<String> {
    for _ in 0..8 {
        if let Some(var) = cur.strip_prefix('#') {
            cur = textures.get(var)?;
        } else {
            return Some(cur.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn asset_system() -> AssetSystem {
        let root = metavox_data::discover_vanilla_root().expect("vanilla data root");
        let dir = metavox_data::asset_dir_for(&root);
        AssetSystem::from_dir(dir).expect("asset system")
    }

    fn all_item_ids(assets: &AssetSystem) -> Vec<String> {
        // Enumerate assets/minecraft/items/*.json via the directory source.
        let root: PathBuf = asset_dir_path();
        let items_dir = root.join("items");
        let mut ids = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&items_dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if let Some(stem) = name.strip_suffix(".json") {
                    ids.push(stem.to_string());
                }
            }
        }
        ids.sort();
        ids
    }

    fn asset_dir_path() -> PathBuf {
        let root = metavox_data::discover_vanilla_root().expect("vanilla data root");
        metavox_data::asset_dir_for(&root)
    }

    #[test]
    fn atlas_regions_are_non_empty() {
        let assets = asset_system();
        let ids = all_item_ids(&assets);
        let icons = ItemIcons::build(&assets, &ids);
        let W = icons.atlas_size()[0] as usize;
        let H = icons.atlas_size()[1] as usize;
        let px: Vec<u8> = icons.pixels.clone();
        // Count how many entries' UV region is fully transparent (blanks).
        let mut blank = 0usize;
        let mut total = 0usize;
        let mut sample = String::new();
        for (i, entry) in icons.entries.iter().enumerate() {
            let [u0, v0, u1, v1] = entry.1.uv;
            let x0 = (u0 * W as f32) as usize;
            let y0 = (v0 * H as f32) as usize;
            let x1 = ((u1 * W as f32) as usize).max(x0 + 1);
            let y1 = ((v1 * H as f32) as usize).max(y0 + 1);
            let mut opaque = 0usize;
            let mut n = 0usize;
            for sy in y0..y1.min(H) {
                for sx in x0..x1.min(W) {
                    let a = px[(sy * W + sx) * 4 + 3];
                    if a > 0 { opaque += 1; }
                    n += 1;
                }
            }
            total += 1;
            if opaque == 0 {
                blank += 1;
                if sample.len() < 120 { sample.push_str(&format!("{}({},{}) ", entry.0, x0, y0)); }
            }
        }
        eprintln!("atlas regions: {} total, {} fully-blank", total, blank);
        eprintln!("blank sample: {}", sample);
        assert!(blank * 10 < total * 2, "too many blank ({}/{}), first: {}", blank, total, sample);
    }

    #[test]
    fn icon_uv_lookup_is_namespace_agnostic() {
        let assets = asset_system();
        let ids = all_item_ids(&assets);
        let icons = ItemIcons::build(&assets, &ids);
        // Callers pass the full namespaced id ("minecraft:stone"); the atlas
        // keys are bare ("stone"). Uppercase the mismatch: both must resolve.
        assert!(icons.icon_uv("minecraft:stone").is_some(), "namespaced stone");
        assert!(icons.icon_uv("stone").is_some(), "bare stone");
        assert!(icons.icon_uv("minecraft:iron_pickaxe").is_some(), "namespaced pickaxe");
        // And draw() must return true for a namespaced id (was false -> color
        // block stand-in).
        // (can't call draw without a Ui here; uv presence is the gate.)
    }

    #[test]
    fn all_vanilla_items_have_icons() {
        let assets = asset_system();
        let ids = all_item_ids(&assets);
        assert!(ids.len() >= 1500, "expected the full vanilla item set, got {}", ids.len());

        let icons = ItemIcons::build(&assets, &ids);
        let missing: Vec<&String> = ids
            .iter()
            .filter(|id| icons.icon_uv(id.as_str()).is_none())
            .collect();
        // The base "minecraft:model" resolution covers the overwhelming
        // majority; account for special builtin/entity bindings.
        let covered = ids.len() - missing.len();
        eprintln!(
            "icon coverage: {}/{} (missing {})",
            covered,
            ids.len(),
            missing.len()
        );
        eprintln!("missing sample: {:?}", missing.iter().take(24).collect::<Vec<_>>());
        assert!(
            covered * 100 >= ids.len() * 95,
            "icon coverage {}/{} too low; missing sample: {:?}",
            covered,
            ids.len(),
            missing.iter().take(20).collect::<Vec<_>>()
        );
        assert!(icons.atlas_size[0] >= 16 && icons.atlas_size[1] >= 16);
    }

    #[test]
    fn known_icons_resolve_to_expected_texture() {
        let assets = asset_system();
        // block item → block/stone
        assert_eq!(resolve_icon_texture(&assets, "stone").as_deref(), Some("block/stone"));
        // item with generated model → item/iron_pickaxe
        assert_eq!(
            resolve_icon_texture(&assets, "iron_pickaxe").as_deref(),
            Some("item/iron_pickaxe")
        );
        // spawn egg → per-mob texture
        assert_eq!(
            resolve_icon_texture(&assets, "zombie_spawn_egg").as_deref(),
            Some("item/zombie_spawn_egg")
        );
    }
}
#[cfg(test)]
mod draw_tests {
    use super::*;
    use metavox_data::{asset_dir_for, discover_vanilla_root};

    /// Headless: build the atlas, run one egui frame drawing an icon, and
    /// verify the tessellated output contains an image mesh (texture id).
    /// This isolates the icon rendering path from the app pipeline.
    #[test]
    fn icon_draw_produces_image_mesh() {
        let assets = AssetSystem::from_dir(asset_dir_for(&discover_vanilla_root().unwrap())).unwrap();
        let ids = vec!["stone".to_string(), "iron_pickaxe".to_string(), "diamond".to_string()];
        let mut icons = ItemIcons::build(&assets, &ids);
        assert!(icons.icon_uv("stone").is_some(), "stone icon resolved");

        let ctx = egui::Context::default();
        icons.upload(&ctx);

        let raw = egui::RawInput::default();
        let out = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(16.0, 16.0));
                let drawn = icons.draw(ui, "stone", rect);
                assert!(drawn, "draw() should return true when an icon exists");
            });
        });

        // egui rasterizes images as textured mesh quads; count the meshes
        // that reference a real texture id.
        let textured: Vec<_> = out.shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::epaint::Shape::Mesh(m) => Some(m),
                _ => None,
            })
            .filter(|m| m.texture_id != egui::TextureId::default())
            .collect();
        assert!(!textured.is_empty(), "frame must contain textured icon meshes");
        // Walk texture deltas: the uploaded atlas should be in the frame set.
        let tex_set = &out.textures_delta.set;
        assert!(tex_set.len() >= 1, "expected at least one texture in the frame");
        tracing::info!("headless icon draw OK, {} textured meshes, {} textures", textured.len(), tex_set.len());
    }
}
