//! Block registry — MC's `BuiltInRegistries.BLOCK` + `Blocks.java`.
//!
//! Stores a StateDefinition and name for every registered block type.
//! Built once at startup; shared read-only across threads.

use std::sync::OnceLock;

use crate::block::{BlockId, BlockState};
use crate::properties;
use crate::state::{Property, StateDefinition};

/// Global block registry (MC's `BuiltInRegistries.BLOCK`).
pub struct BlockRegistry {
    definitions: Vec<StateDefinition>,
    names: Vec<&'static str>,
    /// Default state_data for each block (MC's `defaultBlockState()`).
    defaults: Vec<u16>,
}

impl BlockRegistry {
    /// Build the full registry with all known blocks.
    pub fn new() -> Self {
        let mut reg = Self {
            definitions: Vec::with_capacity(128),
            names: Vec::with_capacity(128),
            defaults: Vec::with_capacity(128),
        };
        reg.register_all();
        reg
    }

    fn register(&mut self, name: &'static str, props: Vec<Property>, default: u16) -> BlockId {
        let id = BlockId(self.definitions.len() as u16);
        let def = StateDefinition::new(props);
        let max_bits: u32 = def.properties.iter().map(|p| p.bit_width()).sum();
        let max_val = if max_bits >= 16 { u16::MAX } else { (1u16 << max_bits) - 1 };
        debug_assert!(
            default <= max_val,
            "block {} default {} exceeds max bit-packed value {}",
            name, default, max_val
        );
        self.definitions.push(def);
        self.names.push(name);
        self.defaults.push(default);
        id
    }

    fn register_simple(&mut self, name: &'static str) -> BlockId {
        self.register(name, Vec::new(), 0)
    }

    pub fn state_definition(&self, id: BlockId) -> &StateDefinition {
        &self.definitions[id.0 as usize]
    }

