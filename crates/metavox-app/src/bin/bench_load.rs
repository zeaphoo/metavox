//! Headless benchmark for the chunk-loading path: worldgen, section snapshot
//! cloning (the per-mesh-job `snapshot_neighborhood` cost), empty-section
//! ratios, and per-column light propagation. No GPU required.

use std::sync::Arc;
use std::time::Instant;

use metavox_render::chunk::{snapshot_column_region, snapshot_neighborhood, ChunkColumn, ChunkSection, ChunkWorld};
use metavox_render::shared::SharedWorld;
use metavox_worldgen::OverworldGenerator;

fn main() {
    let seed = 12345u64;
    let gen = OverworldGenerator::new(
        seed,
        Arc::new(vec![0u32; 65536]),
        Arc::new(vec![0u32; 65536]),
    );

    let sec_y_min = metavox_worldgen::MIN_Y / 16;
    let sec_y_max = (metavox_worldgen::MIN_Y + metavox_worldgen::WORLD_HEIGHT - 1) / 16;
    let n_sec = (sec_y_max - sec_y_min + 1) as usize;

    // ---- 1. Worldgen: generate a 5x5 grid of columns ----
    let radius = 2;
    let mut columns = Vec::new();
    let t = Instant::now();
    for cx in -radius..=radius {
        for cz in -radius..=radius {
            columns.push((cx, cz, gen.generate_column(cx, cz)));
        }
    }
    let gen_ms = t.elapsed().as_secs_f64() * 1000.0;
    println!(
        "generate_column: {} columns in {:.1} ms ({:.2} ms/col)",
        columns.len(),
        gen_ms,
        gen_ms / columns.len() as f64
    );

    // ---- 2. Build ChunkColumns and count non-empty sections ----
    let t = Instant::now();
    let mut chunk_cols = Vec::new();
    let mut non_empty = 0usize;
    for (cx, cz, col) in &columns {
        let start = metavox_worldgen::MIN_Y / 16;
        let end = (metavox_worldgen::MIN_Y + metavox_worldgen::WORLD_HEIGHT - 1) / 16;
        let mut sections = Vec::with_capacity((end - start + 1) as usize);
        for cy in start..=end {
            let world_origin_y = cy * 16;
            let mut blocks = [metavox_core::block::BlockState::AIR; 4096];
            let mut any = false;
            for ly in 0..16i32 {
                let wy = world_origin_y + ly;
                if wy < metavox_worldgen::MIN_Y
                    || wy >= metavox_worldgen::MIN_Y + metavox_worldgen::WORLD_HEIGHT
                {
                    continue;
                }
                for lz in 0..16i32 {
                    for lx in 0..16i32 {
                        let id = col.get(lx as usize, lz as usize, wy);
                        if id.0 != 0 {
                            any = true;
                        }
                        blocks[(lx + lz * 16 + ly * 256) as usize] = metavox_core::block::BlockState {
                            block_id: id,
                            state_data: 0,
                        };
                    }
                }
            }
            if any {
                non_empty += 1;
            }
            sections.push(ChunkSection {
                blocks,
                origin: [*cx * 16, world_origin_y, *cz * 16],
                sky_light: metavox_core::light::DataLayer::new(0),
                block_light: metavox_core::light::DataLayer::new(0),
            });
        }
        chunk_cols.push(ChunkColumn::new(sections, *cx, *cz));
    }
    println!(
        "build columns: {:.1} ms; sections per col: {}; non-empty: {} / {} ({:.0}%)",
        t.elapsed().as_secs_f64() * 1000.0,
        n_sec,
        non_empty,
        chunk_cols.len() * n_sec,
        100.0 * non_empty as f64 / (chunk_cols.len() * n_sec) as f64
    );

    let world = ChunkWorld::new(chunk_cols);

    // ---- 3. snapshot_neighborhood clone cost (the old per-mesh-job cost) ----
    let mut total_bytes = 0usize;
    let t = Instant::now();
    let mut count = 0usize;
    for (cx, cz, _) in &columns {
        for sy in sec_y_min..=sec_y_max {
            let snap = snapshot_neighborhood(&world, *cx, sy, *cz);
            total_bytes += snap.column_count();
            count += 1;
        }
    }
    let snap_ms = t.elapsed().as_secs_f64() * 1000.0;
    println!(
        "snapshot_neighborhood (per-section): {} clones in {:.1} ms ({:.1} us/clone, {:.1} columns avg)",
        count,
        snap_ms,
        snap_ms * 1000.0 / count as f64,
        total_bytes as f64 / count as f64
    );

    // ---- 3b. snapshot_column_region (the new per-column shared snapshot) ----
    let t = Instant::now();
    let mut col_count = 0usize;
    for (cx, cz, _) in &columns {
        let snap = snapshot_column_region(&world, *cx, *cz);
        col_count += snap.column_count();
    }
    let snap2_ms = t.elapsed().as_secs_f64() * 1000.0;
    println!(
        "snapshot_column_region (per-column): {} clones in {:.1} ms ({:.1} us/clone, {:.1} columns avg)",
        columns.len(),
        snap2_ms,
        snap2_ms * 1000.0 / columns.len() as f64,
        col_count as f64 / columns.len() as f64
    );

    // ---- 4. Light: SharedWorld::new (propagates light for every column) ----
    let t = Instant::now();
    let mut sw = SharedWorld::new(world);
    let light_ms = t.elapsed().as_secs_f64() * 1000.0;
    println!(
        "light (SharedWorld::new over {} cols): {:.1} ms ({:.2} ms/col)",
        columns.len(),
        light_ms,
        light_ms / columns.len() as f64
    );

    // Incremental column-add light cost (streaming path).
    let mut sw2 = SharedWorld::empty();
    let t = Instant::now();
    let mut col_count = 0;
    for (cx, cz, _col) in &columns {
        let mut cc = ChunkColumn::new(
            vec![ChunkSection::filled(
                metavox_core::block::BlockState::AIR,
                [*cx * 16, metavox_worldgen::MIN_Y, *cz * 16],
            )],
            *cx,
            *cz,
        );
        // Reuse the real sections
        let real: Vec<ChunkSection> = sw
            .world
            .get_column(*cx, *cz)
            .unwrap()
            .sections()
            .to_vec();
        cc = ChunkColumn::new(real, *cx, *cz);
        sw2.world.add_column(cc);
        sw2.light_new_column(*cx, *cz);
        col_count += 1;
    }
    let inc_ms = t.elapsed().as_secs_f64() * 1000.0;
    println!(
        "light_new_column (streaming add): {} cols in {:.1} ms ({:.2} ms/col)",
        col_count,
        inc_ms,
        inc_ms / col_count as f64
    );
}
