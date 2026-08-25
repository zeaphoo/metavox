//! Equipment slots, per-slot equipment storage and drop chances — transcribed
//! from MC 1.21.11:
//!
//! - `net.minecraft.world.entity.EquipmentSlot` (slot enum + `Type` sub-enum)
//! - `net.minecraft.world.entity.DropChances` (default 0.085 drop chance map)
//! - `net.minecraft.world.entity.EntityEquipment` (per-slot item storage)
//! - `net.minecraft.world.entity.LivingEntity` equipment methods
//!   (`getItemBySlot` / `setItemSlot` / `hasItemInSlot` / `isEquippableInSlot`
//!   / `onEquipItem` equip-sound hook / `getArmorCoverPercentage`)
//! - `net.minecraft.world.entity.Mob` (`getBodyArmorItem` / `isWearingBodyArmor`)

use metavox_core::item::{ArmorSlot, ItemStack};
use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

// ---------------------------------------------------------------------------
// EquipmentSlot.Type — MC `EquipmentSlot.Type`
// ---------------------------------------------------------------------------

/// Mirror of MC `EquipmentSlot.Type` (1.21.11 names: `HAND`, `HUMANOID_ARMOR`,
/// `ANIMAL_ARMOR`, `SADDLE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EquipmentSlotType {
    /// MC `Type.HAND`
    Hand,
    /// MC `Type.HUMANOID_ARMOR`
    HumanoidArmor,
    /// MC `Type.ANIMAL_ARMOR`
    AnimalArmor,
    /// MC `Type.SADDLE`
    Saddle,
}

// ---------------------------------------------------------------------------
// EquipmentSlot — MC `EquipmentSlot`
// ---------------------------------------------------------------------------

