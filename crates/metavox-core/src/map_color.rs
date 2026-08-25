//! Map colors — MC `net.minecraft.world.level.material.MapColor`.
//!
//! The 64 material colors (`id` 0-63) plus the four brightness levels
//! (`LOW/NORMAL/HIGH/LOWEST`) map a packed byte on the map to an ARGB
//! pixel. `getPackedId(brightness)` = `id << 2 | brightness`, and
//! `getColorFromPackedId` recovers the scaled ARGB color (MC
//! `MapColor.calculateARGBColor` → `ARGB.scaleRGB` integer math:
//! `r*mod/255`, `g*mod/255`, `b*mod/255`).

/// Brightness levels applied to a material color on the map (MC
/// `MapColor.Brightness`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brightness {
    Low = 0,
    Normal = 1,
    High = 2,
    Lowest = 3,
}

impl Brightness {
    pub const ALL: [Brightness; 4] = [
        Brightness::Low,
        Brightness::Normal,
        Brightness::High,
        Brightness::Lowest,
    ];

    pub fn id(self) -> i32 {
        self as i32
    }

    /// The per-channel brightness multiplier (MC `modifier`).
    pub fn modifier(self) -> i32 {
        match self {
            Brightness::Low => 180,
            Brightness::Normal => 220,
            Brightness::High => 255,
            Brightness::Lowest => 135,
        }
    }
}

/// Per-block map color by engine block name — MC `Blocks.java` `mapColor(...)`
/// for each registered block, resolved to the material id. Blocks without a
/// `mapColor` call (air, glass, redstone wire, torches, cake, portals...)
/// map to `NONE` (the map walks down through them to the first colored
/// block). Dynamic colors (grass = GRASS, leaves = PLANT, logs by type)
/// resolve to the same values MC's `Blocks.leavesColor`/`logProperties`
/// produce for these block types.
pub fn block_map_color(block_name: &str) -> MapColor {
    use MapColor as C;
    let id = match block_name {
        // Base terrain
        "stone" => C::STONE,
        "dirt" | "coarse_dirt" | "farmland" | "brown_mushroom_block" => C::DIRT,
        "grass_block" => C::GRASS,
        "water" | "seagrass" | "tall_seagrass_lower" | "tall_seagrass_upper" | "kelp"
        | "kelp_plant" | "bubble_column" | "frogspawn" => C::WATER,
        "bedrock" | "gravel" | "cobblestone" | "cobblestone_wall" | "furnace"
        | "coal_ore" | "iron_ore" | "copper_ore" | "gold_ore" | "redstone_ore"
        | "lapis_ore" | "diamond_ore" | "emerald_ore" | "stone_stairs" | "stone_slab"
        | "stone_pressure_plate" | "piston" | "sticky_piston" | "dispenser" | "dropper"
        | "suspicious_gravel" => C::STONE,
        "sand" | "sandstone" | "end_stone" | "turtle_egg" => C::SAND,
        "calcite" | "white_terracotta" => C::TERRACOTTA_WHITE,
        "deepslate" | "deepslate_coal_ore" | "deepslate_iron_ore" | "deepslate_copper_ore"
        | "deepslate_gold_ore" | "deepslate_redstone_ore" | "deepslate_lapis_ore"
        | "deepslate_diamond_ore" | "deepslate_emerald_ore" => C::DEEPSLATE,
        "ice" | "packed_ice" => C::ICE,
        "mud" => C::TERRACOTTA_CYAN,
        "mycelium" => C::COLOR_PURPLE,
        "podzol" => C::PODZOL,
        "powder_snow" | "snow_block" | "snow" => C::SNOW,
        "red_sand" | "red_sandstone" | "terracotta" | "carved_pumpkin" | "jack_o_lantern" => {
            C::COLOR_ORANGE
        }
        "orange_terracotta" | "redstone_lamp" | "resin_clump" => C::TERRACOTTA_ORANGE,
        "yellow_terracotta" => C::TERRACOTTA_YELLOW,
        "brown_terracotta" => C::TERRACOTTA_BROWN,
        "red_terracotta" | "red_mushroom_block" | "nether_wart_block" | "sniffer_egg" => {
            C::COLOR_RED
        }
        "light_gray_terracotta" => C::TERRACOTTA_LIGHT_GRAY,
        "lava" | "tnt" | "redstone_block" | "torch" => C::FIRE,
        // Wood
        "oak_log" | "oak_door" | "oak_stairs" | "oak_slab" | "oak_fence"
        | "oak_pressure_plate" | "crafting_table" => C::WOOD,
        "birch_log" => C::SAND,
        "spruce_log" => C::PODZOL,
        "pale_oak_log" | "target" => C::QUARTZ,
        "pale_oak_wood" => C::STONE,
        "oak_leaves" | "birch_leaves" | "spruce_leaves" | "short_grass" | "fern"
        | "tall_grass_lower" | "tall_grass_upper" | "large_fern_lower" | "large_fern_upper"
        | "dandelion" | "poppy" | "oak_sapling" | "birch_sapling" | "spruce_sapling"
        | "azure_bluet" | "oxeye_daisy" | "cornflower" | "orange_tulip" | "red_tulip"
        | "pink_tulip" | "white_tulip" => C::PLANT,
        "clay" => C::CLAY,
        "mushroom_stem" => C::WOOL,
        // Nether / End
        "netherrack" | "magma_block" => C::NETHER,
        "soul_sand" | "soul_soil" => C::COLOR_BROWN,
        "basalt" | "blackstone" | "obsidian" | "end_portal" | "end_gateway"
        | "respawn_anchor" => C::COLOR_BLACK,
        "crimson_nylium" => C::CRIMSON_NYLIUM,
        "warped_nylium" => C::WARPED_NYLIUM,
        "warped_wart_block" => C::WARPED_WART_BLOCK,
        "soul_fire" => C::COLOR_LIGHT_BLUE,
        "end_portal_frame" => C::COLOR_GREEN,
        "iron_door" | "iron_block" | "heavy_weighted_pressure_plate" => C::METAL,
        "light_weighted_pressure_plate" | "bell" => C::GOLD,
        "suspicious_sand" => C::SAND,
        _ => C::NONE,
    };
    id
}

