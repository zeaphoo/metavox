//! Player data save/load — mirrors MC's `PlayerDataStorage` + `Entity.saveWithoutId()`.
//!
//! Saves player data as gzip-compressed NBT in `playerdata/<UUID>.dat`.
//! Format matches Minecraft 1.21.11's player.dat structure.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::nbt::{self, NbtCompound, NbtTag};

/// Player data for save/load.
#[derive(Clone, Debug)]
pub struct PlayerData {
    /// Position (x, y, z).
    pub pos: (f64, f64, f64),
    /// Velocity (vx, vy, vz).
    pub motion: (f64, f64, f64),
    /// Rotation (yaw, pitch).
    pub rotation: (f32, f32),
    /// Fall distance.
    pub fall_distance: f64,
    /// Fire ticks remaining.
    pub fire: i16,
    /// Air supply.
    pub air: i16,
    /// On ground flag.
    pub on_ground: bool,
    /// Health.
    pub health: f32,
    /// Food level.
    pub food_level: i32,
    /// Food saturation level.
    pub food_saturation: f32,
    /// Food exhaustion level.
    pub food_exhaustion: f32,
    /// Food tick timer.
    pub food_tick_timer: i32,
    /// Experience progress (0.0 to 1.0).
    pub xp_p: f32,
    /// Experience level.
    pub xp_level: i32,
    /// Total experience.
    pub xp_total: i32,
    /// Selected hotbar slot (0-8).
    pub selected_slot: i32,
    /// Score.
    pub score: i32,
    /// The player inventory (MC `Inventory.save`/`load`): 36 main slots,
    /// 4 armor slots and the offhand, with full item data.
    pub inventory: metavox_entity::PlayerInventory,
    /// Player UUID (as 4 ints).
    pub uuid: [i32; 4],
}

impl Default for PlayerData {
    fn default() -> Self {
        Self {
            pos: (0.0, 64.0, 0.0),
            motion: (0.0, 0.0, 0.0),
            rotation: (0.0, 0.0),
            fall_distance: 0.0,
            fire: -20, // MC default: -20 means not on fire
            air: 300,  // MC default: 300 (15 seconds)
            on_ground: false,
            health: 20.0,
            food_level: 20,
            food_saturation: 5.0,
            food_exhaustion: 0.0,
            food_tick_timer: 0,
            xp_p: 0.0,
            xp_level: 0,
            xp_total: 0,
            selected_slot: 0,
            score: 0,
            inventory: metavox_entity::PlayerInventory::new(),
            uuid: [0, 0, 0, 0],
        }
    }
}

impl PlayerData {
    /// Convert to NBT compound (MC's `Entity.saveWithoutId()` + `Player.addAdditionalSaveData()`).
    pub fn to_nbt(&self) -> NbtCompound {
        let mut c = NbtCompound::new();

        // Entity base data.
        c.insert(
            "Pos".into(),
            NbtTag::List(vec![
                NbtTag::Double(self.pos.0),
                NbtTag::Double(self.pos.1),
                NbtTag::Double(self.pos.2),
            ]),
        );
        c.insert(
            "Motion".into(),
            NbtTag::List(vec![
                NbtTag::Double(self.motion.0),
                NbtTag::Double(self.motion.1),
                NbtTag::Double(self.motion.2),
            ]),
        );
        c.insert(
            "Rotation".into(),
            NbtTag::List(vec![
                NbtTag::Float(self.rotation.0),
                NbtTag::Float(self.rotation.1),
            ]),
        );
        c.insert("fall_distance".into(), NbtTag::Double(self.fall_distance));
        c.insert("Fire".into(), NbtTag::Short(self.fire));
        c.insert("Air".into(), NbtTag::Short(self.air));
        c.insert("OnGround".into(), NbtTag::Byte(if self.on_ground { 1 } else { 0 }));
        c.insert(
            "UUID".into(),
            NbtTag::IntArray(self.uuid.to_vec()),
        );

        // LivingEntity data.
        c.insert("Health".into(), NbtTag::Float(self.health));

        // Player data.
        c.insert("SelectedItemSlot".into(), NbtTag::Int(self.selected_slot));
        c.insert("XpP".into(), NbtTag::Float(self.xp_p));
        c.insert("XpLevel".into(), NbtTag::Int(self.xp_level));
        c.insert("XpTotal".into(), NbtTag::Int(self.xp_total));
        c.insert("Score".into(), NbtTag::Int(self.score));

        // MC `Inventory.save` (Inventory.java:412-435): the `Inventory` list
        // of `ItemStackWithSlot` entries (`{Slot, id, count, Damage}`).
        let mut items = Vec::new();
        for (slot, stack) in self.inventory.to_stack_list() {
            let mut e = NbtCompound::new();
            e.insert("Slot".into(), NbtTag::Byte(slot as i8));
            e.insert("id".into(), NbtTag::String(stack.item.0.clone()));
            e.insert("count".into(), NbtTag::Int(stack.count));
            if stack.damage != 0 {
                e.insert("Damage".into(), NbtTag::Int(stack.damage));
            }
            items.push(NbtTag::Compound(e));
        }
        c.insert("Inventory".into(), NbtTag::List(items));

        // Food data.
        c.insert("foodLevel".into(), NbtTag::Int(self.food_level));
        c.insert("foodSaturationLevel".into(), NbtTag::Float(self.food_saturation));
        c.insert("foodExhaustionLevel".into(), NbtTag::Float(self.food_exhaustion));
        c.insert("foodTickTimer".into(), NbtTag::Int(self.food_tick_timer));

        // Data version (MC 1.21.11 = 4080).
        c.insert("DataVersion".into(), NbtTag::Int(4080));

        c
    }

