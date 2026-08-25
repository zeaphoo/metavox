//! Chunk mesh builder — converts block data + resolved models into vertex/index buffers.
//!
//! Maps to `net.minecraft.client.renderer.chunk.ChunkRenderDispatcher`.
//!
//! Builds meshes from a ChunkColumn (multiple 16×16×16 sections stacked vertically),
//! performing adjacency-based face culling across section boundaries.

use std::collections::HashMap;

use metavox_asset::model::{BakedBlockModel, FaceDirection};
use metavox_core::block::BlockState;
use metavox_core::light::engine::{LightLayer, LightWorld};
use metavox_core::light::optics::optics_of;
use metavox_core::light::sky_sources::ChunkSkyLightSources;
use metavox_core::light::DataLayer;

use crate::mesh::{Mesh, MeshBuilder, Vertex};
use crate::occlusion::{VisGraph, VisibilitySet};

/// Represents a 16×16×16 section of blocks.
#[derive(Clone)]
pub struct ChunkSection {
    /// Flat array: index = x + z*16 + y*256
    pub blocks: [BlockState; 4096],
    /// World-space origin of this section (bottom-north-west corner).
    pub origin: [i32; 3],
    /// Sky light levels (MC `SkyLight` DataLayer). Travels with snapshots so the
    /// mesh workers can bake lightmap coordinates without sharing live state.
    pub sky_light: DataLayer,
    /// Block light levels (MC `BlockLight` DataLayer).
    pub block_light: DataLayer,
}

impl ChunkSection {
    /// Create a section filled with a single block state.
    pub fn filled(block: BlockState, origin: [i32; 3]) -> Self {
        Self {
            blocks: [block; 4096],
            origin,
            sky_light: DataLayer::new(0),
            block_light: DataLayer::new(0),
        }
    }

    /// Get the block at local coordinates (0..16).
    pub fn get(&self, x: i32, y: i32, z: i32) -> BlockState {
        if (0..16).contains(&x) && (0..16).contains(&y) && (0..16).contains(&z) {
            self.blocks[(x + z * 16 + y * 256) as usize]
        } else {
            BlockState::AIR
        }
    }

    /// Set the block at local coordinates (0..16).
    pub fn set(&mut self, x: i32, y: i32, z: i32, state: BlockState) {
        if (0..16).contains(&x) && (0..16).contains(&y) && (0..16).contains(&z) {
            self.blocks[(x + z * 16 + y * 256) as usize] = state;
        }
    }

    /// True if the section is entirely air (MC `LevelChunkSection.hasOnlyAir`).
    /// Called once per section at enqueue time; a 4096-cell scan is ~2 µs and
    /// lets the mesh pipeline skip empty sections entirely — no job, no
    /// snapshot, no GPU upload (most columns only have 4-10 non-empty sections
    /// of 24).
    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(|b| b.is_air())
    }
}

/// A vertical column of chunk sections at a single (cx, cz) position.
///
/// Sections are sorted from bottom to top and must be contiguous in Y.
pub struct ChunkColumn {
    sections: Vec<ChunkSection>,
    cx: i32,
    cz: i32,
    pub dirty: bool,
    /// Per-column sky light sources (MC `ChunkSkyLightSources`), computed on
    /// first light pass and updated incrementally on block edits.
    sky_sources: Option<ChunkSkyLightSources>,
    /// MC `setLightEnabled` per-column flag: sky light propagation is gated on
    /// this (only columns whose light has been enabled read sky light 15).
    light_enabled: bool,
}

impl ChunkColumn {
    pub fn new(mut sections: Vec<ChunkSection>, cx: i32, cz: i32) -> Self {
        sections.sort_by_key(|s| s.origin[1]);
        Self { sections, cx, cz, dirty: false, sky_sources: None, light_enabled: false }
    }

        /// True if any section carries baked light data (from the save or from
    /// generation). Columns loaded from a lit save skip the light worker's
    /// recompute — MC loads pre-computed light from the chunk NBT.
    pub fn has_light(&self) -> bool {
        self.sections.iter().any(|s| s.sky_light.data().is_some() || s.block_light.data().is_some())
    }

pub fn sections(&self) -> &[ChunkSection] {
        &self.sections
    }

    pub fn sections_mut(&mut self) -> &mut [ChunkSection] {
        &mut self.sections
    }

    pub fn cx(&self) -> i32 {
        self.cx
    }

    pub fn cz(&self) -> i32 {
        self.cz
    }

    /// Query a block at world coordinates, crossing section boundaries.
    /// Returns BlockState::AIR for coordinates outside all sections.
    pub fn block_at(&self, wx: i32, wy: i32, wz: i32) -> BlockState {
        let Some(idx) = self.section_index(wy) else {
            return BlockState::AIR;
        };
        let sec = &self.sections[idx];
        let lx = wx - sec.origin[0];
        let ly = wy - sec.origin[1];
        let lz = wz - sec.origin[2];
        sec.get(lx, ly, lz)
    }

    /// Set a block at world coordinates. Returns false if out of bounds.
    pub fn set_block_at(&mut self, wx: i32, wy: i32, wz: i32, state: BlockState) -> bool {
        let Some(idx) = self.section_index(wy) else {
            return false;
        };
        let sec = &mut self.sections[idx];
        let lx = wx - sec.origin[0];
        let ly = wy - sec.origin[1];
        let lz = wz - sec.origin[2];
        if (0..16).contains(&lx) && (0..16).contains(&ly) && (0..16).contains(&lz) {
            sec.set(lx, ly, lz, state);
            self.dirty = true;
            true
        } else {
            false
        }
    }

    /// Read (sky_light, block_light) at world coordinates. Returns (0, 0) if
    /// the position is outside all loaded sections.
    pub fn light_at(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        let Some(idx) = self.section_index(wy) else {
            return (0, 0);
        };
        let sec = &self.sections[idx];
        let lx = (wx - sec.origin[0]) as usize;
        let ly = (wy - sec.origin[1]) as usize;
        let lz = (wz - sec.origin[2]) as usize;
        if lx < 16 && ly < 16 && lz < 16 {
            (sec.sky_light.get(lx, ly, lz), sec.block_light.get(lx, ly, lz))
        } else {
            (0, 0)
        }
    }

    /// Read sky light at world coordinates (0 if outside all sections).
    pub fn sky_light_at(&self, wx: i32, wy: i32, wz: i32) -> u8 {
        self.light_at(wx, wy, wz).0
    }

    /// Read block light at world coordinates (0 if outside all sections).
    pub fn block_light_at(&self, wx: i32, wy: i32, wz: i32) -> u8 {
        self.light_at(wx, wy, wz).1
    }

    /// Write sky light at world coordinates. Returns false if the position is
    /// outside all loaded sections.
    pub fn set_sky_light(&mut self, wx: i32, wy: i32, wz: i32, level: u8) -> bool {
        let Some(idx) = self.section_index(wy) else {
            return false;
        };
        let sec = &mut self.sections[idx];
        let lx = wx - sec.origin[0];
        let ly = wy - sec.origin[1];
        let lz = wz - sec.origin[2];
        if (0..16).contains(&lx) && (0..16).contains(&ly) && (0..16).contains(&lz) {
            sec.sky_light.set(lx as usize, ly as usize, lz as usize, level);
            true
        } else {
            false
        }
    }

    /// Write block light at world coordinates. Returns false if the position is
    /// outside all loaded sections.
    pub fn set_block_light(&mut self, wx: i32, wy: i32, wz: i32, level: u8) -> bool {
        let Some(idx) = self.section_index(wy) else {
            return false;
        };
        let sec = &mut self.sections[idx];
        let lx = wx - sec.origin[0];
        let ly = wy - sec.origin[1];
        let lz = wz - sec.origin[2];
        if (0..16).contains(&lx) && (0..16).contains(&ly) && (0..16).contains(&lz) {
            sec.block_light.set(lx as usize, ly as usize, lz as usize, level);
            true
        } else {
            false
        }
    }

