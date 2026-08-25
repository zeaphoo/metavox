//! MC 1.21.11 attribute system — a 1:1 port of
//! `net.minecraft.world.entity.ai.attributes`.
//!
//! Ported classes:
//! - `Attribute` / `RangedAttribute` -> [`Attribute`] (every MC attribute is a
//!   `RangedAttribute`, so the two are merged; `sanitize_value` keeps the
//!   exact NaN->min / clamp semantics).
//! - `Attributes` -> [`AttributeId`] + the static [`ATTRIBUTE_TABLE`] registry
//!   (every attribute registered in `Attributes.java`, with exact default /
//!   min / max values and client-sync flags).
//! - `AttributeModifier` -> [`AttributeModifier`] + [`Operation`]. MC 1.21.11
//!   modifiers are `record AttributeModifier(Identifier id, double amount,
//!   Operation operation)` — there is NO UUID field anymore (UUIDs were the
//!   pre-1.21.4 legacy representation).
//! - `AttributeInstance` -> [`AttributeInstance`], including the dirty /
//!   cached-value mechanism. MC's `Consumer<AttributeInstance> onDirty`
//!   callback cannot be expressed with Rust ownership when the consumer is the
//!   owning `AttributeMap`, so it is replaced by a `modified` flag that the
//!   map polls ([`AttributeInstance::take_modified`]).
//! - `AttributeMap` -> [`AttributeMap`] (getInstance lazily creates from the
//!   supplier and returns null/None for unregistered attributes, value
//!   lookups fall back to the supplier without creating instances).
//! - `AttributeSupplier` + `AttributeSupplier.Builder` ->
//!   [`AttributeSupplier`] / [`AttributeSupplierBuilder`]. Duplicate `add` of
//!   the same attribute keeps the LAST base value, matching
//!   `ImmutableMap.Builder.buildKeepingLast()` (this is how the Player
//!   supplier overrides `waypoint_transmit_range` already added by
//!   `createLivingAttributes`).
//! - Default supplier sets: `LivingEntity.createLivingAttributes`,
//!   `Mob.createMobAttributes`, `Player.createAttributes`,
//!   `Animal.createAnimalAttributes`,
//!   `AbstractHorse.createBaseHorseAttributes`.
//!
//! Persistence: MC serializes attribute instances as
//! `AttributeInstance.Packed` (`id` / `base` / `modifiers`) with the modifier
//! codec fields `id` / `amount` / `operation`. The serde derives here produce
//! exactly that JSON shape.

use std::cell::Cell;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// MC `Attributes.DEFAULT_ATTACK_SPEED`.
pub const DEFAULT_ATTACK_SPEED: f64 = 4.0;

// ── Modifier id (MC `Identifier` / ResourceLocation) ─────────────────────

/// A namespaced identifier for an attribute modifier — MC 1.21.11 keys
/// modifiers by `Identifier` (the legacy `UUID` key was removed). Serialized
/// as the plain `"namespace:path"` string.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModifierId(String);

impl ModifierId {
    pub fn new(namespace: &str, path: &str) -> Self {
        Self(format!("{namespace}:{path}"))
    }

    /// MC `Identifier.withDefaultNamespace`.
    pub fn minecraft(path: &str) -> Self {
        Self::new("minecraft", path)
    }

    /// MC `Identifier.parse` — the namespace defaults to `minecraft` when the
    /// string has no colon.
    pub fn parse(s: &str) -> Option<Self> {
        if s.is_empty() {
            return None;
        }
        match s.split_once(':') {
            Some((namespace, path)) if !namespace.is_empty() && !path.is_empty() => {
                Some(Self(s.to_string()))
            }
            Some(_) => None,
            None => Some(Self::minecraft(s)),
        }
    }

    pub fn namespace(&self) -> &str {
        self.0.split_once(':').map(|(n, _)| n).unwrap_or("minecraft")
    }

    pub fn path(&self) -> &str {
        self.0
            .split_once(':')
            .map(|(_, p)| p)
            .unwrap_or(self.0.as_str())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ModifierId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

// ── Attribute definition (MC `Attribute` + `RangedAttribute`) ────────────

/// MC `Attribute.Sentiment` (drives tooltip coloring).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sentiment {
    Positive,
    Neutral,
    Negative,
}

impl Sentiment {
    /// MC `Sentiment.getStyle(boolean)` — returns the `ChatFormatting` name.
    pub fn style(self, positive: bool) -> &'static str {
        match (self, positive) {
            (Sentiment::Positive, true) => "blue",
            (Sentiment::Positive, false) => "red",
            (Sentiment::Neutral, _) => "gray",
            (Sentiment::Negative, true) => "red",
            (Sentiment::Negative, false) => "blue",
        }
    }
}

/// Attribute definition — MC `RangedAttribute` (all builtin attributes are
/// ranged). Static registry data, created once in [`ATTRIBUTE_TABLE`].
#[derive(Clone, Copy, Debug)]
pub struct Attribute {
    /// MC `descriptionId`, e.g. `"attribute.name.armor"`.
    pub description_id: &'static str,
    pub default_value: f64,
    pub min_value: f64,
    pub max_value: f64,
    /// MC `syncable` flag (`setSyncable(true)` in `Attributes.java`).
    pub client_syncable: bool,
    pub sentiment: Sentiment,
}

impl Attribute {
    pub const fn new(description_id: &'static str, default_value: f64, min_value: f64, max_value: f64) -> Self {
        Self {
            description_id,
            default_value,
            min_value,
            max_value,
            client_syncable: false,
            sentiment: Sentiment::Positive,
        }
    }

    pub const fn syncable(mut self) -> Self {
        self.client_syncable = true;
        self
    }

    pub const fn with_sentiment(mut self, sentiment: Sentiment) -> Self {
        self.sentiment = sentiment;
        self
    }

    /// MC `RangedAttribute.sanitizeValue`: NaN maps to the minimum,
    /// everything else is clamped into `[min, max]`.
    pub fn sanitize_value(&self, value: f64) -> f64 {
        if value.is_nan() {
            self.min_value
        } else {
            // MC Mth.clamp(value, min, max).
            if value < self.min_value {
                self.min_value
            } else if value > self.max_value {
                self.max_value
            } else {
                value
            }
        }
    }
}

// ── Attribute registry (MC `Attributes.java`) ────────────────────────────

/// Every attribute registered in MC 1.21.11 `Attributes.java`, in
/// declaration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttributeId {
    Armor,
    ArmorToughness,
    AttackDamage,
    AttackKnockback,
    AttackSpeed,
    BlockBreakSpeed,
    BlockInteractionRange,
    BurningTime,
    CameraDistance,
    ExplosionKnockbackResistance,
    EntityInteractionRange,
    FallDamageMultiplier,
    FlyingSpeed,
    FollowRange,
    Gravity,
    JumpStrength,
    KnockbackResistance,
    Luck,
    MaxAbsorption,
    MaxHealth,
    MiningEfficiency,
    MovementEfficiency,
    MovementSpeed,
    OxygenBonus,
    SafeFallDistance,
    Scale,
    SneakingSpeed,
    SpawnReinforcements,
    StepHeight,
    SubmergedMiningSpeed,
    SweepingDamageRatio,
    TemptRange,
    WaterMovementEfficiency,
    WaypointTransmitRange,
    WaypointReceiveRange,
}

/// Registry names exactly as registered in `Attributes.java`
/// (`Identifier.withDefaultNamespace(name)`), in [`AttributeId`] order.
const ATTR_REGISTRY_NAMES: [&str; AttributeId::COUNT] = [
    "armor",
    "armor_toughness",
    "attack_damage",
    "attack_knockback",
    "attack_speed",
    "block_break_speed",
    "block_interaction_range",
    "burning_time",
    "camera_distance",
    "explosion_knockback_resistance",
    "entity_interaction_range",
    "fall_damage_multiplier",
    "flying_speed",
    "follow_range",
    "gravity",
    "jump_strength",
    "knockback_resistance",
    "luck",
    "max_absorption",
    "max_health",
    "mining_efficiency",
    "movement_efficiency",
    "movement_speed",
    "oxygen_bonus",
    "safe_fall_distance",
    "scale",
    "sneaking_speed",
    "spawn_reinforcements", // field SPAWN_REINFORCEMENTS_CHANCE
    "step_height",
    "submerged_mining_speed",
    "sweeping_damage_ratio",
    "tempt_range",
    "water_movement_efficiency",
    "waypoint_transmit_range",
    "waypoint_receive_range",
];

