use std::sync::{Arc, RwLock};

use metavox_render::shared::SharedWorld;
use metavox_render::snapshot::EntitySnapshot;

pub(super) fn stamp_prev_positions(entity_world: &mut crate::entity::EntityWorld) {
    let positions: Vec<(metavox_entity::Entity, metavox_entity::Position)> = entity_world
        .world
        .query::<metavox_entity::Position>()
        .map(|(e, p)| (e, *p))
        .collect();
    for (entity, pos) in positions {
        entity_world.world.insert(entity, metavox_entity::PrevPosition(pos));
    }
}

/// MC world-border collision (`CollisionGetter.collectColliders` adds
/// `worldBorder.getCollisionShape()` — `INFINITY` minus the block-aligned
/// inner box — while `isInsideCloseToBorder`): an entity inside the border
/// cannot cross the boundary; an entity already outside is not yanked in
/// (it may walk back through the wall). `half_w`/`half_d` are half the
/// entity AABB's xz-size and height.
pub(super) fn clamp_to_border(
    border: &metavox_core::world_border::WorldBorder,
    x: &mut f64,
    z: &mut f64,
    half_w: f64,
    half_d: f64,
) {
    if !border.is_inside_close_to_border(*x, *z, half_w * 2.0, half_d * 2.0) {
        return;
    }
    let (min_x, max_x) = (border.get_min_x().floor(), border.get_max_x().ceil());
    let (min_z, max_z) = (border.get_min_z().floor(), border.get_max_z().ceil());
    if *x >= min_x && *x <= max_x {
        let lo = min_x + half_w;
        let hi = (max_x - half_w).max(lo);
        *x = x.clamp(lo, hi);
    }
    if *z >= min_z && *z <= max_z {
        let lo = min_z + half_w;
        let hi = (max_z - half_w).max(lo);
        *z = z.clamp(lo, hi);
    }
}

