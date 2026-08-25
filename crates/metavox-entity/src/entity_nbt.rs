//! Entity save/load serialization — MC 1.21.11 `Entity#saveWithoutId`/`load`,
//! `LivingEntity#addAdditionalSaveData`/`readAdditionalSaveData` and
//! `Mob#addAdditionalSaveData`/`readAdditionalSaveData`, transcribed from the
//! decompiled client.
//!
//! metavox has no NBT layer, so the payload is modelled as a serde struct
//! ([`EntitySaveData`]) whose field names are the exact 1.21.11 tag names
//! (including the snake_case migrations introduced that release:
//! `fall_distance`, `active_effects`, `drop_chances`, `sleeping_pos`,
//! `last_hurt_by_player`, ...). A future NBT/codec backend can map these
//! 1:1. The two ECS bridge functions mirror the MC methods:
//!
//! - [`EntitySaveData::from_components`] — `Entity#saveWithoutId` +
//!   `LivingEntity#addAdditionalSaveData` + `Mob#addAdditionalSaveData`.
//! - [`EntitySaveData::apply_to`] — `Entity#load` +
//!   `LivingEntity#readAdditionalSaveData` + `Mob#readAdditionalSaveData`,
//!   including the exact `Entity#load` clamps and finiteness validation.
//!
//! ## Fields with no ECS home
//!
//! A handful of saved values have no metavox component yet (rotation, UUID,
//! `Invulnerable`, `Tags`, `HasVisualFire`, `HurtByTimestamp`, the mob
//! hand/AI/loot/leash/home flags). These are supplied to [`from_components`]
//! and returned by it via [`ExtraEntityFields`], but [`apply_to`] cannot
//! restore them to the world — it only writes components that exist. They
//! round-trip through the [`EntitySaveData`] value itself.
//!
//! ## Opaque / simplified payloads
//!
//! - **Item components**: hand+armor items are carried as
//!   [`metavox_core::item::ItemStack`]; their data components ride along in
//!   `DataComponentMap` as an opaque placeholder rather than a full MC
//!   `DataComponent` codec transcription.
//! - **Leash**: MC stores `Codec.xor(UUIDUtil.CODEC, BlockPos.CODEC)` under
//!   `"leash"` ([`LeashSaveData`] captures both arms).
//! - **Passengers**: MC nests full passenger entities under `"Passengers"`;
//!   here we store packed entity ids (`EntityRef`) to match the ECS
//!   [`crate::Passengers`]/[`crate::VehicleRef`] components.
//! - **Skipped** (no metavox equivalent yet): `attributes`, `Brain`,
//!   `last_hurt_by_player`/`last_hurt_by_mob`, `locator_bar_icon`,
//!   `CustomData` (`"data"`).

use serde::{Deserialize, Serialize};

use crate::{
    ActiveEffects, Air, DespawnState, DropChances, EffectInstance, EffectType, Entity,
    EntityFlags, Equipment, EquipmentSlot, FallDistance, Health, OnFire, OnGround, Passengers,
    Pose, Position, SharedData, VehicleRef, Velocity, World, EntityRef, MAX_AIR_SUPPLY,
};
use metavox_core::item::ItemStack;

// ---------------------------------------------------------------------------
// Entity#load clamps / validation constants
// ---------------------------------------------------------------------------

/// MC `Entity#load` — horizontal position clamp (`Mth.clamp(x, ±3.0000512E7)`).
pub const ENTITY_POS_LIMIT: f64 = 3.0000512E7;
/// MC `Entity#load` — vertical position clamp (`Mth.clamp(y, ±2.0E7)`).
pub const ENTITY_HEIGHT_LIMIT: f64 = 2.0E7;
/// MC `Entity#load` — a motion component with `|v| > 10` is zeroed.
pub const MAX_MOTION_COMPONENT: f64 = 10.0;

fn clamp_motion_component(v: f64) -> f64 {
    if v.abs() > MAX_MOTION_COMPONENT {
        0.0
    } else {
        v
    }
}

// ---------------------------------------------------------------------------
// SavedMobEffectInstance — MC `MobEffectInstance` codec
// ---------------------------------------------------------------------------

fn default_true() -> bool {
    true
}

/// Recursive half of the effect codec — MC `MobEffectInstance.Details`
/// (`amplifier` unsigned-byte default 0, `duration` default 0, `ambient`
/// default false, `show_particles` default true, `show_icon` defaulting to
/// `show_particles`, optional nested `hidden_effect`). Carries no effect id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedEffectDetails {
    #[serde(default)]
    pub amplifier: u8,
    #[serde(default)]
    pub duration: i32,
    #[serde(default)]
    pub ambient: bool,
    #[serde(default = "default_true")]
    pub show_particles: bool,
    #[serde(default = "default_true")]
    pub show_icon: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_effect: Option<Box<SavedEffectDetails>>,
}

