//! Anvil chunk NBT codec — MC's `SerializableChunkData` format.
//!
//! Converts between metavox `ChunkColumn` and MC's chunk NBT representation:
//! paletted block states, per-section biomes, and heightmaps. Reads and writes
//! are format-compatible with Minecraft 1.21.11 (DataVersion 4671).

use std::collections::HashMap;
use std::sync::LazyLock;

use metavox_core::block::{BlockId, BlockState};
use metavox_render::chunk::{ChunkColumn, ChunkSection};
use metavox_worldgen::{blocks, MIN_Y, WORLD_HEIGHT};

use crate::nbt::{NbtCompound, NbtTag};
use crate::palette::{pack_indices, PalettedContainer};

/// MC data version for 1.21.11.
pub const DATA_VERSION: i32 = 4671;
/// MC version name written to level.dat.
pub const MC_VERSION_NAME: &str = "1.21.11";
/// Lowest section Y in the overworld (-64 / 16).
pub const SECTION_Y_MIN: i32 = MIN_Y / 16;
/// Highest section Y in the overworld ((-64 + 384 - 1) / 16).
pub const SECTION_Y_MAX: i32 = (MIN_Y + WORLD_HEIGHT - 1) / 16;
/// Biome written for every section (metavox does not store biomes).
const DEFAULT_BIOME: &str = "minecraft:plains";
/// Bits per heightmap entry: ceillog2(WORLD_HEIGHT + 1) = 9.
const HEIGHTMAP_BITS: u8 = 9;

// ── Block name mapping ──────────────────────────────────────────────

/// Registry block name for each metavox `BlockId` (index = id). Double plants
/// appear twice: the lower and upper halves share the same registry name and
/// are distinguished by the `half` block-state property.
const BLOCK_NAMES: [&str; 89] = [
    "air",                    // 0
    "stone",                  // 1
    "dirt",                   // 2
    "grass_block",            // 3
    "water",                  // 4
    "bedrock",                // 5
    "sand",                   // 6
    "gravel",                 // 7
    "calcite",                // 8
    "coarse_dirt",            // 9
    "deepslate",              // 10
    "ice",                    // 11
    "mud",                    // 12
    "mycelium",               // 13
    "orange_terracotta",      // 14
    "packed_ice",             // 15
    "podzol",                 // 16
    "powder_snow",            // 17
    "red_sand",               // 18
    "red_sandstone",          // 19
    "sandstone",              // 20
    "snow_block",             // 21
    "terracotta",             // 22
    "white_terracotta",       // 23
    "yellow_terracotta",      // 24
    "brown_terracotta",       // 25
    "red_terracotta",         // 26
    "light_gray_terracotta",  // 27
    "lava",                   // 28
    "oak_log",                // 29
    "birch_log",              // 30
    "spruce_log",             // 31
    "oak_leaves",             // 32
    "birch_leaves",           // 33
    "spruce_leaves",          // 34
    "short_grass",            // 35
    "fern",                   // 36
    "tall_grass",             // 37 (lower)
    "tall_grass",             // 38 (upper)
    "large_fern",             // 39 (lower)
    "large_fern",             // 40 (upper)
    "dandelion",              // 41
    "poppy",                  // 42
    "oak_sapling",            // 43
    "birch_sapling",          // 44
    "spruce_sapling",         // 45
    "azure_bluet",            // 46
    "oxeye_daisy",            // 47
    "cornflower",             // 48
    "orange_tulip",           // 49
    "red_tulip",              // 50
    "pink_tulip",             // 51
    "white_tulip",            // 52
    "coal_ore",               // 53
    "deepslate_coal_ore",     // 54
    "iron_ore",               // 55
    "deepslate_iron_ore",     // 56
    "copper_ore",             // 57
    "deepslate_copper_ore",   // 58
    "gold_ore",               // 59
    "deepslate_gold_ore",     // 60
    "redstone_ore",           // 61
    "deepslate_redstone_ore", // 62
    "lapis_ore",              // 63
    "deepslate_lapis_ore",    // 64
    "diamond_ore",            // 65
    "deepslate_diamond_ore",  // 66
    "emerald_ore",            // 67
    "deepslate_emerald_ore",  // 68
    "clay",                   // 69
    "snow",                   // 70 (snow layer)
    "seagrass",               // 71
    "tall_seagrass",          // 72 (lower)
    "tall_seagrass",          // 73 (upper)
    "kelp",                   // 74
    "kelp_plant",             // 75
    "brown_mushroom_block",   // 76
    "red_mushroom_block",     // 77
    "mushroom_stem",          // 78
    "netherrack",             // 79
    "soul_sand",              // 80
    "soul_soil",              // 81
    "basalt",                 // 82
    "blackstone",             // 83
    "crimson_nylium",         // 84
    "warped_nylium",          // 85
    "nether_wart_block",      // 86
    "warped_wart_block",      // 87
    "end_stone",              // 88
];