/// A material map color (MC `MapColor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapColor {
    pub id: i32,
    pub col: i32,
}

macro_rules! map_colors {
    ($(($name:ident, $id:expr, $col:expr)),* $(,)?) => {
        $(
            #[allow(non_upper_case_globals)]
            pub const $name: MapColor = MapColor { id: $id, col: $col };
        )*
        // MC `MATERIAL_COLORS` is 64 slots; ids 62/63 are null and
        // `byIdUnsafe` falls back to NONE for them.
        pub const ALL: [MapColor; 64] = [
            $(MapColor::$name,)*
            MapColor::NONE,
            MapColor::NONE,
        ];
    };
}

impl MapColor {
    // MC `MapColor.java` static constants, in static-init order (ids 0-63).
    map_colors!(
        (NONE, 0, 0),
        (GRASS, 1, 8368696),
        (SAND, 2, 16247203),
        (WOOL, 3, 13092807),
        (FIRE, 4, 16711680),
        (ICE, 5, 10526975),
        (METAL, 6, 10987431),
        (PLANT, 7, 31744),
        (SNOW, 8, 16777215),
        (CLAY, 9, 10791096),
        (DIRT, 10, 9923917),
        (STONE, 11, 7368816),
        (WATER, 12, 4210943),
        (WOOD, 13, 9402184),
        (QUARTZ, 14, 16776437),
        (COLOR_ORANGE, 15, 14188339),
        (COLOR_MAGENTA, 16, 11685080),
        (COLOR_LIGHT_BLUE, 17, 6724056),
        (COLOR_YELLOW, 18, 15066419),
        (COLOR_LIGHT_GREEN, 19, 8375321),
        (COLOR_PINK, 20, 15892389),
        (COLOR_GRAY, 21, 5000268),
        (COLOR_LIGHT_GRAY, 22, 10066329),
        (COLOR_CYAN, 23, 5013401),
        (COLOR_PURPLE, 24, 8339378),
        (COLOR_BLUE, 25, 3361970),
        (COLOR_BROWN, 26, 6704179),
        (COLOR_GREEN, 27, 6717235),
        (COLOR_RED, 28, 10040115),
        (COLOR_BLACK, 29, 1644825),
        (GOLD, 30, 16445005),
        (DIAMOND, 31, 6085589),
        (LAPIS, 32, 4882687),
        (EMERALD, 33, 55610),
        (PODZOL, 34, 8476209),
        (NETHER, 35, 7340544),
        (TERRACOTTA_WHITE, 36, 13742497),
        (TERRACOTTA_ORANGE, 37, 10441252),
        (TERRACOTTA_MAGENTA, 38, 9787244),
        (TERRACOTTA_LIGHT_BLUE, 39, 7367818),
        (TERRACOTTA_YELLOW, 40, 12223780),
        (TERRACOTTA_LIGHT_GREEN, 41, 6780213),
        (TERRACOTTA_PINK, 42, 10505550),
        (TERRACOTTA_GRAY, 43, 3746083),
        (TERRACOTTA_LIGHT_GRAY, 44, 8874850),
        (TERRACOTTA_CYAN, 45, 5725276),
        (TERRACOTTA_PURPLE, 46, 8014168),
        (TERRACOTTA_BLUE, 47, 4996700),
        (TERRACOTTA_BROWN, 48, 4993571),
        (TERRACOTTA_GREEN, 49, 5001770),
        (TERRACOTTA_RED, 50, 9321518),
        (TERRACOTTA_BLACK, 51, 2430480),
        (CRIMSON_NYLIUM, 52, 12398641),
        (CRIMSON_STEM, 53, 9715553),
        (CRIMSON_HYPHAE, 54, 6035741),
        (WARPED_NYLIUM, 55, 1474182),
        (WARPED_STEM, 56, 3837580),
        (WARPED_HYPHAE, 57, 5647422),
        (WARPED_WART_BLOCK, 58, 1356933),
        (DEEPSLATE, 59, 6579300),
        (RAW_IRON, 60, 14200723),
        (GLOW_LICHEN, 61, 8365974),
    );