impl SavedEffectDetails {
    fn from_effect(eff: &EffectInstance) -> Self {
        SavedEffectDetails {
            amplifier: eff.amplifier.clamp(0, crate::MAX_AMPLIFIER) as u8,
            duration: eff.duration,
            ambient: eff.ambient,
            show_particles: eff.visible,
            show_icon: eff.show_icon,
            hidden_effect: eff
                .hidden_effect
                .as_ref()
                .map(|h| Box::new(SavedEffectDetails::from_effect(h))),
        }
    }

    /// MC reconstructs the hidden chain with the parent's effect holder.
    fn to_effect(&self, effect: EffectType) -> EffectInstance {
        let mut inst = EffectInstance {
            effect,
            duration: self.duration,
            amplifier: self.amplifier as i32,
            ambient: self.ambient,
            visible: self.show_particles,
            show_icon: self.show_icon,
            hidden_effect: self
                .hidden_effect
                .as_ref()
                .map(|h| Box::new(h.to_effect(effect))),
            blend_factor: 0.0,
            blend_factor_prev: 0.0,
        };
        inst.set_immediate_blend();
        inst
    }
}

/// One entry of MC's `"active_effects"` list — `MobEffectInstance.CODEC`
/// (`id` + flattened [`SavedEffectDetails`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedMobEffectInstance {
    /// Registry name (MC `MobEffect.CODEC`), e.g. `"minecraft:speed"`.
    pub id: String,
    #[serde(default)]
    pub amplifier: u8,
    #[serde(default)]
    pub duration: i32,
    #[serde(default)]
    pub ambient: bool,
    #[serde(default = "default_true")]
    pub show_particles: bool,
    #[serde(default = "default_true")]
    pub show_icon: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_effect: Option<Box<SavedEffectDetails>>,
}

impl SavedMobEffectInstance {
    /// MC `MobEffectInstance` → codec record.
    pub fn from_effect(eff: &EffectInstance) -> Self {
        SavedMobEffectInstance {
            id: eff.effect.id().to_string(),
            amplifier: eff.amplifier.clamp(0, crate::MAX_AMPLIFIER) as u8,
            duration: eff.duration,
            ambient: eff.ambient,
            show_particles: eff.visible,
            show_icon: eff.show_icon,
            hidden_effect: eff
                .hidden_effect
                .as_ref()
                .map(|h| Box::new(SavedEffectDetails::from_effect(h))),
        }
    }

    /// Codec record → [`EffectInstance`]. `None` if the effect id is unknown
    /// (MC's codec would reject the whole compound).
    pub fn to_effect(&self) -> Option<EffectInstance> {
        let effect = EffectType::from_id(&self.id)?;
        let mut inst = EffectInstance {
            effect,
            duration: self.duration,
            amplifier: self.amplifier as i32,
            ambient: self.ambient,
            visible: self.show_particles,
            show_icon: self.show_icon,
            hidden_effect: self
                .hidden_effect
                .as_ref()
                .map(|h| Box::new(h.to_effect(effect))),
            blend_factor: 0.0,
            blend_factor_prev: 0.0,
        };
        inst.set_immediate_blend();
        Some(inst)
    }
}

// ---------------------------------------------------------------------------
// Leash + home — MC `Leashable.LeashData` / `Mob` home
// ---------------------------------------------------------------------------

/// MC `Leashable.LeashData.CODEC` = `Codec.xor(UUIDUtil.CODEC, BlockPos.CODEC)`
/// stored under `"leash"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeashSaveData {
    /// Leashed to an entity (UUID).
    Uuid([i32; 4]),
    /// Leashed to a fence/block position.
    BlockPos([i32; 3]),
}

/// MC `Mob` home area (`home_radius` + `home_pos`), written only when
/// `hasHome()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeData {
    pub radius: i32,
    pub pos: [i32; 3],
}

// ---------------------------------------------------------------------------
// ExtraEntityFields — saved values with no ECS component home
// ---------------------------------------------------------------------------

fn is_false(b: &bool) -> bool {
    !*b
}

