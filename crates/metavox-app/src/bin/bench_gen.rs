//! Focused worldgen cost breakdown: base column phases, warm-cache decorated
//! columns (the actual streaming pattern), and the fill phase with vs without
//! the pre-filled NoiseInterpolator.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use metavox_worldgen::feature::data::FeatureLoader;
use metavox_worldgen::feature::decorator::generate_decorated_column;
use metavox_worldgen::OverworldGenerator;

fn main() {
    let seed = 12345u64;
    let gen = OverworldGenerator::new(
        seed,
        Arc::new(vec![0u32; 65536]),
        Arc::new(vec![0u32; 65536]),
    );

    // ---- Base column phase breakdown ----
    // Re-implement generate_column's phases with timers by calling the public
    // pieces: density fill via a fresh column is the whole function, so instead
    // time N consecutive columns and report per-column.
    let n = 10;
    let t = Instant::now();
    for cx in 0..n {
        let _ = gen.generate_column(cx, 0);
    }
    let el = t.elapsed().as_secs_f64() * 1000.0;
    println!(
        "generate_column: {} cols in {:.1} ms ({:.2} ms/col)",
        n,
        el,
        el / n as f64
    );

    // ---- Warm-cache decorated columns (streaming pattern) ----
    let data = FeatureLoader::from_default().load();
    let mut cache: HashMap<(i32, i32), std::sync::Arc<metavox_worldgen::surface::ColumnBuffer>> = HashMap::new();
    let mut times = Vec::new();
    for cx in 0..6i32 {
        let t = Instant::now();
        let _ = generate_decorated_column(&gen, &data, seed as i64, cx, 0, &mut cache, None);
        times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!("decorated columns (warm cache): {:?}", times.iter().map(|t| format!("{t:.1}")).collect::<Vec<_>>());
    let tail = &times[1..];
    if !tail.is_empty() {
        println!(
            "  steady-state: {:.2} ms/col (first {:.1} ms)",
            tail.iter().sum::<f64>() / tail.len() as f64,
            times[0]
        );
    }
}
