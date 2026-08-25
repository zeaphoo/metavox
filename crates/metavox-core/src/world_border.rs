//! World border — maps to `net.minecraft.world.level.border.WorldBorder`.

use crate::aabb::Aabb;

pub const MAX_SIZE: f64 = 5.9999968e7;
pub const MAX_CENTER_COORDINATE: f64 = 2.9999984e7;
/// 9.999999747378752E-6D clamp epsilon used by MC border bounds checks.
const CLAMP_EPSILON: f64 = 9.999999747378752e-6;

fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

fn abs_max(a: f64, b: f64) -> f64 {
    a.abs().max(b.abs())
}

/// `net.minecraft.world.level.border.BorderStatus` — colors are ARGB ints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderStatus {
    Growing,
    Shrinking,
    Stationary,
}

impl BorderStatus {
    pub fn color(self) -> u32 {
        match self {
            BorderStatus::Growing => 0x0040ff80,
            BorderStatus::Shrinking => 0x00ff3030,
            BorderStatus::Stationary => 0x0020a0ff,
        }
    }
}

/// Static border extent (`WorldBorder$StaticBorderExtent`).
#[derive(Debug, Clone)]
pub struct StaticBorderExtent {
    pub size: f64,
    pub min_x: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_z: f64,
}

impl StaticBorderExtent {
    pub fn new(size: f64) -> Self {
        let mut e = Self {
            size,
            min_x: 0.0,
            min_z: 0.0,
            max_x: 0.0,
            max_z: 0.0,
        };
        e.update_box(0.0, 0.0, 29999984);
        e
    }

    /// `updateBox()` — recompute min/max clamped to ±absoluteMaxSize.
    pub fn update_box(&mut self, center_x: f64, center_z: f64, absolute_max_size: i32) {
        let am = absolute_max_size as f64;
        self.min_x = (center_x - self.size / 2.0).clamp(-am, am);
        self.min_z = (center_z - self.size / 2.0).clamp(-am, am);
        self.max_x = (center_x + self.size / 2.0).clamp(-am, am);
        self.max_z = (center_z + self.size / 2.0).clamp(-am, am);
    }
}

/// Moving border extent (`WorldBorder$MovingBorderExtent`).
#[derive(Debug, Clone)]
pub struct MovingBorderExtent {
    pub from: f64,
    pub to: f64,
    pub lerp_duration: f64,
    pub lerp_progress: i64,
    pub size: f64,
    pub previous_size: f64,
}

impl MovingBorderExtent {
    /// `MovingBorderExtent(from, to, duration, startTime)` — lerpBegin is
    /// always 0 in this engine, so lerpEnd = duration and the lerp speed is
    /// |from - to| / duration.
    pub fn new(from: f64, to: f64, duration: i64) -> Self {
        let mut e = Self {
            from,
            to,
            lerp_duration: duration as f64,
            lerp_progress: duration,
            size: 0.0,
            previous_size: 0.0,
        };
        let size = e.calculate_size();
        e.size = size;
        e.previous_size = size;
        e
    }

    fn calculate_size(&self) -> f64 {
        let d = (self.lerp_duration - self.lerp_progress as f64) / self.lerp_duration;
        if d < 1.0 {
            lerp(d, self.from, self.to)
        } else {
            self.to
        }
    }

    pub fn get_min_x(&self, partial_tick: f64, center_x: f64, absolute_max_size: i32) -> f64 {
        let am = absolute_max_size as f64;
        (center_x - lerp(partial_tick, self.previous_size, self.size) / 2.0).clamp(-am, am)
    }

    pub fn get_max_x(&self, partial_tick: f64, center_x: f64, absolute_max_size: i32) -> f64 {
        let am = absolute_max_size as f64;
        (center_x + lerp(partial_tick, self.previous_size, self.size) / 2.0).clamp(-am, am)
    }

    pub fn get_min_z(&self, partial_tick: f64, center_z: f64, absolute_max_size: i32) -> f64 {
        let am = absolute_max_size as f64;
        (center_z - lerp(partial_tick, self.previous_size, self.size) / 2.0).clamp(-am, am)
    }

    pub fn get_max_z(&self, partial_tick: f64, center_z: f64, absolute_max_size: i32) -> f64 {
        let am = absolute_max_size as f64;
        (center_z + lerp(partial_tick, self.previous_size, self.size) / 2.0).clamp(-am, am)
    }

    /// `getLerpSpeed()` — |from - to| / (lerpEnd - lerpBegin).
    pub fn get_lerp_speed(&self) -> f64 {
        (self.from - self.to).abs() / self.lerp_duration
    }
}

/// Border extent — either static or moving.
#[derive(Debug, Clone)]
pub enum BorderExtent {
    Static(StaticBorderExtent),
    Moving(MovingBorderExtent),
}