/// Saved values that metavox does not (yet) store as components. Passed into
/// [`EntitySaveData::from_components`] and carried back out on the returned
/// struct; [`EntitySaveData::apply_to`] cannot restore them to the world.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExtraEntityFields {
    /// MC `Rotation` (`yRot`, `xRot`) — no rotation component exists yet.
    pub rotation: [f32; 2],
    /// MC `UUID` (`UUIDUtil.CODEC` int-array form).
    pub uuid: [i32; 4],
    /// MC `Invulnerable`.
    pub invulnerable: bool,
    /// MC `HasVisualFire`.
    pub has_visual_fire: bool,
    /// MC `Tags`.
    pub tags: Vec<String>,
    /// MC `HurtByTimestamp` (`lastHurtByMobTimestamp`).
    pub hurt_by_timestamp: i32,
    /// MC `CanPickUpLoot`.
    pub can_pick_up_loot: bool,
    /// MC `LeftHanded`.
    pub left_handed: bool,
    /// MC `NoAI`.
    pub no_ai: bool,
    /// MC `"leash"` (`Leashable.LeashData`).
    pub leash: Option<LeashSaveData>,
    /// MC `home_radius` + `home_pos`.
    pub home: Option<HomeData>,
    /// MC `DeathLootTable` (resource-key string).
    pub death_loot_table: Option<String>,
    /// MC `DeathLootTableSeed`.
    pub death_loot_table_seed: i64,
}

// ---------------------------------------------------------------------------
// EntitySaveData — the full save payload
// ---------------------------------------------------------------------------

fn drop_chances_is_default(d: &DropChances) -> bool {
    *d == DropChances::default()
}

/// The transcribed entity save payload. Field names (via `serde(rename)`) are
/// the exact MC 1.21.11 tag names. See module docs for the mapping to
/// `Entity#saveWithoutId` / `LivingEntity#addAdditionalSaveData` /
/// `Mob#addAdditionalSaveData`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntitySaveData {
    // ── Entity#saveWithoutId ────────────────────────────────────────────
    #[serde(rename = "Pos")]
    pub pos: [f64; 3],
    #[serde(rename = "Motion")]
    pub motion: [f64; 3],
    #[serde(rename = "Rotation")]
    pub rotation: [f32; 2],
    #[serde(rename = "fall_distance")]
    pub fall_distance: f32,
    #[serde(rename = "Fire")]
    pub fire: i16,
    #[serde(rename = "Air")]
    pub air: i16,
    #[serde(rename = "OnGround")]
    pub on_ground: bool,
    #[serde(rename = "Invulnerable")]
    pub invulnerable: bool,
    #[serde(rename = "PortalCooldown")]
    pub portal_cooldown: i32,
    #[serde(rename = "UUID", default)]
    pub uuid: [i32; 4],
    #[serde(rename = "CustomName", default, skip_serializing_if = "Option::is_none")]
    pub custom_name: Option<String>,
    #[serde(rename = "CustomNameVisible", default, skip_serializing_if = "is_false")]
    pub custom_name_visible: bool,
    #[serde(rename = "Silent", default, skip_serializing_if = "is_false")]
    pub silent: bool,
    #[serde(rename = "NoGravity", default, skip_serializing_if = "is_false")]
    pub no_gravity: bool,
    #[serde(rename = "Glowing", default, skip_serializing_if = "is_false")]
    pub glowing: bool,
    #[serde(rename = "TicksFrozen", default, skip_serializing_if = "i32_is_zero")]
    pub ticks_frozen: i32,
    #[serde(rename = "HasVisualFire", default, skip_serializing_if = "is_false")]
    pub has_visual_fire: bool,
    #[serde(rename = "Tags", default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,

    // ── LivingEntity#addAdditionalSaveData ──────────────────────────────
    #[serde(rename = "Health")]
    pub health: f32,
    #[serde(rename = "HurtTime")]
    pub hurt_time: i16,
    #[serde(rename = "HurtByTimestamp", default)]
    pub hurt_by_timestamp: i32,
    #[serde(rename = "DeathTime")]
    pub death_time: i16,
    #[serde(rename = "AbsorptionAmount")]
    pub absorption_amount: f32,
    #[serde(rename = "active_effects", default, skip_serializing_if = "Vec::is_empty")]
    pub active_effects: Vec<SavedMobEffectInstance>,
    #[serde(rename = "FallFlying")]
    pub fall_flying: bool,
    #[serde(rename = "sleeping_pos", default, skip_serializing_if = "Option::is_none")]
    pub sleeping_pos: Option<[i32; 3]>,
    /// MC `"equipment"` (`EntityEquipment.CODEC` — slot→item map, empty
    /// stacks omitted), flattened in `EquipmentSlot.values()` order.
    #[serde(rename = "equipment", default, skip_serializing_if = "Vec::is_empty")]
    pub equipment: Vec<(String, ItemStack)>,

    // ── Mob#addAdditionalSaveData ───────────────────────────────────────
    #[serde(rename = "CanPickUpLoot")]
    pub can_pick_up_loot: bool,
    #[serde(rename = "PersistenceRequired")]
    pub persistence_required: bool,
    #[serde(
        rename = "drop_chances",
        default,
        skip_serializing_if = "drop_chances_is_default"
    )]
    pub drop_chances: DropChances,
    #[serde(rename = "leash", default, skip_serializing_if = "Option::is_none")]
    pub leash: Option<LeashSaveData>,
    #[serde(rename = "home_radius", default = "default_home_radius")]
    pub home_radius: i32,
    #[serde(rename = "home_pos", default, skip_serializing_if = "Option::is_none")]
    pub home_pos: Option<[i32; 3]>,
    #[serde(rename = "LeftHanded", default, skip_serializing_if = "is_false")]
    pub left_handed: bool,
    #[serde(rename = "DeathLootTable", default, skip_serializing_if = "Option::is_none")]
    pub death_loot_table: Option<String>,
    #[serde(rename = "DeathLootTableSeed", default, skip_serializing_if = "i64_is_zero")]
    pub death_loot_table_seed: i64,
    #[serde(rename = "NoAI", default, skip_serializing_if = "is_false")]
    pub no_ai: bool,

    // ── Riding graph (ids, not nested entities — see module docs) ───────
    #[serde(rename = "Passengers", default, skip_serializing_if = "Vec::is_empty")]
    pub passengers: Vec<EntityRef>,
    #[serde(rename = "Vehicle", default, skip_serializing_if = "Option::is_none")]
    pub vehicle: Option<EntityRef>,
}