/// Mirror of MC `EquipmentSlot` in exact declaration order.
///
/// MC fields per variant `(type, index, countLimit, id, name)`:
///
/// | slot     | type           | index | limit | id |
/// |----------|----------------|-------|-------|----|
/// | mainhand | HAND           | 0     | 0     | 0  |
/// | offhand  | HAND           | 1     | 0     | 5  |
/// | feet     | HUMANOID_ARMOR | 0     | 1     | 1  |
/// | legs     | HUMANOID_ARMOR | 1     | 1     | 2  |
/// | chest    | HUMANOID_ARMOR | 2     | 1     | 3  |
/// | head     | HUMANOID_ARMOR | 3     | 1     | 4  |
/// | body     | ANIMAL_ARMOR   | 0     | 1     | 6  |
/// | saddle   | SADDLE         | 0     | 1     | 7  |
///
/// Serde uses the MC serialized names (`mainhand`, `offhand`, ...).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
    /// MC `EquipmentSlot.NO_COUNT_LIMIT`.
    pub const NO_COUNT_LIMIT: i32 = 0;

    /// MC `EquipmentSlot.VALUES` — declaration order. This is the ordering MC
    /// uses everywhere `EquipmentSlot.values()` is iterated (entity equipment
    /// sync packets, armor-stand iteration, hopper/dispenser equipment
    /// handling, `EquipmentSlotGroup` slot lists).
    pub const VALUES: [EquipmentSlot; 8] = [
        EquipmentSlot::Mainhand,
        EquipmentSlot::Offhand,
        EquipmentSlot::Feet,
        EquipmentSlot::Legs,
        EquipmentSlot::Chest,
        EquipmentSlot::Head,
        EquipmentSlot::Body,
        EquipmentSlot::Saddle,
    ];

    /// MC `EquipmentSlot.values()` ordering (see [`Self::VALUES`]).
    pub fn values() -> impl ExactSizeIterator<Item = EquipmentSlot> {
        Self::VALUES.iter().copied()
    }

    /// Ordinal in MC declaration order (used to index fixed-size arrays).
    pub fn ordinal(self) -> usize {
        match self {
            EquipmentSlot::Mainhand => 0,
            EquipmentSlot::Offhand => 1,
            EquipmentSlot::Feet => 2,
            EquipmentSlot::Legs => 3,
            EquipmentSlot::Chest => 4,
            EquipmentSlot::Head => 5,
            EquipmentSlot::Body => 6,
            EquipmentSlot::Saddle => 7,
        }
    }

    /// MC `EquipmentSlot.getType()`.
    pub fn slot_type(self) -> EquipmentSlotType {
        match self {
            EquipmentSlot::Mainhand | EquipmentSlot::Offhand => EquipmentSlotType::Hand,
            EquipmentSlot::Feet
            | EquipmentSlot::Legs
            | EquipmentSlot::Chest
            | EquipmentSlot::Head => EquipmentSlotType::HumanoidArmor,
            EquipmentSlot::Body => EquipmentSlotType::AnimalArmor,
            EquipmentSlot::Saddle => EquipmentSlotType::Saddle,
        }
    }

    /// MC `EquipmentSlot.getIndex()` — the within-type index.
    pub fn index(self) -> i32 {
        match self {
            EquipmentSlot::Mainhand => 0,
            EquipmentSlot::Offhand => 1,
            EquipmentSlot::Feet => 0,
            EquipmentSlot::Legs => 1,
            EquipmentSlot::Chest => 2,
            EquipmentSlot::Head => 3,
            EquipmentSlot::Body => 0,
            EquipmentSlot::Saddle => 0,
        }
    }

    /// MC `EquipmentSlot.getIndex(int)` — `i + this.index`.
    pub fn index_with(self, base: i32) -> i32 {
        base + self.index()
    }

    /// MC `countLimit` (0 = `NO_COUNT_LIMIT`, armor-ish slots = 1).
    pub fn count_limit(self) -> i32 {
        match self {
            EquipmentSlot::Mainhand | EquipmentSlot::Offhand => Self::NO_COUNT_LIMIT,
            _ => 1,
        }
    }

    /// MC `EquipmentSlot.getId()` — the network/codec id.
    pub fn id(self) -> i32 {
        match self {
            EquipmentSlot::Mainhand => 0,
            EquipmentSlot::Feet => 1,
            EquipmentSlot::Legs => 2,
            EquipmentSlot::Chest => 3,
            EquipmentSlot::Head => 4,
            EquipmentSlot::Offhand => 5,
            EquipmentSlot::Body => 6,
            EquipmentSlot::Saddle => 7,
        }
    }

    /// MC `EquipmentSlot.byId` with `ByIdMap.OutOfBoundsStrategy.ZERO` —
    /// out-of-range ids map to `MAINHAND`.
    pub fn by_id(id: i32) -> EquipmentSlot {
        Self::VALUES
            .iter()
            .copied()
            .find(|slot| slot.id() == id)
            .unwrap_or(EquipmentSlot::Mainhand)
    }

    /// MC `EquipmentSlot.getFilterBit(int)` — `this.id + i` (filter flags for
    /// entity equipment packets).
    pub fn filter_bit(self, offset: i32) -> i32 {
        self.id() + offset
    }

    /// MC `EquipmentSlot.getName()` / `getSerializedName()`.
    pub fn name(self) -> &'static str {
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

    /// MC `EquipmentSlot.byName` — the codec lookup. MC throws
    /// `IllegalArgumentException("Invalid slot '<name>'")` for unknown names;
    /// the Rust mirror returns `Err` instead.
    pub fn by_name(name: &str) -> Result<EquipmentSlot, String> {
        Self::VALUES
            .iter()
            .copied()
            .find(|slot| slot.name() == name)
            .ok_or_else(|| format!("Invalid slot '{name}'"))
    }

    /// MC `EquipmentSlot.isArmor()` — humanoid or animal armor (not saddle).
    pub fn is_armor(self) -> bool {
        matches!(
            self.slot_type(),
            EquipmentSlotType::HumanoidArmor | EquipmentSlotType::AnimalArmor
        )
    }

    /// MC `EquipmentSlot.canIncreaseExperience()` — everything but `SADDLE`.
    pub fn can_increase_experience(self) -> bool {
        self.slot_type() != EquipmentSlotType::Saddle
    }

    /// MC `EquipmentSlot.limit(ItemStack)` — `countLimit > 0 ?
    /// stack.split(countLimit) : stack`. Used when mobs equip picked-up items
    /// (`Mob.equipItemIfPossible`) and by `EquipmentUser.equip`.
    pub fn limit(self, mut stack: ItemStack) -> ItemStack {
        if self.count_limit() > 0 {
            stack.split(self.count_limit())
        } else {
            stack
        }
    }

    /// Hand slots in MC `EquipmentSlotGroup.HAND` order (VALUES filtered by
    /// `type == HAND`): mainhand, offhand.
    pub const HAND_SLOTS: [EquipmentSlot; 2] = [EquipmentSlot::Mainhand, EquipmentSlot::Offhand];

    /// Armor slots in MC `EquipmentSlotGroup.ARMOR` order (VALUES filtered by
    /// `isArmor`): feet, legs, chest, head, body.
    pub const ARMOR_SLOTS: [EquipmentSlot; 5] = [
        EquipmentSlot::Feet,
        EquipmentSlot::Legs,
        EquipmentSlot::Chest,
        EquipmentSlot::Head,
        EquipmentSlot::Body,
    ];

    /// The four humanoid armor slots in MC iteration order.
    pub const HUMANOID_ARMOR_SLOTS: [EquipmentSlot; 4] = [
        EquipmentSlot::Feet,
        EquipmentSlot::Legs,
        EquipmentSlot::Chest,
        EquipmentSlot::Head,
    ];
}

