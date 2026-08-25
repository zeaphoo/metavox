//! Structure system — placement, templates, and template pools.
//!
//! ## Placement
//!
//! For `random_spread` placement (used by 19 of the 20 vanilla sets), the world
//! is divided into `spacing`×`spacing` chunk cells; exactly one chunk per cell
//! is chosen as the placement chunk via a seeded RNG (`setLargeFeatureWithSalt`),
//! offset within the cell by `spread_type`.
//!
//! ## Templates
//!
//! [`template::StructureTemplate`] loads gzip-compressed `.nbt` structure files,
//! resolves their block palette, and places blocks into the world.
//!
//! ## Template pools
//!
//! [`pool::TemplatePoolData`] parses `worldgen/template_pool/*.json` for weighted
//! random element selection during jigsaw structure generation.
//!
//! RNG note: structure placement uses a `WorldgenRandom` wrapping a
//! [`LegacyRandomSource`] (Java's LCG `Random`), NOT the Xoroshiro source used
//! elsewhere. All draws here go through `LegacyRandomSource`.

pub mod generator;
pub mod pieces;
pub mod pool;
pub mod template;

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::random::{LegacyRandomSource, RandomSource};
use crate::worldgen_data::DEFAULT_DATA_DIR;

/// `RandomSpreadType` — how the in-cell offset is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RandomSpreadType {
    Linear,
    Triangular,
}

impl RandomSpreadType {
    /// `RandomSpreadType.evaluate(RandomSource, int)`.
    pub fn evaluate(self, rng: &mut LegacyRandomSource, bound: i32) -> i32 {
        match self {
            RandomSpreadType::Linear => rng.next_int_bounded(bound),
            RandomSpreadType::Triangular => {
                (rng.next_int_bounded(bound) + rng.next_int_bounded(bound)) / 2
            }
        }
    }
}

/// `StructurePlacement.FrequencyReductionMethod`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrequencyReductionMethod {
    Default,
    LegacyType1,
    LegacyType2,
    LegacyType3,
}

impl FrequencyReductionMethod {
    fn parse(s: &str) -> Self {
        match s {
            "legacy_type_1" => Self::LegacyType1,
            "legacy_type_2" => Self::LegacyType2,
            "legacy_type_3" => Self::LegacyType3,
            _ => Self::Default,
        }
    }

    /// `FrequencyReductionMethod.shouldGenerate(seed, salt, cx, cz, frequency)`.
    pub fn should_generate(self, seed: i64, salt: i32, cx: i32, cz: i32, frequency: f32) -> bool {
        match self {
            Self::Default => {
                let mut rng = rng_with_salt(seed, cx, cz, salt);
                rng.next_float() < frequency
            }
            Self::LegacyType1 => {
                // `legacyPillagerOutpostReducer`.
                let i1 = cx >> 4;
                let j1 = cz >> 4;
                let combined = ((i1 ^ (j1 << 4)) as i64) ^ seed;
                let mut rng = LegacyRandomSource::new(combined);
                rng.next_int();
                rng.next_int_bounded((1.0f32 / frequency) as i32) == 0
            }
            Self::LegacyType2 => {
                // `legacyArbitrarySaltProbabilityReducer`.
                let mut rng = rng_with_salt(seed, cx, cz, 10387320);
                rng.next_float() < frequency
            }
            Self::LegacyType3 => {
                // `legacyProbabilityReducerWithDouble`.
                let mut rng = rng_large_feature_seed(seed, cx, cz);
                rng.next_double() < frequency as f64
            }
        }
    }
}

/// `WorldgenRandom.setLargeFeatureWithSalt(seed, regionX, regionZ, salt)` over
/// a Legacy source: `setSeed(regionX*341873128712 + regionZ*132897987541 +
/// seed + salt)`.
fn rng_with_salt(seed: i64, region_x: i32, region_z: i32, salt: i32) -> LegacyRandomSource {
    let combined = (region_x as i64)
        .wrapping_mul(341873128712)
        .wrapping_add((region_z as i64).wrapping_mul(132897987541))
        .wrapping_add(seed)
        .wrapping_add(salt as i64);
    LegacyRandomSource::new(combined)
}

/// `WorldgenRandom.setLargeFeatureSeed(seed, chunkX, chunkZ)` over a Legacy
/// source.
fn rng_large_feature_seed(seed: i64, chunk_x: i32, chunk_z: i32) -> LegacyRandomSource {
    let mut rng = LegacyRandomSource::new(seed);
    let l = rng.next_long();
    let i1 = rng.next_long();
    let j1 = (chunk_x as i64).wrapping_mul(l) ^ (chunk_z as i64).wrapping_mul(i1) ^ seed;
    LegacyRandomSource::new(j1)
}