    fn section_index(&self, wy: i32) -> Option<usize> {
        self.sections
            .binary_search_by(|s| {
                let sec_bottom = s.origin[1];
                if wy < sec_bottom {
                    std::cmp::Ordering::Greater
                } else if wy >= sec_bottom + 16 {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .ok()
    }

    /// True if the world position lies inside one of this column's sections.
    pub fn contains_position(&self, wx: i32, wy: i32, wz: i32) -> bool {
        let Some(idx) = self.section_index(wy) else {
            return false;
        };
        let sec = &self.sections[idx];
        let lx = wx - sec.origin[0];
        let ly = wy - sec.origin[1];
        let lz = wz - sec.origin[2];
        (0..16).contains(&lx) && (0..16).contains(&ly) && (0..16).contains(&lz)
    }

    /// True if the section at section-Y `sy` exists (MC `storingLightForSection`).
    pub fn contains_section_y(&self, sy: i32) -> bool {
        self.section_index(sy * 16).is_some()
    }

    /// Compute the per-column sky light sources (MC `ChunkSkyLightSources`),
    /// scanning every column top-down for the first occluding edge. `min_y` is
    /// `level.getMinY() - 1`; `top_y` is the first Y above the highest section.
    pub fn compute_sky_sources(&mut self) {
        let Some(first) = self.sections.first() else { return };
        let Some(last) = self.sections.last() else { return };
        let min_y = first.origin[1] - 1;
        let top_y = last.origin[1] + 16;
        let mut sources = ChunkSkyLightSources::new(min_y);
        sources.fill_from(self, self.cx, self.cz, top_y);
        self.sky_sources = Some(sources);
    }

    /// Incrementally update the column's sky light sources after a block change
    /// at `(wx, wy, wz)` (MC `ChunkSkyLightSources.update`). No-op until the
    /// sources have been computed.
    pub fn update_sky_source(&mut self, wx: i32, wy: i32, wz: i32) {
        let mut src = match self.sky_sources.take() {
            Some(s) => s,
            None => return,
        };
        src.update(self, wx, wy, wz);
        self.sky_sources = Some(src);
    }
}

impl LightWorld for ChunkColumn {
    fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
        self.block_at(x, y, z)
    }

    fn has_section(&self, sx: i32, sy: i32, sz: i32) -> bool {
        sx == self.cx && sz == self.cz && self.contains_section_y(sy)
    }

    fn light_on_in_column(&self, cx: i32, cz: i32) -> bool {
        cx == self.cx && cz == self.cz && self.light_enabled
    }

    fn set_light_enabled(&mut self, cx: i32, cz: i32, enabled: bool) {
        if cx == self.cx && cz == self.cz {
            self.light_enabled = enabled;
        }
    }

    fn get_stored_level(&self, layer: LightLayer, x: i32, y: i32, z: i32) -> u8 {
        match layer {
            LightLayer::Sky => self.sky_light_at(x, y, z),
            LightLayer::Block => self.block_light_at(x, y, z),
        }
    }

    fn set_stored_level(&mut self, layer: LightLayer, x: i32, y: i32, z: i32, level: u8) {
        match layer {
            LightLayer::Sky => {
                self.set_sky_light(x, y, z, level);
            }
            LightLayer::Block => {
                self.set_block_light(x, y, z, level);
            }
        }
    }

    fn for_each_light_source(&self, cx: i32, cz: i32, f: &mut dyn FnMut(i32, i32, i32, BlockState)) {
        if cx != self.cx || cz != self.cz {
            return;
        }
        for sec in &self.sections {
            let o = sec.origin;
            for y in 0..16i32 {
                for z in 0..16i32 {
                    for x in 0..16i32 {
                        let s = sec.blocks[(x + z * 16 + y * 256) as usize];
                        if optics_of(s.block_id).light_emission > 0 {
                            f(o[0] + x, o[1] + y, o[2] + z, s);
                        }
                    }
                }
            }
        }
    }

    fn sky_sources(&self, cx: i32, cz: i32) -> Option<&ChunkSkyLightSources> {
        if cx == self.cx && cz == self.cz {
            self.sky_sources.as_ref()
        } else {
            None
        }
    }

    fn top_section_y(&self, cx: i32, cz: i32) -> i32 {
        if cx != self.cx || cz != self.cz {
            return i32::MAX;
        }
        self.sections.last().map_or(i32::MAX, |s| s.origin[1] / 16 + 1)
    }

    fn is_above_data(&self, cx: i32, sy: i32, cz: i32) -> bool {
        sy >= self.top_section_y(cx, cz)
    }

    fn has_light_data_at_or_below(&self, sy: i32) -> bool {
        self.sections.first().map_or(false, |s| sy >= s.origin[1] / 16)
    }

    fn bottom_section_y(&self) -> i32 {
        self.sections.first().map_or(0, |s| s.origin[1] / 16)
    }

    fn fill_section_sky_if_empty(&mut self, cx: i32, sy: i32, cz: i32, value: u8) {
        if cx != self.cx || cz != self.cz {
            return;
        }
        if let Some(sec) = self.sections.iter_mut().find(|s| s.origin[1] == sy * 16) {
            if sec.sky_light.is_empty() {
                sec.sky_light.fill(value);
            }
        }
    }
}

/// A world composed of multiple chunk columns, providing cross-column block lookup.
///
/// Columns are keyed by `(cx, cz)` chunk coordinates in a `HashMap` so that
/// lookups are O(1) — required once the render radius grows and `block_at` is
/// called per-vertex during meshing and per-step during raycasting.
pub struct ChunkWorld {
    columns: HashMap<(i32, i32), ChunkColumn>,
    /// Min over loaded columns of the first (bottom) section's Y. The light
    /// engine's `bottom_section_y` / `has_light_data_at_or_below` are called
    /// *per queued node* during sky-light propagation; scanning every column
    /// each call made propagation quadratic over the loaded region (40-50 s
    /// per column on open-terrain saves). O(1) via this cache.
    min_bottom_section_y: i32,
}

impl ChunkWorld {
    /// The Y (section units) of a column's lowest section, if it has one.
    fn col_bottom_sy(col: &ChunkColumn) -> Option<i32> {
        col.sections().first().map(|s| s.origin[1] >> 4)
    }

    /// Build a world from a list of columns (used by the save/load path).
    pub fn new(columns: Vec<ChunkColumn>) -> Self {
        let mut min_bottom_section_y = i32::MAX;
        for c in &columns {
            if let Some(sy) = Self::col_bottom_sy(c) {
                min_bottom_section_y = min_bottom_section_y.min(sy);
            }
        }
        Self {
            columns: columns
                .into_iter()
                .map(|c| ((c.cx(), c.cz()), c))
                .collect(),
            min_bottom_section_y,
        }
    }

    /// An empty world with no loaded columns (used by progressive streaming).
    pub fn empty() -> Self {
        Self {
            columns: HashMap::new(),
            min_bottom_section_y: i32::MAX,
        }
    }

    /// Iterate over all loaded columns.
    pub fn columns(&self) -> impl Iterator<Item = &ChunkColumn> {
        self.columns.values()
    }

    /// Iterate mutably over all loaded columns.
    pub fn columns_mut(&mut self) -> impl Iterator<Item = &mut ChunkColumn> {
        self.columns.values_mut()
    }

    /// Number of loaded columns.
    pub fn column_count(&self) -> usize {
        self.columns.len()
    }

    /// Get a column by chunk coordinates.
    pub fn get_column(&self, cx: i32, cz: i32) -> Option<&ChunkColumn> {
        self.columns.get(&(cx, cz))
    }

    /// Get a column mutably by chunk coordinates.
    pub fn get_column_mut(&mut self, cx: i32, cz: i32) -> Option<&mut ChunkColumn> {
        self.columns.get_mut(&(cx, cz))
    }

    /// True if the column at `(cx, cz)` is loaded.
    pub fn contains_column(&self, cx: i32, cz: i32) -> bool {
        self.columns.contains_key(&(cx, cz))
    }

    /// Insert (or replace) a column.
    pub fn add_column(&mut self, column: ChunkColumn) {
        if let Some(sy) = Self::col_bottom_sy(&column) {
            self.min_bottom_section_y = self.min_bottom_section_y.min(sy);
        }
        self.columns.insert((column.cx(), column.cz()), column);
    }

    /// Remove and return the column at `(cx, cz)`.
    pub fn remove_column(&mut self, cx: i32, cz: i32) -> Option<ChunkColumn> {
        let removed = self.columns.remove(&(cx, cz))?;
        // Only recompute when the removed column was (one of) the lowest —
        // unloads are rare, so the occasional O(columns) rescan is fine.
        if let Some(sy) = Self::col_bottom_sy(&removed) {
            if sy == self.min_bottom_section_y {
                self.min_bottom_section_y = self
                    .columns
                    .values()
                    .filter_map(Self::col_bottom_sy)
                    .min()
                    .unwrap_or(i32::MAX);
            }
        }
        Some(removed)
    }

    /// Query a block at world coordinates across all columns.
    pub fn block_at(&self, wx: i32, wy: i32, wz: i32) -> BlockState {
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        match self.columns.get(&(cx, cz)) {
            Some(col) => col.block_at(wx, wy, wz),
            None => BlockState::AIR,
        }
    }

    /// Set a block at world coordinates across all columns.
    pub fn set_block_at(&mut self, wx: i32, wy: i32, wz: i32, state: BlockState) -> bool {
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        match self.columns.get_mut(&(cx, cz)) {
            Some(col) => col.set_block_at(wx, wy, wz, state),
            None => false,
        }
    }

    /// Read (sky_light, block_light) at world coordinates. Returns (0, 0) if
    /// the column is not loaded or the position is outside all sections.
    pub fn light_at(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        match self.columns.get(&(cx, cz)) {
            Some(col) => col.light_at(wx, wy, wz),
            None => (0, 0),
        }
    }

    /// Read sky light at world coordinates (0 if unloaded/out of bounds).
    pub fn sky_light_at(&self, wx: i32, wy: i32, wz: i32) -> u8 {
        self.light_at(wx, wy, wz).0
    }

    /// Read block light at world coordinates (0 if unloaded/out of bounds).
    pub fn block_light_at(&self, wx: i32, wy: i32, wz: i32) -> u8 {
        self.light_at(wx, wy, wz).1
    }

    /// Write sky light at world coordinates. Returns false if the position is
    /// unloaded or outside all sections.
    pub fn set_sky_light(&mut self, wx: i32, wy: i32, wz: i32, level: u8) -> bool {
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        match self.columns.get_mut(&(cx, cz)) {
            Some(col) => col.set_sky_light(wx, wy, wz, level),
            None => false,
        }
    }

    /// Write block light at world coordinates. Returns false if the position is
    /// unloaded or outside all sections.
    pub fn set_block_light(&mut self, wx: i32, wy: i32, wz: i32, level: u8) -> bool {
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        match self.columns.get_mut(&(cx, cz)) {
            Some(col) => col.set_block_light(wx, wy, wz, level),
            None => false,
        }
    }

    /// True if the position lies inside a loaded section.
    pub fn has_cell(&self, wx: i32, wy: i32, wz: i32) -> bool {
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        match self.columns.get(&(cx, cz)) {
            Some(col) => col.contains_position(wx, wy, wz),
            None => false,
        }
    }

    /// Y of the topmost loaded block (exclusive), or `i32::MIN` if empty.
    pub fn top_y(&self) -> i32 {
        self.columns
            .values()
            .map(|col| col.sections().last().map_or(i32::MIN, |s| s.origin[1] + 16))
            .max()
            .unwrap_or(i32::MIN)
    }
}

impl LightWorld for ChunkWorld {
    fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
        self.block_at(x, y, z)
    }

    fn has_section(&self, sx: i32, sy: i32, sz: i32) -> bool {
        match self.columns.get(&(sx, sz)) {
            Some(col) => col.contains_section_y(sy),
            None => false,
        }
    }

    fn light_on_in_column(&self, cx: i32, cz: i32) -> bool {
        self.columns.get(&(cx, cz)).map_or(false, |c| c.light_enabled)
    }

    fn set_light_enabled(&mut self, cx: i32, cz: i32, enabled: bool) {
        if let Some(col) = self.columns.get_mut(&(cx, cz)) {
            col.light_enabled = enabled;
        }
    }

    fn get_stored_level(&self, layer: LightLayer, x: i32, y: i32, z: i32) -> u8 {
        match layer {
            LightLayer::Sky => self.sky_light_at(x, y, z),
            LightLayer::Block => self.block_light_at(x, y, z),
        }
    }

    fn set_stored_level(&mut self, layer: LightLayer, x: i32, y: i32, z: i32, level: u8) {
        match layer {
            LightLayer::Sky => {
                self.set_sky_light(x, y, z, level);
            }
            LightLayer::Block => {
                self.set_block_light(x, y, z, level);
            }
        }
    }

    fn for_each_light_source(&self, cx: i32, cz: i32, f: &mut dyn FnMut(i32, i32, i32, BlockState)) {
        if let Some(col) = self.columns.get(&(cx, cz)) {
            col.for_each_light_source(cx, cz, f);
        }
    }

    fn sky_sources(&self, cx: i32, cz: i32) -> Option<&ChunkSkyLightSources> {
        self.columns.get(&(cx, cz)).and_then(|c| c.sky_sources(cx, cz))
    }

    fn top_section_y(&self, cx: i32, cz: i32) -> i32 {
        self.columns.get(&(cx, cz)).map_or(i32::MAX, |c| c.top_section_y(cx, cz))
    }

    fn is_above_data(&self, cx: i32, sy: i32, cz: i32) -> bool {
        self.columns.get(&(cx, cz)).map_or(true, |c| c.is_above_data(cx, sy, cz))
    }

    fn has_light_data_at_or_below(&self, sy: i32) -> bool {
        self.min_bottom_section_y != i32::MAX && sy >= self.min_bottom_section_y
    }

    fn bottom_section_y(&self) -> i32 {
        if self.min_bottom_section_y == i32::MAX {
            0
        } else {
            self.min_bottom_section_y
        }
    }

    fn fill_section_sky_if_empty(&mut self, cx: i32, sy: i32, cz: i32, value: u8) {
        if let Some(col) = self.columns.get_mut(&(cx, cz)) {
            col.fill_section_sky_if_empty(cx, sy, cz, value);
        }
    }
}

/// True if a section contributes nothing to meshing: all-air blocks and
/// entirely-zero (lazy, default-0) light layers. Such a section reads
/// identically when omitted from a snapshot — `block_at` returns AIR and
/// `light_at` returns (0, 0), exactly what the section would answer.
///
/// Sections with materialized light (sky-lit air above ground, lit cave air)
/// are NOT skipped: their light is what bakes the lightmap onto adjacent
/// faces.
#[inline]
fn snapshot_relevant(s: &ChunkSection) -> bool {
    !s.is_empty() || !s.sky_light.is_empty() || !s.block_light.is_empty()
}

/// Clone the 3×3×3 neighborhood of sections around section `(sx, sy, sz)`
/// into a standalone world so a worker thread can mesh that section without
/// sharing the live world. Missing columns/sections are omitted; `block_at`
/// then returns AIR, exactly matching in-place meshing at the edge of loaded
/// terrain.
pub fn snapshot_neighborhood(world: &ChunkWorld, sx: i32, sy: i32, sz: i32) -> ChunkWorld {
    let mut columns = Vec::with_capacity(9);
    for dz in -1..=1i32 {
        for dx in -1..=1i32 {
            let cx = sx + dx;
            let cz = sz + dz;
            let Some(col) = world.get_column(cx, cz) else {
                continue;
            };
            let sections: Vec<ChunkSection> = col
                .sections()
                .iter()
                .filter(|s| {
                    let sec_y = s.origin[1].div_euclid(16);
                    (sy - 1..=sy + 1).contains(&sec_y) && snapshot_relevant(s)
                })
                .cloned()
                .collect();
            if !sections.is_empty() {
                columns.push(ChunkColumn::new(sections, cx, cz));
            }
        }
    }
    ChunkWorld::new(columns)
}

/// Clone the full 3×3 column region around column `(cx, cz)` (every section of
/// the nine columns) into a standalone world.
///
/// A single one of these covers the union of the 3×3×3 section neighborhoods
/// of *all* sections in the center column — the mesh pipeline snapshots once
/// per column and shares the `Arc<ChunkWorld>` across every section job, so a
/// column's meshing costs one clone instead of one per section (24× fewer
/// clone operations on the render thread; MC compiles in place against the
/// live level).
///
/// Empty sections are included when they carry light: the mesher reads
/// neighbor light for lightmap UVs, and an air section's sky light (15) is
/// what lights the terrain surface — omitting it would render top faces black.
/// Truly empty, lightless sections are skipped (`snapshot_relevant`).
pub fn snapshot_column_region(world: &ChunkWorld, cx: i32, cz: i32) -> ChunkWorld {
    let mut columns = Vec::with_capacity(9);
    for dz in -1..=1i32 {
        for dx in -1..=1i32 {
            let ccx = cx + dx;
            let ccz = cz + dz;
            let Some(col) = world.get_column(ccx, ccz) else {
                continue;
            };
            let sections: Vec<ChunkSection> = col
                .sections()
                .iter()
                .filter(|s| snapshot_relevant(s))
                .cloned()
                .collect();
            if !sections.is_empty() {
                columns.push(ChunkColumn::new(sections, ccx, ccz));
            }
        }
    }
    ChunkWorld::new(columns)
}

/// GPU-resident mesh for a single 16×16×16 section, with culling metadata.
///
/// Maps to Minecraft's per-section `RenderSection` + `CompiledSectionMesh`: each
/// section is meshed, uploaded, and culled independently so that only visible
/// sections are drawn and only dirty sections are rebuilt.
pub struct SectionMesh {
    /// Opaque-pass geometry (absent if the section has no opaque faces).
    pub opaque: Option<Mesh>,
    /// Translucent-pass geometry (absent if the section has no translucent faces).
    pub translucent: Option<Mesh>,
    /// World-space AABB as [min_x, min_y, min_z, max_x, max_y, max_z].
    pub aabb: [f32; 6],
    /// Face-to-face visibility through this section's air space, solved from the
    /// block occupancy at mesh time (Minecraft's `VisibilitySet`).
    pub visibility: VisibilitySet,
    /// Set when the section's blocks change and it needs re-meshing.
    pub dirty: bool,
}

/// CPU-side result of meshing one section: geometry buffers not yet uploaded,
/// plus culling metadata. Fully `Send` so it can be produced on a worker
/// thread and uploaded on the render thread.
///
/// Maps to Minecraft's `SectionRenderDispatcher.CompiledSection` — the
/// tessellated buffers plus visibility set, handed to the render thread for
/// upload (`uploadAllPendingUploads`).
pub struct CompiledSection {
    /// Opaque-pass geometry (empty if the section has no opaque faces).
    pub opaque: MeshBuilder,
    /// Translucent-pass geometry (empty if the section has no translucent faces).
    pub translucent: MeshBuilder,
    /// Face-to-face visibility through this section's air space.
    pub visibility: VisibilitySet,
    /// World-space AABB as [min_x, min_y, min_z, max_x, max_y, max_z].
    pub aabb: [f32; 6],
}

/// Tessellate one section on the CPU without touching the GPU. Safe to call
/// from a worker thread; pair with `SectionMesh::from_compiled` on the render
/// thread. Mirrors MC's async section compile (`CompileTask::compile`).
pub fn compile_section_cpu(
    builder: &mut ChunkMeshBuilder<'_>,
    section: &ChunkSection,
) -> CompiledSection {
    let (opaque, translucent) = builder.build_section(section);
    let o = section.origin;
    let aabb = [
        o[0] as f32,
        o[1] as f32,
        o[2] as f32,
        o[0] as f32 + 16.0,
        o[1] as f32 + 16.0,
        o[2] as f32 + 16.0,
    ];

    // Solve face-to-face visibility from the section's opaque occupancy.
    let mut vis = VisGraph::new();
    for y in 0..16usize {
        for z in 0..16usize {
            for x in 0..16usize {
                if is_opaque(section.blocks[x + z * 16 + y * 256]) {
                    vis.set_opaque(x, y, z);
                }
            }
        }
    }
    let visibility = vis.resolve();

    CompiledSection {
        opaque,
        translucent,
        visibility,
        aabb,
    }
}

impl SectionMesh {
    /// Build and upload the mesh for one section in one step (main-thread
    /// convenience wrapper over `compile_section_cpu` + `from_compiled`).
    pub fn build(
        device: &wgpu::Device,
        builder: &mut ChunkMeshBuilder<'_>,
        section: &ChunkSection,
    ) -> Self {
        let compiled = compile_section_cpu(builder, section);
        Self::from_compiled(device, None, compiled, None)
    }

