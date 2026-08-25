//! LightTexture — MC's `net.minecraft.client.renderer.LightTexture`.
//!
//! A 16×16 RGBA8 texture where x = block light level, y = sky light level.
//! Each frame the CPU computes all 256 texels by translating `lightmap.fsh`
//! and uploads the result. The block shader samples this texture via UV2
//! coordinates packed per-vertex.

use metavox_worldgen::timeline::DayTimeline;

/// Parameters for one frame's lightmap computation (MC's LightmapInfo UBO).
#[derive(Clone, Debug)]
pub struct LightmapParams {
    /// `DimensionType.ambientLight` — overworld = 0.0.
    pub ambient_light_factor: f32,
    /// Day/night + weather factor (1.0 day, ~0.24 night).
    pub sky_factor: f32,
    /// `blockLightRedFlicker + 1.5` (torch flicker, ~1.5).
    pub block_factor: f32,
    /// Night vision effect strength (0 = none).
    pub night_vision: f32,
    /// Darkness effect scale (0 = none).
    pub darkness_scale: f32,
    /// World darkening (boss fog, etc.) — 0 normally.
    pub darken_world_factor: f32,
    /// Gamma option (MC default 0 → notGamma disabled).
    pub brightness_factor: f32,
    /// Sky light tint RGB from the day timeline.
    pub sky_light_color: [f32; 3],
    /// Ambient color (End flash tint; overworld = [1,1,1]).
    pub ambient_color: [f32; 3],
}

impl Default for LightmapParams {
    fn default() -> Self {
        Self {
            ambient_light_factor: 0.0,
            sky_factor: 1.0,
            block_factor: 1.5,
            night_vision: 0.0,
            darkness_scale: 0.0,
            darken_world_factor: 0.0,
            brightness_factor: 0.0,
            sky_light_color: [1.0, 1.0, 1.0],
            ambient_color: [1.0, 1.0, 1.0],
        }
    }
}

/// MC's `LightTexture.getBrightness`: `lerp(ambient, level/(4-3*level), 1.0)`.
#[inline]
pub fn get_brightness(ambient: f32, level: f32) -> f32 {
    let b = level / (4.0 - 3.0 * level);
    ambient + (1.0 - ambient) * b
}

