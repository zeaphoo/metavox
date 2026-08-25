//! Block entity framework — 1:1 with MC's `BlockEntity` / `BlockEntityType`.
//!
//! Block entities are stateful blocks (chests, furnaces, signs, spawners...).
//! Each type carries its own data struct; the store maps world positions to
//! entities and ticks the ones that need ticking.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::item::{ItemId, ItemStack};
use crate::tick::BlockPos;

/// One layer of a banner design (MC's `BannerPatternLayers.Layer`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BannerPattern {
    /// Pattern id, e.g. "minecraft:stripe_center".
    pub pattern: String,
    /// Dye color index 0-15.
    pub color: u8,
}

// ---------------------------------------------------------------------------
// Block entity types (MC's `BlockEntityType` registry, 1.21.11)
// ---------------------------------------------------------------------------

/// All block entity types in MC 1.21.11.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BlockEntityType {
    Furnace,
    Chest,
    TrappedChest,
    EnderChest,
    Jukebox,
    Dispenser,
    Dropper,
    Sign,
    HangingSign,
    MobSpawner,
    Piston,
    BrewingStand,
    EnchantingTable,
    EndPortal,
    Beacon,
    Skull,
    DaylightDetector,
    Hopper,
    Comparator,
    Banner,
    StructureBlock,
    EndGateway,
    CommandBlock,
    ShulkerBox,
    Bed,
    Conduit,
    Jigsaw,
    Campfire,
    Beehive,
    Lectern,
    Bell,
    Barrel,
    Smoker,
    BlastFurnace,
    BrushableBlock,
    SculkSensor,
    SculkCatalyst,
    SculkShrieker,
    ChiseledBookshelf,
    DecoratedPot,
    TrialSpawner,
    Vault,
    CreakingHeart,
    CalibratedSculkSensor,
    Crafter,
    Shelf,
    CopperGolemStatue,
    /// No persistent data (end_portal, daylight detector...) — presence only.
    Empty,
}

impl BlockEntityType {
    /// MC: which types run `BlockEntity.serverTick` every tick.
    ///
    /// Verified against the decompiled 1.21.11 sources: `LecternBlockEntity`
    /// and `SculkShriekerBlockEntity` have no server tick, while
    /// `TheEndGatewayBlockEntity.portalTick` and `CrafterBlockEntity.serverTick`
    /// exist.
    pub fn is_ticking(self) -> bool {
        matches!(
            self,
            BlockEntityType::Furnace
                | BlockEntityType::Smoker
                | BlockEntityType::BlastFurnace
                | BlockEntityType::BrewingStand
                | BlockEntityType::Hopper
                | BlockEntityType::Beacon
                | BlockEntityType::MobSpawner
                | BlockEntityType::Campfire
                | BlockEntityType::Beehive
                | BlockEntityType::Conduit
                | BlockEntityType::SculkSensor
                | BlockEntityType::SculkCatalyst
                | BlockEntityType::TrialSpawner
                | BlockEntityType::Vault
                | BlockEntityType::CreakingHeart
                | BlockEntityType::Jukebox
                | BlockEntityType::EndGateway
                | BlockEntityType::Crafter
        )
    }

    /// Whether this type holds an item container.
    pub fn is_container(self) -> bool {
        matches!(
            self,
            BlockEntityType::Chest
                | BlockEntityType::TrappedChest
                | BlockEntityType::Barrel
                | BlockEntityType::ShulkerBox
                | BlockEntityType::Dispenser
                | BlockEntityType::Dropper
                | BlockEntityType::Hopper
                | BlockEntityType::ChiseledBookshelf
                | BlockEntityType::Jukebox
                | BlockEntityType::BrewingStand
                | BlockEntityType::Campfire
                | BlockEntityType::Lectern
                | BlockEntityType::DecoratedPot
                | BlockEntityType::EnderChest
                | BlockEntityType::Crafter
                | BlockEntityType::Shelf
        )
    }
}

// ---------------------------------------------------------------------------
// Generic trait + store
// ---------------------------------------------------------------------------

/// Generic block entity interface (MC's `BlockEntity`).
pub trait BlockEntityData: Send + Sync + 'static {
    fn entity_type(&self) -> BlockEntityType;
    /// Advance one tick (MC's `serverTick`). Default: no-op.
    fn tick(&mut self) {}
    /// Serialize to a JSON value (MC's NBT `saveAdditional`).
    fn to_json(&self) -> serde_json::Value;
    /// Restore from JSON (MC's NBT `loadAdditional`).
    fn from_json(&mut self, value: &serde_json::Value);
    /// Downcast support for typed store access.
    fn as_any(&self) -> &dyn std::any::Any;
    /// Downcast support for typed store access.
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
}

/// Inject the standard `as_any` implementations into a `BlockEntityData` impl.
macro_rules! block_entity_any {
    () => {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    };
}

/// World storage for block entities (MC's `LevelChunk.blockEntities`).
pub struct BlockEntityStore {
    entities: HashMap<BlockPos, Box<dyn BlockEntityData>>,
}

impl BlockEntityStore {
    pub fn new() -> Self {
        Self { entities: HashMap::new() }
    }

    pub fn insert(&mut self, pos: BlockPos, entity: Box<dyn BlockEntityData>) {
        self.entities.insert(pos, entity);
    }

    pub fn get(&self, pos: BlockPos) -> Option<&dyn BlockEntityData> {
        self.entities.get(&pos).map(|b| b.as_ref())
    }

    pub fn get_mut(&mut self, pos: BlockPos) -> Option<&mut dyn BlockEntityData> {
        self.entities.get_mut(&pos).map(|b| b.as_mut())
    }

    /// Typed access helper.
    pub fn get_as<T: BlockEntityData + 'static>(&self, pos: BlockPos) -> Option<&T> {
        self.entities
            .get(&pos)
            .and_then(|b| b.as_ref().as_any().downcast_ref::<T>())
    }

    pub fn get_as_mut<T: BlockEntityData + 'static>(&mut self, pos: BlockPos) -> Option<&mut T> {
        self.entities
            .get_mut(&pos)
            .and_then(|b| b.as_mut().as_any_mut().downcast_mut::<T>())
    }

    /// MC's `removeBlockEntity`.
    pub fn remove(&mut self, pos: BlockPos) -> Option<Box<dyn BlockEntityData>> {
        self.entities.remove(&pos)
    }

    pub fn contains(&self, pos: BlockPos) -> bool {
        self.entities.contains_key(&pos)
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    pub fn positions(&self) -> impl Iterator<Item = &BlockPos> {
        self.entities.keys()
    }

    /// Tick all ticking entities (MC's chunk tick loop).
    pub fn tick_all(&mut self) {
        for entity in self.entities.values_mut() {
            if entity.entity_type().is_ticking() {
                entity.tick();
            }
        }
    }

    /// Serialize all entities (MC chunk NBT `block_entities`).
    pub fn to_json(&self) -> serde_json::Value {
        let mut arr = Vec::new();
        for (pos, entity) in &self.entities {
            let mut v = entity.to_json();
            if let Some(obj) = v.as_object_mut() {
                obj.insert("x".into(), serde_json::json!(pos[0]));
                obj.insert("y".into(), serde_json::json!(pos[1]));
                obj.insert("z".into(), serde_json::json!(pos[2]));
            }
            arr.push(v);
        }
        serde_json::Value::Array(arr)
    }
}

impl Default for BlockEntityStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Helper: serialize an item list to JSON.
pub fn items_to_json(items: &[ItemStack]) -> serde_json::Value {
    serde_json::Value::Array(
        items
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_empty())
            .map(|(slot, s)| {
                serde_json::json!({ "slot": slot, "item": serde_json::to_value(s).unwrap() })
            })
            .collect(),
    )
}

/// Helper: restore an item list from JSON.
pub fn items_from_json(value: &serde_json::Value, slots: &mut [ItemStack]) {
    for s in slots.iter_mut() {
        *s = ItemStack::empty();
    }
    let Some(arr) = value.as_array() else { return };
    for entry in arr {
        let slot = entry.get("slot").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        if slot < slots.len() {
            if let Some(item) = entry.get("item") {
                if let Ok(stack) = serde_json::from_value::<ItemStack>(item.clone()) {
                    slots[slot] = stack;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Containers: Chest / Barrel / ShulkerBox / Dispenser / Dropper
// ---------------------------------------------------------------------------

/// Chest / barrel container (MC's `ChestBlockEntity` / `BarrelBlockEntity`).
#[derive(Clone)]
pub struct ChestBlockEntity {
    pub entity_type: BlockEntityType,
    pub items: Vec<ItemStack>,
    /// Number of viewers (MC's `openersCounter`).
    pub viewers: i32,
}

impl ChestBlockEntity {
    pub const CHEST_SIZE: usize = 27;
    pub const BARREL_SIZE: usize = 27;
    pub const SHULKER_SIZE: usize = 27;

    pub fn new(entity_type: BlockEntityType, size: usize) -> Self {
        Self {
            entity_type,
            items: vec![ItemStack::empty(); size],
            viewers: 0,
        }
    }

    pub fn chest() -> Self {
        Self::new(BlockEntityType::Chest, Self::CHEST_SIZE)
    }
    pub fn trapped_chest() -> Self {
        Self::new(BlockEntityType::TrappedChest, Self::CHEST_SIZE)
    }
    pub fn barrel() -> Self {
        Self::new(BlockEntityType::Barrel, Self::BARREL_SIZE)
    }
    pub fn shulker_box() -> Self {
        Self::new(BlockEntityType::ShulkerBox, Self::SHULKER_SIZE)
    }
}

impl BlockEntityData for ChestBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        self.entity_type
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": format!("{:?}", self.entity_type),
            "items": items_to_json(&self.items),
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(items) = value.get("items") {
            items_from_json(items, &mut self.items);
        }
    }
}

/// Dispenser / dropper (9 slots).
#[derive(Clone)]
pub struct DispenserBlockEntity {
    pub entity_type: BlockEntityType,
    pub items: Vec<ItemStack>,
}

impl DispenserBlockEntity {
    pub const SIZE: usize = 9;

    pub fn new(entity_type: BlockEntityType) -> Self {
        Self { entity_type, items: vec![ItemStack::empty(); Self::SIZE] }
    }

    /// MC's `AbstractContainerEventBlockEntity`: pick a random non-empty slot.
    pub fn random_filled_slot(&self, rand: u32) -> Option<usize> {
        let filled: Vec<usize> =
            self.items.iter().enumerate().filter(|(_, s)| !s.is_empty()).map(|(i, _)| i).collect();
        if filled.is_empty() {
            None
        } else {
            Some(filled[(rand >> 2) as usize % filled.len()])
        }
    }
}

impl BlockEntityData for DispenserBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        self.entity_type
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": format!("{:?}", self.entity_type),
            "items": items_to_json(&self.items),
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(items) = value.get("items") {
            items_from_json(items, &mut self.items);
        }
    }
}

/// Ender chest — contents live in the player, this tracks nothing per-block.
#[derive(Clone, Default)]
pub struct EnderChestBlockEntity;

impl BlockEntityData for EnderChestBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::EnderChest
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "id": "ender_chest" })
    }
    fn from_json(&mut self, _value: &serde_json::Value) {}
}

