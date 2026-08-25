//! Common block state properties — 1:1 subset of MC's `BlockStateProperties`.

use crate::state::Property;

// === Directional ===

/// Horizontal facing (4 directions). MC: `HorizontalDirectionalBlock.FACING`
pub const FACING: Property = Property::Enum {
    name: "facing",
    values: &["north", "south", "west", "east"],
};

/// All 6 directions. MC: `DirectionalBlock.FACING`
pub const FACING_ALL: Property = Property::Enum {
    name: "facing",
    values: &["down", "up", "north", "south", "west", "east"],
};

/// Block axis. MC: `RotatedPillarBlock.AXIS`
pub const AXIS: Property = Property::Enum {
    name: "axis",
    values: &["x", "y", "z"],
};

/// MC: `BlockStateProperties.CREAKING_HEART_STATE` — enum order matches
/// `CreakingHeartState`: UPROOTED(0), DORMANT(1), AWAKE(2).
pub const CREAKING_HEART_STATE: Property = Property::Enum {
    name: "state",
    values: &["uprooted", "dormant", "awake"],
};

// === Boolean connections ===

pub const NORTH: Property = Property::Boolean { name: "north" };
pub const EAST: Property = Property::Boolean { name: "east" };
pub const SOUTH: Property = Property::Boolean { name: "south" };
pub const WEST: Property = Property::Boolean { name: "west" };
pub const UP: Property = Property::Boolean { name: "up" };
pub const DOWN: Property = Property::Boolean { name: "down" };

// === Common booleans ===

/// MC: `BlockStateProperties.OPEN`
pub const OPEN: Property = Property::Boolean { name: "open" };
/// MC: `BlockStateProperties.POWERED`
pub const POWERED: Property = Property::Boolean { name: "powered" };
/// MC: `BlockStateProperties.HAS_BOOK` (lectern)
pub const HAS_BOOK: Property = Property::Boolean { name: "has_book" };
/// MC: `BlockStateProperties.WATERLOGGED`
pub const WATERLOGGED: Property = Property::Boolean { name: "waterlogged" };
/// MC: `BlockStateProperties.LIT`
pub const LIT: Property = Property::Boolean { name: "lit" };
/// MC: `BlockStateProperties.SNOWY`
pub const SNOWY: Property = Property::Boolean { name: "snowy" };
/// MC: `BlockStateProperties.PERSISTENT`
pub const PERSISTENT: Property = Property::Boolean { name: "persistent" };
/// MC: `BlockStateProperties.NATURAL`
pub const NATURAL: Property = Property::Boolean { name: "natural" };
/// MC: `BlockStateProperties.UNSTABLE`
pub const UNSTABLE: Property = Property::Boolean { name: "unstable" };
/// MC: `BlockStateProperties.ATTACHED`
pub const ATTACHED: Property = Property::Boolean { name: "attached" };
/// MC: `BlockStateProperties.HANGING`
pub const HANGING: Property = Property::Boolean { name: "hanging" };
/// MC: `BlockStateProperties.HAS_BOTTLE_0/1/2`
pub const HAS_BOTTLE_0: Property = Property::Boolean { name: "has_bottle_0" };
pub const HAS_BOTTLE_1: Property = Property::Boolean { name: "has_bottle_1" };
pub const HAS_BOTTLE_2: Property = Property::Boolean { name: "has_bottle_2" };
/// MC: `BlockStateProperties.EXTENDED` (piston)
pub const EXTENDED: Property = Property::Boolean { name: "extended" };
/// MC: `BlockStateProperties.INVERTED` (daylight detector)
pub const INVERTED: Property = Property::Boolean { name: "inverted" };
/// MC: `BlockStateProperties.TRIGGERED` (dispenser)
pub const TRIGGERED: Property = Property::Boolean { name: "triggered" };
/// MC: `BlockStateProperties.EYE` (end portal frame)
pub const EYE: Property = Property::Boolean { name: "eye" };
/// MC: `BlockStateProperties.SHORT` (piston head)
pub const SHORT: Property = Property::Boolean { name: "short" };
/// MC: `BlockStateProperties.OCCUPIED` (bed)
pub const OCCUPIED: Property = Property::Boolean { name: "occupied" };
/// MC: `BlockStateProperties.DRAG` (bubble column — true = downward/whirlpool)
pub const DRAG: Property = Property::Boolean { name: "drag" };
/// MC: `BlockStateProperties.LOCKED` (repeater)
pub const LOCKED: Property = Property::Boolean { name: "locked" };
/// MC: `BlockStateProperties.ENABLED` (hopper)
pub const ENABLED: Property = Property::Boolean { name: "enabled" };
/// MC: `BlockStateProperties.DISARMED` (tripwire)
pub const DISARMED: Property = Property::Boolean { name: "disarmed" };
/// MC: `BlockStateProperties.IN_WALL` (fence gate)
pub const IN_WALL: Property = Property::Boolean { name: "in_wall" };

