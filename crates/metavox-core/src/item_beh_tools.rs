//! Tool item behaviors — MC 1.21.11 `net.minecraft.world.item` classes:
//!
//! - [`AxeBehavior`]          → `AxeItem` (log stripping + copper scraping)
//! - [`ShovelBehavior`]       → `ShovelItem` (dirt pathing, `FLATTENABLES`)
//! - [`HoeBehavior`]          → `HoeItem` (tilling, `TILLABLES`)
//! - [`ShearsBehavior`]       → `ShearsItem` (kelp cropping, leaves/wool speeds)
//! - [`FlintAndSteelBehavior`]→ `FlintAndSteelItem` (fire placement, TNT priming)
//! - [`FireChargeBehavior`]   → `FireChargeItem` (fire placement, consumes item)
//! - [`BrushBehavior`]        → `BrushItem` (archaeology brushing)
//! - [`ToolBehavior`]         → generic `ToolItem` mining stats; in 1.21.11 these
//!   are data-driven by the `Tool` data component (`Item.getDestroySpeed` /
//!   `Item.isCorrectToolForDrops` / `Item.mineBlock`), so each registered tool
//!   carries the rule list that `ToolMaterial.applyToolProperties` builds.
//!
//! Blocks that metavox does not model yet are marked `TODO(parity)` and use the
//! closest existing block id where the task requires an observable effect.

use std::sync::OnceLock;

use crate::behavior::InteractionResult;
use crate::block::{BlockId, BlockState};
use crate::component::{ComponentType, ComponentValue, UseAnimation};
use crate::direction::Direction;
use crate::item::{ItemStack, ToolTier};
use crate::item_behavior::{
    EntityRef, ItemBehavior, ItemBehaviorRegistry, ItemEvent, UseCtx, UseOnCtx,
};
use crate::registry::BlockRegistry;
use crate::tick::BlockPos;

// ---------------------------------------------------------------------------
// Block id constants (metavox registry.rs / metavox-worldgen ids).
// ---------------------------------------------------------------------------

const DIRT: BlockId = BlockId(2);
const GRASS_BLOCK: BlockId = BlockId(3);
const COARSE_DIRT: BlockId = BlockId(9);
const MYCELIUM: BlockId = BlockId(13);
const PODZOL: BlockId = BlockId(16);
const OAK_LOG: BlockId = BlockId(29);
const BIRCH_LOG: BlockId = BlockId(30);
const SPRUCE_LOG: BlockId = BlockId(31);
const OAK_LEAVES: BlockId = BlockId(32);
const BIRCH_LEAVES: BlockId = BlockId(33);
const SPRUCE_LEAVES: BlockId = BlockId(34);
const KELP: BlockId = BlockId(74);
const FARMLAND: BlockId = BlockId(97);
const TNT: BlockId = BlockId(98);

/// MC `SoundEvents` ids used by these items.
const SND_AXE_STRIP: &str = "minecraft:item.axe.strip";
const SND_AXE_SCRAPE: &str = "minecraft:item.axe.scrape";
const SND_SHOVEL_FLATTEN: &str = "minecraft:item.shovel.flatten";
const SND_HOE_TILL: &str = "minecraft:item.hoe.till";
const SND_FLINTANDSTEEL_USE: &str = "minecraft:item.flintandsteel.use";
const SND_FIRECHARGE_USE: &str = "minecraft:item.firecharge.use";
const SND_GROWING_PLANT_CROP: &str = "minecraft:block.growing_plant.crop";
const SND_TNT_PRIMED: &str = "minecraft:entity.tnt.primed";

/// Item durability values (MC `ItemRegistry` props / `ToolMaterial.durability`).
/// Used as a fallback when the stack carries no `Durability` component (metavox
/// stacks hold only component *overrides*; item defaults live in `ItemRegistry`).
const SHEARS_MAX_DAMAGE: i32 = 238;
const FLINT_AND_STEEL_MAX_DAMAGE: i32 = 64;
// Used once brushable blocks land (see BrushBehavior TODO(parity)).
#[allow(dead_code)]
const BRUSH_MAX_DAMAGE: i32 = 64;

/// Blocks with MC destroy speed 0 — mining them never consumes tool durability
/// (`Item.mineBlock` only hurts when `state.getDestroySpeed != 0`).
/// TODO(parity): approximate list over metavox's block set (grass/flowers/
/// saplings/seagrass/torches/redstone wire/kelp are the 0-hardness ones here).
const ZERO_HARDNESS: &[BlockId] = &[
    BlockId(35),  // short_grass
    BlockId(36),  // fern
    BlockId(37),  // tall_grass_lower
    BlockId(38),  // tall_grass_upper
    BlockId(39),  // large_fern_lower
    BlockId(40),  // large_fern_upper
    BlockId(41),  // dandelion
    BlockId(42),  // poppy
    BlockId(43),  // oak_sapling
    BlockId(44),  // birch_sapling
    BlockId(45),  // spruce_sapling
    BlockId(46),  // azure_bluet
    BlockId(47),  // oxeye_daisy
    BlockId(48),  // cornflower
    BlockId(49),  // orange_tulip
    BlockId(50),  // red_tulip
    BlockId(51),  // pink_tulip
    BlockId(52),  // white_tulip
    BlockId(71),  // seagrass
    BlockId(72),  // tall_seagrass_lower
    BlockId(73),  // tall_seagrass_upper
    BlockId(74),  // kelp
    BlockId(75),  // kelp_plant
    BlockId(94),  // torch
    BlockId(107), // redstone_wire
    BlockId(108), // redstone_torch
    BlockId(109), // redstone_wall_torch
    BlockId(120), // tripwire
    BlockId(121), // tripwire_hook
];

/// MC `minecraft:mineable/pickaxe` restricted to metavox blocks.
/// TODO(parity): full tag once block tags are loaded from data.
static PICKAXE_MINEABLE: &[BlockId] = &[
    BlockId(1),   // stone
    BlockId(5),   // bedrock
    BlockId(8),   // calcite
    BlockId(10),  // deepslate
    BlockId(11),  // ice
    BlockId(14),  // orange_terracotta
    BlockId(15),  // packed_ice
    BlockId(19),  // red_sandstone
    BlockId(20),  // sandstone
    BlockId(22),  // terracotta
    BlockId(23),  // white_terracotta
    BlockId(24),  // yellow_terracotta
    BlockId(25),  // brown_terracotta
    BlockId(26),  // red_terracotta
    BlockId(27),  // light_gray_terracotta
    BlockId(53),  // coal_ore
    BlockId(54),  // deepslate_coal_ore
    BlockId(55),  // iron_ore
    BlockId(56),  // deepslate_iron_ore
    BlockId(57),  // copper_ore
    BlockId(58),  // deepslate_copper_ore
    BlockId(59),  // gold_ore
    BlockId(60),  // deepslate_gold_ore
    BlockId(61),  // redstone_ore
    BlockId(62),  // deepslate_redstone_ore
    BlockId(63),  // lapis_ore
    BlockId(64),  // deepslate_lapis_ore
    BlockId(65),  // diamond_ore
    BlockId(66),  // deepslate_diamond_ore
    BlockId(67),  // emerald_ore
    BlockId(68),  // deepslate_emerald_ore
    BlockId(79),  // netherrack
    BlockId(82),  // basalt
    BlockId(83),  // blackstone
    BlockId(88),  // end_stone
    BlockId(93),  // cobblestone_wall
    BlockId(96),  // furnace
    BlockId(101), // stone_stairs
    BlockId(102), // stone_slab
    BlockId(103), // obsidian
    BlockId(104), // cobblestone
    BlockId(105), // magma_block
    BlockId(113), // stone_button
    BlockId(116), // stone_pressure_plate
    BlockId(124), // redstone_lamp
    BlockId(126), // redstone_block
    BlockId(131), // dispenser
    BlockId(132), // dropper
    BlockId(133), // hopper
];

/// MC `minecraft:mineable/shovel` restricted to metavox blocks.
static SHOVEL_MINEABLE: &[BlockId] = &[
    DIRT,
    GRASS_BLOCK,
    BlockId(6),  // sand
    BlockId(7),  // gravel
    COARSE_DIRT,
    BlockId(12), // mud
    MYCELIUM,
    PODZOL,
    BlockId(17), // powder_snow
    BlockId(18), // red_sand
    BlockId(21), // snow_block
    BlockId(69), // clay
    BlockId(70), // snow (layer)
    BlockId(80), // soul_sand
    BlockId(81), // soul_soil
    BlockId(84), // crimson_nylium
    BlockId(85), // warped_nylium
    FARMLAND,
];