    /// Load from NBT compound.
    pub fn from_nbt(c: &NbtCompound) -> Option<Self> {
        let get_double_list = |key: &str| -> Option<(f64, f64, f64)> {
            match c.get(key)? {
                NbtTag::List(items) if items.len() >= 3 => {
                    let x = match &items[0] { NbtTag::Double(v) => *v, _ => return None };
                    let y = match &items[1] { NbtTag::Double(v) => *v, _ => return None };
                    let z = match &items[2] { NbtTag::Double(v) => *v, _ => return None };
                    Some((x, y, z))
                }
                _ => None,
            }
        };

        let get_float_list = |key: &str| -> Option<(f32, f32)> {
            match c.get(key)? {
                NbtTag::List(items) if items.len() >= 2 => {
                    let a = match &items[0] { NbtTag::Float(v) => *v, _ => return None };
                    let b = match &items[1] { NbtTag::Float(v) => *v, _ => return None };
                    Some((a, b))
                }
                _ => None,
            }
        };

        let pos = get_double_list("Pos")?;
        let motion = get_double_list("Motion").unwrap_or((0.0, 0.0, 0.0));
        let rotation = get_float_list("Rotation").unwrap_or((0.0, 0.0));

        let get_f64 = |key: &str, default: f64| -> f64 {
            match c.get(key) {
                Some(NbtTag::Double(v)) => *v,
                Some(NbtTag::Float(v)) => *v as f64,
                _ => default,
            }
        };

        let get_f32 = |key: &str, default: f32| -> f32 {
            match c.get(key) {
                Some(NbtTag::Float(v)) => *v,
                Some(NbtTag::Double(v)) => *v as f32,
                _ => default,
            }
        };

        let get_i32 = |key: &str, default: i32| -> i32 {
            match c.get(key) {
                Some(NbtTag::Int(v)) => *v,
                Some(NbtTag::Short(v)) => *v as i32,
                Some(NbtTag::Long(v)) => *v as i32,
                _ => default,
            }
        };

        let get_i16 = |key: &str, default: i16| -> i16 {
            match c.get(key) {
                Some(NbtTag::Short(v)) => *v,
                Some(NbtTag::Int(v)) => *v as i16,
                _ => default,
            }
        };

        let get_bool = |key: &str, default: bool| -> bool {
            match c.get(key) {
                Some(NbtTag::Byte(v)) => *v != 0,
                Some(NbtTag::Int(v)) => *v != 0,
                _ => default,
            }
        };

        let uuid = match c.get("UUID") {
            Some(NbtTag::IntArray(arr)) if arr.len() >= 4 => [arr[0], arr[1], arr[2], arr[3]],
            _ => [0, 0, 0, 0],
        };

        // MC `Inventory.load` (Inventory.java): rebuild from the `Inventory`
        // list; slots 0-35 main, 36-39 armor, 40 offhand.
        let mut inventory = metavox_entity::PlayerInventory::new();
        if let Some(NbtTag::List(items)) = c.get("Inventory") {
            for entry in items {
                let NbtTag::Compound(e) = entry else { continue };
                let slot = match e.get("Slot") {
                    Some(NbtTag::Byte(v)) => *v as i32,
                    Some(NbtTag::Int(v)) => *v,
                    _ => continue,
                };
                let id = match e.get("id") {
                    Some(NbtTag::String(s)) => s.clone(),
                    _ => continue,
                };
                let count = e.get("count").and_then(|t| t.as_int()).unwrap_or(1);
                let damage = e.get("Damage").and_then(|t| t.as_int()).unwrap_or(0);
                let mut stack = metavox_core::item::ItemStack::new(
                    metavox_core::item::ItemId::new(&id),
                    count,
                );
                stack.damage = damage;
                if slot < 36 {
                    inventory.set(slot as usize, stack);
                } else if (36..40).contains(&slot) {
                    inventory.set_armor((slot - 36) as usize, stack);
                } else if slot == 40 {
                    inventory.set_offhand(stack);
                }
            }
        }

        Some(PlayerData {
            pos,
            motion,
            rotation,
            fall_distance: get_f64("fall_distance", 0.0),
            fire: get_i16("Fire", -20),
            air: get_i16("Air", 300),
            on_ground: get_bool("OnGround", false),
            health: get_f32("Health", 20.0),
            food_level: get_i32("foodLevel", 20),
            food_saturation: get_f32("foodSaturationLevel", 5.0),
            food_exhaustion: get_f32("foodExhaustionLevel", 0.0),
            food_tick_timer: get_i32("foodTickTimer", 0),
            xp_p: get_f32("XpP", 0.0),
            xp_level: get_i32("XpLevel", 0),
            xp_total: get_i32("XpTotal", 0),
            selected_slot: get_i32("SelectedItemSlot", 0),
            score: get_i32("Score", 0),
            inventory,
            uuid,
        })
    }

