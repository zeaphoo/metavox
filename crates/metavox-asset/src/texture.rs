//! Texture loading and simple atlas stitching.
//!
//! Loads PNG textures from Minecraft assets and packs them into a GPU-ready atlas.

use std::collections::HashMap;

/// Raw RGBA8 image data.
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>, // RGBA, row-major
}

/// A simple texture atlas that packs textures into a fixed-size sheet.
pub struct SimpleAtlas {
    pub width: u32,
    pub height: u32,
    /// Atlas pixel data (RGBA).
    pub data: Vec<u8>,
    /// Texture path → UV rect in normalized coordinates (0..1).
    pub entries: HashMap<String, AtlasRegion>,
}

#[derive(Debug, Clone, Copy)]
pub struct AtlasRegion {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}

impl SimpleAtlas {
    /// Create a new empty atlas of the given size.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0; (width * height * 4) as usize],
            entries: HashMap::new(),
        }
    }

    /// Add a texture to the atlas. Returns its UV region.
    /// Uses a simple row-packing strategy: place textures left-to-right,
    /// wrapping to the next row when needed.
    pub fn add_texture(
        &mut self,
        name: &str,
        image: &ImageData,
        cursor: &mut (u32, u32, u32), // (x, y, current_row_height)
    ) -> Option<AtlasRegion> {
        let (ref mut cx, ref mut cy, ref mut row_h) = *cursor;

        // Wrap to next row if needed
        if *cx + image.width > self.width {
            *cx = 0;
            *cy += *row_h;
            *row_h = 0;
        }

        // Check if we overflow
        if *cy + image.height > self.height {
            return None;
        }

        // Copy pixel data
        for row in 0..image.height {
            let src_start = (row * image.width * 4) as usize;
            let src_end = src_start + (image.width * 4) as usize;
            let dst_start = ((*cy + row) * self.width + *cx) as usize * 4;
            self.data[dst_start..dst_start + (image.width * 4) as usize]
                .copy_from_slice(&image.data[src_start..src_end]);
        }

        let u0 = *cx as f32 / self.width as f32;
        let v0 = *cy as f32 / self.height as f32;
        let u1 = (*cx + image.width) as f32 / self.width as f32;
        let v1 = (*cy + image.height) as f32 / self.height as f32;

        let region = AtlasRegion { u0, v0, u1, v1 };

        *cx += image.width;
        *row_h = (*row_h).max(image.height);

        self.entries.insert(name.to_string(), region);
        Some(region)
    }
}

/// Decode a PNG file into raw RGBA8 data.
pub fn decode_png(data: &[u8]) -> Result<ImageData, anyhow::Error> {
    let img = image::load_from_memory(data)?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(ImageData {
        width,
        height,
        data: rgba.into_raw(),
    })
}

/// Crop an animated texture to its first square frame.
///
/// Minecraft stores animated textures (e.g. `water_still.png`) as a vertical strip
/// of `width x width` frames. Packing the full strip into the atlas would corrupt the
/// row packing and squish the texture, so only the first frame is kept.
pub fn first_frame(img: ImageData) -> ImageData {
    if img.height <= img.width {
        return img;
    }
    let frame = img.width;
    let len = (frame * frame * 4) as usize;
    ImageData {
        width: frame,
        height: frame,
        data: img.data[..len].to_vec(),
    }
}

/// MC `TextureMetadataSection` (`<path>.png.mcmeta` `animation` block).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimationMeta {
    /// Ticks per frame (MC `frametime`, default 1).
    pub frametime: u32,
    /// Explicit frame order by strip index; `None` = all frames in order.
    pub frames: Option<Vec<u32>>,
}

/// Parse a `.png.mcmeta` JSON blob; `None` when there is no usable
/// `animation` section.
pub fn parse_animation_mcmeta(json: &str) -> Option<AnimationMeta> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let anim = v.get("animation")?;
    let frametime = anim
        .get("frametime")
        .and_then(|f| f.as_u64())
        .map(|f| f.max(1) as u32)
        .unwrap_or(1);
    let frames = anim.get("frames").and_then(|f| f.as_array()).map(|arr| {
        arr.iter()
            .map(|e| {
                if let Some(i) = e.as_u64() {
                    i as u32
                } else {
                    // {"index": n, "time": t} object form.
                    e.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as u32
                }
            })
            .collect::<Vec<u32>>()
    });
    if frames.as_ref().is_some_and(|f| f.is_empty()) {
        return None;
    }
    Some(AnimationMeta { frametime, frames })
}

/// Extract frame `index` from a vertical-strip animated texture
/// (each frame is `width x width`).
pub fn frame_at(img: &ImageData, index: u32) -> ImageData {
    let frame = img.width;
    let start = (index * frame * frame * 4) as usize;
    let len = (frame * frame * 4) as usize;
    let data = if start + len <= img.data.len() {
        img.data[start..start + len].to_vec()
    } else {
        vec![0; len]
    };
    ImageData {
        width: frame,
        height: frame,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_mcmeta_defaults() {
        let m = parse_animation_mcmeta(r#"{"animation":{}}"#).unwrap();
        assert_eq!(m.frametime, 1);
        assert_eq!(m.frames, None);
    }

    #[test]
    fn parse_mcmeta_frametime_and_frames() {
        let m = parse_animation_mcmeta(
            r#"{"animation":{"frametime":2,"frames":[0,1,2,1]}}"#,
        )
        .unwrap();
        assert_eq!(m.frametime, 2);
        assert_eq!(m.frames.as_deref(), Some(&[0u32, 1, 2, 1][..]));
    }

    #[test]
    fn parse_mcmeta_object_frames() {
        let m = parse_animation_mcmeta(
            r#"{"animation":{"frames":[{"index":3,"time":5}]}}"#,
        )
        .unwrap();
        assert_eq!(m.frames.as_deref(), Some(&[3u32][..]));
    }

    #[test]
    fn parse_mcmeta_no_animation() {
        assert!(parse_animation_mcmeta(r#"{}"#).is_none());
        assert!(parse_animation_mcmeta("not json").is_none());
    }

    #[test]
    fn frame_at_crops_strip() {
        let img = ImageData {
            width: 2,
            height: 4,
            data: (0..32).collect(),
        };
        let f1 = frame_at(&img, 1);
        assert_eq!(f1.width, 2);
        assert_eq!(f1.height, 2);
        assert_eq!(f1.data, (16..32).collect::<Vec<u8>>());
        // Out-of-range frame returns blank pixels instead of panicking.
        let f9 = frame_at(&img, 9);
        assert_eq!(f9.data, vec![0; 16]);
    }
}
