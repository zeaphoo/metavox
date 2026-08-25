//! Cost of cold vs warm biome sampling (drives decoration biome filters).
use std::sync::Arc;
use std::time::Instant;
use metavox_worldgen::OverworldGenerator;

fn main() {
    let gen = OverworldGenerator::new(12345u64, Arc::new(vec![0u32; 65536]), Arc::new(vec![0u32; 65536]));
    // Cold: distinct cells, one each.
    let t = Instant::now();
    let mut acc = 0usize;
    for i in 0..2000i32 {
        acc += gen.biome_at_block(i * 4 + (i % 7), 64, i * 4 + (i % 13)).len();
    }
    let cold = t.elapsed().as_secs_f64() * 1000.0;
    println!("2000 cold biome samples: {cold:.1} ms ({:.1} us/sample) acc={acc}", cold * 1000.0 / 2000.0);
    // Warm: same cells again.
    let t = Instant::now();
    for i in 0..2000i32 {
        acc += gen.biome_at_block(i * 4 + (i % 7), 64, i * 4 + (i % 13)).len();
    }
    let warm = t.elapsed().as_secs_f64() * 1000.0;
    println!("2000 warm biome samples: {warm:.1} ms ({:.3} us/sample)", warm * 1000.0 / 2000.0);
}