// === Enums ===

/// MC: `BlockStateProperties.DOUBLE_BLOCK_HALF`
pub const HALF: Property = Property::Enum {
    name: "half",
    values: &["upper", "lower"],
};

/// MC: `BlockStateProperties.HALF` (stairs)
pub const HALF_STAIRS: Property = Property::Enum {
    name: "half",
    values: &["top", "bottom"],
};

/// MC: `BlockStateProperties.DOOR_HINGE`
pub const HINGE: Property = Property::Enum {
    name: "hinge",
    values: &["left", "right"],
};

/// MC: `BlockStateProperties.SLAB_TYPE`
pub const SLAB_TYPE: Property = Property::Enum {
    name: "type",
    values: &["top", "bottom", "double"],
};

/// MC: `BlockStateProperties.STAIRS_SHAPE`
pub const STAIRS_SHAPE: Property = Property::Enum {
    name: "shape",
    values: &["straight", "inner_left", "inner_right", "outer_left", "outer_right"],
};

/// MC: `BlockStateProperties.WALL_SIDE` (per direction)
pub const WALL_SIDE: Property = Property::Enum {
    name: "wall",
    values: &["none", "low", "tall"],
};

/// MC: `BlockStateProperties.BED_PART`
pub const BED_PART: Property = Property::Enum {
    name: "part",
    values: &["head", "foot"],
};

/// MC: `BlockStateProperties.CHEST_TYPE`
pub const CHEST_TYPE: Property = Property::Enum {
    name: "type",
    values: &["single", "left", "right"],
};

/// MC: `BlockStateProperties.PISTON_TYPE`
pub const PISTON_TYPE: Property = Property::Enum {
    name: "type",
    values: &["normal", "sticky"],
};

/// MC: `BlockStateProperties.RAIL_SHAPE`
pub const RAIL_SHAPE: Property = Property::Enum {
    name: "shape",
    values: &[
        "north_south", "east_west", "ascending_east", "ascending_west",
        "ascending_north", "ascending_south", "south_east", "south_west",
        "north_west", "north_east",
    ],
};

/// MC: `BlockStateProperties.ATTACH_FACE`
pub const ATTACH_FACE: Property = Property::Enum {
    name: "face",
    values: &["floor", "wall", "ceiling"],
};

/// MC: `BlockStateProperties.BAMBOO_LEAVES`
pub const BAMBOO_LEAVES: Property = Property::Enum {
    name: "leaves",
    values: &["none", "small", "large"],
};

/// MC: `RedstoneSide` (wire connection per direction).
pub const REDSTONE_NORTH: Property = Property::Enum {
    name: "north",
    values: &["none", "side", "up"],
};
pub const REDSTONE_EAST: Property = Property::Enum {
    name: "east",
    values: &["none", "side", "up"],
};
pub const REDSTONE_SOUTH: Property = Property::Enum {
    name: "south",
    values: &["none", "side", "up"],
};
pub const REDSTONE_WEST: Property = Property::Enum {
    name: "west",
    values: &["none", "side", "up"],
};

/// MC: `BlockStateProperties.COMPARATOR_MODE`
pub const COMPARATOR_MODE: Property = Property::Enum {
    name: "mode",
    values: &["compare", "subtract"],
};