    /// Upload a CPU-compiled section to the GPU. Must run on the render
    /// thread; the compile itself happened off-thread. Mirrors MC's
    /// `SectionBufferSenderPack`/upload step.
    ///
    /// When `old` is the section's previous mesh and `queue` is provided, the
    /// existing buffer objects are re-written in place if they fit — MC keeps
    /// one VBO per `RenderSection` and re-uploads into it, avoiding GPU object
    /// churn on every recompile. Consumes `old` (its handles are moved into
    /// the replacement when reused, released otherwise).
    pub fn from_compiled(
        device: &wgpu::Device,
        queue: Option<&wgpu::Queue>,
        compiled: CompiledSection,
        old: Option<SectionMesh>,
    ) -> Self {
        let (old_opaque, old_translucent) = match old {
            Some(o) => (o.opaque, o.translucent),
            None => (None, None),
        };
        let opaque_mesh = (!compiled.opaque.indices.is_empty())
            .then(|| compiled.opaque.upload_reuse(device, queue, "section_opaque", old_opaque));
        let translucent_mesh = (!compiled.translucent.indices.is_empty()).then(|| {
            compiled
                .translucent
                .upload_reuse(device, queue, "section_translucent", old_translucent)
        });

        Self {
            opaque: opaque_mesh,
            translucent: translucent_mesh,
            aabb: compiled.aabb,
            visibility: compiled.visibility,
            dirty: false,
        }
    }

    /// True if face `a` can see face `b` through this section (occlusion query
    /// used by the section-graph BFS). Mirrors `SectionMesh.facesCanSeeEachother`.
    pub fn faces_can_see_eachother(&self, a: usize, b: usize) -> bool {
        self.visibility.visibility_between(a, b)
    }

    /// True if this section has any geometry at all.
    pub fn is_empty(&self) -> bool {
        self.opaque.is_none() && self.translucent.is_none()
    }

    /// An empty section placeholder (MC `hasOnlyAir`): no GPU buffers, no
    /// mesh job, but a fully-see-through `VisibilitySet` so the section-graph
    /// BFS stays connected through air — exactly like MC's empty
    /// `RenderSection` with an empty `CompiledSectionMesh`. The draw loop
    /// skips it (`opaque`/`translucent` are `None`).
    pub fn empty_placeholder(aabb: [f32; 6]) -> Self {
        let mut visibility = VisibilitySet::new();
        visibility.set_all(true);
        Self {
            opaque: None,
            translucent: None,
            aabb,
            visibility,
            dirty: false,
        }
    }
}

fn offset(x: i32, y: i32, z: i32, dir: FaceDirection) -> (i32, i32, i32) {
    match dir {
        FaceDirection::Down => (x, y - 1, z),
        FaceDirection::Up => (x, y + 1, z),
        FaceDirection::North => (x, y, z - 1),
        FaceDirection::South => (x, y, z + 1),
        FaceDirection::West => (x - 1, y, z),
        FaceDirection::East => (x + 1, y, z),
    }
}

/// Water block ID — rendered in the translucent pass.
const WATER_ID: u16 = 4;
/// Lava block ID — rendered in the opaque pass (but not opaque for culling).
const LAVA_ID: u16 = 28;

/// Height of a source fluid block: `amount / 9` with source amount = 8 (MC
/// `FlowingFluid.getOwnHeight`). Also `MAX_FLUID_HEIGHT` in `LiquidBlockRenderer`.
const MAX_FLUID_HEIGHT: f32 = 0.8888889;

/// Default (plains) water tint, MC `4159204` = `0x3F76E4`. Used when no
/// per-biome tint callback is provided.
const DEFAULT_WATER_COLOR: [u8; 3] = [0x3F, 0x76, 0xE4];

/// Returns true if a block is opaque for face-culling purposes.
/// Transparent blocks (water, lava, air) do not cull adjacent faces.
pub fn is_opaque(state: BlockState) -> bool {
    if state.is_air() {
        return false;
    }
    // Liquids are not solidRender — they never cull neighbor faces.
    if is_liquid(state) {
        return false;
    }
    // Cross-model plants are not solidRender — they never cull neighbor faces.
    if is_plant_block(state.block_id.0) {
        return false;
    }
    true
}

/// True for cross-model vegetation (grass/ferns/flowers/saplings), which is not
/// a solid render shape. Leaves and logs ARE opaque (full-cube solid render).
fn is_plant_block(id: u16) -> bool {
    (35..=52).contains(&id)
}

/// Classify a block as a liquid: 0 = none, 1 = water, 2 = lava.
fn liquid_kind(state: BlockState) -> u8 {
    match state.block_id.0 {
        WATER_ID => 1,
        LAVA_ID => 2,
        _ => 0,
    }
}

fn is_liquid(state: BlockState) -> bool {
    liquid_kind(state) != 0
}

/// Port of MC's legacy `isSolid` used by the liquid renderer's height lookup:
/// air and liquids are non-solid, everything else is solid.
fn is_solid_for_liquid(state: BlockState) -> bool {
    !state.is_air() && !is_liquid(state)
}

/// How a block's `tintindex` faces are colored (MC's per-block `BlockColors` registry).
#[derive(Clone, Copy)]
enum TintKind {
    Grass,
    Foliage,
    Fixed([u8; 3]),
}

/// Per-block-ID tint type (MC's per-block `BlockColors` registry).
fn tint_kind(block_id: u16) -> Option<TintKind> {
    match block_id {
        3 => Some(TintKind::Grass), // grass_block
        // Grass-type plants use the grass colormap.
        35 | 36 | 37 | 38 | 39 | 40 => Some(TintKind::Grass),
        // Leaves use the foliage colormap.
        32 | 33 | 34 => Some(TintKind::Foliage),
        _ => None,
    }
}

/// Builds a mesh for a chunk world with cross-column face culling.
pub struct ChunkMeshBuilder<'a> {
    world: &'a ChunkWorld,
    /// Resolved models for each block ID (indexed by BlockId.0 as usize).
    models: &'a [Option<BakedBlockModel>],
    /// State-aware model table (overrides `models` when set).
    state_models: Option<&'a crate::state_models::StateModelTable>,
    /// UV atlas regions: texture_path → atlas u0,v0,u1,v1
    atlas_uvs: &'a std::collections::HashMap<String, metavox_asset::texture::AtlasRegion>,
    /// Per-biome water tint lookup `(x, y, z) -> [r, g, b]`. `None` uses the
    /// default plains water color.
    water_tint: Option<&'a dyn Fn(i32, i32, i32) -> [u8; 3]>,
    grass_tint: Option<&'a dyn Fn(i32, i32, i32) -> [u8; 3]>,
    foliage_tint: Option<&'a dyn Fn(i32, i32, i32) -> [u8; 3]>,
    opaque: MeshBuilder,
    translucent: MeshBuilder,
}

/// Tint applied to faces with `tintindex: 0` (e.g. grass_block top/overlay).
/// Minecraft multiplies the grayscale texture by the biome grass color; this is a
/// fixed plains-green fallback when no per-biome callback is provided.
const GRASS_TINT: [u8; 3] = [0x91, 0xBD, 0x59];