    /// Format UUID as a string (MC format: 8-4-4-4-12 hex).
    pub fn uuid_string(&self) -> String {
        let bytes: Vec<u8> = self.uuid.iter()
            .flat_map(|v| v.to_be_bytes())
            .collect();
        format!(
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            bytes[0], bytes[1], bytes[2], bytes[3],
            bytes[4], bytes[5],
            bytes[6], bytes[7],
            bytes[8], bytes[9],
            bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
        )
    }
}

/// Player data storage — mirrors MC's `PlayerDataStorage`.
pub struct PlayerDataStorage {
    player_dir: PathBuf,
}

impl PlayerDataStorage {
    /// Create a new player data storage for the given world directory.
    pub fn new(world_dir: &Path) -> Self {
        let player_dir = world_dir.join("playerdata");
        std::fs::create_dir_all(&player_dir).ok();
        PlayerDataStorage { player_dir }
    }

    /// Save player data to disk.
    pub fn save(&self, data: &PlayerData) -> std::io::Result<()> {
        let uuid_str = data.uuid_string();
        let compound = data.to_nbt();
        let nbt_bytes = nbt::write_nbt_gzip("", &compound)?;

        // Write to temp file first, then rename (MC's safe replace pattern).
        let temp_path = self.player_dir.join(format!("{}-.dat", uuid_str));
        let final_path = self.player_dir.join(format!("{}.dat", uuid_str));
        let backup_path = self.player_dir.join(format!("{}.dat_old", uuid_str));

        std::fs::write(&temp_path, &nbt_bytes)?;

        // Backup existing file.
        if final_path.exists() {
            std::fs::rename(&final_path, &backup_path).ok();
        }

        // Atomic rename.
        std::fs::rename(&temp_path, &final_path)?;

        Ok(())
    }

    /// Load player data from disk.
    pub fn load(&self, uuid: &[i32; 4]) -> Option<PlayerData> {
        let uuid_str = format!(
            "{:08x}-{:04x}-{:04x}-{:04x}-{:04x}{:08x}",
            uuid[0] as u32,
            (uuid[1] >> 16) as u16,
            uuid[1] as u16,
            (uuid[2] >> 16) as u16,
            uuid[2] as u16,
            uuid[3] as u32
        );

        // Try .dat first, then .dat_old.
        for suffix in &[".dat", ".dat_old"] {
            let path = self.player_dir.join(format!("{}{}", uuid_str, suffix));
            if path.exists() {
                if let Ok(bytes) = std::fs::read(&path) {
                    if let Ok((_, compound)) = nbt::read_nbt_gzip(&bytes) {
                        if let Some(data) = PlayerData::from_nbt(&compound) {
                            return Some(data);
                        }
                    }
                }
            }
        }

        None
    }