/// Static attribute definitions transcribed 1:1 from `Attributes.java`
/// (`RangedAttribute(descriptionId, default, min, max)`, syncable flag,
/// sentiment), in [`AttributeId`] order.
static ATTRIBUTE_TABLE: [Attribute; AttributeId::COUNT] = [
    Attribute::new("attribute.name.armor", 0.0, 0.0, 30.0).syncable(),
    Attribute::new("attribute.name.armor_toughness", 0.0, 0.0, 20.0).syncable(),
    Attribute::new("attribute.name.attack_damage", 2.0, 0.0, 2048.0),
    Attribute::new("attribute.name.attack_knockback", 0.0, 0.0, 5.0),
    Attribute::new("attribute.name.attack_speed", 4.0, 0.0, 1024.0).syncable(),
    Attribute::new("attribute.name.block_break_speed", 1.0, 0.0, 1024.0).syncable(),
    Attribute::new("attribute.name.block_interaction_range", 4.5, 0.0, 64.0).syncable(),
    Attribute::new("attribute.name.burning_time", 1.0, 0.0, 1024.0)
        .syncable()
        .with_sentiment(Sentiment::Negative),
    Attribute::new("attribute.name.camera_distance", 4.0, 0.0, 32.0).syncable(),
    Attribute::new("attribute.name.explosion_knockback_resistance", 0.0, 0.0, 1.0).syncable(),
    Attribute::new("attribute.name.entity_interaction_range", 3.0, 0.0, 64.0).syncable(),
    Attribute::new("attribute.name.fall_damage_multiplier", 1.0, 0.0, 100.0)
        .syncable()
        .with_sentiment(Sentiment::Negative),
    Attribute::new("attribute.name.flying_speed", 0.4, 0.0, 1024.0).syncable(),
    Attribute::new("attribute.name.follow_range", 32.0, 0.0, 2048.0),
    Attribute::new("attribute.name.gravity", 0.08, -1.0, 1.0)
        .syncable()
        .with_sentiment(Sentiment::Neutral),
    Attribute::new("attribute.name.jump_strength", 0.419_999_986_886_978_15, 0.0, 32.0).syncable(),
    Attribute::new("attribute.name.knockback_resistance", 0.0, 0.0, 1.0),
    Attribute::new("attribute.name.luck", 0.0, -1024.0, 1024.0).syncable(),
    Attribute::new("attribute.name.max_absorption", 0.0, 0.0, 2048.0).syncable(),
    Attribute::new("attribute.name.max_health", 20.0, 1.0, 1024.0).syncable(),
    Attribute::new("attribute.name.mining_efficiency", 0.0, 0.0, 1024.0).syncable(),
    Attribute::new("attribute.name.movement_efficiency", 0.0, 0.0, 1.0).syncable(),
    Attribute::new("attribute.name.movement_speed", 0.7, 0.0, 1024.0).syncable(),
    Attribute::new("attribute.name.oxygen_bonus", 0.0, 0.0, 1024.0).syncable(),
    Attribute::new("attribute.name.safe_fall_distance", 3.0, -1024.0, 1024.0).syncable(),
    Attribute::new("attribute.name.scale", 1.0, 0.0625, 16.0)
        .syncable()
        .with_sentiment(Sentiment::Neutral),
    Attribute::new("attribute.name.sneaking_speed", 0.3, 0.0, 1.0).syncable(),
    Attribute::new("attribute.name.spawn_reinforcements", 0.0, 0.0, 1.0),
    Attribute::new("attribute.name.step_height", 0.6, 0.0, 10.0).syncable(),
    Attribute::new("attribute.name.submerged_mining_speed", 0.2, 0.0, 20.0).syncable(),
    Attribute::new("attribute.name.sweeping_damage_ratio", 0.0, 0.0, 1.0).syncable(),
    Attribute::new("attribute.name.tempt_range", 10.0, 0.0, 2048.0),
    Attribute::new("attribute.name.water_movement_efficiency", 0.0, 0.0, 1.0).syncable(),
    Attribute::new("attribute.name.waypoint_transmit_range", 0.0, 0.0, 6.0e7)
        .with_sentiment(Sentiment::Neutral),
    Attribute::new("attribute.name.waypoint_receive_range", 0.0, 0.0, 6.0e7)
        .with_sentiment(Sentiment::Neutral),
];

impl AttributeId {
    /// Number of attributes registered in MC `Attributes.java`.
    pub const COUNT: usize = 35;

    /// All registered attribute ids, in registry order.
    pub const ALL: [AttributeId; Self::COUNT] = [
        AttributeId::Armor,
        AttributeId::ArmorToughness,
        AttributeId::AttackDamage,
        AttributeId::AttackKnockback,
        AttributeId::AttackSpeed,
        AttributeId::BlockBreakSpeed,
        AttributeId::BlockInteractionRange,
        AttributeId::BurningTime,
        AttributeId::CameraDistance,
        AttributeId::ExplosionKnockbackResistance,
        AttributeId::EntityInteractionRange,
        AttributeId::FallDamageMultiplier,
        AttributeId::FlyingSpeed,
        AttributeId::FollowRange,
        AttributeId::Gravity,
        AttributeId::JumpStrength,
        AttributeId::KnockbackResistance,
        AttributeId::Luck,
        AttributeId::MaxAbsorption,
        AttributeId::MaxHealth,
        AttributeId::MiningEfficiency,
        AttributeId::MovementEfficiency,
        AttributeId::MovementSpeed,
        AttributeId::OxygenBonus,
        AttributeId::SafeFallDistance,
        AttributeId::Scale,
        AttributeId::SneakingSpeed,
        AttributeId::SpawnReinforcements,
        AttributeId::StepHeight,
        AttributeId::SubmergedMiningSpeed,
        AttributeId::SweepingDamageRatio,
        AttributeId::TemptRange,
        AttributeId::WaterMovementEfficiency,
        AttributeId::WaypointTransmitRange,
        AttributeId::WaypointReceiveRange,
    ];

    /// The registry name, e.g. `"minecraft:max_health"` — the MC
    /// `Holder.getRegisteredName()` form (all builtin attributes are
    /// registered via `Identifier.withDefaultNamespace`).
    pub fn registry_name(self) -> &'static str {
        match self {
            AttributeId::Armor => "minecraft:armor",
            AttributeId::ArmorToughness => "minecraft:armor_toughness",
            AttributeId::AttackDamage => "minecraft:attack_damage",
            AttributeId::AttackKnockback => "minecraft:attack_knockback",
            AttributeId::AttackSpeed => "minecraft:attack_speed",
            AttributeId::BlockBreakSpeed => "minecraft:block_break_speed",
            AttributeId::BlockInteractionRange => "minecraft:block_interaction_range",
            AttributeId::BurningTime => "minecraft:burning_time",
            AttributeId::CameraDistance => "minecraft:camera_distance",
            AttributeId::ExplosionKnockbackResistance => "minecraft:explosion_knockback_resistance",
            AttributeId::EntityInteractionRange => "minecraft:entity_interaction_range",
            AttributeId::FallDamageMultiplier => "minecraft:fall_damage_multiplier",
            AttributeId::FlyingSpeed => "minecraft:flying_speed",
            AttributeId::FollowRange => "minecraft:follow_range",
            AttributeId::Gravity => "minecraft:gravity",
            AttributeId::JumpStrength => "minecraft:jump_strength",
            AttributeId::KnockbackResistance => "minecraft:knockback_resistance",
            AttributeId::Luck => "minecraft:luck",
            AttributeId::MaxAbsorption => "minecraft:max_absorption",
            AttributeId::MaxHealth => "minecraft:max_health",
            AttributeId::MiningEfficiency => "minecraft:mining_efficiency",
            AttributeId::MovementEfficiency => "minecraft:movement_efficiency",
            AttributeId::MovementSpeed => "minecraft:movement_speed",
            AttributeId::OxygenBonus => "minecraft:oxygen_bonus",
            AttributeId::SafeFallDistance => "minecraft:safe_fall_distance",
            AttributeId::Scale => "minecraft:scale",
            AttributeId::SneakingSpeed => "minecraft:sneaking_speed",
            AttributeId::SpawnReinforcements => "minecraft:spawn_reinforcements",
            AttributeId::StepHeight => "minecraft:step_height",
            AttributeId::SubmergedMiningSpeed => "minecraft:submerged_mining_speed",
            AttributeId::SweepingDamageRatio => "minecraft:sweeping_damage_ratio",
            AttributeId::TemptRange => "minecraft:tempt_range",
            AttributeId::WaterMovementEfficiency => "minecraft:water_movement_efficiency",
            AttributeId::WaypointTransmitRange => "minecraft:waypoint_transmit_range",
            AttributeId::WaypointReceiveRange => "minecraft:waypoint_receive_range",
        }
    }

    /// Lookup by registry name. Accepts `"minecraft:foo"` (MC form) or the
    /// bare path `"foo"`.
    pub fn from_registry_name(name: &str) -> Option<AttributeId> {
        let path = name.strip_prefix("minecraft:").unwrap_or(name);
        ATTR_REGISTRY_NAMES
            .iter()
            .position(|n| *n == path)
            .map(|i| Self::ALL[i])
    }

    /// The static definition from [`ATTRIBUTE_TABLE`].
    pub fn definition(self) -> &'static Attribute {
        &ATTRIBUTE_TABLE[self as usize]
    }

    pub fn default_value(self) -> f64 {
        self.definition().default_value
    }

    pub fn min_value(self) -> f64 {
        self.definition().min_value
    }

    pub fn max_value(self) -> f64 {
        self.definition().max_value
    }

    pub fn is_client_syncable(self) -> bool {
        self.definition().client_syncable
    }

    pub fn sentiment(self) -> Sentiment {
        self.definition().sentiment
    }

    /// MC `Attribute.sanitizeValue` (ranged clamp, NaN -> min).
    pub fn sanitize_value(self, value: f64) -> f64 {
        self.definition().sanitize_value(value)
    }
}