/// Chiseled bookshelf — 6 slots, books only, tracks last interacted slot.
#[derive(Clone)]
pub struct ChiseledBookshelfBlockEntity {
    pub items: Vec<ItemStack>,
    pub last_interacted_slot: i32,
}

impl ChiseledBookshelfBlockEntity {
    pub const SIZE: usize = 6;

    pub fn new() -> Self {
        Self { items: vec![ItemStack::empty(); Self::SIZE], last_interacted_slot: -1 }
    }
}

impl Default for ChiseledBookshelfBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for ChiseledBookshelfBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::ChiseledBookshelf
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "chiseled_bookshelf",
            "items": items_to_json(&self.items),
            "last_interacted_slot": self.last_interacted_slot,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(items) = value.get("items") {
            items_from_json(items, &mut self.items);
        }
        if let Some(slot) = value.get("last_interacted_slot").and_then(|v| v.as_i64()) {
            self.last_interacted_slot = slot as i32;
        }
    }
}

/// Decorated pot — single item.
#[derive(Clone, Default)]
pub struct DecoratedPotBlockEntity {
    pub item: ItemStack,
}

impl BlockEntityData for DecoratedPotBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::DecoratedPot
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "id": "decorated_pot", "item": serde_json::to_value(&self.item).unwrap() })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(item) = value.get("item") {
            if let Ok(stack) = serde_json::from_value::<ItemStack>(item.clone()) {
                self.item = stack;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Cooking: BrewingStand
// ---------------------------------------------------------------------------

/// Brewing stand (MC's `BrewingStandBlockEntity`) — 5 slots: 3 bottles +
/// ingredient (3) + fuel (4).
#[derive(Clone)]
pub struct BrewingStandBlockEntity {
    pub items: Vec<ItemStack>,
    /// Remaining brew time (MC's `brewTime`, counts down from 400).
    pub brew_time: i32,
    /// Remaining fuel uses (MC's `fuel`; blaze powder grants 20).
    pub fuel: i32,
    /// MC's `ingredient`: item in the ingredient slot when brewing started;
    /// brewing resets if the slot contents change kind mid-brew.
    pub ingredient: Option<ItemId>,
}

impl BrewingStandBlockEntity {
    pub const SIZE: usize = 5;
    pub const SLOT_INGREDIENT: usize = 3;
    pub const SLOT_FUEL: usize = 4;
    /// MC's `FUEL_USES = 20` (one blaze powder).
    pub const FUEL_USES: i32 = 20;
    /// MC's brew duration: 20 seconds = 400 ticks.
    pub const BREW_TIME_TOTAL: i32 = 400;

    pub fn new() -> Self {
        Self {
            items: vec![ItemStack::empty(); Self::SIZE],
            brew_time: 0,
            fuel: 0,
            ingredient: None,
        }
    }

    /// MC's `ItemTags.BREWING_FUEL` (contains only blaze powder).
    pub fn is_brewing_fuel(stack: &ItemStack) -> bool {
        stack.item.0 == "minecraft:blaze_powder"
    }

    /// MC's `BrewingStandBlockEntity.isBrewable`: ingredient present, a valid
    /// ingredient, and at least one bottle slot with an applicable mix.
    pub fn is_brewable(
        &self,
        is_ingredient: impl Fn(&ItemStack) -> bool,
        has_mix: impl Fn(&ItemStack, &ItemStack) -> bool,
    ) -> bool {
        let ingredient = &self.items[Self::SLOT_INGREDIENT];
        if ingredient.is_empty() {
            return false;
        }
        if !is_ingredient(ingredient) {
            return false;
        }
        (0..3).any(|i| !self.items[i].is_empty() && has_mix(&self.items[i], ingredient))
    }

    /// MC's `BrewingStandBlockEntity.serverTick`.
    ///
    /// `is_ingredient` mirrors `PotionBrewing.isIngredient`, `has_mix`
    /// mirrors `PotionBrewing.hasMix(bottle, ingredient)` and `mix` performs
    /// the bottle transform (`PotionBrewing.mix`). The potion recipe tables
    /// themselves live in the brewing system; the block entity mechanics are
    /// replicated 1:1 here.
    pub fn server_tick(
        &mut self,
        is_ingredient: impl Fn(&ItemStack) -> bool,
        has_mix: impl Fn(&ItemStack, &ItemStack) -> bool,
        mix: impl Fn(&ItemStack, &ItemStack) -> ItemStack,
    ) {
        // MC: consume a unit of brewing fuel when empty.
        let fuel_stack = self.items[Self::SLOT_FUEL].clone();
        if self.fuel <= 0 && Self::is_brewing_fuel(&fuel_stack) {
            self.fuel = Self::FUEL_USES;
            self.items[Self::SLOT_FUEL].count -= 1;
            if self.items[Self::SLOT_FUEL].is_empty() {
                self.items[Self::SLOT_FUEL] = ItemStack::empty();
            }
        }

        let brewable = self.is_brewable(&is_ingredient, &has_mix);
        let brewing = self.brew_time > 0;

        if brewing {
            self.brew_time -= 1;
            let finished = self.brew_time == 0;
            if finished && brewable {
                self.do_brew(&mix);
            } else if !brewable || !self.ingredient_matches_slot() {
                // MC: ingredient removed/changed mid-brew → restart later.
                self.brew_time = 0;
            }
        } else if brewable && self.fuel > 0 {
            self.fuel -= 1;
            self.brew_time = Self::BREW_TIME_TOTAL;
            self.ingredient = Some(self.items[Self::SLOT_INGREDIENT].item.clone());
        }
        // MC also syncs the HAS_BOTTLE block states here (world layer).
    }

    /// MC's `itemstack1.is(this.ingredient)` check on the ingredient slot.
    fn ingredient_matches_slot(&self) -> bool {
        let slot = &self.items[Self::SLOT_INGREDIENT];
        match (&self.ingredient, slot.is_empty()) {
            (Some(id), false) => slot.item == *id,
            _ => false,
        }
    }

    /// MC's `BrewingStandBlockEntity.doBrew`.
    fn do_brew(&mut self, mix: &impl Fn(&ItemStack, &ItemStack) -> ItemStack) {
        let ingredient = self.items[Self::SLOT_INGREDIENT].clone();
        for i in 0..3 {
            self.items[i] = mix(&ingredient, &self.items[i]);
        }
        self.items[Self::SLOT_INGREDIENT].count -= 1;
        if self.items[Self::SLOT_INGREDIENT].is_empty() {
            self.items[Self::SLOT_INGREDIENT] = ItemStack::empty();
        }
        // MC: ingredient crafting remainder (e.g. none today) is dropped into
        // the world and levelEvent(1035) plays — both handled by the world
        // layer (deferred).
    }

    /// MC's `BrewingStandBlockEntity.canPlaceItem`.
    pub fn can_place_item(
        &self,
        slot: usize,
        stack: &ItemStack,
        is_ingredient: impl Fn(&ItemStack) -> bool,
    ) -> bool {
        match slot {
            Self::SLOT_INGREDIENT => is_ingredient(stack),
            Self::SLOT_FUEL => Self::is_brewing_fuel(stack),
            _ => {
                matches!(
                    stack.item.0.as_str(),
                    "minecraft:potion"
                        | "minecraft:splash_potion"
                        | "minecraft:lingering_potion"
                        | "minecraft:glass_bottle"
                ) && self.items[slot].is_empty()
            }
        }
    }
}

impl Default for BrewingStandBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for BrewingStandBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::BrewingStand
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "brewing_stand",
            "items": items_to_json(&self.items),
            "BrewTime": self.brew_time,
            "Fuel": self.fuel,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(items) = value.get("items") {
            items_from_json(items, &mut self.items);
        }
        self.brew_time = value.get("BrewTime").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        self.fuel = value.get("Fuel").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        // MC's `loadAdditional`: remember the ingredient when a brew was in
        // progress.
        self.ingredient = if self.brew_time > 0 && !self.items[Self::SLOT_INGREDIENT].is_empty() {
            Some(self.items[Self::SLOT_INGREDIENT].item.clone())
        } else {
            None
        };
    }
}

// ---------------------------------------------------------------------------
// Signs / banners / skulls / beds
// ---------------------------------------------------------------------------

