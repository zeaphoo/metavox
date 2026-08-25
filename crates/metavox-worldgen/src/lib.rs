//! Minecraft-compatible world generation.
//!
//! Uses the exact noise parameters and density function DAG from
//! Minecraft 1.21.11 to generate overworld terrain. The full pipeline:
//! climate noises → terrain splines → sloped_cheese → final_density.

pub mod aquifer;
pub mod biome;
pub mod biome_properties;
pub mod density;
pub mod end;
pub mod entity_loot;
pub mod feature;
pub mod interpolator;
pub mod loot;
pub mod mob_spawn;
pub mod nbt;
pub mod nether;
pub mod noise;
pub mod random;
pub mod simplex;
pub mod spawn;
pub mod spline;
pub mod structure;
pub mod surface;
pub mod timeline;
pub mod worldgen_data;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use biome::{MultiNoiseBiomeSource, Sampler};
use density::{clear_df_caches, DensityContext, DfRef};
use metavox_core::block::BlockState;
use surface::{biome_cell, obfuscate_seed, ColumnBuffer, Rule, SurfaceSystem};
use worldgen_data::{NoiseRouter, WorldgenData};

/// Minecraft 1.21.11 worldgen constants.
pub const MIN_Y: i32 = -64;
pub const WORLD_HEIGHT: i32 = 384;
pub const SEA_LEVEL: i32 = 63;

/// Cap on the per-generator biome memo cache. ~48 bytes/entry, so 131k entries
/// is ~6 MB — enough to keep the streaming frontier's decoration warm while
/// bounding long-session growth.
const BIOME_CACHE_CAP: usize = 131_072;
pub const CHUNK_SIZE: usize = 16;

/// Sections above sea-level section for full column generation.
pub const SECTIONS_ABOVE: i32 = 10;
/// Sections below sea-level section for full column generation.
pub const SECTIONS_BELOW: i32 = 6;

/// A single 16×16×16 chunk section.
#[derive(Clone, Debug)]
pub struct ChunkSection {
    pub blocks: [BlockState; 4096],
    pub origin: [i32; 3],
    pub y_section: i32,
}

impl ChunkSection {
    pub const EMPTY: Self = Self {
        blocks: [BlockState::AIR; 4096],
        origin: [0, 0, 0],
        y_section: 0,
    };

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> BlockState {
        self.blocks[(y << 8) | (z << 4) | x]
    }

    #[inline]
    pub fn get_mut(&mut self, x: usize, y: usize, z: usize) -> &mut BlockState {
        &mut self.blocks[(y << 8) | (z << 4) | x]
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, state: BlockState) {
        self.blocks[(y << 8) | (z << 4) | x] = state;
    }
}

/// Minecraft block IDs used by the terrain generator.
///
/// IDs 0-7 are long-stable; the rest follow in the order they were added for
/// the surface-system / aquifer port. The renderer's model table in
/// `metavox-app` is indexed by these IDs, so keep them in sync.
pub mod blocks {
    use metavox_core::block::BlockId;