impl Serialize for AttributeId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.registry_name())
    }
}

impl<'de> Deserialize<'de> for AttributeId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        AttributeId::from_registry_name(&s)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown attribute id: {s}")))
    }
}

// ── AttributeModifier ─────────────────────────────────────────────────────

/// MC `AttributeModifier.Operation` with the exact wire ids
/// (`add_value` = 0, `add_multiplied_base` = 1, `add_multiplied_total` = 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    AddValue,
    AddMultipliedBase,
    AddMultipliedTotal,
}

impl Operation {
    /// MC `Operation.id()`.
    pub fn id(self) -> usize {
        match self {
            Operation::AddValue => 0,
            Operation::AddMultipliedBase => 1,
            Operation::AddMultipliedTotal => 2,
        }
    }

    /// MC `Operation.BY_ID` (`ByIdMap` with `OutOfBoundsStrategy.ZERO` —
    /// out-of-range ids map to `ADD_VALUE`).
    pub fn by_id(id: i32) -> Operation {
        match id {
            1 => Operation::AddMultipliedBase,
            2 => Operation::AddMultipliedTotal,
            _ => Operation::AddValue,
        }
    }

    /// MC `getSerializedName`.
    pub fn serialized_name(self) -> &'static str {
        match self {
            Operation::AddValue => "add_value",
            Operation::AddMultipliedBase => "add_multiplied_base",
            Operation::AddMultipliedTotal => "add_multiplied_total",
        }
    }

    pub fn from_serialized_name(name: &str) -> Option<Operation> {
        match name {
            "add_value" => Some(Operation::AddValue),
            "add_multiplied_base" => Some(Operation::AddMultipliedBase),
            "add_multiplied_total" => Some(Operation::AddMultipliedTotal),
            _ => None,
        }
    }
}

/// MC `record AttributeModifier(Identifier id, double amount, Operation
/// operation)`. The serde field names match MC's `MAP_CODEC`
/// (`id` / `amount` / `operation`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttributeModifier {
    pub id: ModifierId,
    pub amount: f64,
    pub operation: Operation,
}

impl AttributeModifier {
    pub fn new(id: ModifierId, amount: f64, operation: Operation) -> Self {
        Self { id, amount, operation }
    }

    /// MC `AttributeModifier.is(Identifier)`.
    pub fn is(&self, id: &ModifierId) -> bool {
        &self.id == id
    }
}

// ── Insertion-ordered map (ports Object2ObjectArrayMap iteration order) ──

/// Minimal insertion-ordered map. MC uses fastutil `Object2ObjectArrayMap`
/// (insertion-ordered) for `modifierById`/`permanentModifiers`; iteration
/// order matters for `calculateValue` determinism. Replace-in-place keeps
/// the original slot, matching `Map.put` / `ImmutableMap.buildKeepingLast`.
#[derive(Clone, Debug)]
struct OrderedMap<K, V> {
    entries: Vec<(K, V)>,
}

impl<K, V> Default for OrderedMap<K, V> {
    fn default() -> Self {
        Self { entries: Vec::new() }
    }
}

impl<K: PartialEq, V> OrderedMap<K, V> {
    fn new() -> Self {
        Self::default()
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn index_of(&self, key: &K) -> Option<usize> {
        self.entries.iter().position(|(k, _)| k == key)
    }

    fn get(&self, key: &K) -> Option<&V> {
        self.index_of(key).map(|i| &self.entries[i].1)
    }

    fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        self.index_of(key).map(move |i| &mut self.entries[i].1)
    }

    fn contains_key(&self, key: &K) -> bool {
        self.index_of(key).is_some()
    }

    /// Insert or replace. Replacement keeps the original insertion position.
    /// Returns the previous value, like `Map.put`.
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        match self.index_of(&key) {
            Some(i) => Some(std::mem::replace(&mut self.entries[i].1, value)),
            None => {
                self.entries.push((key, value));
                None
            }
        }
    }

    fn remove(&mut self, key: &K) -> Option<V> {
        let i = self.index_of(key)?;
        Some(self.entries.remove(i).1)
    }

    fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.iter().map(|(_, v)| v)
    }

    fn iter(&self) -> impl Iterator<Item = &(K, V)> {
        self.entries.iter()
    }
}

// ── AttributeInstance ─────────────────────────────────────────────────────

/// MC `AttributeInstance`.
///
/// The cached value is recomputed lazily exactly like MC (`getValue` checks
/// the `dirty` flag set by `setDirty` from `onModifierAdded` /
/// `onModifierRemoved` / `setBaseValue`). MC's `onDirty` consumer callback is
/// replaced by the `modified` flag (see module docs).
#[derive(Clone, Debug)]
pub struct AttributeInstance {
    attribute: AttributeId,
    base_value: f64,
    /// MC `modifiersByOperation` (EnumMap of per-operation maps).
    modifiers_by_operation: [OrderedMap<ModifierId, AttributeModifier>; 3],
    /// MC `modifierById` — insertion-ordered, keys all active modifiers.
    modifier_by_id: OrderedMap<ModifierId, AttributeModifier>,
    /// MC `permanentModifiers`.
    permanent_modifiers: OrderedMap<ModifierId, AttributeModifier>,
    /// MC `dirty` — recomputation pending.
    dirty: Cell<bool>,
    /// MC `cachedValue`.
    cached_value: Cell<f64>,
    /// Rust replacement for MC's `onDirty` consumer notification.
    modified: Cell<bool>,
}

/// MC `AttributeInstance.Packed` — the persistable form of an instance
/// (attribute id + base value + permanent modifiers). Serde field names
/// match MC's codec: `id`, `base`, `modifiers`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackedAttributeInstance {
    #[serde(rename = "id")]
    pub attribute: AttributeId,
    #[serde(rename = "base", default)]
    pub base_value: f64,
    #[serde(default)]
    pub modifiers: Vec<AttributeModifier>,
}

impl AttributeInstance {
    /// New instance with the attribute's default base value. MC starts with
    /// `dirty = true` but never fires `onDirty` for construction, so
    /// `modified` stays false.
    pub fn new(attribute: AttributeId) -> Self {
        Self {
            attribute,
            base_value: attribute.default_value(),
            modifiers_by_operation: [OrderedMap::new(), OrderedMap::new(), OrderedMap::new()],
            modifier_by_id: OrderedMap::new(),
            permanent_modifiers: OrderedMap::new(),
            dirty: Cell::new(true),
            cached_value: Cell::new(0.0),
            modified: Cell::new(false),
        }
    }

    /// MC `getAttribute`.
    pub fn attribute(&self) -> AttributeId {
        self.attribute
    }

    /// MC `getBaseValue`.
    pub fn base_value(&self) -> f64 {
        self.base_value
    }

    /// MC `setBaseValue` — only invalidates when the value actually changes.
    pub fn set_base_value(&mut self, value: f64) {
        if value != self.base_value {
            self.base_value = value;
            self.set_dirty();
        }
    }

    /// MC `getModifiers` — all active modifiers in insertion order.
    pub fn modifiers(&self) -> Vec<AttributeModifier> {
        self.modifier_by_id.values().cloned().collect()
    }

    /// MC `getPermanentModifiers`.
    pub fn permanent_modifiers(&self) -> Vec<AttributeModifier> {
        self.permanent_modifiers.values().cloned().collect()
    }

    /// MC `getModifier(Identifier)` — nullable in MC.
    pub fn modifier(&self, id: &ModifierId) -> Option<&AttributeModifier> {
        self.modifier_by_id.get(id)
    }

    /// MC `hasModifier`.
    pub fn has_modifier(&self, id: &ModifierId) -> bool {
        self.modifier_by_id.contains_key(id)
    }

    /// MC `AttributeInstance.setDirty`.
    fn set_dirty(&mut self) {
        self.dirty.set(true);
        self.modified.set(true);
    }

    /// Returns and clears the modification flag (the `onDirty` notification
    /// channel consumed by [`AttributeMap`]).
    pub fn take_modified(&self) -> bool {
        self.modified.replace(false)
    }

    /// Peek at the modification flag without clearing it.
    pub fn is_modified(&self) -> bool {
        self.modified.get()
    }

    /// MC private `addModifier` — throws `IllegalArgumentException`
    /// ("Modifier is already applied on this attribute!") on duplicate ids.
    fn add_modifier_checked(&mut self, modifier: AttributeModifier) {
        if self.modifier_by_id.contains_key(&modifier.id) {
            panic!("Modifier is already applied on this attribute!");
        }
        self.modifiers_by_operation[modifier.operation.id()]
            .insert(modifier.id.clone(), modifier.clone());
        let id = modifier.id.clone();
        self.modifier_by_id.insert(id, modifier);
        self.set_dirty();
    }

