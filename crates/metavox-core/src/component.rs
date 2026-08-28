//! Data component system — MC 1.21.11 `DataComponentType` / `DataComponentMap`.
//!
//! Each item type registers default components; each ItemStack can override them.
//! Game logic reads components to determine behavior (damage, food, tool, etc.).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::item::{ArmorSlot, FoodProps};

// ---------------------------------------------------------------------------
// Component type identifiers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ComponentType {
    // Core
    MaxStackSize,
    MaxDamage,
    Damage,
    Unbreakable,
    CustomName,
    ItemName,
    Lore,
    Rarity,
    RepairCost,
    CreativeSlotLock,
    EnchantmentGlintOverride,
    HideAdditionalTooltip,
    TooltipDisplay,
    FireResistant,
    UseRemainder,

    // Combat / tools
    Weapon,
    Tool,
    Armor,
    Equippable,
    Durability,
    AttributeModifiers,
    Enchantments,
    StoredEnchantments,
    Enchantable,
    BlocksAttacks,
    KineticWeapon,
    PiercingWeapon,
    DeathProtection,

    // Consumables
    Food,
    Consumable,
    UseCooldown,
    PotionContents,
    OminousBottleAmplifier,

    // Appearance
    CustomModelData,
    DyedColor,
    Trim,
    MapColor,

    // Containers / storage
    BundleContents,
    Container,
    ChargedProjectiles,

    // Written content
    WrittenBookContent,
    WritableBookContent,

    // Map
    MapId,
    MapDecorations,
    MapPostProcessing,

    // Fireworks
    FireworkExplosion,
    Fireworks,
    PotDecorations,

    // Misc
    JukeboxPlayable,
    Recipable,
    Glider,
    LodestoneTracker,
    DamageResistant,

    // Creative-tab variants (1.21.11 creative inventory entries)
    Instrument,
    PaintingVariant,
    LightLevel,
    SuspiciousStewEffects,
}

