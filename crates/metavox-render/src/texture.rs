//! GPU-side texture and atlas management.

use metavox_asset::texture::{decode_png, SimpleAtlas};

/// GPU-resident texture atlas.
pub struct GpuAtlas {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub bind_group: wgpu::BindGroup,
}

impl GpuAtlas {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: &SimpleAtlas,
        bind_group_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("block_atlas"),
            size: wgpu::Extent3d {
                width: atlas.width,
                height: atlas.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas.data,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(atlas.width * 4),
                rows_per_image: Some(atlas.height),
            },
            wgpu::Extent3d {
                width: atlas.width,
                height: atlas.height,
                depth_or_array_layers: 1,
            },
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("atlas_bg"),
            layout: bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        Self {
            texture,
            view,
            sampler,
            bind_group,
        }
    }
}

/// MC default font glyph sheet — `assets/minecraft/textures/font/ascii.png`:
/// a 128×128 RGBA sheet holding a 16×16 grid of 8×8 px glyph cells (chars
/// 0x00..0xFF, char `c` at grid column `c % 16`, row `c / 16`; white glyphs
/// on transparent, so the entity shader's alpha cutout isolates the ink).
///
/// Uploaded as its own [`GpuAtlas`] and sampled by the sign-text pass
/// (MC `Font`/`SignRenderer` render sign lines as glyph quads).
pub struct GlyphSheet {
    /// 128×128 atlas whose `data` is the decoded sheet (row-major RGBA).
    pub atlas: SimpleAtlas,
    /// Per-char `(u0, v0, u1, v1)` into `atlas` (v grows downward in the
    /// source PNG, so `v0` is the glyph cell's top row).
    pub char_uvs: [[f32; 4]; 256],
}

impl GlyphSheet {
    /// Build a glyph sheet from the raw PNG bytes of `font/ascii.png`.
    /// Returns `None` unless the image is exactly the 128×128 MC default
    /// font sheet (16×16 grid of 8×8 glyphs).
    pub fn from_ascii_png(data: &[u8]) -> Option<Self> {
        let img = decode_png(data).ok()?;
        if img.width != 128 || img.height != 128 {
            return None;
        }
        let mut atlas = SimpleAtlas::new(128, 128);
        atlas.data.copy_from_slice(&img.data);
        let mut char_uvs = [[0.0f32; 4]; 256];
        for c in 0..256usize {
            let col = (c % 16) as f32;
            let row = (c / 16) as f32;
            char_uvs[c] = [
                col * 8.0 / 128.0,
                row * 8.0 / 128.0,
                (col + 1.0) * 8.0 / 128.0,
                (row + 1.0) * 8.0 / 128.0,
            ];
        }
        Some(Self { atlas, char_uvs })
    }
}