    /// MC `addTransientModifier`.
    pub fn add_transient_modifier(&mut self, modifier: AttributeModifier) {
        self.add_modifier_checked(modifier);
    }

    /// MC `addOrUpdateTransientModifier` — `Map.put` semantics; only
    /// invalidates when the stored modifier actually changed (MC compares
    /// object identity; value equality is the closest Rust equivalent).
    ///
    /// NOTE: faithful to MC, this does NOT remove the old entry from the
    /// per-operation map of a previous operation, so replacing a modifier
    /// with one of a different operation leaves a stale entry behind.
    pub fn add_or_update_transient_modifier(&mut self, modifier: AttributeModifier) {
        if let Some(existing) = self.modifier_by_id.get(&modifier.id) {
            if *existing == modifier {
                return;
            }
        }
        self.modifiers_by_operation[modifier.operation.id()]
            .insert(modifier.id.clone(), modifier.clone());
        let id = modifier.id.clone();
        self.modifier_by_id.insert(id, modifier);
        self.set_dirty();
    }

    /// MC `addPermanentModifier`.
    pub fn add_permanent_modifier(&mut self, modifier: AttributeModifier) {
        self.add_modifier_checked(modifier.clone());
        let id = modifier.id.clone();
        self.permanent_modifiers.insert(id, modifier);
    }

    /// MC `addOrReplacePermanentModifier`.
    pub fn add_or_replace_permanent_modifier(&mut self, modifier: AttributeModifier) {
        self.remove_modifier(&modifier.id.clone());
        self.add_permanent_modifier(modifier);
    }

    /// MC `addPermanentModifiers` — throws on duplicate ids (per modifier).
    pub fn add_permanent_modifiers(&mut self, modifiers: impl IntoIterator<Item = AttributeModifier>) {
        for modifier in modifiers {
            self.add_permanent_modifier(modifier);
        }
    }

    /// MC `removeModifier(Identifier)` — returns whether a modifier existed.
    pub fn remove_modifier(&mut self, id: &ModifierId) -> bool {
        let Some(removed) = self.modifier_by_id.remove(id) else {
            return false;
        };
        self.modifiers_by_operation[removed.operation.id()].remove(id);
        self.permanent_modifiers.remove(id);
        self.set_dirty();
        true
    }

    /// MC `removeModifier(AttributeModifier)`.
    pub fn remove_modifier_instance(&mut self, modifier: &AttributeModifier) -> bool {
        self.remove_modifier(&modifier.id)
    }

    /// MC `removeModifiers` — removes every active modifier.
    pub fn remove_modifiers(&mut self) {
        let ids: Vec<ModifierId> = self.modifiers().into_iter().map(|m| m.id).collect();
        for id in ids {
            self.remove_modifier(&id);
        }
    }

    /// MC `getValue` — lazily recomputes and caches when dirty.
    pub fn get_value(&self) -> f64 {
        if self.dirty.get() {
            self.cached_value.set(self.calculate_value());
            self.dirty.set(false);
        }
        self.cached_value.get()
    }

    /// MC `calculateValue`:
    /// `base + Σ(add_value)` → `×` step adds `base·amount` per
    /// `add_multiplied_base` → each `add_multiplied_total` multiplies by
    /// `1 + amount` → clamped by `sanitizeValue`.
    fn calculate_value(&self) -> f64 {
        let mut base_plus_additive = self.base_value;
        for modifier in self.modifiers_by_operation[Operation::AddValue.id()].values() {
            base_plus_additive += modifier.amount;
        }

        let mut value = base_plus_additive;
        for modifier in self.modifiers_by_operation[Operation::AddMultipliedBase.id()].values() {
            value += base_plus_additive * modifier.amount;
        }
        for modifier in self.modifiers_by_operation[Operation::AddMultipliedTotal.id()].values() {
            value *= 1.0 + modifier.amount;
        }

        self.attribute.sanitize_value(value)
    }

    /// MC `replaceFrom`.
    pub fn replace_from(&mut self, other: &AttributeInstance) {
        self.base_value = other.base_value;
        self.modifier_by_id = other.modifier_by_id.clone();
        self.permanent_modifiers = other.permanent_modifiers.clone();
        self.modifiers_by_operation = other.modifiers_by_operation.clone();
        self.set_dirty();
    }

    /// MC `pack` — snapshot of base value + permanent modifiers.
    pub fn pack(&self) -> PackedAttributeInstance {
        PackedAttributeInstance {
            attribute: self.attribute,
            base_value: self.base_value,
            modifiers: self.permanent_modifiers(),
        }
    }

    /// MC `apply(Packed)` — `Map.put` (replace) semantics for modifiers.
    pub fn apply(&mut self, packed: &PackedAttributeInstance) {
        self.base_value = packed.base_value;
        for modifier in &packed.modifiers {
            self.modifier_by_id.insert(modifier.id.clone(), modifier.clone());
            self.modifiers_by_operation[modifier.operation.id()]
                .insert(modifier.id.clone(), modifier.clone());
            self.permanent_modifiers.insert(modifier.id.clone(), modifier.clone());
        }
        self.set_dirty();
    }
}

// ── AttributeSupplier (default attribute templates) ──────────────────────

/// Per-attribute defaults stored in an [`AttributeSupplier`] (MC stores full
/// frozen `AttributeInstance`s; only base values and modifiers matter).
#[derive(Clone, Debug)]
struct SupplierDefaults {
    base_value: f64,
    modifiers: Vec<AttributeModifier>,
}

/// MC `AttributeSupplier` — the immutable default-attribute templates an
/// [`AttributeMap`] falls back to and copies from.
#[derive(Clone, Debug, Default)]
pub struct AttributeSupplier {
    instances: OrderedMap<AttributeId, SupplierDefaults>,
}

impl AttributeSupplier {
    /// MC `AttributeSupplier.builder()`.
    pub fn builder() -> AttributeSupplierBuilder {
        AttributeSupplierBuilder::default()
    }

    fn defaults(&self, attribute: AttributeId) -> &SupplierDefaults {
        self.instances.get(&attribute).unwrap_or_else(|| {
            // MC getAttributeInstance throws IllegalArgumentException.
            panic!("Can't find attribute {}", attribute.registry_name())
        })
    }

    /// MC `getValue`.
    pub fn get_value(&self, attribute: AttributeId) -> f64 {
        self.defaults(attribute);
        self.create_instance(attribute)
            .expect("presence checked above")
            .get_value()
    }

    /// MC `getBaseValue`.
    pub fn get_base_value(&self, attribute: AttributeId) -> f64 {
        self.defaults(attribute).base_value
    }

    /// MC `getModifierValue` — throws when the attribute or modifier is
    /// missing.
    pub fn get_modifier_value(&self, attribute: AttributeId, id: &ModifierId) -> f64 {
        let defaults = self.defaults(attribute);
        match defaults.modifiers.iter().find(|m| &m.id == id) {
            Some(modifier) => modifier.amount,
            None => panic!(
                "Can't find modifier {id} on attribute {}",
                attribute.registry_name()
            ),
        }
    }

    /// MC `hasAttribute`.
    pub fn has_attribute(&self, attribute: AttributeId) -> bool {
        self.instances.contains_key(&attribute)
    }

    /// MC `hasModifier`.
    pub fn has_modifier(&self, attribute: AttributeId, id: &ModifierId) -> bool {
        self.instances
            .get(&attribute)
            .map(|defaults| defaults.modifiers.iter().any(|m| &m.id == id))
            .unwrap_or(false)
    }

    /// MC `createInstance` — returns null (None) when the attribute is not
    /// part of this supplier. The copy goes through `replaceFrom`, which in
    /// MC fires `onAttributeModified`; the returned instance therefore has
    /// its `modified` flag set.
    pub fn create_instance(&self, attribute: AttributeId) -> Option<AttributeInstance> {
        let defaults = self.instances.get(&attribute)?;
        let mut instance = AttributeInstance::new(attribute);
        instance.base_value = defaults.base_value;
        for modifier in &defaults.modifiers {
            instance
                .modifier_by_id
                .insert(modifier.id.clone(), modifier.clone());
            instance.modifiers_by_operation[modifier.operation.id()]
                .insert(modifier.id.clone(), modifier.clone());
            instance
                .permanent_modifiers
                .insert(modifier.id.clone(), modifier.clone());
        }
        instance.set_dirty(); // MC: replaceFrom(template) -> setDirty -> onDirty
        Some(instance)
    }

    /// All attributes this supplier defines, in registration order.
    pub fn attributes(&self) -> Vec<AttributeId> {
        self.instances.iter().map(|(id, _)| *id).collect()
    }
}

