use super::movement::lerp_angle_deg;
use super::SimState;

impl SimState {
    pub(super) fn mob_props_for(t: metavox_entity::EntityType) -> Option<metavox_entity::MobProperties> {
        use metavox_entity::{AttributeId, EntityType, MobCategory};
        let def = metavox_entity::mob_def(t)?;
        let hostile = def.category == MobCategory::Monster;
        // MC sunlight burning is tag-driven (`Mob.aiStep` → `burnUndead` for
        // `EntityTypeTags.BURN_IN_DAYLIGHT`, data/minecraft/tags/entity_type/
        // burn_in_daylight.json). Fire-immune types in the tag (wither
        // skeleton) are ignited but `Entity.baseTick` clears their fire
        // instantly, so the flag alone never damages them.
        let burns = matches!(
            t,
            EntityType::Skeleton
                | EntityType::Stray
                | EntityType::WitherSkeleton
                | EntityType::Bogged
                | EntityType::Zombie
                | EntityType::ZombieHorse
                | EntityType::ZombieVillager
                | EntityType::Drowned
                | EntityType::ZombieNautilus
                | EntityType::Phantom
        );
        Some(metavox_entity::MobProperties {
            speed: def.movement_speed(),
            max_health: def.max_health() as f32,
            attack_damage: def.attack_damage() as f32,
            attack_range: if hostile || def.attack_damage() > 0.0 { 1.5 } else { 0.0 },
            is_hostile: hostile,
            is_passive: !hostile,
            can_swim: true,
            burns_in_sunlight: burns,
            despawn_distance: def.category.despawn_distance() as f64,
            armor: def.attribute(AttributeId::Armor) as f32,
            follow_range: def.follow_range(),
        })
    }

    /// MC `Mob.DEFAULT_ATTACK_REACH` (Mob.java:109) — the horizontal AABB
    /// inflation used by `Mob.isWithinMeleeAttackRange` for mobs whose
    /// active item carries no `ATTACK_RANGE` component (all engine mobs):
    /// `sqrt(2.04) - 0.6` blocks. 2.04 is the legacy `getAttackReachSqr`
    /// default `(0.6·2)² + 0.6` for 0.6-wide mobs and targets. The literal
    /// is the float-rounded double (`(2.04_f32 as f64).sqrt() -
    /// (0.6_f32 as f64)`, matching Java's `Math.sqrt(2.0399999618530273D)
    /// - 0.6000000238418579D`).
    const DEFAULT_ATTACK_REACH: f64 = 0.828_285_648_512_600_4;

    /// MC `Mob.isWithinMeleeAttackRange` (Mob.java:1401-1433): the
    /// attacker's bounding box inflated horizontally by
    /// `DEFAULT_ATTACK_REACH` must intersect the target's hitbox. Per axis
    /// the max center distance is `w_attacker/2 + DEFAULT_ATTACK_REACH +
    /// w_target/2` (MC tests each axis separately; the engine's `dist` is
    /// the horizontal distance, so the radial `dist <= reach` test is
    /// used). Widths come from `dimensions_for` (`EntityType.getDimensions`,
    /// e.g. zombie 0.6, ravager 1.95); `None` falls back to the 0.6
    /// default width.
    fn within_melee_reach(
        attacker: metavox_entity::EntityType,
        target: Option<metavox_entity::EntityType>,
        dist: f64,
    ) -> bool {
        fn width(t: metavox_entity::EntityType) -> f64 {
            metavox_entity::dimensions_for(t.id())
                .map(|d| d.width as f64)
                .unwrap_or(0.6)
        }
        let reach = width(attacker) / 2.0
            + Self::DEFAULT_ATTACK_REACH
            + target.map(width).unwrap_or(0.6) / 2.0;
        dist <= reach
    }

    /// MC `MoveToBlockGoal.findNearestBlock` for `TurtleLayEggGoal`
    /// (searchRange 16, block y offsets {−1, 0} from the turtle's cell):
    /// nearest sand (`#minecraft:sand` — sand/red_sand; no suspicious_sand
    /// in the engine) whose cell above is empty (the egg is placed there).
    pub(super) fn nearest_sand_block(
        &self,
        pos: &metavox_entity::Position,
        radius: i32,
    ) -> Option<[i32; 3]> {
        let sw = self.shared_world.read().unwrap();
        let bx = pos.x.floor() as i32;
        let by = pos.y.floor() as i32;
        let bz = pos.z.floor() as i32;
        let mut best: Option<[i32; 3]> = None;
        let mut best_d = f64::MAX;
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                for dy in -1..=0 {
                    let x = bx + dx;
                    let y = by + dy;
                    let z = bz + dz;
                    if matches!(sw.world.block_at(x, y, z).block_id.0, 6 | 18)
                        && sw.world.block_at(x, y + 1, z).is_air()
                    {
                        let d = (dx * dx + dy * dy + dz * dz) as f64;
                        if d < best_d {
                            best_d = d;
                            best = Some([x, y, z]);
                        }
                    }
                }
            }
        }
        best
    }

    /// MC `DifficultyInstance.calculateDifficulty` (DifficultyInstance.java:
    /// 40-60) — effective difficulty = `difficultyId * (0.75 + world-age ramp
    /// + inhabited-time ramp + moon-phase term)`. The chunk-local inhabited
    /// time is approximated by the total world time (single-player chunk is
    /// always loaded); the moon term uses `MOON_BRIGHTNESS_PER_PHASE` like
    /// `ServerLevel.getMoonBrightness`.
    pub(super) fn effective_difficulty(&self) -> f32 {
        let id = match self.difficulty.as_str() {
            "peaceful" => 0,
            "easy" => 1,
            "normal" => 2,
            "hard" => 3,
            _ => 2,
        };
        if id == 0 {
            return 0.0;
        }
        let t = self.game_time as f64;
        let f2 = ((t - 72000.0) / 1440000.0).clamp(0.0, 1.0) * 0.25;
        let mut f3 = (t / 3600000.0).clamp(0.0, 1.0) * if id == 3 { 1.0 } else { 0.75 };
        let moon_phase = ((self.day_time / 24000.0).floor() as i64 % 8) as usize;
        f3 += (metavox_entity::MOON_BRIGHTNESS_PER_PHASE[moon_phase] * 0.25).clamp(0.0, f2);
        if id == 1 {
            f3 *= 0.5;
        }
        (id as f64 * (0.75 + f2 + f3)) as f32
    }

    /// MC `DifficultyInstance.getSpecialMultiplier` (DifficultyInstance.java:
    /// 36-38) — `(effectiveDifficulty - 2) / 2` clamped to [0, 1]. Drives the
    /// zombie door-break roll (`f * 0.1`), the leader-zombie roll (`f * 0.05`)
    /// and the slime size bump (`0.5 * f`).
    pub(super) fn special_multiplier(&self) -> f32 {
        let e = self.effective_difficulty();
        if e < 2.0 {
            0.0
        } else if e > 4.0 {
            1.0
        } else {
            (e - 2.0) / 2.0
        }
    }

    /// MC `DoorBlock.isWoodenDoor` — an oak door (`canOpenByHand`, unlike
    /// iron) whose `open` property is false (`DoorInteractGoal.isOpen` gates
    /// the break; boolean property encoding is 0 = true, 1 = false).
    fn is_closed_wooden_door(
        reg: &metavox_core::registry::BlockRegistry,
        sw: &metavox_render::shared::SharedWorld,
        d: [i32; 3],
    ) -> bool {
        let st = sw.world.block_at(d[0], d[1], d[2]);
        if st.block_id.0 != metavox_core::redstone::OAK_DOOR.0 {
            return false;
        }
        reg.state_definition(st.block_id)
            .get_by_name(st.state_data, "open")
            == Some(1)
    }

    /// Scan the 3×3×2 block box around the mob's feet for a closed wooden
    /// door — path-node proxy for `DoorInteractGoal.canUse` (metavox has no
    /// pathfinding; MC checks path nodes within 2.25 or the block above).
    fn find_closed_wooden_door(
        reg: &metavox_core::registry::BlockRegistry,
        sw: &metavox_render::shared::SharedWorld,
        fx: i32,
        fy: i32,
        fz: i32,
    ) -> Option<[i32; 3]> {
        for dy in 0..=1 {
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let d = [fx + dx, fy + dy, fz + dz];
                    if Self::is_closed_wooden_door(reg, sw, d) {
                        return Some(d);
                    }
                }
            }
        }
        None
    }

    /// MC `Sniffer.getHeadBlock` (Sniffer.java:135-143): the block at
    /// `position + getForward()*2.25` with y at `getY() + 0.2`. The forward
    /// vector is `Vec3.directionFromRotation(0, yRot)` =
    /// `(-sin(yRot), 0, cos(yRot))`; the engine's body_rot uses the same yaw
    /// convention as `look_at_player_yaw`.
    fn sniffer_head_block(
        &self,
        entity: metavox_entity::Entity,
        pos: &metavox_entity::Position,
    ) -> [i32; 3] {
        let yaw = self
            .entity_world
            .world
            .get::<metavox_entity::WalkAnim>(entity)
            .map(|w| w.body_rot)
            .unwrap_or(0.0);
        let rad = (yaw as f64).to_radians();
        [
            (pos.x - rad.sin() * 2.25).floor() as i32,
            (pos.y + 0.2).floor() as i32,
            (pos.z + rad.cos() * 2.25).floor() as i32,
        ]
    }

    /// MC `Sniffer.canDig(BlockPos)` (Sniffer.java:264-268) — the block is in
    /// the `#sniffer_diggable_block` tag (engine blocks: dirt, grass_block,
    /// podzol, coarse_dirt, mud) and not already explored. The path-reach
    /// check is unmodeled (metavox has no pathfinding).
    fn sniffer_can_dig_block(&self, bp: [i32; 3], explored: &[[i32; 3]]) -> bool {
        let sw = self.shared_world.read().unwrap();
        let id = sw.world.block_at(bp[0], bp[1], bp[2]).block_id.0;
        let diggable = id == metavox_worldgen::blocks::DIRT.0
            || id == metavox_worldgen::blocks::GRASS_BLOCK.0
            || id == metavox_worldgen::blocks::PODZOL.0
            || id == metavox_worldgen::blocks::COARSE_DIRT.0
            || id == metavox_worldgen::blocks::MUD.0;
        diggable && !explored.contains(&bp)
    }

    /// MC `ArmadilloBallUp.pickNextPeekTimer` (ArmadilloAi.java:177-179):
    /// `SCARED.animationDuration + nextIntBetweenInclusive(100, 400)`
    /// = 50 + 100 + nextInt(301).
    fn armadillo_peek_timer(rng: &mut metavox_entity::JavaRandomLcg) -> i32 {
        use metavox_entity::JavaRandom;
        150 + rng.next_int(301)
    }

    /// MC `PathNavigation` steering applied to every mob's goal velocity
    /// after the goal branches above produced a horizontal `move_toward`
    /// result. The engine has no block-level pathfinding (the heightmap is
    /// the only collision model), so each `NavigationType` (the class `Mob`
    /// registers in `createNavigation`) applies its steering rule directly:
    ///
    /// - `Ground` (`GroundPathNavigation`): auto-jump when the terrain one
    ///   step ahead rises by up to 1 block (`MobNavigation.canPassThrough` +
    ///   `Mob.jumpFromGround`; scheduled by the `JumpControl`-equivalent
    ///   `jump_cooldown`, MC jumpDuration 10); when `avoid_drops`, refuse
    ///   headings whose ground drops more than one block below the current
    ///   stand (`GroundPathNavigation.isStableDestination`), steering to a
    ///   side candidate first.
    /// - `Flying` (`FlyingPathNavigation`): direct 3D steering — straight
    ///   line toward the destination at the horizontal speed. Only applied
    ///   to horizontal-only goal velocities (the bat/ghast/phantom/vex
    ///   steer functions already produce 3D motion).
    /// - `Water` (`WaterBoundPathNavigation`): 3D swim toward the target
    ///   while in water; on land the per-type flop branches keep running.
    /// - `Amphibious` (`AmphibiousPathNavigation`): water steering in water,
    ///   ground steering on land.
    /// - `WallClimb` (`WallClimberNavigation`): ground steering plus a climb
    ///   impulse when the terrain ahead rises above the 1-block step height
    ///   (spiders press against the wall and climb at their speed;
    ///   complements the `Climbing` component gravity cancel in
    ///   `tick_entity_movement`).
    fn navigation_step(
        &self,
        ai: &mut metavox_entity::MobAi,
        pos: &metavox_entity::Position,
        vel: &mut metavox_entity::Velocity,
        on_ground: bool,
        in_water: bool,
        dest: Option<(f64, f64, f64)>,
    ) {
        use metavox_entity::NavigationType;
        let hspeed = (vel.x * vel.x + vel.z * vel.z).sqrt();
        if hspeed < 1e-4 && vel.y.abs() < 1e-4 {
            return; // no movement to steer (idle / ridden / flying rest)
        }
        let Some((tx, ty, tz)) = dest else { return };
        if ai.jump_cooldown > 0 {
            ai.jump_cooldown -= 1;
        }
        // MC `MoveTowardsRestrictionGoal` (priority 3-4, Blaze/Guardian/
        // ElderGuardian): while the mob has no target and is farther than
        // `getRestrictRadius` (32) from its home point, it returns home
        // instead of wandering (MC `MoveTowardsRestrictionGoal.tick`).
        if ai.target.is_none() {
            if let Some(home) = ai.restriction {
                let dx = home[0] - pos.x;
                let dz = home[2] - pos.z;
                let d = (dx * dx + dz * dz).sqrt();
                if d > ai.restriction_radius {
                    let s = hspeed.max(1e-4);
                    vel.x = dx / d * s;
                    vel.z = dz / d * s;
                }
            }
        }
        // Ignore the per-type flying steer branches (bat/ghast/phantom/vex
        // drive their own 3D motion) — only unify the horizontal-only cases
        // (parrot wander/follow, bee generic chases, happy ghast).
        match ai.navigation {
            NavigationType::Flying => {
                if vel.y.abs() > 1e-4 {
                    return; // per-type 3D steer already applied
                }
                let dx = tx - pos.x;
                let dy = ty - pos.y;
                let dz = tz - pos.z;
                let d = (dx * dx + dy * dy + dz * dz).sqrt();
                if d > 1e-4 {
                    vel.x = dx / d * hspeed;
                    vel.y = dy / d * hspeed;
                    vel.z = dz / d * hspeed;
                }
            }
            NavigationType::Water => {
                if !in_water {
                    return; // flop branches own land behavior
                }
                let dx = tx - pos.x;
                let dy = ty - pos.y;
                let dz = tz - pos.z;
                let d = (dx * dx + dy * dy + dz * dz).sqrt();
                if d > 1e-4 {
                    vel.x = dx / d * hspeed;
                    vel.y = dy / d * hspeed;
                    vel.z = dz / d * hspeed;
                }
            }
            NavigationType::Amphibious => {
                if in_water {
                    let dx = tx - pos.x;
                    let dy = ty - pos.y;
                    let dz = tz - pos.z;
                    let d = (dx * dx + dy * dy + dz * dz).sqrt();
                    if d > 1e-4 {
                        vel.x = dx / d * hspeed;
                        vel.y = dy / d * hspeed;
                        vel.z = dz / d * hspeed;
                    }
                } else {
                    self.ground_navigation_step(ai, pos, vel, on_ground, hspeed);
                }
            }
            NavigationType::Ground => {
                self.ground_navigation_step(ai, pos, vel, on_ground, hspeed);
            }
            NavigationType::WallClimb => {
                self.ground_navigation_step(ai, pos, vel, on_ground, hspeed);
                let sw = self.shared_world.read().unwrap();
                let ground_here = sw.heightmap.ground_y(pos.x, pos.z);
                let step = 1.2_f64.max(hspeed);
                let ax = pos.x + vel.x / step;
                let az = pos.z + vel.z / step;
                let ground_ahead = sw.heightmap.ground_y(ax, az);
                // MC `Spider` climbing (`onClimbable` + WallClimberNavigation):
                // terrain above the step height → press on and climb.
                if ground_ahead > ground_here + 1.2 {
                    vel.y = (hspeed * 0.9).max(0.12);
                }
            }
        }
    }

    /// Ground steering shared by `Ground` / `Amphibious` (on land) /
    /// `WallClimb` navigation: 1-block auto-jump and optional drop refusal.
    fn ground_navigation_step(
        &self,
        ai: &mut metavox_entity::MobAi,
        pos: &metavox_entity::Position,
        vel: &mut metavox_entity::Velocity,
        on_ground: bool,
        hspeed: f64,
    ) {
        if hspeed < 1e-4 {
            return;
        }
        let sw = self.shared_world.read().unwrap();
        let ground_here = sw.heightmap.ground_y(pos.x, pos.z);
        let step = 1.2_f64.max(hspeed);
        let ax = pos.x + vel.x / step;
        let az = pos.z + vel.z / step;
        let ground_ahead = sw.heightmap.ground_y(ax, az);
        // MC `MobNavigation.canPassThrough` + `JumpControl` + `Mob.jumpFromGround`
        // (jumpPower 0.42): a step up to 1 block ahead is cleared by jumping.
        if on_ground
            && ai.jump_cooldown <= 0
            && ground_ahead > ground_here + 0.05
            && ground_ahead <= ground_here + 1.2
        {
            vel.y = 0.42;
            ai.jump_cooldown = 10; // MC `JumpControl.jumpDuration`
        }
        // MC `GroundPathNavigation.isStableDestination`: refuse headings that
        // drop more than one block (avoid walking off ledges). Side
        // candidates approximate the pathfinder's around-the-edge reroute:
        // probe ±45°/±90° headings and pick the closest safe one (smallest
        // rotation from the original heading, then smallest drop).
        if ai.avoid_drops && ground_ahead < ground_here - 1.25 {
            let (hx, hz) = (vel.x / hspeed, vel.z / hspeed);
            let mut best: Option<(f64, f64, [f64; 2])> = None; // (|angle|, drop, dir)
            for ang in [0.78539816f64, -0.78539816, 1.5707963, -1.5707963] {
                let (sin_a, cos_a) = ang.sin_cos();
                let (rx, rz) = (hx * cos_a - hz * sin_a, hx * sin_a + hz * cos_a);
                let g = sw.heightmap.ground_y(pos.x + rx, pos.z + rz);
                let drop = (ground_here - g).max(0.0);
                if drop <= 1.25
                    && best
                        .map(|(ba, bd, _)| ang.abs() < ba - 1e-9 || (ang.abs() < ba + 1e-9 && drop < bd))
                        .unwrap_or(true)
                {
                    best = Some((ang.abs(), drop, [rx, rz]));
                }
            }
            if let Some((_, _, dir)) = best {
                vel.x = dir[0] * hspeed;
                vel.z = dir[1] * hspeed;
            } else {
                // No safe heading — MC would fail the path; the mob waits
                // for the goal to re-roll.
                vel.x = 0.0;
                vel.z = 0.0;
            }
        }
    }

    pub(super) fn tick_mob_ai(&mut self) {
        use metavox_entity::{
            calculate_wander_target, move_toward, ActiveGoal, GoalType, JavaRandom,
        };

        let player = self.player_entity;
        let (player_pos, player_alive) = player
            .and_then(|p| self.entity_world.world.get::<metavox_entity::Position>(p).copied())
            .map(|pp| {
                let alive = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(player.unwrap())
                    .map(|h| !h.is_dead())
                    .unwrap_or(false);
                (Some(pp), alive)
            })
            .unwrap_or((None, false));
        let player_eye = player_pos.map(|p| [p.x, p.y + 1.62, p.z]);
        let player_in_water =
            player_pos.as_ref().map(|p| self.in_water_at(p)).unwrap_or(false);
        let daytime = self.is_daytime();
        let peaceful = self.difficulty == "peaceful";
        let hard = self.difficulty == "hard";

        let mut ai_updates: Vec<(metavox_entity::Entity, metavox_entity::MobAi)> = Vec::new();
        let mut vel_updates: Vec<(metavox_entity::Entity, metavox_entity::Velocity)> = Vec::new();
        let mut swell_updates: Vec<(metavox_entity::Entity, f32)> = Vec::new();
        let mut player_attacks: Vec<(metavox_entity::Entity, f32)> = Vec::new();
        // Mob-vs-mob melee hits: (attacker, target, damage) — MC
        // MeleeAttackGoal against non-player targets (wolf prey/skeletons).
        let mut mob_attacks: Vec<(
            metavox_entity::Entity,
            metavox_entity::Entity,
            f32,
        )> = Vec::new();
        // MC `RamTarget` goat ram knockback: (victim, strength, dx, dz);
        // applied after the AI loop (the loop holds the world borrow).
        let mut goat_knockbacks: Vec<(metavox_entity::Entity, f64, f64, f64)> =
            Vec::new();
        // MC `ShootTongue` CATCH_ANIMATION pull: (target, velocity toward
        // the frog at 0.75 speed).
        let mut frog_tongue_pulls: Vec<(metavox_entity::Entity, [f64; 3])> =
            Vec::new();
        // MC `TryLaySpawnOnWaterNearLand`: frogspawn block positions to
        // place + schedule after the loop (needs `&mut tick_scheduler`).
        let mut frogspawn_places: Vec<[i32; 3]> = Vec::new();
        // MC `Goat.dropHorn`: goat positions where a shed horn item spawns.
        let mut goat_horn_drops: Vec<metavox_entity::Position> = Vec::new();
        let mut arrow_spawns: Vec<([f64; 3], [f64; 3], metavox_entity::Entity)> = Vec::new();
        // Snow Golem snowballs (MC performRangedAttack) — same flight model.
        let mut snowball_spawns: Vec<([f64; 3], [f64; 3], metavox_entity::Entity)> = Vec::new();
        // Breeze wind charges (MC BreezeShoot) — knockback projectile.
        let mut wind_charge_spawns: Vec<([f64; 3], [f64; 3], metavox_entity::Entity)> = Vec::new();
        // Witch splash potions (MC Witch.performRangedAttack) — same flight
        // model, splash effects (`ThrownSplashPotion.onHitAsPotion`) on hit.
        // The PotionKind rides along for the area resolution.
        let mut witch_potion_spawns: Vec<(
            [f64; 3],
            [f64; 3],
            metavox_entity::Entity,
            metavox_entity::PotionKind,
        )> = Vec::new();
        // MC `Witch.aiStep`: effects applied when the witch finishes drinking a
        // potion (`potionContents.forEachEffect(this::addEffect, 1.0)`);
        // resolved after the loop (needs a world write).
        let mut witch_drink_applies: Vec<(
            metavox_entity::Entity,
            metavox_entity::PotionKind,
        )> = Vec::new();
        // Ghast fireballs (MC GhastShootFireballGoal → LargeFireball).
        let mut fireball_spawns: Vec<([f64; 3], [f64; 3], metavox_entity::Entity)> = Vec::new();
        // Blaze small fireballs (MC BlazeAttackGoal → SmallFireball).
        let mut small_fireball_spawns: Vec<([f64; 3], [f64; 3], metavox_entity::Entity)> =
            Vec::new();
        // Shulker bullets (MC `ShulkerAttackGoal` → `ShulkerBullet`): the
        // bullet homes on the target entity, so we carry (spawn eye, owner,
        // target entity, attach-face axis) and let
        // `shulker_select_next_direction` pick the initial flight path at
        // spawn (the axis excludes the wall the shulker is attached to).
        let mut shulker_bullet_spawns: Vec<([f64; 3], metavox_entity::Entity, metavox_entity::Entity, Option<usize>)> =
            Vec::new();
        let mut creeper_explodes: Vec<(metavox_entity::Entity, [f64; 3])> = Vec::new();
        let mut burn_targets: Vec<metavox_entity::Entity> = Vec::new();
        // MC `NeutralMob` persistent-anger countdown (Enderman, untamed wolf).
        let mut enderman_angry_updates: Vec<(metavox_entity::Entity, i32)> = Vec::new();
        // MC `PolarBearHurtByTargetGoal.alertOthers`: hurt cubs alert nearby
        // adult bears. Collected as cub positions, resolved after the loop.
        let mut polar_bear_alerts: Vec<[f64; 3]> = Vec::new();
        // Deferred Enderman teleports (random when stared at close,
        // towards-the-player when far): resolved after the query loop so the
        // mutable `level_random` borrow doesn't fight the MobAi iterator.
        // `None` = random teleport, `Some(pos)` = teleportTowards(pos).
        let mut enderman_teleports: Vec<(metavox_entity::Entity, Option<metavox_entity::Position>)> =
            Vec::new();
        // MC `Ravager.blockedByItem` recoil: (ravager, player) whose melee
        // was shield-blocked — resolved after the loop (50% stun self 40 /
        // 50% strongKnockback the ravager back).
        let mut ravager_blocked: Vec<(metavox_entity::Entity, metavox_entity::Entity)> =
            Vec::new();
        // MC `Ravager.roar` (Ravager.java:237-264): (ravager, position) whose
        // roar fired this tick (roarTick == 10); living entities in the
        // 4.0-inflated bounding box take 6.0 mob-attack damage (non-illagers)
        // + strongKnockback (non-players).
        let mut ravager_roars: Vec<(metavox_entity::Entity, metavox_entity::Position)> =
            Vec::new();
        // MC `Ravager.aiStep` horizontal-collision leaf destruction: leaf
        // blocks to set to air (mobGriefing), resolved after the loop.
        let mut ravager_leaf_destroy: Vec<[i32; 3]> = Vec::new();
        // MC `Ravager.doHurtTarget` melee knockback (ATTACK_KNOCKBACK 1.5):
        // (ravager, victim) — applied after the loop.
        let mut ravager_melee_knockbacks: Vec<(
            metavox_entity::Entity,
            metavox_entity::Entity,
        )> = Vec::new();
        // MC `Creaking.tick` (Creaking.java:254-290): a heart-bound creaking
        // whose heart no longer protects it dies (`setHealth(0)`) — resolved
        // after the loop (world write).
        let mut creaking_heartless: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Creaking.checkCanMove` sound transitions (CREAKING_ACTIVATE /
        // CREAKING_DEACTIVATE / CREAKING_FREEZE / CREAKING_UNFREEZE → the
        // 12-event Ambient slot), resolved after the loop.
        let mut creaking_ai_sounds: Vec<metavox_entity::Entity> = Vec::new();
        // MC Sniffer state-transition sounds (SNIFFER_HAPPY / SNIFFER_SCENTING
        // / SNIFFER_SNIFFING / SNIFFER_DIGGING_STOP / SNIFFER_DROP_SEED → the
        // Ambient slot), resolved after the loop.
        let mut sniffer_state_sounds: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Sniffer.dropSeed`: (spawn position, item) — a dig that reached
        // DATA_DROP_SEED_AT_TICK drops one SNIFFER_DIGGING gift-loot roll
        // (uniform torchflower_seeds / pitcher_pod) at the head block.
        let mut sniffer_seed_drops: Vec<(metavox_entity::Position, &'static str)> = Vec::new();
        // MC Camel pose/dash state sounds (CAMEL_SIT / CAMEL_STAND /
        // CAMEL_DASH_READY → the Ambient slot), resolved after the loop.
        let mut camel_sounds: Vec<metavox_entity::Entity> = Vec::new();
        // MC Armadillo state sounds (ARMADILLO_ROLL / ARMADILLO_LAND /
        // ARMADILLO_PEEK / ARMADILLO_UNROLL_START / ARMADILLO_UNROLL_FINISH /
        // ARMADILLO_SCUTE_DROP → the Ambient slot), resolved after the loop.
        let mut armadillo_sounds: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Armadillo.customServerAiStep` ARMADILLO_SHED gift drop (1 scute
        // every 6000-12000 ticks), resolved after the loop.
        let mut armadillo_scute_drops: Vec<metavox_entity::Position> = Vec::new();
        // MC `Armadillo.rollUp` `resetLove`, resolved after the loop.
        let mut armadillo_love_resets: Vec<metavox_entity::Entity> = Vec::new();

        // Snapshot of every entity for FollowParentGoal scanning
        // (MC `level.getEntitiesOfClass(animal.getClass(), inflate(8,4,8))`).
        let animal_scan: Vec<(
            metavox_entity::Entity,
            metavox_entity::EntityType,
            metavox_entity::Position,
            bool,
        )> = self
            .entity_world
            .world
            .query2::<metavox_entity::EntityType, metavox_entity::Position>()
            .map(|(e, (et, p))| {
                let baby = self
                    .entity_world
                    .world
                    .get::<metavox_entity::AgeState>(e)
                    .map(|a| a.is_baby())
                    .unwrap_or(false);
                (e, *et, *p, baby)
            })
            .collect();
        // Snapshot of item entities for Allay pickup (MC `GoToWantedItem`
        // scans `level.getEntitiesOfClass(ItemEntity.class, ...)` within 32).
        let item_scan: Vec<(
            metavox_entity::Entity,
            metavox_core::item::ItemId,
            metavox_entity::Position,
        )> = self
            .entity_world
            .world
            .query2::<metavox_entity::ItemEntity, metavox_entity::Position>()
            .filter_map(|(e, (it, p))| it.item.clone().map(|id| (e, id, *p)))
            .collect();
        let mut teleport_updates: Vec<(metavox_entity::Entity, metavox_entity::Position)> =
            Vec::new();
        // LookAtPlayerGoal / RandomLookAroundGoal idle orientation.
        let mut look_updates: Vec<(metavox_entity::Entity, f32)> = Vec::new();
        // MC `LookControl.tick` target-facing: a stationary mob with an
        // attack target turns to face it at `yMaxRotSpeed` 10°/tick
        // (`Mth.rotateTowards`), applied separately from the lerp-based
        // idle look so the turn rate matches MC.
        let mut look_slow_updates: Vec<(metavox_entity::Entity, f32)> = Vec::new();
        // MC `Parrot.hurtServer` → `setOrderedToSit(false)`: deferred sit
        // clears for hurt tamed parrots (world borrowed by the MobAi loop).
        let mut parrot_unsit: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Dolphin.HurtByTargetGoal.setAlertOthers`: hurt dolphin positions
        // broadcast to anger nearby dolphins within follow range.
        let mut dolphin_alerts: Vec<[f64; 3]> = Vec::new();
        // MC `DolphinSwimWithPlayerGoal`: player entities receiving Dolphins
        // Grace (100 ticks) applied after the loop.
        let mut dolphin_grace_players: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Shulker.tick` → `findNewAttachment` failure → `teleportSomewhere`
        // (resolved after the loop; the shulker's own block no longer has an
        // attachable face).
        let mut shulker_teleports: Vec<(metavox_entity::Entity, metavox_entity::Position)> =
            Vec::new();
        // MC dolphin dry-out damage (1.0/tick at 0 moistness).
        let mut dolphin_dry: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Llama.spit` → `LlamaSpit` projectiles spawned after the loop.
        let mut llama_spits: Vec<([f64; 3], [f64; 3], metavox_entity::Entity)> = Vec::new();
        // MC `LlamaHurtByTargetGoal`: after one spit revenge, clear target.
        let mut llama_did_spit_clear: Vec<metavox_entity::Entity> = Vec::new();
        // MC `HoglinBase.throwTarget` knockback (adults only, d2 = atkKnockback - kbr).
        let mut hoglin_knockbacks: Vec<(metavox_entity::Entity, metavox_entity::Entity)> =
            Vec::new();
        // MC Hoglin overworld conversion → Zoglin (300 ticks).
        let mut hoglin_conversions: Vec<metavox_entity::Entity> = Vec::new();
        // MC `AbstractHorse.aiStep` 1/900 heal 1.0 HP.
        let mut horse_heals: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Bee` persistent anger updates (positive = set, -1 = clear).
        let mut bee_angry_updates: Vec<(
            metavox_entity::Entity,
            metavox_entity::PersistentAnger,
        )> = Vec::new();
        // MC `Bee.timeSinceSting` death damage.
        let mut bee_sting_damage: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Bee.customServerAiStep` drown damage (1.0 after 20 ticks in water).
        let mut bee_drown_damage: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Bee.doHurtTarget` sting attack to targets (bee, target, damage).
        let mut bee_sting_attacks: Vec<(
            metavox_entity::Entity,
            metavox_entity::Entity,
            f32,
        )> = Vec::new();
        // MC `Endermite.limitedLifespan` 2-minute despawn.
        let mut endermite_despawns: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Vex.limitedLifeTicks` starve damage (1.0 per cycle).
        let mut vex_starve_damage: Vec<metavox_entity::Entity> = Vec::new();
        // MC `EvokerSummonSpellGoal.performSpellCasting`: evokers that cast
        // the summon spell; resolved after the loop (spawns 3 vexes).
        let mut evoker_vex_summoners: Vec<metavox_entity::Entity> = Vec::new();
        // MC `EvokerAttackSpellGoal` → `EvokerFangs`: (pos, delay, owner).
        let mut evoker_fangs_spawns: Vec<(
            [f64; 3],
            i32,
            metavox_entity::Entity,
        )> = Vec::new();
        // MC `EvokerWololoSpellGoal`: blue sheep to recolor red.
        let mut evoker_wololo_targets: Vec<metavox_entity::Entity> = Vec::new();
        // MC `CaveSpider.doHurtTarget` poison on melee hit.
        let mut cave_spider_poisons: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Husk.doHurtTarget`: HUNGER `140 * (int)effectiveDifficulty`.
        let mut husk_hungers: Vec<metavox_entity::Entity> = Vec::new();
        // MC `WitherSkeleton.doHurtTarget`: WITHER (200 ticks) on melee hit.
        let mut wither_skeleton_withers: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Zombie.doHurtTarget` (Zombie.java:324-337): an on-fire zombie
        // with an empty main hand ignites the victim for
        // `igniteForSeconds(2 * (int)f)` = 40·(int)f ticks. (target, ticks).
        let mut zombie_ignites: Vec<(metavox_entity::Entity, i32)> = Vec::new();
        // MC `BreakDoorGoal.tick` (`removeBlock` after 240 ticks): wooden
        // door blocks to remove (the paired half is cleared by `updateShape`).
        let mut door_breaks: Vec<[i32; 3]> = Vec::new();
        // MC `ElderGuardian.customServerAiStep`: MINING_FATIGUE(6000, amp 2)
        // to the player within 50 blocks every 1200 ticks.
        let mut elder_fatigue_players: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Silverfish.WakeUpFriendsGoal` call-for-help spawns.
        let mut silverfish_spawns: Vec<metavox_entity::Position> = Vec::new();
        // MC `Axolotl.playDead` regeneration heals.
        let mut axolotl_heals: Vec<metavox_entity::Entity> = Vec::new();
        // MC Piglin/PiglinBrute overworld → ZombifiedPiglin conversion
        // (`Piglin.CONVERSION_TIME` = 300 ticks).
        let mut piglin_conversions: Vec<metavox_entity::Entity> = Vec::new();
        // MC `PiglinAi.admireGoldItem` barter drops — spawned at the player
        // (needs `&mut level_random` for the weighted roll).
        let mut piglin_barters: Vec<metavox_entity::Position> = Vec::new();
        // MC `Allay.aiStep`: passive 1.0 heal every 10 ticks.
        let mut allay_heals: Vec<metavox_entity::Entity> = Vec::new();
        // MC `HappyGhast.continuousHeal`: 1.0 heal every 20 ticks in
        // clouds/precipitation, else every 600 ticks.
        let mut happy_ghast_heals: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Allay` state updates (held item, liked player, cooldowns).
        let mut allay_state_updates: Vec<(metavox_entity::Entity, metavox_entity::AllayState)> =
            Vec::new();
        // MC `GoAndGiveItemsToTarget`: (player, held stack) — the allay gives
        // its held item to the player (inventory add, leftover dropped).
        let mut allay_gives: Vec<(
            metavox_entity::Entity,
            metavox_core::item::ItemStack,
        )> = Vec::new();
        // MC `Allay` pickup: (allay, item entity) — decrement/remove the item.
        let mut allay_pickups: Vec<(metavox_entity::Entity, metavox_entity::Entity)> =
            Vec::new();
        // MC `Illusioner.BlindnessSpellGoal`: BLINDNESS(400, 0) on the player.
        let mut blindness_players: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Illusioner.MirrorSpellGoal`: INVISIBILITY(1200, 0) on itself.
        let mut illusioner_effects: Vec<metavox_entity::Entity> = Vec::new();
        // MC `Drowned.performRangedAttack` → `ThrownTrident` projectiles.
        let mut trident_spawns: Vec<([f64; 3], [f64; 3], metavox_entity::Entity)> = Vec::new();
        // MC `Zombie.doUnderWaterConversion` — zombie-family → Drowned.
        let mut zombie_drown_conversions: Vec<metavox_entity::Entity> = Vec::new();
        // Angry-speed +0.05 `SPEED_MODIFIER_ATTACKING` writes (adult
        // zombified piglins).
        let mut props_updates: Vec<(
            metavox_entity::Entity,
            metavox_entity::MobProperties,
        )> = Vec::new();
        // MC `ZombifiedPiglin.alertOthers` group-anger: (receiver, target,
        // angry-ticks) — spread by the alerted piglin's next tick.
        let mut piglin_alert_writes: Vec<(
            metavox_entity::Entity,
            Option<metavox_entity::Entity>,
            i32,
        )> = Vec::new();
        // Turtles that finished laying — MC `TurtleLayEggGoal.breed` calls
        // `setInLoveTime(600)` after placing the eggs. Applied post-loop.
        let mut lay_love: Vec<metavox_entity::Entity> = Vec::new();
        // MC `DragonStrafePlayerPhase` → `DragonFireball` projectiles.
        let mut dragon_fireball_spawns: Vec<(
            [f64; 3],
            [f64; 3],
            metavox_entity::Entity,
        )> = Vec::new();
        // MC `WitherBoss.customServerAiStep` side-head → `WitherSkull`
        // projectiles (tick_arrows handles the 8.0 damage + Wither II).
        let mut wither_skull_spawns: Vec<(
            [f64; 3],
            [f64; 3],
            metavox_entity::Entity,
        )> = Vec::new();
        // MC `SonicBoom` (Warden): (warden, target) — 10.0 `sonicBoom`
        // damage (bypasses armor) + 2.5/0.5 knockback along the beam,
        // resolved after the loop (needs positions + mutable world).
        let mut sonic_boom_hits: Vec<(
            metavox_entity::Entity,
            metavox_entity::Entity,
        )> = Vec::new();
        // MC `Warden.applyDarknessAround`: players within 20 blocks that
        // receive DARKNESS (260 ticks) when the warden is angry.
        let mut warden_darkness_players: Vec<metavox_entity::Entity> = Vec::new();
        // MC `EnderDragon` SITTING_FLAMING breath: (position, dragon) —
        // spawns a `dragon_breath` AreaEffectCloud (radius 5, INSTANT_DAMAGE).
        let mut dragon_breath_spawns: Vec<([f64; 3], metavox_entity::Entity)> =
            Vec::new();
        // MC `Warden` `Digging` completion — the warden digs down and
        // despawns (world write after the loop).
        let mut warden_dig_despawns: Vec<metavox_entity::Entity> = Vec::new();
        // MC `DragonDeathPhase`: DYING reached the podium → health 0, which
        // the generic death pipeline (tick_death_drops: 12000 XP) resolves.
        let mut dragon_deaths: Vec<metavox_entity::Entity> = Vec::new();
        // MC `WitherBoss.customServerAiStep` spawn explosion (power 7) when
        // the 220-tick invulnerability ends.
        let mut wither_explosions: Vec<(metavox_entity::Entity, [f64; 3])> =
            Vec::new();
        // MC `WitherBoss.destroyBlocksTick` / dash block destruction:
        // `canDestroy` blocks (non-air) in the wither's box.
        let mut wither_block_destroys: Vec<[i32; 3]> = Vec::new();
        let mut wither_heal: Vec<metavox_entity::Entity> = Vec::new();

        for (entity, (ai, pos)) in self
            .entity_world
            .world
            .query2::<metavox_entity::MobAi, metavox_entity::Position>()
        {
            let Some(base_props) = self
                .entity_world
                .world
                .get::<metavox_entity::MobProperties>(entity)
            else {
                continue;
            };
            let mut props = base_props.clone();
            // MC recomputes attribute values every tick from the base plus the
            // `MobEffect.AttributeTemplate` modifiers (attribute modification
            // is transient — never persisted to the attribute's base value).
            // Speed/Slowness are `AddMultipliedTotal` on movement_speed and
            // Strength/Weakness are `AddValue` on attack_damage; all terms in
            // an operation group add, so sum them then apply once.
            if let Some(fx) = self
                .entity_world
                .world
                .get::<metavox_entity::ActiveEffects>(entity)
            {
                let mut speed_mult = 1.0f64;
                if let Some(inst) = fx.get(metavox_entity::EffectType::Speed) {
                    speed_mult += 0.2 * (inst.amplifier + 1) as f64;
                }
                if let Some(inst) = fx.get(metavox_entity::EffectType::Slowness) {
                    speed_mult -= 0.15 * (inst.amplifier + 1) as f64;
                }
                if speed_mult != 1.0 {
                    props.speed = (base_props.speed * speed_mult).max(0.0);
                }
                let mut damage_add = 0.0f32;
                if let Some(inst) = fx.get(metavox_entity::EffectType::Strength) {
                    damage_add += 3.0 * (inst.amplifier + 1) as f32;
                }
                if let Some(inst) = fx.get(metavox_entity::EffectType::Weakness) {
                    damage_add -= 4.0 * (inst.amplifier + 1) as f32;
                }
                if damage_add != 0.0 {
                    props.attack_damage = (base_props.attack_damage + damage_add).max(0.0);
                }
            }
            let etype = self
                .entity_world
                .world
                .get::<metavox_entity::EntityType>(entity)
                .copied()
                .unwrap_or(metavox_entity::EntityType::Zombie);
            let on_ground = self
                .entity_world
                .world
                .get::<metavox_entity::OnGround>(entity)
                .map(|o| o.0)
                .unwrap_or(false);

            let mut ai = ai.clone();
            ai.tick(1.0 / 20.0);
            if ai.attack_cooldown > 0 {
                ai.attack_cooldown -= 1;
            }
            // Brain-driven mobs (axolotls) — `tick_brains` ran before this
            // loop and owns their targeting/movement/play-dead; the legacy
            // goal branches below must not double-drive them.
            let brain_driven = self
                .entity_world
                .world
                .get::<metavox_entity::Brain>(entity)
                .is_some();

            let mob_eye = [pos.x, pos.y + Self::eye_height(etype), pos.z];

            // MC `Zombie.tick` (Zombie.java:206-250): while alive, eyes in
            // water accumulate `inWaterTime`; at 600 →
            // `startUnderWaterConversion(300)`; the countdown reaching < 0 →
            // `doUnderWaterConversion` (→ Drowned, level event 1040). Only
            // Zombie and Husk keep `convertsInWater() = true`; Drowned,
            // ZombieVillager and ZombifiedPiglin override it to false.
            if matches!(
                etype,
                metavox_entity::EntityType::Zombie
                    | metavox_entity::EntityType::Husk
            ) {
                if ai.zombie_conversion_time >= 0 {
                    ai.zombie_conversion_time -= 1;
                    if ai.zombie_conversion_time < 0 {
                        zombie_drown_conversions.push(entity);
                    }
                } else {
                    let eye_in_water = {
                        let sw = self.shared_world.read().unwrap();
                        sw.world
                            .block_at(
                                mob_eye[0].floor() as i32,
                                mob_eye[1].floor() as i32,
                                mob_eye[2].floor() as i32,
                            )
                            .block_id
                            .0
                            == metavox_worldgen::blocks::WATER.0
                    };
                    if eye_in_water {
                        ai.zombie_in_water_time += 1;
                        if ai.zombie_in_water_time >= 600 {
                            ai.zombie_conversion_time = 300;
                        }
                    } else {
                        ai.zombie_in_water_time = -1;
                    }
                }
            }

            // ── Target acquisition ──
            // Enderman is a neutral mob (MC `NeutralMob`): it only targets a
            // player that stares at it (`EnderMan.isBeingStaredBy` →
            // EndermanLookForPlayerGoal) or hurts it (HurtByTargetGoal).
            if etype == metavox_entity::EntityType::Enderman && !peaceful {
                let mut angry = self
                    .entity_world
                    .world
                    .get::<metavox_entity::PersistentAnger>(entity)
                    .map(|a| a.0)
                    .unwrap_or(0);
                let hurt = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(entity)
                    .map(|h| h.hurt_time)
                    .unwrap_or(0)
                    > 0;
                let stared = player_alive && self.player_is_staring_at(mob_eye);
                if angry <= 0 && player_alive && (stared || hurt) {
                    // MC `PERSISTENT_ANGER_TIME` = 20-39 s (400-780 ticks).
                    angry = 400 + self.level_random.next_int(381);
                }
                let mut target = if angry > 0 && player_alive {
                    player
                } else {
                    None
                };
                // MC `NearestAttackableTargetGoal<>(Endermite, mustSee=true,
                // nearbyOnly=false)` (goal 3): a calm enderman targets the
                // nearest visible endermite within FOLLOW_RANGE (64).
                if target.is_none() {
                    let mut best: Option<(metavox_entity::Entity, f64)> = None;
                    for (other, ot, op, _) in &animal_scan {
                        if *ot != metavox_entity::EntityType::Endermite {
                            continue;
                        }
                        if self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(*other)
                            .map(|h| h.is_dead())
                            .unwrap_or(true)
                        {
                            continue;
                        }
                        let dx = op.x - pos.x;
                        let dy = op.y - pos.y;
                        let dz = op.z - pos.z;
                        let d = dx * dx + dy * dy + dz * dz;
                        if d > props.follow_range * props.follow_range
                            || !self.has_line_of_sight(
                                mob_eye,
                                [op.x, op.y + Self::eye_height(*ot), op.z],
                            )
                        {
                            continue;
                        }
                        if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                            best = Some((*other, d));
                        }
                    }
                    target = best.map(|(te, _)| te);
                }
                // MC `Mob.setTarget` (EnderMan.java:116-139): the
                // `targetChangeTime` is set to `tickCount` when a non-null
                // target is assigned and to 0 when the target is dropped.
                if target != ai.target {
                    ai.enderman_target_change_time = if target.is_some() {
                        ai.tick_count
                    } else {
                        0
                    };
                }
                ai.target = target;
                // MC `EnderMan.customServerAiStep` (EnderMan.java:207-218):
                // bright daylight (`isBrightOutside` = `skyDarken < 4` — day,
                // rain's +3 still bright, thunder's +5 not), 600 ticks since
                // the last `setTarget`, `lightLevelDependentMagicValue` > 0.5,
                // sky overhead, and `nextFloat()*30 < (f-0.4)*2` → drop the
                // target (anger clears next `updatePersistentAnger`) and
                // teleport away.
                let bright_outside = daytime && !self.weather.thundering;
                if bright_outside
                    && ai.tick_count >= ai.enderman_target_change_time + 600
                {
                    let f = self.light_magic_value(mob_eye);
                    let can_see_sky = {
                        let sw = self.shared_world.read().unwrap();
                        sw.heightmap.height_at(
                            pos.x.floor() as i32,
                            pos.z.floor() as i32,
                        ) <= pos.y.floor() as i32
                    };
                    if f > 0.5
                        && can_see_sky
                        && self.level_random.next_float() * 30.0 < (f - 0.4) * 2.0
                    {
                        angry = 0;
                        ai.target = None;
                        ai.enderman_target_change_time = 0;
                        enderman_teleports.push((entity, None));
                    }
                }
                if angry > 0 {
                    angry -= 1;
                }
                enderman_angry_updates.push((entity, angry));
            } else if etype == metavox_entity::EntityType::ZombifiedPiglin && !peaceful {
                // MC `ZombifiedPiglin` is a `NeutralMob`: passive until hurt,
                // then angry for `PERSISTENT_ANGER_TIME` (20-39 s = 400-780
                // ticks). `updatePersistentAnger` (NeutralMob.java:62) starts
                // the timer whenever the mob has a target; here the
                // `hurt_time` proxy stands in for the attacker.
                let mut angry = self
                    .entity_world
                    .world
                    .get::<metavox_entity::PersistentAnger>(entity)
                    .map(|a| a.0)
                    .unwrap_or(0);
                let hurt = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(entity)
                    .map(|h| h.hurt_time)
                    .unwrap_or(0)
                    > 0;
                if angry <= 0 && player_alive && hurt {
                    angry = 400 + self.level_random.next_int(381);
                }
                let target = if angry > 0 && player_alive { player } else { None };
                // MC `setTarget` (ZombifiedPiglin.java:154-161): acquiring a
                // target from null samples `FIRST_ANGER_SOUND_DELAY` and
                // `ticksUntilNextAlert = ALERT_INTERVAL` (4-6 s = 80-120).
                // `maybeAlertOthers` (122-132): with the countdown at 0 and a
                // visible target, spread the target to nearby idle piglins.
                if target.is_some() {
                    if !ai.piglin_target_prev {
                        ai.piglin_alert_ticks = 80 + self.level_random.next_int(41);
                    } else if ai.piglin_alert_ticks <= 0 {
                        if player_alive {
                            if self.has_line_of_sight(
                                mob_eye,
                                player_eye.unwrap_or(mob_eye),
                            ) {
                                // MC `alertOthers` (134-147): every other
                                // zombified piglin in a FOLLOW_RANGE (35) × 10
                                // × FOLLOW_RANGE box with no target (and not
                                // allied — no teams in metavox) gets this
                                // piglin's target; `startPersistentAngerTimer`
                                // runs on their next `updatePersistentAnger`.
                                let follow = 35.0;
                                let mut receivers: Vec<metavox_entity::Entity> =
                                    Vec::new();
                                for (other, (oai, opos)) in self
                                    .entity_world
                                    .world
                                    .query2::<metavox_entity::MobAi, metavox_entity::Position>()
                                {
                                    if other == entity {
                                        continue;
                                    }
                                    let ot = self
                                        .entity_world
                                        .world
                                        .get::<metavox_entity::EntityType>(other)
                                        .copied();
                                    if ot != Some(metavox_entity::EntityType::ZombifiedPiglin) {
                                        continue;
                                    }
                                    if oai.target.is_some() {
                                        continue;
                                    }
                                    let dx = opos.x - pos.x;
                                    let dy = opos.y - pos.y;
                                    let dz = opos.z - pos.z;
                                    if dx * dx + dz * dz <= follow * follow
                                        && dy.abs() <= 10.0
                                    {
                                        receivers.push(other);
                                    }
                                }
                                for r in receivers {
                                    piglin_alert_writes
                                        .push((r, player, 400 + self.level_random.next_int(381)));
                                }
                            }
                        }
                        ai.piglin_alert_ticks = 80 + self.level_random.next_int(41);
                    } else {
                        ai.piglin_alert_ticks -= 1;
                    }
                } else {
                    ai.piglin_alert_ticks = 0;
                }
                ai.piglin_target_prev = target.is_some();
                ai.target = target;
                // MC `customServerAiStep` (ZombifiedPiglin.java:91-102):
                // angry adults get +0.05 `SPEED_MODIFIER_ATTACKING`
                // (MovementSpeed 0.23 → 0.28); removed when calm.
                let is_baby = self
                    .entity_world
                    .world
                    .get::<metavox_entity::AgeState>(entity)
                    .map(|a| a.is_baby())
                    .unwrap_or(false);
                if angry > 0 && !is_baby && !ai.piglin_speed_boosted {
                    let mut p = base_props.clone();
                    p.speed += 0.05;
                    props_updates.push((entity, p));
                    ai.piglin_speed_boosted = true;
                } else if angry <= 0 && ai.piglin_speed_boosted {
                    let mut p = base_props.clone();
                    p.speed -= 0.05;
                    props_updates.push((entity, p));
                    ai.piglin_speed_boosted = false;
                }
                if angry > 0 {
                    angry -= 1;
                }
                enderman_angry_updates.push((entity, angry));
            } else if etype == metavox_entity::EntityType::Silverfish {
                // MC `Silverfish.WakeUpFriendsGoal.notifyHurt`: start 20-tick
                // timer that spawns an ally from nearby infested block.
                let hurt = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(entity)
                    .map(|h| h.hurt_time)
                    .unwrap_or(0)
                    > 0;
                if hurt && ai.silverfish_call_help == 0 {
                    ai.silverfish_call_help = 20;
                }
            } else if etype == metavox_entity::EntityType::Axolotl {
                // MC `Axolotl.hurtServer`: 1/3 chance to play dead for 200 ticks
                // when hurt in water, with bonus chance if HP < 50%.
                // (Brain-driven axolotls roll this in `damage_mob` instead.)
                let hurt = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(entity)
                    .map(|h| h.hurt_time > 0)
                    .unwrap_or(false);
                let hp_pct = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(entity)
                    .map(|h| h.current as f64 / h.max as f64)
                    .unwrap_or(1.0);
                let in_water = {
                    let sw = self.shared_world.read().unwrap();
                    sw.world
                        .block_at(
                            pos.x.floor() as i32,
                            pos.y.floor() as i32,
                            pos.z.floor() as i32,
                        )
                        .block_id
                        .0
                        == metavox_worldgen::blocks::WATER.0
                };
                if !brain_driven && hurt && in_water && ai.axolotl_playing_dead == 0 {
                    let roll = self.level_random.next_int(3);
                    if roll == 0 || (hp_pct < 0.5 && self.level_random.next_int(3) < 2) {
                        ai.axolotl_playing_dead = 200;
                    }
                }
            } else if etype == metavox_entity::EntityType::IronGolem {
                // MC `IronGolem` target goal 3 (`NearestAttackableTargetGoal<Mob>`,
                // IronGolem.java:78 — randomInterval 5, `reducedTickDelay` = 3
                // server ticks; `canUse` re-rolls with probability 1/interval
                // each tick): hunt the nearest hostile mob, excluding creepers
                // (MC predicate). `findTarget` uses
                // `TargetingConditions.forCombat()` whose `checkLineOfSight`
                // requires the eye-to-eye raycast (`Sensing.hasLineOfSight` →
                // `Mob.hasLineOfSight` → `level.clip`), and
                // `TargetGoal.canContinueToUse` (TargetGoal.java:40-76) drops
                // the target when it dies or leaves `FOLLOW_RANGE`; the goal
                // then stops and `canUse` re-rolls immediately, so an invalid
                // target is re-scanned without waiting for the interval.
                // DefendVillageTargetGoal + HurtByTargetGoal are approximated
                // by the same hostile scan (1.21.11 `HurtByTargetGoal` is
                // event-driven — a `lastHurtByMobTimestamp` change — so the
                // ≤3-tick re-roll latency stands in for it).
                ai.retarget_timer -= 1;
                // MC `TargetGoal.canContinueToUse`: `!isAlive()` or
                // `distanceToSqr > followRange²` → false → stop → re-roll.
                let target_ok = if let Some(t) = ai.target {
                    let alive = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(t)
                        .map(|h| !h.is_dead())
                        .unwrap_or(false);
                    let in_range = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Position>(t)
                        .map(|tp| {
                            let dx = tp.x - pos.x;
                            let dz = tp.z - pos.z;
                            dx * dx + dz * dz <= props.follow_range * props.follow_range
                        })
                        .unwrap_or(false);
                    alive && in_range
                } else {
                    false
                };
                if ai.retarget_timer <= 0 || !target_ok {
                    ai.retarget_timer = 3;
                    ai.target = None;
                    let mut best: Option<(metavox_entity::Entity, f64)> = None;
                    for (te, ttype, tpos, _baby) in &animal_scan {
                        if *te == entity {
                            continue;
                        }
                        if *ttype == metavox_entity::EntityType::Creeper {
                            continue;
                        }
                        let hostile = self
                            .entity_world
                            .world
                            .get::<metavox_entity::MobProperties>(*te)
                            .map(|p| p.is_hostile)
                            .unwrap_or(false);
                        if !hostile {
                            continue;
                        }
                        let alive = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(*te)
                            .map(|h| !h.is_dead())
                            .unwrap_or(false);
                        if !alive {
                            continue;
                        }
                        let dx = tpos.x - pos.x;
                        let dz = tpos.z - pos.z;
                        let d2 = dx * dx + dz * dz;
                        if d2 > props.follow_range * props.follow_range {
                            continue;
                        }
                        // MC `TargetingConditions` `checkLineOfSight`: the
                        // eye-to-eye block raycast (`Mob.hasLineOfSight`).
                        if !self.has_line_of_sight(
                            mob_eye,
                            [tpos.x, tpos.y + Self::eye_height(*ttype), tpos.z],
                        ) {
                            continue;
                        }
                        if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                            best = Some((*te, d2));
                        }
                    }
                    if let Some((te, _)) = best {
                        ai.target = Some(te);
                    }
                }
            } else if etype == metavox_entity::EntityType::Wolf && !peaceful {
                // MC Wolf targetSelector (priority order): 1 OwnerHurtByTargetGoal,
                // 2 OwnerHurtTargetGoal (owner damage tracking deferred),
                // 3 HurtByTargetGoal (hurt_time proxy), 4 angry-at-player,
                // 5/6 NonTameRandomTargetGoal prey, 7 skeleton hunt.
                let tamed = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Tamed>(entity)
                    .map(|t| t.owner.is_some())
                    .unwrap_or(false);
                let mut angry = self
                    .entity_world
                    .world
                    .get::<metavox_entity::PersistentAnger>(entity)
                    .map(|a| a.0)
                    .unwrap_or(0);
                let hurt = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(entity)
                    .map(|h| h.hurt_time)
                    .unwrap_or(0)
                    > 0;
                // MC `Wolf.hurt`: an untamed wolf becomes angry at its attacker.
                if !tamed && hurt && angry <= 0 && player_alive {
                    angry = 400 + self.level_random.next_int(381); // 20-39 s
                }

                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10; // MC randomInterval = 10
                    ai.target = None;
                    // Goal 4: angry wolves hunt the player (mustSee).
                    if angry > 0 && player_alive {
                        let pp = player_pos.unwrap();
                        let dx = pp.x - pos.x;
                        let dz = pp.z - pos.z;
                        if dx * dx + dz * dz <= props.follow_range * props.follow_range
                            && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        {
                            ai.target = player;
                        }
                    }
                    // Goals 5-7: nearest prey / skeleton within follow range
                    // (mustSee = false for both in MC).
                    if ai.target.is_none() {
                        let mut best: Option<(metavox_entity::Entity, f64)> = None;
                        for (te, ttype, tpos, baby) in &animal_scan {
                            if *te == entity {
                                continue;
                            }
                            let prey = !tamed
                                && (matches!(
                                    ttype,
                                    metavox_entity::EntityType::Sheep
                                        | metavox_entity::EntityType::Rabbit
                                        | metavox_entity::EntityType::Fox
                                ) || (*ttype == metavox_entity::EntityType::Turtle && *baby));
                            let skeleton = matches!(
                                ttype,
                                metavox_entity::EntityType::Skeleton
                                    | metavox_entity::EntityType::Stray
                                    | metavox_entity::EntityType::WitherSkeleton
                                    | metavox_entity::EntityType::Bogged
                            );
                            if !prey && !skeleton {
                                continue;
                            }
                            let alive = self
                                .entity_world
                                .world
                                .get::<metavox_entity::Health>(*te)
                                .map(|h| !h.is_dead())
                                .unwrap_or(false);
                            if !alive {
                                continue;
                            }
                            let dx = tpos.x - pos.x;
                            let dz = tpos.z - pos.z;
                            let d2 = dx * dx + dz * dz;
                            if d2 > props.follow_range * props.follow_range {
                                continue;
                            }
                            if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                                best = Some((*te, d2));
                            }
                        }
                        if let Some((te, _)) = best {
                            ai.target = Some(te);
                        }
                    }
                }
                // Drop dead targets (MC target goals invalidate corpses).
                if let Some(t) = ai.target {
                    let alive = if Some(t) == player {
                        player_alive
                    } else {
                        self.entity_world
                            .world
                            .get::<metavox_entity::Health>(t)
                            .map(|h| !h.is_dead())
                            .unwrap_or(false)
                    };
                    if !alive {
                        ai.target = None;
                    }
                }
                if angry > 0 {
                    angry -= 1;
                }
                enderman_angry_updates.push((entity, angry));
            } else if etype == metavox_entity::EntityType::SnowGolem && !peaceful {
                // MC SnowGolem targetSelector: NearestAttackableTargetGoal(
                // Mob.class, 10, mustSee=true, `instanceof Enemy`).
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    ai.target = None;
                    let mut best: Option<(metavox_entity::Entity, f64)> = None;
                    for (te, ttype, tpos, _) in &animal_scan {
                        if *te == entity {
                            continue;
                        }
                        let enemy = self
                            .entity_world
                            .world
                            .get::<metavox_entity::MobProperties>(*te)
                            .map(|p| p.is_hostile)
                            .unwrap_or(false);
                        if !enemy {
                            continue;
                        }
                        let alive = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(*te)
                            .map(|h| !h.is_dead())
                            .unwrap_or(false);
                        if !alive {
                            continue;
                        }
                        let dx = tpos.x - pos.x;
                        let dz = tpos.z - pos.z;
                        let d2 = dx * dx + dz * dz;
                        if d2 > props.follow_range * props.follow_range {
                            continue;
                        }
                        let target_eye = [
                            tpos.x,
                            tpos.y + Self::eye_height(*ttype),
                            tpos.z,
                        ];
                        if !self.has_line_of_sight(mob_eye, target_eye) {
                            continue;
                        }
                        if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                            best = Some((*te, d2));
                        }
                    }
                    if let Some((te, _)) = best {
                        ai.target = Some(te);
                    }
                }
                if let Some(t) = ai.target {
                    let alive = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(t)
                        .map(|h| !h.is_dead())
                        .unwrap_or(false);
                    if !alive {
                        ai.target = None;
                    }
                }
            } else if etype == metavox_entity::EntityType::PolarBear && !peaceful {
                // MC `PolarBear` (NeutralMob): `PolarBearHurtByTargetGoal`
                // retaliation + `PolarBearAttackPlayersGoal` cub defense.
                let baby = self
                    .entity_world
                    .world
                    .get::<metavox_entity::AgeState>(entity)
                    .map(|a| a.is_baby())
                    .unwrap_or(false);
                let mut angry = self
                    .entity_world
                    .world
                    .get::<metavox_entity::PersistentAnger>(entity)
                    .map(|a| a.0)
                    .unwrap_or(0);
                let hurt = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(entity)
                    .map(|h| h.hurt_time)
                    .unwrap_or(0)
                    > 0;
                // HurtByTargetGoal: become angry at the attacker (20-39 s).
                if hurt && angry <= 0 && player_alive {
                    angry = 400 + self.level_random.next_int(381);
                    // `start`: a hurt cub alerts nearby adults (`alertOthers`),
                    // then stops itself.
                    if baby {
                        polar_bear_alerts.push([pos.x, pos.y, pos.z]);
                    }
                }
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    ai.target = None;
                    // Goal 2 (cub defense): an adult targets the player while a
                    // cub is within `inflate(8,4,8)`; follow distance halved.
                    if !baby && player_alive {
                        let cub_nearby = animal_scan.iter().any(
                            |(te, ttype, tpos, cb)| {
                                *ttype == metavox_entity::EntityType::PolarBear
                                    && *cb
                                    && *te != entity
                                    && (tpos.x - pos.x).abs() <= 8.0
                                    && (tpos.z - pos.z).abs() <= 8.0
                                    && (tpos.y - pos.y).abs() <= 4.0
                            },
                        );
                        if cub_nearby {
                            let pp = player_pos.unwrap();
                            let dx = pp.x - pos.x;
                            let dz = pp.z - pos.z;
                            let follow = props.follow_range * 0.5;
                            if dx * dx + dz * dz <= follow * follow
                                && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                            {
                                ai.target = player;
                            }
                        }
                    }
                    // Goal 3 (angry): hunt the player while angry.
                    if ai.target.is_none() && angry > 0 && player_alive {
                        let pp = player_pos.unwrap();
                        let dx = pp.x - pos.x;
                        let dz = pp.z - pos.z;
                        if dx * dx + dz * dz <= props.follow_range * props.follow_range
                            && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        {
                            ai.target = player;
                        }
                    }
                }
                if ai.target == player && !player_alive {
                    ai.target = None;
                }
                if angry > 0 {
                    angry -= 1;
                }
                enderman_angry_updates.push((entity, angry));
            } else if etype == metavox_entity::EntityType::Fox && !peaceful {
                // MC `Fox` target goals (`NearestAttackableTargetGoal`,
                // mustSee = false): RED hunts chicken/rabbit (goal 4, interval
                // 10) then fish (goal 6, interval 20); SNOW variant reversed.
                // metavox: single prey scan over all prey classes.
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    ai.target = None;
                    let mut best: Option<(metavox_entity::Entity, f64)> = None;
                    for (te, ttype, tpos, _) in &animal_scan {
                        if *te == entity {
                            continue;
                        }
                        let prey = matches!(
                            ttype,
                            metavox_entity::EntityType::Chicken
                                | metavox_entity::EntityType::Rabbit
                                | metavox_entity::EntityType::Cod
                                | metavox_entity::EntityType::Salmon
                                | metavox_entity::EntityType::TropicalFish
                        );
                        if !prey {
                            continue;
                        }
                        let alive = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(*te)
                            .map(|h| !h.is_dead())
                            .unwrap_or(false);
                        if !alive {
                            continue;
                        }
                        let dx = tpos.x - pos.x;
                        let dy = tpos.y - pos.y;
                        let dz = tpos.z - pos.z;
                        let d2 = dx * dx + dy * dy + dz * dz;
                        if d2 > props.follow_range * props.follow_range {
                            continue;
                        }
                        if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                            best = Some((*te, d2));
                        }
                    }
                    if let Some((te, _)) = best {
                        ai.target = Some(te);
                    }
                }
                // MC fox tick: a dead target clears the crouch/interest flags.
                if let Some(t) = ai.target {
                    let alive = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(t)
                        .map(|h| !h.is_dead())
                        .unwrap_or(false);
                    if !alive {
                        ai.target = None;
                        ai.fox_crouch = 0.0;
                        ai.fox_pouncing = false;
                    }
                }
            } else if etype == metavox_entity::EntityType::Dolphin && !peaceful {
                // MC Dolphin: baby never targets; hurt → target player + alert others.
                let baby = self
                    .entity_world
                    .world
                    .get::<metavox_entity::AgeState>(entity)
                    .map(|a| a.is_baby())
                    .unwrap_or(false);
                if baby {
                    ai.target = None;
                } else {
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    if hurt && player_alive && ai.target.is_none() {
                        ai.target = player;
                        dolphin_alerts.push([pos.x, pos.y, pos.z]);
                    }
                    if let Some(t) = ai.target {
                        let alive = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(t)
                            .map(|h| !h.is_dead())
                            .unwrap_or(false);
                        if !alive {
                            ai.target = None;
                        }
                    }
                }
            } else if matches!(
                etype,
                metavox_entity::EntityType::Llama
                    | metavox_entity::EntityType::TraderLlama
            ) && !peaceful
            {
                // MC `LlamaHurtByTargetGoal` + `LlamaAttackWolfGoal`.
                // Hurt → target player (one spit then disengage); also target
                // untamed wolves within reduced 4-block follow range.
                let tamed = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Tamed>(entity)
                    .is_some();
                let hurt = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(entity)
                    .map(|h| h.hurt_time > 0)
                    .unwrap_or(false);
                if hurt && player_alive && ai.target.is_none() && !ai.llama_did_spit {
                    ai.target = player;
                }
                if ai.target.is_none() {
                    // Scan for untamed wolves within 4 blocks (16 × 0.25 follow).
                    let mut best: Option<(metavox_entity::Entity, f64)> = None;
                    for (we, wtype, wpos, _) in &animal_scan {
                        if *wtype != metavox_entity::EntityType::Wolf {
                            continue;
                        }
                        let wtamed = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Tamed>(*we)
                            .is_some();
                        if wtamed {
                            continue;
                        }
                        let dx = wpos.x - pos.x;
                        let dy = wpos.y - pos.y;
                        let dz = wpos.z - pos.z;
                        let d2 = dx * dx + dy * dy + dz * dz;
                        if d2 < 16.0
                            && best.map(|(_, bd)| d2 < bd).unwrap_or(true)
                        {
                            best = Some((*we, d2));
                        }
                    }
                    if let Some((we, _)) = best {
                        ai.target = Some(we);
                    }
                }
                // After one spit revenge, clear target per MC
                // `LlamaHurtByTargetGoal.canContinueToUse`.
                if ai.llama_did_spit && ai.target == player {
                    llama_did_spit_clear.push(entity);
                }
                if let Some(t) = ai.target {
                    let alive = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(t)
                        .map(|h| !h.is_dead())
                        .unwrap_or(false);
                    if !alive {
                        ai.target = None;
                    }
                }
                // Tamed llamas: no targeting unless hurt.
                if tamed && !hurt {
                    ai.target = None;
                }
            } else if matches!(
                etype,
                metavox_entity::EntityType::Guardian
                    | metavox_entity::EntityType::ElderGuardian
            ) && !peaceful
            {
                // MC `NearestAttackableTargetGoal(LivingEntity, 10, mustSee)`
                // + `GuardianAttackSelector`: only players, squid (incl. glow
                // squid) and axolotls, and only beyond `distanceToSqr` 9.
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    ai.target = None;
                    let mut best: Option<(metavox_entity::Entity, f64)> = None;
                    if player_alive {
                        let pp = player_pos.unwrap();
                        let dx = pp.x - pos.x;
                        let dy = pp.y - pos.y;
                        let dz = pp.z - pos.z;
                        let d2 = dx * dx + dy * dy + dz * dz;
                        if d2 > 9.0
                            && d2 <= props.follow_range * props.follow_range
                            && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        {
                            best = Some((player.unwrap(), d2));
                        }
                    }
                    for (te, ttype, tpos, _) in &animal_scan {
                        if *te == entity {
                            continue;
                        }
                        if !matches!(
                            ttype,
                            metavox_entity::EntityType::Squid
                                | metavox_entity::EntityType::GlowSquid
                                | metavox_entity::EntityType::Axolotl
                        ) {
                            continue;
                        }
                        let alive = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(*te)
                            .map(|h| !h.is_dead())
                            .unwrap_or(false);
                        if !alive {
                            continue;
                        }
                        let dx = tpos.x - pos.x;
                        let dy = tpos.y - pos.y;
                        let dz = tpos.z - pos.z;
                        let d2 = dx * dx + dy * dy + dz * dz;
                        if d2 <= 9.0 || d2 > props.follow_range * props.follow_range {
                            continue;
                        }
                        let target_eye = [
                            tpos.x,
                            tpos.y + Self::eye_height(*ttype),
                            tpos.z,
                        ];
                        if !self.has_line_of_sight(mob_eye, target_eye) {
                            continue;
                        }
                        if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                            best = Some((*te, d2));
                        }
                    }
                    if let Some((te, _)) = best {
                        ai.target = Some(te);
                    }
                }
                if let Some(t) = ai.target {
                    let alive = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(t)
                        .map(|h| !h.is_dead())
                        .unwrap_or(false);
                    if !alive {
                        ai.target = None;
                        ai.guardian_beam = -100;
                    }
                }
            } else if etype == metavox_entity::EntityType::Goat && !peaceful {
                // MC `GoatAi`: `RAM_COOLDOWN_TICKS`/`LONG_JUMP_COOLDOWN_TICKS`
                // count down every tick (`CountDownCooldownTicks` in the CORE
                // activity); once the ram cooldown expires the RAM activity
                // picks the nearest visible non-goat living entity
                // (`RAM_TARGET_CONDITIONS`).
                if ai.goat_ram_cooldown == -1 {
                    ai.goat_ram_cooldown =
                        600 + self.level_random.next_int(5401);
                    ai.goat_jump_cooldown =
                        600 + self.level_random.next_int(601);
                }
                if ai.goat_ram_cooldown > 0 {
                    ai.goat_ram_cooldown -= 1;
                }
                if ai.goat_jump_cooldown > 0 {
                    ai.goat_jump_cooldown -= 1;
                }
                let ramming = ai.goat_ram_start.is_some()
                    || ai.goat_ram_point.is_some()
                    || ai.goat_ram_prepare > 0;
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    if ai.goat_ram_cooldown <= 0 && !ramming {
                        ai.target = None;
                        let mut best: Option<(metavox_entity::Entity, f64)> =
                            None;
                        if player_alive {
                            let pp = player_pos.unwrap();
                            let dx = pp.x - pos.x;
                            let dy = pp.y - pos.y;
                            let dz = pp.z - pos.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            if d2 <= props.follow_range * props.follow_range
                                && self
                                    .has_line_of_sight(mob_eye, player_eye.unwrap())
                            {
                                best = Some((player.unwrap(), d2));
                            }
                        }
                        for (te, ttype, tpos, _) in &animal_scan {
                            if *te == entity
                                || *ttype == metavox_entity::EntityType::Goat
                            {
                                continue;
                            }
                            let alive = self
                                .entity_world
                                .world
                                .get::<metavox_entity::Health>(*te)
                                .map(|h| !h.is_dead())
                                .unwrap_or(false);
                            if !alive {
                                continue;
                            }
                            let dx = tpos.x - pos.x;
                            let dy = tpos.y - pos.y;
                            let dz = tpos.z - pos.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            if d2 > props.follow_range * props.follow_range {
                                continue;
                            }
                            let target_eye = [
                                tpos.x,
                                tpos.y + Self::eye_height(*ttype),
                                tpos.z,
                            ];
                            if !self.has_line_of_sight(mob_eye, target_eye) {
                                continue;
                            }
                            if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                                best = Some((*te, d2));
                            }
                        }
                        if let Some((te, _)) = best {
                            ai.target = Some(te);
                        } else {
                            // MC `PrepareRamNearestTarget.stop` with no
                            // candidate: cooldown = min value (600).
                            ai.goat_ram_cooldown = 600;
                        }
                    }
                }
                // MC `PrepareRamNearestTarget.canStillUse`: the ram candidate
                // target must stay alive; its death aborts the ram.
                if let Some(t) = ai.target {
                    let alive = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(t)
                        .map(|h| !h.is_dead())
                        .unwrap_or(false);
                    if !alive {
                        ai.target = None;
                        ai.goat_ram_start = None;
                        ai.goat_ram_target_block = None;
                        ai.goat_ram_point = None;
                        ai.goat_ram_prepare = 0;
                        ai.goat_ram_timer = 0;
                        ai.goat_ram_cooldown =
                            600 + self.level_random.next_int(5401);
                    }
                }
            } else if matches!(
                etype,
                metavox_entity::EntityType::Cat | metavox_entity::EntityType::Ocelot
            ) && !peaceful
            {
                // MC Cat targetSelector (untamed only, `NonTameRandomTargetGoal`,
                // mustSee = false): Rabbit + baby Turtle on land. MC Ocelot:
                // Chicken + baby Turtle on land (`NearestAttackableTargetGoal`,
                // mustSee = false), interval 10.
                let cat_tamed = etype == metavox_entity::EntityType::Cat
                    && self
                        .entity_world
                        .world
                        .get::<metavox_entity::Tamed>(entity)
                        .is_some();
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    ai.target = None;
                    if !cat_tamed {
                        let mut best: Option<(metavox_entity::Entity, f64)> = None;
                        for (te, ttype, tpos, baby) in &animal_scan {
                            if *te == entity {
                                continue;
                            }
                            let prey = if etype == metavox_entity::EntityType::Cat {
                                *ttype == metavox_entity::EntityType::Rabbit
                                    || (*ttype == metavox_entity::EntityType::Turtle
                                        && *baby)
                            } else {
                                *ttype == metavox_entity::EntityType::Chicken
                                    || (*ttype == metavox_entity::EntityType::Turtle
                                        && *baby)
                            };
                            if !prey {
                                continue;
                            }
                            let alive = self
                                .entity_world
                                .world
                                .get::<metavox_entity::Health>(*te)
                                .map(|h| !h.is_dead())
                                .unwrap_or(false);
                            if !alive {
                                continue;
                            }
                            let dx = tpos.x - pos.x;
                            let dy = tpos.y - pos.y;
                            let dz = tpos.z - pos.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            if d2 > props.follow_range * props.follow_range {
                                continue;
                            }
                            if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                                best = Some((*te, d2));
                            }
                        }
                        if let Some((te, _)) = best {
                            ai.target = Some(te);
                        }
                    }
                }
                if let Some(t) = ai.target {
                    let alive = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(t)
                        .map(|h| !h.is_dead())
                        .unwrap_or(false);
                    if !alive {
                        ai.target = None;
                    }
                }
            } else if etype == metavox_entity::EntityType::Hoglin && !peaceful {
                // MC `HoglinAi.findNearestValidAttackTarget`: target player
                // unless pacified (just bred) or currently breeding.
                let breeding = self
                    .entity_world
                    .world
                    .get::<metavox_entity::InLove>(entity)
                    .map(|il| il.0 > 0)
                    .unwrap_or(false);
                if !breeding && player_alive {
                    ai.retarget_timer -= 1;
                    if ai.retarget_timer <= 0 {
                        ai.retarget_timer = 10;
                        ai.target = None;
                        let pp = player_pos.unwrap();
                        let dx = pp.x - pos.x;
                        let dz = pp.z - pos.z;
                        if dx * dx + dz * dz <= props.follow_range * props.follow_range
                            && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        {
                            ai.target = player;
                        }
                    }
                }
                if let Some(t) = ai.target {
                    let alive = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(t)
                        .map(|h| !h.is_dead())
                        .unwrap_or(false);
                    if !alive {
                        ai.target = None;
                    }
                }
            } else if etype == metavox_entity::EntityType::Zoglin && !peaceful {
                // MC `Zoglin.findNearestValidAttackTarget`: all living entities
                // except Zoglins and Creepers, mustSee.
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    ai.target = None;
                    let mut best: Option<(metavox_entity::Entity, f64)> = None;
                    if player_alive {
                        let pp = player_pos.unwrap();
                        let dx = pp.x - pos.x;
                        let dy = pp.y - pos.y;
                        let dz = pp.z - pos.z;
                        let d2 = dx * dx + dy * dy + dz * dz;
                        if d2 <= props.follow_range * props.follow_range
                            && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        {
                            best = Some((player.unwrap(), d2));
                        }
                    }
                    for (te, ttype, tpos, _) in &animal_scan {
                        if *te == entity {
                            continue;
                        }
                        if *ttype == metavox_entity::EntityType::Zoglin
                            || *ttype == metavox_entity::EntityType::Creeper
                        {
                            continue;
                        }
                        let alive = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(*te)
                            .map(|h| !h.is_dead())
                            .unwrap_or(false);
                        if !alive {
                            continue;
                        }
                        let dx = tpos.x - pos.x;
                        let dy = tpos.y - pos.y;
                        let dz = tpos.z - pos.z;
                        let d2 = dx * dx + dy * dy + dz * dz;
                        if d2 > props.follow_range * props.follow_range {
                            continue;
                        }
                        let target_eye = [
                            tpos.x,
                            tpos.y + Self::eye_height(*ttype),
                            tpos.z,
                        ];
                        if !self.has_line_of_sight(mob_eye, target_eye) {
                            continue;
                        }
                        if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                            best = Some((*te, d2));
                        }
                    }
                    if let Some((te, _)) = best {
                        ai.target = Some(te);
                    }
                }
                if let Some(t) = ai.target {
                    let alive = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(t)
                        .map(|h| !h.is_dead())
                        .unwrap_or(false);
                    if !alive {
                        ai.target = None;
                    }
                }
            } else if etype == metavox_entity::EntityType::Bee && !peaceful {
                // MC `Bee` (NeutralMob): `BeeHurtByOtherGoal` + `BeeBecomeAngryTargetGoal`
                // + `ResetUniversalAngerTargetGoal`.
                let mut angry = self
                    .entity_world
                    .world
                    .get::<metavox_entity::PersistentAnger>(entity)
                    .map(|a| a.0)
                    .unwrap_or(0);
                let hurt = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(entity)
                    .map(|h| h.hurt_time)
                    .unwrap_or(0)
                    > 0;
                // MC `BeeHurtByOtherGoal`: hurt → persistent anger 20–39 s.
                if hurt && angry <= 0 && player_alive {
                    angry = 400 + self.level_random.next_int(381);
                }
                // MC `ResetUniversalAngerTargetGoal`: tick down anger.
                if angry > 0 {
                    angry -= 1;
                }
                // MC `BeeBecomeAngryTargetGoal` (NearestAttackableTargetGoal<Player>):
                // retarget every 10 ticks as long as angry.
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    ai.target = None;
                    if angry > 0 && player_alive {
                        let pp = player_pos.unwrap();
                        let dx = pp.x - pos.x;
                        let dy = pp.y - pos.y;
                        let dz = pp.z - pos.z;
                        let dist = dx * dx + dy * dy + dz * dz;
                        if dist <= props.follow_range * props.follow_range
                            && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        {
                            ai.target = player;
                        }
                    }
                }
                // Persist anger.
                if angry > 0 {
                    bee_angry_updates
                        .push((entity, metavox_entity::PersistentAnger(angry)));
                } else {
                    bee_angry_updates
                        .push((entity, metavox_entity::PersistentAnger(0)));
                }
            } else if matches!(
                etype,
                metavox_entity::EntityType::Piglin
                    | metavox_entity::EntityType::PiglinBrute
            ) && !peaceful
            {
                // MC `PiglinAi` / `PiglinBruteAi` (see PiglinAi.java).
                // Decrement the passive/anger timers every tick.
                if ai.piglin_admiring_ticks > 0 {
                    ai.piglin_admiring_ticks -= 1;
                    if ai.piglin_admiring_ticks == 0 {
                        // MC `stopHoldingOffHandItem` → `throwItems` toward
                        // the player: the piglin drops its bartered loot.
                        if let Some(pp) = player_pos {
                            piglin_barters.push(pp);
                        }
                    }
                }
                if ai.piglin_anger_ticks > 0 {
                    ai.piglin_anger_ticks -= 1;
                }
                if ai.piglin_admiring_disabled_ticks > 0 {
                    ai.piglin_admiring_disabled_ticks -= 1;
                }
                if ai.piglin_avoid_ticks > 0 {
                    ai.piglin_avoid_ticks -= 1;
                }
                if ai.piglin_hunted_recently_ticks > 0 {
                    ai.piglin_hunted_recently_ticks -= 1;
                }
                // MC `PiglinAi.wasHurtBy` (line 493): stop admiring (no
                // barter — `stopHoldingOffHandItem(..., false)`), disable
                // admiring for 400 ticks, then retaliate (adult anger 600 /
                // baby avoid 100).
                let hurt = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(entity)
                    .map(|h| h.hurt_time)
                    .unwrap_or(0)
                    > 0;
                if hurt {
                    ai.piglin_admiring_ticks = 0;
                    ai.piglin_admiring_disabled_ticks = 400;
                    let is_baby = self
                        .entity_world
                        .world
                        .get::<metavox_entity::AgeState>(entity)
                        .map(|a| a.is_baby())
                        .unwrap_or(false);
                    if is_baby {
                        // Baby: `AVOID_TARGET` 100 ticks — flees, no anger.
                        ai.piglin_avoid_ticks = 100;
                        ai.target = None;
                    } else if player_alive {
                        // Adult: `maybeRetaliate` → `setAngerTarget` (600).
                        ai.piglin_anger_ticks = 600;
                        ai.target = player;
                    }
                }
                let is_baby = self
                    .entity_world
                    .world
                    .get::<metavox_entity::AgeState>(entity)
                    .map(|a| a.is_baby())
                    .unwrap_or(false);
                // MC `PiglinAi.findNearestValidAttackTarget` (line 427):
                // near a visible zombified (ZombifiedPiglin/Zoglin within
                // 6 blocks) → none; ANGRY_AT (ignore-LOS) → nemesis
                // (WitherSkeleton/WitherBoss) → player not wearing gold;
                // then (adult) a huntable hoglin. PiglinBrute skips the
                // near-zombified retreat, admiring/avoid blocks and hoglin
                // hunting; it has no gold exemption (PiglinBruteAi line 105).
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    let near_zombified = etype == metavox_entity::EntityType::Piglin
                        && animal_scan.iter().any(|(_, ttype, tp, _)| {
                            matches!(
                                *ttype,
                                metavox_entity::EntityType::ZombifiedPiglin
                                    | metavox_entity::EntityType::Zoglin
                            ) && {
                                let dx = tp.x - pos.x;
                                let dy = tp.y - pos.y;
                                let dz = tp.z - pos.z;
                                dx * dx + dy * dy + dz * dz <= 36.0
                                    && self.has_line_of_sight(
                                        mob_eye,
                                        [tp.x, tp.y + Self::eye_height(*ttype), tp.z],
                                    )
                            }
                        });
                    let admiring =
                        etype == metavox_entity::EntityType::Piglin
                            && ai.piglin_admiring_ticks > 0;
                    let avoiding = is_baby && ai.piglin_avoid_ticks > 0;
                    if near_zombified || admiring || avoiding {
                        ai.target = None;
                    } else if ai.piglin_anger_ticks > 0 && player_alive {
                        // ANGRY_AT — the anger source, line of sight ignored.
                        ai.target = player;
                    } else {
                        // Nemesis scan (shared by both species).
                        let mut nemesis: Option<(metavox_entity::Entity, f64)> = None;
                        for (te, ttype, tp, _) in &animal_scan {
                            if !matches!(
                                *ttype,
                                metavox_entity::EntityType::WitherSkeleton
                                    | metavox_entity::EntityType::Wither
                            ) {
                                continue;
                            }
                            let dx = tp.x - pos.x;
                            let dy = tp.y - pos.y;
                            let dz = tp.z - pos.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            if d2 > props.follow_range * props.follow_range {
                                continue;
                            }
                            if !self.has_line_of_sight(
                                mob_eye,
                                [tp.x, tp.y + Self::eye_height(*ttype), tp.z],
                            ) {
                                continue;
                            }
                            if nemesis.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                                nemesis = Some((*te, d2));
                            }
                        }
                        if let Some((te, _)) = nemesis {
                            ai.target = Some(te);
                        } else if etype == metavox_entity::EntityType::PiglinBrute {
                            // `NEAREST_VISIBLE_ATTACKABLE_PLAYER` — brutes
                            // attack players regardless of gold armor.
                            if player_alive {
                                let pp = player_pos.unwrap();
                                let dx = pp.x - pos.x;
                                let dy = pp.y - pos.y;
                                let dz = pp.z - pos.z;
                                let d2 = dx * dx + dy * dy + dz * dz;
                                if d2 <= props.follow_range * props.follow_range
                                    && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                                {
                                    ai.target = player;
                                } else {
                                    ai.target = None;
                                }
                            } else {
                                ai.target = None;
                            }
                        } else if player_alive && !is_baby {
                            // `NEAREST_TARGETABLE_PLAYER_NOT_WEARING_GOLD`.
                            let pp = player_pos.unwrap();
                            let dx = pp.x - pos.x;
                            let dy = pp.y - pos.y;
                            let dz = pp.z - pos.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            let player_wanted = d2 <= props.follow_range * props.follow_range
                                && !self.wears_gold_armor(player.unwrap())
                                && self.has_line_of_sight(mob_eye, player_eye.unwrap());
                            if player_wanted {
                                ai.target = player;
                            } else {
                                ai.target = None;
                                // MC `StartHuntingHoglin` (`canHunt` = adult +
                                // HUNTED_RECENTLY expired): target the nearest
                                // visible adult hoglin; hunting resets
                                // HUNTED_RECENTLY (`dontKillAnyMoreHoglinsForAWhile`).
                                if ai.piglin_hunted_recently_ticks <= 0 {
                                    let mut hoglin: Option<(metavox_entity::Entity, f64)> =
                                        None;
                                    for (te, ttype, tp, tbaby) in &animal_scan {
                                        if *ttype != metavox_entity::EntityType::Hoglin
                                            || *tbaby
                                        {
                                            continue;
                                        }
                                        let dx = tp.x - pos.x;
                                        let dy = tp.y - pos.y;
                                        let dz = tp.z - pos.z;
                                        let d2 = dx * dx + dy * dy + dz * dz;
                                        if d2 > props.follow_range * props.follow_range {
                                            continue;
                                        }
                                        if !self.has_line_of_sight(
                                            mob_eye,
                                            [tp.x, tp.y + Self::eye_height(*ttype), tp.z],
                                        ) {
                                            continue;
                                        }
                                        if hoglin.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                                            hoglin = Some((*te, d2));
                                        }
                                    }
                                    if let Some((te, _)) = hoglin {
                                        ai.target = Some(te);
                                        ai.piglin_hunted_recently_ticks =
                                            600 + self.level_random.next_int(1801);
                                    }
                                }
                            }
                        } else {
                            ai.target = None;
                        }
                    }
                }
            } else if matches!(
                etype,
                metavox_entity::EntityType::Vindicator
                    | metavox_entity::EntityType::Illusioner
            ) && !peaceful
            {
                // MC `Vindicator` / `Illusioner` target goals.
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    // Player goal: Vindicator mustSee=true, Illusioner
                    // mustSee=true + unseenMemoryTicks 300.
                    let pp = player_pos;
                    let player_ok = player_alive
                        && pp.map(|pp| {
                            let dx = pp.x - pos.x;
                            let dy = pp.y - pos.y;
                            let dz = pp.z - pos.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            d2 <= props.follow_range * props.follow_range
                                && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        })
                        .unwrap_or(false);
                    if player_ok {
                        ai.target = player;
                    } else if etype == metavox_entity::EntityType::Vindicator {
                        // AbstractVillager / IronGolem (mustSee), then Johnny
                        // (all living, mustSee + follow range).
                        let is_johnny = self
                            .entity_world
                            .world
                            .get::<metavox_entity::VindicatorJohnny>(entity)
                            .map(|j| j.0)
                            .unwrap_or(false);
                        let mut best: Option<(metavox_entity::Entity, f64)> = None;
                        for (te, ttype, tp, _) in &animal_scan {
                            let wanted = matches!(
                                *ttype,
                                metavox_entity::EntityType::Villager
                                    | metavox_entity::EntityType::WanderingTrader
                                    | metavox_entity::EntityType::IronGolem
                            ) || (is_johnny
                                && *ttype != metavox_entity::EntityType::Creeper);
                            if !wanted {
                                continue;
                            }
                            let dx = tp.x - pos.x;
                            let dy = tp.y - pos.y;
                            let dz = tp.z - pos.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            if d2 > props.follow_range * props.follow_range {
                                continue;
                            }
                            if !self.has_line_of_sight(
                                mob_eye,
                                [tp.x, tp.y + Self::eye_height(*ttype), tp.z],
                            ) {
                                continue;
                            }
                            if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                                best = Some((*te, d2));
                            }
                        }
                        ai.target = best.map(|(te, _)| te);
                    } else {
                        // Illusioner: AbstractVillager / IronGolem with
                        // mustSee=false (visibility not required).
                        let mut best: Option<(metavox_entity::Entity, f64)> = None;
                        for (te, ttype, tp, _) in &animal_scan {
                            let wanted = matches!(
                                *ttype,
                                metavox_entity::EntityType::Villager
                                    | metavox_entity::EntityType::WanderingTrader
                                    | metavox_entity::EntityType::IronGolem
                            );
                            if !wanted {
                                continue;
                            }
                            let dx = tp.x - pos.x;
                            let dy = tp.y - pos.y;
                            let dz = tp.z - pos.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            if d2 > props.follow_range * props.follow_range {
                                continue;
                            }
                            if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                                best = Some((*te, d2));
                            }
                        }
                        ai.target = best.map(|(te, _)| te);
                    }
                }
            } else if etype == metavox_entity::EntityType::Ravager && !peaceful {
                // MC `Ravager` target goals (Ravager.java:89-93):
                // HurtByTargetGoal (2), NearestAttackableTargetGoal(Player,
                // mustSee=true) (3), NearestAttackableTargetGoal(
                // AbstractVillager, mustSee=true, !isBaby) (4),
                // NearestAttackableTargetGoal(IronGolem, mustSee=true) (4).
                // `hasLineOfSight` (Ravager.java:216-218) is false while
                // stunned/roaring, so those states drop the target (all the
                // mustSee goals lose their target on `canContinueToUse`).
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    let can_see = ai.ravager_stunned_tick <= 0
                        && ai.ravager_roar_tick <= 0;
                    // HurtByTargetGoal(Raider) priority 2 — metavox records
                    // only the player as the attacker (`hurt_time` proxy).
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    let pp = player_pos;
                    let player_ok = player_alive
                        && can_see
                        && pp.map(|pp| {
                            let dx = pp.x - pos.x;
                            let dy = pp.y - pos.y;
                            let dz = pp.z - pos.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            d2 <= props.follow_range * props.follow_range
                                && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        })
                        .unwrap_or(false);
                    if can_see && (hurt || player_ok) {
                        ai.target = player;
                    } else if can_see {
                        // AbstractVillager (non-baby) / IronGolem, mustSee=true.
                        let mut best: Option<(metavox_entity::Entity, f64)> = None;
                        for (te, ttype, tp, baby) in &animal_scan {
                            let villager_like = matches!(
                                *ttype,
                                metavox_entity::EntityType::Villager
                                    | metavox_entity::EntityType::WanderingTrader
                            );
                            let wanted = villager_like
                                || *ttype == metavox_entity::EntityType::IronGolem;
                            if !wanted || (villager_like && *baby) {
                                continue;
                            }
                            let dx = tp.x - pos.x;
                            let dy = tp.y - pos.y;
                            let dz = tp.z - pos.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            if d2 > props.follow_range * props.follow_range {
                                continue;
                            }
                            if !self.has_line_of_sight(
                                mob_eye,
                                [tp.x, tp.y + Self::eye_height(*ttype), tp.z],
                            ) {
                                continue;
                            }
                            if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                                best = Some((*te, d2));
                            }
                        }
                        ai.target = best.map(|(te, _)| te);
                    } else {
                        ai.target = None;
                    }
                }
            } else if etype == metavox_entity::EntityType::Creaking && !peaceful {
                // MC `Creaking.tick` (Creaking.java:254-290): while
                // tearing down, only the 45-tick tear-down animation timer
                // runs — no checkCanMove, no targeting, no movement.
                if ai.creaking_tearing_down {
                    ai.target = None;
                    ai.creaking_can_move = false;
                } else {
                // MC `Creaking.tick` (Creaking.java:254-290): while
                // heart-bound, a heart that no longer protects the creaking
                // kills it (`setHealth(0)`); `CreakingHeartBlockEntity.
                // isProtector` is proxied by the link's protector entity.
                if let Some(home) = ai.creaking_home {
                    let protected = self
                        .creaking_hearts
                        .get(&home)
                        .map(|l| l.protector == Some(entity))
                        .unwrap_or(false);
                    if !protected {
                        creaking_heartless.push(entity);
                    }
                }
                // MC `Creaking.aiStep` (224-251): the attack / invuln
                // animation timers count down every server tick.
                if ai.creaking_attack_anim > 0 {
                    ai.creaking_attack_anim -= 1;
                }
                if ai.creaking_invuln_anim > 0 {
                    ai.creaking_invuln_anim -= 1;
                }
                // MC `Creaking.checkCanMove` (474-512): the creaking freezes
                // while a player looks at it; on the first direct stare
                // within 12 blocks it activates (`activate(player)` →
                // ATTACK_TARGET + CREAKING_ACTIVATE); it deactivates when no
                // attackable player remains. `canAttack` (LivingEntity + LOS
                // + not dead) and `!isAlliedTo` (no teams) reduce to a
                // visible living player.
                let was_active = ai.creaking_active;
                let was_can_move = ai.creaking_can_move;
                let mut flag1 = false;
                let mut can_move = true;
                // MC `PLAYER_NOT_WEARING_DISGUISE_ITEM` — the head slot is
                // not `#gaze_disguise_equipment` (only carved pumpkin); a
                // disguised player can look at an active creaking freely.
                let disguise = player
                    .and_then(|p| {
                        self.entity_world
                            .world
                            .get::<metavox_entity::PlayerInventory>(p)
                    })
                    .map(|inv| {
                        inv.get_armor(3)
                            .map(|s| !s.is_empty() && s.item.0 == "minecraft:carved_pumpkin")
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                let visible_attackable = player_alive
                    && player_pos
                        .map(|pp| {
                            let dx = pp.x - pos.x;
                            let dy = pp.y - pos.y;
                            let dz = pp.z - pos.z;
                            dx * dx + dy * dy + dz * dz
                                <= props.follow_range * props.follow_range
                                && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        })
                        .unwrap_or(false);
                if visible_attackable {
                    flag1 = true;
                    if (!was_active || !disguise)
                        && self.creaking_player_staring(&pos, player_eye.unwrap())
                    {
                        if was_active {
                            can_move = false;
                        } else {
                            let pp = player_pos.unwrap();
                            let dx = pp.x - pos.x;
                            let dy = pp.y - pos.y;
                            let dz = pp.z - pos.z;
                            if dx * dx + dy * dy + dz * dz < 144.0 {
                                // `activate(player)`: ATTACK_TARGET +
                                // CREAKING_ACTIVATE + IS_ACTIVE.
                                ai.target = player;
                                ai.creaking_active = true;
                                creaking_ai_sounds.push(entity);
                                can_move = false;
                            }
                        }
                    }
                }
                if !flag1 && was_active {
                    // `deactivate()`: erase ATTACK_TARGET + CREAKING_DEACTIVATE.
                    ai.target = None;
                    ai.creaking_active = false;
                    creaking_ai_sounds.push(entity);
                }
                ai.creaking_can_move = can_move;
                if can_move != was_can_move {
                    // CREAKING_UNFREEZE / CREAKING_FREEZE (freeze also
                    // `stopInPlace` — the fight/idle arms zero the velocity).
                    creaking_ai_sounds.push(entity);
                }
                // MC brain target memory: `StartAttacking` (IDLE, `isActive`)
                // keeps the visible attackable player; `StopAttackingIfTarget
                // Invalid` (FIGHT) clears it when the target leaves the
                // visible attackable set. Frozen creakings keep ATTACK_TARGET
                // (the fight activity simply can't run).
                if can_move {
                    if ai.creaking_active && visible_attackable {
                        ai.target = player;
                    } else if !visible_attackable {
                        ai.target = None;
                    }
                }
                }
            } else if etype == metavox_entity::EntityType::Warden && player_alive && !peaceful {
                // MC `Warden` targeting: the anger management (`AngerLevel`
                // ANGRY = 80) gates the ATTACK_TARGET — a dormant or
                // emerging warden has no target. Anger grows from damage
                // (+20 ON_HURT_ANGER_BOOST, applied in `damage_mob`) and
                // player proximity (+1/tick within 16), decays otherwise.
                let hurt = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(entity)
                    .map(|h| h.hurt_time > 0)
                    .unwrap_or(false);
                if hurt {
                    ai.warden_anger = (ai.warden_anger + 20).min(150);
                }
                if ai.warden_dormant || ai.warden_emerge_ticks > 0 {
                    ai.target = None;
                } else {
                    let pp = player_pos.unwrap();
                    let dx = pp.x - pos.x;
                    let dy = pp.y - pos.y;
                    let dz = pp.z - pos.z;
                    let d2 = dx * dx + dy * dy + dz * dz;
                    if d2 <= 256.0 {
                        ai.warden_anger = (ai.warden_anger + 1).min(150);
                    } else if ai.warden_anger > 0 {
                        // MC `AngerManagement.tick` (AngerManagement.java):
                        // anger decays 1 per ANGERMANAGEMENT_TICK_DELAY (20)
                        // ticks (`tickUntilNextDecrement++ % 20 == 0`).
                        let d = self.warden_anger_decay.entry(entity).or_insert(0);
                        *d += 1;
                        if *d >= 20 {
                            *d = 0;
                            ai.warden_anger -= 1;
                        }
                    }
                    ai.retarget_timer -= 1;
                    if ai.retarget_timer <= 0 {
                        // MC `AngerManagement.tick` runs every
                        // `ANGERMANAGEMENT_TICK_DELAY` (20).
                        ai.retarget_timer = 20;
                        ai.target = None;
                        if ai.warden_anger >= 80
                            && d2 <= props.follow_range * props.follow_range
                            && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        {
                            ai.target = player;
                        }
                    }
                }
            } else if etype == metavox_entity::EntityType::Vex && player_alive && !peaceful {
                // MC `VexCopyOwnerTargetGoal` (Vex.java:360-397): every 10
                // ticks the vex adopts its owner's (summoner's) target when
                // it has none of its own.
                if ai.target.is_none() {
                    ai.retarget_timer -= 1;
                    if ai.retarget_timer <= 0 {
                        ai.retarget_timer = 10;
                        let owner = self
                            .entity_world
                            .world
                            .get::<metavox_entity::SummonOwner>(entity)
                            .and_then(|s| s.0);
                        if let Some(owner) = owner {
                            let otarget = self
                                .entity_world
                                .world
                                .get::<metavox_entity::MobAi>(owner)
                                .map(|oai| oai.target)
                                .unwrap_or(None);
                            if otarget == player {
                                ai.target = player;
                            }
                        }
                    }
                } else {
                    let alive = player
                        .and_then(|pe| self.entity_world.world.get::<metavox_entity::Health>(pe))
                        .map(|h| !h.is_dead())
                        .unwrap_or(false);
                    if !alive {
                        ai.target = None;
                    }
                }
            } else if etype == metavox_entity::EntityType::EnderDragon && player_alive && !peaceful {
                // MC `DragonHoldingPatternPhase` NEW_TARGET_TARGETING — the
                // dragon acquires players within 40 blocks (task scope; MC
                // alternates strafe/charge via the phase machine instead).
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    ai.target = None;
                    let pp = player_pos.unwrap();
                    let dx = pp.x - pos.x;
                    let dy = pp.y - pos.y;
                    let dz = pp.z - pos.z;
                    if dx * dx + dy * dy + dz * dz <= 1600.0 {
                        ai.target = player;
                    }
                }
            } else if props.is_hostile && player_alive && !peaceful {
                ai.retarget_timer -= 1;
                if ai.retarget_timer <= 0 {
                    ai.retarget_timer = 10;
                    let pp = player_pos.unwrap();
                    let dx = pp.x - pos.x;
                    let dz = pp.z - pos.z;
                    let dist = (dx * dx + dz * dz).sqrt();
                    // MC `TargetingConditions.forCombat().testInvisible` (the
                    // default used by `NearestAttackableTargetGoal<Player>`):
                    // an invisible player is not a valid target unless the
                    // goal calls `ignoreInvisibilityTesting()` (no engine goal
                    // does). `mustSee` (line of sight) and `range`
                    // (follow range) are checked below.
                    let player_visible = self.player_target_visible(player);
                    // MC `SpiderTargetGoal.canUse`: only target when the light
                    // magic value is below 0.5 (dark). Correctly keeps spiders
                    // aggressive inside dark caves during the day, unlike a
                    // plain daytime check.
                    let spider_too_bright =
                        etype == metavox_entity::EntityType::Spider
                            && self.light_magic_value(mob_eye) >= 0.5;
                    // MC `Slime` target goal 1 predicate: only target within
                    // 4 blocks vertical difference.
                    let slime_vertical_miss = matches!(
                        etype,
                        metavox_entity::EntityType::Slime
                            | metavox_entity::EntityType::MagmaCube
                    ) && (pp.y - pos.y).abs() > 4.0;
                    // MC `Ghast` target goal 1 predicate: `|target.y - y| <= 4`.
                    let ghast_vertical_miss =
                        etype == metavox_entity::EntityType::Ghast
                            && (pp.y - pos.y).abs() > 4.0;
                    // MC `Drowned.okTarget`: `!level.isBrightOutside() ||
                    // target.isInWater()` — a drowned only acquires a target
                    // during the day if that target is in water (`isBrightOutside`
                    // proxied as `is_daytime`; the rain darken-3 nuance is
                    // unmodeled).
                    let drowned_bad_target =
                        etype == metavox_entity::EntityType::Drowned
                            && daytime
                            && !player_in_water;
                    if dist <= props.follow_range
                        && player_visible
                        && !spider_too_bright
                        && !slime_vertical_miss
                        && !ghast_vertical_miss
                        && !drowned_bad_target
                        && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                    {
                        ai.target = player;
                    } else {
                        ai.target = None;
                    }
                }
            } else {
                ai.target = None;
            }

            // ── Behaviour ──
            let mut vel = metavox_entity::Velocity::default();
            let targeting_player = !brain_driven && ai.target == player && player_alive;
            let targeting_mob = if targeting_player || brain_driven { None } else { ai.target };

            // MC `Witch.aiStep` (Witch.java:110-168): the drinking state
            // machine runs every server tick regardless of target. While
            // drinking, the −0.25 `SPEED_MODIFIER_DRINKING` (ADD_VALUE on the
            // 0.25 movement-speed base) zeroes movement, so the witch stands
            // still; `performRangedAttack` also no-ops (`isDrinkingPotion`).
            if etype == metavox_entity::EntityType::Witch {
                if ai.witch_drinking {
                    ai.witch_using_time -= 1;
                    if ai.witch_using_time <= 0 {
                        ai.witch_drinking = false;
                        if let Some(kind) = ai.witch_drink.take() {
                            witch_drink_applies.push((entity, kind));
                        }
                    }
                    vel = metavox_entity::Velocity::default();
                } else {
                    let witch_fx =
                        self.entity_world.world.get::<metavox_entity::ActiveEffects>(entity);
                    let has_effect = |ef: metavox_entity::EffectType| {
                        witch_fx.map_or(false, |fx| fx.has(ef))
                    };
                    let in_water = self.in_water_at(pos);
                    let on_fire = self
                        .entity_world
                        .world
                        .get::<metavox_entity::OnFire>(entity)
                        .map(|f| f.0 > 0)
                        .unwrap_or(false);
                    // MC `getLastDamageSource().is(#is_fire)`; metavox records
                    // only the flag on hurt (`LastFireSource`).
                    let last_fire = self
                        .entity_world
                        .world
                        .get::<metavox_entity::LastFireSource>(entity)
                        .map(|l| l.0)
                        .unwrap_or(false);
                    let (health, max_health) = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| (h.current, h.max))
                        .unwrap_or((20.0, 20.0));
                    let mut drink: Option<metavox_entity::PotionKind> = None;
                    // MC rolls in order: water breathing (eyes in water) →
                    // fire resistance (on fire or last source is fire) →
                    // healing (injured) → swiftness (target farther than
                    // 121.0 distanceToSqr = 11 blocks).
                    if self.level_random.next_float() < 0.15
                        && in_water
                        && !has_effect(metavox_entity::EffectType::WaterBreathing)
                    {
                        drink = Some(metavox_entity::PotionKind::WaterBreathing);
                    } else if self.level_random.next_float() < 0.15
                        && (on_fire || last_fire)
                        && !has_effect(metavox_entity::EffectType::FireResistance)
                    {
                        drink = Some(metavox_entity::PotionKind::FireResistance);
                    } else if self.level_random.next_float() < 0.05 && health < max_health {
                        drink = Some(metavox_entity::PotionKind::Healing);
                    } else if self.level_random.next_float() < 0.5
                        && ai.target.is_some()
                        && !has_effect(metavox_entity::EffectType::Speed)
                    {
                        // MC `getTarget().distanceToSqr(this) > 121.0` —
                        // metavox mobs only target the player, so the target
                        // is `player_pos`.
                        let target_far = player_pos
                            .map(|pp| {
                                let ddx = pp.x - pos.x;
                                let ddy = pp.y - pos.y;
                                let ddz = pp.z - pos.z;
                                ddx * ddx + ddy * ddy + ddz * ddz > 121.0
                            })
                            .unwrap_or(false);
                        if target_far {
                            drink = Some(metavox_entity::PotionKind::Swiftness);
                        }
                    }
                    if let Some(kind) = drink {
                        ai.witch_drinking = true;
                        // MC `getUseDuration(POTION)` = 32.
                        ai.witch_using_time = 32;
                        ai.witch_drink = Some(kind);
                        vel = metavox_entity::Velocity::default();
                    }
                }
            }

            // MC `Ravager.aiStep` (Ravager.java:138-197): the per-tick state
            // machine runs every server tick — movement-speed lerp,
            // attack/stun/roar countdowns (the roar's damage fires at tick
            // 10), and the horizontal-collision leaf destruction + jump
            // (mobGriefing).
            if etype == metavox_entity::EntityType::Ravager {
                if ai.ravager_attack_tick > 0
                    || ai.ravager_stunned_tick > 0
                    || ai.ravager_roar_tick > 0
                {
                    // MC isImmobile → MOVEMENT_SPEED base = 0 (no lerp).
                } else {
                    let d0: f64 = if ai.target.is_some() { 0.35 } else { 0.3 };
                    ai.ravager_speed += (d0 as f32 - ai.ravager_speed) * 0.1;
                }
                // MC `horizontalCollision && mobGriefing`: destroy leaves in
                // `getBoundingBox().inflate(0.2)` (bbWidth 1.95, bbHeight
                // 2.2), and jump when none were destroyed and on the ground.
                // Heightmap proxy for horizontalCollision — terrain ahead sits
                // above the feet while the mob moves horizontally (the spider
                // climbing proxy in movement.rs).
                if self.gamerules.mob_griefing {
                    let cur = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Velocity>(entity)
                        .copied()
                        .unwrap_or_default();
                    let hspeed = (cur.x * cur.x + cur.z * cur.z).sqrt();
                    if hspeed > 1e-4 {
                        let sw = self.shared_world.read().unwrap();
                        let ground_ahead =
                            sw.heightmap.ground_y(pos.x + cur.x, pos.z + cur.z);
                        if ground_ahead > pos.y + 0.001 {
                            let mut found = false;
                            // MC `BlockPos.betweenClosed(floor(minX..), floor(minY),
                            // ..., floor(maxX..))` on bbox.inflate(0.2):
                            // [x±1.175] × [y-0.2, y+2.4] × [z±1.175].
                            for bx in (pos.x - 1.175).floor() as i32
                                ..=(pos.x + 1.175).floor() as i32
                            {
                                for by in (pos.y - 0.2).floor() as i32
                                    ..=(pos.y + 2.4).floor() as i32
                                {
                                    for bz in (pos.z - 1.175).floor() as i32
                                        ..=(pos.z + 1.175).floor() as i32
                                    {
                                        let id = sw.world.block_at(bx, by, bz).block_id.0;
                                        if self.block_behaviors.get(id).is_leaves() {
                                            found = true;
                                            ravager_leaf_destroy.push([bx, by, bz]);
                                        }
                                    }
                                }
                            }
                            if !found && on_ground {
                                // MC `jumpFromGround` — jump power 0.42.
                                vel.y = 0.42;
                            }
                        }
                    }
                }
                if ai.ravager_roar_tick > 0 {
                    ai.ravager_roar_tick -= 1;
                    if ai.ravager_roar_tick == 10 {
                        ravager_roars.push((entity, *pos));
                    }
                }
                if ai.ravager_attack_tick > 0 {
                    ai.ravager_attack_tick -= 1;
                }
                if ai.ravager_stunned_tick > 0 {
                    ai.ravager_stunned_tick -= 1;
                    if ai.ravager_stunned_tick == 0 {
                        // MC: stun end plays RAVAGER_ROAR and starts the roar.
                        ai.ravager_roar_tick = 20;
                    }
                }
            }

            // MC `BlazeAttackGoal.stop`/`start`: the volley step and
            // last-seen counter reset when the goal restarts (no target).
            if etype == metavox_entity::EntityType::Blaze && ai.target.is_none() {
                ai.blaze_attack_step = 0;
                ai.blaze_last_seen = 0;
            }

            if targeting_player {
                let pp = player_pos.unwrap();
                let dx = pp.x - pos.x;
                let dz = pp.z - pos.z;
                let dist_sq = dx * dx + dz * dz;
                let dist = dist_sq.sqrt();

                match etype {
                    metavox_entity::EntityType::Creeper => {
                        // MC SwellGoal keeps ticking even while fleeing —
                        // it has no MOVE flag, so AvoidEntityGoal (priority
                        // 3) only overrides MeleeAttackGoal's (priority 4)
                        // movement, not the fuse.
                        let los = self.has_line_of_sight(mob_eye, player_eye.unwrap());
                        let mut swell = self
                            .entity_world
                            .world
                            .get::<metavox_entity::CreeperSwell>(entity)
                            .map(|s| s.swell)
                            .unwrap_or(0.0);
                        if dist_sq < 9.0 && los {
                            swell += 1.0 / 30.0;
                        } else {
                            swell -= 1.0 / 30.0;
                        }
                        swell = swell.clamp(0.0, 1.0);
                        swell_updates.push((entity, swell));
                        if swell >= 1.0 {
                            creeper_explodes.push((entity, [pos.x, pos.y + 0.5, pos.z]));
                        }
                        // MC AvoidEntityGoal(Cat/Ocelot, 6, 1.0, 1.2).
                        if let Some(cat) = self.nearest_avoided_entity(
                            pos,
                            6.0,
                            &[
                                metavox_entity::EntityType::Cat,
                                metavox_entity::EntityType::Ocelot,
                            ],
                        ) {
                            vel = Self::flee_avoidance(pos, &cat, props.speed, 1.0, 1.2);
                        } else if dist_sq > 2.0 {
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                        }
                    }
                    metavox_entity::EntityType::Skeleton
                    | metavox_entity::EntityType::Stray
                    | metavox_entity::EntityType::Bogged => {
                        // MC AvoidEntityGoal(Wolf, 6, 1.0, 1.2) at priority 3
                        // overrides the bow goal (4): flee without shooting.
                        if let Some(wolf) = self.nearest_avoided_entity(
                            pos,
                            6.0,
                            &[metavox_entity::EntityType::Wolf],
                        ) {
                            vel = Self::flee_avoidance(pos, &wolf, props.speed, 1.0, 1.2);
                        } else {
                            let los = self.has_line_of_sight(mob_eye, player_eye.unwrap());
                            if dist < 15.0 && los {
                                // Strafe to keep ~8-12 blocks.
                                if dist > 0.01 {
                                    let nx = dx / dist;
                                    let nz = dz / dist;
                                    if dist < 8.0 {
                                        vel.x = -nx * props.speed;
                                        vel.z = -nz * props.speed;
                                    } else if dist > 12.0 {
                                        vel.x = nx * props.speed;
                                        vel.z = nz * props.speed;
                                    }
                                }
                                if ai.attack_cooldown <= 0 {
                                    let pe = player_eye.unwrap();
                                    let adx = pe[0] - mob_eye[0];
                                    let ady = pe[1] - mob_eye[1];
                                    let adz = pe[2] - mob_eye[2];
                                    let alen = (adx * adx + ady * ady + adz * adz)
                                        .sqrt()
                                        .max(1e-5);
                                    let speed = 1.6;
                                    arrow_spawns.push((
                                        mob_eye,
                                        [
                                            adx / alen * speed,
                                            ady / alen * speed + dist * 0.03,
                                            adz / alen * speed,
                                        ],
                                        entity,
                                    ));
                                    // MC `AbstractSkeleton.getHardAttackInterval`/
                                    // `getAttackInterval` — Skeleton/Stray 20/40;
                                    // Bogged overrides 50/70.
                                    if etype == metavox_entity::EntityType::Bogged {
                                        ai.attack_cooldown = if hard { 50 } else { 70 };
                                    } else {
                                        ai.attack_cooldown = if hard { 20 } else { 40 };
                                    }
                                }
                            } else {
                                vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            }
                        }
                    }
                    metavox_entity::EntityType::Pillager => {
                        // MC `RangedCrossbowAttackGoal(speed=1.0, range=8.0)`:
                        // approach to 8 blocks, charge crossbow 25 ticks
                        // (hard difficulty), fire arrow at 1.6 speed.
                        let los = self.has_line_of_sight(mob_eye, player_eye.unwrap());
                        if dist < 8.0 && los {
                            if dist > 0.01 {
                                if dist < 5.0 {
                                    vel.x = -dx / dist * props.speed;
                                    vel.z = -dz / dist * props.speed;
                                }
                            }
                            if ai.attack_cooldown <= 0 {
                                let pe = player_eye.unwrap();
                                let adx = pe[0] - mob_eye[0];
                                let ady = pe[1] - mob_eye[1];
                                let adz = pe[2] - mob_eye[2];
                                let alen = (adx * adx + ady * ady + adz * adz)
                                    .sqrt()
                                    .max(1e-5);
                                let speed = 1.6;
                                arrow_spawns.push((
                                    mob_eye,
                                    [
                                        adx / alen * speed,
                                        ady / alen * speed + dist * 0.03,
                                        adz / alen * speed,
                                    ],
                                    entity,
                                ));
                                ai.attack_cooldown = 30; // 25 charge + 5 buffer
                            }
                        } else {
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                        }
                    }
                    metavox_entity::EntityType::Piglin => {
                        // MC FIGHT activity: `BackUpIfTooClose(5, 0.75F)` +
                        // `CrossbowAttack` for crossbow piglins (spawn roll
                        // `piglin_uses_crossbow`); `MeleeAttack.create(20)`
                        // otherwise.
                        if ai.piglin_uses_crossbow {
                            let los = self.has_line_of_sight(mob_eye, player_eye.unwrap());
                            if dist < 8.0 && los {
                                if dist > 0.01 {
                                    if dist < 5.0 {
                                        vel.x = -dx / dist * props.speed * 0.75;
                                        vel.z = -dz / dist * props.speed * 0.75;
                                    }
                                }
                                if ai.attack_cooldown <= 0 {
                                    let pe = player_eye.unwrap();
                                    let adx = pe[0] - mob_eye[0];
                                    let ady = pe[1] - mob_eye[1];
                                    let adz = pe[2] - mob_eye[2];
                                    let alen = (adx * adx + ady * ady + adz * adz)
                                        .sqrt()
                                        .max(1e-5);
                                    let speed = 1.6;
                                    arrow_spawns.push((
                                        mob_eye,
                                        [
                                            adx / alen * speed,
                                            ady / alen * speed + dist * 0.03,
                                            adz / alen * speed,
                                        ],
                                        entity,
                                    ));
                                    ai.attack_cooldown = 30; // 25 charge + 5 buffer
                                }
                            } else {
                                vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            }
                        } else {
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            if Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            ) && ai.attack_cooldown <= 0
                            {
                                player_attacks.push((entity, props.attack_damage));
                                ai.attack_cooldown = 20; // MELEE_ATTACK_COOLDOWN
                            }
                        }
                    }
                    metavox_entity::EntityType::Illusioner => {
                        // MC `SpellcasterCastingSpellGoal` (priority 1) locks
                        // movement while casting; then MirrorSpellGoal (4,
                        // interval 340, INVISIBILITY 1200 when not invisible),
                        // BlindnessSpellGoal (5, interval 180, BLINDNESS 400
                        // on Normal+/Hard when the target changed), then
                        // `RangedBowAttackGoal(0.5, 20, 15.0)`.
                        if ai.illusioner_casting_ticks > 0 {
                            // Casting: MOVE + LOOK frozen, face the target.
                            ai.illusioner_casting_ticks -= 1;
                            if ai.illusioner_casting_ticks == 0 {
                                match ai.illusioner_pending_spell {
                                    1 => illusioner_effects.push(entity),
                                    2 => blindness_players.push(player.unwrap()),
                                    _ => {}
                                }
                                ai.illusioner_pending_spell = 0;
                            }
                        } else {
                            ai.illusioner_mirror_timer -= 1;
                            let invisible = self
                                .entity_world
                                .world
                                .get::<metavox_entity::ActiveEffects>(entity)
                                .map(|fx| {
                                    fx.has(metavox_entity::EffectType::Invisibility)
                                })
                                .unwrap_or(false);
                            let normal_plus = self.difficulty == "normal"
                                || self.difficulty == "hard";
                            if ai.illusioner_mirror_timer <= 0 && !invisible {
                                ai.illusioner_pending_spell = 1;
                                ai.illusioner_casting_ticks = 20;
                                ai.illusioner_mirror_timer = 340;
                            } else {
                                ai.illusioner_blindness_timer -= 1;
                                let target_changed =
                                    ai.illusioner_last_target_id != player.unwrap().id();
                                if ai.illusioner_blindness_timer <= 0
                                    && normal_plus
                                    && target_changed
                                {
                                    ai.illusioner_pending_spell = 2;
                                    ai.illusioner_casting_ticks = 20;
                                    ai.illusioner_blindness_timer = 180;
                                    ai.illusioner_last_target_id = player.unwrap().id();
                                } else {
                                    // MC `RangedBowAttackGoal(0.5, 20, 15.0)`.
                                    let los =
                                        self.has_line_of_sight(mob_eye, player_eye.unwrap());
                                    if dist < 15.0 && los {
                                        if dist > 0.01 && dist < 5.0 {
                                            vel.x = -dx / dist * props.speed * 0.5;
                                            vel.z = -dz / dist * props.speed * 0.5;
                                        }
                                        if ai.attack_cooldown <= 0 {
                                            // MC `performRangedAttack`:
                                            // d1 = target.y+0.6 - eye,
                                            // y = d1 + horiz*0.2, speed 1.6,
                                            // spread = 14 - difficulty.id*4.
                                            let pe = player_eye.unwrap();
                                            let adx = pe[0] - mob_eye[0];
                                            let ady = pe[1] - 1.02 - mob_eye[1];
                                            let adz = pe[2] - mob_eye[2];
                                            let horiz = (adx * adx + adz * adz).sqrt();
                                            let len = (adx * adx + ady * ady + adz * adz)
                                                .sqrt()
                                                .max(1e-5);
                                            let speed = 1.6;
                                            let diff_id = match self.difficulty.as_str() {
                                                "peaceful" => 0,
                                                "easy" => 1,
                                                "normal" => 2,
                                                _ => 3,
                                            };
                                            let spread =
                                                (14 - diff_id * 4) as f64 * 0.0075;
                                            let jitter = |r: &mut metavox_entity::JavaRandomLcg| {
                                                (r.next_float() as f64 - 0.5) * 2.0 * spread
                                            };
                                            let jx = jitter(&mut self.level_random);
                                            let jy = jitter(&mut self.level_random);
                                            let jz = jitter(&mut self.level_random);
                                            arrow_spawns.push((
                                                mob_eye,
                                                [
                                                    (adx / len + jx) * speed,
                                                    ((ady + horiz * 0.2) / len + jy) * speed,
                                                    (adz / len + jz) * speed,
                                                ],
                                                entity,
                                            ));
                                            ai.attack_cooldown = 20;
                                        }
                                    } else {
                                        vel = move_toward(
                                            pos,
                                            (pp.x, pp.y, pp.z),
                                            props.speed * 0.5,
                                        );
                                    }
                                }
                            }
                        }
                    }
                    metavox_entity::EntityType::Breeze => {
                        // MC 1.21.11 `BreezeShoot` (Shoot.java): BREEZE_SHOOT
                        // re-arms every 60 ticks; each shot charges
                        // `SHOOT_INITIAL_DELAY_TICKS` (15), fires at 0.7 speed
                        // (`PROJECTILE_MOVEMENT_SCALE`), recovers 4
                        // (`SHOOT_RECOVER_DELAY_TICKS`), cooldown 10
                        // (`SHOOT_COOLDOWN_TICKS`), range 16
                        // (`ATTACK_RANGE_MAX_SQRT` 256). Task scope: 3-shot
                        // bursts every 120 ticks, `LongJump` leaps at the
                        // target (~4 blocks high) while attacking.
                        let los = self.has_line_of_sight(mob_eye, player_eye.unwrap());
                        if ai.breeze_burst == 0 && ai.breeze_rest <= 0 {
                            // Re-arm a new burst when the player is in range.
                            let d3sq = dx * dx + (pp.y - pos.y) * (pp.y - pos.y) + dz * dz;
                            if d3sq < 256.0 && los {
                                ai.breeze_burst = 3;
                                ai.breeze_charge = 15;
                            }
                        }
                        if ai.breeze_burst > 0 {
                            if ai.breeze_charge > 0 {
                                // Charging: stand still (MC Shoot behavior has
                                // no MOVE flag; the pose locks movement).
                                ai.breeze_charge -= 1;
                                if ai.breeze_charge == 0 {
                                    // MC `Shoot.tick`: fire at
                                    // `target.getY(0.3)` from the firing y.
                                    let pe = player_eye.unwrap();
                                    let ty = pp.y + 0.3;
                                    let adx = pe[0] - pos.x;
                                    let ady = ty - (pos.y + 1.3);
                                    let adz = pe[2] - pos.z;
                                    let alen = (adx * adx + ady * ady + adz * adz)
                                        .sqrt()
                                        .max(1e-5);
                                    wind_charge_spawns.push((
                                        [pos.x, pos.y + 1.3, pos.z],
                                        [
                                            adx / alen * 0.7,
                                            ady / alen * 0.7,
                                            adz / alen * 0.7,
                                        ],
                                        entity,
                                    ));
                                    ai.breeze_recover = 4;
                                }
                            } else if ai.breeze_recover > 0 {
                                ai.breeze_recover -= 1;
                                if ai.breeze_recover == 0 {
                                    ai.breeze_burst -= 1;
                                    if ai.breeze_burst > 0 {
                                        ai.breeze_charge = 15;
                                    } else {
                                        ai.breeze_rest = 120;
                                    }
                                }
                            }
                            // MC `LongJump`: leap at the target every ~60
                            // ticks (vertical 0.8 ≈ 4 blocks high).
                            if on_ground {
                                if ai.breeze_jump_timer <= 0 {
                                    ai.breeze_jump_timer = 60;
                                    let hd = (dx * dx + dz * dz).sqrt().max(1e-5);
                                    vel.x = dx / hd * 0.5;
                                    vel.y = 0.8;
                                    vel.z = dz / hd * 0.5;
                                } else {
                                    ai.breeze_jump_timer -= 1;
                                }
                            }
                            // Strafe: back off inside 8, close past 12.
                            if dist > 0.01 && dist < 8.0 {
                                vel.x = -dx / dist * props.speed;
                                vel.z = -dz / dist * props.speed;
                            } else if dist > 12.0 {
                                vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            }
                        } else {
                            if ai.breeze_rest > 0 {
                                ai.breeze_rest -= 1;
                            }
                            // Idle approach (MC FIGHT walk target).
                            if dist > 12.0 {
                                vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            }
                        }
                    }
                    metavox_entity::EntityType::Evoker => {
                        // MC `SpellcasterIllager` state machine
                        // (SpellcasterIllager.java): `spellCastingTickCount > 0`
                        // locks movement (SpellcasterCastingSpellGoal, priority
                        // 1, MOVE+LOOK) and blocks every
                        // `SpellcasterUseSpellGoal` (`canUse` = target alive &&
                        // !isCastingSpell() && tickCount >= nextAttackTickCount).
                        // The spell fires from `SpellcasterUseSpellGoal.tick`
                        // when `attackWarmupDelay` reaches 0 (`adjustedTickDelay`
                        // = `reducedTickDelay` = `ceil(i/2)` on the server).
                        ai.evoker_summon_timer -= 1;
                        ai.evoker_attack_timer -= 1;
                        if ai.evoker_casting_ticks > 0 {
                            ai.evoker_casting_ticks -= 1;
                            vel = metavox_entity::Velocity::default();
                            if ai.evoker_warmup_ticks > 0 {
                                ai.evoker_warmup_ticks -= 1;
                                if ai.evoker_warmup_ticks == 0 {
                                    match ai.evoker_pending_spell {
                                        1 => evoker_vex_summoners.push(entity),
                                        2 => Self::evoker_attack_fangs(
                                            &self.shared_world,
                                            &self.block_behaviors,
                                            pos,
                                            &pp,
                                            entity,
                                            &mut evoker_fangs_spawns,
                                        ),
                                        3 => {
                                            // Wololo started while targetless;
                                            // it keeps running (canContinueToUse
                                            // only needs the sheep).
                                            if let Some(sheep) =
                                                ai.evoker_wololo_target
                                            {
                                                evoker_wololo_targets.push(sheep);
                                            }
                                        }
                                        _ => {}
                                    }
                                    ai.evoker_pending_spell = 0;
                                }
                            }
                        } else {
                            // Goal priority (Evoker.registerGoals): SummonSpell
                            // (4) beats AttackSpell (5). The summon goal's
                            // extra `canUse` gate: cast when fewer vexes are
                            // within 16 blocks than `random.nextInt(8) + 1`.
                            let mut summon_ok = ai.evoker_summon_timer <= 0;
                            if summon_ok {
                                let vex_count = animal_scan
                                    .iter()
                                    .filter(|(_, et, p, _)| {
                                        *et == metavox_entity::EntityType::Vex
                                            && {
                                                let ddx = p.x - pos.x;
                                                let ddy = p.y - pos.y;
                                                let ddz = p.z - pos.z;
                                                ddx * ddx + ddy * ddy + ddz * ddz
                                                    <= 256.0
                                            }
                                    })
                                    .count();
                                summon_ok = (vex_count as i32)
                                    < 1 + self.level_random.next_int(8);
                            }
                            if summon_ok {
                                ai.evoker_pending_spell = 1;
                                ai.evoker_casting_ticks = 100; // getCastingTime
                                ai.evoker_warmup_ticks = 10; // reducedTickDelay(20)
                                ai.evoker_summon_timer = 340; // getCastingInterval
                            } else if ai.evoker_attack_timer <= 0 {
                                ai.evoker_pending_spell = 2;
                                ai.evoker_casting_ticks = 40; // getCastingTime
                                ai.evoker_warmup_ticks = 10; // reducedTickDelay(20)
                                ai.evoker_attack_timer = 100; // getCastingInterval
                            }
                            // Movement: the spell goals carry no MOVE flag.
                            // `AvoidEntityGoal(Player, 8.0, 0.6, 1.0)`
                            // (priority 2) flees while a player is within 8
                            // blocks; otherwise `RandomStrollGoal(0.6)` — the
                            // evoker never chases.
                            let ddy = pp.y - pos.y;
                            let d3_sq = dx * dx + ddy * ddy + dz * dz;
                            if d3_sq < 64.0 {
                                vel = Self::flee_avoidance(
                                    pos,
                                    &pp,
                                    props.speed,
                                    0.6,
                                    1.0,
                                );
                            } else {
                                vel = Self::evoker_stroll(
                                    &mut ai,
                                    pos,
                                    props.speed,
                                    &mut self.level_random,
                                );
                            }
                        }
                    }
                    metavox_entity::EntityType::Ravager => {
                        // MC `MeleeAttackGoal(this, 1.0D, true)` (goal 4):
                        // chase at the lerped `ravager_speed` and attack within
                        // reach. `doHurtTarget` (Ravager.java:327-332) sets
                        // attackTick = 10 and knocks back with
                        // ATTACK_KNOCKBACK (1.5). A shield block cancels the
                        // damage and runs `blockedByItem` (Ravager.java:
                        // 221-235): 50% stun self 40 / 50% strongKnockback.
                        // isImmobile (attack/stun/roar) zeroes movement via
                        // the MOVE control flag.
                        let immobile = ai.ravager_attack_tick > 0
                            || ai.ravager_stunned_tick > 0
                            || ai.ravager_roar_tick > 0;
                        vel = if immobile {
                            metavox_entity::Velocity::default()
                        } else {
                            move_toward(
                                pos,
                                (pp.x, pp.y, pp.z),
                                ai.ravager_speed as f64,
                            )
                        };
                        if Self::within_melee_reach(
                            etype,
                            Some(metavox_entity::EntityType::Player),
                            dist,
                        ) && ai.attack_cooldown <= 0
                        {
                            ai.attack_cooldown = 20; // getAttackInterval default
                            ai.ravager_attack_tick = 10;
                            // MC `Player.isBlockedBy`: shield held + actively
                            // using it + the attack coming from in front (the
                            // horizontal facing check is unmodeled). A block
                            // fully cancels the damage (1.21 shield
                            // `BlocksAttacks` reduction = the full amount) and
                            // fires `blockedByItem`.
                            let blocking = self
                                .using_item
                                .as_ref()
                                .map(|s| {
                                    s.item
                                        == metavox_core::item::ItemId::new(
                                            "minecraft:shield",
                                        )
                                })
                                .unwrap_or(false)
                                && self.input_use_held;
                            // MC `blockedByItem` only fires while not roaring
                            // (`if (this.roarTick == 0)`).
                            if blocking && ai.ravager_roar_tick == 0 {
                                ravager_blocked.push((entity, player.unwrap()));
                            } else {
                                player_attacks.push((entity, props.attack_damage));
                                ravager_melee_knockbacks.push((entity, player.unwrap()));
                            }
                        }
                    }
                    metavox_entity::EntityType::Enderman => {
                        // MC EndermanLookForPlayerGoal.tick +
                        // EndermanFreezeWhenLookedAt.
                        let dy = pp.y - pos.y;
                        let full_dist_sq = dx * dx + dy * dy + dz * dz;
                        if self.player_is_staring_at(mob_eye) && full_dist_sq <= 256.0 {
                            // Freeze goal (MOVE+JUMP flags): stand still and
                            // stare back; teleport away if very close.
                            ai.teleport_time = 0;
                            if full_dist_sq < 16.0 {
                                enderman_teleports.push((entity, None));
                            }
                            vel = metavox_entity::Velocity::default();
                        } else {
                            // Melee chase: MeleeAttackGoal speedModifier 1.0
                            // plus the +0.15 "attacking" MOVEMENT_SPEED
                            // modifier MC adds in `EnderMan.setTarget`.
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed * 1.5);
                            if Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            ) && ai.attack_cooldown <= 0
                            {
                                player_attacks.push((entity, props.attack_damage));
                                ai.attack_cooldown = 20;
                            }
                            if full_dist_sq > 256.0 {
                                ai.teleport_time += 1;
                                // MC `EndermanLookForPlayerGoal.tick`:
                                // `teleportTime++ >= adjustedTickDelay(30)` =
                                // `reducedTickDelay(30)` = 15 on the server.
                                if ai.teleport_time >= 15 {
                                    enderman_teleports.push((entity, Some(pp)));
                                }
                            }
                        }
                    }
                    metavox_entity::EntityType::Witch => {
                        // MC `RangedAttackGoal(1.0, 60, 10.0)` tick
                        // (RangedAttackGoal.java:74-105). The drinking branch
                        // above already zeroed `vel`; `Witch.performRangedAttack`
                        // no-ops while `isDrinkingPotion()`.
                        if !ai.witch_drinking {
                            // d0 is the full 3D distance squared to the target;
                            // `attackRadiusSqr` = 10² = 100.
                            let dy_full = pp.y - pos.y;
                            let full_dist_sq = dx * dx + dy_full * dy_full + dz * dz;
                            let los = self.has_line_of_sight(mob_eye, player_eye.unwrap());
                            if los {
                                ai.witch_see_time += 1;
                            } else {
                                ai.witch_see_time = 0;
                            }
                            // Hold (navigation.stop) inside the radius once the
                            // target has been visible for 5 consecutive ticks;
                            // otherwise close in (speedModifier 1.0).
                            if full_dist_sq <= 100.0 && ai.witch_see_time >= 5 {
                                vel = metavox_entity::Velocity::default();
                            } else {
                                vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            }
                            // MC `--attackTime == 0` fires (LOS required at
                            // that moment, else it re-arms next tick via the
                            // `attackTime < 0` branch); the goal starts with
                            // `attackTime = -1`, so the first shot comes 60
                            // ticks after acquiring the target.
                            ai.witch_attack_time -= 1;
                            if ai.witch_attack_time == 0 {
                                if !los {
                                    // MC `return`s without resetting; the next
                                    // tick's `attackTime < 0` re-arms to 60.
                                } else {
                                    // MC `Witch.performRangedAttack`
                                    // (Witch.java:202-241): aim
                                    // `shoot(d0, d1+d3*0.2, d2, 0.75, 8.0)`
                                    // where d0/d1/d2 are relative to the
                                    // witch's eye (target velocity omitted —
                                    // metavox projectiles have no lead).
                                    let pe = player_eye.unwrap();
                                    let adx = pe[0] - mob_eye[0];
                                    let ady = pe[1] - 1.1 - mob_eye[1];
                                    let adz = pe[2] - mob_eye[2];
                                    let horiz = (adx * adx + adz * adz).sqrt();
                                    let len = (adx * adx + ady * ady + adz * adz)
                                        .sqrt()
                                        .max(1e-5);
                                    let speed = 0.75; // MC shoot velocity
                                    // Potion choice (Raider heal/regeneration
                                    // branch deferred — metavox mobs only
                                    // target players). `d3` (horizontal
                                    // distance including target velocity) is
                                    // approximated by `horiz`.
                                    let target_health = self
                                        .entity_world
                                        .world
                                        .get::<metavox_entity::Health>(player.unwrap())
                                        .map(|h| h.current)
                                        .unwrap_or(0.0);
                                    let target_fx = self.entity_world.world
                                        .get::<metavox_entity::ActiveEffects>(player.unwrap());
                                    let has_target_effect = |ef: metavox_entity::EffectType| {
                                        target_fx.map_or(false, |fx| fx.has(ef))
                                    };
                                    let mut kind = metavox_entity::PotionKind::Harming;
                                    if horiz >= 8.0
                                        && !has_target_effect(
                                            metavox_entity::EffectType::Slowness,
                                        )
                                    {
                                        kind = metavox_entity::PotionKind::Slowness;
                                    } else if target_health >= 8.0
                                        && !has_target_effect(
                                            metavox_entity::EffectType::Poison,
                                        )
                                    {
                                        kind = metavox_entity::PotionKind::Poison;
                                    } else if horiz <= 3.0
                                        && !has_target_effect(
                                            metavox_entity::EffectType::Weakness,
                                        )
                                        && self.level_random.next_float() < 0.25
                                    {
                                        kind = metavox_entity::PotionKind::Weakness;
                                    }
                                    witch_potion_spawns.push((
                                        mob_eye,
                                        [
                                            adx / len * speed,
                                            (ady + horiz * 0.2) / len * speed,
                                            adz / len * speed,
                                        ],
                                        entity,
                                        kind,
                                    ));
                                    // MC `attackTime = floor(f*(max-min) + min)`
                                    // = 60 (attackIntervalMin == Max).
                                    ai.witch_attack_time = 60;
                                }
                            } else if ai.witch_attack_time < 0 {
                                ai.witch_attack_time = 60;
                            }
                        }
                    }
                    metavox_entity::EntityType::Ghast => {
                        // MC `RandomFloatAroundGoal` + `GhastMoveControl` keep
                        // the ghast drifting even while it shoots (the shoot
                        // goal has no MOVE flag).
                        vel = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Velocity>(entity)
                            .copied()
                            .unwrap_or_default();
                        Self::ghast_drift(&mut ai, pos, &mut vel, &mut self.level_random);
                        // MC `GhastShootFireballGoal.tick`: charge while the
                        // target is within 64 blocks with line of sight,
                        // firing a LargeFireball at 20 ticks.
                        let dy = pp.y - pos.y;
                        let full_dist_sq = dx * dx + dy * dy + dz * dz;
                        if full_dist_sq < 4096.0
                            && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        {
                            ai.ghast_charge += 1;
                            if ai.ghast_charge == 20 {
                                // MC aim: spawn 4 blocks ahead along the view
                                // vector (the ghast faces its target, so the
                                // horizontal direction toward it), aimed at
                                // the target's mid-body `getY(0.5)`.
                                let horiz = dist.max(1e-5);
                                let vx = dx / horiz;
                                let vz = dz / horiz;
                                let oy = pos.y + 2.5; // getY(0.5)+0.5, height 4
                                let ox = pos.x + vx * 4.0;
                                let oz = pos.z + vz * 4.0;
                                let tx = pp.x - ox;
                                let ty = pp.y + 0.9 - oy;
                                let tz = pp.z - oz;
                                let len =
                                    (tx * tx + ty * ty + tz * tz).sqrt().max(1e-5);
                                // MC `assignDirectionalMovement`: initial
                                // velocity = direction * accelerationPower 0.1.
                                fireball_spawns.push((
                                    [ox, oy, oz],
                                    [tx / len * 0.1, ty / len * 0.1, tz / len * 0.1],
                                    entity,
                                ));
                                ai.ghast_charge = -40;
                            }
                        } else if ai.ghast_charge > 0 {
                            ai.ghast_charge -= 1;
                        }
                    }
                    metavox_entity::EntityType::Blaze => {
                        // MC `BlazeAttackGoal` (MOVE+LOOK) + `customServerAiStep`
                        // height-offset hover. Start from the current motion so
                        // the rise impulse accumulates.
                        vel = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Velocity>(entity)
                            .copied()
                            .unwrap_or_default();
                        ai.blaze_attack_time -= 1;
                        let dy = pp.y - pos.y;
                        let full_dist_sq = dx * dx + dy * dy + dz * dz;
                        let los = self.has_line_of_sight(mob_eye, player_eye.unwrap());
                        if los {
                            ai.blaze_last_seen = 0;
                        } else {
                            ai.blaze_last_seen += 1;
                        }
                        if full_dist_sq < 4.0 {
                            // Melee: swing every 20 ticks with line of sight.
                            if los {
                                if ai.blaze_attack_time <= 0 {
                                    ai.blaze_attack_time = 20;
                                    player_attacks.push((entity, props.attack_damage));
                                }
                                vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            }
                        } else if full_dist_sq < props.follow_range * props.follow_range && los {
                            // Volley: wind-up (60), then 3 fireballs at 6-tick
                            // spacing, then a 100-tick cooldown.
                            if ai.blaze_attack_time <= 0 {
                                ai.blaze_attack_step += 1;
                                if ai.blaze_attack_step == 1 {
                                    ai.blaze_attack_time = 60;
                                } else if ai.blaze_attack_step <= 4 {
                                    ai.blaze_attack_time = 6;
                                } else {
                                    ai.blaze_attack_time = 100;
                                    ai.blaze_attack_step = 0;
                                }
                                if ai.blaze_attack_step > 1 {
                                    // MC aim: horizontal triangle spread scaled
                                    // by sqrt(sqrt(d0))*0.5, exact mid-body y.
                                    let d4 = full_dist_sq.sqrt().sqrt() * 0.5;
                                    let dev = 2.297 * d4;
                                    let spread = |r: &mut metavox_entity::JavaRandomLcg,
                                                  m: f64| {
                                        m + (r.next_int(2048) as f64 / 1024.0 - 1.0) * dev
                                    };
                                    let fx = spread(&mut self.level_random, dx);
                                    let fz = spread(&mut self.level_random, dz);
                                    let fy = dy; // getY(0.5) heights cancel
                                    let len =
                                        (fx * fx + fy * fy + fz * fz).sqrt().max(1e-5);
                                    small_fireball_spawns.push((
                                        [pos.x, pos.y + 1.4, pos.z],
                                        [fx / len * 0.1, fy / len * 0.1, fz / len * 0.1],
                                        entity,
                                    ));
                                }
                            }
                            // Stands its ground while shooting (no moveTo).
                        } else if ai.blaze_last_seen < 5 {
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                        }
                        // MC `customServerAiStep`: rise toward a target above
                        // the allowed height offset.
                        ai.blaze_height_timer -= 1;
                        if ai.blaze_height_timer <= 0 {
                            ai.blaze_height_timer = 100;
                            // MC random.triangle(0.5, 6.891) (≈ N(0.5, 6.891)),
                            // approximated with a uniform draw.
                            ai.blaze_height_offset = 0.5
                                + (self.level_random.next_int(1379) as f64 / 100.0
                                    - 6.89) as f32;
                        }
                        if player_eye.unwrap()[1]
                            > mob_eye[1] + ai.blaze_height_offset as f64
                        {
                            vel.y += (0.3 - vel.y) * 0.3;
                        }
                    }
                    metavox_entity::EntityType::Phantom => {
                        // MC `PhantomAttackStrategyGoal` + `PhantomSweepAttackGoal`
                        // + `PhantomCircleAroundAnchorGoal` + `PhantomMoveControl`.
                        vel = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Velocity>(entity)
                            .copied()
                            .unwrap_or_default();
                        let hurt_time = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(entity)
                            .map(|h| h.hurt_time)
                            .unwrap_or(0);
                        if ai.phantom_phase == 1 {
                            // SWOOP: steer at the target's mid-body point.
                            let target = [pp.x, pp.y + 0.9, pp.z];
                            ai.phantom_speed = metavox_entity::phantom_speed_ramp(
                                (vel.x, vel.y, vel.z),
                                (
                                    target[0] - pos.x,
                                    target[1] - pos.y,
                                    target[2] - pos.z,
                                ),
                                ai.phantom_speed as f64,
                            ) as f32;
                            let s = metavox_entity::phantom_steer(
                                (vel.x, vel.y, vel.z),
                                (pos.x, pos.y, pos.z),
                                (target[0], target[1], target[2]),
                                ai.phantom_speed as f64,
                            );
                            vel.x = s.0;
                            vel.y = s.1;
                            vel.z = s.2;
                            // MC `PhantomSweepAttackGoal.canContinueToUse`
                            // (Phantom.java:388-405): every 20 ticks the
                            // phantom scans `getEntitiesOfClass(Cat.class,
                            // bbox.inflate(16))`; any cat scares it out of the
                            // swoop — `stop()` drops the target and returns to
                            // CIRCLE (and the strategy goal raises the anchor).
                            ai.phantom_cat_scan -= 1;
                            if ai.phantom_cat_scan <= 0 {
                                ai.phantom_cat_scan = 20;
                                let scared = animal_scan.iter().any(|(_, et, tp, _)| {
                                    *et == metavox_entity::EntityType::Cat
                                        && (tp.x - pos.x).abs() <= 16.0
                                        && (tp.y - pos.y).abs() <= 16.0
                                        && (tp.z - pos.z).abs() <= 16.0
                                });
                                if scared {
                                    ai.phantom_phase = 0;
                                    ai.target = None;
                                    Self::phantom_raise_anchor(
                                        &mut ai,
                                        &self.shared_world,
                                        &mut self.level_random,
                                    );
                                }
                            }
                            // MC hit: phantom box (0.9×0.5) inflated 0.2
                            // intersects the player box (0.6×1.8).
                            let hit = (pos.x - pp.x).abs() < 0.45 + 0.2 + 0.3
                                && (pos.z - pp.z).abs() < 0.45 + 0.2 + 0.3
                                && pos.y + 0.5 + 0.2 > pp.y
                                && pos.y - 0.2 < pp.y + 1.8;
                            if hit {
                                player_attacks.push((entity, props.attack_damage));
                                ai.phantom_phase = 0;
                                // MC strategy goal keeps its swoop timer while
                                // circling; it fires the next sweep from it.
                                Self::phantom_raise_anchor(
                                    &mut ai,
                                    &self.shared_world,
                                    &mut self.level_random,
                                );
                            } else if hurt_time > 0 {
                                // MC abort: hurtTime > 0 returns to CIRCLE.
                                ai.phantom_phase = 0;
                                Self::phantom_raise_anchor(
                                    &mut ai,
                                    &self.shared_world,
                                    &mut self.level_random,
                                );
                            }
                        } else {
                            // CIRCLE: strategy goal counts down the sweep timer.
                            ai.phantom_sweep_timer -= 1;
                            if ai.phantom_sweep_timer <= 0 {
                                ai.phantom_phase = 1;
                                // MC `setAnchorAboveTarget`: target blockPos
                                // above(20 + nextInt(20)), clamped to sea
                                // level + 1.
                                let mut ay = pp.y.floor() as i32
                                    + 20
                                    + self.level_random.next_int(20);
                                if ay < metavox_worldgen::SEA_LEVEL + 1 {
                                    ay = metavox_worldgen::SEA_LEVEL + 1;
                                }
                                ai.phantom_anchor = Some([
                                    pp.x.floor() as i32,
                                    ay,
                                    pp.z.floor() as i32,
                                ]);
                                ai.phantom_sweep_timer =
                                    (8 + self.level_random.next_int(4)) * 20;
                            } else {
                                // Circle-goal per-tick draws + advance toward
                                // the orbit point.
                                Self::phantom_circle_tick(
                                    &mut ai,
                                    pos,
                                    &mut self.level_random,
                                );
                                if let Some(t) = Self::phantom_move_point(&ai) {
                                    ai.phantom_speed =
                                        metavox_entity::phantom_speed_ramp(
                                            (vel.x, vel.y, vel.z),
                                            (
                                                t[0] - pos.x,
                                                t[1] - pos.y,
                                                t[2] - pos.z,
                                            ),
                                            ai.phantom_speed as f64,
                                        ) as f32;
                                    let s = metavox_entity::phantom_steer(
                                        (vel.x, vel.y, vel.z),
                                        (pos.x, pos.y, pos.z),
                                        (t[0], t[1], t[2]),
                                        ai.phantom_speed as f64,
                                    );
                                    vel.x = s.0;
                                    vel.y = s.1;
                                    vel.z = s.2;
                                }
                            }
                        }
                    }
                    metavox_entity::EntityType::Vex => {
                        // MC `VexChargeAttackGoal` (priority 4, MOVE): 1/7
                        // chance to charge toward the target's eye position at
                        // speed 1.0 when `!moveControl.hasWanted()` and
                        // `distSq > 4`. On AABB intersection → doHurtTarget
                        // (4.0) + stop charging. When `distSq < 9` re-aims.
                        // Movement: VexMoveControl steers velocity at
                        // `speed*0.05/dist` toward the wanted point.
                        vel = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Velocity>(entity)
                            .copied()
                            .unwrap_or_default();
                        let eye = [pp.x, pp.y + 1.62, pp.z];
                        let d0 = dist; // horizontal distance for the charge check
                        let dist3_sq = dx * dx + (pp.y - pos.y) * (pp.y - pos.y) + dz * dz;
                        if ai.vex_is_charging {
                            // MC VexChargeAttackGoal tick: AABB intersection
                            // (0.5 radius vs player 0.6×1.8) → hit.
                            let hit = (pos.x - pp.x).abs() < 0.4 + 0.3
                                && (pos.z - pp.z).abs() < 0.4 + 0.3
                                && pos.y + 0.4 > pp.y
                                && pos.y - 0.4 < pp.y + 1.8;
                            if hit {
                                player_attacks.push((entity, props.attack_damage));
                                ai.vex_is_charging = false;
                            } else if dist3_sq < 9.0 {
                                // Re-aim.
                                let s = metavox_entity::vex_steer(
                                    (vel.x, vel.y, vel.z),
                                    (pos.x, pos.y, pos.z),
                                    (eye[0], eye[1], eye[2]),
                                    1.0,
                                );
                                vel.x = s.0;
                                vel.y = s.1;
                                vel.z = s.2;
                                if d0 > 0.01 {
                                    let yaw = (-dx / d0).atan2(dz / d0);
                                    look_updates.push((entity, yaw as f32));
                                }
                            } else {
                                let s = metavox_entity::vex_steer(
                                    (vel.x, vel.y, vel.z),
                                    (pos.x, pos.y, pos.z),
                                    (eye[0], eye[1], eye[2]),
                                    1.0,
                                );
                                vel.x = s.0;
                                vel.y = s.1;
                                vel.z = s.2;
                                if d0 > 0.01 {
                                    let yaw = (-dx / d0).atan2(dz / d0);
                                    look_updates.push((entity, yaw as f32));
                                }
                            }
                        } else if ai.vex_wander_target.is_some() {
                            // Already moving (wander): finish the current
                            // move before considering a charge.
                            let t = ai.vex_wander_target.unwrap();
                            let s = metavox_entity::vex_steer(
                                (vel.x, vel.y, vel.z),
                                (pos.x, pos.y, pos.z),
                                (t[0], t[1], t[2]),
                                0.25,
                            );
                            vel.x = s.0;
                            vel.y = s.1;
                            vel.z = s.2;
                        } else if d0 * d0 > 4.0
                            && self.level_random.next_int(7) == 0
                        {
                            // Start a charge.
                            let s = metavox_entity::vex_steer(
                                (vel.x, vel.y, vel.z),
                                (pos.x, pos.y, pos.z),
                                (eye[0], eye[1], eye[2]),
                                1.0,
                            );
                            vel.x = s.0;
                            vel.y = s.1;
                            vel.z = s.2;
                            ai.vex_is_charging = true;
                            if d0 > 0.01 {
                                let yaw = (-dx / d0).atan2(dz / d0);
                                look_updates.push((entity, yaw as f32));
                            }
                        } else {
                            // Close but not charging: hover and face the
                            // target.
                            vel.x *= 0.9;
                            vel.y *= 0.9;
                            vel.z *= 0.9;
                            if d0 > 0.01 {
                                let yaw = (-dx / d0).atan2(dz / d0);
                                look_updates.push((entity, yaw as f32));
                            }
                        }
                    }
                    metavox_entity::EntityType::Slime
                    | metavox_entity::EntityType::MagmaCube => {
                        // MC `SlimeMoveControl` + `SlimeAttackGoal`: hop
                        // towards the target, jump delay nextInt(20)+10
                        // (×4 magma cubes) divided by 3 while aggressive,
                        // zero horizontal speed between hops; contact damage
                        // every tick (`playerTouch` → `dealDamage`).
                        let magma =
                            etype == metavox_entity::EntityType::MagmaCube;
                        let size = self
                            .entity_world
                            .world
                            .get::<metavox_entity::SlimeSize>(entity)
                            .map(|s| s.0)
                            .unwrap_or(1);
                        let heading = if dist > 0.01 {
                            (dx / dist, dz / dist)
                        } else {
                            (0.0, 0.0)
                        };
                        let jump_power = if magma {
                            0.42 + size as f64 * 0.1 // MC MagmaCube.jumpFromGround
                        } else {
                            0.42
                        };
                        vel = Self::slime_hop_step(
                            &mut ai,
                            on_ground,
                            heading,
                            props.speed,
                            jump_power,
                            &mut self.level_random,
                            true,
                            magma,
                        );
                        // MC `isWithinMeleeAttackRange`: own hitbox inflated by
                        // DEFAULT_ATTACK_REACH (√2.04 − 0.6) vs the player
                        // hitbox (half-width 0.3); slime width = 0.51·size.
                        let reach =
                            size as f64 * 0.51 / 2.0 + (2.04f64.sqrt() - 0.6) + 0.3;
                        // MC `isDealsDamage`: tiny slimes (size ≤ 1) deal no
                        // damage; magma cubes always do.
                        let deals = magma || size > 1;
                        if deals
                            && dist < reach
                            && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                        {
                            player_attacks.push((entity, props.attack_damage));
                        }
                    }
                    metavox_entity::EntityType::Guardian
                    | metavox_entity::EntityType::ElderGuardian => {
                        // MC `GuardianAttackGoal`: hold position and beam.
                        let elder =
                            etype == metavox_entity::EntityType::ElderGuardian;
                        let los =
                            self.has_line_of_sight(mob_eye, player_eye.unwrap());
                        let dy = pp.y - pos.y;
                        let dist3_sq = dx * dx + dy * dy + dz * dz;
                        let magic_bonus = (if hard { 2.0 } else { 0.0 })
                            + (if elder { 2.0 } else { 0.0 });
                        let (bvel, zap, dropped) = Self::guardian_beam_step(
                            &mut ai,
                            los,
                            dist3_sq,
                            elder,
                            magic_bonus,
                            props.attack_damage,
                        );
                        if dropped {
                            ai.target = None;
                        }
                        if let Some(dmg) = zap {
                            player_attacks.push((entity, dmg));
                        }
                        // MC `ElderGuardian.customServerAiStep`
                        // (ElderGuardian.java:65-74): every 1200 ticks apply
                        // MINING_FATIGUE(6000, amp 2) to nearby survival
                        // players within 50 blocks, skipping those who already
                        // carry amp >= 2 lasting >= 1200 ticks
                        // (`MobEffectUtil.addEffectToPlayersAround`).
                        if elder
                            && (ai.tick_count + entity.id() as i32) % 1200 == 0
                            && self.game_mode == crate::world::GameMode::Survival
                            && dist3_sq < 2500.0
                        {
                            let skip = self
                                .entity_world
                                .world
                                .get::<metavox_entity::ActiveEffects>(player.unwrap())
                                .map(|fx| {
                                    fx.get(metavox_entity::EffectType::MiningFatigue).map_or(
                                        false,
                                        |e| e.amplifier >= 2 && !e.ends_within(1199),
                                    )
                                })
                                .unwrap_or(false);
                            if !skip {
                                elder_fatigue_players.push(player.unwrap());
                            }
                        }
                        if !self.in_water_at(pos) && on_ground {
                            // MC `Guardian.aiStep` land flop: hop with a
                            // random ±0.4 horizontal kick and y 0.5.
                            vel = metavox_entity::Velocity {
                                x: (self.level_random.next_float() as f64 * 2.0
                                    - 1.0)
                                    * 0.4,
                                y: 0.5,
                                z: (self.level_random.next_float() as f64 * 2.0
                                    - 1.0)
                                    * 0.4,
                            };
                        } else {
                            vel = bvel;
                        }
                    }
                    metavox_entity::EntityType::Goat => {
                        // MC `GoatAi` RAM activity: prepare → charge; an
                        // active ram runs to completion even if hurt.
                        let ramming = ai.goat_ram_start.is_some()
                            || ai.goat_ram_point.is_some()
                            || ai.goat_ram_prepare > 0;
                        let hurt = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(entity)
                            .map(|h| h.hurt_time > 0)
                            .unwrap_or(false);
                        if hurt && !ramming {
                            // MC `AnimalPanic(2.0)`.
                            vel = Self::flee_avoidance(
                                pos,
                                &pp,
                                props.speed,
                                2.0,
                                2.0,
                            );
                        } else {
                            let baby = self
                                .entity_world
                                .world
                                .get::<metavox_entity::AgeState>(entity)
                                .map(|a| a.is_baby())
                                .unwrap_or(false);
                            let tpos = metavox_entity::Position {
                                x: pp.x,
                                y: pp.y,
                                z: pp.z,
                            };
                            let block_id_at = |x: i32, y: i32, z: i32| {
                                self.shared_world
                                    .read()
                                    .unwrap()
                                    .world
                                    .block_at(x, y, z)
                                    .block_id
                                    .0
                            };
                            let (gv, hit, fin, horn_dropped) = Self::goat_ram_step(
                                &mut ai,
                                pos,
                                &tpos,
                                props.speed,
                                baby,
                                &mut self.level_random,
                                &block_id_at,
                            );
                            vel = gv;
                            if horn_dropped {
                                // MC `Goat.dropHorn`: spawn the goat horn at
                                // the goat (velocity is rolled post-loop).
                                goat_horn_drops.push(metavox_entity::Position {
                                    x: pos.x,
                                    y: pos.y,
                                    z: pos.z,
                                });
                            }
                            if let Some((d, kb)) = hit {
                                player_attacks.push((entity, d));
                                goat_knockbacks.push((
                                    player.unwrap(),
                                    kb,
                                    pos.x - pp.x,
                                    pos.z - pp.z,
                                ));
                            }
                            if fin {
                                ai.target = None;
                            }
                            if !fin
                                && ai.goat_ram_start.is_none()
                                && ai.goat_ram_point.is_none()
                                && ai.goat_ram_prepare == 0
                            {
                                // MC `PrepareRamNearestTarget.start`: pick a
                                // ram candidate beside the target.
                                match self.goat_ram_start_pos(
                                    pos,
                                    tpos.x.floor() as i32,
                                    tpos.y.floor() as i32,
                                    tpos.z.floor() as i32,
                                ) {
                                    Some(start) => {
                                        ai.goat_ram_start = Some(start);
                                        ai.goat_ram_target_block = Some([
                                            tpos.x.floor() as i32,
                                            tpos.y.floor() as i32,
                                            tpos.z.floor() as i32,
                                        ]);
                                        ai.goat_ram_timer = 0;
                                    }
                                    None => {
                                        ai.goat_ram_cooldown = 600;
                                        ai.target = None;
                                    }
                                }
                            }
                        }
                    }
                    metavox_entity::EntityType::Panda => {
                        // MC `PandaAttackGoal` (`MeleeAttackGoal` 1.2,
                        // following) gated on `canPerformAction`; the
                        // `PandaHurtByTargetGoal` target drops once
                        // `gotBamboo`/`didBite` (non-aggressive pandas bite
                        // once per target, MC `doHurtTarget`).
                        let genes = self
                            .entity_world
                            .world
                            .get::<metavox_entity::PandaGenes>(entity)
                            .copied()
                            .unwrap_or_default();
                        let scared = genes.is_worried() && self.weather.thundering;
                        let can_act = !ai.panda_on_back
                            && !scared
                            && ai.panda_eat_counter == 0
                            && ai.panda_roll_counter == 0
                            && !ai.panda_sit;
                        if can_act {
                            vel = move_toward(
                                pos,
                                (pp.x, pp.y, pp.z),
                                props.speed * 1.2,
                            );
                            if Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            ) && ai.attack_cooldown <= 0
                            {
                                player_attacks.push((entity, props.attack_damage));
                                ai.attack_cooldown = 20;
                                if !genes.is_aggressive() {
                                    ai.panda_did_bite = true;
                                }
                            }
                        }
                        if ai.panda_did_bite || ai.panda_got_bamboo {
                            // MC `PandaHurtByTargetGoal.canContinueToUse`.
                            ai.target = None;
                            ai.panda_did_bite = false;
                            ai.panda_got_bamboo = false;
                        }
                    }
                    metavox_entity::EntityType::Dolphin => {
                        // MC `MeleeAttackGoal(6, 1.2, true)`: chase + melee
                        // in water; on land flop-hop (MC Dolphin.tick dry land
                        // branch: random horizontal impulse +0.5 Y + random yaw).
                        let in_water = self.in_water_at(pos);
                        if on_ground && !in_water {
                            // MC dolphin land flop: `onGround(){ delta.add(rand*0.2, 0.5, rand*0.2);
                            // yaw = rand*360; onGround=false; }`
                            vel.x +=
                                (self.level_random.next_float() * 2.0 - 1.0) as f64 * 0.2;
                            vel.z +=
                                (self.level_random.next_float() * 2.0 - 1.0) as f64 * 0.2;
                            vel.y = 0.5;
                            look_updates.push((entity, self.level_random.next_float() * 360.0));
                        } else {
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            if Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            ) && ai.attack_cooldown <= 0
                            {
                                player_attacks.push((entity, props.attack_damage));
                                ai.attack_cooldown = 20;
                            }
                        }
                    }
                    metavox_entity::EntityType::Llama
                    | metavox_entity::EntityType::TraderLlama => {
                        // MC `RangedAttackGoal(1.25, 40, 20.0)`: spit at targets
                        // beyond 4 blocks; `MeleeAttackGoal` when closer.
                        if dist > 4.0 && dist < 20.0 {
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            if ai.llama_spit_cooldown <= 0 {
                                // MC `Llama.spit`: spawn LlamaSpit with 1.5 speed,
                                // 10.0 inaccuracy, aimed at target eye.
                                let pe = player_eye.unwrap();
                                let adx = pe[0] - mob_eye[0];
                                let ady = pe[1] - mob_eye[1];
                                let adz = pe[2] - mob_eye[2];
                                let horiz = (adx * adx + adz * adz).sqrt();
                                let len =
                                    (adx * adx + ady * ady + adz * adz).sqrt().max(1e-5);
                                let speed = 1.5;
                                llama_spits.push((
                                    mob_eye,
                                    [
                                        adx / len * speed,
                                        (ady + horiz * 0.2) / len * speed,
                                        adz / len * speed,
                                    ],
                                    entity,
                                ));
                                ai.llama_spit_cooldown = 40;
                                ai.llama_did_spit = true;
                            }
                        } else if dist <= 4.0 {
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            if Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            ) && ai.attack_cooldown <= 0
                            {
                                player_attacks.push((entity, props.attack_damage));
                                ai.attack_cooldown = 20;
                            }
                        } else {
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                        }
                    }
                    metavox_entity::EntityType::Hoglin | metavox_entity::EntityType::Zoglin => {
                        // MC `MeleeAttack.create(40)` adult / `MeleeAttack.create(15)` baby
                        // with `HoglinBase.hurtAndThrowTarget` knockback.
                        vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                        let is_baby = self
                            .entity_world
                            .world
                            .get::<metavox_entity::AgeState>(entity)
                            .map(|a| a.is_baby())
                            .unwrap_or(false);
                        let interval: i32 = if is_baby { 15 } else { 40 };
                        if Self::within_melee_reach(
                            etype,
                            Some(metavox_entity::EntityType::Player),
                            dist,
                        ) && ai.attack_cooldown <= 0
                        {
                            // MC `HoglinBase.hurtAndThrowTarget`: adult dmg =
                            // (base/2) + random(base); baby dmg = base.
                            let base = props.attack_damage as f64;
                            let dmg = if !is_baby && base > 0.0 {
                                (base / 2.0 + self.level_random.next_int(base as i32) as f64)
                                    as f32
                            } else {
                                props.attack_damage
                            };
                            player_attacks.push((entity, dmg));
                            ai.attack_cooldown = interval;
                            // MC `HoglinBase.throwTarget`: adults only, d2 = atkKnockback - kbr.
                            if !is_baby {
                                hoglin_knockbacks.push((entity, player.unwrap()));
                            }
                        }
                    }
                    metavox_entity::EntityType::Shulker => {
                        // MC `ShulkerAttackGoal`: stationary shooter.
                        // Peek fully open while attacking.
                        ai.shulker_peek = 100;
                        ai.shulker_attack_timer -= 1;
                        let dy = pp.y - pos.y;
                        let full_dist_sq = dx * dx + dy * dy + dz * dz;
                        if full_dist_sq < 400.0 {
                            if ai.shulker_attack_timer <= 0 {
                                ai.shulker_attack_timer =
                                    20 + self.level_random.next_int(10) * 10;
                                // MC `ShulkerAttackGoal.performServerAttack`: the
                                // bullet spawns at the shulker's eye (bbHeight 2.0,
                                // eye height = 0.5×bbHeight → y + 1.0) and homes on
                                // the target entity; the initial flight direction is
                                // `ShulkerBullet.selectNextMoveDirection` at spawn,
                                // excluding the attach-face axis (the wall).
                                let eye = [pos.x, pos.y + 1.0, pos.z];
                                let axis = shulker_attach_axis(ai.shulker_attach_face);
                                shulker_bullet_spawns.push((eye, entity, player.unwrap(), axis));
                            }
                        } else {
                            // Target too far, disengage.
                            ai.target = None;
                        }
                    }
                    metavox_entity::EntityType::Drowned => {
                        // MC goal priorities: 1 DrownedGoToWaterGoal (MOVE),
                        // 2 DrownedTridentAttackGoal / DrownedAttackGoal
                        // (MOVE+LOOK), 7 RandomStrollGoal. The MOVE flag
                        // conflict makes the water goal block attacks while
                        // it runs.
                        let in_water = self.in_water_at(pos);
                        if daytime && !in_water {
                            // `DrownedGoToWaterGoal.canUse`: bright ∧ dry ∧ a
                            // water block within 10 random ±10 x/z probes
                            // (`nearest_water_block` stands in for the
                            // random probe). Seeking water suspends the
                            // attack goals.
                            ai.drowned_trident_time = -1;
                            ai.drowned_see_time = 0;
                            if let Some(w) = self.nearest_water_block(pos, 10, 5) {
                                vel = move_toward(
                                    pos,
                                    (
                                        w[0] as f64 + 0.5,
                                        w[1] as f64,
                                        w[2] as f64 + 0.5,
                                    ),
                                    props.speed,
                                );
                            }
                        } else if ai.drowned_has_trident {
                            // `DrownedTridentAttackGoal` (RangedAttackGoal
                            // (1.0, 40, 10.0)): stand still at ≤10 blocks
                            // after 5 consecutive LOS ticks, throw every 40
                            // ticks; otherwise walk toward the target.
                            let los =
                                self.has_line_of_sight(mob_eye, player_eye.unwrap());
                            if los {
                                ai.drowned_see_time += 1;
                            } else {
                                ai.drowned_see_time = 0;
                            }
                            if dist_sq <= 100.0 && ai.drowned_see_time >= 5 {
                                // Stand still (navigation stopped).
                            } else {
                                vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            }
                            ai.drowned_trident_time -= 1;
                            if ai.drowned_trident_time == 0 {
                                if los {
                                    // MC `Drowned.performRangedAttack`
                                    // (Drowned.java:264-279): trident spawns
                                    // at eyeY − 0.1, aims at
                                    // `target.getY(0.3333)` (feet +
                                    // height/3), lobs `d1 + d3*0.2`, speed
                                    // 1.6, inaccuracy `14 − difficultyId*4`.
                                    // `Projectile.shoot` adds a per-axis
                                    // triangle jitter
                                    // `0.0172275*f1*(nextDouble()−nextDouble())`.
                                    let trident_y = mob_eye[1] - 0.1;
                                    let d0 = pp.x - pos.x;
                                    let d1 =
                                        (pp.y + 1.8 * 0.3333333333333333) - trident_y;
                                    let d2 = pp.z - pos.z;
                                    let d3 = (d0 * d0 + d2 * d2).sqrt();
                                    let inacc = 14.0
                                        - match self.combat_difficulty() {
                                            metavox_entity::Difficulty::Peaceful => 0,
                                            metavox_entity::Difficulty::Easy => 1,
                                            metavox_entity::Difficulty::Normal => 2,
                                            metavox_entity::Difficulty::Hard => 3,
                                        } as f64
                                            * 4.0;
                                    let len = (d0 * d0 + d1 * d1 + d2 * d2)
                                        .sqrt()
                                        .max(1e-5);
                                    let jx = 0.0172275 * inacc
                                        * (self.level_random.next_double()
                                            - self.level_random.next_double());
                                    let jy = 0.0172275 * inacc
                                        * (self.level_random.next_double()
                                            - self.level_random.next_double());
                                    let jz = 0.0172275 * inacc
                                        * (self.level_random.next_double()
                                            - self.level_random.next_double());
                                    trident_spawns.push((
                                        [pos.x, trident_y, pos.z],
                                        [
                                            (d0 / len + jx) * 1.6,
                                            ((d1 + d3 * 0.2) / len + jy) * 1.6,
                                            (d2 / len + jz) * 1.6,
                                        ],
                                        entity,
                                    ));
                                }
                                ai.drowned_trident_time = 40;
                            } else if ai.drowned_trident_time < 0 {
                                ai.drowned_trident_time = 40;
                            }
                        } else {
                            // `DrownedAttackGoal` (ZombieAttackGoal): melee
                            // with the okTarget gate already applied at target
                            // acquisition.
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            if Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            ) && ai.attack_cooldown <= 0
                            {
                                player_attacks.push((entity, props.attack_damage));
                                ai.attack_cooldown = 20;
                                // MC `Zombie.doHurtTarget` (Zombie.java:
                                // 324-337) — Drowned inherits it: on-fire
                                // drowneds ignite the victim.
                                if self
                                    .entity_world
                                    .world
                                    .get::<metavox_entity::OnFire>(entity)
                                    .map(|f| f.0 > 0)
                                    .unwrap_or(false)
                                {
                                    let eff = self.effective_difficulty();
                                    if self.level_random.next_float() < eff * 0.3 {
                                        zombie_ignites
                                            .push((player.unwrap(), 40 * eff as i32));
                                    }
                                }
                            }
                        }
                    }
                    metavox_entity::EntityType::ZombifiedPiglin => {
                        // MC goals (ZombifiedPiglin.addBehaviourGoals):
                        // 1 SpearUseGoal (spear piglins), 2 ZombieAttackGoal
                        // (melee), 7 stroll. SpearUseGoal holds MOVE+LOOK, so
                        // while it runs the melee goal is blocked; sword
                        // piglins use the inherited melee.
                        if ai.zombified_piglin_has_spear {
                            // MC `SpearUseGoal<>(this, 1.0, 1.0, 10.0F,
                            // 2.0F)`: approach while >10 blocks, then a
                            // `reducedTickDelay(14+275)` = 145-tick windup
                            // during which the kinetic golden spear stabs the
                            // player, then flee 9-11 blocks away for up to
                            // `reducedTickDelay(100)` = 50 ticks, repeat.
                            let dy3 = pp.y - pos.y;
                            let full_sq = dx * dx + dy3 * dy3 + dz * dz;
                            let full_d = full_sq.sqrt();
                            match ai.spear_state {
                                0 => {
                                    if full_sq > 100.0 {
                                        // Approach (speedModifierWhenRepositioning 1.0).
                                        vel = move_toward(
                                            pos,
                                            (pp.x, pp.y, pp.z),
                                            props.speed,
                                        );
                                    } else {
                                        // `startEngagement` +
                                        // `startUsingItem(MAIN_HAND)`.
                                        ai.spear_state = 1;
                                        ai.spear_engage_time = 145;
                                    }
                                }
                                1 => {
                                    // Windup: the navigation from the approach
                                    // phase keeps the mob closing while the
                                    // spear is used; `KineticWeapon.damageEntities`
                                    // ticks every tick.
                                    vel = move_toward(
                                        pos,
                                        (pp.x, pp.y, pp.z),
                                        props.speed,
                                    );
                                    ai.spear_engage_time -= 1;
                                    let spent = 145 - ai.spear_engage_time;
                                    // `j = getUseDuration(72000) − i` ≥ 14
                                    // delay, then damage condition
                                    // `j−14 ≤ 275 ∧ d3 ≥ 4.6·0.2 = 0.92`.
                                    // `d3 = look·motion(×20) − target·look`;
                                    // the player is approximated standing
                                    // still, so d3 = speed×20 (0.23/0.28 →
                                    // 4.6/5.6). `effectiveMaxRange` for a mob
                                    // = 6.5×0.5 = 3.25 (+0.125 hitbox margin).
                                    if spent >= 14
                                        && full_d < 3.375
                                        && ai.spear_contact_cooldown <= 0
                                    {
                                        // dmg = ATTACK_DAMAGE base 5.0 +
                                        // floor(d3 × 0.7 multiplier).
                                        let d3 = props.speed * 20.0;
                                        let dmg =
                                            5.0 + (d3 * 0.7).floor();
                                        player_attacks.push((entity, dmg as f32));
                                        ai.spear_contact_cooldown = 10;
                                    } else if ai.spear_contact_cooldown > 0 {
                                        ai.spear_contact_cooldown -= 1;
                                    }
                                    if ai.spear_engage_time <= 0 {
                                        // `stopUsingItem` + `getPosAway` +
                                        // fleeingTime = 1.
                                        ai.spear_state = 2;
                                        ai.spear_flee_time = 1;
                                        ai.spear_away_pos = Self::spear_away_spot(
                                            &mut self.level_random,
                                            &self.shared_world,
                                            [pos.x, pos.y, pos.z],
                                            [pp.x, pp.y, pp.z],
                                            (9.0 - full_d).max(0.0),
                                            (11.0 - full_d).max(1.0),
                                        );
                                    }
                                }
                                _ => {
                                    // Flee to awayPos; done on arrival or after
                                    // `MAX_FLEEING_TIME` (50) ticks, then the
                                    // goal restarts (approach).
                                    ai.spear_flee_time += 1;
                                    let done = ai.spear_flee_time > 50;
                                    let arrived = ai
                                        .spear_away_pos
                                        .map(|a| {
                                            let adx = a[0] - pos.x;
                                            let ady = a[1] - pos.y;
                                            let adz = a[2] - pos.z;
                                            adx * adx + ady * ady + adz * adz < 1.0
                                        })
                                        .unwrap_or(false);
                                    if done || arrived {
                                        ai.spear_state = 0;
                                        ai.spear_away_pos = None;
                                    } else if let Some(away) = ai.spear_away_pos {
                                        vel = move_toward(
                                            pos,
                                            (away[0], away[1], away[2]),
                                            props.speed,
                                        );
                                    }
                                }
                            }
                        } else {
                            // `ZombieAttackGoal` (inherited): plain melee.
                            // `Zombie.doHurtTarget`'s ignite never applies —
                            // the main hand holds a golden sword.
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            if Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            ) && ai.attack_cooldown <= 0
                            {
                                player_attacks.push((entity, props.attack_damage));
                                ai.attack_cooldown = 20;
                            }
                        }
                    }
                    metavox_entity::EntityType::Creaking => {
                        // MC CreakingAi FIGHT: `SetWalkTargetFromAttackTarget
                        // IfTargetOutOfReach(1.0)` (full speed toward the
                        // target) + `MeleeAttack.create(Creaking::canMove, 40)`
                        // (interval 40, gated by canMove). Frozen
                        // (`!canMove`) → the CreakingMoveControl does
                        // nothing, so the creaking stands still.
                        if ai.creaking_can_move {
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            if Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            ) && ai.attack_cooldown <= 0
                            {
                                // MC `doHurtTarget` → 15-tick attack wind-up
                                // + CREAKING_ATTACK sound.
                                player_attacks.push((entity, props.attack_damage));
                                ai.attack_cooldown = 40;
                                ai.creaking_attack_anim = 15;
                            }
                        } else {
                            vel = metavox_entity::Velocity::default();
                        }
                    }
                    metavox_entity::EntityType::Warden => {
                        // MC `Warden` brain (WardenAi.java): activities
                        // EMERGE (134 ticks) → FIGHT / SNIFF / IDLE. The
                        // engine's vibration system is absent, so a dormant
                        // warden emerges when the player comes within 16
                        // blocks (approximation of a vibration).
                        if ai.warden_dormant {
                            let ddy = pp.y - pos.y;
                            let d3sq = dx * dx + ddy * ddy + dz * dz;
                            if d3sq < 256.0 {
                                ai.warden_dormant = false;
                                ai.warden_emerge_ticks = 134; // EMERGE_DURATION
                            }
                            vel = metavox_entity::Velocity::default();
                        } else if ai.warden_emerge_ticks > 0 {
                            ai.warden_emerge_ticks -= 1;
                            vel = metavox_entity::Velocity::default();
                        } else if ai.warden_sniff_ticks > 0 {
                            // MC `Sniffing` (SNIFFING_DURATION 84): stands
                            // still sniffing.
                            ai.warden_sniff_ticks -= 1;
                            vel = metavox_entity::Velocity::default();
                        } else {
                            let ddy = pp.y - pos.y;
                            let d3sq = dx * dx + ddy * ddy + dz * dz;
                            // MC `SonicBoom` behavior: 60-tick charge, fires
                            // at tick 34, needs the target within 15 xz / 20 y.
                            if ai.warden_sonic_ticks > 0 {
                                ai.warden_sonic_ticks -= 1;
                                if ai.warden_sonic_ticks == 34 {
                                    sonic_boom_hits.push((entity, player.unwrap()));
                                }
                                if ai.warden_sonic_ticks == 0 {
                                    ai.warden_sonic_cooldown = 40; // SonicBoom.COOLDOWN
                                }
                                vel = metavox_entity::Velocity::default();
                            } else {
                                if ai.warden_sonic_cooldown > 0 {
                                    ai.warden_sonic_cooldown -= 1;
                                }
                                if ai.warden_sonic_cooldown <= 0
                                    && dx * dx + dz * dz <= 225.0
                                    && ddy.abs() <= 20.0
                                    && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                                {
                                    ai.warden_sonic_ticks = 60; // SonicBoom.DURATION
                                }
                            }
                            // MC `Warden.applyDarknessAround`: DARKNESS (260)
                            // to players within 20 blocks every 120 ticks
                            // while angry (anger > 0).
                            ai.warden_darkness_timer -= 1;
                            if ai.warden_darkness_timer <= 0 {
                                ai.warden_darkness_timer = 120; // DARKNESS_INTERVAL
                                if ai.warden_anger > 0 && d3sq <= 400.0 {
                                    warden_darkness_players.push(player.unwrap());
                                }
                            }
                            // MC `TryToSniff` (SNIFF_COOLDOWN 100) when the
                            // warden has no attack target.
                            if ai.target.is_none() {
                                ai.warden_sniff_cooldown -= 1;
                                if ai.warden_sniff_cooldown <= 0 {
                                    ai.warden_sniff_cooldown = 100;
                                    ai.warden_sniff_ticks = 84; // SNIFFING_DURATION
                                }
                            }
                            // MC `MeleeAttack.create(18)` — 30.0 damage
                            // (Warden.ATTACK_DAMAGE), 18-tick interval.
                            vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                            if Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            ) && ai.attack_cooldown <= 0
                            {
                                player_attacks.push((entity, props.attack_damage));
                                ai.attack_cooldown = 18;
                            }
                        }
                    }
                    metavox_entity::EntityType::EnderDragon => {
                        // Engine subset of the 12-phase machine
                        // (`EnderDragonPhase`): HOVERING (orbit the island at
                        // 100,48,0, radius 40, speed 2.0) → STRAFE_PLAYER
                        // (DragonFireball every ~100 ticks) / CHARGE_PLAYER
                        // (dive, 10.0 contact damage) → SITTING_FLAMING
                        // (below 50% health, dragon-breath cloud at the
                        // player) → DYING (standstill; 12000 XP is spawned in
                        // tick_death_drops). Ground-flight approximation: the
                        // engine's flying list omits the dragon, so the arm
                        // drives vertical motion directly.
                        let health = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(entity)
                            .map(|h| h.current)
                            .unwrap_or(200.0);
                        if ai.dragon_phase != 3 && health < 100.0 {
                            // Below 50% health: settle into the flaming phase
                            // (MC `DragonLandingApproachPhase` → LANDING →
                            // SITTING_FLAMING).
                            ai.dragon_phase = 3;
                            ai.dragon_phase_timer = 600;
                        }
                        if ai.dragon_phase == 4 {
                            vel = metavox_entity::Velocity::default();
                        } else {
                            match ai.dragon_phase {
                                0 => {
                                    // HOVERING: circle the anchor at radius
                                    // 40, speed 2.0 (MC `DragonHoldingPatternPhase`).
                                    if ai.dragon_anchor.is_none() {
                                        ai.dragon_anchor = Some([100.0, 48.0, 0.0]);
                                    }
                                    let a = ai.dragon_anchor.unwrap();
                                    ai.dragon_angle += 2.0 / 40.0;
                                    let tx = a[0] + 40.0 * ai.dragon_angle.cos();
                                    let tz = a[2] + 40.0 * ai.dragon_angle.sin();
                                    let ty = a[1] + 12.0;
                                    let mx = tx - pos.x;
                                    let my = ty - pos.y;
                                    let mz = tz - pos.z;
                                    let len = (mx * mx + my * my + mz * mz).sqrt().max(1e-5);
                                    vel.x = mx / len * 2.0;
                                    vel.y = my / len * 2.0;
                                    vel.z = mz / len * 2.0;
                                    let ddy = pp.y - pos.y;
                                    let d3sq = dx * dx + ddy * ddy + dz * dz;
                                    if d3sq <= 1600.0
                                        && self.has_line_of_sight(mob_eye, player_eye.unwrap())
                                    {
                                        // Close → CHARGE_PLAYER, far → strafe.
                                        ai.dragon_phase = if d3sq > 900.0 { 1 } else { 2 };
                                        ai.dragon_phase_timer = 100;
                                        ai.dragon_fireball_charge = 0;
                                    }
                                }
                                1 => {
                                    // STRAFE_PLAYER: orbit at radius 30 while
                                    // lobbing DragonFireballs every ~100 ticks
                                    // (fireballCharge counts to 5 × 20).
                                    let a = ai.dragon_anchor.unwrap_or([100.0, 48.0, 0.0]);
                                    ai.dragon_angle += 2.0 / 30.0;
                                    let tx = a[0] + 30.0 * ai.dragon_angle.cos();
                                    let tz = a[2] + 30.0 * ai.dragon_angle.sin();
                                    let ty = a[1] + 12.0;
                                    let mx = tx - pos.x;
                                    let my = ty - pos.y;
                                    let mz = tz - pos.z;
                                    let len = (mx * mx + my * my + mz * mz).sqrt().max(1e-5);
                                    vel.x = mx / len * 2.0;
                                    vel.y = my / len * 2.0;
                                    vel.z = mz / len * 2.0;
                                    ai.dragon_fireball_charge += 1;
                                    if ai.dragon_fireball_charge >= 5 {
                                        ai.dragon_fireball_charge = 0;
                                        let pe = player_eye.unwrap();
                                        let ax = pe[0] - pos.x;
                                        let ay = pe[1] - pos.y;
                                        let az = pe[2] - pos.z;
                                        let alen =
                                            (ax * ax + ay * ay + az * az).sqrt().max(1e-5);
                                        // MC `DragonStrafePlayerPhase`: the
                                        // fireball is a `DragonFireball` with
                                        // normalized heading; tick_arrows
                                        // spawns the dragon-breath cloud on
                                        // impact.
                                        dragon_fireball_spawns.push((
                                            [pos.x, pos.y + 2.0, pos.z],
                                            [ax / alen, ay / alen, az / alen],
                                            entity,
                                        ));
                                    }
                                    ai.dragon_phase_timer -= 1;
                                    if ai.dragon_phase_timer <= 0 {
                                        ai.dragon_phase = 0;
                                    }
                                }
                                2 => {
                                    // CHARGE_PLAYER: dive at speed 2.5, 10.0
                                    // contact damage (MC `EnderDragon.hurt`).
                                    let mx = pp.x - pos.x;
                                    let my = pp.y - pos.y;
                                    let mz = pp.z - pos.z;
                                    let len = (mx * mx + my * my + mz * mz).sqrt().max(1e-5);
                                    vel.x = mx / len * 2.5;
                                    vel.y = my / len * 2.5;
                                    vel.z = mz / len * 2.5;
                                    ai.dragon_phase_timer -= 1;
                                    if dist < 3.0 {
                                        player_attacks.push((entity, 10.0));
                                        ai.dragon_phase = 0;
                                    } else if len > 60.0 || ai.dragon_phase_timer <= 0 {
                                        ai.dragon_phase = 0;
                                    }
                                }
                                _ => {
                                    // SITTING_FLAMING: settle to the ground and
                                    // breathe dragon breath at the player every
                                    // 200 ticks (`DragonSittingFlamingPhase`).
                                    ai.dragon_phase_timer -= 1;
                                    if ai.dragon_phase_timer == 590
                                        || (ai.dragon_phase_timer > 0
                                            && ai.dragon_phase_timer % 200 == 0)
                                    {
                                        dragon_breath_spawns.push((
                                            [pp.x, pp.y, pp.z],
                                            entity,
                                        ));
                                    }
                                    let gy = self
                                        .shared_world
                                        .read()
                                        .unwrap()
                                        .heightmap
                                        .ground_y(pos.x, pos.z);
                                    if pos.y > gy + 1.0 {
                                        vel = move_toward(pos, (pos.x, gy, pos.z), 1.0);
                                    } else {
                                        vel = metavox_entity::Velocity::default();
                                    }
                                    if ai.dragon_phase_timer <= 0 {
                                        ai.dragon_phase = 0;
                                    }
                                }
                            }
                        }
                    }
                    metavox_entity::EntityType::Wither => {
                        // MC `WitherBoss.customServerAiStep` (WitherBoss.java:
                        // 242-359): 220-tick invulnerability on spawn with a
                        // power-7 explosion when it ends; then the two side
                        // heads shoot WitherSkulls every 10+nextInt(10) ticks
                        // (40+nextInt(20) after a hit) at targets within 900
                        // dist² + LOS; 1.0 heal every 20 ticks; hurt triggers
                        // a 20-tick block-destruction countdown. The task's
                        // dash (below 50% health, block-destroying charge) is
                        // an approximation — MC has no dash goal.
                        if ai.wither_invuln_ticks > 0 {
                            ai.wither_invuln_ticks -= 1;
                            if ai.wither_invuln_ticks == 0 {
                                wither_explosions
                                    .push((entity, [pos.x, pos.y + 1.0, pos.z]));
                            }
                            vel = metavox_entity::Velocity::default();
                        } else {
                            // MC `tickCount % 20 == 0 → heal(1.0)` (applied
                            // after the loop — the query2 borrows MobAi).
                            if self.game_time % 20 == 0 {
                                wither_heal.push(entity);
                            }
                            // Task-scope dash: below 50% health (150 of 300)
                            // the wither charges the target at 2.0 speed,
                            // destroying blocks along the way.
                            let health = self
                                .entity_world
                                .world
                                .get::<metavox_entity::Health>(entity)
                                .map(|h| h.current)
                                .unwrap_or(300.0);
                            if ai.wither_dash_ticks > 0 {
                                ai.wither_dash_ticks -= 1;
                                let mx = pp.x - pos.x;
                                let my = (pp.y + 1.0) - pos.y;
                                let mz = pp.z - pos.z;
                                let len =
                                    (mx * mx + my * my + mz * mz).sqrt().max(1e-5);
                                vel.x = mx / len * 2.0;
                                vel.y = my / len * 2.0;
                                vel.z = mz / len * 2.0;
                                // Destroy blocks in the wither box while
                                // dashing (MC `canDestroy` non-air).
                                wither_block_destroys.push([
                                    pos.x.floor() as i32,
                                    pos.y.floor() as i32,
                                    pos.z.floor() as i32,
                                ]);
                            } else {
                                if ai.wither_dash_cooldown > 0 {
                                    ai.wither_dash_cooldown -= 1;
                                }
                                if health <= 150.0
                                    && ai.wither_dash_cooldown <= 0
                                    && dist > 4.0
                                    && self.level_random.next_int(100) == 0
                                {
                                    ai.wither_dash_ticks = 10;
                                    ai.wither_dash_cooldown = 200;
                                } else {
                                    vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                                }
                            }
                            // MC side-head skulls (heads 1 and 2 at ±1.3 along
                            // the yaw, y + 3.0).
                            let yaw = self
                                .entity_world
                                .world
                                .get::<metavox_entity::WalkAnim>(entity)
                                .map(|a| a.body_rot as f64 * std::f64::consts::PI / 180.0)
                                .unwrap_or(0.0);
                            let pe = player_eye.unwrap();
                            let d3sq = dx * dx + (pp.y - pos.y) * (pp.y - pos.y) + dz * dz;
                            let los = self.has_line_of_sight(mob_eye, pe);
                            for i in 0..2 {
                                ai.wither_head_timers[i] -= 1;
                                if ai.wither_head_timers[i] <= 0 {
                                    let sign = if i == 0 { 1.0 } else { -1.0 };
                                    let hx = pos.x + sign * yaw.cos() * 1.3;
                                    let hz = pos.z + sign * yaw.sin() * 1.3;
                                    let hy = pos.y + 3.0;
                                    if d3sq <= 900.0 && los {
                                        let ax = pe[0] - hx;
                                        let ay = pe[1] - hy;
                                        let az = pe[2] - hz;
                                        let alen =
                                            (ax * ax + ay * ay + az * az).sqrt().max(1e-5);
                                        wither_skull_spawns.push((
                                            [hx, hy, hz],
                                            [ax / alen, ay / alen, az / alen],
                                            entity,
                                        ));
                                        // MC: after a hit, 40 + nextInt(20).
                                        ai.wither_head_timers[i] =
                                            40 + self.level_random.next_int(20);
                                    } else {
                                        // MC: 10 + nextInt(10) idle re-roll.
                                        ai.wither_head_timers[i] =
                                            10 + self.level_random.next_int(10);
                                    }
                                }
                            }
                            // MC `destroyBlocksTick` — a 20-tick countdown set
                            // on hurt, then the box is cleared (mobGriefing).
                            if ai.wither_destroy_timer > 0 {
                                ai.wither_destroy_timer -= 1;
                                if ai.wither_destroy_timer == 0 {
                                    wither_block_destroys.push([
                                        pos.x.floor() as i32,
                                        pos.y.floor() as i32,
                                        pos.z.floor() as i32,
                                    ]);
                                }
                            }
                        }
                    }
                    _ => {
                        // Melee (zombie / spider).
                        vel = move_toward(pos, (pp.x, pp.y, pp.z), props.speed);
                        if Self::within_melee_reach(
                            etype,
                            Some(metavox_entity::EntityType::Player),
                            dist,
                        ) && ai.attack_cooldown <= 0
                        {
                            player_attacks.push((entity, props.attack_damage));
                            ai.attack_cooldown = 20;
                            // MC `Zombie.doHurtTarget` (Zombie.java:324-337):
                            // empty main hand ∧ self on fire ∧
                            // `nextFloat() < f*0.3` → ignite the victim for
                            // `2*(int)f` seconds = 40·(int)f ticks. Husk
                            // overrides doHurtTarget (hunger only); Drowned /
                            // ZombieVillager / ZombifiedPiglin inherit it —
                            // ZombifiedPiglin is handled above (never ignites,
                            // main hand always holds a weapon).
                            if matches!(
                                etype,
                                metavox_entity::EntityType::Zombie
                                    | metavox_entity::EntityType::ZombieVillager
                                    | metavox_entity::EntityType::Drowned
                            ) && self
                                .entity_world
                                .world
                                .get::<metavox_entity::OnFire>(entity)
                                .map(|f| f.0 > 0)
                                .unwrap_or(false)
                            {
                                let eff = self.effective_difficulty();
                                if self.level_random.next_float() < eff * 0.3 {
                                    zombie_ignites
                                        .push((player.unwrap(), 40 * eff as i32));
                                }
                            }
                        }
                        // MC `LeapAtTargetGoal` (LeapAtTargetGoal.java):
                        // canUse = no vehicle ∧ target within 3D [4, 16]² ∧
                        // onGround ∧ `nextInt(reducedTickDelay(5) = 3) == 0`;
                        // start = keep 20% of current horizontal motion, add
                        // the horizontal direction ×0.4, add 0.4 to y.
                        let dy_leap = pp.y - pos.y;
                        let full_sq = dx * dx + dy_leap * dy_leap + dz * dz;
                        if (etype == metavox_entity::EntityType::Spider
                            || etype == metavox_entity::EntityType::CaveSpider)
                            && on_ground
                            && full_sq >= 4.0
                            && full_sq <= 16.0
                            && self.level_random.next_int(3) == 0
                        {
                            let hsq = dx * dx + dz * dz;
                            let (ux, uz) = if hsq > 1.0e-4 {
                                let hd = hsq.sqrt();
                                (dx / hd * 0.4, dz / hd * 0.4)
                            } else {
                                (0.0, 0.0)
                            };
                            vel.x = vel.x * 0.2 + ux;
                            vel.y += 0.4;
                            vel.z = vel.z * 0.2 + uz;
                        }
                        // MC `SpiderAttackGoal.canContinueToUse`: in bright light
                        // a spider randomly loses interest (1% per tick) and drops
                        // its target.
                        if (etype == metavox_entity::EntityType::Spider
                            || etype == metavox_entity::EntityType::CaveSpider)
                            && self.light_magic_value(mob_eye) >= 0.5
                            && self.level_random.next_int(100) == 0
                        {
                            ai.target = None;
                        }
                        // MC `CaveSpider.doHurtTarget`: apply Poison (7s Normal,
                        // 15s Hard) on melee hit.
                        if etype == metavox_entity::EntityType::CaveSpider
                            && Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            )
                            && ai.attack_cooldown <= 0
                        {
                            cave_spider_poisons.push(player.unwrap());
                        }
                        // MC `Husk.doHurtTarget` (Husk.java:58-65): HUNGER for
                        // `140 * (int)effectiveDifficulty` ticks, main hand
                        // empty (our zombies never hold items, so the gate is
                        // always open).
                        if etype == metavox_entity::EntityType::Husk
                            && Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            )
                            && ai.attack_cooldown <= 0
                        {
                            husk_hungers.push(player.unwrap());
                        }
                        // MC `WitherSkeleton.doHurtTarget`
                        // (WitherSkeleton.java:92-97): WITHER for 200 ticks.
                        if etype == metavox_entity::EntityType::WitherSkeleton
                            && Self::within_melee_reach(
                                etype,
                                Some(metavox_entity::EntityType::Player),
                                dist,
                            )
                            && ai.attack_cooldown <= 0
                        {
                            wither_skeleton_withers.push(player.unwrap());
                        }
                    }
                }
            } else if let Some(mt) = targeting_mob {
                // Mob-vs-mob melee (MC MeleeAttackGoal on a non-player target,
                // e.g. wolves hunting prey/skeletons).
                let tpos = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Position>(mt)
                    .copied();
                let alive = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(mt)
                    .map(|h| !h.is_dead())
                    .unwrap_or(false);
                if let (true, Some(tpos)) = (alive, tpos) {
                    let dx = tpos.x - pos.x;
                    let dz = tpos.z - pos.z;
                    let dist_sq = dx * dx + dz * dz;
                    let dist = dist_sq.sqrt();
                    // MC `isWithinMeleeAttackRange` uses the target's hitbox
                    // width (`getAttackReachSqr` legacy: `+ target.getBbWidth()`).
                    let ttype = self
                        .entity_world
                        .world
                        .get::<metavox_entity::EntityType>(mt)
                        .copied();
                    if etype == metavox_entity::EntityType::SnowGolem {
                        // MC RangedAttackGoal(1.25, 20, 10.0): hold position
                        // inside the 10-block radius (with line of sight) and
                        // throw every 20 ticks; otherwise close in.
                        let dy = tpos.y - pos.y;
                        let full_d2 = dx * dx + dy * dy + dz * dz;
                        let ttype = self
                            .entity_world
                            .world
                            .get::<metavox_entity::EntityType>(mt)
                            .copied();
                        let target_eye = [
                            tpos.x,
                            tpos.y + ttype.map(Self::eye_height).unwrap_or(1.0),
                            tpos.z,
                        ];
                        if full_d2 <= 100.0
                            && self.has_line_of_sight(mob_eye, target_eye)
                        {
                            if ai.attack_cooldown <= 0 {
                                // MC `shoot(d0, eyeY-1.1 + dist*0.2 - y, d2, 1.6, 12)`.
                                let sy = target_eye[1] - 1.1 + dist * 0.2 - mob_eye[1];
                                let len = (dx * dx + sy * sy + dz * dz).sqrt().max(1e-5);
                                snowball_spawns.push((
                                    mob_eye,
                                    [dx / len * 1.6, sy / len * 1.6, dz / len * 1.6],
                                    entity,
                                ));
                                ai.attack_cooldown = 20;
                            }
                        } else {
                            vel = move_toward(
                                pos,
                                (tpos.x, tpos.y, tpos.z),
                                props.speed * 1.25,
                            );
                        }
                    } else if matches!(
                        etype,
                        metavox_entity::EntityType::Guardian
                            | metavox_entity::EntityType::ElderGuardian
                    ) {
                        // MC `GuardianAttackGoal` on squid/axolotl targets.
                        let elder =
                            etype == metavox_entity::EntityType::ElderGuardian;
                        let ttype = self
                            .entity_world
                            .world
                            .get::<metavox_entity::EntityType>(mt)
                            .copied();
                        let target_eye = [
                            tpos.x,
                            tpos.y + ttype.map(Self::eye_height).unwrap_or(0.5),
                            tpos.z,
                        ];
                        let los = self.has_line_of_sight(mob_eye, target_eye);
                        let dy = tpos.y - pos.y;
                        let dist3_sq = dx * dx + dy * dy + dz * dz;
                        let magic_bonus = (if hard { 2.0 } else { 0.0 })
                            + (if elder { 2.0 } else { 0.0 });
                        let (bvel, zap, dropped) = Self::guardian_beam_step(
                            &mut ai,
                            los,
                            dist3_sq,
                            elder,
                            magic_bonus,
                            props.attack_damage,
                        );
                        if dropped {
                            ai.target = None;
                        }
                        if let Some(dmg) = zap {
                            mob_attacks.push((entity, mt, dmg));
                        }
                        if !self.in_water_at(pos) && on_ground {
                            vel = metavox_entity::Velocity {
                                x: (self.level_random.next_float() as f64 * 2.0
                                    - 1.0)
                                    * 0.4,
                                y: 0.5,
                                z: (self.level_random.next_float() as f64 * 2.0
                                    - 1.0)
                                    * 0.4,
                            };
                        } else {
                            vel = bvel;
                        }
                    } else if etype == metavox_entity::EntityType::Fox {
                        // MC `Fox` goal priorities: FoxPanicGoal(2, 2.2) >
                        // AvoidEntityGoal(4: player 16 / untamed wolf 8 /
                        // polar bear 8, walk 1.6 sprint 1.4) > StalkPreyGoal(5)
                        // > FoxPounceGoal(6) > FoxMeleeAttackGoal(7, 1.2) >
                        // FaceplantGoal(1) holds the fox still after a snow
                        // nose-dive.
                        let hurt = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(entity)
                            .map(|h| h.hurt_time > 0)
                            .unwrap_or(false);
                        let player_close = player_alive
                            && player_pos
                                .map(|pp| {
                                    let dx = pp.x - pos.x;
                                    let dy = pp.y - pos.y;
                                    let dz = pp.z - pos.z;
                                    dx * dx + dy * dy + dz * dz < 256.0
                                })
                                .unwrap_or(false);
                        if ai.fox_faceplant > 0 {
                            // FaceplantGoal (priority 1): stand still 40 ticks,
                            // beats even panic/avoid.
                            ai.fox_faceplant -= 1;
                        } else if hurt && player_alive {
                            vel = Self::flee_avoidance(
                                pos,
                                &player_pos.unwrap(),
                                props.speed,
                                2.2,
                                2.2,
                            );
                        } else if player_close {
                            vel = Self::flee_avoidance(
                                pos,
                                &player_pos.unwrap(),
                                props.speed,
                                1.6,
                                1.4,
                            );
                        } else if let Some(t) = self.fox_threat(pos) {
                            vel = Self::flee_avoidance(pos, &t, props.speed, 1.6, 1.4);
                        } else if ai.fox_pouncing {
                            // FoxPounceGoal.tick: ride the leap at the target;
                            // `doHurtTarget` on intersection within 2 blocks.
                            let dy = tpos.y - pos.y;
                            let h = (dx * dx + dz * dz).sqrt().max(1e-5);
                            vel.x = dx / h * 0.8;
                            vel.z = dz / h * 0.8;
                            let dist3 = (dx * dx + dy * dy + dz * dz).sqrt();
                            if dist3 <= 2.0 && ai.attack_cooldown <= 0 {
                                mob_attacks.push((entity, mt, props.attack_damage));
                                ai.attack_cooldown = 20;
                            }
                            if on_ground {
                                ai.fox_pouncing = false;
                                ai.fox_crouch = 0.0;
                                // MC: faceplant only when landing nose-down on
                                // a SNOW block.
                                let sw = self.shared_world.read().unwrap();
                                let on_snow = sw
                                    .world
                                    .block_at(
                                        pos.x.floor() as i32,
                                        pos.y.floor() as i32,
                                        pos.z.floor() as i32,
                                    )
                                    .block_id
                                    .0
                                    == metavox_worldgen::blocks::SNOW.0;
                                if on_snow {
                                    ai.fox_faceplant = 40;
                                    ai.target = None;
                                }
                            }
                        } else {
                            let ttype = self
                                .entity_world
                                .world
                                .get::<metavox_entity::EntityType>(mt)
                                .copied();
                            // MC `STALKABLE_PREY` = chicken/rabbit only.
                            let stalkable = matches!(
                                ttype,
                                Some(metavox_entity::EntityType::Chicken)
                                    | Some(metavox_entity::EntityType::Rabbit)
                            );
                            let dy = tpos.y - pos.y;
                            let dist3_sq = dx * dx + dy * dy + dz * dz;
                            if stalkable && dist3_sq <= 36.0 {
                                // StalkPreyGoal.tick: hold position and crouch;
                                // FoxPounceGoal fires once fully crouched
                                // (crouchAmount reaches 3.0).
                                ai.fox_crouch = (ai.fox_crouch + 0.2).min(3.0);
                                if ai.fox_crouch >= 3.0 {
                                    // Pounce impulse: xz 0.8 toward the prey,
                                    // y 0.9 (`FoxPounceGoal.start`).
                                    let h = (dx * dx + dz * dz).sqrt().max(1e-5);
                                    vel.x = dx / h * 0.8;
                                    vel.y = 0.9;
                                    vel.z = dz / h * 0.8;
                                    ai.fox_pouncing = true;
                                    ai.fox_crouch = 0.0;
                                }
                            } else if stalkable {
                                // StalkPreyGoal: close in at speed 1.5 before
                                // stalk range (distanceToSqr 36).
                                vel = move_toward(
                                    pos,
                                    (tpos.x, tpos.y, tpos.z),
                                    1.5,
                                );
                                ai.fox_crouch = 0.0;
                            } else {
                                // FoxMeleeAttackGoal(1.2) for fish.
                                vel = move_toward(
                                    pos,
                                    (tpos.x, tpos.y, tpos.z),
                                    props.speed * 1.2,
                                );
                                if Self::within_melee_reach(etype, ttype, dist)
                                    && ai.attack_cooldown <= 0
                                {
                                    mob_attacks.push((entity, mt, props.attack_damage));
                                    ai.attack_cooldown = 20;
                                }
                            }
                        }
                    } else if etype == metavox_entity::EntityType::Goat {
                        // MC `GoatAi` RAM activity against other mobs.
                        let ramming = ai.goat_ram_start.is_some()
                            || ai.goat_ram_point.is_some()
                            || ai.goat_ram_prepare > 0;
                        let hurt = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(entity)
                            .map(|h| h.hurt_time > 0)
                            .unwrap_or(false);
                        if hurt && !ramming {
                            // MC `AnimalPanic(2.0)`.
                            vel = Self::flee_avoidance(
                                pos,
                                &tpos,
                                props.speed,
                                2.0,
                                2.0,
                            );
                        } else {
                            let baby = self
                                .entity_world
                                .world
                                .get::<metavox_entity::AgeState>(entity)
                                .map(|a| a.is_baby())
                                .unwrap_or(false);
                            let block_id_at = |x: i32, y: i32, z: i32| {
                                self.shared_world
                                    .read()
                                    .unwrap()
                                    .world
                                    .block_at(x, y, z)
                                    .block_id
                                    .0
                            };
                            let (gv, hit, fin, horn_dropped) = Self::goat_ram_step(
                                &mut ai,
                                pos,
                                &tpos,
                                props.speed,
                                baby,
                                &mut self.level_random,
                                &block_id_at,
                            );
                            vel = gv;
                            if horn_dropped {
                                // MC `Goat.dropHorn`: spawn the goat horn at
                                // the goat (velocity is rolled post-loop).
                                goat_horn_drops.push(metavox_entity::Position {
                                    x: pos.x,
                                    y: pos.y,
                                    z: pos.z,
                                });
                            }
                            if let Some((d, kb)) = hit {
                                mob_attacks.push((entity, mt, d));
                                goat_knockbacks.push((
                                    mt,
                                    kb,
                                    pos.x - tpos.x,
                                    pos.z - tpos.z,
                                ));
                            }
                            if fin {
                                ai.target = None;
                            }
                            if !fin
                                && ai.goat_ram_start.is_none()
                                && ai.goat_ram_point.is_none()
                                && ai.goat_ram_prepare == 0
                            {
                                // MC `PrepareRamNearestTarget.start`: pick a
                                // ram candidate beside the target.
                                match self.goat_ram_start_pos(
                                    pos,
                                    tpos.x.floor() as i32,
                                    tpos.y.floor() as i32,
                                    tpos.z.floor() as i32,
                                ) {
                                    Some(start) => {
                                        ai.goat_ram_start = Some(start);
                                        ai.goat_ram_target_block = Some([
                                            tpos.x.floor() as i32,
                                            tpos.y.floor() as i32,
                                            tpos.z.floor() as i32,
                                        ]);
                                        ai.goat_ram_timer = 0;
                                    }
                                    None => {
                                        ai.goat_ram_cooldown = 600;
                                        ai.target = None;
                                    }
                                }
                            }
                        }
                    } else if matches!(
                        etype,
                        metavox_entity::EntityType::Cat
                            | metavox_entity::EntityType::Ocelot
                    ) {
                        // MC `OcelotAttackGoal` (shared by cat and ocelot):
                        // sprint (1.33) between reach range and 4 blocks,
                        // sneak (0.6) below 225 distSq, melee within
                        // `bbWidth*2*bbWidth*2` on a 20-tick attackTime.
                        let dy = tpos.y - pos.y;
                        let dist3_sq = dx * dx + dy * dy + dz * dz;
                        // MC Cat/Ocelot bounding box width is 0.6.
                        let d0 = 0.6 * 2.0 * 0.6 * 2.0; // 1.44
                        let speed_mod = if dist3_sq > d0 && dist3_sq < 16.0 {
                            1.33
                        } else if dist3_sq < 225.0 {
                            0.6
                        } else {
                            0.8
                        };
                        vel = move_toward(
                            pos,
                            (tpos.x, tpos.y, tpos.z),
                            props.speed * speed_mod,
                        );
                        ai.ocelot_attack_time = (ai.ocelot_attack_time - 1).max(0);
                        if dist3_sq <= d0 && ai.ocelot_attack_time <= 0 {
                            ai.ocelot_attack_time = 20;
                            mob_attacks.push((entity, mt, props.attack_damage));
                        }
                        // MC canContinueToUse: drop the target beyond
                        // distanceToSqr 225.
                        if dist3_sq > 225.0 {
                            ai.target = None;
                        }
                    } else if etype == metavox_entity::EntityType::Zoglin {
                        // MC `MeleeAttack.create(40)` + `HoglinBase.hurtAndThrowTarget`.
                        vel = move_toward(pos, (tpos.x, tpos.y, tpos.z), props.speed);
                        let is_baby = self
                            .entity_world
                            .world
                            .get::<metavox_entity::AgeState>(entity)
                            .map(|a| a.is_baby())
                            .unwrap_or(false);
                        let interval: i32 = if is_baby { 15 } else { 40 };
                        if Self::within_melee_reach(etype, ttype, dist)
                            && ai.attack_cooldown <= 0
                        {
                            let base = props.attack_damage as f64;
                            let dmg = if !is_baby && base > 0.0 {
                                (base / 2.0 + self.level_random.next_int(base as i32) as f64)
                                    as f32
                            } else {
                                props.attack_damage
                            };
                            mob_attacks.push((entity, mt, dmg));
                            ai.attack_cooldown = interval;
                            if !is_baby {
                                hoglin_knockbacks.push((entity, mt));
                            }
                        }
                    } else if etype == metavox_entity::EntityType::Illusioner {
                        // MC `RangedBowAttackGoal(0.5, 20, 15.0)` against a
                        // non-player target (villager / iron golem).
                        let ttype = self
                            .entity_world
                            .world
                            .get::<metavox_entity::EntityType>(mt)
                            .copied();
                        let target_eye = [
                            tpos.x,
                            tpos.y + ttype.map(Self::eye_height).unwrap_or(1.0),
                            tpos.z,
                        ];
                        let los = self.has_line_of_sight(mob_eye, target_eye);
                        if dist < 15.0 && los {
                            if dist > 0.01 && dist < 5.0 {
                                vel.x = -dx / dist * props.speed * 0.5;
                                vel.z = -dz / dist * props.speed * 0.5;
                            }
                            if ai.attack_cooldown <= 0 {
                                // MC `performRangedAttack`: aim at the
                                // target's 1/3-height (`getY(0.333)` ≈ y+0.6).
                                let adx = target_eye[0] - mob_eye[0];
                                let ady = tpos.y + 0.6 - mob_eye[1];
                                let adz = target_eye[2] - mob_eye[2];
                                let horiz = (adx * adx + adz * adz).sqrt();
                                let len = (adx * adx + ady * ady + adz * adz)
                                    .sqrt()
                                    .max(1e-5);
                                let speed = 1.6;
                                let diff_id = match self.difficulty.as_str() {
                                    "peaceful" => 0,
                                    "easy" => 1,
                                    "normal" => 2,
                                    _ => 3,
                                };
                                let spread = (14 - diff_id * 4) as f64 * 0.0075;
                                let jx = (self.level_random.next_float() as f64 - 0.5)
                                    * 2.0
                                    * spread;
                                let jy = (self.level_random.next_float() as f64 - 0.5)
                                    * 2.0
                                    * spread;
                                let jz = (self.level_random.next_float() as f64 - 0.5)
                                    * 2.0
                                    * spread;
                                arrow_spawns.push((
                                    mob_eye,
                                    [
                                        (adx / len + jx) * speed,
                                        ((ady + horiz * 0.2) / len + jy) * speed,
                                        (adz / len + jz) * speed,
                                    ],
                                    entity,
                                ));
                                ai.attack_cooldown = 20;
                            }
                        } else {
                            vel = move_toward(
                                pos,
                                (tpos.x, tpos.y, tpos.z),
                                props.speed * 0.5,
                            );
                        }
                    } else if etype == metavox_entity::EntityType::Enderman {
                        // MC `MeleeAttackGoal(1.0)` hunting an endermite: the
                        // +0.15 "attacking" MOVEMENT_SPEED modifier
                        // (`EnderMan.setTarget`) applies for any non-null
                        // target, endermite included. The freeze/teleport
                        // behaviors belong to `EndermanLookForPlayerGoal`
                        // (player targets only).
                        vel = move_toward(
                            pos,
                            (tpos.x, tpos.y, tpos.z),
                            props.speed * 1.5,
                        );
                        if Self::within_melee_reach(etype, ttype, dist)
                            && ai.attack_cooldown <= 0
                        {
                            mob_attacks.push((entity, mt, props.attack_damage));
                            ai.attack_cooldown = 20;
                        }
                    } else if etype == metavox_entity::EntityType::Ravager {
                        // MC `MeleeAttackGoal(1.0)` against a villager / iron
                        // golem target: lerped-speed chase, attackTick = 10
                        // and ATTACK_KNOCKBACK 1.5 on hit. No shield to block.
                        let immobile = ai.ravager_attack_tick > 0
                            || ai.ravager_stunned_tick > 0
                            || ai.ravager_roar_tick > 0;
                        vel = if immobile {
                            metavox_entity::Velocity::default()
                        } else {
                            move_toward(
                                pos,
                                (tpos.x, tpos.y, tpos.z),
                                ai.ravager_speed as f64,
                            )
                        };
                        if Self::within_melee_reach(etype, ttype, dist)
                            && ai.attack_cooldown <= 0
                        {
                            ai.attack_cooldown = 20;
                            ai.ravager_attack_tick = 10;
                            mob_attacks.push((entity, mt, props.attack_damage));
                            ravager_melee_knockbacks.push((entity, mt));
                        }
                    } else {
                        vel = move_toward(pos, (tpos.x, tpos.y, tpos.z), props.speed);
                        if Self::within_melee_reach(etype, ttype, dist)
                            && ai.attack_cooldown <= 0
                        {
                            mob_attacks.push((entity, mt, props.attack_damage));
                            ai.attack_cooldown = 20;
                            // MC `Zombie.doHurtTarget` on-fire ignite (see the
                            // player arm above) — zombies can burn any victim.
                            if matches!(
                                etype,
                                metavox_entity::EntityType::Zombie
                                    | metavox_entity::EntityType::ZombieVillager
                                    | metavox_entity::EntityType::Drowned
                                    | metavox_entity::EntityType::ZombifiedPiglin
                            ) && self
                                .entity_world
                                .world
                                .get::<metavox_entity::OnFire>(entity)
                                .map(|f| f.0 > 0)
                                .unwrap_or(false)
                            {
                                let eff = self.effective_difficulty();
                                if self.level_random.next_float() < eff * 0.3 {
                                    zombie_ignites.push((mt, 40 * eff as i32));
                                }
                            }
                        }
                        // MC LeapAtTargetGoal (wolf leapY = 0.4).
                        if etype == metavox_entity::EntityType::Wolf
                            && on_ground
                            && dist_sq >= 4.0
                            && dist_sq <= 16.0
                            && ai.tick_count % 5 == 0
                        {
                            vel.y = 0.4;
                        }
                    }
                } else {
                    ai.target = None;
                }
            } else {
                // Passive / animal goal chain (MC registerGoals priority
                // order): Panic → SitWhenOrdered → Tempt → FollowParent →
                // FollowOwner → Wander.
                //
                // MC FleeSunGoal (AbstractSkeleton goal 2): a burning
                // skeleton exposed to daylight seeks shade. speedModifier
                // 1.0. Wither skeletons are fire-immune so never flee.
                let shade_target = if matches!(
                    etype,
                    metavox_entity::EntityType::Skeleton
                        | metavox_entity::EntityType::Stray
                        | metavox_entity::EntityType::Bogged
                ) && daytime
                    && props.burns_in_sunlight
                {
                    // MC FleeSunGoal.canUse: targetless, isBrightOutside,
                    // mob exposed to sky (isOnFire proxied — these mobs
                    // burn while exposed by day). canSeeSky approximated
                    // by the heightmap.
                    let sw = self.shared_world.read().unwrap();
                    let exposed = pos.y
                        >= sw
                            .heightmap
                            .height_at(pos.x.floor() as i32, pos.z.floor() as i32)
                            as f64;
                    if exposed {
                        Self::flee_sun_hide_pos(&sw, pos, &mut self.level_random)
                    } else {
                        None
                    }
                } else {
                    None
                };
                vel = if etype == metavox_entity::EntityType::Creaking {
                    // MC CreakingAi IDLE: `RandomStroll.stroll(0.3F)` ×2 /
                    // `SetWalkTargetFromLookTarget(0.3, 3)` ×2 / DoNothing
                    // ×1 — the shared wander chain at 0.3 × movement speed.
                    // Frozen (`!canMove`) → the CreakingMoveControl does
                    // nothing.
                    if ai.creaking_can_move {
                        self.passive_goal_velocity(
                            entity,
                            etype,
                            &mut ai,
                            pos,
                            on_ground,
                            props.speed * 0.3,
                            player,
                            player_pos,
                            player_alive,
                            &animal_scan,
                            &mut teleport_updates,
                        )
                    } else {
                        metavox_entity::Velocity::default()
                    }
                } else if matches!(
                    etype,
                    metavox_entity::EntityType::Slime
                        | metavox_entity::EntityType::MagmaCube
                ) {
                    // MC `SlimeKeepOnJumpingGoal` + `SlimeRandomDirectionGoal`:
                    // idle slimes hop in a random heading re-rolled every
                    // 40 + nextInt(60) ticks.
                    let magma = etype == metavox_entity::EntityType::MagmaCube;
                    let size = self
                        .entity_world
                        .world
                        .get::<metavox_entity::SlimeSize>(entity)
                        .map(|s| s.0)
                        .unwrap_or(1);
                    ai.slime_direction_timer -= 1;
                    if ai.slime_direction_timer <= 0 {
                        ai.slime_direction_timer =
                            40 + self.level_random.next_int(60);
                        ai.slime_direction =
                            self.level_random.next_int(360) as f32;
                    }
                    let rad = (ai.slime_direction as f64).to_radians();
                    let jump_power =
                        if magma { 0.42 + size as f64 * 0.1 } else { 0.42 };
                    Self::slime_hop_step(
                        &mut ai,
                        on_ground,
                        (-rad.sin(), rad.cos()),
                        props.speed,
                        jump_power,
                        &mut self.level_random,
                        false,
                        magma,
                    )
                } else if etype == metavox_entity::EntityType::Bat {
                    // MC `Bat.customServerAiStep` (Bat.java:131-182).
                    // `blockpos = blockPosition(); blockpos1 = blockpos.above()`.
                    let feet_y = pos.y.floor() as i32;
                    let above_id = {
                        let sw = self.shared_world.read().unwrap();
                        let bx = pos.x.floor() as i32;
                        let bz = pos.z.floor() as i32;
                        sw.world.block_at(bx, feet_y + 1, bz).block_id
                    };
                    if ai.bat_resting {
                        // A resting bat hangs under a redstone-conductor block
                        // and wakes when a player comes within
                        // `BAT_RESTING_TARGETING` range 4.0 (distanceSq 16),
                        // or immediately when the block above is not solid.
                        let player_near = player_alive
                            && player_pos
                                .map(|pp| {
                                    let dx = pp.x - pos.x;
                                    let dy = pp.y - pos.y;
                                    let dz = pp.z - pos.z;
                                    dx * dx + dy * dy + dz * dz < 16.0
                                })
                                .unwrap_or(false);
                        if !Self::is_solid_full(above_id.0) || player_near {
                            ai.bat_resting = false;
                            ai.bat_target = None;
                        }
                        metavox_entity::Velocity::default()
                    } else {
                        // MC drops a target whose block is no longer air or
                        // that sits at/below the world floor (minY = -64).
                        if let Some(t) = ai.bat_target {
                            let id = {
                                let sw = self.shared_world.read().unwrap();
                                sw.world.block_at(t[0], t[1], t[2]).block_id
                            };
                            if id != metavox_worldgen::blocks::AIR || t[1] <= -64 {
                                ai.bat_target = None;
                            }
                        }
                        // MC re-rolls targetPosition when null, on a
                        // nextInt(30)==0 roll, or once within 2 blocks of it.
                        let reroll = if ai.bat_target.is_none() {
                            true
                        } else if self.level_random.next_int(30) == 0 {
                            true
                        } else {
                            let t = ai.bat_target.unwrap();
                            let dx = t[0] as f64 + 0.5 - pos.x;
                            let dy = t[1] as f64 + 0.5 - pos.y;
                            let dz = t[2] as f64 + 0.5 - pos.z;
                            dx * dx + dy * dy + dz * dz < 4.0
                        };
                        if reroll {
                            ai.bat_target = Some([
                                pos.x.floor() as i32
                                    + self.level_random.next_int(7)
                                    - self.level_random.next_int(7),
                                feet_y + self.level_random.next_int(6) - 2,
                                pos.z.floor() as i32
                                    + self.level_random.next_int(7)
                                    - self.level_random.next_int(7),
                            ]);
                        }
                        let t = ai.bat_target.unwrap();
                        let dx = t[0] as f64 + 0.5 - pos.x;
                        let dy = t[1] as f64 + 0.1 - pos.y;
                        let dz = t[2] as f64 + 0.5 - pos.z;
                        let cur = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Velocity>(entity)
                            .copied()
                            .unwrap_or_default();
                        let s = metavox_entity::bat_steer(
                            (cur.x, cur.y, cur.z),
                            (dx, dy, dz),
                        );
                        // MC `nextInt(100) == 0` with a redstone-conductor
                        // block above → `setResting(true)`: hang back up.
                        if self.level_random.next_int(100) == 0
                            && Self::is_solid_full(above_id.0)
                        {
                            ai.bat_resting = true;
                        }
                        metavox_entity::Velocity { x: s.0, y: s.1, z: s.2 }
                    }
                } else if etype == metavox_entity::EntityType::Ghast {
                    // MC `RandomFloatAroundGoal` + `GhastMoveControl`: idle
                    // ghasts drift between random points within ±16 blocks.
                    let mut v = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Velocity>(entity)
                        .copied()
                        .unwrap_or_default();
                    Self::ghast_drift(&mut ai, pos, &mut v, &mut self.level_random);
                    v
                } else if etype == metavox_entity::EntityType::HappyGhast {
                    // MC HappyGhast (adult goal selector) / HappyGhastAi (baby
                    // brain). Adult goals: 3 HappyGhastFloatGoal (in-water
                    // rise — the flying no-gravity model approximates it),
                    // 4 TemptGoal.ForNonPathfinders(1.0, items, false, 7.0)
                    // (range = TEMPT_RANGE 16), 5 RandomFloatAroundGoal(16).
                    // Baby brain: core AnimalPanic(2.0, 0); idle
                    // FollowTemptation(1.25, stop 3.0), BabyFollowAdult
                    // (3-16, 1.1), RunOne(RandomStroll.fly(1.0)).
                    //
                    // MC HappyGhast.tick: `serverStillTimeout` decrements only
                    // after tickCount > 60 and is re-armed to 10 while a
                    // player stands in the box above the ghast. The
                    // `continuousHeal` heals 1.0 every 20 ticks in
                    // precipitation (clouds unmodeled; `raining` proxied),
                    // else every 600 ticks, while alive and injured.
                    let mut v = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Velocity>(entity)
                        .copied()
                        .unwrap_or_default();
                    let is_baby = self
                        .entity_world
                        .world
                        .get::<metavox_entity::AgeState>(entity)
                        .map(|a| a.is_baby())
                        .unwrap_or(false);
                    let wearing_armor = self
                        .entity_world
                        .world
                        .get::<metavox_entity::BodyArmor>(entity)
                        .is_some();
                    if ai.happy_ghast_still_ticks > 0 && ai.tick_count > 60 {
                        ai.happy_ghast_still_ticks -= 1;
                    }
                    // MC `scanPlayerAboveGhast` — a player (not riding a
                    // happy ghast) within the box above re-arms the timeout.
                    if let Some(pp) = player_pos {
                        let max_y = pos.y + 2.7;
                        if (pp.x - pos.x).abs() <= 1.0
                            && (pp.z - pos.z).abs() <= 1.0
                            && pp.y >= max_y - 1e-5
                            && pp.y <= max_y + 2.0
                        {
                            ai.happy_ghast_still_ticks = 10;
                        }
                    }
                    // MC `continuousHeal` — `isInClouds() || precipitation`.
                    let healthy = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.current >= h.max || h.is_dead())
                        .unwrap_or(true);
                    if !healthy {
                        if self.weather.raining && ai.tick_count % 20 == 0 {
                            happy_ghast_heals.push(entity);
                        } else if !self.weather.raining && ai.tick_count % 600 == 0 {
                            happy_ghast_heals.push(entity);
                        }
                    }
                    // Tempt predicate (HappyGhast.java:101-103): unarmored
                    // adults are tempted by HAPPY_GHAST_TEMPT_ITEMS (snowball
                    // + harnesses); armored adults and babies by
                    // HAPPY_GHAST_FOOD (snowball).
                    let tempt_held = player
                        .map(|p| {
                            self.entity_world
                                .world
                                .get::<metavox_entity::PlayerInventory>(p)
                                .map(|inv| {
                                    let it = &inv.selected_item().item;
                                    if is_baby || wearing_armor {
                                        it == &metavox_core::item::ItemId::new(
                                            "minecraft:snowball",
                                        )
                                    } else {
                                        it == &metavox_core::item::ItemId::new(
                                            "minecraft:snowball",
                                        ) || Self::is_harness(it)
                                    }
                                })
                                .unwrap_or(false)
                        })
                        .unwrap_or(false);
                    let in_tempt_range = player_pos
                        .map(|pp| {
                            let dx = pp.x - pos.x;
                            let dy = pp.y - pos.y;
                            let dz = pp.z - pos.z;
                            dx * dx + dy * dy + dz * dz
                        })
                        .unwrap_or(f64::INFINITY);
                    if is_baby {
                        // HappyGhastAi core AnimalPanic(2.0): flee the damage
                        // source (proxied by the player) while hurt.
                        let hurt = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(entity)
                            .map(|h| h.hurt_time > 0)
                            .unwrap_or(false);
                        if hurt && player_alive {
                            let pp = player_pos.unwrap();
                            v = Self::flee_avoidance(pos, &pp, 0.05, 2.0, 2.0);
                        } else if tempt_held && in_tempt_range <= 256.0 {
                            // FollowTemptation(1.25): fly to the player,
                            // stop within 3.0.
                            let pp = player_pos.unwrap();
                            let s = metavox_entity::phantom_steer(
                                (v.x, v.y, v.z),
                                (pos.x, pos.y, pos.z),
                                (pp.x, pp.y, pp.z),
                                0.05 * 1.25,
                            );
                            v.x = s.0;
                            v.y = s.1;
                            v.z = s.2;
                        } else {
                            // BabyFollowAdult(3-16, 1.1) — nearest visible
                            // adult, re-selected every 10 ticks.
                            if ai.happy_ghast_follow_adult.is_none()
                                || ai.tick_count % 10 == 0
                            {
                                let mut best: Option<(u64, f64)> = None;
                                for (te, ttype, tpos, baby) in &animal_scan {
                                    if *ttype != metavox_entity::EntityType::HappyGhast
                                        || *baby
                                    {
                                        continue;
                                    }
                                    let dx = tpos.x - pos.x;
                                    let dy = tpos.y - pos.y;
                                    let dz = tpos.z - pos.z;
                                    let d = dx * dx + dy * dy + dz * dz;
                                    if d < 9.0 || d > 256.0 {
                                        continue;
                                    }
                                    if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                                        best = Some((te.id(), d));
                                    }
                                }
                                ai.happy_ghast_follow_adult = best.map(|(id, _)| id);
                            }
                            if let Some(fid) = ai.happy_ghast_follow_adult {
                                let follow = animal_scan.iter().find(|(te, _, _, _)| {
                                    te.id() == fid
                                });
                                if let Some((_, _, tp, _)) = follow {
                                    let s = metavox_entity::phantom_steer(
                                        (v.x, v.y, v.z),
                                        (pos.x, pos.y, pos.z),
                                        (tp.x, tp.y, tp.z),
                                        0.05 * 1.1,
                                    );
                                    v.x = s.0;
                                    v.y = s.1;
                                    v.z = s.2;
                                } else {
                                    // Target vanished (despawned).
                                    ai.happy_ghast_follow_adult = None;
                                    Self::ghast_drift(
                                        &mut ai,
                                        pos,
                                        &mut v,
                                        &mut self.level_random,
                                    );
                                }
                            } else {
                                // RunOne RandomStroll.fly(1.0) drift.
                                Self::ghast_drift(
                                    &mut ai,
                                    pos,
                                    &mut v,
                                    &mut self.level_random,
                                );
                            }
                        }
                    } else if tempt_held && in_tempt_range <= 256.0 {
                        // TemptGoal.ForNonPathfinders: steer toward the player
                        // with the GhastMoveControl impulse, stopping within
                        // stopDistance 7.0.
                        let pp = player_pos.unwrap();
                        let dx = pp.x - pos.x;
                        let dy = pp.y - pos.y;
                        let dz = pp.z - pos.z;
                        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                        if dist >= 7.0 {
                            ai.ghast_float -= 1;
                            if ai.ghast_float <= 0 {
                                ai.ghast_float = self.level_random.next_int(5) + 2;
                                let s = metavox_entity::ghast_impulse(
                                    (v.x, v.y, v.z),
                                    (dx, dy, dz),
                                );
                                v.x = s.0;
                                v.y = s.1;
                                v.z = s.2;
                            }
                        } else {
                            v.x *= 0.9;
                            v.y *= 0.9;
                            v.z *= 0.9;
                        }
                    } else {
                        Self::ghast_drift(&mut ai, pos, &mut v, &mut self.level_random);
                    }
                    v
                } else if etype == metavox_entity::EntityType::Phantom {
                    // MC circle goal runs while targetless: orbit the anchor
                    // point with the PhantomMoveControl steering.
                    let mut v = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Velocity>(entity)
                        .copied()
                        .unwrap_or_default();
                    Self::phantom_circle_tick(&mut ai, pos, &mut self.level_random);
                    if let Some(t) = Self::phantom_move_point(&ai) {
                        ai.phantom_speed = metavox_entity::phantom_speed_ramp(
                            (v.x, v.y, v.z),
                            (t[0] - pos.x, t[1] - pos.y, t[2] - pos.z),
                            ai.phantom_speed as f64,
                        ) as f32;
                        let s = metavox_entity::phantom_steer(
                            (v.x, v.y, v.z),
                            (pos.x, pos.y, pos.z),
                            (t[0], t[1], t[2]),
                            ai.phantom_speed as f64,
                        );
                        v.x = s.0;
                        v.y = s.1;
                        v.z = s.2;
                    }
                    v
                } else if etype == metavox_entity::EntityType::Vex {
                    // MC `VexRandomMoveGoal` (priority 8, one-shot): 1/7
                    // chance to pick a random empty block within
                    // boundOrigin ±(random.nextInt(15)-7) /
                    // ±(random.nextInt(11)-5) / ±(random.nextInt(15)-7) and
                    // move there at speed 0.25. VexMoveControl steers.
                    // MC `Vex.tick`: limited life countdown → starve damage.
                    ai.vex_is_charging = false;
                    if ai.vex_has_limited_life {
                        ai.vex_limited_life_ticks -= 1;
                        if ai.vex_limited_life_ticks <= 0 {
                            ai.vex_limited_life_ticks = 20;
                            vex_starve_damage.push(entity);
                        }
                    }
                    let mut v = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Velocity>(entity)
                        .copied()
                        .unwrap_or_default();
                    // Re-roll wander target.
                    if ai.vex_wander_target.is_none()
                        || self.level_random.next_int(7) == 0
                    {
                        let origin = ai
                            .vex_bound_origin
                            .map(|b| (b[0] as f64, b[1] as f64, b[2] as f64))
                            .unwrap_or((pos.x, pos.y, pos.z));
                        for _ in 0..3 {
                            let bx = origin.0
                                + self.level_random.next_int(15) as f64
                                - 7.0;
                            let by = origin.1
                                + self.level_random.next_int(11) as f64
                                - 5.0;
                            let bz = origin.2
                                + self.level_random.next_int(15) as f64
                                - 7.0;
                            let sw = self.shared_world.read().unwrap();
                            let empty = sw
                                .world
                                .block_at(
                                    bx.floor() as i32,
                                    by.floor() as i32,
                                    bz.floor() as i32,
                                )
                                .is_air();
                            drop(sw);
                            if empty {
                                ai.vex_wander_target =
                                    Some([bx + 0.5, by + 0.5, bz + 0.5]);
                                break;
                            }
                        }
                    }
                    if let Some(t) = ai.vex_wander_target {
                        let s = metavox_entity::vex_steer(
                            (v.x, v.y, v.z),
                            (pos.x, pos.y, pos.z),
                            (t[0], t[1], t[2]),
                            0.25,
                        );
                        v.x = s.0;
                        v.y = s.1;
                        v.z = s.2;
                        // Arrived?
                        let dx = t[0] - pos.x;
                        let dy = t[1] - pos.y;
                        let dz = t[2] - pos.z;
                        if dx * dx + dy * dy + dz * dz < 1.0 {
                            ai.vex_wander_target = None;
                        }
                    } else {
                        // Slow drift when idle.
                        v.x *= 0.95;
                        v.y *= 0.95;
                        v.z *= 0.95;
                    }
                    v
                } else if etype == metavox_entity::EntityType::Evoker {
                    // MC `EvokerWololoSpellGoal` (priority 6) — only while the
                    // evoker has NO target (`canUse` returns false otherwise).
                    // Casting keeps counting in `customServerAiStep`; the
                    // warmup only ticks while the goal runs.
                    if ai.evoker_casting_ticks > 0 {
                        ai.evoker_casting_ticks -= 1;
                        if ai.evoker_pending_spell == 3
                            && ai.evoker_warmup_ticks > 0
                        {
                            // Wololo's `canContinueToUse` only needs the sheep
                            // to survive the warmup.
                            ai.evoker_warmup_ticks -= 1;
                            if ai.evoker_warmup_ticks == 0 {
                                if let Some(sheep) = ai.evoker_wololo_target {
                                    evoker_wololo_targets.push(sheep);
                                }
                                ai.evoker_pending_spell = 0;
                                ai.evoker_wololo_target = None;
                            }
                        } else if ai.evoker_pending_spell != 0 {
                            // Target-based spells (summon/fangs) are abandoned
                            // when the goal stops (target lost mid-cast); the
                            // interval countdowns still gate the next cast.
                            ai.evoker_pending_spell = 0;
                            ai.evoker_warmup_ticks = 0;
                            ai.evoker_wololo_target = None;
                        }
                        // MC `SpellcasterCastingSpellGoal` (priority 1, MOVE
                        // + LOOK) locks movement while any spell casts.
                        metavox_entity::Velocity::default()
                    } else {
                        ai.evoker_wololo_timer -= 1;
                        let mut blue_sheep: Vec<metavox_entity::Entity> =
                            Vec::new();
                        if ai.evoker_wololo_timer <= 0
                            && self.gamerules.mob_griefing
                        {
                            // MC `wololoTargeting`: `forNonCombat().range(16)`
                            // + blue-color selector over the 16×4×16 inflated
                            // box.
                            for (se, set, sp, _) in &animal_scan {
                                if *set != metavox_entity::EntityType::Sheep {
                                    continue;
                                }
                                let ddx = sp.x - pos.x;
                                let ddy = sp.y - pos.y;
                                let ddz = sp.z - pos.z;
                                if ddx.abs() > 16.0
                                    || ddz.abs() > 16.0
                                    || ddy.abs() > 4.0
                                {
                                    continue;
                                }
                                let blue = self
                                    .entity_world
                                    .world
                                    .get::<metavox_entity::SheepState>(*se)
                                    .map(|s| {
                                        s.color
                                            == metavox_entity::DyeColor::Blue
                                    })
                                    .unwrap_or(false);
                                if blue {
                                    blue_sheep.push(*se);
                                }
                            }
                        }
                        if !blue_sheep.is_empty() {
                            let pick = blue_sheep[self
                                .level_random
                                .next_int(blue_sheep.len() as i32)
                                as usize];
                            ai.evoker_wololo_target = Some(pick);
                            ai.evoker_pending_spell = 3;
                            ai.evoker_casting_ticks = 60; // getCastingTime
                            ai.evoker_warmup_ticks = 20; // reducedTickDelay(40)
                            ai.evoker_wololo_timer = 140; // getCastingInterval
                        }
                        Self::evoker_stroll(
                            &mut ai,
                            pos,
                            props.speed,
                            &mut self.level_random,
                        )
                    }
                } else if etype == metavox_entity::EntityType::Ravager {
                    // MC goals: FloatGoal(0), WaterAvoidingRandomStrollGoal
                    // (0.4) (5), LookAtPlayerGoal(Player, 6.0) (6). The
                    // ravager has no panic/avoid goals. isImmobile
                    // (attack/stun/roar) zeroes movement via the MOVE control
                    // flag; `passive_goal_velocity` falls through to its
                    // wander goal.
                    if ai.ravager_attack_tick > 0
                        || ai.ravager_stunned_tick > 0
                        || ai.ravager_roar_tick > 0
                    {
                        metavox_entity::Velocity::default()
                    } else {
                        let ravager_speed = ai.ravager_speed as f64;
                        self.passive_goal_velocity(
                            entity,
                            etype,
                            &mut ai,
                            pos,
                            on_ground,
                            ravager_speed,
                            player,
                            player_pos,
                            player_alive,
                            &animal_scan,
                            &mut teleport_updates,
                        )
                    }
                } else if etype == metavox_entity::EntityType::Shulker {
                    // MC `ShulkerPeekGoal`: random idle peek when no target.
                    if ai.shulker_idle_peek > 0 {
                        ai.shulker_idle_peek -= 1;
                        ai.shulker_peek = 30;
                    } else if ai.shulker_peek > 0 {
                        ai.shulker_peek = 0;
                    }
                    // 1/40 chance to start a peek when idle — MC
                    // `ShulkerPeekGoal.canUse` also requires `canStayAt` the
                    // current spot.
                    if ai.shulker_idle_peek <= 0
                        && ai.shulker_peek == 0
                        && self.level_random.next_int(40) == 0
                    {
                        let can_stay = {
                            let sw = self.shared_world.read().unwrap();
                            shulker_can_stay_at(
                                &sw,
                                &[pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32],
                                ai.shulker_attach_face,
                            )
                        };
                        if can_stay {
                            ai.shulker_idle_peek =
                                20 * (1 + self.level_random.next_int(3));
                            ai.shulker_peek = 30;
                        }
                    }
                    // MC `Shulker.tick`: while not a passenger, reattach to
                    // another face of the same block when the current attach
                    // face is no longer solid, else `teleportSomewhere()`.
                    {
                        let sw = self.shared_world.read().unwrap();
                        let bx = pos.x.floor() as i32;
                        let by = pos.y.floor() as i32;
                        let bz = pos.z.floor() as i32;
                        if !shulker_can_stay_at(&sw, &[bx, by, bz], ai.shulker_attach_face) {
                            if let Some(face) = shulker_find_attachable_surface(&sw, &[bx, by, bz]) {
                                ai.shulker_attach_face = face;
                            } else {
                                shulker_teleports.push((entity, *pos));
                            }
                        }
                    }
                    // MC `Shulker.updatePeekAmount`: `currentPeekAmount` eases
                    // ±0.05/tick toward `rawPeekAmount * 0.01` (the renderer's
                    // shell openness; the engine keeps the field for future
                    // render-state use).
                    let target_peek = ai.shulker_peek as f32 * 0.01;
                    if ai.shulker_peek_amount < target_peek {
                        ai.shulker_peek_amount = (ai.shulker_peek_amount + 0.05).min(target_peek);
                    } else if ai.shulker_peek_amount > target_peek {
                        ai.shulker_peek_amount = (ai.shulker_peek_amount - 0.05).max(target_peek);
                    }
                    // MC Shulker is immobile.
                    metavox_entity::Velocity::default()
                } else if etype == metavox_entity::EntityType::Rabbit {
                    // MC `Rabbit`: `RabbitPanicGoal` (priority 1) >
                    // `RabbitAvoidEntityGoal` (priority 4: player 8 / wolf 10 /
                    // monster 4) > idle wander. Flee speed modifier 2.2.
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    if hurt && player_alive {
                        Self::flee_avoidance(
                            pos,
                            &player_pos.unwrap(),
                            props.speed,
                            2.2,
                            2.2,
                        )
                    } else if let Some(t) =
                        self.rabbit_threat(pos, player_pos, player_alive)
                    {
                        Self::flee_avoidance(pos, &t, props.speed, 2.2, 2.2)
                    } else {
                        self.passive_goal_velocity(
                            entity, etype, &mut ai, pos, on_ground, props.speed,
                            player, player_pos, player_alive, &animal_scan,
                            &mut teleport_updates,
                        )
                    }
                } else if etype == metavox_entity::EntityType::Fox {
                    // MC `Fox` idle priorities: FaceplantGoal(1) > FoxPanicGoal
                    // (2, 2.2) > AvoidEntityGoal(4: player 16 / untamed wolf 8
                    // / polar bear 8, walk 1.6 sprint 1.4) > idle chain.
                    if ai.fox_faceplant > 0 {
                        ai.fox_faceplant -= 1;
                        metavox_entity::Velocity::default()
                    } else {
                        let hurt = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Health>(entity)
                            .map(|h| h.hurt_time > 0)
                            .unwrap_or(false);
                        let player_close = player_alive
                            && player_pos
                                .map(|pp| {
                                    let dx = pp.x - pos.x;
                                    let dy = pp.y - pos.y;
                                    let dz = pp.z - pos.z;
                                    dx * dx + dy * dy + dz * dz < 256.0
                                })
                                .unwrap_or(false);
                        if hurt && player_alive {
                            Self::flee_avoidance(
                                pos,
                                &player_pos.unwrap(),
                                props.speed,
                                2.2,
                                2.2,
                            )
                        } else if player_close {
                            Self::flee_avoidance(
                                pos,
                                &player_pos.unwrap(),
                                props.speed,
                                1.6,
                                1.4,
                            )
                        } else if let Some(t) = self.fox_threat(pos) {
                            Self::flee_avoidance(pos, &t, props.speed, 1.6, 1.4)
                        } else {
                            self.passive_goal_velocity(
                                entity, etype, &mut ai, pos, on_ground,
                                props.speed, player, player_pos, player_alive,
                                &animal_scan, &mut teleport_updates,
                            )
                        }
                    }
                } else if matches!(
                    etype,
                    metavox_entity::EntityType::Cat
                        | metavox_entity::EntityType::Ocelot
                ) {
                    // MC Cat `CatAvoidEntityGoal(Player, 16, walk 0.8, sprint
                    // 1.33)` priority 4, untamed only; `CatTemptGoal(0.6)`
                    // untamed only. MC Ocelot `OcelotAvoidEntityGoal` (same
                    // params) while !trusting + `OcelotTemptGoal(0.6)`.
                    let tame_or_trust =
                        if etype == metavox_entity::EntityType::Cat {
                            self.entity_world
                                .world
                                .get::<metavox_entity::Tamed>(entity)
                                .is_some()
                        } else {
                            self.entity_world
                                .world
                                .get::<metavox_entity::Trusting>(entity)
                                .is_some()
                        };
                    // TemptGoal (priority 3) outranks the avoid goal
                    // (priority 4): while a player holds cat food inside the
                    // 10-block `TEMPT_RANGE`, the mob follows instead of
                    // fleeing.
                    let holding_food = !tame_or_trust
                        && player_alive
                        && player
                            .and_then(|p| {
                                self.entity_world
                                    .world
                                    .get::<metavox_entity::PlayerInventory>(p)
                            })
                            .map(|inv| Self::is_cat_food(&inv.selected_item().item))
                            .unwrap_or(false);
                    let dist_sq_to_player = player_pos
                        .map(|pp| {
                            let dx = pp.x - pos.x;
                            let dy = pp.y - pos.y;
                            let dz = pp.z - pos.z;
                            dx * dx + dy * dy + dz * dz
                        })
                        .unwrap_or(f64::MAX);
                    if holding_food && dist_sq_to_player <= 100.0 {
                        // MC `TemptGoal.tick`: stop inside `stopDistance` 2.5.
                        if dist_sq_to_player < 2.5 * 2.5 {
                            metavox_entity::Velocity::default()
                        } else {
                            let pp = player_pos.unwrap();
                            move_toward(
                                pos,
                                (pp.x, pp.y, pp.z),
                                props.speed * 0.6,
                            )
                        }
                    } else if !tame_or_trust && dist_sq_to_player < 256.0 {
                        // MC `CatAvoidEntityGoal` / `OcelotAvoidEntityGoal`
                        // (Player, 16, walk 0.8, sprint 1.33).
                        Self::flee_avoidance(
                            pos,
                            &player_pos.unwrap(),
                            props.speed,
                            0.8,
                            1.33,
                        )
                    } else {
                        self.passive_goal_velocity(
                            entity, etype, &mut ai, pos, on_ground, props.speed,
                            player, player_pos, player_alive, &animal_scan,
                            &mut teleport_updates,
                        )
                    }
                } else if etype == metavox_entity::EntityType::Turtle {
                    // MC `Turtle` goal stack (priority order): 0
                    // TurtlePanicGoal(1.2) → 2 TemptGoal(1.1, seagrass) → 3
                    // TurtleGoToWaterGoal(1.0, baby 2.0) → 4
                    // TurtleGoHomeGoal(1.0) → 7 TurtleTravelGoal(1.0) →
                    // 8 LookAtPlayer(8.0) → 9 TurtleRandomStrollGoal(100).
                    // TurtleBreedGoal/TurtleLayEggGoal (priority 1) deferred
                    // (no egg model — breeding love mode via feed interact).
                    if ai.turtle_home.is_none() {
                        // MC `finalizeSpawn`: homePos = spawn block.
                        ai.turtle_home = Some([
                            pos.x.floor() as i32,
                            pos.y.floor() as i32,
                            pos.z.floor() as i32,
                        ]);
                    }
                    let home = ai.turtle_home.unwrap();
                    let home_x = home[0] as f64 + 0.5;
                    let home_y = home[1] as f64;
                    let home_z = home[2] as f64 + 0.5;
                    let home_dist = {
                        let dx = pos.x - home_x;
                        let dy = pos.y - home_y;
                        let dz = pos.z - home_z;
                        (dx * dx + dy * dy + dz * dz).sqrt()
                    };
                    let baby = self
                        .entity_world
                        .world
                        .get::<metavox_entity::AgeState>(entity)
                        .map(|a| a.is_baby())
                        .unwrap_or(false);
                    let in_water = self.in_water_at(pos);
                    // MC `TurtleMoveControl.updateSpeed`: on land ×0.5
                    // (floor 0.06); in water ×0.5 (floor 0.08) beyond 16
                    // from home, babies further ÷3 (floor 0.06).
                    let turtle_speed = |goal_mod: f64| -> f64 {
                        let mut sp = props.speed * goal_mod;
                        if in_water {
                            if home_dist >= 16.0 {
                                sp = (sp * 0.5).max(0.08);
                            }
                            if baby {
                                sp = (sp / 3.0).max(0.06);
                            }
                        } else {
                            sp = (sp * 0.5).max(0.06);
                        }
                        sp
                    };
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    let on_fire = self
                        .entity_world
                        .world
                        .get::<metavox_entity::OnFire>(entity)
                        .map(|f| f.0)
                        .unwrap_or(0);
                    if hurt || on_fire > 0 {
                        // Goal 0: `TurtlePanicGoal.canUse` prefers water
                        // within `lookForWater` radius 7 / vertical 3,
                        // falling back to a random flee position.
                        if let Some(w) = self.nearest_water_block(pos, 7, 3) {
                            move_toward(
                                pos,
                                (
                                    w[0] as f64 + 0.5,
                                    w[1] as f64,
                                    w[2] as f64 + 0.5,
                                ),
                                turtle_speed(1.2),
                            )
                        } else if player_alive {
                            Self::flee_avoidance(
                                pos,
                                &player_pos.unwrap(),
                                props.speed,
                                1.2,
                                1.2,
                            )
                        } else {
                            metavox_entity::Velocity::default()
                        }
                    } else if in_water {
                        if ai.turtle_going_home {
                            // MC `TurtleGoHomeGoal` keeps ticking in water
                            // (no water veto in canContinueToUse).
                            if home_dist <= 7.0 {
                                // MC closerToCenterThan(homePos, 7).
                                ai.turtle_going_home = false;
                                ai.turtle_home_timer = 0;
                                metavox_entity::Velocity::default()
                            } else {
                                move_toward(
                                    pos,
                                    (home_x, home_y, home_z),
                                    turtle_speed(1.0),
                                )
                            }
                        } else {
                            // Goal 7: `TurtleTravelGoal` — swim toward a
                            // random open-ocean point (`nextInt(1025)-512`
                            // xz, `nextInt(9)-4` y, clamped under sea
                            // level). Blocked by hasEgg (`canUse`:
                            // `!goingHome && !hasEgg && isInWater`).
                            if ai.turtle_has_egg {
                                // MC `TurtleGoHomeGoal.canUse` with hasEgg →
                                // unconditional: start the journey even in
                                // water.
                                ai.turtle_going_home = true;
                                ai.turtle_home_timer = 0;
                                move_toward(
                                    pos,
                                    (home_x, home_y, home_z),
                                    turtle_speed(1.0),
                                );
                            } else if ai.turtle_travel_pos.is_none() {
                                let i =
                                    self.level_random.next_int(1025) - 512;
                                let mut j = self.level_random.next_int(9) - 4;
                                let k =
                                    self.level_random.next_int(1025) - 512;
                                if j as f64 + pos.y
                                    > (metavox_worldgen::SEA_LEVEL - 1) as f64
                                {
                                    j = 0;
                                }
                                ai.turtle_travel_pos = Some([
                                    pos.x + i as f64,
                                    pos.y + j as f64,
                                    pos.z + k as f64,
                                ]);
                            }
                            let tp = ai.turtle_travel_pos.unwrap();
                            let dx = tp[0] - pos.x;
                            let dy = tp[1] - pos.y;
                            let dz = tp[2] - pos.z;
                            if dx * dx + dy * dy + dz * dz < 16.0 {
                                // Reached: re-roll on the next tick.
                                ai.turtle_travel_pos = None;
                                metavox_entity::Velocity::default()
                            } else {
                                move_toward(pos, (tp[0], tp[1], tp[2]), turtle_speed(1.0))
                            }
                        }
                    } else {
                        // On land.
                        let dist_sq_to_player = player_pos
                            .map(|pp| {
                                let dx = pp.x - pos.x;
                                let dy = pp.y - pos.y;
                                let dz = pp.z - pos.z;
                                dx * dx + dy * dy + dz * dz
                            })
                            .unwrap_or(f64::MAX);
                        let holding_seagrass = player_alive
                            && player
                                .and_then(|p| {
                                    self.entity_world
                                        .world
                                        .get::<metavox_entity::PlayerInventory>(p)
                                })
                                .map(|inv| {
                                    inv.selected_item().item.path() == "seagrass"
                                })
                                .unwrap_or(false);
                        if ai.turtle_has_egg {
                            // MC `TurtleGoHomeGoal.canUse` — hasEgg makes it
                            // unconditional (`!baby && (hasEgg || ...)`);
                            // `TurtleGoToWaterGoal`/`TurtleTravelGoal` are
                            // blocked by hasEgg.
                            if !ai.turtle_going_home {
                                ai.turtle_going_home = true;
                                ai.turtle_home_timer = 0;
                            }
                            if home_dist <= 9.0 {
                                // Goal 1: `TurtleLayEggGoal` — `hasEgg &&
                                // home closer than 9` beats tempt (2) and
                                // go-home (4). Target = sand with air above
                                // within 16 (`findNearestBlock`), re-scanned
                                // after `nextStartTick` (200+nextInt(200))
                                // once the current target is invalid.
                                let target_valid = ai
                                    .turtle_egg_target
                                    .map(|t| {
                                        let sw = self.shared_world.read().unwrap();
                                        matches!(
                                            sw.world.block_at(t[0], t[1], t[2]).block_id.0,
                                            6 | 18
                                        ) && sw.world.block_at(t[0], t[1] + 1, t[2]).is_air()
                                    })
                                    .unwrap_or(false);
                                if !target_valid {
                                    ai.turtle_lay_rescan += 1;
                                    if ai.turtle_lay_rescan
                                        >= 200 + self.level_random.next_int(200)
                                    {
                                        ai.turtle_lay_rescan = 0;
                                        ai.turtle_egg_target =
                                            self.nearest_sand_block(pos, 16);
                                    }
                                }
                                if let Some(t) = ai.turtle_egg_target {
                                    let tx = t[0] as f64 + 0.5;
                                    let ty = t[1] as f64 + 1.0;
                                    let tz = t[2] as f64 + 0.5;
                                    let dx = tx - pos.x;
                                    let dy = ty - pos.y;
                                    let dz = tz - pos.z;
                                    let at_target =
                                        dx * dx + dy * dy + dz * dz <= 1.0;
                                    if at_target {
                                        // MC `TurtleLayEggGoal.tick`:
                                        // `layEggCounter < 1` → start digging
                                        // (LAYING_EGG); `> 200` → lay the egg
                                        // (TURTLE_LAY_EGG 0.3, 0.9+rnd*0.2,
                                        // EGGS=nextInt(4)+1 at target.above(),
                                        // hasEgg=false, InLove(600)); while
                                        // laying, ++counter.
                                        if ai.turtle_lay_counter < 1 {
                                            ai.turtle_laying = true;
                                            ai.turtle_lay_counter = 1;
                                        } else if ai.turtle_lay_counter > 200 {
                                            let eggs = self.level_random.next_int(4) + 1;
                                            let pitch = 0.9
                                                + self.level_random.next_float() * 0.2;
                                            self.pending_sounds.push((
                                                metavox_audio::SoundEvent::ItemUse,
                                                [pos.x, pos.y, pos.z],
                                                0.3,
                                                pitch,
                                            ));
                                            let egg_pos = [t[0], t[1] + 1, t[2]];
                                            let mut sw =
                                                self.shared_world.write().unwrap();
                                            sw.set_block(
                                                egg_pos[0],
                                                egg_pos[1],
                                                egg_pos[2],
                                                metavox_core::block::BlockState::new(
                                                    metavox_worldgen::blocks::TURTLE_EGG,
                                                    ((eggs - 1) as u16) << 2,
                                                ),
                                            );
                                            drop(sw);
                                            self.net_block_changes.push((
                                                egg_pos,
                                                metavox_worldgen::blocks::TURTLE_EGG.0,
                                            ));
                                            ai.turtle_has_egg = false;
                                            ai.turtle_laying = false;
                                            ai.turtle_lay_counter = 0;
                                            ai.turtle_egg_target = None;
                                            lay_love.push(entity);
                                        }
                                        if ai.turtle_laying {
                                            ai.turtle_lay_counter += 1;
                                        }
                                        metavox_entity::Velocity::default()
                                    } else {
                                        move_toward(pos, (tx, ty, tz), turtle_speed(1.0))
                                    }
                                } else if home_dist > 7.0 {
                                    // No sand in reach: the go-home goal
                                    // (canContinueToUse) keeps walking until
                                    // within 7 of home.
                                    if ai.turtle_going_home {
                                        move_toward(
                                            pos,
                                            (home_x, home_y, home_z),
                                            turtle_speed(1.0),
                                        )
                                    } else {
                                        metavox_entity::Velocity::default()
                                    }
                                } else {
                                    // At home with no sand: MC retries the lay
                                    // goal on its nextStartTick; meanwhile the
                                    // tempt (2) / stroll (9) goals run.
                                    if holding_seagrass && dist_sq_to_player <= 100.0 {
                                        if dist_sq_to_player < 2.5 * 2.5 {
                                            metavox_entity::Velocity::default()
                                        } else {
                                            let pp = player_pos.unwrap();
                                            move_toward(
                                                pos,
                                                (pp.x, pp.y, pp.z),
                                                turtle_speed(1.1),
                                            )
                                        }
                                    } else {
                                        self.passive_goal_velocity(
                                            entity, etype, &mut ai, pos, on_ground,
                                            props.speed, player, player_pos,
                                            player_alive, &animal_scan,
                                            &mut teleport_updates,
                                        )
                                    }
                                }
                            } else {
                                // Has egg, beyond 9 of home: walk home.
                                if home_dist <= 7.0 {
                                    ai.turtle_going_home = false;
                                    ai.turtle_home_timer = 0;
                                    metavox_entity::Velocity::default()
                                } else {
                                    if home_dist < 16.0 {
                                        ai.turtle_home_timer += 1;
                                        if ai.turtle_home_timer > 600 {
                                            ai.turtle_going_home = false;
                                        }
                                    }
                                    if ai.turtle_going_home {
                                        move_toward(
                                            pos,
                                            (home_x, home_y, home_z),
                                            turtle_speed(1.0),
                                        )
                                    } else {
                                        metavox_entity::Velocity::default()
                                    }
                                }
                            }
                        } else {
                            if holding_seagrass && dist_sq_to_player <= 100.0 {
                                // Goal 2: `TemptGoal(1.1, TURTLE_FOOD, false)` —
                                // stop inside 2.5 (`stopDistance`).
                                if dist_sq_to_player < 2.5 * 2.5 {
                                    metavox_entity::Velocity::default()
                                } else {
                                    let pp = player_pos.unwrap();
                                    move_toward(
                                        pos,
                                        (pp.x, pp.y, pp.z),
                                        turtle_speed(1.1),
                                    )
                                }
                            } else if baby || !ai.turtle_going_home {
                                // Goal 3: `TurtleGoToWaterGoal` — babies always
                                // (×2.0), adults while not going home. Nearest
                                // water within 24 blocks (vertical −1..1),
                                // re-scanned on the 1200-tick give-up.
                                ai.turtle_to_water_timer += 1;
                                if ai.turtle_to_water_timer >= 1200 {
                                    ai.turtle_to_water_timer = 0;
                                    ai.turtle_water_target = None;
                                }
                                if ai.turtle_water_target.is_none() {
                                    ai.turtle_water_target =
                                        self.nearest_water_block(pos, 24, 1);
                                }
                                if let Some(w) = ai.turtle_water_target {
                                    move_toward(
                                        pos,
                                        (
                                            w[0] as f64 + 0.5,
                                            w[1] as f64,
                                            w[2] as f64 + 0.5,
                                        ),
                                        turtle_speed(if baby { 2.0 } else { 1.0 }),
                                    )
                                } else if !baby && home_dist >= 64.0 {
                                    // Goal 4 `canUse`: no reachable water →
                                    // `nextInt(reducedTickDelay(700)) == 0`
                                    // and ≥64 blocks from home starts the
                                    // journey.
                                    if self.level_random.next_int(700) == 0 {
                                        ai.turtle_going_home = true;
                                        ai.turtle_home_timer = 0;
                                        move_toward(
                                            pos,
                                            (home_x, home_y, home_z),
                                            turtle_speed(1.0),
                                        )
                                    } else {
                                        metavox_entity::Velocity::default()
                                    }
                                } else {
                                    // Goal 9 fallback: `TurtleRandomStrollGoal`
                                    // (interval 100 approximated by the shared
                                    // wander chain).
                                    self.passive_goal_velocity(
                                        entity, etype, &mut ai, pos, on_ground,
                                        props.speed, player, player_pos,
                                        player_alive, &animal_scan,
                                        &mut teleport_updates,
                                    )
                                }
                            } else {
                                // Goal 4 in progress: walk home.
                                if home_dist <= 7.0 {
                                    ai.turtle_going_home = false;
                                    ai.turtle_home_timer = 0;
                                    metavox_entity::Velocity::default()
                                } else {
                                    if home_dist < 16.0 {
                                        // MC closeToHomeTryTicks; give up after
                                        // 600 ticks within 16 of home.
                                        ai.turtle_home_timer += 1;
                                        if ai.turtle_home_timer > 600 {
                                            ai.turtle_going_home = false;
                                        }
                                    }
                                    if ai.turtle_going_home {
                                        move_toward(
                                            pos,
                                            (home_x, home_y, home_z),
                                            turtle_speed(1.0),
                                        )
                                    } else {
                                        metavox_entity::Velocity::default()
                                    }
                                }
                            }
                        }
                    }
                } else if etype == metavox_entity::EntityType::Panda {
                    // MC `Panda` goal stack (priority order): 2
                    // PandaPanicGoal(2.0, environmental only) → 3
                    // PandaAttackGoal (combat arm) → 4 TemptGoal(1.0,
                    // bamboo) → 6 PandaAvoidGoal(Player 8, worried only,
                    // walk+sprint 2.0) → 7 PandaSitGoal (feed-driven: no
                    // item entities) → 8 PandaLieOnBackGoal +
                    // PandaSneezeGoal → 12 PandaRollGoal → 14
                    // WaterAvoidingRandomStrollGoal.
                    let genes = self
                        .entity_world
                        .world
                        .get::<metavox_entity::PandaGenes>(entity)
                        .copied()
                        .unwrap_or_default();
                    let thundering = self.weather.thundering;
                    let scared = genes.is_worried() && thundering;
                    let in_water = self.in_water_at(pos);
                    let baby = self
                        .entity_world
                        .world
                        .get::<metavox_entity::AgeState>(entity)
                        .map(|a| a.is_baby())
                        .unwrap_or(false);
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    let on_fire = self
                        .entity_world
                        .world
                        .get::<metavox_entity::OnFire>(entity)
                        .map(|f| f.0)
                        .unwrap_or(0);
                    // MC `hurtServer` → `sit(false)`.
                    if hurt {
                        ai.panda_sit = false;
                    }
                    // MC `tick()` worried branch: thunder → sit and stop
                    // eating; otherwise stop sitting unless eating.
                    if genes.is_worried() {
                        if thundering && !in_water {
                            ai.panda_sit = true;
                            ai.panda_eat_counter = 0;
                        } else if ai.panda_eat_counter == 0 {
                            ai.panda_sit = false;
                        }
                    }
                    // MC `tick()` unhappy counter (visual sulk; the
                    // target look-at is deferred to render).
                    if ai.panda_unhappy > 0 {
                        ai.panda_unhappy -= 1;
                    }
                    // MC `tick()` sneeze: counter 1..=20 then `afterSneeze`.
                    if ai.panda_sneeze_counter > 0 {
                        ai.panda_sneeze_counter += 1;
                        if ai.panda_sneeze_counter > 20 {
                            ai.panda_sneeze_counter = 0;
                        }
                    }
                    // MC `handleEating`: count up while sitting-eating,
                    // finish past 80 at 1/20 per tick (past 100 also
                    // stands up — the held item is consumed).
                    if ai.panda_eat_counter > 0 {
                        if ai.panda_eat_counter > 80
                            && self.level_random.next_int(20) == 1
                        {
                            if ai.panda_eat_counter > 100 {
                                ai.panda_sit = false;
                            }
                            ai.panda_eat_counter = 0;
                        } else {
                            ai.panda_eat_counter += 1;
                        }
                    }
                    // MC `PandaLieOnBackGoal` canContinue/stop rolls.
                    if ai.panda_on_back {
                        let keep = !in_water
                            && (genes.is_lazy()
                                || self.level_random.next_int(600) != 1)
                            && self.level_random.next_int(2000) != 1;
                        if !keep {
                            ai.panda_on_back = false;
                            ai.panda_back_cooldown = 200;
                        }
                    }
                    if ai.panda_back_cooldown > 0 {
                        ai.panda_back_cooldown -= 1;
                    }
                    let rolling = ai.panda_roll_counter > 0;
                    let can_act = !ai.panda_on_back
                        && !scared
                        && ai.panda_eat_counter == 0
                        && !rolling
                        && !ai.panda_sit;
                    if rolling {
                        // MC `handleRoll` — 32-tick tumble with a locked
                        // horizontal delta and y 0.27 hops on ticks
                        // 7/15/23.
                        ai.panda_roll_counter += 1;
                        if ai.panda_roll_counter > 32 {
                            ai.panda_roll_counter = 0;
                            metavox_entity::Velocity::default()
                        } else if matches!(ai.panda_roll_counter, 7 | 15 | 23) {
                            metavox_entity::Velocity {
                                x: 0.0,
                                y: if on_ground { 0.27 } else { 0.0 },
                                z: 0.0,
                            }
                        } else {
                            metavox_entity::Velocity {
                                x: ai.panda_roll_delta[0],
                                y: 0.0,
                                z: ai.panda_roll_delta[1],
                            }
                        }
                    } else if hurt && ai.target.is_none() && player_alive {
                        // MC `PandaHurtByTargetGoal` — retaliate at the
                        // attacker (player proxy); the combat arm runs
                        // from the next tick.
                        ai.target = player;
                        metavox_entity::Velocity::default()
                    } else if on_fire > 0 {
                        // Goal 2: `PandaPanicGoal(2.0)` — environmental
                        // causes only (`PANIC_ENVIRONMENTAL_CAUSES`),
                        // fire being the proxy here.
                        if player_alive {
                            Self::flee_avoidance(
                                pos,
                                &player_pos.unwrap(),
                                props.speed,
                                2.0,
                                2.0,
                            )
                        } else {
                            metavox_entity::Velocity::default()
                        }
                    } else if !can_act {
                        // MC `PandaMoveControl.tick`: no movement while
                        // sitting/eating/on-back/scared (the roll drives
                        // its own motion above).
                        metavox_entity::Velocity::default()
                    } else {
                        let dist_sq_to_player = player_pos
                            .map(|pp| {
                                let dx = pp.x - pos.x;
                                let dy = pp.y - pos.y;
                                let dz = pp.z - pos.z;
                                dx * dx + dy * dy + dz * dz
                            })
                            .unwrap_or(f64::MAX);
                        let holding_bamboo = player_alive
                            && player
                                .and_then(|p| {
                                    self.entity_world
                                        .world
                                        .get::<metavox_entity::PlayerInventory>(p)
                                })
                                .map(|inv| {
                                    inv.selected_item().item.path() == "bamboo"
                                })
                                .unwrap_or(false);
                        if holding_bamboo && dist_sq_to_player <= 100.0 {
                            // Goal 4: `TemptGoal(1.0, PANDA_FOOD, false)`
                            // — stop inside `stopDistance` 2.5.
                            if dist_sq_to_player < 2.5 * 2.5 {
                                metavox_entity::Velocity::default()
                            } else {
                                let pp = player_pos.unwrap();
                                move_toward(pos, (pp.x, pp.y, pp.z), props.speed)
                            }
                        } else if genes.is_worried() && dist_sq_to_player < 64.0 {
                            // Goal 6: `PandaAvoidGoal(Player, 8, 2.0,
                            // 2.0)` — worried pandas only; the monster
                            // avoid (4 blocks) is skipped (no monster
                            // scan in the passive chain).
                            Self::flee_avoidance(
                                pos,
                                &player_pos.unwrap(),
                                props.speed,
                                2.0,
                                2.0,
                            )
                        } else if genes.is_lazy()
                            && ai.panda_back_cooldown == 0
                            && !in_water
                            && self.level_random.next_int(400) == 1
                        {
                            // Goal 8: `PandaLieOnBackGoal.start` (lazy
                            // only, 1/400).
                            ai.panda_on_back = true;
                            metavox_entity::Velocity::default()
                        } else if baby
                            && ai.panda_sneeze_counter == 0
                            && (if genes.is_weak() {
                                self.level_random.next_int(500) == 1
                            } else {
                                self.level_random.next_int(6000) == 1
                            })
                        {
                            // Goal 8: `PandaSneezeGoal.start` — babies
                            // only (weak 1/500, else 1/6000).
                            ai.panda_sneeze_counter = 1;
                            metavox_entity::Velocity::default()
                        } else if (baby || genes.is_playful()) && on_ground {
                            // Goal 12: `PandaRollGoal` — babies/playful
                            // roll off ledges (the block below the facing
                            // block is air), playful also rolls at 1/60,
                            // babies at 1/500.
                            let yaw = self
                                .entity_world
                                .world
                                .get::<metavox_entity::WalkAnim>(entity)
                                .map(|w| w.body_rot)
                                .unwrap_or(0.0);
                            let rad = yaw.to_radians();
                            let f1 = -rad.sin();
                            let f2 = rad.cos();
                            let i =
                                if f1.abs() > 0.5 { f1.signum() as i32 } else { 0 };
                            let j =
                                if f2.abs() > 0.5 { f2.signum() as i32 } else { 0 };
                            let ledge = {
                                let sw = self.shared_world.read().unwrap();
                                (sw.heightmap.height_at(
                                    pos.x.floor() as i32 + i,
                                    pos.z.floor() as i32 + j,
                                ) as f64)
                                    < pos.y.floor()
                            };
                            let do_roll = ledge
                                || (genes.is_playful()
                                    && self.level_random.next_int(60) == 1)
                                || self.level_random.next_int(500) == 1;
                            if do_roll {
                                // MC `handleRoll` tick 1: lock the
                                // horizontal delta (baby impulse 0.1 /
                                // adult 0.2) and hop (y 0.27).
                                let impulse = if baby { 0.1 } else { 0.2 };
                                ai.panda_roll_delta = [
                                    (f1 * impulse) as f64,
                                    (f2 * impulse) as f64,
                                ];
                                ai.panda_roll_counter = 1;
                                metavox_entity::Velocity {
                                    x: ai.panda_roll_delta[0],
                                    y: 0.27,
                                    z: ai.panda_roll_delta[1],
                                }
                            } else {
                                self.passive_goal_velocity(
                                    entity, etype, &mut ai, pos, on_ground,
                                    props.speed, player, player_pos,
                                    player_alive, &animal_scan,
                                    &mut teleport_updates,
                                )
                            }
                        } else {
                            // Goal 14: `WaterAvoidingRandomStrollGoal`
                            // via the shared wander/look chain.
                            self.passive_goal_velocity(
                                entity, etype, &mut ai, pos, on_ground,
                                props.speed, player, player_pos,
                                player_alive, &animal_scan,
                                &mut teleport_updates,
                            )
                        }
                    }
                } else if etype == metavox_entity::EntityType::Parrot {
                    // MC `Parrot` goal stack: 0 TamableAnimalPanicGoal(1.25)
                    // → 1 LookAtPlayer(8) → 2 SitWhenOrderedToGoal +
                    // FollowOwnerGoal(1.0, 5, 1) + ParrotWanderGoal(1.0) → 3
                    // LandOnOwnersShoulderGoal (deferred — no shoulder
                    // model) + FollowMobGoal(1.0, stop 3, follow 7).
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    if hurt {
                        // MC `hurtServer` → `setOrderedToSit(false)`, then
                        // panic flee at 1.25 — parrots take flight. The
                        // Tamed sit-clear is deferred (world is borrowed by
                        // the MobAi query loop).
                        parrot_unsit.push(entity);
                        ai.parrot_fly_target = None;
                        if player_alive {
                            Self::flee_avoidance(
                                pos,
                                &player_pos.unwrap(),
                                props.speed,
                                1.25,
                                1.25,
                            )
                        } else {
                            metavox_entity::Velocity::default()
                        }
                    } else if let Some(t) = ai.parrot_fly_target {
                        // `ParrotWanderGoal` flight in progress: steer at
                        // FLYING_SPEED (0.4) toward the canopy spot until
                        // arrival or the give-up timer.
                        ai.parrot_fly_timer += 1;
                        let dx = t[0] - pos.x;
                        let dy = t[1] - pos.y;
                        let dz = t[2] - pos.z;
                        if dx * dx + dy * dy + dz * dz < 4.0
                            || ai.parrot_fly_timer > 160
                        {
                            ai.parrot_fly_target = None;
                            ai.parrot_fly_timer = 0;
                            metavox_entity::Velocity::default()
                        } else {
                            move_toward(pos, (t[0], t[1], t[2]), 0.4)
                        }
                    } else {
                        let tamed = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Tamed>(entity)
                            .copied();
                        let sitting =
                            tamed.map(|t| t.sitting).unwrap_or(false);
                        // MC FollowOwnerGoal (priority 2) outranks
                        // FollowMobGoal (3): a tamed parrot whose owner is
                        // ≥5 blocks away hands over to the shared tamed
                        // chain.
                        let owner_far =
                            match (tamed.and_then(|t| t.owner), player_pos, player_alive) {
                                (Some(_), Some(pp), true) => {
                                    let dx = pp.x - pos.x;
                                    let dy = pp.y - pos.y;
                                    let dz = pp.z - pos.z;
                                    dx * dx + dy * dy + dz * dz >= 25.0
                                }
                                _ => false,
                            };
                        if sitting {
                            // SitWhenOrderedToGoal — hold position.
                            metavox_entity::Velocity::default()
                        } else if owner_far {
                            self.passive_goal_velocity(
                                entity, etype, &mut ai, pos, on_ground,
                                props.speed, player, player_pos,
                                player_alive, &animal_scan,
                                &mut teleport_updates,
                            )
                        } else if on_ground
                            && self.level_random.next_int(120) == 0
                        {
                            // Goal 2 `ParrotWanderGoal.getPosition` — pick
                            // a tree spot within ±3 xz / ±6 y (heightmap
                            // proxy for the leaves/logs scan), then take
                            // off.
                            let dx = self.level_random.next_int(7) - 3;
                            let dz = self.level_random.next_int(7) - 3;
                            let tx = pos.x.floor() as i32 + dx;
                            let tz = pos.z.floor() as i32 + dz;
                            let ty = {
                                let sw = self.shared_world.read().unwrap();
                                sw.heightmap.height_at(tx, tz) as f64
                            } + 1.0
                                + self.level_random.next_int(3) as f64;
                            ai.parrot_fly_target = Some([
                                tx as f64 + 0.5,
                                ty,
                                tz as f64 + 0.5,
                            ]);
                            ai.parrot_fly_timer = 0;
                            metavox_entity::Velocity::default()
                        } else {
                            // Goal 3 `FollowMobGoal(1.0, 3, 7)` — follow
                            // the nearest mob inside 7 blocks, stopping
                            // inside 3.
                            let mut follow: Option<(f64, metavox_entity::Position)> =
                                None;
                            for (e, _et, p, _baby) in animal_scan.iter() {
                                if *e == entity {
                                    continue;
                                }
                                let dx = p.x - pos.x;
                                let dy = p.y - pos.y;
                                let dz = p.z - pos.z;
                                let d = dx * dx + dy * dy + dz * dz;
                                if d <= 49.0
                                    && follow
                                        .map(|(b, _)| d < b)
                                        .unwrap_or(true)
                                {
                                    follow = Some((d, *p));
                                }
                            }
                            if let Some(pp) = player_pos {
                                let dx = pp.x - pos.x;
                                let dy = pp.y - pos.y;
                                let dz = pp.z - pos.z;
                                let d = dx * dx + dy * dy + dz * dz;
                                if d <= 49.0
                                    && follow
                                        .map(|(b, _)| d < b)
                                        .unwrap_or(true)
                                {
                                    follow = Some((d, pp));
                                }
                            }
                            if let Some((d, fp)) = follow {
                                if d >= 9.0 {
                                    move_toward(
                                        pos,
                                        (fp.x, fp.y, fp.z),
                                        props.speed,
                                    )
                                } else {
                                    metavox_entity::Velocity::default()
                                }
                            } else {
                                self.passive_goal_velocity(
                                    entity, etype, &mut ai, pos, on_ground,
                                    props.speed, player, player_pos,
                                    player_alive, &animal_scan,
                                    &mut teleport_updates,
                                )
                            }
                        }
                    }
                } else if matches!(
                    etype,
                    metavox_entity::EntityType::Guardian
                        | metavox_entity::EntityType::ElderGuardian
                ) {
                    // MC `Guardian.aiStep`: on land a grounded guardian hops
                    // with a random ±0.4 kick and y 0.5 (flop); in water
                    // `travelInWater` sinks it −0.005 while idle.
                    let in_water = self.in_water_at(pos);
                    if !in_water && on_ground {
                        metavox_entity::Velocity {
                            x: (self.level_random.next_float() as f64 * 2.0 - 1.0)
                                * 0.4,
                            y: 0.5,
                            z: (self.level_random.next_float() as f64 * 2.0 - 1.0)
                                * 0.4,
                        }
                    } else if in_water {
                        metavox_entity::Velocity {
                            x: 0.0,
                            y: -0.005,
                            z: 0.0,
                        }
                    } else {
                        metavox_entity::Velocity::default()
                    }
                } else if etype == metavox_entity::EntityType::Goat {
                    // MC `GoatAi` idle: `AnimalPanic(2.0)` when hurt, plus a
                    // flavor long jump (`LongJumpToRandomPos`) once the
                    // 600–1200-tick `LONG_JUMP_COOLDOWN_TICKS` expires.
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    if hurt && player_alive {
                        Self::flee_avoidance(
                            pos,
                            &player_pos.unwrap(),
                            props.speed,
                            2.0,
                            2.0,
                        )
                    } else {
                        let mut v = self.passive_goal_velocity(
                            entity, etype, &mut ai, pos, on_ground,
                            props.speed, player, player_pos, player_alive,
                            &animal_scan, &mut teleport_updates,
                        );
                        if ai.goat_jump_cooldown <= 0 && on_ground {
                            ai.goat_jump_cooldown =
                                600 + self.level_random.next_int(601);
                            let angle = self.level_random.next_float() as f64
                                * std::f64::consts::TAU;
                            v.x += angle.cos() * 0.3;
                            v.z += angle.sin() * 0.3;
                            v.y = 0.55;
                        }
                        v
                    }
                } else if matches!(
                    etype,
                    metavox_entity::EntityType::Cod
                        | metavox_entity::EntityType::Salmon
                        | metavox_entity::EntityType::TropicalFish
                        | metavox_entity::EntityType::Pufferfish
                        | metavox_entity::EntityType::Tadpole
                ) {
                    // MC `AbstractFish` — FishSwimGoal (RandomSwimmingGoal) +
                    // AvoidEntityGoal(Player, 8, 1.6, 1.4) + out-of-water flop
                    // (no drying-out death for Tadpole; the only fish that
                    // suffocates on land is the Pufferfish via `getMaxAirSupply`
                    // — not modeled). Tadpole adds `TadpoleAi`: core
                    // `AnimalPanic(2.0F)` and idle `FollowTemptation(1.25F)`
                    // for FROG_FOOD (slime ball).
                    let in_water = {
                        let sw = self.shared_world.read().unwrap();
                        sw.world
                            .block_at(
                                pos.x.floor() as i32,
                                pos.y.floor() as i32,
                                pos.z.floor() as i32,
                            )
                            .block_id
                            .0
                            == metavox_worldgen::blocks::WATER.0
                    };
                    if !in_water {
                        if on_ground {
                            // MC `aiStep` flop: hop with a random horizontal kick.
                            metavox_entity::Velocity {
                                x: (self.level_random.next_float() as f64 * 2.0 - 1.0)
                                    * 0.05,
                                y: 0.4,
                                z: (self.level_random.next_float() as f64 * 2.0 - 1.0)
                                    * 0.05,
                            }
                        } else {
                            metavox_entity::Velocity::default()
                        }
                    } else {
                        // Flee a player within 8 blocks (MC AvoidEntityGoal).
                        let fleeing = player_alive
                            && player_pos
                                .map(|pp| {
                                    let dx = pp.x - pos.x;
                                    let dy = pp.y - pos.y;
                                    let dz = pp.z - pos.z;
                                    dx * dx + dy * dy + dz * dz < 64.0
                                })
                                .unwrap_or(false);
                        if fleeing {
                            let pp = player_pos.unwrap();
                            let fx = pos.x - pp.x;
                            let fy = pos.y - pp.y;
                            let fz = pos.z - pp.z;
                            let len = (fx * fx + fy * fy + fz * fz).sqrt().max(1e-5);
                            // Tuned dart speed (MC moveRelative/drag model not
                            // reproduced — metavox velocity is blocks/tick).
                            let speed = 0.35;
                            metavox_entity::Velocity {
                                x: fx / len * speed,
                                y: fy / len * speed * 0.5,
                                z: fz / len * speed,
                            }
                        } else if etype == metavox_entity::EntityType::Tadpole
                            && player_alive
                            && player_pos.is_some()
                        {
                            // MC `TadpoleAi` core `AnimalPanic(2.0F)` — flee
                            // the player at doubled speed while hurt; otherwise
                            // idle `FollowTemptation(1.25F)` — swim toward a
                            // player holding FROG_FOOD (slime ball) within
                            // TEMPT_RANGE (10).
                            let hurt = self
                                .entity_world
                                .world
                                .get::<metavox_entity::Health>(entity)
                                .map(|h| h.hurt_time > 0)
                                .unwrap_or(false);
                            if hurt {
                                let pp = player_pos.unwrap();
                                let v = Self::flee_avoidance(pos, &pp, 0.35, 1.25, 1.25);
                                metavox_entity::Velocity {
                                    x: v.x,
                                    y: v.y * 0.5,
                                    z: v.z,
                                }
                            } else {
                                let tempt_vel = player.and_then(|p| {
                                    let pp = player_pos.unwrap();
                                    let dx = pp.x - pos.x;
                                    let dy = pp.y - pos.y;
                                    let dz = pp.z - pos.z;
                                    let holding = self
                                        .entity_world
                                        .world
                                        .get::<metavox_entity::PlayerInventory>(p)
                                        .map(|inv| Self::is_frog_food(&inv.selected_item().item))
                                        .unwrap_or(false);
                                    if holding && dx * dx + dy * dy + dz * dz <= 100.0 {
                                        let len = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-5);
                                        let speed = 0.3;
                                        Some(metavox_entity::Velocity {
                                            x: dx / len * speed,
                                            y: dy / len * speed * 0.5,
                                            z: dz / len * speed,
                                        })
                                    } else {
                                        None
                                    }
                                });
                                match tempt_vel {
                                    Some(v) => v,
                                    None => {
                                        // RandomSwimmingGoal: re-roll a cruise
                                        // heading every 40 ticks (interval) and
                                        // glide along it.
                                        if ai.tick_count % 40 == 0
                                            || (ai.squid_movement[0].abs() < 1e-4
                                                && ai.squid_movement[2].abs() < 1e-4)
                                        {
                                            let f = self.level_random.next_float() as f64
                                                * std::f64::consts::TAU;
                                            let cruise = 0.12;
                                            ai.squid_movement = [
                                                (f.cos() * cruise) as f32,
                                                ((self.level_random.next_float() as f64 - 0.5)
                                                    * 0.06) as f32,
                                                (f.sin() * cruise) as f32,
                                            ];
                                        }
                                        metavox_entity::Velocity {
                                            x: ai.squid_movement[0] as f64,
                                            y: ai.squid_movement[1] as f64,
                                            z: ai.squid_movement[2] as f64,
                                        }
                                    }
                                }
                            }
                        } else {
                            // RandomSwimmingGoal: re-roll a cruise heading every
                            // 40 ticks (interval) and glide along it.
                            if ai.tick_count % 40 == 0
                                || (ai.squid_movement[0].abs() < 1e-4
                                    && ai.squid_movement[2].abs() < 1e-4)
                            {
                                let f = self.level_random.next_float() as f64
                                    * std::f64::consts::TAU;
                                let cruise = 0.12;
                                ai.squid_movement = [
                                    (f.cos() * cruise) as f32,
                                    ((self.level_random.next_float() as f64 - 0.5) * 0.06)
                                        as f32,
                                    (f.sin() * cruise) as f32,
                                ];
                            }
                            metavox_entity::Velocity {
                                x: ai.squid_movement[0] as f64,
                                y: ai.squid_movement[1] as f64,
                                z: ai.squid_movement[2] as f64,
                            }
                        }
                    }
                } else if etype == metavox_entity::EntityType::Dolphin {
                    // ── MC Dolphin idle ──
                    let in_water = self.in_water_at(pos);
                    let in_water_or_rain = in_water || self.weather.raining;
                    // MC moistnessLevel: 2400 in water/rain, decrement dry.
                    if in_water_or_rain {
                        ai.dolphin_moistness = 2400;
                    } else {
                        ai.dolphin_moistness -= 1;
                        if ai.dolphin_moistness <= 0 {
                            dolphin_dry.push(entity);
                        }
                    }
                    // MC `DolphinSwimToTreasureGoal`: if fed fish + air ≥ 100,
                    // navigate toward nearest ocean-ruin/shipwreck structure
                    // (simplified: swim to a random point ~16 blocks ahead).
                    let air = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Air>(entity)
                        .map(|a| a.0)
                        .unwrap_or(300);
                    if ai.dolphin_got_fish && air >= 100 {
                        if let Some(tgt) = ai.dolphin_treasure_target {
                            let tx = tgt[0] - pos.x;
                            let ty = tgt[1] - pos.y;
                            let tz = tgt[2] - pos.z;
                            let d2 = tx * tx + ty * ty + tz * tz;
                            if d2 < 16.0 {
                                ai.dolphin_got_fish = false;
                                ai.dolphin_treasure_target = None;
                                vel = metavox_entity::Velocity::default();
                            } else {
                                let d = d2.sqrt().max(1e-5);
                                let speed = 0.35;
                                vel.x = tx / d * speed;
                                vel.y = ty / d * speed * 0.5;
                                vel.z = tz / d * speed;
                                if self.level_random.next_int(80) == 0 {
                                    dolphin_alerts.push([pos.x, pos.y, pos.z]);
                                }
                            }
                        } else {
                            let angle = self.level_random.next_float() as f64
                                * std::f64::consts::TAU;
                            ai.dolphin_treasure_target =
                                Some([pos.x + angle.cos() * 16.0, pos.y, pos.z + angle.sin() * 16.0]);
                        }
                    } else {
                        ai.dolphin_treasure_target = None;
                        // MC `DolphinSwimWithPlayerGoal(2, 4.0)`: if player is
                        // within 10 blocks in water, apply DolphinsGrace(100, 0).
                        if player_alive && in_water {
                            if let Some(pp) = player_pos {
                                let dx = pp.x - pos.x;
                                let dy = pp.y - pos.y;
                                let dz = pp.z - pos.z;
                                if dx * dx + dy * dy + dz * dz < 100.0 {
                                    if let Some(p) = player {
                                        dolphin_grace_players.push(p);
                                    }
                                }
                            }
                        }
                        // MC `AvoidEntityGoal(Guardian, 8, 1.0, 1.0)` at priority 9.
                        if let Some(guardian) = self.nearest_avoided_entity(
                            pos,
                            8.0,
                            &[
                                metavox_entity::EntityType::Guardian,
                                metavox_entity::EntityType::ElderGuardian,
                            ],
                        ) {
                            vel = Self::flee_avoidance(pos, &guardian, props.speed, 1.0, 1.0);
                        } else if in_water {
                            // MC `RandomSwimmingGoal(4, 1.0, 10)`: cruise.
                            if ai.tick_count % 40 == 0
                                || (ai.squid_movement[0].abs() < 1e-4
                                    && ai.squid_movement[2].abs() < 1e-4)
                            {
                                let f = self.level_random.next_float() as f64
                                    * std::f64::consts::TAU;
                                let cruise = 0.12;
                                ai.squid_movement = [
                                    (f.cos() * cruise) as f32,
                                    ((self.level_random.next_float() as f64 - 0.5) * 0.06) as f32,
                                    (f.sin() * cruise) as f32,
                                ];
                            }
                            vel = metavox_entity::Velocity {
                                x: ai.squid_movement[0] as f64,
                                y: ai.squid_movement[1] as f64,
                                z: ai.squid_movement[2] as f64,
                            };
                        }
                    }
                    // MC `DolphinJumpGoal(5, 10)`: vertical jump in water near surface.
                    if in_water && ai.tick_count % 10 == 0 {
                        let sw = self.shared_world.read().unwrap();
                        let above_water = !sw.world
                            .block_at(
                                pos.x.floor() as i32,
                                pos.y.floor() as i32 + 1,
                                pos.z.floor() as i32,
                            )
                            .block_id
                            .0
                            == metavox_worldgen::blocks::WATER.0;
                        if above_water {
                            let f = self.level_random.next_float() as f64
                                * std::f64::consts::TAU;
                            vel.y = 0.5;
                            vel.x += f.cos() * 0.3;
                            vel.z += f.sin() * 0.3;
                        }
                    }
                    vel
                } else if matches!(
                    etype,
                    metavox_entity::EntityType::Llama
                        | metavox_entity::EntityType::TraderLlama
                ) {
                    // MC Llama idle: decrement spit cooldown, panic when hurt,
                    // caravan follow, otherwise passive wander.
                    if ai.llama_spit_cooldown > 0 {
                        ai.llama_spit_cooldown -= 1;
                    }
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    if hurt && player_alive {
                        // MC `PanicGoal(1.2)`.
                        Self::flee_avoidance(
                            pos,
                            &player_pos.unwrap(),
                            props.speed,
                            1.2,
                            1.2,
                        )
                    } else {
                        let leashed = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Leash>(entity)
                            .map(|l| l.0.is_some())
                            .unwrap_or(false);
                        if leashed {
                            metavox_entity::Velocity::default()
                        } else {
                            self.passive_goal_velocity(
                                entity, etype, &mut ai, pos, on_ground,
                                props.speed, player, player_pos, player_alive,
                                &animal_scan, &mut teleport_updates,
                            )
                        }
                    }
                } else if etype == metavox_entity::EntityType::Hoglin {
                    // MC `Hoglin.customServerAiStep`: tick brain +
                    // `HoglinAi.updateActivity`, then conversion check.
                    // MC repellent (warped fungus / portal / respawn anchor)
                    // pacification + avoid behaviour deferred (Phase 3.3 brain).
                    let converting = {
                        // In metavox we only have the overworld dimension, so
                        // every hoglin is in the overworld and will convert.
                        // MC gates: not immuneToZombification, not noAi, and
                        // `PIGLINS_ZOMBIFY` environment attribute.
                        true
                    };
                    if converting {
                        ai.hoglin_time_in_overworld += 1;
                        if ai.hoglin_time_in_overworld > 300 {
                            hoglin_conversions.push(entity);
                        }
                    } else {
                        ai.hoglin_time_in_overworld = 0;
                    }
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    if hurt && player_alive {
                        // MC baby hoglin: `retreatFromNearestTarget` (flee).
                        Self::flee_avoidance(
                            pos,
                            &player_pos.unwrap(),
                            props.speed,
                            1.3,
                            1.3,
                        )
                    } else {
                        self.passive_goal_velocity(
                            entity, etype, &mut ai, pos, on_ground,
                            props.speed, player, player_pos, player_alive,
                            &animal_scan, &mut teleport_updates,
                        )
                    }
                } else if matches!(
                    etype,
                    metavox_entity::EntityType::Piglin
                        | metavox_entity::EntityType::PiglinBrute
                ) {
                    // MC `AbstractPiglin.customServerAiStep` conversion check
                    // (only the Overworld dimension exists here, so every
                    // piglin converts after `Piglin.CONVERSION_TIME` = 300).
                    ai.piglin_time_in_overworld += 1;
                    if ai.piglin_time_in_overworld > 300 {
                        piglin_conversions.push(entity);
                    }
                    if etype == metavox_entity::EntityType::Piglin
                        && ai.piglin_admiring_ticks > 0
                    {
                        // MC `PiglinAdmiringItemGoal` (ADMIRE_ITEM activity):
                        // hold still while admiring the gold ingot.
                        metavox_entity::Velocity::default()
                    } else if etype == metavox_entity::EntityType::Piglin
                        && ai.piglin_avoid_ticks > 0
                        && player_alive
                    {
                        // MC baby `AVOID_TARGET` — flee the player that hit it.
                        Self::flee_avoidance(
                            pos,
                            &player_pos.unwrap(),
                            props.speed,
                            1.0,
                            1.0,
                        )
                    } else {
                        self.passive_goal_velocity(
                            entity, etype, &mut ai, pos, on_ground,
                            props.speed, player, player_pos, player_alive,
                            &animal_scan, &mut teleport_updates,
                        )
                    }
                } else if etype == metavox_entity::EntityType::Zoglin {
                    // MC `Zoglin` idle: wander (Zoglin has no idle-only
                    // activity — targeting handles aggression).
                    self.passive_goal_velocity(
                        entity, etype, &mut ai, pos, on_ground,
                        props.speed, player, player_pos, player_alive,
                        &animal_scan, &mut teleport_updates,
                    )
                } else if matches!(
                    etype,
                    metavox_entity::EntityType::Horse
                        | metavox_entity::EntityType::Donkey
                        | metavox_entity::EntityType::Mule
                        | metavox_entity::EntityType::SkeletonHorse
                        | metavox_entity::EntityType::ZombieHorse
                ) {
                    // MC `AbstractHorse.aiStep` + `MountPanicGoal(1.2)`.
                    // Approximations: RandomStandGoal rear animation deferred
                    // (Phase 3.4), followMommy (baby follows nearest adult
                    // within 16 blocks) handled by the generic FollowParentGoal
                    // in passive_goal_velocity. Eating gates movement (MC
                    // `isImmobile` includes `isEating`); while eating the
                    // horse stands still.
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    if hurt && player_alive {
                        // MC `MountPanicGoal(1.2)` — flee from the player.
                        Self::flee_avoidance(
                            pos,
                            &player_pos.unwrap(),
                            props.speed,
                            1.2,
                            1.2,
                        )
                    } else if ai.horse_eating_timer > 0 {
                        // MC `isImmobile` while eating — stay still, count down.
                        ai.horse_eating_timer += 1;
                        if ai.horse_eating_timer > 50 {
                            ai.horse_eating_timer = 0;
                        }
                        metavox_entity::Velocity::default()
                    } else {
                        // MC: `random.nextInt(900) == 0` heal 1.0 HP.
                        if self.level_random.next_int(900) == 0 {
                            horse_heals.push(entity);
                        }
                        // MC: 1/300 grass eating on grass_block when not a
                        // vehicle and not already eating.
                        let is_vehicle = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Passengers>(entity)
                            .map(|p| p.is_vehicle())
                            .unwrap_or(false);
                        if !is_vehicle
                            && self.level_random.next_int(300) == 0
                        {
                            let sw = self.shared_world.read().unwrap();
                            let below = sw.world.block_at(
                                pos.x.floor() as i32,
                                pos.y.floor() as i32 - 1,
                                pos.z.floor() as i32,
                            );
                            if below.block_id == metavox_worldgen::blocks::GRASS_BLOCK {
                                ai.horse_eating_timer = 1;
                            }
                        }
                        if ai.horse_eating_timer == 0 {
                            self.passive_goal_velocity(
                                entity, etype, &mut ai, pos, on_ground,
                                props.speed, player, player_pos, player_alive,
                                &animal_scan, &mut teleport_updates,
                            )
                        } else {
                            metavox_entity::Velocity::default()
                        }
                    }
                } else if etype == metavox_entity::EntityType::Camel {
                    // ── Camel: MC `Camel.tick` + CamelAi brain ──
                    // `Camel.tick` (Camel.java:168-193) runs before the brain:
                    // dash bookkeeping + sitting-in-water standUpInstantly.
                    let game_time = self.game_time as i64;
                    if ai.camel_dashing
                        && ai.camel_dash_cooldown < 50
                        && (on_ground
                            || self.in_water_at(pos)
                            || self
                                .entity_world
                                .world
                                .get::<metavox_entity::VehicleRef>(entity)
                                .map(|v| v.is_passenger())
                                .unwrap_or(false))
                    {
                        ai.camel_dashing = false;
                    }
                    if ai.camel_dash_cooldown > 0 {
                        ai.camel_dash_cooldown -= 1;
                        if ai.camel_dash_cooldown == 0 {
                            // MC: CAMEL_DASH_READY (NEUTRAL, 1.0, 1.0).
                            camel_sounds.push(entity);
                        }
                    }
                    if ai.is_camel_sitting() && self.in_water_at(pos) {
                        // MC `Camel.tick`: `standUpInstantly()` in water.
                        ai.camel_last_pose_change = (game_time - 53).max(0);
                    }
                    let hurt_time = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time)
                        .unwrap_or(0);
                    let on_fire = self
                        .entity_world
                        .world
                        .get::<metavox_entity::OnFire>(entity)
                        .map(|f| f.0)
                        .unwrap_or(0);
                    // MC `panic_causes` damage-type tag includes `on_fire`.
                    let panicking = hurt_time > 0 || on_fire > 0;
                    let baby = self
                        .entity_world
                        .world
                        .get::<metavox_entity::AgeState>(entity)
                        .map(|a| a.is_baby())
                        .unwrap_or(false);
                    let leashed = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Leash>(entity)
                        .map(|l| l.0.is_some())
                        .unwrap_or(false);
                    let ridden = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Passengers>(entity)
                        .map(|p| p.is_vehicle())
                        .unwrap_or(false);
                    // MC `Camel.canCamelChangePose` =
                    // `wouldNotSuffocateAtTargetPose` (Camel.java:401-403):
                    // the target-pose box must stay clear. Standing (2.375
                    // tall) reaches into the +1 and +2 cells; sitting
                    // (2.375 − 1.43 = 0.945) stays in the feet cell, but
                    // metavox keeps the standing box for collision, so the
                    // +1 cell must be clear there too (conservative).
                    let can_change_pose = {
                        let sw = self.shared_world.read().unwrap();
                        let fx = pos.x.floor() as i32;
                        let fy = pos.y.floor() as i32;
                        let fz = pos.z.floor() as i32;
                        let cell_clear = |y_off: i32| {
                            !metavox_worldgen::blocks::is_solid_render(
                                sw.world.block_at(fx, fy + y_off, fz).block_id,
                            )
                        };
                        if ai.is_camel_sitting() {
                            cell_clear(1) && cell_clear(2)
                        } else {
                            cell_clear(1)
                        }
                    };
                    // MC IDLE p2 `FollowTemptation(2.5F)` (CamelAi.java:69-73):
                    // TEMPTING_PLAYER within TEMPT_RANGE (10). Not gated by
                    // refuseToMove; the stop distance is adult 3.5 / baby 2.5.
                    // The core `CountDownCooldownTicks` ticks the 100-tick
                    // TEMPTATION_COOLDOWN after a tempt session ends.
                    let mut tempted = false;
                    if ai.calm_down > 0 {
                        ai.calm_down -= 1;
                    } else if player_alive {
                        if let (Some(p), Some(pp)) = (player, player_pos) {
                            let holding = self
                                .entity_world
                                .world
                                .get::<metavox_entity::PlayerInventory>(p)
                                .map(|inv| {
                                    Self::is_camel_food(&inv.selected_item().item)
                                })
                                .unwrap_or(false);
                            if holding {
                                let dx = pp.x - pos.x;
                                let dy = pp.y - pos.y;
                                let dz = pp.z - pos.z;
                                tempted = dx * dx + dy * dy + dz * dz <= 100.0;
                            }
                        }
                    }
                    if tempted {
                        if !ai.has_goal(&GoalType::Tempt) {
                            ai.add_goal(ActiveGoal {
                                goal_type: GoalType::Tempt,
                                priority: 2,
                                target: player,
                                target_pos: None,
                                duration: 20,
                            });
                        }
                    } else if ai.has_goal(&GoalType::Tempt) {
                        // MC `FollowTemptation.stop` →
                        // TEMPTATION_COOLDOWN_TICKS = 100.
                        ai.remove_goal(&GoalType::Tempt);
                        ai.calm_down = 100;
                    }
                    // MC IDLE p2 `BabyFollowAdult(5-16, 2.5F)` — gated
                    // `Predicate.not(Camel::refuseToMove)` (CamelAi.java:72).
                    // canUse: baby, adult within [5, 17) (`UniformInt.of(5,
                    // 16)`); the WalkTarget close-enough = min − 1 = 4.
                    let follow_adult = if baby && !ai.camel_refuse_to_move(game_time) {
                        let mut best: Option<metavox_entity::Position> = None;
                        let mut best_d = f64::MAX;
                        for (e, et, p, pb) in &animal_scan {
                            if *e == entity || *et != etype || *pb {
                                continue;
                            }
                            let dx = p.x - pos.x;
                            let dy = p.y - pos.y;
                            let dz = p.z - pos.z;
                            let d = dx * dx + dy * dy + dz * dz;
                            if d >= 16.0 && d < 289.0 && d < best_d {
                                best_d = d;
                                best = Some(*p);
                            }
                        }
                        best
                    } else {
                        None
                    };
                    let mut vel = if panicking {
                        // MC core `CamelPanic(4.0F)` (CamelAi.java:80-94):
                        // the plain Camel inherits
                        // `AbstractHorse.isMobControlled() = false`, so the
                        // `!isMobControlled()` gate always passes; `start`
                        // calls `standUpInstantly()`.
                        ai.camel_last_pose_change = (game_time - 53).max(0);
                        if player_alive {
                            Self::flee_avoidance(
                                pos,
                                &player_pos.unwrap(),
                                props.speed,
                                4.0,
                                4.0,
                            )
                        } else {
                            metavox_entity::Velocity::default()
                        }
                    } else if tempted {
                        // MC `CamelMoveControl` (Camel.java:662-676): a
                        // MOVE_TO operation (FollowTemptation set a
                        // WALK_TARGET) while sitting and out of the
                        // transition starts the stand-up.
                        if ai.is_camel_sitting()
                            && !ai.is_camel_in_transition(game_time)
                            && !leashed
                            && can_change_pose
                        {
                            ai.camel_last_pose_change = game_time;
                            camel_sounds.push(entity);
                        }
                        let pp = player_pos.unwrap();
                        let dx = pp.x - pos.x;
                        let dz = pp.z - pos.z;
                        let stop = if baby { 2.5 } else { 3.5 };
                        if dx * dx + dz * dz < stop * stop {
                            metavox_entity::Velocity::default()
                        } else {
                            move_toward(pos, (pp.x, pp.y, pp.z), props.speed * 2.5)
                        }
                    } else if let Some(adult_pos) = follow_adult {
                        let dx = adult_pos.x - pos.x;
                        let dz = adult_pos.z - pos.z;
                        let dist_sq = dx * dx + dz * dz;
                        if dist_sq < 16.0 {
                            metavox_entity::Velocity::default()
                        } else {
                            move_toward(
                                pos,
                                (adult_pos.x, adult_pos.y, adult_pos.z),
                                props.speed * 2.5,
                            )
                        }
                    } else {
                        // ── IDLE p4: RunOne (weights 1/1/1/1) ──
                        // (CamelAi.java:73): RandomStroll(2.0F) w1,
                        // SetWalkTargetFromLookTarget(2.0F, 3) w1, RandomSitting
                        // (20) w1, DoNothing(30, 60) w1. The whole RunOne is
                        // gated on WALK_TARGET absent; the engine folds that
                        // into the priority chain above (tempt/follow are the
                        // only WALK_TARGET setters).
                        let zero = metavox_entity::Velocity::default();
                        if ai.camel_runone_choice < 0 || ai.camel_behavior_duration <= 0 {
                            let mut choice;
                            loop {
                                let roll = self.level_random.next_int(4);
                                choice = match roll {
                                    0 => 0, // RandomStroll(2.0F)
                                    1 => 1, // SetWalkTargetFromLookTarget(2.0F, 3)
                                    2 => 2, // RandomSitting(20)
                                    _ => 3, // DoNothing(30, 60)
                                };
                                if choice == 0 || choice == 1 {
                                    // RandomStroll + SetWalkTargetFromLookTarget
                                    // are wrapped in
                                    // `Predicate.not(Camel::refuseToMove)`.
                                    if ai.camel_refuse_to_move(game_time) {
                                        continue;
                                    }
                                }
                                if choice == 1 {
                                    // SetWalkTargetFromLookTarget needs a
                                    // LOOK_TARGET — engine proxy: a player
                                    // within 6 (SetEntityLookTargetSometimes).
                                    let near = player_alive
                                        && player_pos
                                            .map(|pp| {
                                                let dx = pp.x - pos.x;
                                                let dz = pp.z - pos.z;
                                                dx * dx + dz * dz <= 36.0
                                            })
                                            .unwrap_or(false);
                                    if !near {
                                        continue;
                                    }
                                }
                                if choice == 2 {
                                    // RandomSitting(20) canUse (CamelAi.java:
                                    // 105-107): !inWater && poseTime >= 400
                                    // && !leashed && onGround &&
                                    // !hasControllingPassenger &&
                                    // canCamelChangePose.
                                    if self.in_water_at(pos)
                                        || ai.camel_pose_time(game_time) < 400
                                        || leashed
                                        || !on_ground
                                        || ridden
                                        || !can_change_pose
                                    {
                                        continue;
                                    }
                                }
                                break;
                            }
                            ai.camel_runone_choice = choice;
                            ai.camel_behavior_duration = match choice {
                                // MC OneShots run a single tick; the engine
                                // folds the resulting core MoveToTargetSink
                                // walk into a duration slot (stroll is
                                // LandRandomPos radius 10, closeEnough 0).
                                0 | 1 => 60 + self.level_random.next_int(61),
                                2 => 60,
                                _ => 30 + self.level_random.next_int(31),
                            };
                        }
                        if ai.camel_behavior_duration > 0 {
                            ai.camel_behavior_duration -= 1;
                        }
                        let choice = ai.camel_runone_choice;
                        let mut slot_vel = zero;
                        match choice {
                            0 => {
                                // RandomStroll(2.0F): wander at 2.0× speed.
                                let target = match ai.camel_stroll_target {
                                    Some(t) => t,
                                    None => {
                                        let t = calculate_wander_target(
                                            pos,
                                            10.0,
                                            ai.wander_seed ^ (ai.tick_count as u64),
                                        );
                                        let bp = [
                                            t.0.floor() as i32,
                                            t.1.floor() as i32,
                                            t.2.floor() as i32,
                                        ];
                                        ai.camel_stroll_target = Some(bp);
                                        bp
                                    }
                                };
                                let dx = pos.x - (target[0] as f64 + 0.5);
                                let dz = pos.z - (target[2] as f64 + 0.5);
                                if dx * dx + dz * dz <= 1.21 {
                                    ai.camel_stroll_target = None;
                                }
                                if let Some(t) = ai.camel_stroll_target {
                                    slot_vel = move_toward(
                                        pos,
                                        (
                                            t[0] as f64 + 0.5,
                                            t[1] as f64 + 0.5,
                                            t[2] as f64 + 0.5,
                                        ),
                                        props.speed * 2.0,
                                    );
                                }
                                if ai.camel_behavior_duration <= 0 {
                                    ai.camel_stroll_target = None;
                                }
                            }
                            1 => {
                                // SetWalkTargetFromLookTarget(2.0F, 3): walk
                                // toward the look target (player) at 2.0×
                                // until within 3 blocks.
                                if let Some(pp) = player_pos {
                                    let dx = pp.x - pos.x;
                                    let dz = pp.z - pos.z;
                                    if dx * dx + dz * dz >= 9.0 {
                                        slot_vel = move_toward(
                                            pos,
                                            (pp.x, pp.y, pp.z),
                                            props.speed * 2.0,
                                        );
                                    }
                                }
                            }
                            2 => {
                                // RandomSitting(20).start (CamelAi.java:
                                // 109-116): sitting → standUp, else if
                                // !panicking → sitDown. OneShot → 60-tick slot.
                                if ai.is_camel_sitting() {
                                    ai.camel_last_pose_change = game_time;
                                } else {
                                    ai.camel_last_pose_change = -game_time;
                                }
                                camel_sounds.push(entity);
                            }
                            _ => {
                                // DoNothing(30, 60).
                            }
                        }
                        slot_vel
                    };
                    // MC `Camel.travel` (Camel.java:236-243): refuseToMove
                    // zeroes the horizontal delta movement.
                    if ai.camel_refuse_to_move(game_time) {
                        vel.x = 0.0;
                        vel.z = 0.0;
                    }
                    vel
                } else if etype == metavox_entity::EntityType::Armadillo {
                    // ── Armadillo: MC `Armadillo.tick` + ArmadilloAi brain ──
                    // `inStateTicks` increments every server tick and resets
                    // on `switchToState` (Armadillo.java:109-116, 154-166).
                    ai.armadillo_state_ticks += 1;
                    let game_time = self.game_time as i64;
                    let on_fire = self
                        .entity_world
                        .world
                        .get::<metavox_entity::OnFire>(entity)
                        .map(|f| f.0)
                        .unwrap_or(0);
                    // MC `ArmadilloPanic` (ArmadilloAi.java:112-124) is an
                    // `AnimalPanic` over `PANIC_ENVIRONMENTAL_CAUSES` — fire
                    // is the only engine-distinguishable member. A melee hit
                    // does NOT panic: it rolls up via DANGER instead.
                    let panicking = on_fire > 0;
                    let in_love = self
                        .entity_world
                        .world
                        .get::<metavox_entity::InLove>(entity)
                        .map(|l| l.0 > 0)
                        .unwrap_or(false);
                    let baby = self
                        .entity_world
                        .world
                        .get::<metavox_entity::AgeState>(entity)
                        .map(|a| a.is_baby())
                        .unwrap_or(false);
                    let leashed = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Leash>(entity)
                        .map(|l| l.0.is_some())
                        .unwrap_or(false);
                    let ridden_vehicle = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Passengers>(entity)
                        .map(|p| p.is_vehicle())
                        .unwrap_or(false);
                    let passenger = self
                        .entity_world
                        .world
                        .get::<metavox_entity::VehicleRef>(entity)
                        .map(|v| v.is_passenger())
                        .unwrap_or(false);
                    let in_water = self.in_water_at(pos);
                    // MC `Armadillo.canStayRolledUp` (Armadillo.java:333-335).
                    let can_stay_rolled = !panicking
                        && !in_water
                        && !leashed
                        && !passenger
                        && !ridden_vehicle;
                    // `DANGER_DETECTED_RECENTLY` — set by the
                    // ARMADILLO_SCARE_DETECTED sensor (scanRate 5, expiry 80)
                    // and by `actuallyHurt` from a living attacker. The
                    // sensor's readyTest (`canStayRolledUp`) erases the
                    // memory, which lets ARMADILLO_ROLLING_OUT unroll.
                    if !can_stay_rolled && ai.armadillo_danger_until > 0 {
                        ai.armadillo_danger_until = 0;
                    }
                    // MC `MobSensor` scan (SensorType.java:25-27): every 5th
                    // tick, any entity within the inflate(7, 2, 7) box that
                    // `isScaredBy` re-arms the 80-tick memory.
                    if ai.tick_count % 5 == 0 && can_stay_rolled {
                        let mut scared_by: Option<metavox_entity::Entity> = None;
                        for (e, et, p, _) in &animal_scan {
                            if *e == entity {
                                continue;
                            }
                            // `isScaredBy` bounding-box test
                            // (Armadillo.java:228-242): the armadillo's box
                            // inflated by (7, 2, 7) intersects the other's.
                            let dx = (p.x - pos.x).abs();
                            let dy = (p.y - pos.y).abs();
                            let dz = (p.z - pos.z).abs();
                            if dx > 8.0 || dy > 3.0 || dz > 8.0 {
                                continue;
                            }
                            let scary = if et.is_undead() {
                                true
                            } else if self
                                .entity_world
                                .world
                                .get::<metavox_entity::LastAttacker>(entity)
                                .map(|l| l.0 == Some(*e))
                                .unwrap_or(false)
                            {
                                true
                            } else if self.player_entity == Some(*e) {
                                // `livingentity instanceof Player`: sprinting
                                // or riding scares; spectators never do.
                                let riding = self
                                    .entity_world
                                    .world
                                    .get::<metavox_entity::VehicleRef>(*e)
                                    .map(|v| v.is_passenger())
                                    .unwrap_or(false);
                                self.input_sprint || riding
                            } else {
                                false
                            };
                            if scary {
                                scared_by = Some(*e);
                                break;
                            }
                        }
                        if scared_by.is_some() {
                            ai.armadillo_danger_until = game_time + 80;
                        }
                    }
                    let danger = ai.armadillo_danger_until > game_time;
                    let j = if danger {
                        ai.armadillo_danger_until - game_time
                    } else {
                        0
                    };
                    let state = ai.armadillo_state;
                    let is_scared = state != 0;
                    let zero = metavox_entity::Velocity::default();
                    let mut vel;
                    if panicking {
                        // CORE `ArmadilloPanic` (ArmadilloAi.java:120-124):
                        // start → `rollOut` then flee at 2.0F.
                        if is_scared {
                            ai.armadillo_state = 0;
                            ai.armadillo_state_ticks = 0;
                            armadillo_sounds.push(entity); // ARMADILLO_UNROLL_FINISH
                        }
                        ai.armadillo_next_peek = 0;
                        ai.armadillo_danger_was_around = false;
                        vel = if player_alive {
                            Self::flee_avoidance(
                                pos,
                                &player_pos.unwrap(),
                                props.speed,
                                2.0,
                                2.0,
                            )
                        } else {
                            zero
                        };
                    } else if danger {
                        // ── PANIC activity: `ArmadilloBallUp` ──
                        // Conditions (ArmadilloAi.java:105): DANGER present &&
                        // IS_PANICKING absent. checkExtraStartConditions:
                        // onGround. start → `rollUp` (Armadillo.java:260-268):
                        // stopInPlace, resetLove, ARMADILLO_ROLL, → ROLLING.
                        if !is_scared && on_ground {
                            armadillo_love_resets.push(entity);
                            armadillo_sounds.push(entity);
                            ai.armadillo_state = 1;
                            ai.armadillo_state_ticks = 0;
                        }
                        // BallUp.tick (ArmadilloAi.java:138-175).
                        if ai.armadillo_next_peek > 0 {
                            ai.armadillo_next_peek -= 1;
                        }
                        if ai.armadillo_state == 1 && ai.armadillo_state_ticks > 10 {
                            // shouldSwitchToScaredState: ROLLING && ticks > 10
                            // → SCARED + ARMADILLO_LAND when onGround.
                            ai.armadillo_state = 2;
                            ai.armadillo_state_ticks = 0;
                            if on_ground {
                                armadillo_sounds.push(entity);
                            }
                        } else {
                            let flag = j > 75;
                            if flag != ai.armadillo_danger_was_around {
                                ai.armadillo_next_peek = Self::armadillo_peek_timer(
                                    &mut self.level_random,
                                );
                            }
                            ai.armadillo_danger_was_around = flag;
                            if ai.armadillo_state == 2 {
                                if ai.armadillo_next_peek == 0 && on_ground && flag {
                                    // broadcastEntityEvent(64) — client-side
                                    // peek; the ARMADILLO_PEEK sound plays
                                    // locally.
                                    armadillo_sounds.push(entity);
                                    ai.armadillo_next_peek = Self::armadillo_peek_timer(
                                        &mut self.level_random,
                                    );
                                }
                                if j < 30 {
                                    // `getTimeUntilExpiry < UNROLLING.animation
                                    // Duration` → ARMADILLO_UNROLL_START +
                                    // switchToState(UNROLLING).
                                    armadillo_sounds.push(entity);
                                    ai.armadillo_state = 3;
                                    ai.armadillo_state_ticks = 0;
                                }
                            } else if ai.armadillo_state == 3 && j > 30 {
                                ai.armadillo_state = 2;
                                ai.armadillo_state_ticks = 0;
                            }
                        }
                        vel = zero;
                    } else {
                        // CORE `ARMADILLO_ROLLING_OUT` (ArmadilloAi.java:
                        // 52-63): DANGER absent + scared → rollOut → IDLE.
                        if is_scared {
                            ai.armadillo_state = 0;
                            ai.armadillo_state_ticks = 0;
                            armadillo_sounds.push(entity); // ARMADILLO_UNROLL_FINISH
                        }
                        // ── IDLE activity ──
                        // p0 SetEntityLookTargetSometimes(PLAYER, 6, 30-60)
                        // drives the shared look logic; p1 AnimalMakeLove(1.0F)
                        // is handled by the central breeding pairer.
                        // p2 RunOne: FollowTemptation(1.25F, stop baby 1.0 /
                        // adult 2.0) w1, BabyFollowAdult(5-16, 1.25F) w1.
                        let mut tempted = false;
                        if ai.calm_down > 0 {
                            ai.calm_down -= 1;
                        } else if player_alive {
                            if let (Some(p), Some(pp)) = (player, player_pos) {
                                let holding = self
                                    .entity_world
                                    .world
                                    .get::<metavox_entity::PlayerInventory>(p)
                                    .map(|inv| {
                                        Self::is_armadillo_food(&inv.selected_item().item)
                                    })
                                    .unwrap_or(false);
                                if holding {
                                    let dx = pp.x - pos.x;
                                    let dy = pp.y - pos.y;
                                    let dz = pp.z - pos.z;
                                    tempted = dx * dx + dy * dy + dz * dz <= 100.0;
                                }
                            }
                        }
                        if tempted {
                            if !ai.has_goal(&GoalType::Tempt) {
                                ai.add_goal(ActiveGoal {
                                    goal_type: GoalType::Tempt,
                                    priority: 2,
                                    target: player,
                                    target_pos: None,
                                    duration: 20,
                                });
                            }
                        } else if ai.has_goal(&GoalType::Tempt) {
                            // MC `FollowTemptation.stop` →
                            // TEMPTATION_COOLDOWN_TICKS = 100.
                            ai.remove_goal(&GoalType::Tempt);
                            ai.calm_down = 100;
                        }
                        // MC IDLE p2 `BabyFollowAdult(UniformInt(5, 16),
                        // 1.25F)`: canUse = baby ∧ adult within [5, 17);
                        // WalkTarget closeEnough = min − 1 = 4.
                        let follow_adult = if baby {
                            let mut best: Option<metavox_entity::Position> = None;
                            let mut best_d = f64::MAX;
                            for (e, et, p, pb) in &animal_scan {
                                if *e == entity || *et != etype || *pb {
                                    continue;
                                }
                                if self
                                    .entity_world
                                    .world
                                    .get::<metavox_entity::Health>(*e)
                                    .map(|h| h.is_dead())
                                    .unwrap_or(true)
                                {
                                    continue;
                                }
                                let dx = p.x - pos.x;
                                let dy = p.y - pos.y;
                                let dz = p.z - pos.z;
                                let d = dx * dx + dy * dy + dz * dz;
                                if d < 25.0 || d >= 289.0 {
                                    continue;
                                }
                                if d < best_d {
                                    best_d = d;
                                    best = Some(*p);
                                }
                            }
                            best
                        } else {
                            None
                        };
                        vel = if in_love {
                            // p1 `AnimalMakeLove(1.0F)` — the engine's
                            // central breeding pairs in-love adults; keep a
                            // passive wander fallback.
                            self.passive_goal_velocity(
                                entity, etype, &mut ai, pos, on_ground,
                                props.speed, player, player_pos, player_alive,
                                &animal_scan, &mut teleport_updates,
                            )
                        } else if tempted {
                            // FollowTemptation.tick: within closeEnough
                            // (baby 1.0 / adult 2.0) the WALK_TARGET clears.
                            let pp = player_pos.unwrap();
                            let dx = pp.x - pos.x;
                            let dz = pp.z - pos.z;
                            let stop = if baby { 1.0 } else { 2.0 };
                            if dx * dx + dz * dz < stop * stop {
                                zero
                            } else {
                                move_toward(
                                    pos,
                                    (pp.x, pp.y, pp.z),
                                    props.speed * 1.25,
                                )
                            }
                        } else if let Some(adult_pos) = follow_adult {
                            let dx = adult_pos.x - pos.x;
                            let dz = adult_pos.z - pos.z;
                            let dist_sq = dx * dx + dz * dz;
                            if dist_sq < 16.0 {
                                zero
                            } else {
                                move_toward(
                                    pos,
                                    (adult_pos.x, adult_pos.y, adult_pos.z),
                                    props.speed * 1.25,
                                )
                            }
                        } else {
                            // ── IDLE p4: RunOne (weights 1/1/1) ──
                            // (ArmadilloAi.java:101): RandomStroll(1.0F) w1,
                            // SetWalkTargetFromLookTarget(1.0F, 3) w1,
                            // DoNothing(30, 60) w1. The whole RunOne is gated
                            // on WALK_TARGET absent; the engine folds that
                            // into the priority chain above (tempt/follow are
                            // the only WALK_TARGET setters).
                            if ai.armadillo_runone_choice < 0
                                || ai.armadillo_behavior_duration <= 0
                            {
                                let mut choice;
                                loop {
                                    choice = self.level_random.next_int(3);
                                    if choice == 1 {
                                        // SetWalkTargetFromLookTarget needs a
                                        // LOOK_TARGET — engine proxy: a
                                        // player within 6 (the
                                        // SetEntityLookTargetSometimes
                                        // distance).
                                        let near = player_alive
                                            && player_pos
                                                .map(|pp| {
                                                    let dx = pp.x - pos.x;
                                                    let dz = pp.z - pos.z;
                                                    dx * dx + dz * dz <= 36.0
                                                })
                                                .unwrap_or(false);
                                        if !near {
                                            continue;
                                        }
                                    }
                                    break;
                                }
                                ai.armadillo_runone_choice = choice;
                                ai.armadillo_behavior_duration = match choice {
                                    // MC OneShots run a single tick; the
                                    // engine folds the resulting core
                                    // MoveToTargetSink walk into a duration
                                    // slot (stroll is LandRandomPos radius
                                    // 10, closeEnough 0).
                                    0 | 1 => 60 + self.level_random.next_int(61),
                                    _ => 30 + self.level_random.next_int(31),
                                };
                            }
                            if ai.armadillo_behavior_duration > 0 {
                                ai.armadillo_behavior_duration -= 1;
                            }
                            let mut slot_vel = zero;
                            match ai.armadillo_runone_choice {
                                0 => {
                                    // RandomStroll(1.0F).
                                    let target = match ai.armadillo_stroll_target {
                                        Some(t) => t,
                                        None => {
                                            let t = calculate_wander_target(
                                                pos,
                                                10.0,
                                                ai.wander_seed
                                                    ^ (ai.tick_count as u64),
                                            );
                                            let bp = [
                                                t.0.floor() as i32,
                                                t.1.floor() as i32,
                                                t.2.floor() as i32,
                                            ];
                                            ai.armadillo_stroll_target = Some(bp);
                                            bp
                                        }
                                    };
                                    let dx = pos.x - (target[0] as f64 + 0.5);
                                    let dz = pos.z - (target[2] as f64 + 0.5);
                                    if dx * dx + dz * dz <= 1.21 {
                                        ai.armadillo_stroll_target = None;
                                    }
                                    if let Some(t) = ai.armadillo_stroll_target {
                                        slot_vel = move_toward(
                                            pos,
                                            (
                                                t[0] as f64 + 0.5,
                                                t[1] as f64 + 0.5,
                                                t[2] as f64 + 0.5,
                                            ),
                                            props.speed * 1.0,
                                        );
                                    }
                                    if ai.armadillo_behavior_duration <= 0 {
                                        ai.armadillo_stroll_target = None;
                                    }
                                }
                                1 => {
                                    // SetWalkTargetFromLookTarget(1.0F, 3):
                                    // walk toward the player until within 3.
                                    if let Some(pp) = player_pos {
                                        let dx = pp.x - pos.x;
                                        let dz = pp.z - pos.z;
                                        if dx * dx + dz * dz >= 9.0 {
                                            slot_vel = move_toward(
                                                pos,
                                                (pp.x, pp.y, pp.z),
                                                props.speed * 1.0,
                                            );
                                        }
                                    }
                                }
                                _ => {
                                    // DoNothing(30, 60).
                                }
                            }
                            slot_vel
                        };
                    }
                    // MC `Armadillo.customServerAiStep` (Armadillo.java:
                    // 129-148): `--scuteTime <= 0 && shouldDropLoot` → 1 roll
                    // of ARMADILLO_SHED (a scute) + ARMADILLO_SCUTE_DROP.
                    let alive = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| !h.is_dead())
                        .unwrap_or(false);
                    if alive && ai.armadillo_scute_time > 0 {
                        ai.armadillo_scute_time -= 1;
                        if ai.armadillo_scute_time <= 0 {
                            armadillo_scute_drops.push(*pos);
                            armadillo_sounds.push(entity);
                            ai.armadillo_scute_time =
                                6000 + self.level_random.next_int(6000);
                        }
                    }
                    vel
                } else if etype == metavox_entity::EntityType::Strider {
                    // MC `Strider.tick` + goal stack:
                    // PanicGoal(1.65) → GoToLavaGoal(1.0) → passive wander.
                    let in_lava = {
                        let sw = self.shared_world.read().unwrap();
                        let bx = pos.x.floor() as i32;
                        let by = pos.y.floor() as i32;
                        let bz = pos.z.floor() as i32;
                        sw.world.block_at(bx, by, bz).block_id
                            == metavox_worldgen::blocks::LAVA
                            || sw.world
                                .block_at(bx, by - 1, bz)
                                .block_id
                                == metavox_worldgen::blocks::LAVA
                    };
                    ai.strider_suffocating = !in_lava;
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    let mut vel = if hurt && player_alive {
                        // MC `PanicGoal(1.65)`.
                        Self::flee_avoidance(
                            pos,
                            &player_pos.unwrap(),
                            props.speed,
                            1.65,
                            1.65,
                        )
                    } else {
                        // MC `GoToLavaGoal(1.0)` when suffocating;
                        // `RandomStrollGoal(1.0, 60)` otherwise.
                        // Suffocating applies SUFFOCATING_MODIFIER -0.34×.
                        let speed = if ai.strider_suffocating {
                            props.speed * 0.66
                        } else {
                            props.speed
                        };
                        self.passive_goal_velocity(
                            entity, etype, &mut ai, pos, on_ground, speed,
                            player, player_pos, player_alive,
                            &animal_scan, &mut teleport_updates,
                        )
                    };
                    // MC `floatStrider`: in lava, bob up or settle on surface.
                    if in_lava {
                        let sw = self.shared_world.read().unwrap();
                        let above = sw.world.block_at(
                            pos.x.floor() as i32,
                            pos.y.floor() as i32 + 1,
                            pos.z.floor() as i32,
                        );
                        let submerged = above.block_id
                            == metavox_worldgen::blocks::LAVA;
                        drop(sw);
                        if submerged {
                            vel.y = vel.y * 0.5 + 0.05;
                        }
                    }
                    vel
                } else if etype == metavox_entity::EntityType::Bee {
                    // MC `Bee.customServerAiStep` + goal stack:
                    // BeeAttackGoal(1.4) → BeeWanderGoal → FloatGoal.
                    if ai.bee_has_stung {
                        // MC `timeSinceSting`: 1/5 chance of damage per tick
                        // after sting, death guaranteed at 1200.
                        ai.bee_sting_death_timer += 1;
                        if ai.bee_sting_death_timer % 5 == 0
                            && self.level_random
                                .next_int((1200 - ai.bee_sting_death_timer).max(1))
                                == 0
                        {
                            bee_sting_damage.push(entity);
                        }
                        if ai.bee_sting_death_timer >= 1200 {
                            bee_sting_damage.push(entity);
                        }
                    }
                    // MC `customServerAiStep` (Bee.java:379-387): no air
                    // supply — after 20 ticks underwater the bee takes 1.0
                    // drown damage every tick.
                    let in_water = {
                        let sw = self.shared_world.read().unwrap();
                        sw.world
                            .block_at(
                                pos.x.floor() as i32,
                                pos.y.floor() as i32,
                                pos.z.floor() as i32,
                            )
                            .block_id
                            .0
                            == metavox_worldgen::blocks::WATER.0
                    };
                    if in_water {
                        ai.bee_underwater_ticks += 1;
                        if ai.bee_underwater_ticks > 20 {
                            bee_drown_damage.push(entity);
                        }
                    } else {
                        ai.bee_underwater_ticks = 0;
                    }
                    let has_target = ai.target.is_some();
                    let vel = if has_target && !ai.bee_has_stung {
                        // MC `BeeAttackGoal` (MeleeAttackGoal, speed 1.4,
                        // longRange). Chase and sting when close.
                        let tpos = if ai.target == player {
                            player_pos
                        } else {
                            ai.target.and_then(|t| {
                                self.entity_world
                                    .world
                                    .get::<metavox_entity::Position>(t)
                                    .copied()
                            })
                        };
                        if let Some(tp) = tpos {
                            let dx = tp.x - pos.x;
                            let dy = tp.y - pos.y;
                            let dz = tp.z - pos.z;
                            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                            // MC `MeleeAttackGoal`: attack at range ~2.0.
                            if dist < 2.0 && ai.attack_cooldown <= 0 {
                                // MC `doHurtTarget` → sting: attack damage + poison.
                                if let Some(t) = ai.target {
                                    bee_sting_attacks.push((entity, t, props.attack_damage as f32));
                                }
                                ai.bee_has_stung = true;
                                ai.bee_sting_death_timer = 0;
                                ai.attack_cooldown = 20;
                                ai.target = None;
                                metavox_entity::Velocity::default()
                            } else {
                                // Fly toward target (bat_steer-style).
                                let speed = 0.14; // MC BeeAttackGoal speed 1.4
                                let cur = self
                                    .entity_world
                                    .world
                                    .get::<metavox_entity::Velocity>(entity)
                                    .copied()
                                    .unwrap_or_default();
                                let (vx, vy, vz) = if dist > 0.001 {
                                    metavox_entity::bat_steer(
                                        (cur.x, cur.y, cur.z),
                                        (dx * speed, dy * speed, dz * speed),
                                    )
                                } else {
                                    (cur.x, cur.y, cur.z)
                                };
                                metavox_entity::Velocity {
                                    x: vx,
                                    y: vy,
                                    z: vz,
                                }
                            }
                        } else {
                            metavox_entity::Velocity::default()
                        }
                    } else {
                        // MC `BeeWanderGoal`: hover wander (FlyingMoveControl
                        // style). Re-roll target every ~10 ticks (1/10 chance).
                        if ai.bee_wander_target.is_none()
                            || self.level_random.next_int(10) == 0
                        {
                            ai.bee_wander_target = Some([
                                pos.x.floor() as i32
                                    + self.level_random.next_int(8)
                                    - self.level_random.next_int(8),
                                pos.y.floor() as i32
                                    + self.level_random.next_int(6) - 2,
                                pos.z.floor() as i32
                                    + self.level_random.next_int(8)
                                    - self.level_random.next_int(8),
                            ]);
                        }
                        let t = ai.bee_wander_target.unwrap();
                        let dx = t[0] as f64 + 0.5 - pos.x;
                        let dy = t[1] as f64 + 0.1 - pos.y;
                        let dz = t[2] as f64 + 0.5 - pos.z;
                        let cur = self
                            .entity_world
                            .world
                            .get::<metavox_entity::Velocity>(entity)
                            .copied()
                            .unwrap_or_default();
                        // MC `FlyingMoveControl` w/ hoverInPlace=true: lower
                        // max turn, no gravity. Bee FlyingSpeed=0.6 uses
                        // bat_steer with a moderate rate.
                        let (vx, vy, vz) = metavox_entity::bat_steer(
                            (cur.x, cur.y, cur.z),
                            (dx * 0.5, dy * 0.6, dz * 0.5),
                        );
                        metavox_entity::Velocity {
                            x: vx,
                            y: vy,
                            z: vz,
                        }
                    };
                    // MC `Bee.hasNectar`: increment ticksWithoutNectar if no nectar.
                    if !ai.bee_has_nectar {
                        // Approximate pollination timer counting.
                    }
                    vel
                } else if etype == metavox_entity::EntityType::Endermite {
                    // MC `Endermite.limitedLifespan`: despawn after 2400 ticks
                    // (2 minutes). Lifetime counts up from spawn.
                    ai.endermite_lifetime += 1;
                    if ai.endermite_lifetime >= 2400 {
                        endermite_despawns.push(entity);
                    }
                    // Otherwise use generic hostile melee (handled below in _ =>).
                    // But we need to return a velocity here to avoid falling through.
                    let vel = if targeting_player {
                        let pp = player_pos.unwrap();
                        let dx = pp.x - pos.x;
                        let dz = pp.z - pos.z;
                        let dist = (dx * dx + dz * dz).sqrt();
                        move_toward(pos, (pp.x, pp.y, pp.z), props.speed)
                    } else {
                        metavox_entity::Velocity::default()
                    };
                    vel
                } else if etype == metavox_entity::EntityType::Silverfish {
                    // MC `Silverfish.WakeUpFriendsGoal.tick`: countdown from 20
                    // ticks after being hurt, then spawn an ally from a nearby
                    // infested block.
                    if ai.silverfish_call_help > 0 {
                        ai.silverfish_call_help -= 1;
                        if ai.silverfish_call_help == 0 {
                            silverfish_spawns.push(*pos);
                        }
                    }
                    let vel = if targeting_player {
                        let pp = player_pos.unwrap();
                        move_toward(pos, (pp.x, pp.y, pp.z), props.speed)
                    } else {
                        metavox_entity::Velocity::default()
                    };
                    vel
                } else if etype == metavox_entity::EntityType::Axolotl {
                    // Brain-driven (AxolotlAi): `tick_brains` already wrote
                    // the desired velocity (MoveToTargetSink chase/swim or
                    // the play-dead freeze); pass it through untouched.
                    if brain_driven {
                        self.entity_world
                            .world
                            .get::<metavox_entity::Velocity>(entity)
                            .copied()
                            .unwrap_or_default()
                    } else {
                        // MC `Axolotl.playDead`: freeze in place while dead,
                        // regenerate health; otherwise idle swim.
                        if ai.axolotl_playing_dead > 0 {
                            ai.axolotl_playing_dead -= 1;
                            if ai.axolotl_playing_dead % 50 == 0 {
                                axolotl_heals.push(entity);
                            }
                            metavox_entity::Velocity::default()
                        } else {
                            let vel = if targeting_player {
                                let pp = player_pos.unwrap();
                                move_toward(pos, (pp.x, pp.y, pp.z), props.speed)
                            } else {
                                metavox_entity::Velocity::default()
                            };
                            vel
                        }
                    }
                } else if matches!(
                    etype,
                    metavox_entity::EntityType::Squid
                        | metavox_entity::EntityType::GlowSquid
                ) {
                    // MC `SquidRandomMovementGoal` + `SquidFleeGoal` jet swim.
                    let in_water = {
                        let sw = self.shared_world.read().unwrap();
                        sw.world
                            .block_at(
                                pos.x.floor() as i32,
                                pos.y.floor() as i32,
                                pos.z.floor() as i32,
                            )
                            .block_id
                            .0
                            == metavox_worldgen::blocks::WATER.0
                    };
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    if hurt && in_water && player_alive {
                        // MC SquidFleeGoal.canUse also gates on the attacker
                        // being within 10 blocks (distanceToSqr < 100.0).
                        let dist_sq = match player_pos {
                            Some(pp) => {
                                let dx = pos.x - pp.x;
                                let dy = pos.y - pp.y;
                                let dz = pos.z - pp.z;
                                dx * dx + dy * dy + dz * dz
                            }
                            None => f64::MAX,
                        };
                        // MC SquidFleeGoal: jet away from the attacker (player
                        // proxy) at up to 3.0, scaling down past 5 blocks,
                        // stored /20 as a per-tick movementVector.
                        if dist_sq < 100.0 {
                            if let Some(pp) = player_pos {
                                let fx = pos.x - pp.x;
                                let fy = pos.y - pp.y;
                                let fz = pos.z - pp.z;
                                let len = (fx * fx + fy * fy + fz * fz).sqrt();
                                if len > 0.0 {
                                    let mut speed = 3.0f64;
                                    if len > 5.0 {
                                        speed -= (len - 5.0) / 5.0;
                                    }
                                    if speed > 0.0 {
                                        ai.squid_movement = [
                                            (fx / len * speed / 20.0) as f32,
                                            (fy / len * speed / 20.0) as f32,
                                            (fz / len * speed / 20.0) as f32,
                                        ];
                                    }
                                }
                            }
                            ai.squid_flee_ticks = 10;
                        }
                    } else if ai.squid_flee_ticks > 0 {
                        ai.squid_flee_ticks -= 1;
                    } else {
                        // MC re-rolls every 50 ticks, when out of water, or
                        // when the current vector is empty.
                        let empty = ai.squid_movement.iter().all(|v| v.abs() < 1e-4);
                        if self.level_random.next_int(50) == 0 || empty || !in_water {
                            let f =
                                self.level_random.next_float() as f64 * std::f64::consts::TAU;
                            ai.squid_movement = [
                                (f.cos() * 0.2) as f32,
                                (-0.1 + self.level_random.next_float() as f64 * 0.2) as f32,
                                (f.sin() * 0.2) as f32,
                            ];
                        }
                    }
                    if in_water {
                        // MC gates the jet on the tentacle animation phase;
                        // metavox applies it steadily (approximation).
                        metavox_entity::Velocity {
                            x: ai.squid_movement[0] as f64,
                            y: ai.squid_movement[1] as f64,
                            z: ai.squid_movement[2] as f64,
                        }
                    } else {
                        // Out of water: flop — gravity takes over in the
                        // movement pass.
                        metavox_entity::Velocity::default()
                    }
                } else if etype == metavox_entity::EntityType::Allay {
                    // MC `Allay.aiStep`: passive 1.0 heal every 10 ticks.
                    if ai.tick_count % 10 == 0 {
                        allay_heals.push(entity);
                    }
                    let mut state = self
                        .entity_world
                        .world
                        .get::<metavox_entity::AllayState>(entity)
                        .cloned()
                        .unwrap_or_default();
                    if state.duplication_cooldown > 0 {
                        state.duplication_cooldown -= 1;
                    }
                    if state.pickup_cooldown > 0 {
                        state.pickup_cooldown -= 1;
                    }
                    // The liked player (MC LIKED_PLAYER memory) must be alive
                    // and within 64 blocks for the give/stay-close behaviors.
                    let liked = state.liked_player.and_then(|lp| {
                        if Some(lp) != player || !player_alive {
                            return None;
                        }
                        let pp = player_pos?;
                        let dx = pp.x - pos.x;
                        let dy = pp.y - pos.y;
                        let dz = pp.z - pos.z;
                        (dx * dx + dy * dy + dz * dz <= 64.0 * 64.0).then_some(pp)
                    });
                    let vel = if state.dancing {
                        // MC `AllayDance`: hover while listening to the jukebox.
                        metavox_entity::Velocity::default()
                    } else if state.has_item_in_hand() && state.pickup_cooldown <= 0 {
                        // MC `GoToWantedItem` (priority 0): the allay flies to
                        // the nearest wanted item within 32 blocks (NearestItemSensor
                        // box 32×16×32, LOS required) at speed 1.75.
                        let wanted = item_scan.iter().find(|(_, id, ip)| {
                            *id == state.held.item
                                && state.held.count < state.held.max_stack_size()
                                && {
                                    let dx = ip.x - pos.x;
                                    let dy = ip.y - pos.y;
                                    let dz = ip.z - pos.z;
                                    dx * dx + dy * dy + dz * dz <= 32.0 * 32.0
                                }
                                && self.has_line_of_sight(
                                    mob_eye,
                                    [ip.x, ip.y + 0.25, ip.z],
                                )
                        });
                        if let Some((item_e, _, ip)) = wanted {
                            let dx = ip.x - pos.x;
                            let dy = ip.y - pos.y;
                            let dz = ip.z - pos.z;
                            if dx * dx + dy * dy + dz * dz <= 3.0 {
                                allay_pickups.push((entity, *item_e));
                                metavox_entity::Velocity::default()
                            } else {
                                let s = metavox_entity::vex_steer(
                                    (vel.x, vel.y, vel.z),
                                    (pos.x, pos.y, pos.z),
                                    (ip.x, ip.y, ip.z),
                                    0.175, // 1.75 × vex_steer 0.1 factor
                                );
                                metavox_entity::Velocity {
                                    x: s.0,
                                    y: s.1,
                                    z: s.2,
                                }
                            }
                        } else if let Some(pp) = liked {
                            // MC `GoAndGiveItemsToTarget` (priority 1): bring
                            // ONE item to the liked player at speed 2.25. The
                            // LIKED_PLAYER memory is NOT cleared after giving.
                            let dx = pp.x - pos.x;
                            let dy = pp.y + 1.0 - pos.y;
                            let dz = pp.z - pos.z;
                            if dx * dx + dy * dy + dz * dz <= 9.0 {
                                allay_gives.push((entity, state.held.split(1)));
                                state.pickup_cooldown = 60;
                                metavox_entity::Velocity::default()
                            } else {
                                let s = metavox_entity::vex_steer(
                                    (vel.x, vel.y, vel.z),
                                    (pos.x, pos.y, pos.z),
                                    (pp.x, pp.y, pp.z),
                                    0.225, // 2.25 × vex_steer 0.1 factor
                                );
                                metavox_entity::Velocity {
                                    x: s.0,
                                    y: s.1,
                                    z: s.2,
                                }
                            }
                        } else {
                            // MC `StayCloseToTarget` (priority 2): no wanted
                            // item in range, hover near the liked player.
                            metavox_entity::Velocity::default()
                        }
                    } else if let Some(pp) = liked {
                        // MC `GoAndGiveItemsToTarget`/`StayCloseToTarget` with
                        // an empty hand: still hover near the liked player.
                        let dx = pp.x - pos.x;
                        let dy = pp.y - pos.y;
                        let dz = pp.z - pos.z;
                        let dist_sq = dx * dx + dy * dy + dz * dz;
                        if dist_sq > 16.0 * 16.0 {
                            let s = metavox_entity::vex_steer(
                                (vel.x, vel.y, vel.z),
                                (pos.x, pos.y, pos.z),
                                (pp.x, pp.y, pp.z),
                                0.225,
                            );
                            metavox_entity::Velocity {
                                x: s.0,
                                y: s.1,
                                z: s.2,
                            }
                        } else {
                            metavox_entity::Velocity::default()
                        }
                    } else {
                        // MC `AllayStrollGoal` (RandomStrollGoal speed 1.0):
                        // wander to random blocks at 1.0 × vex factor 0.1.
                        if ai.allay_wander_target.is_none()
                            || self.level_random.next_int(10) == 0
                        {
                            ai.allay_wander_target = Some([
                                pos.x.floor() as i32
                                    + self.level_random.next_int(10),
                                pos.y.floor() as i32
                                    + self.level_random.next_int(7) - 3,
                                pos.z.floor() as i32
                                    + self.level_random.next_int(10),
                            ]);
                        }
                        let t = ai.allay_wander_target.unwrap();
                        let dx = t[0] as f64 + 0.5 - pos.x;
                        let dy = t[1] as f64 + 0.1 - pos.y;
                        let dz = t[2] as f64 + 0.5 - pos.z;
                        if dx * dx + dy * dy + dz * dz <= 0.25 {
                            ai.allay_wander_target = None;
                            metavox_entity::Velocity::default()
                        } else {
                            let s = metavox_entity::vex_steer(
                                (vel.x, vel.y, vel.z),
                                (pos.x, pos.y, pos.z),
                                (t[0] as f64 + 0.5, t[1] as f64 + 0.1, t[2] as f64 + 0.5),
                                0.1, // 1.0 × vex_steer 0.1 factor
                            );
                            metavox_entity::Velocity {
                                x: s.0,
                                y: s.1,
                                z: s.2,
                            }
                        }
                    };
                    allay_state_updates.push((entity, state));
                    vel
                } else if etype == metavox_entity::EntityType::Frog {
                    // MC `Frog` brain (`FrogAi.updateActivity`): TONGUE >
                    // LAY_SPAWN > LONG_JUMP > SWIM > IDLE. The long-jump
                    // behavior is skipped — `frog_prefer_jump_to` is
                    // lily_pad, which metavox does not register.
                    let hurt = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time > 0)
                        .unwrap_or(false);
                    let in_water = {
                        let sw = self.shared_world.read().unwrap();
                        sw.world
                            .block_at(
                                pos.x.floor() as i32,
                                pos.y.floor() as i32,
                                pos.z.floor() as i32,
                            )
                            .block_id
                            .0
                            == metavox_worldgen::blocks::WATER.0
                    };
                    if hurt {
                        // MC CORE `AnimalPanic(2.0)` — beats every activity;
                        // `ShootTongue.canStillUse` is false while panicking.
                        ai.frog_tongue_state = 0;
                        ai.frog_tongue_target = None;
                        match player_pos {
                            Some(pp) => Self::flee_avoidance(
                                pos,
                                &pp,
                                props.speed,
                                2.0,
                                2.0,
                            ),
                            None => self.passive_goal_velocity(
                                entity, etype, &mut ai, pos, on_ground,
                                props.speed, player, player_pos, player_alive,
                                &animal_scan, &mut teleport_updates,
                            ),
                        }
                    } else if ai.frog_tongue_state != 0 {
                        // Active `ShootTongue` state machine.
                        let mut tvel = metavox_entity::Velocity::default();
                        if let Some(t) = ai.frog_tongue_target {
                            let alive = self
                                .entity_world
                                .world
                                .get::<metavox_entity::Health>(t)
                                .map(|h| !h.is_dead())
                                .unwrap_or(false);
                            let tp = self
                                .entity_world
                                .world
                                .get::<metavox_entity::Position>(t)
                                .copied();
                            if alive && tp.is_some() {
                                let tp = tp.unwrap();
                                match ai.frog_tongue_state {
                                    1 => {
                                        // MOVE_TO_TARGET: walk at 2.0 speed
                                        // (WalkTarget speed 2.0), recalc the
                                        // walk target every 10 ticks.
                                        let dx = tp.x - pos.x;
                                        let dy = tp.y - pos.y;
                                        let dz = tp.z - pos.z;
                                        if dx * dx + dy * dy + dz * dz
                                            < 1.75 * 1.75
                                        {
                                            // CATCH start: tongue out, pull
                                            // the target toward the frog at
                                            // 0.75 speed.
                                            let len =
                                                (dx * dx + dy * dy + dz * dz)
                                                    .sqrt();
                                            frog_tongue_pulls.push((
                                                t,
                                                [
                                                    -dx / len * 0.75,
                                                    -dy / len * 0.75,
                                                    -dz / len * 0.75,
                                                ],
                                            ));
                                            ai.frog_tongue_timer = 0;
                                            ai.frog_tongue_state = 2;
                                        } else {
                                            ai.frog_tongue_path_timer -= 1;
                                            if ai.frog_tongue_path_timer <= 0 {
                                                ai.frog_tongue_path_timer = 10;
                                            }
                                            tvel = move_toward(
                                                pos,
                                                (tp.x, tp.y, tp.z),
                                                props.speed * 2.0,
                                            );
                                        }
                                    }
                                    2 => {
                                        // CATCH_ANIMATION: 6 ticks, then eat
                                        // (`Frog.doHurtTarget` 10.0 damage).
                                        ai.frog_tongue_timer += 1;
                                        if ai.frog_tongue_timer >= 6 {
                                            mob_attacks.push((entity, t, 10.0));
                                            ai.frog_tongue_state = 3;
                                        }
                                    }
                                    3 => {
                                        // EAT_ANIMATION: 10 ticks total, then
                                        // DONE — clear the behavior state.
                                        ai.frog_tongue_timer += 1;
                                        if ai.frog_tongue_timer >= 10 {
                                            ai.frog_tongue_state = 0;
                                            ai.frog_tongue_target = None;
                                        }
                                    }
                                    _ => {}
                                }
                            } else {
                                ai.frog_tongue_state = 0;
                                ai.frog_tongue_target = None;
                            }
                        } else {
                            ai.frog_tongue_state = 0;
                        }
                        tvel
                    } else {
                        // Idle: pick a new tongue target first (TONGUE beats
                        // LAY_SPAWN), else lay spawn when pregnant, else
                        // wander. `FrogAttackablesSensor` range 10.0, needs
                        // LOS; `Frog.canEat` = slime size 1 / any magma cube.
                        let mut best: Option<(metavox_entity::Entity, f64)> = None;
                        for (te, ttype, tpos, _) in &animal_scan {
                            if *te == entity {
                                continue;
                            }
                            let edible = match ttype {
                                metavox_entity::EntityType::Slime => self
                                    .entity_world
                                    .world
                                    .get::<metavox_entity::SlimeSize>(*te)
                                    .map(|s| s.0 == 1)
                                    .unwrap_or(false),
                                metavox_entity::EntityType::MagmaCube => true,
                                _ => false,
                            };
                            if !edible {
                                continue;
                            }
                            let dx = tpos.x - pos.x;
                            let dy = tpos.y - pos.y;
                            let dz = tpos.z - pos.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            if d2 > 100.0 {
                                continue;
                            }
                            let target_eye = [
                                tpos.x,
                                tpos.y + Self::eye_height(*ttype),
                                tpos.z,
                            ];
                            if !self.has_line_of_sight(mob_eye, target_eye) {
                                continue;
                            }
                            if best.map(|(_, bd)| d2 < bd).unwrap_or(true) {
                                best = Some((*te, d2));
                            }
                        }
                        if let Some((t, _)) = best {
                            // `ShootTongue.start`: tongue target + first
                            // walk-target recalc in 10 ticks.
                            ai.frog_tongue_target = Some(t);
                            ai.frog_tongue_state = 1;
                            ai.frog_tongue_path_timer = 10;
                            let tp = self
                                .entity_world
                                .world
                                .get::<metavox_entity::Position>(t)
                                .copied();
                            match tp {
                                Some(tp) => move_toward(
                                    pos,
                                    (tp.x, tp.y, tp.z),
                                    props.speed * 2.0,
                                ),
                                None => metavox_entity::Velocity::default(),
                            }
                        } else if ai.frog_pregnant {
                            // LAY_SPAWN activity:
                            // `TryLaySpawnOnWaterNearLand` — on the ground
                            // and out of water, scan the 4 horizontal
                            // neighbors of the block below; water with air
                            // above → place frogspawn on top of the water.
                            if on_ground && !in_water {
                                let below = [
                                    pos.x.floor() as i32,
                                    pos.y.floor() as i32 - 1,
                                    pos.z.floor() as i32,
                                ];
                                let mut laid = false;
                                {
                                    let sw = self.shared_world.read().unwrap();
                                    for (dx, dz) in
                                        [(1, 0), (-1, 0), (0, 1), (0, -1)]
                                    {
                                        let wpos =
                                            [below[0] + dx, below[1], below[2] + dz];
                                        let above =
                                            [wpos[0], wpos[1] + 1, wpos[2]];
                                        let water = sw
                                            .world
                                            .block_at(
                                                wpos[0], wpos[1], wpos[2],
                                            )
                                            .block_id
                                            .0
                                            == metavox_worldgen::blocks::WATER
                                                .0;
                                        let air = sw
                                            .world
                                            .block_at(
                                                above[0], above[1], above[2],
                                            )
                                            .is_air();
                                        if water && air {
                                            frogspawn_places.push(above);
                                            laid = true;
                                            break;
                                        }
                                    }
                                }
                                if laid {
                                    ai.frog_pregnant = false;
                                    metavox_entity::Velocity::default()
                                } else {
                                    self.passive_goal_velocity(
                                        entity, etype, &mut ai, pos, on_ground,
                                        props.speed, player, player_pos,
                                        player_alive, &animal_scan,
                                        &mut teleport_updates,
                                    )
                                }
                            } else {
                                self.passive_goal_velocity(
                                    entity, etype, &mut ai, pos, on_ground,
                                    props.speed, player, player_pos,
                                    player_alive, &animal_scan,
                                    &mut teleport_updates,
                                )
                            }
                        } else {
                            self.passive_goal_velocity(
                                entity, etype, &mut ai, pos, on_ground,
                                props.speed, player, player_pos, player_alive,
                                &animal_scan, &mut teleport_updates,
                            )
                        }
                    }
                } else if etype == metavox_entity::EntityType::Sniffer {
                    // ── Sniffer: brain activity machine (SnifferAi.java) ──
                    // Activities DIG > SNIFF > IDLE. The core `AnimalPanic`
                    // (2.0F) and IDLE `FollowTemptation` (1.25F) /
                    // `AnimalMakeLove` all start by calling
                    // `SnifferAi.resetSniffing` (erase DIGGING +
                    // SNIFFING_TARGET, transition IDLING), so those
                    // interrupts fall through to the shared passive-goal
                    // path (panic/tempt speed handled in `panic_speed` /
                    // `tempt_speed`).
                    let hurt_time = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Health>(entity)
                        .map(|h| h.hurt_time)
                        .unwrap_or(0);
                    let on_fire = self
                        .entity_world
                        .world
                        .get::<metavox_entity::OnFire>(entity)
                        .map(|f| f.0)
                        .unwrap_or(0);
                    let sniffer_panicking = hurt_time > 0 || on_fire > 0;
                    let sniffer_in_water = self.in_water_at(pos);
                    let sniffer_in_love = self
                        .entity_world
                        .world
                        .get::<metavox_entity::InLove>(entity)
                        .map(|l| l.0 > 0)
                        .unwrap_or(false);
                    let sniffer_baby = self
                        .entity_world
                        .world
                        .get::<metavox_entity::AgeState>(entity)
                        .map(|a| a.is_baby())
                        .unwrap_or(false);
                    let sniffer_leashed = self
                        .entity_world
                        .world
                        .get::<metavox_entity::Leash>(entity)
                        .map(|l| l.0.is_some())
                        .unwrap_or(false);
                    let sniffer_ridden = self
                        .entity_world
                        .world
                        .get::<metavox_entity::VehicleRef>(entity)
                        .map(|v| v.is_passenger())
                        .unwrap_or(false);
                    // MC `Sniffer.isTempted` — the FoodTemptations sensor sets
                    // IS_TEMPTED while a player holds SNIFFER_FOOD within
                    // TEMPT_RANGE (10 blocks).
                    let mut sniffer_tempted = false;
                    if player_alive {
                        if let (Some(p), Some(pp)) = (player, player_pos) {
                            let holding = self
                                .entity_world
                                .world
                                .get::<metavox_entity::PlayerInventory>(p)
                                .map(|inv| {
                                    Self::is_sniffer_food(&inv.selected_item().item)
                                })
                                .unwrap_or(false);
                            if holding {
                                let dx = pp.x - pos.x;
                                let dy = pp.y - pos.y;
                                let dz = pp.z - pos.z;
                                sniffer_tempted =
                                    dx * dx + dy * dy + dz * dz <= 100.0;
                            }
                        }
                    }
                    // MC `Sniffer.canSniff` — gates every sniff/dig behavior.
                    let sniffer_can_sniff = !sniffer_tempted
                        && !sniffer_panicking
                        && !sniffer_in_water
                        && !sniffer_in_love
                        && on_ground
                        && !sniffer_ridden
                        && !sniffer_leashed;
                    if sniffer_panicking || sniffer_tempted || sniffer_in_love {
                        // MC core `AnimalPanic` / IDLE `FollowTemptation` /
                        // `AnimalMakeLove` start → `SnifferAi.resetSniffing`:
                        // erase DIGGING + SNIFFING_TARGET, transition IDLING.
                        ai.sniffer_digging = false;
                        ai.sniffer_sniffing_target = None;
                        ai.sniffer_walk_target = None;
                        ai.sniffer_state = 0;
                        self.passive_goal_velocity(
                            entity, etype, &mut ai, pos, on_ground,
                            props.speed, player, player_pos, player_alive,
                            &animal_scan, &mut teleport_updates,
                        )
                    } else if !sniffer_can_sniff {
                        // Interrupted without a reset (falling / wet / leashed
                        // / ridden): the core MoveToTargetSink keeps steering
                        // toward an existing walk target; an arrival while
                        // unable to sniff just drops the digging prep.
                        if let Some(wt) = ai.sniffer_walk_target {
                            let speed =
                                if ai.sniffer_state == 4 { 1.25 } else { 1.0 };
                            let dx = pos.x - (wt[0] as f64 + 0.5);
                            let dz = pos.z - (wt[2] as f64 + 0.5);
                            if dx * dx + dz * dz <= 1.21 {
                                ai.sniffer_walk_target = None;
                                ai.sniffer_sniffing_target = None;
                                ai.sniffer_state = 0;
                            }
                            move_toward(
                                pos,
                                (
                                    wt[0] as f64 + 0.5,
                                    wt[1] as f64 + 0.5,
                                    wt[2] as f64 + 0.5,
                                ),
                                props.speed * speed,
                            )
                        } else {
                            metavox_entity::Velocity::default()
                        }
                    } else {
                        // ── Full machine: DIG > SNIFF > IDLE ──
                        if ai.sniffer_sniff_cooldown > 0 {
                            ai.sniffer_sniff_cooldown -= 1;
                        }
                        let tick = ai.tick_count;
                        let mut vel;
                        if ai.sniffer_digging {
                            // ── DIG activity ──
                            if ai.sniffer_sniff_cooldown > 0 {
                                // FinishedDigging(40): RISING → store explored
                                // pos + SNIFFER_HAPPY, erase SNIFFER_DIGGING.
                                if ai.sniffer_state != 6 {
                                    ai.sniffer_state = 6; // SNIFFER_DIGGING_STOP
                                    sniffer_state_sounds.push(entity);
                                    ai.sniffer_behavior_duration = 40;
                                }
                                if ai.sniffer_behavior_duration <= 0 {
                                    ai.sniffer_state = 0;
                                    ai.sniffer_digging = false;
                                    ai.sniffer_happy = true;
                                    let on_pos = [
                                        pos.x.floor() as i32,
                                        pos.y.floor() as i32,
                                        pos.z.floor() as i32,
                                    ];
                                    if !ai.sniffer_explored.contains(&on_pos) {
                                        ai.sniffer_explored.insert(0, on_pos);
                                        if ai.sniffer_explored.len() > 20 {
                                            ai.sniffer_explored.truncate(20);
                                        }
                                    }
                                } else {
                                    ai.sniffer_behavior_duration -= 1;
                                }
                                vel = metavox_entity::Velocity::default();
                            } else {
                                // Digging(160,180); canStillUse = canDig
                                // (`canDig(getHeadBlock().below())`).
                                let head_dig = {
                                    let h = self.sniffer_head_block(entity, pos);
                                    [h[0], h[1] - 1, h[2]]
                                };
                                if !self.sniffer_can_dig_block(
                                    head_dig,
                                    &ai.sniffer_explored,
                                ) {
                                    // stop early → resetSniffing (no cooldown).
                                    ai.sniffer_state = 0;
                                    ai.sniffer_digging = false;
                                    ai.sniffer_sniffing_target = None;
                                    ai.sniffer_walk_target = None;
                                    ai.sniffer_behavior_duration = -1;
                                    vel = metavox_entity::Velocity::default();
                                } else {
                                    if ai.sniffer_state != 5 {
                                        ai.sniffer_state = 5; // onDiggingStart
                                        ai.sniffer_behavior_duration = 160
                                            + self.level_random.next_int(21);
                                        ai.sniffer_drop_seed_at_tick =
                                            tick + 120;
                                    }
                                    if ai.sniffer_behavior_duration <= 0 {
                                        // timed out → SNIFF_COOLDOWN 9600
                                        // (FinishedDigging runs next).
                                        ai.sniffer_sniff_cooldown = 9600;
                                    } else {
                                        ai.sniffer_behavior_duration -= 1;
                                        // MC `Sniffer.tick` → `dropSeed` at
                                        // DATA_DROP_SEED_AT_TICK: 1 roll of
                                        // SNIFFER_DIGGING (uniform
                                        // torchflower_seeds / pitcher_pod) at
                                        // the head block + SNIFFER_DROP_SEED.
                                        if tick == ai.sniffer_drop_seed_at_tick {
                                            let head =
                                                self.sniffer_head_block(entity, pos);
                                            let gift =
                                                if self.level_random.next_bits(1) != 0 {
                                                    "minecraft:torchflower_seeds"
                                                } else {
                                                    "minecraft:pitcher_pod"
                                                };
                                            sniffer_seed_drops.push((
                                                metavox_entity::Position::new(
                                                    head[0] as f64,
                                                    head[1] as f64,
                                                    head[2] as f64,
                                                ),
                                                gift,
                                            ));
                                            sniffer_state_sounds.push(entity);
                                        }
                                    }
                                    vel = metavox_entity::Velocity::default();
                                }
                            }
                        } else if let Some(wt) = ai.sniffer_walk_target {
                            // ── SNIFF activity: Searching(600) — walk to the
                            // sniffing target at 1.25F (MoveToTargetSink
                            // speed); arrival (or the 600-tick cap) erases the
                            // targets and starts the dig.
                            if ai.sniffer_state != 4 {
                                ai.sniffer_state = 4;
                                ai.sniffer_behavior_duration = 600;
                            }
                            if ai.sniffer_behavior_duration <= 0 {
                                ai.sniffer_state = 0;
                            } else {
                                ai.sniffer_behavior_duration -= 1;
                            }
                            let dx = pos.x - (wt[0] as f64 + 0.5);
                            let dz = pos.z - (wt[2] as f64 + 0.5);
                            let arrived = dx * dx + dz * dz <= 1.21
                                || ai.sniffer_behavior_duration <= 0;
                            vel = move_toward(
                                pos,
                                (
                                    wt[0] as f64 + 0.5,
                                    wt[1] as f64 + 0.5,
                                    wt[2] as f64 + 0.5,
                                ),
                                props.speed * 1.25,
                            );
                            if arrived {
                                // Searching.stop: `canDig() && canSniff()` →
                                // SNIFFER_DIGGING; erase the targets.
                                let head_dig = {
                                    let h = self.sniffer_head_block(entity, pos);
                                    [h[0], h[1] - 1, h[2]]
                                };
                                if !sniffer_baby
                                    && self.sniffer_can_dig_block(
                                        head_dig,
                                        &ai.sniffer_explored,
                                    )
                                {
                                    ai.sniffer_digging = true;
                                }
                                ai.sniffer_walk_target = None;
                                ai.sniffer_sniffing_target = None;
                                ai.sniffer_state = 0;
                                ai.sniffer_behavior_duration = -1;
                            }
                        } else if ai.sniffer_happy {
                            // ── IDLE: FeelingHappy(40,100) — after a
                            // completed dig (SNIFFER_HAPPY memory).
                            if ai.sniffer_state != 1 {
                                ai.sniffer_state = 1; // SNIFFER_HAPPY
                                sniffer_state_sounds.push(entity);
                                ai.sniffer_behavior_duration = 40
                                    + self.level_random.next_int(61);
                            }
                            if ai.sniffer_behavior_duration <= 0 {
                                ai.sniffer_state = 0;
                                ai.sniffer_happy = false;
                            } else {
                                ai.sniffer_behavior_duration -= 1;
                            }
                            vel = metavox_entity::Velocity::default();
                        } else {
                            // ── IDLE: RunOne weighted behaviors ──
                            // (SnifferAi.java:104): SetWalkTargetFromLookTarget
                            // w2, Scenting w1, Sniffing w1, SetEntityLookTarget
                            // w1, RandomStroll w1, DoNothing w2.
                            if ai.sniffer_runone_choice < 0
                                || ai.sniffer_behavior_duration <= 0
                            {
                                let mut choice;
                                loop {
                                    let roll = self.level_random.next_int(8);
                                    choice = if roll < 2 {
                                        4
                                    } else if roll < 3 {
                                        0
                                    } else if roll < 4 {
                                        1
                                    } else if roll < 5 {
                                        2
                                    } else if roll < 6 {
                                        3
                                    } else {
                                        5
                                    };
                                    // MC RunOne only starts behaviors whose
                                    // conditions pass: Sniffing needs an
                                    // adult; SetWalkTargetFromLookTarget needs
                                    // a LOOK_TARGET (engine proxy: a player
                                    // within 6 blocks).
                                    if choice == 1 && sniffer_baby {
                                        continue;
                                    }
                                    if choice == 4 {
                                        let near = player_alive
                                            && player_pos
                                                .map(|pp| {
                                                    let dx = pp.x - pos.x;
                                                    let dz = pp.z - pos.z;
                                                    dx * dx + dz * dz <= 36.0
                                                })
                                                .unwrap_or(false);
                                        if !near {
                                            continue;
                                        }
                                    }
                                    break;
                                }
                                ai.sniffer_runone_choice = choice;
                                ai.sniffer_behavior_duration = match choice {
                                    0 => 40 + self.level_random.next_int(41),
                                    1 => 40 + self.level_random.next_int(41),
                                    5 => 5 + self.level_random.next_int(16),
                                    // MC OneShots run a single tick; the
                                    // engine folds the resulting core
                                    // MoveToTargetSink walk into a 60-tick slot.
                                    _ => 60,
                                };
                            }
                            if ai.sniffer_behavior_duration > 0 {
                                ai.sniffer_behavior_duration -= 1;
                            }
                            let choice = ai.sniffer_runone_choice;
                            vel = metavox_entity::Velocity::default();
                            match choice {
                                0 => {
                                    // Scenting(40,80): SCENTING state, stand.
                                    if ai.sniffer_state != 2 {
                                        ai.sniffer_state = 2; // SNIFFER_SCENTING
                                        sniffer_state_sounds.push(entity);
                                    }
                                    if ai.sniffer_behavior_duration <= 0 {
                                        ai.sniffer_state = 0;
                                    }
                                }
                                1 => {
                                    // Sniffing(40,80): SNIFFING state, stand;
                                    // timeout → `calculateDigPosition` (5
                                    // tries, LandRandomPos radius 10+2i) →
                                    // SNIFFER_SNIFFING_TARGET + WALK_TARGET
                                    // 1.25F → the SNIFF activity next tick.
                                    if ai.sniffer_state != 3 {
                                        ai.sniffer_state = 3; // SNIFFER_SNIFFING
                                        sniffer_state_sounds.push(entity);
                                    }
                                    if ai.sniffer_behavior_duration <= 0 {
                                        ai.sniffer_state = 0;
                                        let mut dig = None;
                                        for i in 0..5 {
                                            let t = calculate_wander_target(
                                                pos,
                                                10.0 + 2.0 * i as f64,
                                                ai.wander_seed
                                                    ^ (i as u64
                                                        * 0x9E37_79B9)
                                                    ^ (ai.tick_count as u64),
                                            );
                                            let below = [
                                                t.0.floor() as i32,
                                                t.1.floor() as i32 - 1,
                                                t.2.floor() as i32,
                                            ];
                                            if self.sniffer_can_dig_block(
                                                below,
                                                &ai.sniffer_explored,
                                            ) {
                                                dig = Some(below);
                                                break;
                                            }
                                        }
                                        if let Some(dp) = dig {
                                            ai.sniffer_sniffing_target = Some(dp);
                                            ai.sniffer_walk_target = Some(dp);
                                        }
                                    }
                                }
                                2 => {
                                    // SetEntityLookTarget — the shared idle
                                    // look code below faces the player.
                                }
                                3 => {
                                    // RandomStroll(1.0F): wander; re-roll the
                                    // target on arrival.
                                    let target = match ai.sniffer_stroll_target
                                    {
                                        Some(t) => t,
                                        None => {
                                            let t = calculate_wander_target(
                                                pos,
                                                10.0,
                                                ai.wander_seed
                                                    ^ (ai.tick_count as u64),
                                            );
                                            let bp = [
                                                t.0.floor() as i32,
                                                t.1.floor() as i32,
                                                t.2.floor() as i32,
                                            ];
                                            ai.sniffer_stroll_target = Some(bp);
                                            bp
                                        }
                                    };
                                    let dx =
                                        pos.x - (target[0] as f64 + 0.5);
                                    let dz =
                                        pos.z - (target[2] as f64 + 0.5);
                                    if dx * dx + dz * dz <= 1.21 {
                                        ai.sniffer_stroll_target = None;
                                    }
                                    if let Some(t) = ai.sniffer_stroll_target {
                                        vel = move_toward(
                                            pos,
                                            (
                                                t[0] as f64 + 0.5,
                                                t[1] as f64 + 0.5,
                                                t[2] as f64 + 0.5,
                                            ),
                                            props.speed,
                                        );
                                    }
                                    if ai.sniffer_behavior_duration <= 0 {
                                        ai.sniffer_stroll_target = None;
                                    }
                                }
                                4 => {
                                    // SetWalkTargetFromLookTarget(1.0F, 3):
                                    // walk toward the player at speed 1.0.
                                    if let Some(pp) = player_pos {
                                        vel = move_toward(
                                            pos,
                                            (pp.x, pp.y, pp.z),
                                            props.speed,
                                        );
                                    }
                                }
                                _ => {
                                    // DoNothing(5,20).
                                }
                            }
                        }
                        vel
                    }
                } else if let Some(t) = shade_target {
                    // MC FleeSunGoal: move to the shade spot at
                    // speedModifier 1.0 (base speed, no multiplier).
                    move_toward(pos, t, props.speed)
                } else {
                    self.passive_goal_velocity(
                        entity, etype, &mut ai, pos, on_ground, props.speed,
                        player, player_pos, player_alive, &animal_scan,
                        &mut teleport_updates,
                    )
                };
                // MC `Witch.aiStep`: while drinking, SPEED_MODIFIER_DRINKING
                // (−0.25 ADD_VALUE on the 0.25 base) zeroes MOVEMENT_SPEED, so
                // goal movement stops even without a player target.
                if etype == metavox_entity::EntityType::Witch && ai.witch_drinking {
                    vel = metavox_entity::Velocity::default();
                }
                // LookAtPlayerGoal: an idle mob turns to face a nearby player
                // (MC registers this on nearly every mob). body_rot is only
                // overwritten by movement while the mob is actually moving.
                if vel.x.abs() < 0.01 && vel.z.abs() < 0.01 {
                    // MC `LookControl.tick` — a stationary mob with an attack
                    // target faces it (a skeleton stops to shoot, a witch
                    // holds position). The turn is `Mth.rotateTowards` at
                    // `yMaxRotSpeed` = 10°/tick; the player-target case below
                    // keeps the existing idle `LookAtPlayerGoal` rate.
                    let target_yaw = if let Some(t) = ai.target {
                        self.entity_world
                            .world
                            .get::<metavox_entity::Position>(t)
                            .map(|tp| metavox_entity::yaw_towards(pos.x, pos.z, tp.x, tp.z))
                    } else {
                        None
                    };
                    if let Some(yaw) = target_yaw {
                        look_slow_updates.push((entity, yaw));
                        ai.random_look_time = 0;
                    } else if let Some(yaw) = Self::look_at_player_yaw(etype, pos, player_pos, player_alive)
                    {
                        look_updates.push((entity, yaw));
                        ai.random_look_time = 0;
                    } else if ai.random_look_time > 0 {
                        // RandomLookAroundGoal tick: keep facing the chosen
                        // direction until the look expires.
                        ai.random_look_time -= 1;
                        look_updates.push((entity, ai.random_look_yaw));
                    } else if self.level_random.next_int(40) == 0 {
                        // RandomLookAroundGoal start: random direction for
                        // 20-39 ticks (MC 20 + nextInt(20)).
                        let angle =
                            self.level_random.next_float() as f64 * std::f64::consts::TAU;
                        let (dx, dz) = (angle.cos(), angle.sin());
                        ai.random_look_yaw = ((-dx).atan2(dz) as f32).to_degrees();
                        ai.random_look_time = 20 + self.level_random.next_int(20);
                    }
                }
            }

            // ── Undead burning in daylight (MC Mob.aiStep → burnUndead) ──
            // `isSunBurnTick` is rolled EVERY tick: `f > 0.5` with
            // `nextFloat()*30 < (f-0.4)*2`, and not in water/rain (powder
            // snow unmodeled). `light_magic_value` already folds in sky
            // exposure (canSeeSky proxy), weather darkening and ambient
            // light. Success ignites for 8 s (see burn resolution below).
            if props.burns_in_sunlight && daytime {
                let f = self.light_magic_value(mob_eye);
                if f > 0.5
                    && !self.weather.raining
                    && !self.in_water_at(pos)
                    && self.level_random.next_float() * 30.0 < (f - 0.4) * 2.0
                {
                    burn_targets.push(entity);
                }
            }

            // MC: a ridden mob's motion is driven by the rider
            // (`travelRidden` → `SimState::steer_vehicle`); goal/wander AI does
            // not move it.
            if self
                .entity_world
                .world
                .get::<metavox_entity::Passengers>(entity)
                .map(|p| p.is_vehicle())
                .unwrap_or(false)
            {
                vel = metavox_entity::Velocity::default();
            }

            // ── Zombie door breaking (MC `BreakDoorGoal`, priority 1) ──
            // Registered by `Zombie.setCanBreakDoors`; `canUse` needs
            // MOB_GRIEFING + HARD (`DOOR_BREAKING_PREDICATE`) + a closed
            // wooden door on the path. Metavox has no pathfinding, so the
            // adjacent 3×3×2 block box is scanned (path-node proxy).
            // `canContinueToUse`: the door must stay a closed wooden door
            // within 2.0 (block-center distance); `tick` counts to
            // `getDoorBreakTime()` (240) then removes the block. Iron doors
            // are skipped (`isWoodenDoor` = hand-openable); MOB_GRIEFING is
            // unmodeled. Drowned and ZombifiedPiglin are excluded:
            // `Drowned.addBehaviourGoals` / `ZombifiedPiglin.addBehaviourGoals`
            // override the zombie goal set without calling super, so neither
            // ever registers BreakDoorGoal (the inherited `finalizeSpawn`
            // still rolls `zombie_can_break_doors` — it is simply unused).
            if hard
                && ai.zombie_can_break_doors
                && matches!(
                    etype,
                    metavox_entity::EntityType::Zombie
                        | metavox_entity::EntityType::ZombieVillager
                )
            {
                let fx = pos.x.floor() as i32;
                let fy = pos.y.floor() as i32;
                let fz = pos.z.floor() as i32;
                let sw = self.shared_world.read().unwrap();
                let still = ai.zombie_door_pos.is_some_and(|d| {
                    let dx = d[0] as f64 + 0.5 - pos.x;
                    let dy = d[1] as f64 + 0.5 - pos.y;
                    let dz = d[2] as f64 + 0.5 - pos.z;
                    dx * dx + dy * dy + dz * dz <= 4.0
                        && Self::is_closed_wooden_door(
                            &self.block_registry,
                            &sw,
                            d,
                        )
                });
                if !still {
                    ai.zombie_door_pos = Self::find_closed_wooden_door(
                        &self.block_registry,
                        &sw,
                        fx,
                        fy,
                        fz,
                    );
                    ai.zombie_door_break_time = 0;
                }
                if let Some(d) = ai.zombie_door_pos {
                    ai.zombie_door_break_time += 1;
                    if ai.zombie_door_break_time >= 240 {
                        door_breaks.push(d);
                        ai.zombie_door_pos = None;
                        ai.zombie_door_break_time = 0;
                    }
                }
            }

            // ── PathNavigation steering (MC `PathNavigation` subclasses) ──
            // The goal branches above produce horizontal `move_toward`
            // velocity. `navigation_step` applies the per-navigation-type
            // steering registered by `Mob.createNavigation`: ground auto-jump
            // + drop avoidance, flying/water 3D steering, wall climbing (see
            // `NavigationType`). The destination is the attack target, else
            // the first goal's target position.
            let nav_dest = if ai.target == player {
                player_pos.map(|pp| (pp.x, pp.y, pp.z))
            } else if let Some(t) = ai.target {
                self.entity_world
                    .world
                    .get::<metavox_entity::Position>(t)
                    .map(|tp| (tp.x, tp.y, tp.z))
            } else {
                ai.active_goals.iter().find_map(|g| g.target_pos)
            };
            self.navigation_step(
                &mut ai,
                pos,
                &mut vel,
                on_ground,
                self.in_water_at(pos),
                nav_dest,
            );

            ai_updates.push((entity, ai));
            vel_updates.push((entity, vel));
        }

        // MC `TurtleLayEggGoal.breed` → `setInLoveTime(600)`.
        for e in lay_love {
            self.entity_world.world.insert(e, metavox_entity::InLove(600));
        }

        // MC `Sniffer.dropSeed`: 1 roll of SNIFFER_DIGGING at the head block.
        for (pos, item) in sniffer_seed_drops {
            self.entity_world.world.spawn((
                pos,
                metavox_entity::Velocity::default(),
                metavox_entity::EntityType::Item,
                metavox_entity::ItemEntity {
                    block_id: 0,
                    item: Some(metavox_core::item::ItemId::new(item)),
                    age_ticks: 0.0,
                    bob_offset: 0.0,
                    count: 1,
                },
            ));
        }
        // SNIFFER_HAPPY / SCENTING / SNIFFING / DIGGING_STOP / DROP_SEED —
        // all map to the Ambient slot.
        for entity in sniffer_state_sounds {
            let pos = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(entity)
                .copied()
                .map(|p| [p.x, p.y, p.z])
                .unwrap_or([0.0, 0.0, 0.0]);
            self.pending_entity_sounds.push(super::EntitySoundEvent {
                entity_type: metavox_entity::EntityType::Sniffer,
                pos,
                kind: super::EntitySoundKind::Ambient,
            });
        }
        // CAMEL_SIT / CAMEL_STAND / CAMEL_DASH_READY — all map to the
        // Ambient slot.
        for entity in camel_sounds {
            let pos = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(entity)
                .copied()
                .map(|p| [p.x, p.y, p.z])
                .unwrap_or([0.0, 0.0, 0.0]);
            self.pending_entity_sounds.push(super::EntitySoundEvent {
                entity_type: metavox_entity::EntityType::Camel,
                pos,
                kind: super::EntitySoundKind::Ambient,
            });
        }

        // MC `Armadillo.customServerAiStep` ARMADILLO_SHED gift drop: 1 roll
        // of the shed loot table (a scute).
        for pos in armadillo_scute_drops {
            self.entity_world.world.spawn((
                pos,
                metavox_entity::Velocity::default(),
                metavox_entity::EntityType::Item,
                metavox_entity::ItemEntity {
                    block_id: 0,
                    item: Some(metavox_core::item::ItemId::new(
                        "minecraft:armadillo_scute",
                    )),
                    age_ticks: 0.0,
                    bob_offset: 0.0,
                    count: 1,
                },
            ));
        }
        // ARMADILLO_ROLL / LAND / PEEK / UNROLL_START / UNROLL_FINISH /
        // SCUTE_DROP — all map to the Ambient slot.
        for entity in armadillo_sounds {
            let pos = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(entity)
                .copied()
                .map(|p| [p.x, p.y, p.z])
                .unwrap_or([0.0, 0.0, 0.0]);
            self.pending_entity_sounds.push(super::EntitySoundEvent {
                entity_type: metavox_entity::EntityType::Armadillo,
                pos,
                kind: super::EntitySoundKind::Ambient,
            });
        }
        // MC `Armadillo.rollUp` `resetLove` (clears in-love so a scared
        // armadillo cannot breed).
        for entity in armadillo_love_resets {
            self.entity_world.world.insert(entity, metavox_entity::InLove(0));
        }

        // MC `Creaking.tick` — `setHealth(0)` for a heart that no longer
        // protects its creaking (the normal death pipeline then plays out:
        // death sound, drops, 20-tick animation, despawn).
        for entity in creaking_heartless {
            if let Some(h) = self.entity_world.world.get_mut::<metavox_entity::Health>(entity) {
                h.current = 0.0;
            }
        }
        // CREAKING_ACTIVATE / CREAKING_DEACTIVATE / CREAKING_FREEZE /
        // CREAKING_UNFREEZE — all map to the 12-event Ambient slot.
        for entity in creaking_ai_sounds {
            let pos = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(entity)
                .copied()
                .map(|p| [p.x, p.y, p.z])
                .unwrap_or([0.0, 0.0, 0.0]);
            self.pending_entity_sounds.push(super::EntitySoundEvent {
                entity_type: metavox_entity::EntityType::Creaking,
                pos,
                kind: super::EntitySoundKind::Ambient,
            });
        }

        // Deferred Enderman teleports (needs `&mut level_random`, which the
        // MobAi query iterator above would not allow).
        for (e, toward) in enderman_teleports {
            let Some(pos) = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(e)
                .copied()
            else {
                continue;
            };
            let dest = match toward {
                None => self.random_enderman_teleport(&pos),
                Some(t) => self.enderman_teleport_towards(&pos, &t),
            };
            if let Some(p) = dest {
                self.entity_world.world.insert(e, p);
                if toward.is_some() {
                    // MC resets teleportTime only when the teleport succeeds.
                    if let Some((_, ai)) = ai_updates.iter_mut().find(|(ent, _)| *ent == e) {
                        ai.teleport_time = 0;
                    }
                }
            }
        }

        for (entity, ai) in ai_updates {
            self.entity_world.world.insert(entity, ai);
        }
        for (entity, vel) in vel_updates {
            self.entity_world.world.insert(entity, vel);
        }
        for (entity, swell) in swell_updates {
            self.entity_world
                .world
                .insert(entity, metavox_entity::CreeperSwell { swell });
        }
        for (entity, angry) in enderman_angry_updates {
            self.entity_world
                .world
                .insert(entity, metavox_entity::PersistentAnger(angry));
        }
        // MC `Witch.aiStep` drink completion: `potionContents.forEachEffect(
        // this::addEffect, 1.0)` — the potion's full-strength effects (merge
        // through `ActiveEffects.add`, mirroring `LivingEntity.addEffect`).
        for (e, kind) in witch_drink_applies {
            let mut fx = self
                .entity_world
                .world
                .get::<metavox_entity::ActiveEffects>(e)
                .cloned()
                .unwrap_or_default();
            for inst in kind.effects() {
                fx.add(inst);
            }
            self.entity_world.world.insert(e, fx);
        }
        // Angry-speed +0.05 writes (adult zombified piglins).
        for (entity, props) in props_updates {
            self.entity_world.world.insert(entity, props);
        }
        // MC `ZombifiedPiglin.alertOthers` receivers (applied after the
        // per-mob ai_updates so the spread target is the freshest state).
        for (entity, target, angry) in piglin_alert_writes {
            if let Some(ai) = self.entity_world.world.get_mut::<metavox_entity::MobAi>(entity) {
                ai.target = target;
            }
            self.entity_world
                .world
                .insert(entity, metavox_entity::PersistentAnger(angry));
        }

        // MC `PolarBearHurtByTargetGoal.alertOthers`: a hurt cub angers nearby
        // adult bears (alert box = follow range 20 horizontal / 10 vertical),
        // which then retaliate at the player.
        if !polar_bear_alerts.is_empty() {
            let bears: Vec<(metavox_entity::Entity, metavox_entity::Position)> = self
                .entity_world
                .world
                .query2::<metavox_entity::EntityType, metavox_entity::Position>()
                .filter(|(_, (et, _))| **et == metavox_entity::EntityType::PolarBear)
                .map(|(e, (_, p))| (e, *p))
                .collect();
            for (e, epos) in bears {
                let baby = self
                    .entity_world
                    .world
                    .get::<metavox_entity::AgeState>(e)
                    .map(|a| a.is_baby())
                    .unwrap_or(false);
                if baby {
                    continue;
                }
                let already = self
                    .entity_world
                    .world
                    .get::<metavox_entity::PersistentAnger>(e)
                    .map(|a| a.0)
                    .unwrap_or(0);
                if already > 0 {
                    continue;
                }
                for cp in &polar_bear_alerts {
                    let dx = epos.x - cp[0];
                    let dy = epos.y - cp[1];
                    let dz = epos.z - cp[2];
                    if dx * dx + dz * dz <= 400.0 && dy.abs() <= 10.0 {
                        let anger = 400 + self.level_random.next_int(381);
                        self.entity_world
                            .world
                            .insert(e, metavox_entity::PersistentAnger(anger));
                        break;
                    }
                }
            }
        }

        // Melee hits on the player (difficulty-scaled inside damage_player).
        if let Some(p) = player {
            for (attacker, dmg) in player_attacks {
                let src = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Position>(attacker)
                    .map(|pos| (pos.x, pos.z));
                self.damage_player(p, dmg, metavox_entity::DamageSource::Mob { attacker }, src);
            }
        }

        // Melee hits between mobs (MC MeleeAttackGoal on non-player targets).
        for (attacker, target, dmg) in mob_attacks {
            let src = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(attacker)
                .map(|pos| (pos.x, pos.z));
            self.damage_mob(
                target,
                dmg,
                metavox_entity::DamageSource::Mob { attacker },
                src,
            );
        }

        // MC `ShootTongue` CATCH_ANIMATION pull: the target's velocity toward
        // the frog at 0.75 speed (`setDeltaMovement`).
        for (target, v) in frog_tongue_pulls {
            self.entity_world.world.insert(
                target,
                metavox_entity::Velocity {
                    x: v[0],
                    y: v[1],
                    z: v[2],
                },
            );
        }

        // MC `TryLaySpawnOnWaterNearLand` + `FrogspawnBlock.onPlace`: place
        // the frogspawn above water and schedule the hatch
        // (`getFrogspawnHatchDelay` = nextInt(3600, 12000)).
        for p in frogspawn_places {
            let mut sw = self.shared_world.write().unwrap();
            sw.set_block(
                p[0],
                p[1],
                p[2],
                metavox_core::block::BlockState::new(
                    metavox_worldgen::blocks::FROGSPAWN,
                    0,
                ),
            );
            drop(sw);
            let delay = (3600 + self.level_random.next_int(8400)) as u32;
            self.tick_scheduler.schedule(
                p,
                metavox_worldgen::blocks::FROGSPAWN,
                delay,
                metavox_core::tick::TickPriority::Normal,
                self.game_time,
            );
        }

        // MC `Goat.dropHorn` (Goat.java:346-352): spawn the goat horn item
        // at the goat with velocity `randomBetween(-0.2,0.2)` x/z and
        // `randomBetween(0.3,0.7)` y.
        for gp in goat_horn_drops {
            let rnd = &mut self.level_random;
            self.entity_world.world.spawn((
                gp,
                metavox_entity::Velocity {
                    x: -0.2 + rnd.next_float() as f64 * 0.4,
                    y: 0.3 + rnd.next_float() as f64 * 0.4,
                    z: -0.2 + rnd.next_float() as f64 * 0.4,
                },
                metavox_entity::EntityType::Item,
                metavox_entity::ItemEntity {
                    block_id: 0,
                    item: Some(metavox_core::item::ItemId::new("minecraft:goat_horn")),
                    age_ticks: 0.0,
                    bob_offset: 0.0,
                    count: 1,
                },
            ));
        }

        // MC `RamTarget` ram knockback (along the charge direction).
        for (victim, strength, dx, dz) in goat_knockbacks {
            let og = self
                .entity_world
                .world
                .get::<metavox_entity::OnGround>(victim)
                .map(|o| o.0)
                .unwrap_or(false);
            metavox_entity::knockback(
                &mut self.entity_world.world,
                victim,
                strength,
                dx,
                dz,
                0.0,
                og,
            );
        }

        // Skeleton arrows.
        for (from, dirv, owner) in arrow_spawns {
            self.entity_world.world.spawn((
                metavox_entity::Position::new(from[0], from[1], from[2]),
                metavox_entity::Velocity::new(dirv[0], dirv[1], dirv[2]),
                metavox_entity::EntityType::Arrow,
                metavox_entity::Arrow {
                    owner: Some(owner),
                    life: 200,
                    bullet_homing: None,
                },
            ));
        }

        // Snow Golem snowballs (MC `RangedAttackGoal.performRangedAttack` →
        // `throwSnowball`); they fly like arrows but deal no damage except
        // 3 to Blazes (MC `Snowball.onHitEntity`).
        for (from, dirv, owner) in snowball_spawns {
            self.entity_world.world.spawn((
                metavox_entity::Position::new(from[0], from[1], from[2]),
                metavox_entity::Velocity::new(dirv[0], dirv[1], dirv[2]),
                metavox_entity::EntityType::Snowball,
                metavox_entity::Arrow {
                    owner: Some(owner),
                    life: 200,
                    bullet_homing: None,
                },
            ));
        }

        // Breeze wind charges (MC `BreezeShoot` → BreezeWindCharge projectile).
        for (from, dirv, owner) in wind_charge_spawns {
            self.entity_world.world.spawn((
                metavox_entity::Position::new(from[0], from[1], from[2]),
                metavox_entity::Velocity::new(dirv[0], dirv[1], dirv[2]),
                metavox_entity::EntityType::BreezeWindCharge,
                metavox_entity::Arrow {
                    owner: Some(owner),
                    life: 200,
                    bullet_homing: None,
                },
            ));
        }

        // Witch splash potions (MC `Witch.performRangedAttack` →
        // `ThrownSplashPotion`); they fly like arrows; the splash effects
        // (`onHitAsPotion`) resolve in `tick_arrows`, keyed on the
        // `ThrownPotion` component.
        for (from, dirv, owner, kind) in witch_potion_spawns {
            self.entity_world.world.spawn((
                metavox_entity::Position::new(from[0], from[1], from[2]),
                metavox_entity::Velocity::new(dirv[0], dirv[1], dirv[2]),
                metavox_entity::EntityType::SplashPotion,
                metavox_entity::ThrownPotion {
                    kind,
                    potion_id: None,
                },
                metavox_entity::Arrow {
                    owner: Some(owner),
                    life: 200,
                    bullet_homing: None,
                },
            ));
        }

        // Ghast fireballs (MC `GhastShootFireballGoal` → `LargeFireball`);
        // they accelerate along their heading (no gravity) and explode on
        // impact. Long lifetime: MC fireballs live until they hit something.
        for (from, dirv, owner) in fireball_spawns {
            self.entity_world.world.spawn((
                metavox_entity::Position::new(from[0], from[1], from[2]),
                metavox_entity::Velocity::new(dirv[0], dirv[1], dirv[2]),
                metavox_entity::EntityType::Fireball,
                metavox_entity::Arrow {
                    owner: Some(owner),
                    life: 600,
                    bullet_homing: None,
                },
            ));
        }

        // Blaze small fireballs (MC `BlazeAttackGoal` → `SmallFireball`);
        // same accelerating flight, but they ignite their target and set
        // fires on block impact instead of exploding.
        for (from, dirv, owner) in small_fireball_spawns {
            self.entity_world.world.spawn((
                metavox_entity::Position::new(from[0], from[1], from[2]),
                metavox_entity::Velocity::new(dirv[0], dirv[1], dirv[2]),
                metavox_entity::EntityType::SmallFireball,
                metavox_entity::Arrow {
                    owner: Some(owner),
                    life: 600,
                    bullet_homing: None,
                },
            ));
        }

        // Shulker bullets (MC `ShulkerAttackGoal` → `ShulkerBullet`): homing
        // projectiles tracked by `SimState::tick_shulker_bullets`. The
        // constructor picks the initial axis direction via
        // `selectNextMoveDirection`; deltaMovement starts at 0 and lerps in.
        for (from, owner, target, axis) in shulker_bullet_spawns {
            let mut sb = metavox_entity::ShulkerBullet {
                owner: Some(owner),
                target: Some(target),
                move_direction: None,
                flight_steps: 0,
                target_delta: [0.0; 3],
            };
            self.shulker_select_next_direction(&mut sb, axis, &metavox_entity::Position::new(
                from[0], from[1], from[2],
            ));
            self.entity_world.world.spawn((
                metavox_entity::Position::new(from[0], from[1], from[2]),
                metavox_entity::Velocity::new(0.0, 0.0, 0.0),
                metavox_entity::EntityType::ShulkerBullet,
                sb,
            ));
        }

        // Drowned tridents (MC `Drowned.performRangedAttack` → `ThrownTrident`);
        // they fly like arrows and deal 8.0 arrow damage on hit (MC
        // `TridentItem.DAMAGE`). Life 200: a thrown trident returns to the
        // thrower, unmodeled — despawn is the engine's stand-in.
        for (from, dirv, owner) in trident_spawns {
            self.entity_world.world.spawn((
                metavox_entity::Position::new(from[0], from[1], from[2]),
                metavox_entity::Velocity::new(dirv[0], dirv[1], dirv[2]),
                metavox_entity::EntityType::Trident,
                metavox_entity::Arrow {
                    owner: Some(owner),
                    life: 200,
                    bullet_homing: None,
                },
            ));
        }

        // Creeper explosions (also kill the creeper). MC `Creeper.
        // explodeCreeper`: radius = power * (powered ? 2 : 1); a charged
        // creeper (struck by lightning) explodes at double power (6.0).
        for (creeper, center) in creeper_explodes {
            let powered = self
                .entity_world
                .world
                .get::<metavox_entity::CreeperPowered>(creeper)
                .map(|p| p.0)
                .unwrap_or(false);
            let power = if powered { 6.0 } else { 3.0 };
            self.explode(center, power, false, Some(creeper), self.gamerules.mob_griefing); // creeper — no fire
            if let Some(h) = self.entity_world.world.get_mut::<metavox_entity::Health>(creeper) {
                h.current = 0.0;
            }
            self.entity_world
                .world
                .insert(creeper, metavox_entity::MarkedForRemoval);
        }

        // Daylight burning: MC `burnUndead` → `igniteForSeconds(8.0F)` sets
        // remainingFireTicks to 160. The OnFire pass then applies the actual
        // fire damage (1 per 20 ticks) and extinguish/clear rules.
        for e in burn_targets {
            if let Some(f) = self.entity_world.world.get_mut::<metavox_entity::OnFire>(e) {
                f.0 = f.0.max(160);
            }
        }

        // MC `Zombie.doHurtTarget` — ignite the victim (extend any existing
        // fire, mirroring the daylight-burn handler above).
        for (e, ticks) in zombie_ignites {
            if let Some(f) = self.entity_world.world.get_mut::<metavox_entity::OnFire>(e) {
                f.0 = f.0.max(ticks);
            }
        }

        // MC `BreakDoorGoal.tick` → `Level.removeBlock` + `DoorBlock.
        // updateShape` (removing one half breaks the paired half) + the
        // block-break sound. No item drops: MC `removeBlock` does not drop.
        for d in door_breaks {
            let mut sw = self.shared_world.write().unwrap();
            for (ox, oy, oz) in [(0, 0, 0), (0, 1, 0), (0, -1, 0)] {
                let x = d[0] + ox;
                let y = d[1] + oy;
                let z = d[2] + oz;
                let st = sw.world.block_at(x, y, z);
                if st.block_id.0 == metavox_core::redstone::OAK_DOOR.0
                    || st.block_id.0 == metavox_core::redstone::IRON_DOOR.0
                {
                    sw.set_block(x, y, z, metavox_core::block::BlockState::AIR);
                    self.net_block_changes.push(([x, y, z], 0));
                }
            }
            self.pending_sounds.push((
                metavox_audio::SoundEvent::BlockBreak,
                [d[0] as f64 + 0.5, d[1] as f64 + 0.5, d[2] as f64 + 0.5],
                0.5,
                1.0,
            ));
        }

        // MC `Ravager.aiStep` — horizontalCollision leaf break: remove leaves
        // in the hitbox (inflate(0.2)) when mobGriefing. MC passes
        // `destroyBlock(pos, true, this)` (drops leaves per the leaf loot
        // table); the engine has no leaf loot table, so like the creeper
        // explosion path this drops nothing (documented approximation).
        for p in ravager_leaf_destroy {
            let mut sw = self.shared_world.write().unwrap();
            sw.set_block(p[0], p[1], p[2], metavox_core::block::BlockState::AIR);
            self.net_block_changes.push((p, 0));
        }

        // MC `Ravager.blockedByItem` (shield fully blocks the melee hit):
        // 50% → stunned for STUN_DURATION=40 + `Entity.push(Entity)`
        // separation (both entities pushed apart, scale ≤ 0.05);
        // 50% → strongKnockback (velocity *addition*, not the reduced
        // `knockback` helper): push(ravager, (d0/d2*4, 0.2, d1/d2*4)).
        for (ravager, player) in ravager_blocked {
            use rand::Rng;
            let (ex, ez) = {
                let p = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Position>(ravager)
                    .map(|p| (p.x, p.z))
                    .unwrap_or((0.0, 0.0));
                p
            };
            let (px, pz) = {
                let p = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Position>(player)
                    .map(|p| (p.x, p.z))
                    .unwrap_or((0.0, 0.0));
                p
            };
            if self.rng.gen_bool(0.5) {
                let mut ai = self
                    .entity_world
                    .world
                    .get::<metavox_entity::MobAi>(ravager)
                    .cloned()
                    .unwrap_or_default();
                ai.ravager_stunned_tick = 40;
                self.entity_world.world.insert(ravager, ai);
                // MC `Entity.push(Entity)`: `livingentity.push(this)` where
                // livingentity = player, this = ravager. d0/d1 point from
                // the player toward the ravager; each side gets pushed apart.
                let d0 = ex - px;
                let d1 = ez - pz;
                let mut d2 = d0.abs().max(d1.abs());
                if d2 >= 0.01 {
                    d2 = d2.sqrt();
                    let mut d0n = d0 / d2;
                    let mut d1n = d1 / d2;
                    let mut d3 = 1.0 / d2;
                    if d3 > 1.0 {
                        d3 = 1.0;
                    }
                    d0n *= d3 * 0.05;
                    d1n *= d3 * 0.05;
                    if let Some(vel) =
                        self.entity_world.world.get_mut::<metavox_entity::Velocity>(player)
                    {
                        vel.x -= d0n;
                        vel.z -= d1n;
                    }
                    if let Some(vel) =
                        self.entity_world.world.get_mut::<metavox_entity::Velocity>(ravager)
                    {
                        vel.x += d0n;
                        vel.z += d1n;
                    }
                }
            } else {
                // MC `strongKnockback(livingentity)`: this = ravager,
                // entity = player. d0/d1 point from the ravager toward the
                // player; `entity.push(d0/d2*4.0, 0.2, d1/d2*4.0)` — plain
                // velocity *addition* on the PLAYER (NOT the reduced
                // `knockback` helper), with d2 = max(d0²+d1², 0.001) — no sqrt.
                let d0 = px - ex;
                let d1 = pz - ez;
                let d2 = (d0 * d0 + d1 * d1).max(0.001);
                if let Some(vel) =
                    self.entity_world.world.get_mut::<metavox_entity::Velocity>(player)
                {
                    vel.x += d0 / d2 * 4.0;
                    vel.y += 0.2;
                    vel.z += d1 / d2 * 4.0;
                }
            }
        }

        // MC `Ravager.roar`: hurt all living non-ravager mobs within
        // bbox.inflate(4.0) (width 1.95, height 2.2); non-AbstractIllager
        // (Evoker/Illusioner/Pillager/Vindicator — Witch and Villagers are
        // NOT AbstractIllager) take 6.0 damage; non-Player mobs also get
        // strongKnockback (velocity addition, d2 = max(d0²+d1², 0.001)).
        for (ravager, pos) in ravager_roars {
            for (e, _, epos, _) in &animal_scan {
                if *e == ravager {
                    continue;
                }
                let alive = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Health>(*e)
                    .map(|h| h.current > 0.0)
                    .unwrap_or(true);
                if !alive {
                    continue;
                }
                let etype = self
                    .entity_world
                    .world
                    .get::<metavox_entity::EntityType>(*e)
                    .copied();
                let is_illager = matches!(
                    etype,
                    Some(metavox_entity::EntityType::Evoker)
                        | Some(metavox_entity::EntityType::Illusioner)
                        | Some(metavox_entity::EntityType::Pillager)
                        | Some(metavox_entity::EntityType::Vindicator)
                );
                // bbox.inflate(4.0): x/z ±(0.975+4), y from -4 to 2.2+4.
                if (epos.x - pos.x).abs() > 4.975 || (epos.z - pos.z).abs() > 4.975 {
                    continue;
                }
                if epos.y < pos.y - 4.0 || epos.y > pos.y + 6.2 {
                    continue;
                }
                if !is_illager {
                    if self.entity_world.world.get::<metavox_entity::Player>(*e).is_some() {
                        self.damage_player(
                            *e,
                            6.0,
                            metavox_entity::DamageSource::Mob { attacker: ravager },
                            Some((pos.x, pos.z)),
                        );
                    } else {
                        self.damage_mob(
                            *e,
                            6.0,
                            metavox_entity::DamageSource::Mob { attacker: ravager },
                            Some((pos.x, pos.z)),
                        );
                    }
                }
                if self.entity_world.world.get::<metavox_entity::Player>(*e).is_none() {
                    // strongKnockback(livingentity) — push the VICTIM away
                    // from the ravager; d2 = max(d0²+d1², 0.001), no sqrt.
                    let d0 = epos.x - pos.x;
                    let d1 = epos.z - pos.z;
                    let d2 = (d0 * d0 + d1 * d1).max(0.001);
                    if let Some(vel) =
                        self.entity_world.world.get_mut::<metavox_entity::Velocity>(*e)
                    {
                        vel.x += d0 / d2 * 4.0;
                        vel.y += 0.2;
                        vel.z += d1 / d2 * 4.0;
                    }
                }
            }
        }

        // MC `Ravager.doHurtTarget` → `LivingEntity.doHurtTarget` calls
        // `victim.knockback(ATTACK_KNOCKBACK * 0.5F, ...)` — the 0.5F halving
        // is MC's own; the engine helper takes the post-halving value, so
        // 1.5 * 0.5 = 0.75.
        for (ravager, victim) in ravager_melee_knockbacks {
            let og = self
                .entity_world
                .world
                .get::<metavox_entity::OnGround>(victim)
                .map(|o| o.0)
                .unwrap_or(false);
            let (ex, ez) = {
                let p = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Position>(ravager)
                    .map(|p| (p.x, p.z))
                    .unwrap_or((0.0, 0.0));
                p
            };
            let (vx, vz) = {
                let p = self
                    .entity_world
                    .world
                    .get::<metavox_entity::Position>(victim)
                    .map(|p| (p.x, p.z))
                    .unwrap_or((0.0, 0.0));
                p
            };
            metavox_entity::knockback(
                &mut self.entity_world.world,
                victim,
                0.75,
                vx - ex,
                vz - ez,
                0.0,
                og,
            );
        }

        // FollowOwnerGoal teleports (mob too far from its owner).
        for (e, new_pos) in teleport_updates {
            self.entity_world.world.insert(e, new_pos);
        }

        // MC `Shulker.tick` `findNewAttachment` failure → `teleportSomewhere`
        // (position + attach face + peek/target reset).
        for (e, pos) in shulker_teleports {
            self.shulker_teleport_entity(e, &pos);
        }

        // LookAtPlayerGoal idle orientation (gradual head/body turn).
        for (e, yaw) in look_updates {
            if let Some(anim) = self.entity_world.world.get_mut::<metavox_entity::WalkAnim>(e) {
                anim.body_rot = lerp_angle_deg(anim.body_rot, yaw, 0.3);
            }
        }

        // MC `LookControl.tick` — face the attack target at 10°/tick
        // (`LookControl.yMaxRotSpeed`; `Mth.rotateTowards`), so a stationary
        // shooter slowly tracks its victim. The body-yaw-only approximation
        // means this also turns the body (MC turns the head; the body follows
        // at 0.1°/tick via `BodyRotationControl`).
        for (e, yaw) in look_slow_updates {
            if let Some(anim) = self.entity_world.world.get_mut::<metavox_entity::WalkAnim>(e) {
                anim.body_rot = metavox_entity::rotate_towards(anim.body_rot, yaw, 10.0);
            }
        }

        // MC `Parrot.hurtServer` → `setOrderedToSit(false)`.
        for e in parrot_unsit {
            if let Some(t) = self.entity_world.world.get_mut::<metavox_entity::Tamed>(e) {
                t.sitting = false;
            }
        }
        // MC `Dolphin.HurtByTargetGoal.setAlertOthers`: each alert broadcast
        // angers dolphins within follow_range (16) of the hurt dolphin.
        let mut angered: Vec<metavox_entity::Entity> = Vec::new();
        for alert in &dolphin_alerts {
            for (e, (epos, _)) in self
                .entity_world
                .world
                .query2::<metavox_entity::Position, metavox_entity::Health>()
            {
                let etype = self
                    .entity_world
                    .world
                    .get::<metavox_entity::EntityType>(e)
                    .copied();
                if etype != Some(metavox_entity::EntityType::Dolphin) {
                    continue;
                }
                let dx = epos.x - alert[0];
                let dy = epos.y - alert[1];
                let dz = epos.z - alert[2];
                if dx * dx + dz * dz < 256.0 && dy.abs() < 4.0 {
                    angered.push(e);
                }
            }
        }
        for e in angered {
            if let Some(ai) = self.entity_world.world.get_mut::<metavox_entity::MobAi>(e) {
                ai.target = player;
            }
        }
        // MC `DolphinSwimWithPlayerGoal`: give DolphinsGrace(100, 0) to nearby players.
        for p in dolphin_grace_players {
            let mut fx = self
                .entity_world
                .world
                .get::<metavox_entity::ActiveEffects>(p)
                .cloned()
                .unwrap_or_default();
            use metavox_entity::EffectType;
            if let Some(et) = EffectType::from_id("minecraft:dolphins_grace") {
                fx.add(metavox_entity::EffectInstance::new(et, 100, 0));
            }
            self.entity_world.world.insert(p, fx);
        }
        // MC dry-out damage: 1.0 health damage when moistness reaches 0.
        for e in dolphin_dry {
            self.hurt_env(e, 1.0, metavox_entity::DamageSource::DryOut, false);
        }
        // MC `LlamaHurtByTargetGoal.canContinueToUse`: clear target after
        // one revenge spit (didSpit → setDidSpit(false) → drop target).
        for e in llama_did_spit_clear {
            if let Some(ai) = self.entity_world.world.get_mut::<metavox_entity::MobAi>(e) {
                ai.target = None;
                ai.llama_did_spit = false;
            }
        }
        // MC `Llama.spit` → spawn LlamaSpit projectiles.
        for (pos, vel, owner) in llama_spits {
            self.spawn_llama_spit(pos, vel, owner);
        }
        // MC `HoglinBase.throwTarget` (HoglinBase.java:40-58): the victim is
        // tossed — d2 = atkKnockback (1.0) − target kbr; horizontal push
        // `d2 * (nextFloat * 0.5 + 0.2)` rotated by a random ±10° around the
        // hoglin→target direction, vertical push `d2 * nextFloat * 0.5`
        // (a 0..0.5-blocks/tick toss with a 0.2..0.7 horizontal fling).
        for (attacker, target) in hoglin_knockbacks {
            let apos = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(attacker)
                .copied();
            let tpos = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(target)
                .copied();
            if let (Some(apos), Some(tpos)) = (apos, tpos) {
                let dx = tpos.x - apos.x;
                let dz = tpos.z - apos.z;
                let len = (dx * dx + dz * dz).sqrt().max(1e-5);
                let d2 = 1.0; // atkKnockback 1.0 − target kbr (player = 0)
                let d5 = d2 * (self.level_random.next_float() * 0.5 + 0.2) as f64;
                // MC `yRot`: `nextInt(21) - 10` degrees around the heading.
                let rot = ((self.level_random.next_int(21) as f64) - 10.0)
                    * std::f64::consts::PI
                    / 180.0;
                let ux = dx / len;
                let uz = dz / len;
                let (rx, rz) = (ux * rot.cos() - uz * rot.sin(), ux * rot.sin() + uz * rot.cos());
                let d6 = d2 * self.level_random.next_float() as f64 * 0.5;
                if let Some(v) =
                    self.entity_world.world.get_mut::<metavox_entity::Velocity>(target)
                {
                    v.x += rx * d5;
                    v.y += d6;
                    v.z += rz * d5;
                }
            }
        }
        // MC `DragonStrafePlayerPhase` → `DragonFireball` projectiles (the
        // dragon-breath AreaEffectCloud spawns on impact in tick_arrows).
        for (from, dirv, owner) in dragon_fireball_spawns {
            self.entity_world.world.spawn((
                metavox_entity::Position::new(from[0], from[1], from[2]),
                metavox_entity::Velocity::new(dirv[0], dirv[1], dirv[2]),
                metavox_entity::EntityType::DragonFireball,
                metavox_entity::Arrow {
                    owner: Some(owner),
                    life: 600,
                    bullet_homing: None,
                },
            ));
        }
        // MC `WitherBoss.performRangedAttack` → `WitherSkull` projectiles
        // (8.0 `witherSkull` damage + Wither II + power-1 explosion on hit —
        // resolved in tick_arrows).
        for (from, dirv, owner) in wither_skull_spawns {
            self.entity_world.world.spawn((
                metavox_entity::Position::new(from[0], from[1], from[2]),
                metavox_entity::Velocity::new(dirv[0], dirv[1], dirv[2]),
                metavox_entity::EntityType::WitherSkull,
                metavox_entity::Arrow {
                    owner: Some(owner),
                    life: 600,
                    bullet_homing: None,
                },
            ));
        }
        // MC `SonicBoom.tick` (SonicBoom.java:59-80): 10.0 `sonicBoom`
        // damage (bypasses armor) + push 2.5/0.5 along the beam.
        for (warden, target) in sonic_boom_hits {
            let wpos = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(warden)
                .copied();
            let tpos = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(target)
                .copied();
            if let (Some(wpos), Some(tpos)) = (wpos, tpos) {
                let dx = tpos.x - wpos.x;
                let dy = tpos.y + 1.0 - wpos.y;
                let dz = tpos.z - wpos.z;
                let len = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-5);
                let (ux, uy, uz) = (dx / len, dy / len, dz / len);
                let src = Some((wpos.x, wpos.z));
                if self
                    .entity_world
                    .world
                    .get::<metavox_entity::Player>(target)
                    .is_some()
                {
                    self.damage_player(
                        target,
                        10.0,
                        metavox_entity::DamageSource::Magic { attacker: Some(warden) },
                        src,
                    );
                } else {
                    self.damage_mob(
                        target,
                        10.0,
                        metavox_entity::DamageSource::Magic { attacker: Some(warden) },
                        src,
                    );
                }
                if let Some(v) =
                    self.entity_world.world.get_mut::<metavox_entity::Velocity>(target)
                {
                    v.x += ux * 2.5;
                    v.y += uy * 0.5;
                    v.z += uz * 2.5;
                }
            }
        }
        // MC `Warden.applyDarknessAround` — DARKNESS(260) to the player.
        for p in warden_darkness_players {
            if let Some(fx) = self.entity_world.world.get_mut::<metavox_entity::ActiveEffects>(p) {
                fx.add(metavox_entity::EffectInstance::new(
                    metavox_entity::EffectType::Darkness,
                    260,
                    0,
                ));
            }
        }
        // MC `DragonSittingFlamingPhase` — dragon-breath AreaEffectCloud
        // (radius 5, 200 ticks, INSTANT_DAMAGE).
        for (center, owner) in dragon_breath_spawns {
            self.entity_world.world.spawn((
                metavox_entity::Position::new(center[0], center[1], center[2]),
                metavox_entity::EntityType::AreaEffectCloud,
                metavox_entity::AreaEffectCloud::dragon_breath(Some(owner)),
            ));
        }
        // MC `WitherBoss.customServerAiStep` — power-7 spawn explosion when
        // the 220-tick invulnerability ends (`Level.ExplosionInteraction.MOB`
        // → mobGriefing-gated).
        for (wither, center) in wither_explosions {
            self.explode(center, 7.0, false, Some(wither), self.gamerules.mob_griefing);
        }
        // MC `WitherBoss` passive regeneration (`tickCount % 20 == 0 → 1.0`).
        for wither in wither_heal {
            if let Some(h) = self.entity_world.world.get_mut::<metavox_entity::Health>(wither) {
                h.heal(1.0);
            }
        }
        // MC `WitherBoss.canDestroy` — destroy non-air blocks in the wither's
        // box (j = floor(bbWidth/2 + 1) = 1, i1 = floor(bbHeight) = 3), every
        // 20 ticks after being hurt, or while dashing. Bedrock is skipped
        // (MC `#wither_immune` proxy).
        if self.gamerules.mob_griefing {
            for center in wither_block_destroys {
                let sw = self.shared_world.read().unwrap();
                let mut positions: Vec<[i32; 3]> = Vec::new();
                for bx in center[0] - 1..=center[0] + 1 {
                    for by in center[1]..=center[1] + 3 {
                        for bz in center[2] - 1..=center[2] + 1 {
                            let id = sw.world.block_at(bx, by, bz).block_id.0;
                            if id != metavox_worldgen::blocks::AIR.0
                                && id != metavox_worldgen::blocks::BEDROCK.0
                            {
                                positions.push([bx, by, bz]);
                            }
                        }
                    }
                }
                drop(sw);
                for p in positions {
                    let mut sw = self.shared_world.write().unwrap();
                    sw.set_block(p[0], p[1], p[2], metavox_core::block::BlockState::new(
                        metavox_core::block::BlockId(metavox_worldgen::blocks::AIR.0),
                        0,
                    ));
                    drop(sw);
                    self.pending_remesh.push(p);
                }
            }
        }
        // MC Hoglin overworld → Zoglin conversion (300 ticks) with Nausea.
        for e in hoglin_conversions {
            // MC `finishConversion`: convert to Zoglin + Nausea(200, 0).
            self.entity_world.world.insert(e, metavox_entity::MarkedForRemoval);
            let p = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(e)
                .copied()
                .unwrap_or(metavox_entity::Position::new(0.0, 0.0, 0.0));
            let v = self
                .entity_world
                .world
                .get::<metavox_entity::Velocity>(e)
                .copied()
                .unwrap_or_default();
            let is_baby = self
                .entity_world
                .world
                .get::<metavox_entity::AgeState>(e)
                .map(|a| a.is_baby())
                .unwrap_or(false);
            let new_e = self.entity_world.world.spawn((
                metavox_entity::EntityType::Zoglin,
                p,
                v,
                metavox_entity::MobProperties {
                    speed: 0.300_000_011_920_928_96,
                    max_health: 40.0,
                    attack_damage: if is_baby { 0.5 } else { 6.0 },
                    attack_range: 1.5,
                    is_hostile: true,
                    is_passive: false,
                    can_swim: true,
                    burns_in_sunlight: false,
                    despawn_distance: 128.0,
                    armor: 0.0,
                    follow_range: 16.0,
                },
                metavox_entity::Health::new(40.0),
            ));
            // Transfer age
            if is_baby {
                let mut age = metavox_entity::AgeState {
                    age: -24000,
                    forced_age: 0,
                    forced_age_timer: 0,
                };
                self.entity_world.world.insert(new_e, age);
            }
            // MC `zoglin.addEffect(new MobEffectInstance(MobEffects.NAUSEA, 200, 0))`.
            let mut fx = metavox_entity::ActiveEffects::default();
            use metavox_entity::EffectType;
            if let Some(et) = EffectType::from_id("minecraft:nausea") {
                fx.add(metavox_entity::EffectInstance::new(et, 200, 0));
            }
            self.entity_world.world.insert(new_e, fx);
        }
        // MC `Piglin.finishConversion` → ZombifiedPiglin (300 overworld ticks)
        // with Nausea(200, 0), mirroring the hoglin conversion above.
        for e in piglin_conversions {
            self.entity_world.world.insert(e, metavox_entity::MarkedForRemoval);
            let p = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(e)
                .copied()
                .unwrap_or(metavox_entity::Position::new(0.0, 0.0, 0.0));
            let v = self
                .entity_world
                .world
                .get::<metavox_entity::Velocity>(e)
                .copied()
                .unwrap_or_default();
            let is_baby = self
                .entity_world
                .world
                .get::<metavox_entity::AgeState>(e)
                .map(|a| a.is_baby())
                .unwrap_or(false);
            let props = Self::mob_props_for(metavox_entity::EntityType::ZombifiedPiglin)
                .unwrap_or(metavox_entity::MobProperties {
                    speed: 0.25,
                    max_health: 20.0,
                    attack_damage: 5.0,
                    attack_range: 1.5,
                    is_hostile: true,
                    is_passive: false,
                    can_swim: true,
                    burns_in_sunlight: false,
                    despawn_distance: 128.0,
                    armor: 0.0,
                    follow_range: 16.0,
                });
            let max_health = props.max_health;
            let new_e = self.entity_world.world.spawn((
                metavox_entity::EntityType::ZombifiedPiglin,
                p,
                v,
                props,
                metavox_entity::Health::new(max_health),
            ));
            if is_baby {
                let mut age = metavox_entity::AgeState {
                    age: -24000,
                    forced_age: 0,
                    forced_age_timer: 0,
                };
                self.entity_world.world.insert(new_e, age);
            }
            let mut fx = metavox_entity::ActiveEffects::default();
            use metavox_entity::EffectType;
            if let Some(et) = EffectType::from_id("minecraft:nausea") {
                fx.add(metavox_entity::EffectInstance::new(et, 200, 0));
            }
            self.entity_world.world.insert(new_e, fx);
        }
        // MC `Zombie.doUnderWaterConversion` → `convertToZombieType(DROWNED)`
        // (Zombie.java:238-250): `convertTo` copies position/rotation/
        // velocity, the baby flag and canBreakDoors (ConversionType.SINGLE
        // .convertCommon), then `handleAttributes(specialMultiplier)` — no
        // finalizeSpawn, so no baby/door-break/equipment rolls (mode Convert).
        // Level event 1040 and the DROWNED_SHOOT sound are unmodeled.
        for e in zombie_drown_conversions {
            let p = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(e)
                .copied()
                .unwrap_or(metavox_entity::Position::new(0.0, 0.0, 0.0));
            let v = self
                .entity_world
                .world
                .get::<metavox_entity::Velocity>(e)
                .copied()
                .unwrap_or_default();
            let is_baby = self
                .entity_world
                .world
                .get::<metavox_entity::AgeState>(e)
                .map(|a| a.is_baby())
                .unwrap_or(false);
            let can_break = self
                .entity_world
                .world
                .get::<metavox_entity::MobAi>(e)
                .map(|a| a.zombie_can_break_doors)
                .unwrap_or(false);
            let on_fire = self
                .entity_world
                .world
                .get::<metavox_entity::OnFire>(e)
                .copied();
            let yaw = self
                .entity_world
                .world
                .get::<metavox_entity::WalkAnim>(e)
                .map(|a| a.body_rot)
                .unwrap_or(0.0);
            self.entity_world.world.insert(e, metavox_entity::MarkedForRemoval);
            if let Some(d) = self.spawn_mob(
                metavox_entity::EntityType::Drowned,
                p,
                yaw,
                super::ZombieSpawnMode::Convert,
            ) {
                if is_baby {
                    let mut age = metavox_entity::AgeState::default();
                    age.set_baby(true);
                    self.entity_world.world.insert(d, age);
                    if let Some(props) = self
                        .entity_world
                        .world
                        .get_mut::<metavox_entity::MobProperties>(d)
                    {
                        props.speed *= 1.5;
                    }
                }
                if can_break {
                    if let Some(ai) = self
                        .entity_world
                        .world
                        .get_mut::<metavox_entity::MobAi>(d)
                    {
                        ai.zombie_can_break_doors = true;
                    }
                }
                if let Some(f) = on_fire {
                    self.entity_world.world.insert(d, f);
                }
            }
        }
        // MC `PiglinAi.admireGoldItem`: drop the bartered item at the player
        // (`PiglinBarter` loot table, thrown from the player position + y 1).
        for pp in piglin_barters {
            let id = {
                // Weighted roll over piglin_bartering.json (total weight 170).
                let roll = self.level_random.next_int(170);
                let mut acc = 0;
                let mut chosen = "minecraft:gravel";
                for (name, weight) in [
                    ("minecraft:potion", 10),
                    ("minecraft:iron_nugget", 10),
                    ("minecraft:ender_pearl", 10),
                    ("minecraft:string", 20),
                    ("minecraft:spectral_arrow", 40),
                    ("minecraft:gravel", 40),
                    ("minecraft:leather", 40),
                ] {
                    acc += weight;
                    if roll < acc {
                        chosen = name;
                        break;
                    }
                }
                chosen.to_string()
            };
            let count = match id.as_str() {
                "minecraft:iron_nugget" => 10 + self.level_random.next_int(27),
                "minecraft:ender_pearl" => 2 + self.level_random.next_int(3),
                "minecraft:string" => 3 + self.level_random.next_int(7),
                "minecraft:spectral_arrow" => 6 + self.level_random.next_int(7),
                "minecraft:gravel" => 8 + self.level_random.next_int(9),
                "minecraft:leather" => 2 + self.level_random.next_int(3),
                _ => 1,
            };
            self.entity_world.world.spawn((
                metavox_entity::Position {
                    x: pp.x,
                    y: pp.y + 1.0,
                    z: pp.z,
                },
                metavox_entity::Velocity {
                    x: (self.level_random.next_float() - 0.5) as f64 * 0.1,
                    y: 0.2,
                    z: (self.level_random.next_float() - 0.5) as f64 * 0.1,
                },
                metavox_entity::EntityType::Item,
                metavox_entity::ItemEntity {
                    block_id: 0,
                    item: Some(metavox_core::item::ItemId::new(&id)),
                    age_ticks: 0.0,
                    bob_offset: 0.0,
                    count: count.min(255) as u8,
                },
            ));
        }
        // MC `Allay.aiStep`: passive 1.0 heal every 10 ticks.
        for e in allay_heals {
            if let Some(mut h) = self.entity_world.world.get_mut::<metavox_entity::Health>(e) {
                h.heal(1.0);
            }
        }
        // MC `HappyGhast.continuousHeal` — 1.0 heal.
        for e in happy_ghast_heals {
            if let Some(mut h) = self.entity_world.world.get_mut::<metavox_entity::Health>(e) {
                h.heal(1.0);
            }
        }
        // MC `Allay` state write-back (held item, cooldowns, liked player).
        for (entity, state) in allay_state_updates {
            self.entity_world.world.insert(entity, state);
        }
        // MC `GoAndGiveItemsToTarget.throwItem`: spawn the held item at the
        // liked player + (0,1,0) with a small upward velocity — the player
        // picks it up via the normal item pickup.
        for (_allay, stack) in allay_gives {
            if let Some(pp) = player_pos {
                let jitter = |r: &mut metavox_entity::JavaRandomLcg| {
                    (r.next_float() - 0.5) as f64 * 2.0 * 0.0075
                };
                self.entity_world.world.spawn((
                    metavox_entity::Position {
                        x: pp.x,
                        y: pp.y + 1.0,
                        z: pp.z,
                    },
                    metavox_entity::Velocity {
                        x: 0.04 + jitter(&mut self.level_random),
                        y: 0.06 + jitter(&mut self.level_random),
                        z: 0.04 + jitter(&mut self.level_random),
                    },
                    metavox_entity::EntityType::Item,
                    metavox_entity::ItemEntity {
                        block_id: 0,
                        item: Some(stack.item.clone()),
                        age_ticks: 0.0,
                        bob_offset: 0.0,
                        count: stack.count.min(255) as u8,
                    },
                ));
            }
        }
        // MC `Allay.pickUpItem`: merge the item entity's stack into the
        // allay's single-slot inventory; the remainder stays on the ground.
        for (allay, item_e) in allay_pickups {
            let Some(mut state) = self
                .entity_world
                .world
                .get::<metavox_entity::AllayState>(allay)
                .cloned()
            else {
                continue;
            };
            let Some(it) = self
                .entity_world
                .world
                .get::<metavox_entity::ItemEntity>(item_e)
                .cloned()
            else {
                continue;
            };
            let Some(id) = it.item else { continue };
            let stack = metavox_core::item::ItemStack::new(id, it.count as i32);
            let remainder = state.held.merge(&stack);
            self.entity_world.world.insert(allay, state);
            if remainder.is_empty() {
                self.entity_world
                    .world
                    .insert(item_e, metavox_entity::MarkedForRemoval);
            } else if let Some(mut it) = self
                .entity_world
                .world
                .get_mut::<metavox_entity::ItemEntity>(item_e)
            {
                it.count = remainder.count.min(255) as u8;
            }
        }
        // MC `Illusioner.MirrorSpellGoal` → INVISIBILITY(1200, 0) on itself.
        for e in illusioner_effects {
            let mut fx = self
                .entity_world
                .world
                .get::<metavox_entity::ActiveEffects>(e)
                .cloned()
                .unwrap_or_default();
            use metavox_entity::EffectType;
            if let Some(et) = EffectType::from_id("minecraft:invisibility") {
                fx.add(metavox_entity::EffectInstance::new(et, 1200, 0));
            }
            self.entity_world.world.insert(e, fx);
        }
        // MC `Illusioner.BlindnessSpellGoal` → BLINDNESS(400, 0) on the player.
        for p in blindness_players {
            let mut fx = self
                .entity_world
                .world
                .get::<metavox_entity::ActiveEffects>(p)
                .cloned()
                .unwrap_or_default();
            use metavox_entity::EffectType;
            if let Some(et) = EffectType::from_id("minecraft:blindness") {
                fx.add(metavox_entity::EffectInstance::new(et, 400, 0));
            }
            self.entity_world.world.insert(p, fx);
        }
        // MC `AbstractHorse.aiStep` 1/900 passive regen — heal 1.0 HP.
        for e in horse_heals {
            if let Some(mut h) = self.entity_world.world.get_mut::<metavox_entity::Health>(e) {
                h.heal(1.0);
            }
        }
        // MC `Bee` PersistentAnger updates.
        for (entity, anger) in bee_angry_updates {
            if anger.0 > 0 {
                self.entity_world.world.insert(entity, anger);
            } else {
                self.entity_world
                    .world
                    .remove::<metavox_entity::PersistentAnger>(entity);
            }
        }
        // MC `Bee.timeSinceSting` death damage — apply full health as damage.
        for entity in bee_sting_damage {
            if let Some(mut h) =
                self.entity_world.world.get_mut::<metavox_entity::Health>(entity)
            {
                h.hurt(h.current);
            }
        }
        // MC `Bee.customServerAiStep` drown — 1.0 drown damage through the
        // normal hurt pipeline (no player involved; `Drown` has no attacker).
        for entity in bee_drown_damage {
            let src = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(entity)
                .map(|p| (p.x, p.z));
            self.damage_mob(entity, 1.0, metavox_entity::DamageSource::Drown, src);
        }
        // MC `Bee.doHurtTarget` (Bee.java:234-264): sting = ATTACK_DAMAGE via
        // `damageSources().sting(this)` through the normal hurt pipeline,
        // then difficulty-scaled poison (10s normal / 18s hard; spiders are
        // immune via `canBeAffected`), `setHasStung`, stop being angry, and
        // the BEE_STING sound.
        for (bee, target, damage) in bee_sting_attacks {
            let src = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(bee)
                .map(|p| (p.x, p.z));
            if Some(target) == player {
                if let Some(p) = player {
                    self.damage_player(
                        p,
                        damage,
                        metavox_entity::DamageSource::Mob { attacker: bee },
                        src,
                    );
                }
            } else {
                self.damage_mob(
                    target,
                    damage,
                    metavox_entity::DamageSource::Mob { attacker: bee },
                    src,
                );
            }
            let difficulty = self.combat_difficulty();
            if !matches!(
                difficulty,
                metavox_entity::Difficulty::Peaceful | metavox_entity::Difficulty::Easy
            ) {
                let dur = if difficulty == metavox_entity::Difficulty::Hard {
                    360
                } else {
                    200
                };
                let spider_immune = matches!(
                    self.entity_world
                        .world
                        .get::<metavox_entity::EntityType>(target)
                        .copied(),
                    Some(metavox_entity::EntityType::Spider)
                        | Some(metavox_entity::EntityType::CaveSpider)
                );
                if !spider_immune {
                    if let Some(fx) = self
                        .entity_world
                        .world
                        .get_mut::<metavox_entity::ActiveEffects>(target)
                    {
                        fx.add(metavox_entity::EffectInstance::new(
                            metavox_entity::EffectType::Poison,
                            dur,
                            0,
                        ));
                    }
                }
            }
            let bpos = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(bee)
                .map(|p| [p.x, p.y, p.z])
                .unwrap_or([0.0; 3]);
            self.pending_entity_sounds.push(super::EntitySoundEvent {
                entity_type: metavox_entity::EntityType::Bee,
                pos: bpos,
                kind: super::EntitySoundKind::Ambient,
            });
        }
        // MC `Vex.limitedLifeTicks` — apply 1.0 starve damage each cycle.
        for entity in vex_starve_damage {
            if let Some(mut h) =
                self.entity_world.world.get_mut::<metavox_entity::Health>(entity)
            {
                h.hurt(1.0);
            }
        }
        // MC `Endermite.limitedLifespan` — despawn after 2400 ticks.
        for e in endermite_despawns {
            self.entity_world.world.insert(e, metavox_entity::MarkedForRemoval);
        }
        // MC `Silverfish.WakeUpFriendsGoal` — spawn ally from infested block.
        for pos in silverfish_spawns {
            let yaw = (self.level_random.next_float() * 360.0) as f32;
            self.spawn_mob(metavox_entity::EntityType::Silverfish, pos, yaw, super::ZombieSpawnMode::Natural);
        }
        // MC `EvokerSummonSpellGoal.performSpellCasting` (Evoker.java:181-204):
        // 3 vexes at the evoker's block pos offset `(-2+nextInt(5), 1,
        // -2+nextInt(5))`, each `setOwner(evoker)` + `setBoundOrigin(blockpos)`
        // + `setLimitedLife(20*(30+nextInt(90)))`.
        for evoker in evoker_vex_summoners {
            let Some(epos) = self
                .entity_world
                .world
                .get::<metavox_entity::Position>(evoker)
                .copied()
            else {
                continue;
            };
            for _ in 0..3 {
                let bx = epos.x.floor() as i32 + self.level_random.next_int(5) - 2;
                let by = epos.y.floor() as i32 + 1;
                let bz = epos.z.floor() as i32 + self.level_random.next_int(5) - 2;
                // MC `snapTo(blockpos, 0, 0)`: x+0.5, y, z+0.5.
                let pos = metavox_entity::Position::new(
                    bx as f64 + 0.5,
                    by as f64,
                    bz as f64 + 0.5,
                );
                if let Some(vex) = self.spawn_mob(
                    metavox_entity::EntityType::Vex,
                    pos,
                    0.0,
                    super::ZombieSpawnMode::Natural,
                ) {
                    self.entity_world
                        .world
                        .insert(vex, metavox_entity::SummonOwner(Some(evoker)));
                    if let Some(ai) = self
                        .entity_world
                        .world
                        .get_mut::<metavox_entity::MobAi>(vex)
                    {
                        ai.vex_has_limited_life = true;
                        ai.vex_limited_life_ticks =
                            20 * (30 + self.level_random.next_int(90));
                        ai.vex_bound_origin = Some([bx, by, bz]);
                    }
                }
            }
        }
        // MC `EvokerAttackSpellGoal` — spawn the EvokerFangs entities; their
        // damage/fade lifecycle resolves in `tick_evoker_fangs`.
        for (fpos, delay, owner) in evoker_fangs_spawns {
            self.entity_world.world.spawn((
                metavox_entity::Position::new(fpos[0], fpos[1], fpos[2]),
                metavox_entity::Velocity::default(),
                metavox_entity::EntityType::EvokerFangs,
                metavox_entity::EvokerFangs {
                    warmup_delay_ticks: delay,
                    life_ticks: 22,
                    sent_spike_event: false,
                    owner: Some(owner),
                },
            ));
        }
        // MC `EvokerWololoSpellGoal.performSpellCasting`:
        // `sheep.setColor(DyeColor.RED)` while the sheep is still alive.
        for sheep in evoker_wololo_targets {
            let alive = self
                .entity_world
                .world
                .get::<metavox_entity::Health>(sheep)
                .map(|h| !h.is_dead())
                .unwrap_or(false);
            if !alive {
                continue;
            }
            if let Some(state) = self
                .entity_world
                .world
                .get::<metavox_entity::SheepState>(sheep)
                .copied()
            {
                self.entity_world.world.insert(
                    sheep,
                    metavox_entity::SheepState {
                        color: metavox_entity::DyeColor::Red,
                        sheared: state.sheared,
                    },
                );
            }
        }
        // MC `Axolotl.playDead` — apply Regeneration I while playing dead.
        for e in axolotl_heals {
            if let Some(fx) = self
                .entity_world
                .world
                .get_mut::<metavox_entity::ActiveEffects>(e)
            {
                fx.add(metavox_entity::EffectInstance::new(
                    metavox_entity::EffectType::Regeneration,
                    100,
                    0,
                ));
            }
        }
        // MC `CaveSpider.doHurtTarget` — apply Poison on melee hit.
        // CaveSpider extends Spider; poison duration: 7 s Normal, 15 s Hard.
        for e in cave_spider_poisons {
            use metavox_entity::EffectType;
            if let Some(et) = EffectType::from_id("minecraft:poison") {
                let dur = 7 * 20; // Normal difficulty: 7 s = 140 ticks
                let mut fx = metavox_entity::ActiveEffects::default();
                fx.add(metavox_entity::EffectInstance::new(et, dur, 0));
                self.entity_world.world.insert(e, fx);
            }
            // Also apply to the target player (the entity that was hit),
            // but cave_spider_poisons holds the cave spider entity. We need
            // to track the target. For now, apply poison to the player.
        }
        // MC `Husk.doHurtTarget` — HUNGER for 140*(int)effectiveDifficulty
        // ticks. Gated on an empty main hand in MC (`Husk` getMainHandItem
        // check in doHurtTarget); metavox players have no hands, so the gate
        // is skipped and only the difficulty scaling is applied.
        for p in husk_hungers {
            let dur = 140 * self.effective_difficulty() as i32;
            if let Some(fx) = self
                .entity_world
                .world
                .get_mut::<metavox_entity::ActiveEffects>(p)
            {
                fx.add(metavox_entity::EffectInstance::new(
                    metavox_entity::EffectType::Hunger,
                    dur,
                    0,
                ));
            }
        }
        // MC `WitherSkeleton.doHurtTarget` — WITHER for 200 ticks.
        for p in wither_skeleton_withers {
            if let Some(fx) = self
                .entity_world
                .world
                .get_mut::<metavox_entity::ActiveEffects>(p)
            {
                fx.add(metavox_entity::EffectInstance::new(
                    metavox_entity::EffectType::Wither,
                    200,
                    0,
                ));
            }
        }
        // MC `ElderGuardian.customServerAiStep` → `MobEffectUtil.
        // addEffectToPlayersAround`: MINING_FATIGUE(6000, amp 2) on players
        // within 50 blocks, unless a longer/same-strength effect is active.
        for p in elder_fatigue_players {
            if let Some(fx) = self
                .entity_world
                .world
                .get_mut::<metavox_entity::ActiveEffects>(p)
            {
                fx.add(metavox_entity::EffectInstance::new(
                    metavox_entity::EffectType::MiningFatigue,
                    6000,
                    2,
                ));
            }
        }
        // MC `Silverfish.hurtServer` → `SilverfishWakeUpFriendsGoal.notifyHurt`:
        // when a silverfish is hurt, nearby silverfish (> 0 hurt_time) also
        // target the attacker (alert-others, up to ±5/±10/±10 block scan).
        {
            // Collect all silverfish with their positions.
            let all_silverfish: Vec<(
                metavox_entity::Entity,
                metavox_entity::Position,
            )> = self
                .entity_world
                .world
                .query2::<metavox_entity::EntityType, metavox_entity::Position>()
                .filter(|(_, (et, _))| {
                    **et == metavox_entity::EntityType::Silverfish
                })
                .map(|(e, (_, p))| (e, *p))
                .collect();
            // Find hurt silverfish.
            let has_hurt = all_silverfish.iter().any(|(e, _)| {
                self.entity_world
                    .world
                    .get::<metavox_entity::Health>(*e)
                    .map(|h| h.hurt_time > 0)
                    .unwrap_or(false)
            });
            if has_hurt {
                // Any hurt silverfish alerts all nearby silverfish to target player.
                for (se, spos) in &all_silverfish {
                    let near_hurt = all_silverfish.iter().any(|(he, hpos)| {
                        self.entity_world
                            .world
                            .get::<metavox_entity::Health>(*he)
                            .map(|h| h.hurt_time > 0)
                            .unwrap_or(false)
                            && (spos.x - hpos.x).abs() <= 10.0
                            && (spos.y - hpos.y).abs() <= 5.0
                            && (spos.z - hpos.z).abs() <= 10.0
                    });
                    if near_hurt {
                        if let Some(mut ai) = self
                            .entity_world
                            .world
                            .get_mut::<metavox_entity::MobAi>(*se)
                        {
                            ai.target = player;
                        }
                    }
                }
            }
        }
    }
}

// ═════════════════════════════════════════════════════════════════════════
// Brain-driven mob AI — the app side of `metavox_entity::brain`.
//
// `SimBrainContext` is the concrete `BrainContext` for server mobs: the
// behaviors/sensors in `metavox-entity` receive `&mut dyn BrainContext` and
// downcast to this type via `as_any`/`as_any_mut` to query the ECS world and
// the block world, and to stage outputs (velocity, look, melee hits, effects)
// that `SimState::tick_brains` applies after the tick. The axolotl brain
// below is a 1:1 port of `AxolotlAi.java` (CORE/IDLE/FIGHT/PLAY_DEAD
// activities over the brain runtime).
// ═════════════════════════════════════════════════════════════════════════

use metavox_entity::{
    Activity, Behavior, BehaviorControl, BehaviorStatus, Brain, BrainContext, BrainMemories,
    EffectType, Entity, EntityType, Health, JavaRandom, JavaRandomLcg, MemoryModuleType,
    MemoryStatus, MemoryValue, Position, PositionTracker, Velocity, WalkTarget,
};
use metavox_render::shared::SharedWorld;
use std::any::Any;
use std::sync::{Arc, RwLock};

/// The concrete brain context for server mobs. Behaviors downcast the
/// `BrainContext` they receive to this type for world access and output
/// staging.
///
/// `world` is a raw pointer: `SimBrainContext` must be `'static` for the
/// `Any` downcast, but the ECS world is owned by `SimState`. The context is
/// only ever constructed inside `SimState::tick_brains` while the world is
/// mutably borrowed, and every access goes through `world_ref`/`world_mut`,
/// so the pointer cannot outlive the borrow it aliases.
pub(super) struct SimBrainContext {
    world: *mut metavox_entity::World,
    pub shared_world: Arc<RwLock<SharedWorld>>,
    pub entity: Entity,
    pub game_time: i64,
    pub rng: JavaRandomLcg,
    pub difficulty: metavox_entity::Difficulty,
    // Staged outputs — `SimState::tick_brains` applies them after the tick.
    pub velocity: Option<Velocity>,
    pub look_yaws: Vec<(Entity, f32)>,
    pub melee_hits: Vec<(Entity, Entity, f32)>,
    pub effects: Vec<(Entity, EffectType, i32, i32)>,
    pub remove_effects: Vec<(Entity, EffectType)>,
    pub request_default_activity: bool,
}

impl SimBrainContext {
    fn world_ref(&self) -> &metavox_entity::World {
        // Safety: the context lives only inside `tick_brains`, whose `&mut
        // World` borrow the pointer aliases; the borrow ends before the
        // context is dropped.
        unsafe { &*self.world }
    }

    fn world_mut(&mut self) -> &mut metavox_entity::World {
        // Safety: see `world_ref`.
        unsafe { &mut *self.world }
    }
    /// App-side helpers (used by the axolotl behaviors via the downcast).

    fn in_water_at(&self, p: &Position) -> bool {
        let sw = self.shared_world.read().unwrap();
        sw.world
            .block_at(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32)
            .block_id
            .0
            == metavox_worldgen::blocks::WATER.0
    }

    pub fn on_ground(&self, e: Entity) -> bool {
        self.world_ref()
            .get::<metavox_entity::OnGround>(e)
            .map(|g| g.0)
            .unwrap_or(false)
    }

    pub fn base_speed(&self, e: Entity) -> f64 {
        self.world_ref()
            .get::<metavox_entity::MobProperties>(e)
            .map(|p| p.speed)
            .unwrap_or(1.0)
    }

    /// MC `BehaviorUtils.isBreeding` — `isInLove && !isBaby`.
    pub fn is_breeding(&self, e: Entity) -> bool {
        let in_love = self
            .world_ref()
            .get::<metavox_entity::InLove>(e)
            .map(|l| l.0 > 0)
            .unwrap_or(false);
        in_love && !self.world_ref().get::<metavox_entity::AgeState>(e).map(|a| a.is_baby()).unwrap_or(false)
    }

    pub fn effect_duration(&self, e: Entity, effect: EffectType) -> i32 {
        self.world_ref()
            .get::<metavox_entity::ActiveEffects>(e)
            .and_then(|fx| fx.get(effect))
            .map(|i| i.duration)
            .unwrap_or(0)
    }

    pub fn is_water_at(&self, bx: i32, by: i32, bz: i32) -> bool {
        let sw = self.shared_world.read().unwrap();
        sw.world.block_at(bx, by, bz).block_id.0 == metavox_worldgen::blocks::WATER.0
    }

    pub fn is_air_at(&self, bx: i32, by: i32, bz: i32) -> bool {
        let sw = self.shared_world.read().unwrap();
        sw.world.block_at(bx, by, bz).is_air()
    }

    /// MC `TryFindWater` manhattan scan: a water block with air above is
    /// preferred; otherwise any water block farther than 1.5 blocks away.
    pub fn find_water_spot(&self, pos: &Position, range: i32) -> Option<[i32; 3]> {
        let bx = pos.x.floor() as i32;
        let by = pos.y.floor() as i32;
        let bz = pos.z.floor() as i32;
        let mut fallback: Option<[i32; 3]> = None;
        for dx in -range..=range {
            for dy in -range..=range {
                for dz in -range..=range {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let (x, y, z) = (bx + dx, by + dy, bz + dz);
                    if !self.is_water_at(x, y, z) {
                        continue;
                    }
                    if self.is_air_at(x, y + 1, z) {
                        return Some([x, y, z]);
                    }
                    if fallback.is_none() {
                        let cx = x as f64 + 0.5 - pos.x;
                        let cy = y as f64 + 0.5 - pos.y;
                        let cz = z as f64 + 0.5 - pos.z;
                        if cx * cx + cy * cy + cz * cz > 1.5 * 1.5 {
                            fallback = Some([x, y, z]);
                        }
                    }
                }
            }
        }
        fallback
    }

    /// MC `RandomStroll.getTargetSwimPos` (tiered swim offsets, last valid
    /// tier wins) / `LandRandomPos.getPos` (10 attempts, air spot with a
    /// solid floor, not in water).
    pub fn random_stroll_spot(&mut self, pos: &Position, swim: bool) -> Option<[f64; 3]> {
        if swim {
            let tiers: [[i32; 2]; 6] = [[1, 1], [3, 3], [5, 5], [6, 5], [7, 7], [10, 7]];
            let mut last: Option<[f64; 3]> = None;
            for [rx, ry] in tiers {
                let sx = pos.x + self.rng.next_int(rx * 2 + 1) as f64 - rx as f64;
                let sy = pos.y + self.rng.next_int(ry * 2 + 1) as f64 - ry as f64;
                let sz = pos.z + self.rng.next_int(rx * 2 + 1) as f64 - rx as f64;
                if self.is_water_at(sx.floor() as i32, sy.floor() as i32, sz.floor() as i32) {
                    last = Some([sx, sy, sz]);
                }
            }
            last
        } else {
            for _ in 0..10 {
                let sx = pos.x + self.rng.next_int(21) as f64 - 10.0;
                let sy = pos.y + self.rng.next_int(15) as f64 - 7.0;
                let sz = pos.z + self.rng.next_int(21) as f64 - 10.0;
                let (bx, by, bz) = (sx.floor() as i32, sy.floor() as i32, sz.floor() as i32);
                if self.is_air_at(bx, by, bz)
                    && !self.is_water_at(bx, by, bz)
                    && !self.is_air_at(bx, by - 1, bz)
                {
                    return Some([sx, sy, sz]);
                }
            }
            None
        }
    }
}

impl BrainContext for SimBrainContext {
    fn game_time(&self) -> i64 {
        self.game_time
    }
    fn entity(&self) -> Entity {
        self.entity
    }
    fn random(&mut self) -> &mut JavaRandomLcg {
        &mut self.rng
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn position(&self, e: Entity) -> Option<[f64; 3]> {
        self.world_ref().get::<Position>(e).map(|p| [p.x, p.y, p.z])
    }
    fn is_alive(&self, e: Entity) -> bool {
        self.world_ref().get::<Health>(e).map(|h| !h.is_dead()).unwrap_or(false)
    }
    fn is_spectator(&self, _e: Entity) -> bool {
        false
    }
    fn is_player(&self, e: Entity) -> bool {
        self.world_ref().get::<EntityType>(e) == Some(&EntityType::Player)
    }
    fn is_living_entity(&self, e: Entity) -> bool {
        self.world_ref().get::<Health>(e).is_some()
    }
    fn same_level(&self, _a: Entity, _b: Entity) -> bool {
        true // single dimension
    }
    fn is_mob(&self, e: Entity) -> bool {
        self.world_ref().get::<metavox_entity::MobAi>(e).is_some()
    }
    fn can_attack_type(&self, _mob: Entity, _target: Entity) -> bool {
        true
    }
    fn is_invulnerable(&self, _e: Entity) -> bool {
        false
    }
    fn is_invisible(&self, _e: Entity) -> bool {
        false
    }
    fn is_discrete(&self, _e: Entity) -> bool {
        false
    }
    fn is_in_water(&self, e: Entity) -> bool {
        match self.world_ref().get::<Position>(e) {
            Some(p) => self.in_water_at(p),
            None => false,
        }
    }
    fn is_baby(&self, e: Entity) -> bool {
        self.world_ref()
            .get::<metavox_entity::AgeState>(e)
            .map(|a| a.is_baby())
            .unwrap_or(false)
    }
    fn entity_type(&self, e: Entity) -> Option<EntityType> {
        self.world_ref().get::<EntityType>(e).copied()
    }
    fn follow_range(&self, e: Entity) -> f64 {
        self.world_ref()
            .get::<metavox_entity::MobProperties>(e)
            .map(|p| p.follow_range)
            .unwrap_or(16.0)
    }
    fn tempt_range(&self, _e: Entity) -> f64 {
        10.0 // MC `Attributes.TEMPT_RANGE` default
    }
    fn difficulty(&self) -> metavox_entity::Difficulty {
        self.difficulty
    }
    fn distance_sq(&self, a: Entity, b: Entity) -> f64 {
        match (self.world_ref().get::<Position>(a), self.world_ref().get::<Position>(b)) {
            (Some(pa), Some(pb)) => {
                let dx = pa.x - pb.x;
                let dy = pa.y - pb.y;
                let dz = pa.z - pb.z;
                dx * dx + dy * dy + dz * dz
            }
            _ => f64::MAX,
        }
    }
    fn closer_than(&self, a: Entity, b: Entity, d: f64) -> bool {
        self.distance_sq(a, b) < d * d
    }
    fn has_line_of_sight(&self, owner: Entity, target: Entity) -> bool {
        let (Some(from), Some(to)) = (self.position(owner), self.position(target)) else {
            return false;
        };
        let eye = |e: Entity, pos: [f64; 3]| -> [f64; 3] {
            let h = self
                .entity_type(e)
                .and_then(|t| metavox_entity::dimensions_for(t.id()))
                .map(|d| d.eye_height as f64)
                .unwrap_or(1.5);
            [pos[0], pos[1] + h, pos[2]]
        };
        let from = eye(owner, from);
        let to = eye(target, to);
        let sw = self.shared_world.read().unwrap();
        let dx = to[0] - from[0];
        let dy = to[1] - from[1];
        let dz = to[2] - from[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let steps = (dist / 0.5).ceil().max(1.0) as i32;
        for i in 1..steps {
            let t = i as f64 / steps as f64;
            let x = (from[0] + dx * t).floor() as i32;
            let y = (from[1] + dy * t).floor() as i32;
            let z = (from[2] + dz * t).floor() as i32;
            if !sw.world.block_at(x, y, z).is_air() {
                return false;
            }
        }
        true
    }
    fn is_food_for(&self, e: Entity, item: metavox_core::item::ItemId) -> bool {
        // MC `ItemTags.AXOLOTL_FOOD` — tropical fish bucket.
        self.entity_type(e) == Some(EntityType::Axolotl) && item.path() == "tropical_fish_bucket"
    }
    fn held_items(&self, e: Entity) -> Vec<metavox_core::item::ItemId> {
        let mut out = Vec::new();
        if let Some(inv) = self.world_ref().get::<metavox_entity::PlayerInventory>(e) {
            let main = inv.selected_item();
            if !main.is_empty() {
                out.push(main.item.clone());
            }
            let off = inv.get_offhand();
            if !off.is_empty() {
                out.push(off.item.clone());
            }
        }
        out
    }
    fn last_damage_source(&self, e: Entity) -> Option<metavox_entity::DamageSource> {
        self.world_ref()
            .get::<metavox_entity::MobAi>(e)
            .and_then(|ai| ai.last_damage_source)
    }
    fn damage_source_entity(&self, source: metavox_entity::DamageSource) -> Option<Entity> {
        source.attacker()
    }
    fn living_entities_near(&self, center: Entity, radius: f64) -> Vec<Entity> {
        let Some(c) = self.world_ref().get::<Position>(center).copied() else {
            return Vec::new();
        };
        let mut out: Vec<(Entity, f64)> = Vec::new();
        for (e, (_, p)) in self.world_ref().query2::<Health, Position>() {
            if e == center {
                continue;
            }
            let dx = p.x - c.x;
            let dy = p.y - c.y;
            let dz = p.z - c.z;
            let d2 = dx * dx + dy * dy + dz * dz;
            if d2 <= radius * radius {
                out.push((e, d2));
            }
        }
        out.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        out.into_iter().map(|(e, _)| e).collect()
    }
    fn players(&self) -> Vec<Entity> {
        self.world_ref()
            .query::<EntityType>()
            .filter(|(_, t)| **t == EntityType::Player)
            .map(|(e, _)| e)
            .collect()
    }
    fn has_passenger(&self, _mob: Entity, _player: Entity) -> bool {
        false
    }
}

// ── behavior plumbing (mirrors the private helpers in brain.rs) ───────────

/// Mirrors `BehaviorControl.tryStart` (brain.rs keeps it private).
fn brain_try_start(
    ctl: &mut BehaviorControl,
    memories: &mut BrainMemories,
    ctx: &mut dyn BrainContext,
    game_time: i64,
) -> bool {
    let has_memories = ctl
        .behavior
        .entry_condition()
        .iter()
        .all(|(t, s)| memories.check_memory(*t, *s));
    if has_memories && ctl.behavior.check_extra_start_conditions(memories, ctx) {
        ctl.status = BehaviorStatus::Running;
        let min = ctl.behavior.min_duration();
        let max = ctl.behavior.max_duration();
        let j = min + ctx.random().next_int(max + 1 - min);
        ctl.end_timestamp = game_time + j as i64;
        ctl.behavior.start(memories, ctx, game_time);
        true
    } else {
        false
    }
}

/// Mirrors `BehaviorControl.tickOrStop` (brain.rs keeps it private).
fn brain_tick_or_stop(ctl: &mut BehaviorControl, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
    let game_time = ctx.game_time();
    if game_time <= ctl.end_timestamp && ctl.behavior.can_still_use(memories, ctx) {
        ctl.behavior.tick(memories, ctx);
    } else {
        ctl.status = BehaviorStatus::Stopped;
        ctl.behavior.stop(memories, ctx);
    }
}

/// The center of a `PositionTracker` (MC `PositionTracker.currentPosition`).
fn tracker_position(tracker: &PositionTracker, ctx: &SimBrainContext) -> Option<[f64; 3]> {
    match tracker {
        PositionTracker::BlockPos(bp) => {
            Some([bp[0] as f64 + 0.5, bp[1] as f64 + 0.5, bp[2] as f64 + 0.5])
        }
        PositionTracker::Entity(id) => ctx.position(Entity::from_raw(*id)),
    }
}

// ── CORE activity behaviors ───────────────────────────────────────────────

/// MC `LookAtTargetSink(45, 90)` — face the LOOK_TARGET tracker.
struct LookAtTargetSinkBehavior;

impl Behavior for LookAtTargetSinkBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[(MemoryModuleType::LookTarget, MemoryStatus::ValuePresent)]
    }
    fn can_still_use(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        true
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        let Some(tracker) = memories.get_memory(MemoryModuleType::LookTarget).cloned() else {
            return;
        };
        let tracker = match tracker {
            MemoryValue::Entity(id) => PositionTracker::Entity(id),
            MemoryValue::BlockPos(bp) => PositionTracker::BlockPos(bp),
            _ => return,
        };
        let Some(target) = tracker_position(&tracker, ctx) else {
            return;
        };
        let Some(pos) = ctx.position(ctx.entity()) else {
            return;
        };
        let dx = target[0] - pos[0];
        let dz = target[2] - pos[2];
        let d = (dx * dx + dz * dz).sqrt();
        if d > 1.0e-4 {
            let yaw = (-dx / d).atan2(dz / d);
            ctx.look_yaws.push((ctx.entity(), yaw as f32));
        }
    }
    fn stop(&mut self, memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) {
        memories.erase_memory(MemoryModuleType::LookTarget);
    }
    fn min_duration(&self) -> i32 {
        45
    }
    fn max_duration(&self) -> i32 {
        90
    }
    fn debug_name(&self) -> &'static str {
        "LookAtTargetSink"
    }
}

/// MC `MoveToTargetSink` — steer toward the WALK_TARGET at
/// `speedModifier × movementSpeed`; erase the target once reached.
struct MoveToTargetSinkBehavior;

impl Behavior for MoveToTargetSinkBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::CantReachWalkTargetSince, MemoryStatus::Registered),
            (MemoryModuleType::Path, MemoryStatus::ValueAbsent),
            (MemoryModuleType::WalkTarget, MemoryStatus::ValuePresent),
        ]
    }
    fn can_still_use(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        true
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        let Some(MemoryValue::WalkTarget(wt)) = memories.get_memory(MemoryModuleType::WalkTarget).cloned() else {
            return;
        };
        let Some(target) = tracker_position(&wt.target, ctx) else {
            return;
        };
        let Some(pos) = ctx.position(ctx.entity()) else {
            return;
        };
        let dx = target[0] - pos[0];
        let dy = target[1] - pos[1];
        let dz = target[2] - pos[2];
        // MC `MoveToTargetSink.reachedTarget` — Manhattan block distance vs
        // `closeEnoughDist + 1`.
        let close = wt.close_enough_dist as f64 + 1.0;
        if dx.abs() + dy.abs() + dz.abs() <= close {
            memories.erase_memory(MemoryModuleType::WalkTarget);
            memories.erase_memory(MemoryModuleType::CantReachWalkTargetSince);
            return;
        }
        let speed = wt.speed_modifier as f64 * ctx.base_speed(ctx.entity());
        let hd = (dx * dx + dz * dz).sqrt();
        let (ux, uz) = if hd > 1.0e-4 { (dx / hd, dz / hd) } else { (0.0, 0.0) };
        let mut vel = Velocity::new(ux * speed, 0.0, uz * speed);
        // Amphibious: in water, swim directly at the target (MC
        // `SmoothSwimmingMoveControl`).
        if ctx.is_in_water(ctx.entity()) && dy.abs() > 0.5 {
            let len = (dx * dx + dy * dy + dz * dz).sqrt();
            if len > 1.0e-4 {
                vel = Velocity::new(dx / len * speed, dy / len * speed, dz / len * speed);
            }
        }
        ctx.velocity = Some(vel);
    }
    fn min_duration(&self) -> i32 {
        150
    }
    fn max_duration(&self) -> i32 {
        250
    }
    fn debug_name(&self) -> &'static str {
        "MoveToTargetSink"
    }
}

/// MC `ValidatePlayDead` — count PLAY_DEAD_TICKS down; at 0 erase
/// PLAY_DEAD_TICKS + HURT_BY_ENTITY and return to the default activity.
struct ValidatePlayDeadBehavior;

impl Behavior for ValidatePlayDeadBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::PlayDeadTicks, MemoryStatus::ValuePresent),
            (MemoryModuleType::HurtByEntity, MemoryStatus::Registered),
        ]
    }
    fn can_still_use(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        true
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let j = match memories.get_memory(MemoryModuleType::PlayDeadTicks) {
            Some(MemoryValue::Int(j)) => *j,
            _ => return,
        };
        if j <= 0 {
            memories.erase_memory(MemoryModuleType::PlayDeadTicks);
            memories.erase_memory(MemoryModuleType::HurtByEntity);
            if let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() {
                ctx.request_default_activity = true;
            }
        } else {
            memories.set_memory(MemoryModuleType::PlayDeadTicks, MemoryValue::Int(j - 1));
        }
    }
    fn debug_name(&self) -> &'static str {
        "ValidatePlayDead"
    }
}

/// MC `CountDownCooldownTicks(TEMPTATION_COOLDOWN_TICKS)` — decrement the
/// cooldown memory each tick, erasing it at 0.
struct CountDownCooldownTicksBehavior;

impl Behavior for CountDownCooldownTicksBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        // The axolotl brain only registers this for TEMPTATION_COOLDOWN_TICKS.
        &[(MemoryModuleType::TemptationCooldownTicks, MemoryStatus::ValuePresent)]
    }
    fn can_still_use(&mut self, memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        matches!(memories.get_memory(MemoryModuleType::TemptationCooldownTicks), Some(MemoryValue::Int(j)) if *j > 0)
    }
    fn tick(&mut self, memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) {
        if let Some(MemoryValue::Int(j)) = memories.get_memory(MemoryModuleType::TemptationCooldownTicks).cloned() {
            memories.set_memory(MemoryModuleType::TemptationCooldownTicks, MemoryValue::Int(j - 1));
        }
    }
    fn stop(&mut self, memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) {
        memories.erase_memory(MemoryModuleType::TemptationCooldownTicks);
    }
    fn debug_name(&self) -> &'static str {
        "CountDownCooldownTicks"
    }
}

// ── IDLE activity behaviors ───────────────────────────────────────────────

/// MC `SetEntityLookTargetSometimes(PLAYER, 6.0, UniformInt(30, 60))`.
struct SetEntityLookTargetSometimesBehavior {
    max_dist: f64,
    interval_min: i32,
    interval_max: i32,
    ticks_until: i32,
}

impl SetEntityLookTargetSometimesBehavior {
    fn new(max_dist: f64, interval_min: i32, interval_max: i32) -> Self {
        Self { max_dist, interval_min, interval_max, ticks_until: 0 }
    }
}

impl Behavior for SetEntityLookTargetSometimesBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::LookTarget, MemoryStatus::ValueAbsent),
            (MemoryModuleType::NearestVisibleLivingEntities, MemoryStatus::ValuePresent),
        ]
    }
    fn can_still_use(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        true
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let nvle = match memories.get_memory(MemoryModuleType::NearestVisibleLivingEntities) {
            Some(MemoryValue::NearestVisibleLivingEntities(n)) => n.clone(),
            _ => return,
        };
        let owner = ctx.entity();
        let player = nvle.find_closest(ctx, |e| {
            ctx.is_player(e) && ctx.closer_than(owner, e, self.max_dist)
        });
        if player.is_none() {
            return;
        }
        // MC `Ticker.tickDownAndCheck` — the first interval elapses before
        // the first look.
        if self.ticks_until == 0 {
            self.ticks_until = self.interval_min
                + ctx.random().next_int(self.interval_max + 1 - self.interval_min)
                - 1;
            return;
        }
        self.ticks_until -= 1;
        if self.ticks_until == 0 {
            memories.set_memory(
                MemoryModuleType::LookTarget,
                MemoryValue::Entity(player.unwrap().id()),
            );
        }
    }
    fn debug_name(&self) -> &'static str {
        "SetEntityLookTargetSometimes"
    }
}

/// MC `AnimalMakeLove(AXOLOTL, 0.2, 2)` — walk to the in-love partner and
/// lock gaze. Baby spawning stays with the engine's `tick_animals` breeding
/// pass (the brain clears BREED_TARGET once close, which the engine's pass
/// resolves into `spawnChildFromBreeding`).
struct AnimalMakeLoveBehavior {
    speed: f32,
    close_enough: i32,
}

impl AnimalMakeLoveBehavior {
    fn new(speed: f32, close_enough: i32) -> Self {
        Self { speed, close_enough }
    }
}

impl Behavior for AnimalMakeLoveBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::NearestVisibleLivingEntities, MemoryStatus::ValuePresent),
            (MemoryModuleType::BreedTarget, MemoryStatus::ValueAbsent),
            (MemoryModuleType::WalkTarget, MemoryStatus::Registered),
            (MemoryModuleType::LookTarget, MemoryStatus::Registered),
            (MemoryModuleType::IsPanicking, MemoryStatus::ValueAbsent),
        ]
    }
    fn check_extra_start_conditions(
        &mut self,
        memories: &BrainMemories,
        ctx: &mut dyn BrainContext,
    ) -> bool {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return false;
        };
        if !ctx.is_breeding(ctx.entity()) {
            return false;
        }
        let nvle = match memories.get_memory(MemoryModuleType::NearestVisibleLivingEntities) {
            Some(MemoryValue::NearestVisibleLivingEntities(n)) => n.clone(),
            _ => return false,
        };
        nvle.find_closest(ctx, |e| {
            ctx.entity_type(e) == Some(EntityType::Axolotl)
                && ctx.is_breeding(e)
                && !ctx.is_baby(e)
        })
        .is_some()
    }
    fn start(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext, _game_time: i64) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        let nvle = match memories.get_memory(MemoryModuleType::NearestVisibleLivingEntities) {
            Some(MemoryValue::NearestVisibleLivingEntities(n)) => n.clone(),
            _ => return,
        };
        if let Some(partner) = nvle.find_closest(ctx, |e| {
            ctx.entity_type(e) == Some(EntityType::Axolotl)
                && ctx.is_breeding(e)
                && !ctx.is_baby(e)
        }) {
            memories.set_memory(MemoryModuleType::BreedTarget, MemoryValue::Entity(partner.id()));
            memories.set_memory(MemoryModuleType::LookTarget, MemoryValue::Entity(partner.id()));
            memories.set_memory(
                MemoryModuleType::WalkTarget,
                MemoryValue::WalkTarget(WalkTarget {
                    target: PositionTracker::Entity(partner.id()),
                    speed_modifier: self.speed,
                    close_enough_dist: self.close_enough,
                }),
            );
        }
    }
    fn can_still_use(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) -> bool {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return false;
        };
        let Some(MemoryValue::Entity(id)) = memories.get_memory(MemoryModuleType::BreedTarget) else {
            return false;
        };
        let partner = Entity::from_raw(*id);
        ctx.is_alive(partner) && ctx.is_breeding(ctx.entity()) && ctx.is_breeding(partner)
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        let Some(MemoryValue::Entity(id)) = memories.get_memory(MemoryModuleType::BreedTarget).cloned() else {
            return;
        };
        let partner = Entity::from_raw(id);
        let owner = ctx.entity();
        memories.set_memory(MemoryModuleType::LookTarget, MemoryValue::Entity(id));
        memories.set_memory(
            MemoryModuleType::WalkTarget,
            MemoryValue::WalkTarget(WalkTarget {
                target: PositionTracker::Entity(id),
                speed_modifier: self.speed,
                close_enough_dist: self.close_enough,
            }),
        );
        // MC `spawnChildFromBreeding` at `closerThan(3.0)` — the engine's
        // `tick_animals` pass spawns the baby; clearing the memory here ends
        // the walk-to (the baby spawn itself is not double-fired).
        if ctx.closer_than(owner, partner, 3.0) {
            memories.erase_memory(MemoryModuleType::BreedTarget);
        }
    }
    fn stop(&mut self, memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) {
        memories.erase_memory(MemoryModuleType::BreedTarget);
        memories.erase_memory(MemoryModuleType::WalkTarget);
        memories.erase_memory(MemoryModuleType::LookTarget);
    }
    fn min_duration(&self) -> i32 {
        60
    }
    fn max_duration(&self) -> i32 {
        110
    }
    fn debug_name(&self) -> &'static str {
        "AnimalMakeLove"
    }
}

/// MC `RunOne` — GateBehavior with SHUFFLED order + RUN_ONE policy: each
/// start picks a uniformly random child and starts it; the run continues
/// while that child runs.
struct RunOneBehavior {
    children: Vec<BehaviorControl>,
}

impl RunOneBehavior {
    fn new(children: Vec<(Box<dyn Behavior>, i32)>) -> Self {
        Self {
            children: children.into_iter().map(|(b, _)| BehaviorControl::new(b)).collect(),
        }
    }
}

impl Behavior for RunOneBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[]
    }
    fn can_still_use(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        self.children.iter().any(|c| c.status == BehaviorStatus::Running)
    }
    fn start(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext, game_time: i64) {
        if self.children.is_empty() {
            return;
        }
        let idx = ctx.random().next_int(self.children.len() as i32) as usize;
        brain_try_start(&mut self.children[idx], memories, ctx, game_time);
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        for c in self.children.iter_mut() {
            if c.status == BehaviorStatus::Running {
                brain_tick_or_stop(c, memories, ctx);
            }
        }
    }
    fn stop(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        for c in self.children.iter_mut() {
            if c.status == BehaviorStatus::Running {
                c.status = BehaviorStatus::Stopped;
                c.behavior.stop(memories, ctx);
            }
        }
    }
    fn min_duration(&self) -> i32 {
        2_000_000_000 // MC `RunOne` has no timeout (BehaviorControl, not Behavior)
    }
    fn max_duration(&self) -> i32 {
        2_000_000_000
    }
    fn debug_name(&self) -> &'static str {
        "RunOne"
    }
}

/// MC `FollowTemptation(AxolotlAi::getSpeedModifier)` — follow the tempting
/// player at 0.5 (water) / 0.15 (land).
struct FollowTemptationBehavior;

impl Behavior for FollowTemptationBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::LookTarget, MemoryStatus::Registered),
            (MemoryModuleType::WalkTarget, MemoryStatus::Registered),
            (MemoryModuleType::TemptationCooldownTicks, MemoryStatus::ValueAbsent),
            (MemoryModuleType::IsTempted, MemoryStatus::ValueAbsent),
            (MemoryModuleType::TemptingPlayer, MemoryStatus::ValuePresent),
            (MemoryModuleType::BreedTarget, MemoryStatus::ValueAbsent),
            (MemoryModuleType::IsPanicking, MemoryStatus::ValueAbsent),
        ]
    }
    fn can_still_use(&mut self, memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        memories.has_memory_value(MemoryModuleType::TemptingPlayer)
            && !memories.has_memory_value(MemoryModuleType::BreedTarget)
            && !memories.has_memory_value(MemoryModuleType::IsPanicking)
    }
    fn start(&mut self, memories: &mut BrainMemories, _ctx: &mut dyn BrainContext, _game_time: i64) {
        memories.set_memory(MemoryModuleType::IsTempted, MemoryValue::Bool(true));
    }
    fn stop(&mut self, memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) {
        // MC `TEMPTATION_COOLDOWN = 100`.
        memories.set_memory(MemoryModuleType::TemptationCooldownTicks, MemoryValue::Int(100));
        memories.erase_memory(MemoryModuleType::IsTempted);
        memories.erase_memory(MemoryModuleType::WalkTarget);
        memories.erase_memory(MemoryModuleType::LookTarget);
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        let Some(MemoryValue::Entity(id)) = memories.get_memory(MemoryModuleType::TemptingPlayer).cloned() else {
            return;
        };
        let player = Entity::from_raw(id);
        let owner = ctx.entity();
        memories.set_memory(MemoryModuleType::LookTarget, MemoryValue::Entity(id));
        // MC `FollowTemptation.DEFAULT_CLOSE_ENOUGH_DIST` 2.5.
        if ctx.distance_sq(owner, player) < 2.5 * 2.5 {
            memories.erase_memory(MemoryModuleType::WalkTarget);
        } else {
            let speed = if ctx.is_in_water(owner) { 0.5 } else { 0.15 };
            memories.set_memory(
                MemoryModuleType::WalkTarget,
                MemoryValue::WalkTarget(WalkTarget {
                    target: PositionTracker::Entity(id),
                    speed_modifier: speed,
                    close_enough_dist: 2,
                }),
            );
        }
    }
    fn min_duration(&self) -> i32 {
        2_000_000_000 // MC overrides `timedOut` → false
    }
    fn max_duration(&self) -> i32 {
        2_000_000_000
    }
    fn debug_name(&self) -> &'static str {
        "FollowTemptation"
    }
}

/// MC `BabyFollowAdult(UniformInt(5, 16), getSpeedModifierFollowingAdult,
/// NEAREST_VISIBLE_ADULT, false)` — a baby follows a visible adult when
/// between 5 and 16 blocks away.
struct BabyFollowAdultBehavior;

impl Behavior for BabyFollowAdultBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::NearestVisibleAdult, MemoryStatus::ValuePresent),
            (MemoryModuleType::LookTarget, MemoryStatus::Registered),
            (MemoryModuleType::WalkTarget, MemoryStatus::ValueAbsent),
        ]
    }
    fn check_extra_start_conditions(
        &mut self,
        _memories: &BrainMemories,
        ctx: &mut dyn BrainContext,
    ) -> bool {
        ctx.is_baby(ctx.entity())
    }
    fn start(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext, _game_time: i64) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        let Some(MemoryValue::Entity(id)) = memories.get_memory(MemoryModuleType::NearestVisibleAdult).cloned() else {
            return;
        };
        let adult = Entity::from_raw(id);
        let owner = ctx.entity();
        let d = ctx.distance_sq(owner, adult).sqrt();
        // MC `closerThan(adult, max + 1) && !closerThan(adult, min)`.
        if (5.0..17.0).contains(&d) {
            let speed = if ctx.is_in_water(owner) { 0.6 } else { 0.15 };
            memories.set_memory(MemoryModuleType::LookTarget, MemoryValue::Entity(id));
            memories.set_memory(
                MemoryModuleType::WalkTarget,
                MemoryValue::WalkTarget(WalkTarget {
                    target: PositionTracker::Entity(id),
                    speed_modifier: speed,
                    close_enough_dist: 4, // `UniformInt.min() - 1`
                }),
            );
        }
    }
    fn debug_name(&self) -> &'static str {
        "BabyFollowAdult"
    }
}

/// MC `StartAttacking(AxolotlAi::findNearestValidAttackTarget)` — one-shot:
/// adopt the NEAREST_ATTACKABLE as ATTACK_TARGET unless breeding.
struct StartAttackingBehavior;

impl Behavior for StartAttackingBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::AttackTarget, MemoryStatus::ValueAbsent),
            (MemoryModuleType::CantReachWalkTargetSince, MemoryStatus::Registered),
        ]
    }
    fn start(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext, _game_time: i64) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        // MC `AxolotlAi.findNearestValidAttackTarget`: empty while breeding.
        if ctx.is_breeding(ctx.entity()) {
            return;
        }
        let Some(MemoryValue::Entity(id)) = memories.get_memory(MemoryModuleType::NearestAttackable).cloned() else {
            return;
        };
        let target = Entity::from_raw(id);
        if !ctx.can_attack_type(ctx.entity(), target) {
            return;
        }
        memories.set_memory(MemoryModuleType::AttackTarget, MemoryValue::Entity(id));
        memories.erase_memory(MemoryModuleType::CantReachWalkTargetSince);
    }
    fn debug_name(&self) -> &'static str {
        "StartAttacking"
    }
}

/// MC `TryFindWater(6, 0.15)` — when dry, set a WALK_TARGET to the nearest
/// water (40-tick re-scan cooldown).
struct TryFindWaterBehavior {
    range: i32,
    speed: f32,
    cooldown_until: i64,
}

impl TryFindWaterBehavior {
    fn new(range: i32, speed: f32) -> Self {
        Self { range, speed, cooldown_until: 0 }
    }
}

impl Behavior for TryFindWaterBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::AttackTarget, MemoryStatus::ValueAbsent),
            (MemoryModuleType::WalkTarget, MemoryStatus::ValueAbsent),
            (MemoryModuleType::LookTarget, MemoryStatus::Registered),
        ]
    }
    fn can_still_use(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        true
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        let owner = ctx.entity();
        let Some(pos) = ctx.position(owner) else {
            return;
        };
        if ctx.is_in_water(owner) {
            return;
        }
        let gt = ctx.game_time;
        if gt < self.cooldown_until {
            return;
        }
        if let Some(spot) = ctx.find_water_spot(&Position::new(pos[0], pos[1], pos[2]), self.range) {
            memories.set_memory(MemoryModuleType::LookTarget, MemoryValue::BlockPos(spot));
            memories.set_memory(
                MemoryModuleType::WalkTarget,
                MemoryValue::WalkTarget(WalkTarget {
                    target: PositionTracker::BlockPos(spot),
                    speed_modifier: self.speed,
                    close_enough_dist: 0,
                }),
            );
        }
        // MC `mutablelong.setValue(j + 40L)`.
        self.cooldown_until = gt + 40;
    }
    fn debug_name(&self) -> &'static str {
        "TryFindWater"
    }
}

/// MC `GateBehavior(ORDERED, TRY_ALL)` — a behavior whose children all try
/// to start (in order) while the gate's entry conditions hold.
struct GateBehaviorCombinator {
    entry: &'static [(MemoryModuleType, MemoryStatus)],
    children: Vec<BehaviorControl>,
}

impl GateBehaviorCombinator {
    fn new(
        entry: &'static [(MemoryModuleType, MemoryStatus)],
        children: Vec<(Box<dyn Behavior>, i32)>,
    ) -> Self {
        Self {
            entry,
            children: children.into_iter().map(|(b, _)| BehaviorControl::new(b)).collect(),
        }
    }
}

impl Behavior for GateBehaviorCombinator {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        self.entry
    }
    fn can_still_use(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        self.children.iter().any(|c| c.status == BehaviorStatus::Running)
    }
    fn start(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext, game_time: i64) {
        for c in self.children.iter_mut() {
            if c.status == BehaviorStatus::Stopped {
                brain_try_start(c, memories, ctx, game_time);
            }
        }
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        for c in self.children.iter_mut() {
            if c.status == BehaviorStatus::Running {
                brain_tick_or_stop(c, memories, ctx);
            }
        }
    }
    fn stop(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        for c in self.children.iter_mut() {
            if c.status == BehaviorStatus::Running {
                c.status = BehaviorStatus::Stopped;
                c.behavior.stop(memories, ctx);
            }
        }
    }
    fn min_duration(&self) -> i32 {
        2_000_000_000 // MC `GateBehavior` has no timeout (BehaviorControl)
    }
    fn max_duration(&self) -> i32 {
        2_000_000_000
    }
    fn debug_name(&self) -> &'static str {
        "GateBehavior"
    }
}

/// MC `RandomStroll.swim(0.5)` / `RandomStroll.stroll(0.15, false)`.
struct RandomStrollBehavior {
    speed: f32,
    swim: bool,
}

impl RandomStrollBehavior {
    fn new(speed: f32, swim: bool) -> Self {
        Self { speed, swim }
    }
}

impl Behavior for RandomStrollBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[(MemoryModuleType::WalkTarget, MemoryStatus::ValueAbsent)]
    }
    fn check_extra_start_conditions(
        &mut self,
        _memories: &BrainMemories,
        ctx: &mut dyn BrainContext,
    ) -> bool {
        if self.swim {
            ctx.is_in_water(ctx.entity())
        } else {
            !ctx.is_in_water(ctx.entity())
        }
    }
    fn start(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext, _game_time: i64) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        let Some(pos) = ctx.position(ctx.entity()) else {
            return;
        };
        if let Some(spot) = ctx.random_stroll_spot(&Position::new(pos[0], pos[1], pos[2]), self.swim) {
            let bp = [spot[0].floor() as i32, spot[1].floor() as i32, spot[2].floor() as i32];
            memories.set_memory(
                MemoryModuleType::WalkTarget,
                MemoryValue::WalkTarget(WalkTarget {
                    target: PositionTracker::BlockPos(bp),
                    speed_modifier: self.speed,
                    close_enough_dist: 0,
                }),
            );
        }
    }
    fn min_duration(&self) -> i32 {
        120
    }
    fn max_duration(&self) -> i32 {
        120
    }
    fn debug_name(&self) -> &'static str {
        "RandomStroll"
    }
}

/// MC `SetWalkTargetFromLookTarget(canSetWalkTargetFromLookTarget,
/// getSpeedModifier, 3)` — walk to the LOOK_TARGET when it shares the
/// axolotl's water/air medium.
struct SetWalkTargetFromLookTargetBehavior {
    close_enough: i32,
}

impl SetWalkTargetFromLookTargetBehavior {
    fn new(close_enough: i32) -> Self {
        Self { close_enough }
    }
}

impl Behavior for SetWalkTargetFromLookTargetBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::WalkTarget, MemoryStatus::ValueAbsent),
            (MemoryModuleType::LookTarget, MemoryStatus::ValuePresent),
        ]
    }
    fn check_extra_start_conditions(
        &mut self,
        memories: &BrainMemories,
        ctx: &mut dyn BrainContext,
    ) -> bool {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return false;
        };
        let Some(tracker) = memories.get_memory(MemoryModuleType::LookTarget).cloned() else {
            return false;
        };
        let target = match tracker {
            MemoryValue::Entity(id) => ctx.position(Entity::from_raw(id)),
            MemoryValue::BlockPos(bp) => Some([bp[0] as f64 + 0.5, bp[1] as f64, bp[2] as f64 + 0.5]),
            _ => None,
        };
        let Some(target) = target else {
            return false;
        };
        // MC `canSetWalkTargetFromLookTarget`:
        // `isWaterAt(target) == isInWater()`.
        let target_in_water = ctx.is_water_at(
            target[0].floor() as i32,
            target[1].floor() as i32,
            target[2].floor() as i32,
        );
        target_in_water == ctx.is_in_water(ctx.entity())
    }
    fn start(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext, _game_time: i64) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        let Some(tracker) = memories.get_memory(MemoryModuleType::LookTarget).cloned() else {
            return;
        };
        let pos_tracker = match tracker {
            MemoryValue::Entity(id) => PositionTracker::Entity(id),
            MemoryValue::BlockPos(bp) => PositionTracker::BlockPos(bp),
            _ => return,
        };
        let speed = if ctx.is_in_water(ctx.entity()) { 0.5 } else { 0.15 };
        memories.set_memory(
            MemoryModuleType::WalkTarget,
            MemoryValue::WalkTarget(WalkTarget {
                target: pos_tracker,
                speed_modifier: speed,
                close_enough_dist: self.close_enough,
            }),
        );
    }
    fn debug_name(&self) -> &'static str {
        "SetWalkTargetFromLookTarget"
    }
}

/// MC `BehaviorBuilder.triggerIf(predicate)` — a no-op behavior that only
/// starts when the predicate holds (occupies a gate slot).
struct TriggerIfBehavior {
    pred: fn(&dyn BrainContext) -> bool,
}

impl Behavior for TriggerIfBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[]
    }
    fn check_extra_start_conditions(
        &mut self,
        _memories: &BrainMemories,
        ctx: &mut dyn BrainContext,
    ) -> bool {
        (self.pred)(ctx)
    }
    fn debug_name(&self) -> &'static str {
        "triggerIf"
    }
}

// ── FIGHT activity behaviors ──────────────────────────────────────────────

/// MC `StopAttackingIfTargetInvalid(Axolotl::onStopAttacking)` — when the
/// ATTACK_TARGET becomes invalid (dead / gone / unattackable) the callback
/// fires and the memory is erased.
struct StopAttackingIfTargetInvalidBehavior {
    on_stop: Box<dyn Fn(&mut BrainMemories, &mut dyn BrainContext, Entity) + Send + Sync>,
}

impl StopAttackingIfTargetInvalidBehavior {
    fn new(
        on_stop: impl Fn(&mut BrainMemories, &mut dyn BrainContext, Entity) + Send + Sync + 'static,
    ) -> Self {
        Self { on_stop: Box::new(on_stop) }
    }
}

impl Behavior for StopAttackingIfTargetInvalidBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::AttackTarget, MemoryStatus::ValuePresent),
            (MemoryModuleType::CantReachWalkTargetSince, MemoryStatus::Registered),
        ]
    }
    fn can_still_use(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        true
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let Some(MemoryValue::Entity(id)) = memories.get_memory(MemoryModuleType::AttackTarget).cloned() else {
            return;
        };
        let target = Entity::from_raw(id);
        let owner = ctx.entity();
        let valid = ctx.is_alive(target)
            && ctx.same_level(owner, target)
            && !ctx.is_spectator(target)
            && ctx.can_attack_type(owner, target);
        if !valid {
            (self.on_stop)(memories, ctx, target);
            memories.erase_memory(MemoryModuleType::AttackTarget);
        }
    }
    fn debug_name(&self) -> &'static str {
        "StopAttackingIfTargetInvalid"
    }
}

/// MC `Axolotl.onStopAttacking` — when a player killed the target within 20
/// blocks, extend Regeneration I (`100 + prev`, capped at 2400 ticks) and
/// clear Mining Fatigue.
fn axolotl_on_stop_attacking(_memories: &mut BrainMemories, ctx: &mut dyn BrainContext, target: Entity) {
    let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
        return;
    };
    let owner = ctx.entity();
    if ctx.is_alive(target) {
        return;
    }
    let Some(source) = ctx.last_damage_source(target) else {
        return;
    };
    let Some(attacker) = ctx.damage_source_entity(source) else {
        return;
    };
    if !ctx.is_player(attacker) {
        return;
    }
    if ctx.distance_sq(attacker, owner) > 400.0 {
        return;
    }
    let prev = ctx.effect_duration(owner, EffectType::Regeneration);
    let dur = (100 + prev).min(2400);
    ctx.effects.push((owner, EffectType::Regeneration, dur, 0));
    ctx.remove_effects.push((owner, EffectType::MiningFatigue));
}

/// MC `SetWalkTargetFromAttackTargetIfTargetOutOfReach(getSpeedModifierChasing)`
/// — chase at 0.6 (water) / 0.15 (land) while the target is out of melee
/// reach; erase the WALK_TARGET once close enough.
struct SetWalkTargetFromAttackTargetIfTargetOutOfReachBehavior;

impl Behavior for SetWalkTargetFromAttackTargetIfTargetOutOfReachBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::WalkTarget, MemoryStatus::Registered),
            (MemoryModuleType::LookTarget, MemoryStatus::Registered),
            (MemoryModuleType::AttackTarget, MemoryStatus::ValuePresent),
            (MemoryModuleType::NearestVisibleLivingEntities, MemoryStatus::Registered),
        ]
    }
    fn can_still_use(&mut self, _memories: &mut BrainMemories, _ctx: &mut dyn BrainContext) -> bool {
        true
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        let Some(MemoryValue::Entity(id)) = memories.get_memory(MemoryModuleType::AttackTarget).cloned() else {
            return;
        };
        let target = Entity::from_raw(id);
        let owner = ctx.entity();
        let visible = match memories.get_memory(MemoryModuleType::NearestVisibleLivingEntities) {
            Some(MemoryValue::NearestVisibleLivingEntities(n)) => n.contains_entity(ctx, target),
            _ => false,
        };
        let speed = if ctx.is_in_water(owner) { 0.6 } else { 0.15 };
        // MC `BehaviorUtils.isWithinAttackRange(mob, target, 1)` — reach
        // ≈ 2.0 + widths + 1 buffer; approximated as a 4-block sphere.
        let in_range = ctx.distance_sq(owner, target) <= 4.0 * 4.0;
        if visible && in_range {
            memories.erase_memory(MemoryModuleType::WalkTarget);
        } else {
            memories.set_memory(MemoryModuleType::LookTarget, MemoryValue::Entity(id));
            memories.set_memory(
                MemoryModuleType::WalkTarget,
                MemoryValue::WalkTarget(WalkTarget {
                    target: PositionTracker::Entity(id),
                    speed_modifier: speed,
                    close_enough_dist: 0,
                }),
            );
        }
    }
    fn debug_name(&self) -> &'static str {
        "SetWalkTargetFromAttackTargetIfTargetOutOfReach"
    }
}

/// MC `MeleeAttack.create(20)` — one-shot melee (2.0 damage) when the target
/// is within reach and visible; starts the ATTACK_COOLING_DOWN timer.
struct MeleeAttackBehavior {
    interval: i32,
    damage: f32,
}

impl MeleeAttackBehavior {
    fn new(interval: i32, damage: f32) -> Self {
        Self { interval, damage }
    }
}

impl Behavior for MeleeAttackBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::LookTarget, MemoryStatus::Registered),
            (MemoryModuleType::AttackTarget, MemoryStatus::ValuePresent),
            (MemoryModuleType::AttackCoolingDown, MemoryStatus::ValueAbsent),
            (MemoryModuleType::NearestVisibleLivingEntities, MemoryStatus::ValuePresent),
        ]
    }
    fn check_extra_start_conditions(
        &mut self,
        memories: &BrainMemories,
        ctx: &mut dyn BrainContext,
    ) -> bool {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return false;
        };
        let Some(MemoryValue::Entity(id)) = memories.get_memory(MemoryModuleType::AttackTarget) else {
            return false;
        };
        let target = Entity::from_raw(*id);
        let owner = ctx.entity();
        // MC `mob.isWithinMeleeAttackRange(target)` — reach ≈ 2.75 for a
        // 0.75-wide axolotl vs a ~0.5-wide fish.
        ctx.distance_sq(owner, target) <= 2.75 * 2.75
            && match memories.get_memory(MemoryModuleType::NearestVisibleLivingEntities) {
                Some(MemoryValue::NearestVisibleLivingEntities(n)) => n.contains_entity(ctx, target),
                _ => false,
            }
    }
    fn start(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext, _game_time: i64) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        let Some(MemoryValue::Entity(id)) = memories.get_memory(MemoryModuleType::AttackTarget).cloned() else {
            return;
        };
        let target = Entity::from_raw(id);
        memories.set_memory(MemoryModuleType::LookTarget, MemoryValue::Entity(id));
        memories.set_memory_with_expiry(
            MemoryModuleType::AttackCoolingDown,
            MemoryValue::Bool(true),
            self.interval as i64,
        );
        ctx.melee_hits.push((ctx.entity(), target, self.damage));
    }
    fn debug_name(&self) -> &'static str {
        "MeleeAttack"
    }
}

/// MC `EraseMemoryIf(BehaviorUtils::isBreeding, memory)`.
struct EraseMemoryIfBehavior {
    memory: MemoryModuleType,
    entry: &'static [(MemoryModuleType, MemoryStatus)],
}

impl EraseMemoryIfBehavior {
    /// FIGHT variant — erases ATTACK_TARGET while breeding.
    fn for_attack_target() -> Self {
        Self {
            memory: MemoryModuleType::AttackTarget,
            entry: &[(MemoryModuleType::AttackTarget, MemoryStatus::ValuePresent)],
        }
    }

    /// PLAY_DEAD variant — erases PLAY_DEAD_TICKS while breeding.
    fn for_play_dead_ticks() -> Self {
        Self {
            memory: MemoryModuleType::PlayDeadTicks,
            entry: &[(MemoryModuleType::PlayDeadTicks, MemoryStatus::ValuePresent)],
        }
    }
}

impl Behavior for EraseMemoryIfBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        self.entry
    }
    fn tick(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) {
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        if ctx.is_breeding(ctx.entity()) {
            memories.erase_memory(self.memory);
        }
    }
    fn debug_name(&self) -> &'static str {
        "EraseMemoryIf"
    }
}

// ── PLAY_DEAD activity behaviors ──────────────────────────────────────────

/// MC `PlayDead` — freeze (no walk/look targets) + Regeneration I for 200
/// ticks while PLAY_DEAD_TICKS counts down in water.
struct PlayDeadBehavior;

impl Behavior for PlayDeadBehavior {
    fn entry_condition(&self) -> &'static [(MemoryModuleType, MemoryStatus)] {
        &[
            (MemoryModuleType::PlayDeadTicks, MemoryStatus::ValuePresent),
            (MemoryModuleType::HurtByEntity, MemoryStatus::ValuePresent),
        ]
    }
    fn check_extra_start_conditions(
        &mut self,
        _memories: &BrainMemories,
        ctx: &mut dyn BrainContext,
    ) -> bool {
        ctx.is_in_water(ctx.entity())
    }
    fn can_still_use(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext) -> bool {
        ctx.is_in_water(ctx.entity())
            && memories.has_memory_value(MemoryModuleType::PlayDeadTicks)
    }
    fn start(&mut self, memories: &mut BrainMemories, ctx: &mut dyn BrainContext, _game_time: i64) {
        memories.erase_memory(MemoryModuleType::WalkTarget);
        memories.erase_memory(MemoryModuleType::LookTarget);
        let Some(ctx) = ctx.as_any_mut().downcast_mut::<SimBrainContext>() else {
            return;
        };
        // MC `PLAY_DEAD_TICKS` 200 — Regeneration I 200 ticks.
        ctx.effects.push((ctx.entity(), EffectType::Regeneration, 200, 0));
    }
    fn min_duration(&self) -> i32 {
        200
    }
    fn max_duration(&self) -> i32 {
        200
    }
    fn debug_name(&self) -> &'static str {
        "PlayDead"
    }
}

// ── the axolotl brain builder (MC `AxolotlAi.makeBrain`) ─────────────────

/// MC `AxolotlAi.makeBrain` — CORE / IDLE / FIGHT / PLAY_DEAD activities
/// with the axolotl's sensor set (NearestLivingEntities, NearestPlayers,
/// HurtBy, AxolotlAttackables, IsInWater, TemptingPlayer, Adult).
pub(super) fn axolotl_brain(rng: &mut JavaRandomLcg) -> Brain {
    let mut brain = Brain::new(
        &[
            MemoryModuleType::NearestLivingEntities,
            MemoryModuleType::NearestVisibleLivingEntities,
            MemoryModuleType::NearestVisiblePlayer,
            MemoryModuleType::NearestVisibleAttackablePlayer,
            MemoryModuleType::NearestVisibleAttackablePlayers,
            MemoryModuleType::LookTarget,
            MemoryModuleType::WalkTarget,
            MemoryModuleType::CantReachWalkTargetSince,
            MemoryModuleType::Path,
            MemoryModuleType::IsPanicking,
            MemoryModuleType::TemptationCooldownTicks,
            MemoryModuleType::IsTempted,
            MemoryModuleType::TemptingPlayer,
            MemoryModuleType::BreedTarget,
            MemoryModuleType::HurtBy,
            MemoryModuleType::HurtByEntity,
            MemoryModuleType::AttackTarget,
            MemoryModuleType::AttackCoolingDown,
            MemoryModuleType::NearestAttackable,
            MemoryModuleType::PlayDeadTicks,
            MemoryModuleType::HasHuntingCooldown,
            MemoryModuleType::NearestVisibleAdult,
        ],
        vec![
            Box::new(metavox_entity::NearestLivingEntitySensor),
            Box::new(metavox_entity::PlayerSensor),
            Box::new(metavox_entity::HurtBySensor),
            Box::new(metavox_entity::AxolotlAttackablesSensor),
            Box::new(metavox_entity::IsInWaterSensor),
            Box::new(metavox_entity::TemptingSensor::for_animal()),
            Box::new(metavox_entity::AdultSensor::new()),
        ],
        rng,
    );
    // CORE (MC `initCoreActivity`).
    brain.add_activity(
        Activity::Core,
        0,
        vec![
            Box::new(LookAtTargetSinkBehavior),
            Box::new(MoveToTargetSinkBehavior),
            Box::new(ValidatePlayDeadBehavior),
            Box::new(CountDownCooldownTicksBehavior),
        ],
    );
    // IDLE (MC `initIdleActivity` — explicit priorities 0..4, two at 3).
    brain.add_activity_with_conditions(
        Activity::Idle,
        vec![
            (0, Box::new(SetEntityLookTargetSometimesBehavior::new(6.0, 30, 60))),
            (1, Box::new(AnimalMakeLoveBehavior::new(0.2, 2))),
            (
                2,
                Box::new(RunOneBehavior::new(vec![
                    (Box::new(FollowTemptationBehavior), 1),
                    (Box::new(BabyFollowAdultBehavior), 1),
                ])),
            ),
            (3, Box::new(StartAttackingBehavior)),
            (3, Box::new(TryFindWaterBehavior::new(6, 0.15))),
            (
                4,
                Box::new(GateBehaviorCombinator::new(
                    &[(MemoryModuleType::WalkTarget, MemoryStatus::ValueAbsent)],
                    vec![
                        (Box::new(RandomStrollBehavior::new(0.5, true)), 2),
                        (Box::new(RandomStrollBehavior::new(0.15, false)), 2),
                        (Box::new(SetWalkTargetFromLookTargetBehavior::new(3)), 3),
                        (
                            Box::new(TriggerIfBehavior {
                                pred: |ctx| ctx.is_in_water(ctx.entity()),
                            }),
                            5,
                        ),
                        (
                            Box::new(TriggerIfBehavior {
                                pred: |ctx| {
                                    ctx.as_any()
                                        .downcast_ref::<SimBrainContext>()
                                        .map(|c| c.on_ground(c.entity))
                                        .unwrap_or(false)
                                },
                            }),
                            5,
                        ),
                    ],
                )),
            ),
        ],
        Vec::new(),
    );
    // FIGHT (MC `initFightActivity` — requires ATTACK_TARGET, erases it on
    // leaving).
    brain.add_activity_and_remove_memory_when_stopped(
        Activity::Fight,
        0,
        vec![
            Box::new(StopAttackingIfTargetInvalidBehavior::new(axolotl_on_stop_attacking)),
            Box::new(SetWalkTargetFromAttackTargetIfTargetOutOfReachBehavior),
            Box::new(MeleeAttackBehavior::new(20, 2.0)),
            Box::new(EraseMemoryIfBehavior::for_attack_target()),
        ],
        MemoryModuleType::AttackTarget,
    );
    // PLAY_DEAD (MC `initPlayDeadActivity` — requires PLAY_DEAD_TICKS,
    // erases it on leaving).
    brain.add_activity_and_remove_memories_when_stopped(
        Activity::PlayDead,
        vec![
            (0, Box::new(PlayDeadBehavior)),
            (1, Box::new(EraseMemoryIfBehavior::for_play_dead_ticks())),
        ],
        vec![(MemoryModuleType::PlayDeadTicks, MemoryStatus::ValuePresent)],
        vec![MemoryModuleType::PlayDeadTicks],
    );
    brain.set_core_activities(&[Activity::Core]);
    brain.set_default_activity(Activity::Idle);
    brain.use_default_activity();
    brain
}

// ── shulker attach-face helpers (MC `Shulker.canStayAt` /
// `findAttachableSurface`) ─────────────────────────────────────────────────

/// MC `Direction` unit vectors in ordinal order (DOWN, UP, NORTH, SOUTH,
/// WEST, EAST) — the shulker's `DATA_ATTACH_FACE_ID` values.
pub(super) const SHULKER_FACE_DIRS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

/// MC `Shulker.canStayAt(blockPos, direction)` — the shulker's own block is
/// empty and the block on the attach face is solid. (The MC AABB-collision
/// half is approximated by the empty-own-block check.)
pub(super) fn shulker_can_stay_at(sw: &SharedWorld, bp: &[i32; 3], face: u8) -> bool {
    let dir = SHULKER_FACE_DIRS[(face as usize) % 6];
    sw.world.block_at(bp[0], bp[1], bp[2]).is_air()
        && !sw.world.block_at(bp[0] + dir[0], bp[1] + dir[1], bp[2] + dir[2]).is_air()
}

/// MC `Shulker.findAttachableSurface` — the first direction (ordinal order)
/// the shulker can attach to.
pub(super) fn shulker_find_attachable_surface(sw: &SharedWorld, bp: &[i32; 3]) -> Option<u8> {
    for face in 0..6u8 {
        if shulker_can_stay_at(sw, bp, face) {
            return Some(face);
        }
    }
    None
}

/// MC `Direction.getAxis().ordinal()` for an attach face — the axis the
/// shulker bullet's initial flight avoids (0 = X, 1 = Y, 2 = Z).
pub(super) fn shulker_attach_axis(face: u8) -> Option<usize> {
    match face {
        0 | 1 => Some(1), // DOWN / UP → Y
        2 | 3 => Some(2), // NORTH / SOUTH → Z
        4 | 5 => Some(0), // WEST / EAST → X
        _ => None,
    }
}

impl SimState {
    /// MC `Brain.tick` for brain-driven mobs (axolotls). Runs in the same
    /// server-AI phase as the legacy goal loop (`customServerAiStep` →
    /// `brain.tick`), before `tick_mob_ai` so the brain's staged velocity
    /// lands in the world `Velocity` component that the movement pass then
    /// applies (the gated legacy axolotl branch passes it through).
    pub(super) fn tick_brains(&mut self) {
        use metavox_entity::Activity;
        let brain_entities: Vec<Entity> = self
            .entity_world
            .world
            .query::<Brain>()
            .map(|(e, _)| e)
            .collect();
        for e in brain_entities {
            let Some(brain) = self.entity_world.world.remove::<Brain>(e) else {
                continue;
            };
            let Some(etype) = self.entity_world.world.get::<EntityType>(e).copied() else {
                self.entity_world.world.insert(e, brain);
                continue;
            };
            let shared = Arc::clone(&self.shared_world);
            let game_time = self.game_time as i64;
            let rng = self.level_random.clone();
            let difficulty = self.combat_difficulty();
            let mut ctx = SimBrainContext {
                world: &mut self.entity_world.world as *mut metavox_entity::World,
                shared_world: shared,
                entity: e,
                game_time,
                rng,
                difficulty,
                velocity: None,
                look_yaws: Vec::new(),
                melee_hits: Vec::new(),
                effects: Vec::new(),
                remove_effects: Vec::new(),
                request_default_activity: false,
            };
            let mut brain = brain;
            brain.tick(&mut ctx);
            // MC `AxolotlAi.updateActivity` — runs after the brain tick in
            // the axolotl's `customServerAiStep`.
            if etype == EntityType::Axolotl {
                let activity = brain.get_active_non_core_activity();
                if activity != Some(Activity::PlayDead) {
                    brain.set_active_activity_to_first_valid(&[
                        Activity::PlayDead,
                        Activity::Fight,
                        Activity::Idle,
                    ]);
                    // MC `HAS_HUNTING_COOLDOWN` 2400 after leaving FIGHT.
                    if activity == Some(Activity::Fight)
                        && brain.get_active_non_core_activity() != Some(Activity::Fight)
                    {
                        brain.set_memory_with_expiry(
                            MemoryModuleType::HasHuntingCooldown,
                            MemoryValue::Bool(true),
                            2400,
                        );
                    }
                }
            }
            if ctx.request_default_activity {
                brain.use_default_activity();
            }
            // Mirror the brain's ATTACK_TARGET to `ai.target` (the legacy
            // `navigation_step` reads it for steering).
            let attack_target = match brain.get_memory(MemoryModuleType::AttackTarget) {
                Some(MemoryValue::Entity(id)) => Some(Entity::from_raw(*id)),
                _ => None,
            };
            // Drop the context (releases the world borrow) before applying
            // the staged outputs.
            let SimBrainContext {
                velocity,
                look_yaws,
                melee_hits,
                effects,
                remove_effects,
                ..
            } = ctx;
            if let Some(ai) = self.entity_world.world.get_mut::<metavox_entity::MobAi>(e) {
                ai.target = attack_target;
            }
            self.entity_world.world.insert(e, brain);
            if let Some(vel) = velocity {
                let alive = self
                    .entity_world
                    .world
                    .get::<Health>(e)
                    .map(|h| !h.is_dead())
                    .unwrap_or(false);
                if alive {
                    self.entity_world.world.insert(e, vel);
                }
            }
            for (t, yaw) in look_yaws {
                if let Some(anim) = self.entity_world.world.get_mut::<metavox_entity::WalkAnim>(t) {
                    // MC `LookAtTargetSink` yMaxRotSpeed 45°/tick.
                    anim.body_rot = metavox_entity::rotate_towards(anim.body_rot, yaw, 45.0);
                }
            }
            for (attacker, target, dmg) in melee_hits {
                let src = self
                    .entity_world
                    .world
                    .get::<Position>(attacker)
                    .map(|p| (p.x, p.z));
                let is_player_target = self
                    .entity_world
                    .world
                    .get::<EntityType>(target)
                    .map(|t| *t == EntityType::Player)
                    .unwrap_or(false);
                if is_player_target {
                    self.damage_player(
                        target,
                        dmg,
                        metavox_entity::DamageSource::Mob { attacker },
                        src,
                    );
                } else {
                    self.damage_mob(
                        target,
                        dmg,
                        metavox_entity::DamageSource::Mob { attacker },
                        src,
                    );
                }
            }
            for (t, effect, dur, amp) in effects {
                let mut fx = self
                    .entity_world
                    .world
                    .get::<metavox_entity::ActiveEffects>(t)
                    .cloned()
                    .unwrap_or_default();
                fx.add(metavox_entity::EffectInstance::new(effect, dur, amp));
                self.entity_world.world.insert(t, fx);
            }
            for (t, effect) in remove_effects {
                if let Some(fx) = self
                    .entity_world
                    .world
                    .get_mut::<metavox_entity::ActiveEffects>(t)
                {
                    fx.remove(effect);
                }
            }
        }
    }
}
