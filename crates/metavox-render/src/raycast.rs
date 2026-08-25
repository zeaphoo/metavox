//! Voxel raycasting — DDA traversal for block picking.
//!
//! Maps to `net.minecraft.world.phys.BlockHitResult` /
//! `Entity.pick()` style raycasting.

use metavox_asset::model::FaceDirection;

/// Result of a successful voxel raycast.
pub struct RaycastHit {
    /// World-space coordinates of the block that was hit.
    pub block_pos: [i32; 3],
    /// The face of the block that the ray entered through.
    pub face: FaceDirection,
    /// Distance from ray origin to the hit point.
    pub distance: f32,
}

/// Amanatides-Woo DDA voxel traversal.
///
/// Returns the first non-air block hit along the ray, or `None` if
/// `max_distance` is reached without hitting anything.
pub fn raycast(
    origin: [f32; 3],
    direction: [f32; 3],
    max_distance: f32,
    mut is_solid: impl FnMut(i32, i32, i32) -> bool,
) -> Option<RaycastHit> {
    let [ox, oy, oz] = origin;
    let [dx, dy, dz] = direction;

    // Current voxel (floor of origin)
    let mut cx = ox.floor() as i32;
    let mut cy = oy.floor() as i32;
    let mut cz = oz.floor() as i32;

    // If we start inside a solid block, return it immediately
    if is_solid(cx, cy, cz) {
        return Some(RaycastHit {
            block_pos: [cx, cy, cz],
            face: FaceDirection::Up,
            distance: 0.0,
        });
    }

    // Step direction for each axis
    let step_x: i32 = if dx >= 0.0 { 1 } else { -1 };
    let step_y: i32 = if dy >= 0.0 { 1 } else { -1 };
    let step_z: i32 = if dz >= 0.0 { 1 } else { -1 };

    // Distance to next voxel boundary along each axis
    let t_delta_x = if dx != 0.0 { (1.0 / dx).abs() } else { f32::INFINITY };
    let t_delta_y = if dy != 0.0 { (1.0 / dy).abs() } else { f32::INFINITY };
    let t_delta_z = if dz != 0.0 { (1.0 / dz).abs() } else { f32::INFINITY };

    // tMax values: distance to first voxel boundary
    let next_x = if dx >= 0.0 { cx as f32 + 1.0 } else { cx as f32 };
    let next_y = if dy >= 0.0 { cy as f32 + 1.0 } else { cy as f32 };
    let next_z = if dz >= 0.0 { cz as f32 + 1.0 } else { cz as f32 };

    let mut t_max_x = if dx != 0.0 { ((next_x - ox) / dx).abs() } else { f32::INFINITY };
    let mut t_max_y = if dy != 0.0 { ((next_y - oy) / dy).abs() } else { f32::INFINITY };
    let mut t_max_z = if dz != 0.0 { ((next_z - oz) / dz).abs() } else { f32::INFINITY };

    // Keep track of which face we entered through
    let mut last_face: FaceDirection;

    loop {
        // Advance to the next voxel
        if t_max_x < t_max_y {
            if t_max_x < t_max_z {
                if t_max_x > max_distance { return None; }
                cx += step_x;
                last_face = if step_x > 0 { FaceDirection::West } else { FaceDirection::East };
                t_max_x += t_delta_x;
            } else {
                if t_max_z > max_distance { return None; }
                cz += step_z;
                last_face = if step_z > 0 { FaceDirection::North } else { FaceDirection::South };
                t_max_z += t_delta_z;
            }
        } else {
            if t_max_y < t_max_z {
                if t_max_y > max_distance { return None; }
                cy += step_y;
                last_face = if step_y > 0 { FaceDirection::Down } else { FaceDirection::Up };
                t_max_y += t_delta_y;
            } else {
                if t_max_z > max_distance { return None; }
                cz += step_z;
                last_face = if step_z > 0 { FaceDirection::North } else { FaceDirection::South };
                t_max_z += t_delta_z;
            }
        }

        if is_solid(cx, cy, cz) {
            let dist = t_max_x.min(t_max_y).min(t_max_z);
            return Some(RaycastHit {
                block_pos: [cx, cy, cz],
                face: last_face,
                distance: dist,
            });
        }
    }
}
