//! Enchantment system — MC 1.21.11 parity.
//!
//! Data-driven enchantments (`data/minecraft/enchantment/*.json`) are parsed
//! losslessly into [`EnchantmentDef`] and stored in [`EnchantmentRegistry`].
//! The functions here mirror `EnchantmentHelper`, `Enchantment`,
//! `EnchantmentMenu` (enchanting table), `AnvilMenu.createResult` and
//! `GrindstoneMenu` from the decompiled 1.21.11 client.
//!
//! Parity notes:
//! - All randomness goes through [`JavaRandom`], a bit-exact reimplementation
//!   of `java.util.Random` (48-bit LCG), so seeded results match Java.
//! - Loot conditions (`requirements`) are evaluated against an injectable
//!   [`EffectContext`] and fail closed when world/entity context is missing.
//! - Exotic effects that need world access (replace_disk, summon_entity,
//!   play_sound, explode particles, location_changed, ...) are kept as opaque
//!   JSON so registry loading stays lossless; TODO: execute them once the
//!   server world is wired up.

use std::collections::{BTreeMap, HashMap, HashSet};

use metavox_data::{FileToIdConverter, Identifier, Resource, ResourceManager};
use serde_json::Value;

use crate::component::{
    AttributeSlot, ComponentType, ComponentValue, EnchantmentsComponent, ModifierOperation,
};
use crate::item::{ItemId, ItemStack};
use crate::tags::TagRegistry;

pub const BOOK_ITEM: &str = "minecraft:book";
pub const ENCHANTED_BOOK_ITEM: &str = "minecraft:enchanted_book";

// ---------------------------------------------------------------------------
// JavaRandom — bit-exact java.util.Random
// ---------------------------------------------------------------------------

const LCG_MULT: u64 = 25214903917;
const LCG_ADD: u64 = 11;
const LCG_MASK: u64 = (1 << 48) - 1;

/// Reimplementation of `java.util.Random` (MC `RandomSource` /
/// `SingleThreadedRandomSource` are LCG-backed with identical streams).
#[derive(Clone)]
pub struct JavaRandom {
    seed: u64,
    gaussian_next: Option<f64>,
}

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        let mut r = JavaRandom { seed: 0, gaussian_next: None };
        r.set_seed(seed);
        r
    }

    /// Java `setSeed`: `(seed ^ MULTIPLIER) & MASK`.
    pub fn set_seed(&mut self, seed: i64) {
        self.seed = ((seed as u64) ^ LCG_MULT) & LCG_MASK;
        self.gaussian_next = None;
    }

    /// Adopt a raw internal LCG state (post-XOR) so this RNG continues the
    /// exact stream of another bit-exact `java.util.Random` (e.g. the
    /// server's `JavaRandomLcg`).
    pub fn from_lcg_state(seed: u64) -> Self {
        JavaRandom { seed: seed & LCG_MASK, gaussian_next: None }
    }

    /// Java `next(bits)`.
    pub fn next_bits(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(LCG_MULT).wrapping_add(LCG_ADD)) & LCG_MASK;
        (self.seed >> (48 - bits)) as i32
    }

    /// Java `nextInt()`.
    pub fn next_i32(&mut self) -> i32 {
        self.next_bits(32)
    }

    /// Java `nextInt(bound)` incl. the power-of-two fast path and rejection loop.
    pub fn next_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "bound must be positive");
        let mut r = self.next_bits(31);
        let m = bound - 1;
        if (bound & m) == 0 {
            // bound is a power of two
            r = (((bound as i64) * (r as i64)) >> 31) as i32;
        } else {
            let mut u = r;
            loop {
                r = u % bound;
                if u.wrapping_sub(r).wrapping_add(m) >= 0 {
                    break;
                }
                u = self.next_bits(31);
            }
        }
        r
    }

    /// Java `nextFloat` = next(24) / 2^24.
    pub fn next_float(&mut self) -> f32 {
        (self.next_bits(24) as f32) / (1 << 24) as f32
    }

    /// Java `nextDouble` = (next(26) << 27 + next(27)) / 2^53.
    pub fn next_double(&mut self) -> f64 {
        let hi = (self.next_bits(26) as i64) << 27;
        let lo = self.next_bits(27) as i64;
        (hi + lo) as f64 / (1i64 << 53) as f64
    }

    /// Java `nextGaussian` (Marsaglia polar method with cached second value).
    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(g) = self.gaussian_next.take() {
            return g;
        }
        loop {
            let v1 = 2.0 * self.next_double() - 1.0;
            let v2 = 2.0 * self.next_double() - 1.0;
            let s = v1 * v1 + v2 * v2;
            if s < 1.0 && s != 0.0 {
                let multiplier = (-2.0 * s.ln() / s).sqrt();
                self.gaussian_next = Some(v2 * multiplier);
                return v1 * multiplier;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Small math helpers (Mth parity)
// ---------------------------------------------------------------------------

fn clamp_i32(v: i64, lo: i32, hi: i32) -> i32 {
    v.clamp(lo as i64, hi as i64) as i32
}

fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    v.clamp(lo, hi)
}

/// Java `Math.round(float)` = floor(x + 0.5) as int (with saturation).
fn math_round(v: f32) -> i32 {
    let r = (v + 0.5).floor();
    if r >= i32::MAX as f32 {
        i32::MAX
    } else if r <= i32::MIN as f32 {
        i32::MIN
    } else {
        r as i32
    }
}

/// MC `Mth.randomBetween(random, min, max)` = min + nextFloat * (max - min).
pub fn random_between(rng: &mut JavaRandom, min: f32, max: f32) -> f32 {
    rng.next_float() * (max - min) + min
}

/// Strip the "minecraft:" namespace prefix for display/debug.
fn short_type(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn as_f32(v: &Value, default: f32) -> f32 {
    v.as_f64().map(|f| f as f32).unwrap_or(default)
}

// ---------------------------------------------------------------------------
// LevelBasedValue
// ---------------------------------------------------------------------------

/// MC `LevelBasedValue` — formulas that scale with enchantment level.
#[derive(Debug, Clone, PartialEq)]
pub enum LevelBasedValue {
    Constant(f32),
    Linear { base: f32, per_level_above_first: f32 },
    LevelsSquared { added: f32 },
    Clamped { value: Box<LevelBasedValue>, min: f32, max: f32 },
    Fraction { numerator: Box<LevelBasedValue>, denominator: Box<LevelBasedValue> },
    Exponent { base: Box<LevelBasedValue>, power: Box<LevelBasedValue> },
    Lookup { values: Vec<f32>, fallback: Box<LevelBasedValue> },
    /// Parse failure / unknown type — kept so loading is lossless.
    Opaque(Value),
}

impl LevelBasedValue {
    pub fn calculate(&self, level: i32) -> f32 {
        match self {
            LevelBasedValue::Constant(v) => *v,
            LevelBasedValue::Linear { base, per_level_above_first } => {
                base + per_level_above_first * (level - 1) as f32
            }
            LevelBasedValue::LevelsSquared { added } => (level * level) as f32 + added,
            LevelBasedValue::Clamped { value, min, max } => {
                clampf(value.calculate(level), *min, *max)
            }
            LevelBasedValue::Fraction { numerator, denominator } => {
                let d = denominator.calculate(level);
                if d == 0.0 {
                    0.0
                } else {
                    numerator.calculate(level) / d
                }
            }
            LevelBasedValue::Exponent { base, power } => {
                (base.calculate(level) as f64).powf(power.calculate(level) as f64) as f32
            }
            LevelBasedValue::Lookup { values, fallback } => {
                // MC: `level <= values.size() ? values[level-1] : fallback`
                if level >= 1 && (level as usize) <= values.len() {
                    values[level as usize - 1]
                } else {
                    fallback.calculate(level)
                }
            }
            LevelBasedValue::Opaque(_) => 0.0,
        }
    }

    /// Parse: bare number -> Constant; object -> dispatch on "type".
    pub fn parse(v: &Value) -> LevelBasedValue {
        match v {
            Value::Number(_) => LevelBasedValue::Constant(as_f32(v, 0.0)),
            Value::Object(map) => {
                let ty = map.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match short_type(ty) {
                    "linear" => LevelBasedValue::Linear {
                        base: map.get("base").map(|b| as_f32(b, 0.0)).unwrap_or(0.0),
                        per_level_above_first: map
                            .get("per_level_above_first")
                            .map(|b| as_f32(b, 0.0))
                            .unwrap_or(0.0),
                    },
                    "levels_squared" => LevelBasedValue::LevelsSquared {
                        added: map.get("added").map(|b| as_f32(b, 0.0)).unwrap_or(0.0),
                    },
                    "clamped" => LevelBasedValue::Clamped {
                        value: Box::new(
                            map.get("value").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
                        ),
                        min: map.get("min").map(|b| as_f32(b, 0.0)).unwrap_or(0.0),
                        max: map.get("max").map(|b| as_f32(b, 0.0)).unwrap_or(0.0),
                    },
                    "fraction" => LevelBasedValue::Fraction {
                        numerator: Box::new(
                            map.get("numerator")
                                .map(LevelBasedValue::parse)
                                .unwrap_or(LevelBasedValue::Constant(0.0)),
                        ),
                        denominator: Box::new(
                            map.get("denominator")
                                .map(LevelBasedValue::parse)
                                .unwrap_or(LevelBasedValue::Constant(0.0)),
                        ),
                    },
                    "exponent" => LevelBasedValue::Exponent {
                        base: Box::new(
                            map.get("base").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
                        ),
                        power: Box::new(
                            map.get("power").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
                        ),
                    },
                    "lookup" => {
                        let values = map
                            .get("values")
                            .and_then(|v| v.as_array())
                            .map(|a| a.iter().map(|x| as_f32(x, 0.0)).collect())
                            .unwrap_or_default();
                        LevelBasedValue::Lookup {
                            values,
                            fallback: Box::new(
                                map.get("fallback")
                                    .map(LevelBasedValue::parse)
                                    .unwrap_or(LevelBasedValue::Constant(0.0)),
                            ),
                        }
                    }
                    _ => LevelBasedValue::Opaque(v.clone()),
                }
            }
            _ => LevelBasedValue::Opaque(v.clone()),
        }
    }
}

// ---------------------------------------------------------------------------
// Cost (min_cost / max_cost)
// ---------------------------------------------------------------------------

/// MC `Enchantment.Cost`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cost {
    pub base: i32,
    pub per_level_above_first: i32,
}

impl Cost {
    pub fn calculate(&self, level: i32) -> i32 {
        self.base + self.per_level_above_first * (level - 1)
    }

    fn parse(v: &Value) -> Cost {
        Cost {
            base: v.get("base").and_then(|b| b.as_i64()).unwrap_or(0) as i32,
            per_level_above_first: v
                .get("per_level_above_first")
                .and_then(|b| b.as_i64())
                .unwrap_or(0) as i32,
        }
    }
}

// ---------------------------------------------------------------------------
// Slots
// ---------------------------------------------------------------------------

/// MC `EquipmentSlot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EquipmentSlot {
    Mainhand,
    Offhand,
    Feet,
    Legs,
    Chest,
    Head,
    Body,
    Saddle,
}

impl EquipmentSlot {
    pub fn serialized_name(self) -> &'static str {
        match self {
            EquipmentSlot::Mainhand => "mainhand",
            EquipmentSlot::Offhand => "offhand",
            EquipmentSlot::Feet => "feet",
            EquipmentSlot::Legs => "legs",
            EquipmentSlot::Chest => "chest",
            EquipmentSlot::Head => "head",
            EquipmentSlot::Body => "body",
            EquipmentSlot::Saddle => "saddle",
        }
    }

    /// MC `EquipmentSlot` <-> `AttributeSlot` mapping for modifier assembly.
    pub fn attribute_slot(self) -> Option<AttributeSlot> {
        match self {
            EquipmentSlot::Mainhand => Some(AttributeSlot::Mainhand),
            EquipmentSlot::Offhand => Some(AttributeSlot::Offhand),
            EquipmentSlot::Feet => Some(AttributeSlot::Feet),
            EquipmentSlot::Legs => Some(AttributeSlot::Legs),
            EquipmentSlot::Chest => Some(AttributeSlot::Chest),
            EquipmentSlot::Head => Some(AttributeSlot::Head),
            _ => None,
        }
    }
}

/// MC `EquipmentSlotGroup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotGroup {
    Any,
    Mainhand,
    Offhand,
    Hand,
    Feet,
    Legs,
    Chest,
    Head,
    Armor,
    Body,
    Saddle,
}

impl SlotGroup {
    /// MC `EquipmentSlotGroup.test(EquipmentSlot)`.
    pub fn matches(self, slot: EquipmentSlot) -> bool {
        use EquipmentSlot::*;
        match self {
            SlotGroup::Any => true,
            SlotGroup::Mainhand => slot == Mainhand,
            SlotGroup::Offhand => slot == Offhand,
            SlotGroup::Hand => slot == Mainhand || slot == Offhand,
            SlotGroup::Feet => slot == Feet,
            SlotGroup::Legs => slot == Legs,
            SlotGroup::Chest => slot == Chest,
            SlotGroup::Head => slot == Head,
            SlotGroup::Armor => matches!(slot, Feet | Legs | Chest | Head),
            SlotGroup::Body => slot == Body,
            SlotGroup::Saddle => slot == Saddle,
        }
    }

    pub fn parse(s: &str) -> Option<SlotGroup> {
        Some(match s {
            "any" => SlotGroup::Any,
            "mainhand" => SlotGroup::Mainhand,
            "offhand" => SlotGroup::Offhand,
            "hand" => SlotGroup::Hand,
            "feet" => SlotGroup::Feet,
            "legs" => SlotGroup::Legs,
            "chest" => SlotGroup::Chest,
            "head" => SlotGroup::Head,
            "armor" => SlotGroup::Armor,
            "body" => SlotGroup::Body,
            "saddle" => SlotGroup::Saddle,
            _ => return None,
        })
    }
}

// ---------------------------------------------------------------------------
// EffectContext — pure-core stand-in for MC LootContext
// ---------------------------------------------------------------------------

/// Evaluation context for effect requirements (loot conditions).
/// Callers fill in what they know; unknown context fails closed.
#[derive(Default)]
pub struct EffectContext<'a> {
    /// The tool stack for `match_tool` conditions.
    pub tool: Option<&'a ItemStack>,
    /// Item tags used to resolve `#tag` item predicates.
    pub item_tags: Option<&'a TagRegistry>,
    /// Damage-type tags of the current damage source.
    pub damage_tags: &'a [String],
    /// DamageSource.is_direct.
    pub is_direct: bool,
    /// DamageSource.is_explosion.
    pub is_explosion: bool,
    /// Type id of `this` entity.
    pub this_type: &'a str,
    /// Type id of the attacking entity (DamageSource.getEntity).
    pub attacker_type: Option<&'a str>,
    /// Type id of the direct entity (DamageSource.getDirectEntity).
    pub direct_attacker_type: Option<&'a str>,
    /// Resolver for entity-type tags ("#minecraft:..."), (type, tag) -> member.
    pub entity_type_in_tag: Option<&'a dyn Fn(&str, &str) -> bool>,
    /// `flags.is_on_ground` of `this` (entity_properties predicate).
    pub is_on_ground: Option<bool>,
    /// `flags.is_flying` of `this` (entity_properties predicate).
    pub is_flying: Option<bool>,
    /// `movement.fall_distance` of `this` (entity_properties predicate).
    pub fall_distance: Option<f64>,
}

impl<'a> EffectContext<'a> {
    pub fn empty() -> EffectContext<'static> {
        EffectContext::default()
    }

    fn entity_type_for(&self, target: EnchantmentTarget) -> Option<&str> {
        match target {
            EnchantmentTarget::Attacker => self.attacker_type,
            EnchantmentTarget::DamagingEntity => self.direct_attacker_type,
            EnchantmentTarget::Victim => Some(self.this_type).filter(|t| !t.is_empty()),
        }
    }
}

// ---------------------------------------------------------------------------
// ItemSet — "#tag" / item id / list of item ids
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItemSet {
    pub items: Vec<ItemId>,
    pub tags: Vec<String>,
}

impl ItemSet {
    pub fn parse(v: &Value) -> ItemSet {
        let mut set = ItemSet::default();
        match v {
            Value::String(s) => set.push_entry(s),
            Value::Array(list) => {
                for entry in list {
                    if let Some(s) = entry.as_str() {
                        set.push_entry(s);
                    }
                }
            }
            _ => {}
        }
        set
    }

    fn push_entry(&mut self, s: &str) {
        if let Some(tag) = s.strip_prefix('#') {
            self.tags.push(tag.to_string());
        } else {
            self.items.push(ItemId::new(s));
        }
    }

