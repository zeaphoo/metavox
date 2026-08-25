//! View-frustum culling — maps to `net.minecraft.client.renderer.culling.Frustum`.
//!
//! Extracts the six frustum planes from the view-projection matrix and tests
//! section AABBs against them, so sections outside the camera view are never drawn.

use glam::Mat4;

/// A view frustum defined by six planes.
pub struct Frustum {
    /// Planes as `(a, b, c, d)`; a point is inside when `ax + by + cz + d >= 0`
    /// for every plane.
    planes: [[f32; 4]; 6],
}

impl Frustum {
    /// Build a frustum from a column-major view-projection matrix using the
    /// Gribb–Hartmann plane-extraction method.
    pub fn from_view_proj(m: &Mat4) -> Self {
        let c = m.to_cols_array();
        // Mathematical row r of the matrix (column-major storage: element (r, col) = c[col*4+r]).
        let row = |r: usize| [c[r], c[4 + r], c[8 + r], c[12 + r]];
        let r0 = row(0);
        let r1 = row(1);
        let r2 = row(2);
        let r3 = row(3);

        let add = |a: [f32; 4], b: [f32; 4]| {
            [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]]
        };
        let sub = |a: [f32; 4], b: [f32; 4]| {
            [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]]
        };

        let planes = [
            add(r3, r0), // left
            sub(r3, r0), // right
            add(r3, r1), // bottom
            sub(r3, r1), // top
            add(r3, r2), // near
            sub(r3, r2), // far
        ];
        Self { planes }
    }

    /// Conservative AABB test: returns `false` only when the box is guaranteed to
    /// be entirely outside the frustum. Uses the p-vertex (the corner most aligned
    /// with each plane normal).
    pub fn intersects_aabb(&self, aabb: &[f32; 6]) -> bool {
        let [min_x, min_y, min_z, max_x, max_y, max_z] = *aabb;
        for p in &self.planes {
            let px = if p[0] >= 0.0 { max_x } else { min_x };
            let py = if p[1] >= 0.0 { max_y } else { min_y };
            let pz = if p[2] >= 0.0 { max_z } else { min_z };
            if p[0] * px + p[1] * py + p[2] * pz + p[3] < 0.0 {
                return false;
            }
        }
        true
    }
}
