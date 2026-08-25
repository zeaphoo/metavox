//! Block optical properties — MC's `BlockBehaviour` lightBlock / lightEmission /
//! useShapeForLightOcclusion.
//!
//! Values are derived from the 1.21.11 source:
//! - `getLightBlock` (BlockBehaviour.java:282):
//!   `isSolidRender ? 15 : (propagatesSkylightDown ? 0 : 1)`, with per-block
//!   overrides (`LeavesBlock.getLightBlock` = 1).
//! - `lightEmission` from each block's `lightLevel(...)` registration (only
//!   lava emits among metavox's blocks).
//! - `useShapeForLightOcclusion` (only `SnowLayerBlock` among metavox's blocks).
//!
//! Occlusion in MC has two independent mechanisms: the opacity (`light_block`,
//! attenuates light passing *through* a block) and shape occlusion
//! (`use_shape_for_light_occlusion`, blocks light across a *face*). Opaque full
//! cubes rely on `light_block = 15`; the engine's simplified shape test only
//! matters for the snow layer.

use crate::block::BlockId;

/// Optical properties of a block type (MC's per-state lightBlock / lightEmission
/// / useShapeForLightOcclusion / canOcclude).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockOptics {
    /// Opacity: light level lost passing through this block. 0 = transparent,
    /// 15 = fully opaque (MC opaque full cubes report 15, not 16).
    pub light_block: u8,
    /// Emitted light level 0..=15 (MC `lightEmission`).
    pub light_emission: u8,
    /// Use the block's shape (not just opacity) for face occlusion.
    pub use_shape_for_light_occlusion: bool,
    /// MC's `canOcclude`: false for blocks registered with `noOcclusion()` or
    /// `noCollision()` (air, liquids, ice, leaves, powder snow, plants).
    pub can_occlude: bool,
}

impl BlockOptics {
    /// Opaque full cube: blocks all light, emits none.
    const fn opaque() -> Self {
        Self { light_block: 15, light_emission: 0, use_shape_for_light_occlusion: false, can_occlude: true }
    }

    /// Fully transparent: no attenuation, no emission.
    const fn transparent() -> Self {
        Self { light_block: 0, light_emission: 0, use_shape_for_light_occlusion: false, can_occlude: false }
    }

    /// Translucent (attenuates by 1 per block): water, ice, leaves, powder snow.
    const fn translucent() -> Self {
        Self { light_block: 1, light_emission: 0, use_shape_for_light_occlusion: false, can_occlude: false }
    }

    /// A light source with the given emission and opacity.
    const fn emissive(light_block: u8, light_emission: u8) -> Self {
        Self { light_block, light_emission, use_shape_for_light_occlusion: false, can_occlude: false }
    }
}