impl BorderExtent {
    pub fn get_size(&self) -> f64 {
        match self {
            BorderExtent::Static(e) => e.size,
            BorderExtent::Moving(e) => e.size,
        }
    }

    pub fn get_lerp_speed(&self) -> f64 {
        match self {
            BorderExtent::Static(_) => 0.0,
            BorderExtent::Moving(e) => e.get_lerp_speed(),
        }
    }

    pub fn get_lerp_time(&self) -> i64 {
        match self {
            BorderExtent::Static(_) => 0,
            BorderExtent::Moving(e) => e.lerp_progress,
        }
    }

    pub fn get_lerp_target(&self) -> f64 {
        match self {
            BorderExtent::Static(e) => e.size,
            BorderExtent::Moving(e) => e.to,
        }
    }

    pub fn get_status(&self) -> BorderStatus {
        match self {
            BorderExtent::Static(_) => BorderStatus::Stationary,
            BorderExtent::Moving(e) => {
                if e.to < e.from {
                    BorderStatus::Shrinking
                } else {
                    BorderStatus::Growing
                }
            }
        }
    }

    pub fn get_min_x(&self, partial_tick: f64, center_x: f64, absolute_max_size: i32) -> f64 {
        match self {
            BorderExtent::Static(e) => e.min_x,
            BorderExtent::Moving(e) => e.get_min_x(partial_tick, center_x, absolute_max_size),
        }
    }

    pub fn get_max_x(&self, partial_tick: f64, center_x: f64, absolute_max_size: i32) -> f64 {
        match self {
            BorderExtent::Static(e) => e.max_x,
            BorderExtent::Moving(e) => e.get_max_x(partial_tick, center_x, absolute_max_size),
        }
    }

    pub fn get_min_z(&self, partial_tick: f64, center_z: f64, absolute_max_size: i32) -> f64 {
        match self {
            BorderExtent::Static(e) => e.min_z,
            BorderExtent::Moving(e) => e.get_min_z(partial_tick, center_z, absolute_max_size),
        }
    }

    pub fn get_max_z(&self, partial_tick: f64, center_z: f64, absolute_max_size: i32) -> f64 {
        match self {
            BorderExtent::Static(e) => e.max_z,
            BorderExtent::Moving(e) => e.get_max_z(partial_tick, center_z, absolute_max_size),
        }
    }

    pub fn on_center_change(&mut self, center_x: f64, center_z: f64, absolute_max_size: i32) {
        if let BorderExtent::Static(e) = self {
            e.update_box(center_x, center_z, absolute_max_size);
        }
    }

    pub fn on_absolute_max_size_change(
        &mut self,
        center_x: f64,
        center_z: f64,
        absolute_max_size: i32,
    ) {
        if let BorderExtent::Static(e) = self {
            e.update_box(center_x, center_z, absolute_max_size);
        }
    }

    /// `WorldBorder.tick()` — extent.update().
    pub fn update(&mut self, center_x: f64, center_z: f64, absolute_max_size: i32) -> BorderExtent {
        match self {
            BorderExtent::Static(_) => self.clone(),
            BorderExtent::Moving(e) => {
                e.lerp_progress -= 1;
                e.previous_size = e.size;
                e.size = e.calculate_size();
                if e.lerp_progress <= 0 {
                    let mut st = StaticBorderExtent::new(e.to);
                    st.update_box(center_x, center_z, absolute_max_size);
                    BorderExtent::Static(st)
                } else {
                    self.clone()
                }
            }
        }
    }
}

/// World border — mirrors `net.minecraft.world.level.border.WorldBorder`
/// (minus SavedData/listeners plumbing).
#[derive(Debug, Clone)]
pub struct WorldBorder {
    pub damage_per_block: f64,
    pub safe_zone: f64,
    pub warning_time: i32,
    pub warning_blocks: i32,
    pub center_x: f64,
    pub center_z: f64,
    pub absolute_max_size: i32,
    pub extent: BorderExtent,
}

impl Default for WorldBorder {
    fn default() -> Self {
        Self::new()
    }
}

impl WorldBorder {
    pub fn new() -> Self {
        Self {
            damage_per_block: 0.2,
            safe_zone: 5.0,
            warning_time: 15,
            warning_blocks: 5,
            center_x: 0.0,
            center_z: 0.0,
            absolute_max_size: 29999984,
            extent: BorderExtent::Static(StaticBorderExtent::new(MAX_SIZE)),
        }
    }

    // ── bounds ──

    pub fn is_within_bounds(&self, x: f64, z: f64) -> bool {
        self.is_within_bounds_dist(x, z, 0.0)
    }

