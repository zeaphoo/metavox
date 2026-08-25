//! Render-side entity snapshot — decouples the renderer from the ECS world.
//!
//! The simulation builds a `Vec<EntitySnapshot>` each tick; the render thread
//! reads only these plain-data snapshots (with interpolation between prev/cur
//! positions) and never touches the ECS `World` directly.

use metavox_entity::EntityType;

/// Plain-data view of one entity, built by the simulation for the renderer.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EntitySnapshot {
    /// Raw packed entity id (mirrors `Entity::id`), for targeting from the client.
    pub id: u64,
    pub entity_type: EntityType,
    /// Current position (end of last sim tick).
    pub pos: [f64; 3],
    /// Position at the start of the last sim tick (for interpolation).
    pub prev_pos: [f64; 3],
    pub body_rot: f32,
    pub walk_pos: f32,
    pub walk_speed: f32,
    pub attack_time: f32,
    pub age_ticks: f32,
    pub crouching: bool,
    pub swim_amount: f32,
    pub hurt_time: f32,
    pub death_time: f32,
    /// Creeper swell factor [0,1].
    pub swell: f32,
    /// Item entity age (ticks).
    pub item_age: f32,
    /// Item entity bob phase offset.
    pub item_bob: f32,
    /// Block atlas UV for item entities (set by client from atlas_uvs).
    pub item_block_uv: [f32; 4],
    pub is_player: bool,
    /// MC `AgeableMob.isBaby` — drives `LivingEntity.getScale` baby scaling
    /// and the baby pose in the model.
    pub baby: bool,
    /// MC `Entity.isPassenger` — riders use the riding pose.
    pub riding: bool,
    /// MC `LivingEntity.isSleeping` — bed facing h_raw (0=NORTH, 1=SOUTH,
    /// 2=WEST, 3=EAST) while sleeping; None when awake. Drives the lying pose.
    pub sleeping: Option<u8>,
    /// Chest-slot item is `minecraft:elytra` — renders the elytra wings
    /// behind the body (MC `ElytraLayer`).
    pub elytra: bool,
    /// Falling fast enough to glide (MC `LivingEntity.isFallFlying`-ish
    /// proxy: velocity.y < −0.4) — pitches the player into the glide pose.
    pub elytra_flying: bool,
    /// World-dimension flag carried on every snapshot: true while the sim is
    /// in the End island (`SimState.player_in_end`). The renderer reads it to
    /// swap the overworld sky for the End sky (MC `SkyRenderer.renderEndSky`).
    /// Carried per-entity because the renderer's per-frame input channel is
    /// the entity-snapshot list (`Renderer::update_entities`).
    pub in_end: bool,
    /// MC `Saddleable` — the entity wears a saddle (`Saddled` component):
    /// pigs, horses, striders. Renders the saddle overlay on the back.
    pub saddled: bool,
    /// MC `AbstractChestedHorse.hasChest` — donkey/mule/llama carry a chest
    /// (`Chested` component); renders two chest boxes on the flanks.
    pub chested: bool,
    /// Armor worn in the player's armor slots (0=feet, 1=legs, 2=chest,
    /// 3=head) — MC `EquipmentSlot` armor items. Drives the per-slot armor
    /// overlay boxes. Empty for non-players.
    pub armor: Vec<metavox_core::item::ItemId>,
    /// MC `Creeper.isPowered` (`CreeperPowered` component) — a lightning
    /// strike charges the creeper; renders the blue energy swirl
    /// (MC `EnergySwirlLayer`).
    pub creeper_powered: bool,
    /// MC `CapeLayer` flag. The engine has no cape data path (capes come
    /// from the player's skin/cape texture; no cape item or skin download
    /// exists), so the server always sends false — the render-side cape
    /// quad stays dormant until skins land.
    pub cape: bool,
    /// Current health (MC `LivingEntity.getHealth`) — drives the
    /// crack overlay stages (MC `CrackinessLayer`).
    pub health: f32,
    /// Max health (MC `getMaxHealth`).
    pub max_health: f32,
}

impl EntitySnapshot {
    /// Interpolated position between prev_pos and pos at fraction `alpha`.
    #[inline]
    pub fn lerped_pos(&self, alpha: f64) -> [f64; 3] {
        [
            self.prev_pos[0] + (self.pos[0] - self.prev_pos[0]) * alpha,
            self.prev_pos[1] + (self.pos[1] - self.prev_pos[1]) * alpha,
            self.prev_pos[2] + (self.pos[2] - self.prev_pos[2]) * alpha,
        ]
    }

    /// MC `LivingEntity.getScale` — babies render at the per-type
    /// `MobDef.baby_scale` (default `LivingEntity.DEFAULT_BABY_SCALE` 0.5;
    /// 1.0 for types without a baby form).
    pub fn scale(&self) -> f32 {
        if self.baby {
            metavox_entity::mob_def(self.entity_type)
                .map(|d| d.baby_scale)
                .unwrap_or(0.5)
        } else {
            1.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation_midpoint() {
        let snap = EntitySnapshot {
            id: 0,
            entity_type: EntityType::Zombie,
            pos: [1.0, 2.0, 3.0],
            prev_pos: [0.0, 0.0, 0.0],
            body_rot: 0.0,
            walk_pos: 0.0,
            walk_speed: 0.0,
            attack_time: 0.0,
            age_ticks: 0.0,
            crouching: false,
            swim_amount: 0.0,
            hurt_time: 0.0,
            death_time: 0.0,
            swell: 0.0,
            item_age: 0.0,
            item_bob: 0.0,
            item_block_uv: [0.0, 0.0, 1.0, 1.0],
            is_player: false,
            baby: false,
            riding: false,
            sleeping: None,
            elytra: false,
            elytra_flying: false,
            in_end: false,
            saddled: false,
            chested: false,
            armor: Vec::new(),
            creeper_powered: false,
            cape: false,
            health: 0.0,
            max_health: 0.0,
        };
        let p = snap.lerped_pos(0.5);
        assert!((p[0] - 0.5).abs() < 1e-9);
        assert!((p[1] - 1.0).abs() < 1e-9);
        assert!((p[2] - 1.5).abs() < 1e-9);
    }

    #[test]
    fn baby_scale_uses_mob_def() {
        let mut snap = EntitySnapshot {
            id: 0,
            entity_type: EntityType::Cow,
            pos: [0.0; 3],
            prev_pos: [0.0; 3],
            body_rot: 0.0,
            walk_pos: 0.0,
            walk_speed: 0.0,
            attack_time: 0.0,
            age_ticks: 0.0,
            crouching: false,
            swim_amount: 0.0,
            hurt_time: 0.0,
            death_time: 0.0,
            swell: 0.0,
            item_age: 0.0,
            item_bob: 0.0,
            item_block_uv: [0.0, 0.0, 1.0, 1.0],
            is_player: false,
            baby: false,
            riding: false,
            sleeping: None,
            elytra: false,
            elytra_flying: false,
            in_end: false,
            saddled: false,
            chested: false,
            armor: Vec::new(),
            creeper_powered: false,
            cape: false,
            health: 0.0,
            max_health: 0.0,
        };
        assert_eq!(snap.scale(), 1.0);
        snap.baby = true;
        // MC LivingEntity.DEFAULT_BABY_SCALE = 0.5 (cow has no override).
        assert_eq!(snap.scale(), 0.5);
    }
}