/// Reorder a translucent builder's indices so quads draw far-to-near relative
/// to the section origin (MC `MeshData.sortQuads`). Each quad is 4 consecutive
/// vertices (`base..base+4`) referenced by 6 consecutive indices (two
/// triangles); only the index order changes, so the uploaded buffers stay as-is.
fn sort_translucent_quads(translucent: &mut MeshBuilder, origin: [i32; 3]) {
    let n_quads = translucent.indices.len() / 6;
    if n_quads < 2 {
        return;
    }
    let ox = origin[0] as f32;
    let oy = origin[1] as f32;
    let oz = origin[2] as f32;
    let dist = |q: usize| -> f32 {
        // Quad center: average of its four vertices.
        let base = translucent.indices[q * 6] as usize;
        let v = &translucent.vertices;
        let (mut cx, mut cy, mut cz) = (0.0f32, 0.0f32, 0.0f32);
        for k in 0..4usize {
            let p = &v[base + k].position;
            cx += p[0];
            cy += p[1];
            cz += p[2];
        }
        let (cx, cy, cz) = (cx * 0.25 - ox, cy * 0.25 - oy, cz * 0.25 - oz);
        cx * cx + cy * cy + cz * cz
    };
    let mut order: Vec<usize> = (0..n_quads).collect();
    order.sort_unstable_by(|&a, &b| dist(b).total_cmp(&dist(a))); // far first
    let old = translucent.indices.clone();
    for (qi, &q) in order.iter().enumerate() {
        for k in 0..6 {
            translucent.indices[qi * 6 + k] = old[q * 6 + k];
        }
    }
}

impl<'a> ChunkMeshBuilder<'a> {
    pub fn new(
        world: &'a ChunkWorld,
        models: &'a [Option<BakedBlockModel>],
        atlas_uvs: &'a std::collections::HashMap<String, metavox_asset::texture::AtlasRegion>,
    ) -> Self {
        Self {
            world,
            models,
            state_models: None,
            atlas_uvs,
            water_tint: None,
            grass_tint: None,
            foliage_tint: None,
            opaque: MeshBuilder::new(),
            translucent: MeshBuilder::new(),
        }
    }

    /// Provide a per-biome water tint lookup. Without this, water uses the
    /// default plains color.
    pub fn with_water_tint(mut self, tint: &'a dyn Fn(i32, i32, i32) -> [u8; 3]) -> Self {
        self.water_tint = Some(tint);
        self
    }

    pub fn with_grass_tint(mut self, tint: &'a dyn Fn(i32, i32, i32) -> [u8; 3]) -> Self {
        self.grass_tint = Some(tint);
        self
    }

    pub fn with_foliage_tint(mut self, tint: &'a dyn Fn(i32, i32, i32) -> [u8; 3]) -> Self {
        self.foliage_tint = Some(tint);
        self
    }

    /// Use a state-aware model table (overrides the flat model list for stateful blocks).
    pub fn with_state_models(mut self, table: &'a crate::state_models::StateModelTable) -> Self {
        self.state_models = Some(table);
        self
    }

    /// Pack the lightmap coordinate for a block position (MC UV2: block<<4 | sky<<20).
    #[inline]
    fn lightmap_at(&self, wx: i32, wy: i32, wz: i32) -> u32 {
        let (sky, block) = self.world.light_at(wx, wy, wz);
        (block as u32) << 4 | (sky as u32) << 20
    }

    /// Pack the lightmap coordinate for a block face, sampling from the adjacent
    /// block the face points into. MC reads face light from the neighbor because
    /// opaque blocks carry no internal light. Take the max of the neighbor and
    /// the block's own light so non-culled faces beside opaque blocks (and
    /// transparent blocks with a dark neighbor) don't render fully black.
    #[inline]
    fn lightmap_for_face(&self, wx: i32, wy: i32, wz: i32, dir: FaceDirection) -> u32 {
        let (nx, ny, nz) = match dir {
            FaceDirection::Down => (wx, wy - 1, wz),
            FaceDirection::Up => (wx, wy + 1, wz),
            FaceDirection::North => (wx, wy, wz - 1),
            FaceDirection::South => (wx, wy, wz + 1),
            FaceDirection::West => (wx - 1, wy, wz),
            FaceDirection::East => (wx + 1, wy, wz),
        };
        let (n_sky, n_block) = self.world.light_at(nx, ny, nz);
        let (o_sky, o_block) = self.world.light_at(wx, wy, wz);
        let sky = n_sky.max(o_sky);
        let block = n_block.max(o_block);
        (block as u32) << 4 | (sky as u32) << 20
    }

    /// Build both opaque and translucent meshes for the entire world.
    pub fn build(mut self) -> (MeshBuilder, MeshBuilder) {
        for column in self.world.columns() {
            for section in column.sections() {
                self.emit_section(section);
            }
        }
        (self.opaque, self.translucent)
    }

    /// Build the opaque and translucent meshes for a single section.
    ///
    /// Uses fresh, right-sized builders (swapped in temporarily) so each section's
    /// mesh is independently uploadable — the basis for per-section frustum culling
    /// and dirty-section rebuilds.
    pub fn build_section(&mut self, section: &ChunkSection) -> (MeshBuilder, MeshBuilder) {
        let mut opaque = MeshBuilder::with_capacity(4096 * 6, 4096 * 6);
        let mut translucent = MeshBuilder::with_capacity(4096, 4096);
        std::mem::swap(&mut self.opaque, &mut opaque);
        std::mem::swap(&mut self.translucent, &mut translucent);

        self.emit_section(section);

        std::mem::swap(&mut self.opaque, &mut opaque);
        std::mem::swap(&mut self.translucent, &mut translucent);
        // MC `MeshData.sortQuads`: translucent quads are drawn back-to-front
        // within the section (painter's order), sorted once at compile time by
        // their distance to the section origin — the camera moving never
        // changes that relative order, so no per-frame work is needed.
        sort_translucent_quads(&mut translucent, section.origin);
        (opaque, translucent)
    }

    /// Emit all visible faces of one section into the internal builders.
    /// Cross-section face culling still queries the whole world via `block_at`.
    fn emit_section(&mut self, section: &ChunkSection) {
        let origin = section.origin;
        for y in 0..16i32 {
            for z in 0..16i32 {
                for x in 0..16i32 {
                    let wx = origin[0] + x;
                    let wy = origin[1] + y;
                    let wz = origin[2] + z;

                    let block = section.get(x, y, z);
                    if block.is_air() {
                        continue;
                    }

                    // MC renders liquids through LiquidBlockRenderer, not their
                    // (element-less) block models.
                    if is_liquid(block) {
                        self.emit_liquid(wx, wy, wz);
                        continue;
                    }

                    if let Some(ref state_models) = self.state_models {
                        let models = state_models.get(block.block_id, block.state_data);
                        if models.is_empty() {
                            continue;
                        }
                        for model in models {
                            self.emit_block(wx, wy, wz, block.block_id.0, model);
                        }
                    } else {
                        let Some(model) =
                            self.models.get(block.block_id.0 as usize).and_then(|m| m.as_ref())
                        else {
                            continue;
                        };
                        self.emit_block(wx, wy, wz, block.block_id.0, model);
                    }
                }
            }
        }
    }

    fn should_cull(&self, wx: i32, wy: i32, wz: i32, dir: FaceDirection) -> bool {
        let (nx, ny, nz) = offset(wx, wy, wz, dir);
        is_opaque(self.world.block_at(nx, ny, nz))
    }

    fn emit_block(&mut self, wx: i32, wy: i32, wz: i32, block_id: u16, model: &BakedBlockModel) {
        let wxf = wx as f32;
        let wyf = wy as f32;
        let wzf = wz as f32;

        for element in &model.elements {
            let ex0 = wxf + element.from[0] / 16.0;
            let ey0 = wyf + element.from[1] / 16.0;
            let ez0 = wzf + element.from[2] / 16.0;
            let ex1 = wxf + element.to[0] / 16.0;
            let ey1 = wyf + element.to[1] / 16.0;
            let ez1 = wzf + element.to[2] / 16.0;

            for face in &element.faces {
                if let Some(cull_dir) = face.cull_dir {
                    if self.should_cull(wx, wy, wz, cull_dir) {
                        continue;
                    }
                }

                let atlas_key = model_texture_to_atlas_key(&face.texture);
                let Some(atlas_region) = self.atlas_uvs.get(&atlas_key) else {
                    continue;
                };

                let tex_u0 =
                    atlas_region.u0 + (face.uv[0] / 16.0) * (atlas_region.u1 - atlas_region.u0);
                let tex_v0 =
                    atlas_region.v0 + (face.uv[1] / 16.0) * (atlas_region.v1 - atlas_region.v0);
                let tex_u1 =
                    atlas_region.u0 + (face.uv[2] / 16.0) * (atlas_region.u1 - atlas_region.u0);
                let tex_v1 =
                    atlas_region.v0 + (face.uv[3] / 16.0) * (atlas_region.v1 - atlas_region.v0);

                let tint = if face.tintindex.is_some() {
                    match tint_kind(block_id) {
                        Some(TintKind::Grass) => {
                            Some(self.grass_tint.map(|f| f(wx, wy, wz)).unwrap_or(GRASS_TINT))
                        }
                        Some(TintKind::Foliage) => {
                            self.foliage_tint.map(|f| f(wx, wy, wz))
                        }
                        Some(TintKind::Fixed(c)) => Some(c),
                        None => Some(GRASS_TINT),
                    }
                } else {
                    None
                };

                let two_sided = matches!(tint_kind(block_id), Some(TintKind::Foliage));

                if let Some(rot) = &element.rotation {
                    self.emit_rotated_face(
                        face.direction,
                        [ex0, ey0, ez0],
                        [ex1, ey1, ez1],
                        rot,
                        [wxf, wyf, wzf],
                        [tex_u0, tex_v0],
                        [tex_u1, tex_v1],
                        tint,
                    );
                } else {
                    self.emit_face(
                        wx, wy, wz,
                        face.direction,
                        [ex0, ey0, ez0],
                        [ex1, ey1, ez1],
                        [tex_u0, tex_v0],
                        [tex_u1, tex_v1],
                        tint,
                        two_sided,
                    );
                }
            }
        }
    }