fn i32_is_zero(v: &i32) -> bool {
    *v == 0
}
fn i64_is_zero(v: &i64) -> bool {
    *v == 0
}
fn default_home_radius() -> i32 {
    -1
}

impl EntitySaveData {
    /// MC `Entity#saveWithoutId` + `LivingEntity#addAdditionalSaveData` +
    /// `Mob#addAdditionalSaveData`, reading the ECS components for `entity`.
    /// Fields with no component home come from `extra`.
    pub fn from_components(world: &World, entity: Entity, extra: &ExtraEntityFields) -> Self {
        let shared = world.get::<SharedData>(entity);
        let health = world.get::<Health>(entity);

        // MC writes vehicle x/z + own y while riding (`saveWithoutId`).
        let own_pos = world
            .get::<Position>(entity)
            .copied()
            .unwrap_or(Position::new(0.0, 0.0, 0.0));
        let pos = match world.get::<VehicleRef>(entity).and_then(|v| v.vehicle) {
            Some(vref) => match world.get::<Position>(Entity::from_raw(vref)) {
                Some(vpos) => [vpos.x, own_pos.y, vpos.z],
                None => [own_pos.x, own_pos.y, own_pos.z],
            },
            None => [own_pos.x, own_pos.y, own_pos.z],
        };

        let motion = world
            .get::<Velocity>(entity)
            .map(|v| [v.x, v.y, v.z])
            .unwrap_or([0.0; 3]);

        let flags = shared.map(|s| s.flags).unwrap_or(EntityFlags(0));

        // Air: prefer the synched value, fall back to the Air component.
        let air = shared
            .map(|s| s.air_supply)
            .or_else(|| world.get::<Air>(entity).map(|a| a.0))
            .unwrap_or(MAX_AIR_SUPPLY);

        let (health_val, hurt_time, death_time, absorption) = match health {
            Some(h) => (h.current, h.hurt_time, h.death_time, h.absorption),
            None => (shared.map(|s| s.health).unwrap_or(1.0), 0, 0, 0.0),
        };

        let active_effects = world
            .get::<ActiveEffects>(entity)
            .map(|ae| ae.effects.iter().map(SavedMobEffectInstance::from_effect).collect())
            .unwrap_or_default();

        // MC `EntityEquipment.CODEC` omits empty stacks, slot order.
        let equipment = world
            .get::<Equipment>(entity)
            .map(|eq| {
                EquipmentSlot::VALUES
                    .iter()
                    .copied()
                    .filter_map(|slot| {
                        let stack = eq.get_item_by_slot(slot);
                        (!stack.is_empty()).then(|| (slot.name().to_string(), stack))
                    })
                    .collect()
            })
            .unwrap_or_default();

        let drop_chances = world
            .get::<DropChances>(entity)
            .cloned()
            .unwrap_or_default();

        let persistence_required = world
            .get::<DespawnState>(entity)
            .map(|d| d.persistence_required)
            .unwrap_or(false);

        let passengers = world
            .get::<Passengers>(entity)
            .map(|p| p.list.clone())
            .unwrap_or_default();

        let vehicle = world
            .get::<VehicleRef>(entity)
            .and_then(|v| v.vehicle);

        let (home_radius, home_pos) = match extra.home {
            Some(h) => (h.radius, Some(h.pos)),
            None => (-1, None),
        };

        EntitySaveData {
            pos,
            motion,
            rotation: extra.rotation,
            fall_distance: world.get::<FallDistance>(entity).map(|f| f.0).unwrap_or(0.0),
            fire: world.get::<OnFire>(entity).map(|f| f.0).unwrap_or(0) as i16,
            air: air as i16,
            on_ground: world.get::<OnGround>(entity).map(|g| g.0).unwrap_or(false),
            invulnerable: extra.invulnerable,
            portal_cooldown: shared.map(|s| s.portal_cooldown).unwrap_or(0),
            uuid: extra.uuid,
            custom_name: shared.and_then(|s| s.custom_name.clone()),
            custom_name_visible: shared.map(|s| s.custom_name_visible).unwrap_or(false),
            silent: shared.map(|s| s.silent).unwrap_or(false),
            no_gravity: shared.map(|s| s.no_gravity).unwrap_or(false),
            glowing: flags.is_glowing(),
            ticks_frozen: shared.map(|s| s.ticks_frozen).unwrap_or(0),
            has_visual_fire: extra.has_visual_fire,
            tags: extra.tags.clone(),
            health: health_val,
            hurt_time: hurt_time as i16,
            hurt_by_timestamp: extra.hurt_by_timestamp,
            death_time: death_time as i16,
            absorption_amount: absorption,
            active_effects,
            fall_flying: flags.is_fall_flying(),
            sleeping_pos: shared.and_then(|s| s.sleeping_pos),
            equipment,
            can_pick_up_loot: extra.can_pick_up_loot,
            persistence_required,
            drop_chances,
            leash: extra.leash,
            home_radius,
            home_pos,
            left_handed: extra.left_handed,
            death_loot_table: extra.death_loot_table.clone(),
            death_loot_table_seed: extra.death_loot_table_seed,
            no_ai: extra.no_ai,
            passengers,
            vehicle,
        }
    }

