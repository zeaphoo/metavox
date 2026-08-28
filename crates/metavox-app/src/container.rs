//! Container system — mirrors MC's `AbstractContainerMenu` slot interaction logic.
//!
//! Handles left-click, right-click, shift-click, number keys, drop, and drag
//! operations exactly as the vanilla client does.

use metavox_core::item::ItemStack;

/// A single slot in a container.
#[derive(Debug, Clone)]
pub struct Slot {
    pub item: ItemStack,
    /// Whether this slot accepts items (output slots don't).
    pub may_place: bool,
    /// Maximum stack size override (e.g. 1 for armor).
    pub max_stack: i32,
}

impl Slot {
    pub fn new() -> Self {
        Slot {
            item: ItemStack::empty(),
            may_place: true,
            max_stack: 64,
        }
    }

    pub fn output() -> Self {
        Slot {
            item: ItemStack::empty(),
            may_place: false,
            max_stack: 64,
        }
    }

    pub fn with_max_stack(mut self, max: i32) -> Self {
        self.max_stack = max;
        self
    }

    /// Seed the slot with an initial item (used when opening a screen from
    /// block-entity / snapshot contents).
    pub fn with_stack(mut self, item: ItemStack) -> Self {
        self.item = item;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.item.is_empty()
    }

    pub fn max_stack_size(&self) -> i32 {
        if self.item.is_empty() {
            self.max_stack
        } else {
            self.item.max_stack_size().min(self.max_stack)
        }
    }

    pub fn may_accept(&self, item: &ItemStack) -> bool {
        self.may_place
            && (self.item.is_empty()
                || (self.item.item == item.item && self.item.count < self.max_stack_size()))
    }
}

impl Default for Slot {
    fn default() -> Self {
        Self::new()
    }
}

/// The item currently held on the cursor.
#[derive(Debug, Clone, Default)]
pub struct CarriedItem {
    pub item: ItemStack,
}

/// Click type — mirrors MC's `ClickType` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickType {
    /// Normal left/right click (PICKUP).
    Pickup,
    /// Shift-click (QUICK_MOVE).
    QuickMove,
    /// Number key 1-9 or offhand swap (SWAP).
    Swap,
    /// Middle-click in creative (CLONE).
    Clone,
    /// Q key drop (THROW).
    Throw,
    /// Drag operation (QUICK_CRAFT).
    QuickCraft,
    /// Double-click to collect (PICKUP_ALL).
    PickupAll,
}

/// Which mouse button triggered the click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickButton {
    Left,
    Right,
    Middle,
    /// For swap: the hotbar slot number (0-8) or 40 for offhand.
    Key(i32),
}

/// A container holds slots and manages interactions.
/// Mirrors MC's `AbstractContainerMenu`.
pub struct Container {
    pub slots: Vec<Slot>,
    pub carried: ItemStack,
    /// Slots involved in an active drag operation.
    drag_slots: Vec<usize>,
    /// Drag mode: 0=left (split evenly), 1=right (one per slot).
    drag_mode: u8,
    /// Whether a drag is in progress.
    dragging: bool,
    /// First slot of the player hotbar within this container (MC SWAP
    /// target range); `None` for containers without a hotbar.
    pub hotbar_start: Option<usize>,
}

impl Container {
    pub fn new(slots: Vec<Slot>) -> Self {
        Container {
            slots,
            carried: ItemStack::empty(),
            drag_slots: Vec::new(),
            drag_mode: 0,
            dragging: false,
            hotbar_start: None,
        }
    }

    /// Number of slots.
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Whether a QUICK_CRAFT drag is in progress (MC drag state).
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// Current QUICK_CRAFT distribution mode (0 = split evenly,
    /// 1 = one per slot) — MC `AbstractContainerMenu` drag modes.
    pub fn drag_mode(&self) -> u8 {
        self.drag_mode
    }

    /// MC `QUICK_CRAFT` button encoding: `mode*4 + stage`
    /// (0 begin, 1 add slot, 2 end — see `click_quick_craft`).
    pub fn quick_craft_button(mode: u8, stage: u8) -> i32 {
        (mode as i32) * 4 + stage as i32
    }

    /// Get slot item.
    pub fn get_slot(&self, index: usize) -> Option<&Slot> {
        self.slots.get(index)
    }

    /// Set slot item directly.
    pub fn set_slot(&mut self, index: usize, item: ItemStack) {
        if let Some(slot) = self.slots.get_mut(index) {
            slot.item = item;
        }
    }

