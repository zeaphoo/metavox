//! A 3×3 region of base-terrain columns that decoration reads from and writes
//! into. Features routinely cross chunk boundaries (tree canopies spread a few
//! blocks, `RandomPatchFeature` grass offsets up to `xz_spread`), so a chunk's
//! decoration pass needs its eight neighbors' terrain both to test survival at
//! the edges and to receive overflow writes.

use std::sync::Arc;

use metavox_core::block::BlockId;

use crate::blocks as b;
use crate::surface::ColumnBuffer;
use crate::{MIN_Y, WORLD_HEIGHT};

/// A region column: either a shared read-only base column or a privately
/// owned (copy-on-write) clone that decoration is mutating. Copying a column
/// is ~200 KB of memcpy — the old code cloned all 9 columns up to 9 times per
/// chunk (81 clones ≈ 16 MB) just to decorate; with copy-on-write only the
/// columns a pass actually writes are cloned (typically 2-4 per pass).
enum Col {
    Shared(Arc<ColumnBuffer>),
    Owned(ColumnBuffer),
}

impl Col {
    #[inline]
    fn get(&self, x: usize, y: i32, z: usize) -> BlockId {
        match self {
            Col::Shared(a) => a.get(x, z, y),
            Col::Owned(c) => c.get(x, z, y),
        }
    }

    /// The mutable column, cloning the shared base on first write.
    #[inline]
    fn get_mut(&mut self) -> &mut ColumnBuffer {
        match self {
            Col::Owned(c) => c,
            Col::Shared(a) => {
                let owned = (**a).clone();
                *self = Col::Owned(owned);
                match self {
                    Col::Owned(c) => c,
                    Col::Shared(_) => unreachable!(),
                }
            }
        }
    }
}

/// A single block write produced by decoration, in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecorWrite {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block: BlockId,
}

/// The heightmap variants vegetation placement queries. Mirrors MC's
/// `Heightmap.Types` predicates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeightmapKind {
    /// `WORLD_SURFACE` — topmost non-air block.
    WorldSurface,
    /// `WORLD_SURFACE_WG` — same predicate as `WORLD_SURFACE` (worldgen variant).
    WorldSurfaceWg,
    /// `OCEAN_FLOOR` — topmost block that blocks motion (not air/fluid/plant).
    OceanFloor,
    /// `OCEAN_FLOOR_WG` — same predicate as `OCEAN_FLOOR` (worldgen variant).
    OceanFloorWg,
    /// `MOTION_BLOCKING` — topmost block that blocks motion or is a fluid.
    MotionBlocking,
    /// `MOTION_BLOCKING_NO_LEAVES` — `MOTION_BLOCKING` excluding leaves.
    MotionBlockingNoLeaves,
}

impl HeightmapKind {
    /// Parse from the JSON `"heightmap"` string.
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "WORLD_SURFACE" => Some(Self::WorldSurface),
            "WORLD_SURFACE_WG" => Some(Self::WorldSurfaceWg),
            "OCEAN_FLOOR" => Some(Self::OceanFloor),
            "OCEAN_FLOOR_WG" => Some(Self::OceanFloorWg),
            "MOTION_BLOCKING" => Some(Self::MotionBlocking),
            "MOTION_BLOCKING_NO_LEAVES" => Some(Self::MotionBlockingNoLeaves),
            _ => None,
        }
    }

    /// All six kinds in `surface::heightmap_matches` ordinal order.
    pub const ALL: [HeightmapKind; 6] = [
        Self::WorldSurface,
        Self::WorldSurfaceWg,
        Self::OceanFloor,
        Self::OceanFloorWg,
        Self::MotionBlocking,
        Self::MotionBlockingNoLeaves,
    ];

    /// Ordinal used to index the per-column heightmap arrays.
    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Self::WorldSurface => 0,
            Self::WorldSurfaceWg => 1,
            Self::OceanFloor => 2,
            Self::OceanFloorWg => 3,
            Self::MotionBlocking => 4,
            Self::MotionBlockingNoLeaves => 5,
        }
    }

    /// The per-block predicate this heightmap tracks the topmost of.
    #[inline]
    fn matches(self, id: BlockId) -> bool {
        crate::surface::heightmap_matches(self.index(), id)
    }
}