/// MC `minecraft:mineable/axe` restricted to metavox blocks.
static AXE_MINEABLE: &[BlockId] = &[
    OAK_LOG,
    BIRCH_LOG,
    SPRUCE_LOG,
    BlockId(76),  // brown_mushroom_block
    BlockId(77),  // red_mushroom_block
    BlockId(78),  // mushroom_stem
    BlockId(89),  // oak_door
    BlockId(90),  // oak_stairs
    BlockId(91),  // oak_slab
    BlockId(92),  // oak_fence
    BlockId(95),  // crafting_table
    BlockId(122), // daylight_detector
    BlockId(125), // note_block
    BlockId(134), // oak_trapdoor
    BlockId(135), // oak_fence_gate
];

/// MC `minecraft:mineable/hoe` restricted to metavox blocks.
static HOE_MINEABLE: &[BlockId] = &[
    OAK_LEAVES,
    BIRCH_LEAVES,
    SPRUCE_LEAVES,
    KELP,
    BlockId(75), // kelp_plant
    BlockId(86), // nether_wart_block
    BlockId(87), // warped_wart_block
];

/// MC `minecraft:needs_diamond_tool` (metavox blocks).
const NEEDS_DIAMOND_TOOL: &[BlockId] = &[BlockId(103)]; // obsidian

/// Union of needs_stone_tool ∪ needs_iron_tool ∪ needs_diamond_tool —
/// `INCORRECT_FOR_WOODEN_TOOL` / `INCORRECT_FOR_GOLD_TOOL` content.
/// (Stone: iron/copper/lapis ores; iron: gold/redstone/diamond/emerald ores;
/// diamond: obsidian.)
const NEEDS_STONE_OR_BETTER: &[BlockId] = &[
    BlockId(55), BlockId(56), BlockId(57), BlockId(58), BlockId(63), BlockId(64),
    BlockId(59), BlockId(60), BlockId(61), BlockId(62), BlockId(65), BlockId(66),
    BlockId(67), BlockId(68), BlockId(103),
];

/// Union of needs_iron_tool ∪ needs_diamond_tool —
/// `INCORRECT_FOR_STONE_TOOL` / `INCORRECT_FOR_COPPER_TOOL` content.
const NEEDS_IRON_OR_BETTER: &[BlockId] = &[
    BlockId(59), BlockId(60), BlockId(61), BlockId(62), BlockId(65), BlockId(66),
    BlockId(67), BlockId(68), BlockId(103),
];

/// Leaves family for shears (all metavox leaves ids).
const LEAVES: &[BlockId] = &[OAK_LEAVES, BIRCH_LEAVES, SPRUCE_LEAVES];

/// MC `Blocks.COBWEB` — the shears `minesAndDrops(15)` rule also grants drops.
/// TODO(parity): cobweb is not modeled in metavox yet; restore the speed/drops
/// rule target when it lands.
const COBWEB: &[BlockId] = &[];

/// MC `BlockTags.WOOL` (shears mine at speed 5 in 1.21.11).
/// TODO(parity): wool blocks are items-only in metavox today.
const WOOL: &[BlockId] = &[];

/// MC shears override speed for `Blocks.VINE` + `Blocks.GLOW_LICHEN` (2.0).
/// TODO(parity): neither block is modeled yet.
const VINE_FAMILY: &[BlockId] = &[];

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Sound position: block center (MC plays at the block pos).
fn block_center(pos: BlockPos) -> [f64; 3] {
    [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5]
}

/// MC `ItemStack.hurtAndBreak` — creative players (`hasInfiniteMaterials`)
/// take no durability loss. `fallback_max` is the item's default max durability
/// (metavox stacks only carry component overrides).
fn hurt_stack(stack: &mut ItemStack, amount: i32, creative: bool, fallback_max: i32) {
    if creative {
        return;
    }
    let max = stack.max_damage().max(fallback_max);
    stack.hurt(amount, max);
}

/// MC `ItemStack.shrink` (fire charge consumption).
fn shrink_stack(stack: &mut ItemStack, amount: i32) {
    stack.count -= amount;
    if stack.count <= 0 {
        *stack = ItemStack::empty();
    }
}

/// Resolve a metavox block id to its registry name (for matching the
/// string-named rules of a stack-level `Tool` component override).
fn block_name(id: BlockId) -> &'static str {
    static REG: OnceLock<BlockRegistry> = OnceLock::new();
    let reg = REG.get_or_init(BlockRegistry::new);
    if (id.0 as usize) < reg.block_count() {
        reg.name(id)
    } else {
        ""
    }
}

