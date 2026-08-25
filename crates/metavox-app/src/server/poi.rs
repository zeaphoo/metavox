//! POI (point-of-interest) manager — the engine's `PoiManager` (MC
//! `world/entity/ai/village/poi/PoiManager.java` + `PoiSection` +
//! `SectionTracker` distance map), fed by periodic column scans.
//!
//! MC registers POIs from block states when chunks load and on every block
//! edit; the engine has no central block-set funnel, so each loaded column is
//! rescanned in rotation near the player. Occupancy (MC `PoiRecord` tickets)
//! is tracked per bed: a bed is occupied while a villager keeps it claimed as
//! its HOME (set by the villager sleep logic), mirroring `acquireTicket` /
//! `release` — and it survives rescans as long as the bed block exists.
//!
//! The village distance map mirrors `PoiManager.DistanceTracker`
//! (`SectionTracker` with 7 levels): source sections (containing an occupied
//! `#village` POI) are level 0, neighbors propagate level+1 through the
//! 6-neighborhood, levels > 6 are dropped. `isVillage` = `sectionsToVillage
//! ≤ 1` (ServerLevel.java:1562-1572).

use std::collections::{HashMap, HashSet, VecDeque};

use metavox_render::chunk::{ChunkColumn, ChunkWorld};

/// MC `PoiManager.MAX_VILLAGE_DISTANCE` — the deepest tracked BFS level.
pub const MAX_VILLAGE_DISTANCE: u8 = 6;

/// MC `PoiType` subset — the engine registers beds (HOME) and the bell
/// (MEETING); the profession workstations don't exist as blocks yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PoiType {
    /// MC `PoiTypes.HOME` — beds.
    Home,
    /// MC `PoiTypes.MEETING` — bells.
    Meeting,
}

impl PoiType {
    /// MC `PoiTypeTags.VILLAGE` — HOME ∪ MEETING ∪ every profession
    /// workstation; the engine has no workstations.
    pub fn is_village(self) -> bool {
        matches!(self, PoiType::Home | PoiType::Meeting)
    }
}

/// MC `BlockPos.asLong` — `(x & 0x3FFFFFF) << 38 | (y & 0xFFF) << 26 | (z &
/// 0x3FFFFFF)`.
fn pack(x: i32, y: i32, z: i32) -> i64 {
    ((x as i64 & 0x3FF_FFFF) << 38) | ((y as i64 & 0xFFF) << 26) | (z as i64 & 0x3FF_FFFF)
}

fn unpack(k: i64) -> (i32, i32, i32) {
    // The arithmetic shift already sign-extends the x field; z is masked and
    // needs a manual 26-bit sign extension (y is 12-bit and never negative).
    let x = (k >> 38) as i32;
    let y = ((k >> 26) as i32) & 0xFFF;
    let z = (k & 0x3FF_FFFF) as i32;
    let z = if z & 0x200_0000 != 0 { z - 0x400_0000 } else { z };
    (x, y, z)
}

/// MC `SectionPos.asLong` — `(x & 0x3FFFFF) << 42 | (y & 0xFFFFF) << 20 |
/// (z & 0x3FFFFF)`.
fn pack_section(sx: i32, sy: i32, sz: i32) -> i64 {
    ((sx as i64 & 0x3F_FFFF) << 42) | ((sy as i64 & 0xF_FFFF) << 20) | (sz as i64 & 0x3F_FFFF)
}

fn section_of(x: i32, y: i32, z: i32) -> i64 {
    pack_section(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16))
}

/// Columns scanned per server tick (keeps the periodic pass a few hundred
/// thousand cheap block-id checks).
const COLUMNS_PER_TICK: usize = 2;
/// Only re-scan a column this many ticks after its last scan.
const RESCAN_INTERVAL: u64 = 60;
/// Scan window radius in chunks around the player. Covers the raid-center
/// search (32 blocks), the cat spawner (48) and the bell (48), plus the
/// raid's `moveRaidCenterToNearbyVillageSection` (5×5 sections).
const SCAN_RADIUS_CHUNKS: i32 = 8;

#[derive(Default)]
struct ScanState {
    /// Last game tick each (cx, cz) was scanned.
    last_scan: HashMap<(i32, i32), u64>,
    /// Round-robin cursor inside the current scan window.
    order: Vec<(i32, i32)>,
    idx: usize,
}

