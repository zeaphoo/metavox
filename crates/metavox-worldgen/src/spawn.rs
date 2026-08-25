//! Player spawn finder — mirrors MC's `PlayerSpawnFinder` + `getOverworldRespawnPos`.
//!
//! Finds a safe spawn position near the world spawn point by scanning
//! candidate positions in a pseudo-random order and checking for solid
//! ground with no collision.

use crate::blocks;
use crate::surface::ColumnBuffer;
use crate::{MIN_Y, SEA_LEVEL, WORLD_HEIGHT};

/// Maximum candidate positions to check (MC's `ABSOLUTE_MAX_ATTEMPTS`).
const MAX_ATTEMPTS: usize = 1024;

/// Find a safe spawn position near the given world spawn suggestion.
///
/// Mirrors MC's `PlayerSpawnFinder.findSpawn()`:
/// - If the dimension has sky light, search within `respawn_radius` for a
///   valid position using pseudo-random candidate ordering.
/// - Falls back to `fixup_spawn_height()` at the suggestion if nothing found.
pub fn find_spawn_position(
    gen: &crate::OverworldGenerator,
    spawn_x: i32,
    spawn_z: i32,
    respawn_radius: i32,
) -> (f64, f64, f64) {
    let radius = respawn_radius.max(1);
    let diameter = radius * 2 + 1;
    let candidate_count = ((diameter * diameter) as usize).min(MAX_ATTEMPTS);
    let coprime = get_coprime(candidate_count);
    // Deterministic offset based on spawn position (MC uses random, but we
    // want reproducibility for the same seed).
    let offset = ((spawn_x.wrapping_mul(31) ^ spawn_z.wrapping_mul(17)) as usize) % candidate_count;

    for i in 0..candidate_count {
        let j = (offset + coprime * i) % candidate_count;
        let k = (j % diameter as usize) as i32;
        let l = (j / diameter as usize) as i32;
        let cx = spawn_x + k - radius;
        let cz = spawn_z + l - radius;

        if let Some(pos) = get_overworld_respawn_pos(gen, cx, cz) {
            if no_collision_no_liquid(gen, pos.0, pos.1, pos.2) {
                return pos;
            }
        }
    }

    // Wider retry: when the whole respawn radius is ocean (a fresh random
    // world can put (0,0) in open water), MC still spawns on land — scan a
    // larger box before falling back to a water-safe height.
    for radius2 in [32i32, 64i32] {
        let d2 = radius2 * 2 + 1;
        let count2 = ((d2 * d2) as usize).min(MAX_ATTEMPTS);
        let cop2 = get_coprime(count2);
        let off2 = ((spawn_x.wrapping_mul(31) ^ spawn_z.wrapping_mul(17)) as usize) % count2;
        for i in 0..count2 {
            let j = (off2 + cop2 * i) % count2;
            let k = (j % d2 as usize) as i32;
            let l = (j / d2 as usize) as i32;
            let cx = spawn_x + k - radius2;
            let cz = spawn_z + l - radius2;
            if let Some(pos) = get_overworld_respawn_pos(gen, cx, cz) {
                if no_collision_no_liquid(gen, pos.0, pos.1, pos.2) {
                    return pos;
                }
            }
        }
    }

    // Fallback: fixup height at the spawn suggestion, water-safe.
    fixup_spawn_height(gen, spawn_x, spawn_z)
}

/// Mirrors MC's `PlayerSpawnFinder.getOverworldRespawnPos()`.
///
/// Scans downward from the motion-blocking heightmap to find a solid block
/// with a full top face, then returns the position above it.
fn get_overworld_respawn_pos(
    gen: &crate::OverworldGenerator,
    x: i32,
    z: i32,
) -> Option<(f64, f64, f64)> {
    let cx = x >> 4;
    let cz = z >> 4;
    let col = gen.generate_column(cx, cz);
    let lx = (x & 15) as usize;
    let lz = (z & 15) as usize;

    // Find the motion-blocking height (topmost non-air, non-fluid block).
    let mut motion_height = MIN_Y;
    for y in (MIN_Y..MIN_Y + WORLD_HEIGHT).rev() {
        let b = col.get(lx, lz, y);
        if b != blocks::AIR && !blocks::is_fluid(b) {
            motion_height = y;
            break;
        }
    }

    if motion_height < MIN_Y {
        return None;
    }

    // Check world surface vs ocean floor to avoid spawning in water.
    let mut world_surface = MIN_Y;
    for y in (MIN_Y..MIN_Y + WORLD_HEIGHT).rev() {
        let b = col.get(lx, lz, y);
        if b != blocks::AIR {
            world_surface = y;
            break;
        }
    }

    let mut ocean_floor = MIN_Y;
    for y in (MIN_Y..MIN_Y + WORLD_HEIGHT).rev() {
        let b = col.get(lx, lz, y);
        if b != blocks::AIR && !blocks::is_fluid(b) {
            ocean_floor = y;
            break;
        }
    }

    // MC: if world_surface <= motion_height && world_surface > ocean_floor,
    // the column is underwater — skip it.
    if world_surface <= motion_height && world_surface > ocean_floor {
        return None;
    }

    // Scan downward from motion_height + 1 to find a solid block with full top face.
    for y in (MIN_Y..=motion_height + 1).rev() {
        let b = col.get(lx, lz, y);

        // Stop if we hit fluid.
        if blocks::is_fluid(b) {
            break;
        }

        // Check if this block has a full top face (is solid render).
        if blocks::is_solid_render(b) {
            // Return the position above this block (bottom center).
            return Some((x as f64 + 0.5, (y + 1) as f64, z as f64 + 0.5));
        }
    }

    None
}