    /// Emit a face whose element is rotated (e.g. cross plant models).
    /// Vertices are rotated about the element's rotation origin; no AO is
    /// applied (plants use `ambientocclusion: false`).
    #[allow(clippy::too_many_arguments)]
    fn emit_rotated_face(
        &mut self,
        dir: FaceDirection,
        min: [f32; 3],
        max: [f32; 3],
        rot: &metavox_asset::model::BakedRotation,
        block_origin: [f32; 3],
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        tint: Option<[u8; 3]>,
    ) {
        let [x0, y0, z0] = min;
        let [x1, y1, z1] = max;
        let [u0, v0] = uv_min;
        let [u1, v1] = uv_max;

        // Axis-aligned quad corners for this face (local, pre-rotation).
        let local: [[f32; 3]; 4] = match dir {
            FaceDirection::Down => {
                [[x0, y0, z1], [x1, y0, z1], [x1, y0, z0], [x0, y0, z0]]
            }
            FaceDirection::Up => {
                [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]]
            }
            FaceDirection::North => {
                [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]]
            }
            FaceDirection::South => {
                [[x1, y0, z1], [x0, y0, z1], [x0, y1, z1], [x1, y1, z1]]
            }
            FaceDirection::West => {
                [[x0, y0, z1], [x0, y0, z0], [x0, y1, z0], [x0, y1, z1]]
            }
            FaceDirection::East => {
                [[x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0]]
            }
        };

        // Rotation origin in world space (origin is in model-local 0..16 coords).
        let ox = block_origin[0] + rot.origin[0] / 16.0;
        let oy = block_origin[1] + rot.origin[1] / 16.0;
        let oz = block_origin[2] + rot.origin[2] / 16.0;

        let theta = rot.angle.to_radians();
        let (s, c) = theta.sin_cos();

        // Rotate a vector about the element's axis (right-handed, MC convention).
        let rotate = |dx: f32, dy: f32, dz: f32| -> (f32, f32, f32) {
            match rot.axis {
                0 => (dx, dy * c - dz * s, dy * s + dz * c),
                2 => (dx * c - dy * s, dx * s + dy * c, dz),
                _ => (dx * c + dz * s, dy, -dx * s + dz * c),
            }
        };

        // MC `computeRescale`: for each axis, rotate its unit vector and scale by
        // 1/max(|components|), applied before the rotation (transform = R*S*p).
        // For a 45° cross this stretches the quad to span the full block diagonal.
        let (sx, sy, sz) = if rot.rescale {
            let factor = |ux: f32, uy: f32, uz: f32| -> f32 {
                let (rx, ry, rz) = rotate(ux, uy, uz);
                1.0 / rx.abs().max(ry.abs()).max(rz.abs())
            };
            (factor(1.0, 0.0, 0.0), factor(0.0, 1.0, 0.0), factor(0.0, 0.0, 1.0))
        } else {
            (1.0, 1.0, 1.0)
        };

        let mut verts = [[0.0f32; 3]; 4];
        for i in 0..4 {
            let [px, py, pz] = local[i];
            let (dx, dy, dz) = ((px - ox) * sx, (py - oy) * sy, (pz - oz) * sz);
            let (rx, ry, rz) = rotate(dx, dy, dz);
            verts[i] = [ox + rx, oy + ry, oz + rz];
        }

        let uvs: [[f32; 2]; 4] = match dir {
            FaceDirection::North | FaceDirection::South | FaceDirection::West | FaceDirection::East => {
                [[u0, v1], [u1, v1], [u1, v0], [u0, v0]]
            }
            _ => [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
        };

        // Flat color (no AO for plants), with optional biome tint.
        let base: u32 = 0xFF_FFFFFF;
        let color = if let Some([tr, tg, tb]) = tint {
            let r = ((0xFF * tr as u32) / 255) & 0xFF;
            let g = ((0xFF * tg as u32) / 255) & 0xFF;
            let b = ((0xFF * tb as u32) / 255) & 0xFF;
            r | (g << 8) | (b << 16) | (0xFF << 24)
        } else {
            base
        };

        // Cross models are double-sided: emit both winding orders so the quad
        // is visible from either side (MC emits explicit back faces via shade=false).
        let lightmap = self.lightmap_at(block_origin[0] as i32, block_origin[1] as i32, block_origin[2] as i32);
        let builder = &mut self.opaque;
        for &flip in &[false, true] {
            let base_idx = builder.vertices.len() as u32;
            let order: [usize; 4] = if flip { [1, 0, 3, 2] } else { [0, 1, 2, 3] };
            for i in 0..4 {
                builder.vertices.push(Vertex {
                    position: verts[order[i]],
                    texcoord: uvs[i],
                    color,
                    normal: 0,
                    lightmap,
                });
            }
            builder.indices.push(base_idx);
            builder.indices.push(base_idx + 2);
            builder.indices.push(base_idx + 1);
            builder.indices.push(base_idx);
            builder.indices.push(base_idx + 3);
            builder.indices.push(base_idx + 2);
        }
    }

    fn emit_face(
        &mut self,
        wx: i32, wy: i32, wz: i32,
        dir: FaceDirection,
        min: [f32; 3],
        max: [f32; 3],
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        tint: Option<[u8; 3]>,
        two_sided: bool,
    ) {
        let [x0, y0, z0] = min;
        let [x1, y1, z1] = max;
        let [u0, v0] = uv_min;
        let [u1, v1] = uv_max;

        let lightmap = self.lightmap_for_face(wx, wy, wz, dir);
        let builder = &mut self.opaque;
        let base = builder.vertices.len() as u32;

        let verts: [[f32; 3]; 4] = match dir {
            FaceDirection::Down => {
                [[x0, y0, z1], [x1, y0, z1], [x1, y0, z0], [x0, y0, z0]]
            }
            FaceDirection::Up => {
                [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]]
            }
            FaceDirection::North => {
                [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]]
            }
            FaceDirection::South => {
                [[x1, y0, z1], [x0, y0, z1], [x0, y1, z1], [x1, y1, z1]]
            }
            FaceDirection::West => {
                [[x0, y0, z1], [x0, y0, z0], [x0, y1, z0], [x0, y1, z1]]
            }
            FaceDirection::East => {
                [[x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0]]
            }
        };

        // Side faces place vertices 0,1 at the bottom (y0) and 2,3 at the top (y1),
        // so flip v to keep the texture upright. Top/bottom faces use the default.
        let uvs: [[f32; 2]; 4] = match dir {
            FaceDirection::North | FaceDirection::South | FaceDirection::West | FaceDirection::East => {
                [[u0, v1], [u1, v1], [u1, v0], [u0, v0]]
            }
            _ => [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
        };

        // Per-vertex AO + directional shade
        let mut colors = face_vertex_colors(self.world, wx, wy, wz, dir);
        if let Some([tr, tg, tb]) = tint {
            for c in colors.iter_mut() {
                let r = *c & 0xFF;
                let g = (*c >> 8) & 0xFF;
                let b = (*c >> 16) & 0xFF;
                let a = (*c >> 24) & 0xFF;
                let nr = (r * tr as u32) / 255;
                let ng = (g * tg as u32) / 255;
                let nb = (b * tb as u32) / 255;
                *c = nr | (ng << 8) | (nb << 16) | (a << 24);
            }
        }

        for i in 0..4 {
            builder.vertices.push(Vertex {
                position: verts[i],
                texcoord: uvs[i],
                color: colors[i],
                normal: 0,
                lightmap,
            });
        }

        let (i0, i1, i2, i3) = ao_quad_order(&colors, 0, 1, 2, 3);

        builder.indices.push(base + i0);
        builder.indices.push(base + i2);
        builder.indices.push(base + i1);
        builder.indices.push(base + i0);
        builder.indices.push(base + i3);
        builder.indices.push(base + i2);

        // Two-sided faces (MC Fancy leaves): emit the same quad with reversed
        // winding so it's visible from either side.
        if two_sided {
            builder.indices.push(base + i0);
            builder.indices.push(base + i1);
            builder.indices.push(base + i2);
            builder.indices.push(base + i0);
            builder.indices.push(base + i2);
            builder.indices.push(base + i3);
        }
    }

    /// Render a liquid block, ported 1:1 from MC `LiquidBlockRenderer.tesselate`.
    ///
    /// Liquids have no block-model geometry; MC emits a height-field surface:
    /// a (possibly sloped) top quad, a bottom quad, and four side quads, with
    /// backward-facing duplicates so the surface is visible from inside.
    fn emit_liquid(&mut self, wx: i32, wy: i32, wz: i32) {
        let block = self.world.block_at(wx, wy, wz);
        let kind = liquid_kind(block);
        let is_lava = kind == 2;
        let lightmap = self.lightmap_at(wx, wy, wz);

        // Tint: lava is white (its emissive glow comes from the lightmap, which
        // we don't model); water uses the blended biome water color.
        let tint: [u8; 3] = if is_lava {
            [255, 255, 255]
        } else {
            match &self.water_tint {
                Some(f) => f(wx, wy, wz),
                None => DEFAULT_WATER_COLOR,
            }
        };

        let still_key = if is_lava { LAVA_STILL_KEY } else { WATER_STILL_KEY };
        let flow_key = if is_lava { LAVA_FLOW_KEY } else { WATER_FLOW_KEY };
        let Some(still) = self.atlas_uvs.get(still_key).copied() else {
            return;
        };
        let Some(flow) = self.atlas_uvs.get(flow_key).copied() else {
            return;
        };

        let up = self.world.block_at(wx, wy + 1, wz);
        let down = self.world.block_at(wx, wy - 1, wz);
        let north = self.world.block_at(wx, wy, wz - 1);
        let south = self.world.block_at(wx, wy, wz + 1);
        let west = self.world.block_at(wx - 1, wy, wz);
        let east = self.world.block_at(wx + 1, wy, wz);

        // Face flags (MC `flag1..flag6`).
        let render_top = liquid_kind(up) != kind;
        let render_bottom = liquid_kind(down) != kind
            && !liquid_face_occluded(FaceDirection::Down, MAX_FLUID_HEIGHT, down);
        let render_north = liquid_kind(north) != kind;
        let render_south = liquid_kind(south) != kind;
        let render_west = liquid_kind(west) != kind;
        let render_east = liquid_kind(east) != kind;

        if !(render_top || render_bottom || render_north || render_south || render_west || render_east)
        {
            return;
        }

        let x0 = wx as f32;
        let y0 = wy as f32;
        let z0 = wz as f32;
        let x1 = x0 + 1.0;
        let z1 = z0 + 1.0;

        // Own + corner surface heights (MC f7..f11).
        let h_self = self.liquid_height(wx, wy, wz, kind);
        let (h_ne, h_nw, h_se, h_sw) = if h_self >= 1.0 {
            (1.0, 1.0, 1.0, 1.0)
        } else {
            let h_n = self.liquid_height(wx, wy, wz - 1, kind);
            let h_s = self.liquid_height(wx, wy, wz + 1, kind);
            let h_e = self.liquid_height(wx + 1, wy, wz, kind);
            let h_w = self.liquid_height(wx - 1, wy, wz, kind);
            (
                self.avg_corner_height(h_self, h_n, h_e, wx + 1, wy, wz - 1, kind), // NE (f8)
                self.avg_corner_height(h_self, h_n, h_w, wx - 1, wy, wz - 1, kind), // NW (f9)
                self.avg_corner_height(h_self, h_s, h_e, wx + 1, wy, wz + 1, kind), // SE (f10)
                self.avg_corner_height(h_self, h_s, h_w, wx - 1, wy, wz + 1, kind), // SW (f11)
            )
        };

        // Bottom edge epsilon: raised when a bottom face is present (MC f16).
        let bottom_eps = if render_bottom { 0.001 } else { 0.0 };

        // ---- Top face (MC flag1) ----
        if render_top {
            let min_corner = h_nw.min(h_sw).min(h_se).min(h_ne);
            if !liquid_face_occluded(FaceDirection::Up, min_corner, up) {
                // MC lowers each corner slightly below the true surface.
                let c_nw = h_nw - 0.001;
                let c_ne = h_ne - 0.001;
                let c_se = h_se - 0.001;
                let c_sw = h_sw - 0.001;

                let (fx, fz) = self.flow_vector(wx, wy, wz, kind);
                // UVs in MC vertex order [v0, v1, v2, v3].
                let mc_uvs: [[f32; 2]; 4] = if fx == 0.0 && fz == 0.0 {
                    // Still: full sprite.
                    [[still.u0, still.v0], [still.u0, still.v1], [still.u1, still.v1], [still.u1, still.v0]]
                } else {
                    let angle = fz.atan2(fx) - std::f32::consts::FRAC_PI_2;
                    let s = angle.sin() * 0.25;
                    let c = angle.cos() * 0.25;
                    let u = |f: f32| flow.u0 + f * (flow.u1 - flow.u0);
                    let v = |f: f32| flow.v0 + f * (flow.v1 - flow.v0);
                    [
                        [u(0.5 + (-c - s)), v(0.5 + (-c + s))],
                        [u(0.5 + (-c + s)), v(0.5 + (c + s))],
                        [u(0.5 + (c + s)), v(0.5 + (c - s))],
                        [u(0.5 + (c - s)), v(0.5 + (-c - s))],
                    ]
                };
                // Our vertex order is [MCv0, MCv3, MCv2, MCv1].
                let uvs = [mc_uvs[0], mc_uvs[3], mc_uvs[2], mc_uvs[1]];
                let verts: [[f32; 3]; 4] = [
                    [x0, y0 + c_nw, z0], // MCv0 (NW)
                    [x1, y0 + c_ne, z0], // MCv3 (NE)
                    [x1, y0 + c_se, z1], // MCv2 (SE)
                    [x0, y0 + c_sw, z1], // MCv1 (SW)
                ];
                let color = pack_tint_shade(tint, face_shade(FaceDirection::Up));
                let backward = self.should_render_backward_up_face(wx, wy, wz, kind);
                self.push_liquid_quad(&verts, &uvs, color, backward, is_lava, lightmap);
            }
        }

        // ---- Bottom face (MC flag2) ----
        if render_bottom {
            let yb = y0 + bottom_eps;
            let uvs = [
                [still.u0, still.v1],
                [still.u1, still.v1],
                [still.u1, still.v0],
                [still.u0, still.v0],
            ];
            let verts: [[f32; 3]; 4] = [
                [x0, yb, z1],
                [x1, yb, z1],
                [x1, yb, z0],
                [x0, yb, z0],
            ];
            let color = pack_tint_shade(tint, face_shade(FaceDirection::Down));
            // Bottom face has no backward duplicate in MC.
            self.push_liquid_quad(&verts, &uvs, color, false, is_lava, lightmap);
        }

        // ---- Side faces (MC NORTH, SOUTH, WEST, EAST) ----
        // For each side: (dir, neighbor, render flag, height at the "first" x/z
        // vertex, height at the "second" vertex, plane coord, axis-is-z).
        let u_left = flow.u0;
        let u_right = flow.u0 + 0.5 * (flow.u1 - flow.u0);
        let v_bottom = flow.v0 + 0.5 * (flow.v1 - flow.v0);
        let v_of = |h: f32| flow.v0 + ((1.0 - h) * 0.5) * (flow.v1 - flow.v0);

        // NORTH: plane z = z0+0.001, x0 side height = NW, x1 side height = NE.
        if render_north && !liquid_face_occluded(FaceDirection::North, h_nw.max(h_ne), north) {
            let zp = z0 + 0.001;
            let verts: [[f32; 3]; 4] = [
                [x0, y0 + bottom_eps, zp],
                [x1, y0 + bottom_eps, zp],
                [x1, y0 + h_ne, zp],
                [x0, y0 + h_nw, zp],
            ];
            let uvs = [
                [u_left, v_bottom],
                [u_right, v_bottom],
                [u_right, v_of(h_ne)],
                [u_left, v_of(h_nw)],
            ];
            let color = pack_tint_shade(tint, face_shade(FaceDirection::North));
            self.push_liquid_quad(&verts, &uvs, color, true, is_lava, lightmap);
        }

        // SOUTH: plane z = z1-0.001, x1 side height = SE, x0 side height = SW.
        if render_south && !liquid_face_occluded(FaceDirection::South, h_se.max(h_sw), south) {
            let zp = z1 - 0.001;
            let verts: [[f32; 3]; 4] = [
                [x1, y0 + bottom_eps, zp],
                [x0, y0 + bottom_eps, zp],
                [x0, y0 + h_sw, zp],
                [x1, y0 + h_se, zp],
            ];
            let uvs = [
                [u_left, v_bottom],
                [u_right, v_bottom],
                [u_right, v_of(h_sw)],
                [u_left, v_of(h_se)],
            ];
            let color = pack_tint_shade(tint, face_shade(FaceDirection::South));
            self.push_liquid_quad(&verts, &uvs, color, true, is_lava, lightmap);
        }

        // WEST: plane x = x0+0.001, z1 side height = SW, z0 side height = NW.
        if render_west && !liquid_face_occluded(FaceDirection::West, h_sw.max(h_nw), west) {
            let xp = x0 + 0.001;
            let verts: [[f32; 3]; 4] = [
                [xp, y0 + bottom_eps, z1],
                [xp, y0 + bottom_eps, z0],
                [xp, y0 + h_nw, z0],
                [xp, y0 + h_sw, z1],
            ];
            let uvs = [
                [u_left, v_bottom],
                [u_right, v_bottom],
                [u_right, v_of(h_nw)],
                [u_left, v_of(h_sw)],
            ];
            let color = pack_tint_shade(tint, face_shade(FaceDirection::West));
            self.push_liquid_quad(&verts, &uvs, color, true, is_lava, lightmap);
        }

        // EAST: plane x = x1-0.001, z0 side height = NE, z1 side height = SE.
        if render_east && !liquid_face_occluded(FaceDirection::East, h_ne.max(h_se), east) {
            let xp = x1 - 0.001;
            let verts: [[f32; 3]; 4] = [
                [xp, y0 + bottom_eps, z0],
                [xp, y0 + bottom_eps, z1],
                [xp, y0 + h_se, z1],
                [xp, y0 + h_ne, z0],
            ];
            let uvs = [
                [u_left, v_bottom],
                [u_right, v_bottom],
                [u_right, v_of(h_se)],
                [u_left, v_of(h_ne)],
            ];
            let color = pack_tint_shade(tint, face_shade(FaceDirection::East));
            self.push_liquid_quad(&verts, &uvs, color, true, is_lava, lightmap);
        }
    }

    /// Surface height of a cell for the liquid height field (MC `getHeight`).
    /// Same fluid → 1.0 if the same fluid continues above, else the source
    /// height (8/9); otherwise -1.0 for solid, 0.0 for non-solid.
    fn liquid_height(&self, wx: i32, wy: i32, wz: i32, kind: u8) -> f32 {
        let block = self.world.block_at(wx, wy, wz);
        if liquid_kind(block) == kind {
            // MC `FluidState.getOwnHeight`: 1.0 for a SOURCE, amount/9 for
            // flowing levels. The engine has no fluid level property — every
            // cell behaves as a source, so the surface is flat at 1.0 like
            // MC's standing water (oceans, lakes). The old two-tier surface
            // (1.0 over water, 8/9 over air) created a 1.0-vs-0.888 step
            // line across otherwise-uniform water: the vertical step face
            // between same-fluid neighbors is never emitted, so the step
            // showed the dark underwater interior as a horizontal black
            // line.
            1.0
        } else if is_solid_for_liquid(block) {
            -1.0
        } else {
            0.0
        }
    }

    /// Weighted corner average (MC `calculateAverageHeight`).
    fn avg_corner_height(
        &self,
        h_self: f32,
        h_side_a: f32,
        h_side_b: f32,
        diag_x: i32,
        diag_y: i32,
        diag_z: i32,
        kind: u8,
    ) -> f32 {
        if h_side_b < 1.0 && h_side_a < 1.0 {
            let mut sum = 0.0f32;
            let mut weight = 0.0f32;
            if h_side_b > 0.0 || h_side_a > 0.0 {
                let h_diag = self.liquid_height(diag_x, diag_y, diag_z, kind);
                if h_diag >= 1.0 {
                    return 1.0;
                }
                // MC `calculateAverageHeight`: the diagonal contributes only
                // when it has height — a 0.0 (air/non-solid) diagonal must
                // NOT dilute the corner, or water edges sag into a visible
                // dark step line against neighboring full cells.
                if h_diag > 0.0 {
                    add_weighted_height(&mut sum, &mut weight, h_diag);
                }
            }
            add_weighted_height(&mut sum, &mut weight, h_self);
            add_weighted_height(&mut sum, &mut weight, h_side_b);
            add_weighted_height(&mut sum, &mut weight, h_side_a);
            sum / weight
        } else {
            1.0
        }
    }

    /// Horizontal flow direction (MC `FlowingFluid.getFlow`), normalized.
    /// Returns (0, 0) for a flat source surface → still texture.
    fn flow_vector(&self, wx: i32, wy: i32, wz: i32, kind: u8) -> (f32, f32) {
        let own_h = MAX_FLUID_HEIGHT;
        let mut dx = 0.0f32;
        let mut dz = 0.0f32;
        // Direction.Plane.HORIZONTAL order: NORTH, SOUTH, WEST, EAST.
        for (step_x, step_z) in [(0i32, -1i32), (0, 1), (-1, 0), (1, 0)] {
            let nx = wx + step_x;
            let nz = wz + step_z;
            let n = self.world.block_at(nx, wy, nz);
            let nkind = liquid_kind(n);
            // affectsFlow: empty or same fluid.
            if nkind != 0 && nkind != kind {
                continue;
            }
            let mut f = if nkind == kind { MAX_FLUID_HEIGHT } else { 0.0 };
            let mut f1 = 0.0f32;
            if f == 0.0 {
                // Empty fluid neighbor: only pulls flow if it doesn't block
                // motion and there's fluid below it.
                if !is_solid_for_liquid(n) {
                    let below = self.world.block_at(nx, wy - 1, nz);
                    let bkind = liquid_kind(below);
                    if bkind == 0 || bkind == kind {
                        f = if bkind == kind { MAX_FLUID_HEIGHT } else { 0.0 };
                        if f > 0.0 {
                            f1 = own_h - (f - MAX_FLUID_HEIGHT);
                        }
                    }
                }
            } else if f > 0.0 {
                f1 = own_h - f;
            }
            if f1 != 0.0 {
                dx += step_x as f32 * f1;
                dz += step_z as f32 * f1;
            }
        }
        let len = (dx * dx + dz * dz).sqrt();
        if len < 1e-4 {
            (0.0, 0.0)
        } else {
            (dx / len, dz / len)
        }
    }

    /// MC `shouldRenderBackwardUpFace`: true if any cell in the 3×3 around the
    /// block above is neither solidRender nor the same fluid.
    /// MC `FluidState.shouldRenderBackwardUpFace` (FluidState.java):
    /// `isSource() || (!isEmpty() && above.isSame(type))`. The engine's
    /// water has no level property — every cell behaves as a source
    /// (`getOwnHeight` = 8/9), so the backward face is always emitted like
    /// MC's `isSource()` arm.
    fn should_render_backward_up_face(&self, _wx: i32, _wy: i32, _wz: i32, _kind: u8) -> bool {
        true
    }

    /// Push a liquid quad. Vertices are laid out like the corresponding solid
    /// face, so the front winding matches the solid path; `backward` adds the
    /// reversed-winding duplicate MC emits for viewing from inside the liquid.
    fn push_liquid_quad(
        &mut self,
        verts: &[[f32; 3]; 4],
        uvs: &[[f32; 2]; 4],
        color: u32,
        backward: bool,
        is_lava: bool,
        lightmap: u32,
    ) {
        let builder = if is_lava { &mut self.opaque } else { &mut self.translucent };
        let base = builder.vertices.len() as u32;
        for i in 0..4 {
            builder.vertices.push(Vertex {
                position: verts[i],
                texcoord: uvs[i],
                color,
                normal: 0,
                lightmap,
            });
        }
        // Front face (same winding class as solid faces).
        builder.indices.push(base);
        builder.indices.push(base + 2);
        builder.indices.push(base + 1);
        builder.indices.push(base);
        builder.indices.push(base + 3);
        builder.indices.push(base + 2);
        if backward {
            builder.indices.push(base);
            builder.indices.push(base + 1);
            builder.indices.push(base + 2);
            builder.indices.push(base);
            builder.indices.push(base + 2);
            builder.indices.push(base + 3);
        }
    }
}