    /// MC `Entity#load` + `LivingEntity#readAdditionalSaveData` +
    /// `Mob#readAdditionalSaveData`, writing back to the ECS components for
    /// `entity`. Applies the exact `Entity#load` motion/position clamps and
    /// finiteness validation.
    ///
    /// Fields with no component home (see module docs) are not restored.
    pub fn apply_to(&self, world: &mut World, entity: Entity) -> Result<(), String> {
        // MC `Entity#load`: clamp motion components, clamp position.
        let motion = [
            clamp_motion_component(self.motion[0]),
            clamp_motion_component(self.motion[1]),
            clamp_motion_component(self.motion[2]),
        ];
        let pos = [
            self.pos[0].clamp(-ENTITY_POS_LIMIT, ENTITY_POS_LIMIT),
            self.pos[1].clamp(-ENTITY_HEIGHT_LIMIT, ENTITY_HEIGHT_LIMIT),
            self.pos[2].clamp(-ENTITY_POS_LIMIT, ENTITY_POS_LIMIT),
        ];
        let rotation = self.rotation;

        // MC throws IllegalStateException for non-finite pos / rotation.
        if !(pos[0].is_finite() && pos[1].is_finite() && pos[2].is_finite()) {
            return Err("Entity has invalid position".to_string());
        }
        if !(rotation[0].is_finite() && rotation[1].is_finite()) {
            return Err("Entity has invalid rotation".to_string());
        }

        world.insert(entity, Position::new(pos[0], pos[1], pos[2]));
        world.insert(entity, Velocity::new(motion[0], motion[1], motion[2]));
        world.insert(entity, FallDistance(self.fall_distance));
        world.insert(entity, OnFire(self.fire as i32));
        world.insert(entity, Air(self.air as i32));
        world.insert(entity, OnGround(self.on_ground));

        // SharedData — synched entity + living fields.
        let mut shared = world
            .get::<SharedData>(entity)
            .cloned()
            .unwrap_or_else(SharedData::new_default);
        shared.air_supply = self.air as i32;
        shared.portal_cooldown = self.portal_cooldown;
        shared.custom_name = self.custom_name.clone();
        shared.custom_name_visible = self.custom_name_visible;
        shared.silent = self.silent;
        shared.no_gravity = self.no_gravity;
        shared.ticks_frozen = self.ticks_frozen;
        shared.set_glowing(self.glowing);
        shared.set_fall_flying(self.fall_flying);
        shared.sleeping_pos = self.sleeping_pos;
        shared.health = self.health;
        // MC sets pose to SLEEPING when a sleeping pos is present on load.
        if self.sleeping_pos.is_some() {
            shared.pose = Pose::Sleeping;
        }
        world.insert(entity, shared);

        // Health — preserve the existing max (MC reads it from attributes).
        let max_health = world
            .get::<Health>(entity)
            .map(|h| h.max)
            .unwrap_or(self.health.max(1.0));
        world.insert(
            entity,
            Health {
                current: self.health,
                max: max_health,
                hurt_time: self.hurt_time as i32,
                death_time: self.death_time as i32,
                absorption: self.absorption_amount,
                invulnerable_time: 0,
                last_hurt: 0.0,
                hurt_duration: 0,
            },
        );

        // active_effects — unknown ids are dropped (MC would reject them).
        let effects: Vec<EffectInstance> = self
            .active_effects
            .iter()
            .filter_map(SavedMobEffectInstance::to_effect)
            .collect();
        world.insert(entity, ActiveEffects { effects });

        // equipment — rebuild from the slot map; unknown slot names error.
        let mut equipment = Equipment::new();
        for (name, stack) in &self.equipment {
            let slot = EquipmentSlot::by_name(name).map_err(|e| e)?;
            equipment.set_item_by_slot(slot, stack.clone());
        }
        world.insert(entity, equipment);

        world.insert(entity, self.drop_chances.clone());
        world.insert(entity, Passengers { list: self.passengers.clone() });
        world.insert(entity, VehicleRef { vehicle: self.vehicle });

        let mut despawn = world
            .get::<DespawnState>(entity)
            .copied()
            .unwrap_or_default();
        despawn.persistence_required = self.persistence_required;
        world.insert(entity, despawn);

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EffectInstance;
    use metavox_core::item::ItemId;

    /// Compile-time proof that the save payload is serde-serializable (the
    /// crate has no `serde_json` dev-dependency, so round-trips are ECS-level).
    fn assert_serde<T: serde::Serialize + serde::de::DeserializeOwned>() {}

    #[test]
    fn save_payload_is_serde() {
        assert_serde::<EntitySaveData>();
        assert_serde::<SavedMobEffectInstance>();
        assert_serde::<SavedEffectDetails>();
        assert_serde::<ExtraEntityFields>();
        assert_serde::<LeashSaveData>();
        assert_serde::<HomeData>();
    }

    /// Build a fully-loaded mob-like entity for round-trip coverage.
    fn build_mob(world: &mut World) -> Entity {
        let mut shared = SharedData::new_default();
        shared.custom_name = Some("Sir Testington".to_string());
        shared.custom_name_visible = true;
        shared.silent = true;
        shared.no_gravity = true;
        shared.ticks_frozen = 40;
        shared.portal_cooldown = 150;
        shared.set_glowing(true);
        shared.set_fall_flying(true);
        shared.sleeping_pos = Some([3, 64, -7]);
        shared.air_supply = 250;

        let mut effects = vec![EffectInstance::new(EffectType::Speed, 600, 1)];
        let mut hidden_parent = EffectInstance::new(EffectType::Regeneration, 100, 0);
        hidden_parent.ambient = true;
        hidden_parent.visible = false;
        hidden_parent.show_icon = false;
        let mut poison = EffectInstance::with_flags(EffectType::Poison, 300, 2, true, false, true);
        poison.hidden_effect = Some(Box::new(hidden_parent));
        effects.push(poison);

        let mut equipment = Equipment::new();
        equipment.set_item_by_slot(
            EquipmentSlot::Mainhand,
            ItemStack::new(ItemId::new("minecraft:diamond_sword"), 1),
        );
        equipment.set_item_by_slot(
            EquipmentSlot::Head,
            ItemStack::new(ItemId::new("minecraft:iron_helmet"), 1),
        );

        let mut health = Health::new(20.0);
        health.current = 13.5;
        health.hurt_time = 7;
        health.death_time = 0;
        health.absorption = 4.0;

        let e = world.spawn((
            Position::new(12.5, 65.0, -33.25),
            Velocity::new(0.1, -0.08, 0.0),
            FallDistance(3.5),
            OnFire(120),
            Air(250),
            OnGround(true),
        ));
        world.insert(e, shared);
        world.insert(e, health);
        world.insert(e, ActiveEffects { effects });
        world.insert(e, equipment);
        world.insert(
            e,
            DropChances::default().with_equipment_chance(EquipmentSlot::Head, 2.0),
        );
        world.insert(
            e,
            DespawnState {
                no_action_time: 0,
                persistence_required: true,
            },
        );
        world.insert(e, Passengers { list: vec![7, 42] });
        world.insert(e, VehicleRef { vehicle: None });
        e
    }

    fn sample_extra() -> ExtraEntityFields {
        ExtraEntityFields {
            rotation: [90.0, -15.0],
            uuid: [1, 2, 3, 4],
            invulnerable: false,
            has_visual_fire: false,
            tags: vec!["test".to_string()],
            hurt_by_timestamp: 1234,
            can_pick_up_loot: true,
            left_handed: true,
            no_ai: false,
            leash: Some(LeashSaveData::BlockPos([1, 2, 3])),
            home: Some(HomeData { radius: 16, pos: [0, 64, 0] }),
            death_loot_table: None,
            death_loot_table_seed: 0,
        }
    }

    #[test]
    fn round_trip_full_mob_state() {
        let mut world = World::new();
        let e = build_mob(&mut world);
        let extra = sample_extra();

        let save = EntitySaveData::from_components(&world, e, &extra);

        // Core field assertions (MC save semantics).
        assert_eq!(save.pos, [12.5, 65.0, -33.25]);
        assert_eq!(save.motion, [0.1, -0.08, 0.0]);
        assert_eq!(save.rotation, [90.0, -15.0]);
        assert_eq!(save.fall_distance, 3.5);
        assert_eq!(save.fire, 120);
        assert_eq!(save.air, 250);
        assert!(save.on_ground);
        assert_eq!(save.custom_name.as_deref(), Some("Sir Testington"));
        assert!(save.custom_name_visible);
        assert!(save.silent);
        assert!(save.no_gravity);
        assert!(save.glowing);
        assert!(save.fall_flying);
        assert_eq!(save.ticks_frozen, 40);
        assert_eq!(save.portal_cooldown, 150);
        assert_eq!(save.sleeping_pos, Some([3, 64, -7]));
        assert_eq!(save.health, 13.5);
        assert_eq!(save.hurt_time, 7);
        assert_eq!(save.absorption_amount, 4.0);
        assert_eq!(save.active_effects.len(), 2);
        assert_eq!(save.equipment.len(), 2);
        assert!(save.persistence_required);
        assert!(save.can_pick_up_loot);
        assert!(save.left_handed);
        assert_eq!(save.passengers, vec![7, 42]);
        assert_eq!(save.drop_chances.by_equipment(EquipmentSlot::Head), 2.0);

        // Apply to a fresh world and re-extract; the save payload must match.
        let mut world2 = World::new();
        let e2 = world2.create_entity();
        // Seed max health so apply_to preserves it (MC reads it from attributes).
        world2.insert(e2, Health::new(20.0));
        save.apply_to(&mut world2, e2).unwrap();

        let save2 = EntitySaveData::from_components(&world2, e2, &extra);
        assert_eq!(save, save2);
    }

    #[test]
    fn effects_round_trip_with_hidden_chain() {
        // MC only ever hides a superseded instance of the SAME effect (the
        // Details codec carries no id; reconstruction reuses the parent's
        // holder). Model the `update` case: a stronger, shorter Poison
        // replacing a weaker, longer one.
        let saved = SavedMobEffectInstance::from_effect(&{
            let mut eff = EffectInstance::with_flags(EffectType::Poison, 300, 2, true, false, true);
            eff.hidden_effect = Some(Box::new(EffectInstance::new(EffectType::Poison, 1000, 0)));
            eff
        });
        assert_eq!(saved.id, "minecraft:poison");
        assert_eq!(saved.amplifier, 2);
        assert!(saved.hidden_effect.is_some());

        let back = saved.to_effect().unwrap();
        assert_eq!(back.effect, EffectType::Poison);
        assert_eq!(back.amplifier, 2);
        assert_eq!(back.duration, 300);
        assert!(back.ambient);
        assert!(!back.visible);
        let hidden = back.hidden_effect.as_ref().unwrap();
        assert_eq!(hidden.effect, EffectType::Poison);
        assert_eq!(hidden.amplifier, 0);
        assert_eq!(hidden.duration, 1000);
    }

    #[test]
    fn unknown_effect_id_is_dropped() {
        let saved = SavedMobEffectInstance {
            id: "minecraft:not_a_real_effect".to_string(),
            amplifier: 0,
            duration: 10,
            ambient: false,
            show_particles: true,
            show_icon: true,
            hidden_effect: None,
        };
        assert!(saved.to_effect().is_none());
    }

    #[test]
    fn load_clamps_motion_and_position() {
        let save = EntitySaveData {
            pos: [9.0e7, -5.0e7, 1.0e8],
            motion: [42.0, -0.5, -11.0],
            rotation: [0.0, 0.0],
            fall_distance: 0.0,
            fire: 0,
            air: MAX_AIR_SUPPLY as i16,
            on_ground: false,
            invulnerable: false,
            portal_cooldown: 0,
            uuid: [0; 4],
            custom_name: None,
            custom_name_visible: false,
            silent: false,
            no_gravity: false,
            glowing: false,
            ticks_frozen: 0,
            has_visual_fire: false,
            tags: vec![],
            health: 1.0,
            hurt_time: 0,
            hurt_by_timestamp: 0,
            death_time: 0,
            absorption_amount: 0.0,
            active_effects: vec![],
            fall_flying: false,
            sleeping_pos: None,
            equipment: vec![],
            can_pick_up_loot: false,
            persistence_required: false,
            drop_chances: DropChances::default(),
            leash: None,
            home_radius: -1,
            home_pos: None,
            left_handed: false,
            death_loot_table: None,
            death_loot_table_seed: 0,
            no_ai: false,
            passengers: vec![],
            vehicle: None,
        };

        let mut world = World::new();
        let e = world.create_entity();
        save.apply_to(&mut world, e).unwrap();

        let pos = world.get::<Position>(e).unwrap();
        assert_eq!(pos.x, ENTITY_POS_LIMIT);
        assert_eq!(pos.y, -ENTITY_HEIGHT_LIMIT);
        assert_eq!(pos.z, ENTITY_POS_LIMIT);

        let vel = world.get::<Velocity>(e).unwrap();
        assert_eq!(vel.x, 0.0); // |42| > 10 -> 0
        assert_eq!(vel.y, -0.5); // preserved
        assert_eq!(vel.z, 0.0); // |-11| > 10 -> 0
    }

    #[test]
    fn load_rejects_non_finite_position_and_rotation() {
        let mut bad_pos = EntitySaveData::from_components(
            &World::new(),
            Entity::from_raw(0),
            &ExtraEntityFields::default(),
        );
        bad_pos.pos = [f64::NAN, 0.0, 0.0];
        let mut world = World::new();
        let e = world.create_entity();
        assert_eq!(
            bad_pos.apply_to(&mut world, e).unwrap_err(),
            "Entity has invalid position"
        );

        let mut bad_rot = EntitySaveData::from_components(
            &World::new(),
            Entity::from_raw(0),
            &ExtraEntityFields::default(),
        );
        bad_rot.rotation = [f32::INFINITY, 0.0];
        assert_eq!(
            bad_rot.apply_to(&mut world, e).unwrap_err(),
            "Entity has invalid rotation"
        );
    }

    #[test]
    fn riding_entity_saves_vehicle_horizontal_position() {
        let mut world = World::new();
        let vehicle = world.create_entity();
        world.insert(vehicle, Position::new(100.0, 70.0, 200.0));

        let rider = world.create_entity();
        world.insert(rider, Position::new(1.0, 72.5, 2.0));
        world.insert(rider, VehicleRef { vehicle: Some(vehicle.id()) });

        let save = EntitySaveData::from_components(&world, rider, &ExtraEntityFields::default());
        // MC saves (vehicle.x, own.y, vehicle.z).
        assert_eq!(save.pos, [100.0, 72.5, 200.0]);
        assert_eq!(save.vehicle, Some(vehicle.id()));
    }

    #[test]
    fn empty_equipment_is_omitted_and_defaults_restored() {
        let mut world = World::new();
        let e = world.create_entity();
        world.insert(e, Position::new(0.0, 0.0, 0.0));
        world.insert(e, Equipment::new()); // all-empty -> omitted

        let save = EntitySaveData::from_components(&world, e, &ExtraEntityFields::default());
        assert!(save.equipment.is_empty());
        assert_eq!(save.drop_chances, DropChances::default());
    }
}