/// A 3×3 grid of columns centered on `(center_cx, center_cz)`, indexed
/// `[dz + 1][dx + 1]` (row-major, `dz` outer). Decoration runs against the
/// base terrain and mutates the columns in place as features place blocks, so
/// later features observe earlier features' writes — matching how MC's
/// decoration writes into live chunk block storage.
pub struct DecorationRegion {
    pub center_cx: i32,
    pub center_cz: i32,
    /// 9 columns in `[dz + 1][dx + 1]` order.
    columns: Vec<Col>,
    min_y: i32,
    height: i32,
}

impl DecorationRegion {
    /// Build a region from nine columns ordered `[dz + 1][dx + 1]` (i.e. the
    /// `dz = -1` row first: `(-1,-1), (0,-1), (1,-1)`, then `dz = 0`, …).
    pub fn new(center_cx: i32, center_cz: i32, columns: Vec<ColumnBuffer>) -> Self {
        assert_eq!(columns.len(), 9, "decoration region needs 3x3 columns");
        Self {
            center_cx,
            center_cz,
            columns: columns.into_iter().map(Col::Owned).collect(),
            min_y: MIN_Y,
            height: WORLD_HEIGHT,
        }
    }

    /// Build a region from nine shared base columns (the streaming path): the
    /// region reads them through `Arc` and only copies a column the first time
    /// a feature writes into it (copy-on-write).
    pub fn from_shared(center_cx: i32, center_cz: i32, columns: Vec<Arc<ColumnBuffer>>) -> Self {
        assert_eq!(columns.len(), 9, "decoration region needs 3x3 columns");
        Self {
            center_cx,
            center_cz,
            columns: columns.into_iter().map(Col::Shared).collect(),
            min_y: MIN_Y,
            height: WORLD_HEIGHT,
        }
    }

    /// The world minimum Y (bottom of every column in the region).
    #[inline]
    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    /// The world height (384 blocks).
    #[inline]
    pub fn height(&self) -> i32 {
        self.height
    }

    /// Build a region by generating the 3×3 columns from a generator.
    pub fn generate(
        gen: &crate::OverworldGenerator,
        center_cx: i32,
        center_cz: i32,
    ) -> Self {
        let mut columns = Vec::with_capacity(9);
        for dz in -1..=1i32 {
            for dx in -1..=1i32 {
                columns.push(gen.generate_column(center_cx + dx, center_cz + dz));
            }
        }
        Self::new(center_cx, center_cz, columns)
    }

    #[inline]
    fn column_index(&self, cx: i32, cz: i32) -> Option<usize> {
        let dx = cx - self.center_cx;
        let dz = cz - self.center_cz;
        if (-1..=1).contains(&dx) && (-1..=1).contains(&dz) {
            Some(((dz + 1) * 3 + (dx + 1)) as usize)
        } else {
            None
        }
    }

    /// Read a block in world coordinates. Positions outside the 3×3 region
    /// return air (features only ever read a few blocks past the center chunk's
    /// neighbors, where air is the correct "nothing generated here" answer).
    #[inline]
    pub fn get_block(&self, wx: i32, wy: i32, wz: i32) -> BlockId {
        if wy < self.min_y || wy >= self.min_y + self.height {
            return b::AIR;
        }
        let Some(ci) = self.column_index(wx >> 4, wz >> 4) else {
            return b::AIR;
        };
        self.columns[ci].get((wx & 15) as usize, wy, (wz & 15) as usize)
    }

    /// Write a block in world coordinates. Writes outside the region or outside
    /// the world height are dropped (they belong to chunks we don't hold).
    /// Maintains the columns' heightmaps incrementally (MC `Heightmap.update`).
    #[inline]
    pub fn set_block(&mut self, wx: i32, wy: i32, wz: i32, block: BlockId) -> bool {
        if wy < self.min_y || wy >= self.min_y + self.height {
            return false;
        }
        let Some(ci) = self.column_index(wx >> 4, wz >> 4) else {
            return false;
        };
        let lx = (wx & 15) as usize;
        let lz = (wz & 15) as usize;
        let col = self.columns[ci].get_mut();
        col.set(lx, lz, wy, block);
        col.update_heightmap_after_set(lx, lz, wy, block);
        true
    }