/// MC's lightmap.fsh `notGamma`.
fn not_gamma(color: [f32; 3]) -> [f32; 3] {
    let max_c = color[0].max(color[1]).max(color[2]);
    if max_c <= 0.0 {
        return [0.0; 3];
    }
    let inv = 1.0 - max_c;
    let scaled = 1.0 - inv * inv * inv * inv;
    let factor = scaled / max_c;
    [color[0] * factor, color[1] * factor, color[2] * factor]
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Compute one texel of the lightmap (translation of lightmap.fsh `main()`).
pub fn texel(block: u8, sky: u8, p: &LightmapParams) -> [u8; 4] {
    let bb = get_brightness(p.ambient_light_factor, block as f32 / 15.0) * p.block_factor;
    let sb = get_brightness(p.ambient_light_factor, sky as f32 / 15.0) * p.sky_factor;

    // Block warm-color cubic curve.
    let mut c = [
        bb,
        bb * ((bb * 0.6 + 0.4) * 0.6 + 0.4),
        bb * (bb * bb * 0.6 + 0.4),
    ];

    // Mix with ambient color.
    c = mix3(c, p.ambient_color, p.ambient_light_factor);

    // Add sky light contribution.
    c[0] += p.sky_light_color[0] * sb;
    c[1] += p.sky_light_color[1] * sb;
    c[2] += p.sky_light_color[2] * sb;

    // First desaturation pass.
    c = mix3(c, [0.75; 3], 0.04);

    // Darken world (boss fog) — only when ambient_light_factor == 0.
    if p.ambient_light_factor == 0.0 && p.darken_world_factor > 0.0 {
        let darkened = [c[0] * 0.7, c[1] * 0.6, c[2] * 0.6];
        c = mix3(c, darkened, p.darken_world_factor);
    }

    // Night vision — scale up uniformly.
    if p.night_vision > 0.0 {
        let max_c = c[0].max(c[1]).max(c[2]);
        if max_c < 1.0 && max_c > 0.0 {
            let bright = [c[0] / max_c, c[1] / max_c, c[2] / max_c];
            c = mix3(c, bright, p.night_vision);
        }
    }

    // Darkness effect subtraction.
    if p.ambient_light_factor == 0.0 && p.darkness_scale > 0.0 {
        c[0] -= p.darkness_scale;
        c[1] -= p.darkness_scale;
        c[2] -= p.darkness_scale;
    }

    // Clamp.
    c[0] = c[0].clamp(0.0, 1.0);
    c[1] = c[1].clamp(0.0, 1.0);
    c[2] = c[2].clamp(0.0, 1.0);

    // Gamma (brightness_factor > 0 enables notGamma blend).
    if p.brightness_factor > 0.0 {
        let ng = not_gamma(c);
        c = mix3(c, ng, p.brightness_factor);
    }

    // Second desaturation pass.
    c = mix3(c, [0.75; 3], 0.04);

    [
        (c[0] * 255.0).round() as u8,
        (c[1] * 255.0).round() as u8,
        (c[2] * 255.0).round() as u8,
        255,
    ]
}

/// Fill a 16×16 RGBA pixel buffer (1024 bytes). Row y = sky level, column x =
/// block level. MC's lightmap has block on x-axis, sky on y-axis.
pub fn fill_lightmap(pixels: &mut [u8; 16 * 16 * 4], params: &LightmapParams) {
    for sky in 0..16u8 {
        for block in 0..16u8 {
            let rgba = texel(block, sky, params);
            let offset = (sky as usize * 16 + block as usize) * 4;
            pixels[offset] = rgba[0];
            pixels[offset + 1] = rgba[1];
            pixels[offset + 2] = rgba[2];
            pixels[offset + 3] = rgba[3];
        }
    }
}

/// Compute the sky light factor from time of day and weather.
///
/// MC pipeline: DAY timeline keyframes (1.0 day, 0.24 night) → weather
/// ALPHA_BLEND toward 0.24 (rain α=0.3125, thunder α=0.52734375).
pub fn sky_factor(timeline: &DayTimeline, day_time: f64, rain_level: f32, thunder_level: f32) -> f32 {
    // Sample the DAY timeline's sky_color track — its RGB channels encode the
    // brightness multiplier (white=1.0 day, black=0.0 night). MC uses a
    // dedicated SKY_LIGHT_FACTOR track with keyframes at 730/11270/13140/22860
    // (values 1.0/1.0/0.24/0.24). We replicate that directly.
    let t = day_time % timeline.period;
    let base = sky_factor_from_tick(t);

    // Weather: ALPHA_BLEND toward 0.24.
    let after_rain = if rain_level > 0.0 {
        let rain_target = base + (0.24 - base) * 0.3125;
        base + (rain_target - base) * rain_level
    } else {
        base
    };

    if thunder_level > 0.0 {
        let thunder_target = after_rain + (0.24 - after_rain) * 0.52734375;
        after_rain + (thunder_target - after_rain) * thunder_level
    } else {
        after_rain
    }
}

/// MC's DAY timeline SKY_LIGHT_FACTOR track:
/// keyframes (730, 1.0), (11270, 1.0), (13140, 0.24), (22860, 0.24).
fn sky_factor_from_tick(t: f64) -> f32 {
    const DAY: f64 = 1.0;
    const NIGHT: f64 = 0.24;

    if t >= 730.0 && t <= 11270.0 {
        DAY as f32
    } else if t > 11270.0 && t < 13140.0 {
        // Sunset transition: 1.0 → 0.24
        let alpha = (t - 11270.0) / (13140.0 - 11270.0);
        (DAY + (NIGHT - DAY) * alpha) as f32
    } else if t >= 13140.0 && t <= 22860.0 {
        NIGHT as f32
    } else {
        // Sunrise transition: 0.24 → 1.0 (wraps around 24000→0→730)
        let elapsed = if t > 22860.0 {
            t - 22860.0
        } else {
            t + (24000.0 - 22860.0)
        };
        let span = (24000.0 - 22860.0) + 730.0;
        let alpha = elapsed / span;
        (NIGHT + (DAY - NIGHT) * alpha) as f32
    }
}

/// Extract sky light color RGB from the timeline's sky_color track.
pub fn sky_light_color(timeline: &DayTimeline, day_time: f64) -> [f32; 3] {
    let c = timeline.sky_color_at(day_time);
    [c[0] as f32, c[1] as f32, c[2] as f32]
}

/// GPU-resident 16×16 lightmap texture.
pub struct LightmapTexture {
    pub texture: wgpu::Texture,
    pub bind_group: wgpu::BindGroup,
    pixels: [u8; 16 * 16 * 4],
}

impl LightmapTexture {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, bind_group_layout: &wgpu::BindGroupLayout) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lightmap"),
            size: wgpu::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let pixels = [255u8; 16 * 16 * 4];
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &pixels,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(16 * 4),
                rows_per_image: Some(16),
            },
            wgpu::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("lightmap_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lightmap_bg"),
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
            bind_group,
            pixels,
        }
    }

    /// Recompute and upload the lightmap (call when params change).
    pub fn update(&mut self, queue: &wgpu::Queue, params: &LightmapParams) {
        fill_lightmap(&mut self.pixels, params);
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &self.pixels,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(16 * 4),
                rows_per_image: Some(16),
            },
            wgpu::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// MC's `LightTexture.pack`: `block << 4 | sky << 20`.
#[inline]
pub const fn pack_light(block: u8, sky: u8) -> u32 {
    (block as u32) << 4 | (sky as u32) << 20
}

