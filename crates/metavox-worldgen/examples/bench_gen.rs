//! Temporary benchmark: time per-column generation and its phases.

use std::sync::Arc;
use std::time::Instant;

use metavox_worldgen::OverworldGenerator;

fn main() {
    let seed: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(12345);
    let n: i32 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(8);

    let t0 = Instant::now();
    let gen = OverworldGenerator::new(seed, Arc::new(vec![0u32; 65536]), Arc::new(vec![0u32; 65536]));
    println!("generator init: {:?}", t0.elapsed());

    // Warm-up (populates any lazy state).
    let _ = gen.generate_column(0, 0);

    let mut total = std::time::Duration::ZERO;
    let r = n;
    let mut count = 0;
    for cx in -r..=r {
        for cz in -r..=r {
            let t = Instant::now();
            let _ = gen.generate_column(cx, cz);
            total += t.elapsed();
            count += 1;
        }
    }
    let per = total / count;
    println!(
        "generated {} columns in {:?} ({:?}/column)",
        count, total, per
    );
}