/// Sign (MC's `SignBlockEntity`) — front + back text, waxed/dyed state.
#[derive(Clone)]
pub struct SignBlockEntity {
    /// Sign or HangingSign.
    pub kind: BlockEntityType,
    pub is_waxed: bool,
    pub front: SignText,
    pub back: SignText,
}

/// One side of a sign (4 lines, color, glow).
#[derive(Clone, Serialize, Deserialize)]
pub struct SignText {
    pub lines: [String; 4],
    /// MC's dye color index (0 = black default text color = 16 "black"? MC default is black=19... use dye index).
    pub color: u8,
    pub has_glowing_text: bool,
}

impl Default for SignText {
    fn default() -> Self {
        Self { lines: Default::default(), color: 0, has_glowing_text: false }
    }
}

impl SignBlockEntity {
    pub fn new(hanging: bool) -> Self {
        let kind = if hanging { BlockEntityType::HangingSign } else { BlockEntityType::Sign };
        Self { kind, is_waxed: false, front: SignText::default(), back: SignText::default() }
    }
    pub fn hanging() -> Self {
        Self::new(true)
    }
}

impl Default for SignBlockEntity {
    fn default() -> Self {
        Self::new(false)
    }
}

impl BlockEntityData for SignBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        self.kind
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "sign",
            "is_waxed": self.is_waxed,
            "front_text": serde_json::to_value(&self.front).unwrap(),
            "back_text": serde_json::to_value(&self.back).unwrap(),
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.is_waxed = value.get("is_waxed").and_then(|v| v.as_bool()).unwrap_or(false);
        if let Some(front) = value.get("front_text") {
            if let Ok(t) = serde_json::from_value::<SignText>(front.clone()) {
                self.front = t;
            }
        }
        if let Some(back) = value.get("back_text") {
            if let Ok(t) = serde_json::from_value::<SignText>(back.clone()) {
                self.back = t;
            }
        }
    }
}

/// Banner (MC's `BannerBlockEntity`) — base color + up to 6 patterns + name.
#[derive(Clone)]
pub struct BannerBlockEntity {
    pub patterns: Vec<BannerPattern>,
    pub custom_name: Option<String>,
}

impl BannerBlockEntity {
    /// MC's `MAX_PATTERNS = 6`.
    pub const MAX_PATTERNS: usize = 6;

    pub fn new() -> Self {
        Self { patterns: Vec::new(), custom_name: None }
    }
}

impl Default for BannerBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for BannerBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Banner
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "banner",
            "patterns": serde_json::to_value(&self.patterns).unwrap(),
            "custom_name": self.custom_name,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(p) = value.get("patterns") {
            if let Ok(patterns) = serde_json::from_value::<Vec<BannerPattern>>(p.clone()) {
                self.patterns = patterns;
            }
        }
        self.custom_name =
            value.get("custom_name").and_then(|v| v.as_str()).map(|s| s.to_string());
    }
}

/// Skull (MC's `SkullBlockEntity`) — dragon heads can open mouth when powered.
#[derive(Clone, Default)]
pub struct SkullBlockEntity {
    /// Dragon head mouth animation state (ticks open).
    pub dragon_mouth_open: bool,
}

impl BlockEntityData for SkullBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Skull
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "id": "skull" })
    }
    fn from_json(&mut self, _value: &serde_json::Value) {}
}

/// Bed — carries only its color via block state; entity exists for rendering.
#[derive(Clone, Default)]
pub struct BedBlockEntity {
    /// Dye color index 0-15.
    pub color: u8,
}

impl BlockEntityData for BedBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Bed
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "id": "bed", "color": self.color })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.color = value.get("color").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
    }
}

// ---------------------------------------------------------------------------
// Redstone / mechanical
// ---------------------------------------------------------------------------

/// Mob spawner (MC's `SpawnerBlockEntity` + `BaseSpawner`).
#[derive(Clone)]
pub struct SpawnerBlockEntity {
    pub spawn_delay: i32,
    pub min_spawn_delay: i32,
    pub max_spawn_delay: i32,
    pub spawn_count: i32,
    pub max_nearby_entities: i32,
    pub spawn_range: i32,
    pub required_player_range: i32,
    /// Entity type id to spawn (MC's nextSpawnData).
    pub entity_type_id: String,
}

impl SpawnerBlockEntity {
    pub fn new() -> Self {
        Self {
            spawn_delay: 20,
            min_spawn_delay: 200,
            max_spawn_delay: 800,
            spawn_count: 4,
            max_nearby_entities: 6,
            spawn_range: 4,
            required_player_range: 16,
            entity_type_id: "minecraft:pig".to_string(),
        }
    }

    /// MC's `BaseSpawner.isNearPlayer` check stub — actual proximity check
    /// needs entity access; caller supplies the answer.
    pub fn server_tick(&mut self, player_in_range: bool) {
        if !player_in_range {
            return;
        }
        if self.spawn_delay > 0 {
            self.spawn_delay -= 1;
            return;
        }
        // MC: attempt spawn; on success reset delay to random in
        // [min_spawn_delay, max_spawn_delay].
        let span = (self.max_spawn_delay - self.min_spawn_delay).max(1);
        self.spawn_delay = self.min_spawn_delay + (self.spawn_delay.abs_diff(7919) as i32 % span);
    }
}

impl Default for SpawnerBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for SpawnerBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::MobSpawner
    }
    fn tick(&mut self) {
        // Without player access, just count down.
        if self.spawn_delay > 0 {
            self.spawn_delay -= 1;
        }
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "mob_spawner",
            "Delay": self.spawn_delay,
            "MinSpawnDelay": self.min_spawn_delay,
            "MaxSpawnDelay": self.max_spawn_delay,
            "SpawnCount": self.spawn_count,
            "MaxNearbyEntities": self.max_nearby_entities,
            "SpawnRange": self.spawn_range,
            "RequiredPlayerRange": self.required_player_range,
            "entity": self.entity_type_id,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.spawn_delay = value.get("Delay").and_then(|v| v.as_i64()).unwrap_or(20) as i32;
        self.min_spawn_delay =
            value.get("MinSpawnDelay").and_then(|v| v.as_i64()).unwrap_or(200) as i32;
        self.max_spawn_delay =
            value.get("MaxSpawnDelay").and_then(|v| v.as_i64()).unwrap_or(800) as i32;
        self.spawn_count =
            value.get("SpawnCount").and_then(|v| v.as_i64()).unwrap_or(4) as i32;
        self.max_nearby_entities =
            value.get("MaxNearbyEntities").and_then(|v| v.as_i64()).unwrap_or(6) as i32;
        self.spawn_range =
            value.get("SpawnRange").and_then(|v| v.as_i64()).unwrap_or(4) as i32;
        self.required_player_range =
            value.get("RequiredPlayerRange").and_then(|v| v.as_i64()).unwrap_or(16) as i32;
        if let Some(e) = value.get("entity").and_then(|v| v.as_str()) {
            self.entity_type_id = e.to_string();
        }
    }
}

/// Piston moving block (MC's `PistonMovingBlockEntity`).
#[derive(Clone)]
pub struct PistonBlockEntity {
    /// The block being moved.
    pub moved_state: crate::block::BlockState,
    /// Direction of movement (0-5).
    pub direction: u8,
    pub extending: bool,
    /// Progress 0..1 of the move animation.
    pub progress: f32,
    pub last_ticked: bool,
}

impl PistonBlockEntity {
    pub fn new(moved_state: crate::block::BlockState, direction: u8, extending: bool) -> Self {
        Self { moved_state, direction, extending, progress: 0.0, last_ticked: false }
    }

    /// MC's `moveCollidedEntities` tick: progress advances by 0.5 per tick.
    pub fn advance(&mut self) -> bool {
        self.progress += 0.5;
        self.progress >= 1.0
    }
}

impl BlockEntityData for PistonBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Piston
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "piston",
            "block_state_id": self.moved_state.block_id.0,
            "state_data": self.moved_state.state_data,
            "facing": self.direction,
            "extending": self.extending,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        let id = value.get("block_state_id").and_then(|v| v.as_u64()).unwrap_or(0) as u16;
        let data = value.get("state_data").and_then(|v| v.as_u64()).unwrap_or(0) as u16;
        self.moved_state = crate::block::BlockState::new(crate::block::BlockId(id), data);
        self.direction = value.get("facing").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
        self.extending = value.get("extending").and_then(|v| v.as_bool()).unwrap_or(true);
    }
}

/// Comparator — stores output power (MC's `ComparatorBlockEntity`).
#[derive(Clone, Default)]
pub struct ComparatorBlockEntity {
    pub output_signal: i32,
}

impl BlockEntityData for ComparatorBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Comparator
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "id": "comparator", "OutputSignal": self.output_signal })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.output_signal =
            value.get("OutputSignal").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    }
}

/// Command block (MC's `CommandBlockEntity`).
#[derive(Clone)]
pub struct CommandBlockEntity {
    pub command: String,
    pub track_output: bool,
    pub last_output: String,
    pub success_count: i32,
    pub auto: bool,
    /// CONDITIONAL + tracking flags handled via block state.
    pub powered: bool,
    pub conditioned: bool,
}

impl CommandBlockEntity {
    pub fn new() -> Self {
        Self {
            command: String::new(),
            track_output: true,
            last_output: String::new(),
            success_count: 0,
            auto: false,
            powered: false,
            conditioned: false,
        }
    }
}