/// Strip the `minecraft:` namespace so rule entries match registry names.
fn denamespace(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

/// MC `Tool.getMiningSpeed` evaluated on a stack-level `Tool` component
/// override (returns `None` when the stack has no `Tool` component).
fn tool_component_speed(stack: &ItemStack, id: BlockId) -> Option<f32> {
    let tool = match stack.get_component(ComponentType::Tool) {
        Some(ComponentValue::Tool(t)) => t,
        _ => return None,
    };
    let name = block_name(id);
    for rule in &tool.rules {
        if rule.speed.is_some()
            && rule.blocks.iter().any(|b| denamespace(b) == name)
        {
            return rule.speed;
        }
    }
    Some(tool.default_mining_speed)
}

/// MC `Tool.isCorrectForDrops` evaluated on a stack-level `Tool` component
/// override (returns `None` when the stack has no `Tool` component).
fn tool_component_drops(stack: &ItemStack, id: BlockId) -> Option<bool> {
    let tool = match stack.get_component(ComponentType::Tool) {
        Some(ComponentValue::Tool(t)) => t,
        _ => return None,
    };
    let name = block_name(id);
    for rule in &tool.rules {
        if rule.correct_for_drops.is_some()
            && rule.blocks.iter().any(|b| denamespace(b) == name)
        {
            return rule.correct_for_drops;
        }
    }
    Some(false)
}

// ---------------------------------------------------------------------------
// ToolBehavior — generic ToolItem mining stats (data-driven Tool component).
// ---------------------------------------------------------------------------

/// One rule of MC's `Tool` data component (`Tool.Rule`).
#[derive(Debug, Clone)]
pub struct MiningRule {
    pub blocks: &'static [BlockId],
    pub speed: Option<f32>,
    pub correct_for_drops: Option<bool>,
}

impl MiningRule {
    fn matches(&self, id: BlockId) -> bool {
        self.blocks.iter().any(|&b| b == id)
    }
}

/// Generic tool behavior — MC 1.21.11 `ToolItem` stats are entirely driven by
/// the `Tool` data component built in `ToolMaterial.applyToolProperties`:
/// rules `[deniesDrops(incorrectBlocksForDrops), minesAndDrops(mineable tag,
/// material.speed)]`, default speed 1.0, `damagePerBlock` 1 (swords 2).
///
/// `use_on` stays `Pass` here; axe/shovel/hoe wrap this struct to add their
/// block-conversion interactions.
pub struct ToolBehavior {
    pub tier: ToolTier,
    /// MC `Tool.rules` — first matching rule wins (per hook semantics below).
    pub rules: Vec<MiningRule>,
    /// MC `Tool.defaultMiningSpeed` (1.0 for all vanilla tools).
    pub default_speed: f32,
    /// MC `Tool.damagePerBlock` (tools 1, swords 2).
    pub damage_per_block: i32,
    /// Item default max durability (fallback when the stack has no component).
    pub max_damage: i32,
    /// MC `Tool.canDestroyBlocksInCreative` (false only for swords).
    pub can_destroy_in_creative: bool,
}

impl ToolBehavior {
    pub fn new(
        tier: ToolTier,
        rules: Vec<MiningRule>,
        default_speed: f32,
        damage_per_block: i32,
        max_damage: i32,
        can_destroy_in_creative: bool,
    ) -> Self {
        ToolBehavior {
            tier,
            rules,
            default_speed,
            damage_per_block,
            max_damage,
            can_destroy_in_creative,
        }
    }

    /// MC `ToolMaterial.applyToolProperties` rule layout for pickaxe/axe/
    /// shovel/hoe: `deniesDrops(incorrectBlocksForDrops)` then
    /// `minesAndDrops(mineable tag, tier.speed)`.
    pub fn with_tier(tier: ToolTier, mineable: &'static [BlockId]) -> Self {
        let incorrect = match tier {
            ToolTier::Wood | ToolTier::Gold => NEEDS_STONE_OR_BETTER,
            ToolTier::Stone | ToolTier::Copper => NEEDS_IRON_OR_BETTER,
            ToolTier::Iron => NEEDS_DIAMOND_TOOL,
            ToolTier::Diamond | ToolTier::Netherite => &[] as &'static [BlockId],
        };
        let rules = vec![
            MiningRule { blocks: incorrect, speed: None, correct_for_drops: Some(false) },
            MiningRule {
                blocks: mineable,
                speed: Some(tier.mining_speed()),
                correct_for_drops: Some(true),
            },
        ];
        ToolBehavior::new(tier, rules, 1.0, 1, tier.durability() as i32, true)
    }

    /// MC `ToolMaterial.applySwordProperties`:
    /// `minesAndDrops(COBWEB, 15)`, `overrideSpeed(SWORD_INSTANTLY_MINES, MAX)`,
    /// `overrideSpeed(SWORD_EFFICIENT, 1.5)`; default 1.0, damage 2 per block,
    /// `canDestroyBlocksInCreative = false`.
    /// TODO(parity): cobweb is unmodeled; `SWORD_INSTANTLY_MINES` (bamboo,
    /// bamboo saplings, wool?) and `SWORD_EFFICIENT` (bamboo, cactus, pumpkin,
    /// melon, gourds) reference blocks metavox does not have yet.
    pub fn sword(tier: ToolTier) -> Self {
        let rules = vec![
            MiningRule { blocks: COBWEB, speed: Some(15.0), correct_for_drops: Some(true) },
            MiningRule { blocks: &[], speed: Some(f32::MAX), correct_for_drops: None },
            MiningRule { blocks: &[], speed: Some(1.5), correct_for_drops: None },
        ];
        ToolBehavior::new(tier, rules, 1.0, 2, tier.durability() as i32, false)
    }

    fn rule_speed(&self, id: BlockId) -> f32 {
        // MC Tool.getMiningSpeed: first rule that HAS a speed and matches.
        for rule in &self.rules {
            if rule.speed.is_some() && rule.matches(id) {
                return rule.speed.unwrap();
            }
        }
        self.default_speed
    }

    fn rule_drops(&self, id: BlockId) -> bool {
        // MC Tool.isCorrectForDrops: first rule with a correctForDrops verdict
        // that matches.
        for rule in &self.rules {
            if rule.correct_for_drops.is_some() && rule.matches(id) {
                return rule.correct_for_drops.unwrap();
            }
        }
        false
    }
}

impl ItemBehavior for ToolBehavior {
    /// MC `Item.getDestroySpeed` — stack `Tool` component first, else the
    /// item's default rules.
    fn destroy_speed(&self, stack: &ItemStack, state: BlockState) -> f32 {
        tool_component_speed(stack, state.block_id)
            .unwrap_or_else(|| self.rule_speed(state.block_id))
    }

    /// MC `Item.isCorrectToolForDrops`.
    fn is_correct_tool_for_drops(&self, stack: &ItemStack, state: BlockState) -> bool {
        tool_component_drops(stack, state.block_id)
            .unwrap_or_else(|| self.rule_drops(state.block_id))
    }

    /// MC `Item.mineBlock` — hurt `damagePerBlock` when the block's destroy
    /// speed is not 0 (`ZERO_HARDNESS` approximation).
    fn mine_block(
        &self,
        stack: &mut ItemStack,
        state: BlockState,
        _pos: BlockPos,
        _miner: EntityRef,
    ) -> bool {
        if state.is_air() || self.damage_per_block <= 0 {
            return false;
        }
        if ZERO_HARDNESS.iter().any(|&b| b == state.block_id) {
            return false;
        }
        // TODO(parity): MC skips durability for creative miners inside
        // hurtAndBreak; `mine_block` has no player context, assume survival.
        stack.hurt(self.damage_per_block, stack.max_damage().max(self.max_damage));
        true
    }

    /// MC `Item.canDestroyBlock` — swords (`canDestroyBlocksInCreative=false`)
    /// cannot insta-break blocks in creative.
    /// TODO(parity): the hook has no player context; the app layer should only
    /// consult this in creative mode.
    fn can_destroy_block(&self, _stack: &ItemStack, _state: BlockState) -> bool {
        self.can_destroy_in_creative
    }
}

// ---------------------------------------------------------------------------
// AxeItem — log stripping + oxidized-copper scraping.
// ---------------------------------------------------------------------------

/// MC `AxeItem`. `useOn` evaluates (in order) strippables, weathering-copper
/// scraping, then wax removal; the first hit converts the block, plays the
/// sound and costs 1 durability.
pub struct AxeBehavior {
    pub tool: ToolBehavior,
    /// MC `AxeItem.STRIPPABLES` (log → stripped log), filtered to blocks that
    /// exist in metavox's registry.
    pub stripped: Vec<(BlockId, BlockId)>,
    /// MC `WeatheringCopper.getPrevious` chain (e.g. oxidized → weathered),
    /// filtered to blocks that exist in metavox's registry.
    pub scraped: Vec<(BlockId, BlockId)>,
}

impl AxeBehavior {
    pub fn new(tier: ToolTier) -> Self {
        // TODO(parity): metavox models oak/birch/spruce logs (29-31) but no
        // stripped variants, so the MC STRIPPABLES map has no usable pairs.
        // When stripped logs are added to registry.rs, fill this with e.g.
        // (OAK_LOG, STRIPPED_OAK_LOG); the full MC map covers oak/dark oak/
        // pale oak/acacia/cherry/birch/jungle/spruce logs+wood, warped and
        // crimson stems+hyphae, mangrove log+wood, and bamboo blocks.
        let stripped: Vec<(BlockId, BlockId)> = Vec::new();
        // TODO(parity): no copper blocks (weathering chain) exist in metavox;
        // MC scrapes oxidized/weathered/exposed copper and their cut/waxed
        // variants one stage down. Populate when copper blocks land.
        let scraped: Vec<(BlockId, BlockId)> = Vec::new();
        AxeBehavior { tool: ToolBehavior::with_tier(tier, AXE_MINEABLE), stripped, scraped }
    }
}

impl ItemBehavior for AxeBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        // TODO(parity): MC AxeItem returns Pass when the player intends to
        // block with an offhand shield (playerHasBlockingItemUseIntent); the
        // core context has no offhand snapshot.
        let state = ctx.world.get_block(ctx.clicked_pos);

        if let Some(&(_, out)) =
            self.stripped.iter().find(|&&(from, _)| from == state.block_id)
        {
            // MC preserves the pillar axis; metavox logs have no axis
            // property (simple blocks), so the default state is exact.
            ctx.world.set_block(ctx.clicked_pos, BlockState::new(out, 0));
            ctx.events.push(ItemEvent::PlaySound {
                id: SND_AXE_STRIP.to_string(),
                pos: block_center(ctx.clicked_pos),
            });
            hurt_stack(stack, 1, ctx.player.is_creative, self.tool.max_damage);
            return InteractionResult::Success;
        }

        if let Some(&(_, out)) =
            self.scraped.iter().find(|&&(from, _)| from == state.block_id)
        {
            ctx.world.set_block(ctx.clicked_pos, BlockState::new(out, 0));
            ctx.events.push(ItemEvent::PlaySound {
                id: SND_AXE_SCRAPE.to_string(),
                pos: block_center(ctx.clicked_pos),
            });
            hurt_stack(stack, 1, ctx.player.is_creative, self.tool.max_damage);
            return InteractionResult::Success;
        }

        // TODO(parity): wax removal (HoneycombItem.WAX_OFF_BY_BLOCK, sound
        // item.axe.wax_off, level event 3004) — no waxed copper blocks exist.
        InteractionResult::Pass
    }

    fn destroy_speed(&self, stack: &ItemStack, state: BlockState) -> f32 {
        ItemBehavior::destroy_speed(&self.tool, stack, state)
    }
    fn is_correct_tool_for_drops(&self, stack: &ItemStack, state: BlockState) -> bool {
        ItemBehavior::is_correct_tool_for_drops(&self.tool, stack, state)
    }
    fn mine_block(
        &self,
        stack: &mut ItemStack,
        state: BlockState,
        pos: BlockPos,
        miner: EntityRef,
    ) -> bool {
        ItemBehavior::mine_block(&self.tool, stack, state, pos, miner)
    }
}

// ---------------------------------------------------------------------------
// ShovelItem — dirt pathing.
// ---------------------------------------------------------------------------

