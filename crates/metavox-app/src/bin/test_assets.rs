//! CLI test — verifies asset loading, model resolution, and mesh building
//! without requiring a GPU/display.

use metavox_asset::model::ModelResolver;
use metavox_asset::texture::{decode_png, SimpleAtlas};
use metavox_asset::AssetSystem;
use metavox_core::block::BlockState;
use metavox_render::chunk::{ChunkColumn, ChunkMeshBuilder, ChunkSection};

fn main() -> Result<(), anyhow::Error> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("info".parse().unwrap()),
        )
        .init();

    let asset_dir = std::env::var("METAVOX_ASSETS").unwrap_or_else(|_| {
        "../.links/minecraft_client_1.21.11/assets/minecraft".to_string()
    });

    let assets = AssetSystem::from_dir(&asset_dir)?;
    tracing::info!("Loaded assets from {}", asset_dir);

    // Build atlas
    let textures = [
        "textures/block/stone.png",
        "textures/block/dirt.png",
        "textures/block/grass_block_top.png",
        "textures/block/grass_block_side.png",
    ];

    let mut atlas = SimpleAtlas::new(256, 256);
    let mut cursor = (0u32, 0u32, 0u32);

    for path in &textures {
        let data = assets.read(path)?;
        let img = decode_png(&data)?;
        atlas.add_texture(path, &img, &mut cursor);
    }

    tracing::info!(
        "Atlas: {}x{}, {} entries",
        atlas.width,
        atlas.height,
        atlas.entries.len()
    );

    // Resolve models
    let mut resolver = ModelResolver::new(&assets);
    let stone = resolver.resolve("models/block/stone.json")?.clone();
    let dirt = resolver.resolve("models/block/dirt.json")?.clone();
    tracing::info!(
        "Stone model: {} elements, {} faces, tint={}",
        stone.elements.len(),
        stone.elements.first().map_or(0, |e| e.faces.len()),
        stone.has_tint
    );

    // Build test chunk
    let mut blocks = [BlockState::AIR; 4096];
    for y in 0..16i32 {
        for z in 0..16i32 {
            for x in 0..16i32 {
                blocks[(x + z * 16 + y * 256) as usize] = BlockState {
                    block_id: metavox_core::block::BlockId(1), // stone
                    state_data: 0,
                };
            }
        }
    }

    let section = ChunkSection {
        blocks,
        origin: [0, 0, 0],
        sky_light: metavox_core::light::DataLayer::new(0),
        block_light: metavox_core::light::DataLayer::new(0),
    };

    let models: Vec<_> = vec![None, Some(stone), Some(dirt)];

    let column = ChunkColumn::new(vec![section], 0, 0);
    let world = metavox_render::chunk::ChunkWorld::new(vec![column]);
    let builder = ChunkMeshBuilder::new(&world, &models, &atlas.entries);
    let (mesh_builder, _translucent) = builder.build();

    tracing::info!(
        "Chunk mesh: {} vertices, {} indices",
        mesh_builder.vertices.len(),
        mesh_builder.indices.len()
    );

    // A solid 16x16x16 chunk has internal faces culled, visible faces:
    // Bottom: 16*16=256 quads, Top: 16*16=256, 4 sides: 4*16*16=1024
    // Total: ~1536 quads = 6144 vertices, 9216 indices
    let expected_min_quads = 256 + 256 + 1024; // 1536
    let actual_quads = mesh_builder.indices.len() / 6;
    tracing::info!(
        "Quads: {} (expected ~{})",
        actual_quads,
        expected_min_quads
    );

    assert!(
        actual_quads >= expected_min_quads,
        "Too few quads: {} < {}",
        actual_quads,
        expected_min_quads
    );
    assert!(
        actual_quads <= expected_min_quads + 100,
        "Too many quads: {} > {}",
        actual_quads,
        expected_min_quads + 100
    );

    tracing::info!("All checks passed!");
    Ok(())
}