    /// `isWithinBounds(x, z, dist)` — note STRICT `<` on the max side.
    pub fn is_within_bounds_dist(&self, x: f64, z: f64, dist: f64) -> bool {
        x >= self.get_min_x() - dist
            && x < self.get_max_x() + dist
            && z >= self.get_min_z() - dist
            && z < self.get_max_z() + dist
    }

    /// `isWithinBounds(AABB)` — corners with the max clamped by epsilon.
    pub fn is_within_bounds_aabb(&self, aabb: &Aabb) -> bool {
        let (min_x, min_z, max_x, max_z) = (
            aabb.min.x,
            aabb.min.z,
            aabb.max.x - CLAMP_EPSILON,
            aabb.max.z - CLAMP_EPSILON,
        );
        self.is_within_bounds(min_x, min_z) && self.is_within_bounds(max_x, max_z)
    }

    /// `clampVec3ToBound(x, y, z)` — clamp to [min, max - epsilon].
    pub fn clamp_vec3_to_bound(&self, x: f64, y: f64, z: f64) -> (f64, f64, f64) {
        (
            x.clamp(self.get_min_x(), self.get_max_x() - CLAMP_EPSILON),
            y,
            z.clamp(self.get_min_z(), self.get_max_z() - CLAMP_EPSILON),
        )
    }

    /// `getDistanceToBorder(x, z)`.
    pub fn get_distance_to_border(&self, x: f64, z: f64) -> f64 {
        let d0 = x - self.get_min_x();
        let d1 = self.get_max_x() - x;
        let d2 = z - self.get_min_z();
        let d3 = self.get_max_z() - z;
        d0.min(d1).min(d2).min(d3)
    }

    /// `isInsideCloseToBorder(entity, aabb)`.
    pub fn is_inside_close_to_border(&self, x: f64, z: f64, xsize: f64, zsize: f64) -> bool {
        let d0 = abs_max(xsize, zsize).max(1.0);
        self.get_distance_to_border(x, z) < d0 * 2.0 && self.is_within_bounds_dist(x, z, d0)
    }

    // ── extent accessors (server uses partialTick = 0) ──

    pub fn get_min_x(&self) -> f64 {
        self.extent.get_min_x(0.0, self.center_x, self.absolute_max_size)
    }

    pub fn get_max_x(&self) -> f64 {
        self.extent.get_max_x(0.0, self.center_x, self.absolute_max_size)
    }

    pub fn get_min_z(&self) -> f64 {
        self.extent.get_min_z(0.0, self.center_z, self.absolute_max_size)
    }

    pub fn get_max_z(&self) -> f64 {
        self.extent.get_max_z(0.0, self.center_z, self.absolute_max_size)
    }

    pub fn get_size(&self) -> f64 {
        self.extent.get_size()
    }

    pub fn get_center_x(&self) -> f64 {
        self.center_x
    }

    pub fn get_center_z(&self) -> f64 {
        self.center_z
    }

    pub fn get_lerp_time(&self) -> i64 {
        self.extent.get_lerp_time()
    }

    pub fn get_lerp_target(&self) -> f64 {
        self.extent.get_lerp_target()
    }

    pub fn get_lerp_speed(&self) -> f64 {
        self.extent.get_lerp_speed()
    }

    pub fn get_status(&self) -> BorderStatus {
        self.extent.get_status()
    }

    // ── mutations ──

    pub fn set_center(&mut self, x: f64, z: f64) {
        self.center_x = x;
        self.center_z = z;
        self.extent.on_center_change(x, z, self.absolute_max_size);
    }

    pub fn set_size(&mut self, size: f64) {
        self.extent = BorderExtent::Static(StaticBorderExtent::new(size));
        self.extent.on_center_change(self.center_x, self.center_z, self.absolute_max_size);
    }

    /// `lerpSizeBetween(from, to, time, startTime)` — startTime is always 0.
    pub fn lerp_size_between(&mut self, from: f64, to: f64, time: i64) {
        self.extent = if from == to {
            BorderExtent::Static(StaticBorderExtent::new(to))
        } else {
            BorderExtent::Moving(MovingBorderExtent::new(from, to, time))
        };
        self.extent.on_center_change(self.center_x, self.center_z, self.absolute_max_size);
    }

    pub fn set_absolute_max_size(&mut self, i: i32) {
        self.absolute_max_size = i;
        self.extent
            .on_absolute_max_size_change(self.center_x, self.center_z, i);
    }

