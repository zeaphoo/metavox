//! Item identifiers and stacks — maps to `net.minecraft.world.item.Item` / `ItemStack`.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::component::{
    ComponentBuilder, ComponentType, ComponentValue, DataComponentMap,
    Rarity, UseAnimation, ConsumeEffect, StatusEffectInstance,
};

/// Mob ids with a spawn egg in MC 1.21.11 (`Items.registerSpawnEgg` set);
/// item ids are `minecraft:<mob>_spawn_egg`.
pub const SPAWN_EGG_MOBS: &[&str] = &[
    "allay", "armadillo", "axolotl", "bat", "bee", "blaze", "bogged",
    "breeze", "camel", "camel_husk", "cat", "cave_spider", "chicken", "cod",
    "copper_golem", "cow", "creaking", "creeper", "dolphin", "donkey",
    "drowned", "elder_guardian", "ender_dragon", "enderman", "endermite",
    "evoker", "fox", "frog", "ghast", "glow_squid", "goat", "guardian",
    "happy_ghast", "hoglin", "horse", "husk", "iron_golem", "llama",
    "magma_cube", "mooshroom", "mule", "nautilus", "ocelot", "panda",
    "parched", "parrot", "phantom", "pig", "piglin", "piglin_brute",
    "pillager", "polar_bear", "pufferfish", "rabbit", "ravager", "salmon",
    "sheep", "shulker", "silverfish", "skeleton", "skeleton_horse", "slime",
    "sniffer", "snow_golem", "spider", "squid", "stray", "strider",
    "tadpole", "trader_llama", "tropical_fish", "turtle", "vex", "villager",
    "vindicator", "wandering_trader", "warden", "witch", "wither",
    "wither_skeleton", "wolf", "zoglin", "zombie", "zombie_horse",
    "zombie_nautilus", "zombie_villager", "zombified_piglin",
];

/// Unique identifier for an item type.
/// Uses the Minecraft namespaced ID format (e.g. "minecraft:stone").
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemId(pub String);

impl ItemId {
    pub fn new(id: &str) -> Self {
        ItemId(id.to_string())
    }

    /// The air/empty item.
    pub fn air() -> Self {
        ItemId("minecraft:air".to_string())
    }

    pub fn is_air(&self) -> bool {
        self.0 == "minecraft:air"
    }

    /// Extract the path part (e.g. "stone" from "minecraft:stone").
    pub fn path(&self) -> &str {
        self.0.split(':').nth(1).unwrap_or(&self.0)
    }
}

/// A stack of items with a count.
/// Maps to MC's `ItemStack`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemStack {
    pub item: ItemId,
    pub count: i32,
    #[serde(default)]
    pub damage: i32,
    /// Per-stack component overrides (MC DataComponentPatch).
    #[serde(default)]
    pub components: DataComponentMap,
}

impl ItemStack {
    /// Maximum stack size for most items.
    pub const MAX_STACK_SIZE: i32 = 64;

    pub fn new(item: ItemId, count: i32) -> Self {
        ItemStack { item, count, damage: 0, components: DataComponentMap::new() }
    }

    /// Create an empty stack.
    pub fn empty() -> Self {
        ItemStack {
            item: ItemId::air(),
            count: 0,
            damage: 0,
            components: DataComponentMap::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count <= 0 || self.item.is_air()
    }

    /// Maximum stack size: check component override first, then item default.
    pub fn max_stack_size(&self) -> i32 {
        if let Some(size) = self.components.max_stack_size() {
            return size;
        }
        Self::MAX_STACK_SIZE
    }

    /// Max damage from Durability component or legacy field.
    pub fn max_damage(&self) -> i32 {
        if let Some(dur) = self.components.durability() {
            return dur.max_durability;
        }
        if let Some(md) = self.components.max_damage() {
            return md;
        }
        0
    }

    /// Current damage: check Durability component first, then legacy field.
    pub fn component_damage(&self) -> i32 {
        if let Some(dur) = self.components.durability() {
            return dur.damage;
        }
        self.damage
    }

    /// Set damage on the Durability component (or legacy field).
    pub fn set_damage(&mut self, dmg: i32) {
        self.damage = dmg;
        if let Some(ComponentValue::Durability(dur)) = self.components.get(ComponentType::Durability) {
            let mut d = dur.clone();
            d.damage = dmg;
            self.components.set(ComponentType::Durability, ComponentValue::Durability(d));
        }
    }

    /// Whether this stack can stack together with `other` — MC
    /// `ItemStack.isSameItemSameComponents` + `isStackable`: the same item
    /// type with identical damage and components. Used everywhere the GUI
    /// decides whether two stacks merge (container clicks, quick-move,
    /// drag distribution, pickup-all, inventory auto-stacking).
    pub fn can_merge(&self, other: &ItemStack) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.item == other.item
            && self.damage == other.damage
            && self.components.same_components(&other.components)
    }

    /// Whether this stack is damaged (MC `ItemStack.isDamaged`): has a
    /// durability bar and current damage > 0. Damaged stacks never merge
    /// with others (MC `ItemStack.isStackable`).
    pub fn is_damaged(&self) -> bool {
        self.max_damage() > 0 && self.component_damage() > 0
    }

    /// Try to merge another stack into this one.
    /// Returns the remainder that didn't fit.
    pub fn merge(&mut self, other: &ItemStack) -> ItemStack {
        if self.is_empty() {
            *self = other.clone();
            return ItemStack::empty();
        }

        if !self.can_merge(other) {
            return other.clone();
        }

        let space = self.max_stack_size() - self.count;
        if space <= 0 {
            return other.clone();
        }

        let to_add = other.count.min(space);
        self.count += to_add;

        ItemStack {
            item: other.item.clone(),
            count: other.count - to_add,
            damage: other.damage,
            components: other.components.clone(),
        }
    }

    /// Split off up to `amount` items from this stack.
    pub fn split(&mut self, amount: i32) -> ItemStack {
        let to_take = amount.min(self.count);
        self.count -= to_take;

        let result = ItemStack {
            item: self.item.clone(),
            count: to_take,
            damage: self.damage,
            components: self.components.clone(),
        };

        if self.count <= 0 {
            *self = ItemStack::empty();
        }

        result
    }

    /// Apply durability loss. Returns true if the item broke (reached max_damage).
    /// Mirrors MC `ItemStack.hurtAndBreak` (without Unbreaking).
    pub fn hurt(&mut self, amount: i32, max_damage: i32) -> bool {
        if max_damage <= 0 {
            return false;
        }
        if self.components.is_unbreakable() {
            return false;
        }
        self.damage += amount;
        if let Some(ComponentValue::Durability(dur)) = self.components.get(ComponentType::Durability) {
            let mut d = dur.clone();
            d.damage = self.damage;
            self.components.set(ComponentType::Durability, ComponentValue::Durability(d));
        }
        if self.damage >= max_damage {
            self.count -= 1;
            self.damage = 0;
            if let Some(ComponentValue::Durability(dur)) = self.components.get(ComponentType::Durability) {
                let mut d = dur.clone();
                d.damage = 0;
                self.components.set(ComponentType::Durability, ComponentValue::Durability(d));
            }
            if self.count <= 0 {
                *self = ItemStack::empty();
            }
            return true;
        }
        false
    }

    /// Remaining durability as a 0..1 fraction for HUD/inventory bars.
    pub fn durability_fraction(&self, max_damage: i32) -> f32 {
        if max_damage <= 0 {
            return 1.0;
        }
        ((max_damage - self.damage).max(0) as f32) / max_damage as f32
    }

    /// Get a component value, checking stack overrides first.
    /// Falls back to item defaults if a registry is provided.
    pub fn get_component(&self, ty: ComponentType) -> Option<&ComponentValue> {
        self.components.get(ty)
    }

    /// Check if this item has a specific component (stack-level).
    pub fn has_component(&self, ty: ComponentType) -> bool {
        self.components.contains(ty)
    }

    /// Set a component override on this stack.
    pub fn set_component(&mut self, ty: ComponentType, value: ComponentValue) {
        self.components.set(ty, value);
    }

    /// Remove a component override from this stack.
    pub fn remove_component(&mut self, ty: ComponentType) {
        self.components.remove(ty);
    }

    /// Whether this item is food (has Food component).
    pub fn is_food(&self) -> bool {
        self.components.food().is_some()
    }

    /// Whether this item is a tool (has Tool component).
    pub fn is_tool(&self) -> bool {
        self.components.tool().is_some()
    }

    /// Whether this item is a weapon (has Weapon component).
    pub fn is_weapon(&self) -> bool {
        self.components.weapon().is_some()
    }

    /// Whether this item is armor (has Armor + Equippable components).
    pub fn is_armor(&self) -> bool {
        self.components.armor().is_some()
    }

    /// Whether this item can block attacks (shield).
    pub fn can_block(&self) -> bool {
        self.components.blocks_attacks().is_some()
    }

    /// Whether this item is a glider (elytra).
    pub fn is_glider(&self) -> bool {
        self.components.is_glider()
    }

    /// Whether this item is fire resistant (netherite).
    pub fn is_fire_resistant(&self) -> bool {
        self.components.is_fire_resistant()
    }
}

impl Default for ItemStack {
    fn default() -> Self {
        ItemStack::empty()
    }
}

/// Tool material tier — maps to MC `ToolMaterial` (1.21.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolTier {
    Wood,
    Stone,
    Copper,
    Iron,
    Gold,
    Diamond,
    Netherite,
}

impl ToolTier {
    /// MC `ToolMaterial.attackDamageBonus`.
    pub fn attack_damage_bonus(self) -> f32 {
        match self {
            ToolTier::Wood | ToolTier::Gold => 0.0,
            ToolTier::Stone | ToolTier::Copper => 1.0,
            ToolTier::Iron => 2.0,
            ToolTier::Diamond => 3.0,
            ToolTier::Netherite => 4.0,
        }
    }

    /// MC `ToolMaterial.speed`.
    pub fn mining_speed(self) -> f32 {
        match self {
            ToolTier::Wood => 2.0,
            ToolTier::Stone => 4.0,
            ToolTier::Copper => 5.0,
            ToolTier::Iron => 6.0,
            ToolTier::Gold => 12.0,
            ToolTier::Diamond => 8.0,
            ToolTier::Netherite => 9.0,
        }
    }

    /// MC `ToolMaterial.durability`.
    pub fn durability(self) -> u32 {
        match self {
            ToolTier::Wood => 59,
            ToolTier::Stone => 131,
            ToolTier::Copper => 190,
            ToolTier::Iron => 250,
            ToolTier::Gold => 32,
            ToolTier::Diamond => 1561,
            ToolTier::Netherite => 2031,
        }
    }
}

/// Armor equipment slot — maps to MC `ArmorType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArmorSlot {
    Helmet,
    Chestplate,
    Leggings,
    Boots,
}