/// MC `AttributeSupplier.Builder`. `build` consumes the builder, so MC's
/// post-freeze `UnsupportedOperationException` ("Tried to change value for
/// default attribute instance") has no Rust equivalent — ownership prevents
/// it. Duplicate adds keep the LAST value, matching `buildKeepingLast`.
#[derive(Clone, Debug, Default)]
pub struct AttributeSupplierBuilder {
    entries: OrderedMap<AttributeId, SupplierDefaults>,
}

impl AttributeSupplierBuilder {
    /// MC `add(Holder<Attribute>)` — registers the attribute with its
    /// registry default value.
    pub fn add(mut self, attribute: AttributeId) -> Self {
        let base_value = attribute.default_value();
        self.entries
            .insert(attribute, SupplierDefaults { base_value, modifiers: Vec::new() });
        self
    }

    /// MC `add(Holder<Attribute>, double)` — registers with an explicit base
    /// value.
    pub fn add_with_value(mut self, attribute: AttributeId, base_value: f64) -> Self {
        self.entries
            .insert(attribute, SupplierDefaults { base_value, modifiers: Vec::new() });
        self
    }

    /// MC `build()`.
    pub fn build(self) -> AttributeSupplier {
        AttributeSupplier { instances: self.entries }
    }
}

// ── AttributeMap ──────────────────────────────────────────────────────────

/// MC `AttributeMap` — the per-entity attribute container backed by a
/// shared [`AttributeSupplier`] of defaults.
///
/// Lookup semantics match MC exactly: `get_value` / `get_base_value` /
/// `has_attribute` / `has_modifier` fall back to the supplier WITHOUT
/// creating instances, while `get_instance` lazily materializes (and caches)
/// an instance from the supplier, returning `None` for attributes the
/// supplier does not define (MC `computeIfAbsent` with a null-returning
/// factory stores nothing).
#[derive(Clone, Debug)]
pub struct AttributeMap {
    attributes: OrderedMap<AttributeId, AttributeInstance>,
    supplier: AttributeSupplier,
}

impl AttributeMap {
    pub fn new(supplier: AttributeSupplier) -> Self {
        Self {
            attributes: OrderedMap::new(),
            supplier,
        }
    }

    /// The supplier this map was built from.
    pub fn supplier(&self) -> &AttributeSupplier {
        &self.supplier
    }

    /// MC `getInstance` — lazily creates (and caches) the instance from the
    /// supplier; `None` when the supplier does not define the attribute.
    pub fn get_instance(&mut self, attribute: AttributeId) -> Option<&mut AttributeInstance> {
        if !self.attributes.contains_key(&attribute) {
            let instance = self.supplier.create_instance(attribute)?;
            self.attributes.insert(attribute, instance);
        }
        self.attributes.get_mut(&attribute)
    }

    /// Non-creating view of a materialized instance.
    pub fn instance(&self, attribute: AttributeId) -> Option<&AttributeInstance> {
        self.attributes.get(&attribute)
    }

    /// Number of materialized instances (for tests / diagnostics).
    pub fn instance_count(&self) -> usize {
        self.attributes.len()
    }

    /// MC `hasAttribute`.
    pub fn has_attribute(&self, attribute: AttributeId) -> bool {
        self.attributes.contains_key(&attribute) || self.supplier.has_attribute(attribute)
    }

    /// MC `hasModifier`.
    pub fn has_modifier(&self, attribute: AttributeId, id: &ModifierId) -> bool {
        match self.attributes.get(&attribute) {
            Some(instance) => instance.has_modifier(id),
            None => self.supplier.has_modifier(attribute, id),
        }
    }

    /// MC `getValue` — falls back to the supplier without creating.
    pub fn get_value(&self, attribute: AttributeId) -> f64 {
        match self.attributes.get(&attribute) {
            Some(instance) => instance.get_value(),
            None => self.supplier.get_value(attribute),
        }
    }

    /// MC `getBaseValue`.
    pub fn get_base_value(&self, attribute: AttributeId) -> f64 {
        match self.attributes.get(&attribute) {
            Some(instance) => instance.base_value(),
            None => self.supplier.get_base_value(attribute),
        }
    }

    /// MC `getModifierValue` — NPEs in MC when an instance exists but the
    /// modifier does not; mirrored with a panic.
    pub fn get_modifier_value(&self, attribute: AttributeId, id: &ModifierId) -> f64 {
        match self.attributes.get(&attribute) {
            Some(instance) => instance
                .modifier(id)
                .expect("modifier missing on materialized attribute instance")
                .amount,
            None => self.supplier.get_modifier_value(attribute, id),
        }
    }

    /// MC `addTransientAttributeModifiers` (Multimap). Instances are created
    /// on demand; attributes the supplier does not define are skipped (MC
    /// null-checks `getInstance`).
    pub fn add_transient_attribute_modifiers(&mut self, modifiers: &[(AttributeId, AttributeModifier)]) {
        for (attribute, modifier) in modifiers {
            if let Some(instance) = self.get_instance(*attribute) {
                instance.remove_modifier(&modifier.id.clone());
                instance.add_transient_modifier(modifier.clone());
            }
        }
    }

    /// MC `removeAttributeModifiers` (Multimap) — only touches already
    /// materialized instances.
    pub fn remove_attribute_modifiers(&mut self, modifiers: &[(AttributeId, AttributeModifier)]) {
        for (attribute, modifier) in modifiers {
            if let Some(instance) = self.attributes.get_mut(attribute) {
                instance.remove_modifier(&modifier.id);
            }
        }
    }

    /// MC `assignAllValues`.
    pub fn assign_all_values(&mut self, other: &AttributeMap) {
        for (attribute, instance) in other.attributes.iter() {
            if let Some(target) = self.get_instance(*attribute) {
                target.replace_from(instance);
            }
        }
    }

    /// MC `assignBaseValues`.
    pub fn assign_base_values(&mut self, other: &AttributeMap) {
        for (attribute, instance) in other.attributes.iter() {
            if let Some(target) = self.get_instance(*attribute) {
                target.set_base_value(instance.base_value());
            }
        }
    }

    /// MC `assignPermanentModifiers`.
    pub fn assign_permanent_modifiers(&mut self, other: &AttributeMap) {
        for (attribute, instance) in other.attributes.iter() {
            if let Some(target) = self.get_instance(*attribute) {
                target.add_permanent_modifiers(instance.permanent_modifiers());
            }
        }
    }

    /// MC `resetBaseValue`.
    pub fn reset_base_value(&mut self, attribute: AttributeId) -> bool {
        if !self.supplier.has_attribute(attribute) {
            return false;
        }
        if let Some(instance) = self.attributes.get_mut(&attribute) {
            instance.set_base_value(self.supplier.get_base_value(attribute));
        }
        true
    }

    /// MC `getSyncableAttributes` — materialized instances whose attribute
    /// is client-syncable.
    pub fn syncable_attributes(&self) -> Vec<AttributeId> {
        self.attributes
            .iter()
            .filter(|(id, _)| id.is_client_syncable())
            .map(|(id, _)| *id)
            .collect()
    }

    /// Port of MC's `attributesToSync` accumulation set: modified
    /// (since last clear) instances of client-syncable attributes.
    pub fn get_attributes_to_sync(&self) -> Vec<AttributeId> {
        self.attributes
            .iter()
            .filter(|(id, instance)| id.is_client_syncable() && instance.is_modified())
            .map(|(id, _)| *id)
            .collect()
    }

    /// Port of MC's `attributesToUpdate` accumulation set.
    pub fn get_attributes_to_update(&self) -> Vec<AttributeId> {
        self.attributes
            .iter()
            .filter(|(_, instance)| instance.is_modified())
            .map(|(id, _)| *id)
            .collect()
    }

    /// Clears the modification flags after the caller has broadcast the
    /// pending updates.
    pub fn clear_modified(&mut self) {
        for (_, instance) in self.attributes.iter() {
            instance.take_modified();
        }
    }

    /// MC `pack`.
    pub fn pack(&self) -> Vec<PackedAttributeInstance> {
        self.attributes.values().map(|instance| instance.pack()).collect()
    }

    /// MC `apply(List<Packed>)` — skips packed entries for attributes the
    /// supplier does not define (MC null-checks `getInstance`).
    pub fn apply(&mut self, packed: &[PackedAttributeInstance]) {
        for entry in packed {
            if let Some(instance) = self.get_instance(entry.attribute) {
                instance.apply(entry);
            }
        }
    }
}

// ── Prebuilt suppliers (MC entity classes) ───────────────────────────────

/// MC `LivingEntity.createLivingAttributes`.
pub fn create_living_attributes() -> AttributeSupplierBuilder {
    AttributeSupplier::builder()
        .add(AttributeId::MaxHealth)
        .add(AttributeId::KnockbackResistance)
        .add(AttributeId::MovementSpeed)
        .add(AttributeId::Armor)
        .add(AttributeId::ArmorToughness)
        .add(AttributeId::MaxAbsorption)
        .add(AttributeId::StepHeight)
        .add(AttributeId::Scale)
        .add(AttributeId::Gravity)
        .add(AttributeId::SafeFallDistance)
        .add(AttributeId::FallDamageMultiplier)
        .add(AttributeId::JumpStrength)
        .add(AttributeId::OxygenBonus)
        .add(AttributeId::BurningTime)
        .add(AttributeId::ExplosionKnockbackResistance)
        .add(AttributeId::WaterMovementEfficiency)
        .add(AttributeId::MovementEfficiency)
        .add(AttributeId::AttackKnockback)
        .add(AttributeId::CameraDistance)
        .add(AttributeId::WaypointTransmitRange)
}