impl Default for CommandBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for CommandBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::CommandBlock
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "command_block",
            "Command": self.command,
            "TrackOutput": self.track_output,
            "SuccessCount": self.success_count,
            "auto": self.auto,
            "powered": self.powered,
            "conditionMet": self.conditioned,
            "LastOutput": self.last_output,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(c) = value.get("Command").and_then(|v| v.as_str()) {
            self.command = c.to_string();
        }
        self.track_output = value.get("TrackOutput").and_then(|v| v.as_bool()).unwrap_or(true);
        self.success_count =
            value.get("SuccessCount").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        self.auto = value.get("auto").and_then(|v| v.as_bool()).unwrap_or(false);
        self.powered = value.get("powered").and_then(|v| v.as_bool()).unwrap_or(false);
        self.conditioned = value.get("conditionMet").and_then(|v| v.as_bool()).unwrap_or(false);
    }
}

// ---------------------------------------------------------------------------
// Functional blocks: Beacon / Hopper / Jukebox / Lectern / Campfire / Beehive
// ---------------------------------------------------------------------------

/// Beacon (MC's `BeaconBlockEntity`).
#[derive(Clone)]
pub struct BeaconBlockEntity {
    /// Pyramid levels 0-4.
    pub levels: i32,
    /// Primary effect id (MC potion id string), empty = none.
    pub primary_effect: String,
    pub secondary_effect: String,
    /// Beam render color tint (RGB 0-1).
    pub beam_color: [f32; 3],
}

impl BeaconBlockEntity {
    pub fn new() -> Self {
        Self {
            levels: 0,
            primary_effect: String::new(),
            secondary_effect: String::new(),
            beam_color: [1.0, 1.0, 1.0],
        }
    }

    /// MC's beacon effect durations: `9 + levels * 2` seconds at level==4 for
    /// secondary; base `11 + levels * 2` ticks... (seconds here).
    pub fn effect_duration_seconds(&self) -> i32 {
        9 + self.levels * 2
    }

    /// MC's beacon range: `10 + levels * 10` blocks (+ vertical to build limit).
    pub fn effect_range(&self) -> i32 {
        10 + self.levels * 10
    }
}

impl Default for BeaconBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for BeaconBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Beacon
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "beacon",
            "Levels": self.levels,
            "Primary": self.primary_effect,
            "Secondary": self.secondary_effect,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.levels = value.get("Levels").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        if let Some(e) = value.get("Primary").and_then(|v| v.as_str()) {
            self.primary_effect = e.to_string();
        }
        if let Some(e) = value.get("Secondary").and_then(|v| v.as_str()) {
            self.secondary_effect = e.to_string();
        }
    }
}

/// Hopper (MC's `HopperBlockEntity`) — 5 slots + cooldown.
#[derive(Clone)]
pub struct HopperBlockEntity {
    pub items: Vec<ItemStack>,
    /// MC's `cooldownTime`: ticks until next transfer.
    pub cooldown: i32,
    /// MC's `tickedGameTime` for transfer ordering.
    pub ticked_game_time: u64,
}

impl HopperBlockEntity {
    pub const SIZE: usize = 5;
    /// MC's `TRANSFER_COOLDOWN = 8`.
    pub const TRANSFER_COOLDOWN: i32 = 8;

    pub fn new() -> Self {
        Self { items: vec![ItemStack::empty(); Self::SIZE], cooldown: 0, ticked_game_time: 0 }
    }

    pub fn is_on_cooldown(&self) -> bool {
        self.cooldown > 0
    }

    /// MC's `HopperBlockEntity.ejectItems`/`suckInItems` need neighbor
    /// container access — implemented by the world layer; this ticks cooldown.
    pub fn tick_cooldown(&mut self) {
        if self.cooldown > 0 {
            self.cooldown -= 1;
        }
        self.ticked_game_time += 1;
    }
}

impl Default for HopperBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for HopperBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Hopper
    }
    fn tick(&mut self) {
        self.tick_cooldown();
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "hopper",
            "items": items_to_json(&self.items),
            "TransferCooldown": self.cooldown,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(items) = value.get("items") {
            items_from_json(items, &mut self.items);
        }
        self.cooldown =
            value.get("TransferCooldown").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    }
}

/// Jukebox (MC's `JukeboxBlockEntity`).
#[derive(Clone)]
pub struct JukeboxBlockEntity {
    pub disc: ItemStack,
    /// Ticks the current song has played (MC's `songPlayer`).
    pub play_ticks: u64,
}

impl JukeboxBlockEntity {
    pub fn new() -> Self {
        Self { disc: ItemStack::empty(), play_ticks: 0 }
    }

    pub fn is_playing(&self) -> bool {
        !self.disc.is_empty() && self.play_ticks > 0
    }
}

impl Default for JukeboxBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for JukeboxBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Jukebox
    }
    fn tick(&mut self) {
        if self.is_playing() {
            self.play_ticks += 1;
        }
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "jukebox",
            "RecordItem": serde_json::to_value(&self.disc).unwrap(),
            "IsPlaying": self.is_playing(),
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(item) = value.get("RecordItem") {
            if let Ok(stack) = serde_json::from_value::<ItemStack>(item.clone()) {
                self.disc = stack;
            }
        }
    }
}

/// Lectern (MC's `LecternBlockEntity`).
#[derive(Clone)]
pub struct LecternBlockEntity {
    pub book: ItemStack,
    /// Current page index (MC's `page`).
    pub page: i32,
    pub total_pages: i32,
}

impl LecternBlockEntity {
    pub fn new() -> Self {
        Self { book: ItemStack::empty(), page: 0, total_pages: 0 }
    }

    pub fn has_book(&self) -> bool {
        // MC `LecternBlockEntity.hasBook`: WRITABLE or WRITTEN content present.
        use crate::component::ComponentType;
        self.book.components.get(ComponentType::WritableBookContent).is_some()
            || self.book.components.get(ComponentType::WrittenBookContent).is_some()
    }

    /// MC `LecternBlockEntity.getRedstoneSignal`:
    /// `floor((pageCount > 1 ? page / (pageCount - 1) : 1.0) * 14) + (hasBook ? 1 : 0)`.
    /// A single-page (or empty) lectern with a book reads a full 15.
    pub fn comparator_signal(&self) -> u8 {
        let f = if self.total_pages > 1 {
            self.page as f32 / (self.total_pages - 1) as f32
        } else {
            1.0
        };
        ((f * 14.0).floor() + if self.has_book() { 1.0 } else { 0.0 }).clamp(0.0, 15.0) as u8
    }
}

impl Default for LecternBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for LecternBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Lectern
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "lectern",
            "Book": serde_json::to_value(&self.book).unwrap(),
            "Page": self.page,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(item) = value.get("Book") {
            if let Ok(stack) = serde_json::from_value::<ItemStack>(item.clone()) {
                self.book = stack;
            }
        }
        self.page = value.get("Page").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    }
}

/// Campfire (MC's `CampfireBlockEntity`) — 4 cooking slots, each with its own
/// progress and total time (from the campfire recipe, vanilla default 600).
#[derive(Clone)]
pub struct CampfireBlockEntity {
    pub items: Vec<ItemStack>,
    /// Cooking progress per slot (MC's `cookingProgress`).
    pub cooking_progress: [i32; 4],
    /// Total cook time per slot (MC's `cookingTime`).
    pub cooking_time: [i32; 4],
}

impl CampfireBlockEntity {
    pub const SIZE: usize = 4;
    /// MC's `BURN_COOL_SPEED = 2`.
    pub const BURN_COOL_SPEED: i32 = 2;
    /// Vanilla default campfire `cookingTime`: 30 seconds = 600 ticks.
    pub const COOK_TIME: i32 = 600;

    pub fn new() -> Self {
        Self {
            items: vec![ItemStack::empty(); Self::SIZE],
            cooking_progress: [0; 4],
            cooking_time: [0; 4],
        }
    }

    /// MC's `CampfireBlockEntity.placeFood`: fills the first empty slot.
    /// `recipe_time` is the campfire recipe's `cookingTime` (`None` = no
    /// recipe → MC refuses to place).
    pub fn place_food(&mut self, stack: ItemStack, recipe_time: Option<i32>) -> bool {
        let Some(time) = recipe_time else { return false };
        for i in 0..Self::SIZE {
            if self.items[i].is_empty() {
                self.cooking_time[i] = time;
                self.cooking_progress[i] = 0;
                self.items[i] = stack;
                return true;
            }
        }
        false
    }

    /// MC's `CampfireBlockEntity.cookTick`: advance each occupied slot by one
    /// tick. Finished items are returned as `(slot, stack)` pairs — MC drops
    /// them beside the campfire (`Containers.dropItemStack`) and clears the
    /// slot; the drop is the world layer's job. `results[i]` is the campfire
    /// recipe output for slot i; MC falls back to the item itself when the
    /// recipe vanished.
    pub fn cook_tick(&mut self, results: &[Option<ItemStack>; 4]) -> Vec<(usize, ItemStack)> {
        let mut cooked = Vec::new();
        for i in 0..Self::SIZE {
            if self.items[i].is_empty() {
                continue;
            }
            self.cooking_progress[i] += 1;
            if self.cooking_progress[i] >= self.cooking_time[i] {
                let out = results[i].clone().unwrap_or_else(|| self.items[i].clone());
                cooked.push((i, out));
                self.items[i] = ItemStack::empty();
                self.cooking_progress[i] = 0;
                // MC leaves `cookingTime[i]` as-is; it is rewritten on the
                // next `placeFood`.
            }
        }
        cooked
    }

    /// MC's `CampfireBlockEntity.cooldownTick` (extinguished campfire):
    /// progress decreases by 2 per tick, clamped to [0, cookingTime].
    pub fn cooldown_tick(&mut self) {
        for i in 0..Self::SIZE {
            if self.cooking_progress[i] > 0 {
                self.cooking_progress[i] =
                    (self.cooking_progress[i] - Self::BURN_COOL_SPEED).clamp(0, self.cooking_time[i]);
            }
        }
    }
}

