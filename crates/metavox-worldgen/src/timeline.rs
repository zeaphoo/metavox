//! Day/night timeline system — ports MC 1.21.11's data-driven `Timeline` tracks.
//!
//! Source: `data/minecraft/timeline/day.json` (period = 24000 ticks).

/// Interpolation mode between keyframes.
#[derive(Clone, Copy, Debug)]
pub enum Ease {
    Linear,
    Constant,
    CubicBezier([f64; 4]),
}

/// How a track's value combines with the base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modifier {
    Replace,
    Multiply,
    Maximum,
}

/// A single keyframe: (tick, RGBA as [f64; 4] in 0..1).
#[derive(Clone, Copy, Debug)]
pub struct Keyframe {
    pub tick: f64,
    pub value: [f64; 4],
}

/// A named animation track.
#[derive(Clone, Debug)]
pub struct Track {
    pub keyframes: Vec<Keyframe>,
    pub modifier: Modifier,
    pub ease: Ease,
}

impl Track {
    /// Sample the track at the given tick (wraps within `period`).
    pub fn sample(&self, tick: f64, period: f64) -> [f64; 4] {
        let kfs = &self.keyframes;
        if kfs.is_empty() {
            return [1.0, 1.0, 1.0, 1.0];
        }
        if kfs.len() == 1 {
            return kfs[0].value;
        }

        let t = tick % period;

        // Find surrounding keyframes (with wraparound).
        let mut prev_idx = kfs.len() - 1;
        let mut next_idx = 0;
        for i in 0..kfs.len() {
            if kfs[i].tick > t {
                next_idx = i;
                prev_idx = if i == 0 { kfs.len() - 1 } else { i - 1 };
                break;
            }
            if i == kfs.len() - 1 {
                prev_idx = i;
                next_idx = 0;
            }
        }

        let prev = &kfs[prev_idx];
        let next = &kfs[next_idx];

        let span = if next_idx > prev_idx {
            next.tick - prev.tick
        } else {
            (period - prev.tick) + next.tick
        };

        let elapsed = if next_idx > prev_idx {
            t - prev.tick
        } else {
            if t >= prev.tick { t - prev.tick } else { t + (period - prev.tick) }
        };

        let alpha = if span <= 0.0 { 0.0 } else { (elapsed / span).clamp(0.0, 1.0) };

        match self.ease {
            Ease::Constant => prev.value,
            Ease::Linear => lerp4(prev.value, next.value, alpha),
            Ease::CubicBezier(pts) => {
                let a = cubic_bezier_ease(alpha, pts);
                lerp4(prev.value, next.value, a)
            }
        }
    }
}

