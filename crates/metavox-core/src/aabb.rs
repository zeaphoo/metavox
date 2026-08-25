//! Axis-aligned bounding box — maps to `net.minecraft.world.phys.AABB`.

use crate::math::Vec3d;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec3d,
    pub max: Vec3d,
}

impl Aabb {
    pub const fn new(min_x: f64, min_y: f64, min_z: f64, max_x: f64, max_y: f64, max_z: f64) -> Self {
        Self {
            min: Vec3d::new(min_x, min_y, min_z),
            max: Vec3d::new(max_x, max_y, max_z),
        }
    }
}
