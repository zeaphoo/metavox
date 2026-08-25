//! Per-block-column ground-height cache (MC motion-blocking heightmap).
//!
//! Eliminates the full 384-block vertical scans that entity movement, shadows,
//! particles, mob spawning, and player collision otherwise repeat every frame.
//! Mirrors MC's per-column `MOTION_BLOCKING` heightmap: one top-solid Y per
//! `(x, z)` block column, maintained incrementally on block edits.

use std::collections::HashMap;

use metavox_core::block::{BlockId, BlockState};
use metavox_worldgen::blocks;
use metavox_worldgen::{MIN_Y, WORLD_HEIGHT};

use crate::chunk::ChunkColumn;

/// Unified "does this block stop motion / count as ground" predicate.
///
/// Matches MC's motion-blocking semantics and the player collision fix: air,
/// fluids, and cross-model plants (grass/flowers/saplings/seagrass/kelp) have
/// no collision box, so entities fall through them onto the solid block below.
/// Snow layers and leaves DO count as ground (they have collision in MC).
#[inline]
pub fn is_ground(id: BlockId) -> bool {
    id.0 != blocks::AIR.0 && !blocks::is_fluid(id) && !blocks::is_plant(id)
}

/// Per-block-column top-solid height, keyed by chunk coordinate `(cx, cz)`.
///
/// Each entry stores `top_face_y - MIN_Y` for one of the chunk's 256 block
/// columns (index `lx + lz*16`), where `top_face_y` is the top face (`y + 1`)
/// of the highest ground block. `0` means no ground block exists in that column
/// (height resolves to `MIN_Y`). `i16` suffices: Y spans `-64..320`, so stored
/// values fit in `0..=384`.
pub struct HeightmapCache {
    columns: HashMap<(i32, i32), Box<[i16; 256]>>,
}

impl HeightmapCache {
    pub fn new() -> Self {
        Self { columns: HashMap::new() }
    }

    /// Top face Y of the highest ground block at world `(wx, wz)`, O(1).
    /// Returns `MIN_Y` if the chunk is unloaded or the column has no ground.
    pub fn height_at(&self, wx: i32, wz: i32) -> i32 {
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        let Some(heights) = self.columns.get(&(cx, cz)) else {
            return MIN_Y;
        };
        stored_to_y(heights[column_index(wx, wz)])
    }

    /// Ground height as `f64` for a fractional world position (floors to the
    /// containing block column). Drop-in for the old vertical-scan closures.
    pub fn ground_y(&self, x: f64, z: f64) -> f64 {
        self.height_at(x.floor() as i32, z.floor() as i32) as f64
    }

    /// Compute and store the heightmap for a freshly loaded column.
    pub fn add_column(&mut self, col: &ChunkColumn) {
        self.columns.insert((col.cx(), col.cz()), compute_column(col));
    }

    pub fn remove_column(&mut self, cx: i32, cz: i32) {
        self.columns.remove(&(cx, cz));
    }

    /// Incrementally update after a single block edit at `(wx, wy, wz)`, where
    /// `new_state` is the block now at that position.
    pub fn on_block_changed(
        &mut self,
        col: &ChunkColumn,
        wx: i32,
        wy: i32,
        wz: i32,
        new_state: BlockState,
    ) {
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        let Some(heights) = self.columns.get_mut(&(cx, cz)) else {
            return;
        };
        let idx = column_index(wx, wz);
        let top_face = stored_to_y(heights[idx]);
        let new_top_face = wy + 1;

        if is_ground(new_state.block_id) && new_top_face > top_face {
            // Placed a block above the current ground — raise the heightmap.
            heights[idx] = (new_top_face - MIN_Y) as i16;
        } else if !is_ground(new_state.block_id) && new_top_face == top_face {
            // Removed/replaced the top ground block — rescan this one column.
            heights[idx] = scan_column(col, wx, wz);
        }
        // Otherwise (edit below the top, or non-ground above) nothing changes.
    }
}

impl Default for HeightmapCache {
    fn default() -> Self {
        Self::new()
    }
}

/// Local block-column index within a chunk for world `(wx, wz)`: `lx + lz*16`.
#[inline]
fn column_index(wx: i32, wz: i32) -> usize {
    let lx = wx.rem_euclid(16) as usize;
    let lz = wz.rem_euclid(16) as usize;
    lx + lz * 16
}

/// Decode a stored heightmap entry back to a top-face world Y.
#[inline]
fn stored_to_y(stored: i16) -> i32 {
    if stored == 0 { MIN_Y } else { stored as i32 + MIN_Y }
}

/// Compute the full 256-entry heightmap for a column by walking its sections
/// top-down; the first ground block found per column is the highest.
fn compute_column(col: &ChunkColumn) -> Box<[i16; 256]> {
    let mut heights = [0i16; 256];
    // Sections are sorted bottom-to-top; iterate in reverse for top-down.
    for sec in col.sections().iter().rev() {
        let oy = sec.origin[1];
        for ly in (0..16).rev() {
            let wy = oy + ly;
            for lz in 0..16i32 {
                for lx in 0..16i32 {
                    let idx = (lx + lz * 16) as usize;
                    if heights[idx] != 0 {
                        continue; // a higher block already set this column
                    }
                    let block = sec.blocks[(lx + lz * 16 + ly * 256) as usize];
                    if is_ground(block.block_id) {
                        heights[idx] = (wy + 1 - MIN_Y) as i16;
                    }
                }
            }
        }
    }
    Box::new(heights)
}