    pub fn tick(&mut self) {
        let new_extent = self.extent.update(self.center_x, self.center_z, self.absolute_max_size);
        self.extent = new_extent;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_mc() {
        let b = WorldBorder::new();
        assert_eq!(b.get_size(), MAX_SIZE);
        assert_eq!(b.damage_per_block, 0.2);
        assert_eq!(b.safe_zone, 5.0);
        assert_eq!(b.warning_time, 15);
        assert_eq!(b.warning_blocks, 5);
        assert_eq!(b.absolute_max_size, 29999984);
        assert_eq!(b.get_lerp_time(), 0);
        assert_eq!(b.get_status(), BorderStatus::Stationary);
        assert_eq!(b.get_center_x(), 0.0);
        // default extent spans the whole map
        assert!(b.is_within_bounds(0.0, 0.0));
    }

    #[test]
    fn set_size_creates_static_extent() {
        let mut b = WorldBorder::new();
        b.set_size(100.0);
        assert_eq!(b.get_size(), 100.0);
        assert_eq!(b.get_min_x(), -50.0);
        assert_eq!(b.get_max_x(), 50.0);
        assert_eq!(b.get_lerp_time(), 0);
        assert_eq!(b.get_status(), BorderStatus::Stationary);
        assert!(b.is_within_bounds(49.0, 0.0));
        assert!(!b.is_within_bounds(50.0, 0.0)); // strict max
        assert!(b.is_within_bounds_dist(50.0, 0.0, 1.0));
    }

    #[test]
    fn lerp_matches_mc_mechanics() {
        let mut b = WorldBorder::new();
        b.set_size(100.0);
        b.lerp_size_between(100.0, 200.0, 10);
        assert!(matches!(b.extent, BorderExtent::Moving(_)));
        assert_eq!(b.get_size(), 100.0);
        assert_eq!(b.get_lerp_time(), 10);
        assert_eq!(b.get_lerp_speed(), 10.0);
        assert_eq!(b.get_status(), BorderStatus::Growing);
        // minX at partialTick 0 uses previousSize (100)
        assert_eq!(b.get_min_x(), -50.0);
        for _ in 0..5 {
            b.tick();
        }
        assert_eq!(b.get_lerp_time(), 5);
        assert_eq!(b.get_size(), 150.0);
        // after 5 more ticks: static
        for _ in 0..5 {
            b.tick();
        }
        assert!(matches!(b.extent, BorderExtent::Static(_)));
        assert_eq!(b.get_size(), 200.0);
        assert_eq!(b.get_min_x(), -100.0);
        assert_eq!(b.get_status(), BorderStatus::Stationary);
    }

    #[test]
    fn shrink_status_and_same_size_static() {
        let mut b = WorldBorder::new();
        b.set_size(100.0);
        b.lerp_size_between(100.0, 50.0, 10);
        assert_eq!(b.get_status(), BorderStatus::Shrinking);
        // from == to -> immediate static
        b.lerp_size_between(50.0, 50.0, 10);
        assert!(matches!(b.extent, BorderExtent::Static(_)));
        assert_eq!(b.get_size(), 50.0);
    }

    #[test]
    fn center_move_updates_static_box() {
        let mut b = WorldBorder::new();
        b.set_size(100.0);
        b.set_center(1000.0, -500.0);
        assert_eq!(b.get_min_x(), 950.0);
        assert_eq!(b.get_max_x(), 1050.0);
        assert_eq!(b.get_min_z(), -550.0);
        assert_eq!(b.get_max_z(), -450.0);
        assert!(b.is_within_bounds(1000.0, -500.0));
        assert!(!b.is_within_bounds(0.0, 0.0));
    }

    #[test]
    fn clamp_and_distance() {
        let mut b = WorldBorder::new();
        b.set_size(100.0);
        assert_eq!(b.get_distance_to_border(0.0, 0.0), 50.0);
        assert_eq!(b.get_distance_to_border(49.0, 0.0), 1.0);
        assert_eq!(b.get_distance_to_border(0.0, 40.0), 10.0);
        let (cx, _, cz) = b.clamp_vec3_to_bound(200.0, 64.0, -200.0);
        assert_eq!(cx, b.get_max_x() - CLAMP_EPSILON);
        assert_eq!(cz, b.get_min_z());
        let (cx, _, _) = b.clamp_vec3_to_bound(-200.0, 64.0, 0.0);
        assert_eq!(cx, b.get_min_x());
    }

    #[test]
    fn inside_close_to_border() {
        let mut b = WorldBorder::new();
        b.set_size(100.0);
        // d0 for a 1x1 entity = 1.0; within 2 blocks of border and inside
        assert!(b.is_inside_close_to_border(48.5, 0.0, 1.0, 1.0));
        assert!(b.is_inside_close_to_border(-48.5, 0.0, 1.0, 1.0));
        // too far from border
        assert!(!b.is_inside_close_to_border(0.0, 0.0, 1.0, 1.0));
        // outside but within 2 blocks
        assert!(!b.is_inside_close_to_border(51.0, 0.0, 1.0, 1.0));
    }
}