    /// Handle a click on a slot. Returns true if the click was handled.
    ///
    /// Mirrors `AbstractContainerMenu.clicked(slotId, button, clickType, player)`.
    pub fn clicked(&mut self, slot_id: i32, button: i32, click_type: ClickType) {
        match click_type {
            ClickType::Pickup => self.click_pickup(slot_id, button),
            ClickType::QuickMove => self.click_quick_move(slot_id),
            ClickType::Swap => self.click_swap(slot_id, button),
            ClickType::Clone => self.click_clone(slot_id),
            ClickType::Throw => self.click_throw(slot_id, button),
            ClickType::QuickCraft => self.click_quick_craft(slot_id, button),
            ClickType::PickupAll => self.click_pickup_all(slot_id),
        }
    }

    /// PICKUP: left-click takes all, right-click takes half.
    /// If cursor has item, left-click places all, right-click places one.
    fn click_pickup(&mut self, slot_id: i32, button: i32) {
        if slot_id < 0 || slot_id as usize >= self.slots.len() {
            // Clicked outside slots — drop carried item
            if !self.carried.is_empty() {
                self.carried = ItemStack::empty();
            }
            return;
        }

        let idx = slot_id as usize;

        if self.carried.is_empty() {
            // Pick up from slot
            if self.slots[idx].is_empty() {
                return;
            }
            if button == 0 {
                // Left click: take entire stack
                self.carried = self.slots[idx].item.clone();
                self.slots[idx].item = ItemStack::empty();
            } else {
                // Right click: take half (round up)
                let count = (self.slots[idx].item.count + 1) / 2;
                self.carried = self.slots[idx].item.split(count);
            }
        } else {
            // Place into slot
            if !self.slots[idx].may_place {
                return;
            }

            if self.slots[idx].is_empty() {
                if button == 0 {
                    // Left click: place all
                    self.slots[idx].item = self.carried.clone();
                    self.carried = ItemStack::empty();
                } else {
                    // Right click: place one
                    self.slots[idx].item = ItemStack {
                        item: self.carried.item.clone(),
                        count: 1,
                        damage: self.carried.damage,
                        components: self.carried.components.clone(),
                    };
                    self.carried.count -= 1;
                    if self.carried.count <= 0 {
                        self.carried = ItemStack::empty();
                    }
                }
            } else if self.slots[idx].item.item == self.carried.item {
                // Same item — merge
                let max = self.slots[idx].max_stack_size();
                let space = max - self.slots[idx].item.count;
                if space <= 0 {
                    return;
                }

                if button == 0 {
                    // Left click: place as many as fit
                    let to_place = self.carried.count.min(space);
                    self.slots[idx].item.count += to_place;
                    self.carried.count -= to_place;
                    if self.carried.count <= 0 {
                        self.carried = ItemStack::empty();
                    }
                } else {
                    // Right click: place one
                    self.slots[idx].item.count += 1;
                    self.carried.count -= 1;
                    if self.carried.count <= 0 {
                        self.carried = ItemStack::empty();
                    }
                }
            } else {
                // Different item — swap
                let old = self.slots[idx].item.clone();
                self.slots[idx].item = self.carried.clone();
                self.carried = old;
            }
        }
    }

    /// QUICK_MOVE: shift-click moves the stack to the other section.
    /// Override `quick_move_stack` for custom container routing.
    fn click_quick_move(&mut self, slot_id: i32) {
        if slot_id < 0 || slot_id as usize >= self.slots.len() {
            return;
        }
        let idx = slot_id as usize;
        if self.slots[idx].is_empty() {
            return;
        }

        let item = self.slots[idx].item.clone();
        let moved = self.quick_move_stack(idx, &item);
        if moved > 0 {
            self.slots[idx].item.count -= moved;
            if self.slots[idx].item.count <= 0 {
                self.slots[idx].item = ItemStack::empty();
            }
        }
    }

    /// Move items from slot `from` into the appropriate target range.
    /// Default: try to move into any other slot that accepts the item.
    /// Containers override this for specific routing (e.g. player inv → container).
    pub fn quick_move_stack(&mut self, from: usize, item: &ItemStack) -> i32 {
        let mut remaining = item.count;

        // First pass: merge with existing stacks
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if i == from || remaining <= 0 {
                continue;
            }
            if !slot.may_place {
                continue;
            }
            if !slot.item.is_empty() && slot.item.item == item.item {
                let space = slot.max_stack_size() - slot.item.count;
                let to_move = remaining.min(space);
                if to_move > 0 {
                    slot.item.count += to_move;
                    remaining -= to_move;
                }
            }
        }

