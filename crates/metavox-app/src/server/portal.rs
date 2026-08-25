//! Nether portal frame detection, ignition, and teleport.
//!
//! MC `PortalShape` / `NetherPortalBlock` logic:
//! - Detects obsidian rectangles (4 tall × ≥2 wide interior)
//! - Ignites via flint & steel / fire / lightning
//! - Teleports entities with 8:1 overworld↔nether scaling

use metavox_core::block::{BlockId, BlockState};

/// Obsidian block ID.
const OBSIDIAN: u16 = 103;

/// Nether portal block state (axis=X for east/west, axis=Z for north/south).
pub const PORTAL: u16 = 143;
pub const PORTAL_X: BlockState = BlockState {
    block_id: BlockId(PORTAL),
    state_data: 0,
};
pub const PORTAL_Z: BlockState = BlockState {
    block_id: BlockId(PORTAL),
    state_data: 1,
};

/// MC `PortalShape.ORIENTATIONS` — horizontal frame axis orientations.
#[derive(Clone, Copy)]
enum Orientation {
    X, // east-west portal
    Z, // north-south portal
}

/// MC `PortalShape.isValid` result.
struct FrameShape {
    orientation: Orientation,
    /// Bottom-left corner of the portal interior (min corner).
    min_x: i32,
    min_y: i32,
    min_z: i32,
    /// Interior width (along the frame plane, ≥2).
    width: i32,
    /// Interior height (vertical, typically 3).
    height: i32,
}

/// Try to detect a nether portal frame around the given position.
/// `(bx, by, bz)` is a fire block position (or the block face being right-clicked).
/// Reads blocks from `world` (must implement block_at).
/// Returns `(inner_blocks, portal_block_state)` if a valid frame is found.
pub fn detect_frame(
    world: &impl PortalWorld,
    bx: i32,
    by: i32,
    bz: i32,
) -> Option<(Vec<[i32; 3]>, BlockState)> {
    // MC portal frame: minimum interior 2 wide × 3 tall, obsidian border.
    // Corners are optional. We scan both orientations.
    for orientation in [Orientation::Z, Orientation::X] {
        if let Some(shape) = scan_frame(world, bx, by, bz, orientation) {
            return Some((shape.inner_blocks(), shape.portal_state()));
        }
    }
    None
}

/// Minimal world interface for portal detection.
pub trait PortalWorld {
    fn block_id(&self, x: i32, y: i32, z: i32) -> u16;
}

impl PortalWorld for metavox_render::shared::SharedWorld {
    fn block_id(&self, x: i32, y: i32, z: i32) -> u16 {
        self.world.block_at(x, y, z).block_id.0
    }
}

// ---------------------------------------------------------------------------
// Internal frame scanning
// ---------------------------------------------------------------------------

/// Scan for an obsidian frame along one orientation axis.
fn scan_frame(
    world: &impl PortalWorld,
    bx: i32,
    by: i32,
    bz: i32,
    orientation: Orientation,
) -> Option<FrameShape> {
    // In MC, the portal interior is offset along the orientation axis.
    // For Z-orientation (north-south frame), the portal plane is XZ,
    // and the 1-block depth is along Z.
    // We scan for the interior rectangle from bottom-left.

    // MC `PortalShape.findCollisionFreePosition` / `isValid`:
    // Find the bottom of the frame (walk down to obsidian).
    let mut min_y = by;
    while min_y > by - 21 && is_obsidian(world, bx, min_y - 1, bz) {
        min_y -= 1;
    }
    // If the block below min_y is not obsidian, this isn't a valid bottom.
    if !is_obsidian(world, bx, min_y - 1, bz) {
        return None;
    }

    // Find left/right extent along the frame plane.
    let (dx, dz) = match orientation {
        Orientation::Z => (1, 0), // scan east/west
        Orientation::X => (0, 1), // scan north/south
    };

    let mut min_plane = 0i32;
    while min_plane > -21 {
        let fx = bx + dx * (min_plane - 1);
        let fz = bz + dz * (min_plane - 1);
        if !is_obsidian(world, fx, min_y - 1, fz) {
            break;
        }
        min_plane -= 1;
    }
    if !is_obsidian(world, bx + dx * (min_plane - 1), bz + dz * (min_plane - 1), min_y - 1) {
        return None;
    }

    // Now find height and width by walking up and right.
    let mut width = 0;
    let mut height = 0;

    for w in 0..22i32 {
        let fx = bx + dx * (min_plane + w);
        let fz = bz + dz * (min_plane + w);
        if is_obsidian(world, fx, min_y, fz) {
            // Hit right pillar — stop
            width = w;
            break;
        }
        if w == 21 {
            return None; // Too wide
        }
        // Walk up to find height
        let mut h = 0;
        for y_off in 1..22i32 {
            let fy = min_y + y_off;
            if is_obsidian(world, fx, fy, fz) {
                // Top border
                if height == 0 {
                    height = y_off;
                } else if y_off != height {
                    return None; // Inconsistent height
                }
                break;
            }
            h = y_off + 1;
        }
        if h == 0 || h > 21 {
            return None;
        }
        if height == 0 {
            height = h;
        }
    }

    // Check left pillar obsidian all the way up
    let left_x = bx + dx * (min_plane - 1);
    let left_z = bz + dz * (min_plane - 1);
    for y_off in 1..=height {
        if !is_obsidian(world, left_x, min_y + y_off, left_z) {
            return None;
        }
    }

    // Check right pillar obsidian all the way up
    let right_x = bx + dx * (min_plane + width);
    let right_z = bz + dz * (min_plane + width);
    for y_off in 1..=height {
        if !is_obsidian(world, right_x, min_y + y_off, right_z) {
            return None;
        }
    }

    // Check top border obsidian
    for w in 0..=width {
        let tx = bx + dx * (min_plane + w);
        let tz = bz + dz * (min_plane + w);
        if !is_obsidian(world, tx, min_y + height, tz) {
            // Corners optional — only for w in (0, width)
            if w != 0 && w != width {
                return None;
            }
        }
    }

    // Check bottom border obsidian
    for w in 0..=width {
        let tx = bx + dx * (min_plane + w);
        let tz = bz + dz * (min_plane + w);
        if !is_obsidian(world, tx, min_y - 1, tz) {
            if w != 0 && w != width {
                return None;
            }
        }
    }

    // Interior must be ≥2 wide and ≥3 tall.
    if width < 2 || height < 3 {
        return None;
    }

    // Check interior is clear (air or replaceable).
    for w in 1..width {
        for h in 0..height {
            let ix = bx + dx * (min_plane + w);
            let iz = bz + dz * (min_plane + w);
            let iy = min_y + h;
            let bid = world.block_id(ix, iy, iz);
            if bid != 0 && bid != PORTAL {
                return None; // Interior blocked
            }
        }
    }

    let (min_x, min_z) = match orientation {
        Orientation::Z => (bx + dx * min_plane, bz),
        Orientation::X => (bx, bz + dz * min_plane),
    };

    Some(FrameShape {
        orientation,
        min_x,
        min_y,
        min_z,
        width,
        height,
    })
}