/// Optical table indexed by `BlockId.0` for metavox's 89 blocks (0..=88).
/// Order must match `metavox_worldgen::blocks`.
const OPTICS: [BlockOptics; 89] = {
    use BlockOptics as O;
    [
        O::transparent(), // 0  air
        O::opaque(),      // 1  stone
        O::opaque(),      // 2  dirt
        O::opaque(),      // 3  grass_block
        O::translucent(), // 4  water (LiquidBlock: lightBlock 1)
        O::opaque(),      // 5  bedrock
        O::opaque(),      // 6  sand
        O::opaque(),      // 7  gravel
        O::opaque(),      // 8  calcite
        O::opaque(),      // 9  coarse_dirt
        O::opaque(),      // 10 deepslate
        O::translucent(), // 11 ice (noOcclusion, full-cube shape -> 1)
        O::opaque(),      // 12 mud
        O::opaque(),      // 13 mycelium
        O::opaque(),      // 14 orange_terracotta
        O::opaque(),      // 15 packed_ice (opaque full cube -> 15)
        O::opaque(),      // 16 podzol
        O::translucent(), // 17 powder_snow (full-cube getShape -> 1)
        O::opaque(),      // 18 red_sand
        O::opaque(),      // 19 red_sandstone
        O::opaque(),      // 20 sandstone
        O::opaque(),      // 21 snow_block
        O::opaque(),      // 22 terracotta
        O::opaque(),      // 23 white_terracotta
        O::opaque(),      // 24 yellow_terracotta
        O::opaque(),      // 25 brown_terracotta
        O::opaque(),      // 26 red_terracotta
        O::opaque(),      // 27 light_gray_terracotta
        O::emissive(1, 15), // 28 lava (LiquidBlock lightBlock 1, lightLevel 15)
        O::opaque(),      // 29 oak_log
        O::opaque(),      // 30 birch_log
        O::opaque(),      // 31 spruce_log
        O::translucent(), // 32 oak_leaves (LeavesBlock.getLightBlock = 1)
        O::translucent(), // 33 birch_leaves
        O::translucent(), // 34 spruce_leaves
        O::transparent(), // 35 short_grass
        O::transparent(), // 36 fern
        O::transparent(), // 37 tall_grass_lower
        O::transparent(), // 38 tall_grass_upper
        O::transparent(), // 39 large_fern_lower
        O::transparent(), // 40 large_fern_upper
        O::transparent(), // 41 dandelion
        O::transparent(), // 42 poppy
        O::transparent(), // 43 oak_sapling
        O::transparent(), // 44 birch_sapling
        O::transparent(), // 45 spruce_sapling
        O::transparent(), // 46 azure_bluet
        O::transparent(), // 47 oxeye_daisy
        O::transparent(), // 48 cornflower
        O::transparent(), // 49 orange_tulip
        O::transparent(), // 50 red_tulip
        O::transparent(), // 51 pink_tulip
        O::transparent(), // 52 white_tulip
        O::opaque(),      // 53 coal_ore
        O::opaque(),      // 54 deepslate_coal_ore
        O::opaque(),      // 55 iron_ore
        O::opaque(),      // 56 deepslate_iron_ore
        O::opaque(),      // 57 copper_ore
        O::opaque(),      // 58 deepslate_copper_ore
        O::opaque(),      // 59 gold_ore
        O::opaque(),      // 60 deepslate_gold_ore
        O::opaque(),      // 61 redstone_ore
        O::opaque(),      // 62 deepslate_redstone_ore
        O::opaque(),      // 63 lapis_ore
        O::opaque(),      // 64 deepslate_lapis_ore
        O::opaque(),      // 65 diamond_ore
        O::opaque(),      // 66 deepslate_diamond_ore
        O::opaque(),      // 67 emerald_ore
        O::opaque(),      // 68 deepslate_emerald_ore
        O::opaque(),      // 69 clay
        // 70 snow (layer): default 1 layer is not a full cube -> lightBlock 0,
        // and SnowLayerBlock uses its shape for light occlusion. canOcclude is
        // true (registered without noOcclusion()).
        BlockOptics { light_block: 0, light_emission: 0, use_shape_for_light_occlusion: true, can_occlude: true },
        O::transparent(), // 71 seagrass
        O::transparent(), // 72 tall_seagrass_lower
        O::transparent(), // 73 tall_seagrass_upper
        O::transparent(), // 74 kelp
        O::transparent(), // 75 kelp_plant
        O::opaque(),      // 76 brown_mushroom_block
        O::opaque(),      // 77 red_mushroom_block
        O::opaque(),      // 78 mushroom_stem
        O::opaque(),      // 79 netherrack
        O::opaque(),      // 80 soul_sand
        O::opaque(),      // 81 soul_soil
        O::opaque(),      // 82 basalt
        O::opaque(),      // 83 blackstone
        O::opaque(),      // 84 crimson_nylium
        O::opaque(),      // 85 warped_nylium
        O::opaque(),      // 86 nether_wart_block
        O::opaque(),      // 87 warped_wart_block
        O::opaque(),      // 88 end_stone
    ]
};

/// Optical properties for a block id. Unknown ids (e.g. `UNMODELED`) map to
/// air-equivalent optics rather than panicking.
#[inline]
pub fn optics_of(id: BlockId) -> BlockOptics {
    OPTICS
        .get(id.0 as usize)
        .copied()
        .unwrap_or_else(BlockOptics::transparent)
}

/// MC's `LightEngine.getOpacity`: `max(1, lightBlock)` — even transparent blocks
/// attenuate by at least 1 when light passes through them.
#[inline]
pub fn opacity_of(id: BlockId) -> u8 {
    optics_of(id).light_block.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_all_blocks() {
        assert_eq!(OPTICS.len(), 89);
    }

    #[test]
    fn key_values_match_mc() {
        assert_eq!(optics_of(BlockId(0)).light_block, 0); // air
        assert_eq!(optics_of(BlockId(1)).light_block, 15); // stone
        assert_eq!(optics_of(BlockId(4)).light_block, 1); // water
        assert_eq!(optics_of(BlockId(32)).light_block, 1); // leaves
        assert_eq!(optics_of(BlockId(28)).light_emission, 15); // lava
        assert_eq!(optics_of(BlockId(28)).light_block, 1); // lava opacity
        assert!(optics_of(BlockId(70)).use_shape_for_light_occlusion); // snow layer
        assert!(!optics_of(BlockId(1)).use_shape_for_light_occlusion);
    }

    #[test]
    fn only_lava_emits() {
        for (id, o) in OPTICS.iter().enumerate() {
            if id == 28 {
                assert_eq!(o.light_emission, 15);
            } else {
                assert_eq!(o.light_emission, 0, "block {id} should not emit");
            }
        }
    }

    #[test]
    fn opacity_is_at_least_one() {
        for id in 0..89u16 {
            assert!(opacity_of(BlockId(id)) >= 1);
        }
        // air: lightBlock 0 -> opacity clamped to 1
        assert_eq!(opacity_of(BlockId(0)), 1);
        // stone: lightBlock 15 -> opacity 15
        assert_eq!(opacity_of(BlockId(1)), 15);
    }

    #[test]
    fn unknown_id_maps_to_air_not_panic() {
        let o = optics_of(BlockId(u16::MAX));
        assert_eq!(o.light_block, 0);
        assert_eq!(o.light_emission, 0);
    }
}