impl std::fmt::Display for EquipmentSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

// ---------------------------------------------------------------------------
// DropChances — MC `DropChances`
// ---------------------------------------------------------------------------

/// MC `DropChances.DEFAULT_EQUIPMENT_DROP_CHANCE`.
pub const DEFAULT_EQUIPMENT_DROP_CHANCE: f32 = 0.085;
/// MC `DropChances.PRESERVE_ITEM_DROP_CHANCE_THRESHOLD`.
pub const PRESERVE_ITEM_DROP_CHANCE_THRESHOLD: f32 = 1.0;
/// MC `DropChances.PRESERVE_ITEM_DROP_CHANCE` (Java int `2`, used as a chance).
pub const PRESERVE_ITEM_DROP_CHANCE: f32 = 2.0;

/// Mirror of MC `DropChances` (record `Map<EquipmentSlot, Float>`), one entry
/// per slot, defaulting to [`DEFAULT_EQUIPMENT_DROP_CHANCE`].
///
/// Serde mirrors the MC codec: on serialize, entries equal to the default
/// (0.085) are filtered out (`filterDefaultValues`); on deserialize, missing
/// slots fall back to the default (`toEnumMap`).
#[derive(Clone, Debug, PartialEq)]
pub struct DropChances {
    /// Indexed by `EquipmentSlot::ordinal` (MC declaration order).
    by_equipment: [f32; 8],
}

impl Default for DropChances {
    /// MC `DropChances.DEFAULT` — every slot at 0.085.
    fn default() -> Self {
        DropChances {
            by_equipment: [DEFAULT_EQUIPMENT_DROP_CHANCE; 8],
        }
    }
}

impl DropChances {
    /// MC `DropChances.byEquipment(EquipmentSlot)` — `getOrDefault(slot, 0.085)`.
    pub fn by_equipment(&self, slot: EquipmentSlot) -> f32 {
        self.by_equipment[slot.ordinal()]
    }

    /// MC `DropChances.withEquipmentChance` — returns an updated copy. MC
    /// throws `IllegalArgumentException("Tried to set invalid equipment chance
    /// ...")` for negative chances; the mirror panics with the same message.
    /// Like MC, setting the current value returns `self` unchanged.
    pub fn with_equipment_chance(&self, slot: EquipmentSlot, chance: f32) -> DropChances {
        if chance < 0.0 {
            panic!(
                "Tried to set invalid equipment chance {chance} for {}",
                slot.name()
            );
        }
        if self.by_equipment[slot.ordinal()] == chance {
            return self.clone();
        }
        let mut next = self.by_equipment;
        next[slot.ordinal()] = chance;
        DropChances { by_equipment: next }
    }

    /// MC `DropChances.withGuaranteedDrop` — chance set to 2.0.
    pub fn with_guaranteed_drop(&self, slot: EquipmentSlot) -> DropChances {
        self.with_equipment_chance(slot, PRESERVE_ITEM_DROP_CHANCE)
    }

    /// MC `DropChances.isPreserved` — `chance > 1.0`.
    pub fn is_preserved(&self, slot: EquipmentSlot) -> bool {
        self.by_equipment[slot.ordinal()] > PRESERVE_ITEM_DROP_CHANCE_THRESHOLD
    }

    /// MC codec step `filterDefaultValues` — the serialized map entries with
    /// 0.085 values omitted, in MC `EquipmentSlot.values()` order.
    pub fn non_default_entries(&self) -> Vec<(&'static str, f32)> {
        EquipmentSlot::VALUES
            .iter()
            .copied()
            .filter_map(|slot| {
                let chance = self.by_equipment[slot.ordinal()];
                (chance != DEFAULT_EQUIPMENT_DROP_CHANCE).then_some((slot.name(), chance))
            })
            .collect()
    }

