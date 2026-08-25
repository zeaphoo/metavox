//! Block-state registry mapping Minecraft registry names (+ block-state
//! properties) to metavox `BlockId`s, plus the ground/survival predicates the
//! vegetation features rely on.

use metavox_core::block::BlockId;

use crate::blocks;

/// Resolve a Minecraft block-state reference (`Name` + optional `Properties`)
/// to a metavox `BlockId`. Returns `None` for blocks we don't model (those
/// states are simply skipped during decoration).
pub fn block_id_from_state(name: &str, props: &[(String, String)]) -> Option<BlockId> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    match name {
        "air" => Some(blocks::AIR),
        "stone" => Some(blocks::STONE),
        "dirt" => Some(blocks::DIRT),
        "grass_block" => Some(blocks::GRASS_BLOCK),
        "water" => Some(blocks::WATER),
        "bedrock" => Some(blocks::BEDROCK),
        "sand" => Some(blocks::SAND),
        "gravel" => Some(blocks::GRAVEL),
        "calcite" => Some(blocks::CALCITE),
        "coarse_dirt" => Some(blocks::COARSE_DIRT),
        "deepslate" => Some(blocks::DEEPSLATE),
        "ice" => Some(blocks::ICE),
        "mud" => Some(blocks::MUD),
        "mycelium" => Some(blocks::MYCELIUM),
        "orange_terracotta" => Some(blocks::ORANGE_TERRACOTTA),
        "packed_ice" => Some(blocks::PACKED_ICE),
        "podzol" => Some(blocks::PODZOL),
        "powder_snow" => Some(blocks::POWDER_SNOW),
        "red_sand" => Some(blocks::RED_SAND),
        "red_sandstone" => Some(blocks::RED_SANDSTONE),
        "sandstone" => Some(blocks::SANDSTONE),
        "snow_block" => Some(blocks::SNOW_BLOCK),
        "terracotta" => Some(blocks::TERRACOTTA),
        "white_terracotta" => Some(blocks::WHITE_TERRACOTTA),
        "yellow_terracotta" => Some(blocks::YELLOW_TERRACOTTA),
        "brown_terracotta" => Some(blocks::BROWN_TERRACOTTA),
        "red_terracotta" => Some(blocks::RED_TERRACOTTA),
        "light_gray_terracotta" => Some(blocks::LIGHT_GRAY_TERRACOTTA),
        "lava" => Some(blocks::LAVA),
        "oak_log" => Some(blocks::OAK_LOG),
        "birch_log" => Some(blocks::BIRCH_LOG),
        "spruce_log" => Some(blocks::SPRUCE_LOG),
        "oak_leaves" => Some(blocks::OAK_LEAVES),
        "birch_leaves" => Some(blocks::BIRCH_LEAVES),
        "spruce_leaves" => Some(blocks::SPRUCE_LEAVES),
        "short_grass" => Some(blocks::SHORT_GRASS),
        "fern" => Some(blocks::FERN),
        "tall_grass" => Some(match prop(props, "half") {
            Some("upper") => blocks::TALL_GRASS_UPPER,
            _ => blocks::TALL_GRASS_LOWER,
        }),
        "large_fern" => Some(match prop(props, "half") {
            Some("upper") => blocks::LARGE_FERN_UPPER,
            _ => blocks::LARGE_FERN_LOWER,
        }),
        "dandelion" => Some(blocks::DANDELION),
        "poppy" => Some(blocks::POPPY),
        "oak_sapling" => Some(blocks::OAK_SAPLING),
        "birch_sapling" => Some(blocks::BIRCH_SAPLING),
        "spruce_sapling" => Some(blocks::SPRUCE_SAPLING),
        "azure_bluet" => Some(blocks::AZURE_BLUET),
        "oxeye_daisy" => Some(blocks::OXEYE_DAISY),
        "cornflower" => Some(blocks::CORNFLOWER),
        "orange_tulip" => Some(blocks::ORANGE_TULIP),
        "red_tulip" => Some(blocks::RED_TULIP),
        "pink_tulip" => Some(blocks::PINK_TULIP),
        "white_tulip" => Some(blocks::WHITE_TULIP),
        "coal_ore" => Some(blocks::COAL_ORE),
        "deepslate_coal_ore" => Some(blocks::DEEPSLATE_COAL_ORE),
        "iron_ore" => Some(blocks::IRON_ORE),
        "deepslate_iron_ore" => Some(blocks::DEEPSLATE_IRON_ORE),
        "copper_ore" => Some(blocks::COPPER_ORE),
        "deepslate_copper_ore" => Some(blocks::DEEPSLATE_COPPER_ORE),
        "gold_ore" => Some(blocks::GOLD_ORE),
        "deepslate_gold_ore" => Some(blocks::DEEPSLATE_GOLD_ORE),
        "redstone_ore" => Some(blocks::REDSTONE_ORE),
        "deepslate_redstone_ore" => Some(blocks::DEEPSLATE_REDSTONE_ORE),
        "lapis_ore" => Some(blocks::LAPIS_ORE),
        "deepslate_lapis_ore" => Some(blocks::DEEPSLATE_LAPIS_ORE),
        "diamond_ore" => Some(blocks::DIAMOND_ORE),
        "deepslate_diamond_ore" => Some(blocks::DEEPSLATE_DIAMOND_ORE),
        "emerald_ore" => Some(blocks::EMERALD_ORE),
        "deepslate_emerald_ore" => Some(blocks::DEEPSLATE_EMERALD_ORE),
        "clay" => Some(blocks::CLAY),
        "snow" => Some(blocks::SNOW),
        "seagrass" => Some(blocks::SEAGRASS),
        "tall_seagrass" => Some(match prop(props, "half") {
            Some("upper") => blocks::TALL_SEAGRASS_UPPER,
            _ => blocks::TALL_SEAGRASS_LOWER,
        }),
        "kelp" => Some(blocks::KELP),
        "kelp_plant" => Some(blocks::KELP_PLANT),
        "brown_mushroom_block" => Some(match prop(props, "down") {
            Some("true") if prop(props, "up") == Some("true")
                && prop(props, "north") == Some("true")
                && prop(props, "south") == Some("true")
                && prop(props, "east") == Some("true")
                && prop(props, "west") == Some("true") => blocks::BROWN_MUSHROOM_BLOCK,
            _ => blocks::BROWN_MUSHROOM_BLOCK,
        }),
        "red_mushroom_block" => Some(match prop(props, "down") {
            Some("true") if prop(props, "up") == Some("true")
                && prop(props, "north") == Some("true")
                && prop(props, "south") == Some("true")
                && prop(props, "east") == Some("true")
                && prop(props, "west") == Some("true") => blocks::RED_MUSHROOM_BLOCK,
            _ => blocks::RED_MUSHROOM_BLOCK,
        }),
        "mushroom_stem" => Some(blocks::MUSHROOM_STEM),
        _ => None,
    }
}