/// `StructurePlacement.ExclusionZone` — forbids placement near another set.
#[derive(Clone, Debug)]
pub struct ExclusionZone {
    pub other_set: String,
    pub chunk_count: i32,
}

/// `RandomSpreadStructurePlacement`.
#[derive(Clone, Debug)]
pub struct RandomSpreadPlacement {
    pub salt: i32,
    pub spacing: i32,
    pub separation: i32,
    pub spread_type: RandomSpreadType,
    pub frequency: f32,
    pub frequency_reduction_method: FrequencyReductionMethod,
    pub exclusion_zone: Option<ExclusionZone>,
}

impl RandomSpreadPlacement {
    /// `getPotentialStructureChunk(seed, cx, cz)` — the single chunk in
    /// `(cx, cz)`'s spacing cell that may host this set.
    pub fn get_potential_structure_chunk(&self, seed: i64, cx: i32, cz: i32) -> (i32, i32) {
        let l = cx.div_euclid(self.spacing);
        let i1 = cz.div_euclid(self.spacing);
        let mut rng = rng_with_salt(seed, l, i1, self.salt);
        let j1 = self.spacing - self.separation;
        let k1 = self.spread_type.evaluate(&mut rng, j1);
        let l1 = self.spread_type.evaluate(&mut rng, j1);
        (l * self.spacing + k1, i1 * self.spacing + l1)
    }

    /// `isPlacementChunk`.
    pub fn is_placement_chunk(&self, seed: i64, cx: i32, cz: i32) -> bool {
        self.get_potential_structure_chunk(seed, cx, cz) == (cx, cz)
    }

    /// `applyAdditionalChunkRestrictions`.
    pub fn apply_additional_chunk_restrictions(&self, seed: i64, cx: i32, cz: i32) -> bool {
        self.frequency >= 1.0
            || self
                .frequency_reduction_method
                .should_generate(seed, self.salt, cx, cz, self.frequency)
    }
}

/// A structure set: structures sharing one placement rule.
#[derive(Clone, Debug)]
pub struct StructureSet {
    pub name: String,
    pub placement: RandomSpreadPlacement,
    /// `(structure name, weight)`.
    pub structures: Vec<(String, i32)>,
}

/// Loaded placement data for all vanilla `random_spread` structure sets.
pub struct StructurePlacementData {
    pub sets: Vec<StructureSet>,
    by_name: HashMap<String, usize>,
}

impl StructurePlacementData {
    pub fn load(data_dir: &Path) -> Self {
        let mut sets = Vec::new();
        let set_dir = data_dir.join("structure_set");
        if let Ok(entries) = std::fs::read_dir(set_dir) {
            let mut paths: Vec<_> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
            paths.sort();
            for path in paths {
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                let Some(name) = path.file_stem().and_then(|s| s.to_str()).map(String::from)
                else {
                    continue;
                };
                // Only `random_spread` is ported; skip `concentric_rings`.
                let ptype = v["placement"]["type"].as_str().unwrap_or("");
                if !ptype.ends_with("random_spread") {
                    continue;
                }
                let Some(set) = parse_structure_set(name, &v) else { continue };
                sets.push(set);
            }
        }
        let by_name = sets.iter().enumerate().map(|(i, s)| (s.name.clone(), i)).collect();
        Self { sets, by_name }
    }

    pub fn from_default() -> Self {
        Self::load(Path::new(DEFAULT_DATA_DIR))
    }

    pub fn set_by_name(&self, name: &str) -> Option<&StructureSet> {
        self.by_name.get(name).map(|&i| &self.sets[i])
    }

    /// `StructurePlacement.isStructureChunk` for a named set: placement chunk
    /// AND frequency restriction AND exclusion-zone interaction.
    pub fn is_structure_chunk(&self, seed: i64, set_name: &str, cx: i32, cz: i32) -> bool {
        let Some(set) = self.set_by_name(set_name) else { return false };
        let p = &set.placement;
        if !p.is_placement_chunk(seed, cx, cz) || !p.apply_additional_chunk_restrictions(seed, cx, cz)
        {
            return false;
        }
        self.apply_exclusion(seed, p, cx, cz)
    }

    /// `applyInteractionsWithOtherStructures` — a chunk is forbidden if the
    /// exclusion zone's other set has a structure chunk within `chunk_count`.
    /// Mirrors MC's recursion through the other set's full `isStructureChunk`.
    fn apply_exclusion(&self, seed: i64, p: &RandomSpreadPlacement, cx: i32, cz: i32) -> bool {
        let Some(ez) = &p.exclusion_zone else { return true };
        let Some(other) = self.set_by_name(&ez.other_set) else { return true };
        let op = &other.placement;
        let n = ez.chunk_count;
        for x in (cx - n)..=(cx + n) {
            for z in (cz - n)..=(cz + n) {
                if op.is_placement_chunk(seed, x, z)
                    && op.apply_additional_chunk_restrictions(seed, x, z)
                    && self.apply_exclusion(seed, op, x, z)
                {
                    return false;
                }
            }
        }
        true
    }
}

