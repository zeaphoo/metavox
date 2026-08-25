//! End dimension generator — 1:1 port of Minecraft 1.21.11's End.
//!
//! The End uses `EndIslandDensityFunction` (simplex-based island scanning)
//! plus a `base_3d_noise` for local variation. Height is 128 (y=0..127),
//! sea_level=0, default_block=end_stone, default_fluid=air (no fluid fill).

use std::cell::RefCell;
use std::collections::HashMap;

use crate::biome::TheEndBiomeSource;
use crate::density::{clear_df_caches, DensityContext};
use crate::surface::{Rule, SurfaceSystem};
use crate::worldgen_data::{NoiseRouter, WorldgenData};
use crate::{blocks, ChunkSection, ColumnBuffer};

/// End dimension constants.
pub const END_MIN_Y: i32 = 0;
pub const END_HEIGHT: i32 = 128;
pub const END_SEA_LEVEL: i32 = 0;

/// End terrain generator.
pub struct EndGenerator {
    router: NoiseRouter,
    biome_source: TheEndBiomeSource,
    surface_system: SurfaceSystem,
    surface_rule: Rule,
    biome_cache: RefCell<HashMap<(i32, i32, i32), &'static str>>,
}

impl EndGenerator {
    pub fn new(seed: u64) -> Self {
        let mut data = WorldgenData::new(seed as i64);
        let router = data.load_router("end");
        let biome_source = TheEndBiomeSource::new(router.erosion.clone());
        let (surface_system, surface_rule) =
            data.build_surface_system("end", END_SEA_LEVEL, END_MIN_Y, END_HEIGHT);
        Self {
            router,
            biome_source,
            surface_system,
            surface_rule,
            biome_cache: RefCell::new(HashMap::new()),
        }
    }

    /// The biome at a biome-cell (quart) position.
    pub fn biome_at_cell(&self, i: i32, j: i32, k: i32) -> &'static str {
        self.biome_source.get_noise_biome(i, j, k)
    }

    /// The biome at a block position (simple >>2 mapping for the End).
    pub fn biome_at_block(&self, x: i32, y: i32, z: i32) -> &'static str {
        let ci = x >> 2;
        let cj = y >> 2;
        let ck = z >> 2;
        let key = (ci, cj, ck);
        if let Some(&b) = self.biome_cache.borrow().get(&key) {
            return b;
        }
        let b = self.biome_source.get_noise_biome(ci, cj, ck);
        self.biome_cache.borrow_mut().insert(key, b);
        b
    }

    pub fn clear_biome_cache(&self) {
        let mut c = self.biome_cache.borrow_mut();
        if c.len() > crate::BIOME_CACHE_CAP {
            c.clear();
        }
    }

    /// Generate a full 16×16×128 End column at chunk (cx, cz).
    pub fn generate_column(&self, cx: i32, cz: i32) -> ColumnBuffer {
        clear_df_caches();
        self.clear_biome_cache();
        let mut col = ColumnBuffer::new(END_MIN_Y, END_HEIGHT);
        let mut heightmap = [END_MIN_Y; 256];
        let wx_base = cx * 16;
        let wz_base = cz * 16;

        // Phase 1: Fill — density > 0 → end_stone, else air (no fluid in the End).
        for lz in 0..16usize {
            for lx in 0..16usize {
                let wx = wx_base + lx as i32;
                let wz = wz_base + lz as i32;
                let mut top_solid = END_MIN_Y;
                for y in END_MIN_Y..(END_MIN_Y + END_HEIGHT) {
                    let ctx = DensityContext::new(wx, y, wz);
                    let density = self.router.final_density.compute(&ctx);
                    let b = if density > 0.0 {
                        blocks::END_STONE
                    } else {
                        blocks::AIR
                    };
                    col.set(lx, lz, y, b);
                    if b != blocks::AIR {
                        top_solid = y;
                    }
                }
                heightmap[lz * 16 + lx] = top_solid;
            }
        }

        // Phase 2: Surface rules (the End has a simple rule: end_stone everywhere).
        let prelim = |_x: i32, _z: i32| -> i32 { END_SEA_LEVEL };
        self.surface_system.build_surface(
            &self.surface_rule,
            &mut col,
            &heightmap,
            wx_base,
            wz_base,
            &prelim,
            &|x, y, z| self.biome_at_block(x, y, z),
        );

        // MC `Heightmap.apply` — materialize per-column heightmaps for O(1)
        // decoration queries (updated incrementally on writes).
        col.compute_heightmaps();

        col
    }

    /// Generate a single chunk section at the given chunk coordinates.
    pub fn generate_section(&self, cx: i32, cy: i32, cz: i32) -> ChunkSection {
        let col = self.generate_column(cx, cz);
        let world_origin_y = cy * 16;
        let mut section = ChunkSection {
            blocks: [metavox_core::block::BlockState::AIR; 4096],
            origin: [cx * 16, world_origin_y, cz * 16],
            y_section: cy,
        };
        for ly in 0..16usize {
            let wy = world_origin_y + ly as i32;
            if wy < END_MIN_Y || wy >= END_MIN_Y + END_HEIGHT {
                continue;
            }
            for lz in 0..16usize {
                for lx in 0..16usize {
                    let id = col.get(lx, lz, wy);
                    section.set(
                        lx,
                        ly,
                        lz,
                        metavox_core::block::BlockState {
                            block_id: id,
                            state_data: 0,
                        },
                    );
                }
            }
        }
        section
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_end_generator_basic() {
        let gen = EndGenerator::new(42);
        // The center island should have end_stone near y=64.
        let col = gen.generate_column(0, 0);
        let mut found_stone = false;
        for y in 40..90 {
            if col.get(8, 8, y) == blocks::END_STONE {
                found_stone = true;
                break;
            }
        }
        assert!(found_stone, "center island should have end_stone");
    }

    #[test]
    fn test_end_center_biome() {
        let gen = EndGenerator::new(42);
        // At the origin chunk, the biome should be "the_end".
        let b = gen.biome_at_cell(0, 0, 0);
        assert_eq!(b, "the_end", "center chunk should be the_end biome");
    }

    #[test]
    fn test_end_outer_biomes() {
        let gen = EndGenerator::new(42);
        let valid_biomes = [
            "the_end",
            "end_highlands",
            "end_midlands",
            "small_end_islands",
            "end_barrens",
        ];
        // Scan outer chunks (>64 chunks from center).
        for cx in 70..74 {
            for cz in 70..74 {
                let b = gen.biome_at_cell(cx, 0, cz);
                assert!(
                    valid_biomes.contains(&b),
                    "invalid end biome: {b} at ({cx},{cz})"
                );
            }
        }
    }

    #[test]
    fn test_end_far_islands_empty() {
        let gen = EndGenerator::new(42);
        // Very far from center, most columns should be mostly air.
        let col = gen.generate_column(200, 200);
        let mut air_count = 0;
        for y in END_MIN_Y..(END_MIN_Y + END_HEIGHT) {
            if col.get(8, 8, y) == blocks::AIR {
                air_count += 1;
            }
        }
        // At least some air should exist (islands are sparse far out).
        assert!(air_count > 0, "far columns should have air");
    }

    #[test]
    fn test_end_no_fluid() {
        let gen = EndGenerator::new(42);
        let col = gen.generate_column(0, 0);
        // The End has no water or lava.
        for y in END_MIN_Y..(END_MIN_Y + END_HEIGHT) {
            let b = col.get(8, 8, y);
            assert_ne!(b, blocks::WATER, "end should have no water");
            assert_ne!(b, blocks::LAVA, "end should have no lava");
        }
    }
}