    /// MC codec step `toEnumMap` — build chances from serialized entries,
    /// filling missing slots with the default 0.085. Unknown slot names are
    /// an error (MC's codec rejects them too).
    pub fn from_entries<'a>(
        entries: impl IntoIterator<Item = (&'a str, f32)>,
    ) -> Result<DropChances, String> {
        let mut chances = DropChances::default();
        for (name, chance) in entries {
            let slot = EquipmentSlot::by_name(name)?;
            chances.by_equipment[slot.ordinal()] = chance;
        }
        Ok(chances)
    }
}

impl Serialize for DropChances {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // MC `DropChances.filterDefaultValues` — omit 0.085 entries.
        let entries = self.non_default_entries();
        let mut map = serializer.serialize_map(Some(entries.len()))?;
        for (name, chance) in entries {
            map.serialize_entry(name, &chance)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for DropChances {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct DropChancesVisitor;

        impl<'de> Visitor<'de> for DropChancesVisitor {
            type Value = DropChances;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a map of equipment slot name -> drop chance")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<DropChances, A::Error> {
                // MC `DropChances.toEnumMap` — missing slots become 0.085.
                let mut entries = Vec::new();
                while let Some((name, chance)) = map.next_entry::<String, f32>()? {
                    entries.push((name, chance));
                }
                let mut chances = DropChances::default();
                for (name, chance) in entries {
                    let slot = EquipmentSlot::by_name(&name).map_err(serde::de::Error::custom)?;
                    chances.by_equipment[slot.ordinal()] = chance;
                }
                Ok(chances)
            }
        }

        deserializer.deserialize_map(DropChancesVisitor)
    }
}

// ---------------------------------------------------------------------------
// Equipment — MC `EntityEquipment` + `LivingEntity` equipment methods
// ---------------------------------------------------------------------------

/// Result of [`Equipment::set_item_by_slot`] — mirrors the side effects of
/// MC `LivingEntity.setItemSlot` → `onEquipItem(slot, old, new)`.
///
/// MC plays the equip sound server-side when the stacks differ
/// (`!ItemStack.isSameItemSameComponents`), the new stack has an `Equippable`
/// component whose slot matches, and the entity is not silent/first-tick
/// (`playSeededSound(..., equippable.equipSound(), ..., 1.0, 1.0, seed)`).
/// It also fires `GameEvent.EQUIP` / `GameEvent.UNEQUIP` when
/// `doesEmitEquipEvent(slot)` (default true). The component cannot know
/// silence/first-tick/server-side state, so it reports the hook; callers
/// suppress as needed.
#[derive(Clone, Debug, PartialEq)]
pub struct EquipResult {
    /// The stack previously in the slot (MC `EntityEquipment.set` return).
    pub old: ItemStack,
    /// Equip sound to play (MC `Equippable.equipSound` id), if the MC sound
    /// condition was met.
    pub equip_sound: Option<String>,
    /// MC `GameEvent.EQUIP`/`UNEQUIP` fired by `onEquipItem` when the stacks
    /// differ (`None` when they are the same item + components).
    pub game_event: Option<EquipGameEvent>,
}

/// MC `onEquipItem` game events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipGameEvent {
    /// New stack had an `Equippable` component (MC `GameEvent.EQUIP`).
    Equip,
    /// New stack had no `Equippable` component (MC `GameEvent.UNEQUIP`).
    Unequip,
}

/// Per-slot equipment storage — mirror of MC `EntityEquipment`
/// (`EnumMap<EquipmentSlot, ItemStack>`, missing slots read as
/// `ItemStack.EMPTY`), indexed by [`EquipmentSlot::ordinal`] (MC declaration
/// order, so armor-stand-style full iteration comes out in MC order).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Equipment {
    /// Indexed by `EquipmentSlot::ordinal`.
    items: [ItemStack; 8],
}

impl Default for Equipment {
    fn default() -> Self {
        Self::new()
    }
}

impl Equipment {
    pub fn new() -> Self {
        Equipment {
            items: std::array::from_fn(|_| ItemStack::empty()),
        }
    }

    /// MC `EntityEquipment.get` — `items.getOrDefault(slot, EMPTY)`.
    pub fn get_item_by_slot(&self, slot: EquipmentSlot) -> ItemStack {
        self.items[slot.ordinal()].clone()
    }

    /// MC `LivingEntity.hasItemInSlot` — `!getItemBySlot(slot).isEmpty()`.
    pub fn has_item_in_slot(&self, slot: EquipmentSlot) -> bool {
        !self.items[slot.ordinal()].is_empty()
    }