impl ArmorSlot {
    /// MC `ArmorType.unitDurability` (helmet 11, chest 16, legs 15, boots 13).
    pub fn unit_durability(self) -> u32 {
        match self {
            ArmorSlot::Helmet => 11,
            ArmorSlot::Chestplate => 16,
            ArmorSlot::Leggings => 15,
            ArmorSlot::Boots => 13,
        }
    }
}

/// Food properties — maps to MC `FoodProperties` / `Foods`.
/// `saturation_modifier` is the MC builder modifier; final saturation added on
/// eat is `nutrition * saturation_modifier * 2.0` (`FoodConstants.saturationByModifier`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FoodProps {
    pub nutrition: i32,
    pub saturation_modifier: f32,
    pub always_eat: bool,
}

impl FoodProps {
    pub fn new(nutrition: i32, saturation_modifier: f32) -> Self {
        FoodProps { nutrition, saturation_modifier, always_eat: false }
    }

    pub fn always_eat(mut self) -> Self {
        self.always_eat = true;
        self
    }

    /// Final saturation value added to FoodData (`nutrition * mod * 2`).
    pub fn saturation(&self) -> f32 {
        self.nutrition as f32 * self.saturation_modifier * 2.0
    }
}

/// Item properties — maps to MC `Item.Properties` + data components (1.21.11).
#[derive(Debug, Clone)]
pub struct ItemProperties {
    /// Display name.
    pub name: String,
    /// Maximum stack size.
    pub max_stack_size: i32,
    /// If this is a block item, the block ID it places.
    pub block_id: Option<u16>,
    /// Whether this item is a tool.
    pub is_tool: bool,
    /// Whether this item is food.
    pub is_food: bool,
    /// Total attack damage dealt by a player holding this (incl. base 1.0). Fist = 1.0.
    pub attack_damage: f32,
    /// Total attack speed (default 4.0; swords 1.6).
    pub attack_speed: f32,
    /// Armor points granted when equipped (MC `Attributes.ARMOR`).
    pub armor: i32,
    /// Armor toughness (MC `Attributes.ARMOR_TOUGHNESS`).
    pub armor_toughness: f32,
    /// Knockback resistance (MC `Attributes.KNOCKBACK_RESISTANCE`, netherite 0.1).
    pub knockback_resistance: f32,
    /// Max durability; 0 means unbreakable.
    pub durability: u32,
    /// Mining speed multiplier.
    pub mining_speed: f32,
    /// Tool tier (for mining level / repair).
    pub tier: Option<ToolTier>,
    /// Armor slot, if this is an armor item.
    pub armor_slot: Option<ArmorSlot>,
    /// Food properties, if edible.
    pub food: Option<FoodProps>,
    /// Default data components for this item type (MC DataComponentMap on Item).
    pub default_components: DataComponentMap,
}

impl Default for ItemProperties {
    fn default() -> Self {
        ItemProperties {
            name: "Unknown".to_string(),
            max_stack_size: 64,
            block_id: None,
            is_tool: false,
            is_food: false,
            attack_damage: 1.0,
            attack_speed: 4.0,
            armor: 0,
            armor_toughness: 0.0,
            knockback_resistance: 0.0,
            durability: 0,
            mining_speed: 1.0,
            tier: None,
            armor_slot: None,
            food: None,
            default_components: DataComponentMap::new(),
        }
    }
}

impl ItemProperties {
    /// A plain non-block item.
    fn item(name: &str, max_stack_size: i32) -> Self {
        ItemProperties { name: name.to_string(), max_stack_size, ..Default::default() }
    }

    /// A block-placing item.
    fn block(name: &str, block_id: u16) -> Self {
        ItemProperties { block_id: Some(block_id), ..ItemProperties::item(name, 64) }
    }

    fn is_tool(mut self) -> Self {
        self.is_tool = true;
        self.max_stack_size = 1;
        self
    }

    fn attack(mut self, damage: f32, speed: f32) -> Self {
        self.attack_damage = damage;
        self.attack_speed = speed;
        self
    }

    fn tiered(mut self, tier: ToolTier) -> Self {
        self.tier = Some(tier);
        self.durability = tier.durability();
        self.mining_speed = tier.mining_speed();
        self
    }

    fn durability(mut self, durability: u32) -> Self {
        self.durability = durability;
        self
    }

    fn armor(
        mut self,
        slot: ArmorSlot,
        points: i32,
        toughness: f32,
        knockback_resistance: f32,
        base_durability: u32,
    ) -> Self {
        self.armor_slot = Some(slot);
        self.armor = points;
        self.armor_toughness = toughness;
        self.knockback_resistance = knockback_resistance;
        self.durability = slot.unit_durability() * base_durability;
        self.max_stack_size = 1;
        self
    }

    fn food(mut self, food: FoodProps) -> Self {
        self.is_food = true;
        self.food = Some(food);
        self
    }

    /// Set default components from a builder.
    fn components(mut self, builder: ComponentBuilder) -> Self {
        self.default_components = builder.build();
        self
    }

    /// Whether this item behaves as a sword (sweeping attacks, MC `ItemTags.SWORDS`).
    pub fn is_sword(&self) -> bool {
        self.name.ends_with("Sword")
    }

    /// Get a default component value for this item type.
    pub fn get_component(&self, ty: ComponentType) -> Option<&ComponentValue> {
        self.default_components.get(ty)
    }
}

/// Item registry — maps item IDs to properties.
pub struct ItemRegistry {
    items: HashMap<ItemId, ItemProperties>,
    /// Block ID to item ID mapping (for block items).
    block_to_item: HashMap<u16, ItemId>,
}

