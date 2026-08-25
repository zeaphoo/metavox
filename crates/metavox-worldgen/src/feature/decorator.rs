//! The decoration driver — a 1:1 port of
//! `ChunkGenerator.applyBiomeDecoration` for the feature (non-structure) half.
//!
//! For a single chunk this:
//! 1. builds the 3×3 base-terrain region,
//! 2. collects the set of biomes present in that region,
//! 3. reproduces the per-step loop: gather the global feature indices of every
//!    present biome's step-`l` features, sort them, then for each index reseed
//!    the RNG with `setFeatureSeed(decorationSeed, index, step)` and place the
//!    feature (the `BiomeFilter` modifier rejects positions whose local biome
//!    doesn't list it).
//!
//! Because `setFeatureSeed` fully reseeds the RNG, each feature's placement is
//! a pure function of `(decorationSeed, featureIndex, step, terrain)` — the
//! order and number of *other* features never perturbs it.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use crate::feature::features::DecorationData;
use crate::feature::region::{DecorWrite, DecorationRegion, HeightmapKind};
use crate::random::WorldgenRandom;
use crate::structure::generator::{place_simple_structure, StructureConfigData};
use crate::structure::StructurePlacementData;
use crate::surface::ColumnBuffer;
use crate::OverworldGenerator;

/// The global index of a registered placed feature within a step's ordered
/// list — mirrors `FeatureSorter.StepFeatureData.indexMapping`.
fn feature_index(data: &DecorationData, step: usize, placed_id: usize) -> Option<usize> {
    data.features_per_step.get(step)?.iter().position(|&id| id == placed_id)
}

/// Collect the set of biome names present in the 3×3 region. MC reads every
/// biome from the 3×3 chunks' palettes; here we sample the biome field at cell
/// resolution across the region, at the surface and a few depths (to catch
/// shallow cave biomes). This is a superset of the surface biomes, which is
/// safe: extra biomes' features are rejected by the `BiomeFilter` at placement.
fn collect_biomes(
    gen: &OverworldGenerator,
    region: &DecorationRegion,
    cx: i32,
    cz: i32,
) -> HashSet<&'static str> {
    let mut set = HashSet::new();
    let x0 = cx * 16 - 16;
    let z0 = cz * 16 - 16;
    // 48×48 blocks at cell (4-block) resolution → 12×12 samples.
    let mut x = x0;
    while x < x0 + 48 {
        let mut z = z0;
        while z < z0 + 48 {
            let surface = region.get_height(HeightmapKind::WorldSurface, x, z);
            set.insert(gen.biome_at_block(x, surface, z));
            set.insert(gen.biome_at_block(x, surface - 12, z));
            set.insert(gen.biome_at_block(x, surface - 32, z));
            z += 4;
        }
        x += 4;
    }
    set
}

