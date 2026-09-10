//! Player inventory — mirrors MC's `Inventory` class.
//!
//! 36 slots: 9 hotbar (0-8) + 27 main (9-35).
//! Plus 4 armor slots (36-39) and 1 offhand slot (40).

use metavox_core::item::{ItemId, ItemStack};

/// Total inventory size (hotbar + main).
pub const INVENTORY_SIZE: usize = 36;

/// Hotbar size.
pub const HOTBAR_SIZE: usize = 9;

/// Armor slots (feet, legs, chest, head).
pub const ARMOR_SLOTS: usize = 4;

/// Offhand slot index.
pub const OFFHAND_SLOT: usize = 40;

/// Player inventory.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlayerInventory {
    /// Main inventory slots (0-35: hotbar 0-8, main 9-35).
    items: Vec<ItemStack>,
    /// Armor slots (0=feet, 1=legs, 2=chest, 3=head).
    armor: [ItemStack; ARMOR_SLOTS],
    /// Offhand slot.
    offhand: ItemStack,
    /// Currently selected hotbar slot (0-8).
    selected: usize,
}

impl Default for PlayerInventory {
    fn default() -> Self {
        PlayerInventory {
            items: vec![ItemStack::empty(); INVENTORY_SIZE],
            armor: [
                ItemStack::empty(),
                ItemStack::empty(),
                ItemStack::empty(),
                ItemStack::empty(),
            ],
            offhand: ItemStack::empty(),
            selected: 0,
        }
    }
}