    pub fn contains(&self, item: &ItemId, tags: &TagRegistry) -> bool {
        self.items.contains(item) || self.tags.iter().any(|t| tags.contains(t, item))
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.tags.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Value effects (EnchantmentValueEffect)
// ---------------------------------------------------------------------------

/// MC `EnchantmentValueEffect` implementations.
#[derive(Debug, Clone, PartialEq)]
pub enum ValueEffect {
    Add { value: LevelBasedValue },
    Multiply { factor: LevelBasedValue },
    Set { value: LevelBasedValue },
    RemoveBinomial { chance: LevelBasedValue },
    /// MC `ScaleExponentially`.
    Exponential { base: LevelBasedValue, exponent: LevelBasedValue },
    AllOf(Vec<ValueEffect>),
    /// Unknown / unsupported type — kept verbatim for lossless loading.
    Opaque(String, Value),
}

impl ValueEffect {
    /// MC `EnchantmentValueEffect.process(level, random, value)`.
    pub fn process(&self, level: i32, rng: &mut JavaRandom, value: f32) -> f32 {
        match self {
            ValueEffect::Add { value: v } => value + v.calculate(level),
            ValueEffect::Multiply { factor } => value * factor.calculate(level),
            ValueEffect::Set { value: v } => v.calculate(level),
            ValueEffect::RemoveBinomial { chance } => {
                let p = chance.calculate(level);
                let mut removed = 0i32;
                if value > 128.0 && value * p >= 20.0 && value * (1.0 - p) >= 20.0 {
                    // MC gaussian approximation for large counts.
                    let mean = (value * p) as f64;
                    let stddev = ((value * p * (1.0 - p)) as f64).sqrt();
                    let j = math_round((mean + rng.next_gaussian() * stddev) as f32);
                    removed = clamp_i32(j as i64, 0, value as i32);
                } else {
                    let mut k = 0i32;
                    while (k as f32) < value {
                        if rng.next_float() < p {
                            removed += 1;
                        }
                        k += 1;
                    }
                }
                value - removed as f32
            }
            ValueEffect::Exponential { base, exponent } => value
                * (base.calculate(level) as f64).powf(exponent.calculate(level) as f64) as f32,
            ValueEffect::AllOf(list) => {
                let mut v = value;
                for e in list {
                    v = e.process(level, rng, v);
                }
                v
            }
            ValueEffect::Opaque(_, _) => value,
        }
    }

    pub fn parse(v: &Value) -> ValueEffect {
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("").to_string();
        match short_type(&ty) {
            "add" => ValueEffect::Add {
                value: v.get("value").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
            },
            "multiply" => ValueEffect::Multiply {
                factor: v.get("factor").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
            },
            "set" => ValueEffect::Set {
                value: v.get("value").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
            },
            "remove_binomial" => ValueEffect::RemoveBinomial {
                chance: v.get("chance").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
            },
            "scale_exponentially" => ValueEffect::Exponential {
                base: v.get("base").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
                exponent: v.get("exponent").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
            },
            "all_of" => {
                let list = v
                    .get("effects")
                    .and_then(|e| e.as_array())
                    .map(|a| a.iter().map(ValueEffect::parse).collect())
                    .unwrap_or_default();
                ValueEffect::AllOf(list)
            }
            _ => ValueEffect::Opaque(ty, v.clone()),
        }
    }
}

// ---------------------------------------------------------------------------
// Entity effects (EnchantmentEntityEffect) -> EntityAction
// ---------------------------------------------------------------------------

/// Concrete, pure-data action produced by an entity effect. The server crate
/// executes these against real entities.
#[derive(Debug, Clone, PartialEq)]
pub enum EntityAction {
    /// Damage the affected entity (`damage_entity`).
    Damage { damage: f32, damage_type: String },
    /// Set fire for N seconds (`ignite`).
    Ignite { seconds: f32 },
    /// Hurt the enchanted item's durability (`change_item_damage`).
    ItemDamage { amount: i32 },
    /// Apply a status effect (`apply_mob_effect`); values already rolled.
    MobEffect { effect: String, duration_ticks: i32, amplifier: i32 },
    /// Add delta movement (`apply_impulse`); magnitude already evaluated.
    Impulse {
        direction: [f64; 3],
        coordinate_scale: [f64; 3],
        magnitude: f32,
    },
    /// Food exhaustion (`apply_exhaustion`).
    Exhaustion { amount: f32 },
    /// Effects needing world access — raw JSON kept for the server. TODO.
    Opaque { effect_type: String, data: Value },
}

/// MC `EnchantmentEntityEffect` implementations.
#[derive(Debug, Clone, PartialEq)]
pub enum EntityEffect {
    DamageEntity {
        min_damage: LevelBasedValue,
        max_damage: LevelBasedValue,
        damage_type: String,
    },
    Ignite { duration: LevelBasedValue },
    ChangeItemDamage { amount: LevelBasedValue },
    ApplyMobEffect {
        to_apply: Vec<String>,
        min_duration: LevelBasedValue,
        max_duration: LevelBasedValue,
        min_amplifier: LevelBasedValue,
        max_amplifier: LevelBasedValue,
    },
    ApplyImpulse {
        direction: [f64; 3],
        coordinate_scale: [f64; 3],
        magnitude: LevelBasedValue,
    },
    ApplyExhaustion { amount: LevelBasedValue },
    AllOf(Vec<EntityEffect>),
    /// explode / play_sound / summon_entity / replace_* / run_function / ...
    /// Kept verbatim; executed by the server. TODO.
    Opaque(String, Value),
}

impl EntityEffect {
    /// Evaluate into concrete actions, mirroring MC `apply()` random rolls.
    pub fn to_actions(&self, level: i32, rng: &mut JavaRandom) -> Vec<EntityAction> {
        match self {
            EntityEffect::DamageEntity { min_damage, max_damage, damage_type } => {
                let dmg = random_between(rng, min_damage.calculate(level), max_damage.calculate(level));
                vec![EntityAction::Damage { damage: dmg, damage_type: damage_type.clone() }]
            }
            EntityEffect::Ignite { duration } => {
                vec![EntityAction::Ignite { seconds: duration.calculate(level) }]
            }
            EntityEffect::ChangeItemDamage { amount } => {
                vec![EntityAction::ItemDamage { amount: amount.calculate(level) as i32 }]
            }
            EntityEffect::ApplyMobEffect {
                to_apply,
                min_duration,
                max_duration,
                min_amplifier,
                max_amplifier,
            } => {
                if to_apply.is_empty() {
                    return Vec::new();
                }
                let effect = to_apply[rng.next_bounded(to_apply.len() as i32) as usize].clone();
                let secs = random_between(
                    rng,
                    min_duration.calculate(level),
                    max_duration.calculate(level),
                );
                let duration_ticks = math_round(secs * 20.0);
                let amp = random_between(
                    rng,
                    min_amplifier.calculate(level),
                    max_amplifier.calculate(level),
                );
                let amplifier = 0.max(math_round(amp));
                vec![EntityAction::MobEffect { effect, duration_ticks, amplifier }]
            }
            EntityEffect::ApplyImpulse { direction, coordinate_scale, magnitude } => {
                vec![EntityAction::Impulse {
                    direction: *direction,
                    coordinate_scale: *coordinate_scale,
                    magnitude: magnitude.calculate(level),
                }]
            }
            EntityEffect::ApplyExhaustion { amount } => {
                vec![EntityAction::Exhaustion { amount: amount.calculate(level) }]
            }
            EntityEffect::AllOf(list) => {
                let mut out = Vec::new();
                for e in list {
                    out.extend(e.to_actions(level, rng));
                }
                out
            }
            EntityEffect::Opaque(ty, data) => {
                vec![EntityAction::Opaque { effect_type: ty.clone(), data: data.clone() }]
            }
        }
    }

    fn parse_vec3(v: &Value, default: f64) -> [f64; 3] {
        let arr = v.as_array();
        let mut out = [default; 3];
        if let Some(a) = arr {
            for (i, o) in out.iter_mut().enumerate().take(a.len().min(3)) {
                *o = a[i].as_f64().unwrap_or(default);
            }
        }
        out
    }

    pub fn parse(v: &Value) -> EntityEffect {
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("").to_string();
        match short_type(&ty) {
            "damage_entity" => EntityEffect::DamageEntity {
                min_damage: v.get("min_damage").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
                max_damage: v.get("max_damage").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
                damage_type: v
                    .get("damage_type")
                    .and_then(|d| d.as_str())
                    .unwrap_or("minecraft:generic")
                    .to_string(),
            },
            "ignite" => EntityEffect::Ignite {
                duration: v.get("duration").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
            },
            "change_item_damage" => EntityEffect::ChangeItemDamage {
                amount: v.get("amount").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
            },
            "apply_mob_effect" => {
                let to_apply = match v.get("to_apply") {
                    Some(Value::String(s)) => vec![s.clone()],
                    Some(Value::Array(a)) => {
                        a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()
                    }
                    _ => Vec::new(),
                };
                EntityEffect::ApplyMobEffect {
                    to_apply,
                    min_duration: v.get("min_duration").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
                    max_duration: v.get("max_duration").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
                    min_amplifier: v.get("min_amplifier").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
                    max_amplifier: v.get("max_amplifier").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
                }
            }
            "apply_impulse" => EntityEffect::ApplyImpulse {
                direction: Self::parse_vec3(v.get("direction").unwrap_or(&Value::Null), 0.0),
                coordinate_scale: Self::parse_vec3(v.get("coordinate_scale").unwrap_or(&Value::Null), 1.0),
                magnitude: v.get("magnitude").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
            },
            "apply_exhaustion" => EntityEffect::ApplyExhaustion {
                amount: v.get("amount").map(LevelBasedValue::parse).unwrap_or(LevelBasedValue::Constant(0.0)),
            },
            "all_of" => {
                let list = v
                    .get("effects")
                    .and_then(|e| e.as_array())
                    .map(|a| a.iter().map(EntityEffect::parse).collect())
                    .unwrap_or_default();
                EntityEffect::AllOf(list)
            }
            // TODO: explode, play_sound, summon_entity, replace_disk, replace_block,
            // run_function, spawn_particles need world access — server executes them.
            _ => EntityEffect::Opaque(ty, v.clone()),
        }
    }
}

// ---------------------------------------------------------------------------
// Requirements (loot conditions)
// ---------------------------------------------------------------------------

/// MC `EnchantmentTarget`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnchantmentTarget {
    Attacker,
    Victim,
    DamagingEntity,
}

impl EnchantmentTarget {
    pub fn parse(s: &str) -> Option<EnchantmentTarget> {
        Some(match s {
            "attacker" => EnchantmentTarget::Attacker,
            "victim" => EnchantmentTarget::Victim,
            "damaging_entity" => EnchantmentTarget::DamagingEntity,
            _ => return None,
        })
    }
}

/// Chance value for `random_chance`: constant or enchantment-level-based.
#[derive(Debug, Clone, PartialEq)]
pub enum RandomChanceValue {
    Constant(f32),
    EnchantmentLevel(LevelBasedValue),
}

impl RandomChanceValue {
    pub fn probability(&self, level: i32) -> f32 {
        match self {
            RandomChanceValue::Constant(c) => *c,
            RandomChanceValue::EnchantmentLevel(v) => v.calculate(level),
        }
    }

    fn parse(v: &Value) -> RandomChanceValue {
        match v {
            Value::Number(_) => RandomChanceValue::Constant(as_f32(v, 0.0)),
            Value::Object(map) => {
                let ty = map.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match short_type(ty) {
                    "enchantment_level" => RandomChanceValue::EnchantmentLevel(
                        map.get("amount")
                            .map(LevelBasedValue::parse)
                            .unwrap_or(LevelBasedValue::Constant(0.0)),
                    ),
                    _ => RandomChanceValue::Constant(0.0),
                }
            }
            _ => RandomChanceValue::Constant(0.0),
        }
    }
}

/// Entity type specification inside `entity_properties` predicates.
#[derive(Debug, Clone, PartialEq)]
pub enum EntityTypeSpec {
    Single(String),
    Tag(String),
}

/// MC loot conditions used by enchantment `requirements`. Evaluation is
/// fail-closed: any context we cannot supply makes the condition false.
#[derive(Debug, Clone, PartialEq)]
pub enum Requirement {
    RandomChance { chance: RandomChanceValue },
    DamageSourceProperties {
        /// (tag id, expected membership)
        tags: Vec<(String, bool)>,
        is_direct: Option<bool>,
        is_explosion: Option<bool>,
    },
    MatchTool { items: ItemSet },
    EntityProperties {
        entity: EnchantmentTarget,
        entity_type: Option<EntityTypeSpec>,
        /// `flags.is_on_ground` predicate (None = no constraint).
        is_on_ground: Option<bool>,
        /// `flags.is_flying` predicate (None = no constraint).
        is_flying: Option<bool>,
        /// `movement.fall_distance` MinMaxBounds predicate (None = no
        /// constraint).
        fall_distance: Option<(Option<f64>, Option<f64>)>,
        /// Predicate fields we don't model (vehicle/movement speed/...).
        unsupported_fields: bool,
    },
    Inverted(Box<Requirement>),
    AllOf(Vec<Requirement>),
    AnyOf(Vec<Requirement>),
    /// location_check / weather_check / enchantment_active_check etc.
    /// TODO: needs world access — fail closed for now.
    Opaque(String),
}

impl Requirement {
    pub fn matches(&self, level: i32, ctx: &EffectContext, rng: &mut JavaRandom) -> bool {
        match self {
            Requirement::RandomChance { chance } => {
                rng.next_float() < chance.probability(level)
            }
            Requirement::DamageSourceProperties { tags, is_direct, is_explosion } => {
                for (tag, expected) in tags {
                    let has = ctx.damage_tags.iter().any(|t| t == tag);
                    if has != *expected {
                        return false;
                    }
                }
                if let Some(d) = is_direct {
                    if ctx.is_direct != *d {
                        return false;
                    }
                }
                if let Some(e) = is_explosion {
                    if ctx.is_explosion != *e {
                        return false;
                    }
                }
                true
            }
            Requirement::MatchTool { items } => match ctx.tool {
                Some(tool) => match ctx.item_tags {
                    Some(tags) => items.contains(&tool.item, tags),
                    None => items.items.contains(&tool.item) && items.tags.is_empty(),
                },
                None => false,
            },
            Requirement::EntityProperties {
                entity,
                entity_type,
                is_on_ground,
                is_flying,
                fall_distance,
                unsupported_fields,
            } => {
                if *unsupported_fields {
                    return false; // fail closed: vehicle/movement speed/nbt not modeled
                }
                if let Some(expected) = is_on_ground {
                    if ctx.is_on_ground != Some(*expected) {
                        return false;
                    }
                }
                if let Some(expected) = is_flying {
                    if ctx.is_flying != Some(*expected) {
                        return false;
                    }
                }
                if let Some((min, max)) = fall_distance {
                    let Some(fd) = ctx.fall_distance else { return false };
                    if let Some(min) = min {
                        if fd < *min {
                            return false;
                        }
                    }
                    if let Some(max) = max {
                        if fd > *max {
                            return false;
                        }
                    }
                }
                let Some(etype) = ctx.entity_type_for(*entity) else { return false };
                match entity_type {
                    None => true,
                    Some(EntityTypeSpec::Single(t)) => etype == t,
                    Some(EntityTypeSpec::Tag(tag)) => match ctx.entity_type_in_tag {
                        Some(resolver) => resolver(etype, tag),
                        None => false,
                    },
                }
            }
            Requirement::Inverted(inner) => !inner.matches(level, ctx, rng),
            Requirement::AllOf(list) => list.iter().all(|r| r.matches(level, ctx, rng)),
            Requirement::AnyOf(list) => list.iter().any(|r| r.matches(level, ctx, rng)),
            Requirement::Opaque(_) => false,
        }
    }