/// Run the full decoration pass for chunk `(cx, cz)` against a caller-supplied
/// 3×3 region of base terrain.
///
/// Returns every block write produced, in world coordinates. Writes may fall
/// outside the center chunk (tree canopies, grass spread); the caller decides
/// how to route overflow into neighboring chunks.
///
/// The region is mutated in place as features place blocks, so later features
/// in the pass observe earlier features' writes — matching MC's decoration
/// writing into live chunk storage. Callers that need each pass to read fresh
/// base terrain must supply a fresh region per pass.
pub fn decorate_region(
    gen: &OverworldGenerator,
    data: &DecorationData,
    seed: i64,
    cx: i32,
    cz: i32,
    region: &mut DecorationRegion,
) -> Vec<DecorWrite> {
    let mut writes: Vec<DecorWrite> = Vec::new();

    // `blockpos = SectionPos.of(chunkpos, minSectionY).origin()`.
    let blockpos = (cx * 16, region.min_y(), cz * 16);

    let mut rng = WorldgenRandom::new(seed);
    let decoration_seed = rng.set_decoration_seed(seed, blockpos.0, blockpos.2);

    let _t0 = std::time::Instant::now();
    let present = collect_biomes(gen, region, cx, cz);
    let _t_biomes = _t0.elapsed();

    let biome_at = |x: i32, y: i32, z: i32| gen.biome_at_block(x, y, z);

    let num_steps = data.features_per_step.len();
    let mut n_place = 0usize;
    for l in 0..num_steps {
        // Gather the global indices of every present biome's step-l features
        // (an `IntArraySet`, then `Arrays.sort`).
        let mut indices: Vec<usize> = Vec::new();
        for biome in &present {
            if let Some(steps) = data.biome_features.get(biome) {
                if let Some(step_features) = steps.get(l) {
                    for &placed_id in step_features {
                        if let Some(idx) = feature_index(data, l, placed_id) {
                            if !indices.contains(&idx) {
                                indices.push(idx);
                            }
                        }
                    }
                }
            }
        }
        indices.sort_unstable();

        for &l1 in &indices {
            let placed_id = data.features_per_step[l][l1];
            rng.set_feature_seed(decoration_seed, l1 as i32, l as i32);
            data.place_top(placed_id, region, &mut writes, &mut rng, blockpos, &biome_at);
            n_place += 1;
        }
    }
    let _t_place = _t0.elapsed();
    if std::env::var("METAVOX_PHASE_TIMING").is_ok() {
        eprintln!(
            "decorate_region ({cx},{cz}): biomes={:?} place={} calls={:?}",
            _t_biomes,
            n_place,
            _t_place - _t_biomes
        );
    }

    writes
}

/// Run structure placement and generation for chunk `(cx, cz)`.
///
/// Checks every loaded structure set; for each that places a structure in this
/// chunk, picks the matching structure type, determines the origin position, and
/// places its NBT template blocks into the region.
pub fn decorate_structures(
    structure_placement: &StructurePlacementData,
    structure_configs: &StructureConfigData,
    seed: i64,
    cx: i32,
    cz: i32,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    data_dir: &Path,
) {
    for set in &structure_placement.sets {
        if !structure_placement.is_structure_chunk(seed, &set.name, cx, cz) {
            continue;
        }
        for (structure_name, _weight) in &set.structures {
            let Some(cfg) = structure_configs.get(structure_name) else {
                continue;
            };

            // Determine origin: structure sets place at the chunk origin (0,0 in
            // chunk-local coords). The Y is determined by the surface height at
            // the chunk center. For underground structures, use a lower Y.
            let origin_x = cx * 16;
            let origin_z = cz * 16;
            let surface_y = region.get_height(HeightmapKind::WorldSurfaceWg, origin_x + 8, origin_z + 8);

            let origin_y = match cfg.step.as_str() {
                "underground_structures" | "underground_decoration" => {
                    // Place underground structures lower. For now use surface_y - 30
                    // as a reasonable default. TODO: use start_height from config.
                    (surface_y - 30).max(region.min_y() + 10)
                }
                _ => surface_y,
            };

            place_simple_structure(
                &cfg.structure_type,
                structure_name,
                origin_x,
                origin_y,
                origin_z,
                region,
                writes,
                data_dir,
            );
        }
    }
}

/// Run the full decoration pass for chunk `(cx, cz)`, building the 3×3 region
/// from freshly generated base terrain.
///
/// Returns the decorated region (its center column carries the chunk's own
/// decoration) plus every block write produced.
pub fn decorate_chunk(
    gen: &OverworldGenerator,
    data: &DecorationData,
    seed: i64,
    cx: i32,
    cz: i32,
) -> (DecorationRegion, Vec<DecorWrite>) {
    let mut region = DecorationRegion::generate(gen, cx, cz);
    let writes = decorate_region(gen, data, seed, cx, cz, &mut region);
    (region, writes)
}