        // Second pass: fill empty slots
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if i == from || remaining <= 0 {
                continue;
            }
            if !slot.may_place {
                continue;
            }
            if slot.item.is_empty() {
                let to_move = remaining.min(slot.max_stack);
                slot.item = ItemStack {
                    item: item.item.clone(),
                    count: to_move,
                    damage: item.damage,
                    components: item.components.clone(),
                };
                remaining -= to_move;
            }
        }

        item.count - remaining
    }

    /// SWAP: number key / offhand key swaps the clicked slot's stack with
    /// hotbar slot `button` (0-8), or the offhand when `button == 40`
    /// (MC `AbstractContainerMenu.doClick` SWAP — `getSlot(button)` binds to
    /// the player inventory's matching slot). Here the swap happens between
    /// the clicked slot and the hotbar region (`button` is the hotbar index).
    fn click_swap(&mut self, slot_id: i32, button: i32) {
        if slot_id < 0 || slot_id as usize >= self.slots.len() {
            return;
        }
        let Some(hotbar) = self.hotbar_start else {
            return;
        };
        if button < 0 || button >= 9 {
            return;
        }
        let idx = slot_id as usize;
        let target = hotbar + button as usize;
        if target >= self.slots.len() {
            return;
        }
        let old = self.slots[target].item.clone();
        self.slots[target].item = self.slots[idx].item.clone();
        self.slots[idx].item = old;
    }

    /// CLONE: middle-click in creative gives a full stack of the item.
    fn click_clone(&mut self, slot_id: i32) {
        if slot_id < 0 || slot_id as usize >= self.slots.len() {
            return;
        }
        let idx = slot_id as usize;
        if !self.slots[idx].is_empty() {
            self.carried = ItemStack {
                item: self.slots[idx].item.item.clone(),
                count: self.slots[idx].max_stack_size(),
                damage: self.slots[idx].item.damage,
                components: self.slots[idx].item.components.clone(),
            };
        }
    }

    /// THROW: Q key drops one (button=0) or all (button=1).
    fn click_throw(&mut self, slot_id: i32, button: i32) {
        if slot_id < 0 || slot_id as usize >= self.slots.len() {
            return;
        }
        let idx = slot_id as usize;
        if self.slots[idx].is_empty() {
            return;
        }

        if button == 0 {
            // Drop one
            self.slots[idx].item.count -= 1;
            if self.slots[idx].item.count <= 0 {
                self.slots[idx].item = ItemStack::empty();
            }
        } else {
            // Drop entire stack
            self.slots[idx].item = ItemStack::empty();
        }
    }

    /// QUICK_CRAFT: drag to distribute items across slots.
    fn click_quick_craft(&mut self, slot_id: i32, button: i32) {
        // button encoding: mode*4 + stage
        // stage 0 = begin, 1 = add slot, 2 = end
        let stage = button & 3;
        let mode = (button >> 2) as u8;

        match stage {
            0 => {
                // Begin drag
                self.dragging = true;
                self.drag_mode = mode;
                self.drag_slots.clear();
            }
            1 => {
                // Add slot to drag
                if slot_id >= 0 && (slot_id as usize) < self.slots.len() {
                    let idx = slot_id as usize;
                    if !self.drag_slots.contains(&idx) && self.slots[idx].may_place {
                        if self.slots[idx].is_empty()
                            || self.slots[idx].item.item == self.carried.item
                        {
                            self.drag_slots.push(idx);
                        }
                    }
                }
            }
            2 => {
                // End drag — distribute
                self.dragging = false;
                if self.carried.is_empty() || self.drag_slots.is_empty() {
                    self.drag_slots.clear();
                    return;
                }

                if self.drag_mode == 0 {
                    // Left drag: split evenly
                    let per_slot = self.carried.count / self.drag_slots.len() as i32;
                    if per_slot > 0 {
                        for &idx in &self.drag_slots {
                            let slot = &mut self.slots[idx];
                            let space = slot.max_stack_size() - slot.item.count;
                            let to_place = per_slot.min(space);
                            if to_place > 0 {
                                if slot.item.is_empty() {
                                    slot.item = ItemStack {
                                        item: self.carried.item.clone(),
                                        count: to_place,
                                        damage: self.carried.damage,
                                        components: self.carried.components.clone(),
                                    };
                                } else {
                                    slot.item.count += to_place;
                                }
                                self.carried.count -= to_place;
                            }
                        }
                    }
                } else {
                    // Right drag: place one per slot
                    for &idx in &self.drag_slots {
                        if self.carried.count <= 0 {
                            break;
                        }
                        let slot = &mut self.slots[idx];
                        let space = slot.max_stack_size() - slot.item.count;
                        if space > 0 {
                            if slot.item.is_empty() {
                                slot.item = ItemStack {
                                    item: self.carried.item.clone(),
                                    count: 1,
                                    damage: self.carried.damage,
                                    components: self.carried.components.clone(),
                                };
                            } else {
                                slot.item.count += 1;
                            }
                            self.carried.count -= 1;
                        }
                    }
                }

                if self.carried.count <= 0 {
                    self.carried = ItemStack::empty();
                }
                self.drag_slots.clear();
            }
            _ => {}
        }
    }

    /// PICKUP_ALL: double-click collects all matching items into cursor.
    fn click_pickup_all(&mut self, slot_id: i32) {
        if slot_id < 0 || slot_id as usize >= self.slots.len() {
            return;
        }
        let idx = slot_id as usize;
        if self.carried.is_empty() || self.slots[idx].is_empty() {
            return;
        }

        let target_item = self.carried.item.clone();
        let max = self.carried.max_stack_size();

        for slot in &mut self.slots {
            if self.carried.count >= max {
                break;
            }
            if !slot.item.is_empty() && slot.item.item == target_item {
                let space = max - self.carried.count;
                let to_take = slot.item.count.min(space);
                self.carried.count += to_take;
                slot.item.count -= to_take;
                if slot.item.count <= 0 {
                    slot.item = ItemStack::empty();
                }
            }
        }
    }

    /// Called when the container is closed — returns carried items to inventory.
    pub fn on_close(&mut self) -> ItemStack {
        self.drag_slots.clear();
        self.dragging = false;
        std::mem::take(&mut self.carried)
    }
}