/// Display-name for a bare vanilla id path (`iron_pickaxe` → `Iron Pickaxe`).
fn humanize_item_id(path: &str) -> String {
    path.split('_')
        .map(|word| {
            let mut c = word.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl ItemRegistry {
    pub fn new() -> Self {
        let mut registry = ItemRegistry {
            items: HashMap::new(),
            block_to_item: HashMap::new(),
        };
        registry.register_defaults();
        registry
    }

    /// Register an item.
    pub fn register(&mut self, id: ItemId, props: ItemProperties) {
        if let Some(block_id) = props.block_id {
            self.block_to_item.insert(block_id, id.clone());
        }
        self.items.insert(id, props);
    }

    /// Register any ids from the vanilla item set that are not yet present,
    /// with sensible defaults (humanized display name, max stack 64). This
    /// turns the hand-maintained registry into the full 1.21.11 item set
    /// without disturbing the curated properties of already-known items.
    pub fn register_vanilla_missing(&mut self, ids: &[String]) {
        for path in ids {
            let id = ItemId::new(&format!("minecraft:{path}"));
            if self.items.contains_key(&id) {
                continue;
            }
            self.register(
                id,
                ItemProperties {
                    name: humanize_item_id(path),
                    ..Default::default()
                },
            );
        }
    }

    /// Get item properties.
    pub fn get(&self, id: &ItemId) -> Option<&ItemProperties> {
        self.items.get(id)
    }

    /// Get the item for a block ID.
    pub fn item_for_block(&self, block_id: u16) -> Option<&ItemId> {
        self.block_to_item.get(&block_id)
    }

    /// Iterate all registered item IDs.
    pub fn item_ids(&self) -> impl Iterator<Item = &ItemId> {
        self.items.keys()
    }

    /// Register default items (block items for all known blocks).
    fn register_defaults(&mut self) {
        // Block items — map block IDs to item IDs.
        // These match the block IDs in metavox-worldgen/src/lib.rs.
        let block_items: Vec<(&str, u16)> = vec![
            ("minecraft:stone", 1),
            ("minecraft:dirt", 2),
            ("minecraft:grass_block", 3),
            ("minecraft:sand", 6),
            ("minecraft:gravel", 7),
            ("minecraft:calcite", 8),
            ("minecraft:coarse_dirt", 9),
            ("minecraft:deepslate", 10),
            ("minecraft:ice", 11),
            ("minecraft:mud", 12),
            ("minecraft:mycelium", 13),
            ("minecraft:orange_terracotta", 14),
            ("minecraft:packed_ice", 15),
            ("minecraft:podzol", 16),
            ("minecraft:powder_snow", 17),
            ("minecraft:red_sand", 18),
            ("minecraft:red_sandstone", 19),
            ("minecraft:sandstone", 20),
            ("minecraft:snow_block", 21),
            ("minecraft:terracotta", 22),
            ("minecraft:white_terracotta", 23),
            ("minecraft:yellow_terracotta", 24),
            ("minecraft:brown_terracotta", 25),
            ("minecraft:red_terracotta", 26),
            ("minecraft:light_gray_terracotta", 27),
            ("minecraft:oak_log", 29),
            ("minecraft:birch_log", 30),
            ("minecraft:spruce_log", 31),
            ("minecraft:oak_leaves", 32),
            ("minecraft:birch_leaves", 33),
            ("minecraft:spruce_leaves", 34),
            // Grass / ferns — MC `Items.registerBlock` block items; tall
            // grass / large fern are `DoublePlantBlock` (the item places the
            // lower half; the server adds the upper).
            ("minecraft:short_grass", 35),
            ("minecraft:fern", 36),
            ("minecraft:tall_grass", 37),
            ("minecraft:large_fern", 39),
            // Saplings — MC `Items.registerBlock` block items.
            ("minecraft:oak_sapling", 43),
            ("minecraft:birch_sapling", 44),
            ("minecraft:spruce_sapling", 45),
            // Flowers — MC `Items.registerBlock` block items; also the
            // `#bee_food` breeding items for bees.
            ("minecraft:dandelion", 41),
            ("minecraft:poppy", 42),
            ("minecraft:azure_bluet", 46),
            ("minecraft:oxeye_daisy", 47),
            ("minecraft:cornflower", 48),
            ("minecraft:orange_tulip", 49),
            ("minecraft:red_tulip", 50),
            ("minecraft:pink_tulip", 51),
            ("minecraft:white_tulip", 52),
            ("minecraft:coal_ore", 53),
            ("minecraft:deepslate_coal_ore", 54),
            ("minecraft:iron_ore", 55),
            ("minecraft:deepslate_iron_ore", 56),
            ("minecraft:copper_ore", 57),
            ("minecraft:deepslate_copper_ore", 58),
            ("minecraft:gold_ore", 59),
            ("minecraft:deepslate_gold_ore", 60),
            ("minecraft:redstone_ore", 61),
            ("minecraft:deepslate_redstone_ore", 62),
            ("minecraft:lapis_ore", 63),
            ("minecraft:deepslate_lapis_ore", 64),
            ("minecraft:diamond_ore", 65),
            ("minecraft:deepslate_diamond_ore", 66),
            ("minecraft:emerald_ore", 67),
            ("minecraft:deepslate_emerald_ore", 68),
            ("minecraft:clay", 69),
            // Snow layer, aquatic plants — MC `Items.registerBlock` block
            // items. `minecraft:snow` is the snow layer (block 70); seagrass /
            // tall seagrass are water plants (block 71 / 72 lower half).
            ("minecraft:snow", 70),
            ("minecraft:seagrass", 71),
            ("minecraft:tall_seagrass", 72),
            ("minecraft:kelp", 74),
            // Mushroom blocks — MC `Items.registerBlock` block items.
            ("minecraft:brown_mushroom_block", 76),
            ("minecraft:red_mushroom_block", 77),
            ("minecraft:mushroom_stem", 78),
            // Nether blocks — MC `Items.registerBlock` block items.
            ("minecraft:netherrack", 79),
            ("minecraft:soul_sand", 80),
            ("minecraft:soul_soil", 81),
            ("minecraft:basalt", 82),
            ("minecraft:blackstone", 83),
            ("minecraft:crimson_nylium", 84),
            ("minecraft:warped_nylium", 85),
            ("minecraft:nether_wart_block", 86),
            ("minecraft:warped_wart_block", 87),
            // End blocks.
            ("minecraft:end_stone", 88),
            ("minecraft:obsidian", 103),
            ("minecraft:cobblestone", 104),
            ("minecraft:magma_block", 105),
            // Frogspawn — MC `Items.registerBlock(Blocks.FROGSPAWN)`.
            ("minecraft:frogspawn", 142),
            // Eggs — MC `Items.registerBlock(Blocks.TURTLE_EGG/SNIFFER_EGG)`.
            ("minecraft:turtle_egg", 166),
            ("minecraft:sniffer_egg", 167),
            ("minecraft:iron_block", 139),
            ("minecraft:carved_pumpkin", 140),
            ("minecraft:jack_o_lantern", 141),
            ("minecraft:creaking_heart", 144),
            ("minecraft:pale_oak_log", 145),
            ("minecraft:pale_oak_wood", 146),
            ("minecraft:resin_clump", 147),
            // End portal frame — MC `Items.registerBlock(Blocks.END_PORTAL_FRAME)`.
            // `minecraft:end_portal` has NO item (getCloneItemStack → EMPTY).
            ("minecraft:end_portal_frame", 148),
            // Beds — MC `Items.registerBlock` per color (blocks 150-165).
            ("minecraft:white_bed", 150),
            ("minecraft:orange_bed", 151),
            ("minecraft:magenta_bed", 152),
            ("minecraft:light_blue_bed", 153),
            ("minecraft:yellow_bed", 154),
            ("minecraft:lime_bed", 155),
            ("minecraft:pink_bed", 156),
            ("minecraft:gray_bed", 157),
            ("minecraft:light_gray_bed", 158),
            ("minecraft:cyan_bed", 159),
            ("minecraft:purple_bed", 160),
            ("minecraft:blue_bed", 161),
            ("minecraft:brown_bed", 162),
            ("minecraft:green_bed", 163),
            ("minecraft:red_bed", 164),
            ("minecraft:black_bed", 165),
            // Respawn anchor — MC `Items.registerBlock(Blocks.RESPAWN_ANCHOR)`.
            ("minecraft:respawn_anchor", 168),
            // Bell — MC `Items.registerBlock(Blocks.BELL)`.
            ("minecraft:bell", 169),
            // Suspicious blocks — MC `Items.registerBlock(Blocks.SUSPICIOUS_SAND/GRAVEL)`.
            ("minecraft:suspicious_sand", 170),
            ("minecraft:suspicious_gravel", 171),
            // Decorated pot — MC `Items.registerBlock(Blocks.DECORATED_POT)`.
            ("minecraft:decorated_pot", 172),
            // Lectern — MC `Items.registerBlock(Blocks.LECTERN)`.
            ("minecraft:lectern", 174),
        ];

        for (name, block_id) in block_items {
            let id = ItemId::new(name);
            let display_name = name
                .split(':')
                .nth(1)
                .unwrap_or(name)
                .replace('_', " ")
                .split(' ')
                .map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        None => String::new(),
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");

            self.register(
                id,
                ItemProperties::block(&display_name, block_id)
                    .components(ComponentBuilder::new().max_stack_size(64)),
            );
        }

        // Plain items.
        let plain: Vec<(&str, &str, i32)> = vec![
            ("minecraft:stick", "Stick", 64),
            ("minecraft:coal", "Coal", 64),
            ("minecraft:charcoal", "Charcoal", 64),
            ("minecraft:iron_ingot", "Iron Ingot", 64),
            ("minecraft:gold_ingot", "Gold Ingot", 64),
            ("minecraft:copper_ingot", "Copper Ingot", 64),
            ("minecraft:diamond", "Diamond", 64),
            ("minecraft:emerald", "Emerald", 64),
            ("minecraft:redstone", "Redstone", 64),
            ("minecraft:lapis_lazuli", "Lapis Lazuli", 64),
            ("minecraft:iron_nugget", "Iron Nugget", 64),
            ("minecraft:gold_nugget", "Gold Nugget", 64),
            ("minecraft:flint", "Flint", 64),
            ("minecraft:wheat", "Wheat", 64),
            ("minecraft:torch", "Torch", 64),
            ("minecraft:bucket", "Bucket", 16),
            ("minecraft:water_bucket", "Water Bucket", 1),
            ("minecraft:lava_bucket", "Lava Bucket", 1),
            ("minecraft:bone", "Bone", 64),
            ("minecraft:bone_meal", "Bone Meal", 64),
            ("minecraft:string", "String", 64),
            ("minecraft:feather", "Feather", 64),
            ("minecraft:gunpowder", "Gunpowder", 64),
            ("minecraft:glowstone", "Glowstone", 64),
            ("minecraft:leather", "Leather", 64),
            ("minecraft:arrow", "Arrow", 64),
            // Sniffer items (MC: torchflower_seeds/pitcher_pod are plain
            // non-food items).
            ("minecraft:torchflower_seeds", "Torchflower Seeds", 64),
            ("minecraft:pitcher_pod", "Pitcher Pod", 64),
        ];
        for (id, name, stack) in plain {
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, stack)
                    .components(ComponentBuilder::new().max_stack_size(stack)),
            );
        }

        // Food (MC Foods.java: nutrition, saturationModifier).
        let foods: Vec<(&str, &str, FoodProps)> = vec![
            ("minecraft:bread", "Bread", FoodProps::new(5, 0.6)),
            ("minecraft:apple", "Apple", FoodProps::new(4, 0.3)),
            ("minecraft:golden_apple", "Golden Apple", FoodProps::new(4, 1.2).always_eat()),
            ("minecraft:rotten_flesh", "Rotten Flesh", FoodProps::new(4, 0.1)),
            ("minecraft:beef", "Raw Beef", FoodProps::new(3, 0.3)),
            ("minecraft:cooked_beef", "Steak", FoodProps::new(8, 0.8)),
            ("minecraft:porkchop", "Raw Porkchop", FoodProps::new(3, 0.3)),
            ("minecraft:cooked_porkchop", "Cooked Porkchop", FoodProps::new(8, 0.8)),
            ("minecraft:chicken", "Raw Chicken", FoodProps::new(2, 0.3)),
            ("minecraft:cooked_chicken", "Cooked Chicken", FoodProps::new(6, 0.6)),
            ("minecraft:mutton", "Raw Mutton", FoodProps::new(2, 0.3)),
            ("minecraft:cooked_mutton", "Cooked Mutton", FoodProps::new(6, 0.8)),
        ];
        for (id, name, fp) in foods {
            let sat = fp.saturation();
            let always = fp.always_eat;
            let nutrition = fp.nutrition;
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 64)
                    .food(fp)
                    .components(
                        ComponentBuilder::new()
                            .max_stack_size(64)
                            .food(nutrition, sat, always)
                            .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                    ),
            );
        }

        // Swords: damage = 1 (base) + 3 + tier bonus, speed 1.6.
        let swords: Vec<(&str, &str, f32, ToolTier)> = vec![
            ("minecraft:wooden_sword", "Wooden Sword", 4.0, ToolTier::Wood),
            ("minecraft:stone_sword", "Stone Sword", 5.0, ToolTier::Stone),
            ("minecraft:iron_sword", "Iron Sword", 6.0, ToolTier::Iron),
            ("minecraft:golden_sword", "Golden Sword", 4.0, ToolTier::Gold),
            ("minecraft:diamond_sword", "Diamond Sword", 7.0, ToolTier::Diamond),
            ("minecraft:netherite_sword", "Netherite Sword", 8.0, ToolTier::Netherite),
        ];
        for (id, name, dmg, tier) in swords {
            let dur = tier.durability() as i32;
            let speed = tier.mining_speed();
            let mut builder = ComponentBuilder::new()
                .max_stack_size(1)
                .max_damage(dur)
                .durability(dur)
                .weapon(dmg, 1.6)
                .tool(speed, 2)
                .enchantable(10)
                .attribute_modifiers(
                    crate::component::sword_modifiers(dmg, 1.6),
                    true,
                );
            if tier == ToolTier::Netherite {
                builder = builder.fire_resistant().damage_resistant("minecraft:is_fire");
            }
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .is_tool()
                    .tiered(tier)
                    .attack(dmg, 1.6)
                    .components(builder),
            );
        }

        // Pickaxes: damage = 1 + 1 + tier bonus, speed 1.2.
        let pickaxes: Vec<(&str, &str, f32, ToolTier)> = vec![
            ("minecraft:wooden_pickaxe", "Wooden Pickaxe", 2.0, ToolTier::Wood),
            ("minecraft:stone_pickaxe", "Stone Pickaxe", 3.0, ToolTier::Stone),
            ("minecraft:iron_pickaxe", "Iron Pickaxe", 4.0, ToolTier::Iron),
            ("minecraft:golden_pickaxe", "Golden Pickaxe", 2.0, ToolTier::Gold),
            ("minecraft:diamond_pickaxe", "Diamond Pickaxe", 5.0, ToolTier::Diamond),
            ("minecraft:netherite_pickaxe", "Netherite Pickaxe", 6.0, ToolTier::Netherite),
        ];
        for (id, name, dmg, tier) in pickaxes {
            let dur = tier.durability() as i32;
            let speed = tier.mining_speed();
            let mut builder = ComponentBuilder::new()
                .max_stack_size(1)
                .max_damage(dur)
                .durability(dur)
                .weapon(dmg, 1.2)
                .tool(speed, 1)
                .enchantable(10)
                .attribute_modifiers(
                    crate::component::tool_modifiers(dmg, 1.2),
                    true,
                );
            if tier == ToolTier::Netherite {
                builder = builder.fire_resistant().damage_resistant("minecraft:is_fire");
            }
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .is_tool()
                    .tiered(tier)
                    .attack(dmg, 1.2)
                    .components(builder),
            );
        }

        // Axes (per-tier damage/speed from Items.java).
        let axes: Vec<(&str, &str, f32, f32, ToolTier)> = vec![
            ("minecraft:wooden_axe", "Wooden Axe", 7.0, 0.8, ToolTier::Wood),
            ("minecraft:stone_axe", "Stone Axe", 9.0, 0.8, ToolTier::Stone),
            ("minecraft:iron_axe", "Iron Axe", 9.0, 0.9, ToolTier::Iron),
            ("minecraft:golden_axe", "Golden Axe", 7.0, 1.0, ToolTier::Gold),
            ("minecraft:diamond_axe", "Diamond Axe", 9.0, 1.0, ToolTier::Diamond),
            ("minecraft:netherite_axe", "Netherite Axe", 10.0, 1.0, ToolTier::Netherite),
        ];
        for (id, name, dmg, speed, tier) in axes {
            let dur = tier.durability() as i32;
            let mine_speed = tier.mining_speed();
            let mut builder = ComponentBuilder::new()
                .max_stack_size(1)
                .max_damage(dur)
                .durability(dur)
                .weapon(dmg, speed)
                .tool(mine_speed, 1)
                .enchantable(10)
                .attribute_modifiers(
                    crate::component::tool_modifiers(dmg, speed),
                    true,
                );
            if tier == ToolTier::Netherite {
                builder = builder.fire_resistant().damage_resistant("minecraft:is_fire");
            }
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .is_tool()
                    .tiered(tier)
                    .attack(dmg, speed)
                    .components(builder),
            );
        }

        // Shovels: damage = 1 + 1.5 + tier bonus, speed 1.0.
        let shovels: Vec<(&str, &str, f32, ToolTier)> = vec![
            ("minecraft:wooden_shovel", "Wooden Shovel", 2.5, ToolTier::Wood),
            ("minecraft:stone_shovel", "Stone Shovel", 3.5, ToolTier::Stone),
            ("minecraft:iron_shovel", "Iron Shovel", 4.5, ToolTier::Iron),
            ("minecraft:golden_shovel", "Golden Shovel", 2.5, ToolTier::Gold),
            ("minecraft:diamond_shovel", "Diamond Shovel", 5.5, ToolTier::Diamond),
            ("minecraft:netherite_shovel", "Netherite Shovel", 6.5, ToolTier::Netherite),
        ];
        for (id, name, dmg, tier) in shovels {
            let dur = tier.durability() as i32;
            let speed = tier.mining_speed();
            let mut builder = ComponentBuilder::new()
                .max_stack_size(1)
                .max_damage(dur)
                .durability(dur)
                .weapon(dmg, 1.0)
                .tool(speed, 1)
                .enchantable(10)
                .attribute_modifiers(
                    crate::component::tool_modifiers(dmg, 1.0),
                    true,
                );
            if tier == ToolTier::Netherite {
                builder = builder.fire_resistant().damage_resistant("minecraft:is_fire");
            }
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .is_tool()
                    .tiered(tier)
                    .attack(dmg, 1.0)
                    .components(builder),
            );
        }

        // Hoes: damage 1.0, per-tier speed.
        let hoes: Vec<(&str, &str, f32, ToolTier)> = vec![
            ("minecraft:wooden_hoe", "Wooden Hoe", 1.0, ToolTier::Wood),
            ("minecraft:stone_hoe", "Stone Hoe", 2.0, ToolTier::Stone),
            ("minecraft:iron_hoe", "Iron Hoe", 3.0, ToolTier::Iron),
            ("minecraft:golden_hoe", "Golden Hoe", 1.0, ToolTier::Gold),
            ("minecraft:diamond_hoe", "Diamond Hoe", 4.0, ToolTier::Diamond),
            ("minecraft:netherite_hoe", "Netherite Hoe", 4.0, ToolTier::Netherite),
        ];
        for (id, name, speed, tier) in hoes {
            let dur = tier.durability() as i32;
            let mine_speed = tier.mining_speed();
            let mut builder = ComponentBuilder::new()
                .max_stack_size(1)
                .max_damage(dur)
                .durability(dur)
                .weapon(1.0, speed)
                .tool(mine_speed, 1)
                .enchantable(10)
                .attribute_modifiers(
                    crate::component::tool_modifiers(1.0, speed),
                    true,
                );
            if tier == ToolTier::Netherite {
                builder = builder.fire_resistant().damage_resistant("minecraft:is_fire");
            }
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .is_tool()
                    .tiered(tier)
                    .attack(1.0, speed)
                    .components(builder),
            );
        }

        // Armor (MC ArmorMaterials: defense per slot, toughness, knockback, base durability).
        // (material prefix, display, base_durability, toughness, knockback, [helm, chest, legs, boots]).
        let armor_mats: Vec<(&str, &str, u32, f32, f32, [i32; 4])> = vec![
            ("leather", "Leather", 5, 0.0, 0.0, [1, 3, 2, 1]),
            ("chainmail", "Chainmail", 15, 0.0, 0.0, [2, 5, 4, 1]),
            ("iron", "Iron", 15, 0.0, 0.0, [2, 6, 5, 2]),
            ("golden", "Golden", 7, 0.0, 0.0, [2, 5, 3, 1]),
            ("diamond", "Diamond", 33, 2.0, 0.0, [3, 8, 6, 3]),
            ("netherite", "Netherite", 37, 3.0, 0.1, [3, 8, 6, 3]),
        ];
        let armor_slots: [(&str, &str, ArmorSlot, usize); 4] = [
            ("helmet", "Helmet", ArmorSlot::Helmet, 0),
            ("chestplate", "Chestplate", ArmorSlot::Chestplate, 1),
            ("leggings", "Leggings", ArmorSlot::Leggings, 2),
            ("boots", "Boots", ArmorSlot::Boots, 3),
        ];
        for (mat, mat_name, base_dur, toughness, kb, defense) in armor_mats {
            for (slot_id, slot_name, slot, idx) in armor_slots {
                let id = format!("minecraft:{}_{}", mat, slot_id);
                let name = format!("{} {}", mat_name, slot_name);
                let dur = (slot.unit_durability() * base_dur) as i32;
                let equip_sound = format!("minecraft:item.armor.equip_{}", mat);
                let mut builder = ComponentBuilder::new()
                    .max_stack_size(1)
                    .max_damage(dur)
                    .durability(dur)
                    .armor(defense[idx], toughness, kb)
                    .equippable(slot, &equip_sound)
                    .enchantable(10)
                    .attribute_modifiers(
                        crate::component::armor_modifiers(defense[idx], toughness, kb, slot),
                        true,
                    );
                if mat == "netherite" {
                    builder = builder.fire_resistant().damage_resistant("minecraft:is_fire");
                }
                self.register(
                    ItemId::new(&id),
                    ItemProperties::item(&name, 1)
                        .armor(slot, defense[idx], toughness, kb, base_dur)
                        .components(builder),
                );
            }
        }

        // Ranged / defensive.
        self.register(
            ItemId::new("minecraft:bow"),
            ItemProperties::item("Bow", 1)
                .is_tool()
                .durability(384)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(384)
                        .durability(384)
                        .enchantable(1)
                        .use_cooldown(0.0, None),
                ),
        );
        self.register(
            ItemId::new("minecraft:shield"),
            ItemProperties::item("Shield", 1)
                .is_tool()
                .durability(336)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(336)
                        .durability(336)
                        .enchantable(1)
                        .blocks_attacks(0.125, 1.0, 100.0, 1)
                        .use_cooldown(0.0, None),
                ),
        );

        // Elytra
        self.register(
            ItemId::new("minecraft:elytra"),
            ItemProperties::item("Elytra", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(432)
                        .durability(432)
                        .glider()
                        .equippable(ArmorSlot::Chestplate, "minecraft:item.armor.equip_elytra")
                        .enchantable(1),
                ),
        );

        // Trident
        self.register(
            ItemId::new("minecraft:trident"),
            ItemProperties::item("Trident", 1)
                .is_tool()
                .durability(250)
                .attack(9.0, 1.1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(250)
                        .durability(250)
                        .weapon(9.0, 1.1)
                        .piercing_weapon(0.0)
                        .enchantable(1)
                        .attribute_modifiers(
                            crate::component::sword_modifiers(9.0, 1.1),
                            true,
                        ),
                ),
        );

        // Mace
        self.register(
            ItemId::new("minecraft:mace"),
            ItemProperties::item("Mace", 1)
                .is_tool()
                .durability(500)
                .attack(6.0, 0.6)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(500)
                        .durability(500)
                        .weapon(6.0, 0.6)
                        .kinetic_weapon(0.5, 100.0)
                        .enchantable(1)
                        .attribute_modifiers(
                            crate::component::sword_modifiers(6.0, 0.6),
                            true,
                        ),
                ),
        );

        // Crossbow
        self.register(
            ItemId::new("minecraft:crossbow"),
            ItemProperties::item("Crossbow", 1)
                .is_tool()
                .durability(465)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(465)
                        .durability(465)
                        .enchantable(1)
                        .use_cooldown(0.0, None),
                ),
        );

        // Totem of undying
        self.register(
            ItemId::new("minecraft:totem_of_undying"),
            ItemProperties::item("Totem of Undying", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .rarity(Rarity::Uncommon)
                        .death_protection(vec![
                            ConsumeEffect::ClearAllStatusEffects,
                            ConsumeEffect::ApplyStatusEffects {
                                effects: vec![
                                    StatusEffectInstance {
                                        id: "minecraft:regeneration".to_string(),
                                        amplifier: 1,
                                        duration: 900,
                                        ambient: false,
                                        show_particles: true,
                                        show_icon: true,
                                    },
                                    StatusEffectInstance {
                                        id: "minecraft:absorption".to_string(),
                                        amplifier: 1,
                                        duration: 100,
                                        ambient: false,
                                        show_particles: true,
                                        show_icon: true,
                                    },
                                    StatusEffectInstance {
                                        id: "minecraft:fire_resistance".to_string(),
                                        amplifier: 0,
                                        duration: 800,
                                        ambient: false,
                                        show_particles: true,
                                        show_icon: true,
                                    },
                                ],
                                probability: 1.0,
                            },
                        ]),
                ),
        );

        // Fishing rod
        self.register(
            ItemId::new("minecraft:fishing_rod"),
            ItemProperties::item("Fishing Rod", 1)
                .is_tool()
                .durability(64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(64)
                        .durability(64)
                        .enchantable(1),
                ),
        );

        // Book (fishing treasure, lectern pages) — MC `BookItem`.
        self.register(
            ItemId::new("minecraft:book"),
            ItemProperties::item("Book", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(16)
                        .enchantable(1),
                ),
        );

        // Shears
        self.register(
            ItemId::new("minecraft:shears"),
            ItemProperties::item("Shears", 1)
                .is_tool()
                .durability(238)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(238)
                        .durability(238)
                        .tool(1.0, 1)
                        .enchantable(1),
                ),
        );

        // Flint and steel
        self.register(
            ItemId::new("minecraft:flint_and_steel"),
            ItemProperties::item("Flint and Steel", 1)
                .is_tool()
                .durability(64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(64)
                        .durability(64)
                        .enchantable(1),
                ),
        );

        // Brush
        self.register(
            ItemId::new("minecraft:brush"),
            ItemProperties::item("Brush", 1)
                .is_tool()
                .durability(64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(64)
                        .durability(64),
                ),
        );

        // Spyglass
        self.register(
            ItemId::new("minecraft:spyglass"),
            ItemProperties::item("Spyglass", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .use_cooldown(0.0, None),
                ),
        );

        // Lead
        self.register(
            ItemId::new("minecraft:lead"),
            ItemProperties::item("Lead", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Name tag
        self.register(
            ItemId::new("minecraft:name_tag"),
            ItemProperties::item("Name Tag", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Saddle
        self.register(
            ItemId::new("minecraft:saddle"),
            ItemProperties::item("Saddle", 1)
                .components(ComponentBuilder::new().max_stack_size(1)),
        );

        // Happy ghast harnesses — MC `Items.registerItem("white_harness",
        // items -> items.stacksTo(1).equippable(Equippable.harness(DyeColor)) ...)`
        // for all 16 dye colors. The dye color is cosmetic here; the engine
        // tracks the equipped harness via the `BodyArmor` BODY slot.
        let harnesses: Vec<(&str, &str)> = vec![
            ("minecraft:white_harness", "White Harness"),
            ("minecraft:orange_harness", "Orange Harness"),
            ("minecraft:magenta_harness", "Magenta Harness"),
            ("minecraft:light_blue_harness", "Light Blue Harness"),
            ("minecraft:yellow_harness", "Yellow Harness"),
            ("minecraft:lime_harness", "Lime Harness"),
            ("minecraft:pink_harness", "Pink Harness"),
            ("minecraft:gray_harness", "Gray Harness"),
            ("minecraft:light_gray_harness", "Light Gray Harness"),
            ("minecraft:cyan_harness", "Cyan Harness"),
            ("minecraft:purple_harness", "Purple Harness"),
            ("minecraft:blue_harness", "Blue Harness"),
            ("minecraft:brown_harness", "Brown Harness"),
            ("minecraft:green_harness", "Green Harness"),
            ("minecraft:red_harness", "Red Harness"),
            ("minecraft:black_harness", "Black Harness"),
        ];
        for (id, name) in harnesses {
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .components(ComponentBuilder::new().max_stack_size(1)),
            );
        }

        // Ender pearl
        self.register(
            ItemId::new("minecraft:ender_pearl"),
            ItemProperties::item("Ender Pearl", 16)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(16)
                        .use_cooldown(1.0, Some("minecraft:ender_pearl")),
                ),
        );

        // Ender eye
        self.register(
            ItemId::new("minecraft:ender_eye"),
            ItemProperties::item("Eye of Ender", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Wind charge
        self.register(
            ItemId::new("minecraft:wind_charge"),
            ItemProperties::item("Wind Charge", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .use_cooldown(0.5, Some("minecraft:wind_charge")),
                ),
        );

        // Snowball
        self.register(
            ItemId::new("minecraft:snowball"),
            ItemProperties::item("Snowball", 16)
                .components(ComponentBuilder::new().max_stack_size(16)),
        );

        // Egg
        self.register(
            ItemId::new("minecraft:egg"),
            ItemProperties::item("Egg", 16)
                .components(ComponentBuilder::new().max_stack_size(16)),
        );

        // Experience bottle
        self.register(
            ItemId::new("minecraft:experience_bottle"),
            ItemProperties::item("Bottle o' Enchanting", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Uncommon),
                ),
        );

        // Honey bottle
        self.register(
            ItemId::new("minecraft:honey_bottle"),
            ItemProperties::item("Honey Bottle", 16)
                .food(FoodProps::new(6, 0.1))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(16)
                        .food(6, 1.2, false)
                        .consumable_with_effects(
                            1.6,
                            UseAnimation::Drink,
                            "minecraft:item.honey_bottle.drink",
                            vec![ConsumeEffect::ClearAllStatusEffects],
                        )
                        .use_remainder(ItemStack::new(ItemId::new("minecraft:glass_bottle"), 1)),
                ),
        );

        // Milk bucket
        self.register(
            ItemId::new("minecraft:milk_bucket"),
            ItemProperties::item("Milk Bucket", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .consumable_with_effects(
                            1.6,
                            UseAnimation::Drink,
                            "minecraft:entity.generic.drink",
                            vec![ConsumeEffect::ClearAllStatusEffects],
                        )
                        .use_remainder(ItemStack::new(ItemId::new("minecraft:bucket"), 1)),
                ),
        );

        // Ominous bottle
        self.register(
            ItemId::new("minecraft:ominous_bottle"),
            ItemProperties::item("Ominous Bottle", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Uncommon)
                        .ominous_bottle_amplifier(0)
                        .consumable(1.6, UseAnimation::Drink, "minecraft:entity.generic.drink"),
                ),
        );

        // Chorus fruit
        self.register(
            ItemId::new("minecraft:chorus_fruit"),
            ItemProperties::item("Chorus Fruit", 64)
                .food(FoodProps::new(4, 0.3).always_eat())
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(4, 2.4, true)
                        .consumable_with_effects(
                            1.6,
                            UseAnimation::Eat,
                            "minecraft:item.chorus_fruit.teleport",
                            vec![ConsumeEffect::TeleportRandomly { diameter: 16.0 }],
                        ),
                ),
        );

        // Dried kelp
        self.register(
            ItemId::new("minecraft:dried_kelp"),
            ItemProperties::item("Dried Kelp", 64)
                .food(FoodProps::new(1, 0.6))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(1, 0.6, false)
                        .consumable(0.8, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );

        // Enchanted golden apple
        self.register(
            ItemId::new("minecraft:enchanted_golden_apple"),
            ItemProperties::item("Enchanted Golden Apple", 64)
                .food(FoodProps::new(4, 1.2).always_eat())
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Epic)
                        .food(4, 9.6, true)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );

        // Glass bottle
        self.register(
            ItemId::new("minecraft:glass_bottle"),
            ItemProperties::item("Glass Bottle", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Potion
        self.register(
            ItemId::new("minecraft:potion"),
            ItemProperties::item("Potion", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .potion_contents("minecraft:water")
                        .consumable(1.6, UseAnimation::Drink, "minecraft:entity.generic.drink"),
                ),
        );

        // Splash potion
        self.register(
            ItemId::new("minecraft:splash_potion"),
            ItemProperties::item("Splash Potion", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .potion_contents("minecraft:water"),
                ),
        );

        // Lingering potion
        self.register(
            ItemId::new("minecraft:lingering_potion"),
            ItemProperties::item("Lingering Potion", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .potion_contents("minecraft:water"),
                ),
        );

        // Tipped arrow
        self.register(
            ItemId::new("minecraft:tipped_arrow"),
            ItemProperties::item("Tipped Arrow", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .potion_contents("minecraft:empty"),
                ),
        );

        // Spectral arrow
        self.register(
            ItemId::new("minecraft:spectral_arrow"),
            ItemProperties::item("Spectral Arrow", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Firework rocket
        self.register(
            ItemId::new("minecraft:firework_rocket"),
            ItemProperties::item("Firework Rocket", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Firework star
        self.register(
            ItemId::new("minecraft:firework_star"),
            ItemProperties::item("Firework Star", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Book and quill
        self.register(
            ItemId::new("minecraft:writable_book"),
            ItemProperties::item("Book and Quill", 1)
                .components(ComponentBuilder::new().max_stack_size(1)),
        );

        // Written book
        self.register(
            ItemId::new("minecraft:written_book"),
            ItemProperties::item("Written Book", 16)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(16)
                        .rarity(Rarity::Uncommon),
                ),
        );

        // Enchanted book
        self.register(
            ItemId::new("minecraft:enchanted_book"),
            ItemProperties::item("Enchanted Book", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .rarity(Rarity::Uncommon),
                ),
        );

        // Knowledge book
        self.register(
            ItemId::new("minecraft:knowledge_book"),
            ItemProperties::item("Knowledge Book", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .rarity(Rarity::Epic),
                ),
        );

        // Paper
        self.register(
            ItemId::new("minecraft:paper"),
            ItemProperties::item("Paper", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Map
        self.register(
            ItemId::new("minecraft:map"),
            ItemProperties::item("Empty Map", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Filled map
        self.register(
            ItemId::new("minecraft:filled_map"),
            ItemProperties::item("Map", 1)
                .components(ComponentBuilder::new().max_stack_size(1)),
        );

        // Compass
        self.register(
            ItemId::new("minecraft:compass"),
            ItemProperties::item("Compass", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Recovery compass
        self.register(
            ItemId::new("minecraft:recovery_compass"),
            ItemProperties::item("Recovery Compass", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Uncommon),
                ),
        );

        // Clock
        self.register(
            ItemId::new("minecraft:clock"),
            ItemProperties::item("Clock", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Goat horn
        self.register(
            ItemId::new("minecraft:goat_horn"),
            ItemProperties::item("Goat Horn", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .rarity(Rarity::Uncommon)
                        .use_cooldown(0.0, None),
                ),
        );

        // Music discs
        let discs: Vec<(&str, &str)> = vec![
            ("minecraft:music_disc_13", "Music Disc (13)"),
            ("minecraft:music_disc_cat", "Music Disc (cat)"),
            ("minecraft:music_disc_blocks", "Music Disc (blocks)"),
            ("minecraft:music_disc_chirp", "Music Disc (chirp)"),
            ("minecraft:music_disc_far", "Music Disc (far)"),
            ("minecraft:music_disc_mall", "Music Disc (mall)"),
            ("minecraft:music_disc_mellohi", "Music Disc (mellohi)"),
            ("minecraft:music_disc_stal", "Music Disc (stal)"),
            ("minecraft:music_disc_strad", "Music Disc (strad)"),
            ("minecraft:music_disc_ward", "Music Disc (ward)"),
            ("minecraft:music_disc_11", "Music Disc (11)"),
            ("minecraft:music_disc_wait", "Music Disc (wait)"),
            ("minecraft:music_disc_otherside", "Music Disc (otherside)"),
            ("minecraft:music_disc_5", "Music Disc (5)"),
            ("minecraft:music_disc_pigstep", "Music Disc (Pigstep)"),
            ("minecraft:music_disc_relic", "Music Disc (Relic)"),
            ("minecraft:music_disc_creator", "Music Disc (Creator)"),
            ("minecraft:music_disc_creator_music_box", "Music Disc (Creator Music Box)"),
            ("minecraft:music_disc_precipice", "Music Disc (Precipice)"),
            ("minecraft:music_disc_tears", "Music Disc (Tears)"),
            ("minecraft:music_disc_lava_chicken", "Music Disc (Lava Chicken)"),
        ];
        for (id, name) in discs {
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .components(
                        ComponentBuilder::new()
                            .max_stack_size(1)
                            .rarity(Rarity::Rare)
                            .jukebox_playable(id),
                    ),
            );
        }

        // Spawn eggs — MC 1.21.11 registers one `SpawnEggItem` per mob
        // (Items.java `registerSpawnEgg`); item id = `<mob>_spawn_egg`.
        for mob in SPAWN_EGG_MOBS {
            // MC display name: Title Case mob id + " Spawn Egg".
            let name = mob
                .split('_')
                .map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
                + " Spawn Egg";
            let id = format!("minecraft:{}_spawn_egg", mob);
            self.register(
                ItemId::new(&id),
                ItemProperties::item(&name, 64)
                    .components(ComponentBuilder::new().max_stack_size(64)),
            );
        }

        // Boat items
        let boats: Vec<(&str, &str)> = vec![
            ("minecraft:oak_boat", "Oak Boat"),
            ("minecraft:spruce_boat", "Spruce Boat"),
            ("minecraft:birch_boat", "Birch Boat"),
            ("minecraft:jungle_boat", "Jungle Boat"),
            ("minecraft:acacia_boat", "Acacia Boat"),
            ("minecraft:dark_oak_boat", "Dark Oak Boat"),
            ("minecraft:mangrove_boat", "Mangrove Boat"),
            ("minecraft:cherry_boat", "Cherry Boat"),
            ("minecraft:bamboo_raft", "Bamboo Raft"),
        ];
        for (id, name) in boats {
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .components(ComponentBuilder::new().max_stack_size(1)),
            );
        }

        // Minecart items
        let minecarts: Vec<(&str, &str)> = vec![
            ("minecraft:minecart", "Minecart"),
            ("minecraft:chest_minecart", "Minecart with Chest"),
            ("minecraft:furnace_minecart", "Minecart with Furnace"),
            ("minecraft:tnt_minecart", "Minecart with TNT"),
            ("minecraft:hopper_minecart", "Minecart with Hopper"),
        ];
        for (id, name) in minecarts {
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .components(ComponentBuilder::new().max_stack_size(1)),
            );
        }

        // Dyes
        let dyes: Vec<(&str, &str)> = vec![
            ("minecraft:white_dye", "White Dye"),
            ("minecraft:orange_dye", "Orange Dye"),
            ("minecraft:magenta_dye", "Magenta Dye"),
            ("minecraft:light_blue_dye", "Light Blue Dye"),
            ("minecraft:yellow_dye", "Yellow Dye"),
            ("minecraft:lime_dye", "Lime Dye"),
            ("minecraft:pink_dye", "Pink Dye"),
            ("minecraft:gray_dye", "Gray Dye"),
            ("minecraft:light_gray_dye", "Light Gray Dye"),
            ("minecraft:cyan_dye", "Cyan Dye"),
            ("minecraft:purple_dye", "Purple Dye"),
            ("minecraft:blue_dye", "Blue Dye"),
            ("minecraft:brown_dye", "Brown Dye"),
            ("minecraft:green_dye", "Green Dye"),
            ("minecraft:red_dye", "Red Dye"),
            ("minecraft:black_dye", "Black Dye"),
        ];
        for (id, name) in dyes {
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 64)
                    .components(ComponentBuilder::new().max_stack_size(64)),
            );
        }

        // Armor trim templates
        let trims: Vec<(&str, &str)> = vec![
            ("minecraft:sentry_armor_trim_smithing_template", "Sentry Armor Trim"),
            ("minecraft:dune_armor_trim_smithing_template", "Dune Armor Trim"),
            ("minecraft:coast_armor_trim_smithing_template", "Coast Armor Trim"),
            ("minecraft:wild_armor_trim_smithing_template", "Wild Armor Trim"),
            ("minecraft:ward_armor_trim_smithing_template", "Ward Armor Trim"),
            ("minecraft:eye_armor_trim_smithing_template", "Eye Armor Trim"),
            ("minecraft:vex_armor_trim_smithing_template", "Vex Armor Trim"),
            ("minecraft:tide_armor_trim_smithing_template", "Tide Armor Trim"),
            ("minecraft:snout_armor_trim_smithing_template", "Snout Armor Trim"),
            ("minecraft:rib_armor_trim_smithing_template", "Rib Armor Trim"),
            ("minecraft:spire_armor_trim_smithing_template", "Spire Armor Trim"),
            ("minecraft:wayfinder_armor_trim_smithing_template", "Wayfinder Armor Trim"),
            ("minecraft:shaper_armor_trim_smithing_template", "Shaper Armor Trim"),
            ("minecraft:silence_armor_trim_smithing_template", "Silence Armor Trim"),
            ("minecraft:raiser_armor_trim_smithing_template", "Raiser Armor Trim"),
            ("minecraft:host_armor_trim_smithing_template", "Host Armor Trim"),
            ("minecraft:flow_armor_trim_smithing_template", "Flow Armor Trim"),
            ("minecraft:bolt_armor_trim_smithing_template", "Bolt Armor Trim"),
        ];
        for (id, name) in trims {
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 64)
                    .components(
                        ComponentBuilder::new()
                            .max_stack_size(64)
                            .rarity(Rarity::Uncommon),
                    ),
            );
        }

        // Netherite upgrade template
        self.register(
            ItemId::new("minecraft:netherite_upgrade_smithing_template"),
            ItemProperties::item("Netherite Upgrade", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Uncommon),
                ),
        );

        // Banner patterns (MC Items.java `registerBannerPattern` set)
        let banner_patterns: Vec<(&str, &str)> = vec![
            ("minecraft:creeper_banner_pattern", "Creeper Charge Banner Pattern"),
            ("minecraft:skull_banner_pattern", "Skull Charge Banner Pattern"),
            ("minecraft:flower_banner_pattern", "Flower Charge Banner Pattern"),
            ("minecraft:mojang_banner_pattern", "Thing Banner Pattern"),
            ("minecraft:globe_banner_pattern", "Globe Banner Pattern"),
            ("minecraft:piglin_banner_pattern", "Snout Banner Pattern"),
            ("minecraft:flow_banner_pattern", "Flow Banner Pattern"),
            ("minecraft:guster_banner_pattern", "Guster Banner Pattern"),
            ("minecraft:field_masoned_banner_pattern", "Field Masoned Banner Pattern"),
            ("minecraft:bordure_indented_banner_pattern", "Bordure Indented Banner Pattern"),
        ];
        for (id, name) in banner_patterns {
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .components(ComponentBuilder::new().max_stack_size(1)),
            );
        }

        // Pottery sherds (MC Items.java `registerPotteryShard` set)
        const POTTERY_SHERDS: &[&str] = &[
            "angler", "archer", "arms_up", "blade", "brewer", "burn",
            "danger", "explorer", "flow", "friend", "guster", "heart",
            "heartbreak", "howl", "miner", "mourner", "plenty", "prize",
            "scrape", "sheaf", "shelter", "skull", "snort",
        ];
        for sherd in POTTERY_SHERDS {
            let name = sherd
                .split('_')
                .map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
                + " Pottery Sherd";
            self.register(
                ItemId::new(&format!("minecraft:{}_pottery_sherd", sherd)),
                ItemProperties::item(&name, 64)
                    .components(ComponentBuilder::new().max_stack_size(64)),
            );
        }

        // Empty map (MC `Items.MAP`; filled_map is registered separately).
        self.register(
            ItemId::new("minecraft:map"),
            ItemProperties::item("Empty Map", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Netherite ingot / scrap
        self.register(
            ItemId::new("minecraft:netherite_ingot"),
            ItemProperties::item("Netherite Ingot", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Uncommon)
                        .fire_resistant()
                        .damage_resistant("minecraft:is_fire"),
                ),
        );
        self.register(
            ItemId::new("minecraft:netherite_scrap"),
            ItemProperties::item("Netherite Scrap", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Uncommon)
                        .fire_resistant()
                        .damage_resistant("minecraft:is_fire"),
                ),
        );

        // Wolf armor
        self.register(
            ItemId::new("minecraft:wolf_armor"),
            ItemProperties::item("Wolf Armor", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(64)
                        .durability(64),
                ),
        );

        // Horse armor
        let horse_armors: Vec<(&str, &str)> = vec![
            ("minecraft:leather_horse_armor", "Leather Horse Armor"),
            ("minecraft:iron_horse_armor", "Iron Horse Armor"),
            ("minecraft:golden_horse_armor", "Golden Horse Armor"),
            ("minecraft:diamond_horse_armor", "Diamond Horse Armor"),
        ];
        for (id, name) in horse_armors {
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .components(ComponentBuilder::new().max_stack_size(1)),
            );
        }

        // Carrot on a stick / warped fungus on a stick
        self.register(
            ItemId::new("minecraft:carrot_on_a_stick"),
            ItemProperties::item("Carrot on a Stick", 1)
                .is_tool()
                .durability(25)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(25)
                        .durability(25),
                ),
        );
        self.register(
            ItemId::new("minecraft:warped_fungus_on_a_stick"),
            ItemProperties::item("Warped Fungus on a Stick", 1)
                .is_tool()
                .durability(100)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(100)
                        .durability(100),
                ),
        );

        // Cake — MC `registerBlock(Blocks.CAKE)` + `.stacksTo(1)`; eating is
        // block-side (`CakeBlock.useWithoutItem`), not an item use.
        self.register(
            ItemId::new("minecraft:cake"),
            ItemProperties::block("Cake", 138)
                .components(ComponentBuilder::new().max_stack_size(1)),
        );

        // Sugar cane / bamboo / etc (placeable items). Kelp and seagrass are
        // block items (registered in `block_items` above).
        let placeable: Vec<(&str, &str)> = vec![
            ("minecraft:sugar_cane", "Sugar Cane"),
            ("minecraft:bamboo", "Bamboo"),
            ("minecraft:cactus", "Cactus"),
            ("minecraft:vine", "Vine"),
            ("minecraft:lily_pad", "Lily Pad"),
            ("minecraft:sea_pickle", "Sea Pickle"),
            ("minecraft:sweet_berries", "Sweet Berries"),
            ("minecraft:glow_berries", "Glow Berries"),
        ];
        for (id, name) in placeable {
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 64)
                    .components(ComponentBuilder::new().max_stack_size(64)),
            );
        }

        // Sweet berries / glow berries are also food
        // (already registered above as placeable, override with food)
        self.register(
            ItemId::new("minecraft:sweet_berries"),
            ItemProperties::item("Sweet Berries", 64)
                .food(FoodProps::new(2, 0.1))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(2, 0.4, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );
        self.register(
            ItemId::new("minecraft:glow_berries"),
            ItemProperties::item("Glow Berries", 64)
                .food(FoodProps::new(2, 0.1))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(2, 0.4, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );

        // Mushroom stew / rabbit stew / beetroot soup
        let stews: Vec<(&str, &str, i32, f32)> = vec![
            ("minecraft:mushroom_stew", "Mushroom Stew", 6, 0.6),
            ("minecraft:rabbit_stew", "Rabbit Stew", 10, 0.6),
            ("minecraft:beetroot_soup", "Beetroot Soup", 6, 0.6),
        ];
        for (id, name, nutrition, sat_mod) in stews {
            let sat = nutrition as f32 * sat_mod * 2.0;
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 1)
                    .food(FoodProps::new(nutrition, sat_mod))
                    .components(
                        ComponentBuilder::new()
                            .max_stack_size(1)
                            .food(nutrition, sat, false)
                            .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat")
                            .use_remainder(ItemStack::new(ItemId::new("minecraft:bowl"), 1)),
                    ),
            );
        }

        // Bowl
        self.register(
            ItemId::new("minecraft:bowl"),
            ItemProperties::item("Bowl", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Suspicious stew
        self.register(
            ItemId::new("minecraft:suspicious_stew"),
            ItemProperties::item("Suspicious Stew", 1)
                .food(FoodProps::new(6, 0.6))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .food(6, 7.2, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat")
                        .use_remainder(ItemStack::new(ItemId::new("minecraft:bowl"), 1)),
                ),
        );

        // Cookie
        self.register(
            ItemId::new("minecraft:cookie"),
            ItemProperties::item("Cookie", 64)
                .food(FoodProps::new(2, 0.1))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(2, 0.4, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );

        // Melon slice
        self.register(
            ItemId::new("minecraft:melon_slice"),
            ItemProperties::item("Melon Slice", 64)
                .food(FoodProps::new(2, 0.3))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(2, 1.2, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );

        // Carrot / golden carrot / potato / baked potato / poisonous potato
        self.register(
            ItemId::new("minecraft:carrot"),
            ItemProperties::item("Carrot", 64)
                .food(FoodProps::new(3, 0.6))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(3, 3.6, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );
        self.register(
            ItemId::new("minecraft:golden_carrot"),
            ItemProperties::item("Golden Carrot", 64)
                .food(FoodProps::new(6, 1.2))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(6, 14.4, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );
        self.register(
            ItemId::new("minecraft:potato"),
            ItemProperties::item("Potato", 64)
                .food(FoodProps::new(1, 0.3))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(1, 0.6, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );
        self.register(
            ItemId::new("minecraft:baked_potato"),
            ItemProperties::item("Baked Potato", 64)
                .food(FoodProps::new(5, 0.6))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(5, 6.0, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );
        self.register(
            ItemId::new("minecraft:poisonous_potato"),
            ItemProperties::item("Poisonous Potato", 64)
                .food(FoodProps::new(2, 0.3))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(2, 1.2, false)
                        .consumable_with_effects(
                            1.6,
                            UseAnimation::Eat,
                            "minecraft:entity.generic.eat",
                            vec![ConsumeEffect::ApplyStatusEffects {
                                effects: vec![StatusEffectInstance {
                                    id: "minecraft:poison".to_string(),
                                    amplifier: 0,
                                    duration: 100,
                                    ambient: false,
                                    show_particles: true,
                                    show_icon: true,
                                }],
                                probability: 0.6,
                            }],
                        ),
                ),
        );

        // Beetroot
        self.register(
            ItemId::new("minecraft:beetroot"),
            ItemProperties::item("Beetroot", 64)
                .food(FoodProps::new(1, 0.6))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(1, 1.2, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );

        // Fish (raw + cooked)
        let fish: Vec<(&str, &str, i32, f32)> = vec![
            ("minecraft:cod", "Raw Cod", 2, 0.1),
            ("minecraft:cooked_cod", "Cooked Cod", 5, 0.6),
            ("minecraft:salmon", "Raw Salmon", 2, 0.1),
            ("minecraft:cooked_salmon", "Cooked Salmon", 6, 0.8),
            ("minecraft:tropical_fish", "Tropical Fish", 1, 0.1),
            ("minecraft:pufferfish", "Pufferfish", 1, 0.1),
        ];
        for (id, name, nutrition, sat_mod) in fish {
            let sat = nutrition as f32 * sat_mod * 2.0;
            self.register(
                ItemId::new(id),
                ItemProperties::item(name, 64)
                    .food(FoodProps::new(nutrition, sat_mod))
                    .components(
                        ComponentBuilder::new()
                            .max_stack_size(64)
                            .food(nutrition, sat, false)
                            .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                    ),
            );
        }

        // Rotten flesh already registered above

        // Spider eye
        self.register(
            ItemId::new("minecraft:spider_eye"),
            ItemProperties::item("Spider Eye", 64)
                .food(FoodProps::new(2, 0.8))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(2, 3.2, false)
                        .consumable_with_effects(
                            1.6,
                            UseAnimation::Eat,
                            "minecraft:entity.generic.eat",
                            vec![ConsumeEffect::ApplyStatusEffects {
                                effects: vec![StatusEffectInstance {
                                    id: "minecraft:poison".to_string(),
                                    amplifier: 0,
                                    duration: 100,
                                    ambient: false,
                                    show_particles: true,
                                    show_icon: true,
                                }],
                                probability: 1.0,
                            }],
                        ),
                ),
        );

        // Fermented spider eye
        self.register(
            ItemId::new("minecraft:fermented_spider_eye"),
            ItemProperties::item("Fermented Spider Eye", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Blaze rod / blaze powder
        self.register(
            ItemId::new("minecraft:blaze_rod"),
            ItemProperties::item("Blaze Rod", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );
        self.register(
            ItemId::new("minecraft:blaze_powder"),
            ItemProperties::item("Blaze Powder", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Ghast tear
        self.register(
            ItemId::new("minecraft:ghast_tear"),
            ItemProperties::item("Ghast Tear", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Gold nugget already registered
        // Nether wart
        self.register(
            ItemId::new("minecraft:nether_wart"),
            ItemProperties::item("Nether Wart", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Phantom membrane
        self.register(
            ItemId::new("minecraft:phantom_membrane"),
            ItemProperties::item("Phantom Membrane", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Rabbit hide / rabbit foot
        self.register(
            ItemId::new("minecraft:rabbit_hide"),
            ItemProperties::item("Rabbit Hide", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );
        self.register(
            ItemId::new("minecraft:rabbit_foot"),
            ItemProperties::item("Rabbit's Foot", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Rabbit (raw + cooked)
        self.register(
            ItemId::new("minecraft:rabbit"),
            ItemProperties::item("Raw Rabbit", 64)
                .food(FoodProps::new(3, 0.3))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(3, 1.8, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );
        self.register(
            ItemId::new("minecraft:cooked_rabbit"),
            ItemProperties::item("Cooked Rabbit", 64)
                .food(FoodProps::new(5, 0.6))
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .food(5, 6.0, false)
                        .consumable(1.6, UseAnimation::Eat, "minecraft:entity.generic.eat"),
                ),
        );

        // Scute / turtle shell
        self.register(
            ItemId::new("minecraft:turtle_scute"),
            ItemProperties::item("Turtle Scute", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );
        // Armadillo scute — shed by brushing adult armadillos (and dropped
        // from `armadillo_shed`); crafts into wolf armor.
        self.register(
            ItemId::new("minecraft:armadillo_scute"),
            ItemProperties::item("Armadillo Scute", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );
        self.register(
            ItemId::new("minecraft:turtle_helmet"),
            ItemProperties::item("Turtle Shell", 1)
                .armor(ArmorSlot::Helmet, 2, 0.0, 0.0, 25)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .max_damage(275)
                        .durability(275)
                        .armor(2, 0.0, 0.0)
                        .equippable(ArmorSlot::Helmet, "minecraft:item.armor.equip_turtle")
                        .enchantable(10)
                        .attribute_modifiers(
                            crate::component::armor_modifiers(2, 0.0, 0.0, ArmorSlot::Helmet),
                            true,
                        ),
                ),
        );

        // Nautilus shell / heart of the sea
        self.register(
            ItemId::new("minecraft:nautilus_shell"),
            ItemProperties::item("Nautilus Shell", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Uncommon),
                ),
        );
        self.register(
            ItemId::new("minecraft:heart_of_the_sea"),
            ItemProperties::item("Heart of the Sea", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Uncommon),
                ),
        );

        // Prismarine shard / crystals
        self.register(
            ItemId::new("minecraft:prismarine_shard"),
            ItemProperties::item("Prismarine Shard", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );
        self.register(
            ItemId::new("minecraft:prismarine_crystals"),
            ItemProperties::item("Prismarine Crystals", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Ink sac / glow ink sac
        self.register(
            ItemId::new("minecraft:ink_sac"),
            ItemProperties::item("Ink Sac", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );
        self.register(
            ItemId::new("minecraft:glow_ink_sac"),
            ItemProperties::item("Glow Ink Sac", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Slime ball
        self.register(
            ItemId::new("minecraft:slime_ball"),
            ItemProperties::item("Slimeball", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Magma cream
        self.register(
            ItemId::new("minecraft:magma_cream"),
            ItemProperties::item("Magma Cream", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Ender eye already registered

        // Glistering melon slice
        self.register(
            ItemId::new("minecraft:glistering_melon_slice"),
            ItemProperties::item("Glistering Melon Slice", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Dragon breath
        self.register(
            ItemId::new("minecraft:dragon_breath"),
            ItemProperties::item("Dragon's Breath", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Uncommon),
                ),
        );

        // Shulker shell
        self.register(
            ItemId::new("minecraft:shulker_shell"),
            ItemProperties::item("Shulker Shell", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Totem already registered

        // Iron / gold / copper / diamond / emerald / lapis / redstone / coal already registered

        // Amethyst shard
        self.register(
            ItemId::new("minecraft:amethyst_shard"),
            ItemProperties::item("Amethyst Shard", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Echo shard
        self.register(
            ItemId::new("minecraft:echo_shard"),
            ItemProperties::item("Echo Shard", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Uncommon),
                ),
        );

        // Disc fragment
        self.register(
            ItemId::new("minecraft:disc_fragment_5"),
            ItemProperties::item("Disc Fragment (5)", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Uncommon),
                ),
        );

        // Pottery sherds
        let sherds: Vec<&str> = vec![
            "angler", "archer", "arms_up", "blade", "brewer", "burn", "danger",
            "explorer", "flow", "friend", "guster", "heart", "heartbreak", "howl",
            "miner", "mourner", "plenty", "prize", "scrape", "sheaf", "shelter",
            "skull", "snort",
        ];
        for sherd in sherds {
            let id = format!("minecraft:{}_pottery_sherd", sherd);
            let name = format!(
                "{} Pottery Sherd",
                sherd.split('_').map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        None => String::new(),
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    }
                }).collect::<Vec<_>>().join(" ")
            );
            self.register(
                ItemId::new(&id),
                ItemProperties::item(&name, 64)
                    .components(
                        ComponentBuilder::new()
                            .max_stack_size(64)
                            .rarity(Rarity::Uncommon),
                    ),
            );
        }

        // Banner patterns
        let patterns: Vec<&str> = vec![
            "flower", "creeper", "skull", "mojang", "globe", "piglin", "flow", "guster",
        ];
        for pattern in patterns {
            let id = format!("minecraft:{}_banner_pattern", pattern);
            let name = format!(
                "{} Banner Pattern",
                pattern.split('_').map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        None => String::new(),
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    }
                }).collect::<Vec<_>>().join(" ")
            );
            self.register(
                ItemId::new(&id),
                ItemProperties::item(&name, 1)
                    .components(
                        ComponentBuilder::new()
                            .max_stack_size(1)
                            .rarity(Rarity::Uncommon),
                    ),
            );
        }

        // Bundle
        self.register(
            ItemId::new("minecraft:bundle"),
            ItemProperties::item("Bundle", 1)
                .components(ComponentBuilder::new().max_stack_size(1)),
        );

        // Debug stick
        self.register(
            ItemId::new("minecraft:debug_stick"),
            ItemProperties::item("Debug Stick", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .rarity(Rarity::Epic),
                ),
        );

        // Command block minecart
        self.register(
            ItemId::new("minecraft:command_block_minecart"),
            ItemProperties::item("Minecart with Command Block", 1)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(1)
                        .rarity(Rarity::Epic),
                ),
        );

        // End crystal
        self.register(
            ItemId::new("minecraft:end_crystal"),
            ItemProperties::item("End Crystal", 64)
                .components(
                    ComponentBuilder::new()
                        .max_stack_size(64)
                        .rarity(Rarity::Rare),
                ),
        );

        // Armor stand
        self.register(
            ItemId::new("minecraft:armor_stand"),
            ItemProperties::item("Armor Stand", 16)
                .components(ComponentBuilder::new().max_stack_size(16)),
        );

        // Item frame / glow item frame
        self.register(
            ItemId::new("minecraft:item_frame"),
            ItemProperties::item("Item Frame", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );
        self.register(
            ItemId::new("minecraft:glow_item_frame"),
            ItemProperties::item("Glow Item Frame", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Painting
        self.register(
            ItemId::new("minecraft:painting"),
            ItemProperties::item("Painting", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );

        // Leash already registered

        // All banners (16 colors)
        let colors: Vec<&str> = vec![
            "white", "orange", "magenta", "light_blue", "yellow", "lime",
            "pink", "gray", "light_gray", "cyan", "purple", "blue",
            "brown", "green", "red", "black",
        ];
        for color in &colors {
            let id = format!("minecraft:{}_banner", color);
            let name = format!(
                "{} Banner",
                color.split('_').map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        None => String::new(),
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    }
                }).collect::<Vec<_>>().join(" ")
            );
            self.register(
                ItemId::new(&id),
                ItemProperties::item(&name, 16)
                    .components(ComponentBuilder::new().max_stack_size(16)),
            );
        }

        // All beds (16 colors)
        for color in &colors {
            let id = format!("minecraft:{}_bed", color);
            let name = format!(
                "{} Bed",
                color.split('_').map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        None => String::new(),
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    }
                }).collect::<Vec<_>>().join(" ")
            );
            self.register(
                ItemId::new(&id),
                ItemProperties::item(&name, 1)
                    .components(ComponentBuilder::new().max_stack_size(1)),
            );
        }

        // All candles (16 colors + plain)
        self.register(
            ItemId::new("minecraft:candle"),
            ItemProperties::item("Candle", 64)
                .components(ComponentBuilder::new().max_stack_size(64)),
        );
        for color in &colors {
            let id = format!("minecraft:{}_candle", color);
            let name = format!(
                "{} Candle",
                color.split('_').map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        None => String::new(),
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    }
                }).collect::<Vec<_>>().join(" ")
            );
            self.register(
                ItemId::new(&id),
                ItemProperties::item(&name, 64)
                    .components(ComponentBuilder::new().max_stack_size(64)),
            );
        }

        // All shulker boxes (16 colors + plain)
        self.register(
            ItemId::new("minecraft:shulker_box"),
            ItemProperties::item("Shulker Box", 1)
                .components(ComponentBuilder::new().max_stack_size(1)),
        );
        for color in &colors {
            let id = format!("minecraft:{}_shulker_box", color);
            let name = format!(
                "{} Shulker Box",
                color.split('_').map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        None => String::new(),
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    }
                }).collect::<Vec<_>>().join(" ")
            );
            self.register(
                ItemId::new(&id),
                ItemProperties::item(&name, 1)
                    .components(ComponentBuilder::new().max_stack_size(1)),
            );
        }

        // All concrete / concrete powder / terracotta / glazed terracotta / wool / carpet (16 colors)
        for color in &colors {
            for (suffix, display) in [
                ("concrete", "Concrete"),
                ("concrete_powder", "Concrete Powder"),
                ("terracotta", "Terracotta"),
                ("glazed_terracotta", "Glazed Terracotta"),
                ("wool", "Wool"),
                ("carpet", "Carpet"),
                ("stained_glass", "Stained Glass"),
                ("stained_glass_pane", "Stained Glass Pane"),
            ] {
                let id = format!("minecraft:{}_{}", color, suffix);
                let name = format!(
                    "{} {}",
                    color.split('_').map(|w| {
                        let mut c = w.chars();
                        match c.next() {
                            None => String::new(),
                            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                        }
                    }).collect::<Vec<_>>().join(" "),
                    display
                );
                self.register(
                    ItemId::new(&id),
                    ItemProperties::item(&name, 64)
                        .components(ComponentBuilder::new().max_stack_size(64)),
                );
            }
        }
    }
}

impl Default for ItemRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_item_stack_merge() {
        let mut stack = ItemStack::new(ItemId::new("minecraft:stone"), 32);
        let other = ItemStack::new(ItemId::new("minecraft:stone"), 48);

        let remainder = stack.merge(&other);

        assert_eq!(stack.count, 64);
        assert_eq!(remainder.count, 16);
        assert_eq!(remainder.item, ItemId::new("minecraft:stone"));
    }

    #[test]
    fn test_item_stack_merge_different_items() {
        let mut stack = ItemStack::new(ItemId::new("minecraft:stone"), 32);
        let other = ItemStack::new(ItemId::new("minecraft:dirt"), 48);

        let remainder = stack.merge(&other);

        assert_eq!(stack.count, 32);
        assert_eq!(remainder.count, 48);
        assert_eq!(remainder.item, ItemId::new("minecraft:dirt"));
    }

    #[test]
    fn test_item_stack_split() {
        let mut stack = ItemStack::new(ItemId::new("minecraft:stone"), 32);
        let split = stack.split(16);

        assert_eq!(stack.count, 16);
        assert_eq!(split.count, 16);
    }

    #[test]
    fn test_item_stack_split_all() {
        let mut stack = ItemStack::new(ItemId::new("minecraft:stone"), 32);
        let split = stack.split(64);

        assert!(stack.is_empty());
        assert_eq!(split.count, 32);
    }

    #[test]
    fn test_item_registry() {
        let registry = ItemRegistry::new();

        // Check block item.
        let stone_id = ItemId::new("minecraft:stone");
        let stone_props = registry.get(&stone_id).expect("stone should exist");
        assert_eq!(stone_props.name, "Stone");
        assert_eq!(stone_props.block_id, Some(1));
        assert_eq!(stone_props.max_stack_size, 64);

        // Check tool item.
        let pickaxe_id = ItemId::new("minecraft:iron_pickaxe");
        let pickaxe_props = registry.get(&pickaxe_id).expect("iron pickaxe should exist");
        assert!(pickaxe_props.is_tool);
        assert_eq!(pickaxe_props.max_stack_size, 1);

        // Check food item.
        let bread_id = ItemId::new("minecraft:bread");
        let bread_props = registry.get(&bread_id).expect("bread should exist");
        assert!(bread_props.is_food);

        // Check block-to-item mapping.
        let item_for_stone = registry.item_for_block(1).expect("block 1 should have item");
        assert_eq!(item_for_stone, &stone_id);
    }

    #[test]
    fn test_item_id_path() {
        let id = ItemId::new("minecraft:stone");
        assert_eq!(id.path(), "stone");

        let id = ItemId::new("minecraft:iron_pickaxe");
        assert_eq!(id.path(), "iron_pickaxe");
    }

    #[test]
    fn test_mc_item_attributes() {
        let r = ItemRegistry::new();
        let get = |id: &str| r.get(&ItemId::new(id)).expect("item exists").clone();

        // Swords: damage 4-8, speed 1.6.
        let iron_sword = get("minecraft:iron_sword");
        assert_eq!(iron_sword.attack_damage, 6.0);
        assert_eq!(iron_sword.attack_speed, 1.6);
        assert!(iron_sword.is_sword());
        assert_eq!(get("minecraft:diamond_sword").attack_damage, 7.0);
        assert_eq!(get("minecraft:netherite_sword").attack_damage, 8.0);
        assert_eq!(get("minecraft:wooden_sword").attack_damage, 4.0);

        // Pickaxe / axe.
        assert_eq!(get("minecraft:iron_pickaxe").attack_damage, 4.0);
        assert_eq!(get("minecraft:iron_pickaxe").attack_speed, 1.2);
        assert_eq!(get("minecraft:diamond_axe").attack_damage, 9.0);

        // Durability from tier.
        assert_eq!(get("minecraft:iron_sword").durability, 250);
        assert_eq!(get("minecraft:diamond_pickaxe").durability, 1561);

        // Armor points / toughness / knockback.
        assert_eq!(get("minecraft:iron_helmet").armor, 2);
        let diamond_chest = get("minecraft:diamond_chestplate");
        assert_eq!(diamond_chest.armor, 8);
        assert_eq!(diamond_chest.armor_toughness, 2.0);
        assert_eq!(get("minecraft:netherite_boots").knockback_resistance, 0.1);
        // Armor durability = unit * base (diamond chestplate 16 * 33).
        assert_eq!(diamond_chest.durability, 528);

        // Food.
        let bread = get("minecraft:bread");
        assert_eq!(bread.food.unwrap().nutrition, 5);
        assert!(!bread.food.unwrap().always_eat);
        assert!(get("minecraft:golden_apple").food.unwrap().always_eat);
    }
}