    pub fn name(&self, id: BlockId) -> &'static str {
        self.names[id.0 as usize]
    }

    pub fn default_state(&self, id: BlockId) -> BlockState {
        BlockState { block_id: id, state_data: self.defaults[id.0 as usize] }
    }

    pub fn block_count(&self) -> usize {
        self.definitions.len()
    }

    /// Look up a block ID by name. Returns None if not found.
    pub fn by_name(&self, name: &str) -> Option<BlockId> {
        self.names.iter().position(|&n| n == name).map(|i| BlockId(i as u16))
    }

    fn register_all(&mut self) {
        // === IDs 0-88: existing blocks (no state properties) ===
        self.register_simple("air");            // 0
        self.register_simple("stone");          // 1
        self.register_simple("dirt");           // 2
        // Grass block: snowy(bool). Default: snowy=false (raw 1 = false).
        self.register("grass_block", vec![properties::SNOWY], 1); // 3
        // Water: LEVEL 0-15 (4 bits). Default: source (level=0).
        self.register("water", vec![properties::LEVEL], 0); // 4
        self.register_simple("bedrock");        // 5
        self.register_simple("sand");           // 6
        self.register_simple("gravel");         // 7
        self.register_simple("calcite");        // 8
        self.register_simple("coarse_dirt");    // 9
        self.register_simple("deepslate");      // 10
        self.register_simple("ice");            // 11
        self.register_simple("mud");            // 12
        self.register_simple("mycelium");       // 13
        self.register_simple("orange_terracotta"); // 14
        self.register_simple("packed_ice");     // 15
        self.register_simple("podzol");         // 16
        self.register_simple("powder_snow");    // 17
        self.register_simple("red_sand");       // 18
        self.register_simple("red_sandstone");  // 19
        self.register_simple("sandstone");      // 20
        self.register_simple("snow_block");     // 21
        self.register_simple("terracotta");     // 22
        self.register_simple("white_terracotta"); // 23
        self.register_simple("yellow_terracotta"); // 24
        self.register_simple("brown_terracotta"); // 25
        self.register_simple("red_terracotta"); // 26
        self.register_simple("light_gray_terracotta"); // 27
        // Lava: LEVEL 0-15 (4 bits). Default: source (level=0).
        self.register("lava", vec![properties::LEVEL], 0); // 28
        self.register_simple("oak_log");        // 29
        self.register_simple("birch_log");      // 30
        self.register_simple("spruce_log");     // 31
        // Leaves: distance(1-7, 3bit) + persistent(bool, 1bit) = 8 states
        // Default: distance=7 (far), persistent=false → raw distance=6, persistent=1
        let leaves_default = {
            // distance idx 0 = domain 7 (max-1=6 raw), persistent raw 1 (false)
            // bits: distance(3bit)=6, persistent(1bit)=1 → 0b1_110 = 14
            14u16
        };
        let leaves_props = || vec![properties::DISTANCE, properties::PERSISTENT];
        self.register("oak_leaves", leaves_props(), leaves_default);   // 32
        self.register("birch_leaves", leaves_props(), leaves_default); // 33
        self.register("spruce_leaves", leaves_props(), leaves_default); // 34
        self.register_simple("short_grass");    // 35
        self.register_simple("fern");           // 36
        self.register_simple("tall_grass_lower"); // 37
        self.register_simple("tall_grass_upper"); // 38
        self.register_simple("large_fern_lower"); // 39
        self.register_simple("large_fern_upper"); // 40
        self.register_simple("dandelion");      // 41
        self.register_simple("poppy");          // 42
        // Saplings: stage 0-1 (1 bit). Default: stage=0.
        self.register("oak_sapling", vec![properties::STAGE], 0);   // 43
        self.register("birch_sapling", vec![properties::STAGE], 0); // 44
        self.register("spruce_sapling", vec![properties::STAGE], 0); // 45
        self.register_simple("azure_bluet");    // 46
        self.register_simple("oxeye_daisy");    // 47
        self.register_simple("cornflower");     // 48
        self.register_simple("orange_tulip");   // 49
        self.register_simple("red_tulip");      // 50
        self.register_simple("pink_tulip");     // 51
        self.register_simple("white_tulip");    // 52
        self.register_simple("coal_ore");       // 53
        self.register_simple("deepslate_coal_ore"); // 54
        self.register_simple("iron_ore");       // 55
        self.register_simple("deepslate_iron_ore"); // 56
        self.register_simple("copper_ore");     // 57
        self.register_simple("deepslate_copper_ore"); // 58
        self.register_simple("gold_ore");       // 59
        self.register_simple("deepslate_gold_ore"); // 60
        // Redstone ore: lit(bool). Default: unlit.
        self.register("redstone_ore", vec![properties::LIT], 1); // 61 (raw 1 = false)
        self.register("deepslate_redstone_ore", vec![properties::LIT], 1); // 62
        self.register_simple("lapis_ore");      // 63
        self.register_simple("deepslate_lapis_ore"); // 64
        self.register_simple("diamond_ore");    // 65
        self.register_simple("deepslate_diamond_ore"); // 66
        self.register_simple("emerald_ore");    // 67
        self.register_simple("deepslate_emerald_ore"); // 68
        self.register_simple("clay");           // 69
        // Snow layer: layers 1-8 (3 bits). Default: 1 layer.
        self.register("snow", vec![properties::LAYERS], 0); // 70
        self.register_simple("seagrass");       // 71
        self.register_simple("tall_seagrass_lower"); // 72
        self.register_simple("tall_seagrass_upper"); // 73
        // Kelp: age 0-25 (5 bits). Default: age=0.
        self.register("kelp", vec![properties::AGE_25], 0); // 74
        self.register_simple("kelp_plant");     // 75
        self.register_simple("brown_mushroom_block"); // 76
        self.register_simple("red_mushroom_block"); // 77
        self.register_simple("mushroom_stem");  // 78
        self.register_simple("netherrack");     // 79
        self.register_simple("soul_sand");      // 80
        self.register_simple("soul_soil");      // 81
        self.register_simple("basalt");         // 82
        self.register_simple("blackstone");     // 83
        self.register_simple("crimson_nylium"); // 84
        self.register_simple("warped_nylium");  // 85
        self.register_simple("nether_wart_block"); // 86
        self.register_simple("warped_wart_block"); // 87
        self.register_simple("end_stone");      // 88

        // === IDs 89+: Tier 1 stateful blocks ===

        // Oak door: facing(4,2bit) + half(2,1bit) + hinge(2,1bit) + open(2,1bit) + powered(2,1bit)
        // = 64 states, 6 bits. Default: facing=north, half=lower, hinge=left, open=false, powered=false
        // raw: facing=0, half=1(lower), hinge=0(left), open=1(false), powered=1(false)
        // bits: powered(1)=1, open(1)=1, hinge(1)=0, half(1)=1, facing(2)=00 → 0b1_1_0_1_00 = 0b110100 = 52
        let door_props = || vec![
            properties::FACING,
            properties::HALF,
            properties::HINGE,
            properties::OPEN,
            properties::POWERED,
        ];
        let door_default = 52u16;
        self.register("oak_door", door_props(), door_default); // 89

        // Oak stairs: facing(4,2bit) + half(2,1bit) + shape(5,3bit) + waterlogged(2,1bit)
        // = 80 states, 7 bits. Default: facing=north, half=bottom, shape=straight, waterlogged=false
        // raw: facing=0, half=1(bottom), shape=0(straight), waterlogged=1(false)
        // bits: waterlogged(1)=1, shape(3)=000, half(1)=1, facing(2)=00 → 0b1_000_1_00 = 0b1000100 = 68
        let stairs_props = || vec![
            properties::FACING,
            properties::HALF_STAIRS,
            properties::STAIRS_SHAPE,
            properties::WATERLOGGED,
        ];
        let stairs_default = 68u16;
        self.register("oak_stairs", stairs_props(), stairs_default); // 90

        // Oak slab: type(3,2bit) + waterlogged(2,1bit) = 6 states, 3 bits.
        // Default: type=bottom(1), waterlogged=false(1)
        // bits: waterlogged(1)=1, type(2)=01 → 0b1_01 = 5
        let slab_props = || vec![properties::SLAB_TYPE, properties::WATERLOGGED];
        let slab_default = 5u16;
        self.register("oak_slab", slab_props(), slab_default); // 91

        // Oak fence: north+east+south+west(4×1bit) + waterlogged(1bit) = 32 states, 5 bits.
        // Default: all connections=false(1), waterlogged=false(1) → 0b11111 = 31
        let fence_props = || vec![
            properties::NORTH,
            properties::EAST,
            properties::SOUTH,
            properties::WEST,
            properties::WATERLOGGED,
        ];
        let fence_default = 31u16;
        self.register("oak_fence", fence_props(), fence_default); // 92

        // Cobblestone wall: north+east+south+west(wall_side: 3 values each, 2bit) + up(1bit) + waterlogged(1bit)
        // = 3^4 * 2 * 2 = 324 states, 10 bits.
        // Default: all sides=none(0), up=true(0), waterlogged=false(1)
        // bits: waterlogged(1)=1, up(1)=0, west(2)=00, south(2)=00, east(2)=00, north(2)=00 → 0b1_0_00_00_00_00 = 0b10000000 = 128
        let wall_props = || vec![
            Property::Enum { name: "north", values: &["none", "low", "tall"] },
            Property::Enum { name: "east", values: &["none", "low", "tall"] },
            Property::Enum { name: "south", values: &["none", "low", "tall"] },
            Property::Enum { name: "west", values: &["none", "low", "tall"] },
            properties::UP,
            properties::WATERLOGGED,
        ];
        let wall_default = 128u16;
        self.register("cobblestone_wall", wall_props(), wall_default); // 93

        self.register_simple("torch");          // 94
        self.register_simple("crafting_table"); // 95

        // Furnace: facing(4,2bit) + lit(2,1bit) = 8 states, 3 bits.
        // Default: facing=north(0), lit=false(1) → 0b1_00 = 4
        self.register("furnace", vec![properties::FACING, properties::LIT], 4); // 96

        // Farmland: moisture 0-7 (3 bits). Default: moisture=0.
        self.register("farmland", vec![properties::MOISTURE], 0); // 97

        // TNT: unstable(bool). Default: false(1).
        self.register("tnt", vec![properties::UNSTABLE], 1); // 98

        // Glass pane: same as fence (north+east+south+west+waterlogged).
        self.register("glass_pane", fence_props(), fence_default); // 99

        // Iron door: same as oak door.
        self.register("iron_door", door_props(), door_default); // 100

        // Stone stairs: same as oak stairs.
        self.register("stone_stairs", stairs_props(), stairs_default); // 101

        // Stone slab: same as oak slab.
        self.register("stone_slab", slab_props(), slab_default); // 102

        // === IDs 103+: Fluid-system blocks ===
        self.register_simple("obsidian");       // 103
        self.register_simple("cobblestone");    // 104
        self.register_simple("magma_block");    // 105
        // Bubble column: drag(bool). MC default state: DRAG_DOWN=true
        // (BubbleColumnBlock.registerDefaultState). Boolean raw 0 = true.
        self.register("bubble_column", vec![properties::DRAG], 0); // 106

        // === IDs 107+: Redstone-system blocks ===

        // Redstone wire: 4 sides (3 values each, 2 bits) + power (4 bits) = 12 bits.
        // Default: all none, power=0 → 0.
        let wire_props = || vec![
            properties::REDSTONE_NORTH,
            properties::REDSTONE_EAST,
            properties::REDSTONE_SOUTH,
            properties::REDSTONE_WEST,
            properties::POWER,
        ];
        self.register("redstone_wire", wire_props(), 0); // 107

        // Redstone torch: lit(bool). Default: lit=true (raw 0).
        self.register("redstone_torch", vec![properties::LIT], 0); // 108
        // Wall torch: facing(2 bits) + lit. Default: north, lit → 0.
        self.register(
            "redstone_wall_torch",
            vec![properties::FACING, properties::LIT],
            0,
        ); // 109

        // Repeater: facing(2) + delay(2, 1-4) + locked(1) + powered(1) = 6 bits.
        // Default: north, delay=1, locked=false(16), powered=false(32) → 48.
        self.register(
            "repeater",
            vec![
                properties::FACING,
                properties::DELAY,
                properties::LOCKED,
                properties::POWERED,
            ],
            48,
        ); // 110

        // Comparator: facing(2) + mode(1) + powered(1) = 4 bits.
        // Default: north, compare, powered=false(8) → 8.
        self.register(
            "comparator",
            vec![properties::FACING, properties::COMPARATOR_MODE, properties::POWERED],
            8,
        ); // 111

        // Observer: facing_all(3) + powered(1). Default: south(3), powered=false(8) → 11.
        self.register(
            "observer",
            vec![properties::FACING_ALL, properties::POWERED],
            11,
        ); // 112

        // Buttons: facing(2) + powered(1) + face(2) = 5 bits.
        // Default: north, powered=false(4), face=wall(8) → 12.
        let button_props = || vec![properties::FACING, properties::POWERED, properties::ATTACH_FACE];
        self.register("stone_button", button_props(), 12); // 113
        self.register("oak_button", button_props(), 12); // 114

        // Lever: same layout as buttons → 12.
        self.register("lever", button_props(), 12); // 115

        // Pressure plates: powered(bool). Default: false → 1.
        self.register("stone_pressure_plate", vec![properties::POWERED], 1); // 116
        self.register("oak_pressure_plate", vec![properties::POWERED], 1); // 117
        // Weighted plates: power 0-15. Default: 0.
        self.register("light_weighted_pressure_plate", vec![properties::POWER], 0); // 118
        self.register("heavy_weighted_pressure_plate", vec![properties::POWER], 0); // 119

        // Tripwire: 7 booleans (powered..west). Default: all false → 127.
        self.register(
            "tripwire",
            vec![
                properties::POWERED,
                properties::ATTACHED,
                properties::DISARMED,
                properties::NORTH,
                properties::EAST,
                properties::SOUTH,
                properties::WEST,
            ],
            127,
        ); // 120

        // Tripwire hook: facing(2) + powered(1) + attached(1).
        // Default: north, powered=false(4), attached=false(8) → 12.
        self.register(
            "tripwire_hook",
            vec![properties::FACING, properties::POWERED, properties::ATTACHED],
            12,
        ); // 121

        // Daylight detector: power(4) + inverted(1). Default: 0 + inverted=false(16) → 16.
        self.register(
            "daylight_detector",
            vec![properties::POWER, properties::INVERTED],
            16,
        ); // 122

        // Target: power 0-15. Default: 0.
        self.register("target", vec![properties::POWER], 0); // 123

        // Redstone lamp: lit(bool). Default: false → 1.
        self.register("redstone_lamp", vec![properties::LIT], 1); // 124

        // Note block: instrument(5, 23 values) + powered(1) + note(5, 0-24) = 11 bits.
        // Default: harp, powered=false(32), note=0 → 32.
        self.register(
            "note_block",
            vec![properties::INSTRUMENT, properties::POWERED, properties::NOTE],
            32,
        ); // 125

        // Block of redstone: constant power 15.
        self.register_simple("redstone_block"); // 126

        // Piston / sticky piston: facing_all(3) + extended(1).
        // Default: north(2), extended=false(8) → 10.
        let piston_props = || vec![properties::FACING_ALL, properties::EXTENDED];
        self.register("piston", piston_props(), 10); // 127
        self.register("sticky_piston", piston_props(), 10); // 128

        // Piston head: facing_all(3) + type(1) + short(1) = 5 bits.
        // Default: north(2), normal, short=false(16) → 18.
        self.register(
            "piston_head",
            vec![properties::FACING_ALL, properties::PISTON_TYPE, properties::SHORT],
            18,
        ); // 129

        // Moving piston: facing_all(3) + type(1). Default: north(2) → 2.
        self.register(
            "moving_piston",
            vec![properties::FACING_ALL, properties::PISTON_TYPE],
            2,
        ); // 130

        // Dispenser / dropper: facing_all(3) + triggered(1).
        // Default: north(2), triggered=false(8) → 10.
        let dispenser_props = || vec![properties::FACING_ALL, properties::TRIGGERED];
        self.register("dispenser", dispenser_props(), 10); // 131
        self.register("dropper", dispenser_props(), 10); // 132

        // Hopper: facing_hopper(3) + enabled(1). Default: down, enabled=true → 0.
        self.register(
            "hopper",
            vec![properties::FACING_HOPPER, properties::ENABLED],
            0,
        ); // 133

        // Oak trapdoor: facing(2)+open(1)+half(1)+powered(1)+waterlogged(1) = 6 bits.
        // Default: north, open=false(4), half=bottom(8), powered=false(16),
        // waterlogged=false(32) → 60.
        self.register(
            "oak_trapdoor",
            vec![
                properties::FACING,
                properties::OPEN,
                properties::HALF_STAIRS,
                properties::POWERED,
                properties::WATERLOGGED,
            ],
            60,
        ); // 134

        // Oak fence gate: facing(2)+open(1)+powered(1)+in_wall(1) = 5 bits.
        // Default: north, open=false(4), powered=false(8), in_wall=false(16) → 28.
        self.register(
            "oak_fence_gate",
            vec![properties::FACING, properties::OPEN, properties::POWERED, properties::IN_WALL],
            28,
        ); // 135

        // === IDs 136+: Fire-system blocks ===

        // Fire (MC FireBlock): AGE_15(4 bits) + north/east/south/west/up
        // booleans (5 bits) = 16 * 32 = 512 states, 9 bits.
        // Default (MC FireBlock.registerDefaultState): age=0, all connection
        // booleans false. Boolean raw 1 = false:
        // up(1)=1, west(1)=1, south(1)=1, east(1)=1, north(1)=1, age(4)=0000
        // → 0b1_1_1_1_1_0000 = 496.
        self.register(
            "fire",
            vec![
                properties::AGE_15,
                properties::NORTH,
                properties::EAST,
                properties::SOUTH,
                properties::WEST,
                properties::UP,
            ],
            496,
        ); // 136

        // Soul fire (MC SoulFireBlock): no state properties. Default: 0.
        self.register_simple("soul_fire"); // 137

        // Cake (MC CakeBlock): BITES 0-6, default uneaten (0).
        self.register("cake", vec![properties::BITES], 0); // 138

        // === IDs 139+: Golem-construction blocks ===

        // Iron block / carved pumpkin / jack o'lantern — needed for iron and
        // snow golem building (MC CarvedPumpkinBlock.trySpawnGolem).
        self.register_simple("iron_block");      // 139
        self.register_simple("carved_pumpkin");  // 140
        self.register_simple("jack_o_lantern");  // 141

        // Frogspawn (MC FrogspawnBlock): a scheduled tick after
        // nextInt(3600, 12000) hatches 2-5 tadpoles; `canSurvive` needs
        // water below and air above.
        self.register_simple("frogspawn");       // 142

        // Nether portal (MC NetherPortalBlock): AXIS=X (state 0, east-west)
        // or AXIS=Z (state 1, north-south); placed by portal frame ignition.
        self.register("nether_portal", vec![properties::AXIS], 0); // 143

        // Creaking heart (MC CreakingHeartBlock): AXIS(2b) + STATE(2b,
        // uprooted/dormant/awake) + NATURAL(1b). Default state AXIS=Y,
        // STATE=uprooted, NATURAL=false → raw 17 (1 | 0<<2 | 1<<4).
        self.register(
            "creaking_heart",
            vec![
                properties::AXIS,
                properties::CREAKING_HEART_STATE,
                properties::NATURAL,
            ],
            17,
        ); // 144

        // Pale oak logs/wood (MC RotatedPillarBlock): AXIS(2b), default
        // axis=Y → raw 1. Both are in the `#pale_oak_logs` block tag that
        // `CreakingHeartBlock.hasRequiredLogs` and the heart's resin
        // spreading require.
        self.register("pale_oak_log", vec![properties::AXIS], 1);  // 145
        self.register("pale_oak_wood", vec![properties::AXIS], 1); // 146

        // Resin clump (MC Blocks.RESIN_CLUMP) — dropped by creaking hearts;
        // metavox models no multiface facing state.
        self.register_simple("resin_clump");                       // 147

        // End portal frame (MC EndPortalFrameBlock): FACING(2b) + EYE(1b).
        // Default FACING=north(0), EYE=false(raw 1) → 0 | 1<<2 = 4.
        self.register("end_portal_frame", vec![properties::FACING, properties::EYE], 4); // 148
        // End portal (MC EndPortalBlock): no state properties.
        self.register_simple("end_portal");                        // 149

        // === IDs 150-165: Beds (MC BedBlock) ===
        // FACING(2b) + PART(1b) + OCCUPIED(1b). MC default state:
        // FACING=north(0), PART=FOOT(raw 1 → 1<<2), OCCUPIED=false
        // (raw 1 → 1<<3) = 12.
        let bed_props = || vec![properties::FACING, properties::BED_PART, properties::OCCUPIED];
        for name in [
            "white_bed", "orange_bed", "magenta_bed", "light_blue_bed",
            "yellow_bed", "lime_bed", "pink_bed", "gray_bed",
            "light_gray_bed", "cyan_bed", "purple_bed", "blue_bed",
            "brown_bed", "green_bed", "red_bed", "black_bed",
        ] {
            self.register(name, bed_props(), 12); // 150..165
        }

        // === IDs 166-167: Egg blocks ===

        // Turtle egg (MC TurtleEggBlock): HATCH(2b) + EGGS(2b, 1-4).
        // Default HATCH=0, EGGS=1 → raw 0.
        self.register("turtle_egg", vec![properties::HATCH, properties::EGGS], 0); // 166
        // Sniffer egg (MC SnifferEggBlock): HATCH(2b). Default HATCH=0.
        self.register("sniffer_egg", vec![properties::HATCH], 0); // 167

        // === ID 168: Respawn anchor (MC RespawnAnchorBlock) ===
        // CHARGES 0-4 (3 bits). MC default state: CHARGE=0 → raw 0.
        self.register("respawn_anchor", vec![properties::CHARGES], 0); // 168

        // === ID 169: Bell (MC BellBlock) ===
        // FACING(2b, 4 dirs) + POWERED(1b). MC default state:
        // FACING=north(0), POWERED=false → inverted raw 1 << 2 = 4.
        self.register("bell", vec![properties::FACING, properties::POWERED], 4); // 169

        // === IDs 170-171: Suspicious blocks (MC BrushableBlock) ===
        // DUSTED 0-3 (2 bits). MC default state: DUSTED=0 → raw 0.
        self.register("suspicious_sand", vec![properties::DUSTED], 0); // 170
        self.register("suspicious_gravel", vec![properties::DUSTED], 0); // 171

        // === ID 172: Decorated pot (MC DecoratedPotBlock) ===
        // FACING(2b) + WATERLOGGED(1b) + CRACKED(1b). MC default state:
        // FACING=north(0), WATERLOGGED=false, CRACKED=false →
        // inverted raw (1 << 2) | (1 << 3) = 12.
        self.register(
            "decorated_pot",
            vec![properties::FACING, properties::WATERLOGGED, properties::CRACKED],
            12,
        ); // 172

        // === ID 173: End gateway (MC EndGatewayBlock) ===
        // No properties. MC default state → raw 0.
        self.register("end_gateway", vec![], 0); // 173

        // === ID 174: Lectern (MC LecternBlock) ===
        // FACING(2b) + POWERED(1b) + HAS_BOOK(1b). MC default state:
        // FACING=north(0), POWERED=false, HAS_BOOK=false →
        // inverted raw (1 << 2) | (1 << 3) = 12.
        self.register(
            "lectern",
            vec![properties::FACING, properties::POWERED, properties::HAS_BOOK],
            12,
        ); // 174

        // === IDs 175+: Phase 1.5 deferred redstone blocks ===

        // Sculk sensor (MC SculkSensorBlock): PHASE is stored server-side in
        // the block entity (the engine tracks it in SimState.sensor_states),
        // so only POWER(4b) + WATERLOGGED(1b) live in the block state.
        // Default: power=0, waterlogged=false → raw 1 << 4 = 16.
        self.register(
            "sculk_sensor",
            vec![properties::POWER, properties::WATERLOGGED],
            16,
        ); // 175

        // Calibrated sculk sensor (MC CalibratedSculkSensorBlock): adds
        // FACING(2b, horizontal). POWER at bits 2-5, WATERLOGGED at bit 6.
        // Default: north, power=0, waterlogged=false → raw 1 << 6 = 64.
        self.register(
            "calibrated_sculk_sensor",
            vec![properties::FACING, properties::POWER, properties::WATERLOGGED],
            64,
        ); // 176

        // Rail (MC RailBlock): SHAPE(4b, 10 values). Default: north_south → 0.
        self.register("rail", vec![properties::RAIL_SHAPE], 0); // 177

        // Powered rail (MC PoweredRailBlock): SHAPE(4b) + POWERED(1b) +
        // WATERLOGGED(1b). Default: north_south, powered=false,
        // waterlogged=false → raw (1 << 4) | (1 << 5) = 48.
        let straight_rail_props = || {
            vec![
                properties::RAIL_SHAPE,
                properties::POWERED,
                properties::WATERLOGGED,
            ]
        };
        self.register("powered_rail", straight_rail_props(), 48); // 178

        // Detector rail (MC DetectorRailBlock): same layout as powered rail.
        self.register("detector_rail", straight_rail_props(), 48); // 179

        // Activator rail (MC ActivatorRailBlock): same layout.
        self.register("activator_rail", straight_rail_props(), 48); // 180

        // Crafter (MC CrafterBlock): ORIENTATION(3b, the 6 front directions —
        // the engine stores only the front; MC packs FrontAndTop front+top in
        // 24 states) + TRIGGERED(1b) + CRAFTING(1b) = 5 bits.
        // Default: front=north(2), triggered=false(8), crafting=false(16) → 26.
        self.register(
            "crafter",
            vec![
                Property::Enum {
                    name: "orientation",
                    values: &["down", "up", "north", "south", "west", "east"],
                },
                properties::TRIGGERED,
                Property::Boolean { name: "crafting" },
            ],
            26,
        ); // 181

        // Command blocks (MC CommandBlock / ChainCommandBlock /
        // RepeatingCommandBlock): FACING_ALL(3b) + CONDITIONAL(1b) = 4 bits.
        // Default: facing=north(2), conditional=false(8) → 10.
        let command_block_props = || {
            vec![
                properties::FACING_ALL,
                Property::Boolean { name: "conditional" },
            ]
        };
        self.register("command_block", command_block_props(), 10); // 182
        self.register("chain_command_block", command_block_props(), 10); // 183
        self.register("repeating_command_block", command_block_props(), 10); // 184

        // === ID 185: Pointed dripstone (MC `PointedDripstoneBlock`) ===
        // Three properties per MC 1.21.11 (the old 1.17-era `TIP` property
        // was removed): TIP_DIRECTION (VERTICAL_DIRECTION: down/up, 1 bit),
        // THICKNESS (DRIPSTONE_THICKNESS: tip_merge/tip/frustum/middle/base,
        // 3 bits — MC enum order) + WATERLOGGED (1 bit) = 5 bits, 20 states.
        // MC `registerDefaultState`: TIP_DIRECTION=UP (raw 1), THICKNESS=TIP
        // (raw 1), WATERLOGGED=false (raw 1). First property is the LSB:
        // tip_direction(1) | thickness(3)<<1 | waterlogged(1)<<4
        // → 1 | 1<<1 | 1<<4 = 19.
        self.register(
            "pointed_dripstone",
            vec![
                Property::Enum { name: "tip_direction", values: &["down", "up"] },
                Property::Enum {
                    name: "thickness",
                    values: &["tip_merge", "tip", "frustum", "middle", "base"],
                },
                properties::WATERLOGGED,
            ],
            19,
        ); // 185

        // === IDs 186+: Phase 6.x rendering batch blocks ===

        // Glass (MC `GlassBlock`): no state properties — a simple
        // translucent cube (`models/block/glass.json` → cube_all).
        self.register_simple("glass"); // 186

        // Bookshelf (MC `BookshelfBlock`): no state properties. The asset
        // model (`models/block/bookshelf.json`) bakes per-side books — the
        // engine's "connected texture" equivalent for bookshelves is the
        // vanilla side texture itself.
        self.register_simple("bookshelf"); // 187

        // Chest (MC `ChestBlock`): the engine keeps the minimal state the
        // mesher needs — FACING(2b) + WATERLOGGED(1b) = 3 bits. MC 1.21 also
        // has TYPE (single/left/right) for double chests, which the engine's
        // single-cube chest model doesn't use. The chest blockstate JSON is
        // particle-only (MC renders it with ChestRenderer), so the mesher
        // bakes the synthetic `synthetic_chest_model` instead.
        // Default: FACING=north(0), WATERLOGGED=false → raw 1 << 2 = 4.
        self.register(
            "chest",
            vec![properties::FACING, properties::WATERLOGGED],
            4,
        ); // 188

        // Campfire (MC `CampfireBlock`): FACING(2b) + LIT(1b) +
        // SIGNAL_FIRE(1b) + WATERLOGGED(1b) = 5 bits, 32 states. MC default
        // state: FACING=north(0), LIT=true (raw 0), SIGNAL_FIRE=false
        // (raw 1), WATERLOGGED=false (raw 1) → 0 | 0<<2 | 1<<3 | 1<<4 = 24.
        self.register(
            "campfire",
            vec![
                properties::FACING,
                properties::LIT,
                Property::Boolean { name: "signal_fire" },
                properties::WATERLOGGED,
            ],
            24,
        ); // 189

        // Enchanting table (MC `EnchantingTableBlock`): no state properties.
        self.register_simple("enchanting_table"); // 190

        // === IDs 191+: Phase 6.x block-entity batch (GAP 6.1) ===

        // Spawner (MC `SpawnerBlock`): no state properties — the spawned
        // mob config lives in the block entity NBT (the engine's default
        // spawner mob is `minecraft:zombie`, see `tick_spawners_and_conduits`).
        self.register_simple("spawner"); // 191

        // Trial spawner (MC `TrialSpawnerBlock`): TRIAL_SPAWNER_STATE (3 bits
        // — MC `TrialSpawnerState` enum order: inactive, waiting_for_players,
        // active, waiting_for_reward_ejection, ejecting_reward, cooldown) +
        // OMINOUS (1 bit) = 4 bits. MC default: INACTIVE (raw 0),
        // ominous=false (inverted raw 1 at bit 3) → 1 << 3 = 8.
        self.register(
            "trial_spawner",
            vec![
                Property::Enum {
                    name: "trial_spawner_state",
                    values: &[
                        "inactive",
                        "waiting_for_players",
                        "active",
                        "waiting_for_reward_ejection",
                        "ejecting_reward",
                        "cooldown",
                    ],
                },
                Property::Boolean { name: "ominous" },
            ],
            8,
        ); // 192

        // Vault (MC `VaultBlock`): FACING(2b) + VAULT_STATE (2b — MC
        // `VaultState` enum order: inactive, active, unlocking, ejecting) +
        // OMINOUS(1b) = 5 bits. MC default: FACING=north(0), INACTIVE(0),
        // ominous=false (inverted raw 1) → 1 << 4 = 16.
        self.register(
            "vault",
            vec![
                properties::FACING,
                Property::Enum {
                    name: "vault_state",
                    values: &["inactive", "active", "unlocking", "ejecting"],
                },
                Property::Boolean { name: "ominous" },
            ],
            16,
        ); // 193

        // Conduit (MC `ConduitBlock`): WATERLOGGED(1b). MC
        // `registerDefaultState` sets WATERLOGGED=true → inverted raw 0.
        self.register("conduit", vec![properties::WATERLOGGED], 0); // 194

        // Skulls (MC `SkullBlock`): ROTATION_16 (4 bits, 16 rotations) —
        // `SkullBlock.registerDefaultState` sets ROTATION=0. Note the
        // non-wall skull variants in MC all share this one property.
        let skull_props = || vec![properties::ROTATION_16];
        self.register("skeleton_skull", skull_props(), 0); // 195
        self.register("wither_skeleton_skull", skull_props(), 0); // 196
        self.register("zombie_head", skull_props(), 0); // 197
        self.register("player_head", skull_props(), 0); // 198
        self.register("creeper_head", skull_props(), 0); // 199

        // Oak standing sign (MC `StandingSignBlock`): ROTATION_16 (4 bits) +
        // WATERLOGGED (1 bit) = 5 bits. MC default: rotation=0,
        // waterlogged=false (inverted raw 1) → 1 << 4 = 16.
        self.register(
            "oak_sign",
            vec![properties::ROTATION_16, properties::WATERLOGGED],
            16,
        ); // 200

        // Oak hanging sign (MC `CeilingHangingSignBlock`): ROTATION_16 (4b)
        // + ATTACHED (1b) + WATERLOGGED (1b) = 6 bits. MC 1.21.11 default:
        // rotation=0, ATTACHED=false (inverted raw 1), waterlogged=false
        // (inverted raw 1) → 1 << 4 | 1 << 5 = 48.
        self.register(
            "oak_hanging_sign",
            vec![
                properties::ROTATION_16,
                properties::ATTACHED,
                properties::WATERLOGGED,
            ],
            48,
        ); // 201

        // Chiseled bookshelf (MC `ChiseledBookShelfBlock`): FACING(2b) +
        // SLOT_0..SLOT_5_OCCUPIED (6 × 1b) = 8 bits. MC default:
        // FACING=north(0), all slots empty (inverted raw 1 each, bits 2-7)
        // → 0b111111_00 = 252.
        self.register(
            "chiseled_bookshelf",
            vec![
                properties::FACING,
                Property::Boolean { name: "slot_0_occupied" },
                Property::Boolean { name: "slot_1_occupied" },
                Property::Boolean { name: "slot_2_occupied" },
                Property::Boolean { name: "slot_3_occupied" },
                Property::Boolean { name: "slot_4_occupied" },
                Property::Boolean { name: "slot_5_occupied" },
            ],
            252,
        ); // 202

        // Structure block (MC `StructureBlock`): MODE (2 bits) — the enum
        // order matches `StructureMode`: SAVE(0), LOAD(1), CORNER(2),
        // DATA(3) (StructureBlock.java:25-35 — `registerDefaultState` sets
        // MODE=LOAD, NOT save).
        self.register(
            "structure_block",
            vec![Property::Enum {
                name: "mode",
                values: &["save", "load", "corner", "data"],
            }],
            1, // LOAD
        ); // 203

        // Jigsaw block (MC `JigsawBlock`): ORIENTATION — `FrontAndTop` has
        // 12 values (NOT 16; JigsawBlock.java:24, FrontAndTop.java:6-8), so
        // 4 bits. Default NORTH_UP (ordinal 10) per JigsawBlock.java:33.
        self.register(
            "jigsaw_block",
            vec![Property::Enum {
                name: "orientation",
                values: &[
                    "down_east",
                    "down_north",
                    "down_south",
                    "down_west",
                    "up_east",
                    "up_north",
                    "up_south",
                    "up_west",
                    "west_up",
                    "east_up",
                    "north_up",
                    "south_up",
                ],
            }],
            10, // north_up
        ); // 204

        // === ID 205: Sculk shrieker (MC `SculkShriekerBlock`) ===
        // SHRIEKING(1b) + WATERLOGGED(1b) + CAN_SUMMON(1b) — the exact MC
        // property layout (SculkShriekerBlock.java:37-39, 50-58, in state
        // definition order). MC default: shrieking=false,
        // waterlogged=false, can_summon=false — booleans are inverted
        // (false = raw 1), so all three bits set → 1 | 2 | 4 = 7.
        self.register(
            "sculk_shrieker",
            vec![
                Property::Boolean { name: "shrieking" },
                properties::WATERLOGGED,
                Property::Boolean { name: "can_summon" },
            ],
            7,
        ); // 205
    }
}