fn parse_structure_set(name: String, v: &Value) -> Option<StructureSet> {
    let p = &v["placement"];
    let placement = RandomSpreadPlacement {
        salt: p["salt"].as_i64().unwrap_or(0) as i32,
        spacing: p["spacing"].as_i64().unwrap_or(0) as i32,
        separation: p["separation"].as_i64().unwrap_or(0) as i32,
        spread_type: match p["spread_type"].as_str().unwrap_or("linear") {
            "triangular" => RandomSpreadType::Triangular,
            _ => RandomSpreadType::Linear,
        },
        frequency: p["frequency"].as_f64().unwrap_or(1.0) as f32,
        frequency_reduction_method: FrequencyReductionMethod::parse(
            p["frequency_reduction_method"].as_str().unwrap_or("default"),
        ),
        exclusion_zone: p.get("exclusion_zone").map(|ez| ExclusionZone {
            other_set: ez["other_set"]
                .as_str()
                .unwrap_or("")
                .trim_start_matches("minecraft:")
                .to_string(),
            chunk_count: ez["chunk_count"].as_i64().unwrap_or(1) as i32,
        }),
    };
    if placement.spacing <= placement.separation {
        return None;
    }
    let structures = v["structures"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|s| {
                    let sname = s["structure"]
                        .as_str()
                        .unwrap_or("")
                        .trim_start_matches("minecraft:")
                        .to_string();
                    let weight = s["weight"].as_i64().unwrap_or(1) as i32;
                    (sname, weight)
                })
                .collect()
        })
        .unwrap_or_default();
    Some(StructureSet { name, placement, structures })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_vanilla_structure_sets() {
        let data = StructurePlacementData::from_default();
        // 19 random_spread sets (all except strongholds' concentric_rings).
        assert!(data.sets.len() >= 15, "expected many structure sets, got {}", data.sets.len());
        let villages = data.set_by_name("villages").expect("villages set");
        assert_eq!(villages.placement.spacing, 34);
        assert_eq!(villages.placement.separation, 8);
        assert_eq!(villages.placement.salt, 10387312);
        assert_eq!(villages.placement.spread_type, RandomSpreadType::Linear);
        assert_eq!(villages.structures.len(), 5);
        // Ocean monuments use triangular spread.
        let monuments = data.set_by_name("ocean_monuments").expect("ocean_monuments set");
        assert_eq!(monuments.placement.spread_type, RandomSpreadType::Triangular);
        // Pillager outposts use legacy_type_1 + exclusion zone vs villages.
        let outposts = data.set_by_name("pillager_outposts").expect("pillager_outposts set");
        assert_eq!(outposts.placement.frequency_reduction_method, FrequencyReductionMethod::LegacyType1);
        let ez = outposts.placement.exclusion_zone.as_ref().expect("exclusion zone");
        assert_eq!(ez.other_set, "villages");
        assert_eq!(ez.chunk_count, 10);
        // Strongholds (concentric_rings) are NOT loaded.
        assert!(data.set_by_name("strongholds").is_none());
    }

    #[test]
    fn exactly_one_placement_chunk_per_cell() {
        let data = StructurePlacementData::from_default();
        let villages = data.set_by_name("villages").unwrap();
        let p = &villages.placement;
        let seed = 12345i64;
        // For every spacing cell in a region, exactly one chunk is the
        // placement chunk, and it lies inside the cell.
        for cell_z in -3..=3i32 {
            for cell_x in -3..=3i32 {
                let base_x = cell_x * p.spacing;
                let base_z = cell_z * p.spacing;
                let mut count = 0;
                for dz in 0..p.spacing {
                    for dx in 0..p.spacing {
                        let cx = base_x + dx;
                        let cz = base_z + dz;
                        if p.is_placement_chunk(seed, cx, cz) {
                            count += 1;
                            let (px, pz) = p.get_potential_structure_chunk(seed, cx, cz);
                            assert_eq!((px, pz), (cx, cz));
                            // Placement chunk must be inside this cell.
                            assert!(cx >= base_x && cx < base_x + p.spacing);
                            assert!(cz >= base_z && cz < base_z + p.spacing);
                        }
                    }
                }
                assert_eq!(count, 1, "cell ({cell_x},{cell_z}) should have exactly one placement chunk");
            }
        }
    }

    #[test]
    fn potential_chunk_is_deterministic_and_cell_consistent() {
        let data = StructurePlacementData::from_default();
        let p = &data.set_by_name("desert_pyramids").unwrap().placement;
        let seed = 999i64;
        for &(cx, cz) in &[(0, 0), (100, -50), (-777, 333)] {
            let a = p.get_potential_structure_chunk(seed, cx, cz);
            let b = p.get_potential_structure_chunk(seed, cx, cz);
            assert_eq!(a, b, "deterministic");
            // The potential chunk for any chunk in a cell is the same chunk.
            let cell_x = cx.div_euclid(p.spacing);
            let cell_z = cz.div_euclid(p.spacing);
            for dz in 0..p.spacing {
                for dx in 0..p.spacing {
                    let q = p.get_potential_structure_chunk(seed, cell_x * p.spacing + dx, cell_z * p.spacing + dz);
                    assert_eq!(q, a, "all chunks in a cell map to the same potential chunk");
                }
            }
        }
    }

    #[test]
    fn exclusion_zone_forbids_outpost_near_village() {
        let data = StructurePlacementData::from_default();
        let seed = 12345i64;
        let outposts = data.set_by_name("pillager_outposts").unwrap();
        let op = &outposts.placement;
        // Find an outpost placement chunk that passes frequency, then verify
        // the exclusion logic is consistent: if a village is within 10 chunks,
        // is_structure_chunk must be false.
        let villages = data.set_by_name("villages").unwrap();
        let vp = &villages.placement;
        let mut checked = 0;
        'outer: for cz in -200..=200i32 {
            for cx in -200..=200i32 {
                if !op.is_placement_chunk(seed, cx, cz)
                    || !op.apply_additional_chunk_restrictions(seed, cx, cz)
                {
                    continue;
                }
                // Is there a village structure chunk within 10?
                let mut village_near = false;
                'v: for z in (cz - 10)..=(cz + 10) {
                    for x in (cx - 10)..=(cx + 10) {
                        if vp.is_placement_chunk(seed, x, z)
                            && vp.apply_additional_chunk_restrictions(seed, x, z)
                        {
                            village_near = true;
                            break 'v;
                        }
                    }
                }
                let allowed = data.is_structure_chunk(seed, "pillager_outposts", cx, cz);
                if village_near {
                    assert!(!allowed, "outpost at ({cx},{cz}) must be excluded by nearby village");
                } else {
                    assert!(allowed, "outpost at ({cx},{cz}) with no village nearby must be allowed");
                }
                checked += 1;
                if checked >= 5 {
                    break 'outer;
                }
            }
        }
        assert!(checked > 0, "should have checked some outpost chunks");
    }

    #[test]
    fn golden_placement_chunks_seed_12345() {
        // Pinned placement chunks for seed 12345. Guards the full RNG chain
        // (setLargeFeatureWithSalt -> Legacy LCG -> nextInt) against regressions.
        let data = StructurePlacementData::from_default();
        let seed = 12345i64;
        let villages = &data.set_by_name("villages").unwrap().placement;
        let vcases = [
            ((0, 0), (21, 5)),
            ((1, 0), (53, 16)),
            ((0, 1), (10, 55)),
            ((-1, -1), (-22, -32)),
            ((5, -3), (173, -88)),
        ];
        for &((cellx, cellz), expected) in &vcases {
            let got = villages.get_potential_structure_chunk(seed, cellx * villages.spacing, cellz * villages.spacing);
            assert_eq!(got, expected, "village cell ({cellx},{cellz})");
        }
        let pyramids = &data.set_by_name("desert_pyramids").unwrap().placement;
        let pcases = [((0, 0), (17, 5)), ((2, -1), (86, -14))];
        for &((cellx, cellz), expected) in &pcases {
            let got = pyramids.get_potential_structure_chunk(seed, cellx * pyramids.spacing, cellz * pyramids.spacing);
            assert_eq!(got, expected, "pyramid cell ({cellx},{cellz})");
        }
    }

    #[test]
    fn frequency_reduction_reduces_density() {
        let data = StructurePlacementData::from_default();
        let seed = 42i64;
        // Pillager outposts have frequency 0.2 (legacy_type_1): far fewer
        // structure chunks than placement chunks.
        let op = &data.set_by_name("pillager_outposts").unwrap().placement;
        let mut placement = 0;
        let mut structure = 0;
        for cz in -100..=100i32 {
            for cx in -100..=100i32 {
                if op.is_placement_chunk(seed, cx, cz) {
                    placement += 1;
                    if data.is_structure_chunk(seed, "pillager_outposts", cx, cz) {
                        structure += 1;
                    }
                }
            }
        }
        assert!(placement > 0);
        assert!(structure < placement, "frequency 0.2 must reduce count ({structure} < {placement})");
        // Roughly 20% survive (allow a wide band for RNG variance).
        let ratio = structure as f64 / placement as f64;
        assert!(ratio < 0.5, "survival ratio {ratio} should be well under half");
    }
}