/// Rescan a single block column top-down, returning the stored value.
fn scan_column(col: &ChunkColumn, wx: i32, wz: i32) -> i16 {
    for wy in (MIN_Y..MIN_Y + WORLD_HEIGHT).rev() {
        if is_ground(col.block_at(wx, wy, wz).block_id) {
            return (wy + 1 - MIN_Y) as i16;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::{ChunkColumn, ChunkSection};
    use metavox_core::block::BlockId;

    fn state(id: u16) -> BlockState {
        BlockState { block_id: BlockId(id), state_data: 0 }
    }

    /// Build a column at (0,0) with one section whose origin Y is `oy`, filled
    /// with `fill` then overridden at a few local positions.
    fn column_with(oy: i32, fill: BlockState) -> ChunkColumn {
        ChunkColumn::new(vec![ChunkSection::filled(fill, [0, oy, 0])], 0, 0)
    }

    #[test]
    fn solid_column_reports_top_face() {
        // Stone section spanning y=0..16; top ground face is y=16.
        let mut cache = HeightmapCache::new();
        let col = column_with(0, state(1)); // stone
        cache.add_column(&col);
        assert_eq!(cache.height_at(3, 7), 16);
        assert_eq!(cache.ground_y(3.5, 7.9), 16.0);
    }

    #[test]
    fn air_column_has_no_ground() {
        let mut cache = HeightmapCache::new();
        let col = column_with(0, BlockState::AIR);
        cache.add_column(&col);
        assert_eq!(cache.height_at(0, 0), MIN_Y);
    }

    #[test]
    fn plants_and_fluids_are_not_ground() {
        // A water column with grass on top: ground should be MIN_Y (neither
        // water nor short grass stops motion).
        let mut cache = HeightmapCache::new();
        let mut col = column_with(0, state(4)); // water
        col.sections_mut()[0].set(5, 15, 5, state(35)); // short grass on top
        cache.add_column(&col);
        assert_eq!(cache.height_at(5, 5), MIN_Y);
    }

    #[test]
    fn highest_section_wins() {
        // Two stacked sections: bottom stone (y=0..16), top stone (y=16..32).
        let mut cache = HeightmapCache::new();
        let col = ChunkColumn::new(
            vec![
                ChunkSection::filled(state(1), [0, 0, 0]),
                ChunkSection::filled(state(1), [0, 16, 0]),
            ],
            0,
            0,
        );
        cache.add_column(&col);
        assert_eq!(cache.height_at(8, 8), 32);
    }

    #[test]
    fn placing_block_raises_height() {
        let mut cache = HeightmapCache::new();
        let mut col = column_with(0, BlockState::AIR);
        // Ground at y=0 (top face 1).
        col.sections_mut()[0].set(2, 0, 2, state(1));
        cache.add_column(&col);
        assert_eq!(cache.height_at(2, 2), 1);

        // Place stone at y=5 (top face 6) -> raises.
        col.sections_mut()[0].set(2, 5, 2, state(1));
        cache.on_block_changed(&col, 2, 5, 2, state(1));
        assert_eq!(cache.height_at(2, 2), 6);
    }

    #[test]
    fn removing_top_block_rescans() {
        let mut cache = HeightmapCache::new();
        let mut col = column_with(0, BlockState::AIR);
        col.sections_mut()[0].set(4, 0, 4, state(1)); // ground y=0 (face 1)
        col.sections_mut()[0].set(4, 3, 4, state(1)); // ground y=3 (face 4)
        cache.add_column(&col);
        assert_eq!(cache.height_at(4, 4), 4);

        // Remove the top block (y=3) -> should rescan down to face 1.
        col.sections_mut()[0].set(4, 3, 4, BlockState::AIR);
        cache.on_block_changed(&col, 4, 3, 4, BlockState::AIR);
        assert_eq!(cache.height_at(4, 4), 1);
    }

    #[test]
    fn incremental_matches_full_rescan() {
        // Random-ish edits: after each, the incremental cache must equal a
        // freshly computed full heightmap.
        let mut cache = HeightmapCache::new();
        let mut col = column_with(0, BlockState::AIR);
        cache.add_column(&col);

        let edits: [(i32, i32, i32, u16); 8] = [
            (1, 0, 1, 1),
            (1, 4, 1, 1),
            (1, 2, 1, 2),
            (9, 15, 9, 1),
            (9, 15, 9, 0), // remove top
            (1, 4, 1, 0),  // remove top -> falls to y=2 dirt
            (1, 2, 1, 0),  // remove -> falls to y=0 stone
            (1, 0, 1, 0),  // remove -> no ground
        ];
        for (x, y, z, id) in edits {
            let s = state(id);
            col.sections_mut()[0].set(x, y, z, s);
            cache.on_block_changed(&col, x, y, z, s);

            let fresh = compute_column(&col);
            let wx = x;
            let wz = z;
            let idx = column_index(wx, wz);
            assert_eq!(
                cache.height_at(wx, wz),
                stored_to_y(fresh[idx]),
                "mismatch after edit ({x},{y},{z})->{id}"
            );
        }
    }
}