/// MC: `BlockStateProperties.HORIZONTAL_FACING` for hoppers — down + 4 sides.
pub const FACING_HOPPER: Property = Property::Enum {
    name: "facing",
    values: &["down", "north", "south", "west", "east"],
};

/// MC's `NoteBlockInstrument` enum order (23 values).
pub const INSTRUMENT: Property = Property::Enum {
    name: "instrument",
    values: &[
        "harp", "basedrum", "snare", "hat", "bass", "flute", "bell", "guitar",
        "chime", "xylophone", "iron_xylophone", "cow_bell", "didgeridoo", "bit",
        "banjo", "pling", "zombie", "skeleton", "creeper", "dragon",
        "wither_skeleton", "piglin", "custom_head",
    ],
};

// === Integers ===

/// MC: `BlockStateProperties.LEVEL` (fluid, 0-8 in MC but we use 0-7 for state)
pub const LEVEL: Property = Property::Integer { name: "level", min: 0, max: 15 };

/// MC: `BlockStateProperties.FARMLAND_MOISTURE`
pub const MOISTURE: Property = Property::Integer { name: "moisture", min: 0, max: 7 };

/// MC: `BlockStateProperties.AGE_1` (stage 0-1)
pub const STAGE: Property = Property::Integer { name: "stage", min: 0, max: 1 };

/// MC: `BlockStateProperties.AGE_7`
pub const AGE_7: Property = Property::Integer { name: "age", min: 0, max: 7 };

/// MC: `BlockStateProperties.AGE_15`
pub const AGE_15: Property = Property::Integer { name: "age", min: 0, max: 15 };

/// MC: `BlockStateProperties.AGE_25`
pub const AGE_25: Property = Property::Integer { name: "age", min: 0, max: 25 };

/// MC: `BlockStateProperties.LEVEL_CAULDRON`
pub const LEVEL_CAULDRON: Property = Property::Integer { name: "level", min: 0, max: 3 };

/// MC: `BlockStateProperties.DISTANCE` (leaves)
pub const DISTANCE: Property = Property::Integer { name: "distance", min: 1, max: 7 };

/// MC: `BlockStateProperties.POWER` (redstone)
pub const POWER: Property = Property::Integer { name: "power", min: 0, max: 15 };

/// MC: `BlockStateProperties.LAYERS` (snow)
pub const LAYERS: Property = Property::Integer { name: "layers", min: 1, max: 8 };

/// MC: `BlockStateProperties.BITES` (cake)
pub const BITES: Property = Property::Integer { name: "bites", min: 0, max: 6 };

/// MC: `BlockStateProperties.HATCH` (turtle/sniffer eggs, 0-2)
pub const HATCH: Property = Property::Integer { name: "hatch", min: 0, max: 2 };

/// MC: `BlockStateProperties.EGGS` (turtle egg cluster, 1-4)
pub const EGGS: Property = Property::Integer { name: "eggs", min: 1, max: 4 };

/// MC: `BlockStateProperties.ROTATION_16` (banners, skulls)
pub const ROTATION_16: Property = Property::Integer { name: "rotation", min: 0, max: 15 };

/// MC: `BlockStateProperties.HONEY_LEVEL`
pub const HONEY_LEVEL: Property = Property::Integer { name: "honey_level", min: 0, max: 5 };

/// MC: `BlockStateProperties.DELAY_1_TO_4` (repeater)
pub const DELAY: Property = Property::Integer { name: "delay", min: 1, max: 4 };

/// MC: `BlockStateProperties.NOTE` (note block, 0-24)
pub const NOTE: Property = Property::Integer { name: "note", min: 0, max: 24 };

/// MC: `BlockStateProperties.RESPAWN_ANCHOR_CHARGES` (0-4)
pub const CHARGES: Property = Property::Integer { name: "charges", min: 0, max: 4 };

/// MC: `BlockStateProperties.DUSTED` (suspicious sand/gravel, 0-3)
pub const DUSTED: Property = Property::Integer { name: "dusted", min: 0, max: 3 };

/// MC: `BlockStateProperties.CRACKED` (decorated pot)
pub const CRACKED: Property = Property::Boolean { name: "cracked" };