/// MC `Mob.createMobAttributes`.
pub fn create_mob_attributes() -> AttributeSupplierBuilder {
    create_living_attributes().add_with_value(AttributeId::FollowRange, 16.0)
}

/// MC `Player.createAttributes`. Note `WaypointTransmitRange` is added a
/// second time with `6.0E7`; `buildKeepingLast` semantics make the player
/// value override the `createLivingAttributes` default.
pub fn create_player_attributes() -> AttributeSupplierBuilder {
    create_living_attributes()
        .add_with_value(AttributeId::AttackDamage, 1.0)
        .add_with_value(AttributeId::MovementSpeed, 0.100_000_001_490_116_12)
        .add(AttributeId::AttackSpeed)
        .add(AttributeId::Luck)
        .add_with_value(AttributeId::BlockInteractionRange, 4.5)
        .add_with_value(AttributeId::EntityInteractionRange, 3.0)
        .add(AttributeId::BlockBreakSpeed)
        .add(AttributeId::SubmergedMiningSpeed)
        .add(AttributeId::SneakingSpeed)
        .add(AttributeId::MiningEfficiency)
        .add(AttributeId::SweepingDamageRatio)
        .add_with_value(AttributeId::WaypointTransmitRange, 6.0e7)
        .add_with_value(AttributeId::WaypointReceiveRange, 6.0e7)
}

/// MC `Animal.createAnimalAttributes`.
pub fn create_animal_attributes() -> AttributeSupplierBuilder {
    create_mob_attributes().add_with_value(AttributeId::TemptRange, 10.0)
}

/// MC `AbstractHorse.createBaseHorseAttributes`.
pub fn create_base_horse_attributes() -> AttributeSupplierBuilder {
    create_animal_attributes()
        .add_with_value(AttributeId::JumpStrength, 0.7)
        .add_with_value(AttributeId::MaxHealth, 53.0)
        .add_with_value(AttributeId::MovementSpeed, 0.224_999_994_039_535_52)
        .add_with_value(AttributeId::StepHeight, 1.0)
        .add_with_value(AttributeId::SafeFallDistance, 6.0)
        .add_with_value(AttributeId::FallDamageMultiplier, 0.5)
}