/// Player inventory container layout.
/// Mirrors MC's `InventoryMenu`:
/// - Slots 0-3: crafting 2x2
/// - Slot 4: crafting result
/// - Slots 5-8: armor (head, chest, legs, feet)
/// - Slots 9-35: main inventory
/// - Slots 36-44: hotbar
/// - Slot 45: offhand
pub struct PlayerContainer {
    pub container: Container,
}

impl PlayerContainer {
    pub const CRAFT_START: usize = 0;
    pub const CRAFT_END: usize = 3;
    pub const RESULT_SLOT: usize = 4;
    pub const ARMOR_START: usize = 5;
    pub const ARMOR_END: usize = 8;
    pub const INV_START: usize = 9;
    pub const INV_END: usize = 35;
    pub const HOTBAR_START: usize = 36;
    pub const HOTBAR_END: usize = 44;
    pub const OFFHAND_SLOT: usize = 45;

    pub fn new() -> Self {
        let mut slots = Vec::with_capacity(46);

        // Crafting 2x2 (slots 0-3)
        for _ in 0..4 {
            slots.push(Slot::new());
        }
        // Crafting result (slot 4)
        slots.push(Slot::output());
        // Armor (slots 5-8: head, chest, legs, feet)
        for _ in 0..4 {
            slots.push(Slot::new().with_max_stack(1));
        }
        // Main inventory (slots 9-35)
        for _ in 0..27 {
            slots.push(Slot::new());
        }
        // Hotbar (slots 36-44)
        for _ in 0..9 {
            slots.push(Slot::new());
        }
        // Offhand (slot 45)
        slots.push(Slot::new());

        let mut container = Container::new(slots);
        container.hotbar_start = Some(Self::HOTBAR_START);
        PlayerContainer { container }
    }

    /// Load from PlayerInventory into container slots.
    pub fn from_inventory(&mut self, inv: &metavox_entity::PlayerInventory) {
        // Main inventory (slots 9-35 map to inv slots 9-35)
        for i in 0..27 {
            let item = inv.get(9 + i).cloned().unwrap_or_default();
            self.container.slots[Self::INV_START + i].item = item;
        }
        // Hotbar (slots 36-44 map to inv slots 0-8)
        for i in 0..9 {
            let item = inv.get(i).cloned().unwrap_or_default();
            self.container.slots[Self::HOTBAR_START + i].item = item;
        }
        // Armor (slots 5-8 map to inv armor 3,2,1,0 — MC order: head,chest,legs,feet)
        for i in 0..4 {
            let item = inv.get_armor(3 - i).cloned().unwrap_or_default();
            self.container.slots[Self::ARMOR_START + i].item = item;
        }
        // Offhand
        self.container.slots[Self::OFFHAND_SLOT].item = inv.get_offhand().clone();
    }