impl PlayerInventory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Get the currently selected hotbar slot index (0-8).
    pub fn selected_slot(&self) -> usize {
        self.selected
    }

    /// Set the selected hotbar slot (0-8).
    pub fn set_selected_slot(&mut self, slot: usize) {
        if slot < HOTBAR_SIZE {
            self.selected = slot;
        }
    }

    /// Get the currently selected item.
    pub fn selected_item(&self) -> &ItemStack {
        &self.items[self.selected]
    }

    /// Set the currently selected item.
    pub fn set_selected_item(&mut self, item: ItemStack) {
        self.items[self.selected] = item;
    }

    /// Get item at slot index (0-35).
    pub fn get(&self, slot: usize) -> Option<&ItemStack> {
        self.items.get(slot)
    }

    /// Set item at slot index (0-35).
    pub fn set(&mut self, slot: usize, item: ItemStack) {
        if slot < INVENTORY_SIZE {
            self.items[slot] = item;
        }
    }

    /// Get armor slot (0=feet, 1=legs, 2=chest, 3=head).
    pub fn get_armor(&self, slot: usize) -> Option<&ItemStack> {
        self.armor.get(slot)
    }

    /// Set armor slot.
    pub fn set_armor(&mut self, slot: usize, item: ItemStack) {
        if slot < ARMOR_SLOTS {
            self.armor[slot] = item;
        }
    }

    /// Get offhand item.
    pub fn get_offhand(&self) -> &ItemStack {
        &self.offhand
    }

    /// Set offhand item.
    pub fn set_offhand(&mut self, item: ItemStack) {
        self.offhand = item;
    }

    /// Find the first empty slot. Returns None if inventory is full.
    pub fn find_empty_slot(&self) -> Option<usize> {
        self.items.iter().position(|s| s.is_empty())
    }

    /// Find a slot that can accept the given item (same item with space, or
    /// empty). Damaged items only fit empty slots (MC `findSlotForItem`);
    /// stackable items prefer the selected hotbar slot first.
    pub fn find_slot_for_item(&self, item: &ItemStack) -> Option<usize> {
        // Damaged items never stack — an empty slot only.
        if item.is_damaged() {
            return self.find_empty_slot();
        }

        // The selected hotbar slot takes priority (MC `Inventory.add`).
        let selected = &self.items[self.selected];
        if selected.can_merge(item) && selected.count < selected.max_stack_size() {
            return Some(self.selected);
        }

        // Then scan the main 36.
        for (i, slot) in self.items.iter().enumerate() {
            if slot.can_merge(item) && slot.count < slot.max_stack_size() {
                return Some(i);
            }
        }

        self.find_empty_slot()
    }

    /// Add an item to the inventory. Returns the remainder that didn't fit.
    ///
    /// Mirrors MC `Inventory.add` (Inventory.java:183-229): damaged items
    /// go straight to an empty slot; stackable items merge into the selected
    /// hotbar slot first, then the offhand, then the remaining 36 slots;
    /// leftovers fill empty slots.
    pub fn add_item(&mut self, mut item: ItemStack) -> ItemStack {
        if item.is_empty() {
            return ItemStack::empty();
        }

        // MC `Inventory.add`: damaged items never stack — pick the first
        // empty slot directly.
        if item.is_damaged() {
            for slot in &mut self.items {
                if slot.is_empty() {
                    *slot = item.clone();
                    return ItemStack::empty();
                }
            }
            return item;
        }

        // 1. Merge into the selected hotbar slot first, then the offhand
        //    (MC `Inventory.add` starts at the selected slot).
        let remainder = self.items[self.selected].merge(&item);
        item = remainder;
        if item.is_empty() {
            return ItemStack::empty();
        }
        let remainder = self.offhand.merge(&item);
        item = remainder;
        if item.is_empty() {
            return ItemStack::empty();
        }

        // 2. Merge with existing stacks across the main 36.
        for slot in &mut self.items {
            if slot.is_empty() {
                continue;
            }
            let remainder = slot.merge(&item);
            item = remainder;
            if item.is_empty() {
                return ItemStack::empty();
            }
        }

        // 3. Then fill empty slots.
        for slot in &mut self.items {
            if slot.is_empty() {
                *slot = item.clone();
                return ItemStack::empty();
            }
        }

        item
    }

    /// Remove up to `count` items of the given type from the inventory.
    /// Returns the number actually removed.
    pub fn remove_item(&mut self, item_id: &ItemId, count: i32) -> i32 {
        let mut remaining = count;

        for slot in &mut self.items {
            if remaining <= 0 {
                break;
            }

            if !slot.is_empty() && &slot.item == item_id {
                let to_take = remaining.min(slot.count);
                slot.count -= to_take;
                remaining -= to_take;

                if slot.count <= 0 {
                    *slot = ItemStack::empty();
                }
            }
        }

        count - remaining
    }

    /// Count total items of a given type in the inventory.
    pub fn count_item(&self, item_id: &ItemId) -> i32 {
        self.items
            .iter()
            .filter(|s| !s.is_empty() && &s.item == item_id)
            .map(|s| s.count)
            .sum()
    }

    /// Check if the inventory contains at least `count` of an item.
    pub fn has_item(&self, item_id: &ItemId, count: i32) -> bool {
        self.count_item(item_id) >= count
    }

    /// Clear all items from the inventory.
    pub fn clear(&mut self) {
        for slot in &mut self.items {
            *slot = ItemStack::empty();
        }
        for slot in &mut self.armor {
            *slot = ItemStack::empty();
        }
        self.offhand = ItemStack::empty();
    }

    /// Get all non-empty items as (slot_index, item) pairs.
    pub fn non_empty_items(&self) -> Vec<(usize, &ItemStack)> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_empty())
            .collect()
    }

    /// Iterate every stack mutably (main 36, armor, offhand).
    pub fn stacks_mut(&mut self) -> impl Iterator<Item = &mut ItemStack> {
        self.items
            .iter_mut()
            .chain(self.armor.iter_mut())
            .chain(std::iter::once(&mut self.offhand))
    }

    /// Save inventory to NBT-compatible format (slot, item_id, count).
    /// Legacy: item data (damage/components) is dropped — see `to_stack_list`.
    pub fn to_slot_list(&self) -> Vec<(i32, String, i32)> {
        self.to_stack_list()
            .into_iter()
            .map(|(slot, s)| (slot, s.item.0.clone(), s.count))
            .collect()
    }

    /// Save the inventory with full item data — MC `Inventory.save`
    /// equivalent: every stack keeps its damage and components. Slots match
    /// the NBT layout: 0-35 main, 36-39 armor, 40 offhand.
    pub fn to_stack_list(&self) -> Vec<(i32, ItemStack)> {
        let mut result = Vec::new();

        for (i, slot) in self.items.iter().enumerate() {
            if !slot.is_empty() {
                result.push((i as i32, slot.clone()));
            }
        }

        // Armor slots are 36-39 in MC's format.
        for (i, slot) in self.armor.iter().enumerate() {
            if !slot.is_empty() {
                result.push((36 + i as i32, slot.clone()));
            }
        }

        // Offhand is slot 40.
        if !self.offhand.is_empty() {
            result.push((40, self.offhand.clone()));
        }

        result
    }

    /// Load inventory from NBT-compatible format.
    pub fn from_slot_list(&mut self, slots: &[(i32, String, i32)]) {
        self.clear();

        for &(slot, ref item_id, count) in slots {
            let item = ItemStack::new(ItemId::new(item_id), count);

            if slot < 36 {
                self.items[slot as usize] = item;
            } else if slot >= 36 && slot < 40 {
                self.armor[(slot - 36) as usize] = item;
            } else if slot == 40 {
                self.offhand = item;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_inventory() {
        let inv = PlayerInventory::new();
        assert_eq!(inv.selected_slot(), 0);
        assert!(inv.selected_item().is_empty());
        assert_eq!(inv.find_empty_slot(), Some(0));
    }

    #[test]
    fn test_add_item_to_empty() {
        let mut inv = PlayerInventory::new();
        let item = ItemStack::new(ItemId::new("minecraft:stone"), 32);

        let remainder = inv.add_item(item);

        assert!(remainder.is_empty());
        assert_eq!(inv.get(0).unwrap().count, 32);
        assert_eq!(inv.get(0).unwrap().item, ItemId::new("minecraft:stone"));
    }

    #[test]
    fn test_add_item_merge() {
        let mut inv = PlayerInventory::new();
        inv.set(0, ItemStack::new(ItemId::new("minecraft:stone"), 32));

        let item = ItemStack::new(ItemId::new("minecraft:stone"), 48);
        let remainder = inv.add_item(item);

        // Selected slot (0) fills to 64 first, then the offhand takes the
        // remaining 16 (MC `Inventory.addResource`: selected → offhand →
        // main 36).
        assert_eq!(inv.get(0).unwrap().count, 64);
        assert_eq!(inv.get_offhand().count, 16);
        assert!(remainder.is_empty());
    }

    #[test]
    fn test_add_item_overflow() {
        let mut inv = PlayerInventory::new();
        // Fill all slots with stone (main 36 + offhand).
        for i in 0..INVENTORY_SIZE {
            inv.set(i, ItemStack::new(ItemId::new("minecraft:stone"), 64));
        }
        inv.set_offhand(ItemStack::new(ItemId::new("minecraft:stone"), 64));

        let item = ItemStack::new(ItemId::new("minecraft:stone"), 32);
        let remainder = inv.add_item(item);

        assert_eq!(remainder.count, 32);
    }

    #[test]
    fn test_remove_item() {
        let mut inv = PlayerInventory::new();
        inv.set(0, ItemStack::new(ItemId::new("minecraft:stone"), 32));
        inv.set(5, ItemStack::new(ItemId::new("minecraft:stone"), 32));

        let removed = inv.remove_item(&ItemId::new("minecraft:stone"), 48);

        assert_eq!(removed, 48);
        assert!(inv.get(0).unwrap().is_empty());
        assert_eq!(inv.get(5).unwrap().count, 16);
    }

    #[test]
    fn test_count_item() {
        let mut inv = PlayerInventory::new();
        inv.set(0, ItemStack::new(ItemId::new("minecraft:stone"), 32));
        inv.set(5, ItemStack::new(ItemId::new("minecraft:stone"), 32));
        inv.set(10, ItemStack::new(ItemId::new("minecraft:dirt"), 16));

        assert_eq!(inv.count_item(&ItemId::new("minecraft:stone")), 64);
        assert_eq!(inv.count_item(&ItemId::new("minecraft:dirt")), 16);
        assert_eq!(inv.count_item(&ItemId::new("minecraft:coal")), 0);
    }

    #[test]
    fn test_selected_slot() {
        let mut inv = PlayerInventory::new();
        inv.set_selected_slot(5);
        assert_eq!(inv.selected_slot(), 5);

        // Invalid slot should be ignored.
        inv.set_selected_slot(100);
        assert_eq!(inv.selected_slot(), 5);
    }

    #[test]
    fn test_armor_slots() {
        let mut inv = PlayerInventory::new();
        let helmet = ItemStack::new(ItemId::new("minecraft:iron_helmet"), 1);

        inv.set_armor(3, helmet);

        assert_eq!(inv.get_armor(3).unwrap().item, ItemId::new("minecraft:iron_helmet"));
        assert!(inv.get_armor(0).unwrap().is_empty());
    }

    #[test]
    fn test_slot_list_roundtrip() {
        let mut inv = PlayerInventory::new();
        inv.set(0, ItemStack::new(ItemId::new("minecraft:stone"), 32));
        inv.set(10, ItemStack::new(ItemId::new("minecraft:dirt"), 16));
        inv.set_armor(3, ItemStack::new(ItemId::new("minecraft:iron_helmet"), 1));
        inv.set_offhand(ItemStack::new(ItemId::new("minecraft:shield"), 1));

        let slots = inv.to_slot_list();

        let mut inv2 = PlayerInventory::new();
        inv2.from_slot_list(&slots);

        assert_eq!(inv2.get(0).unwrap().count, 32);
        assert_eq!(inv2.get(10).unwrap().count, 16);
        assert_eq!(inv2.get_armor(3).unwrap().item, ItemId::new("minecraft:iron_helmet"));
        assert_eq!(inv2.get_offhand().item, ItemId::new("minecraft:shield"));
    }
}