    pub const AIR: BlockId = BlockId(0);
    pub const STONE: BlockId = BlockId(1);
    pub const DIRT: BlockId = BlockId(2);
    pub const GRASS_BLOCK: BlockId = BlockId(3);
    pub const WATER: BlockId = BlockId(4);
    pub const BEDROCK: BlockId = BlockId(5);
    pub const SAND: BlockId = BlockId(6);
    pub const GRAVEL: BlockId = BlockId(7);
    pub const CALCITE: BlockId = BlockId(8);
    pub const COARSE_DIRT: BlockId = BlockId(9);
    pub const DEEPSLATE: BlockId = BlockId(10);
    pub const ICE: BlockId = BlockId(11);
    pub const MUD: BlockId = BlockId(12);
    pub const MYCELIUM: BlockId = BlockId(13);
    pub const ORANGE_TERRACOTTA: BlockId = BlockId(14);
    pub const PACKED_ICE: BlockId = BlockId(15);
    pub const PODZOL: BlockId = BlockId(16);
    pub const POWDER_SNOW: BlockId = BlockId(17);
    pub const RED_SAND: BlockId = BlockId(18);
    pub const RED_SANDSTONE: BlockId = BlockId(19);
    pub const SANDSTONE: BlockId = BlockId(20);
    pub const SNOW_BLOCK: BlockId = BlockId(21);
    pub const TERRACOTTA: BlockId = BlockId(22);
    pub const WHITE_TERRACOTTA: BlockId = BlockId(23);
    pub const YELLOW_TERRACOTTA: BlockId = BlockId(24);
    pub const BROWN_TERRACOTTA: BlockId = BlockId(25);
    pub const RED_TERRACOTTA: BlockId = BlockId(26);
    pub const LIGHT_GRAY_TERRACOTTA: BlockId = BlockId(27);
    pub const LAVA: BlockId = BlockId(28);
    // --- vegetation / wood (feature decoration) ---
    pub const OAK_LOG: BlockId = BlockId(29);
    pub const BIRCH_LOG: BlockId = BlockId(30);
    pub const SPRUCE_LOG: BlockId = BlockId(31);
    pub const OAK_LEAVES: BlockId = BlockId(32);
    pub const BIRCH_LEAVES: BlockId = BlockId(33);
    pub const SPRUCE_LEAVES: BlockId = BlockId(34);
    pub const SHORT_GRASS: BlockId = BlockId(35);
    pub const FERN: BlockId = BlockId(36);
    pub const TALL_GRASS_LOWER: BlockId = BlockId(37);
    pub const TALL_GRASS_UPPER: BlockId = BlockId(38);
    pub const LARGE_FERN_LOWER: BlockId = BlockId(39);
    pub const LARGE_FERN_UPPER: BlockId = BlockId(40);
    pub const DANDELION: BlockId = BlockId(41);
    pub const POPPY: BlockId = BlockId(42);
    pub const OAK_SAPLING: BlockId = BlockId(43);
    pub const BIRCH_SAPLING: BlockId = BlockId(44);
    pub const SPRUCE_SAPLING: BlockId = BlockId(45);
    pub const AZURE_BLUET: BlockId = BlockId(46);
    pub const OXEYE_DAISY: BlockId = BlockId(47);
    pub const CORNFLOWER: BlockId = BlockId(48);
    pub const ORANGE_TULIP: BlockId = BlockId(49);
    pub const RED_TULIP: BlockId = BlockId(50);
    pub const PINK_TULIP: BlockId = BlockId(51);
    pub const WHITE_TULIP: BlockId = BlockId(52);
    // --- ores (feature decoration) ---
    pub const COAL_ORE: BlockId = BlockId(53);
    pub const DEEPSLATE_COAL_ORE: BlockId = BlockId(54);
    pub const IRON_ORE: BlockId = BlockId(55);
    pub const DEEPSLATE_IRON_ORE: BlockId = BlockId(56);
    pub const COPPER_ORE: BlockId = BlockId(57);
    pub const DEEPSLATE_COPPER_ORE: BlockId = BlockId(58);
    pub const GOLD_ORE: BlockId = BlockId(59);
    pub const DEEPSLATE_GOLD_ORE: BlockId = BlockId(60);
    pub const REDSTONE_ORE: BlockId = BlockId(61);
    pub const DEEPSLATE_REDSTONE_ORE: BlockId = BlockId(62);
    pub const LAPIS_ORE: BlockId = BlockId(63);
    pub const DEEPSLATE_LAPIS_ORE: BlockId = BlockId(64);
    pub const DIAMOND_ORE: BlockId = BlockId(65);
    pub const DEEPSLATE_DIAMOND_ORE: BlockId = BlockId(66);
    pub const EMERALD_ORE: BlockId = BlockId(67);
    pub const DEEPSLATE_EMERALD_ORE: BlockId = BlockId(68);
    pub const CLAY: BlockId = BlockId(69);
    pub const SNOW: BlockId = BlockId(70);
    pub const SEAGRASS: BlockId = BlockId(71);
    pub const TALL_SEAGRASS_LOWER: BlockId = BlockId(72);
    pub const TALL_SEAGRASS_UPPER: BlockId = BlockId(73);
    pub const KELP: BlockId = BlockId(74);
    pub const KELP_PLANT: BlockId = BlockId(75);
    pub const BROWN_MUSHROOM_BLOCK: BlockId = BlockId(76);
    pub const RED_MUSHROOM_BLOCK: BlockId = BlockId(77);
    pub const MUSHROOM_STEM: BlockId = BlockId(78);
    // --- nether blocks ---
    pub const NETHERRACK: BlockId = BlockId(79);
    pub const SOUL_SAND: BlockId = BlockId(80);
    pub const SOUL_SOIL: BlockId = BlockId(81);
    pub const BASALT: BlockId = BlockId(82);
    pub const BLACKSTONE: BlockId = BlockId(83);
    pub const CRIMSON_NYLIUM: BlockId = BlockId(84);
    pub const WARPED_NYLIUM: BlockId = BlockId(85);
    pub const NETHER_WART_BLOCK: BlockId = BlockId(86);
    pub const WARPED_WART_BLOCK: BlockId = BlockId(87);
    // --- end blocks ---
    pub const END_STONE: BlockId = BlockId(88);
    // --- fluid-system blocks ---
    pub const OBSIDIAN: BlockId = BlockId(103);
    pub const COBBLESTONE: BlockId = BlockId(104);
    pub const MAGMA_BLOCK: BlockId = BlockId(105);
    pub const BUBBLE_COLUMN: BlockId = BlockId(106);