fn prop<'a>(props: &'a [(String, String)], key: &str) -> Option<&'a str> {
    props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// True if `id` is a double-plant half (tall grass / large fern / tall seagrass).
pub fn is_double_plant(id: BlockId) -> bool {
    (blocks::TALL_GRASS_LOWER.0..=blocks::LARGE_FERN_UPPER.0).contains(&id.0)
        || (blocks::TALL_SEAGRASS_LOWER.0..=blocks::TALL_SEAGRASS_UPPER.0).contains(&id.0)
}

/// True if `id` is a lower double-plant half (needs an upper half above).
pub fn is_double_plant_lower(id: BlockId) -> bool {
    id.0 == blocks::TALL_GRASS_LOWER.0
        || id.0 == blocks::LARGE_FERN_LOWER.0
        || id.0 == blocks::TALL_SEAGRASS_LOWER.0
}

/// The upper-half `BlockId` corresponding to a lower double-plant half.
pub fn double_plant_upper(id: BlockId) -> BlockId {
    if id.0 == blocks::TALL_GRASS_LOWER.0 {
        blocks::TALL_GRASS_UPPER
    } else if id.0 == blocks::LARGE_FERN_LOWER.0 {
        blocks::LARGE_FERN_UPPER
    } else if id.0 == blocks::TALL_SEAGRASS_LOWER.0 {
        blocks::TALL_SEAGRASS_UPPER
    } else {
        id
    }
}

/// The lower-half `BlockId` corresponding to an upper double-plant half.
pub fn double_plant_lower(id: BlockId) -> BlockId {
    if id.0 == blocks::TALL_GRASS_UPPER.0 {
        blocks::TALL_GRASS_LOWER
    } else if id.0 == blocks::LARGE_FERN_UPPER.0 {
        blocks::LARGE_FERN_LOWER
    } else if id.0 == blocks::TALL_SEAGRASS_UPPER.0 {
        blocks::TALL_SEAGRASS_LOWER
    } else {
        id
    }
}

/// `BlockState.canSurvive` for the states vegetation places. Saplings, grass,
/// ferns and flowers are all `BushBlock`s: they survive when the block below
/// is valid ground (`BushBlock.mayPlaceOn`).
pub fn can_survive_on(state: BlockId, below: BlockId) -> bool {
    if blocks::is_sapling(state) || blocks::is_plant(state) {
        is_valid_plant_ground(below)
    } else {
        true
    }
}

/// `BushBlock.mayPlaceOn` — the ground blocks a grass/flower/sapling may sit on.
pub fn is_valid_plant_ground(id: BlockId) -> bool {
    id.0 == blocks::GRASS_BLOCK.0
        || id.0 == blocks::DIRT.0
        || id.0 == blocks::COARSE_DIRT.0
        || id.0 == blocks::PODZOL.0
        || id.0 == blocks::MYCELIUM.0
}

/// True for blocks a tree trunk/roots can replace (air, plants, saplings).
/// Mirrors the "replaceable by tree" check (`isAir` || leaves/plants/saplings
/// || fluid in some placers).
pub fn is_tree_replaceable(id: BlockId) -> bool {
    id.0 == blocks::AIR.0 || blocks::is_plant(id) || blocks::is_leaves(id)
}
