//! Texture atlas — stitched texture for efficient rendering.
//!
//! Minecraft packs thousands of block/item textures into a single atlas texture.
//! This module will handle reading individual textures and stitching them together.

/// Placeholder for a texture atlas entry.
#[derive(Debug, Clone)]
pub struct AtlasEntry {
    pub name: String,
    /// UV coordinates in atlas space (0..1)
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}

/// Placeholder atlas — will be populated when we implement texture loading.
pub struct TextureAtlas {
    pub width: u32,
    pub height: u32,
    pub entries: Vec<AtlasEntry>,
}

impl TextureAtlas {
    pub fn empty() -> Self {
        Self {
            width: 256,
            height: 256,
            entries: Vec::new(),
        }
    }
}