    // --- frogspawn (placed by frog breeding; hatches tadpoles) ---
    pub const FROGSPAWN: BlockId = BlockId(142);

    // --- creaking heart (spawns and binds creakings; pale garden) ---
    pub const CREAKING_HEART: BlockId = BlockId(144);
    // Pale oak logs/wood — the `#pale_oak_logs` blocks the creaking heart
    // must sit between to awaken (MC CreakingHeartBlock.hasRequiredLogs).
    pub const PALE_OAK_LOG: BlockId = BlockId(145);
    pub const PALE_OAK_WOOD: BlockId = BlockId(146);
    // Resin clump — the creaking heart's non-Silk-Touch drop (1-3) and the
    // blocks spread on `creakingHurt` (MC `Blocks.RESIN_CLUMP`).
    pub const RESIN_CLUMP: BlockId = BlockId(147);
    // End portal frame / end portal — MC `Blocks.END_PORTAL_FRAME` /
    // `Blocks.END_PORTAL` (the 5x5 frame ring + 3x3 portal interior).
    pub const END_PORTAL_FRAME: BlockId = BlockId(148);
    pub const END_PORTAL: BlockId = BlockId(149);
    // Turtle egg (MC TurtleEggBlock) — laid by breeding turtles, hatches
    // babies by random tick on sand.
    pub const TURTLE_EGG: BlockId = BlockId(166);
    // Sniffer egg (MC SnifferEggBlock) — the placed sniffer_egg block item,
    // hatches a baby sniffer after 3 scheduled ticks.
    pub const SNIFFER_EGG: BlockId = BlockId(167);
    // End gateway (MC EndGatewayBlock) — teleports entities to the outer
    // islands; the exit structure is placed on first use.
    pub const END_GATEWAY: BlockId = BlockId(173);

    /// Sentinel for a Minecraft state with no metavox equivalent (e.g.
    /// `leaf_litter`). Providers return it so they still consume their RNG
    /// draw; callers must skip placing it.
    pub const UNMODELED: BlockId = BlockId(u16::MAX);

    /// True for fluid blocks (water / lava) — mirrors `!fluidState.isEmpty()`.
    #[inline]
    pub fn is_fluid(id: BlockId) -> bool {
        id.0 == WATER.0 || id.0 == LAVA.0
    }

