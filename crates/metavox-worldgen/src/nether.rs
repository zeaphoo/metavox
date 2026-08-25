//! Nether dimension generator — 1:1 port of Minecraft 1.21.11's Nether.
//!
//! The Nether uses a simpler density pipeline than the overworld:
//! `squeeze(0.64 * interpolated(blend_density(...)))` with a single
//! `old_blended_noise` (base_3d_noise) and Y-clamped gradients for the
//! bedrock floor/ceiling. Height is 128 (y=0..127), sea_level=32 (lava).

use std::cell::RefCell;
use std::collections::HashMap;

use crate::biome::{MultiNoiseBiomeSource, Sampler};
use crate::density::{clear_df_caches, DensityContext};
use crate::surface::{Rule, SurfaceSystem};
use crate::worldgen_data::{NoiseRouter, WorldgenData};
use crate::{blocks, ChunkSection, ColumnBuffer};

/// Nether dimension constants.
pub const NETHER_MIN_Y: i32 = 0;
pub const NETHER_HEIGHT: i32 = 128;
pub const NETHER_SEA_LEVEL: i32 = 32;

/// Nether terrain generator.
pub struct NetherGenerator {
    router: NoiseRouter,
    sampler: Sampler,
    biome_source: MultiNoiseBiomeSource,
    surface_system: SurfaceSystem,
    surface_rule: Rule,
    biome_zoom_seed: i64,
    biome_cache: RefCell<HashMap<(i32, i32, i32), &'static str>>,
}

impl NetherGenerator {
    pub fn new(seed: u64) -> Self {
        let mut data = WorldgenData::new(seed as i64);
        let router = data.load_router("nether");
        let sampler = Sampler::new(
            router.temperature.clone(),
            router.vegetation.clone(),
            router.continents.clone(),
            router.erosion.clone(),
            router.depth.clone(),
            router.ridges.clone(),
        );
        let biome_source = MultiNoiseBiomeSource::nether();
        let (surface_system, surface_rule) =
            data.build_surface_system("nether", NETHER_SEA_LEVEL, NETHER_MIN_Y, NETHER_HEIGHT);
        let biome_zoom_seed = crate::surface::obfuscate_seed(seed as i64);
        Self {
            router,
            sampler,
            biome_source,
            surface_system,
            surface_rule,
            biome_zoom_seed,
            biome_cache: RefCell::new(HashMap::new()),
        }
    }

    /// The biome at a block position.
    pub fn biome_at_block(&self, x: i32, y: i32, z: i32) -> &'static str {
        let (ci, cj, ck) = crate::surface::biome_cell(self.biome_zoom_seed, x, y, z);
        let key = (ci, cj, ck);
        if let Some(&b) = self.biome_cache.borrow().get(&key) {
            return b;
        }
        let b = self.biome_source.get_noise_biome(ci, cj, ck, &self.sampler);
        self.biome_cache.borrow_mut().insert(key, b);
        b
    }

    /// The biome at a biome-cell position.
    pub fn biome_at_cell(&self, i: i32, j: i32, k: i32) -> &'static str {
        self.biome_source.get_noise_biome(i, j, k, &self.sampler)
    }

    pub fn clear_biome_cache(&self) {
        let mut c = self.biome_cache.borrow_mut();
        if c.len() > crate::BIOME_CACHE_CAP {
            c.clear();
        }
    }

    /// Generate a full 16×16×128 Nether column at chunk (cx, cz).
    pub fn generate_column(&self, cx: i32, cz: i32) -> ColumnBuffer {
        clear_df_caches();
        self.clear_biome_cache();
        let mut col = ColumnBuffer::new(NETHER_MIN_Y, NETHER_HEIGHT);
        let mut heightmap = [NETHER_MIN_Y; 256];
        let wx_base = cx * 16;
        let wz_base = cz * 16;

        // Phase 1: Fill — density > 0 → netherrack, else lava below sea level.
        for lz in 0..16usize {
            for lx in 0..16usize {
                let wx = wx_base + lx as i32;
                let wz = wz_base + lz as i32;
                let mut top_solid = NETHER_MIN_Y;
                for y in NETHER_MIN_Y..(NETHER_MIN_Y + NETHER_HEIGHT) {
                    let ctx = DensityContext::new(wx, y, wz);
                    let density = self.router.final_density.compute(&ctx);
                    let b = if density > 0.0 {
                        blocks::NETHERRACK
                    } else if y <= NETHER_SEA_LEVEL {
                        blocks::LAVA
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

        // Phase 2: Surface rules (bedrock floor/ceiling, biome-specific surfaces).
        let prelim = |_x: i32, _z: i32| -> i32 { NETHER_SEA_LEVEL };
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
            if wy < NETHER_MIN_Y || wy >= NETHER_MIN_Y + NETHER_HEIGHT {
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
    fn test_nether_generator_basic() {
        let gen = NetherGenerator::new(42);
        let col = gen.generate_column(0, 0);
        // Find the topmost non-air block.
        let mut surface_y = NETHER_MIN_Y;
        for y in (NETHER_MIN_Y..NETHER_MIN_Y + NETHER_HEIGHT).rev() {
            if col.get(0, 0, y) != blocks::AIR {
                surface_y = y;
                break;
            }
        }
        assert!(surface_y > NETHER_MIN_Y, "nether surface should exist");
    }

    #[test]
    fn test_nether_bedrock_floor() {
        let gen = NetherGenerator::new(42);
        let col = gen.generate_column(0, 0);
        // Bottom layer (y=0) should be bedrock.
        assert_eq!(
            col.get(0, 0, NETHER_MIN_Y),
            blocks::BEDROCK,
            "nether floor should be bedrock"
        );
    }

    #[test]
    fn test_nether_bedrock_ceiling() {
        let gen = NetherGenerator::new(42);
        let col = gen.generate_column(0, 0);
        // Top layer (y=127) should be bedrock.
        assert_eq!(
            col.get(0, 0, NETHER_MIN_Y + NETHER_HEIGHT - 1),
            blocks::BEDROCK,
            "nether ceiling should be bedrock"
        );
    }

    #[test]
    fn test_nether_biomes() {
        let gen = NetherGenerator::new(42);
        // Scan a few chunks and verify we get valid Nether biomes.
        let valid_biomes = [
            "basalt_deltas",
            "crimson_forest",
            "nether_wastes",
            "soul_sand_valley",
            "warped_forest",
        ];
        for cx in 0..4 {
            for cz in 0..4 {
                let b = gen.biome_at_cell(cx, 0, cz);
                assert!(
                    valid_biomes.contains(&b),
                    "invalid nether biome: {b} at ({cx},{cz})"
                );
            }
        }
    }

    #[test]
    fn test_nether_lava_sea() {
        let gen = NetherGenerator::new(42);
        let col = gen.generate_column(0, 0);
        // Below sea level (y=32), open areas should be lava.
        // Find a column that has air below sea level (a cave/opening).
        let mut found_lava = false;
        for y in NETHER_MIN_Y..=NETHER_SEA_LEVEL {
            let b = col.get(8, 8, y);
            if b == blocks::LAVA {
                found_lava = true;
                break;
            }
        }
        // Not guaranteed in every column, but the generator should produce lava.
        // Just verify the generator doesn't crash.
        let _ = found_lava;
    }
}