fn lerp4(a: [f64; 4], b: [f64; 4], t: f64) -> [f64; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// Attempt cubic-bezier timing function (CSS-style). Control points define
/// the curve in (time, value) space; we solve for value at parameter `t`.
fn cubic_bezier_ease(t: f64, pts: [f64; 4]) -> f64 {
    // pts = [x1, y1, x2, y2]; solve x(u) = t for u, then return y(u).
    let [x1, y1, x2, y2] = pts;
    // Newton's method to find u where bezier_x(u) = t
    let mut u = t;
    for _ in 0..8 {
        let x = bezier_component(u, x1, x2) - t;
        let dx = bezier_derivative(u, x1, x2);
        if dx.abs() < 1e-10 {
            break;
        }
        u -= x / dx;
        u = u.clamp(0.0, 1.0);
    }
    bezier_component(u, y1, y2)
}

fn bezier_component(t: f64, p1: f64, p2: f64) -> f64 {
    let t2 = t * t;
    let t3 = t2 * t;
    let mt = 1.0 - t;
    let mt2 = mt * mt;
    3.0 * mt2 * t * p1 + 3.0 * mt * t2 * p2 + t3
}

fn bezier_derivative(t: f64, p1: f64, p2: f64) -> f64 {
    let mt = 1.0 - t;
    3.0 * mt * mt * p1 + 6.0 * mt * t * (p2 - p1) + 3.0 * t * t * (1.0 - p2)
}

/// The day timeline with all visual tracks hard-coded from day.json.
pub struct DayTimeline {
    pub period: f64,
    pub sky_color: Track,
    pub fog_color: Track,
    pub sunrise_sunset_color: Track,
    pub star_brightness: Track,
    pub cloud_color: Track,
    pub sun_angle: Track,
    pub moon_angle: Track,
}

fn hex_to_rgba4(hex: u32) -> [f64; 4] {
    [
        ((hex >> 16) & 0xFF) as f64 / 255.0,
        ((hex >> 8) & 0xFF) as f64 / 255.0,
        (hex & 0xFF) as f64 / 255.0,
        ((hex >> 24) & 0xFF) as f64 / 255.0,
    ]
}

fn argb_to_rgba4(argb: i64) -> [f64; 4] {
    let v = argb as u32;
    [
        ((v >> 16) & 0xFF) as f64 / 255.0,
        ((v >> 8) & 0xFF) as f64 / 255.0,
        (v & 0xFF) as f64 / 255.0,
        ((v >> 24) & 0xFF) as f64 / 255.0,
    ]
}

impl DayTimeline {
    pub fn new() -> Self {
        let bezier = Ease::CubicBezier([0.362, 0.241, 0.638, 0.759]);

        let sky_color = Track {
            keyframes: vec![
                Keyframe { tick: 133.0, value: [1.0, 1.0, 1.0, 1.0] },
                Keyframe { tick: 11867.0, value: [1.0, 1.0, 1.0, 1.0] },
                Keyframe { tick: 13670.0, value: [0.0, 0.0, 0.0, 1.0] },
                Keyframe { tick: 22330.0, value: [0.0, 0.0, 0.0, 1.0] },
            ],
            modifier: Modifier::Multiply,
            ease: Ease::Linear,
        };

        let fog_color = Track {
            keyframes: vec![
                Keyframe { tick: 133.0, value: [1.0, 1.0, 1.0, 1.0] },
                Keyframe { tick: 11867.0, value: [1.0, 1.0, 1.0, 1.0] },
                Keyframe { tick: 13670.0, value: hex_to_rgba4(0x0F0F16) },
                Keyframe { tick: 22330.0, value: hex_to_rgba4(0x0F0F16) },
            ],
            modifier: Modifier::Multiply,
            ease: Ease::Linear,
        };

        // sunrise_sunset_color: 32 keyframes, ARGB packed values
        let sunrise_raw: [(f64, i64); 32] = [
            (71.0, 0x5FEFA333u32 as i64),
            (310.0, 0x29F5BA33u32 as i64),
            (565.0, 0x06FBD433u32 as i64),
            (730.0, 0x00FFE533u32 as i64),
            (11270.0, 0x00FFE533u32 as i64),
            (11397.0, 0x04FCD833u32 as i64),
            (11522.0, 0x0FF9CB33u32 as i64),
            (11690.0, 0x29F5BA33u32 as i64),
            (11929.0, 0x5FEFA333u32 as i64),
            (12243.0, 0xB1E78733u32 as i64),
            (12358.0, 0xCCE47E33u32 as i64),
            (12512.0, 0xE9E07233u32 as i64),
            (12613.0, 0xF6DD6B33u32 as i64),
            (12732.0, 0xFEDA6333u32 as i64),
            (12841.0, 0xFED75C33u32 as i64),
            (13035.0, 0xECD25133u32 as i64),
            (13252.0, 0xC1CC4733u32 as i64),
            (13775.0, 0x36BE3733u32 as i64),
            (13888.0, 0x1FBB3533u32 as i64),
            (14039.0, 0x09B73333u32 as i64),
            (14192.0, 0x00B33333u32 as i64),
            (21807.0, 0x00B23333u32 as i64),
            (21961.0, 0x09B73333u32 as i64),
            (22112.0, 0x1FBB3533u32 as i64),
            (22225.0, 0x36BE3733u32 as i64),
            (22748.0, 0xC1CC4733u32 as i64),
            (22965.0, 0xECD25133u32 as i64),
            (23159.0, 0xFED75C33u32 as i64),
            (23272.0, 0xFEDA6333u32 as i64),
            (23488.0, 0xE9E07233u32 as i64),
            (23642.0, 0xCCE47E33u32 as i64),
            (23757.0, 0xB1E78733u32 as i64),
        ];
        let sunrise_sunset_color = Track {
            keyframes: sunrise_raw
                .iter()
                .map(|&(tick, argb)| Keyframe { tick, value: argb_to_rgba4(argb) })
                .collect(),
            modifier: Modifier::Replace,
            ease: Ease::Linear,
        };

        let star_brightness = Track {
            keyframes: vec![
                Keyframe { tick: 92.0, value: [0.037, 0.0, 0.0, 0.0] },
                Keyframe { tick: 627.0, value: [0.0, 0.0, 0.0, 0.0] },
                Keyframe { tick: 11373.0, value: [0.0, 0.0, 0.0, 0.0] },
                Keyframe { tick: 11732.0, value: [0.016, 0.0, 0.0, 0.0] },
                Keyframe { tick: 11959.0, value: [0.044, 0.0, 0.0, 0.0] },
                Keyframe { tick: 12399.0, value: [0.143, 0.0, 0.0, 0.0] },
                Keyframe { tick: 12729.0, value: [0.258, 0.0, 0.0, 0.0] },
                Keyframe { tick: 13228.0, value: [0.5, 0.0, 0.0, 0.0] },
                Keyframe { tick: 22772.0, value: [0.5, 0.0, 0.0, 0.0] },
                Keyframe { tick: 23032.0, value: [0.364, 0.0, 0.0, 0.0] },
                Keyframe { tick: 23356.0, value: [0.225, 0.0, 0.0, 0.0] },
                Keyframe { tick: 23758.0, value: [0.101, 0.0, 0.0, 0.0] },
            ],
            modifier: Modifier::Maximum,
            ease: Ease::Linear,
        };

        let cloud_color = Track {
            keyframes: vec![
                Keyframe { tick: 133.0, value: [1.0, 1.0, 1.0, 1.0] },
                Keyframe { tick: 11867.0, value: [1.0, 1.0, 1.0, 1.0] },
                Keyframe { tick: 13670.0, value: argb_to_rgba4(-15132378i64) },
                Keyframe { tick: 22330.0, value: argb_to_rgba4(-15132378i64) },
            ],
            modifier: Modifier::Multiply,
            ease: Ease::Linear,
        };

        // MC Timelines.DAY tracks: SUN_ANGLE (6000,360°)+(6000,0°),
        // MOON_ANGLE (6000,540°)+(6000,180°), both with the symmetric
        // cubic-bezier easing. Value 0° = celestial body at zenith; the
        // duplicate-tick keyframe pair creates the once-per-day sweep.
        let sun_angle = Track {
            keyframes: vec![
                Keyframe { tick: 6000.0, value: [360.0, 0.0, 0.0, 0.0] },
                Keyframe { tick: 6000.0, value: [0.0, 0.0, 0.0, 0.0] },
            ],
            modifier: Modifier::Replace,
            ease: bezier,
        };
        let moon_angle = Track {
            keyframes: vec![
                Keyframe { tick: 6000.0, value: [540.0, 0.0, 0.0, 0.0] },
                Keyframe { tick: 6000.0, value: [180.0, 0.0, 0.0, 0.0] },
            ],
            modifier: Modifier::Replace,
            ease: bezier,
        };

        Self {
            period: 24000.0,
            sky_color,
            fog_color,
            sunrise_sunset_color,
            star_brightness,
            cloud_color,
            sun_angle,
            moon_angle,
        }
    }

    /// Sun elevation angle in radians. MC: 0 at tick 0 (sunrise), 90° at 6000 (noon).
    pub fn sun_angle(&self, tick: f64) -> f64 {
        let t = tick % self.period;
        (t / self.period) * std::f64::consts::TAU
    }

    /// MC `EnvironmentAttributes.SUN_ANGLE` — the bezier-eased sky rotation
    /// angle used by `SkyRenderer` (radians). 0 = sun at zenith (noon).
    pub fn celestial_sun_angle(&self, tick: f64) -> f64 {
        self.sun_angle.sample(tick, self.period)[0].to_radians()
    }

    /// MC `EnvironmentAttributes.MOON_ANGLE` (radians) — sun angle + 180°.
    pub fn celestial_moon_angle(&self, tick: f64) -> f64 {
        self.moon_angle.sample(tick, self.period)[0].to_radians()
    }

    /// MC `MoonPhase` — phase index 0..8 over the 8-day cycle (FULL_MOON at
    /// day 0). Period 24000×8 with one keyframe per `moonphase.startTick()`.
    pub fn moon_phase(&self, total_day_time: f64) -> u32 {
        let day = (total_day_time / 24000.0).floor();
        day.rem_euclid(8.0) as u32
    }

    /// Sample sky color multiplier at the given tick.
    pub fn sky_color_at(&self, tick: f64) -> [f64; 4] {
        self.sky_color.sample(tick, self.period)
    }

    /// Sample fog color multiplier at the given tick.
    pub fn fog_color_at(&self, tick: f64) -> [f64; 4] {
        self.fog_color.sample(tick, self.period)
    }

    /// Sample sunrise/sunset tint color at the given tick.
    pub fn sunrise_sunset_color_at(&self, tick: f64) -> [f64; 4] {
        self.sunrise_sunset_color.sample(tick, self.period)
    }

    /// Star brightness (0..1) at the given tick.
    pub fn star_brightness_at(&self, tick: f64) -> f64 {
        self.star_brightness.sample(tick, self.period)[0]
    }

    /// MC overworld `CLOUD_COLOR` — base `ARGB.white(0.8)` multiplied by the
    /// `CLOUD_COLOR` modifier track (`MULTIPLY_ARGB`). Returns RGBA floats.
    pub fn cloud_color_at(&self, tick: f64) -> [f32; 4] {
        let m = self.cloud_color.sample(tick, self.period);
        [m[0] as f32, m[1] as f32, m[2] as f32, (0.8 * m[3]) as f32]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noon_sky_is_white() {
        let tl = DayTimeline::new();
        let c = tl.sky_color_at(6000.0);
        assert!((c[0] - 1.0).abs() < 0.01);
        assert!((c[1] - 1.0).abs() < 0.01);
        assert!((c[2] - 1.0).abs() < 0.01);
    }

    #[test]
    fn midnight_sky_is_dark() {
        let tl = DayTimeline::new();
        let c = tl.sky_color_at(18000.0);
        assert!(c[0] < 0.01);
        assert!(c[1] < 0.01);
        assert!(c[2] < 0.01);
    }

    #[test]
    fn noon_fog_is_white() {
        let tl = DayTimeline::new();
        let c = tl.fog_color_at(6000.0);
        assert!((c[0] - 1.0).abs() < 0.01);
    }

    #[test]
    fn midnight_fog_is_dark_blue() {
        let tl = DayTimeline::new();
        let c = tl.fog_color_at(18000.0);
        // #0f0f16
        assert!((c[0] - 15.0 / 255.0).abs() < 0.02);
        assert!((c[2] - 22.0 / 255.0).abs() < 0.02);
    }

    #[test]
    fn star_brightness_noon_is_zero() {
        let tl = DayTimeline::new();
        assert!(tl.star_brightness_at(6000.0) < 0.001);
    }

    #[test]
    fn star_brightness_midnight() {
        let tl = DayTimeline::new();
        assert!(tl.star_brightness_at(18000.0) > 0.4);
    }

    #[test]
    fn sunrise_color_at_tick_310() {
        let tl = DayTimeline::new();
        let c = tl.sunrise_sunset_color_at(310.0);
        // #29F5BA33 is ARGB: A=0x29, R=0xF5, G=0xBA, B=0x33
        assert!((c[0] - 0xF5 as f64 / 255.0).abs() < 0.01);
        assert!((c[1] - 0xBA as f64 / 255.0).abs() < 0.01);
        assert!((c[3] - 0x29 as f64 / 255.0).abs() < 0.01);
    }

    #[test]
    fn cubic_bezier_midpoint() {
        let v = cubic_bezier_ease(0.5, [0.362, 0.241, 0.638, 0.759]);
        assert!((v - 0.5).abs() < 0.05);
    }
}
