//! MC GUI sprites — the vanilla `textures/gui/**` backgrounds, tabs,
//! scroller and hotbar art, packed into one egui atlas.
//!
//! Mirrors MC's `GuiGraphics.blitSprite`/`blit`: textures are placed at
//! logical pixel coordinates exactly like the client does (`AbstractContainerScreen`
//! blits 256×256 backgrounds; `CreativeModeInventoryScreen` blits per-tab
//! `tab_<name>.png` 195×136 regions and 26×32 tab buttons).

use std::collections::HashMap;

use egui::{Color32, ColorImage, Rect, TextureHandle, TextureOptions, pos2};
use metavox_asset::texture::{decode_png, first_frame};
use metavox_asset::AssetSystem;

/// Atlas width. Container backgrounds are 256×256 (villager 512×256), and
/// egui/wgpu caps texture sides at 2048, so 2048-wide rows keep the total
/// atlas small enough to fit in one texture.
const ATLAS_WIDTH: u32 = 1024;
/// Hard cap on the atlas height (drives a warning instead of a broken
/// upload if the texture set ever outgrows one row-layout pass).
const ATLAS_MAX_SIDE: u32 = 2048;

/// A named GUI sprite region.
#[derive(Debug, Clone, Copy)]
pub struct GuiRegion {
    pub uv: [f32; 4],
    pub size: [u32; 2],
}

/// Shared GUI sprite atlas.
pub struct GuiTex {
    pixels: Vec<u8>,
    atlas_size: [u32; 2],
    handle: Option<TextureHandle>,
    entries: HashMap<String, GuiRegion>,
}

impl GuiTex {
    /// Build an atlas from (logical name, asset path) pairs. Pure CPU work.
    pub fn build(assets: &AssetSystem, named: &[(&str, &str)]) -> Self {
        let mut resolved: Vec<(String, metavox_asset::texture::ImageData)> = Vec::new();
        for (name, path) in named {
            if let Ok(raw) = assets.read(path) {
                if let Ok(img) = decode_png(&raw) {
                    let img = first_frame(img);
                    if img.width > 0 && img.height > 0 {
                        resolved.push((name.to_string(), img));
                    }
                }
            }
        }

        let mut layout: Vec<(String, metavox_asset::texture::ImageData, u32, u32)> = Vec::new();
        let mut x = 0u32;
        let mut y = 0u32;
        let mut row_h = 0u32;
        for (name, img) in resolved {
            let w = img.width;
            let h = img.height;
            if x > 0 && x + w > ATLAS_WIDTH {
                x = 0;
                y += row_h;
                row_h = 0;
            }
            layout.push((name, img, x, y));
            x += w;
            row_h = row_h.max(h);
        }
        let atlas_h = (y + row_h).max(16);
        let atlas_h = atlas_h.next_power_of_two();
        if atlas_h > ATLAS_MAX_SIDE {
            // Never reached with the vanilla texture set (≈800px at 2048
            // wide); a warning beats a panicked texture upload.
            tracing::warn!(
                "gui_tex atlas {}x{} exceeds the {}px side cap",
                ATLAS_WIDTH,
                atlas_h,
                ATLAS_MAX_SIDE
            );
        }
        let mut pixels = vec![0u8; (ATLAS_WIDTH * atlas_h * 4) as usize];
        let mut entries = HashMap::new();
        for (name, img, ix, iy) in layout {
            let w = img.width;
            let h = img.height;
            for row_y in 0..h {
                let src = (row_y * w * 4) as usize;
                let src_end = src + (w * 4) as usize;
                let dst = (((iy + row_y) * ATLAS_WIDTH + ix) * 4) as usize;
                pixels[dst..dst + (w * 4) as usize].copy_from_slice(&img.data[src..src_end]);
            }
            entries.insert(
                name,
                GuiRegion {
                    uv: [
                        ix as f32 / ATLAS_WIDTH as f32,
                        iy as f32 / atlas_h as f32,
                        (ix + w) as f32 / ATLAS_WIDTH as f32,
                        (iy + h) as f32 / atlas_h as f32,
                    ],
                    size: [w, h],
                },
            );
        }

        GuiTex {
            pixels,
            atlas_size: [ATLAS_WIDTH, atlas_h],
            handle: None,
            entries,
        }
    }

    pub fn upload(&mut self, ctx: &egui::Context) {
        if self.handle.is_some() {
            return;
        }
        let img = ColorImage::from_rgba_unmultiplied(
            [self.atlas_size[0] as usize, self.atlas_size[1] as usize],
            &self.pixels,
        );
        self.handle = Some(ctx.load_texture(
            "gui_tex",
            img,
            TextureOptions::NEAREST,
        ));
    }