    /// `Heightmap#getFirstAvailable - 1`: the topmost Y at `(wx, wz)` whose
    /// block matches the heightmap predicate, or `min_y - 1` if none.
    ///
    /// O(1) — the column's MC-style heightmap is materialized once (either by
    /// `generate_column` or lazily on first query) and kept up to date by
    /// `set_block` (`Heightmap.update`), so it always reflects blocks placed
    /// earlier in the decoration pass.
    pub fn get_height(&self, kind: HeightmapKind, wx: i32, wz: i32) -> i32 {
        let Some(ci) = self.column_index(wx >> 4, wz >> 4) else {
            return self.min_y - 1;
        };
        let pos = ((wz & 15) as usize) * 16 + ((wx & 15) as usize);
        match &self.columns[ci] {
            Col::Shared(a) => a.heightmap(kind.index(), pos),
            Col::Owned(c) => c.heightmap(kind.index(), pos),
        }
    }

    /// The center chunk's decorated column (consumes the region).
    pub fn into_center_column(mut self) -> ColumnBuffer {
        match self.columns.swap_remove(4) {
            Col::Owned(c) => c,
            Col::Shared(a) => (*a).clone(),
        }
    }

    /// Borrow the center column.
    pub fn center_column(&self) -> &ColumnBuffer {
        match &self.columns[4] {
            Col::Owned(c) => c,
            Col::Shared(a) => a,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn air_columns() -> Vec<ColumnBuffer> {
        (0..9).map(|_| ColumnBuffer::new(MIN_Y, WORLD_HEIGHT)).collect()
    }

    #[test]
    fn region_routes_reads_and_writes_across_chunks() {
        let mut region = DecorationRegion::new(0, 0, air_columns());
        // Center chunk block.
        region.set_block(3, 70, 5, b::STONE);
        assert_eq!(region.get_block(3, 70, 5), b::STONE);
        // Neighbor chunk block (dx = +1).
        region.set_block(20, 70, 5, b::DIRT);
        assert_eq!(region.get_block(20, 70, 5), b::DIRT);
        // Negative neighbor (dx = -1, dz = -1).
        region.set_block(-1, 70, -16, b::SAND);
        assert_eq!(region.get_block(-1, 70, -16), b::SAND);
        // Out-of-region reads are air, writes are dropped.
        assert_eq!(region.get_block(100, 70, 100), b::AIR);
        assert!(!region.set_block(100, 70, 100, b::STONE));
    }

    #[test]
    fn heightmap_finds_topmost_matching_block() {
        let mut region = DecorationRegion::new(0, 0, air_columns());
        // Stone at y=60, water above at y=61..63, air above that.
        region.set_block(2, 60, 3, b::STONE);
        for y in 61..=63 {
            region.set_block(2, y, 3, b::WATER);
        }
        // WORLD_SURFACE = topmost non-air = water top (63).
        assert_eq!(region.get_height(HeightmapKind::WorldSurface, 2, 3), 63);
        // OCEAN_FLOOR = topmost motion-blocking (not fluid/plant) = stone (60).
        assert_eq!(region.get_height(HeightmapKind::OceanFloor, 2, 3), 60);
        // MOTION_BLOCKING = motion-blocking or fluid = 63.
        assert_eq!(region.get_height(HeightmapKind::MotionBlocking, 2, 3), 63);
        // Empty column -> min_y - 1.
        assert_eq!(region.get_height(HeightmapKind::OceanFloor, 10, 10), MIN_Y - 1);
    }

    #[test]
    fn heightmap_ignores_plants_for_ocean_floor() {
        let mut region = DecorationRegion::new(0, 0, air_columns());
        region.set_block(4, 64, 4, b::GRASS_BLOCK);
        region.set_block(4, 65, 4, b::SHORT_GRASS);
        // OCEAN_FLOOR skips plants -> grass_block at 64.
        assert_eq!(region.get_height(HeightmapKind::OceanFloor, 4, 4), 64);
        // WORLD_SURFACE counts plants -> 65.
        assert_eq!(region.get_height(HeightmapKind::WorldSurface, 4, 4), 65);
    }
}