impl Default for CampfireBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for CampfireBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Campfire
    }
    fn to_json(&self) -> serde_json::Value {
        // MC key naming: "CookingTimes" stores the *progress* array and
        // "CookingTotalTimes" the totals (see MC saveAdditional).
        serde_json::json!({
            "id": "campfire",
            "Items": items_to_json(&self.items),
            "CookingTimes": self.cooking_progress,
            "CookingTotalTimes": self.cooking_time,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(items) = value.get("Items") {
            items_from_json(items, &mut self.items);
        }
        if let Some(prog) = value.get("CookingTimes").and_then(|v| v.as_array()) {
            for (i, p) in prog.iter().take(4).enumerate() {
                self.cooking_progress[i] = p.as_i64().unwrap_or(0) as i32;
            }
        }
        if let Some(times) = value.get("CookingTotalTimes").and_then(|v| v.as_array()) {
            for (i, t) in times.iter().take(4).enumerate() {
                self.cooking_time[i] = t.as_i64().unwrap_or(0) as i32;
            }
        }
    }
}

/// Beehive (MC's `BeehiveBlockEntity`) — stores bees + honey level.
#[derive(Clone)]
pub struct BeehiveBlockEntity {
    /// Occupant bees: each has min occupation ticks + ticks stayed.
    pub bees: Vec<BeeOccupant>,
    /// Honey level 0-5 (mirrors block state but saved here for drops).
    pub honey_level: i32,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct BeeOccupant {
    /// MC's `minOccupationTicks` (600-2400 depending on flower).
    pub min_ticks: i32,
    pub ticks_in_hive: i32,
}

impl BeehiveBlockEntity {
    /// MC's `MAX_OCCUPANTS = 3`.
    pub const MAX_OCCUPANTS: usize = 3;
    pub const MAX_HONEY: i32 = 5;

    pub fn new() -> Self {
        Self { bees: Vec::new(), honey_level: 0 }
    }

    pub fn is_full(&self) -> bool {
        self.bees.len() >= Self::MAX_OCCUPANTS
    }

    /// MC's `BeehiveBlockEntity.tick`: bees exit after min ticks when it's
    /// day and the hive exit is clear (checked by caller).
    pub fn tick_occupants(&mut self, can_release: bool) -> usize {
        let mut released = 0;
        if can_release {
            self.bees.retain(|bee| {
                if bee.ticks_in_hive >= bee.min_ticks {
                    released += 1;
                    false
                } else {
                    true
                }
            });
        }
        for bee in &mut self.bees {
            bee.ticks_in_hive += 1;
        }
        released
    }
}

impl Default for BeehiveBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for BeehiveBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Beehive
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "beehive",
            "bees": serde_json::to_value(&self.bees).unwrap(),
            "honey_level": self.honey_level,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(bees) = value.get("bees") {
            if let Ok(list) = serde_json::from_value::<Vec<BeeOccupant>>(bees.clone()) {
                self.bees = list;
            }
        }
        self.honey_level =
            value.get("honey_level").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    }
}

// ---------------------------------------------------------------------------
// Sculk family
// ---------------------------------------------------------------------------

/// Sculk sensor (MC's `SculkSensorBlockEntity`) — vibration listener.
#[derive(Clone, Default)]
pub struct SculkSensorBlockEntity {
    /// MC's `VibrationListener.lastVibrationFrequency` (0-15).
    pub last_vibration_frequency: i32,
    /// Cooldown ticks remaining.
    pub cooldown: i32,
}

impl SculkSensorBlockEntity {
    /// MC's sensor cooldown after detection = 40 ticks... `getCooldownDelay = 40`.
    pub const COOLDOWN: i32 = 40;

    pub fn trigger(&mut self, frequency: i32) {
        self.last_vibration_frequency = frequency;
        self.cooldown = Self::COOLDOWN;
    }
}

impl BlockEntityData for SculkSensorBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::SculkSensor
    }
    fn tick(&mut self) {
        if self.cooldown > 0 {
            self.cooldown -= 1;
            if self.cooldown == 0 {
                self.last_vibration_frequency = 0;
            }
        }
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "sculk_sensor",
            "last_vibration_frequency": self.last_vibration_frequency,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.last_vibration_frequency = value
            .get("last_vibration_frequency")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
    }
}

/// Calibrated sculk sensor — sensor + input direction handled by block state.
pub type CalibratedSculkSensorBlockEntity = SculkSensorBlockEntity;

/// Sculk catalyst (MC's `SculkCatalystBlockEntity`) — bloom charge.
#[derive(Clone, Default)]
pub struct SculkCatalystBlockEntity {
    /// Charge accumulated from mob deaths (MC's `SculkCatalystListener.charge`).
    pub charge: i32,
}

impl BlockEntityData for SculkCatalystBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::SculkCatalyst
    }
    fn tick(&mut self) {
        // MC: charge decays as it spreads sculk; world layer drives spreading.
        if self.charge > 0 {
            self.charge -= 1;
        }
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "id": "sculk_catalyst", "charge": self.charge })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.charge = value.get("charge").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    }
}

/// Sculk shrieker (MC's `SculkShriekerBlockEntity`) — warning level for warden.
#[derive(Clone, Default)]
pub struct SculkShriekerBlockEntity {
    /// Warnings given to players (resets after 90s, capped at 4 → warden).
    pub warning_level: i32,
    pub cooldown: i32,
}

impl SculkShriekerBlockEntity {
    /// MC's `WARNING_DECREMENT = 90 * 20` ticks between shrieks to reset.
    pub const WARNING_RESET_TICKS: i32 = 1800;

    pub fn shriek(&mut self) -> i32 {
        self.warning_level += 1;
        self.warning_level
    }
}

impl BlockEntityData for SculkShriekerBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::SculkShrieker
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "id": "sculk_shrieker", "warning_level": self.warning_level })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.warning_level =
            value.get("warning_level").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    }
}

// ---------------------------------------------------------------------------
// Trial chambers: TrialSpawner / Vault / CreakingHeart
// ---------------------------------------------------------------------------

/// Trial spawner (MC's `TrialSpawnerBlockEntity` + `TrialSpawnerData`).
#[derive(Clone)]
pub struct TrialSpawnerBlockEntity {
    /// MC's TrialSpawnerState: Inactive(0), Active(1), Cooldown(2).
    pub state: i32,
    pub active_mob_count: i32,
    /// Ticks in current state.
    pub ticks: u64,
    /// Entity type being spawned.
    pub entity_type_id: String,
    /// Normal vs ominous trial.
    pub ominous: bool,
}

impl TrialSpawnerBlockEntity {
    /// MC's `NO_PLAYER_RADIUS = 16`.
    pub const PLAYER_RADIUS: i32 = 16;

    pub fn new() -> Self {
        Self {
            state: 0,
            active_mob_count: 0,
            ticks: 0,
            entity_type_id: "minecraft:zombie".to_string(),
            ominous: false,
        }
    }

    /// MC's max concurrent mobs: `min(2 + nearbyPlayers / 2, 6)`.
    pub fn max_nearby_mobs(&self, nearby_players: i32) -> i32 {
        (2 + nearby_players / 2).min(6)
    }
}

impl Default for TrialSpawnerBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for TrialSpawnerBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::TrialSpawner
    }
    fn tick(&mut self) {
        self.ticks += 1;
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "trial_spawner",
            "current_state": self.state,
            "entity": self.entity_type_id,
            "ominous": self.ominous,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.state = value.get("current_state").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        if let Some(e) = value.get("entity").and_then(|v| v.as_str()) {
            self.entity_type_id = e.to_string();
        }
        self.ominous = value.get("ominous").and_then(|v| v.as_bool()).unwrap_or(false);
    }
}

/// Vault (MC's `VaultBlockEntity` + `VaultData`).
#[derive(Clone)]
pub struct VaultBlockEntity {
    /// MC's VaultState: Inactive(0), Unlocking(1), UnlockingOminous(2),
    /// Active(3), ActiveOminous(4), Ejecting(5), EjectingOminous(6).
    pub state: i32,
    /// Looted player UUIDs (MC's `playersDetection`).
    pub looted_players: Vec<String>,
    pub ticks: u64,
}

impl VaultBlockEntity {
    /// MC's `NO_PLAYER_RADIUS = 32`.
    pub const PLAYER_RADIUS: i32 = 32;
    /// MC's eject duration ticks.
    pub const EJECT_DURATION: u64 = 40;

    pub fn new() -> Self {
        Self { state: 0, looted_players: Vec::new(), ticks: 0 }
    }
}

impl Default for VaultBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for VaultBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Vault
    }
    fn tick(&mut self) {
        self.ticks += 1;
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "vault",
            "current_state": self.state,
            "players": self.looted_players,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.state = value.get("current_state").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        if let Some(players) = value.get("players").and_then(|v| v.as_array()) {
            self.looted_players =
                players.iter().filter_map(|p| p.as_str().map(|s| s.to_string())).collect();
        }
    }
}

/// Creaking heart (MC's `CreakingHeartBlockEntity`).
#[derive(Clone, Default)]
pub struct CreakingHeartBlockEntity {
    /// Ticks the heart has been active with a linked creaking.
    pub active_ticks: u64,
    /// Health absorbed by the heart (MC's creaking transfers damage).
    pub health: f32,
}

impl BlockEntityData for CreakingHeartBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::CreakingHeart
    }
    fn tick(&mut self) {
        self.active_ticks += 1;
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "id": "creaking_heart", "health": self.health })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.health = value.get("health").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    }
}

// ---------------------------------------------------------------------------
// Misc: Conduit / BrushableBlock / StructureBlock / Jigsaw / EndGateway
// ---------------------------------------------------------------------------