fn is_obsidian(world: &impl PortalWorld, x: i32, y: i32, z: i32) -> bool {
    world.block_id(x, y, z) == OBSIDIAN
}

impl FrameShape {
    /// Return all interior block positions that should become portal blocks.
    fn inner_blocks(&self) -> Vec<[i32; 3]> {
        let (dx, dz) = match self.orientation {
            Orientation::Z => (1, 0),
            Orientation::X => (0, 1),
        };
        let mut blocks = Vec::with_capacity((self.width as usize - 1) * self.height as usize);
        for w in 1..self.width {
            for h in 0..self.height {
                let x = self.min_x + dx * w;
                let z = self.min_z + dz * w;
                let y = self.min_y + h;
                blocks.push([x, y, z]);
            }
        }
        blocks
    }

    /// Return the portal block state for a given interior position.
    fn portal_state(&self) -> BlockState {
        match self.orientation {
            Orientation::X => PORTAL_X,
            Orientation::Z => PORTAL_Z,
        }
    }
}

// ---------------------------------------------------------------------------
// Teleport
// ---------------------------------------------------------------------------

/// MC nether↔overworld coordinate scale factor.
pub const NETHER_SCALE: f64 = 8.0;

/// Search radius for existing portals in the target dimension.
const PORTAL_SEARCH_RADIUS: i32 = 128;
/// If no portal found, create one at these max offsets.
const PORTAL_CREATE_RADIUS: i32 = 16;

/// Attempt to teleport an entity through a portal block.
/// Returns `Some(new_pos)` if teleport should occur.
/// `from_nether` is true when the entity is already in the nether (scale up on exit).
pub fn find_destination(
    world: &impl PortalWorld,
    pos: [f64; 3],
    from_nether: bool,
) -> Option<([f64; 3], bool)> {
    // Scale coordinates
    let (dest_x, dest_z) = if from_nether {
        (pos[0] * NETHER_SCALE, pos[2] * NETHER_SCALE)
    } else {
        (pos[0] / NETHER_SCALE, pos[2] / NETHER_SCALE)
    };

    let dx = dest_x.floor() as i32;
    let dz = dest_z.floor() as i32;

    // Search for existing portal in target dimension.
    for r in 0..=PORTAL_SEARCH_RADIUS {
        for ox in -r..=r {
            for oz in -r..=r {
                if ox.abs() != r && oz.abs() != r {
                    continue;
                }
                let x = dx + ox;
                let z = dz + oz;
                // Scan the column for portal blocks
                for y in (-64..320).rev() {
                    if world.block_id(x, y, z) == PORTAL {
                        // Found existing portal — place entity above.
                        let dest_y = find_safe_y(world, x, y, z);
                        return Some(([x as f64 + 0.5, dest_y as f64, z as f64 + 0.5], true));
                    }
                }
            }
        }
    }

    // No existing portal — return destination for auto-creation.
    Some(([dest_x, 64.0, dest_z], false))
}

/// Find a safe Y position above a portal block.
fn find_safe_y(world: &impl PortalWorld, x: i32, y: i32, z: i32) -> i32 {
    let mut cy = y;
    while cy < 320 {
        let below = world.block_id(x, cy - 1, z);
        let at = world.block_id(x, cy, z);
        let above = world.block_id(x, cy + 1, z);
        if below != 0 && at == 0 && above == 0 {
            return cy;
        }
        cy += 1;
    }
    y + 1
}