/// MC `ShovelItem`. `FLATTENABLES` converts dirt-family blocks to dirt path
/// when the clicked face is not DOWN and the block above is air.
pub struct ShovelBehavior {
    pub tool: ToolBehavior,
    /// MC `ShovelItem.FLATTENABLES` keys (all map to dirt path).
    /// TODO(parity): MC also flattens ROOTED_DIRT, which metavox lacks.
    pub flattenable: Vec<BlockId>,
}

impl ShovelBehavior {
    pub fn new(tier: ToolTier) -> Self {
        ShovelBehavior {
            tool: ToolBehavior::with_tier(tier, SHOVEL_MINEABLE),
            flattenable: vec![GRASS_BLOCK, DIRT, PODZOL, COARSE_DIRT, MYCELIUM],
        }
    }

    /// MC `Blocks.DIRT_PATH.defaultBlockState()`.
    /// TODO(parity): metavox has no dirt path block; the closest existing id
    /// (dirt) is set instead so the interaction stays observable. Replace with
    /// the real path block once it is modeled in registry.rs.
    fn dirt_path_state() -> BlockState {
        BlockState::new(DIRT, 0)
    }
}

impl ItemBehavior for ShovelBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        if ctx.clicked_face == Direction::Down {
            return InteractionResult::Pass;
        }
        let state = ctx.world.get_block(ctx.clicked_pos);
        if self.flattenable.iter().any(|&b| b == state.block_id) {
            let above = [ctx.clicked_pos[0], ctx.clicked_pos[1] + 1, ctx.clicked_pos[2]];
            if ctx.world.get_block(above).is_air() {
                ctx.events.push(ItemEvent::PlaySound {
                    id: SND_SHOVEL_FLATTEN.to_string(),
                    pos: block_center(ctx.clicked_pos),
                });
                ctx.world.set_block(ctx.clicked_pos, Self::dirt_path_state());
                hurt_stack(stack, 1, ctx.player.is_creative, self.tool.max_damage);
                return InteractionResult::Success;
            }
        }
        // TODO(parity): MC ShovelItem also douses lit campfires; metavox has
        // no campfire block id yet.
        InteractionResult::Pass
    }

    fn destroy_speed(&self, stack: &ItemStack, state: BlockState) -> f32 {
        ItemBehavior::destroy_speed(&self.tool, stack, state)
    }
    fn is_correct_tool_for_drops(&self, stack: &ItemStack, state: BlockState) -> bool {
        ItemBehavior::is_correct_tool_for_drops(&self.tool, stack, state)
    }
    fn mine_block(
        &self,
        stack: &mut ItemStack,
        state: BlockState,
        pos: BlockPos,
        miner: EntityRef,
    ) -> bool {
        ItemBehavior::mine_block(&self.tool, stack, state, pos, miner)
    }
}

// ---------------------------------------------------------------------------
// HoeItem — tilling.
// ---------------------------------------------------------------------------

/// MC `HoeItem`. `TILLABLES` (1.21.11): grass block / dirt / dirt path →
/// farmland, coarse dirt → dirt (all gated by `onlyIfAirAbove`: clicked face
/// is not DOWN and the block above is air). Note: the 1.21.11 HoeItem carries
/// no copper-oxide scraping entries (that logic left the hoe), so nothing
/// extra is modeled here.
pub struct HoeBehavior {
    pub tool: ToolBehavior,
}

impl HoeBehavior {
    pub fn new(tier: ToolTier) -> Self {
        HoeBehavior { tool: ToolBehavior::with_tier(tier, HOE_MINEABLE) }
    }

    /// MC `HoeItem.onlyIfAirAbove`.
    fn only_if_air_above(ctx: &UseOnCtx) -> bool {
        if ctx.clicked_face == Direction::Down {
            return false;
        }
        let above = [ctx.clicked_pos[0], ctx.clicked_pos[1] + 1, ctx.clicked_pos[2]];
        ctx.world.get_block(above).is_air()
    }
}

impl ItemBehavior for HoeBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        let state = ctx.world.get_block(ctx.clicked_pos);
        // MC TILLABLES lookup: (predicate, consumer).
        let target: Option<BlockId> = match state.block_id {
            // GRASS_BLOCK / DIRT (+ DIRT_PATH once modeled) → farmland.
            GRASS_BLOCK | DIRT => Some(FARMLAND),
            // TODO(parity): DIRT_PATH is also tillable but metavox has no
            // dirt path block yet.
            // COARSE_DIRT → plain dirt.
            COARSE_DIRT => Some(DIRT),
            // TODO(parity): ROOTED_DIRT tills to dirt unconditionally and
            // drops hanging roots; neither block/item exists in metavox yet.
            _ => None,
        };
        let Some(target) = target else {
            return InteractionResult::Pass;
        };
        if !Self::only_if_air_above(ctx) {
            return InteractionResult::Pass;
        }
        ctx.events.push(ItemEvent::PlaySound {
            id: SND_HOE_TILL.to_string(),
            pos: block_center(ctx.clicked_pos),
        });
        // Farmland default state is moisture 0, matching MC's default state.
        ctx.world.set_block(ctx.clicked_pos, BlockState::new(target, 0));
        hurt_stack(stack, 1, ctx.player.is_creative, self.tool.max_damage);
        InteractionResult::Success
    }

    fn destroy_speed(&self, stack: &ItemStack, state: BlockState) -> f32 {
        ItemBehavior::destroy_speed(&self.tool, stack, state)
    }
    fn is_correct_tool_for_drops(&self, stack: &ItemStack, state: BlockState) -> bool {
        ItemBehavior::is_correct_tool_for_drops(&self.tool, stack, state)
    }
    fn mine_block(
        &self,
        stack: &mut ItemStack,
        state: BlockState,
        pos: BlockPos,
        miner: EntityRef,
    ) -> bool {
        ItemBehavior::mine_block(&self.tool, stack, state, pos, miner)
    }
}

// ---------------------------------------------------------------------------
// ShearsItem.
// ---------------------------------------------------------------------------

/// MC `ShearsItem`. Tool rules (1.21.11 `createToolProperties`):
/// `minesAndDrops(COBWEB, 15)`, `overrideSpeed(LEAVES, 15)`,
/// `overrideSpeed(WOOL, 5)`, `overrideSpeed(VINE+GLOW_LICHEN, 2)`,
/// default speed 1.0, 1 durability per mined block.
pub struct ShearsBehavior {
    rules: Vec<MiningRule>,
}

impl ShearsBehavior {
    pub fn new() -> Self {
        ShearsBehavior {
            rules: vec![
                MiningRule { blocks: COBWEB, speed: Some(15.0), correct_for_drops: Some(true) },
                MiningRule { blocks: LEAVES, speed: Some(15.0), correct_for_drops: None },
                MiningRule { blocks: WOOL, speed: Some(5.0), correct_for_drops: None },
                MiningRule { blocks: VINE_FAMILY, speed: Some(2.0), correct_for_drops: None },
            ],
        }
    }
}

impl Default for ShearsBehavior {
    fn default() -> Self {
        Self::new()
    }
}

impl ItemBehavior for ShearsBehavior {
    /// MC `ShearsItem.useOn`: crops growing plants at max age (kelp here —
    /// metavox's only GrowingPlantHeadBlock). Pumpkin carving lives in MC's
    /// `PumpkinBlock.onUse` via `ItemAbilities.SHEARS_CARVE`;
    /// TODO(parity): no pumpkin / carved pumpkin block exists in metavox yet —
    /// when added, carve here (set carved pumpkin, sound
    /// `block.pumpkin.carve`, drop pumpkin seeds, hurt 1).
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        let state = ctx.world.get_block(ctx.clicked_pos);
        if state.block_id == KELP {
            // Kelp's only property is AGE_25, so state_data == age.
            let age = state.state_data;
            if age < 25 {
                ctx.events.push(ItemEvent::PlaySound {
                    id: SND_GROWING_PLANT_CROP.to_string(),
                    pos: block_center(ctx.clicked_pos),
                });
                ctx.world.set_block(ctx.clicked_pos, BlockState::new(KELP, 25));
                hurt_stack(stack, 1, ctx.player.is_creative, SHEARS_MAX_DAMAGE);
                return InteractionResult::Success;
            }
        }
        InteractionResult::Pass
    }

    /// MC `ShearsItem.mineBlock`: hurt `damagePerBlock` (1) on every mined
    /// block except fire.
    fn mine_block(
        &self,
        stack: &mut ItemStack,
        state: BlockState,
        _pos: BlockPos,
        _miner: EntityRef,
    ) -> bool {
        if state.is_air() {
            return false;
        }
        // TODO(parity): MC skips the FIRE tag; metavox has no fire block yet.
        // TODO(parity): hurtAndBreak skips creative miners; no player context.
        stack.hurt(1, stack.max_damage().max(SHEARS_MAX_DAMAGE));
        true
    }

    fn destroy_speed(&self, stack: &ItemStack, state: BlockState) -> f32 {
        if let Some(speed) = tool_component_speed(stack, state.block_id) {
            return speed;
        }
        for rule in &self.rules {
            if rule.speed.is_some() && rule.matches(state.block_id) {
                return rule.speed.unwrap();
            }
        }
        1.0
    }

    fn is_correct_tool_for_drops(&self, stack: &ItemStack, state: BlockState) -> bool {
        if let Some(drops) = tool_component_drops(stack, state.block_id) {
            return drops;
        }
        for rule in &self.rules {
            if rule.correct_for_drops.is_some() && rule.matches(state.block_id) {
                return rule.correct_for_drops.unwrap();
            }
        }
        false
    }
}

