//! Armor equip item behavior — MC 1.21.11 `Item.use` →
//! `Equippable.swapWithEquipmentSlot` (Item.java lines 212-215).
//!
//! In MC 1.21.11 there is no `ArmorItem` class anymore; armor is plain
//! `Item` + the `EQUIPPABLE` data component (`swappable` defaults to true).
//! Right-clicking a swappable equippable swaps it with the matching armor
//! slot. The slot swap itself needs the player inventory, which core cannot
//! see — the behavior emits [`ItemEvent::EquipArmor`] and the app layer
//! performs the MC swap semantics.

use crate::behavior::InteractionResult;
use crate::item::{ArmorSlot, ItemStack};
use crate::item_behavior::{ItemBehavior, ItemBehaviorRegistry, ItemEvent, UseCtx};

/// MC 1.21.11 armor materials (`Items.registerArmor` set).
const MATERIALS: &[&str] = &[
    "leather", "chainmail", "iron", "golden", "diamond", "netherite",
];

const SLOT_IDS: &[(&str, ArmorSlot)] = &[
    ("helmet", ArmorSlot::Helmet),
    ("chestplate", ArmorSlot::Chestplate),
    ("leggings", ArmorSlot::Leggings),
    ("boots", ArmorSlot::Boots),
];

/// Behavior for any item with a swappable `EQUIPPABLE` component.
pub struct EquipBehavior {
    pub slot: ArmorSlot,
    /// MC `Equippable.equipSound` (played by `LivingEntity.onEquipItem`).
    pub equip_sound: String,
}

impl ItemBehavior for EquipBehavior {
    fn use_item(&self, ctx: &mut UseCtx, _stack: &mut ItemStack) -> InteractionResult {
        ctx.events.push(ItemEvent::EquipArmor {
            slot: self.slot,
            equip_sound: self.equip_sound.clone(),
        });
        // MC `swapWithEquipmentSlot` returns SUCCESS (or FAIL when the same
        // item is already equipped — the app layer turns that case into a
        // no-op; core has no inventory access to detect it here).
        InteractionResult::Success
    }
}

/// Register all player-equippable items: 6 materials × 4 slots +
/// `turtle_helmet` + `elytra` (MC 1.21.11 `Equippable` set for players).
pub fn register(reg: &mut ItemBehaviorRegistry) {
    for mat in MATERIALS {
        let sound = format!("minecraft:item.armor.equip_{}", mat);
        for (slot_id, slot) in SLOT_IDS {
            let id = format!("minecraft:{}_{}", mat, slot_id);
            reg.register(
                &id,
                Box::new(EquipBehavior {
                    slot: *slot,
                    equip_sound: sound.clone(),
                }),
            );
        }
    }
    reg.register(
        "minecraft:turtle_helmet",
        Box::new(EquipBehavior {
            slot: ArmorSlot::Helmet,
            equip_sound: "minecraft:item.armor.equip_turtle".to_string(),
        }),
    );
    reg.register(
        "minecraft:elytra",
        Box::new(EquipBehavior {
            slot: ArmorSlot::Chestplate,
            equip_sound: "minecraft:item.armor.equip_elytra".to_string(),
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_behavior::{InteractionHand, PlayerCtx, UseCtx};
    use crate::tick::TickScheduler;
    use std::collections::HashMap as Map;

    use crate::behavior::BlockWorld;
    use crate::block::BlockState;
    use crate::tick::BlockPos;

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

    fn player() -> PlayerCtx {
        PlayerCtx {
            position: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            is_sneaking: false,
            is_creative: false,
            food_level: 20,
            peaceful: false,
        }
    }

    #[test]
    fn registers_all_26_player_equippables() {
        let mut reg = ItemBehaviorRegistry::new();
        register(&mut reg);
        let mut count = 0;
        for mat in MATERIALS {
            for (slot_id, _) in SLOT_IDS {
                let id = format!("minecraft:{}_{}", mat, slot_id);
                assert!(
                    reg.contains(&crate::item::ItemId::new(&id)),
                    "missing {}",
                    id
                );
                count += 1;
            }
        }
        assert!(reg.contains(&crate::item::ItemId::new("minecraft:turtle_helmet")));
        assert!(reg.contains(&crate::item::ItemId::new("minecraft:elytra")));
        assert_eq!(count, 24);
    }

    #[test]
    fn use_emits_equip_event_with_material_sound() {
        let behavior = EquipBehavior {
            slot: ArmorSlot::Chestplate,
            equip_sound: "minecraft:item.armor.equip_iron".to_string(),
        };
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(),
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        };
        let mut stack = ItemStack::new(crate::item::ItemId::new("minecraft:iron_chestplate"), 1);
        assert_eq!(behavior.use_item(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(ctx.events.len(), 1);
        assert_eq!(
            ctx.events[0],
            ItemEvent::EquipArmor {
                slot: ArmorSlot::Chestplate,
                equip_sound: "minecraft:item.armor.equip_iron".to_string(),
            }
        );
    }

    #[test]
    fn elytra_equips_to_chestplate_slot() {
        let mut reg = ItemBehaviorRegistry::new();
        register(&mut reg);
        let behavior = reg.get(&crate::item::ItemId::new("minecraft:elytra"));
        let mut world = TestWorld::default();
        let mut scheduler = TickScheduler::new();
        let mut rand = 0u32;
        let mut ctx = UseCtx {
            world: &mut world,
            scheduler: &mut scheduler,
            current_tick: 0,
            rand_value: &mut rand,
            player: player(),
            hand: InteractionHand::MainHand,
            events: Vec::new(),
        };
        let mut stack = ItemStack::new(crate::item::ItemId::new("minecraft:elytra"), 1);
        assert_eq!(behavior.use_item(&mut ctx, &mut stack), InteractionResult::Success);
        assert_eq!(
            ctx.events[0],
            ItemEvent::EquipArmor {
                slot: ArmorSlot::Chestplate,
                equip_sound: "minecraft:item.armor.equip_elytra".to_string(),
            }
        );
    }
}