/// Mirrors MC's `PlayerSpawnFinder.fixupSpawnHeight()`.
///
/// Moves up until no collision, then down to find the ground, then up one.
fn fixup_spawn_height(gen: &crate::OverworldGenerator, x: i32, z: i32) -> (f64, f64, f64) {
    let lx = (x & 15) as usize;
    let lz = (z & 15) as usize;

    // The old fallback dropped to the ocean floor and stood the player
    // underwater when (x, z) was in open water → instant drowning. Prefer a
    // land column (topmost block not a fluid) in the 5×5 neighborhood, like
    // MC's spawn selection; if the whole area is ocean, stand above the
    // surface instead.
    for dz in -2..=2i32 {
        for dx in -2..=2i32 {
            let ncx = (x >> 4) + dx;
            let ncz = (z >> 4) + dz;
            let col = gen.generate_column(ncx, ncz);
            let mut surf = MIN_Y;
            for yy in (MIN_Y..MIN_Y + WORLD_HEIGHT).rev() {
                if col.get(lx, lz, yy) != blocks::AIR {
                    surf = yy;
                    break;
                }
            }
            if surf >= MIN_Y && !blocks::is_fluid(col.get(lx, lz, surf)) {
                return (x as f64 + 0.5, (surf + 1) as f64, z as f64 + 0.5);
            }
        }
    }

    // Entire neighborhood is ocean: spawn just above the surface.
    (x as f64 + 0.5, (SEA_LEVEL + 1) as f64, z as f64 + 0.5)
}

/// Check if there's no collision and no liquid at the given position.
///
/// Simplified version of MC's `noCollisionNoLiquid()` — checks that the
/// player bounding box (0.6×1.8×0.6) fits in air/non-fluid blocks.
fn no_collision_no_liquid(gen: &crate::OverworldGenerator, x: f64, y: f64, z: f64) -> bool {
    let bx = x.floor() as i32;
    let by = y.floor() as i32;
    let bz = z.floor() as i32;

    // Check the 1×2×1 column the player occupies (simplified AABB).
    for dy in 0..2 {
        let cy = by + dy;
        let cx = bx >> 4;
        let cz = bz >> 4;
        let col = gen.generate_column(cx, cz);
        let lx = (bx & 15) as usize;
        let lz = (bz & 15) as usize;

        if cy < MIN_Y || cy >= MIN_Y + WORLD_HEIGHT {
            continue;
        }

        let b = col.get(lx, lz, cy);
        if b != blocks::AIR && blocks::is_fluid(b) {
            return false;
        }
        if blocks::is_solid_render(b) {
            return false;
        }
    }

    true
}

/// Check if a block is solid (not air, not fluid, not plant).
fn is_solid_at(col: &ColumnBuffer, lx: usize, lz: usize, y: i32) -> bool {
    if y < MIN_Y || y >= MIN_Y + WORLD_HEIGHT {
        return false;
    }
    let b = col.get(lx, lz, y);
    b != blocks::AIR && !blocks::is_fluid(b) && !blocks::is_plant(b)
}

/// MC's `getCoprime()`: returns a coprime step for pseudo-random traversal.
fn get_coprime(n: usize) -> usize {
    if n <= 16 {
        n - 1
    } else {
        17
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn test_find_spawn_position() {
        let gen = crate::OverworldGenerator::new(
            42,
            Arc::new(vec![0u32; 65536]),
            Arc::new(vec![0u32; 65536]),
        );
        let (x, y, z) = find_spawn_position(&gen, 0, 0, 10);

        // Spawn should be above the world bottom.
        assert!(y > MIN_Y as f64, "spawn y={} should be above world bottom", y);

        // Spawn should be at a block center (x.5, z.5).
        assert!((x - x.floor() - 0.5).abs() < 0.01, "spawn x={} should be at block center", x);
        assert!((z - z.floor() - 0.5).abs() < 0.01, "spawn z={} should be at block center", z);

        // The block below spawn should be solid.
        let bx = x.floor() as i32;
        let by = y.floor() as i32 - 1;
        let bz = z.floor() as i32;
        let cx = bx >> 4;
        let cz = bz >> 4;
        let col = gen.generate_column(cx, cz);
        let lx = (bx & 15) as usize;
        let lz = (bz & 15) as usize;
        let below = col.get(lx, lz, by);
        assert!(
            blocks::is_solid_render(below),
            "block below spawn at ({},{},{}) should be solid, got {:?}",
            bx, by, bz, below
        );
    }

    #[test]
    fn test_get_coprime() {
        assert_eq!(get_coprime(1), 0);
        assert_eq!(get_coprime(16), 15);
        assert_eq!(get_coprime(17), 17);
        assert_eq!(get_coprime(100), 17);
    }
}