// ---------------------------------------------------------------------------
// FlintAndSteelItem.
// ---------------------------------------------------------------------------

/// MC `FlintAndSteelItem`: places fire on the clicked face's adjacent block
/// when that spot can burn, and lights campfires/candles (MC also routes TNT
/// priming through `TNTBlock.onUse` — handled here since metavox block
/// behaviors expose no use hook). Costs 1 durability on success.
pub struct FlintAndSteelBehavior;

impl FlintAndSteelBehavior {
    pub fn new() -> Self {
        FlintAndSteelBehavior
    }
}

impl Default for FlintAndSteelBehavior {
    fn default() -> Self {
        Self::new()
    }
}

impl ItemBehavior for FlintAndSteelBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        let state = ctx.world.get_block(ctx.clicked_pos);

        // MC: TNTBlock.onUse primes TNT via ItemAbilities.FIRESTARTER_LIGHT.
        if state.block_id == TNT {
            ctx.world.set_block(ctx.clicked_pos, BlockState::AIR);
            ctx.events.push(ItemEvent::PlaySound {
                id: SND_TNT_PRIMED.to_string(),
                pos: block_center(ctx.clicked_pos),
            });
            // TODO(parity): PrimedTnt entity is Phase 3 (redstone.rs defers
            // the spawn the same way); data = fuse ticks (MC: 80).
            ctx.events.push(ItemEvent::SpawnEntity {
                kind: "minecraft:tnt".to_string(),
                pos: block_center(ctx.clicked_pos),
                velocity: [0.0; 3],
                data: 80,
            });
            hurt_stack(stack, 1, ctx.player.is_creative, FLINT_AND_STEEL_MAX_DAMAGE);
            return InteractionResult::Success;
        }

        // TODO(parity): MC lights unlit campfires / candles / candle cakes
        // (setBlock LIT=true) before falling through to fire placement; none
        // of those blocks are modeled in metavox yet.
        let n = ctx.clicked_face.normal();
        let target = [
            ctx.clicked_pos[0] + n.x,
            ctx.clicked_pos[1] + n.y,
            ctx.clicked_pos[2] + n.z,
        ];
        // MC BaseFireBlock.canBePlacedAt — approximated as "target is air".
        // TODO(parity): fire survival rules (flammable neighbors / soul fire).
        if ctx.world.get_block(target).is_air() {
            ctx.events.push(ItemEvent::PlaySound {
                id: SND_FLINTANDSTEEL_USE.to_string(),
                pos: block_center(target),
            });
            // TODO(parity): metavox has no fire block; the app executes
            // IgniteBlock once fire is modeled.
            ctx.events.push(ItemEvent::IgniteBlock { pos: target });
            hurt_stack(stack, 1, ctx.player.is_creative, FLINT_AND_STEEL_MAX_DAMAGE);
            InteractionResult::Success
        } else {
            InteractionResult::Fail
        }
    }
}

// ---------------------------------------------------------------------------
// FireChargeItem.
// ---------------------------------------------------------------------------

/// MC `FireChargeItem`: same ignition as flint and steel but consumes one
/// item instead of durability (creative players keep the stack — MC's
/// `TNTBlock`/creative handling uses `hasInfiniteMaterials`). Also a
/// projectile when dispensed/launched; that path belongs to the dispenser
/// behavior (TODO(parity): `asProjectile` small fireball, Phase 3 entities).
pub struct FireChargeBehavior;

impl FireChargeBehavior {
    pub fn new() -> Self {
        FireChargeBehavior
    }
}

impl Default for FireChargeBehavior {
    fn default() -> Self {
        Self::new()
    }
}

impl ItemBehavior for FireChargeBehavior {
    fn use_on(&self, ctx: &mut UseOnCtx, stack: &mut ItemStack) -> InteractionResult {
        let state = ctx.world.get_block(ctx.clicked_pos);

        // TNTBlock.onUse: fire charge primes TNT and is consumed (non-creative).
        if state.block_id == TNT {
            ctx.world.set_block(ctx.clicked_pos, BlockState::AIR);
            ctx.events.push(ItemEvent::PlaySound {
                id: SND_TNT_PRIMED.to_string(),
                pos: block_center(ctx.clicked_pos),
            });
            // TODO(parity): PrimedTnt entity is Phase 3; data = fuse (80).
            ctx.events.push(ItemEvent::SpawnEntity {
                kind: "minecraft:tnt".to_string(),
                pos: block_center(ctx.clicked_pos),
                velocity: [0.0; 3],
                data: 80,
            });
            if !ctx.player.is_creative {
                shrink_stack(stack, 1);
            }
            return InteractionResult::Success;
        }

        // TODO(parity): campfire/candle lighting (blocks not modeled yet).
        let n = ctx.clicked_face.normal();
        let target = [
            ctx.clicked_pos[0] + n.x,
            ctx.clicked_pos[1] + n.y,
            ctx.clicked_pos[2] + n.z,
        ];
        if ctx.world.get_block(target).is_air() {
            // MC pitch: (rand - rand) * 0.2 + 1.0; ItemEvent carries no pitch.
            ctx.events.push(ItemEvent::PlaySound {
                id: SND_FIRECHARGE_USE.to_string(),
                pos: block_center(target),
            });
            ctx.events.push(ItemEvent::IgniteBlock { pos: target });
            if !ctx.player.is_creative {
                shrink_stack(stack, 1);
            }
            InteractionResult::Success
        } else {
            InteractionResult::Fail
        }
    }
}

// ---------------------------------------------------------------------------
// BrushItem.
// ---------------------------------------------------------------------------

/// MC `BrushItem`: brushes suspicious blocks (archaeology). The brush cycle
/// fires every 10 ticks of the 200-tick use (`j % 10 == 5` for
/// `j = useDuration - remaining + 1`). All server-side brushing (raycast,
/// brushable block state machine, sounds, brush damage) is driven by the app
/// in `tick_using_item`; the core behavior only supplies the use shape.
pub struct BrushBehavior;

impl BrushBehavior {
    /// MC `BrushItem.USE_DURATION`.
    pub const USE_DURATION: i32 = 200;
    /// MC `BrushItem.ANIMATION_DURATION` (arm-swing period, app side).
    pub const ANIMATION_DURATION: i32 = 10;

    pub fn new() -> Self {
        BrushBehavior
    }
}

impl Default for BrushBehavior {
    fn default() -> Self {
        Self::new()
    }
}

impl ItemBehavior for BrushBehavior {
    /// MC `useOn`: starts using when the view ray hits a block, returns
    /// CONSUME either way. The app starts the use session on CONSUME.
    fn use_on(&self, _ctx: &mut UseOnCtx, _stack: &mut ItemStack) -> InteractionResult {
        InteractionResult::Consume
    }

    fn use_duration(&self, _stack: &ItemStack) -> i32 {
        Self::USE_DURATION
    }

    fn use_animation(&self, _stack: &ItemStack) -> UseAnimation {
        UseAnimation::Brush
    }

    /// MC `onUseTick`: no-op — the app's `tick_brush_use` performs the
    /// per-cycle raycast, sound and block progression.
    fn on_use_tick(&self, _ctx: &mut UseCtx, _stack: &mut ItemStack, _remaining_ticks: i32) {}
}

// ---------------------------------------------------------------------------
// Registration.
// ---------------------------------------------------------------------------