/// Block ids that represent the upper half of a double plant.
const UPPER_HALF_IDS: [u16; 3] = [38, 40, 73];

/// Reverse map: registry name → lower (base) block id. Duplicate names keep
/// the first (lower-half) entry.
static NAME_TO_ID: LazyLock<HashMap<&'static str, u16>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    for (idx, &name) in BLOCK_NAMES.iter().enumerate() {
        m.entry(name).or_insert(idx as u16);
    }
    m
});

/// Build a `block_states` palette entry compound for a block id:
/// `{Name: "minecraft:xxx", Properties?: {half: "upper"}}`. Unknown ids map to
/// air rather than panicking.
fn palette_entry(id: BlockId) -> NbtCompound {
    let mut c = NbtCompound::new();
    let name = BLOCK_NAMES.get(id.0 as usize).copied().unwrap_or("air");
    c.insert("Name".into(), NbtTag::String(format!("minecraft:{}", name)));
    if UPPER_HALF_IDS.contains(&id.0) {
        let mut props = NbtCompound::new();
        props.insert("half".into(), NbtTag::String("upper".into()));
        c.insert("Properties".into(), NbtTag::Compound(props));
    }
    c
}

/// Resolve a palette entry compound back to a `BlockId`. Unknown names map to
/// AIR. Double plants read their half from `Properties`.
fn entry_to_block_id(entry: &NbtCompound) -> BlockId {
    let Some(name) = entry.get("Name").and_then(|t| t.as_string()) else {
        return BlockId(0);
    };
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    let Some(&base) = NAME_TO_ID.get(n) else {
        return BlockId(0);
    };
    // Double plants: upper half is base + 1.
    if matches!(base, 37 | 39 | 72) {
        if let Some(props) = entry.get("Properties").and_then(|t| t.as_compound()) {
            if props.get("half").and_then(|t| t.as_string()) == Some("upper") {
                return BlockId(base + 1);
            }
        }
    }
    BlockId(base)
}

// ── block_states ────────────────────────────────────────────────────

/// Serialize a section's 4096 blocks into an MC `block_states` compound.
fn block_states_to_nbt(blocks: &[BlockState; 4096]) -> NbtCompound {
    let mut ids = [0u16; 4096];
    for i in 0..4096 {
        ids[i] = blocks[i].block_id.0;
    }
    let pc = PalettedContainer::from_blocks(&ids);

    let mut c = NbtCompound::new();
    let palette_nbt: Vec<NbtTag> = pc
        .palette
        .iter()
        .map(|&id| NbtTag::Compound(palette_entry(BlockId(id))))
        .collect();
    c.insert("palette".into(), NbtTag::List(palette_nbt));
    if !pc.data.is_empty() {
        c.insert("data".into(), NbtTag::LongArray(pc.data));
    }
    c
}

/// Deserialize an MC `block_states` compound into 4096 blocks. Missing or
/// malformed fields yield AIR rather than failing.
fn block_states_from_nbt(c: &NbtCompound) -> [BlockState; 4096] {
    let mut blocks = [BlockState::AIR; 4096];
    let Some(palette_list) = c.get("palette").and_then(|t| t.as_list()) else {
        return blocks;
    };
    let palette: Vec<u16> = palette_list
        .iter()
        .map(|t| match t {
            NbtTag::Compound(entry) => entry_to_block_id(entry).0,
            _ => 0,
        })
        .collect();

    if palette.is_empty() {
        return blocks;
    }
    if palette.len() == 1 {
        let id = BlockId(palette[0]);
        for b in blocks.iter_mut() {
            *b = BlockState { block_id: id, state_data: metavox_core::registry::default_state_data(id.0) };
        }
        return blocks;
    }

    let bits = ceil_log2(palette.len() as u32).max(4).min(15) as u8;
    let data = match c.get("data") {
        Some(NbtTag::LongArray(arr)) => arr.clone(),
        _ => Vec::new(),
    };
    let pc = PalettedContainer { palette, bits_per_entry: bits, data };
    let ids = pc.to_blocks();
    for i in 0..4096 {
        let id = ids[i];
        blocks[i] = BlockState { block_id: BlockId(id), state_data: metavox_core::registry::default_state_data(id) };
    }
    blocks
}