    /// Check if player data exists.
    pub fn exists(&self, uuid: &[i32; 4]) -> bool {
        let uuid_str = format!(
            "{:08x}-{:04x}-{:04x}-{:04x}-{:04x}{:08x}",
            uuid[0] as u32,
            (uuid[1] >> 16) as u16,
            uuid[1] as u16,
            (uuid[2] >> 16) as u16,
            uuid[2] as u16,
            uuid[3] as u32
        );
        self.player_dir.join(format!("{}.dat", uuid_str)).exists()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_player_data_nbt_roundtrip() {
        let data = PlayerData {
            pos: (100.5, 64.0, -200.25),
            motion: (0.1, -0.08, 0.0),
            rotation: (90.0, 45.0),
            fall_distance: 3.5,
            fire: -20,
            air: 300,
            on_ground: true,
            health: 18.5,
            food_level: 18,
            food_saturation: 4.5,
            food_exhaustion: 0.1,
            food_tick_timer: 10,
            xp_p: 0.75,
            xp_level: 5,
            xp_total: 100,
            selected_slot: 3,
            score: 42,
            inventory: {
                let mut inv = metavox_entity::PlayerInventory::new();
                inv.set(0, metavox_core::item::ItemStack::new(
                    metavox_core::item::ItemId::new("minecraft:stone"), 32));
                let mut sword = metavox_core::item::ItemStack::new(
                    metavox_core::item::ItemId::new("minecraft:iron_sword"), 1);
                sword.damage = 17;
                inv.set_armor(3, sword);
                inv.set_offhand(metavox_core::item::ItemStack::new(
                    metavox_core::item::ItemId::new("minecraft:shield"), 1));
                inv
            },
            uuid: [0x12345678, 0x9ABCDEF0u32 as i32, 0x11223344, 0x55667788],
        };

        let compound = data.to_nbt();
        let loaded = PlayerData::from_nbt(&compound).expect("should load");

        assert!((loaded.pos.0 - data.pos.0).abs() < 1e-6);
        assert!((loaded.pos.1 - data.pos.1).abs() < 1e-6);
        assert!((loaded.pos.2 - data.pos.2).abs() < 1e-6);
        assert!((loaded.motion.0 - data.motion.0).abs() < 1e-6);
        assert!((loaded.rotation.0 - data.rotation.0).abs() < 1e-6);
        assert!((loaded.rotation.1 - data.rotation.1).abs() < 1e-6);
        assert_eq!(loaded.on_ground, data.on_ground);
        assert!((loaded.health - data.health).abs() < 1e-6);
        assert_eq!(loaded.food_level, data.food_level);
        assert_eq!(loaded.xp_level, data.xp_level);
        assert_eq!(loaded.selected_slot, data.selected_slot);
        assert_eq!(loaded.uuid, data.uuid);
        // MC `Inventory.save`/`load`: slots, counts and damage round-trip.
        assert_eq!(loaded.inventory.get(0).unwrap().count, 32);
        assert_eq!(
            loaded.inventory.get_armor(3).unwrap().item,
            metavox_core::item::ItemId::new("minecraft:iron_sword")
        );
        assert_eq!(loaded.inventory.get_armor(3).unwrap().damage, 17);
        assert_eq!(
            loaded.inventory.get_offhand().item,
            metavox_core::item::ItemId::new("minecraft:shield")
        );
    }

    #[test]
    fn test_uuid_string() {
        let data = PlayerData {
            uuid: [0x12345678, 0x9ABCDEF0u32 as i32, 0x11223344, 0x55667788],
            ..Default::default()
        };
        let uuid_str = data.uuid_string();
        assert_eq!(uuid_str, "12345678-9abc-def0-1122-334455667788");
    }

    #[test]
    fn test_default_player_data() {
        let data = PlayerData::default();
        assert_eq!(data.health, 20.0);
        assert_eq!(data.food_level, 20);
        assert_eq!(data.air, 300);
        assert_eq!(data.fire, -20);
        assert!(!data.on_ground);
    }

    #[test]
    fn test_nbt_gzip_roundtrip() {
        let data = PlayerData::default();
        let compound = data.to_nbt();
        let nbt_bytes = nbt::write_nbt_gzip("", &compound).unwrap();
        let (_, read_back) = nbt::read_nbt_gzip(&nbt_bytes).unwrap();
        let loaded = PlayerData::from_nbt(&read_back).expect("should load");
        assert_eq!(loaded.health, 20.0);
        assert_eq!(loaded.pos.1, 64.0);
    }
}