pub(super) fn tick_entity_movement(
    entity_world: &mut crate::entity::EntityWorld,
    shared_world: &Arc<RwLock<SharedWorld>>,
    world_border: Option<&metavox_core::world_border::WorldBorder>,
) {
    use metavox_entity::GRAVITY;

    let entities: Vec<(
        metavox_entity::Entity,
        metavox_entity::Position,
        metavox_entity::Velocity,
        metavox_entity::EntityType,
    )> = entity_world
        .world
        .query2::<metavox_entity::Position, metavox_entity::Velocity>()
        .filter(|(e, _)| entity_world.world.get::<metavox_entity::Player>(*e).is_none())
        // MC passengers ride their vehicle (`Entity.rideTick`) instead of
        // moving under physics — positioned by `SimState::position_passengers`.
        .filter(|(e, _)| {
            !entity_world
                .world
                .get::<metavox_entity::VehicleRef>(*e)
                .map(|v| v.vehicle.is_some())
                .unwrap_or(false)
        })
        // MC `ShulkerBullet.tick` moves the projectile itself (no gravity, no
        // ground clamp); excluded here so it is not double-moved.
        .filter(|(e, _)| {
            !entity_world
                .world
                .get::<metavox_entity::EntityType>(*e)
                .map(|t| *t == metavox_entity::EntityType::ShulkerBullet)
                .unwrap_or(false)
        })
        // MC `FishingHook.tick` moves the bobber itself (custom gravity and
        // ground clamp); excluded here so it is not double-moved.
        .filter(|(e, _)| {
            !entity_world
                .world
                .get::<metavox_entity::EntityType>(*e)
                .map(|t| *t == metavox_entity::EntityType::FishingBobber)
                .unwrap_or(false)
        })
        .map(|(e, (pos, vel))| {
            let etype = entity_world
                .world
                .get::<metavox_entity::EntityType>(e)
                .copied()
                .unwrap_or(metavox_entity::EntityType::Zombie);
            (e, *pos, *vel, etype)
        })
        .collect();

    // Single read lock: batch all ground height + water lookups.
    let (grounds, waters): (Vec<f64>, Vec<bool>) = {
        let sw = shared_world.read().unwrap();
        let mut g = Vec::with_capacity(entities.len());
        let mut w = Vec::with_capacity(entities.len());
        for (_, pos, vel, _) in entities.iter() {
            let nx = pos.x + vel.x;
            let nz = pos.z + vel.z;
            g.push(sw.heightmap.ground_y(nx, nz));
            w.push(
                sw.world
                    .block_at(pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32)
                    .block_id
                    .0
                    == metavox_worldgen::blocks::WATER.0,
            );
        }
        (g, w)
    };

    let mut pos_updates: Vec<(metavox_entity::Entity, metavox_entity::Position)> = Vec::new();
    let mut vel_updates: Vec<(metavox_entity::Entity, metavox_entity::Velocity)> = Vec::new();
    let mut ground_updates: Vec<(metavox_entity::Entity, metavox_entity::OnGround)> = Vec::new();
    let mut walk_updates: Vec<(metavox_entity::Entity, metavox_entity::WalkAnim)> = Vec::new();
    let mut climb_updates: Vec<(metavox_entity::Entity, metavox_entity::Climbing)> = Vec::new();

    for (i, (entity, pos, vel, etype)) in entities.iter().enumerate() {
        let mut new_vel = *vel;
        let mut new_pos = *pos;
        let mut on_ground = false;

        // MC per-type vertical physics. Bats fly (`Bat.tick` dampens vertical
        // motion, no gravity); ghasts float with no gravity (`Ghast.travel` →
        // `travelFlying`); fireballs accelerate along their heading
        // (`AbstractHurtingProjectile.applyInertia` — WitherSkull and
        // DragonFireball inherit the same 0.95 inertia); squid/glow-squid
        // jet-swim in water with no gravity and no surface buoyancy.
        // Everything else uses the standard gravity + water buoyancy.
        let flying = matches!(
            etype,
            metavox_entity::EntityType::Bat
                | metavox_entity::EntityType::Ghast
                | metavox_entity::EntityType::HappyGhast
                | metavox_entity::EntityType::Phantom
                | metavox_entity::EntityType::Bee
                | metavox_entity::EntityType::Vex
        );
        let fireball = matches!(
            etype,
            metavox_entity::EntityType::Fireball
                | metavox_entity::EntityType::SmallFireball
                | metavox_entity::EntityType::WitherSkull
                | metavox_entity::EntityType::DragonFireball
        );
        let aquatic_swim = matches!(
            etype,
            metavox_entity::EntityType::Squid
                | metavox_entity::EntityType::GlowSquid
                | metavox_entity::EntityType::Cod
                | metavox_entity::EntityType::Salmon
                | metavox_entity::EntityType::TropicalFish
                | metavox_entity::EntityType::Pufferfish
                | metavox_entity::EntityType::Guardian
                | metavox_entity::EntityType::ElderGuardian
                | metavox_entity::EntityType::Dolphin
        ) && waters[i];

        // MC `Spider.tick` (server side): `setClimbing(horizontalCollision)`.
        // Heightmap proxy for horizontal collision — terrain ahead sits above
        // the spider's feet while it moves horizontally, so it is pressed
        // against a wall. `onClimbable` then cancels gravity so the spider
        // clings to the wall instead of sliding down.
        let spider_climbing = if *etype == metavox_entity::EntityType::Spider
            || *etype == metavox_entity::EntityType::CaveSpider
        {
            let hspeed = (new_vel.x * new_vel.x + new_vel.z * new_vel.z).sqrt();
            grounds[i] > pos.y + 0.001 && hspeed > 1e-4
        } else {
            false
        };
        if *etype == metavox_entity::EntityType::Spider
            || *etype == metavox_entity::EntityType::CaveSpider
        {
            climb_updates.push((*entity, metavox_entity::Climbing(spider_climbing)));
        }

        if *etype == metavox_entity::EntityType::Bat
            || *etype == metavox_entity::EntityType::Bee
        {
            new_vel.y *= 0.6; // MC `Bat.tick` / `FlyingMoveControl` flying: motion.multiply(1, 0.6, 1)
        } else if fireball {
            let v =
                metavox_entity::fireball_accelerate((new_vel.x, new_vel.y, new_vel.z));
            new_vel.x = v.0;
            new_vel.y = v.1;
            new_vel.z = v.2;
        } else if aquatic_swim {
            // AI drives full 3D motion; no gravity, no buoyancy push.
        } else if spider_climbing {
            // MC `Spider.onClimbable`: no gravity while clinging to a wall.
        } else {
            new_vel.y -= GRAVITY;
            // MC water movement + FloatGoal: buoyancy cancels gravity and a
            // gentle upward push rises the entity to the surface, drag slows
            // it down.
            if waters[i] {
                new_vel.y += GRAVITY; // neutralise the gravity applied above
                new_vel.y = new_vel.y * 0.8 + 0.015;
                if new_vel.y > 0.08 {
                    new_vel.y = 0.08;
                }
                new_vel.x *= 0.6;
                new_vel.z *= 0.6;
            }
            // MC `Blaze.aiStep`: a falling blaze keeps only 60% of its
            // downward motion each tick (floaty descent while airborne).
            // MC `Parrot.calculateFlapping`: airborne falling parrots
            // glide the same way (`motion.multiply(1, 0.6, 1)`).
            if matches!(
                *etype,
                metavox_entity::EntityType::Blaze
                    | metavox_entity::EntityType::Parrot
            ) && new_vel.y < 0.0
                && !waters[i]
            {
                new_vel.y *= 0.6;
            }
        }
        new_pos.x += new_vel.x;
        new_pos.y += new_vel.y;
        new_pos.z += new_vel.z;

        // MC border collision: entities cannot cross the border outward.
        if let Some(border) = world_border {
            let dims = metavox_entity::dimensions_for(etype.id());
            let (half_w, half_d) = dims
                .map(|d| (d.width as f64 / 2.0, d.height as f64 / 2.0))
                .unwrap_or((0.3, 0.9));
            clamp_to_border(border, &mut new_pos.x, &mut new_pos.z, half_w, half_d);
        }

        // Flying bats hover freely (no heightmap ground clamp); a resting bat
        // has zero velocity and stays pinned where it spawned. Fireballs fly
        // until they hit a block (handled by `tick_arrows`).
        if !flying && !fireball {
            let ground_y = grounds[i];
            if new_pos.y <= ground_y + 0.001 {
                new_pos.y = ground_y;
                new_vel.y = 0.0;
                on_ground = true;
            }
        }

        let mut anim = entity_world
            .world
            .get::<metavox_entity::WalkAnim>(*entity)
            .copied()
            .unwrap_or_default();
        let hspeed = (new_vel.x * new_vel.x + new_vel.z * new_vel.z).sqrt() as f32;
        let target_speed = (hspeed * 3.0).min(1.0);
        anim.walk_speed += (target_speed - anim.walk_speed) * 0.4;
        anim.walk_pos += anim.walk_speed;
        anim.age_ticks += 1.0;
        if hspeed > 0.01 {
            // MC `BodyRotationControl.clientTick` (Mob.java): while moving,
            // the body yaw turns toward the movement yaw
            // (`Mth.rotateTowards(yBodyRot, yRot, 0.5)`); the engine
            // approximates the frame lerp with a 0.3 lerp (faster turn than
            // MC's 0.5°/tick so mobs visibly face their heading). At rest the
            // body is oriented by the `LookControl`/`LookAtPlayerGoal` slow
            // turns in `tick_mob_ai` (lerp toward the look yaw).
            let target_yaw = ((-new_vel.x).atan2(new_vel.z) as f32).to_degrees();
            anim.body_rot = lerp_angle_deg(anim.body_rot, target_yaw, 0.3);
        }
        walk_updates.push((*entity, anim));
        pos_updates.push((*entity, new_pos));
        vel_updates.push((*entity, new_vel));
        ground_updates.push((*entity, metavox_entity::OnGround(on_ground)));
    }

    for (entity, pos) in pos_updates {
        entity_world.world.insert(entity, pos);
    }
    for (entity, vel) in vel_updates {
        entity_world.world.insert(entity, vel);
    }
    for (entity, og) in ground_updates {
        entity_world.world.insert(entity, og);
    }
    for (entity, cl) in climb_updates {
        entity_world.world.insert(entity, cl);
    }
    for (entity, anim) in walk_updates {
        entity_world.world.insert(entity, anim);
    }
}