// ── sections ────────────────────────────────────────────────────────

/// Serialize one section. Returns None for all-air sections (MC omits them).
fn section_to_nbt(section: &ChunkSection) -> Option<NbtCompound> {
    if section.blocks.iter().all(|b| b.is_air()) {
        return None;
    }
    let mut c = NbtCompound::new();
    let cy = section.origin[1].div_euclid(16);
    c.insert("Y".into(), NbtTag::Byte(cy as i8));
    let count = section.blocks.iter().filter(|b| !b.is_air()).count() as i16;
    c.insert("block_count".into(), NbtTag::Short(count));
    c.insert("block_states".into(), NbtTag::Compound(block_states_to_nbt(&section.blocks)));
    c.insert("biomes".into(), NbtTag::Compound(biomes_to_nbt()));

    if section.block_light.data().is_some() {
        let bytes = section.block_light.data().unwrap();
        c.insert("BlockLight".into(), NbtTag::ByteArray(bytes.iter().map(|&b| b as i8).collect()));
    }
    if section.sky_light.data().is_some() {
        let bytes = section.sky_light.data().unwrap();
        c.insert("SkyLight".into(), NbtTag::ByteArray(bytes.iter().map(|&b| b as i8).collect()));
    }

    Some(c)
}

/// Deserialize one section. A missing `block_states` yields an all-air section.
fn section_from_nbt(c: &NbtCompound, cx: i32, cz: i32) -> Option<ChunkSection> {
    let cy = c.get("Y").and_then(|t| t.as_byte())? as i32;
    let origin = [cx * 16, cy * 16, cz * 16];
    let blocks = match c.get("block_states").and_then(|t| t.as_compound()) {
        Some(bs) => block_states_from_nbt(bs),
        None => [BlockState::AIR; 4096],
    };

    let block_light = match c.get("BlockLight") {
        Some(NbtTag::ByteArray(arr)) if arr.len() == 2048 => {
            let mut bytes = [0u8; 2048];
            for (i, &b) in arr.iter().enumerate() {
                bytes[i] = b as u8;
            }
            metavox_core::light::DataLayer::from_bytes(bytes)
        }
        _ => metavox_core::light::DataLayer::new(0),
    };

    let sky_light = match c.get("SkyLight") {
        Some(NbtTag::ByteArray(arr)) if arr.len() == 2048 => {
            let mut bytes = [0u8; 2048];
            for (i, &b) in arr.iter().enumerate() {
                bytes[i] = b as u8;
            }
            metavox_core::light::DataLayer::from_bytes(bytes)
        }
        _ => metavox_core::light::DataLayer::new(0),
    };

    Some(ChunkSection {
        blocks,
        origin,
        sky_light,
        block_light,
    })
}

/// Single-value biome palette (`minecraft:plains`), no packed data.
fn biomes_to_nbt() -> NbtCompound {
    let mut c = NbtCompound::new();
    c.insert(
        "palette".into(),
        NbtTag::List(vec![NbtTag::String(DEFAULT_BIOME.into())]),
    );
    c
}

// ── chunk ───────────────────────────────────────────────────────────