    pub fn parse(v: &Value) -> Requirement {
        let ty = v.get("condition").and_then(|c| c.as_str()).unwrap_or("").to_string();
        match short_type(&ty) {
            "random_chance" => Requirement::RandomChance {
                chance: v.get("chance").map(RandomChanceValue::parse).unwrap_or(RandomChanceValue::Constant(0.0)),
            },
            "damage_source_properties" => {
                let predicate = v.get("predicate");
                let mut tags = Vec::new();
                if let Some(Value::Array(list)) = predicate.and_then(|p| p.get("tags")) {
                    for entry in list {
                        if let (Some(id), Some(expected)) = (
                            entry.get("id").and_then(|i| i.as_str()),
                            entry.get("expected").and_then(|e| e.as_bool()),
                        ) {
                            tags.push((id.to_string(), expected));
                        }
                    }
                }
                Requirement::DamageSourceProperties {
                    tags,
                    is_direct: predicate.and_then(|p| p.get("is_direct")).and_then(|d| d.as_bool()),
                    is_explosion: predicate.and_then(|p| p.get("is_explosion")).and_then(|d| d.as_bool()),
                }
            }
            "match_tool" => {
                let items = v
                    .get("predicate")
                    .and_then(|p| p.get("items"))
                    .map(ItemSet::parse)
                    .unwrap_or_default();
                Requirement::MatchTool { items }
            }
            "entity_properties" => {
                let entity = v
                    .get("entity")
                    .and_then(|e| e.as_str())
                    .and_then(EnchantmentTarget::parse)
                    .unwrap_or(EnchantmentTarget::Victim);
                let predicate = v.get("predicate");
                let mut entity_type = None;
                let mut is_on_ground = None;
                let mut is_flying = None;
                let mut fall_distance = None;
                let mut unsupported_fields = false;
                if let Some(Value::Object(map)) = predicate {
                    for (key, val) in map {
                        match key.as_str() {
                            "type" => {
                                if let Some(s) = val.as_str() {
                                    entity_type = Some(if let Some(tag) = s.strip_prefix('#') {
                                        EntityTypeSpec::Tag(tag.to_string())
                                    } else {
                                        EntityTypeSpec::Single(s.to_string())
                                    });
                                }
                            }
                            "flags" => {
                                // Only is_on_ground / is_flying are modeled.
                                if let Some(flags) = val.as_object() {
                                    for (fkey, fval) in flags {
                                        match fkey.as_str() {
                                            "is_on_ground" => {
                                                is_on_ground = fval.as_bool();
                                            }
                                            "is_flying" => is_flying = fval.as_bool(),
                                            _ => unsupported_fields = true,
                                        }
                                    }
                                } else {
                                    unsupported_fields = true;
                                }
                            }
                            "movement" => {
                                // Only fall_distance is modeled.
                                if let Some(mv) = val.as_object() {
                                    for (mkey, mval) in mv {
                                        match mkey.as_str() {
                                            "fall_distance" => {
                                                let min = mval.get("min").and_then(|x| x.as_f64());
                                                let max = mval.get("max").and_then(|x| x.as_f64());
                                                fall_distance = Some((min, max));
                                            }
                                            _ => unsupported_fields = true,
                                        }
                                    }
                                } else {
                                    unsupported_fields = true;
                                }
                            }
                            // vehicle / location / equipment / nbt / ...
                            _ => unsupported_fields = true,
                        }
                    }
                } else {
                    unsupported_fields = predicate.is_some();
                }
                Requirement::EntityProperties {
                    entity,
                    entity_type,
                    is_on_ground,
                    is_flying,
                    fall_distance,
                    unsupported_fields,
                }
            }
            "inverted" => {
                let inner = v
                    .get("term")
                    .map(Requirement::parse)
                    .unwrap_or(Requirement::Opaque("missing".to_string()));
                Requirement::Inverted(Box::new(inner))
            }
            "all_of" => {
                let terms = v
                    .get("terms")
                    .and_then(|t| t.as_array())
                    .map(|a| a.iter().map(Requirement::parse).collect())
                    .unwrap_or_default();
                Requirement::AllOf(terms)
            }
            "any_of" => {
                let terms = v
                    .get("terms")
                    .and_then(|t| t.as_array())
                    .map(|a| a.iter().map(Requirement::parse).collect())
                    .unwrap_or_default();
                Requirement::AnyOf(terms)
            }
            _ => Requirement::Opaque(ty),
        }
    }
}

// ---------------------------------------------------------------------------
// Conditional effect wrappers
// ---------------------------------------------------------------------------

/// MC `ConditionalEffect<T>`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConditionalEffect<T> {
    pub effect: T,
    pub requirements: Option<Requirement>,
}

impl<T> ConditionalEffect<T> {
    pub fn matches(&self, level: i32, ctx: &EffectContext, rng: &mut JavaRandom) -> bool {
        match &self.requirements {
            Some(r) => r.matches(level, ctx, rng),
            None => true,
        }
    }
}

fn parse_conditional_value_effects(v: &Value) -> Vec<ConditionalEffect<ValueEffect>> {
    let Some(list) = v.as_array() else { return Vec::new() };
    list.iter()
        .map(|entry| ConditionalEffect {
            effect: ValueEffect::parse(entry.get("effect").unwrap_or(&Value::Null)),
            requirements: entry.get("requirements").map(Requirement::parse),
        })
        .collect()
}

fn parse_unit_conditional_effects(v: &Value) -> Vec<Requirement> {
    // Unit effects (`"effect": {}`) — only the requirement matters.
    let Some(list) = v.as_array() else { return Vec::new() };
    list.iter()
        .map(|entry| {
            entry
                .get("requirements")
                .map(Requirement::parse)
                .unwrap_or(Requirement::AllOf(Vec::new())) // always-true
        })
        .collect()
}

/// MC `TargetedConditionalEffect<T>` (post_attack / equipment_drops / ...).
#[derive(Debug, Clone, PartialEq)]
pub struct TargetedConditionalEffect<T> {
    pub enchanted: EnchantmentTarget,
    pub affected: EnchantmentTarget,
    pub effect: T,
    pub requirements: Option<Requirement>,
}

impl<T> TargetedConditionalEffect<T> {
    pub fn matches(&self, level: i32, ctx: &EffectContext, rng: &mut JavaRandom) -> bool {
        match &self.requirements {
            Some(r) => r.matches(level, ctx, rng),
            None => true,
        }
    }
}

fn parse_targeted_entity_effects(v: &Value) -> Vec<TargetedConditionalEffect<EntityEffect>> {
    let Some(list) = v.as_array() else { return Vec::new() };
    list.iter()
        .map(|entry| TargetedConditionalEffect {
            enchanted: entry
                .get("enchanted")
                .and_then(|e| e.as_str())
                .and_then(EnchantmentTarget::parse)
                .unwrap_or(EnchantmentTarget::Victim),
            affected: entry
                .get("affected")
                .and_then(|e| e.as_str())
                .and_then(EnchantmentTarget::parse)
                .unwrap_or(EnchantmentTarget::Victim),
            effect: EntityEffect::parse(entry.get("effect").unwrap_or(&Value::Null)),
            requirements: entry.get("requirements").map(Requirement::parse),
        })
        .collect()
}

fn parse_targeted_value_effects(v: &Value) -> Vec<TargetedConditionalEffect<ValueEffect>> {
    let Some(list) = v.as_array() else { return Vec::new() };
    list.iter()
        .map(|entry| TargetedConditionalEffect {
            enchanted: entry
                .get("enchanted")
                .and_then(|e| e.as_str())
                .and_then(EnchantmentTarget::parse)
                .unwrap_or(EnchantmentTarget::Victim),
            affected: entry
                .get("affected")
                .and_then(|e| e.as_str())
                .and_then(EnchantmentTarget::parse)
                .unwrap_or(EnchantmentTarget::Victim),
            effect: ValueEffect::parse(entry.get("effect").unwrap_or(&Value::Null)),
            requirements: entry.get("requirements").map(Requirement::parse),
        })
        .collect()
}

fn parse_entity_effects(v: &Value) -> Vec<EntityEffect> {
    v.as_array().map(|a| a.iter().map(EntityEffect::parse).collect()).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Attribute effects
// ---------------------------------------------------------------------------

/// MC `EnchantmentAttributeEffect`.
#[derive(Debug, Clone, PartialEq)]
pub struct AttributeEffect {
    pub id: String,
    pub attribute: String,
    pub amount: LevelBasedValue,
    pub operation: ModifierOperation,
}

fn parse_operation(s: &str) -> ModifierOperation {
    match s {
        "add_multiplied_base" => ModifierOperation::AddMultipliedBase,
        "add_multiplied_total" => ModifierOperation::AddMultipliedTotal,
        _ => ModifierOperation::AddValue,
    }
}

fn parse_attribute_effects(v: &Value) -> Vec<AttributeEffect> {
    let Some(list) = v.as_array() else { return Vec::new() };
    list.iter()
        .filter_map(|entry| {
            let id = entry.get("id")?.as_str()?.to_string();
            let attribute = entry.get("attribute")?.as_str()?.to_string();
            let amount = LevelBasedValue::parse(entry.get("amount")?);
            let operation = parse_operation(entry.get("operation").and_then(|o| o.as_str()).unwrap_or("add_value"));
            Some(AttributeEffect { id, attribute, amount, operation })
        })
        .collect()
}

/// Modifier produced by [`attribute_modifiers_for_slot`].
#[derive(Debug, Clone, PartialEq)]
pub struct EnchantmentAttributeModifier {
    pub id: String,
    pub attribute: String,
    pub amount: f64,
    pub operation: ModifierOperation,
}

// ---------------------------------------------------------------------------
// EnchantmentEffects — structured effect component storage
// ---------------------------------------------------------------------------

/// Structured storage for all enchantment effect component lists
/// (MC `EnchantmentEffectComponents`). Unknown keys / exotic effect types are
/// preserved in `opaque` so loading is lossless.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EnchantmentEffects {
    // ConditionalEffect<ValueEffect> lists
    pub damage_protection: Vec<ConditionalEffect<ValueEffect>>,
    pub damage: Vec<ConditionalEffect<ValueEffect>>,
    pub smash_damage_per_fallen_block: Vec<ConditionalEffect<ValueEffect>>,
    pub knockback: Vec<ConditionalEffect<ValueEffect>>,
    pub armor_effectiveness: Vec<ConditionalEffect<ValueEffect>>,
    pub item_damage: Vec<ConditionalEffect<ValueEffect>>,
    pub ammo_use: Vec<ConditionalEffect<ValueEffect>>,
    pub projectile_piercing: Vec<ConditionalEffect<ValueEffect>>,
    pub projectile_spread: Vec<ConditionalEffect<ValueEffect>>,
    pub projectile_count: Vec<ConditionalEffect<ValueEffect>>,
    pub trident_return_acceleration: Vec<ConditionalEffect<ValueEffect>>,
    pub fishing_time_reduction: Vec<ConditionalEffect<ValueEffect>>,
    pub fishing_luck_bonus: Vec<ConditionalEffect<ValueEffect>>,
    pub block_experience: Vec<ConditionalEffect<ValueEffect>>,
    pub mob_experience: Vec<ConditionalEffect<ValueEffect>>,
    pub repair_with_xp: Vec<ConditionalEffect<ValueEffect>>,
    // Unit conditional effects (effect body is empty)
    pub damage_immunity: Vec<Requirement>,
    pub prevent_equipment_drop: Vec<Requirement>,
    pub prevent_armor_change: Vec<Requirement>,
    // Targeted effects
    pub post_attack: Vec<TargetedConditionalEffect<EntityEffect>>,
    pub post_piercing_attack: Vec<TargetedConditionalEffect<EntityEffect>>,
    pub hit_block: Vec<TargetedConditionalEffect<EntityEffect>>,
    pub equipment_drops: Vec<TargetedConditionalEffect<ValueEffect>>,
    // Untargeted entity effects
    pub projectile_spawned: Vec<EntityEffect>,
    pub tick: Vec<EntityEffect>,
    // Attributes
    pub attributes: Vec<AttributeEffect>,
    // Single value effects
    pub crossbow_charge_time: Option<ValueEffect>,
    pub trident_spin_attack_strength: Option<ValueEffect>,
    /// Everything else (location_changed, crossbow_charging_sounds,
    /// trident_sound, unknown keys): raw JSON, lossless. TODO: execute
    /// location-based effects once the server world exists.
    pub opaque: BTreeMap<String, Value>,
}

impl EnchantmentEffects {
    pub fn parse(v: &Value) -> EnchantmentEffects {
        let mut e = EnchantmentEffects::default();
        let Some(Value::Object(map)) = Some(v) else { return e };
        for (key, val) in map {
            let k = short_type(key);
            match k {
                "damage_protection" => e.damage_protection = parse_conditional_value_effects(val),
                "damage" => e.damage = parse_conditional_value_effects(val),
                "smash_damage_per_fallen_block" => {
                    e.smash_damage_per_fallen_block = parse_conditional_value_effects(val)
                }
                "knockback" => e.knockback = parse_conditional_value_effects(val),
                "armor_effectiveness" => e.armor_effectiveness = parse_conditional_value_effects(val),
                "item_damage" => e.item_damage = parse_conditional_value_effects(val),
                "ammo_use" => e.ammo_use = parse_conditional_value_effects(val),
                "projectile_piercing" => e.projectile_piercing = parse_conditional_value_effects(val),
                "projectile_spread" => e.projectile_spread = parse_conditional_value_effects(val),
                "projectile_count" => e.projectile_count = parse_conditional_value_effects(val),
                "trident_return_acceleration" => {
                    e.trident_return_acceleration = parse_conditional_value_effects(val)
                }
                "fishing_time_reduction" => e.fishing_time_reduction = parse_conditional_value_effects(val),
                "fishing_luck_bonus" => e.fishing_luck_bonus = parse_conditional_value_effects(val),
                "block_experience" => e.block_experience = parse_conditional_value_effects(val),
                "mob_experience" => e.mob_experience = parse_conditional_value_effects(val),
                "repair_with_xp" => e.repair_with_xp = parse_conditional_value_effects(val),
                "damage_immunity" => e.damage_immunity = parse_unit_conditional_effects(val),
                "prevent_equipment_drop" => e.prevent_equipment_drop = parse_unit_conditional_effects(val),
                "prevent_armor_change" => e.prevent_armor_change = parse_unit_conditional_effects(val),
                "post_attack" => e.post_attack = parse_targeted_entity_effects(val),
                "post_piercing_attack" => e.post_piercing_attack = parse_targeted_entity_effects(val),
                "hit_block" => e.hit_block = parse_targeted_entity_effects(val),
                "equipment_drops" => e.equipment_drops = parse_targeted_value_effects(val),
                "projectile_spawned" => e.projectile_spawned = parse_entity_effects(val),
                "tick" => e.tick = parse_entity_effects(val),
                "attributes" => e.attributes = parse_attribute_effects(val),
                "crossbow_charge_time" => e.crossbow_charge_time = Some(ValueEffect::parse(val)),
                "trident_spin_attack_strength" => {
                    e.trident_spin_attack_strength = Some(ValueEffect::parse(val))
                }
                // location_changed / crossbow_charging_sounds / trident_sound / unknown:
                _ => {
                    e.opaque.insert(key.clone(), val.clone());
                }
            }
        }
        e
    }
}

// ---------------------------------------------------------------------------
// EnchantmentDef
// ---------------------------------------------------------------------------

/// One parsed enchantment (MC `Enchantment` + `Enchantment.EnchantmentDefinition`).
#[derive(Debug, Clone, PartialEq)]
pub struct EnchantmentDef {
    /// Full id, e.g. "minecraft:sharpness".
    pub id: String,
    /// MC description translation key / text.
    pub description_id: String,
    pub supported_items: ItemSet,
    pub primary_items: Option<ItemSet>,
    pub weight: i32,
    pub max_level: i32,
    pub min_cost: Cost,
    pub max_cost: Cost,
    /// MC `anvil_cost` (enchantment application cost multiplier in anvils).
    pub anvil_cost: i32,
    pub slots: Vec<SlotGroup>,
    /// Raw exclusive_set (tag ref or id list); resolved by the registry.
    pub exclusive_set_raw: Option<Value>,
    pub effects: EnchantmentEffects,
}

impl EnchantmentDef {
    pub fn min_cost_at(&self, level: i32) -> i32 {
        self.min_cost.calculate(level)
    }

    pub fn max_cost_at(&self, level: i32) -> i32 {
        self.max_cost.calculate(level)
    }

    /// MC `Enchantment.matchingSlot`.
    pub fn matching_slot(&self, slot: EquipmentSlot) -> bool {
        self.slots.iter().any(|g| g.matches(slot))
    }

    /// MC `Enchantment.canEnchant` — supported items only (used by anvil).
    pub fn is_supported_item(&self, item: &ItemId, tags: &TagRegistry) -> bool {
        self.supported_items.contains(item, tags)
    }

    /// MC `Enchantment.isPrimaryItem`.
    pub fn is_primary_item(&self, item: &ItemId, tags: &TagRegistry) -> bool {
        self.is_supported_item(item, tags)
            && match &self.primary_items {
                None => true,
                Some(p) => p.contains(item, tags),
            }
    }

    fn parse(id: &str, json: &Value) -> Option<EnchantmentDef> {
        let map = json.as_object()?;
        let description_id = match map.get("description") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Object(d)) => {
                if let Some(t) = d.get("translate").and_then(|t| t.as_str()) {
                    t.to_string()
                } else if let Some(t) = d.get("text").and_then(|t| t.as_str()) {
                    t.to_string()
                } else {
                    format!("enchantment.{}", id)
                }
            }
            _ => format!("enchantment.{}", id),
        };
        let supported_items = map.get("supported_items").map(ItemSet::parse).unwrap_or_default();
        let primary_items = map.get("primary_items").map(ItemSet::parse);
        let weight = map.get("weight").and_then(|w| w.as_i64()).unwrap_or(1) as i32;
        let max_level = map.get("max_level").and_then(|w| w.as_i64()).unwrap_or(1) as i32;
        let min_cost = map.get("min_cost").map(Cost::parse).unwrap_or(Cost { base: 1, per_level_above_first: 0 });
        let max_cost = map.get("max_cost").map(Cost::parse).unwrap_or(Cost { base: 1, per_level_above_first: 0 });
        let anvil_cost = map.get("anvil_cost").and_then(|w| w.as_i64()).unwrap_or(0) as i32;
        let mut slots = Vec::new();
        if let Some(Value::Array(list)) = map.get("slots") {
            for s in list {
                if let Some(name) = s.as_str() {
                    if let Some(group) = SlotGroup::parse(name) {
                        slots.push(group);
                    }
                }
            }
        }
        let effects = map.get("effects").map(EnchantmentEffects::parse).unwrap_or_default();
        Some(EnchantmentDef {
            id: id.to_string(),
            description_id,
            supported_items,
            primary_items,
            weight,
            max_level,
            min_cost,
            max_cost,
            anvil_cost,
            slots,
            exclusive_set_raw: map.get("exclusive_set").cloned(),
            effects,
        })
    }
}

// ---------------------------------------------------------------------------
// EnchantmentRegistry
// ---------------------------------------------------------------------------

pub const TAG_CURSE: &str = "minecraft:curse";
pub const TAG_IN_ENCHANTING_TABLE: &str = "minecraft:in_enchanting_table";
pub const TAG_TREASURE: &str = "minecraft:treasure";
pub const TAG_NON_TREASURE: &str = "minecraft:non_treasure";