    /// True for replaceable vegetation (grass/ferns/flowers/saplings/seagrass/kelp).
    /// Used by feature placement to decide whether a block can be overwritten.
    #[inline]
    pub fn is_plant(id: BlockId) -> bool {
        (35..=52).contains(&id.0) || (71..=75).contains(&id.0)
    }

    /// True for sapling blocks (tree feature "may place on" checks).
    #[inline]
    pub fn is_sapling(id: BlockId) -> bool {
        (43..=45).contains(&id.0)
    }

    /// True for leaf blocks.
    #[inline]
    pub fn is_leaves(id: BlockId) -> bool {
        (32..=34).contains(&id.0)
    }

    /// True for log blocks.
    #[inline]
    pub fn is_log(id: BlockId) -> bool {
        (29..=31).contains(&id.0)
    }

    /// Approximation of `BlockState.isSolidRender` (opaque full-cube blocks):
    /// everything except air, fluids, translucent/non-full ice variants,
    /// leaves, and plants.
    #[inline]
    pub fn is_solid_render(id: BlockId) -> bool {
        !(id.0 == AIR.0
            || is_fluid(id)
            || id.0 == ICE.0
            || id.0 == PACKED_ICE.0
            || id.0 == POWDER_SNOW.0
            || is_leaves(id)
            || is_plant(id))
    }
}

fn block(id: u16) -> BlockState {
    BlockState {
        block_id: metavox_core::block::BlockId(id),
        state_data: metavox_core::registry::default_state_data(id),
    }
}

/// Overworld terrain generator using Minecraft's full density function pipeline.
pub struct OverworldGenerator {
    router: NoiseRouter,
    sampler: Sampler,
    biome_source: MultiNoiseBiomeSource,
    surface_system: SurfaceSystem,
    surface_rule: Rule,
    biome_zoom_seed: i64,
    preliminary_surface_level: DfRef,
    /// Memoized biome per biome-cell `(ci, cj, ck)`. Biome is a pure function
    /// of the cell, so this avoids re-running the nearest-parameter search for
    /// every block that maps to the same cell. Interior mutability because the
    /// generator is shared by `&self` across a column; single-threaded owner.
    /// Bounded: `clear_biome_cache` only drops entries once the cap is hit, so
    /// a chunk's decoration (which re-samples the same cells hundreds of times
    /// per ore feature) stays warm while long play is still memory-bounded.
    biome_cache: RefCell<HashMap<(i32, i32, i32), &'static str>>,
    grass_pixels: Arc<Vec<u32>>,
    foliage_pixels: Arc<Vec<u32>>,
    biome_info_noise: noise::PerlinNoise,
    /// Raw world seed (carving and the aquifer need it, unlike the obfuscated
    /// `biome_zoom_seed`).
    seed: i64,
    /// Loaded carver configs + per-biome carver lists, shared across columns.
    carvers: Arc<feature::carver::CarverData>,
}

impl OverworldGenerator {
    /// Create a new overworld generator for the given seed.
    pub fn new(seed: u64, grass_pixels: Arc<Vec<u32>>, foliage_pixels: Arc<Vec<u32>>) -> Self {
        let mut data = WorldgenData::new(seed as i64);
        let router = data.load_router("overworld");
        let sampler = Sampler::new(
            router.temperature.clone(),
            router.vegetation.clone(),
            router.continents.clone(),
            router.erosion.clone(),
            router.depth.clone(),
            router.ridges.clone(),
        );
        let biome_source = MultiNoiseBiomeSource::overworld();
        let (surface_system, surface_rule) =
            data.build_surface_system("overworld", SEA_LEVEL, MIN_Y, WORLD_HEIGHT);
        let biome_zoom_seed = obfuscate_seed(seed as i64);
        let preliminary_surface_level = router.preliminary_surface_level.clone();
        let mut legacy_rng = random::LegacyRandomSource::new(2345);
        let biome_info_noise = noise::PerlinNoise::create(&mut legacy_rng, 0, &[1.0]);
        let carvers = Arc::new(feature::carver::CarverData::from_default());
        Self {
            router,
            sampler,
            biome_source,
            surface_system,
            surface_rule,
            biome_zoom_seed,
            preliminary_surface_level,
            biome_cache: RefCell::new(HashMap::new()),
            grass_pixels,
            foliage_pixels,
            biome_info_noise,
            seed: seed as i64,
            carvers,
        }
    }

