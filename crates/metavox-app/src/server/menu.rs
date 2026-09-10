//! Server-side container menus — mirrors MC's `AbstractContainerMenu`.
//!
//! The **server owns every open menu**: the slot contents, the cursor
//! (`carried`) stack and the `stateId`. Clients mirror the menu from the
//! snapshot and send click requests; the server applies them with the shared
//! [`crate::container::Container`] logic (a high-fidelity port of
//! `AbstractContainerMenu.doClick`) and writes the result back to the backing
//! store. This is the single authority for both the integrated (local) server
//! and the networked path — the client is only a predictor/mirror
//! (`MultiPlayerGameMode.handleInventoryMouseClick`).
//!
//! Modeled menus (those whose backing store lives on the server):
//! - the player inventory (`InventoryMenu`, container id 0)
//! - block containers (`ChestMenu` / `HopperMenu` / `DispenserMenu`)

use std::collections::HashMap;

use metavox_core::item::ItemStack;
use metavox_entity::PlayerInventory;

use crate::container::{
    block_container_slot_count, Container, PlayerContainer, QuickMoveRule, Slot,
};

/// Which menu this is (MC `MenuType`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuKind {
    /// Player inventory (`InventoryMenu`, container id 0).
    Inventory,
    /// Block container (`ChestMenu` / `HopperMenu` / `DispenserMenu`).
    BlockContainer(String),
}

impl MenuKind {
    /// The wire/snapshot name.
    pub fn name(&self) -> &str {
        match self {
            MenuKind::Inventory => "inventory",
            MenuKind::BlockContainer(kind) => kind,
        }
    }
}

/// An open server-side menu (MC `AbstractContainerMenu`).
pub struct ServerMenu {
    /// MC `containerId` (0 = player inventory).
    pub id: u8,
    pub kind: MenuKind,
    /// Backing block position for block containers.
    pub pos: Option<[i32; 3]>,
    pub container: Container,
    /// MC `stateId` — bumped on every change; echoed by the client on click.
    pub state_id: i32,
}

impl ServerMenu {
    /// Build the player inventory menu from the authoritative inventory
    /// (MC `InventoryMenu`).
    pub fn inventory(inv: &PlayerInventory) -> Self {
        let mut pc = PlayerContainer::new();
        pc.from_inventory(inv);
        ServerMenu {
            id: 0,
            kind: MenuKind::Inventory,
            pos: None,
            container: pc.container,
            state_id: 0,
        }
    }

    /// Build a block-container menu (chest/hopper/dispenser/dropper). The
    /// first `n` slots back `block_inventories[pos]`; the rest mirror the
    /// player inventory (MC `ChestMenu`).
    pub fn block_container(
        id: u8,
        kind: &str,
        pos: [i32; 3],
        block_slots: &[ItemStack],
        inv: &PlayerInventory,
    ) -> Self {
        let n = block_container_slot_count(kind);
        let mut slots: Vec<Slot> = Vec::with_capacity(n + 36);
        for i in 0..n {
            slots.push(Slot::new().with_stack(block_slots.get(i).cloned().unwrap_or_default()));
        }
        for i in 0..27 {
            slots.push(Slot::new().with_stack(inv.get(9 + i).cloned().unwrap_or_default()));
        }
        for i in 0..9 {
            slots.push(Slot::new().with_stack(inv.get(i).cloned().unwrap_or_default()));
        }
        let mut container = Container::new(slots);
        container.hotbar_start = Some(n + 27);
        container.quick_move_rule = QuickMoveRule::Chest { chest_size: n };
        ServerMenu {
            id,
            kind: MenuKind::BlockContainer(kind.to_string()),
            pos: Some(pos),
            container,
            state_id: 0,
        }
    }

    /// Write the menu back to the authoritative stores (MC `slotsChanged`).
    pub fn flush(
        &mut self,
        inv: &mut PlayerInventory,
        block_inventories: &mut HashMap<[i32; 3], Vec<ItemStack>>,
    ) {
        match &self.kind {
            MenuKind::Inventory => {
                let pc = PlayerContainer {
                    container: self.container.clone(),
                };
                pc.to_inventory(inv);
            }
            MenuKind::BlockContainer(kind) => {
                let n = block_container_slot_count(kind);
                let player_start = n;
                let hotbar_start = n + 27;
                for i in 0..27 {
                    inv.set(9 + i, self.container.slots[player_start + i].item.clone());
                }
                for i in 0..9 {
                    inv.set(i, self.container.slots[hotbar_start + i].item.clone());
                }
                if let Some(pos) = self.pos {
                    let slots: Vec<ItemStack> = self.container.slots[0..n]
                        .iter()
                        .map(|s| s.item.clone())
                        .collect();
                    block_inventories.insert(pos, slots);
                }
            }
        }
    }

    /// MC `AbstractContainerMenu.removed`: return the cursor stack (and the
    /// inventory menu's 2×2 craft grid) to the player inventory.
    pub fn close(&mut self, inv: &mut PlayerInventory) {
        if matches!(self.kind, MenuKind::Inventory) {
            for i in PlayerContainer::CRAFT_START..=PlayerContainer::CRAFT_END {
                let item = self.container.slots[i].item.clone();
                if !item.is_empty() {
                    inv.add_item(item);
                    self.container.slots[i].item = ItemStack::empty();
                }
            }
        }
        let carried = std::mem::take(&mut self.container.carried);
        if !carried.is_empty() {
            inv.add_item(carried);
        }
    }

    /// Whether `slot` is a valid index in this menu (MC `isValidSlotIndex`).
    pub fn is_valid_slot(&self, slot: i32) -> bool {
        slot >= 0 && (slot as usize) < self.container.slots.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_core::item::ItemId;

    #[test]
    fn inventory_menu_flush_and_close_write_back() {
        let mut inv = PlayerInventory::new();
        inv.set(0, ItemStack::new(ItemId::new("minecraft:stone"), 32));
        let mut menu = ServerMenu::inventory(&inv);
        // Menu slot 36 (hotbar 0) mirrors inventory slot 0.
        assert_eq!(
            menu.container.slots[PlayerContainer::HOTBAR_START].item.count,
            32
        );
        // Take the stack onto the cursor, then close: the server flushes the
        // player region and returns the cursor stack on top.
        menu.container.clicked(
            PlayerContainer::HOTBAR_START as i32,
            0,
            crate::container::ClickType::Pickup,
        );
        assert_eq!(menu.container.carried.count, 32);
        let mut blocks = HashMap::new();
        menu.flush(&mut inv, &mut blocks);
        menu.close(&mut inv);
        assert_eq!(inv.count_item(&ItemId::new("minecraft:stone")), 32);
    }

    #[test]
    fn block_container_flush_partitions_regions() {
        let inv = PlayerInventory::new();
        let block_slots = vec![ItemStack::new(ItemId::new("minecraft:dirt"), 5)];
        let mut menu = ServerMenu::block_container(1, "chest", [0, 0, 0], &block_slots, &inv);
        assert_eq!(menu.container.slots[0].item.count, 5);
        // Shift-click the chest slot → the player inventory region.
        menu.container.clicked(0, 0, crate::container::ClickType::QuickMove);
        assert!(menu.container.slots[0].item.is_empty());
        let mut inv2 = inv.clone();
        let mut blocks = HashMap::new();
        blocks.insert([0, 0, 0], block_slots.clone());
        menu.flush(&mut inv2, &mut blocks);
        assert_eq!(inv2.count_item(&ItemId::new("minecraft:dirt")), 5);
        assert!(blocks[&[0, 0, 0]][0].is_empty());
    }
}