/// Serialize a full chunk column into MC's top-level chunk NBT (no `Level`
/// wrapper). Empty sections are omitted; light data is intentionally not
/// written so MC recomputes it on first load.
pub fn chunk_to_nbt(column: &ChunkColumn) -> NbtCompound {
    let mut c = NbtCompound::new();
    c.insert("DataVersion".into(), NbtTag::Int(DATA_VERSION));
    c.insert("xPos".into(), NbtTag::Int(column.cx()));
    c.insert("yPos".into(), NbtTag::Int(SECTION_Y_MIN));
    c.insert("zPos".into(), NbtTag::Int(column.cz()));
    c.insert("Status".into(), NbtTag::String("minecraft:full".into()));
    c.insert("isLightOn".into(), NbtTag::Byte(1));
    c.insert("LastUpdate".into(), NbtTag::Long(0));
    c.insert("InhabitedTime".into(), NbtTag::Long(0));

    let mut sections = Vec::new();
    for sec in column.sections() {
        if let Some(nbt) = section_to_nbt(sec) {
            sections.push(NbtTag::Compound(nbt));
        }
    }
    c.insert("sections".into(), NbtTag::List(sections));

    c.insert("block_entities".into(), NbtTag::List(Vec::new()));
    c.insert("block_ticks".into(), NbtTag::List(Vec::new()));
    c.insert("fluid_ticks".into(), NbtTag::List(Vec::new()));

    c.insert("Heightmaps".into(), NbtTag::Compound(heightmaps_to_nbt(column)));
    c
}

/// Deserialize a chunk column from MC's top-level chunk NBT. Rebuilds all
/// sections from `SECTION_Y_MIN..=SECTION_Y_MAX`, filling any that are absent
/// with air so `set_block_at` works everywhere.
pub fn chunk_from_nbt(c: &NbtCompound) -> Option<ChunkColumn> {
    let cx = c.get("xPos").and_then(|t| t.as_int())?;
    let cz = c.get("zPos").and_then(|t| t.as_int())?;

    let mut by_y: HashMap<i32, ChunkSection> = HashMap::new();
    if let Some(list) = c.get("sections").and_then(|t| t.as_list()) {
        for item in list {
            if let NbtTag::Compound(sc) = item {
                if let Some(sec) = section_from_nbt(sc, cx, cz) {
                    let cy = sec.origin[1].div_euclid(16);
                    by_y.insert(cy, sec);
                }
            }
        }
    }

    let mut sections = Vec::with_capacity((SECTION_Y_MAX - SECTION_Y_MIN + 1) as usize);
    for cy in SECTION_Y_MIN..=SECTION_Y_MAX {
        let sec = by_y
            .remove(&cy)
            .unwrap_or_else(|| ChunkSection::filled(BlockState::AIR, [cx * 16, cy * 16, cz * 16]));
        sections.push(sec);
    }

    Some(ChunkColumn::new(sections, cx, cz))
}

// ── heightmaps ──────────────────────────────────────────────────────

fn is_leaves(id: BlockId) -> bool {
    (blocks::OAK_LEAVES.0..=blocks::SPRUCE_LEAVES.0).contains(&id.0)
}

/// OCEAN_FLOOR ignores fluids, replaceable vegetation, and snow layers.
fn stops_ocean_floor(id: BlockId) -> bool {
    if id.0 == blocks::AIR.0 || blocks::is_fluid(id) {
        return false;
    }
    if (blocks::SHORT_GRASS.0..=blocks::WHITE_TULIP.0).contains(&id.0) {
        return false;
    }
    if (blocks::SEAGRASS.0..=blocks::KELP_PLANT.0).contains(&id.0) {
        return false;
    }
    id.0 != blocks::SNOW.0
}

/// Pack one heightmap into 37 longs (9 bits × 256 entries). Each entry is
/// `highestY + 1 - MIN_Y` for the column at index `x + z*16`.
fn heightmap_longs(column: &ChunkColumn, pred: impl Fn(BlockId) -> bool) -> Vec<i64> {
    let mut heights = [0u16; 256];
    for z in 0..16i32 {
        for x in 0..16i32 {
            let wx = column.cx() * 16 + x;
            let wz = column.cz() * 16 + z;
            let mut highest = MIN_Y - 1;
            for wy in (MIN_Y..MIN_Y + WORLD_HEIGHT).rev() {
                if pred(column.block_at(wx, wy, wz).block_id) {
                    highest = wy;
                    break;
                }
            }
            heights[(x + z * 16) as usize] = (highest + 1 - MIN_Y) as u16;
        }
    }
    pack_indices(&heights, HEIGHTMAP_BITS)
}