    /// MC `byIdUnsafe` — out-of-range ids fall back to NONE.
    pub fn by_id(i: i32) -> MapColor {
        if (0..64).contains(&i) {
            Self::ALL[i as usize]
        } else {
            MapColor::NONE
        }
    }

    /// The ARGB pixel for a packed map byte (MC
    /// `getColorFromPackedId`: id = byte>>2, brightness = byte&3).
    pub fn color_from_packed_id(packed: i32) -> i32 {
        let c = MapColor::by_id(packed >> 2);
        let b = c.brightness(packed & 3);
        c.calculate_argb(b)
    }

    fn brightness(&self, id: i32) -> Brightness {
        match id & 3 {
            0 => Brightness::Low,
            1 => Brightness::Normal,
            2 => Brightness::High,
            _ => Brightness::Lowest,
        }
    }

    /// Pack `id << 2 | brightness` (MC `getPackedId`).
    pub fn packed_id(&self, brightness: Brightness) -> u8 {
        ((self.id << 2) | (brightness.id() & 3)) as u8
    }

    /// MC `calculateARGBColor`: NONE → transparent; else opaque `col`
    /// scaled per-channel by `modifier` with integer division.
    pub fn calculate_argb(&self, brightness: Brightness) -> i32 {
        if self.id == 0 {
            return 0;
        }
        let m = brightness.modifier();
        let r = (self.col >> 16 & 0xFF) * m / 255;
        let g = (self.col >> 8 & 0xFF) * m / 255;
        let b = (self.col & 0xFF) * m / 255;
        0xFF000000u32 as i32 | (r << 16) | (g << 8) | b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_matches_map_color_java() {
        // Spot-check the static-init order against MC `MapColor.java`.
        assert_eq!(MapColor::NONE.col, 0);
        assert_eq!(MapColor::GRASS.col, 8368696);
        assert_eq!(MapColor::WATER.col, 4210943);
        assert_eq!(MapColor::DEEPSLATE.col, 6579300);
        assert_eq!(MapColor::GLOW_LICHEN.col, 8365974);
        for (i, c) in MapColor::ALL.iter().enumerate() {
            if i >= 62 {
                assert_eq!(*c, MapColor::NONE, "ids 62/63 are null in MC and fall back to NONE");
                continue;
            }
            assert_eq!(c.id as usize, i, "id mismatch at index {i}");
        }
    }

    #[test]
    fn packed_id_roundtrip() {
        // MC `getColorFromPackedId`: byId(byte>>2).calculateARGBColor(brightness).
        for (i, c) in MapColor::ALL.iter().enumerate() {
            if i == 0 || i >= 62 {
                continue;
            }
            for b in Brightness::ALL {
                let packed = c.packed_id(b);
                assert_eq!(packed as i32 >> 2, i as i32);
                assert_eq!(packed & 3, b.id() as u8);
                let argb = MapColor::color_from_packed_id(packed as i32);
                let expected = c.calculate_argb(b);
                assert_eq!(argb, expected);
            }
        }
    }

    #[test]
    fn argb_scaling_matches_java() {
        // MC `ARGB.scaleRGB(col, mod)`: r*mod/255 etc., alpha preserved.
        let c = MapColor::GRASS; // 8368696 = 0x7FA9B8? (green-ish)
        let argb = c.calculate_argb(Brightness::High);
        assert_eq!((argb as u32) >> 24, 0xFF);
        let r = (argb >> 16) & 0xFF;
        let g = (argb >> 8) & 0xFF;
        let b = argb & 0xFF;
        assert_eq!(r, (c.col >> 16 & 0xFF) * 255 / 255);
        assert_eq!(g, (c.col >> 8 & 0xFF) * 255 / 255);
        assert_eq!(b, (c.col & 0xFF) * 255 / 255);
        // NONE renders transparent.
        assert_eq!(MapColor::NONE.calculate_argb(Brightness::High), 0);
        assert_eq!(MapColor::color_from_packed_id(0), 0);
    }

    #[test]
    fn by_id_out_of_range_falls_back_to_none() {
        assert_eq!(MapColor::by_id(64), MapColor::NONE);
        assert_eq!(MapColor::by_id(-1), MapColor::NONE);
    }
}