    /// The biome at a block position (resolved via BiomeManager zoom).
    pub fn biome_at_block(&self, x: i32, y: i32, z: i32) -> &'static str {
        let (ci, cj, ck) = biome_cell(self.biome_zoom_seed, x, y, z);
        let key = (ci, cj, ck);
        if let Some(&b) = self.biome_cache.borrow().get(&key) {
            return b;
        }
        let b = self.biome_source.get_noise_biome(ci, cj, ck, &self.sampler);
        self.biome_cache.borrow_mut().insert(key, b);
        b
    }

    /// The biome at a biome-cell (quart) position.
    pub fn biome_at_cell(&self, i: i32, j: i32, k: i32) -> &'static str {
        self.biome_source.get_noise_biome(i, j, k, &self.sampler)
    }

    /// Blended biome water color at a block position. Mirrors MC
    /// `BiomeColors.getAverageWaterColor` with `biomeBlendRadius = 2`: an
    /// integer RGB average over the 5×5×5 neighborhood (÷125 per channel).
    pub fn blended_water_color(&self, x: i32, y: i32, z: i32) -> [u8; 3] {
        let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
        for dx in -2..=2 {
            for dy in -2..=2 {
                for dz in -2..=2 {
                    let [cr, cg, cb] =
                        biome::water_color(self.biome_at_block(x + dx, y + dy, z + dz));
                    r += cr as u32;
                    g += cg as u32;
                    b += cb as u32;
                }
            }
        }
        [(r / 125) as u8, (g / 125) as u8, (b / 125) as u8]
    }

    /// Blended grass color at a block position (5×5×5 average, MC `getAverageGrassColor`).
    pub fn blended_grass_color(&self, x: i32, y: i32, z: i32) -> [u8; 3] {
        let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
        for dx in -2..=2 {
            for dy in -2..=2 {
                for dz in -2..=2 {
                    let [cr, cg, cb] = self.grass_color_at(x + dx, y + dy, z + dz);
                    r += cr as u32;
                    g += cg as u32;
                    b += cb as u32;
                }
            }
        }
        [(r / 125) as u8, (g / 125) as u8, (b / 125) as u8]
    }

    /// Blended foliage color at a block position (5×5×5 average, MC `getAverageFoliageColor`).
    pub fn blended_foliage_color(&self, x: i32, y: i32, z: i32) -> [u8; 3] {
        let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
        for dx in -2..=2 {
            for dy in -2..=2 {
                for dz in -2..=2 {
                    let [cr, cg, cb] = self.foliage_color_at(x + dx, y + dy, z + dz);
                    r += cr as u32;
                    g += cg as u32;
                    b += cb as u32;
                }
            }
        }
        [(r / 125) as u8, (g / 125) as u8, (b / 125) as u8]
    }

    fn grass_color_at(&self, x: i32, y: i32, z: i32) -> [u8; 3] {
        let b = self.biome_at_block(x, y, z);
        let base = if let Some(hex) = biome::grass_color_override(b) {
            [((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8]
        } else {
            let (temp, downfall) = biome::biome_climate(b);
            biome::colormap_sample(temp, downfall, &self.grass_pixels)
        };
        match biome::grass_color_modifier(b) {
            biome::GrassColorModifier::DarkForest => {
                let packed = ((base[0] as u32) << 16) | ((base[1] as u32) << 8) | base[2] as u32;
                let result = ((packed & 0xFEFEFE) + 0x28301A) >> 1;
                [((result >> 16) & 0xFF) as u8, ((result >> 8) & 0xFF) as u8, (result & 0xFF) as u8]
            }
            biome::GrassColorModifier::Swamp => {
                let noise_val = self.biome_info_noise.get_value(
                    x as f64 * 0.0225,
                    0.0,
                    z as f64 * 0.0225,
                );
                let hex: u32 = if noise_val < -0.1 { 0x4C763C } else { 0x6A7039 };
                [((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8]
            }
            biome::GrassColorModifier::None => base,
        }
    }

    fn foliage_color_at(&self, x: i32, y: i32, z: i32) -> [u8; 3] {
        let b = self.biome_at_block(x, y, z);
        if let Some(hex) = biome::foliage_color_override(b) {
            [((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8]
        } else {
            let (temp, downfall) = biome::biome_climate(b);
            biome::colormap_sample(temp, downfall, &self.foliage_pixels)
        }
    }

    /// Clear the memoized biome cache. Called between independent meshing jobs
    /// and at the start of column generation; with the size cap this is a cheap
    /// len-check that only drops entries once the cap is exceeded, so repeated
    /// biome samples across a chunk's decoration passes stay cached.
    pub fn clear_biome_cache(&self) {
        let mut c = self.biome_cache.borrow_mut();
        if c.len() > BIOME_CACHE_CAP {
            c.clear();
        }
    }

    /// Generate a full 16×16×WORLD_HEIGHT column at chunk (cx, cz).
    ///
    /// Pipeline: fill (density → stone / simplified aquifer) → surface rules →
    /// carvers (caves + canyons).
    pub fn generate_column(&self, cx: i32, cz: i32) -> ColumnBuffer {
        let _ph_t0 = std::time::Instant::now();
        // NOTE: per-column `clear_df_caches` was removed on purpose — the
        // interpolation grids are keyed by chunk, so the four columns of a
        // chunk share one grid; clearing per column forced every column to
        // rebuild it. The lazy per-cell cache (`DF_CACHE`) and the biome
        // cache are bounded (biome cap) or only touched outside the fill grid,
        // so unbounded growth does not occur in the streaming path.
        let mut col = ColumnBuffer::new(MIN_Y, WORLD_HEIGHT);
        let mut heightmap = [MIN_Y; 256];
        let wx_base = cx * 16;
        let wz_base = cz * 16;

        // Phase 1: Fill — density > 0 → stone, else simplified aquifer.
        for lz in 0..16usize {
            for lx in 0..16usize {
                let wx = wx_base + lx as i32;
                let wz = wz_base + lz as i32;
                let mut top_solid = MIN_Y;
                for y in MIN_Y..(MIN_Y + WORLD_HEIGHT) {
                    let ctx = DensityContext::new(wx, y, wz);
                    let density = self.router.final_density.compute(&ctx);
                    let b = if density > 0.0 {
                        blocks::STONE
                    } else if y <= -54 {
                        blocks::LAVA
                    } else if y <= SEA_LEVEL {
                        blocks::WATER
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
        let _ph_fill = _ph_t0.elapsed();

        // Phase 2: Surface rules.
        let prelim = |x: i32, z: i32| -> i32 {
            let k = (x >> 2) << 2;
            let l = (z >> 2) << 2;
            let ctx = DensityContext::new(k, 0, l);
            self.preliminary_surface_level.compute(&ctx).floor() as i32
        };
        self.surface_system.build_surface(
            &self.surface_rule,
            &mut col,
            &heightmap,
            wx_base,
            wz_base,
            &prelim,
            &|x, y, z| self.biome_at_block(x, y, z),
        );
        let _ph_surf = _ph_t0.elapsed();

        // Phase 3: Carvers (caves + canyons).
        let mut aquifer = aquifer::NoiseBasedAquifer::new(self.seed, cx, cz, &self.router);
        feature::carver::apply_carvers_to_column(
            &mut col,
            &mut aquifer,
            self.seed,
            cx,
            cz,
            &self.carvers,
            &|i, j, k| self.biome_at_cell(i, j, k),
        );
        let _ph_carv = _ph_t0.elapsed();
        if std::env::var("METAVOX_PHASE_TIMING").is_ok() {
            eprintln!(
                "col ({cx},{cz}): fill={:?} surf={:?} carvers={:?}",
                _ph_fill,
                _ph_surf - _ph_fill,
                _ph_carv - _ph_surf
            );
        }

        // MC `Heightmap.apply` — materialize the per-column heightmaps once so
        // decoration queries are O(1) (updated incrementally on writes).
        col.compute_heightmaps();

        col
    }

    /// Generate a single chunk section at the given chunk coordinates.
    pub fn generate_section(&self, cx: i32, cy: i32, cz: i32) -> ChunkSection {
        let col = self.generate_column(cx, cz);
        let world_origin_y = cy * 16;
        let mut section = ChunkSection {
            blocks: [BlockState::AIR; 4096],
            origin: [cx * 16, world_origin_y, cz * 16],
            y_section: cy,
        };
        for ly in 0..16usize {
            let wy = world_origin_y + ly as i32;
            if wy < MIN_Y || wy >= MIN_Y + WORLD_HEIGHT {
                continue;
            }
            for lz in 0..16usize {
                for lx in 0..16usize {
                    let id = col.get(lx, lz, wy);
                    section.set(lx, ly, lz, block(id.0));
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
    fn test_generator_basic() {
        let gen = OverworldGenerator::new(42, Arc::new(vec![0u32; 65536]), Arc::new(vec![0u32; 65536]));
        let col = gen.generate_column(0, 0);
        // Find the topmost non-air block in column (0,0).
        let mut surface_y = MIN_Y;
        for y in (MIN_Y..MIN_Y + WORLD_HEIGHT).rev() {
            if col.get(0, 0, y) != blocks::AIR {
                surface_y = y;
                break;
            }
        }
        assert!(surface_y > MIN_Y, "surface should exist above world bottom");
        // The surface block should not be air.
        assert_ne!(col.get(0, 0, surface_y), blocks::AIR);
    }

    #[test]
    fn test_bedrock() {
        let gen = OverworldGenerator::new(42, Arc::new(vec![0u32; 65536]), Arc::new(vec![0u32; 65536]));
        let col = gen.generate_column(0, 0);
        // Bottom layer (y=-64) should be bedrock from the vertical_gradient rule.
        assert_eq!(col.get(0, 0, MIN_Y), blocks::BEDROCK, "bottom of world should be bedrock");
    }

    #[test]
    fn test_surface_grass() {
        let gen = OverworldGenerator::new(42, Arc::new(vec![0u32; 65536]), Arc::new(vec![0u32; 65536]));
        // Scan a few chunks to find a column with surface above sea level.
        let mut found_land = false;
        'outer: for cx in 0..4 {
            let col = gen.generate_column(cx, 0);
            for lx in 0..16usize {
                for lz in 0..16usize {
                    let mut surface_y = MIN_Y;
                    for y in (MIN_Y..MIN_Y + WORLD_HEIGHT).rev() {
                        let b = col.get(lx, lz, y);
                        if b != blocks::AIR && b != blocks::WATER {
                            surface_y = y;
                            break;
                        }
                    }
                    if surface_y > SEA_LEVEL {
                        let top = col.get(lx, lz, surface_y);
                        assert!(
                            top == blocks::GRASS_BLOCK
                                || top == blocks::DIRT
                                || top == blocks::SAND
                                || top == blocks::GRAVEL
                                || top == blocks::SNOW_BLOCK
                                || top == blocks::STONE,
                            "land surface block should be natural, got {top:?} at ({lx},{surface_y},{lz})"
                        );
                        // On land above sea level, we expect grass or dirt (not bare stone).
                        assert_ne!(
                            top, blocks::STONE,
                            "land surface above sea level should not be bare stone at ({lx},{surface_y},{lz})"
                        );
                        found_land = true;
                        break 'outer;
                    }
                }
            }
        }
        assert!(found_land, "should find at least one land column in 4 chunks");
    }
}
