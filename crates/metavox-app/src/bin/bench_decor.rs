//! Quick profiling harness for decorated column generation.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use metavox_worldgen::feature::data::FeatureLoader;
use metavox_worldgen::feature::decorator::generate_decorated_column;
use metavox_worldgen::surface::ColumnBuffer;
use metavox_worldgen::OverworldGenerator;

fn main() {
    let t0 = Instant::now();
    let data = FeatureLoader::from_default().load();
    println!("load data: {:?}", t0.elapsed());

    let seed = 12345u64;
    let t0 = Instant::now();
    let gen = OverworldGenerator::new(seed, Arc::new(vec![0u32; 65536]), Arc::new(vec![0u32; 65536]));
    println!("gen ctor: {:?}", t0.elapsed());

    // Time a single base column.
    let t0 = Instant::now();
    let _ = gen.generate_column(0, 0);
    println!("one base column: {:?}", t0.elapsed());

    // Time decorated columns for a line of chunks (cache warm after first).
    let mut cache: HashMap<(i32, i32), std::sync::Arc<ColumnBuffer>> = HashMap::new();
    let t0 = Instant::now();
    let _ = generate_decorated_column(&gen, &data, seed as i64, 0, 0, &mut cache, None);
    println!("first decorated column (cold cache): {:?}", t0.elapsed());

    // Phase 1: survey which biomes exist around spawn.
    let mut seen: std::collections::HashMap<&'static str, (i32, i32)> = std::collections::HashMap::new();
    for cz in -24..=24i32 {
        for cx in -24..=24i32 {
            let b = gen.biome_at_block(cx * 16 + 8, 80, cz * 16 + 8);
            seen.entry(b).or_insert((cx, cz));
        }
    }
    let mut biomes: Vec<_> = seen.iter().collect();
    biomes.sort();
    println!("biomes near spawn: {:?}", biomes);

    // Pick up to 4 chunks from land biomes that carry trees/grass.
    let vegetated = ["plains", "forest", "birch_forest", "flower_forest", "taiga", "old_growth_spruce_taiga", "old_growth_pine_taiga", "swamp", "jungle", "savanna", "meadow", "sunflower_plains"];
    let mut targets: Vec<(i32, i32, &'static str)> = Vec::new();
    for (&b, &(cx, cz)) in seen.iter() {
        if vegetated.contains(&b) {
            targets.push((cx, cz, b));
            if targets.len() >= 5 {
                break;
            }
        }
    }
    println!("found vegetated chunks: {:?}", targets);

    let n = targets.len() as u32;
    let t0 = Instant::now();
    let mut veg_total = 0u64;
    let mut ore_total = 0u64;
    let mut cave_total = 0u64;
    for &(cx, cz, biome) in &targets {
        let col = generate_decorated_column(&gen, &data, seed as i64, cx, cz, &mut cache, None);
        let veg = col.blocks.iter().filter(|b| (29..=52).contains(&b.0)).count();
        let logs = col.blocks.iter().filter(|b| (29..=31).contains(&b.0)).count();
        let leaves = col.blocks.iter().filter(|b| (32..=34).contains(&b.0)).count();
        let plants = col.blocks.iter().filter(|b| (35..=52).contains(&b.0)).count();
        let ore = col.blocks.iter().filter(|b| (53..=68).contains(&b.0)).count();
        // Cave air: AIR strictly below the topmost solid block of each sub-column.
        let mut cave = 0u64;
        for lz in 0..16usize {
            for lx in 0..16usize {
                let mut top_solid = None;
                for y in (col.min_y..(col.min_y + col.height)).rev() {
                    if col.get(lx, lz, y).0 != 0 {
                        top_solid = Some(y);
                        break;
                    }
                }
                if let Some(top) = top_solid {
                    for y in col.min_y..top {
                        if col.get(lx, lz, y).0 == 0 {
                            cave += 1;
                        }
                    }
                }
            }
        }
        veg_total += veg as u64;
        ore_total += ore as u64;
        cave_total += cave;
        println!("  chunk ({cx},{cz}) [{biome}]: veg={veg} (logs={logs} leaves={leaves} plants={plants}) ore={ore} cave_air={cave}");
    }
    let el = t0.elapsed();
    if n > 0 {
        println!("{} decorated columns: {:?} ({:?}/chunk)", n, el, el / n);
    }
    println!("vegetation blocks total: {}", veg_total);
    println!("ore blocks total: {}", ore_total);
    println!("cave air blocks total: {}", cave_total);

    // Depth/type sanity check on the first target column.
    if let Some(&(cx, cz, _)) = targets.first() {
        let col = generate_decorated_column(&gen, &data, seed as i64, cx, cz, &mut cache, None);
        let names = [
            (53, "coal"), (54, "deepslate_coal"), (55, "iron"), (56, "deepslate_iron"),
            (57, "copper"), (58, "deepslate_copper"), (59, "gold"), (60, "deepslate_gold"),
            (61, "redstone"), (62, "deepslate_redstone"), (63, "lapis"), (64, "deepslate_lapis"),
            (65, "diamond"), (66, "deepslate_diamond"), (67, "emerald"), (68, "deepslate_emerald"),
        ];
        println!("ore breakdown for chunk ({cx},{cz}):");
        for (id, name) in names {
            let ys: Vec<i32> = col.blocks.iter().enumerate()
                .filter(|(_, b)| b.0 == id)
                .map(|(idx, _)| (idx as i32 % 384) + (-64))
                .collect();
            if !ys.is_empty() {
                let mn = ys.iter().min().unwrap();
                let mx = ys.iter().max().unwrap();
                println!("  {name}: n={} y=[{mn}..{mx}]", ys.len());
            }
        }
    }
}