/// MC's `LightTexture.FULL_BRIGHT` = pack(15, 15) = 15728880.
pub const FULL_BRIGHT: u32 = pack_light(15, 15);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_brightness_endpoints() {
        // level=0 → 0/(4-0) = 0
        assert!((get_brightness(0.0, 0.0) - 0.0).abs() < 1e-6);
        // level=1 → 1/(4-3) = 1
        assert!((get_brightness(0.0, 1.0) - 1.0).abs() < 1e-6);
        // level=0.5 → 0.5/(4-1.5) = 0.2
        assert!((get_brightness(0.0, 0.5) - 0.2).abs() < 1e-6);
        // With ambient=1.0, always returns 1.0 (lerp to 1)
        assert!((get_brightness(1.0, 0.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn full_bright_constant() {
        assert_eq!(FULL_BRIGHT, 15728880);
    }

    #[test]
    fn pack_unpack() {
        let packed = pack_light(10, 12);
        assert_eq!((packed >> 4) & 15, 10);
        assert_eq!((packed >> 20) & 15, 12);
    }

    #[test]
    fn texel_darkest() {
        let p = LightmapParams::default();
        let t = texel(0, 0, &p);
        // block=0, sky=0: bb=0, sb=0 → color near 0 + 0.04 desaturation
        // After two mix(0.75, 0.04) passes: ~0.75*0.04*2 ≈ 0.06
        assert!(t[0] < 20, "r={}", t[0]);
        assert!(t[1] < 20, "g={}", t[1]);
        assert!(t[2] < 20, "b={}", t[2]);
        assert_eq!(t[3], 255);
    }

    #[test]
    fn texel_full_bright() {
        let p = LightmapParams::default();
        let t = texel(15, 15, &p);
        // block=15 → bb=1.5, sky=15 → sb=1.0; very bright
        assert!(t[0] > 200, "r={}", t[0]);
        assert!(t[1] > 200, "g={}", t[1]);
        assert!(t[2] > 200, "b={}", t[2]);
    }

    #[test]
    fn texel_block_only() {
        let p = LightmapParams::default();
        // Use block=8: warm cubic curve gives r > g > b before saturation.
        let t = texel(8, 0, &p);
        assert!(t[0] > t[2], "r={} b={}", t[0], t[2]);
    }

    #[test]
    fn texel_sky_only() {
        let p = LightmapParams::default();
        let t = texel(0, 15, &p);
        // Sky adds white (sky_light_color=[1,1,1]) → neutral bright
        assert!(t[0] > 150, "r={}", t[0]);
        // Should be roughly equal channels (white sky)
        let diff = (t[0] as i32 - t[1] as i32).abs();
        assert!(diff < 10, "r={} g={}", t[0], t[1]);
    }

    #[test]
    fn sky_factor_noon_is_one() {
        let tl = DayTimeline::new();
        let f = sky_factor(&tl, 6000.0, 0.0, 0.0);
        assert!((f - 1.0).abs() < 0.01, "got {f}");
    }

    #[test]
    fn sky_factor_midnight_is_night() {
        let tl = DayTimeline::new();
        let f = sky_factor(&tl, 18000.0, 0.0, 0.0);
        assert!((f - 0.24).abs() < 0.01, "got {f}");
    }

    #[test]
    fn sky_factor_rain_darkens() {
        let tl = DayTimeline::new();
        let clear = sky_factor(&tl, 6000.0, 0.0, 0.0);
        let rainy = sky_factor(&tl, 6000.0, 1.0, 0.0);
        assert!(rainy < clear, "clear={clear} rainy={rainy}");
        // rain α=0.3125 toward 0.24: lerp(0.3125, 1.0, 0.24) = 0.7625
        assert!((rainy - 0.7625).abs() < 0.01, "got {rainy}");
    }

    #[test]
    fn sky_factor_thunder_darkens_more() {
        let tl = DayTimeline::new();
        let rainy = sky_factor(&tl, 6000.0, 1.0, 0.0);
        let storm = sky_factor(&tl, 6000.0, 1.0, 1.0);
        assert!(storm < rainy, "rainy={rainy} storm={storm}");
    }

    #[test]
    fn sky_light_color_noon_white() {
        let tl = DayTimeline::new();
        let c = sky_light_color(&tl, 6000.0);
        assert!((c[0] - 1.0).abs() < 0.01);
        assert!((c[1] - 1.0).abs() < 0.01);
        assert!((c[2] - 1.0).abs() < 0.01);
    }

    #[test]
    fn sky_light_color_midnight_dark() {
        let tl = DayTimeline::new();
        let c = sky_light_color(&tl, 18000.0);
        assert!(c[0] < 0.01);
        assert!(c[1] < 0.01);
        assert!(c[2] < 0.01);
    }

    #[test]
    fn fill_lightmap_size() {
        let mut pixels = [0u8; 16 * 16 * 4];
        let p = LightmapParams::default();
        fill_lightmap(&mut pixels, &p);
        // All alpha = 255
        for i in 0..256 {
            assert_eq!(pixels[i * 4 + 3], 255);
        }
        // Corner (0,0) is darkest, (15,15) is brightest
        assert!(pixels[0] < pixels[255 * 4]);
    }

    #[test]
    fn monotonic_brightness() {
        let p = LightmapParams::default();
        // Increasing block light should increase brightness (sky=15 fixed)
        let mut prev = 0u8;
        for block in 0..=15u8 {
            let t = texel(block, 15, &p);
            assert!(t[0] >= prev, "block={block} r={} < prev={}", t[0], prev);
            prev = t[0];
        }
    }
}