/// Conduit (MC's `ConduitBlockEntity`).
#[derive(Clone, Default)]
pub struct ConduitBlockEntity {
    /// Active effect ring blocks (MC checks for prismarine frames).
    pub frame_blocks: i32,
    /// Target player UUID for conduit power.
    pub target_player: Option<String>,
    pub tick_count: u64,
}

impl ConduitBlockEntity {
    /// MC's conduit effect radius: `16 * (frame / 7)` blocks.
    pub fn effect_radius(&self) -> i32 {
        16 * (self.frame_blocks / 7)
    }
}

impl BlockEntityData for ConduitBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Conduit
    }
    fn tick(&mut self) {
        self.tick_count += 1;
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "id": "conduit", "frame_blocks": self.frame_blocks })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.frame_blocks =
            value.get("frame_blocks").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    }
}

/// Suspicious sand/gravel (MC's `BrushableBlockEntity`).
#[derive(Clone, Default)]
pub struct BrushableBlockEntity {
    /// Brushing progress 0..10 (10 = fully brushed → block breaks).
    pub brush_progress: i32,
    /// Hidden loot item.
    pub item: ItemStack,
    /// Loot table used (for server-side generation).
    pub loot_table: String,
}

impl BlockEntityData for BrushableBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::BrushableBlock
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "brushable_block",
            "progress": self.brush_progress,
            "item": serde_json::to_value(&self.item).unwrap(),
            "LootTable": self.loot_table,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.brush_progress =
            value.get("progress").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        if let Some(item) = value.get("item") {
            if let Ok(stack) = serde_json::from_value::<ItemStack>(item.clone()) {
                self.item = stack;
            }
        }
        if let Some(t) = value.get("LootTable").and_then(|v| v.as_str()) {
            self.loot_table = t.to_string();
        }
    }
}

/// Structure block (MC's `StructureBlockEntity`).
#[derive(Clone)]
pub struct StructureBlockEntity {
    /// MC's StructureMode: SAVE(0), LOAD(1), CORNER(2), DATA(3).
    pub mode: i32,
    pub structure_name: String,
    pub author: String,
    pub offset: [i32; 3],
    pub size: [i32; 3],
    /// MIRROR: 0=none, 1=left_right, 2=front_back.
    pub mirror: i32,
    /// ROTATION: 0=none, 1=cw90, 2=cw180, 3=ccw90.
    pub rotation: i32,
    pub metadata: String,
    pub integrity: f32,
    pub seed: u64,
    pub ignore_entities: bool,
    pub show_air: bool,
    pub show_bounding_box: bool,
}

impl StructureBlockEntity {
    pub fn new() -> Self {
        Self {
            mode: 3,
            structure_name: String::new(),
            author: String::new(),
            offset: [0; 3],
            size: [0; 3],
            mirror: 0,
            rotation: 0,
            metadata: String::new(),
            integrity: 1.0,
            seed: 0,
            ignore_entities: false,
            show_air: false,
            show_bounding_box: true,
        }
    }
}

impl Default for StructureBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for StructureBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::StructureBlock
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "structure_block",
            "mode": self.mode,
            "name": self.structure_name,
            "author": self.author,
            "posX": self.offset[0], "posY": self.offset[1], "posZ": self.offset[2],
            "sizeX": self.size[0], "sizeY": self.size[1], "sizeZ": self.size[2],
            "mirror": self.mirror,
            "rotation": self.rotation,
            "metadata": self.metadata,
            "integrity": self.integrity,
            "seed": self.seed,
            "ignoreEntities": self.ignore_entities,
            "showair": self.show_air,
            "showboundingbox": self.show_bounding_box,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.mode = value.get("mode").and_then(|v| v.as_i64()).unwrap_or(3) as i32;
        if let Some(n) = value.get("name").and_then(|v| v.as_str()) {
            self.structure_name = n.to_string();
        }
        self.offset = [
            value.get("posX").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            value.get("posY").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            value.get("posZ").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        ];
        self.size = [
            value.get("sizeX").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            value.get("sizeY").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            value.get("sizeZ").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        ];
        self.integrity = value.get("integrity").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
        self.seed = value.get("seed").and_then(|v| v.as_u64()).unwrap_or(0);
    }
}

/// Jigsaw block (MC's `JigsawBlockEntity`).
#[derive(Clone, Default)]
pub struct JigsawBlockEntity {
    pub name: String,
    pub target: String,
    pub pool: String,
    pub final_state: String,
    /// MC's JointType: 0=rollable, 1=aligned.
    pub joint: i32,
}

impl BlockEntityData for JigsawBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Jigsaw
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "jigsaw",
            "name": self.name,
            "target": self.target,
            "pool": self.pool,
            "final_state": self.final_state,
            "joint": self.joint,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        for (field, slot) in [
            ("name", &mut self.name),
            ("target", &mut self.target),
            ("pool", &mut self.pool),
            ("final_state", &mut self.final_state),
        ] {
            if let Some(v) = value.get(field).and_then(|v| v.as_str()) {
                *slot = v.to_string();
            }
        }
        self.joint = value.get("joint").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    }
}

/// End gateway (MC's `TheEndGatewayBlockEntity`).
#[derive(Clone, Default)]
pub struct EndGatewayBlockEntity {
    pub age: u64,
    /// Teleport target (MC's `exitPortal`).
    pub exit: [i32; 3],
    pub exact_teleport: bool,
    /// MC's `teleportCooldown` (transient — not serialized by MC).
    pub teleport_cooldown: i32,
}

impl EndGatewayBlockEntity {
    /// MC's `isSpawning`: beam spawn animation runs for the first 200 ticks.
    pub fn is_spawning(&self) -> bool {
        self.age < 200
    }

    pub fn is_cooling_down(&self) -> bool {
        self.teleport_cooldown > 0
    }

    /// MC's `triggerCooldown`: `teleportCooldown = 40`.
    pub fn trigger_cooldown(&mut self) {
        self.teleport_cooldown = 40;
    }
}

impl BlockEntityData for EndGatewayBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::EndGateway
    }
    fn tick(&mut self) {
        // MC's `TheEndGatewayBlockEntity.portalTick`.
        let was_cooling = self.is_cooling_down();
        self.age += 1;
        if was_cooling {
            self.teleport_cooldown -= 1;
        } else if self.age % 2400 == 0 {
            self.trigger_cooldown();
        }
        // MC: teleporting entities and beam rendering are world/render layer.
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "end_gateway",
            "Age": self.age,
            "ExitPortal": { "x": self.exit[0], "y": self.exit[1], "z": self.exit[2] },
            "ExactTeleport": self.exact_teleport,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.age = value.get("Age").and_then(|v| v.as_u64()).unwrap_or(0);
        if let Some(exit) = value.get("ExitPortal") {
            self.exit = [
                exit.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                exit.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                exit.get("z").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            ];
        }
        self.exact_teleport =
            value.get("ExactTeleport").and_then(|v| v.as_bool()).unwrap_or(false);
    }
}

// ---------------------------------------------------------------------------
// Crafter / Shelf / CopperGolemStatue (MC 1.21.11 additions)
// ---------------------------------------------------------------------------

/// Crafter (MC's `CrafterBlockEntity`) — 3x3 crafting grid with per-slot
/// enable/disable, a `triggered` flag, and the `crafting_ticks_remaining`
/// countdown.
///
/// Deferred: the actual craft (`CrafterBlock.craft` — needs the crafting
/// pipeline + item ejection into the world). Slot states, trigger state,
/// redstone signal, the countdown tick, and persistence are replicated 1:1.
#[derive(Clone)]
pub struct CrafterBlockEntity {
    pub items: Vec<ItemStack>,
    /// MC's `craftingTicksRemaining`: > 0 while the CRAFTING state is on.
    pub crafting_ticks_remaining: i32,
    /// MC's containerData slot states: true = `SLOT_DISABLED` (1).
    pub slot_disabled: [bool; 9],
    /// MC's containerData index 9 (`triggered`).
    pub triggered: bool,
}

impl CrafterBlockEntity {
    pub const SIZE: usize = 9;

    pub fn new() -> Self {
        Self {
            items: vec![ItemStack::empty(); Self::SIZE],
            crafting_ticks_remaining: 0,
            slot_disabled: [false; 9],
            triggered: false,
        }
    }

    /// MC's `setSlotState(slot, enabled)` — only empty slots can toggle.
    pub fn set_slot_state(&mut self, slot: usize, enabled: bool) {
        if slot < 9 && self.items[slot].is_empty() {
            self.slot_disabled[slot] = !enabled;
        }
    }

    pub fn is_slot_disabled(&self, slot: usize) -> bool {
        slot < 9 && self.slot_disabled[slot]
    }

    pub fn set_triggered(&mut self, triggered: bool) {
        self.triggered = triggered;
    }

    pub fn is_triggered(&self) -> bool {
        self.triggered
    }

    /// MC's `getRedstoneSignal`: one per non-empty or disabled slot.
    pub fn redstone_signal(&self) -> i32 {
        (0..9).filter(|&i| !self.items[i].is_empty() || self.is_slot_disabled(i)).count() as i32
    }

    /// MC's `CrafterBlockEntity.canPlaceItem` including `smallerStackExist`
    /// (hopper insertion prefers consolidating into smaller stacks first).
    /// Note: MC genuinely ignores the incoming stack here — only the existing
    /// slot contents are checked.
    pub fn can_place_item(&self, slot: usize, _stack: &ItemStack) -> bool {
        if slot >= 9 || self.is_slot_disabled(slot) {
            return false;
        }
        let existing = &self.items[slot];
        if existing.count >= existing.max_stack_size() {
            return false;
        }
        if existing.is_empty() {
            return true;
        }
        // MC's `smallerStackExist(existing.count, existing, slot)`.
        for k in slot + 1..9 {
            if self.is_slot_disabled(k) {
                continue;
            }
            let other = &self.items[k];
            if other.is_empty()
                || (other.count < existing.count && other.item == existing.item)
            {
                return false;
            }
        }
        true
    }