// ── Tests ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn modifier(name: &str, amount: f64, operation: Operation) -> AttributeModifier {
        AttributeModifier::new(ModifierId::minecraft(name), amount, operation)
    }

    /// Full transcription check of `Attributes.java`: registry name,
    /// default/min/max, and the client-sync flag for all 35 attributes.
    #[test]
    fn registry_transcription_matches_attributes_java() {
        let expected: [(AttributeId, &str, f64, f64, f64, bool); AttributeId::COUNT] = [
            (AttributeId::Armor, "minecraft:armor", 0.0, 0.0, 30.0, true),
            (AttributeId::ArmorToughness, "minecraft:armor_toughness", 0.0, 0.0, 20.0, true),
            (AttributeId::AttackDamage, "minecraft:attack_damage", 2.0, 0.0, 2048.0, false),
            (AttributeId::AttackKnockback, "minecraft:attack_knockback", 0.0, 0.0, 5.0, false),
            (AttributeId::AttackSpeed, "minecraft:attack_speed", 4.0, 0.0, 1024.0, true),
            (AttributeId::BlockBreakSpeed, "minecraft:block_break_speed", 1.0, 0.0, 1024.0, true),
            (AttributeId::BlockInteractionRange, "minecraft:block_interaction_range", 4.5, 0.0, 64.0, true),
            (AttributeId::BurningTime, "minecraft:burning_time", 1.0, 0.0, 1024.0, true),
            (AttributeId::CameraDistance, "minecraft:camera_distance", 4.0, 0.0, 32.0, true),
            (AttributeId::ExplosionKnockbackResistance, "minecraft:explosion_knockback_resistance", 0.0, 0.0, 1.0, true),
            (AttributeId::EntityInteractionRange, "minecraft:entity_interaction_range", 3.0, 0.0, 64.0, true),
            (AttributeId::FallDamageMultiplier, "minecraft:fall_damage_multiplier", 1.0, 0.0, 100.0, true),
            (AttributeId::FlyingSpeed, "minecraft:flying_speed", 0.4, 0.0, 1024.0, true),
            (AttributeId::FollowRange, "minecraft:follow_range", 32.0, 0.0, 2048.0, false),
            (AttributeId::Gravity, "minecraft:gravity", 0.08, -1.0, 1.0, true),
            (AttributeId::JumpStrength, "minecraft:jump_strength", 0.419_999_986_886_978_15, 0.0, 32.0, true),
            (AttributeId::KnockbackResistance, "minecraft:knockback_resistance", 0.0, 0.0, 1.0, false),
            (AttributeId::Luck, "minecraft:luck", 0.0, -1024.0, 1024.0, true),
            (AttributeId::MaxAbsorption, "minecraft:max_absorption", 0.0, 0.0, 2048.0, true),
            (AttributeId::MaxHealth, "minecraft:max_health", 20.0, 1.0, 1024.0, true),
            (AttributeId::MiningEfficiency, "minecraft:mining_efficiency", 0.0, 0.0, 1024.0, true),
            (AttributeId::MovementEfficiency, "minecraft:movement_efficiency", 0.0, 0.0, 1.0, true),
            (AttributeId::MovementSpeed, "minecraft:movement_speed", 0.7, 0.0, 1024.0, true),
            (AttributeId::OxygenBonus, "minecraft:oxygen_bonus", 0.0, 0.0, 1024.0, true),
            (AttributeId::SafeFallDistance, "minecraft:safe_fall_distance", 3.0, -1024.0, 1024.0, true),
            (AttributeId::Scale, "minecraft:scale", 1.0, 0.0625, 16.0, true),
            (AttributeId::SneakingSpeed, "minecraft:sneaking_speed", 0.3, 0.0, 1.0, true),
            (AttributeId::SpawnReinforcements, "minecraft:spawn_reinforcements", 0.0, 0.0, 1.0, false),
            (AttributeId::StepHeight, "minecraft:step_height", 0.6, 0.0, 10.0, true),
            (AttributeId::SubmergedMiningSpeed, "minecraft:submerged_mining_speed", 0.2, 0.0, 20.0, true),
            (AttributeId::SweepingDamageRatio, "minecraft:sweeping_damage_ratio", 0.0, 0.0, 1.0, true),
            (AttributeId::TemptRange, "minecraft:tempt_range", 10.0, 0.0, 2048.0, false),
            (AttributeId::WaterMovementEfficiency, "minecraft:water_movement_efficiency", 0.0, 0.0, 1.0, true),
            (AttributeId::WaypointTransmitRange, "minecraft:waypoint_transmit_range", 0.0, 0.0, 6.0e7, false),
            (AttributeId::WaypointReceiveRange, "minecraft:waypoint_receive_range", 0.0, 0.0, 6.0e7, false),
        ];
        assert_eq!(expected.len(), 35);
        for (id, name, def, min, max, sync) in expected {
            assert_eq!(id.registry_name(), name);
            assert_eq!(AttributeId::from_registry_name(name), Some(id));
            let definition = id.definition();
            assert_eq!(definition.default_value, def, "{name} default");
            assert_eq!(definition.min_value, min, "{name} min");
            assert_eq!(definition.max_value, max, "{name} max");
            assert_eq!(definition.client_syncable, sync, "{name} syncable");
            // MC RangedAttribute constructor invariant: default within range.
            assert!(def >= min && def <= max, "{name} default out of range");
        }
        assert_eq!(AttributeId::ALL.len(), AttributeId::COUNT);
        // Non-syncable spot checks (server-only in MC).
        assert!(!AttributeId::FollowRange.is_client_syncable());
        assert!(!AttributeId::SpawnReinforcements.is_client_syncable());
        assert!(!AttributeId::WaypointTransmitRange.is_client_syncable());
        // Sentiments.
        assert_eq!(AttributeId::Gravity.sentiment(), Sentiment::Neutral);
        assert_eq!(AttributeId::Scale.sentiment(), Sentiment::Neutral);
        assert_eq!(AttributeId::BurningTime.sentiment(), Sentiment::Negative);
        assert_eq!(AttributeId::FallDamageMultiplier.sentiment(), Sentiment::Negative);
        assert_eq!(AttributeId::MaxHealth.sentiment(), Sentiment::Positive);
    }

    /// MC `RangedAttribute.sanitizeValue`: NaN -> min, clamp both ends.
    #[test]
    fn sanitize_value_clamps_like_mc() {
        let luck = AttributeId::Luck.definition();
        assert_eq!(luck.sanitize_value(f64::NAN), -1024.0);
        assert_eq!(luck.sanitize_value(-5000.0), -1024.0);
        assert_eq!(luck.sanitize_value(5000.0), 1024.0);
        assert_eq!(luck.sanitize_value(2.5), 2.5);
        let health = AttributeId::MaxHealth.definition();
        assert_eq!(health.sanitize_value(f64::NAN), 1.0);
        assert_eq!(health.sanitize_value(0.5), 1.0);
    }

    /// Exact MC `calculateValue` math: base 20, +5 AddValue, two x +10%
    /// AddMultipliedBase, +25% AddMultipliedTotal:
    /// (20+5) -> 25; 25 + 25*0.1 + 25*0.1 = 30; 30 * 1.25 = 37.5.
    #[test]
    fn modifier_stacking_order_matches_mc() {
        let mut instance = AttributeInstance::new(AttributeId::MaxHealth);
        assert_eq!(instance.base_value(), 20.0);
        instance.add_transient_modifier(modifier("flat", 5.0, Operation::AddValue));
        instance.add_transient_modifier(modifier("base_mult_1", 0.1, Operation::AddMultipliedBase));
        instance.add_transient_modifier(modifier("base_mult_2", 0.1, Operation::AddMultipliedBase));
        instance.add_transient_modifier(modifier("total_mult", 0.25, Operation::AddMultipliedTotal));
        assert_eq!(instance.get_value(), 37.5);

        // Operation grouping is independent of insertion order.
        let mut shuffled = AttributeInstance::new(AttributeId::MaxHealth);
        shuffled.add_transient_modifier(modifier("total_mult", 0.25, Operation::AddMultipliedTotal));
        shuffled.add_transient_modifier(modifier("base_mult_2", 0.1, Operation::AddMultipliedBase));
        shuffled.add_transient_modifier(modifier("flat", 5.0, Operation::AddValue));
        shuffled.add_transient_modifier(modifier("base_mult_1", 0.1, Operation::AddMultipliedBase));
        assert_eq!(shuffled.get_value(), 37.5);
    }

    /// Computed values are clamped into the attribute range (negative -> min).
    #[test]
    fn value_is_clamped_to_attribute_range() {
        // knockback_resistance range [0, 1].
        let mut instance = AttributeInstance::new(AttributeId::KnockbackResistance);
        instance.set_base_value(-5.0);
        assert_eq!(instance.get_value(), 0.0);
        instance.set_base_value(f64::NAN);
        assert_eq!(instance.get_value(), 0.0);
        instance.set_base_value(0.5);
        instance.add_transient_modifier(modifier("boost", 10.0, Operation::AddValue));
        assert_eq!(instance.get_value(), 1.0);
        // max_health min is 1 (not 0).
        let mut health = AttributeInstance::new(AttributeId::MaxHealth);
        health.set_base_value(-100.0);
        assert_eq!(health.get_value(), 1.0);
    }

    /// MC throws IllegalArgumentException on duplicate modifier ids.
    #[test]
    #[should_panic(expected = "Modifier is already applied on this attribute!")]
    fn duplicate_transient_modifier_panics() {
        let mut instance = AttributeInstance::new(AttributeId::AttackDamage);
        instance.add_transient_modifier(modifier("dup", 1.0, Operation::AddValue));
        instance.add_transient_modifier(modifier("dup", 2.0, Operation::AddValue));
    }

    #[test]
    fn transient_vs_permanent_modifier_removal() {
        let mut instance = AttributeInstance::new(AttributeId::MovementSpeed);
        assert_eq!(instance.get_value(), 0.7);

        // Transient add + remove restores the base value.
        instance.add_transient_modifier(modifier("sprint", 0.3, Operation::AddValue));
        assert_eq!(instance.get_value(), 1.0);
        assert!(instance.remove_modifier(&ModifierId::minecraft("sprint")));
        assert!(!instance.remove_modifier(&ModifierId::minecraft("sprint"))); // gone
        assert_eq!(instance.get_value(), 0.7);

        // addOrUpdateTransientModifier replaces instead of throwing.
        instance.add_or_update_transient_modifier(modifier("gear", 0.1, Operation::AddValue));
        instance.add_or_update_transient_modifier(modifier("gear", 0.2, Operation::AddValue));
        assert_eq!(instance.get_value(), 0.7 + 0.2);
        assert!(instance.remove_modifier(&ModifierId::minecraft("gear")));

        // Permanent modifiers are tracked separately and removed with the
        // same call.
        instance.add_permanent_modifier(modifier("level_up", 0.05, Operation::AddValue));
        assert_eq!(instance.permanent_modifiers().len(), 1);
        assert!(instance.remove_modifier(&ModifierId::minecraft("level_up")));
        assert!(instance.permanent_modifiers().is_empty());

        // addOrReplacePermanentModifier swaps in place.
        instance.add_permanent_modifier(modifier("base", 0.1, Operation::AddValue));
        instance.add_or_replace_permanent_modifier(modifier("base", 0.2, Operation::AddValue));
        assert_eq!(instance.permanent_modifiers().len(), 1);
        assert_eq!(instance.get_value(), 0.7 + 0.2);

        // removeModifiers clears everything.
        instance.add_transient_modifier(modifier("tmp", 0.1, Operation::AddValue));
        instance.remove_modifiers();
        assert!(instance.modifiers().is_empty());
        assert!(instance.permanent_modifiers().is_empty());
        assert_eq!(instance.get_value(), 0.7);
    }

    /// MC addOrUpdateTransientModifier with a changed operation leaves the
    /// stale entry in the old per-operation map (faithful MC quirk), so both
    /// entries contribute to the value.
    #[test]
    fn update_transient_with_new_operation_keeps_stale_entry_like_mc() {
        let mut instance = AttributeInstance::new(AttributeId::AttackDamage); // base 2
        instance.add_or_update_transient_modifier(modifier("m", 1.0, Operation::AddValue));
        instance.add_or_update_transient_modifier(modifier("m", 0.5, Operation::AddMultipliedTotal));
        // modifierById has only the new one...
        assert_eq!(instance.modifiers().len(), 1);
        // ...but the stale AddValue entry still counts: (2+1) * 1.5 = 4.5.
        assert_eq!(instance.get_value(), 4.5);
    }

    /// Spot-check `LivingEntity.createLivingAttributes` defaults against the
    /// source values.
    #[test]
    fn living_attributes_defaults_match_source() {
        let living = create_living_attributes().build();
        assert_eq!(living.get_base_value(AttributeId::MaxHealth), 20.0);
        assert_eq!(living.get_value(AttributeId::MaxHealth), 20.0);
        assert_eq!(living.get_base_value(AttributeId::KnockbackResistance), 0.0);
        assert_eq!(living.get_base_value(AttributeId::MovementSpeed), 0.7);
        assert_eq!(living.get_base_value(AttributeId::Armor), 0.0);
        assert_eq!(living.get_base_value(AttributeId::ArmorToughness), 0.0);
        assert_eq!(living.get_base_value(AttributeId::MaxAbsorption), 0.0);
        assert_eq!(living.get_base_value(AttributeId::StepHeight), 0.6);
        assert_eq!(living.get_base_value(AttributeId::Scale), 1.0);
        assert_eq!(living.get_base_value(AttributeId::Gravity), 0.08);
        assert_eq!(living.get_base_value(AttributeId::SafeFallDistance), 3.0);
        assert_eq!(living.get_base_value(AttributeId::FallDamageMultiplier), 1.0);
        assert_eq!(living.get_base_value(AttributeId::JumpStrength), 0.419_999_986_886_978_15);
        assert_eq!(living.get_base_value(AttributeId::BurningTime), 1.0);
        assert_eq!(living.get_base_value(AttributeId::ExplosionKnockbackResistance), 0.0);
        assert_eq!(living.get_base_value(AttributeId::AttackKnockback), 0.0);
        assert_eq!(living.get_base_value(AttributeId::CameraDistance), 4.0);
        assert_eq!(living.get_base_value(AttributeId::WaypointTransmitRange), 0.0);
        // 20 attributes, and notably NO follow_range / attack_damage.
        assert_eq!(living.attributes().len(), 20);
        assert!(!living.has_attribute(AttributeId::FollowRange));
        assert!(!living.has_attribute(AttributeId::AttackDamage));
    }

    /// `Mob.createMobAttributes` and `Player.createAttributes`.
    #[test]
    fn mob_and_player_suppliers_match_source() {
        let mob = create_mob_attributes().build();
        // Mob overrides follow_range with 16.0 (registry default is 32.0).
        assert_eq!(mob.get_base_value(AttributeId::FollowRange), 16.0);
        assert_eq!(mob.attributes().len(), 21);

        let player = create_player_attributes().build();
        assert_eq!(player.get_base_value(AttributeId::AttackDamage), 1.0);
        assert_eq!(player.get_base_value(AttributeId::MovementSpeed), 0.100_000_001_490_116_12);
        assert_eq!(player.get_base_value(AttributeId::AttackSpeed), DEFAULT_ATTACK_SPEED);
        assert_eq!(player.get_base_value(AttributeId::Luck), 0.0);
        assert_eq!(player.get_base_value(AttributeId::Armor), 0.0);
        assert_eq!(player.get_base_value(AttributeId::BlockInteractionRange), 4.5);
        assert_eq!(player.get_base_value(AttributeId::EntityInteractionRange), 3.0);
        assert_eq!(player.get_base_value(AttributeId::BlockBreakSpeed), 1.0);
        assert_eq!(player.get_base_value(AttributeId::SneakingSpeed), 0.3);
        // Duplicate add keeps the LAST value (buildKeepingLast): the player
        // waypoint transmit range overrides the living default of 0.0.
        assert_eq!(player.get_base_value(AttributeId::WaypointTransmitRange), 6.0e7);
        assert_eq!(player.get_base_value(AttributeId::WaypointReceiveRange), 6.0e7);
        assert!(!player.has_attribute(AttributeId::FollowRange));
        // 20 living + 11 new player additions (MovementSpeed and
        // WaypointTransmitRange are re-adds that override in place).
        assert_eq!(player.attributes().len(), 31);

        let animal = create_animal_attributes().build();
        assert_eq!(animal.get_base_value(AttributeId::TemptRange), 10.0);
        let horse = create_base_horse_attributes().build();
        assert_eq!(horse.get_base_value(AttributeId::JumpStrength), 0.7);
        assert_eq!(horse.get_base_value(AttributeId::MaxHealth), 53.0);
        assert_eq!(horse.get_base_value(AttributeId::MovementSpeed), 0.224_999_994_039_535_52);
        assert_eq!(horse.get_base_value(AttributeId::StepHeight), 1.0);
        assert_eq!(horse.get_base_value(AttributeId::SafeFallDistance), 6.0);
        assert_eq!(horse.get_base_value(AttributeId::FallDamageMultiplier), 0.5);
    }

    #[test]
    #[should_panic(expected = "Can't find attribute")]
    fn supplier_get_value_panics_for_missing_attribute() {
        let living = create_living_attributes().build();
        living.get_value(AttributeId::FollowRange);
    }

    /// MC `AttributeMap` lookup semantics: value lookups fall back to the
    /// supplier without materializing; `get_instance` materializes and
    /// caches; unregistered attributes yield None.
    #[test]
    fn attribute_map_lookup_semantics() {
        let mut map = AttributeMap::new(create_player_attributes().build());

        // Fallback reads do not create instances.
        assert_eq!(map.get_value(AttributeId::MaxHealth), 20.0);
        assert_eq!(map.get_base_value(AttributeId::AttackDamage), 1.0);
        assert!(map.has_attribute(AttributeId::MaxHealth));
        assert!(!map.has_attribute(AttributeId::FollowRange));
        assert_eq!(map.instance_count(), 0);

        // get_instance materializes + caches; follow_range is not in the
        // player supplier, so getInstance returns None (MC null).
        assert!(map.get_instance(AttributeId::MaxHealth).is_some());
        assert_eq!(map.instance_count(), 1);
        assert!(map.get_instance(AttributeId::MaxHealth).is_some());
        assert_eq!(map.instance_count(), 1);
        assert!(map.get_instance(AttributeId::FollowRange).is_none());
        assert_eq!(map.instance_count(), 1);

        // Mutating the instance changes map reads.
        map.get_instance(AttributeId::MaxHealth)
            .unwrap()
            .set_base_value(30.0);
        assert_eq!(map.get_value(AttributeId::MaxHealth), 30.0);
        // Unmodified attributes are not in the sync/update sets; max_health
        // (client-syncable) is.
        assert_eq!(map.get_attributes_to_sync(), vec![AttributeId::MaxHealth]);
        assert_eq!(map.get_attributes_to_update(), vec![AttributeId::MaxHealth]);
        map.clear_modified();
        assert!(map.get_attributes_to_sync().is_empty());

        // reset_base_value restores the supplier default.
        assert!(map.reset_base_value(AttributeId::MaxHealth));
        assert_eq!(map.get_value(AttributeId::MaxHealth), 20.0);
        assert!(!map.reset_base_value(AttributeId::FollowRange));

        // Multimap-style add/remove.
        map.add_transient_attribute_modifiers(&[
            (AttributeId::MovementSpeed, modifier("speed_boost", 0.1, Operation::AddValue)),
            // follow_range is skipped entirely (not in the player supplier).
            (AttributeId::FollowRange, modifier("ignored", 99.0, Operation::AddValue)),
        ]);
        assert_eq!(map.get_value(AttributeId::MovementSpeed), 0.100_000_001_490_116_12 + 0.1);
        map.remove_attribute_modifiers(&[(
            AttributeId::MovementSpeed,
            modifier("speed_boost", 0.1, Operation::AddValue),
        )]);
        assert_eq!(map.get_value(AttributeId::MovementSpeed), 0.100_000_001_490_116_12);
        assert_eq!(map.syncable_attributes().len(), map.instance_count());
    }

    /// set_base_value with the same value does not invalidate (MC equality
    /// check) — observable via the modified flag.
    #[test]
    fn set_base_value_only_dirties_on_change() {
        let mut map = AttributeMap::new(create_living_attributes().build());
        map.get_instance(AttributeId::MaxHealth);
        map.clear_modified();
        map.get_instance(AttributeId::MaxHealth).unwrap().set_base_value(20.0);
        assert!(map.get_attributes_to_update().is_empty());
        map.get_instance(AttributeId::MaxHealth).unwrap().set_base_value(21.0);
        assert_eq!(map.get_attributes_to_update(), vec![AttributeId::MaxHealth]);
    }

    /// pack/apply roundtrip and assignAllValues between maps.
    #[test]
    fn pack_apply_and_assign_roundtrip() {
        let mut source = AttributeMap::new(create_mob_attributes().build());
        source
            .get_instance(AttributeId::MaxHealth)
            .unwrap()
            .add_permanent_modifier(modifier("village_hero", 10.0, Operation::AddValue));
        source
            .get_instance(AttributeId::MaxHealth)
            .unwrap()
            .add_transient_modifier(modifier("temp", 5.0, Operation::AddValue));
        source
            .get_instance(AttributeId::MovementSpeed)
            .unwrap()
            .set_base_value(0.3);
        assert_eq!(source.get_value(AttributeId::MaxHealth), 35.0);

        // pack keeps only base + permanent modifiers.
        let packed = source.pack();
        let health_packed = packed
            .iter()
            .find(|p| p.attribute == AttributeId::MaxHealth)
            .expect("max_health was materialized");
        assert_eq!(health_packed.base_value, 20.0);
        assert_eq!(health_packed.modifiers.len(), 1);
        assert_eq!(health_packed.modifiers[0].id, ModifierId::minecraft("village_hero"));

        // apply onto a fresh map; transient modifiers are not restored.
        let mut target = AttributeMap::new(create_mob_attributes().build());
        target.apply(&packed);
        assert_eq!(target.get_value(AttributeId::MaxHealth), 30.0);
        assert_eq!(target.get_base_value(AttributeId::MovementSpeed), 0.3);

        // assignAllValues copies the full instance state (incl. transient).
        let mut twin = AttributeMap::new(create_mob_attributes().build());
        twin.assign_all_values(&source);
        assert_eq!(twin.get_value(AttributeId::MaxHealth), 35.0);

        // Serde derives exist on all persistable types.
        fn assert_serde<T: Serialize + serde::de::DeserializeOwned>() {}
        assert_serde::<AttributeModifier>();
        assert_serde::<PackedAttributeInstance>();
        assert_serde::<AttributeId>();
        assert_serde::<Operation>();
        assert_serde::<ModifierId>();
    }

    /// Unknown registry names and missing modifier lookups panic exactly
    /// like MC (IllegalArgumentException / NPE equivalents).
    #[test]
    #[should_panic(expected = "Can't find modifier")]
    fn supplier_get_modifier_value_panics_when_missing() {
        let living = create_living_attributes().build();
        living.get_modifier_value(AttributeId::MaxHealth, &ModifierId::minecraft("nope"));
    }

    #[test]
    fn modifier_id_parsing_matches_identifier() {
        let parsed = ModifierId::parse("base_attack_damage").unwrap();
        assert_eq!(parsed.as_str(), "minecraft:base_attack_damage");
        let custom = ModifierId::parse("mod:buff").unwrap();
        assert_eq!(custom.namespace(), "mod");
        assert_eq!(custom.path(), "buff");
        assert!(ModifierId::parse("").is_none());
        assert!(ModifierId::parse("a:").is_none());
        assert_eq!(Operation::by_id(0), Operation::AddValue);
        assert_eq!(Operation::by_id(2), Operation::AddMultipliedTotal);
        assert_eq!(Operation::by_id(99), Operation::AddValue); // ZERO strategy
    }
}