pub(super) fn tick_entity_timers(entity_world: &mut crate::entity::EntityWorld) {
    let mut health_updates: Vec<(metavox_entity::Entity, metavox_entity::Health)> = Vec::new();
    let mut to_remove: Vec<metavox_entity::Entity> = Vec::new();

    for (entity, health) in entity_world.world.query::<metavox_entity::Health>() {
        if entity_world.world.get::<metavox_entity::Player>(entity).is_some() {
            continue;
        }
        let mut h = *health;
        // MC `Creaking.tick`: a tearing-down creaking is exempt from the
        // normal 20-tick death despawn — its tear-down animation runs 45
        // ticks before `tearDown()` (discard, in `tick_creaking_hearts`).
        let twitching = entity_world
            .world
            .get::<metavox_entity::MobAi>(entity)
            .map(|ai| ai.creaking_tearing_down)
            .unwrap_or(false);
        if h.tick_timers() && (!twitching || h.death_time > 45) {
            to_remove.push(entity);
        } else {
            health_updates.push((entity, h));
        }
    }

    for (entity, h) in health_updates {
        entity_world.world.insert(entity, h);
    }
    for entity in to_remove {
        entity_world.world.despawn(entity);
    }

    let mut item_updates: Vec<(metavox_entity::Entity, metavox_entity::ItemEntity)> = Vec::new();
    for (entity, item) in entity_world.world.query::<metavox_entity::ItemEntity>() {
        let mut it = item.clone();
        it.age_ticks += 1.0;
        item_updates.push((entity, it));
    }
    for (entity, it) in item_updates {
        entity_world.world.insert(entity, it);
    }

    // MC `ItemEntity.tick`: the 10-tick no-pickup delay (`age`) counts from
    // spawn. Fishing loot is spawned as a `StackEntity` (item render slot);
    // age it here so the pickup delay works the same way.
    let mut stack_updates: Vec<(metavox_entity::Entity, metavox_entity::StackEntity)> = Vec::new();
    for (entity, stack) in entity_world.world.query::<metavox_entity::StackEntity>() {
        let mut s = stack.clone();
        s.age_ticks += 1.0;
        stack_updates.push((entity, s));
    }
    for (entity, s) in stack_updates {
        entity_world.world.insert(entity, s);
    }
}

