//! Replicates the streaming worker's steady-state per-chunk pipeline with
//! per-phase timing: base cache fill, 5x5 local clone, 9 decoration passes,
//! builtin structures, merge.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use metavox_worldgen::feature::data::FeatureLoader;
use metavox_worldgen::feature::decorator::decorate_region;
use metavox_worldgen::feature::region::DecorationRegion;
use metavox_worldgen::structure::pieces::place_builtin_structures;
use metavox_worldgen::surface::ColumnBuffer;
use metavox_worldgen::OverworldGenerator;

fn main() {
    let seed = 12345u64;
    let gen = OverworldGenerator::new(
        seed,
        Arc::new(vec![0u32; 65536]),
        Arc::new(vec![0u32; 65536]),
    );
    let data = FeatureLoader::from_default().load();
    let decor_seed = seed as i64;

    // Warm the shared 5x5 base cache around (0,0).
    let mut base: HashMap<(i32, i32), Arc<ColumnBuffer>> = HashMap::new();
    for bx in -2..=2i32 {
        for bz in -2..=2i32 {
            base.insert((bx, bz), Arc::new(gen.generate_column(bx, bz)));
        }
    }

    // Stream consecutive chunks eastward; the cache stays warm (step of 1
    // reuses 20 of 25 columns).
    for cx in 1..6i32 {
        let cz = 0i32;
        let mut t_gen = 0.0;
        let mut t_clone = 0.0;
        let mut t_passes = 0.0;
        let mut t_struct = 0.0;

        let t = Instant::now();
        for bx in (cx - 2)..=(cx + 2) {
            for bz in (cz - 2)..=(cz + 2) {
                base.entry((bx, bz)).or_insert_with(|| Arc::new(gen.generate_column(bx, bz)));
            }
        }
        t_gen = t.elapsed().as_secs_f64() * 1000.0;

        // Local 5x5 clone (the streamer clones into `local`).
        let t = Instant::now();
        let mut local: HashMap<(i32, i32), Arc<ColumnBuffer>> = HashMap::new();
        for bx in (cx - 2)..=(cx + 2) {
            for bz in (cz - 2)..=(cz + 2) {
                local.insert((bx, bz), Arc::clone(&base[&(bx, bz)]));
            }
        }
        t_clone = t.elapsed().as_secs_f64() * 1000.0;

        // 9 decoration passes (decorate_from_base).
        let mut merged_writes = 0usize;
        let t = Instant::now();
        let mut passes: Vec<(i32, i32)> = vec![(cx, cz)];
        for dx in -1..=1i32 {
            for dz in -1..=1i32 {
                if dx != 0 || dz != 0 {
                    passes.push((cx + dx, cz + dz));
                }
            }
        }
        for (nx, nz) in &passes {
            let mut columns = Vec::with_capacity(9);
            for dz in -1..=1i32 {
                for dx in -1..=1i32 {
                    columns.push(Arc::clone(&base[&(nx + dx, nz + dz)]));
                }
            }
            let mut region = DecorationRegion::from_shared(*nx, *nz, columns);
            let writes = decorate_region(&gen, &data, decor_seed, *nx, *nz, &mut region);
            merged_writes += writes.len();
        }
        t_passes = t.elapsed().as_secs_f64() * 1000.0;

        // Structures.
        let mut out = base[&(cx, cz)].as_ref().clone();
        let t = Instant::now();
        place_builtin_structures(&gen, seed as i64, cx, cz, &base, &mut out);
        t_struct = t.elapsed().as_secs_f64() * 1000.0;

        println!(
            "chunk ({cx},{cz}): base={t_gen:.0}ms clone={t_clone:.1}ms passes={t_passes:.0}ms struct={t_struct:.0}ms writes={merged_writes} total={:.0}ms",
            t_gen + t_clone + t_passes + t_struct
        );
    }
}