    /// Creative-mode "give": place `item` into hotbar slot `idx` (0-8),
    /// returning the stack that was previously there (MC
    /// `InventoryMenu.setItem` + `CreativeModeInventoryScreen` click-to-give:
    /// clicking an item in the creative item list swaps it into the selected
    /// hotbar slot / cursor).
    pub fn place_in_hotbar(&mut self, idx: usize, item: ItemStack) -> ItemStack {
        let slot_idx = Self::HOTBAR_START + idx.min(8);
        let old = std::mem::replace(&mut self.container.slots[slot_idx].item, item);
        old
    }

    /// Write container slots back to PlayerInventory.
    pub fn to_inventory(&self, inv: &mut metavox_entity::PlayerInventory) {
        for i in 0..27 {
            let item = self.container.slots[Self::INV_START + i].item.clone();
            inv.set(9 + i, item);
        }
        for i in 0..9 {
            let item = self.container.slots[Self::HOTBAR_START + i].item.clone();
            inv.set(i, item);
        }
        for i in 0..4 {
            let item = self.container.slots[Self::ARMOR_START + i].item.clone();
            inv.set_armor(3 - i, item);
        }
        inv.set_offhand(self.container.slots[Self::OFFHAND_SLOT].item.clone());
    }
}

/// Chest container layout.
pub struct ChestContainer {
    pub container: Container,
    pub rows: usize,
}

impl ChestContainer {
    pub fn new(rows: usize) -> Self {
        let chest_size = rows * 9;
        let mut slots = Vec::with_capacity(chest_size + 36);

        // Chest slots
        for _ in 0..chest_size {
            slots.push(Slot::new());
        }
        // Player main inventory (27)
        for _ in 0..27 {
            slots.push(Slot::new());
        }
        // Player hotbar (9)
        for _ in 0..9 {
            slots.push(Slot::new());
        }

        let mut container = Container::new(slots);
        container.hotbar_start = Some(chest_size + 27);
        ChestContainer {
            container,
            rows,
        }
    }

    pub fn chest_size(&self) -> usize {
        self.rows * 9
    }

    pub fn player_inv_start(&self) -> usize {
        self.chest_size()
    }