/// The four FINAL heightmap types MC persists on a full chunk.
fn heightmaps_to_nbt(column: &ChunkColumn) -> NbtCompound {
    let not_air = |id: BlockId| id.0 != blocks::AIR.0;
    let no_leaves = |id: BlockId| id.0 != blocks::AIR.0 && !is_leaves(id);

    let mut c = NbtCompound::new();
    c.insert("OCEAN_FLOOR".into(), NbtTag::LongArray(heightmap_longs(column, stops_ocean_floor)));
    c.insert("WORLD_SURFACE".into(), NbtTag::LongArray(heightmap_longs(column, not_air)));
    c.insert("MOTION_BLOCKING".into(), NbtTag::LongArray(heightmap_longs(column, not_air)));
    c.insert(
        "MOTION_BLOCKING_NO_LEAVES".into(),
        NbtTag::LongArray(heightmap_longs(column, no_leaves)),
    );
    c
}

/// Integer ceil(log2(n)); 0 for n <= 1. Avoids floating-point edge cases.
fn ceil_log2(n: u32) -> u32 {
    if n <= 1 {
        return 0;
    }
    32 - (n - 1).leading_zeros()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section_filled(block: BlockState, cy: i32) -> ChunkSection {
        ChunkSection::filled(block, [0, cy * 16, 0])
    }

    fn stone(id: u16) -> BlockState {
        BlockState { block_id: BlockId(id), state_data: metavox_core::registry::default_state_data(id) }
    }

    #[test]
    fn name_table_roundtrip_all_ids() {
        for id in 0..=88u16 {
            let entry = palette_entry(BlockId(id));
            let back = entry_to_block_id(&entry);
            assert_eq!(back.0, id, "block {} did not roundtrip", id);
        }
    }

    #[test]
    fn unmodeled_maps_to_air_without_panic() {
        let entry = palette_entry(BlockId(u16::MAX));
        assert_eq!(entry_to_block_id(&entry).0, 0);
    }

    #[test]
    fn unknown_name_maps_to_air() {
        let mut entry = NbtCompound::new();
        entry.insert("Name".into(), NbtTag::String("minecraft:does_not_exist".into()));
        assert_eq!(entry_to_block_id(&entry).0, 0);
    }

    #[test]
    fn double_plant_half_roundtrip() {
        // Lower half: no Properties.
        let lower = palette_entry(BlockId(37));
        assert!(lower.get("Properties").is_none());
        assert_eq!(entry_to_block_id(&lower).0, 37);
        // Upper half: Properties.half = "upper".
        let upper = palette_entry(BlockId(38));
        assert_eq!(entry_to_block_id(&upper).0, 38);
        // Same for large_fern and tall_seagrass.
        assert_eq!(entry_to_block_id(&palette_entry(BlockId(39))).0, 39);
        assert_eq!(entry_to_block_id(&palette_entry(BlockId(40))).0, 40);
        assert_eq!(entry_to_block_id(&palette_entry(BlockId(72))).0, 72);
        assert_eq!(entry_to_block_id(&palette_entry(BlockId(73))).0, 73);
    }

    #[test]
    fn block_states_roundtrip() {
        let mut blocks = [BlockState::AIR; 4096];
        blocks[0] = stone(1); // stone
        blocks[1] = stone(3); // grass_block
        blocks[100] = stone(38); // tall_grass upper
        blocks[4095] = stone(1);

        let nbt = block_states_to_nbt(&blocks);
        let back = block_states_from_nbt(&nbt);
        assert_eq!(back, blocks);
    }

    #[test]
    fn block_states_single_value() {
        let blocks = [stone(7); 4096]; // all gravel
        let nbt = block_states_to_nbt(&blocks);
        // Single-value palette must omit the data array.
        assert!(nbt.get("data").is_none());
        let back = block_states_from_nbt(&nbt);
        assert_eq!(back, blocks);
    }

    #[test]
    fn block_states_missing_palette_is_air() {
        let empty = NbtCompound::new();
        let back = block_states_from_nbt(&empty);
        assert!(back.iter().all(|b| b.is_air()));
    }

    #[test]
    fn chunk_roundtrip_rebuilds_all_sections() {
        // Build a column with a stone floor in section cy=0 only.
        let mut sections = Vec::new();
        for cy in SECTION_Y_MIN..=SECTION_Y_MAX {
            let mut sec = section_filled(BlockState::AIR, cy);
            if cy == 0 {
                for i in 0..256 {
                    sec.blocks[i] = stone(1);
                }
            }
            sections.push(sec);
        }
        let col = ChunkColumn::new(sections, 0, 0);

        let nbt = chunk_to_nbt(&col);
        // Only the non-air section should be written.
        let sec_list = nbt["sections"].as_list().unwrap();
        assert_eq!(sec_list.len(), 1);

        let back = chunk_from_nbt(&nbt).unwrap();
        // All 24 sections must be present after load.
        assert_eq!(back.sections().len(), 24);
        // Stone preserved.
        assert_eq!(back.block_at(0, 0, 0).block_id.0, 1);
        // An originally-air section must accept writes (regression guard for
        // the missing-section set_block_at failure).
        let mut back = back;
        assert!(back.set_block_at(5, 200, 5, stone(2)));
        assert_eq!(back.block_at(5, 200, 5).block_id.0, 2);
    }

    #[test]
    fn chunk_roundtrip_preserves_coords_and_version() {
        let sections: Vec<ChunkSection> = (SECTION_Y_MIN..=SECTION_Y_MAX)
            .map(|cy| section_filled(BlockState::AIR, cy))
            .collect();
        let col = ChunkColumn::new(sections, -3, 7);
        let nbt = chunk_to_nbt(&col);
        assert_eq!(nbt["DataVersion"].as_int().unwrap(), DATA_VERSION);
        assert_eq!(nbt["xPos"].as_int().unwrap(), -3);
        assert_eq!(nbt["zPos"].as_int().unwrap(), 7);
        assert_eq!(nbt["yPos"].as_int().unwrap(), SECTION_Y_MIN);
        let back = chunk_from_nbt(&nbt).unwrap();
        assert_eq!(back.cx(), -3);
        assert_eq!(back.cz(), 7);
    }

    #[test]
    fn chunk_from_nbt_tolerates_missing_fields() {
        // No sections, no DataVersion — should still build an air column.
        let mut c = NbtCompound::new();
        c.insert("xPos".into(), NbtTag::Int(1));
        c.insert("zPos".into(), NbtTag::Int(2));
        let back = chunk_from_nbt(&c).unwrap();
        assert_eq!(back.sections().len(), 24);
        assert!(back.block_at(20, 0, 36).is_air());
        // Missing coords -> None.
        assert!(chunk_from_nbt(&NbtCompound::new()).is_none());
    }

    #[test]
    fn heightmaps_have_37_longs_and_correct_values() {
        // Stone column from y=-64..=63 (top at 63), air above.
        let mut sections = Vec::new();
        for cy in SECTION_Y_MIN..=SECTION_Y_MAX {
            let fill = if cy <= 3 { stone(1) } else { BlockState::AIR };
            sections.push(section_filled(fill, cy));
        }
        let col = ChunkColumn::new(sections, 0, 0);
        let hm = heightmaps_to_nbt(&col);

        // All four FINAL heightmaps must be 37-long arrays.
        for key in ["OCEAN_FLOOR", "WORLD_SURFACE", "MOTION_BLOCKING", "MOTION_BLOCKING_NO_LEAVES"] {
            match &hm[key] {
                NbtTag::LongArray(arr) => assert_eq!(arr.len(), 37, "{} wrong length", key),
                _ => panic!("{} not a long array", key),
            }
        }
        // Top solid block at y=63 -> value 63+1-(-64)=128 in entry 0 (low 9 bits).
        if let NbtTag::LongArray(arr) = &hm["MOTION_BLOCKING"] {
            assert_eq!(arr[0] & 0x1FF, 128);
        }
    }

    #[test]
    fn heightmap_ocean_floor_ignores_water_and_vegetation() {
        // Column: stone at y=0, water at y=1, short_grass at y=2.
        let mut sections = Vec::new();
        for cy in SECTION_Y_MIN..=SECTION_Y_MAX {
            sections.push(section_filled(BlockState::AIR, cy));
        }
        let mut col = ChunkColumn::new(sections, 0, 0);
        col.set_block_at(0, 0, 0, stone(1)); // stone
        col.set_block_at(0, 1, 0, stone(4)); // water
        col.set_block_at(0, 2, 0, stone(35)); // short_grass

        let of = heightmap_longs(&col, stops_ocean_floor);
        // Ocean floor sees the stone at y=0 -> value 0+1+64 = 65.
        assert_eq!(of[0] & 0x1FF, 65);

        let ws = heightmap_longs(&col, |id| id.0 != blocks::AIR.0);
        // World surface sees the grass at y=2 -> value 2+1+64 = 67.
        assert_eq!(ws[0] & 0x1FF, 67);
    }

    #[test]
    fn heightmap_no_leaves_ignores_leaves() {
        let mut sections = Vec::new();
        for cy in SECTION_Y_MIN..=SECTION_Y_MAX {
            sections.push(section_filled(BlockState::AIR, cy));
        }
        let mut col = ChunkColumn::new(sections, 0, 0);
        col.set_block_at(0, 0, 0, stone(1)); // stone
        col.set_block_at(0, 1, 0, stone(32)); // oak_leaves

        let nl = heightmap_longs(&col, |id| id.0 != blocks::AIR.0 && !is_leaves(id));
        // Leaves ignored -> stone at y=0 -> 65.
        assert_eq!(nl[0] & 0x1FF, 65);

        let ws = heightmap_longs(&col, |id| id.0 != blocks::AIR.0);
        // World surface counts leaves -> y=1 -> 66.
        assert_eq!(ws[0] & 0x1FF, 66);
    }

    #[test]
    fn heightmap_empty_column_is_zero() {
        let sections: Vec<ChunkSection> = (SECTION_Y_MIN..=SECTION_Y_MAX)
            .map(|cy| section_filled(BlockState::AIR, cy))
            .collect();
        let col = ChunkColumn::new(sections, 0, 0);
        let arr = heightmap_longs(&col, |id| id.0 != blocks::AIR.0);
        assert_eq!(arr.len(), 37);
        assert!(arr.iter().all(|&v| v == 0));
    }

    #[test]
    fn pack_indices_golden_bytes() {
        // LSB-first packing, no splitting across longs. With 4 bits, long[0]
        // holds indices 0..16. indices[0]=1 -> low nibble; indices[1]=2 -> next.
        let indices: Vec<u16> = (0..16).map(|i| i as u16).collect();
        let packed = pack_indices(&indices, 4);
        assert_eq!(packed.len(), 1);
        // Value i sits in nibble i: long = 0xFEDCBA9876543210.
        assert_eq!(packed[0] as u64, 0xFEDCBA9876543210u64);
    }

    #[test]
    fn ceil_log2_values() {
        assert_eq!(ceil_log2(0), 0);
        assert_eq!(ceil_log2(1), 0);
        assert_eq!(ceil_log2(2), 1);
        assert_eq!(ceil_log2(3), 2);
        assert_eq!(ceil_log2(4), 2);
        assert_eq!(ceil_log2(5), 3);
        assert_eq!(ceil_log2(16), 4);
        assert_eq!(ceil_log2(17), 5);
        assert_eq!(ceil_log2(385), 9);
    }

    #[test]
    fn light_data_roundtrips_through_nbt() {
        let mut sections = Vec::new();
        for cy in SECTION_Y_MIN..=SECTION_Y_MAX {
            sections.push(section_filled(BlockState::AIR, cy));
        }
        let mut col = ChunkColumn::new(sections, 0, 0);
        // Place a stone block so the section is non-air (otherwise it's skipped).
        col.set_block_at(4, 0, 4, stone(1));

        // Write some light values into the section at y=0 (cy=-4).
        let sec = &mut col.sections_mut()[4]; // cy=-4 → index 4
        sec.block_light.set(4, 0, 4, 14);
        sec.sky_light.set(4, 0, 4, 15);
        sec.sky_light.set(5, 0, 4, 12);

        let nbt = chunk_to_nbt(&col);

        // isLightOn must be set.
        assert_eq!(nbt["isLightOn"].as_byte().unwrap(), 1);

        let back = chunk_from_nbt(&nbt).unwrap();
        let back_sec = &back.sections()[4];
        assert_eq!(back_sec.block_light.get(4, 0, 4), 14);
        assert_eq!(back_sec.sky_light.get(4, 0, 4), 15);
        assert_eq!(back_sec.sky_light.get(5, 0, 4), 12);
        // Untouched cell stays 0.
        assert_eq!(back_sec.block_light.get(0, 0, 0), 0);
    }
}