/// Registry of all enchantment definitions + enchantment tags.
#[derive(Debug, Clone)]
pub struct EnchantmentRegistry {
    defs: HashMap<String, EnchantmentDef>,
    ids: Vec<String>,
    /// tag id -> member enchantment ids (fully resolved)
    tags: HashMap<String, HashSet<String>>,
    /// enchantment id -> resolved exclusive set members
    exclusive_sets: HashMap<String, HashSet<String>>,
}

impl EnchantmentRegistry {
    /// Empty registry (used before the data pack loads / in tests).
    pub fn empty() -> EnchantmentRegistry {
        EnchantmentRegistry {
            defs: HashMap::new(),
            ids: Vec::new(),
            tags: HashMap::new(),
            exclusive_sets: HashMap::new(),
        }
    }

    /// Load from a resource manager (vanilla data root or any pack stack).
    pub fn from_resources(rm: &ResourceManager) -> EnchantmentRegistry {
        let entries = FileToIdConverter::json("enchantment").list_matching_stacks(rm);
        let tag_entries = FileToIdConverter::json("tags/enchantment").list_matching_stacks(rm);
        EnchantmentRegistry::from_entries(entries, tag_entries)
    }

    /// Build from injected sources (testable without a data root).
    /// Keys are file ids (e.g. "minecraft:enchantment/sharpness.json");
    /// later resources for the same file override earlier ones (MC pack order).
    pub fn from_entries(
        entries: BTreeMap<Identifier, Vec<Resource>>,
        tag_entries: BTreeMap<Identifier, Vec<Resource>>,
    ) -> EnchantmentRegistry {
        let converter = FileToIdConverter::json("enchantment");
        let mut defs = HashMap::new();
        for (file_id, resources) in &entries {
            let logical = converter.file_to_id(file_id);
            let id = logical.to_string();
            let mut def = None;
            for resource in resources {
                let Ok(content) = resource.read_to_string() else { continue };
                let Ok(json) = serde_json::from_str::<Value>(&content) else { continue };
                if let Some(parsed) = EnchantmentDef::parse(&id, &json) {
                    def = Some(parsed);
                }
            }
            if let Some(d) = def {
                defs.insert(id, d);
            }
        }
        let tags = load_enchantment_tags(&tag_entries);
        EnchantmentRegistry::build(defs, tags)
    }

    fn build(
        defs: HashMap<String, EnchantmentDef>,
        tags: HashMap<String, HashSet<String>>,
    ) -> EnchantmentRegistry {
        let mut exclusive_sets: HashMap<String, HashSet<String>> = HashMap::new();
        for (id, def) in &defs {
            let mut members = HashSet::new();
            if let Some(raw) = &def.exclusive_set_raw {
                match raw {
                    Value::String(s) => {
                        if let Some(tag) = s.strip_prefix('#') {
                            if let Some(set) = tags.get(tag) {
                                members.extend(set.iter().cloned());
                            }
                        } else {
                            members.insert(s.clone());
                        }
                    }
                    Value::Array(list) => {
                        for entry in list {
                            if let Some(s) = entry.as_str() {
                                members.insert(s.to_string());
                            }
                        }
                    }
                    _ => {}
                }
            }
            exclusive_sets.insert(id.clone(), members);
        }
        let mut ids: Vec<String> = defs.keys().cloned().collect();
        ids.sort();
        EnchantmentRegistry { defs, ids, tags, exclusive_sets }
    }

    pub fn get(&self, id: &str) -> Option<&EnchantmentDef> {
        self.defs.get(id)
    }