/// Register all tool item behaviors (called by the orchestrator during
/// behavior wiring).
pub fn register(reg: &mut ItemBehaviorRegistry) {
    // Pickaxes — pure ToolBehavior (MC PickaxeItem adds nothing over the
    // Tool component in 1.21.11).
    let pickaxes: [(&str, ToolTier); 6] = [
        ("minecraft:wooden_pickaxe", ToolTier::Wood),
        ("minecraft:stone_pickaxe", ToolTier::Stone),
        ("minecraft:iron_pickaxe", ToolTier::Iron),
        ("minecraft:golden_pickaxe", ToolTier::Gold),
        ("minecraft:diamond_pickaxe", ToolTier::Diamond),
        ("minecraft:netherite_pickaxe", ToolTier::Netherite),
    ];
    for (id, tier) in pickaxes {
        reg.register(
            id,
            Box::new(ToolBehavior::with_tier(tier, PICKAXE_MINEABLE)),
        );
    }

    // Shovels.
    let shovels: [(&str, ToolTier); 6] = [
        ("minecraft:wooden_shovel", ToolTier::Wood),
        ("minecraft:stone_shovel", ToolTier::Stone),
        ("minecraft:iron_shovel", ToolTier::Iron),
        ("minecraft:golden_shovel", ToolTier::Gold),
        ("minecraft:diamond_shovel", ToolTier::Diamond),
        ("minecraft:netherite_shovel", ToolTier::Netherite),
    ];
    for (id, tier) in shovels {
        reg.register(id, Box::new(ShovelBehavior::new(tier)));
    }

    // Axes.
    let axes: [(&str, ToolTier); 6] = [
        ("minecraft:wooden_axe", ToolTier::Wood),
        ("minecraft:stone_axe", ToolTier::Stone),
        ("minecraft:iron_axe", ToolTier::Iron),
        ("minecraft:golden_axe", ToolTier::Gold),
        ("minecraft:diamond_axe", ToolTier::Diamond),
        ("minecraft:netherite_axe", ToolTier::Netherite),
    ];
    for (id, tier) in axes {
        reg.register(id, Box::new(AxeBehavior::new(tier)));
    }

    // Hoes.
    let hoes: [(&str, ToolTier); 6] = [
        ("minecraft:wooden_hoe", ToolTier::Wood),
        ("minecraft:stone_hoe", ToolTier::Stone),
        ("minecraft:iron_hoe", ToolTier::Iron),
        ("minecraft:golden_hoe", ToolTier::Gold),
        ("minecraft:diamond_hoe", ToolTier::Diamond),
        ("minecraft:netherite_hoe", ToolTier::Netherite),
    ];
    for (id, tier) in hoes {
        reg.register(id, Box::new(HoeBehavior::new(tier)));
    }

    // Swords (Tool component: cobweb 15 + drops, damage 2/block, no creative
    // block breaking).
    // TODO(parity): copper-tier tools exist in MC 1.21.11 ToolMaterial but
    // metavox's ItemRegistry does not register copper tool items yet.
    let swords: [(&str, ToolTier); 6] = [
        ("minecraft:wooden_sword", ToolTier::Wood),
        ("minecraft:stone_sword", ToolTier::Stone),
        ("minecraft:iron_sword", ToolTier::Iron),
        ("minecraft:golden_sword", ToolTier::Gold),
        ("minecraft:diamond_sword", ToolTier::Diamond),
        ("minecraft:netherite_sword", ToolTier::Netherite),
    ];
    for (id, tier) in swords {
        reg.register(id, Box::new(ToolBehavior::sword(tier)));
    }

    // Shears / flint and steel / fire charge / brush.
    reg.register("minecraft:shears", Box::new(ShearsBehavior::new()));
    reg.register("minecraft:flint_and_steel", Box::new(FlintAndSteelBehavior::new()));
    // Note: minecraft:fire_charge is not in metavox's ItemRegistry yet; the
    // behavior is registered so it works as soon as the item lands.
    reg.register("minecraft:fire_charge", Box::new(FireChargeBehavior::new()));
    reg.register("minecraft:brush", Box::new(BrushBehavior::new()));
}