/// Produce a chunk's final decorated column from a map of base-terrain columns
/// that must already contain the 5×5 area around `(cx, cz)`.
///
/// A chunk's final blocks are its base terrain plus every decoration write that
/// lands inside its bounds: its own decoration pass, plus overflow from each of
/// the eight neighbors' passes (tree canopies and grass spread cross chunk
/// boundaries). Each pass reads *fresh* base terrain — neighbors never see each
/// other's decoration — so this runs nine independent passes over clones of the
/// base columns and merges the writes that fall within `(cx, cz)`.
pub fn decorate_from_base(
    gen: &OverworldGenerator,
    data: &DecorationData,
    seed: i64,
    cx: i32,
    cz: i32,
    base: &HashMap<(i32, i32), Arc<ColumnBuffer>>,
    structure_data: Option<(&StructurePlacementData, &StructureConfigData, &Path)>,
) -> ColumnBuffer {
    // Run the nine passes of the 3×3 neighborhood, collecting writes that fall
    // inside (cx, cz). Own pass first, then neighbors in a fixed order; a later
    // write to the same block wins (deterministic boundary resolution).
    let mut merged: Vec<DecorWrite> = Vec::new();
    let mut passes: Vec<(i32, i32)> = vec![(cx, cz)];
    for dx in -1..=1i32 {
        for dz in -1..=1i32 {
            if dx != 0 || dz != 0 {
                passes.push((cx + dx, cz + dz));
            }
        }
    }
    for (nx, nz) in passes {
        // Assemble a fresh 3×3 region from the shared base terrain, in the
        // [dz + 1][dx + 1] order DecorationRegion expects. Columns are shared
        // (`Arc`) and only copied on first write (copy-on-write) — the old
        // code cloned all 9 columns on every one of the 9 passes (~81 copies
        // ≈ 16 MB of memcpy per chunk).
        let mut columns = Vec::with_capacity(9);
        for dz in -1..=1i32 {
            for dx in -1..=1i32 {
                columns.push(Arc::clone(&base[&(nx + dx, nz + dz)]));
            }
        }
        let mut region = DecorationRegion::from_shared(nx, nz, columns);
        for w in decorate_region(gen, data, seed, nx, nz, &mut region) {
            if (w.x >> 4) == cx && (w.z >> 4) == cz {
                merged.push(w);
            }
        }
        // Structure placement: only for the center chunk.
        if nx == cx && nz == cz {
            if let Some((sp, sc, data_dir)) = structure_data {
                decorate_structures(sp, sc, seed, cx, cz, &mut region, &mut merged, data_dir);
            }
        }
    }

    // Apply the merged writes to a copy of the center base column.
    let mut out = base[&(cx, cz)].as_ref().clone();
    // Structures first (MC `ChunkGenerator.generate` runs `spawnOriginalStructures`
    // — the surface_structures step — before `applyBiomeDecoration`). The
    // built-in procedural pass places every StructurePiece that intersects
    // this chunk using the vanilla random_spread placement; the NBT-template
    // `decorate_structures` path (server-supplied structure_data) is
    // unchanged and runs in the per-pass loop above.
    crate::structure::pieces::place_builtin_structures(gen, seed, cx, cz, base, &mut out);
    for w in merged {
        let lx = (w.x & 15) as usize;
        let lz = (w.z & 15) as usize;
        out.set(lx, lz, w.y, w.block);
    }
    out
}