/// Liquid atlas texture keys.
const WATER_STILL_KEY: &str = "textures/block/water_still.png";
const WATER_FLOW_KEY: &str = "textures/block/water_flow.png";
const LAVA_STILL_KEY: &str = "textures/block/lava_still.png";
const LAVA_FLOW_KEY: &str = "textures/block/lava_flow.png";

/// MC `isFaceOccludedByState` for our full-cube-only block set: a neighbor
/// occludes if it's a full cube, with the UP special case (only when the fluid
/// surface reaches the full height).
fn liquid_face_occluded(dir: FaceDirection, h: f32, neighbor: BlockState) -> bool {
    if !is_opaque(neighbor) {
        return false;
    }
    match dir {
        FaceDirection::Up => h == 1.0,
        _ => true,
    }
}

/// MC `addWeightedHeight`: heights ≥ 0.8 are weighted ×10, ≥ 0 ×1, negative
/// heights contribute nothing.
fn add_weighted_height(sum: &mut f32, weight: &mut f32, h: f32) {
    if h >= 0.8 {
        *sum += h * 10.0;
        *weight += 10.0;
    } else if h >= 0.0 {
        *sum += h;
        *weight += 1.0;
    }
}

/// Pack a tint × directional-shade into a vertex color (alpha 255; liquid
/// translucency comes from the texture alpha, not the vertex).
fn pack_tint_shade(tint: [u8; 3], shade: f32) -> u32 {
    let r = (tint[0] as f32 * shade) as u8;
    let g = (tint[1] as f32 * shade) as u8;
    let b = (tint[2] as f32 * shade) as u8;
    u32::from_le_bytes([r, g, b, 255])
}

/// Compute per-vertex packed color (AO × directional shade) for a face.
fn face_vertex_colors(world: &ChunkWorld, wx: i32, wy: i32, wz: i32, dir: FaceDirection) -> [u32; 4] {
    let shade = face_shade(dir);
    let mut colors = [0u32; 4];
    for vi in 0..4 {
        let ao = vertex_ao(world, wx, wy, wz, dir, vi);
        let brightness = (shade * ao).clamp(0.0, 1.0);
        let b = (brightness * 255.0) as u8;
        colors[vi] = u32::from_le_bytes([b, b, b, 255]);
    }
    colors
}

