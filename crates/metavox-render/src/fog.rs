//! Fog computation — ports MC 1.21.11's `FogRenderer` atmospheric/water/lava fog.

use metavox_worldgen::biome;
use metavox_worldgen::timeline::DayTimeline;

/// Computed fog state for the current frame.
#[derive(Clone, Copy, Debug)]
pub struct FogState {
    pub color: [f32; 4],
    pub start: f32,
    pub end: f32,
    pub sky_color: [f32; 3],
}

/// Compute atmospheric fog for the given conditions.
///
/// `render_distance_blocks` = render_distance_chunks * 16.
pub fn compute_atmospheric_fog(
    timeline: &DayTimeline,
    day_time: f64,
    biome_name: &str,
    render_distance_blocks: f32,
    camera_forward: [f32; 3],
) -> FogState {
    let tick = day_time % 24000.0;

    // Base biome colors
    let biome_fog = biome::fog_color(biome_name);
    let biome_sky = biome::sky_color(biome_name);

    // Timeline multipliers
    let fog_mult = timeline.fog_color_at(tick);
    let sky_mult = timeline.sky_color_at(tick);

    let mut fog_rgb = [
        (biome_fog[0] as f32 / 255.0) * fog_mult[0] as f32,
        (biome_fog[1] as f32 / 255.0) * fog_mult[1] as f32,
        (biome_fog[2] as f32 / 255.0) * fog_mult[2] as f32,
    ];
    let sky_rgb = [
        (biome_sky[0] as f32 / 255.0) * sky_mult[0] as f32,
        (biome_sky[1] as f32 / 255.0) * sky_mult[1] as f32,
        (biome_sky[2] as f32 / 255.0) * sky_mult[2] as f32,
    ];

    // Sunrise/sunset tint: blend based on dot(camera_forward, sun_direction)
    let sunrise = timeline.sunrise_sunset_color_at(tick);
    let sun_angle = timeline.sun_angle(tick);
    // Sun direction: rises in +Z, sets in -Z; elevation from angle
    let sun_dir = [
        0.0f32,
        -(sun_angle as f32).cos(),
        (sun_angle as f32).sin(),
    ];
    let dot = camera_forward[0] * sun_dir[0]
        + camera_forward[1] * sun_dir[1]
        + camera_forward[2] * sun_dir[2];
    let sunrise_alpha = (sunrise[3] as f32) * dot.max(0.0);
    if sunrise_alpha > 0.001 {
        for i in 0..3 {
            fog_rgb[i] = srgb_lerp(sunrise_alpha, fog_rgb[i], sunrise[i] as f32);
        }
    }

    // Sky blend: fog blends toward sky color based on render distance
    let sky_fog_end = render_distance_blocks;
    let factor = 1.0 - clamped_lerp(sky_fog_end / (16.0 * 32.0), 0.25, 1.0).powf(0.25);
    for i in 0..3 {
        fog_rgb[i] = srgb_lerp(factor, fog_rgb[i], sky_rgb[i]);
    }

    // Fog distances: MC formula
    let rd = render_distance_blocks;
    let start = rd - (rd / 10.0).clamp(4.0, 64.0);
    let end = rd;

    FogState {
        color: [fog_rgb[0], fog_rgb[1], fog_rgb[2], 1.0],
        start,
        end,
        sky_color: sky_rgb,
    }
}

/// Compute water fog (when camera is submerged in water).
pub fn compute_water_fog(biome_name: &str) -> FogState {
    let wc = biome::water_fog_color(biome_name);
    let end = biome::water_fog_end_distance(biome_name);
    FogState {
        color: [
            wc[0] as f32 / 255.0,
            wc[1] as f32 / 255.0,
            wc[2] as f32 / 255.0,
            1.0,
        ],
        start: -8.0,
        end,
        sky_color: [
            wc[0] as f32 / 255.0,
            wc[1] as f32 / 255.0,
            wc[2] as f32 / 255.0,
        ],
    }
}

/// Compute lava fog (when camera is inside lava).
/// MC `LavaFogEnvironment`: color `#992600` (-6743808), start 0.25, end 1.0
/// (fire resistance → 0..5, spectator → -8..rd/2).
pub fn compute_lava_fog() -> FogState {
    FogState {
        color: [0x99 as f32 / 255.0, 0x26 as f32 / 255.0, 0.0, 1.0],
        start: 0.25,
        end: 1.0,
        sky_color: [0x99 as f32 / 255.0, 0x26 as f32 / 255.0, 0.0],
    }
}