    /// MC `LivingEntity.setItemSlot` → `EntityEquipment.set` + the
    /// `onEquipItem(slot, old, new)` hook (see [`EquipResult`]).
    ///
    /// Sound condition transcribed from `LivingEntity.onEquipItem`:
    /// `!ItemStack.isSameItemSameComponents(old, new)` (the `firstTick` and
    /// `isSilent` guards live outside the component) and `equippable != null
    /// && slot == equippable.slot()`.
    pub fn set_item_by_slot(&mut self, slot: EquipmentSlot, stack: ItemStack) -> EquipResult {
        let old = std::mem::replace(&mut self.items[slot.ordinal()], stack.clone());

        let differs = !is_same_item_same_components(&old, &stack);
        let equippable = stack.components.equippable();

        let equip_sound = if differs {
            equippable
                .filter(|eq| equipment_slot_from_armor_slot(eq.slot) == Some(slot))
                .map(|eq| eq.equip_sound.clone())
        } else {
            None
        };
        let game_event = if differs {
            Some(if equippable.is_some() {
                EquipGameEvent::Equip
            } else {
                EquipGameEvent::Unequip
            })
        } else {
            None
        };

        EquipResult {
            old,
            equip_sound,
            game_event,
        }
    }

    /// MC `EntityEquipment.isEmpty` — true when every slot is empty.
    pub fn is_empty(&self) -> bool {
        self.items.iter().all(ItemStack::is_empty)
    }

    /// Main-hand item — MC `LivingEntity.getMainHandItem`.
    pub fn main_hand(&self) -> ItemStack {
        self.get_item_by_slot(EquipmentSlot::Mainhand)
    }

    /// Off-hand item — MC `LivingEntity.getOffhandItem`.
    pub fn off_hand(&self) -> ItemStack {
        self.get_item_by_slot(EquipmentSlot::Offhand)
    }

    /// The two hand slots in MC order (`EquipmentSlotGroup.HAND`).
    pub fn hand_slots() -> impl ExactSizeIterator<Item = EquipmentSlot> {
        EquipmentSlot::HAND_SLOTS.iter().copied()
    }

    /// Both hand items in MC hand-slot order (mainhand, offhand).
    pub fn hand_items(&self) -> [ItemStack; 2] {
        [self.main_hand(), self.off_hand()]
    }

    /// All eight slots with their stacks in MC `EquipmentSlot.values()` order
    /// (the armor-stand-style full iteration).
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (EquipmentSlot, &ItemStack)> {
        EquipmentSlot::VALUES
            .iter()
            .copied()
            .zip(self.items.iter())
    }

    /// MC `Mob.getBodyArmorItem` — `getItemBySlot(EquipmentSlot.BODY)`.
    pub fn body_armor(&self) -> ItemStack {
        self.get_item_by_slot(EquipmentSlot::Body)
    }

    /// MC `Mob.isWearingBodyArmor` —
    /// `hasItemInSlot(BODY) && isEquippableInSlot(getItemBySlot(BODY), BODY)`.
    pub fn is_wearing_body_armor(&self) -> bool {
        self.has_item_in_slot(EquipmentSlot::Body)
            && self.is_equippable_in_slot(&self.get_item_by_slot(EquipmentSlot::Body), EquipmentSlot::Body)
    }

    /// MC `LivingEntity.isEquippableInSlot` (with `canUseSlot` = true and the
    /// `canBeEquippedBy(type)` check deferred to callers):
    ///
    /// - no `Equippable` component → only `MAINHAND` accepts the item;
    /// - otherwise `slot == equippable.slot()`.
    ///
    /// NOTE: `metavox_core::item::ArmorSlot` currently only models the four
    /// humanoid armor slots, so `BODY`/`SADDLE` equippables cannot be
    /// represented yet; they will never match here.
    pub fn is_equippable_in_slot(&self, stack: &ItemStack, slot: EquipmentSlot) -> bool {
        match stack.components.equippable() {
            None => slot == EquipmentSlot::Mainhand,
            Some(equippable) => {
                equipment_slot_from_armor_slot(equippable.slot) == Some(slot)
            }
        }
    }

    /// True when any humanoid armor slot holds an item. (No direct MC method
    /// of this name exists in 1.21.11; it is the numerator condition of
    /// `LivingEntity.getArmorCoverPercentage` over the humanoid slots.)
    pub fn has_any_armor(&self) -> bool {
        EquipmentSlot::HUMANOID_ARMOR_SLOTS
            .iter()
            .any(|slot| !self.items[slot.ordinal()].is_empty())
    }