    pub fn region(&self, name: &str) -> Option<GuiRegion> {
        self.entries.get(name).copied()
    }

    /// Number of sprites packed into the atlas.
    pub fn sprite_count(&self) -> usize {
        self.entries.len()
    }

    /// Atlas pixel size (width, height).
    pub fn atlas_size(&self) -> [u32; 2] {
        self.atlas_size
    }

    pub fn texture_id(&self) -> Option<egui::TextureId> {
        self.handle.as_ref().map(|h| h.id())
    }

    /// Blit the whole named sprite into `rect` (nearest-filtered).
    pub fn blit(&self, ui: &egui::Ui, name: &str, rect: Rect) -> bool {
        let (Some(tex), Some(r)) = (self.texture_id(), self.region(name)) else {
            return false;
        };
        let uv = Rect::from_min_max(pos2(r.uv[0], r.uv[1]), pos2(r.uv[2], r.uv[3]));
        ui.painter().image(tex, rect, uv, Color32::WHITE);
        true
    }

    /// Draw a texture scaled to a target rect from its native pixels
    /// (`blit` from a 256×256 background: u/v/w/h source in texture pixels).
    pub fn blit_region(
        &self,
        ui: &egui::Ui,
        name: &str,
        target: Rect,
        src: [u32; 4], // u, v, w, h in texture pixels
    ) -> bool {
        let (Some(tex), Some(r)) = (self.texture_id(), self.region(name)) else {
            return false;
        };
        let [tw, th] = r.size;
        let (u, v, w, h) = (src[0], src[1], src[2], src[3]);
        if u + w > tw || v + h > th || w == 0 || h == 0 {
            return false;
        }
        let uv = Rect::from_min_max(
            pos2(r.uv[0] + u as f32 / tw as f32, r.uv[1] + v as f32 / th as f32),
            pos2(r.uv[0] + (u + w) as f32 / tw as f32, r.uv[1] + (v + h) as f32 / th as f32),
        );
        ui.painter().image(tex, target, uv, Color32::WHITE);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_data::{asset_dir_for, discover_vanilla_root};

    #[test]
    fn loads_inventory_and_creative_backgrounds() {
        let assets = AssetSystem::from_dir(asset_dir_for(&discover_vanilla_root().unwrap()))
            .expect("assets");
        let named = [
            ("container/inventory", "textures/gui/container/inventory.png"),
            ("container/crafting_table", "textures/gui/container/crafting_table.png"),
            ("container/generic_54", "textures/gui/container/generic_54.png"),
            ("creative/tab_items", "textures/gui/container/creative_inventory/tab_items.png"),
            ("creative/tab_item_search", "textures/gui/container/creative_inventory/tab_item_search.png"),
            ("creative/tab_inventory", "textures/gui/container/creative_inventory/tab_inventory.png"),
            ("creative/scroller", "textures/gui/sprites/container/creative_inventory/scroller.png"),
            ("creative/scroller_disabled", "textures/gui/sprites/container/creative_inventory/scroller_disabled.png"),
            ("tabs/top_selected_1", "textures/gui/sprites/container/creative_inventory/tab_top_selected_1.png"),
            ("tabs/top_unselected_1", "textures/gui/sprites/container/creative_inventory/tab_top_unselected_1.png"),
            ("tabs/bottom_selected_1", "textures/gui/sprites/container/creative_inventory/tab_bottom_selected_1.png"),
            ("tabs/bottom_unselected_1", "textures/gui/sprites/container/creative_inventory/tab_bottom_unselected_1.png"),
        ];
        let tex = GuiTex::build(&assets, &named);
        assert!(tex.region("container/inventory").is_some(), "inventory bg");
        let ir = tex.region("container/inventory").unwrap();
        assert_eq!(ir.size, [256, 256]);
        assert!(tex.region("creative/tab_items").is_some(), "tab_items bg");
        assert!(tex.region("creative/scroller").is_some(), "scroller");
        assert!(tex.region("tabs/top_selected_1").is_some(), "tab sprite");
        // The whole atlas must fit within the GPU texture side cap.
        assert!(
            tex.atlas_size[0] <= ATLAS_MAX_SIDE && tex.atlas_size[1] <= ATLAS_MAX_SIDE,
            "gui_tex {}x{} exceeds the {}px side cap (upload would panic)",
            tex.atlas_size[0],
            tex.atlas_size[1],
            ATLAS_MAX_SIDE
        );
    }
}