/// Directional face shade (Minecraft constants).
fn face_shade(dir: FaceDirection) -> f32 {
    match dir {
        FaceDirection::Down => 0.5,
        FaceDirection::Up => 1.0,
        FaceDirection::North | FaceDirection::South => 0.8,
        FaceDirection::West | FaceDirection::East => 0.6,
    }
}

/// AO brightness levels for 0..3 occluding neighbors.
const AO_LEVELS: [f32; 4] = [1.0, 0.8, 0.6, 0.4];

/// Compute AO for a single vertex of a face.
fn vertex_ao(world: &ChunkWorld, wx: i32, wy: i32, wz: i32, dir: FaceDirection, vertex: usize) -> f32 {
    let (s1, s2, c) = ao_offsets(dir, vertex);
    let side1 = is_opaque(world.block_at(wx + s1[0], wy + s1[1], wz + s1[2]));
    let side2 = is_opaque(world.block_at(wx + s2[0], wy + s2[1], wz + s2[2]));
    let corner = is_opaque(world.block_at(wx + c[0], wy + c[1], wz + c[2]));
    let level = if side1 && side2 { 3 } else {
        (side1 as u8 + side2 as u8 + corner as u8) as usize
    };
    AO_LEVELS[level]
}

/// Returns (side1, side2, corner) block offsets for a given face+vertex.
fn ao_offsets(dir: FaceDirection, vertex: usize) -> ([i32; 3], [i32; 3], [i32; 3]) {
    match (dir, vertex) {
        // UP (y+1): vertices at (x0,z0),(x1,z0),(x1,z1),(x0,z1)
        (FaceDirection::Up, 0) => ([-1, 1, 0], [0, 1, -1], [-1, 1, -1]),
        (FaceDirection::Up, 1) => ([1, 1, 0], [0, 1, -1], [1, 1, -1]),
        (FaceDirection::Up, 2) => ([1, 1, 0], [0, 1, 1], [1, 1, 1]),
        (FaceDirection::Up, 3) => ([-1, 1, 0], [0, 1, 1], [-1, 1, 1]),
        // DOWN (y-1): vertices at (x0,z1),(x1,z1),(x1,z0),(x0,z0)
        (FaceDirection::Down, 0) => ([-1, -1, 0], [0, -1, 1], [-1, -1, 1]),
        (FaceDirection::Down, 1) => ([1, -1, 0], [0, -1, 1], [1, -1, 1]),
        (FaceDirection::Down, 2) => ([1, -1, 0], [0, -1, -1], [1, -1, -1]),
        (FaceDirection::Down, 3) => ([-1, -1, 0], [0, -1, -1], [-1, -1, -1]),
        // NORTH (z-1): vertices at (x0,y0),(x1,y0),(x1,y1),(x0,y1)
        (FaceDirection::North, 0) => ([-1, 0, -1], [0, -1, -1], [-1, -1, -1]),
        (FaceDirection::North, 1) => ([1, 0, -1], [0, -1, -1], [1, -1, -1]),
        (FaceDirection::North, 2) => ([1, 0, -1], [0, 1, -1], [1, 1, -1]),
        (FaceDirection::North, 3) => ([-1, 0, -1], [0, 1, -1], [-1, 1, -1]),
        // SOUTH (z+1): vertices at (x1,y0),(x0,y0),(x0,y1),(x1,y1)
        (FaceDirection::South, 0) => ([1, 0, 1], [0, -1, 1], [1, -1, 1]),
        (FaceDirection::South, 1) => ([-1, 0, 1], [0, -1, 1], [-1, -1, 1]),
        (FaceDirection::South, 2) => ([-1, 0, 1], [0, 1, 1], [-1, 1, 1]),
        (FaceDirection::South, 3) => ([1, 0, 1], [0, 1, 1], [1, 1, 1]),
        // WEST (x-1): vertices at (z1,y0),(z0,y0),(z0,y1),(z1,y1)
        (FaceDirection::West, 0) => ([-1, 0, 1], [-1, -1, 0], [-1, -1, 1]),
        (FaceDirection::West, 1) => ([-1, 0, -1], [-1, -1, 0], [-1, -1, -1]),
        (FaceDirection::West, 2) => ([-1, 0, -1], [-1, 1, 0], [-1, 1, -1]),
        (FaceDirection::West, 3) => ([-1, 0, 1], [-1, 1, 0], [-1, 1, 1]),
        // EAST (x+1): vertices at (z0,y0),(z1,y0),(z1,y1),(z0,y1)
        (FaceDirection::East, 0) => ([1, 0, -1], [1, -1, 0], [1, -1, -1]),
        (FaceDirection::East, 1) => ([1, 0, 1], [1, -1, 0], [1, -1, 1]),
        (FaceDirection::East, 2) => ([1, 0, 1], [1, 1, 0], [1, 1, 1]),
        (FaceDirection::East, 3) => ([1, 0, -1], [1, 1, 0], [1, 1, -1]),
        _ => unreachable!(),
    }
}

/// Determine quad triangle flip based on AO values to avoid lighting artifacts.
/// Returns vertex indices for two triangles.
fn ao_quad_order(colors: &[u32; 4], i0: u32, i1: u32, i2: u32, i3: u32) -> (u32, u32, u32, u32) {
    // Extract brightness from packed color (low byte = R = brightness).
    let b0 = (colors[0] & 0xFF) as i32;
    let b1 = (colors[1] & 0xFF) as i32;
    let b2 = (colors[2] & 0xFF) as i32;
    let b3 = (colors[3] & 0xFF) as i32;
    // Flip if the diagonal sum favors the other triangulation.
    if b0 + b2 > b1 + b3 {
        (i0, i1, i2, i3)
    } else {
        (i1, i2, i3, i0)
    }
}