    /// MC `LivingEntity.getArmorCoverPercentage` — iterates
    /// `EquipmentSlotGroup.ARMOR` and counts only `HUMANOID_ARMOR`-type slots
    /// (so `BODY` contributes to neither numerator nor denominator).
    pub fn armor_cover_percentage(&self) -> f32 {
        let mut total = 0;
        let mut filled = 0;
        for slot in EquipmentSlot::ARMOR_SLOTS {
            if slot.slot_type() == EquipmentSlotType::HumanoidArmor {
                if !self.items[slot.ordinal()].is_empty() {
                    filled += 1;
                }
                total += 1;
            }
        }
        if total > 0 {
            filled as f32 / total as f32
        } else {
            0.0
        }
    }
}

/// MC `ItemStack.isSameItemSameComponents` — same item and same component
/// map. (Damage is not compared; modern MC stores it as a component, and
/// `metavox_core` keeps a legacy field for it.)
fn is_same_item_same_components(a: &ItemStack, b: &ItemStack) -> bool {
    a.item == b.item && a.components.same_components(&b.components)
}

/// Map `metavox_core` armor slots to equipment slots.
fn equipment_slot_from_armor_slot(slot: ArmorSlot) -> Option<EquipmentSlot> {
    match slot {
        ArmorSlot::Helmet => Some(EquipmentSlot::Head),
        ArmorSlot::Chestplate => Some(EquipmentSlot::Chest),
        ArmorSlot::Leggings => Some(EquipmentSlot::Legs),
        ArmorSlot::Boots => Some(EquipmentSlot::Feet),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_core::component::ComponentBuilder;
    use metavox_core::item::ItemId;

    fn stack(id: &str, count: i32) -> ItemStack {
        ItemStack::new(ItemId::new(id), count)
    }

    fn helmet(count: i32) -> ItemStack {
        let mut s = ItemStack::new(ItemId::new("minecraft:iron_helmet"), count);
        s.components = ComponentBuilder::new()
            .equippable(ArmorSlot::Helmet, "minecraft:entity.player.equip_iron")
            .build();
        s
    }

    #[test]
    fn slot_ordering_matches_mc_values() {
        // MC EquipmentSlot.values() declaration order 1.21.11.
        let names: Vec<&str> = EquipmentSlot::values().map(|s| s.name()).collect();
        assert_eq!(
            names,
            ["mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle"]
        );
    }

    #[test]
    fn slot_ids_indices_limits_match_mc() {
        // (slot, type, index, countLimit, id) from EquipmentSlot.java.
        let expected: [(EquipmentSlot, EquipmentSlotType, i32, i32, i32); 8] = [
            (EquipmentSlot::Mainhand, EquipmentSlotType::Hand, 0, 0, 0),
            (EquipmentSlot::Offhand, EquipmentSlotType::Hand, 1, 0, 5),
            (EquipmentSlot::Feet, EquipmentSlotType::HumanoidArmor, 0, 1, 1),
            (EquipmentSlot::Legs, EquipmentSlotType::HumanoidArmor, 1, 1, 2),
            (EquipmentSlot::Chest, EquipmentSlotType::HumanoidArmor, 2, 1, 3),
            (EquipmentSlot::Head, EquipmentSlotType::HumanoidArmor, 3, 1, 4),
            (EquipmentSlot::Body, EquipmentSlotType::AnimalArmor, 0, 1, 6),
            (EquipmentSlot::Saddle, EquipmentSlotType::Saddle, 0, 1, 7),
        ];
        for (slot, ty, index, limit, id) in expected {
            assert_eq!(slot.slot_type(), ty);
            assert_eq!(slot.index(), index);
            assert_eq!(slot.index_with(10), 10 + index);
            assert_eq!(slot.count_limit(), limit);
            assert_eq!(slot.id(), id);
        }
    }

    #[test]
    fn by_id_out_of_bounds_maps_to_mainhand() {
        // ByIdMap OutOfBoundsStrategy.ZERO.
        assert_eq!(EquipmentSlot::by_id(0), EquipmentSlot::Mainhand);
        assert_eq!(EquipmentSlot::by_id(5), EquipmentSlot::Offhand);
        assert_eq!(EquipmentSlot::by_id(7), EquipmentSlot::Saddle);
        assert_eq!(EquipmentSlot::by_id(8), EquipmentSlot::Mainhand);
        assert_eq!(EquipmentSlot::by_id(-3), EquipmentSlot::Mainhand);
    }

    #[test]
    fn by_name_roundtrip_and_error() {
        for slot in EquipmentSlot::VALUES {
            assert_eq!(EquipmentSlot::by_name(slot.name()).unwrap(), slot);
        }
        assert_eq!(
            EquipmentSlot::by_name("nope"),
            Err("Invalid slot 'nope'".to_string())
        );
    }

    #[test]
    fn filter_bit_and_predicates() {
        assert_eq!(EquipmentSlot::Mainhand.filter_bit(1), 1);
        assert_eq!(EquipmentSlot::Body.filter_bit(1), 7);
        assert!(EquipmentSlot::Feet.is_armor());
        assert!(EquipmentSlot::Body.is_armor());
        assert!(!EquipmentSlot::Saddle.is_armor());
        assert!(!EquipmentSlot::Mainhand.is_armor());
        assert!(EquipmentSlot::Body.can_increase_experience());
        assert!(!EquipmentSlot::Saddle.can_increase_experience());
    }

    #[test]
    fn limit_splits_armor_slots_only() {
        let mut s = stack("minecraft:diamond", 5);
        let taken = EquipmentSlot::Feet.limit(s.clone());
        assert_eq!(taken.count, 1);
        s.split(1);
        assert_eq!(s.count, 4);

        // Hands have NO_COUNT_LIMIT -> stack passes through untouched.
        let big = stack("minecraft:diamond", 37);
        let passed = EquipmentSlot::Mainhand.limit(big.clone());
        assert_eq!(passed.count, 37);
    }

    #[test]
    fn drop_chances_defaults_and_updates() {
        let d = DropChances::default();
        for slot in EquipmentSlot::VALUES {
            assert_eq!(d.by_equipment(slot), DEFAULT_EQUIPMENT_DROP_CHANCE);
            assert!(!d.is_preserved(slot));
        }
        let d2 = d.with_equipment_chance(EquipmentSlot::Head, 0.5);
        assert_eq!(d2.by_equipment(EquipmentSlot::Head), 0.5);
        assert_eq!(d2.by_equipment(EquipmentSlot::Feet), DEFAULT_EQUIPMENT_DROP_CHANCE);

        // MC withGuaranteedDrop -> 2.0, preserved (> 1.0 threshold).
        let d3 = d.with_guaranteed_drop(EquipmentSlot::Body);
        assert_eq!(d3.by_equipment(EquipmentSlot::Body), PRESERVE_ITEM_DROP_CHANCE);
        assert!(d3.is_preserved(EquipmentSlot::Body));
        assert!(!d3.is_preserved(EquipmentSlot::Head));
    }

    #[test]
    #[should_panic(expected = "Tried to set invalid equipment chance")]
    fn drop_chances_reject_negative() {
        DropChances::default().with_equipment_chance(EquipmentSlot::Head, -0.1);
    }

    #[test]
    fn drop_chances_codec_filters_defaults_like_mc() {
        // MC codec serialize step (filterDefaultValues): 0.085 entries omitted.
        let d = DropChances::default()
            .with_equipment_chance(EquipmentSlot::Head, 0.5)
            .with_equipment_chance(EquipmentSlot::Body, 2.0);
        assert_eq!(
            d.non_default_entries(),
            vec![("head", 0.5), ("body", 2.0)]
        );
        assert_eq!(DropChances::default().non_default_entries(), vec![]);

        // MC codec deserialize step (toEnumMap): missing slots -> 0.085.
        let back = DropChances::from_entries([("head", 0.5), ("body", 2.0)]).unwrap();
        assert_eq!(back, d);
        let empty = DropChances::from_entries([]).unwrap();
        assert_eq!(empty, DropChances::default());
        // Unknown slot names are rejected (MC codec does the same).
        assert!(DropChances::from_entries([("nope", 0.1)]).is_err());
    }

    #[test]
    fn equipment_get_set_and_empty() {
        let mut eq = Equipment::new();
        assert!(eq.is_empty());
        assert!(eq.get_item_by_slot(EquipmentSlot::Head).is_empty());

        let result = eq.set_item_by_slot(EquipmentSlot::Head, helmet(1));
        assert!(result.old.is_empty());
        assert!(result.equip_sound.is_some()); // Equippable slot matches
        assert_eq!(result.game_event, Some(EquipGameEvent::Equip));
        assert!(!eq.is_empty());
        assert_eq!(eq.get_item_by_slot(EquipmentSlot::Head).count, 1);

        // Replacing returns the old stack (EntityEquipment.set).
        let result = eq.set_item_by_slot(EquipmentSlot::Head, stack("minecraft:air", 0));
        assert_eq!(result.old.count, 1);
    }

    #[test]
    fn equip_sound_requires_matching_equippable_slot() {
        let mut eq = Equipment::new();
        // Iron helmet equipped into FEET: equippable.slot != FEET -> no sound,
        // but still an EQUIP game event (component present).
        let result = eq.set_item_by_slot(EquipmentSlot::Feet, helmet(1));
        assert_eq!(result.equip_sound, None);
        assert_eq!(result.game_event, Some(EquipGameEvent::Equip));

        // Non-equippable item -> UNEQUIP event, no sound.
        let result = eq.set_item_by_slot(EquipmentSlot::Mainhand, stack("minecraft:dirt", 1));
        assert_eq!(result.equip_sound, None);
        assert_eq!(result.game_event, Some(EquipGameEvent::Unequip));

        // Same item+components again -> no event at all.
        let result = eq.set_item_by_slot(EquipmentSlot::Mainhand, stack("minecraft:dirt", 1));
        assert_eq!(result.game_event, None);
        assert_eq!(result.equip_sound, None);
    }

    #[test]
    fn armor_queries_match_mc() {
        let mut eq = Equipment::new();
        assert!(!eq.has_any_armor());
        assert!(eq.body_armor().is_empty());
        assert!(!eq.is_wearing_body_armor());

        eq.set_item_by_slot(EquipmentSlot::Feet, stack("minecraft:leather_boots", 1));
        eq.set_item_by_slot(EquipmentSlot::Head, stack("minecraft:leather_helmet", 1));
        assert!(eq.has_any_armor());
        assert_eq!(eq.armor_cover_percentage(), 0.5); // 2 of 4 humanoid slots

        // BODY slot: Mob.getBodyArmorItem; wearing requires equippable match.
        let body = stack("minecraft:diamond_horse_armor", 1);
        eq.set_item_by_slot(EquipmentSlot::Body, body.clone());
        assert_eq!(eq.body_armor(), body);
        assert!(eq.has_item_in_slot(EquipmentSlot::Body));
        assert!(!eq.is_wearing_body_armor()); // no Equippable component
        // BODY does not affect armor cover percentage (MC counts humanoid only).
        assert_eq!(eq.armor_cover_percentage(), 0.5);
    }

    #[test]
    fn hand_slots_and_all_slots_mc_order() {
        let hands: Vec<EquipmentSlot> = Equipment::hand_slots().collect();
        assert_eq!(hands, vec![EquipmentSlot::Mainhand, EquipmentSlot::Offhand]);

        let mut eq = Equipment::new();
        eq.set_item_by_slot(EquipmentSlot::Mainhand, stack("minecraft:stone_sword", 1));
        eq.set_item_by_slot(EquipmentSlot::Offhand, stack("minecraft:shield", 1));
        let held = eq.hand_items();
        assert_eq!(held[0].item.path(), "stone_sword");
        assert_eq!(held[1].item.path(), "shield");

        // Armor-stand-style all-slot iteration comes out in MC values() order.
        let order: Vec<EquipmentSlot> = eq.iter().map(|(slot, _)| slot).collect();
        assert_eq!(order, EquipmentSlot::VALUES);
    }

    #[test]
    fn is_equippable_in_slot_rules() {
        let eq = Equipment::new();
        // No Equippable component -> only MAINHAND (MC isEquippableInSlot).
        assert!(eq.is_equippable_in_slot(&stack("minecraft:dirt", 1), EquipmentSlot::Mainhand));
        assert!(!eq.is_equippable_in_slot(&stack("minecraft:dirt", 1), EquipmentSlot::Offhand));
        // Equippable helmet -> HEAD only.
        assert!(eq.is_equippable_in_slot(&helmet(1), EquipmentSlot::Head));
        assert!(!eq.is_equippable_in_slot(&helmet(1), EquipmentSlot::Chest));
    }

    #[test]
    fn equipment_types_implement_serde() {
        // Compile-time proof that the serde derives/impls are wired up
        // (this crate has no serde data-format dependency to round-trip
        // with; the orchestrator serializes via its own format).
        fn assert_serde<T: serde::Serialize + serde::de::DeserializeOwned>() {}
        assert_serde::<Equipment>();
        assert_serde::<EquipmentSlot>();
        assert_serde::<EquipmentSlotType>();
        assert_serde::<DropChances>();
    }
}