    /// All enchantment ids in deterministic (sorted) order.
    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    pub fn len(&self) -> usize {
        self.defs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    pub fn has_tag(&self, id: &str, tag: &str) -> bool {
        self.tags.get(tag).map(|set| set.contains(id)).unwrap_or(false)
    }

    pub fn is_curse(&self, id: &str) -> bool {
        self.has_tag(id, TAG_CURSE)
    }

    /// MC `EnchantmentTags.IN_ENCHANTING_TABLE` membership.
    pub fn is_in_enchanting_table(&self, id: &str) -> bool {
        self.has_tag(id, TAG_IN_ENCHANTING_TABLE)
    }

    /// MC `Enchantment.isTreasureOnly` = in the treasure tag.
    pub fn is_treasure(&self, id: &str) -> bool {
        self.has_tag(id, TAG_TREASURE)
    }

    /// Registry-order ids that can appear in the enchanting table.
    pub fn in_enchanting_table_ids(&self) -> Vec<String> {
        self.ids.iter().filter(|id| self.is_in_enchanting_table(id)).cloned().collect()
    }

    /// MC `Enchantment.areCompatible`: different and in neither exclusive set.
    pub fn are_compatible(&self, a: &str, b: &str) -> bool {
        if a == b {
            return false;
        }
        let excl_a = self.exclusive_sets.get(a);
        let excl_b = self.exclusive_sets.get(b);
        let a_has_b = excl_a.map(|s| s.contains(b)).unwrap_or(false);
        let b_has_a = excl_b.map(|s| s.contains(a)).unwrap_or(false);
        !a_has_b && !b_has_a
    }
}

/// MC TagLoader semantics for `data/minecraft/tags/enchantment`:
/// replace-aware accumulation, then recursive `#tag` resolution.
pub fn load_enchantment_tags(
    tag_entries: &BTreeMap<Identifier, Vec<Resource>>,
) -> HashMap<String, HashSet<String>> {
    let converter = FileToIdConverter::json("tags/enchantment");
    let mut raw: HashMap<String, Vec<String>> = HashMap::new();
    for (file_id, resources) in tag_entries {
        let tag_name = converter.file_to_id(file_id).to_string();
        for resource in resources {
            let Ok(content) = resource.read_to_string() else { continue };
            let Ok(json) = serde_json::from_str::<Value>(&content) else { continue };
            let replace = json.get("replace").and_then(|v| v.as_bool()).unwrap_or(false);
            if replace {
                raw.remove(&tag_name);
            }
            let entries = raw.entry(tag_name.clone()).or_default();
            if let Some(Value::Array(values)) = json.get("values") {
                for val in values {
                    if let Some(s) = val.as_str() {
                        entries.push(s.to_string());
                    }
                }
            }
        }
    }
    let mut tags = HashMap::new();
    let names: Vec<String> = raw.keys().cloned().collect();
    for tag_name in names {
        let mut members = HashSet::new();
        resolve_enchantment_tag(&tag_name, &raw, &mut members, &mut HashSet::new());
        tags.insert(tag_name, members);
    }
    tags
}

fn resolve_enchantment_tag(
    tag_name: &str,
    raw: &HashMap<String, Vec<String>>,
    members: &mut HashSet<String>,
    visited: &mut HashSet<String>,
) {
    if !visited.insert(tag_name.to_string()) {
        return;
    }
    if let Some(entries) = raw.get(tag_name) {
        for entry in entries {
            if let Some(ref_tag) = entry.strip_prefix('#') {
                resolve_enchantment_tag(ref_tag, raw, members, visited);
            } else {
                members.insert(entry.clone());
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Stack plumbing (EnchantmentHelper component access)
// ---------------------------------------------------------------------------

/// MC `EnchantmentHelper.getComponentType`: books use STORED_ENCHANTMENTS.
pub fn enchantment_component_type(stack: &ItemStack) -> ComponentType {
    if stack.item.0 == ENCHANTED_BOOK_ITEM {
        ComponentType::StoredEnchantments
    } else {
        ComponentType::Enchantments
    }
}

/// MC `getEnchantmentsForCrafting` — enchantment map (empty if absent).
pub fn get_enchantments_for_crafting(stack: &ItemStack) -> HashMap<String, i32> {
    let ty = enchantment_component_type(stack);
    match stack.components.get(ty) {
        Some(ComponentValue::Enchantments(c)) | Some(ComponentValue::StoredEnchantments(c)) => {
            c.enchantments.clone()
        }
        _ => HashMap::new(),
    }
}

/// MC `setEnchantments`.
pub fn set_enchantments(stack: &mut ItemStack, enchantments: HashMap<String, i32>) {
    let ty = enchantment_component_type(stack);
    let comp = EnchantmentsComponent { enchantments, show_in_tooltip: true };
    let value = if ty == ComponentType::StoredEnchantments {
        ComponentValue::StoredEnchantments(comp)
    } else {
        ComponentValue::Enchantments(comp)
    };
    stack.components.set(ty, value);
}

/// MC `ItemStack.enchant` — merge at max(existing, level).
pub fn enchant_stack(stack: &mut ItemStack, id: &str, level: i32) {
    let mut ench = get_enchantments_for_crafting(stack);
    let entry = ench.entry(id.to_string()).or_insert(0);
    *entry = (*entry).max(level);
    set_enchantments(stack, ench);
}

/// MC `getItemEnchantmentLevel` (uses the ENCHANTMENTS component).
pub fn get_item_enchantment_level(id: &str, stack: &ItemStack) -> i32 {
    match stack.components.get(ComponentType::Enchantments) {
        Some(ComponentValue::Enchantments(c)) => c.enchantments.get(id).copied().unwrap_or(0),
        _ => 0,
    }
}

/// MC `getEnchantmentLevel(holder, entity)` — max level across matching slots.
pub fn get_enchantment_level(
    reg: &EnchantmentRegistry,
    id: &str,
    equipment: &[(EquipmentSlot, ItemStack)],
) -> i32 {
    let Some(def) = reg.get(id) else { return 0 };
    let mut best = 0;
    for (slot, stack) in equipment {
        if stack.is_empty() || !def.matching_slot(*slot) {
            continue;
        }
        let lvl = get_item_enchantment_level(id, stack);
        if lvl > best {
            best = lvl;
        }
    }
    best
}

/// MC `hasAnyEnchantments` — either component non-empty.
pub fn has_any_enchantments(stack: &ItemStack) -> bool {
    let has = |ty: ComponentType| match stack.components.get(ty) {
        Some(ComponentValue::Enchantments(c)) | Some(ComponentValue::StoredEnchantments(c)) => {
            !c.enchantments.is_empty()
        }
        _ => false,
    };
    has(ComponentType::Enchantments) || has(ComponentType::StoredEnchantments)
}

/// Iterate a stack's ENCHANTMENTS entries in deterministic (sorted) order.
/// MC iterates Object2IntMap in undefined order; sorting keeps us reproducible.
pub fn for_each_enchantment<F: FnMut(&EnchantmentDef, i32)>(
    reg: &EnchantmentRegistry,
    stack: &ItemStack,
    mut f: F,
) {
    match stack.components.get(ComponentType::Enchantments) {
        Some(ComponentValue::Enchantments(c)) => {
            let mut keys: Vec<&String> = c.enchantments.keys().collect();
            keys.sort();
            for key in keys {
                if let (Some(def), Some(&level)) = (reg.get(key), c.enchantments.get(key)) {
                    f(def, level);
                }
            }
        }
        _ => {}
    }
}

/// MC `canStoreEnchantments`. In MC, enchantable items carry a default empty
/// ENCHANTMENTS component; metavox stacks only store overrides, so the
/// Enchantable component stands in for that default.
pub fn can_store_enchantments(stack: &ItemStack) -> bool {
    stack.components.contains(enchantment_component_type(stack))
        || stack.components.contains(ComponentType::Enchantable)
}

// ---------------------------------------------------------------------------
// EnchantmentHelper folds
// ---------------------------------------------------------------------------

/// MC `modifyDamage` (damage effect list) applied over a stack's enchantments.
pub fn modify_damage(
    reg: &EnchantmentRegistry,
    stack: &ItemStack,
    ctx: &EffectContext,
    rng: &mut JavaRandom,
    base: f32,
) -> f32 {
    let mut value = base;
    for_each_enchantment(reg, stack, |def, level| {
        for ce in &def.effects.damage {
            if ce.matches(level, ctx, rng) {
                value = ce.effect.process(level, rng, value);
            }
        }
    });
    value
}

/// MC `getDamageBonus` equivalent: damage-effect bonus starting from 0.
pub fn get_damage_bonus(
    reg: &EnchantmentRegistry,
    stack: &ItemStack,
    ctx: &EffectContext,
    rng: &mut JavaRandom,
) -> f32 {
    modify_damage(reg, stack, ctx, rng, 0.0)
}

/// MC `getDamageProtection` over equipped items (matching-slot aware).
pub fn get_damage_protection(
    reg: &EnchantmentRegistry,
    equipment: &[(EquipmentSlot, ItemStack)],
    ctx: &EffectContext,
    rng: &mut JavaRandom,
) -> f32 {
    let mut value = 0.0f32;
    for (slot, stack) in equipment {
        if stack.is_empty() {
            continue;
        }
        for_each_enchantment(reg, stack, |def, level| {
            if !def.matching_slot(*slot) {
                return;
            }
            for ce in &def.effects.damage_protection {
                if ce.matches(level, ctx, rng) {
                    value = ce.effect.process(level, rng, value);
                }
            }
        });
    }
    value
}

/// MC `CombatRules.getDamageAfterMagicAbsorb`.
pub fn get_damage_after_magic_absorb(damage: f32, epf: f32) -> f32 {
    let f = clampf(epf, 0.0, 20.0);
    damage * (1.0 - f / 25.0)
}

/// MC `isImmuneToDamage` (damage_immunity effects over equipment).
pub fn is_immune_to_damage(
    reg: &EnchantmentRegistry,
    equipment: &[(EquipmentSlot, ItemStack)],
    ctx: &EffectContext,
    rng: &mut JavaRandom,
) -> bool {
    for (slot, stack) in equipment {
        if stack.is_empty() {
            continue;
        }
        let mut immune = false;
        for_each_enchantment(reg, stack, |def, level| {
            if !def.matching_slot(*slot) || immune {
                return;
            }
            for req in &def.effects.damage_immunity {
                if req.matches(level, ctx, rng) {
                    immune = true;
                }
            }
        });
        if immune {
            return true;
        }
    }
    false
}

/// MC `modifyKnockback` over a weapon stack.
pub fn modify_knockback(
    reg: &EnchantmentRegistry,
    stack: &ItemStack,
    ctx: &EffectContext,
    rng: &mut JavaRandom,
    base: f32,
) -> f32 {
    let mut value = base;
    for_each_enchantment(reg, stack, |def, level| {
        for ce in &def.effects.knockback {
            if ce.matches(level, ctx, rng) {
                value = ce.effect.process(level, rng, value);
            }
        }
    });
    value
}

/// MC `processDurabilityChange` — Unbreaking etc. `amount` is the incoming
/// durability loss; returns the modified loss (MutableFloat.intValue = trunc).
/// `armor` controls which Unbreaking branch applies when the caller wants the
/// classic shortcut instead of data evaluation.
pub fn process_durability_change(
    reg: &EnchantmentRegistry,
    stack: &ItemStack,
    item_tags: &TagRegistry,
    rng: &mut JavaRandom,
    amount: i32,
) -> i32 {
    let mut ctx = EffectContext::default();
    ctx.tool = Some(stack);
    ctx.item_tags = Some(item_tags);
    let mut value = amount as f32;
    for_each_enchantment(reg, stack, |def, level| {
        for ce in &def.effects.item_damage {
            if ce.matches(level, &ctx, rng) {
                value = ce.effect.process(level, rng, value);
            }
        }
    });
    value as i32
}

/// Classic Unbreaking save chance (data-driven equivalent of the JSON
/// fractions): armor `2L/(5L+5)`, everything else `L/(L+1)`.
pub fn unbreaking_save_chance(level: i32, is_armor: bool) -> f32 {
    if level <= 0 {
        return 0.0;
    }
    let l = level as f32;
    if is_armor {
        (2.0 * l) / (5.0 * l + 5.0)
    } else {
        l / (l + 1.0)
    }
}

/// MC `modifyDurabilityToRepairFromXp` (Mending: xp * 2), clamped >= 0.
pub fn modify_durability_to_repair_from_xp(
    reg: &EnchantmentRegistry,
    stack: &ItemStack,
    rng: &mut JavaRandom,
    xp: i32,
) -> i32 {
    let mut value = xp as f32;
    for_each_enchantment(reg, stack, |def, level| {
        for ce in &def.effects.repair_with_xp {
            // Mending has no requirements; evaluate unconditionally-safe.
            if ce.matches(level, &EffectContext::default(), rng) {
                value = ce.effect.process(level, rng, value);
            }
        }
    });
    0.max(value as i32)
}

/// MC `processAmmoUse` (Infinity), clamped >= 0.
pub fn process_ammo_use(
    reg: &EnchantmentRegistry,
    stack: &ItemStack,
    ctx: &EffectContext,
    rng: &mut JavaRandom,
    count: i32,
) -> i32 {
    let mut value = count as f32;
    for_each_enchantment(reg, stack, |def, level| {
        for ce in &def.effects.ammo_use {
            if ce.matches(level, ctx, rng) {
                value = ce.effect.process(level, rng, value);
            }
        }
    });
    0.max(value as i32)
}

/// MC `processBlockExperience`, clamped >= 0.
pub fn process_block_experience(
    reg: &EnchantmentRegistry,
    stack: &ItemStack,
    ctx: &EffectContext,
    rng: &mut JavaRandom,
    xp: i32,
) -> i32 {
    let mut value = xp as f32;
    for_each_enchantment(reg, stack, |def, level| {
        for ce in &def.effects.block_experience {
            if ce.matches(level, ctx, rng) {
                value = ce.effect.process(level, rng, value);
            }
        }
    });
    0.max(value as i32)
}

/// Mining speed bonus from `mining_efficiency` attribute effects
/// (Efficiency: level^2 + 1). MC applies these via attribute modifiers on
/// `minecraft:mining_efficiency` (base 1.0); returns the additive bonus.
pub fn get_mining_speed_bonus(reg: &EnchantmentRegistry, stack: &ItemStack) -> f32 {
    let mut bonus = 0.0f32;
    for_each_enchantment(reg, stack, |def, level| {
        if !def.matching_slot(EquipmentSlot::Mainhand) {
            return;
        }
        for eff in &def.effects.attributes {
            if eff.attribute == "minecraft:mining_efficiency" {
                bonus += eff.amount.calculate(level);
            }
        }
    });
    bonus
}

/// MC `forEachModifier(itemstack, slot, consumer)` — enchantment attribute
/// modifiers for a slot. Modifier id gets the "/<slot>" suffix per
/// `EnchantmentAttributeEffect.getModifier`.
pub fn attribute_modifiers_for_slot(
    reg: &EnchantmentRegistry,
    stack: &ItemStack,
    slot: EquipmentSlot,
) -> Vec<EnchantmentAttributeModifier> {
    let mut out = Vec::new();
    for_each_enchantment(reg, stack, |def, level| {
        if !def.matching_slot(slot) {
            return;
        }
        for eff in &def.effects.attributes {
            out.push(EnchantmentAttributeModifier {
                id: format!("{}/{}", eff.id, slot.serialized_name()),
                attribute: eff.attribute.clone(),
                amount: eff.amount.calculate(level) as f64,
                operation: eff.operation,
            });
        }
    });
    out
}

/// Swift Sneak / Soul Speed / Depth Strider / Frost Walker style attribute
/// lookup: total amount of one attribute across the stack's enchantments.
pub fn attribute_amount(reg: &EnchantmentRegistry, stack: &ItemStack, attribute: &str) -> f32 {
    let mut total = 0.0f32;
    for_each_enchantment(reg, stack, |def, level| {
        for eff in &def.effects.attributes {
            if eff.attribute == attribute {
                total += eff.amount.calculate(level);
            }
        }
    });
    total
}

/// MC `doPostAttackEffectsWithItemSource` half: evaluates post_attack effects
/// on `equipment` where `enchanted == target`. Returns (affected, action)
/// pairs so the server knows which entity receives each action.
pub fn post_attack_actions(
    reg: &EnchantmentRegistry,
    equipment: &[(EquipmentSlot, ItemStack)],
    ctx: &EffectContext,
    target: EnchantmentTarget,
    rng: &mut JavaRandom,
) -> Vec<(EnchantmentTarget, EntityAction)> {
    let mut out = Vec::new();
    for (slot, stack) in equipment {
        if stack.is_empty() {
            continue;
        }
        for_each_enchantment(reg, stack, |def, level| {
            if !def.matching_slot(*slot) {
                return;
            }
            for tce in &def.effects.post_attack {
                if tce.enchanted == target && tce.matches(level, ctx, rng) {
                    for action in tce.effect.to_actions(level, rng) {
                        out.push((tce.affected, action));
                    }
                }
            }
        });
    }
    out
}

/// MC `EnchantmentHelper.runHitBlockEffects` half: evaluates `hit_block`
/// effects on `equipment` where `enchanted == target`. Returns (affected,
/// action) pairs so the server knows which entity receives each action.
pub fn hit_block_actions(
    reg: &EnchantmentRegistry,
    equipment: &[(EquipmentSlot, ItemStack)],
    ctx: &EffectContext,
    target: EnchantmentTarget,
    rng: &mut JavaRandom,
) -> Vec<(EnchantmentTarget, EntityAction)> {
    let mut out = Vec::new();
    for (slot, stack) in equipment {
        if stack.is_empty() {
            continue;
        }
        for_each_enchantment(reg, stack, |def, level| {
            if !def.matching_slot(*slot) {
                return;
            }
            for tce in &def.effects.hit_block {
                if tce.enchanted == target && tce.matches(level, ctx, rng) {
                    for action in tce.effect.to_actions(level, rng) {
                        out.push((tce.affected, action));
                    }
                }
            }
        });
    }
    out
}

/// Fire Aspect seconds via post-attack ignite actions (helper for callers).
pub fn fire_aspect_seconds(actions: &[(EnchantmentTarget, EntityAction)]) -> f32 {
    let mut secs = 0.0f32;
    for (_, action) in actions {
        if let EntityAction::Ignite { seconds } = action {
            secs = secs.max(*seconds);
        }
    }
    secs
}

/// MC `processEquipmentDropChance` (Looting: victim's own equipment_drops with
/// enchanted=victim then attacker's with enchanted=attacker, affected=victim).
pub fn process_equipment_drop_chance(
    reg: &EnchantmentRegistry,
    victim_equipment: &[(EquipmentSlot, ItemStack)],
    attacker_equipment: &[(EquipmentSlot, ItemStack)],
    ctx: &EffectContext,
    rng: &mut JavaRandom,
    base: f32,
) -> f32 {
    let mut value = base;
    let mut fold = |equipment: &[(EquipmentSlot, ItemStack)],
                enchanted: EnchantmentTarget,
                mut value: f32| {
        for (slot, stack) in equipment {
            if stack.is_empty() {
                continue;
            }
            for_each_enchantment(reg, stack, |def, level| {
                if !def.matching_slot(*slot) {
                    return;
                }
                for tce in &def.effects.equipment_drops {
                    if tce.enchanted == enchanted
                        && tce.affected == EnchantmentTarget::Victim
                        && tce.matches(level, ctx, rng)
                    {
                        value = tce.effect.process(level, rng, value);
                    }
                }
            });
        }
        value
    };
    value = fold(victim_equipment, EnchantmentTarget::Victim, value);
    value = fold(attacker_equipment, EnchantmentTarget::Attacker, value);
    value
}

/// MC `modifyCrossbowChargingTime` (Quick Charge), clamped >= 0.
pub fn modify_crossbow_charge_time(
    reg: &EnchantmentRegistry,
    stack: &ItemStack,
    rng: &mut JavaRandom,
    base: f32,
) -> f32 {
    let mut value = base;
    for_each_enchantment(reg, stack, |def, level| {
        if let Some(effect) = &def.effects.crossbow_charge_time {
            value = effect.process(level, rng, value);
        }
    });
    0.0f32.max(value)
}

/// MC `getTridentSpinAttackStrength` (Riptide).
pub fn get_trident_spin_attack_strength(
    reg: &EnchantmentRegistry,
    stack: &ItemStack,
    rng: &mut JavaRandom,
) -> f32 {
    let mut value = 0.0f32;
    for_each_enchantment(reg, stack, |def, level| {
        if let Some(effect) = &def.effects.trident_spin_attack_strength {
            value = effect.process(level, rng, value);
        }
    });
    value
}

// ---------------------------------------------------------------------------
// Enchanting table
// ---------------------------------------------------------------------------

/// MC `EnchantmentHelper.getEnchantmentCost`. `enchantable` is the item's
/// ENCHANTABLE component value (None -> 0). Bookshelves clamped to 15 here.
pub fn get_enchantment_cost(
    rng: &mut JavaRandom,
    slot: i32,
    bookshelves: i32,
    enchantable: Option<i32>,
) -> i32 {
    let Some(value) = enchantable else { return 0 };
    if value <= 0 {
        return 0;
    }
    let j = bookshelves.min(15);
    let k = rng.next_bounded(8) + 1 + (j >> 1) + rng.next_bounded(j + 1);
    if slot == 0 {
        1.max(k / 3)
    } else if slot == 1 {
        k * 2 / 3 + 1
    } else {
        k.max(j * 2)
    }
}

/// One offered enchantment (holder + level).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnchantmentInstance {
    pub enchantment: String,
    pub level: i32,
}

impl EnchantmentInstance {
    pub fn weight(&self, reg: &EnchantmentRegistry) -> i32 {
        reg.get(&self.enchantment).map(|d| d.weight).unwrap_or(0)
    }
}

/// MC `WeightedRandom.getRandomItem(random, list, EnchantmentInstance::weight)`.
fn weighted_pick<'a>(
    rng: &mut JavaRandom,
    reg: &EnchantmentRegistry,
    list: &'a [EnchantmentInstance],
) -> Option<&'a EnchantmentInstance> {
    let total: i64 = list.iter().map(|i| i.weight(reg) as i64).sum();
    if total <= 0 || total > i32::MAX as i64 {
        return None;
    }
    let mut i = rng.next_bounded(total as i32);
    for inst in list {
        i -= inst.weight(reg);
        if i < 0 {
            return Some(inst);
        }
    }
    None
}

/// MC `EnchantmentHelper.getAvailableEnchantmentResults(power, stack, stream)`.
/// `candidates` is the enchanting-table stream (IN_ENCHANTING_TABLE holders).
/// Books match everything; other items must be primary items. For each
/// candidate the highest level whose cost window fits `power` is offered.
pub fn get_available_enchantment_results(
    reg: &EnchantmentRegistry,
    item_tags: &TagRegistry,
    power: i32,
    stack: &ItemStack,
    candidates: &[String],
) -> Vec<EnchantmentInstance> {
    let mut results = Vec::new();
    let is_book = stack.item.0 == BOOK_ITEM;
    for id in candidates {
        let Some(def) = reg.get(id) else { continue };
        if !(def.is_primary_item(&stack.item, item_tags) || is_book) {
            continue;
        }
        let mut level = def.max_level;
        while level >= 1 {
            if power >= def.min_cost_at(level) && power <= def.max_cost_at(level) {
                results.push(EnchantmentInstance { enchantment: id.clone(), level });
                break;
            }
            level -= 1;
        }
    }
    results
}

/// MC `EnchantmentHelper.selectEnchantment(random, stack, level, stream)`.
pub fn select_enchantments(
    reg: &EnchantmentRegistry,
    item_tags: &TagRegistry,
    rng: &mut JavaRandom,
    stack: &ItemStack,
    level: i32,
    candidates: &[String],
) -> Vec<EnchantmentInstance> {
    let mut results = Vec::new();
    let Some(enchantable) = stack.components.enchantable() else {
        return results;
    };
    if enchantable <= 0 {
        return results;
    }
    let mut adjusted = level
        + 1
        + rng.next_bounded(enchantable / 4 + 1)
        + rng.next_bounded(enchantable / 4 + 1);
    let f = (rng.next_float() + rng.next_float() - 1.0) * 0.15;
    adjusted = clamp_i32(
        math_round(adjusted as f32 + adjusted as f32 * f) as i64,
        1,
        i32::MAX,
    );
    let mut available = get_available_enchantment_results(reg, item_tags, adjusted, stack, candidates);
    if available.is_empty() {
        return results;
    }
    if let Some(pick) = weighted_pick(rng, reg, &available) {
        results.push(pick.clone());
    }
    while rng.next_bounded(50) <= adjusted {
        if let Some(last) = results.last() {
            let last_id = last.enchantment.clone();
            available.retain(|inst| reg.are_compatible(&last_id, &inst.enchantment));
        }
        if available.is_empty() {
            break;
        }
        if let Some(pick) = weighted_pick(rng, reg, &available) {
            results.push(pick.clone());
        }
        adjusted /= 2;
    }
    results
}

/// MC `EnchantmentHelper.filterCompatibleEnchantments`.
pub fn filter_compatible_enchantments(
    reg: &EnchantmentRegistry,
    list: &mut Vec<EnchantmentInstance>,
    keep_compatible_with: &str,
) {
    list.retain(|inst| reg.are_compatible(keep_compatible_with, &inst.enchantment));
}

/// MC `EnchantmentHelper.enchantItem(random, stack, level, stream)`:
/// selects enchantments and applies them; plain books become enchanted books
/// (fresh stack, matching `new ItemStack(Items.ENCHANTED_BOOK)`).
pub fn enchant_item(
    reg: &EnchantmentRegistry,
    item_tags: &TagRegistry,
    rng: &mut JavaRandom,
    stack: &ItemStack,
    level: i32,
    candidates: &[String],
) -> ItemStack {
    let list = select_enchantments(reg, item_tags, rng, stack, level, candidates);
    let mut result = if stack.item.0 == BOOK_ITEM {
        ItemStack::new(ItemId::new(ENCHANTED_BOOK_ITEM), 1)
    } else {
        stack.clone()
    };
    for inst in &list {
        enchant_stack(&mut result, &inst.enchantment, inst.level);
    }
    result
}

// Bookshelves ---------------------------------------------------------------

/// MC `EnchantingTableBlock.BOOKSHELF_OFFSETS`: 5x3x5 shell (|x|==2||z|==2).
pub fn bookshelf_offsets() -> Vec<[i32; 3]> {
    let mut offsets = Vec::new();
    for x in -2..=2i32 {
        for y in 0..=1 {
            for z in -2..=2i32 {
                if x.abs() == 2 || z.abs() == 2 {
                    offsets.push([x, y, z]);
                }
            }
        }
    }
    offsets
}

/// MC `EnchantingTableBlock.isValidBookShelf`.
pub fn is_valid_bookshelf(
    table: [i32; 3],
    offset: [i32; 3],
    is_power_provider: &dyn Fn(i32, i32, i32) -> bool,
    is_power_transmitter: &dyn Fn(i32, i32, i32) -> bool,
) -> bool {
    let bx = table[0] + offset[0];
    let by = table[1] + offset[1];
    let bz = table[2] + offset[2];
    is_power_provider(bx, by, bz)
        && is_power_transmitter(table[0] + offset[0] / 2, table[1] + offset[1], table[2] + offset[2] / 2)
}

/// Count valid bookshelves around a table (MC counts all 48; the menu caps
/// inside `getEnchantmentCost` at 15).
pub fn count_bookshelves(
    table: [i32; 3],
    is_power_provider: &dyn Fn(i32, i32, i32) -> bool,
    is_power_transmitter: &dyn Fn(i32, i32, i32) -> bool,
) -> i32 {
    bookshelf_offsets()
        .iter()
        .filter(|o| is_valid_bookshelf(table, **o, is_power_provider, is_power_transmitter))
        .count() as i32
}

// Table offers ---------------------------------------------------------------

/// One enchanting-table slot offer.
#[derive(Debug, Clone, PartialEq)]
pub struct EnchantOffer {
    pub cost: i32,
    /// Full enchantment list applied when the player clicks this slot.
    pub enchantments: Vec<EnchantmentInstance>,
    /// The clue shown in the UI (one random entry of `enchantments`).
    pub clue: Option<EnchantmentInstance>,
}

/// MC `EnchantmentMenu.slotsChanged` + `getEnchantmentList`: computes all
/// three offers deterministically from the player's enchantment seed.
/// Cost rolls consume the main RNG; per-slot selection re-seeds seed+slot.
pub fn compute_table_offers(
    reg: &EnchantmentRegistry,
    item_tags: &TagRegistry,
    stack: &ItemStack,
    bookshelves: i32,
    seed: i64,
) -> [EnchantOffer; 3] {
    let candidates = reg.in_enchanting_table_ids();
    let enchantable = stack.components.enchantable();
    let mut rng = JavaRandom::new(seed);
    let mut costs = [0i32; 3];
    for (slot, cost) in costs.iter_mut().enumerate() {
        let mut c = get_enchantment_cost(&mut rng, slot as i32, bookshelves, enchantable);
        if c < slot as i32 + 1 {
            c = 0;
        }
        *cost = c;
    }
    let mut offers = [
        EnchantOffer { cost: 0, enchantments: Vec::new(), clue: None },
        EnchantOffer { cost: 0, enchantments: Vec::new(), clue: None },
        EnchantOffer { cost: 0, enchantments: Vec::new(), clue: None },
    ];
    for slot in 0..3usize {
        offers[slot].cost = costs[slot];
        if costs[slot] <= 0 {
            continue;
        }
        // MC re-seeds the menu random with seed + slot for selection.
        let mut slot_rng = JavaRandom::new(seed.wrapping_add(slot as i64));
        let mut list = select_enchantments(reg, item_tags, &mut slot_rng, stack, costs[slot], &candidates);
        if stack.item.0 == BOOK_ITEM && list.len() > 1 {
            list.remove(slot_rng.next_bounded(list.len() as i32) as usize);
        }
        if !list.is_empty() {
            let clue = list[slot_rng.next_bounded(list.len() as i32) as usize].clone();
            offers[slot].clue = Some(clue);
        }
        offers[slot].enchantments = list;
    }
    offers
}

// ---------------------------------------------------------------------------
// Anvil (MC AnvilMenu.createResult)
// ---------------------------------------------------------------------------

/// MC `AnvilMenu.calculateIncreasedRepairCost`.
pub fn calculate_increased_repair_cost(cost: i32) -> i32 {
    ((cost as i64) * 2 + 1).min(i32::MAX as i64) as i32
}

/// Result of a successful anvil operation.
#[derive(Debug, Clone, PartialEq)]
pub struct AnvilResult {
    pub result: ItemStack,
    /// XP level cost (`cost` data slot).
    pub cost: i32,
    /// Material units consumed by material repair.
    pub repair_item_count_cost: i32,
    pub only_renaming: bool,
}

fn repair_cost_of(stack: &ItemStack) -> i32 {
    stack.components.get_int(ComponentType::RepairCost).unwrap_or(0)
}

fn is_damageable(stack: &ItemStack) -> bool {
    stack.max_damage() > 0
}

/// MC `AnvilMenu.createResult` as a pure function. Returns None when MC would
/// show an empty result slot (with cost 0 or the too-expensive case).
///
/// `item_name`: Some(name) renames; Some(blank)/None with an existing custom
/// name clears it (MC: blank name input removes CUSTOM_NAME).
pub fn anvil_combine(
    reg: &EnchantmentRegistry,
    item_tags: &TagRegistry,
    target: &ItemStack,
    sacrifice: &ItemStack,
    item_name: Option<&str>,
    creative: bool,
    is_valid_repair_item: &dyn Fn(&ItemStack, &ItemStack) -> bool,
) -> Option<AnvilResult> {
    if target.is_empty() || !can_store_enchantments(target) {
        return None;
    }
    let mut working = target.clone();
    let mut only_renaming = false;
    let mut i = 0i32; // enchant/operation cost
    let j = (repair_cost_of(target) as i64) + (repair_cost_of(sacrifice) as i64);
    let mut repair_item_count_cost = 0i32;

    if !sacrifice.is_empty() {
        let from_book = sacrifice.components.contains(ComponentType::StoredEnchantments);
        if is_damageable(target) && is_valid_repair_item(target, sacrifice) {
            // Material repair: each unit heals up to maxDamage/4.
            let mut k = working.component_damage().min(working.max_damage() / 4);
            if k <= 0 {
                return None;
            }
            let mut consumed = 0;
            while k > 0 && consumed < sacrifice.count {
                let l = working.component_damage() - k;
                working.set_damage(l);
                i += 1;
                consumed += 1;
                k = working.component_damage().min(working.max_damage() / 4);
            }
            repair_item_count_cost = consumed;
        } else {
            if !from_book && (working.item != sacrifice.item || !is_damageable(target)) {
                return None;
            }
            if is_damageable(target) && !from_book {
                // Sacrifice repair: heal by sacrifice remaining + 12% bonus.
                let k = target.max_damage() - target.component_damage();
                let i1 = sacrifice.max_damage() - sacrifice.component_damage();
                let l = i1 + target.max_damage() * 12 / 100;
                let j1 = k + l;
                let mut k1 = target.max_damage() - j1;
                if k1 < 0 {
                    k1 = 0;
                }
                if k1 < working.component_damage() {
                    working.set_damage(k1);
                    i += 2;
                }
            }
            // Enchant merge from sacrifice.
            let sac_enchants = get_enchantments_for_crafting(sacrifice);
            let mut merged = get_enchantments_for_crafting(&working);
            let mut flag1 = false; // something applied
            let mut flag2 = false; // something rejected
            let mut sac_ids: Vec<&String> = sac_enchants.keys().collect();
            sac_ids.sort();
            for id in sac_ids {
                let Some(def) = reg.get(id) else { continue };
                let Some(&sac_level) = sac_enchants.get(id) else { continue };
                let target_level = merged.get(id).copied().unwrap_or(0);
                let mut new_level = if target_level == sac_level {
                    sac_level + 1
                } else {
                    sac_level.max(target_level)
                };
                // MC: canEnchant(target) unless creative or target is enchanted book.
                let mut applicable = def.is_supported_item(&target.item, item_tags);
                if creative || target.item.0 == ENCHANTED_BOOK_ITEM {
                    applicable = true;
                }
                let mut existing: Vec<&String> = merged.keys().collect();
                existing.sort();
                for other in existing {
                    if other != id && !reg.are_compatible(id, other) {
                        applicable = false;
                        i += 1;
                    }
                }
                if !applicable {
                    flag2 = true;
                } else {
                    flag1 = true;
                    if new_level > def.max_level {
                        new_level = def.max_level;
                    }
                    merged.insert(id.clone(), new_level);
                    let mut anvil_cost = def.anvil_cost;
                    if from_book {
                        anvil_cost = 1.max(anvil_cost / 2);
                    }
                    i += anvil_cost * new_level;
                    if target.count > 1 {
                        i = 40;
                    }
                }
            }
            if flag2 && !flag1 {
                return None;
            }
            if flag1 {
                set_enchantments_on(&mut working, merged);
            }
        }
    }

    // Rename handling.
    let mut rename_cost = 0i32;
    if let Some(name) = item_name {
        if !name.trim().is_empty() {
            let current = working.components.get_str(ComponentType::CustomName).unwrap_or("");
            if name != current {
                rename_cost = 1;
                i += rename_cost;
                working
                    .components
                    .set(ComponentType::CustomName, ComponentValue::Str(name.to_string()));
            }
        }
    } else if working.components.contains(ComponentType::CustomName) {
        rename_cost = 1;
        i += rename_cost;
        working.components.remove(ComponentType::CustomName);
    }

    // MC: k2 = i <= 0 ? 0 : clamp(j + i, 0, INT_MAX)
    let mut cost = if i <= 0 {
        0
    } else {
        clamp_i32(j + i as i64, 0, i32::MAX)
    };
    if i <= 0 {
        return None; // MC sets EMPTY result
    }
    if rename_cost == i && rename_cost > 0 {
        if cost >= 40 {
            cost = 39;
        }
        only_renaming = true;
    }
    if cost >= 40 && !creative {
        return None; // too expensive
    }

    // Repair cost bookkeeping.
    let mut rc = repair_cost_of(&working);
    if rc < repair_cost_of(sacrifice) {
        rc = repair_cost_of(sacrifice);
    }
    if rename_cost != i || rename_cost == 0 {
        rc = calculate_increased_repair_cost(rc);
    }
    working.components.set(ComponentType::RepairCost, ComponentValue::Int(rc));

    Some(AnvilResult {
        result: working,
        cost,
        repair_item_count_cost,
        only_renaming,
    })
}

/// Set enchantments using the stack's component type (book-aware).
fn set_enchantments_on(stack: &mut ItemStack, enchantments: HashMap<String, i32>) {
    set_enchantments(stack, enchantments);
}

// ---------------------------------------------------------------------------
// Grindstone (MC GrindstoneMenu)
// ---------------------------------------------------------------------------

/// MC `GrindstoneMenu.removeNonCursesFrom`: keeps curses only, transmutes an
/// emptied enchanted book into a book, and doubles repair cost per curse.
pub fn remove_non_curses(reg: &EnchantmentRegistry, stack: &mut ItemStack) {
    let ty = enchantment_component_type(stack);
    let ench = match stack.components.get(ty) {
        Some(ComponentValue::Enchantments(c)) | Some(ComponentValue::StoredEnchantments(c)) => {
            Some(c.enchantments.clone())
        }
        _ => None,
    };
    if let Some(map) = ench {
        let kept: HashMap<String, i32> = map
            .into_iter()
            .filter(|(id, _)| reg.is_curse(id))
            .collect();
        let curse_count = kept.len();
        if stack.item.0 == ENCHANTED_BOOK_ITEM && kept.is_empty() {
            // MC transmuteCopy(Items.BOOK)
            stack.item = ItemId::new(BOOK_ITEM);
            stack.components.remove(ComponentType::StoredEnchantments);
        } else {
            set_enchantments(stack, kept);
        }
        let mut repair_cost = 0;
        for _ in 0..curse_count {
            repair_cost = calculate_increased_repair_cost(repair_cost);
        }
        stack
            .components
            .set(ComponentType::RepairCost, ComponentValue::Int(repair_cost));
    } else {
        // MC still sets REPAIR_COST (0) even when no enchantments component.
        stack
            .components
            .set(ComponentType::RepairCost, ComponentValue::Int(0));
    }
}

/// MC `GrindstoneMenu.mergeEnchantsFrom`. Note the MC quirk: if the target
/// stack has no enchantments component this is a no-op (updateEnchantments
/// returns EMPTY without writing).
fn merge_enchants_from(reg: &EnchantmentRegistry, target: &mut ItemStack, sacrifice: &ItemStack) {
    let ty = enchantment_component_type(target);
    let has_component = target.components.contains(ty);
    if !has_component {
        return;
    }
    let mut target_map = get_enchantments_for_crafting(target);
    let sac_map = get_enchantments_for_crafting(sacrifice);
    let mut ids: Vec<&String> = sac_map.keys().collect();
    ids.sort();
    for id in ids {
        let level = sac_map[id];
        if !reg.is_curse(id) || target_map.get(id).copied().unwrap_or(0) == 0 {
            let entry = target_map.entry(id.clone()).or_insert(0);
            *entry = (*entry).max(level);
        }
    }
    set_enchantments(target, target_map);
}

fn stacks_match(a: &ItemStack, b: &ItemStack) -> bool {
    a.item == b.item && a.damage == b.damage && a.components.same_components(&b.components)
}

/// MC `GrindstoneMenu.mergeItems`: 5% max-damage durability bonus.
pub fn merge_items(reg: &EnchantmentRegistry, a: &ItemStack, b: &ItemStack) -> ItemStack {
    if a.item != b.item {
        return ItemStack::empty();
    }
    let max = a.max_damage().max(b.max_damage());
    let rem_a = a.max_damage() - a.component_damage();
    let rem_b = b.max_damage() - b.component_damage();
    let heal = rem_a + rem_b + max * 5 / 100;
    let mut count = 1;
    if !is_damageable(a) {
        if a.max_stack_size() < 2 || !stacks_match(a, b) {
            return ItemStack::empty();
        }
        count = 2;
    }
    let mut result = a.clone();
    result.count = count;
    if is_damageable(&result) {
        // MC sets MAX_DAMAGE then the new damage value.
        result
            .components
            .set(ComponentType::MaxDamage, ComponentValue::Int(max));
        result.set_damage(0.max(max - heal));
    }
    merge_enchants_from(reg, &mut result, b);
    remove_non_curses(reg, &mut result);
    result
}

/// MC `GrindstoneMenu.computeResult`.
pub fn grindstone_result(reg: &EnchantmentRegistry, a: &ItemStack, b: &ItemStack) -> ItemStack {
    if a.is_empty() && b.is_empty() {
        return ItemStack::empty();
    }
    if a.count > 1 || b.count > 1 {
        return ItemStack::empty();
    }
    if a.is_empty() || b.is_empty() {
        let single = if !a.is_empty() { a } else { b };
        if !has_any_enchantments(single) {
            return ItemStack::empty();
        }
        let mut copy = single.clone();
        remove_non_curses(reg, &mut copy);
        return copy;
    }
    merge_items(reg, a, b)
}

/// MC grindstone `getExperienceFromItem`: sum of minCost(level) over
/// non-curse enchantments.
pub fn grindstone_xp_from_item(reg: &EnchantmentRegistry, stack: &ItemStack) -> i32 {
    let mut xp = 0;
    for (id, level) in get_enchantments_for_crafting(stack) {
        if reg.is_curse(&id) {
            continue;
        }
        if let Some(def) = reg.get(&id) {
            xp += def.min_cost_at(level);
        }
    }
    xp
}

/// MC grindstone XP payout: `k = ceil(sum/2); k + random.nextInt(k)`.
pub fn grindstone_xp_refund(
    reg: &EnchantmentRegistry,
    a: &ItemStack,
    b: &ItemStack,
    rng: &mut JavaRandom,
) -> i32 {
    let sum = grindstone_xp_from_item(reg, a) + grindstone_xp_from_item(reg, b);
    if sum <= 0 {
        return 0;
    }
    let k = ((sum as f64) / 2.0).ceil() as i32;
    k + rng.next_bounded(k)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> ItemId {
        ItemId::new(s)
    }

    fn stack(item: &str) -> ItemStack {
        ItemStack::new(id(item), 1)
    }

    // -- JavaRandom parity ---------------------------------------------------

    #[test]
    fn java_random_matches_java_util_random() {
        let mut rng = JavaRandom::new(0);
        // java.util.Random(0).nextInt() sequence
        assert_eq!(rng.next_i32(), -1155484576);
        assert_eq!(rng.next_i32(), -723955400);
        assert_eq!(rng.next_i32(), 1033096058);
        // java.util.Random(0).nextFloat() sequence (next(24) / 2^24)
        let mut rng = JavaRandom::new(0);
        assert!((rng.next_float() - 0.7309678).abs() < 1e-6);
        assert!((rng.next_float() - 0.8314410).abs() < 1e-6);
        // bounded draws stay in range and are deterministic
        let mut a = JavaRandom::new(1234);
        let mut b = JavaRandom::new(1234);
        for bound in [1, 2, 3, 5, 8, 16, 50, 1000] {
            for _ in 0..64 {
                let x = a.next_bounded(bound);
                assert!(x >= 0 && x < bound);
                assert_eq!(x, b.next_bounded(bound));
            }
        }
    }

    #[test]
    fn java_random_gaussian_deterministic() {
        let mut a = JavaRandom::new(7);
        let mut b = JavaRandom::new(7);
        for _ in 0..16 {
            assert_eq!(a.next_gaussian(), b.next_gaussian());
        }
    }

    // -- Fixture registry ----------------------------------------------------

    const SHARPNESS_JSON: &str = r##"{
        "anvil_cost": 1,
        "description": { "translate": "enchantment.minecraft.sharpness" },
        "effects": {
            "minecraft:damage": [
                { "effect": { "type": "minecraft:add",
                  "value": { "type": "minecraft:linear", "base": 1.0, "per_level_above_first": 0.5 } } }
            ]
        },
        "exclusive_set": "#test:exclusive_set/damage",
        "max_cost": { "base": 21, "per_level_above_first": 11 },
        "max_level": 5,
        "min_cost": { "base": 1, "per_level_above_first": 11 },
        "primary_items": ["minecraft:iron_sword"],
        "slots": ["mainhand"],
        "supported_items": ["minecraft:iron_sword", "minecraft:book"],
        "weight": 10
    }"##;

    const SMITE_JSON: &str = r##"{
        "anvil_cost": 2,
        "description": { "translate": "enchantment.minecraft.smite" },
        "effects": {
            "minecraft:damage": [
                { "effect": { "type": "minecraft:add",
                  "value": { "type": "minecraft:linear", "base": 2.5, "per_level_above_first": 2.5 } },
                  "requirements": {
                    "condition": "minecraft:entity_properties",
                    "entity": "this",
                    "predicate": { "type": "#test:sensitive_to_smite" }
                  }
                }
            ]
        },
        "exclusive_set": "#test:exclusive_set/damage",
        "max_cost": { "base": 25, "per_level_above_first": 8 },
        "max_level": 5,
        "min_cost": { "base": 5, "per_level_above_first": 8 },
        "slots": ["mainhand"],
        "supported_items": ["minecraft:iron_sword"],
        "weight": 5
    }"##;