    /// MC's `CrafterBlockEntity.serverTick`: counts down; when it hits zero
    /// the world layer must clear the CRAFTING block state (returns true).
    pub fn server_tick(&mut self) -> bool {
        let t = self.crafting_ticks_remaining - 1;
        if t >= 0 {
            self.crafting_ticks_remaining = t;
            return t == 0;
        }
        false
    }
}

impl Default for CrafterBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for CrafterBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Crafter
    }
    fn tick(&mut self) {
        // CRAFTING block-state clear needs world access (deferred to the
        // world layer calling `server_tick` directly).
        self.server_tick();
    }
    fn to_json(&self) -> serde_json::Value {
        let disabled: Vec<i32> =
            (0..9).filter(|&i| self.slot_disabled[i]).map(|i| i as i32).collect();
        serde_json::json!({
            "id": "crafter",
            "Items": items_to_json(&self.items),
            "crafting_ticks_remaining": self.crafting_ticks_remaining,
            "disabled_slots": disabled,
            "triggered": if self.triggered { 1 } else { 0 },
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(items) = value.get("Items") {
            items_from_json(items, &mut self.items);
        }
        self.crafting_ticks_remaining = value
            .get("crafting_ticks_remaining")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
        self.slot_disabled = [false; 9];
        if let Some(arr) = value.get("disabled_slots").and_then(|v| v.as_array()) {
            for slot in arr.iter().filter_map(|v| v.as_i64()) {
                // MC: only empty slots load back as disabled.
                if (0..9).contains(&(slot as usize)) && self.items[slot as usize].is_empty() {
                    self.slot_disabled[slot as usize] = true;
                }
            }
        }
        self.triggered =
            value.get("triggered").and_then(|v| v.as_i64()).unwrap_or(0) != 0;
    }
}

/// Shelf (MC's `ShelfBlockEntity`, 1.21.11) — 3 display slots, no ticking.
#[derive(Clone)]
pub struct ShelfBlockEntity {
    pub items: Vec<ItemStack>,
    /// MC's `align_items_to_bottom`.
    pub align_items_to_bottom: bool,
}

impl ShelfBlockEntity {
    /// MC's `MAX_ITEMS = 3`.
    pub const MAX_ITEMS: usize = 3;

    pub fn new() -> Self {
        Self { items: vec![ItemStack::empty(); Self::MAX_ITEMS], align_items_to_bottom: false }
    }

    /// MC's `swapItemNoUpdate`.
    pub fn swap_item_no_update(&mut self, slot: usize, stack: ItemStack) -> ItemStack {
        let old = self.items[slot].clone();
        self.items[slot] = stack;
        old
    }
}

impl Default for ShelfBlockEntity {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEntityData for ShelfBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::Shelf
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "shelf",
            "Items": items_to_json(&self.items),
            "align_items_to_bottom": self.align_items_to_bottom,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        if let Some(items) = value.get("Items") {
            items_from_json(items, &mut self.items);
        }
        self.align_items_to_bottom = value
            .get("align_items_to_bottom")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    }
}

/// Copper golem statue (MC's `CopperGolemStatueBlockEntity`, 1.21.11).
///
/// The BE itself only persists the golem's custom name (MC stores it as the
/// `CUSTOM_NAME` data component). Reviving the golem (`removeStatue`) needs
/// the entity system — deferred. No server tick in MC.
#[derive(Clone, Default)]
pub struct CopperGolemStatueBlockEntity {
    /// MC's `DataComponents.CUSTOM_NAME` carried from the petrified golem.
    pub custom_name: Option<String>,
}

impl BlockEntityData for CopperGolemStatueBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        BlockEntityType::CopperGolemStatue
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": "copper_golem_statue",
            "custom_name": self.custom_name,
        })
    }
    fn from_json(&mut self, value: &serde_json::Value) {
        self.custom_name =
            value.get("custom_name").and_then(|v| v.as_str()).map(|s| s.to_string());
    }
}

/// Marker for data-less block entities (end portal, enchanting table, day
/// light detector, bell...).
#[derive(Clone)]
pub struct EmptyBlockEntity {
    pub entity_type: BlockEntityType,
}

impl EmptyBlockEntity {
    pub fn new(entity_type: BlockEntityType) -> Self {
        Self { entity_type }
    }
}

impl BlockEntityData for EmptyBlockEntity {
    block_entity_any!();
    fn entity_type(&self) -> BlockEntityType {
        self.entity_type
    }
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "id": format!("{:?}", self.entity_type) })
    }
    fn from_json(&mut self, _value: &serde_json::Value) {}
}

