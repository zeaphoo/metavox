//! Fuel values — MC FuelValues (burn durations in ticks).

use crate::item::ItemId;
use std::collections::HashMap;

/// Returns the burn duration in ticks for an item, or 0 if not a fuel.
/// MC standard: 200 ticks = 1 smelt operation.
pub fn burn_duration(item: &ItemId) -> u32 {
    static FUELS: &[(&str, u32)] = &[
        ("minecraft:lava_bucket", 20000),
        ("minecraft:coal_block", 16000),
        ("minecraft:dried_kelp_block", 4001),
        ("minecraft:blaze_rod", 2400),
        ("minecraft:coal", 1600),
        ("minecraft:charcoal", 1600),
        ("minecraft:oak_boat", 1200),
        ("minecraft:spruce_boat", 1200),
        ("minecraft:birch_boat", 1200),
        ("minecraft:jungle_boat", 1200),
        ("minecraft:acacia_boat", 1200),
        ("minecraft:dark_oak_boat", 1200),
        ("minecraft:oak_planks", 300),
        ("minecraft:spruce_planks", 300),
        ("minecraft:birch_planks", 300),
        ("minecraft:jungle_planks", 300),
        ("minecraft:acacia_planks", 300),
        ("minecraft:dark_oak_planks", 300),
        ("minecraft:oak_log", 300),
        ("minecraft:spruce_log", 300),
        ("minecraft:birch_log", 300),
        ("minecraft:jungle_log", 300),
        ("minecraft:acacia_log", 300),
        ("minecraft:dark_oak_log", 300),
        ("minecraft:oak_slab", 150),
        ("minecraft:spruce_slab", 150),
        ("minecraft:birch_slab", 150),
        ("minecraft:jungle_slab", 150),
        ("minecraft:acacia_slab", 150),
        ("minecraft:dark_oak_slab", 150),
        ("minecraft:stick", 100),
        ("minecraft:white_wool", 100),
        ("minecraft:orange_wool", 100),
        ("minecraft:magenta_wool", 100),
        ("minecraft:light_blue_wool", 100),
        ("minecraft:yellow_wool", 100),
        ("minecraft:lime_wool", 100),
        ("minecraft:pink_wool", 100),
        ("minecraft:gray_wool", 100),
        ("minecraft:light_gray_wool", 100),
        ("minecraft:cyan_wool", 100),
        ("minecraft:purple_wool", 100),
        ("minecraft:blue_wool", 100),
        ("minecraft:brown_wool", 100),
        ("minecraft:green_wool", 100),
        ("minecraft:red_wool", 100),
        ("minecraft:black_wool", 100),
        ("minecraft:white_carpet", 67),
        ("minecraft:orange_carpet", 67),
        ("minecraft:magenta_carpet", 67),
        ("minecraft:light_blue_carpet", 67),
        ("minecraft:yellow_carpet", 67),
        ("minecraft:lime_carpet", 67),
        ("minecraft:pink_carpet", 67),
        ("minecraft:gray_carpet", 67),
        ("minecraft:light_gray_carpet", 67),
        ("minecraft:cyan_carpet", 67),
        ("minecraft:purple_carpet", 67),
        ("minecraft:blue_carpet", 67),
        ("minecraft:brown_carpet", 67),
        ("minecraft:green_carpet", 67),
        ("minecraft:red_carpet", 67),
        ("minecraft:black_carpet", 67),
        ("minecraft:crafting_table", 300),
        ("minecraft:bookshelf", 300),
        ("minecraft:chest", 300),
        ("minecraft:daylight_detector", 300),
        ("minecraft:ladder", 300),
        ("minecraft:bow", 300),
        ("minecraft:fishing_rod", 300),
    ];

    for &(name, ticks) in FUELS {
        if item.0 == name {
            return ticks;
        }
    }
    0
}

pub fn is_fuel(item: &ItemId) -> bool {
    burn_duration(item) > 0
}

/// Build a HashMap for fast lookup (used if needed).
pub fn fuel_map() -> HashMap<ItemId, u32> {
    let mut map = HashMap::new();
    let item = ItemId::new("minecraft:coal");
    map.insert(item, 1600);
    map
}