/// Convert a model texture reference (e.g. "minecraft:block/stone")
/// to an atlas key (e.g. "textures/block/stone.png").
fn model_texture_to_atlas_key(texture: &str) -> String {
    let path = texture
        .strip_prefix("minecraft:")
        .unwrap_or(texture);
    format!("textures/{}.png", path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_asset::model::{BakedElement, BakedFace};
    use metavox_asset::texture::AtlasRegion;
    use metavox_core::block::BlockId;

    fn cube_model(tex: &str) -> BakedBlockModel {
        let faces = [
            FaceDirection::Down,
            FaceDirection::Up,
            FaceDirection::North,
            FaceDirection::South,
            FaceDirection::West,
            FaceDirection::East,
        ]
        .into_iter()
        .map(|dir| BakedFace {
            direction: dir,
            texture: tex.to_string(),
            uv: [0.0, 0.0, 16.0, 16.0],
            cull_dir: Some(dir),
            rotation: 0,
            tintindex: None,
        })
        .collect();
        BakedBlockModel {
            elements: vec![BakedElement {
                from: [0.0; 3],
                to: [16.0; 3],
                faces,
                rotation: None,
            }],
            has_tint: false,
        }
    }

    /// 3×3 columns × 2 sections of deterministic terrain: stone below a
    /// varying height, water above it up to y=24, air on top, plus scattered
    /// floating stone blocks to exercise AO corners.
    fn test_world() -> ChunkWorld {
        let mut columns = Vec::new();
        for cz in 0..3i32 {
            for cx in 0..3i32 {
                let mut sections = Vec::new();
                for sy in 0..2i32 {
                    let mut blocks = [BlockState::AIR; 4096];
                    for y in 0..16i32 {
                        for z in 0..16i32 {
                            for x in 0..16i32 {
                                let wx = cx * 16 + x;
                                let wz = cz * 16 + z;
                                let wy = sy * 16 + y;
                                let h = 18 + (wx * 3 + wz * 5 + wx * wz).rem_euclid(10);
                                // Far corner column is a lava pool instead of water.
                                let fluid_id = if cx == 2 && cz == 2 { 28 } else { 4 };
                                let state = if wy < h {
                                    BlockState { block_id: BlockId(1), state_data: 0 }
                                } else if wy < 24 {
                                    BlockState { block_id: BlockId(fluid_id), state_data: 0 }
                                } else if (wx * 7 + wz * 11).rem_euclid(23) == 0 && wy == h + 3 {
                                    BlockState { block_id: BlockId(1), state_data: 0 }
                                } else {
                                    BlockState::AIR
                                };
                                blocks[(x + z * 16 + y * 256) as usize] = state;
                            }
                        }
                    }
                    sections.push(ChunkSection {
                        blocks,
                        origin: [cx * 16, sy * 16, cz * 16],
                        sky_light: DataLayer::new(0),
                        block_light: DataLayer::new(0),
                    });
                }
                columns.push(ChunkColumn::new(sections, cx, cz));
            }
        }
        ChunkWorld::new(columns)
    }

    /// The off-thread path (compile against a 3×3×3 snapshot world) must
    /// produce byte-identical geometry to the current main-thread path
    /// (compile against the full world), for every section including edge
    /// sections whose neighbors fall outside the loaded area.
    #[test]
    fn snapshot_compile_matches_full_world_compile() {
        let world = test_world();
        let models: Vec<Option<BakedBlockModel>> = vec![
            None,
            Some(cube_model("minecraft:block/stone")),
            None,
            None,
            Some(cube_model("minecraft:block/water")),
        ];
        let mut atlas_uvs = HashMap::new();
        atlas_uvs.insert(
            "textures/block/stone.png".to_string(),
            AtlasRegion { u0: 0.0, v0: 0.0, u1: 0.5, v1: 0.5 },
        );
        atlas_uvs.insert(
            "textures/block/water.png".to_string(),
            AtlasRegion { u0: 0.5, v0: 0.0, u1: 1.0, v1: 0.5 },
        );
        // Liquid sprites used by the LiquidBlockRenderer path.
        atlas_uvs.insert(
            WATER_STILL_KEY.to_string(),
            AtlasRegion { u0: 0.0, v0: 0.5, u1: 0.25, v1: 0.75 },
        );
        atlas_uvs.insert(
            WATER_FLOW_KEY.to_string(),
            AtlasRegion { u0: 0.25, v0: 0.5, u1: 0.5, v1: 0.75 },
        );
        atlas_uvs.insert(
            LAVA_STILL_KEY.to_string(),
            AtlasRegion { u0: 0.5, v0: 0.5, u1: 0.75, v1: 0.75 },
        );
        atlas_uvs.insert(
            LAVA_FLOW_KEY.to_string(),
            AtlasRegion { u0: 0.75, v0: 0.5, u1: 1.0, v1: 0.75 },
        );

        let mut checked = 0usize;
        for sz in 0..3i32 {
            for sx in 0..3i32 {
                for sy in 0..2i32 {
                    let section = world
                        .get_column(sx, sz)
                        .unwrap()
                        .sections()
                        .iter()
                        .find(|s| s.origin[1] == sy * 16)
                        .unwrap()
                        .clone();

                    // Reference: compile against the full world (current main-thread path).
                    let mut full_builder = ChunkMeshBuilder::new(&world, &models, &atlas_uvs);
                    let reference = compile_section_cpu(&mut full_builder, &section);

                    // Worker path: compile against a standalone 3×3×3 snapshot.
                    let snap = snapshot_neighborhood(&world, sx, sy, sz);
                    let snap_section = snap
                        .get_column(sx, sz)
                        .unwrap()
                        .sections()
                        .iter()
                        .find(|s| s.origin[1] == sy * 16)
                        .unwrap()
                        .clone();
                    let mut snap_builder = ChunkMeshBuilder::new(&snap, &models, &atlas_uvs);
                    let compiled = compile_section_cpu(&mut snap_builder, &snap_section);

                    let pos = format!("section ({}, {}, {})", sx, sy, sz);
                    assert_eq!(
                        bytemuck::cast_slice::<Vertex, u8>(&reference.opaque.vertices),
                        bytemuck::cast_slice::<Vertex, u8>(&compiled.opaque.vertices),
                        "opaque vertices differ at {pos}"
                    );
                    assert_eq!(
                        reference.opaque.indices, compiled.opaque.indices,
                        "opaque indices differ at {pos}"
                    );
                    assert_eq!(
                        bytemuck::cast_slice::<Vertex, u8>(&reference.translucent.vertices),
                        bytemuck::cast_slice::<Vertex, u8>(&compiled.translucent.vertices),
                        "translucent vertices differ at {pos}"
                    );
                    assert_eq!(
                        reference.translucent.indices, compiled.translucent.indices,
                        "translucent indices differ at {pos}"
                    );
                    assert_eq!(reference.aabb, compiled.aabb, "aabb differs at {pos}");
                    for a in 0..6usize {
                        for b in 0..6usize {
                            assert_eq!(
                                reference.visibility.visibility_between(a, b),
                                compiled.visibility.visibility_between(a, b),
                                "visibility ({a},{b}) differs at {pos}"
                            );
                        }
                    }
                    checked += 1;
                }
            }
        }
        assert_eq!(checked, 18);
    }

    /// Build a single-column world (one 16×16×16 section at the origin) from a
    /// placement function, with liquid atlas regions registered.
    fn liquid_test_world<F>(mut place: F) -> ChunkWorld
    where
        F: FnMut(i32, i32, i32) -> BlockState,
    {
        let mut blocks = [BlockState::AIR; 4096];
        for y in 0..16i32 {
            for z in 0..16i32 {
                for x in 0..16i32 {
                    blocks[(x + z * 16 + y * 256) as usize] = place(x, y, z);
                }
            }
        }
        let section = ChunkSection {
            blocks,
            origin: [0, 0, 0],
            sky_light: DataLayer::new(0),
            block_light: DataLayer::new(0),
        };
        ChunkWorld::new(vec![ChunkColumn::new(vec![section], 0, 0)])
    }

    fn liquid_atlas() -> HashMap<String, AtlasRegion> {
        let mut m = HashMap::new();
        m.insert(
            WATER_STILL_KEY.to_string(),
            AtlasRegion { u0: 0.0, v0: 0.0, u1: 0.25, v1: 0.25 },
        );
        m.insert(
            WATER_FLOW_KEY.to_string(),
            AtlasRegion { u0: 0.25, v0: 0.0, u1: 0.5, v1: 0.25 },
        );
        m.insert(
            LAVA_STILL_KEY.to_string(),
            AtlasRegion { u0: 0.5, v0: 0.0, u1: 0.75, v1: 0.25 },
        );
        m.insert(
            LAVA_FLOW_KEY.to_string(),
            AtlasRegion { u0: 0.75, v0: 0.0, u1: 1.0, v1: 0.25 },
        );
        m
    }

    fn stone() -> BlockState {
        BlockState { block_id: BlockId(1), state_data: 0 }
    }
    fn water() -> BlockState {
        BlockState { block_id: BlockId(4), state_data: 0 }
    }
    fn lava() -> BlockState {
        BlockState { block_id: BlockId(28), state_data: 0 }
    }

    /// An isolated water block (stone below, air on all sides and above) emits
    /// exactly a top face + 4 side faces (no bottom — occluded by stone), each
    /// with a backward duplicate, all in the translucent builder.
    #[test]
    fn isolated_water_block_faces() {
        let world = liquid_test_world(|x, y, z| {
            if y == 0 {
                stone()
            } else if (x, y, z) == (8, 1, 8) {
                water()
            } else {
                BlockState::AIR
            }
        });
        let models: Vec<Option<BakedBlockModel>> =
            vec![None, Some(cube_model("minecraft:block/stone"))];
        let mut atlas = liquid_atlas();
        atlas.insert(
            "textures/block/stone.png".to_string(),
            AtlasRegion { u0: 0.0, v0: 0.25, u1: 0.25, v1: 0.5 },
        );

        let mut builder = ChunkMeshBuilder::new(&world, &models, &atlas);
        let section = world.get_column(0, 0).unwrap().sections()[0].clone();
        let compiled = compile_section_cpu(&mut builder, &section);

        // 5 quads (top + 4 sides), 4 vertices each.
        assert_eq!(compiled.translucent.vertices.len(), 20);
        // 5 quads × (6 front + 6 backward) indices.
        assert_eq!(compiled.translucent.indices.len(), 60);

        // The surface sits at the source height 1.0 (MC `FluidState
        // .getOwnHeight` for a source — the engine has no fluid levels, so
        // every cell is a source), minus the 0.001 corner droop, above the
        // floor.
        let max_y = compiled
            .translucent
            .vertices
            .iter()
            .map(|v| v.position[1])
            .fold(f32::MIN, f32::max);
        // Side-face top edges sit at the full corner height (2.0 — MC does
        // not droop the side tops); the top face itself is 0.001 below.
        assert!(max_y >= 1.99 && max_y <= 2.0, "water surface max_y = {max_y}");

        // Stone floor below the water must NOT be culled (water is not opaque):
        // the opaque builder contains the stone top face at y = 1 within the
        // water's footprint.
        let stone_top_under_water = compiled.opaque.vertices.iter().any(|v| {
            (v.position[1] - 1.0).abs() < 1e-4
                && v.position[0] >= 8.0
                && v.position[0] <= 9.0
                && v.position[2] >= 8.0
                && v.position[2] <= 9.0
        });
        assert!(stone_top_under_water, "stone top face below water was culled");
    }

    /// Water with air below emits a bottom face (no backward duplicate for it).
    #[test]
    fn water_bottom_face_when_air_below() {
        let world = liquid_test_world(|x, y, z| {
            if y == 0 {
                stone()
            } else if (x, y, z) == (8, 2, 8) {
                water() // air at (8,1,8) below it
            } else {
                BlockState::AIR
            }
        });
        let models: Vec<Option<BakedBlockModel>> =
            vec![None, Some(cube_model("minecraft:block/stone"))];
        let atlas = liquid_atlas();

        let mut builder = ChunkMeshBuilder::new(&world, &models, &atlas);
        let section = world.get_column(0, 0).unwrap().sections()[0].clone();
        let compiled = compile_section_cpu(&mut builder, &section);

        // 6 quads (top + bottom + 4 sides) × 4 vertices.
        assert_eq!(compiled.translucent.vertices.len(), 24);
        // Top (12) + bottom (6, no backward) + 4 sides (48).
        assert_eq!(compiled.translucent.indices.len(), 66);
    }

    /// Lava renders through the same liquid path but into the opaque builder
    /// with a white tint (no biome tint).
    #[test]
    fn lava_routes_to_opaque_builder() {
        let world = liquid_test_world(|x, y, z| {
            if y == 0 {
                stone()
            } else if (x, y, z) == (8, 1, 8) {
                lava()
            } else {
                BlockState::AIR
            }
        });
        let models: Vec<Option<BakedBlockModel>> =
            vec![None, Some(cube_model("minecraft:block/stone"))];
        let mut atlas = liquid_atlas();
        atlas.insert(
            "textures/block/stone.png".to_string(),
            AtlasRegion { u0: 0.0, v0: 0.25, u1: 0.25, v1: 0.5 },
        );

        let mut builder = ChunkMeshBuilder::new(&world, &models, &atlas);
        let section = world.get_column(0, 0).unwrap().sections()[0].clone();
        let compiled = compile_section_cpu(&mut builder, &section);

        // Lava contributes nothing to the translucent builder.
        assert_eq!(compiled.translucent.vertices.len(), 0);
        // Lava's 5 quads land in the opaque builder (alongside the stone floor).
        // Top face is fullbright (white tint × UP shade 1.0 → 255).
        let lava_top_white = compiled.opaque.vertices.iter().any(|v| {
            v.position[1] > 1.5 && v.color & 0x00FF_FFFF == 0x00FF_FFFF
        });
        assert!(lava_top_white, "lava top face should be white/fullbright");
    }

    /// A per-biome water tint callback overrides the default plains color.
    #[test]
    fn water_tint_callback_applied() {
        let world = liquid_test_world(|x, y, z| {
            if y == 0 {
                stone()
            } else if (x, y, z) == (8, 1, 8) {
                water()
            } else {
                BlockState::AIR
            }
        });
        let models: Vec<Option<BakedBlockModel>> =
            vec![None, Some(cube_model("minecraft:block/stone"))];
        let mut atlas = liquid_atlas();
        atlas.insert(
            "textures/block/stone.png".to_string(),
            AtlasRegion { u0: 0.0, v0: 0.25, u1: 0.25, v1: 0.5 },
        );

        // Top face uses UP shade 1.0, so the tint shows through unmodified.
        let tint = |_x: i32, _y: i32, _z: i32| [0xABu8, 0xCD, 0xEF];
        let mut builder =
            ChunkMeshBuilder::new(&world, &models, &atlas).with_water_tint(&tint);
        let section = world.get_column(0, 0).unwrap().sections()[0].clone();
        let compiled = compile_section_cpu(&mut builder, &section);

        let expected = u32::from_le_bytes([0xAB, 0xCD, 0xEF, 255]);
        let has_tinted_top = compiled
            .translucent
            .vertices
            .iter()
            .any(|v| v.position[1] > 1.5 && v.color == expected);
        assert!(has_tinted_top, "expected tinted water top face");
    }

    /// Cross plant models (short grass, flowers) rotate a vertical plane 45°
    /// about Y with `rescale: true` so the quad spans the full block diagonal,
    /// and are emitted double-sided (visible from both directions).
    #[test]
    fn cross_model_rotates_and_spans_diagonal() {
        use metavox_asset::model::BakedRotation;

        let rot = BakedRotation { origin: [8.0, 8.0, 8.0], axis: 1, angle: 45.0, rescale: true };
        let cross_model = BakedBlockModel {
            elements: vec![BakedElement {
                from: [0.8, 0.0, 8.0],
                to: [15.2, 16.0, 8.0],
                faces: vec![
                    BakedFace {
                        direction: FaceDirection::North,
                        texture: "minecraft:block/short_grass".to_string(),
                        uv: [0.0, 0.0, 16.0, 16.0],
                        cull_dir: None,
                        rotation: 0,
                        tintindex: Some(0),
                    },
                    BakedFace {
                        direction: FaceDirection::South,
                        texture: "minecraft:block/short_grass".to_string(),
                        uv: [0.0, 0.0, 16.0, 16.0],
                        cull_dir: None,
                        rotation: 0,
                        tintindex: Some(0),
                    },
                ],
                rotation: Some(rot),
            }],
            has_tint: true,
        };

        // A lone plant block (id 35) at (8,1,8) — every emitted vertex is a plant vertex.
        let world = liquid_test_world(|x, y, z| {
            if x == 8 && z == 8 && y == 1 {
                BlockState { block_id: BlockId(35), state_data: 0 }
            } else {
                BlockState::AIR
            }
        });

        let models: Vec<Option<BakedBlockModel>> = {
            let mut v: Vec<Option<BakedBlockModel>> = (0..46).map(|_| None).collect();
            v[35] = Some(cross_model);
            v
        };

        let mut atlas = HashMap::new();
        atlas.insert(
            "textures/block/short_grass.png".to_string(),
            AtlasRegion { u0: 0.0, v0: 0.0, u1: 0.25, v1: 0.25 },
        );

        let mut builder = ChunkMeshBuilder::new(&world, &models, &atlas);
        let section = world.get_column(0, 0).unwrap().sections()[0].clone();
        let compiled = compile_section_cpu(&mut builder, &section);

        let verts: Vec<[f32; 3]> =
            compiled.opaque.vertices.iter().map(|v| v.position).collect();

        // 2 faces (north+south) × double-sided (2 windings) × 4 verts = 16.
        assert_eq!(verts.len(), 16, "cross element should emit 16 vertices");

        // With rescale, the rotated quad spans the full block diagonal: local
        // x/z 0.8..15.2 → world 8.05..8.95 for a block at (8,_,8).
        let min_x = verts.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        let max_x = verts.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
        let min_z = verts.iter().map(|p| p[2]).fold(f32::INFINITY, f32::min);
        let max_z = verts.iter().map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);

        assert!(min_x < 8.2, "quad should reach min-x corner, got {min_x}");
        assert!(max_x > 8.8, "quad should reach max-x corner, got {max_x}");
        assert!(min_z < 8.2, "quad should reach min-z corner, got {min_z}");
        assert!(max_z > 8.8, "quad should reach max-z corner, got {max_z}");

        // The quad is vertical: y spans the full block height 1.0..2.0.
        let min_y = verts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        let max_y = verts.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!((min_y - 1.0).abs() < 1e-4, "quad base should be at y=1, got {min_y}");
        assert!((max_y - 2.0).abs() < 1e-4, "quad top should be at y=2, got {max_y}");
    }
}