// ---------------------------------------------------------------------------
// Component value types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponComponent {
    pub damage: f32,
    pub attack_speed: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolRule {
    pub blocks: Vec<String>,
    pub speed: Option<f32>,
    pub correct_for_drops: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolComponent {
    pub rules: Vec<ToolRule>,
    pub default_mining_speed: f32,
    pub damage_per_block: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArmorComponent {
    pub defense: i32,
    pub toughness: f32,
    pub knockback_resistance: f32,
    pub trim: Option<ArmorTrim>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArmorTrim {
    pub material: String,
    pub pattern: String,
    pub show_in_tooltip: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EquippableComponent {
    pub slot: ArmorSlot,
    pub swappable: bool,
    pub damage_on_hurt: bool,
    pub equip_sound: String,
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DurabilityComponent {
    pub max_durability: i32,
    pub damage: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttributeModifier {
    pub id: String,
    pub attribute: String,
    pub amount: f64,
    pub operation: ModifierOperation,
    pub slot: Option<AttributeSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModifierOperation {
    AddValue,
    AddMultipliedBase,
    AddMultipliedTotal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AttributeSlot {
    Mainhand,
    Offhand,
    Hand,
    Feet,
    Legs,
    Chest,
    Head,
    Armor,
    Any,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttributeModifiersComponent {
    pub modifiers: Vec<AttributeModifier>,
    pub show_in_tooltip: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnchantmentsComponent {
    pub enchantments: HashMap<String, i32>,
    pub show_in_tooltip: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConsumableComponent {
    pub consume_seconds: f32,
    pub animation: UseAnimation,
    pub sound: String,
    pub has_consume_particles: bool,
    pub on_consume_effects: Vec<ConsumeEffect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UseAnimation {
    None,
    Eat,
    Drink,
    Block,
    Bow,
    Crossbow,
    Spear,
    Spyglass,
    Brush,
    Bundle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ConsumeEffect {
    ApplyStatusEffects {
        effects: Vec<StatusEffectInstance>,
        probability: f32,
    },
    TeleportRandomly {
        diameter: f32,
    },
    PlaySound {
        sound: String,
    },
    ClearAllStatusEffects,
    RemoveStatusEffects {
        effects: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusEffectInstance {
    pub id: String,
    pub amplifier: i32,
    pub duration: i32,
    pub ambient: bool,
    pub show_particles: bool,
    pub show_icon: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoodComponent {
    pub nutrition: i32,
    pub saturation: f32,
    pub can_always_eat: bool,
    pub eat_seconds: f32,
    pub effects: Vec<StatusEffectInstance>,
}

impl FoodComponent {
    pub fn from_props(props: &FoodProps) -> Self {
        FoodComponent {
            nutrition: props.nutrition,
            saturation: props.saturation(),
            can_always_eat: props.always_eat,
            eat_seconds: 1.6,
            effects: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UseCooldownComponent {
    pub seconds: f32,
    pub cooldown_group: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PotionContentsComponent {
    pub potion: Option<String>,
    pub custom_color: Option<u32>,
    pub custom_effects: Vec<StatusEffectInstance>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlocksAttacksComponent {
    pub block_delay_seconds: f32,
    pub disable_cooldown_scale: f32,
    pub damage_disable_duration: f32,
    pub item_damage_per_attack: i32,
    pub bypassed_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KineticWeaponComponent {
    pub bonus_damage_per_block: f32,
    pub max_bonus_damage: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PiercingWeaponComponent {
    pub armor_penetration: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeathProtectionComponent {
    pub death_effects: Vec<ConsumeEffect>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DyedColorComponent {
    pub rgb: u32,
    pub show_in_tooltip: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrimComponent {
    pub material: String,
    pub pattern: String,
    pub show_in_tooltip: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleContentsComponent {
    pub items: Vec<crate::item::ItemStack>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContainerSlot {
    pub slot: i32,
    pub item: crate::item::ItemStack,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContainerComponent {
    pub items: Vec<ContainerSlot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChargedProjectilesComponent {
    pub projectiles: Vec<crate::item::ItemStack>,
}

/// MC `PotDecorations` — the four sherd/brick items decorating a decorated
/// pot, stored as the item's `minecraft:pot_decorations` component. `back` /
/// `left` / `right` / `front` follow `DecoratedPotRecipe.assemble` (the
/// diamond slots top / left / right / bottom).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PotDecorationsComponent {
    pub back: Option<crate::item::ItemId>,
    pub left: Option<crate::item::ItemId>,
    pub right: Option<crate::item::ItemId>,
    pub front: Option<crate::item::ItemId>,
}

impl PotDecorationsComponent {
    pub fn is_empty(&self) -> bool {
        self.back.is_none() && self.left.is_none() && self.right.is_none() && self.front.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FireworkExplosionComponent {
    pub shape: FireworkShape,
    pub colors: Vec<u32>,
    pub fade_colors: Vec<u32>,
    pub has_trail: bool,
    pub has_twinkle: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FireworkShape {
    SmallBall,
    LargeBall,
    Star,
    Creeper,
    Burst,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FireworksComponent {
    pub flight_duration: i32,
    pub explosions: Vec<FireworkExplosionComponent>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WrittenBookPage {
    pub text: String,
    pub filtered: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WrittenBookContentComponent {
    pub title: String,
    pub filtered_title: Option<String>,
    pub author: String,
    pub generation: i32,
    pub pages: Vec<WrittenBookPage>,
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WritableBookContentComponent {
    pub pages: Vec<String>,
    pub filtered_pages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapDecorationsComponent {
    pub decorations: HashMap<String, MapDecoration>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapDecoration {
    pub decoration_type: String,
    pub x: f64,
    pub z: f64,
    pub rotation: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LodestoneTrackerComponent {
    pub target: Option<LodestoneTarget>,
    pub tracked: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LodestoneTarget {
    pub dimension: String,
    pub pos: [i32; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TooltipDisplayComponent {
    pub hidden_components: Vec<ComponentType>,
    pub tooltip_style: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DamageResistantComponent {
    pub types: String,
}

// ---------------------------------------------------------------------------
// Component value enum — wraps all typed component data
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ComponentValue {
    Int(i32),
    Float(f32),
    Bool(bool),
    Str(String),
    Rarity(Rarity),
    Weapon(WeaponComponent),
    Tool(ToolComponent),
    Armor(ArmorComponent),
    Equippable(EquippableComponent),
    Durability(DurabilityComponent),
    AttributeModifiers(AttributeModifiersComponent),
    Enchantments(EnchantmentsComponent),
    StoredEnchantments(EnchantmentsComponent),
    Consumable(ConsumableComponent),
    Food(FoodComponent),
    UseCooldown(UseCooldownComponent),
    PotionContents(PotionContentsComponent),
    BlocksAttacks(BlocksAttacksComponent),
    KineticWeapon(KineticWeaponComponent),
    PiercingWeapon(PiercingWeaponComponent),
    DeathProtection(DeathProtectionComponent),
    DyedColor(DyedColorComponent),
    Trim(TrimComponent),
    BundleContents(BundleContentsComponent),
    Container(ContainerComponent),
    ChargedProjectiles(ChargedProjectilesComponent),
    FireworkExplosion(FireworkExplosionComponent),
    Fireworks(FireworksComponent),
    PotDecorations(PotDecorationsComponent),
    WrittenBookContent(WrittenBookContentComponent),
    WritableBookContent(WritableBookContentComponent),
    MapDecorations(MapDecorationsComponent),
    LodestoneTracker(LodestoneTrackerComponent),
    TooltipDisplay(TooltipDisplayComponent),
    DamageResistant(DamageResistantComponent),
    Lore(Vec<String>),
    Unbreakable { show_in_tooltip: bool },
    Enchantable(i32),
    OminousBottleAmplifier(i32),
    MapId(i32),
    MapPostProcessing(crate::map::MapPostProcessing),
    MapColor(u32),
    CustomModelData(i32),
    JukeboxPlayable(String),
    Glider,
    Recipable,
    FireResistant,
    UseRemainder(crate::item::ItemStack),
    Instrument(String),
    PaintingVariant(String),
    LightLevel(i32),
    SuspiciousStewEffects(Vec<SuspiciousStewEffect>),
}

/// One effect entry of a suspicious stew (MC `SuspiciousStewEffects.Entry`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SuspiciousStewEffect {
    /// Mob effect id (e.g. `minecraft:saturation`).
    pub effect: String,
    /// Duration in ticks.
    pub duration: i32,
}

// ---------------------------------------------------------------------------
// DataComponentMap
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DataComponentMap {
    components: HashMap<ComponentType, ComponentValue>,
}

impl DataComponentMap {
    pub fn new() -> Self {
        Self { components: HashMap::new() }
    }

    pub fn get(&self, ty: ComponentType) -> Option<&ComponentValue> {
        self.components.get(&ty)
    }

    pub fn set(&mut self, ty: ComponentType, value: ComponentValue) {
        self.components.insert(ty, value);
    }

    pub fn remove(&mut self, ty: ComponentType) -> Option<ComponentValue> {
        self.components.remove(&ty)
    }

    pub fn contains(&self, ty: ComponentType) -> bool {
        self.components.contains_key(&ty)
    }

    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }

    pub fn len(&self) -> usize {
        self.components.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ComponentType, &ComponentValue)> {
        self.components.iter()
    }

    // -- Typed accessors --

    pub fn get_int(&self, ty: ComponentType) -> Option<i32> {
        match self.get(ty) {
            Some(ComponentValue::Int(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_float(&self, ty: ComponentType) -> Option<f32> {
        match self.get(ty) {
            Some(ComponentValue::Float(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_bool(&self, ty: ComponentType) -> Option<bool> {
        match self.get(ty) {
            Some(ComponentValue::Bool(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn get_str(&self, ty: ComponentType) -> Option<&str> {
        match self.get(ty) {
            Some(ComponentValue::Str(v)) => Some(v.as_str()),
            _ => None,
        }
    }

    pub fn max_stack_size(&self) -> Option<i32> {
        self.get_int(ComponentType::MaxStackSize)
    }

    pub fn max_damage(&self) -> Option<i32> {
        self.get_int(ComponentType::MaxDamage)
    }

    pub fn damage(&self) -> Option<i32> {
        self.get_int(ComponentType::Damage)
    }

    pub fn is_unbreakable(&self) -> bool {
        self.contains(ComponentType::Unbreakable)
    }

    pub fn rarity(&self) -> Option<&Rarity> {
        match self.get(ComponentType::Rarity) {
            Some(ComponentValue::Rarity(r)) => Some(r),
            _ => None,
        }
    }

    pub fn weapon(&self) -> Option<&WeaponComponent> {
        match self.get(ComponentType::Weapon) {
            Some(ComponentValue::Weapon(w)) => Some(w),
            _ => None,
        }
    }

    pub fn tool(&self) -> Option<&ToolComponent> {
        match self.get(ComponentType::Tool) {
            Some(ComponentValue::Tool(t)) => Some(t),
            _ => None,
        }
    }

    pub fn armor(&self) -> Option<&ArmorComponent> {
        match self.get(ComponentType::Armor) {
            Some(ComponentValue::Armor(a)) => Some(a),
            _ => None,
        }
    }

    pub fn equippable(&self) -> Option<&EquippableComponent> {
        match self.get(ComponentType::Equippable) {
            Some(ComponentValue::Equippable(e)) => Some(e),
            _ => None,
        }
    }

    pub fn durability(&self) -> Option<&DurabilityComponent> {
        match self.get(ComponentType::Durability) {
            Some(ComponentValue::Durability(d)) => Some(d),
            _ => None,
        }
    }

    pub fn attribute_modifiers(&self) -> Option<&AttributeModifiersComponent> {
        match self.get(ComponentType::AttributeModifiers) {
            Some(ComponentValue::AttributeModifiers(a)) => Some(a),
            _ => None,
        }
    }

    pub fn enchantments(&self) -> Option<&EnchantmentsComponent> {
        match self.get(ComponentType::Enchantments) {
            Some(ComponentValue::Enchantments(e)) => Some(e),
            _ => None,
        }
    }

    pub fn stored_enchantments(&self) -> Option<&EnchantmentsComponent> {
        match self.get(ComponentType::StoredEnchantments) {
            Some(ComponentValue::StoredEnchantments(e)) => Some(e),
            _ => None,
        }
    }

    pub fn food(&self) -> Option<&FoodComponent> {
        match self.get(ComponentType::Food) {
            Some(ComponentValue::Food(f)) => Some(f),
            _ => None,
        }
    }

    pub fn consumable(&self) -> Option<&ConsumableComponent> {
        match self.get(ComponentType::Consumable) {
            Some(ComponentValue::Consumable(c)) => Some(c),
            _ => None,
        }
    }

    pub fn use_cooldown(&self) -> Option<&UseCooldownComponent> {
        match self.get(ComponentType::UseCooldown) {
            Some(ComponentValue::UseCooldown(c)) => Some(c),
            _ => None,
        }
    }

    pub fn potion_contents(&self) -> Option<&PotionContentsComponent> {
        match self.get(ComponentType::PotionContents) {
            Some(ComponentValue::PotionContents(p)) => Some(p),
            _ => None,
        }
    }

    pub fn blocks_attacks(&self) -> Option<&BlocksAttacksComponent> {
        match self.get(ComponentType::BlocksAttacks) {
            Some(ComponentValue::BlocksAttacks(b)) => Some(b),
            _ => None,
        }
    }

    pub fn kinetic_weapon(&self) -> Option<&KineticWeaponComponent> {
        match self.get(ComponentType::KineticWeapon) {
            Some(ComponentValue::KineticWeapon(k)) => Some(k),
            _ => None,
        }
    }

    pub fn piercing_weapon(&self) -> Option<&PiercingWeaponComponent> {
        match self.get(ComponentType::PiercingWeapon) {
            Some(ComponentValue::PiercingWeapon(p)) => Some(p),
            _ => None,
        }
    }

    pub fn death_protection(&self) -> Option<&DeathProtectionComponent> {
        match self.get(ComponentType::DeathProtection) {
            Some(ComponentValue::DeathProtection(d)) => Some(d),
            _ => None,
        }
    }

    pub fn dyed_color(&self) -> Option<&DyedColorComponent> {
        match self.get(ComponentType::DyedColor) {
            Some(ComponentValue::DyedColor(d)) => Some(d),
            _ => None,
        }
    }

    pub fn trim(&self) -> Option<&TrimComponent> {
        match self.get(ComponentType::Trim) {
            Some(ComponentValue::Trim(t)) => Some(t),
            _ => None,
        }
    }

    pub fn bundle_contents(&self) -> Option<&BundleContentsComponent> {
        match self.get(ComponentType::BundleContents) {
            Some(ComponentValue::BundleContents(b)) => Some(b),
            _ => None,
        }
    }

    pub fn container(&self) -> Option<&ContainerComponent> {
        match self.get(ComponentType::Container) {
            Some(ComponentValue::Container(c)) => Some(c),
            _ => None,
        }
    }

    pub fn charged_projectiles(&self) -> Option<&ChargedProjectilesComponent> {
        match self.get(ComponentType::ChargedProjectiles) {
            Some(ComponentValue::ChargedProjectiles(c)) => Some(c),
            _ => None,
        }
    }

    pub fn firework_explosion(&self) -> Option<&FireworkExplosionComponent> {
        match self.get(ComponentType::FireworkExplosion) {
            Some(ComponentValue::FireworkExplosion(f)) => Some(f),
            _ => None,
        }
    }

    pub fn fireworks(&self) -> Option<&FireworksComponent> {
        match self.get(ComponentType::Fireworks) {
            Some(ComponentValue::Fireworks(f)) => Some(f),
            _ => None,
        }
    }

    pub fn written_book(&self) -> Option<&WrittenBookContentComponent> {
        match self.get(ComponentType::WrittenBookContent) {
            Some(ComponentValue::WrittenBookContent(w)) => Some(w),
            _ => None,
        }
    }

    pub fn writable_book(&self) -> Option<&WritableBookContentComponent> {
        match self.get(ComponentType::WritableBookContent) {
            Some(ComponentValue::WritableBookContent(w)) => Some(w),
            _ => None,
        }
    }

    pub fn map_decorations(&self) -> Option<&MapDecorationsComponent> {
        match self.get(ComponentType::MapDecorations) {
            Some(ComponentValue::MapDecorations(m)) => Some(m),
            _ => None,
        }
    }

    pub fn lodestone_tracker(&self) -> Option<&LodestoneTrackerComponent> {
        match self.get(ComponentType::LodestoneTracker) {
            Some(ComponentValue::LodestoneTracker(l)) => Some(l),
            _ => None,
        }
    }

    pub fn tooltip_display(&self) -> Option<&TooltipDisplayComponent> {
        match self.get(ComponentType::TooltipDisplay) {
            Some(ComponentValue::TooltipDisplay(t)) => Some(t),
            _ => None,
        }
    }

    pub fn damage_resistant(&self) -> Option<&DamageResistantComponent> {
        match self.get(ComponentType::DamageResistant) {
            Some(ComponentValue::DamageResistant(d)) => Some(d),
            _ => None,
        }
    }

    pub fn lore(&self) -> Option<&Vec<String>> {
        match self.get(ComponentType::Lore) {
            Some(ComponentValue::Lore(l)) => Some(l),
            _ => None,
        }
    }

    pub fn enchantable(&self) -> Option<i32> {
        match self.get(ComponentType::Enchantable) {
            Some(ComponentValue::Enchantable(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn ominous_bottle_amplifier(&self) -> Option<i32> {
        match self.get(ComponentType::OminousBottleAmplifier) {
            Some(ComponentValue::OminousBottleAmplifier(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn map_id(&self) -> Option<i32> {
        match self.get(ComponentType::MapId) {
            Some(ComponentValue::MapId(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn map_post_processing(&self) -> Option<crate::map::MapPostProcessing> {
        match self.get(ComponentType::MapPostProcessing) {
            Some(ComponentValue::MapPostProcessing(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn custom_model_data(&self) -> Option<i32> {
        match self.get(ComponentType::CustomModelData) {
            Some(ComponentValue::CustomModelData(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn is_glider(&self) -> bool {
        self.contains(ComponentType::Glider)
    }

    pub fn is_recipable(&self) -> bool {
        self.contains(ComponentType::Recipable)
    }

    pub fn is_fire_resistant(&self) -> bool {
        self.contains(ComponentType::FireResistant)
    }

    pub fn use_remainder(&self) -> Option<&crate::item::ItemStack> {
        match self.get(ComponentType::UseRemainder) {
            Some(ComponentValue::UseRemainder(s)) => Some(s),
            _ => None,
        }
    }

    pub fn jukebox_playable(&self) -> Option<&str> {
        match self.get(ComponentType::JukeboxPlayable) {
            Some(ComponentValue::JukeboxPlayable(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Merge another map on top of this one (other overrides self).
    pub fn merge_from(&mut self, other: &DataComponentMap) {
        for (ty, val) in &other.components {
            self.components.insert(*ty, val.clone());
        }
    }

    /// Returns true if the two maps are identical (for stack merging).
    pub fn same_components(&self, other: &DataComponentMap) -> bool {
        self.components == other.components
    }
}

// ---------------------------------------------------------------------------
// Builder for constructing default component maps per item type
// ---------------------------------------------------------------------------

pub struct ComponentBuilder {
    map: DataComponentMap,
}

impl ComponentBuilder {
    pub fn new() -> Self {
        Self { map: DataComponentMap::new() }
    }

    pub fn max_stack_size(mut self, size: i32) -> Self {
        self.map.set(ComponentType::MaxStackSize, ComponentValue::Int(size));
        self
    }

    pub fn max_damage(mut self, damage: i32) -> Self {
        self.map.set(ComponentType::MaxDamage, ComponentValue::Int(damage));
        self
    }

    pub fn rarity(mut self, rarity: Rarity) -> Self {
        self.map.set(ComponentType::Rarity, ComponentValue::Rarity(rarity));
        self
    }

    pub fn weapon(mut self, damage: f32, attack_speed: f32) -> Self {
        self.map.set(
            ComponentType::Weapon,
            ComponentValue::Weapon(WeaponComponent { damage, attack_speed }),
        );
        self
    }

    pub fn tool(mut self, default_speed: f32, damage_per_block: i32) -> Self {
        self.map.set(
            ComponentType::Tool,
            ComponentValue::Tool(ToolComponent {
                rules: Vec::new(),
                default_mining_speed: default_speed,
                damage_per_block,
            }),
        );
        self
    }

    pub fn tool_with_rules(mut self, rules: Vec<ToolRule>, default_speed: f32, damage_per_block: i32) -> Self {
        self.map.set(
            ComponentType::Tool,
            ComponentValue::Tool(ToolComponent {
                rules,
                default_mining_speed: default_speed,
                damage_per_block,
            }),
        );
        self
    }

    pub fn armor(mut self, defense: i32, toughness: f32, knockback_resistance: f32) -> Self {
        self.map.set(
            ComponentType::Armor,
            ComponentValue::Armor(ArmorComponent {
                defense,
                toughness,
                knockback_resistance,
                trim: None,
            }),
        );
        self
    }

    pub fn equippable(mut self, slot: ArmorSlot, equip_sound: &str) -> Self {
        self.map.set(
            ComponentType::Equippable,
            ComponentValue::Equippable(EquippableComponent {
                slot,
                swappable: true,
                damage_on_hurt: true,
                equip_sound: equip_sound.to_string(),
                model: None,
            }),
        );
        self
    }

    pub fn durability(mut self, max_durability: i32) -> Self {
        self.map.set(
            ComponentType::Durability,
            ComponentValue::Durability(DurabilityComponent {
                max_durability,
                damage: 0,
            }),
        );
        self
    }

    pub fn food(mut self, nutrition: i32, saturation: f32, can_always_eat: bool) -> Self {
        self.map.set(
            ComponentType::Food,
            ComponentValue::Food(FoodComponent {
                nutrition,
                saturation,
                can_always_eat,
                eat_seconds: 1.6,
                effects: Vec::new(),
            }),
        );
        self
    }

    pub fn food_with_effects(
        mut self,
        nutrition: i32,
        saturation: f32,
        can_always_eat: bool,
        eat_seconds: f32,
        effects: Vec<StatusEffectInstance>,
    ) -> Self {
        self.map.set(
            ComponentType::Food,
            ComponentValue::Food(FoodComponent {
                nutrition,
                saturation,
                can_always_eat,
                eat_seconds,
                effects,
            }),
        );
        self
    }

    pub fn consumable(mut self, consume_seconds: f32, animation: UseAnimation, sound: &str) -> Self {
        self.map.set(
            ComponentType::Consumable,
            ComponentValue::Consumable(ConsumableComponent {
                consume_seconds,
                animation,
                sound: sound.to_string(),
                has_consume_particles: true,
                on_consume_effects: Vec::new(),
            }),
        );
        self
    }

    pub fn consumable_with_effects(
        mut self,
        consume_seconds: f32,
        animation: UseAnimation,
        sound: &str,
        effects: Vec<ConsumeEffect>,
    ) -> Self {
        self.map.set(
            ComponentType::Consumable,
            ComponentValue::Consumable(ConsumableComponent {
                consume_seconds,
                animation,
                sound: sound.to_string(),
                has_consume_particles: true,
                on_consume_effects: effects,
            }),
        );
        self
    }

    pub fn attribute_modifiers(mut self, modifiers: Vec<AttributeModifier>, show_in_tooltip: bool) -> Self {
        self.map.set(
            ComponentType::AttributeModifiers,
            ComponentValue::AttributeModifiers(AttributeModifiersComponent {
                modifiers,
                show_in_tooltip,
            }),
        );
        self
    }

    pub fn enchantable(mut self, value: i32) -> Self {
        self.map.set(ComponentType::Enchantable, ComponentValue::Enchantable(value));
        self
    }

    pub fn blocks_attacks(
        mut self,
        block_delay_seconds: f32,
        disable_cooldown_scale: f32,
        damage_disable_duration: f32,
        item_damage_per_attack: i32,
    ) -> Self {
        self.map.set(
            ComponentType::BlocksAttacks,
            ComponentValue::BlocksAttacks(BlocksAttacksComponent {
                block_delay_seconds,
                disable_cooldown_scale,
                damage_disable_duration,
                item_damage_per_attack,
                bypassed_by: None,
            }),
        );
        self
    }

    pub fn kinetic_weapon(mut self, bonus_per_block: f32, max_bonus: f32) -> Self {
        self.map.set(
            ComponentType::KineticWeapon,
            ComponentValue::KineticWeapon(KineticWeaponComponent {
                bonus_damage_per_block: bonus_per_block,
                max_bonus_damage: max_bonus,
            }),
        );
        self
    }

    pub fn piercing_weapon(mut self, armor_penetration: f32) -> Self {
        self.map.set(
            ComponentType::PiercingWeapon,
            ComponentValue::PiercingWeapon(PiercingWeaponComponent { armor_penetration }),
        );
        self
    }

    pub fn death_protection(mut self, effects: Vec<ConsumeEffect>) -> Self {
        self.map.set(
            ComponentType::DeathProtection,
            ComponentValue::DeathProtection(DeathProtectionComponent {
                death_effects: effects,
            }),
        );
        self
    }

    pub fn unbreakable(mut self, show_in_tooltip: bool) -> Self {
        self.map.set(
            ComponentType::Unbreakable,
            ComponentValue::Unbreakable { show_in_tooltip },
        );
        self
    }

    pub fn fire_resistant(mut self) -> Self {
        self.map.set(ComponentType::FireResistant, ComponentValue::FireResistant);
        self
    }

    pub fn glider(mut self) -> Self {
        self.map.set(ComponentType::Glider, ComponentValue::Glider);
        self
    }

    pub fn recipable(mut self) -> Self {
        self.map.set(ComponentType::Recipable, ComponentValue::Recipable);
        self
    }

    pub fn damage_resistant(mut self, types: &str) -> Self {
        self.map.set(
            ComponentType::DamageResistant,
            ComponentValue::DamageResistant(DamageResistantComponent {
                types: types.to_string(),
            }),
        );
        self
    }

    pub fn use_cooldown(mut self, seconds: f32, group: Option<&str>) -> Self {
        self.map.set(
            ComponentType::UseCooldown,
            ComponentValue::UseCooldown(UseCooldownComponent {
                seconds,
                cooldown_group: group.map(|s| s.to_string()),
            }),
        );
        self
    }

    pub fn custom_name(mut self, name: &str) -> Self {
        self.map.set(ComponentType::CustomName, ComponentValue::Str(name.to_string()));
        self
    }

    pub fn item_name(mut self, name: &str) -> Self {
        self.map.set(ComponentType::ItemName, ComponentValue::Str(name.to_string()));
        self
    }

    pub fn lore(mut self, lines: Vec<String>) -> Self {
        self.map.set(ComponentType::Lore, ComponentValue::Lore(lines));
        self
    }

    pub fn custom_model_data(mut self, data: i32) -> Self {
        self.map.set(ComponentType::CustomModelData, ComponentValue::CustomModelData(data));
        self
    }

    pub fn dyed_color(mut self, rgb: u32, show_in_tooltip: bool) -> Self {
        self.map.set(
            ComponentType::DyedColor,
            ComponentValue::DyedColor(DyedColorComponent { rgb, show_in_tooltip }),
        );
        self
    }

    pub fn potion_contents(mut self, potion: &str) -> Self {
        self.map.set(
            ComponentType::PotionContents,
            ComponentValue::PotionContents(PotionContentsComponent {
                potion: Some(potion.to_string()),
                custom_color: None,
                custom_effects: Vec::new(),
            }),
        );
        self
    }

    pub fn map_id(mut self, id: i32) -> Self {
        self.map.set(ComponentType::MapId, ComponentValue::MapId(id));
        self
    }

    pub fn map_post_processing(mut self, pp: crate::map::MapPostProcessing) -> Self {
        self.map.set(
            ComponentType::MapPostProcessing,
            ComponentValue::MapPostProcessing(pp),
        );
        self
    }

    pub fn jukebox_playable(mut self, song: &str) -> Self {
        self.map.set(
            ComponentType::JukeboxPlayable,
            ComponentValue::JukeboxPlayable(song.to_string()),
        );
        self
    }

    pub fn ominous_bottle_amplifier(mut self, amplifier: i32) -> Self {
        self.map.set(
            ComponentType::OminousBottleAmplifier,
            ComponentValue::OminousBottleAmplifier(amplifier),
        );
        self
    }

    pub fn use_remainder(mut self, stack: crate::item::ItemStack) -> Self {
        self.map.set(ComponentType::UseRemainder, ComponentValue::UseRemainder(stack));
        self
    }

    pub fn build(self) -> DataComponentMap {
        self.map
    }
}

impl Default for ComponentBuilder {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Helper: build standard attribute modifiers for tools/armor
// ---------------------------------------------------------------------------

pub fn sword_modifiers(damage: f32, speed: f32) -> Vec<AttributeModifier> {
    vec![
        AttributeModifier {
            id: "minecraft:base_attack_damage".to_string(),
            attribute: "minecraft:attack_damage".to_string(),
            amount: (damage - 1.0) as f64,
            operation: ModifierOperation::AddValue,
            slot: Some(AttributeSlot::Mainhand),
        },
        AttributeModifier {
            id: "minecraft:base_attack_speed".to_string(),
            attribute: "minecraft:attack_speed".to_string(),
            amount: (speed - 4.0) as f64,
            operation: ModifierOperation::AddValue,
            slot: Some(AttributeSlot::Mainhand),
        },
    ]
}

pub fn tool_modifiers(damage: f32, speed: f32) -> Vec<AttributeModifier> {
    sword_modifiers(damage, speed)
}

pub fn armor_modifiers(defense: i32, toughness: f32, knockback_resistance: f32, slot: ArmorSlot) -> Vec<AttributeModifier> {
    let slot_str = match slot {
        ArmorSlot::Helmet => "head",
        ArmorSlot::Chestplate => "chest",
        ArmorSlot::Leggings => "legs",
        ArmorSlot::Boots => "feet",
    };
    let mut mods = vec![
        AttributeModifier {
            id: format!("minecraft:armor.{}", slot_str),
            attribute: "minecraft:armor".to_string(),
            amount: defense as f64,
            operation: ModifierOperation::AddValue,
            slot: Some(match slot {
                ArmorSlot::Helmet => AttributeSlot::Head,
                ArmorSlot::Chestplate => AttributeSlot::Chest,
                ArmorSlot::Leggings => AttributeSlot::Legs,
                ArmorSlot::Boots => AttributeSlot::Feet,
            }),
        },
        AttributeModifier {
            id: format!("minecraft:armor_toughness.{}", slot_str),
            attribute: "minecraft:armor_toughness".to_string(),
            amount: toughness as f64,
            operation: ModifierOperation::AddValue,
            slot: Some(match slot {
                ArmorSlot::Helmet => AttributeSlot::Head,
                ArmorSlot::Chestplate => AttributeSlot::Chest,
                ArmorSlot::Leggings => AttributeSlot::Legs,
                ArmorSlot::Boots => AttributeSlot::Feet,
            }),
        },
    ];
    if knockback_resistance > 0.0 {
        mods.push(AttributeModifier {
            id: format!("minecraft:knockback_resistance.{}", slot_str),
            attribute: "minecraft:knockback_resistance".to_string(),
            amount: knockback_resistance as f64,
            operation: ModifierOperation::AddValue,
            slot: Some(match slot {
                ArmorSlot::Helmet => AttributeSlot::Head,
                ArmorSlot::Chestplate => AttributeSlot::Chest,
                ArmorSlot::Leggings => AttributeSlot::Legs,
                ArmorSlot::Boots => AttributeSlot::Feet,
            }),
        });
    }
    mods
}