pub(super) fn build_snapshots(
    entity_world: &crate::entity::EntityWorld,
    player_sleeping_facing: Option<u8>,
    in_end: bool,
) -> Vec<EntitySnapshot> {
    let world = &entity_world.world;
    let mut snaps = Vec::new();

    for (entity, (pos, etype)) in world
        .query2::<metavox_entity::Position, metavox_entity::EntityType>()
    {
        let health = world.get::<metavox_entity::Health>(entity).copied();
        let anim = world.get::<metavox_entity::WalkAnim>(entity).copied().unwrap_or_default();
        let item = world.get::<metavox_entity::ItemEntity>(entity);
        let stack = world.get::<metavox_entity::StackEntity>(entity);
        let swell = world.get::<metavox_entity::CreeperSwell>(entity);
        let is_player = world.get::<metavox_entity::Player>(entity).is_some();
        let prev = world.get::<metavox_entity::PrevPosition>(entity).map(|pp| pp.0).unwrap_or(*pos);
        // MC AgeableMob.isBaby / Entity.isPassenger (render scale + pose).
        let baby = world
            .get::<metavox_entity::AgeState>(entity)
            .map(|a| a.is_baby())
            .unwrap_or(false);
        let riding = world
            .get::<metavox_entity::VehicleRef>(entity)
            .map(|v| v.vehicle.is_some())
            .unwrap_or(false);
        // MC `ElytraLayer`: the chest armor slot holds `minecraft:elytra`
        // (PlayerInventory armor slot 2 = chest). `elytra_flying` is the
        // render-side `isFallFlying` proxy (falling faster than −0.4).
        let (elytra, elytra_flying) = if is_player {
            let wearing = world
                .get::<metavox_entity::PlayerInventory>(entity)
                .and_then(|inv| inv.get_armor(2))
                .map(|s| s.item == metavox_core::item::ItemId::new("minecraft:elytra"))
                .unwrap_or(false);
            let falling = world
                .get::<metavox_entity::Velocity>(entity)
                .map(|v| v.y < -0.4)
                .unwrap_or(false);
            (wearing, wearing && falling)
        } else {
            (false, false)
        };

        // Saddle / chest / armor overlays (MC `SaddleLayer`,
        // `AbstractChestedHorse` chests, `HumanoidArmorLayer`).
        let saddled = world.get::<metavox_entity::Saddled>(entity).is_some();
        let chested = world.get::<metavox_entity::Chested>(entity).is_some();
        // MC `EnergySwirlLayer`: the charged creeper's blue swirl.
        let creeper_powered = world
            .get::<metavox_entity::CreeperPowered>(entity)
            .map(|p| p.0)
            .unwrap_or(false);
        // MC `CapeLayer`: capes come from the player's skin/cape texture —
        // the engine has no cape data path, so the flag stays false (the
        // render-side cape quad is dormant until skins land).
        let cape = false;
        // MC `CrackinessLayer`: crack stage from health/max health.
        let (health_now, max_health) = health.map(|h| (h.current, h.max)).unwrap_or((0.0, 0.0));
        let armor: Vec<metavox_core::item::ItemId> = if is_player {
            world
                .get::<metavox_entity::PlayerInventory>(entity)
                .map(|inv| {
                    (0..metavox_entity::ARMOR_SLOTS)
                        .filter_map(|slot| inv.get_armor(slot))
                        .filter(|s| !s.is_empty())
                        .map(|s| s.item.clone())
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        snaps.push(EntitySnapshot {
            id: entity.id(),
            entity_type: *etype,
            pos: [pos.x, pos.y, pos.z],
            prev_pos: [prev.x, prev.y, prev.z],
            body_rot: anim.body_rot,
            walk_pos: anim.walk_pos,
            walk_speed: anim.walk_speed,
            attack_time: anim.attack_time,
            age_ticks: anim.age_ticks,
            crouching: anim.crouching,
            swim_amount: anim.swim_amount,
            hurt_time: health.map(|h| h.hurt_time as f32).unwrap_or(0.0),
            death_time: health.map(|h| h.death_time as f32).unwrap_or(0.0),
            swell: swell.map(|s| s.swell).unwrap_or(0.0),
            item_age: item.map(|i| i.age_ticks).or_else(|| stack.map(|s| s.age_ticks)).unwrap_or(0.0),
            item_bob: item.map(|i| i.bob_offset).or_else(|| stack.map(|s| s.bob_offset)).unwrap_or(0.0),
            item_block_uv: [0.0, 0.0, 1.0, 1.0],
            is_player,
            baby,
            riding,
            sleeping: if is_player { player_sleeping_facing } else { None },
            elytra,
            elytra_flying,
            in_end,
            saddled,
            chested,
            armor,
            creeper_powered,
            cape,
            health: health_now,
            max_health,
        });
    }

    snaps
}

pub(super) fn lerp_angle_deg(from: f32, to: f32, t: f32) -> f32 {
    let mut diff = (to - from) % 360.0;
    if diff > 180.0 {
        diff -= 360.0;
    }
    if diff < -180.0 {
        diff += 360.0;
    }
    from + diff * t
}

/// MC `Direction` ordinal (DOWN=0 … EAST=5) → core Direction.
pub(super) fn face_to_direction(face: u8) -> metavox_core::direction::Direction {
    use metavox_core::direction::Direction;
    match face {
        0 => Direction::Down,
        1 => Direction::Up,
        2 => Direction::North,
        3 => Direction::South,
        4 => Direction::West,
        _ => Direction::East,
    }
}