/// MC `applyBiomeDecoration` for a single chunk: one decoration pass over the
/// 3×3 shared base region (no cloning — columns are `Arc` and copied only on
/// first write). Returns the chunk column (base + structures, decoration writes
/// still pending), the writes landing inside the chunk, and the writes spilling
/// into the 3×3 neighborhood. The streamer applies the *center* writes after
/// any previously-produced neighbor overflow (MC: the neighbor chunks decorate
/// first and their tree canopies spill into this chunk's storage, then this
/// chunk's own pass writes on top), and routes the overflow into the neighbor
/// columns' buffers for them to apply when they generate.
///
/// This replaces the old 9-pass merge (`decorate_from_base`): instead of
/// re-running all eight neighbors' decoration passes just to catch their
/// overflow (9× the decoration work and a 5×5 base area), each chunk decorates
/// exactly once like MC.
pub fn decorate_own(
    gen: &OverworldGenerator,
    data: &DecorationData,
    seed: i64,
    cx: i32,
    cz: i32,
    base: &HashMap<(i32, i32), Arc<ColumnBuffer>>,
) -> (ColumnBuffer, Vec<DecorWrite>, Vec<DecorWrite>) {
    // MC order: `spawnOriginalStructures` (surface_structures step) runs before
    // `applyBiomeDecoration`. Structures write directly into the chunk column;
    // missing base columns (3×3 only) just contribute nothing.
    let mut out = base[&(cx, cz)].as_ref().clone();
    crate::structure::pieces::place_builtin_structures(gen, seed, cx, cz, base, &mut out);

    // One decoration pass over the 3×3 shared base region.
    let mut columns = Vec::with_capacity(9);
    for dz in -1..=1i32 {
        for dx in -1..=1i32 {
            columns.push(Arc::clone(&base[&(cx + dx, cz + dz)]));
        }
    }
    let mut region = DecorationRegion::from_shared(cx, cz, columns);
    let writes = decorate_region(gen, data, seed, cx, cz, &mut region);

    let mut center = Vec::new();
    let mut overflow = Vec::new();
    for w in writes {
        if (w.x >> 4) == cx && (w.z >> 4) == cz {
            center.push(w);
        } else {
            overflow.push(w);
        }
    }
    (out, center, overflow)
}

/// Generate the fully decorated column for chunk `(cx, cz)`, generating any
/// missing base-terrain columns into `base` (a caller-owned cache) and evicting
/// distant entries to bound its size.
///
/// The 5×5 area around `(cx, cz)` covers every 3×3 neighborhood pass; caching
/// amortises generation across adjacent chunks (a step of one chunk reuses 20 of
/// the 25 columns).
pub fn generate_decorated_column(
    gen: &OverworldGenerator,
    data: &DecorationData,
    seed: i64,
    cx: i32,
    cz: i32,
    base: &mut HashMap<(i32, i32), Arc<ColumnBuffer>>,
    structure_data: Option<(&StructurePlacementData, &StructureConfigData, &Path)>,
) -> ColumnBuffer {
    for bx in (cx - 2)..=(cx + 2) {
        for bz in (cz - 2)..=(cz + 2) {
            base.entry((bx, bz)).or_insert_with(|| Arc::new(gen.generate_column(bx, bz)));
        }
    }
    let out = decorate_from_base(gen, data, seed, cx, cz, base, structure_data);
    base.retain(|&(bx, bz), _| (bx - cx).abs() <= 3 && (bz - cz).abs() <= 3);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks;
    use crate::feature::features::{CfRef, ConfiguredFeature, PlacedFeatureDef};
    use crate::feature::placement::{IntProvider, PlacementModifier};
    use crate::feature::provider::StateProvider;

    /// A minimal DecorationData with one placed feature (a short_grass block)
    /// in step 0 for the "plains" biome.
    fn grass_data() -> DecorationData {
        let configured = vec![ConfiguredFeature::SimpleBlock {
            to_place: StateProvider::Simple(blocks::SHORT_GRASS),
        }];
        let placed = vec![PlacedFeatureDef {
            feature: CfRef::Id(0),
            placement: vec![
                PlacementModifier::Count(IntProvider::Constant(4)),
                PlacementModifier::InSquare,
                PlacementModifier::Heightmap(HeightmapKind::WorldSurfaceWg),
                PlacementModifier::BiomeFilter,
            ],
        }];
        let mut biome_features = std::collections::HashMap::new();
        biome_features.insert("plains", vec![vec![0usize]]);
        DecorationData {
            configured,
            placed,
            biome_features,
            features_per_step: vec![vec![0usize]],
        }
    }

    #[test]
    fn feature_index_maps_position() {
        let data = grass_data();
        assert_eq!(feature_index(&data, 0, 0), Some(0));
        assert_eq!(feature_index(&data, 0, 5), None);
        assert_eq!(feature_index(&data, 3, 0), None);
    }
}