/// Compute powder snow fog (when camera is inside a powder snow block).
/// MC `PowderedSnowFogEnvironment`: color `#9FB8CC` (-6308916), 0..2.
pub fn compute_powder_snow_fog() -> FogState {
    let c = [
        0x9F as f32 / 255.0,
        0xB8 as f32 / 255.0,
        0xCC as f32 / 255.0,
    ];
    FogState {
        color: [c[0], c[1], c[2], 1.0],
        start: 0.0,
        end: 2.0,
        sky_color: c,
    }
}

/// Compute blindness fog (MC `BlindnessFogEnvironment`):
/// `f1 = infinite ? 5 : lerp(min(1, duration/20), renderDistance, 5)`,
/// start = f1·0.25, end = f1. The color itself is the base fog color
/// darkened to black via the darkness factor.
pub fn compute_blindness_fog(render_distance_blocks: f32, duration: i32) -> FogState {
    let f1 = if duration < 0 {
        5.0
    } else {
        let t = ((duration as f32) / 20.0).min(1.0);
        render_distance_blocks + (5.0 - render_distance_blocks) * t
    };
    FogState {
        color: [0.0, 0.0, 0.0, 1.0],
        start: f1 * 0.25,
        end: f1,
        sky_color: [0.0, 0.0, 0.0],
    }
}

/// Compute darkness fog (MC `DarknessFogEnvironment`):
/// `f1 = lerp(blendFactor, renderDistance, 15)`, start = f1·0.75, end = f1.
pub fn compute_darkness_fog(render_distance_blocks: f32, blend: f32) -> FogState {
    let f1 = render_distance_blocks + (15.0 - render_distance_blocks) * blend.clamp(0.0, 1.0);
    FogState {
        color: [0.0, 0.0, 0.0, 1.0],
        start: f1 * 0.75,
        end: f1,
        sky_color: [0.0, 0.0, 0.0],
    }
}

/// MC `FogRenderer.computeFogColor` darkness application: the fog color is
/// scaled by `(1 - darkness)²` (void darkness + blindness/darkness effects).
pub fn apply_darkness(fog: &mut FogState, darkness: f32) {
    if darkness <= 0.0 {
        return;
    }
    let mult = (1.0 - darkness) * (1.0 - darkness);
    fog.color[0] *= mult;
    fog.color[1] *= mult;
    fog.color[2] *= mult;
    fog.sky_color[0] *= mult;
    fog.sky_color[1] *= mult;
    fog.sky_color[2] *= mult;
}

/// sRGB-aware linear interpolation (MC's `Mth.lerp` in sRGB space).
fn srgb_lerp(t: f32, a: f32, b: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    a + (b - a) * t
}

fn clamped_lerp(value: f32, min: f32, max: f32) -> f32 {
    ((value - min) / (max - min)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fog_distance_12_chunks() {
        let tl = DayTimeline::new();
        let fog = compute_atmospheric_fog(&tl, 6000.0, "plains", 192.0, [0.0, 0.0, 1.0]);
        // start = 192 - clamp(19.2, 4, 64) = 192 - 19.2 = 172.8
        assert!((fog.start - 172.8).abs() < 0.1);
        assert!((fog.end - 192.0).abs() < 0.1);
    }

    #[test]
    fn water_fog_defaults() {
        let fog = compute_water_fog("plains");
        assert!((fog.start - (-8.0)).abs() < 0.01);
        assert!((fog.end - 96.0).abs() < 0.01);
    }

    #[test]
    fn water_fog_swamp_shorter() {
        let fog = compute_water_fog("swamp");
        assert!(fog.end < 96.0);
    }

    #[test]
    fn lava_fog_very_close() {
        let fog = compute_lava_fog();
        assert!((fog.end - 1.0).abs() < 0.01);
    }

    #[test]
    fn noon_fog_is_bright() {
        let tl = DayTimeline::new();
        let fog = compute_atmospheric_fog(&tl, 6000.0, "plains", 192.0, [0.0, 0.0, 1.0]);
        // At noon, fog multiplier is white, so fog color ≈ biome fog color
        assert!(fog.color[0] > 0.5);
        assert!(fog.color[1] > 0.5);
        assert!(fog.color[2] > 0.5);
    }

    #[test]
    fn midnight_fog_is_dark() {
        let tl = DayTimeline::new();
        let fog = compute_atmospheric_fog(&tl, 18000.0, "plains", 192.0, [0.0, 0.0, 1.0]);
        assert!(fog.color[0] < 0.2);
        assert!(fog.color[1] < 0.2);
    }
}