/// The engine's `PoiManager`.
#[derive(Default)]
pub struct PoiManager {
    /// Registered POIs: packed block pos → type (MC `PoiSection` records).
    pois: HashMap<i64, PoiType>,
    /// Occupied POIs (MC `PoiRecord` tickets — claimed beds).
    occupied: HashSet<i64>,
    scan: ScanState,
    /// Village section distance map: packed section → level (0..=6).
    /// Missing entries = level 7 (unreachable).
    levels: HashMap<i64, u8>,
    levels_dirty: bool,
}

impl PoiManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Periodic scan pass — MC `PoiManager.tick` + `checkConsistencyWithBlocks`
    /// combined: a rotating window of columns near the player is diffed
    /// against the POI map.
    pub fn tick(&mut self, sw: &ChunkWorld, player: Option<[f64; 3]>, game_time: u64) {
        let Some(p) = player else { return };
        let pcx = (p[0].floor() as i32).div_euclid(16);
        let pcz = (p[2].floor() as i32).div_euclid(16);

        // Rebuild the scan window when the cursor is exhausted or the player
        // moved more than a chunk.
        let moved = self
            .scan
            .order
            .first()
            .map(|(cx, cz)| (cx - pcx).abs() > 1 || (cz - pcz).abs() > 1)
            .unwrap_or(true);
        if self.scan.order.is_empty() || self.scan.idx >= self.scan.order.len() || moved {
            self.scan.order.clear();
            for cx in (pcx - SCAN_RADIUS_CHUNKS)..=(pcx + SCAN_RADIUS_CHUNKS) {
                for cz in (pcz - SCAN_RADIUS_CHUNKS)..=(pcz + SCAN_RADIUS_CHUNKS) {
                    if sw.contains_column(cx, cz) {
                        self.scan.order.push((cx, cz));
                    }
                }
            }
            // Closest columns first (ring order by chebyshev distance).
            self.scan.order.sort_by_key(|(cx, cz)| {
                let dx = cx - pcx;
                let dz = cz - pcz;
                (dx.abs().max(dz.abs()), dx * dx + dz * dz)
            });
            self.scan.idx = 0;
        }

        let mut scanned = 0;
        // At most one full window pass per tick — when every column is still
        // inside `RESCAN_INTERVAL` nothing is due and the pass ends.
        let mut tried = 0;
        while scanned < COLUMNS_PER_TICK && tried < self.scan.order.len() {
            let (cx, cz) = self.scan.order[self.scan.idx % self.scan.order.len()];
            self.scan.idx += 1;
            tried += 1;
            let due = self
                .scan
                .last_scan
                .get(&(cx, cz))
                .map(|t| game_time >= *t + RESCAN_INTERVAL)
                .unwrap_or(true);
            if !due {
                continue;
            }
            self.scan.last_scan.insert((cx, cz), game_time);
            if let Some(col) = sw.get_column(cx, cz) {
                self.scan_column(col);
                scanned += 1;
            }
        }
    }

    /// Diff one column against the POI map (MC `updateFromSection`).
    fn scan_column(&mut self, col: &ChunkColumn) {
        let cx = col.cx();
        let cz = col.cz();
        let base_x = cx * 16;
        let base_z = cz * 16;

        let mut fresh: HashMap<i64, PoiType> = HashMap::new();
        for sec in col.sections() {
            let oy = sec.origin[1];
            for (i, b) in sec.blocks.iter().enumerate() {
                let id = b.block_id.0;
                let ty = match id {
                    150..=165 => PoiType::Home,
                    169 => PoiType::Meeting,
                    _ => continue,
                };
                let lx = (i & 15) as i32;
                let ly = (i >> 8) as i32;
                let lz = ((i >> 4) & 15) as i32;
                fresh.insert(pack(base_x + lx, oy + ly, base_z + lz), ty);
            }
        }

        // Replace this column's entries; occupied flags survive while the
        // block itself still exists (MC tickets live on the PoiRecord, which
        // survives `refresh` as long as the block state still matches).
        let mut changed = false;
        self.pois.retain(|k, _| {
            let (x, _, z) = unpack(*k);
            let keep = x < base_x || x >= base_x + 16 || z < base_z || z >= base_z + 16;
            if !keep {
                changed = true;
            }
            keep
        });
        // A claimed POI keeps its ticket across rescans while the block is
        // still present; only a removed block releases it.
        self.occupied.retain(|k| {
            let (x, _, z) = unpack(*k);
            x < base_x || x >= base_x + 16 || z < base_z || z >= base_z + 16 || fresh.contains_key(k)
        });
        for (k, ty) in fresh {
            if self.pois.insert(k, ty).is_none() {
                changed = true;
            }
        }
        if changed {
            self.levels_dirty = true;
        }
    }

    /// Rebuild the village section distance map (MC `DistanceTracker` BFS).
    fn rebuild_levels(&mut self) {
        self.levels.clear();
        let mut queue: VecDeque<(i64, u8)> = VecDeque::new();
        let mut sources: HashSet<i64> = HashSet::new();
        for (k, ty) in &self.pois {
            if ty.is_village() && self.occupied.contains(k) {
                let (x, y, z) = unpack(*k);
                let s = section_of(x, y, z);
                if sources.insert(s) {
                    queue.push_back((s, 0));
                }
            }
        }
        while let Some((s, level)) = queue.pop_front() {
            if level > MAX_VILLAGE_DISTANCE {
                continue;
            }
            // Keep the shortest path: a section already reached at a lower
            // level is never revisited (MC `SectionTracker` setSectionLevel
            // only lowers levels).
            match self.levels.get(&s) {
                Some(&old) if old <= level => continue,
                _ => {}
            }
            self.levels.insert(s, level);
            // The arithmetic shift already sign-extends sx; sz is masked and
            // needs a manual 22-bit sign extension.
            let sx = (s >> 42) as i32;
            let sy = ((s >> 20) as i32) & 0xF_FFFF;
            let sz = (s & 0x3F_FFFF) as i32;
            let sz = if sz & 0x20_0000 != 0 { sz - 0x40_0000 } else { sz };
            let next = level + 1;
            if next <= MAX_VILLAGE_DISTANCE {
                for (dx, dy, dz) in [
                    (1, 0, 0),
                    (-1, 0, 0),
                    (0, 1, 0),
                    (0, -1, 0),
                    (0, 0, 1),
                    (0, 0, -1),
                ] {
                    queue.push_back((pack_section(sx + dx, sy + dy, sz + dz), next));
                }
            }
        }
        self.levels_dirty = false;
    }

    /// MC `sectionsToVillage(sectionpos)` — the tracked distance or 7.
    pub fn sections_to_village(&mut self, x: i32, y: i32, z: i32) -> u8 {
        if self.levels_dirty {
            self.rebuild_levels();
        }
        self.levels
            .get(&section_of(x, y, z))
            .copied()
            .unwrap_or(MAX_VILLAGE_DISTANCE + 1)
    }

    /// MC `ServerLevel.isVillage` — `sectionsToVillage ≤ 1`.
    pub fn is_village(&mut self, x: i32, y: i32, z: i32) -> bool {
        self.sections_to_village(x, y, z) <= 1
    }

    /// MC `ServerLevel.isCloseToVillage(pos, radius)` — `radius > 6 →
    /// false`, else `sectionsToVillage ≤ radius`.
    pub fn is_close_to_village(&mut self, x: i32, y: i32, z: i32, radius: i32) -> bool {
        if radius > MAX_VILLAGE_DISTANCE as i32 {
            return false;
        }
        self.sections_to_village(x, y, z) <= radius as u8
    }

    /// MC `getCountInRange` (defaults to `ANY` occupancy when
    /// `occupied_only` is false).
    pub fn count_in_range(
        &self,
        pred: impl Fn(PoiType) -> bool,
        pos: [i32; 3],
        radius: i32,
        occupied_only: bool,
    ) -> i32 {
        let r2 = (radius * radius) as f64;
        let mut count = 0;
        for (k, ty) in &self.pois {
            if !pred(*ty) || (occupied_only && !self.occupied.contains(k)) {
                continue;
            }
            let (x, y, z) = unpack(*k);
            let dx = (x - pos[0]) as f64;
            let dy = (y - pos[1]) as f64;
            let dz = (z - pos[2]) as f64;
            if dx * dx + dy * dy + dz * dz <= r2 {
                count += 1;
            }
        }
        count
    }

    /// MC `getInRange` — all matching POIs within `radius` (squared
    /// distance), optionally occupied-only.
    pub fn get_in_range(
        &self,
        pred: impl Fn(PoiType) -> bool,
        pos: [i32; 3],
        radius: i32,
        occupied_only: bool,
    ) -> Vec<[i32; 3]> {
        let r2 = (radius * radius) as f64;
        let mut out = Vec::new();
        for (k, ty) in &self.pois {
            if !pred(*ty) || (occupied_only && !self.occupied.contains(k)) {
                continue;
            }
            let (x, y, z) = unpack(*k);
            let dx = (x - pos[0]) as f64;
            let dy = (y - pos[1]) as f64;
            let dz = (z - pos[2]) as f64;
            if dx * dx + dy * dy + dz * dz <= r2 {
                out.push([x, y, z]);
            }
        }
        out
    }

    /// MC `findClosest` — nearest matching POI within `radius`.
    pub fn find_closest(
        &self,
        pred: impl Fn(PoiType) -> bool,
        pos: [i32; 3],
        radius: i32,
        occupied_only: bool,
    ) -> Option<[i32; 3]> {
        let r2 = (radius * radius) as f64;
        let mut best: Option<([i32; 3], f64)> = None;
        for (k, ty) in &self.pois {
            if !pred(*ty) || (occupied_only && !self.occupied.contains(k)) {
                continue;
            }
            let (x, y, z) = unpack(*k);
            let dx = (x - pos[0]) as f64;
            let dy = (y - pos[1]) as f64;
            let dz = (z - pos[2]) as f64;
            let d = dx * dx + dy * dy + dz * dz;
            if d <= r2 && best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some(([x, y, z], d));
            }
        }
        best.map(|(p, _)| p)
    }

    /// MC `take` — claim the nearest unoccupied POI matching the predicate
    /// and filter within `radius` (acquires the ticket → occupied).
    pub fn take(
        &mut self,
        pred: impl Fn(PoiType) -> bool,
        pos: [i32; 3],
        radius: i32,
        filter: impl Fn([i32; 3]) -> bool,
    ) -> Option<[i32; 3]> {
        let r2 = (radius * radius) as f64;
        let mut best: Option<([i32; 3], f64)> = None;
        for (k, ty) in &self.pois {
            if !pred(*ty) || self.occupied.contains(k) {
                continue;
            }
            let (x, y, z) = unpack(*k);
            if !filter([x, y, z]) {
                continue;
            }
            let dx = (x - pos[0]) as f64;
            let dy = (y - pos[1]) as f64;
            let dz = (z - pos[2]) as f64;
            let d = dx * dx + dy * dy + dz * dz;
            if d <= r2 && best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some(([x, y, z], d));
            }
        }
        let (p, _) = best?;
        self.occupied.insert(pack(p[0], p[1], p[2]));
        self.levels_dirty = true;
        Some(p)
    }

    /// MC `release` — drop the ticket on a POI.
    pub fn release(&mut self, pos: [i32; 3]) {
        if self.occupied.remove(&pack(pos[0], pos[1], pos[2])) {
            self.levels_dirty = true;
        }
    }

    /// Set the occupied flag directly (used when a villager starts sleeping
    /// in a bed it claims).
    pub fn set_occupied(&mut self, pos: [i32; 3], occupied: bool) {
        let k = pack(pos[0], pos[1], pos[2]);
        if !self.pois.contains_key(&k) {
            return;
        }
        if occupied {
            if self.occupied.insert(k) {
                self.levels_dirty = true;
            }
        } else if self.occupied.remove(&k) {
            self.levels_dirty = true;
        }
    }

    /// MC `existsAtPosition` — is there a POI of a matching type here?
    pub fn poi_type_at(&self, pos: [i32; 3]) -> Option<PoiType> {
        self.pois.get(&pack(pos[0], pos[1], pos[2])).copied()
    }

    /// Whether the POI at `pos` is occupied.
    pub fn is_occupied(&self, pos: [i32; 3]) -> bool {
        self.occupied.contains(&pack(pos[0], pos[1], pos[2]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_core::block::BlockState;
    use metavox_render::chunk::ChunkSection;

    fn column_with_bed(cx: i32, cz: i32, bed_world: [i32; 3]) -> ChunkColumn {
        let mut sections = Vec::new();
        for sy in 0..4 {
            let mut sec = ChunkSection::filled(
                metavox_core::block::BlockState { block_id: metavox_core::block::BlockId(1), state_data: 0 },
                [cx * 16, sy * 16, cz * 16],
            );
            if sy == 0 {
                let lx = bed_world[0] - cx * 16;
                let ly = bed_world[1];
                let lz = bed_world[2] - cz * 16;
                sec.set(lx, ly, lz, metavox_core::block::BlockState { block_id: metavox_core::block::BlockId(150), state_data: 12 });
            }
            sections.push(sec);
        }
        ChunkColumn::new(sections, cx, cz)
    }

    fn chunk_world_with(cols: Vec<ChunkColumn>) -> ChunkWorld {
        ChunkWorld::new(cols)
    }

    #[test]
    fn pack_unpack_roundtrip() {
        for (x, y, z) in [(0, 0, 0), (12345, 200, -9876), (-30000, 4, 30000)] {
            let k = pack(x, y, z);
            assert_eq!(unpack(k), (x, y, z));
        }
    }

    #[test]
    fn scan_finds_beds_and_bells() {
        let mut world = chunk_world_with(vec![
            column_with_bed(0, 0, [3, 2, 5]),
            column_with_bed(1, 0, [19, 1, 1]),
        ]);
        // Add a bell in (0,0).
        world.set_block_at(4, 2, 6, metavox_core::block::BlockState { block_id: metavox_core::block::BlockId(169), state_data: 0 });
        let mut poi = PoiManager::new();
        poi.tick(&world, Some([8.0, 0.0, 8.0]), 0);
        poi.tick(&world, Some([24.0, 0.0, 8.0]), 0);
        assert_eq!(poi.poi_type_at([3, 2, 5]), Some(PoiType::Home));
        assert_eq!(poi.poi_type_at([19, 1, 1]), Some(PoiType::Home));
        assert_eq!(poi.poi_type_at([4, 2, 6]), Some(PoiType::Meeting));
    }

    #[test]
    fn village_levels_bfs() {
        let mut world = chunk_world_with(vec![column_with_bed(0, 0, [3, 2, 5])]);
        let mut poi = PoiManager::new();
        poi.tick(&world, Some([8.0, 0.0, 8.0]), 0);
        // No occupancy → not a village yet.
        assert!(!poi.is_village(3, 2, 5));
        poi.set_occupied([3, 2, 5], true);
        // The bed's own section is level 0.
        assert_eq!(poi.sections_to_village(3, 2, 5), 0);
        assert!(poi.is_village(3, 2, 5));
        // One section step away (16 blocks).
        assert_eq!(poi.sections_to_village(19, 2, 5), 1);
        assert!(poi.is_village(19, 2, 5));
        // Two steps.
        assert_eq!(poi.sections_to_village(35, 2, 5), 2);
        assert!(!poi.is_village(35, 2, 5));
        assert!(poi.is_close_to_village(35, 2, 5, 2));
        // Far away → 7.
        assert_eq!(poi.sections_to_village(200, 2, 5), 7);
        assert!(!poi.is_close_to_village(200, 2, 5, 6));
    }

    #[test]
    fn bed_removal_clears_poi_but_keeps_occupancy_while_block_exists() {
        let mut world = chunk_world_with(vec![column_with_bed(0, 0, [3, 2, 5])]);
        let mut poi = PoiManager::new();
        poi.tick(&world, Some([8.0, 0.0, 8.0]), 0);
        poi.set_occupied([3, 2, 5], true);
        // Rescan keeps the occupancy (block still exists).
        poi.tick(&world, Some([8.0, 0.0, 8.0]), 1000);
        assert!(poi.is_occupied([3, 2, 5]));
        assert_eq!(poi.count_in_range(PoiType::is_village, [3, 2, 5], 48, true), 1);
        // Destroy the bed → POI and occupancy go away.
        world.set_block_at(3, 2, 5, metavox_core::block::BlockState { block_id: metavox_core::block::BlockId(0), state_data: 0 });
        poi.tick(&world, Some([8.0, 0.0, 8.0]), 2000);
        assert_eq!(poi.poi_type_at([3, 2, 5]), None);
        assert!(!poi.is_occupied([3, 2, 5]));
        assert_eq!(poi.sections_to_village(3, 2, 5), 7);
    }

    #[test]
    fn take_claims_nearest_unoccupied() {
        let mut world = chunk_world_with(vec![column_with_bed(0, 0, [3, 2, 5])]);
        let mut poi = PoiManager::new();
        poi.tick(&world, Some([8.0, 0.0, 8.0]), 0);
        let bed = poi.take(PoiType::is_village, [0, 0, 0], 48, |_| true).unwrap();
        assert_eq!(bed, [3, 2, 5]);
        assert!(poi.is_occupied(bed));
        // Second take finds nothing (only one bed, now occupied).
        assert!(poi.take(PoiType::is_village, [0, 0, 0], 48, |_| true).is_none());
        poi.release(bed);
        assert!(poi.take(PoiType::is_village, [0, 0, 0], 48, |_| true).is_some());
    }
}