    pub fn hotbar_start(&self) -> usize {
        self.chest_size() + 27
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_core::item::ItemId;

    fn stone(count: i32) -> ItemStack {
        ItemStack::new(ItemId::new("minecraft:stone"), count)
    }

    fn dirt(count: i32) -> ItemStack {
        ItemStack::new(ItemId::new("minecraft:dirt"), count)
    }

    #[test]
    fn test_left_click_pickup_all() {
        let mut c = Container::new(vec![Slot::new(), Slot::new()]);
        c.slots[0].item = stone(32);

        c.clicked(0, 0, ClickType::Pickup);
        assert!(c.slots[0].is_empty());
        assert_eq!(c.carried.count, 32);
    }

    #[test]
    fn test_right_click_pickup_half() {
        let mut c = Container::new(vec![Slot::new()]);
        c.slots[0].item = stone(32);

        c.clicked(0, 1, ClickType::Pickup);
        assert_eq!(c.slots[0].item.count, 16);
        assert_eq!(c.carried.count, 16);
    }

    #[test]
    fn test_left_click_place_all() {
        let mut c = Container::new(vec![Slot::new(), Slot::new()]);
        c.carried = stone(32);

        c.clicked(1, 0, ClickType::Pickup);
        assert!(c.carried.is_empty());
        assert_eq!(c.slots[1].item.count, 32);
    }

    #[test]
    fn test_right_click_place_one() {
        let mut c = Container::new(vec![Slot::new()]);
        c.carried = stone(32);

        c.clicked(0, 1, ClickType::Pickup);
        assert_eq!(c.carried.count, 31);
        assert_eq!(c.slots[0].item.count, 1);
    }

    #[test]
    fn test_swap_different_items() {
        let mut c = Container::new(vec![Slot::new()]);
        c.slots[0].item = dirt(10);
        c.carried = stone(32);

        c.clicked(0, 0, ClickType::Pickup);
        assert_eq!(c.slots[0].item.item, ItemId::new("minecraft:stone"));
        assert_eq!(c.slots[0].item.count, 32);
        assert_eq!(c.carried.item, ItemId::new("minecraft:dirt"));
        assert_eq!(c.carried.count, 10);
    }

    #[test]
    fn test_merge_same_item() {
        let mut c = Container::new(vec![Slot::new()]);
        c.slots[0].item = stone(32);
        c.carried = stone(48);

        c.clicked(0, 0, ClickType::Pickup);
        assert_eq!(c.slots[0].item.count, 64);
        assert_eq!(c.carried.count, 16);
    }

    #[test]
    fn test_quick_move() {
        let mut c = Container::new(vec![Slot::new(), Slot::new(), Slot::new()]);
        c.slots[0].item = stone(32);

        c.clicked(0, 0, ClickType::QuickMove);
        assert!(c.slots[0].is_empty());
        assert_eq!(c.slots[1].item.count, 32);
    }

    #[test]
    fn test_throw_one() {
        let mut c = Container::new(vec![Slot::new()]);
        c.slots[0].item = stone(32);

        c.clicked(0, 0, ClickType::Throw);
        assert_eq!(c.slots[0].item.count, 31);
    }

    #[test]
    fn test_throw_all() {
        let mut c = Container::new(vec![Slot::new()]);
        c.slots[0].item = stone(32);

        c.clicked(0, 1, ClickType::Throw);
        assert!(c.slots[0].is_empty());
    }

    #[test]
    fn test_clone() {
        let mut c = Container::new(vec![Slot::new()]);
        c.slots[0].item = stone(1);

        c.clicked(0, 2, ClickType::Clone);
        assert_eq!(c.carried.count, 64);
        assert_eq!(c.slots[0].item.count, 1);
    }

    #[test]
    fn test_output_slot_rejects_placement() {
        let mut c = Container::new(vec![Slot::output()]);
        c.carried = stone(32);

        c.clicked(0, 0, ClickType::Pickup);
        // Should not place into output slot
        assert_eq!(c.carried.count, 32);
        assert!(c.slots[0].is_empty());
    }

    #[test]
    fn test_click_swap_exchanges_with_hotbar() {
        // PlayerContainer layout: hotbar starts at slot 36.
        let mut c = PlayerContainer::new();
        c.container.slots[0].item = stone(32);
        c.container.slots[36].item = dirt(5);

        // Number key 1 → swap main slot 0 with hotbar slot 36.
        c.container.clicked(0, 0, ClickType::Swap);
        assert_eq!(c.container.slots[0].item.item, ItemId::new("minecraft:dirt"));
        assert_eq!(c.container.slots[0].item.count, 5);
        assert_eq!(c.container.slots[36].item.item, ItemId::new("minecraft:stone"));
        assert_eq!(c.container.slots[36].item.count, 32);
    }

    #[test]
    fn test_quick_craft_drag_distributes_evenly() {
        let mut c = Container::new(vec![Slot::new(), Slot::new(), Slot::new()]);
        c.carried = stone(12);

        // Begin left-drag (mode 0), add slots 1+2, end.
        c.clicked(0, Container::quick_craft_button(0, 0), ClickType::QuickCraft);
        c.clicked(1, Container::quick_craft_button(0, 1), ClickType::QuickCraft);
        c.clicked(2, Container::quick_craft_button(0, 1), ClickType::QuickCraft);
        c.clicked(2, Container::quick_craft_button(0, 2), ClickType::QuickCraft);

        assert_eq!(c.slots[1].item.count, 6);
        assert_eq!(c.slots[2].item.count, 6);
        assert!(c.carried.is_empty());
        assert!(!c.is_dragging());
    }

    #[test]
    fn test_quick_craft_right_drag_one_per_slot() {
        let mut c = Container::new(vec![Slot::new(), Slot::new(), Slot::new()]);
        c.carried = stone(12);

        c.clicked(0, Container::quick_craft_button(1, 0), ClickType::QuickCraft);
        c.clicked(1, Container::quick_craft_button(1, 1), ClickType::QuickCraft);
        c.clicked(2, Container::quick_craft_button(1, 1), ClickType::QuickCraft);
        c.clicked(2, Container::quick_craft_button(1, 2), ClickType::QuickCraft);

        // Right drag: one item per targeted slot.
        assert_eq!(c.slots[1].item.count, 1);
        assert_eq!(c.slots[2].item.count, 1);
        assert_eq!(c.carried.count, 10);
    }
}