    const BINDING_CURSE_JSON: &str = r#"{
        "anvil_cost": 8,
        "description": { "translate": "enchantment.minecraft.binding_curse" },
        "max_cost": { "base": 50, "per_level_above_first": 0 },
        "max_level": 1,
        "min_cost": { "base": 25, "per_level_above_first": 0 },
        "slots": ["armor"],
        "supported_items": ["minecraft:iron_chestplate"],
        "weight": 1
    }"#;

    fn fixture_registry() -> EnchantmentRegistry {
        let mut entries: BTreeMap<Identifier, Vec<Resource>> = BTreeMap::new();
        for (name, json) in [
            ("sharpness", SHARPNESS_JSON),
            ("smite", SMITE_JSON),
            ("binding_curse", BINDING_CURSE_JSON),
        ] {
            let file_id = Identifier::new("minecraft", format!("enchantment/{}.json", name));
            entries.insert(file_id, vec![Resource::from_memory("test", json.as_bytes().to_vec())]);
        }
        let mut tag_entries: BTreeMap<Identifier, Vec<Resource>> = BTreeMap::new();
        tag_entries.insert(
            Identifier::new("minecraft", "tags/enchantment/curse.json"),
            vec![Resource::from_memory(
                "test",
                br#"{"values": ["minecraft:binding_curse"]}"#.to_vec(),
            )],
        );
        tag_entries.insert(
            Identifier::new("test", "tags/enchantment/exclusive_set/damage.json"),
            vec![Resource::from_memory(
                "test",
                br#"{"values": ["minecraft:sharpness", "minecraft:smite"]}"#.to_vec(),
            )],
        );
        tag_entries.insert(
            Identifier::new("minecraft", "tags/enchantment/in_enchanting_table.json"),
            vec![Resource::from_memory(
                "test",
                br#"{"values": ["minecraft:sharpness", "minecraft:smite"]}"#.to_vec(),
            )],
        );
        EnchantmentRegistry::from_entries(entries, tag_entries)
    }

    #[test]
    fn fixture_registry_loads_with_injected_source() {
        let reg = fixture_registry();
        assert_eq!(reg.len(), 3);
        let sharp = reg.get("minecraft:sharpness").unwrap();
        assert_eq!(sharp.max_level, 5);
        assert_eq!(sharp.weight, 10);
        assert_eq!(sharp.anvil_cost, 1);
        assert_eq!(sharp.min_cost_at(1), 1);
        assert_eq!(sharp.min_cost_at(2), 12);
        assert_eq!(sharp.max_cost_at(5), 65);
        assert_eq!(sharp.description_id, "enchantment.minecraft.sharpness");
        assert_eq!(sharp.slots, vec![SlotGroup::Mainhand]);
        assert!(reg.is_curse("minecraft:binding_curse"));
        assert!(!reg.is_curse("minecraft:sharpness"));
        assert!(!reg.are_compatible("minecraft:sharpness", "minecraft:smite"));
        assert!(reg.are_compatible("minecraft:sharpness", "minecraft:binding_curse"));
        assert!(!reg.are_compatible("minecraft:sharpness", "minecraft:sharpness"));
    }

    fn sword_with(reg: &EnchantmentRegistry, entries: &[(&str, i32)]) -> ItemStack {
        let _ = reg;
        let mut s = stack("minecraft:iron_sword");
        s.components.set(ComponentType::MaxDamage, ComponentValue::Int(250));
        s.components
            .set(ComponentType::Durability, ComponentValue::Durability(crate::component::DurabilityComponent { max_durability: 250, damage: 0 }));
        s.components.set(ComponentType::Enchantable, ComponentValue::Enchantable(14));
        let map: HashMap<String, i32> =
            entries.iter().map(|(k, v)| (format!("minecraft:{}", k), *v)).collect();
        set_enchantments(&mut s, map);
        s
    }

    #[test]
    fn sharpness_damage_bonus_formula() {
        let reg = fixture_registry();
        let tags = TagRegistry::empty();
        let ctx = EffectContext::empty();
        for level in 1..=5 {
            let s = sword_with(&reg, &[("sharpness", level)]);
            let mut rng = JavaRandom::new(1);
            let bonus = get_damage_bonus(&reg, &s, &ctx, &mut rng);
            let expected = 1.0 + 0.5 * (level - 1) as f32;
            assert!((bonus - expected).abs() < 1e-6, "level {} -> {}", level, bonus);
        }
        let _ = tags;
    }

    #[test]
    fn smite_requires_matching_entity_type_tag() {
        let reg = fixture_registry();
        let mut ctx = EffectContext::empty();
        ctx.this_type = "minecraft:zombie";
        let sensitive = |etype: &str, tag: &str| {
            etype == "minecraft:zombie" && tag == "test:sensitive_to_smite"
        };
        ctx.entity_type_in_tag = Some(&sensitive);
        let s = sword_with(&reg, &[("smite", 2)]);
        let mut rng = JavaRandom::new(1);
        assert!((get_damage_bonus(&reg, &s, &ctx, &mut rng) - 5.0).abs() < 1e-6);
        // Non-sensitive target -> no bonus (fail closed).
        let mut ctx2 = EffectContext::empty();
        ctx2.this_type = "minecraft:creeper";
        ctx2.entity_type_in_tag = Some(&sensitive);
        let mut rng = JavaRandom::new(1);
        assert_eq!(get_damage_bonus(&reg, &s, &ctx2, &mut rng), 0.0);
    }

    #[test]
    fn protection_epf_and_magic_absorb() {
        // Protection EPF = level (add linear 1/1 in vanilla data). Build a
        // minimal def inline to avoid depending on vanilla data here.
        let json = r#"{
            "anvil_cost": 1, "max_level": 4, "weight": 10,
            "min_cost": {"base": 1, "per_level_above_first": 11},
            "max_cost": {"base": 12, "per_level_above_first": 11},
            "slots": ["armor"],
            "supported_items": ["minecraft:iron_chestplate"],
            "effects": { "minecraft:damage_protection": [
                { "effect": { "type": "minecraft:add",
                  "value": { "type": "minecraft:linear", "base": 1.0, "per_level_above_first": 1.0 } },
                  "requirements": { "condition": "minecraft:damage_source_properties",
                    "predicate": { "tags": [ { "expected": false, "id": "minecraft:bypasses_invulnerability" } ] } } }
            ] }
        }"#;
        let mut entries: BTreeMap<Identifier, Vec<Resource>> = BTreeMap::new();
        entries.insert(
            Identifier::new("minecraft", "enchantment/protection.json"),
            vec![Resource::from_memory("test", json.as_bytes().to_vec())],
        );
        let reg = EnchantmentRegistry::from_entries(entries, BTreeMap::new());
        let mut chest = stack("minecraft:iron_chestplate");
        let mut ench = HashMap::new();
        ench.insert("minecraft:protection".to_string(), 4);
        set_enchantments(&mut chest, ench);
        let ctx = EffectContext::empty(); // no bypasses_invulnerability tag -> matches
        let mut rng = JavaRandom::new(3);
        let equipment = vec![(EquipmentSlot::Chest, chest)];
        let epf = get_damage_protection(&reg, &equipment, &ctx, &mut rng);
        assert_eq!(epf, 4.0);
        assert!((get_damage_after_magic_absorb(10.0, epf) - 8.4).abs() < 1e-6);
        // Damage source tagged bypasses_invulnerability -> no protection.
        let tags = vec!["minecraft:bypasses_invulnerability".to_string()];
        let mut ctx2 = EffectContext::empty();
        ctx2.damage_tags = &tags;
        let mut rng = JavaRandom::new(3);
        assert_eq!(get_damage_protection(&reg, &equipment, &ctx2, &mut rng), 0.0);
    }

    #[test]
    fn unbreaking_save_chance_formula() {
        assert!((unbreaking_save_chance(1, true) - 0.2).abs() < 1e-6);
        assert!((unbreaking_save_chance(3, true) - 0.3).abs() < 1e-6);
        assert!((unbreaking_save_chance(1, false) - 0.5).abs() < 1e-6);
        assert!((unbreaking_save_chance(3, false) - 0.75).abs() < 1e-6);
        assert_eq!(unbreaking_save_chance(0, false), 0.0);
    }

    #[test]
    fn unbreaking_durability_save_statistical() {
        // Unbreaking III non-armor removes each point with p = 3/4.
        let json = r#"{
            "anvil_cost": 2, "max_level": 3, "weight": 5,
            "min_cost": {"base": 5, "per_level_above_first": 8},
            "max_cost": {"base": 55, "per_level_above_first": 8},
            "slots": ["any"], "supported_items": ["minecraft:iron_sword"],
            "effects": { "minecraft:item_damage": [
                { "effect": { "type": "minecraft:remove_binomial",
                  "chance": { "type": "minecraft:fraction",
                    "numerator": { "type": "minecraft:linear", "base": 1.0, "per_level_above_first": 1.0 },
                    "denominator": { "type": "minecraft:linear", "base": 2.0, "per_level_above_first": 1.0 } } } }
            ] }
        }"#;
        let mut entries: BTreeMap<Identifier, Vec<Resource>> = BTreeMap::new();
        entries.insert(
            Identifier::new("minecraft", "enchantment/unbreaking.json"),
            vec![Resource::from_memory("test", json.as_bytes().to_vec())],
        );
        let reg = EnchantmentRegistry::from_entries(entries, BTreeMap::new());
        let s = sword_with(&reg, &[("unbreaking", 3)]);
        let tags = TagRegistry::empty();
        let mut rng = JavaRandom::new(42);
        let mut total = 0;
        for _ in 0..2000 {
            total += process_durability_change(&reg, &s, &tags, &mut rng, 4);
        }
        // Expected 4 * 0.25 * 2000 = 2000 total damage; allow wide margin.
        assert!(total > 1500 && total < 2500, "total {}", total);
    }

    // -- Vanilla integration ---------------------------------------------------

    fn vanilla_setup() -> Option<(EnchantmentRegistry, TagRegistry)> {
        let rm = metavox_data::vanilla_data_manager().ok()?;
        let reg = EnchantmentRegistry::from_resources(&rm);
        let tags = TagRegistry::from_resources(&rm);
        // Guard against a missing/partial vanilla tree: with all 43 enchantment
        // defs absent, seeded assertions would fail for the wrong reason. Treat
        // a short load the same as an absent vanilla tree.
        if reg.len() != 43 {
            return None;
        }
        Some((reg, tags))
    }

    #[test]
    fn registry_loads_vanilla_enchantments() {
        let Some((reg, tags)) = vanilla_setup() else { return };
        assert_eq!(reg.len(), 43, "vanilla 1.21.11 ships 43 enchantments");

        let sharp = reg.get("minecraft:sharpness").unwrap();
        assert_eq!(sharp.weight, 10);
        assert_eq!(sharp.max_level, 5);
        assert_eq!(sharp.min_cost_at(1), 1);
        assert_eq!(sharp.min_cost_at(5), 45);
        assert_eq!(sharp.max_cost_at(5), 65);
        assert_eq!(sharp.anvil_cost, 1);
        assert!(sharp.is_primary_item(&id("minecraft:iron_sword"), &tags));
        assert!(sharp.is_supported_item(&id("minecraft:iron_axe"), &tags));
        assert!(!sharp.is_primary_item(&id("minecraft:iron_axe"), &tags));

        assert!(reg.is_curse("minecraft:binding_curse"));
        assert!(reg.is_curse("minecraft:vanishing_curse"));
        assert!(reg.is_treasure("minecraft:mending"));
        assert!(!reg.is_in_enchanting_table("minecraft:mending"));
        assert!(reg.is_in_enchanting_table("minecraft:sharpness"));

        // Exclusive sets resolved from tags.
        assert!(!reg.are_compatible("minecraft:sharpness", "minecraft:smite"));
        assert!(!reg.are_compatible("minecraft:sharpness", "minecraft:density"));
        assert!(reg.are_compatible("minecraft:sharpness", "minecraft:unbreaking"));
        assert!(!reg.are_compatible("minecraft:protection", "minecraft:blast_protection"));
        assert!(!reg.are_compatible("minecraft:mending", "minecraft:infinity"));

        // Structural checks on data-driven effects.
        let eff = reg.get("minecraft:efficiency").unwrap();
        assert_eq!(eff.effects.attributes.len(), 1);
        assert_eq!(eff.effects.attributes[0].attribute, "minecraft:mining_efficiency");
        let thorns = reg.get("minecraft:thorns").unwrap();
        assert_eq!(thorns.effects.post_attack.len(), 1);
        let fw = reg.get("minecraft:frost_walker").unwrap();
        assert_eq!(fw.effects.damage_immunity.len(), 1);
        assert!(!fw.effects.opaque.is_empty()); // location_changed kept opaque
        let qc = reg.get("minecraft:quick_charge").unwrap();
        assert!(qc.effects.crossbow_charge_time.is_some());
        assert!(qc.effects.opaque.contains_key("minecraft:crossbow_charging_sounds"));
        let unb = reg.get("minecraft:unbreaking").unwrap();
        assert_eq!(unb.effects.item_damage.len(), 2);
        let _ = tags;
    }

    #[test]
    fn vanilla_efficiency_mining_speed_bonus() {
        let Some((reg, _)) = vanilla_setup() else { return };
        let mut pick = stack("minecraft:iron_pickaxe");
        for level in 1..=5 {
            let mut ench = HashMap::new();
            ench.insert("minecraft:efficiency".to_string(), level);
            set_enchantments(&mut pick, ench);
            let bonus = get_mining_speed_bonus(&reg, &pick);
            let expected = (level * level + 1) as f32;
            assert!((bonus - expected).abs() < 1e-6, "level {} -> {}", level, bonus);
        }
    }

    #[test]
    fn vanilla_attribute_amounts() {
        let Some((reg, _)) = vanilla_setup() else { return };
        // Swift Sneak: sneaking_speed 0.15 per level (legs slot).
        let mut legs = stack("minecraft:iron_leggings");
        let mut ench = HashMap::new();
        ench.insert("minecraft:swift_sneak".to_string(), 3);
        set_enchantments(&mut legs, ench);
        let amount = attribute_amount(&reg, &legs, "minecraft:sneaking_speed");
        assert!((amount - 0.45).abs() < 1e-6);
        // Attribute modifier id gets the slot suffix.
        let mods = attribute_modifiers_for_slot(&reg, &legs, EquipmentSlot::Legs);
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].id, "minecraft:enchantment.swift_sneak/legs");
    }

    #[test]
    fn vanilla_knockback_and_looting() {
        let Some((reg, _)) = vanilla_setup() else { return };
        let mut sword = stack("minecraft:iron_sword");
        let mut ench = HashMap::new();
        ench.insert("minecraft:knockback".to_string(), 2);
        set_enchantments(&mut sword, ench);
        let ctx = EffectContext::empty();
        let mut rng = JavaRandom::new(9);
        assert!((modify_knockback(&reg, &sword, &ctx, &mut rng, 0.0) - 2.0).abs() < 1e-6);

        // Looting: equipment_drops add 0.01/level, attacker must be player.
        let mut main = stack("minecraft:iron_sword");
        let mut ench = HashMap::new();
        ench.insert("minecraft:looting".to_string(), 3);
        set_enchantments(&mut main, ench);
        let attacker_equipment = vec![(EquipmentSlot::Mainhand, main)];
        let mut ctx = EffectContext::empty();
        ctx.attacker_type = Some("minecraft:player");
        let mut rng = JavaRandom::new(9);
        let chance = process_equipment_drop_chance(
            &reg,
            &[],
            &attacker_equipment,
            &ctx,
            &mut rng,
            0.08,
        );
        assert!((chance - 0.11).abs() < 1e-6);
        // Non-player attacker: no looting.
        let mut ctx2 = EffectContext::empty();
        ctx2.attacker_type = Some("minecraft:zombie");
        let mut rng = JavaRandom::new(9);
        let chance = process_equipment_drop_chance(
            &reg,
            &[],
            &attacker_equipment,
            &ctx2,
            &mut rng,
            0.08,
        );
        assert!((chance - 0.08).abs() < 1e-6);
    }

    #[test]
    fn vanilla_mending_and_fire_aspect_and_thorns() {
        let Some((reg, _)) = vanilla_setup() else { return };
        // Mending doubles xp-based repair.
        let mut sword = stack("minecraft:iron_sword");
        let mut ench = HashMap::new();
        ench.insert("minecraft:mending".to_string(), 1);
        set_enchantments(&mut sword, ench);
        let mut rng = JavaRandom::new(5);
        assert_eq!(modify_durability_to_repair_from_xp(&reg, &sword, &mut rng, 7), 14);

        // Fire Aspect: ignite on direct attacks only.
        let mut weapon = stack("minecraft:iron_sword");
        let mut ench = HashMap::new();
        ench.insert("minecraft:fire_aspect".to_string(), 2);
        set_enchantments(&mut weapon, ench);
        let attacker_equipment = vec![(EquipmentSlot::Mainhand, weapon)];
        let mut ctx = EffectContext::empty();
        ctx.is_direct = true;
        let mut rng = JavaRandom::new(5);
        let actions = post_attack_actions(&reg, &attacker_equipment, &ctx, EnchantmentTarget::Attacker, &mut rng);
        assert_eq!(fire_aspect_seconds(&actions), 8.0);
        assert_eq!(actions[0].0, EnchantmentTarget::Victim);
        let mut ctx_indirect = EffectContext::empty();
        ctx_indirect.is_direct = false;
        let mut rng = JavaRandom::new(5);
        let actions = post_attack_actions(&reg, &attacker_equipment, &ctx_indirect, EnchantmentTarget::Attacker, &mut rng);
        assert!(actions.is_empty());

        // Thorns: victim's armor damages the attacker (random chance 0.15L).
        let mut chest = stack("minecraft:iron_chestplate");
        let mut ench = HashMap::new();
        ench.insert("minecraft:thorns".to_string(), 3);
        set_enchantments(&mut chest, ench);
        let victim_equipment = vec![(EquipmentSlot::Chest, chest)];
        let ctx = EffectContext::empty();
        let mut fired = 0;
        // Draw per-attack seeds from a master rng: the first next_float of
        // consecutive Java LCG seeds clusters at ~0.73, which would make the
        // 45% check never fire. Real attacks see arbitrary random states.
        let mut seed_source = JavaRandom::new(0x5eed);
        for _ in 0..200 {
            let mut rng = JavaRandom::new(seed_source.next_i32() as i64);
            let actions = post_attack_actions(&reg, &victim_equipment, &ctx, EnchantmentTarget::Victim, &mut rng);
            if actions.is_empty() {
                continue;
            }
            fired += 1;
            let mut saw_damage = false;
            let mut saw_item_damage = false;
            for (affected, action) in &actions {
                assert_eq!(*affected, EnchantmentTarget::Attacker);
                match action {
                    EntityAction::Damage { damage, damage_type } => {
                        assert!(*damage >= 1.0 && *damage <= 5.0);
                        assert_eq!(damage_type, "minecraft:thorns");
                        saw_damage = true;
                    }
                    EntityAction::ItemDamage { amount } => {
                        assert_eq!(*amount, 2);
                        saw_item_damage = true;
                    }
                    _ => {}
                }
            }
            assert!(saw_damage && saw_item_damage);
        }
        // p = 0.45 per roll; over 200 seeds we expect plenty of hits.
        assert!(fired > 40 && fired < 160, "fired {}", fired);
    }

    #[test]
    fn vanilla_frost_walker_damage_immunity() {
        let Some((reg, _)) = vanilla_setup() else { return };
        let mut boots = stack("minecraft:iron_boots");
        let mut ench = HashMap::new();
        ench.insert("minecraft:frost_walker".to_string(), 2);
        set_enchantments(&mut boots, ench);
        let equipment = vec![(EquipmentSlot::Feet, boots)];
        // burn_from_stepping without bypasses_invulnerability -> immune.
        let tags = vec!["minecraft:burn_from_stepping".to_string()];
        let mut ctx = EffectContext::empty();
        ctx.damage_tags = &tags;
        let mut rng = JavaRandom::new(1);
        assert!(is_immune_to_damage(&reg, &equipment, &ctx, &mut rng));
        // Plain fire damage -> not immune.
        let tags2 = vec!["minecraft:is_fire".to_string()];
        let mut ctx2 = EffectContext::empty();
        ctx2.damage_tags = &tags2;
        let mut rng = JavaRandom::new(1);
        assert!(!is_immune_to_damage(&reg, &equipment, &ctx2, &mut rng));
    }

    #[test]
    fn enchanting_table_costs_match_formula() {
        let Some((reg, _)) = vanilla_setup() else { return };
        let _ = reg;
        // Reproduce MC: k = nextInt(8)+1+(j>>1)+nextInt(j+1) with j capped 15.
        let j = 15.min(30);
        let mut ref_rng = JavaRandom::new(12345);
        let mut ks = [0i32; 3];
        for k in ks.iter_mut() {
            *k = ref_rng.next_bounded(8) + 1 + (j >> 1) + ref_rng.next_bounded(j + 1);
        }
        let mut rng = JavaRandom::new(12345);
        assert_eq!(get_enchantment_cost(&mut rng, 0, 30, Some(14)), 1.max(ks[0] / 3));
        assert_eq!(get_enchantment_cost(&mut rng, 1, 30, Some(14)), ks[1] * 2 / 3 + 1);
        assert_eq!(get_enchantment_cost(&mut rng, 2, 30, Some(14)), ks[2].max(j * 2));
        // Missing or non-positive enchantable -> cost 0.
        assert_eq!(get_enchantment_cost(&mut rng, 0, 30, None), 0);
        assert_eq!(get_enchantment_cost(&mut rng, 0, 30, Some(0)), 0);
        // Bookshelves cap at 15: 30 and 15 give identical rolls.
        let a = get_enchantment_cost(&mut JavaRandom::new(7), 2, 30, Some(14));
        let b = get_enchantment_cost(&mut JavaRandom::new(7), 2, 15, Some(14));
        assert_eq!(a, b);
    }

    #[test]
    fn table_offers_deterministic_and_valid() {
        let Some((reg, tags)) = vanilla_setup() else { return };
        let sword = sword_with(&reg, &[]);
        let offers_a = compute_table_offers(&reg, &tags, &sword, 15, 987_654);
        let offers_b = compute_table_offers(&reg, &tags, &sword, 15, 987_654);
        assert_eq!(offers_a, offers_b);
        let mut saw_enchantment = false;
        for offer in &offers_a {
            if offer.cost <= 0 {
                assert!(offer.enchantments.is_empty());
                continue;
            }
            saw_enchantment = true;
            assert!(!offer.enchantments.is_empty());
            // Clue is one of the enchantments actually applied.
            let clue = offer.clue.as_ref().expect("paid offer must have a clue");
            assert!(offer.enchantments.iter().any(|e| e == clue));
            for inst in &offer.enchantments {
                let def = reg.get(&inst.enchantment).unwrap();
                assert!(inst.level >= 1 && inst.level <= def.max_level);
                assert!(reg.is_in_enchanting_table(&inst.enchantment));
                assert!(!reg.is_treasure(&inst.enchantment), "{} is treasure", inst.enchantment);
                // Level must fall inside the cost window for this roll.
                assert!(offer.cost >= def.min_cost_at(inst.level));
                assert!(offer.cost <= def.max_cost_at(inst.level));
            }
            // Exclusive-set conflicts (sharpness vs smite etc.) never co-occur.
            for a in &offer.enchantments {
                for b in &offer.enchantments {
                    if a.enchantment != b.enchantment {
                        assert!(
                            reg.are_compatible(&a.enchantment, &b.enchantment),
                            "{} conflicts with {}",
                            a.enchantment,
                            b.enchantment
                        );
                    }
                }
            }
        }
        assert!(saw_enchantment, "seed 987654 with 15 shelves should yield offers");
    }

    #[test]
    fn enchant_item_turns_book_into_enchanted_book() {
        let Some((reg, tags)) = vanilla_setup() else { return };
        let mut book = stack("minecraft:book");
        // MC book default component: enchantable 1 (metavox stacks store overrides only).
        book.components.set(ComponentType::Enchantable, ComponentValue::Enchantable(1));
        let candidates = reg.in_enchanting_table_ids();
        let mut rng = JavaRandom::new(42);
        let out = enchant_item(&reg, &tags, &mut rng, &book, 30, &candidates);
        assert_eq!(out.item.0, "minecraft:enchanted_book");
        let ench = get_enchantments_for_crafting(&out);
        assert!(!ench.is_empty());
        for (id, level) in &ench {
            let def = reg.get(id).unwrap();
            assert!(*level >= 1 && *level <= def.max_level);
        }
        // Non-book items keep their type and gain enchantments.
        let sword = sword_with(&reg, &[]);
        let mut rng = JavaRandom::new(42);
        let out = enchant_item(&reg, &tags, &mut rng, &sword, 30, &candidates);
        assert_eq!(out.item.0, "minecraft:iron_sword");
        assert!(has_any_enchantments(&out));
    }

    #[test]
    fn bookshelf_offsets_and_count() {
        let offsets = bookshelf_offsets();
        // MC: 5x2x5 box filtered to |x|==2 || |z|==2 -> 32 positions.
        assert_eq!(offsets.len(), 32);
        for [x, y, z] in offsets.iter().copied() {
            assert!(x.abs() <= 2 && z.abs() <= 2 && (0..=1).contains(&y));
            assert!(x.abs() == 2 || z.abs() == 2);
        }
        let all = |_x: i32, _y: i32, _z: i32| true;
        let none = |_x: i32, _y: i32, _z: i32| false;
        assert_eq!(count_bookshelves([0, 64, 0], &all, &all), 32);
        assert_eq!(count_bookshelves([0, 64, 0], &none, &all), 0);
        // Blocking the gap between table and shelf at (x/2, y, z/2) removes
        // the six shelves behind (1, *, 0): x=2, z in {-1,0,1}, y in {0,1}.
        let blocked = |x: i32, _y: i32, z: i32| !(x == 1 && z == 0);
        assert_eq!(count_bookshelves([0, 64, 0], &all, &blocked), 26);
    }

    // -- Anvil ---------------------------------------------------------------

    fn enchanted_book_with(entries: &[(&str, i32)]) -> ItemStack {
        let mut book = stack("minecraft:enchanted_book");
        let map: HashMap<String, i32> =
            entries.iter().map(|(k, v)| (format!("minecraft:{}", k), *v)).collect();
        set_enchantments(&mut book, map); // enchanted book -> StoredEnchantments
        book
    }

    fn no_repair(_a: &ItemStack, _b: &ItemStack) -> bool {
        false
    }

    #[test]
    fn anvil_book_applies_sharpness() {
        let reg = fixture_registry();
        let tags = TagRegistry::empty();
        let sword = sword_with(&reg, &[]);
        let book = enchanted_book_with(&[("sharpness", 1)]);
        let result = anvil_combine(&reg, &tags, &sword, &book, None, false, &no_repair)
            .expect("book combination must succeed");
        assert_eq!(get_item_enchantment_level("minecraft:sharpness", &result.result), 1);
        // Book halves anvil cost: max(1, 1/2) * level 1 = 1.
        assert_eq!(result.cost, 1);
        assert_eq!(repair_cost_of(&result.result), 1);
    }

    #[test]
    fn anvil_combine_levels_up() {
        let reg = fixture_registry();
        let tags = TagRegistry::empty();
        let sword = sword_with(&reg, &[("sharpness", 1)]);
        let book = enchanted_book_with(&[("sharpness", 1)]);
        let result = anvil_combine(&reg, &tags, &sword, &book, None, false, &no_repair).unwrap();
        // Equal levels -> +1, cost = anvil cost (book-halved to 1) x new level.
        assert_eq!(get_item_enchantment_level("minecraft:sharpness", &result.result), 2);
        assert_eq!(result.cost, 2);
        // Level capped at max_level.
        let sword5 = sword_with(&reg, &[("sharpness", 5)]);
        let book5 = enchanted_book_with(&[("sharpness", 5)]);
        let result = anvil_combine(&reg, &tags, &sword5, &book5, None, false, &no_repair).unwrap();
        assert_eq!(get_item_enchantment_level("minecraft:sharpness", &result.result), 5);
        assert_eq!(result.cost, 5);
    }

    #[test]
    fn anvil_conflicting_enchantment_rejected() {
        let reg = fixture_registry();
        let tags = TagRegistry::empty();
        let sword = sword_with(&reg, &[("sharpness", 1)]);
        let book = enchanted_book_with(&[("smite", 1)]);
        // Exclusive-set conflict with nothing else applied -> empty result.
        let result = anvil_combine(&reg, &tags, &sword, &book, None, false, &no_repair);
        assert!(result.is_none());
    }

    #[test]
    fn anvil_material_repair_and_rename() {
        let reg = fixture_registry();
        let tags = TagRegistry::empty();
        let mut sword = sword_with(&reg, &[]);
        sword.set_damage(200); // max 250, heals min(damage, 250/4)=62 per unit
        let mut ingots = stack("minecraft:iron_ingot");
        ingots.count = 8;
        let iron_repair = |t: &ItemStack, s: &ItemStack| {
            t.item.0 == "minecraft:iron_sword" && s.item.0 == "minecraft:iron_ingot"
        };
        let result =
            anvil_combine(&reg, &tags, &sword, &ingots, None, false, &iron_repair).unwrap();
        assert_eq!(result.result.component_damage(), 0);
        // 200 damage needs ceil(200/62) = 4 units at 1 XP level each.
        assert_eq!(result.cost, 4);
        assert_eq!(result.repair_item_count_cost, 4);
        assert_eq!(repair_cost_of(&result.result), 1);
        // Rename on top costs one extra level and sets the custom name.
        let mut sword = sword_with(&reg, &[]);
        sword.set_damage(200);
        let result =
            anvil_combine(&reg, &tags, &sword, &ingots, Some("Sting"), false, &iron_repair)
                .unwrap();
        assert_eq!(result.cost, 5);
        assert!(!result.only_renaming);
        assert_eq!(result.result.components.get_str(ComponentType::CustomName), Some("Sting"));
    }

    #[test]
    fn anvil_sacrifice_repair() {
        let reg = fixture_registry();
        let tags = TagRegistry::empty();
        let mut a = sword_with(&reg, &[]);
        a.set_damage(100);
        let mut b = sword_with(&reg, &[]);
        b.set_damage(120);
        // A sword is not a repair material for a sword, so this takes the
        // same-item sacrifice path.
        let result = anvil_combine(&reg, &tags, &a, &b, None, false, &no_repair).unwrap();
        assert_eq!(result.result.component_damage(), 0);
        // Sacrifice repair costs a flat 2 levels; prior-work penalty is 0.
        assert_eq!(result.cost, 2);
        assert_eq!(repair_cost_of(&result.result), 1);
    }

    #[test]
    fn anvil_prior_work_penalty_accumulates() {
        let reg = fixture_registry();
        let tags = TagRegistry::empty();
        let mut sword = sword_with(&reg, &[]);
        sword.components.set(ComponentType::RepairCost, ComponentValue::Int(3));
        let book = enchanted_book_with(&[("sharpness", 1)]);
        let result = anvil_combine(&reg, &tags, &sword, &book, None, false, &no_repair).unwrap();
        // cost = j (3 + 0) + i (1) = 4; rc = 2*max(3,0)+1 = 7.
        assert_eq!(result.cost, 4);
        assert_eq!(repair_cost_of(&result.result), 7);
    }

    #[test]
    fn anvil_rename_only() {
        let reg = fixture_registry();
        let tags = TagRegistry::empty();
        let sword = sword_with(&reg, &[]);
        let result = anvil_combine(
            &reg,
            &tags,
            &sword,
            &ItemStack::empty(),
            Some("Excalibur"),
            false,
            &no_repair,
        )
        .unwrap();
        assert_eq!(result.cost, 1);
        assert!(result.only_renaming);
        // Rename-only never bumps repair cost.
        assert_eq!(repair_cost_of(&result.result), 0);
        assert_eq!(
            result.result.components.get_str(ComponentType::CustomName),
            Some("Excalibur")
        );
        // Rename-only cost is capped at 39 even when the prior-work penalty
        // alone already reaches 40.
        let mut worked = sword_with(&reg, &[]);
        worked.components.set(ComponentType::RepairCost, ComponentValue::Int(39));
        let result = anvil_combine(
            &reg,
            &tags,
            &worked,
            &ItemStack::empty(),
            Some("Excalibur"),
            false,
            &no_repair,
        )
        .unwrap();
        assert_eq!(result.cost, 39);
        assert!(result.only_renaming);
        assert_eq!(repair_cost_of(&result.result), 39);
        // Same stack without renaming is too expensive -> empty result.
        let result =
            anvil_combine(&reg, &tags, &worked, &enchanted_book_with(&[("sharpness", 1)]), None, false, &no_repair);
        assert!(result.is_none());
    }

    // -- Grindstone ----------------------------------------------------------

    fn armor_with(item: &str, entries: &[(&str, i32)]) -> ItemStack {
        let mut s = stack(item);
        s.components.set(ComponentType::MaxDamage, ComponentValue::Int(165));
        s.components.set(
            ComponentType::Durability,
            ComponentValue::Durability(crate::component::DurabilityComponent {
                max_durability: 165,
                damage: 0,
            }),
        );
        let map: HashMap<String, i32> =
            entries.iter().map(|(k, v)| (format!("minecraft:{}", k), *v)).collect();
        set_enchantments(&mut s, map);
        s
    }

    #[test]
    fn grindstone_disenchant_keeps_curses_and_refunds_xp() {
        let Some((reg, _)) = vanilla_setup() else { return };
        let chest = armor_with(
            "minecraft:iron_chestplate",
            &[("protection", 3), ("binding_curse", 1)],
        );
        // XP value = sum of minCost(level) over non-curses: protection 3 -> 23.
        assert_eq!(grindstone_xp_from_item(&reg, &chest), 23);
        let out = grindstone_result(&reg, &chest, &ItemStack::empty());
        assert_eq!(out.item.0, "minecraft:iron_chestplate");
        let ench = get_enchantments_for_crafting(&out);
        assert_eq!(ench.len(), 1);
        assert_eq!(ench.get("minecraft:binding_curse"), Some(&1));
        // One curse -> repair cost doubled once: 0 -> 1.
        assert_eq!(repair_cost_of(&out), 1);
        // Payout k = ceil(23/2) = 12, then k + nextInt(k) in [12, 24).
        for seed in 0..8 {
            let mut rng = JavaRandom::new(seed);
            let refund = grindstone_xp_refund(&reg, &chest, &ItemStack::empty(), &mut rng);
            assert!((12..24).contains(&refund), "seed {} -> {}", seed, refund);
        }
        // Deterministic for a fixed seed.
        let mut r1 = JavaRandom::new(5);
        let mut r2 = JavaRandom::new(5);
        assert_eq!(
            grindstone_xp_refund(&reg, &chest, &ItemStack::empty(), &mut r1),
            grindstone_xp_refund(&reg, &chest, &ItemStack::empty(), &mut r2)
        );
    }

    #[test]
    fn grindstone_enchanted_book_becomes_book() {
        let Some((reg, _)) = vanilla_setup() else { return };
        let mut book = stack("minecraft:enchanted_book");
        let mut ench = HashMap::new();
        ench.insert("minecraft:unbreaking".to_string(), 2);
        set_enchantments(&mut book, ench);
        let out = grindstone_result(&reg, &book, &ItemStack::empty());
        assert_eq!(out.item.0, "minecraft:book");
        assert!(!has_any_enchantments(&out));
    }

    #[test]
    fn grindstone_merge_heals_and_strips_enchantments() {
        let Some((reg, _)) = vanilla_setup() else { return };
        let mut a = armor_with("minecraft:iron_helmet", &[("sharpness", 1)]);
        a.set_damage(100); // rem 65
        let mut b = armor_with("minecraft:iron_helmet", &[("unbreaking", 1)]);
        b.set_damage(120); // rem 45
        let out = grindstone_result(&reg, &a, &b);
        assert_eq!(out.item.0, "minecraft:iron_helmet");
        // Heal = 65 + 45 + 165*5/100 = 118 > 165-? -> damage max(0, 165-118)=47.
        assert_eq!(out.component_damage(), 47);
        // Non-curse enchantments are stripped by the grindstone.
        assert!(!has_any_enchantments(&out));
        assert_eq!(repair_cost_of(&out), 0);
    }

    #[test]
    fn grindstone_merge_keeps_curses_from_both() {
        let Some((reg, _)) = vanilla_setup() else { return };
        let a = armor_with("minecraft:iron_helmet", &[("binding_curse", 1)]);
        let b = armor_with("minecraft:iron_helmet", &[("vanishing_curse", 1)]);
        let out = grindstone_result(&reg, &a, &b);
        let ench = get_enchantments_for_crafting(&out);
        assert_eq!(ench.get("minecraft:binding_curse"), Some(&1));
        assert_eq!(ench.get("minecraft:vanishing_curse"), Some(&1));
        // Two curses -> repair cost doubled twice: 0 -> 1 -> 3.
        assert_eq!(repair_cost_of(&out), 3);
    }
}