// ---------------------------------------------------------------------------
// Tests.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behavior::BlockWorld;
    use crate::item::ItemId;
    use crate::tick::TickScheduler;
    use std::collections::HashMap as Map;

    /// HashMap-backed world (same pattern as item_behavior.rs tests).
    #[derive(Default)]
    struct TestWorld {
        blocks: Map<BlockPos, BlockState>,
    }

    impl BlockWorld for TestWorld {
        fn get_block(&self, pos: BlockPos) -> BlockState {
            self.blocks.get(&pos).copied().unwrap_or(BlockState::AIR)
        }
        fn set_block(&mut self, pos: BlockPos, state: BlockState) {
            self.blocks.insert(pos, state);
        }
    }

    /// Owns the scheduler/rand so UseOnCtx/UseCtx can borrow them alongside
    /// the world.
    struct Harness {
        scheduler: TickScheduler,
        rand: u32,
    }

    impl Harness {
        fn new() -> Self {
            Harness { scheduler: TickScheduler::new(), rand: 12345 }
        }

        fn use_on<'a>(
            &'a mut self,
            world: &'a mut TestWorld,
            pos: BlockPos,
            face: Direction,
            creative: bool,
        ) -> UseOnCtx<'a> {
            UseOnCtx {
                world,
                scheduler: &mut self.scheduler,
                current_tick: 0,
                rand_value: &mut self.rand,
                player: crate::item_behavior::PlayerCtx {
                    position: [0.0; 3],
                    yaw: 0.0,
                    pitch: 0.0,
                    is_sneaking: false,
                    is_creative: creative,
                    food_level: 20,
                    peaceful: false,
                },
                hand: crate::item_behavior::InteractionHand::MainHand,
                clicked_pos: pos,
                clicked_face: face,
                inside_block: false,
                events: Vec::new(),
            }
        }

        fn use_ctx<'a>(
            &'a mut self,
            world: &'a mut TestWorld,
            creative: bool,
        ) -> UseCtx<'a> {
            UseCtx {
                world,
                scheduler: &mut self.scheduler,
                current_tick: 0,
                rand_value: &mut self.rand,
                player: crate::item_behavior::PlayerCtx {
                    position: [8.5, 65.0, 8.5],
                    yaw: 0.0,
                    pitch: 0.0,
                    is_sneaking: false,
                    is_creative: creative,
                    food_level: 20,
                    peaceful: false,
                },
                hand: crate::item_behavior::InteractionHand::MainHand,
                events: Vec::new(),
            }
        }
    }

    fn make_stack(item: &str) -> ItemStack {
        ItemStack::new(ItemId::new(item), 1)
    }

    fn has_event(events: &[ItemEvent], wanted: &ItemEvent) -> bool {
        events.iter().any(|e| e == wanted)
    }

    // --- Axe (MC AxeItem) ---

    #[test]
    fn axe_strips_log_and_costs_durability() {
        // Test-only mapping standing in for MC STRIPPABLES (metavox has no
        // stripped variants yet); verifies the strip mechanics end to end.
        let axe = AxeBehavior {
            tool: ToolBehavior::with_tier(ToolTier::Iron, AXE_MINEABLE),
            stripped: vec![(OAK_LOG, BIRCH_LOG)],
            scraped: Vec::new(),
        };
        let mut world = TestWorld::default();
        world.set_block([0, 4, 0], BlockState::new(OAK_LOG, 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 4, 0], Direction::North, false);
        let mut stack = make_stack("minecraft:iron_axe");

        assert_eq!(axe.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        let events = ctx.events.clone();
        assert_eq!(world.get_block([0, 4, 0]).block_id, BIRCH_LOG);
        assert_eq!(stack.damage, 1);
        assert!(has_event(
            &events,
            &ItemEvent::PlaySound {
                id: SND_AXE_STRIP.to_string(),
                pos: [0.5, 4.5, 0.5]
            }
        ));
    }

    #[test]
    fn axe_passes_on_non_strippable_and_no_durability() {
        let axe = AxeBehavior::new(ToolTier::Iron);
        let mut world = TestWorld::default();
        world.set_block([0, 4, 0], BlockState::new(BlockId(1), 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 4, 0], Direction::Up, false);
        let mut stack = make_stack("minecraft:iron_axe");

        assert_eq!(axe.use_on(&mut ctx, &mut stack), InteractionResult::Pass);
        assert_eq!(stack.damage, 0);
        assert!(ctx.events.is_empty());
    }

    #[test]
    fn registered_axe_waits_for_stripped_variants() {
        // Parity gap: metavox models no stripped logs, so stripping passes
        // through until registry.rs grows them (see TODO(parity) in new()).
        let axe = AxeBehavior::new(ToolTier::Diamond);
        let mut world = TestWorld::default();
        world.set_block([1, 2, 3], BlockState::new(OAK_LOG, 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [1, 2, 3], Direction::Up, false);
        let mut stack = make_stack("minecraft:diamond_axe");

        assert_eq!(axe.use_on(&mut ctx, &mut stack), InteractionResult::Pass);
        assert_eq!(world.get_block([1, 2, 3]).block_id, OAK_LOG);
        assert_eq!(stack.damage, 0);
    }

    // --- Shovel (MC ShovelItem) ---

    #[test]
    fn shovel_paths_grass_with_open_top() {
        let shovel = ShovelBehavior::new(ToolTier::Iron);
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], BlockState::new(GRASS_BLOCK, 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 0, 0], Direction::Up, false);
        let mut stack = make_stack("minecraft:iron_shovel");

        assert_eq!(shovel.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        let events = ctx.events.clone();
        // TODO(parity): dirt path not modeled — dirt placeholder is set.
        assert_eq!(world.get_block([0, 0, 0]).block_id, DIRT);
        assert_eq!(stack.damage, 1);
        assert!(has_event(
            &events,
            &ItemEvent::PlaySound {
                id: SND_SHOVEL_FLATTEN.to_string(),
                pos: [0.5, 0.5, 0.5]
            }
        ));
    }

    #[test]
    fn shovel_fails_bottom_face_and_blocked_top() {
        let shovel = ShovelBehavior::new(ToolTier::Wood);

        // Bottom face → Pass.
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], BlockState::new(DIRT, 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 0, 0], Direction::Down, false);
        let mut stack = make_stack("minecraft:wooden_shovel");
        assert_eq!(shovel.use_on(&mut ctx, &mut stack), InteractionResult::Pass);
        assert_eq!(stack.damage, 0);

        // Block above → Pass (MC requires air above).
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], BlockState::new(DIRT, 0));
        world.set_block([0, 1, 0], BlockState::new(BlockId(1), 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 0, 0], Direction::Up, false);
        let mut stack = make_stack("minecraft:wooden_shovel");
        assert_eq!(shovel.use_on(&mut ctx, &mut stack), InteractionResult::Pass);
        assert_eq!(world.get_block([0, 0, 0]).block_id, DIRT);
    }

    // --- Hoe (MC HoeItem) ---

    #[test]
    fn hoe_tills_dirt_to_farmland() {
        let hoe = HoeBehavior::new(ToolTier::Iron);
        let mut world = TestWorld::default();
        world.set_block([2, 63, 2], BlockState::new(DIRT, 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [2, 63, 2], Direction::Up, false);
        let mut stack = make_stack("minecraft:iron_hoe");

        assert_eq!(hoe.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        let tilled = world.get_block([2, 63, 2]);
        assert_eq!(tilled.block_id, FARMLAND);
        assert_eq!(tilled.state_data, 0); // moisture 0 default
        assert_eq!(stack.damage, 1);
    }

    #[test]
    fn hoe_tills_coarse_dirt_to_dirt_and_respects_air_above() {
        let hoe = HoeBehavior::new(ToolTier::Stone);

        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], BlockState::new(COARSE_DIRT, 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 0, 0], Direction::Up, false);
        let mut stack = make_stack("minecraft:stone_hoe");
        assert_eq!(hoe.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(world.get_block([0, 0, 0]).block_id, DIRT);

        // Grass with a block above → Pass (onlyIfAirAbove).
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], BlockState::new(GRASS_BLOCK, 0));
        world.set_block([0, 1, 0], BlockState::new(BlockId(1), 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 0, 0], Direction::Up, false);
        let mut stack = make_stack("minecraft:stone_hoe");
        assert_eq!(hoe.use_on(&mut ctx, &mut stack), InteractionResult::Pass);
        assert_eq!(world.get_block([0, 0, 0]).block_id, GRASS_BLOCK);
        assert_eq!(stack.damage, 0);
    }

    // --- Flint and steel (MC FlintAndSteelItem) ---

    #[test]
    fn flint_and_steel_ignites_adjacent_air() {
        let fas = FlintAndSteelBehavior::new();
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], BlockState::new(BlockId(79), 0)); // netherrack
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 0, 0], Direction::Up, false);
        let mut stack = make_stack("minecraft:flint_and_steel");

        assert_eq!(fas.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert!(has_event(&ctx.events, &ItemEvent::IgniteBlock { pos: [0, 1, 0] }));
        assert!(has_event(
            &ctx.events,
            &ItemEvent::PlaySound {
                id: SND_FLINTANDSTEEL_USE.to_string(),
                pos: [0.5, 1.5, 0.5]
            }
        ));
        assert_eq!(stack.damage, 1);
    }

    #[test]
    fn flint_and_steel_fails_without_space_and_keeps_durability() {
        let fas = FlintAndSteelBehavior::new();
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], BlockState::new(BlockId(1), 0));
        world.set_block([0, 1, 0], BlockState::new(BlockId(1), 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 0, 0], Direction::Up, false);
        let mut stack = make_stack("minecraft:flint_and_steel");

        assert_eq!(fas.use_on(&mut ctx, &mut stack), InteractionResult::Fail);
        assert_eq!(stack.damage, 0);
        assert!(ctx.events.is_empty());
    }

    #[test]
    fn flint_and_steel_primes_tnt() {
        let fas = FlintAndSteelBehavior::new();
        let mut world = TestWorld::default();
        world.set_block([5, 5, 5], BlockState::new(TNT, 1));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [5, 5, 5], Direction::Up, false);
        let mut stack = make_stack("minecraft:flint_and_steel");

        assert_eq!(fas.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        let events = ctx.events.clone();
        assert!(world.get_block([5, 5, 5]).is_air());
        assert!(has_event(
            &events,
            &ItemEvent::SpawnEntity {
                kind: "minecraft:tnt".to_string(),
                pos: [5.5, 5.5, 5.5],
                velocity: [0.0; 3],
                data: 80,
            }
        ));
        assert_eq!(stack.damage, 1);
    }

    #[test]
    fn flint_and_steel_creative_keeps_durability() {
        let fas = FlintAndSteelBehavior::new();
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], BlockState::new(BlockId(1), 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 0, 0], Direction::Up, true);
        let mut stack = make_stack("minecraft:flint_and_steel");

        assert_eq!(fas.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert!(has_event(&ctx.events, &ItemEvent::IgniteBlock { pos: [0, 1, 0] }));
        assert_eq!(stack.damage, 0);
    }

    // --- Fire charge (MC FireChargeItem) ---

    #[test]
    fn fire_charge_ignites_and_consumes_item() {
        let fc = FireChargeBehavior::new();
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], BlockState::new(BlockId(1), 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 0, 0], Direction::Up, false);
        let mut stack = ItemStack::new(ItemId::new("minecraft:fire_charge"), 2);

        assert_eq!(fc.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert!(has_event(&ctx.events, &ItemEvent::IgniteBlock { pos: [0, 1, 0] }));
        assert!(has_event(
            &ctx.events,
            &ItemEvent::PlaySound {
                id: SND_FIRECHARGE_USE.to_string(),
                pos: [0.5, 1.5, 0.5]
            }
        ));
        assert_eq!(stack.count, 1); // one consumed, no durability involved
    }

    #[test]
    fn fire_charge_not_consumed_in_creative() {
        let fc = FireChargeBehavior::new();
        let mut world = TestWorld::default();
        world.set_block([0, 0, 0], BlockState::new(BlockId(1), 0));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [0, 0, 0], Direction::Up, true);
        let mut stack = ItemStack::new(ItemId::new("minecraft:fire_charge"), 1);

        assert_eq!(fc.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(stack.count, 1);
    }

    // --- Shears (MC ShearsItem) ---

    #[test]
    fn shears_destroy_speed_values() {
        let shears = ShearsBehavior::new();
        let stack = make_stack("minecraft:shears");
        // Leaves family mines at 15 (MC Tool.Rule.overrideSpeed(LEAVES, 15)).
        assert_eq!(
            shears.destroy_speed(&stack, BlockState::new(OAK_LEAVES, 14)),
            15.0
        );
        assert_eq!(
            shears.destroy_speed(&stack, BlockState::new(SPRUCE_LEAVES, 14)),
            15.0
        );
        // Unrelated blocks use the 1.0 default.
        assert_eq!(shears.destroy_speed(&stack, BlockState::new(BlockId(1), 0)), 1.0);
        assert_eq!(shears.destroy_speed(&stack, BlockState::new(DIRT, 0)), 1.0);
        // Correct-for-drops only applies to cobweb in 1.21.11 (unmodeled).
        assert!(!shears.is_correct_tool_for_drops(&stack, BlockState::new(OAK_LEAVES, 14)));
    }

    #[test]
    fn shears_mine_block_costs_durability() {
        let shears = ShearsBehavior::new();
        let mut stack = make_stack("minecraft:shears");
        assert!(shears.mine_block(
            &mut stack,
            BlockState::new(OAK_LEAVES, 14),
            [0, 0, 0],
            EntityRef(1)
        ));
        assert_eq!(stack.damage, 1);
        // Air is never mined.
        assert!(!shears.mine_block(
            &mut stack,
            BlockState::AIR,
            [0, 0, 0],
            EntityRef(1)
        ));
        assert_eq!(stack.damage, 1);
    }

    #[test]
    fn shears_crop_kelp_to_max_age() {
        let shears = ShearsBehavior::new();
        let mut world = TestWorld::default();
        world.set_block([3, 62, 3], BlockState::new(KELP, 5));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [3, 62, 3], Direction::Up, false);
        let mut stack = make_stack("minecraft:shears");

        assert_eq!(shears.use_on(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(world.get_block([3, 62, 3]).state_data, 25);
        assert_eq!(stack.damage, 1);

        // Already-max-age kelp passes through.
        let mut world = TestWorld::default();
        world.set_block([3, 62, 3], BlockState::new(KELP, 25));
        let mut harness = Harness::new();
        let mut ctx = harness.use_on(&mut world, [3, 62, 3], Direction::Up, false);
        let mut stack = make_stack("minecraft:shears");
        assert_eq!(shears.use_on(&mut ctx, &mut stack), InteractionResult::Pass);
        assert_eq!(stack.damage, 0);
    }

    // --- ToolBehavior mining stats (MC Tool component semantics) ---

    #[test]
    fn pickaxe_mining_speed_and_drops_by_tier() {
        let iron = ToolBehavior::with_tier(ToolTier::Iron, PICKAXE_MINEABLE);
        let wooden = ToolBehavior::with_tier(ToolTier::Wood, PICKAXE_MINEABLE);
        let pick = make_stack("minecraft:iron_pickaxe");

        // Iron pickaxe: iron ore speed 6 and drops enabled.
        assert_eq!(iron.destroy_speed(&pick, BlockState::new(BlockId(55), 0)), 6.0);
        assert!(iron.is_correct_tool_for_drops(&pick, BlockState::new(BlockId(55), 0)));
        // Non-mineable block → default 1.0, no drops.
        assert_eq!(iron.destroy_speed(&pick, BlockState::new(DIRT, 0)), 1.0);
        assert!(!iron.is_correct_tool_for_drops(&pick, BlockState::new(DIRT, 0)));

        // Wooden pickaxe mines iron ore at speed 2 but denies drops
        // (deniesDrops rule for needs_stone_tool blocks).
        assert_eq!(wooden.destroy_speed(&pick, BlockState::new(BlockId(55), 0)), 2.0);
        assert!(!wooden.is_correct_tool_for_drops(&pick, BlockState::new(BlockId(55), 0)));
        // Stone is plain mineable for wood.
        assert!(wooden.is_correct_tool_for_drops(&pick, BlockState::new(BlockId(1), 0)));

        // Obsidian needs diamond.
        assert!(!iron.is_correct_tool_for_drops(&pick, BlockState::new(BlockId(103), 0)));
        let diamond = ToolBehavior::with_tier(ToolTier::Diamond, PICKAXE_MINEABLE);
        assert!(diamond.is_correct_tool_for_drops(&pick, BlockState::new(BlockId(103), 0)));
        assert_eq!(diamond.destroy_speed(&pick, BlockState::new(BlockId(103), 0)), 8.0);
    }

    #[test]
    fn tool_mine_block_durability_rules() {
        let iron = ToolBehavior::with_tier(ToolTier::Iron, PICKAXE_MINEABLE);
        // Mining stone costs 1 durability.
        let mut stack = make_stack("minecraft:iron_pickaxe");
        assert!(iron.mine_block(&mut stack, BlockState::new(BlockId(1), 0), [0, 0, 0], EntityRef(1)));
        assert_eq!(stack.damage, 1);
        // Zero-hardness blocks (short grass) cost nothing.
        let mut stack = make_stack("minecraft:iron_pickaxe");
        assert!(!iron.mine_block(&mut stack, BlockState::new(BlockId(35), 0), [0, 0, 0], EntityRef(1)));
        assert_eq!(stack.damage, 0);

        // Swords cost 2 per block.
        let sword = ToolBehavior::sword(ToolTier::Iron);
        let mut stack = make_stack("minecraft:iron_sword");
        assert!(sword.mine_block(&mut stack, BlockState::new(BlockId(1), 0), [0, 0, 0], EntityRef(1)));
        assert_eq!(stack.damage, 2);
    }

    #[test]
    fn stack_tool_component_override_wins() {
        use crate::component::{ToolComponent, ToolRule};
        let iron = ToolBehavior::with_tier(ToolTier::Iron, PICKAXE_MINEABLE);
        let mut stack = make_stack("minecraft:iron_pickaxe");
        stack.set_component(
            ComponentType::Tool,
            ComponentValue::Tool(ToolComponent {
                rules: vec![ToolRule {
                    blocks: vec!["minecraft:dirt".to_string()],
                    speed: Some(42.0),
                    correct_for_drops: Some(true),
                }],
                default_mining_speed: 2.5,
                damage_per_block: 1,
            }),
        );
        assert_eq!(iron.destroy_speed(&stack, BlockState::new(DIRT, 0)), 42.0);
        assert!(iron.is_correct_tool_for_drops(&stack, BlockState::new(DIRT, 0)));
        // Non-matching blocks fall back to the component's default speed.
        assert_eq!(iron.destroy_speed(&stack, BlockState::new(BlockId(1), 0)), 2.5);
        assert!(!iron.is_correct_tool_for_drops(&stack, BlockState::new(BlockId(1), 0)));
    }

    // --- Brush (MC BrushItem) ---

    #[test]
    fn brush_use_structure_and_cadence() {
        let brush = BrushBehavior::new();
        let stack = make_stack("minecraft:brush");
        assert_eq!(brush.use_duration(&stack), 200);
        assert_eq!(brush.use_animation(&stack), UseAnimation::Brush);

        let mut world = TestWorld::default();
        let mut harness = Harness::new();

        // use_on returns Consume (MC starts the brush use).
        let mut ctx = harness.use_on(&mut world, [0, 0, 0], Direction::Up, false);
        let mut stack_mut = stack.clone();
        assert_eq!(brush.use_on(&mut ctx, &mut stack_mut), InteractionResult::Consume);

        // onUseTick: the app drives the brush (raycast + sound + block
        // progression), the core hook is a no-op.
        let mut ctx = harness.use_ctx(&mut world, false);
        let mut s = stack.clone();
        brush.on_use_tick(&mut ctx, &mut s, 196); // j = 5 → nothing
        assert!(ctx.events.is_empty());
    }

    // --- Registration ---

    #[test]
    fn register_covers_all_tool_items() {
        let mut reg = ItemBehaviorRegistry::new();
        register(&mut reg);
        let ids = [
            "minecraft:wooden_pickaxe",
            "minecraft:iron_pickaxe",
            "minecraft:netherite_pickaxe",
            "minecraft:stone_shovel",
            "minecraft:golden_axe",
            "minecraft:diamond_hoe",
            "minecraft:wooden_sword",
            "minecraft:shears",
            "minecraft:flint_and_steel",
            "minecraft:fire_charge",
            "minecraft:brush",
        ];
        for id in ids {
            assert!(reg.contains(&ItemId::new(id)), "{} not registered", id);
        }
        // Dispatch sanity: iron axe speed on oak log = tier speed 6.
        let axe = reg.get(&ItemId::new("minecraft:iron_axe"));
        let stack = make_stack("minecraft:iron_axe");
        assert_eq!(axe.destroy_speed(&stack, BlockState::new(OAK_LOG, 0)), 6.0);
        assert!(axe.is_correct_tool_for_drops(&stack, BlockState::new(OAK_LOG, 0)));
    }
}
