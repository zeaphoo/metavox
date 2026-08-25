//! Shared world state — chunk data + heightmap + the 1:1 MC light engines
//! under a single lock.
//!
//! Both the render thread and the simulation thread need consistent access to
//! the world's blocks and derived heightmap. Wrapping them together in one
//! `RwLock` guarantees a consistent view: any write (block edit, column
//! add/remove) updates both atomically within the same critical section.
//!
//! Lighting mirrors `net.minecraft.world.level.lighting`: block edits call
//! `LightEngine.checkBlock` for both layers, then `runLightUpdates` drains the
//! two-phase (decrease, then increase) BFS queues; freshly loaded columns are
//! lit by `propagateLightSources`.

use metavox_core::block::BlockState;
use metavox_core::light::block_engine::BlockLightEngine;
use metavox_core::light::engine::LightWorld;
use metavox_core::light::sky_engine::SkyLightEngine;

use crate::chunk::ChunkWorld;
use crate::heightmap::HeightmapCache;

/// Chunk world + derived heightmap + MC light engines, locked together.
pub struct SharedWorld {
    pub world: ChunkWorld,
    pub heightmap: HeightmapCache,
    sky_engine: SkyLightEngine,
    block_engine: BlockLightEngine,
}

impl SharedWorld {
    pub fn new(world: ChunkWorld) -> Self {
        let mut heightmap = HeightmapCache::new();
        for col in world.columns() {
            heightmap.add_column(col);
        }
        let mut sw = Self {
            world,
            heightmap,
            sky_engine: SkyLightEngine::new(),
            block_engine: BlockLightEngine::new(),
        };
        let keys: Vec<(i32, i32)> = sw.world.columns().map(|c| (c.cx(), c.cz())).collect();
        for (cx, cz) in keys {
            sw.light_new_column(cx, cz);
        }
        sw
    }

    /// Create a world without the initial light propagation pass. Used by the
    /// disk-load path: lighting hundreds of columns inline freezes the render
    /// thread for seconds — the caller defers it to the light worker instead
    /// (MC loads pre-computed light from the save; metavox recomputes it
    /// asynchronously).
    pub fn unlit(world: ChunkWorld) -> Self {
        let mut heightmap = HeightmapCache::new();
        for col in world.columns() {
            heightmap.add_column(col);
        }
        Self {
            world,
            heightmap,
            sky_engine: SkyLightEngine::new(),
            block_engine: BlockLightEngine::new(),
        }
    }

    pub fn empty() -> Self {
        Self {
            world: ChunkWorld::empty(),
            heightmap: HeightmapCache::new(),
            sky_engine: SkyLightEngine::new(),
            block_engine: BlockLightEngine::new(),
        }
    }

    /// Set a block, incrementally update the heightmap, and re-run the MC light
    /// engines (sky sources update + `checkBlock` for both layers, then drain
    /// both BFS queues). Returns false if the position is outside all loaded
    /// sections.
    pub fn set_block(&mut self, wx: i32, wy: i32, wz: i32, state: BlockState) -> bool {
        let old = self.world.block_at(wx, wy, wz);
        if !self.world.set_block_at(wx, wy, wz, state) {
            return false;
        }
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        if let Some(col) = self.world.get_column_mut(cx, cz) {
            self.heightmap.on_block_changed(col, wx, wy, wz, state);
        }
        if old != state {
            if let Some(col) = self.world.get_column_mut(cx, cz) {
                col.update_sky_source(wx, wy, wz);
            }
            self.sky_engine.check_block(wx, wy, wz);
            self.block_engine.check_block(wx, wy, wz);
            let w = &mut self.world;
            self.sky_engine.run_light_updates(w);
            self.block_engine.run_light_updates(w);
        }
        true
    }