impl Default for BlockRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Default state_data for a block id (MC's `defaultBlockState().stateId`).
/// Worldgen and the anvil loader write this instead of hardcoding 0, so
/// blocks whose default isn't the all-zeros state (e.g. grass_block with
/// snowy=false = raw 1) still resolve the correct model.
pub fn default_state_data(id: u16) -> u16 {
    static REG: OnceLock<BlockRegistry> = OnceLock::new();
    REG.get_or_init(BlockRegistry::new).default_state(BlockId(id)).state_data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_all_base_blocks() {
        let reg = BlockRegistry::new();
        assert!(reg.block_count() >= 103);
        assert_eq!(reg.name(BlockId(0)), "air");
        assert_eq!(reg.name(BlockId(1)), "stone");
        assert_eq!(reg.name(BlockId(88)), "end_stone");
    }

    #[test]
    fn registry_state_counts() {
        let reg = BlockRegistry::new();
        // Air: no properties
        assert_eq!(reg.state_definition(BlockId(0)).state_count, 1);
        // Water: level 0-15 = 16 states
        assert_eq!(reg.state_definition(BlockId(4)).state_count, 16);
        // Oak door: 64 states
        assert_eq!(reg.state_definition(BlockId(89)).state_count, 64);
        // Oak stairs: 80 states
        assert_eq!(reg.state_definition(BlockId(90)).state_count, 80);
        // Oak slab: 6 states
        assert_eq!(reg.state_definition(BlockId(91)).state_count, 6);
        // Oak fence: 32 states
        assert_eq!(reg.state_definition(BlockId(92)).state_count, 32);
        // Cobblestone wall: 324 states
        assert_eq!(reg.state_definition(BlockId(93)).state_count, 324);
        // Farmland: 8 states
        assert_eq!(reg.state_definition(BlockId(97)).state_count, 8);
    }

    #[test]
    fn registry_default_states() {
        let reg = BlockRegistry::new();
        // Stone default: state_data=0
        assert_eq!(reg.default_state(BlockId(1)).state_data, 0);
        // Oak fence default: all disconnected + not waterlogged
        let fence = reg.default_state(BlockId(92));
        let def = reg.state_definition(BlockId(92));
        assert_eq!(def.get_by_name(fence.state_data, "north"), Some(1)); // false
        assert_eq!(def.get_by_name(fence.state_data, "waterlogged"), Some(1)); // false
    }

    #[test]
    fn registry_by_name() {
        let reg = BlockRegistry::new();
        assert_eq!(reg.by_name("stone"), Some(BlockId(1)));
        assert_eq!(reg.by_name("oak_door"), Some(BlockId(89)));
        assert_eq!(reg.by_name("nonexistent"), None);
    }

    #[test]
    fn door_state_manipulation() {
        let reg = BlockRegistry::new();
        let door_id = BlockId(89);
        let def = reg.state_definition(door_id);
        let state = reg.default_state(door_id);

        // Default: facing=north, half=lower, hinge=left, open=false, powered=false
        assert_eq!(def.get_by_name(state.state_data, "facing"), Some(0)); // north
        assert_eq!(def.get_by_name(state.state_data, "half"), Some(1)); // lower
        assert_eq!(def.get_by_name(state.state_data, "open"), Some(1)); // false

        // Open the door
        let opened = def.set_by_name(state.state_data, "open", 0).unwrap(); // true
        assert_eq!(def.get_by_name(opened, "open"), Some(0)); // true
        assert_eq!(def.get_by_name(opened, "facing"), Some(0)); // still north

        // Rotate to east
        let rotated = def.set_by_name(state.state_data, "facing", 3).unwrap(); // east
        assert_eq!(def.get_by_name(rotated, "facing"), Some(3)); // east
        assert_eq!(def.get_by_name(rotated, "open"), Some(1)); // still false
    }

    #[test]
    fn leaves_default_is_far_and_not_persistent() {
        let reg = BlockRegistry::new();
        let leaves_id = BlockId(32);
        let def = reg.state_definition(leaves_id);
        let state = reg.default_state(leaves_id);
        // distance domain should be 7 (max), persistent should be false(1)
        assert_eq!(def.get_by_name(state.state_data, "distance"), Some(7));
        assert_eq!(def.get_by_name(state.state_data, "persistent"), Some(1)); // false
    }

    #[test]
    fn fire_state_encoding() {
        let reg = BlockRegistry::new();
        let fire = reg.by_name("fire").unwrap();
        let soul_fire = reg.by_name("soul_fire").unwrap();
        assert_eq!(fire, BlockId(136));
        assert_eq!(soul_fire, BlockId(137));

        // Fire: age 0-15 × 2^5 connection booleans = 512 states.
        let def = reg.state_definition(fire);
        assert_eq!(def.state_count, 512);

        // MC FireBlock.registerDefaultState: age=0, all connections false.
        let state = reg.default_state(fire);
        assert_eq!(def.get_by_name(state.state_data, "age"), Some(0));
        for prop in ["north", "east", "south", "west", "up"] {
            assert_eq!(def.get_by_name(state.state_data, prop), Some(1), "{prop} should be false");
        }

        // Age round-trips at the extremes.
        let aged = def.set_by_name(state.state_data, "age", 15).unwrap();
        assert_eq!(def.get_by_name(aged, "age"), Some(15));
        assert_eq!(def.get_by_name(aged, "north"), Some(1)); // untouched

        // Soul fire: no properties.
        assert_eq!(reg.state_definition(soul_fire).state_count, 1);
    }

    #[test]
    fn cake_block_registration() {
        let reg = BlockRegistry::new();
        let cake = reg.by_name("cake").unwrap();
        assert_eq!(cake, BlockId(138));
        // BITES 0-6 → 7 states.
        let def = reg.state_definition(cake);
        assert_eq!(def.state_count, 7);
        // Default: uneaten (bites = 0).
        let state = reg.default_state(cake);
        assert_eq!(def.get_by_name(state.state_data, "bites"), Some(0));
        let bitten = def.set_by_name(state.state_data, "bites", 6).unwrap();
        assert_eq!(def.get_by_name(bitten, "bites"), Some(6));
    }

    #[test]
    fn pointed_dripstone_registration() {
        let reg = BlockRegistry::new();
        let drip = reg.by_name("pointed_dripstone").unwrap();
        assert_eq!(drip, BlockId(185));
        let def = reg.state_definition(drip);
        // tip_direction(2) × thickness(5) × waterlogged(2) = 20 states.
        assert_eq!(def.state_count, 20);
        // MC `registerDefaultState`: TIP_DIRECTION=UP, THICKNESS=TIP,
        // WATERLOGGED=false.
        let state = reg.default_state(drip);
        assert_eq!(def.get_by_name(state.state_data, "tip_direction"), Some(1)); // up
        assert_eq!(def.get_by_name(state.state_data, "thickness"), Some(1)); // tip
        assert_eq!(def.get_by_name(state.state_data, "waterlogged"), Some(1)); // false
        // A downward stalactite tip: direction down(0), thickness tip(1),
        // not waterlogged → tip_direction(0) | 1<<1 | 1<<4 = 18.
        let tip = def.set_by_name(state.state_data, "tip_direction", 0).unwrap();
        assert_eq!(tip, 18);
        assert_eq!(def.get_by_name(tip, "thickness"), Some(1));
        assert_eq!(def.get_by_name(tip, "tip_direction"), Some(0));
    }

    #[test]
    fn phase6_batch_blocks() {
        let reg = BlockRegistry::new();
        // Glass + bookshelf: simple blocks.
        assert_eq!(reg.by_name("glass"), Some(BlockId(186)));
        assert_eq!(reg.by_name("bookshelf"), Some(BlockId(187)));
        assert_eq!(reg.state_definition(BlockId(186)).state_count, 1);
        // Chest: facing(4) × waterlogged(2) = 8 states.
        assert_eq!(reg.by_name("chest"), Some(BlockId(188)));
        assert_eq!(reg.state_definition(BlockId(188)).state_count, 8);
        // Campfire: facing(4) × lit(2) × signal_fire(2) × waterlogged(2) = 32.
        let campfire = reg.by_name("campfire").unwrap();
        assert_eq!(campfire, BlockId(189));
        let def = reg.state_definition(campfire);
        assert_eq!(def.state_count, 32);
        // MC default: LIT=true, SIGNAL_FIRE=false, WATERLOGGED=false.
        let state = reg.default_state(campfire);
        assert_eq!(def.get_by_name(state.state_data, "lit"), Some(0)); // true
        assert_eq!(def.get_by_name(state.state_data, "signal_fire"), Some(1)); // false
        assert_eq!(def.get_by_name(state.state_data, "waterlogged"), Some(1)); // false
        // Extinguish: set lit=false (raw 1) → default 24 | 1<<2 = 28.
        let out = def.set_by_name(state.state_data, "lit", 1).unwrap();
        assert_eq!(out, 28);
        assert_eq!(reg.by_name("enchanting_table"), Some(BlockId(190)));
    }

    #[test]
    fn phase6x_block_entity_batch() {
        let reg = BlockRegistry::new();
        // Spawner: simple block.
        assert_eq!(reg.by_name("spawner"), Some(BlockId(191)));
        assert_eq!(reg.state_definition(BlockId(191)).state_count, 1);
        // Trial spawner: trial_spawner_state (6 values — MC `TrialSpawnerState`
        // order: inactive, waiting_for_players, active,
        // waiting_for_reward_ejection, ejecting_reward, cooldown) × ominous(1b)
        // = 12 states, default INACTIVE + ominous=false → raw 8.
        let ts = reg.by_name("trial_spawner").unwrap();
        assert_eq!(ts, BlockId(192));
        let ts_def = reg.state_definition(ts);
        assert_eq!(ts_def.state_count, 12);
        let ts_state = reg.default_state(ts);
        assert_eq!(ts_def.get_by_name(ts_state.state_data, "trial_spawner_state"), Some(0));
        assert_eq!(ts_def.get_by_name(ts_state.state_data, "ominous"), Some(1)); // false
        // Vault: facing(2b) × vault_state(2b) × ominous(1b) = 32 states,
        // default north + inactive + ominous=false → raw 16.
        let vault = reg.by_name("vault").unwrap();
        assert_eq!(vault, BlockId(193));
        let v_def = reg.state_definition(vault);
        assert_eq!(v_def.state_count, 32);
        let v_state = reg.default_state(vault);
        assert_eq!(v_def.get_by_name(v_state.state_data, "facing"), Some(0));
        assert_eq!(v_def.get_by_name(v_state.state_data, "vault_state"), Some(0));
        assert_eq!(v_def.get_by_name(v_state.state_data, "ominous"), Some(1)); // false
        // Conduit: waterlogged(1b), MC default WATERLOGGED=true → raw 0.
        let conduit = reg.by_name("conduit").unwrap();
        assert_eq!(conduit, BlockId(194));
        let c_def = reg.state_definition(conduit);
        assert_eq!(c_def.state_count, 2);
        assert_eq!(c_def.get_by_name(reg.default_state(conduit).state_data, "waterlogged"), Some(0)); // true
        // Skulls: rotation 0-15 (16 states each), default rotation=0.
        for (name, id) in [
            ("skeleton_skull", 195),
            ("wither_skeleton_skull", 196),
            ("zombie_head", 197),
            ("player_head", 198),
            ("creeper_head", 199),
        ] {
            let b = reg.by_name(name).unwrap();
            assert_eq!(b, BlockId(id));
            let def = reg.state_definition(b);
            assert_eq!(def.state_count, 16);
            assert_eq!(def.get_by_name(reg.default_state(b).state_data, "rotation"), Some(0));
        }
        // Oak sign: rotation(4b) + waterlogged(1b) = 32 states,
        // default rotation=0 + waterlogged=false → raw 16.
        let sign = reg.by_name("oak_sign").unwrap();
        assert_eq!(sign, BlockId(200));
        let s_def = reg.state_definition(sign);
        assert_eq!(s_def.state_count, 32);
        let s_state = reg.default_state(sign);
        assert_eq!(s_def.get_by_name(s_state.state_data, "rotation"), Some(0));
        assert_eq!(s_def.get_by_name(s_state.state_data, "waterlogged"), Some(1)); // false
        // Oak hanging sign: rotation(4b) + attached(1b) + waterlogged(1b) =
        // 64 states; MC default attached=false + waterlogged=false → raw 48.
        let hs = reg.by_name("oak_hanging_sign").unwrap();
        assert_eq!(hs, BlockId(201));
        let h_def = reg.state_definition(hs);
        assert_eq!(h_def.state_count, 64);
        let h_state = reg.default_state(hs);
        assert_eq!(h_def.get_by_name(h_state.state_data, "rotation"), Some(0));
        assert_eq!(h_def.get_by_name(h_state.state_data, "attached"), Some(1)); // false
        assert_eq!(h_def.get_by_name(h_state.state_data, "waterlogged"), Some(1)); // false
        // Chiseled bookshelf: facing(2b) + 6 occupied bits = 256 states;
        // default north + all empty → raw 252.
        let shelf = reg.by_name("chiseled_bookshelf").unwrap();
        assert_eq!(shelf, BlockId(202));
        let ch_def = reg.state_definition(shelf);
        assert_eq!(ch_def.state_count, 256);
        let ch_state = reg.default_state(shelf);
        assert_eq!(ch_def.get_by_name(ch_state.state_data, "facing"), Some(0));
        for i in 0..6 {
            assert_eq!(
                ch_def.get_by_name(ch_state.state_data, &format!("slot_{}_occupied", i)),
                Some(1), // false
                "slot_{} should be empty by default", i
            );
        }
        // A shelf with slot 2 filled: facing=0 + slot_2 raw 0 → 252 & !(1<<4) = 236.
        let filled = ch_def.set_by_name(ch_state.state_data, "slot_2_occupied", 0).unwrap();
        assert_eq!(filled, 236);
    }

    #[test]
    fn structure_and_jigsaw_blocks() {
        let reg = BlockRegistry::new();
        // Structure block: MODE (2 bits, 4 values) — MC `StructureMode`
        // order save(0)/load(1)/corner(2)/data(3); MC default is LOAD.
        let sb = reg.by_name("structure_block").unwrap();
        assert_eq!(sb, BlockId(203));
        let s_def = reg.state_definition(sb);
        assert_eq!(s_def.state_count, 4);
        let s_state = reg.default_state(sb);
        assert_eq!(s_def.get_by_name(s_state.state_data, "mode"), Some(1)); // LOAD
        // Switch to SAVE (raw 0) → 0; CORNER → 2; DATA → 3.
        assert_eq!(s_def.set_by_name(s_state.state_data, "mode", 0).unwrap(), 0);
        assert_eq!(s_def.set_by_name(s_state.state_data, "mode", 2).unwrap(), 2);
        assert_eq!(s_def.set_by_name(s_state.state_data, "mode", 3).unwrap(), 3);
        // Jigsaw block: ORIENTATION — `FrontAndTop` has 12 values (4 bits);
        // MC default NORTH_UP (ordinal 10).
        let jb = reg.by_name("jigsaw_block").unwrap();
        assert_eq!(jb, BlockId(204));
        let j_def = reg.state_definition(jb);
        assert_eq!(j_def.state_count, 12);
        let j_state = reg.default_state(jb);
        assert_eq!(j_def.get_by_name(j_state.state_data, "orientation"), Some(10)); // north_up
        assert_eq!(
            j_def.get_by_name(
                j_def.set_by_name(j_state.state_data, "orientation", 0).unwrap(),
                "orientation"
            ),
            Some(0) // down_east
        );
        assert_eq!(j_def.set_by_name(j_state.state_data, "orientation", 11).unwrap(), 11); // south_up
    }
}
