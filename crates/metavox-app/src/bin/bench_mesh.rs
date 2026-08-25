//! Headless benchmark — measures the CPU cost of section meshing
//! (`ChunkMeshBuilder::build_section`) on real generated terrain, without a
//! GPU. Used to decide whether meshing needs to move off the main thread.

use std::sync::Arc;

use metavox_asset::model::{BakedBlockModel, ModelResolver};
use metavox_asset::texture::{decode_png, first_frame, SimpleAtlas};
use metavox_asset::AssetSystem;
use metavox_core::block::BlockState;
use metavox_render::chunk::{ChunkColumn, ChunkMeshBuilder, ChunkSection, ChunkWorld};
use metavox_worldgen::OverworldGenerator;

fn collect_texture_paths(models: &[Option<BakedBlockModel>]) -> Vec<String> {
    let mut paths = std::collections::BTreeSet::new();
    for model in models.iter().flatten() {
        for element in &model.elements {
            for face in &element.faces {
                let path = face.texture.strip_prefix("minecraft:").unwrap_or(&face.texture);
                paths.insert(format!("textures/{}.png", path));
            }
        }
    }
    paths.into_iter().collect()
}

fn main() -> Result<(), anyhow::Error> {
    let asset_dir = std::env::var("METAVOX_ASSETS").unwrap_or_else(|_| {
        "../.links/minecraft_client_1.21.11/assets/minecraft".to_string()
    });
    let assets = AssetSystem::from_dir(&asset_dir)?;

    let mut resolver = ModelResolver::new(&assets);
    let mut resolve = |name: &str| -> Option<BakedBlockModel> {
        resolver.resolve(&format!("models/block/{name}.json")).ok().cloned()
    };
    let models: Vec<Option<BakedBlockModel>> = vec![
        None, resolve("stone"), resolve("dirt"), resolve("grass_block"), resolve("water"),
        resolve("bedrock"), resolve("sand"), resolve("gravel"), resolve("calcite"),
        resolve("coarse_dirt"), resolve("deepslate"), resolve("ice"), resolve("mud"),
        resolve("mycelium"), resolve("orange_terracotta"), resolve("packed_ice"),
        resolve("podzol"), resolve("powder_snow"), resolve("red_sand"),
        resolve("red_sandstone"), resolve("sandstone"), resolve("snow_block"),
        resolve("terracotta"), resolve("white_terracotta"), resolve("yellow_terracotta"),
        resolve("brown_terracotta"), resolve("red_terracotta"),
        resolve("light_gray_terracotta"), resolve("lava"),
    ];

    let mut atlas = SimpleAtlas::new(512, 512);
    let mut cursor = (0u32, 0u32, 0u32);
    for tex_path in collect_texture_paths(&models) {
        if let Ok(data) = assets.read(&tex_path) {
            if let Ok(img) = decode_png(&data) {
                let img = first_frame(img);
                atlas.add_texture(&tex_path, &img, &mut cursor);
            }
        }
    }

    // Generate real terrain columns.
    let radius = 2;
    let gen = OverworldGenerator::new(12345, Arc::new(vec![0u32; 65536]), Arc::new(vec![0u32; 65536]));
    let sec_y_min = metavox_worldgen::MIN_Y / 16;
    let sec_y_max = (metavox_worldgen::MIN_Y + metavox_worldgen::WORLD_HEIGHT - 1) / 16;
    let mut columns = Vec::new();
    for cx in -radius..=radius {
        for cz in -radius..=radius {
            let col = gen.generate_column(cx, cz);
            let mut sections = Vec::new();
            for cy in sec_y_min..=sec_y_max {
                let origin_y = cy * 16;
                let mut blocks = [BlockState::AIR; 4096];
                for ly in 0..16i32 {
                    let wy = origin_y + ly;
                    if wy < metavox_worldgen::MIN_Y
                        || wy >= metavox_worldgen::MIN_Y + metavox_worldgen::WORLD_HEIGHT
                    {
                        continue;
                    }
                    for lz in 0..16usize {
                        for lx in 0..16usize {
                            let id = col.get(lx, lz, wy);
                            blocks[lx + lz * 16 + (ly as usize) * 256] = BlockState {
                                block_id: id,
                                state_data: metavox_core::registry::default_state_data(id.0),
                            };
                        }
                    }
                }
                sections.push(ChunkSection {
                    blocks,
                    origin: [cx * 16, origin_y, cz * 16],
                    sky_light: metavox_core::light::DataLayer::new(0),
                    block_light: metavox_core::light::DataLayer::new(0),
                });
            }
            columns.push(ChunkColumn::new(sections, cx, cz));
        }
    }
    let world = ChunkWorld::new(columns);

    // Diagnose terrain relief: print min/max topmost non-air height.
    {
        let mut min_h = i32::MAX;
        let mut max_h = i32::MIN;
        for column in world.columns() {
            for section in column.sections() {
                for ly in (0..16i32).rev() {
                    let mut found = false;
                    for i in 0..256usize {
                        if !section.blocks[i + (ly as usize) * 256].is_air() {
                            let h = section.origin[1] + ly;
                            min_h = min_h.min(h);
                            max_h = max_h.max(h);
                            found = true;
                            break;
                        }
                    }
                    if found {
                        break;
                    }
                }
            }
        }
        println!("surface height range: {min_h} ..= {max_h}");
    }

    // Mesh every section, timing each, classified by quads emitted (real work).
    let mut builder = ChunkMeshBuilder::new(&world, &models, &atlas.entries);
    let mut air = (0usize, std::time::Duration::ZERO);
    let mut solid = (0usize, std::time::Duration::ZERO);
    let mut surface = (0usize, std::time::Duration::ZERO);
    for column in world.columns() {
        for section in column.sections() {
            let t = std::time::Instant::now();
            let (opaque, translucent) = builder.build_section(section);
            let d = t.elapsed();
            let quads = (opaque.indices.len() + translucent.indices.len()) / 6;
            let non_air = section.blocks.iter().filter(|b| !b.is_air()).count();
            let cat = if quads == 0 && non_air == 0 {
                &mut air
            } else if quads == 0 {
                &mut solid
            } else {
                &mut surface
            };
            cat.0 += 1;
            cat.1 += d;
        }
    }

    let report = |name: &str, (n, d): &(usize, std::time::Duration)| {
        if *n > 0 {
            println!(
                "{name:>8}: {:5} sections, {:8.2} ms total, {:8.1} us/section",
                n,
                d.as_secs_f64() * 1000.0,
                d.as_secs_f64() * 1e6 / *n as f64
            );
        }
    };
    report("air", &air);
    report("solid", &solid);
    report("surface", &surface);
    let total_n = air.0 + solid.0 + surface.0;
    let total_d = air.1 + solid.1 + surface.1;
    println!(
        "{:>8}: {:5} sections, {:8.2} ms total, {:8.1} us/section",
        "total",
        total_n,
        total_d.as_secs_f64() * 1000.0,
        total_d.as_secs_f64() * 1e6 / total_n as f64
    );
    Ok(())
}