    /// Light a freshly loaded column (MC `propagateLightSources` for both
    /// layers, driven to completion). Computes the column's sky light sources
    /// on first use; the sky engine enables the column's light itself.
    pub fn light_new_column(&mut self, cx: i32, cz: i32) {
        let _t0 = std::time::Instant::now();
        if let Some(col) = self.world.get_column_mut(cx, cz) {
            if col.sky_sources(cx, cz).is_none() {
                col.compute_sky_sources();
            }
        }
        let _t1 = std::time::Instant::now();
        let w = &mut self.world;
        self.sky_engine.propagate_light_sources(w, cx, cz);
        let _t2 = std::time::Instant::now();
        self.sky_engine.run_light_updates(w);
        let _t3 = std::time::Instant::now();
        self.block_engine.propagate_light_sources(w, cx, cz);
        let _t4 = std::time::Instant::now();
        self.block_engine.run_light_updates(w);
        let _t5 = std::time::Instant::now();
        if std::env::var("METAVOX_LIGHT_PHASES").is_ok() {
            eprintln!(
                "[LPH] col=({cx},{cz}) sky_src={:.1} sky_prop={:.1} sky_run={:.1} blk_prop={:.1} blk_run={:.1} total={:.1}",
                (_t1 - _t0).as_secs_f64() * 1000.0,
                (_t2 - _t1).as_secs_f64() * 1000.0,
                (_t3 - _t2).as_secs_f64() * 1000.0,
                (_t4 - _t3).as_secs_f64() * 1000.0,
                (_t5 - _t4).as_secs_f64() * 1000.0,
                (_t5 - _t0).as_secs_f64() * 1000.0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_core::block::BlockId;
    use metavox_core::light::DataLayer;

    use crate::chunk::{ChunkColumn, ChunkSection};

    fn stone() -> BlockState {
        BlockState { block_id: BlockId(1), state_data: 0 }
    }
    fn lava() -> BlockState {
        BlockState { block_id: BlockId(28), state_data: 0 }
    }

    /// Build a column with two sections (world Y 0..32) from a placement
    /// function, so tests can construct arbitrary terrain cheaply.
    fn column<F>(cx: i32, cz: i32, mut place: F) -> ChunkColumn
    where
        F: FnMut(i32, i32, i32) -> BlockState,
    {
        let mut sections = Vec::new();
        for sy in 0..2i32 {
            let mut blocks = [BlockState::AIR; 4096];
            let origin = [cx * 16, sy * 16, cz * 16];
            for y in 0..16i32 {
                for z in 0..16i32 {
                    for x in 0..16i32 {
                        blocks[(x + z * 16 + y * 256) as usize] =
                            place(origin[0] + x, origin[1] + y, origin[2] + z);
                    }
                }
            }
            sections.push(ChunkSection {
                blocks,
                origin,
                sky_light: DataLayer::new(0),
                block_light: DataLayer::new(0),
            });
        }
        ChunkColumn::new(sections, cx, cz)
    }

    /// A column with a flat stone floor: stone below `floor_y`, air at and
    /// above it. The surface air cell sits at `floor_y`.
    fn flat_floor_at(cx: i32, cz: i32, floor_y: i32) -> ChunkColumn {
        column(cx, cz, |_x, y, _z| {
            if y < floor_y {
                stone()
            } else {
                BlockState::AIR
            }
        })
    }

    fn flat_floor(floor_y: i32) -> ChunkColumn {
        flat_floor_at(0, 0, floor_y)
    }

    /// `SharedWorld::new` runs the MC sky engine's `propagateLightSources`:
    /// air above the surface reads 15, opaque cells stay dark.
    #[test]
    fn new_world_lights_sky_above_floor() {
        let sw = SharedWorld::new(ChunkWorld::new(vec![flat_floor(8)]));
        assert_eq!(sw.world.sky_light_at(5, 20, 5), 15);
        assert_eq!(sw.world.sky_light_at(8, 8, 8), 15); // first air above floor
        assert_eq!(sw.world.sky_light_at(8, 7, 8), 0); // opaque stone is dark
        assert_eq!(sw.world.sky_light_at(0, 0, 0), 0);
    }

    /// The original bug: after mining, the newly exposed face sampled a stale
    /// dark cell. With the engine, the vacated cell becomes a sky source (15)
    /// while the stone below stays dark — so `lightmap_for_face` reads 15.
    #[test]
    fn mining_surface_block_lights_exposed_cell() {
        let mut sw = SharedWorld::new(ChunkWorld::new(vec![flat_floor(8)]));
        assert_eq!(sw.world.sky_light_at(8, 7, 8), 0); // surface stone pre-mining

        assert!(sw.set_block(8, 7, 8, BlockState::AIR));
        assert_eq!(sw.world.sky_light_at(8, 7, 8), 15); // vacated cell = sky source
        assert_eq!(sw.world.sky_light_at(8, 6, 8), 0); // stone below stays dark
        assert_eq!(sw.world.sky_light_at(8, 8, 8), 15); // air above unchanged
    }

    /// Placing an opaque block darkens the cell itself; the sky above is
    /// untouched and the region below stays lit via bend-around light.
    #[test]
    fn placing_opaque_block_casts_shadow() {
        let mut sw = SharedWorld::new(ChunkWorld::new(vec![flat_floor(8)]));
        assert_eq!(sw.world.sky_light_at(8, 12, 8), 15);

        assert!(sw.set_block(8, 12, 8, stone()));
        assert_eq!(sw.world.sky_light_at(8, 12, 8), 0); // the block itself
        assert_eq!(sw.world.sky_light_at(8, 13, 8), 15); // sky above unchanged
        assert!(sw.world.sky_light_at(8, 11, 8) >= 10); // shadow not pitch black

        // Removing it restores full sky light in the cell.
        assert!(sw.set_block(8, 12, 8, BlockState::AIR));
        assert_eq!(sw.world.sky_light_at(8, 12, 8), 15);
    }

    /// Block light: placing lava seeds the emitter and the two-phase BFS
    /// spreads it with per-block opacity attenuation.
    #[test]
    fn lava_emits_block_light_after_place() {
        let mut sw = SharedWorld::new(ChunkWorld::new(vec![flat_floor(8)]));
        assert!(sw.set_block(8, 9, 8, lava()));
        assert_eq!(sw.world.block_light_at(8, 9, 8), 15);
        assert_eq!(sw.world.block_light_at(9, 9, 8), 14);
        assert_eq!(sw.world.block_light_at(10, 9, 8), 13);
    }

    /// The engine propagates across column boundaries through `has_section`
    /// on the whole world, unlike the old single-column approximation.
    #[test]
    fn block_light_crosses_column_border() {
        let world = ChunkWorld::new(vec![
            flat_floor_at(0, 0, 8),
            flat_floor_at(1, 0, 8),
        ]);
        let mut sw = SharedWorld::new(world);
        assert!(sw.set_block(15, 9, 8, lava())); // east edge of column (0,0)
        assert_eq!(sw.world.block_light_at(15, 9, 8), 15);
        assert_eq!(sw.world.block_light_at(16, 9, 8), 14); // column (1,0)
        assert_eq!(sw.world.block_light_at(17, 9, 8), 13);
    }

    /// Lighting a new column after the world exists matches the load path used
    /// by streaming (`light_new_column` after `add_column`).
    #[test]
    fn light_new_column_after_streaming_add() {
        let mut sw = SharedWorld::empty();
        sw.world.add_column(flat_floor_at(0, 0, 8));
        sw.light_new_column(0, 0);
        assert_eq!(sw.world.sky_light_at(8, 8, 8), 15);
        assert_eq!(sw.world.sky_light_at(8, 7, 8), 0);
    }
}