/// Create the default block entity for a given type (MC's
/// `BlockEntityType.create`).
pub fn create_block_entity(entity_type: BlockEntityType) -> Box<dyn BlockEntityData> {
    match entity_type {
        BlockEntityType::Furnace => Box::new(crate::furnace::FurnaceBlockEntity::furnace()),
        BlockEntityType::Smoker => Box::new(crate::furnace::FurnaceBlockEntity::smoker()),
        BlockEntityType::BlastFurnace => {
            Box::new(crate::furnace::FurnaceBlockEntity::blast_furnace())
        }
        BlockEntityType::Chest => Box::new(ChestBlockEntity::chest()),
        BlockEntityType::TrappedChest => Box::new(ChestBlockEntity::trapped_chest()),
        BlockEntityType::Barrel => Box::new(ChestBlockEntity::barrel()),
        BlockEntityType::ShulkerBox => Box::new(ChestBlockEntity::shulker_box()),
        BlockEntityType::EnderChest => Box::new(EnderChestBlockEntity),
        BlockEntityType::Dispenser => Box::new(DispenserBlockEntity::new(BlockEntityType::Dispenser)),
        BlockEntityType::Dropper => Box::new(DispenserBlockEntity::new(BlockEntityType::Dropper)),
        BlockEntityType::ChiseledBookshelf => Box::new(ChiseledBookshelfBlockEntity::new()),
        BlockEntityType::DecoratedPot => Box::new(DecoratedPotBlockEntity::default()),
        BlockEntityType::BrewingStand => Box::new(BrewingStandBlockEntity::new()),
        BlockEntityType::Sign => Box::new(SignBlockEntity::new(false)),
        BlockEntityType::HangingSign => Box::new(SignBlockEntity::new(true)),
        BlockEntityType::Banner => Box::new(BannerBlockEntity::new()),
        BlockEntityType::Skull => Box::new(SkullBlockEntity::default()),
        BlockEntityType::Bed => Box::new(BedBlockEntity::default()),
        BlockEntityType::MobSpawner => Box::new(SpawnerBlockEntity::new()),
        BlockEntityType::Comparator => Box::new(ComparatorBlockEntity::default()),
        BlockEntityType::CommandBlock => Box::new(CommandBlockEntity::new()),
        BlockEntityType::Beacon => Box::new(BeaconBlockEntity::new()),
        BlockEntityType::Hopper => Box::new(HopperBlockEntity::new()),
        BlockEntityType::Jukebox => Box::new(JukeboxBlockEntity::new()),
        BlockEntityType::Lectern => Box::new(LecternBlockEntity::new()),
        BlockEntityType::Campfire => Box::new(CampfireBlockEntity::new()),
        BlockEntityType::Beehive => Box::new(BeehiveBlockEntity::new()),
        BlockEntityType::SculkSensor | BlockEntityType::CalibratedSculkSensor => {
            Box::new(SculkSensorBlockEntity::default())
        }
        BlockEntityType::SculkCatalyst => Box::new(SculkCatalystBlockEntity::default()),
        BlockEntityType::SculkShrieker => Box::new(SculkShriekerBlockEntity::default()),
        BlockEntityType::TrialSpawner => Box::new(TrialSpawnerBlockEntity::new()),
        BlockEntityType::Vault => Box::new(VaultBlockEntity::new()),
        BlockEntityType::CreakingHeart => Box::new(CreakingHeartBlockEntity::default()),
        BlockEntityType::Conduit => Box::new(ConduitBlockEntity::default()),
        BlockEntityType::BrushableBlock => Box::new(BrushableBlockEntity::default()),
        BlockEntityType::StructureBlock => Box::new(StructureBlockEntity::new()),
        BlockEntityType::Jigsaw => Box::new(JigsawBlockEntity::default()),
        BlockEntityType::EndGateway => Box::new(EndGatewayBlockEntity::default()),
        BlockEntityType::Crafter => Box::new(CrafterBlockEntity::new()),
        BlockEntityType::Shelf => Box::new(ShelfBlockEntity::new()),
        BlockEntityType::CopperGolemStatue => Box::new(CopperGolemStatueBlockEntity::default()),
        other => Box::new(EmptyBlockEntity::new(other)),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_insert_get_remove() {
        let mut store = BlockEntityStore::new();
        let pos = [0, 64, 0];
        store.insert(pos, Box::new(ChestBlockEntity::chest()));
        assert!(store.contains(pos));
        assert_eq!(store.len(), 1);

        let chest = store.get_as::<ChestBlockEntity>(pos).unwrap();
        assert_eq!(chest.items.len(), 27);

        assert!(store.remove(pos).is_some());
        assert!(store.is_empty());
    }

    #[test]
    fn typed_mutation() {
        let mut store = BlockEntityStore::new();
        let pos = [1, 2, 3];
        store.insert(pos, Box::new(HopperBlockEntity::new()));
        let hopper = store.get_as_mut::<HopperBlockEntity>(pos).unwrap();
        hopper.items[0] = ItemStack::new(crate::item::ItemId::new("minecraft:stone"), 32);
        assert_eq!(
            store.get_as::<HopperBlockEntity>(pos).unwrap().items[0].count,
            32
        );
    }

    #[test]
    fn tick_all_advances_ticking_entities() {
        let mut store = BlockEntityStore::new();
        store.insert([0, 0, 0], Box::new(HopperBlockEntity::new()));
        store.insert([1, 0, 0], Box::new(ChestBlockEntity::chest())); // non-ticking
        store.tick_all();
        let hopper = store.get_as::<HopperBlockEntity>([0, 0, 0]).unwrap();
        assert_eq!(hopper.ticked_game_time, 1);
    }

    #[test]
    fn chest_roundtrip_json() {
        let mut chest = ChestBlockEntity::chest();
        chest.items[3] = ItemStack::new(crate::item::ItemId::new("minecraft:diamond"), 5);
        let json = chest.to_json();

        let mut loaded = ChestBlockEntity::chest();
        loaded.from_json(&json);
        assert_eq!(loaded.items[3].count, 5);
        assert!(loaded.items[0].is_empty());
    }

    #[test]
    fn store_serializes_positions() {
        let mut store = BlockEntityStore::new();
        store.insert([7, 8, 9], Box::new(ComparatorBlockEntity { output_signal: 12 }));
        let json = store.to_json();
        let arr = json.as_array().unwrap();
        assert_eq!(arr[0]["x"], 7);
        assert_eq!(arr[0]["y"], 8);
        assert_eq!(arr[0]["z"], 9);
        assert_eq!(arr[0]["OutputSignal"], 12);
    }

    #[test]
    fn brewing_stand_brew_cycle() {
        let mut stand = BrewingStandBlockEntity::new();
        stand.items[0] = ItemStack::new(crate::item::ItemId::new("minecraft:glass_bottle"), 1);
        stand.items[BrewingStandBlockEntity::SLOT_INGREDIENT] =
            ItemStack::new(crate::item::ItemId::new("minecraft:nether_wart"), 1);
        stand.items[BrewingStandBlockEntity::SLOT_FUEL] =
            ItemStack::new(crate::item::ItemId::new("minecraft:blaze_powder"), 1);

        let is_ingredient = |s: &ItemStack| s.item.0 == "minecraft:nether_wart";
        let has_mix = |_bottle: &ItemStack, ing: &ItemStack| ing.item.0 == "minecraft:nether_wart";
        let mix = |_ing: &ItemStack, bottle: &ItemStack| -> ItemStack {
            if bottle.is_empty() {
                ItemStack::empty()
            } else {
                ItemStack::new(crate::item::ItemId::new("minecraft:potion"), 1)
            }
        };

        // Tick 1: consume blaze powder (fuel=20), start brewing (brew_time=400,
        // fuel drops to 19).
        stand.server_tick(is_ingredient, has_mix, mix);
        assert_eq!(stand.fuel, BrewingStandBlockEntity::FUEL_USES - 1);
        assert_eq!(stand.brew_time, BrewingStandBlockEntity::BREW_TIME_TOTAL);
        assert!(stand.items[BrewingStandBlockEntity::SLOT_FUEL].is_empty());

        // Brew counts down.
        stand.server_tick(is_ingredient, has_mix, mix);
        assert_eq!(stand.brew_time, 399);

        // Ingredient removed mid-brew → brew resets (MC ingredient check).
        stand.items[BrewingStandBlockEntity::SLOT_INGREDIENT] = ItemStack::empty();
        stand.server_tick(is_ingredient, has_mix, mix);
        assert_eq!(stand.brew_time, 0);

        // Full brew to completion.
        stand.items[BrewingStandBlockEntity::SLOT_INGREDIENT] =
            ItemStack::new(crate::item::ItemId::new("minecraft:nether_wart"), 1);
        stand.server_tick(is_ingredient, has_mix, mix); // starts: brew_time=400
        for _ in 0..400 {
            stand.server_tick(is_ingredient, has_mix, mix);
        }
        assert_eq!(stand.brew_time, 0);
        assert_eq!(stand.items[0].item.0.as_str(), "minecraft:potion");
        // Ingredient consumed by doBrew.
        assert!(stand.items[BrewingStandBlockEntity::SLOT_INGREDIENT].is_empty());
    }

    #[test]
    fn campfire_cooks_and_drops() {
        let mut fire = CampfireBlockEntity::new();
        assert!(fire.place_food(
            ItemStack::new(crate::item::ItemId::new("minecraft:beef"), 1),
            Some(CampfireBlockEntity::COOK_TIME),
        ));
        assert_eq!(fire.cooking_time[0], 600);

        fire.cooking_progress[0] = CampfireBlockEntity::COOK_TIME - 1;
        let results = [
            Some(ItemStack::new(crate::item::ItemId::new("minecraft:cooked_beef"), 1)),
            None,
            None,
            None,
        ];
        let cooked = fire.cook_tick(&results);
        assert_eq!(cooked.len(), 1);
        assert_eq!(cooked[0].1.item.0.as_str(), "minecraft:cooked_beef");
        // MC drops the result and clears the slot.
        assert!(fire.items[0].is_empty());
    }

    #[test]
    fn campfire_cooldown() {
        let mut fire = CampfireBlockEntity::new();
        fire.cooking_time[0] = CampfireBlockEntity::COOK_TIME;
        fire.cooking_progress[0] = 5;
        fire.cooldown_tick();
        assert_eq!(fire.cooking_progress[0], 3);
        fire.cooking_progress[0] = 1;
        fire.cooldown_tick();
        assert_eq!(fire.cooking_progress[0], 0);
    }

    #[test]
    fn crafter_countdown_and_signal() {
        let mut crafter = CrafterBlockEntity::new();
        crafter.crafting_ticks_remaining = 2;
        crafter.items[0] = ItemStack::new(crate::item::ItemId::new("minecraft:stone"), 1);
        crafter.set_slot_state(4, false); // disable an empty slot
        assert_eq!(crafter.redstone_signal(), 2);

        assert!(!crafter.server_tick());
        assert_eq!(crafter.crafting_ticks_remaining, 1);
        assert!(crafter.server_tick(), "reaching 0 must signal CRAFTING clear");
        assert_eq!(crafter.crafting_ticks_remaining, 0);

        // Disabled slot refuses items.
        let stack = ItemStack::new(crate::item::ItemId::new("minecraft:dirt"), 1);
        assert!(!crafter.can_place_item(4, &stack));
        assert!(crafter.can_place_item(1, &stack));
    }

    #[test]
    fn ticking_membership_matches_mc() {
        // MC has no server tick for these:
        assert!(!BlockEntityType::Lectern.is_ticking());
        assert!(!BlockEntityType::SculkShrieker.is_ticking());
        // MC ticks these:
        assert!(BlockEntityType::EndGateway.is_ticking());
        assert!(BlockEntityType::Crafter.is_ticking());
        assert!(BlockEntityType::Furnace.is_ticking());
    }

    #[test]
    fn end_gateway_portal_tick() {
        let mut gateway = EndGatewayBlockEntity::default();
        gateway.age = 2399;
        gateway.tick();
        assert_eq!(gateway.age, 2400);
        assert_eq!(gateway.teleport_cooldown, 40, "cooldown triggers every 2400 ticks");
        gateway.tick();
        assert_eq!(gateway.teleport_cooldown, 39);
    }

    #[test]
    fn lectern_comparator_signal() {
        use crate::component::{ComponentType, ComponentValue, WritableBookContentComponent};
        let mut lectern = LecternBlockEntity::new();
        // Empty lectern: no book → 0.
        lectern.total_pages = 10;
        assert_eq!(lectern.comparator_signal(), 0);
        // With a writable book (MC hasBook → +1).
        lectern.book.components.set(
            ComponentType::WritableBookContent,
            ComponentValue::WritableBookContent(WritableBookContentComponent {
                pages: vec!["a".into()],
                filtered_pages: Vec::new(),
            }),
        );
        lectern.total_pages = 10;
        lectern.page = 0;
        assert_eq!(lectern.comparator_signal(), 1);
        lectern.page = 9;
        assert_eq!(lectern.comparator_signal(), 15);
        // Single-page book reads a full 15 at page 0.
        lectern.total_pages = 1;
        lectern.page = 0;
        assert_eq!(lectern.comparator_signal(), 15);
    }

    #[test]
    fn beacon_scaling() {
        let mut beacon = BeaconBlockEntity::new();
        beacon.levels = 4;
        assert_eq!(beacon.effect_range(), 50);
        assert_eq!(beacon.effect_duration_seconds(), 17);
    }

    #[test]
    fn beehive_releases_mature_bees() {
        let mut hive = BeehiveBlockEntity::new();
        hive.bees.push(BeeOccupant { min_ticks: 600, ticks_in_hive: 600 });
        hive.bees.push(BeeOccupant { min_ticks: 600, ticks_in_hive: 10 });
        let released = hive.tick_occupants(true);
        assert_eq!(released, 1);
        assert_eq!(hive.bees.len(), 1);
    }

    #[test]
    fn create_defaults_for_all_types() {
        let types = [
            BlockEntityType::Furnace,
            BlockEntityType::Chest,
            BlockEntityType::Sign,
            BlockEntityType::MobSpawner,
            BlockEntityType::Beacon,
            BlockEntityType::TrialSpawner,
            BlockEntityType::Vault,
            BlockEntityType::EndPortal,
        ];
        for t in types {
            let entity = create_block_entity(t);
            assert_eq!(entity.entity_type(), t);
        }
    }
}
