//! Raid system — engine-side of MC `net.minecraft.world.entity.raid`
//! (`Raids` + `Raid` + `Raider`), driven by the POI village map and the
//! `BadOmen`/`RaidOmen` effect hooks in the server tick.

use std::collections::{HashMap, HashSet};

use metavox_audio::SoundEvent;
use metavox_entity::{
    ActiveEffects, Difficulty, EffectInstance, EffectType, Entity, EntityType, Health,
    JavaRandom, JavaRandomLcg, MarkedForRemoval, MobAi, Position, RaiderState, World,
};
use metavox_worldgen::blocks;

use super::{GameMode, RideGraphAdapter, SimState, ZombieSpawnMode};
use super::poi::PoiType;

// ── Constants (Raid.java) ────────────────────────────────────────────────────

const ALLOW_SPAWNING_WITHIN_VILLAGE_SECONDS_THRESHOLD: i32 = 7;
const SECTION_RADIUS_FOR_FINDING_NEW_VILLAGE_CENTER: i32 = 2;
const RAID_TIMEOUT_TICKS: i64 = 48000;
const NUM_SPAWN_ATTEMPTS: i32 = 5;
const POST_RAID_TICK_LIMIT: i32 = 40;
const DEFAULT_PRE_RAID_TICKS: i32 = 300;
const MAX_NO_ACTION_TIME: i32 = 2400;
const MAX_CELEBRATION_TICKS: i32 = 600;
const OUTSIDE_RAID_BOUNDS_TIMEOUT: i32 = 30;
const DEFAULT_MAX_RAID_OMEN_LEVEL: i32 = 5;
const LOW_MOB_THRESHOLD: i32 = 2;
const HERO_OF_THE_VILLAGE_DURATION: i32 = 48000;
const VALID_RAID_RADIUS_SQR: f64 = 9216.0;
const RAID_REMOVAL_THRESHOLD_SQR: f64 = 12544.0;

/// MC `Raid.RaidStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaidStatus {
    Ongoing,
    Victory,
    Loss,
    Stopped,
}

/// MC `Raid.RaiderType` — the per-wave spawn table (`VALUES` order and the
/// `spawnsPerWaveBeforeBonus` arrays transcribed from Raid.java:876-888).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RaiderType {
    Vindicator,
    Evoker,
    Pillager,
    Witch,
    Ravager,
}

impl RaiderType {
    const VALUES: [RaiderType; 5] = [
        RaiderType::Vindicator,
        RaiderType::Evoker,
        RaiderType::Pillager,
        RaiderType::Witch,
        RaiderType::Ravager,
    ];

    fn entity_type(self) -> EntityType {
        match self {
            RaiderType::Vindicator => EntityType::Vindicator,
            RaiderType::Evoker => EntityType::Evoker,
            RaiderType::Pillager => EntityType::Pillager,
            RaiderType::Witch => EntityType::Witch,
            RaiderType::Ravager => EntityType::Ravager,
        }
    }

    fn ordinal(self) -> usize {
        match self {
            RaiderType::Vindicator => 0,
            RaiderType::Evoker => 1,
            RaiderType::Pillager => 2,
            RaiderType::Witch => 3,
            RaiderType::Ravager => 4,
        }
    }

    /// MC `PatrollingMonster.canBeLeader` (default true); Witch and Ravager
    /// override it to false.
    fn can_be_leader(self) -> bool {
        !matches!(self, RaiderType::Witch | RaiderType::Ravager)
    }

    /// MC `spawnsPerWaveBeforeBonus` (index 0 unused).
    fn spawns_per_wave_before_bonus(self) -> [i32; 8] {
        match self {
            RaiderType::Vindicator => [0, 0, 2, 0, 1, 4, 2, 5],
            RaiderType::Evoker => [0, 0, 0, 0, 0, 1, 1, 2],
            RaiderType::Pillager => [0, 4, 3, 3, 4, 4, 4, 2],
            RaiderType::Witch => [0, 0, 0, 0, 3, 0, 0, 1],
            RaiderType::Ravager => [0, 0, 0, 1, 0, 1, 0, 2],
        }
    }
}

/// The engine's `Raid` — one active raid (MC Raid.java). The boss-bar state
/// (`boss_visible`/`boss_progress`/`boss_name`) mirrors the `ServerBossEvent`.
pub struct Raid {
    center: [i32; 3],
    started: bool,
    total_health: f32,
    raid_omen_level: i32,
    active: bool,
    groups_spawned: i32,
    post_raid_ticks: i32,
    raid_cooldown_ticks: i32,
    random: JavaRandomLcg,
    num_groups: i32,
    status: RaidStatus,
    celebration_ticks: i32,
    wave_spawn_pos: Option<[i32; 3]>,
    group_leaders: HashMap<i32, Entity>,
    group_raiders: HashMap<i32, HashSet<Entity>>,
    heroes_of_the_village: HashSet<Entity>,
    players: Vec<Entity>,
    ticks_active: i64,
    boss_visible: bool,
    boss_progress: f32,
    boss_name: String,
}

impl Raid {
    pub fn new(center: [i32; 3], difficulty: Difficulty) -> Self {
        Self {
            center,
            started: false,
            total_health: 0.0,
            raid_omen_level: 0,
            active: true,
            groups_spawned: 0,
            post_raid_ticks: 0,
            raid_cooldown_ticks: DEFAULT_PRE_RAID_TICKS,
            random: JavaRandomLcg::new(0),
            num_groups: Self::get_num_groups(difficulty),
            status: RaidStatus::Ongoing,
            celebration_ticks: 0,
            wave_spawn_pos: None,
            group_leaders: HashMap::new(),
            group_raiders: HashMap::new(),
            heroes_of_the_village: HashSet::new(),
            players: Vec::new(),
            ticks_active: 0,
            boss_visible: true,
            boss_progress: 0.0,
            boss_name: "Raid".to_string(),
        }
    }

    /// MC `Raid.tick` (Raid.java:285-447) — transcribed branch by branch.
    pub fn tick(&mut self, sim: &mut SimState, id: u32) {
        if self.is_stopped() {
            return;
        }
        if self.status == RaidStatus::Ongoing {
            let was_active = self.active;
            self.active = SimState::has_chunks_at(
                &sim.shared_world,
                self.center[0],
                self.center[2],
                self.center[0],
                self.center[2],
            );
            if sim.combat_difficulty() == Difficulty::Peaceful {
                self.stop();
                return;
            }
            if was_active != self.active {
                self.boss_visible = self.active;
            }
            if !self.active {
                return;
            }
            if !sim.poi.is_village(self.center[0], self.center[1], self.center[2]) {
                self.move_raid_center_to_nearby_village_section(sim);
            }
            if !sim.poi.is_village(self.center[0], self.center[1], self.center[2]) {
                if self.groups_spawned > 0 {
                    self.status = RaidStatus::Loss;
                } else {
                    self.stop();
                }
            }
            self.ticks_active += 1;
            if self.ticks_active >= RAID_TIMEOUT_TICKS {
                self.stop();
                return;
            }
            let total_raiders_alive = self.get_total_raiders_alive();
            if total_raiders_alive == 0 && self.has_more_waves() {
                if self.raid_cooldown_ticks > 0 {
                    let has_wave_pos = self.wave_spawn_pos.is_some();
                    let mut refresh = !has_wave_pos && self.raid_cooldown_ticks % 5 == 0;
                    if has_wave_pos {
                        if let Some(wp) = self.wave_spawn_pos {
                            if !self.is_position_entity_ticking(sim, wp) {
                                refresh = true;
                            }
                        }
                    }
                    if refresh {
                        self.wave_spawn_pos = self.get_valid_spawn_pos(sim);
                    }
                    if self.raid_cooldown_ticks == 300 || self.raid_cooldown_ticks % 20 == 0 {
                        self.update_players(sim, id);
                    }
                    self.raid_cooldown_ticks -= 1;
                    self.boss_progress =
                        ((300 - self.raid_cooldown_ticks) as f32 / 300.0).clamp(0.0, 1.0);
                } else if self.raid_cooldown_ticks == 0 && self.groups_spawned > 0 {
                    self.raid_cooldown_ticks = 300;
                    self.boss_name = "Raid".to_string();
                    return;
                }
            }
            if self.ticks_active % 20 == 0 {
                self.update_players(sim, id);
                self.update_raiders(sim);
                if total_raiders_alive > 0 {
                    if total_raiders_alive <= LOW_MOB_THRESHOLD {
                        self.boss_name =
                            format!("Raid - {} raiders remaining", total_raiders_alive);
                    } else {
                        self.boss_name = "Raid".to_string();
                    }
                } else {
                    self.boss_name = "Raid".to_string();
                }
            }
            let mut sound_played = false;
            let mut fails = 0;
            while self.should_spawn_group() {
                let blockpos = match self.wave_spawn_pos {
                    Some(pos) => Some(pos),
                    None => self.find_random_spawn_pos(sim, 20),
                };
                if let Some(pos) = blockpos {
                    self.started = true;
                    self.spawn_group(sim, id, pos);
                    if !sound_played {
                        self.play_sound(sim, pos);
                        sound_played = true;
                    }
                } else {
                    fails += 1;
                }
                if fails > NUM_SPAWN_ATTEMPTS {
                    self.stop();
                    break;
                }
            }
            if self.is_started() && !self.has_more_waves() && total_raiders_alive == 0 {
                if self.post_raid_ticks < POST_RAID_TICK_LIMIT {
                    self.post_raid_ticks += 1;
                } else {
                    self.status = RaidStatus::Victory;
                    let heroes: Vec<Entity> = self.heroes_of_the_village.iter().copied().collect();
                    for hero in heroes {
                        // MC: `entity instanceof LivingEntity` (has Health) &&
                        // `!entity.isSpectator()`.
                        if sim.entity_world.world.get::<Health>(hero).is_some()
                            && sim.game_mode != GameMode::Spectator
                        {
                            // MC `Raid` victory (Raid.java:417): RAID_WIN per
                            // Hero of the Village recipient.
                            sim.stats.award("custom", "raid_win", 1);
                            if let Some(fx) = sim.entity_world.world.get_mut::<ActiveEffects>(hero)
                            {
                                fx.add(EffectInstance::new(
                                    EffectType::HeroOfTheVillage,
                                    HERO_OF_THE_VILLAGE_DURATION,
                                    self.raid_omen_level - 1,
                                ));
                            }
                        }
                    }
                }
            }
        } else if self.is_over() {
            self.celebration_ticks += 1;
            if self.celebration_ticks >= MAX_CELEBRATION_TICKS {
                self.stop();
                return;
            }
            if self.celebration_ticks % 20 == 0 {
                self.update_players(sim, id);
                self.boss_visible = true;
                if self.is_victory() {
                    self.boss_progress = 0.0;
                    self.boss_name = "Raid Victory".to_string();
                } else {
                    self.boss_name = "Raid Defeat".to_string();
                }
            }
        }
    }

    /// MC `moveRaidCenterToNearbyVillageSection` — nearest village section
    /// center within a 5×5×5 section cube.
    fn move_raid_center_to_nearby_village_section(&mut self, sim: &mut SimState) {
        let sx = self.center[0].div_euclid(16);
        let sy = self.center[1].div_euclid(16);
        let sz = self.center[2].div_euclid(16);
        let mut best: Option<([i32; 3], f64)> = None;
        for dx in -SECTION_RADIUS_FOR_FINDING_NEW_VILLAGE_CENTER..=SECTION_RADIUS_FOR_FINDING_NEW_VILLAGE_CENTER
        {
            for dy in -SECTION_RADIUS_FOR_FINDING_NEW_VILLAGE_CENTER..=SECTION_RADIUS_FOR_FINDING_NEW_VILLAGE_CENTER
            {
                for dz in -SECTION_RADIUS_FOR_FINDING_NEW_VILLAGE_CENTER..=SECTION_RADIUS_FOR_FINDING_NEW_VILLAGE_CENTER
                {
                    let c = [(sx + dx) * 16 + 8, (sy + dy) * 16 + 8, (sz + dz) * 16 + 8];
                    if sim.poi.is_village(c[0], c[1], c[2]) {
                        let d = dist_sqr(c, self.center);
                        if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                            best = Some((c, d));
                        }
                    }
                }
            }
        }
        if let Some((c, _)) = best {
            self.center = c;
        }
    }

    /// MC `getValidSpawnPos` — `findRandomSpawnPos(level, 8)`.
    fn get_valid_spawn_pos(&mut self, sim: &mut SimState) -> Option<[i32; 3]> {
        self.find_random_spawn_pos(sim, 8)
    }

    /// MC `findRandomSpawnPos` (Raid.java:703-728) — the cooldown-scaled ring
    /// scan; `serverlevel.random` = `sim.level_random`.
    fn find_random_spawn_pos(&mut self, sim: &mut SimState, attempts: i32) -> Option<[i32; 3]> {
        let j = self.raid_cooldown_ticks / 20;
        let f = 0.22 * j as f32 - 0.24;
        let f1 = sim.level_random.next_float() * 6.2831855;
        for k in 0..attempts {
            let f2 = f1 + 3.1415927 * k as f32 / 8.0;
            let l = self.center[0]
                + ((f2 as f64).cos() * 32.0 * f as f64).floor() as i32
                + sim.level_random.next_int(3) * (f as f64).floor() as i32;
            let i1 = self.center[2]
                + ((f2 as f64).sin() * 32.0 * f as f64).floor() as i32
                + sim.level_random.next_int(3) * (f as f64).floor() as i32;
            let j1 = {
                let sw = sim.shared_world.read().unwrap();
                sw.heightmap.height_at(l, i1)
            };
            if (j1 - self.center[1]).abs() <= 96 {
                if !sim.poi.is_village(l, j1, i1) || j <= ALLOW_SPAWNING_WITHIN_VILLAGE_SECONDS_THRESHOLD
                {
                    if SimState::has_chunks_at(&sim.shared_world, l - 10, i1 - 10, l + 10, i1 + 10)
                        && self.is_position_entity_ticking(sim, [l, j1, i1])
                        && (self.ravager_spawn_placement_ok(sim, [l, j1, i1])
                            || self.snow_spawn_placement_ok(sim, [l, j1, i1]))
                    {
                        return Some([l, j1, i1]);
                    }
                }
            }
        }
        None
    }

    /// MC `Level.isPositionEntityTicking` — the chunk at `pos` and its
    /// 2-chunk radius are entity-ticking (loaded).
    fn is_position_entity_ticking(&self, sim: &SimState, pos: [i32; 3]) -> bool {
        let cx = pos[0].div_euclid(16);
        let cz = pos[2].div_euclid(16);
        let sw = sim.shared_world.read().unwrap();
        for dx in -2..=2 {
            for dz in -2..=2 {
                if !sw.world.contains_column(cx + dx, cz + dz) {
                    return false;
                }
            }
        }
        true
    }

    /// MC `RAVAGER_SPAWN_PLACEMENT_TYPE.isSpawnPositionOk` — `ON_GROUND`:
    /// solid below, non-solid at and above.
    fn ravager_spawn_placement_ok(&self, sim: &SimState, pos: [i32; 3]) -> bool {
        let sw = sim.shared_world.read().unwrap();
        let below = sw.world.block_at(pos[0], pos[1] - 1, pos[2]);
        let at = sw.world.block_at(pos[0], pos[1], pos[2]);
        let above = sw.world.block_at(pos[0], pos[1] + 1, pos[2]);
        SimState::is_solid_full(below.block_id.0)
            && !SimState::is_solid_full(at.block_id.0)
            && !SimState::is_solid_full(above.block_id.0)
    }

    /// MC `blockState.below().is(Blocks.SNOW) && blockState.isAir()`.
    fn snow_spawn_placement_ok(&self, sim: &SimState, pos: [i32; 3]) -> bool {
        let sw = sim.shared_world.read().unwrap();
        sw.world.block_at(pos[0], pos[1] - 1, pos[2]).block_id == blocks::SNOW
            && sw.world.block_at(pos[0], pos[1], pos[2]).block_id == blocks::AIR
    }

    /// MC `spawnGroup` (Raid.java:551-615). The inner `while(true)` breaks on
    /// a failed creation, moving on to the next raider type.
    fn spawn_group(&mut self, sim: &mut SimState, id: u32, blockpos: [i32; 3]) {
        let mut leader_set = false;
        let wave = self.groups_spawned + 1;
        self.total_health = 0.0;
        let difficulty = sim.combat_difficulty();
        let bonus = self.should_spawn_bonus_group();
        for ty in RaiderType::VALUES {
            let count = self.get_default_num_spawns(ty, wave, bonus)
                + self.get_potential_bonus_spawns(ty, wave, difficulty, bonus);
            let mut ravagers = 0;
            let mut spawned = 0;
            loop {
                if spawned < count {
                    let mob = sim.spawn_mob(
                        ty.entity_type(),
                        Position::new(
                            blockpos[0] as f64 + 0.5,
                            blockpos[1] as f64 + 1.0,
                            blockpos[2] as f64 + 0.5,
                        ),
                        0.0,
                        ZombieSpawnMode::Natural,
                    );
                    if let Some(raider) = mob {
                        if !leader_set && ty.can_be_leader() {
                            if let Some(ai) = sim.entity_world.world.get_mut::<MobAi>(raider) {
                                ai.patrol_leader = true;
                            }
                            self.set_leader(wave, raider);
                            leader_set = true;
                        }
                        self.join_raid(&mut sim.entity_world.world, id, wave, raider, Some(blockpos), false);
                        if ty.entity_type() == EntityType::Ravager {
                            // MC: the rider type is chosen before `++i1` —
                            // the first ravager of a hard wave rides an
                            // evoker, the rest vindicators.
                            let rider_type = if wave == Self::get_num_groups(Difficulty::Normal) {
                                Some(EntityType::Pillager)
                            } else if wave >= Self::get_num_groups(Difficulty::Hard) {
                                if ravagers == 0 {
                                    Some(EntityType::Evoker)
                                } else {
                                    Some(EntityType::Vindicator)
                                }
                            } else {
                                None
                            };
                            ravagers += 1;
                            if let Some(rtype) = rider_type {
                                if let Some(rider) = sim.spawn_mob(
                                    rtype,
                                    Position::new(
                                        blockpos[0] as f64 + 0.5,
                                        blockpos[1] as f64 + 0.5,
                                        blockpos[2] as f64 + 0.5,
                                    ),
                                    0.0,
                                    ZombieSpawnMode::Natural,
                                ) {
                                    self.join_raid(&mut sim.entity_world.world, id, wave, rider, Some(blockpos), false);
                                    let mut graph = RideGraphAdapter {
                                        world: &mut sim.entity_world.world,
                                        shift_key_down: false,
                                    };
                                    metavox_entity::start_riding_with(
                                        &mut graph,
                                        rider.id(),
                                        raider.id(),
                                        false,
                                    );
                                }
                            }
                        }
                        spawned += 1;
                        continue;
                    }
                }
                break;
            }
        }
        self.wave_spawn_pos = None;
        self.groups_spawned += 1;
        self.update_bossbar(&sim.entity_world.world);
    }

    /// MC `joinRaid` — `addWaveMob` + `Raider` raid fields. The engine's
    /// `spawn_mob` already placed and finalized the mob, so the `!skip &&
    /// pos.is_some()` branch only re-runs `applyRaidBuffs`.
    pub fn join_raid(
        &mut self,
        world: &mut World,
        id: u32,
        wave: i32,
        raider: Entity,
        pos: Option<[i32; 3]>,
        skip: bool,
    ) {
        if self.add_wave_mob(world, wave, raider) {
            if let Some(st) = world.get_mut::<RaiderState>(raider) {
                st.raid = Some(id);
                st.wave = wave;
                st.can_join_raid = true;
                st.ticks_outside_raid = 0;
            }
            if !skip && pos.is_some() {
                self.apply_raid_buffs(world, wave, raider);
            }
        }
    }

    /// MC `applyRaidBuffs` (Vindicator iron axe / enchant rolls / empty for
    /// the rest). The engine has no mob equipment or enchantments, so all
    /// observable effects are no-ops.
    fn apply_raid_buffs(&mut self, _world: &mut World, _wave: i32, _raider: Entity) {}

    /// MC `addWaveMob(level, wave, raider, true)` — dedup by identity, then
    /// unconditional health add.
    fn add_wave_mob(&mut self, world: &World, wave: i32, raider: Entity) -> bool {
        {
            let set = self.group_raiders.entry(wave).or_default();
            if let Some(&existing) = set.iter().find(|&&e| e == raider) {
                set.remove(&existing);
                set.insert(raider);
            }
            set.insert(raider);
        }
        let health = world.get::<Health>(raider).map(|h| h.current).unwrap_or(0.0);
        self.total_health += health;
        self.update_bossbar(world);
        true
    }

    /// MC `removeFromRaid`.
    pub fn remove_from_raid(&mut self, world: &mut World, raider: Entity, subtract: bool) {
        let wave = world
            .get::<RaiderState>(raider)
            .map(|s| s.wave)
            .unwrap_or(0);
        let removed = match self.group_raiders.get_mut(&wave) {
            Some(set) => set.remove(&raider),
            None => false,
        };
        if removed {
            if subtract {
                if let Some(h) = world.get::<Health>(raider) {
                    self.total_health -= h.current;
                }
            }
            if let Some(st) = world.get_mut::<RaiderState>(raider) {
                st.raid = None;
            }
            self.update_bossbar(world);
        }
    }

    /// MC `updateBossbar` — `clamp(living/total, 0, 1)`; the engine guards
    /// the MC NaN case (`0 / 0`).
    pub fn update_bossbar(&mut self, world: &World) {
        if self.total_health <= 0.0 {
            self.boss_progress = 0.0;
            return;
        }
        self.boss_progress = (self.get_health_of_living_raiders(world) / self.total_health)
            .clamp(0.0, 1.0);
    }

    /// MC `getHealthOfLivingRaiders` — every raider's current health summed.
    fn get_health_of_living_raiders(&self, world: &World) -> f32 {
        let mut f = 0.0;
        for set in self.group_raiders.values() {
            for &raider in set.iter() {
                if let Some(h) = world.get::<Health>(raider) {
                    f += h.current;
                }
            }
        }
        f
    }

    /// MC `updateRaiders` (Raid.java:484-527) — cull dead/out-of-bounds
    /// raiders and count up `ticksOutsideRaid`.
    fn update_raiders(&mut self, sim: &mut SimState) {
        let mut to_remove: Vec<Entity> = Vec::new();
        let mut to_inc: Vec<(Entity, i32)> = Vec::new();
        for set in self.group_raiders.values() {
            for &raider in set.iter() {
                let pos = sim.entity_world.world.get::<Position>(raider).copied();
                let removed = sim.entity_world.world.get::<MarkedForRemoval>(raider).is_some()
                    || pos.is_none()
                    || sim
                        .entity_world
                        .world
                        .get::<Health>(raider)
                        .map(|h| h.is_dead())
                        .unwrap_or(false);
                let blockpos = pos.map(|p| [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32]);
                let inside = !removed
                    && blockpos
                        .map(|b| dist_sqr(self.center, b) < RAID_REMOVAL_THRESHOLD_SQR)
                        .unwrap_or(false);
                if !inside {
                    to_remove.push(raider);
                    continue;
                }
                let (tick_count, no_action_time) = sim
                    .entity_world
                    .world
                    .get::<MobAi>(raider)
                    .map(|a| (a.tick_count, a.no_action_time))
                    .unwrap_or((0, 0));
                if tick_count > 600 {
                    let bp = blockpos.unwrap();
                    if !sim.poi.is_village(bp[0], bp[1], bp[2]) && no_action_time > MAX_NO_ACTION_TIME
                    {
                        let next = sim
                            .entity_world
                            .world
                            .get::<RaiderState>(raider)
                            .map(|s| s.ticks_outside_raid + 1)
                            .unwrap_or(1);
                        to_inc.push((raider, next));
                    }
                    let outside = sim
                        .entity_world
                        .world
                        .get::<RaiderState>(raider)
                        .map(|s| s.ticks_outside_raid >= OUTSIDE_RAID_BOUNDS_TIMEOUT)
                        .unwrap_or(false);
                    if outside {
                        to_remove.push(raider);
                    }
                }
            }
        }
        for (raider, ticks) in to_inc {
            if let Some(st) = sim.entity_world.world.get_mut::<RaiderState>(raider) {
                st.ticks_outside_raid = ticks;
            }
        }
        for raider in to_remove {
            let wave = sim
                .entity_world
                .world
                .get::<RaiderState>(raider)
                .map(|s| s.wave)
                .unwrap_or(0);
            let patrol_leader = sim
                .entity_world
                .world
                .get::<MobAi>(raider)
                .map(|a| a.patrol_leader)
                .unwrap_or(false);
            self.remove_from_raid(&mut sim.entity_world.world, raider, true);
            if patrol_leader {
                self.remove_leader(wave);
            }
        }
    }

    /// MC `updatePlayers` — the boss bar's player set is the alive player
    /// whose nearest active raid is this one (`getRaidAt(pos) == this`).
    /// During the raid's own tick it is not in `sim.raids.raids`, so the
    /// comparison is done by distance.
    fn update_players(&mut self, sim: &SimState, id: u32) {
        let mut players = Vec::new();
        if let Some(player) = sim.player_entity {
            let alive = sim
                .entity_world
                .world
                .get::<Health>(player)
                .map(|h| !h.is_dead())
                .unwrap_or(false);
            if alive {
                if let Some(pos) = sim.entity_world.world.get::<Position>(player) {
                    let bp = [pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32];
                    let d_self = dist_sqr(self.center, bp);
                    if d_self < VALID_RAID_RADIUS_SQR {
                        let mut nearest = true;
                        for (&other_id, other) in &sim.raids.raids {
                            if other_id != id && other.is_active() {
                                if dist_sqr(other.center, bp) < d_self {
                                    nearest = false;
                                    break;
                                }
                            }
                        }
                        if nearest {
                            players.push(player);
                        }
                    }
                }
            }
        }
        self.players = players;
    }

    /// MC `playSound` — the horn sound 13 blocks in front of each player, sent
    /// when within 64 blocks or already on the boss bar.
    fn play_sound(&mut self, sim: &mut SimState, blockpos: [i32; 3]) {
        if let Some(player) = sim.player_entity {
            let Some(pos) = sim.entity_world.world.get::<Position>(player).copied() else {
                return;
            };
            let cx = blockpos[0] as f64 + 0.5;
            let cz = blockpos[2] as f64 + 0.5;
            let d0 = ((cx - pos.x) * (cx - pos.x) + (cz - pos.z) * (cz - pos.z)).sqrt();
            if d0 <= 0.0 {
                return;
            }
            let d1 = pos.x + 13.0 / d0 * (cx - pos.x);
            let d2 = pos.z + 13.0 / d0 * (cz - pos.z);
            if d0 <= 64.0 || self.players.contains(&player) {
                sim.pending_sounds
                    .push((SoundEvent::RaidHorn, [d1, pos.y, d2], 64.0, 1.0));
            }
        }
    }

    /// MC `absorbRaidOmen` — raise the omen level by the effect amplifier + 1.
    pub fn absorb_raid_omen(&mut self, world: &World, player: Entity) -> bool {
        let Some(fx) = world.get::<ActiveEffects>(player) else {
            return false;
        };
        let Some(omen) = fx.get(EffectType::RaidOmen) else {
            return false;
        };
        self.raid_omen_level = (self.raid_omen_level + omen.amplifier + 1)
            .clamp(0, self.get_max_raid_omen_level());
        true
    }

    /// MC `stop`.
    pub fn stop(&mut self) {
        self.active = false;
        self.players.clear();
        self.status = RaidStatus::Stopped;
    }

    pub fn is_over(&self) -> bool {
        self.is_victory() || self.is_loss()
    }

    pub fn is_between_waves(&self) -> bool {
        self.has_first_wave_spawned() && self.get_total_raiders_alive() == 0 && self.raid_cooldown_ticks > 0
    }

    pub fn has_first_wave_spawned(&self) -> bool {
        self.groups_spawned > 0
    }

    pub fn is_stopped(&self) -> bool {
        self.status == RaidStatus::Stopped
    }

    pub fn is_victory(&self) -> bool {
        self.status == RaidStatus::Victory
    }

    pub fn is_loss(&self) -> bool {
        self.status == RaidStatus::Loss
    }

    pub fn is_started(&self) -> bool {
        self.started
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn get_total_raiders_alive(&self) -> i32 {
        self.group_raiders.values().map(|s| s.len() as i32).sum()
    }

    pub fn get_groups_spawned(&self) -> i32 {
        self.groups_spawned
    }

    pub fn get_raid_omen_level(&self) -> i32 {
        self.raid_omen_level
    }

    pub fn get_max_raid_omen_level(&self) -> i32 {
        DEFAULT_MAX_RAID_OMEN_LEVEL
    }

    fn has_more_waves(&self) -> bool {
        if self.has_bonus_wave() {
            !self.has_spawned_bonus_wave()
        } else {
            !self.is_final_wave()
        }
    }

    fn is_final_wave(&self) -> bool {
        self.groups_spawned == self.num_groups
    }

    fn has_bonus_wave(&self) -> bool {
        self.raid_omen_level > 1
    }

    fn has_spawned_bonus_wave(&self) -> bool {
        self.groups_spawned > self.num_groups
    }

    fn should_spawn_bonus_group(&self) -> bool {
        self.is_final_wave() && self.get_total_raiders_alive() == 0 && self.has_bonus_wave()
    }

    fn should_spawn_group(&self) -> bool {
        self.raid_cooldown_ticks == 0
            && (self.groups_spawned < self.num_groups || self.should_spawn_bonus_group())
            && self.get_total_raiders_alive() == 0
    }

    /// MC `getNumGroups(Difficulty)`.
    pub fn get_num_groups(difficulty: Difficulty) -> i32 {
        match difficulty {
            Difficulty::Peaceful => 0,
            Difficulty::Easy => 3,
            Difficulty::Normal => 5,
            Difficulty::Hard => 7,
        }
    }

    /// MC `getDefaultNumSpawns` — the per-wave table, or the bonus column
    /// (`numGroups`) once the bonus wave runs.
    fn get_default_num_spawns(&self, ty: RaiderType, wave: i32, bonus: bool) -> i32 {
        if bonus {
            ty.spawns_per_wave_before_bonus()[self.num_groups as usize]
        } else {
            ty.spawns_per_wave_before_bonus()[wave as usize]
        }
    }

    /// MC `getPotentialBonusSpawns` (Raid.java:788-820) — the difficulty /
    /// wave dependent extra rolls, driven by the raid's own `random`.
    fn get_potential_bonus_spawns(
        &mut self,
        ty: RaiderType,
        wave: i32,
        difficulty: Difficulty,
        bonus: bool,
    ) -> i32 {
        let easy = difficulty == Difficulty::Easy;
        let normal = difficulty == Difficulty::Normal;
        let j = match ty.ordinal() {
            // Vindicator (0) and Pillager (2).
            0 | 2 => {
                if easy {
                    self.random.next_int(2)
                } else if normal {
                    1
                } else {
                    2
                }
            }
            // Evoker (1).
            1 => return 0,
            // Witch (3).
            3 => {
                if easy || wave <= 2 || wave == 4 {
                    return 0;
                }
                1
            }
            // Ravager (4).
            _ => {
                if !easy && bonus {
                    1
                } else {
                    0
                }
            }
        };
        if j > 0 {
            self.random.next_int(j + 1)
        } else {
            0
        }
    }

    fn set_leader(&mut self, wave: i32, raider: Entity) {
        self.group_leaders.insert(wave, raider);
    }

    pub(crate) fn remove_leader(&mut self, wave: i32) {
        self.group_leaders.remove(&wave);
    }

    pub fn add_hero_of_the_village(&mut self, entity: Entity) {
        self.heroes_of_the_village.insert(entity);
    }
}

/// The engine's `Raids` (MC Raids.java) — the raid map plus the id counter.
pub struct RaidsState {
    pub tick: i32,
    pub next_id: u32,
    pub raids: HashMap<u32, Raid>,
}

impl RaidsState {
    pub fn new() -> Self {
        Self {
            tick: 0,
            next_id: 1,
            raids: HashMap::new(),
        }
    }
}

/// Boss-bar snapshot sent to the client (MC `ServerBossEvent` red
/// NOTCHED_10 bar).
#[derive(Clone)]
pub struct RaidBarState {
    pub progress: f32,
    pub name: String,
}

fn dist_sqr(a: [i32; 3], b: [i32; 3]) -> f64 {
    let dx = (a[0] - b[0]) as f64;
    let dy = (a[1] - b[1]) as f64;
    let dz = (a[2] - b[2]) as f64;
    dx * dx + dy * dy + dz * dz
}

/// MC `BlockPos.closerToCenterThan` — squared 3D distance from `pos` to the
/// block's center (x+0.5, y+0.5, z+0.5).
fn closer_to_center_sq(pos: &Position, b: [i32; 3]) -> f64 {
    let dx = pos.x - (b[0] as f64 + 0.5);
    let dy = pos.y - (b[1] as f64 + 0.5);
    let dz = pos.z - (b[2] as f64 + 0.5);
    dx * dx + dy * dy + dz * dz
}

impl SimState {
    /// MC `Raids.tick` (Raids.java:94-117) — per raid: gamerule stop, cull
    /// stopped raids, tick the rest. The raid is removed while ticking so its
    /// `update_players` distance comparisons can't see itself.
    pub fn tick_raids(&mut self) {
        self.raids.tick += 1;
        let ids: Vec<u32> = self.raids.raids.keys().copied().collect();
        for id in ids {
            if !self.gamerules.raids {
                if let Some(raid) = self.raids.raids.get_mut(&id) {
                    raid.stop();
                }
            }
            let stopped = self
                .raids
                .raids
                .get(&id)
                .map(|r| r.is_stopped())
                .unwrap_or(true);
            if stopped {
                self.raids.raids.remove(&id);
            } else if let Some(mut raid) = self.raids.raids.remove(&id) {
                raid.tick(self, id);
                self.raids.raids.insert(id, raid);
            }
        }
    }

    /// MC `Raids.createOrExtendRaid` — the RaidOmen trigger point.
    pub fn create_or_extend_raid(&mut self, player: Entity, pos: [i32; 3]) -> Option<u32> {
        if self.game_mode == GameMode::Spectator {
            return None;
        }
        if !self.gamerules.raids {
            return None;
        }
        // MC `environmentAttributes().getValue(CAN_START_RAID, pos)` — false
        // only in the End dimension, which the engine doesn't have.
        let pois = self.poi.get_in_range(|t| t.is_village(), pos, 64, true);
        let n = pois.len() as f64;
        let center = if n > 0.0 {
            let sx = pois.iter().map(|p| p[0] as f64).sum::<f64>();
            let sy = pois.iter().map(|p| p[1] as f64).sum::<f64>();
            let sz = pois.iter().map(|p| p[2] as f64).sum::<f64>();
            [
                (sx / n).floor() as i32,
                (sy / n).floor() as i32,
                (sz / n).floor() as i32,
            ]
        } else {
            pos
        };
        let raid_id = match self.get_raid_at(center) {
            Some(rid) => rid,
            None => {
                let rid = self.raids.next_id;
                self.raids.next_id += 1;
                let raid = Raid::new(center, self.combat_difficulty());
                self.raids.raids.insert(rid, raid);
                rid
            }
        };
        let started = self
            .raids
            .raids
            .get(&raid_id)
            .map(|r| r.is_started())
            .unwrap_or(false);
        let omen = self
            .raids
            .raids
            .get(&raid_id)
            .map(|r| r.get_raid_omen_level())
            .unwrap_or(0);
        if !started || omen < DEFAULT_MAX_RAID_OMEN_LEVEL {
            if let Some(raid) = self.raids.raids.get_mut(&raid_id) {
                if raid.absorb_raid_omen(&self.entity_world.world, player) && !started {
                    // MC `Raid.absorbRaidOmen` (Raid.java:271): RAID_TRIGGER
                    // when the first wave has not spawned yet.
                    self.stats.award("custom", "raid_trigger", 1);
                }
            }
        }
        Some(raid_id)
    }

    /// MC `ServerLevel.getRaidAt(pos)` — `getNearbyRaid(pos, 9216)`.
    pub fn get_raid_at(&self, pos: [i32; 3]) -> Option<u32> {
        self.get_nearby_raid(pos, VALID_RAID_RADIUS_SQR)
    }

    /// MC `Raids.getNearbyRaid` — nearest active raid strictly inside the
    /// radius.
    pub fn get_nearby_raid(&self, pos: [i32; 3], radius: f64) -> Option<u32> {
        let mut best: Option<(u32, f64)> = None;
        for (&id, raid) in &self.raids.raids {
            if !raid.is_active() {
                continue;
            }
            let d = dist_sqr(raid.center, pos);
            if d < radius && best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some((id, d));
            }
        }
        best.map(|(id, _)| id)
    }

    /// The client-visible boss bar for the single player (MC `ServerBossEvent`
    /// visibility + membership).
    pub fn snapshot_raid_bar(&self) -> Option<RaidBarState> {
        let player = self.player_entity?;
        let pos = self.entity_world.world.get::<Position>(player)?;
        let bp = [pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32];
        let nearest = self.get_nearby_raid(bp, VALID_RAID_RADIUS_SQR)?;
        let raid = self.raids.raids.get(&nearest)?;
        if !raid.boss_visible || !raid.players.contains(&player) {
            return None;
        }
        Some(RaidBarState {
            progress: raid.boss_progress,
            name: raid.boss_name.clone(),
        })
    }

    /// MC `Raider.aiStep` (Raider.java:88-116) — join a nearby raid every 20
    /// ticks while raidable, or reset `noActionTime` while targeting a player
    /// or iron golem. Joins use the remove→join→reinsert pattern so the raid
    /// map and the world can be borrowed together.
    pub fn tick_raider_ai(&mut self) {
        let raiders: Vec<Entity> = self
            .entity_world
            .world
            .query::<RaiderState>()
            .map(|(e, _)| e)
            .collect();
        let mut joins: Vec<(u32, Entity)> = Vec::new();
        let mut resets: Vec<Entity> = Vec::new();
        let mut clear_raid: Vec<Entity> = Vec::new();
        for raider in raiders {
            let st = self
                .entity_world
                .world
                .get::<RaiderState>(raider)
                .cloned()
                .unwrap_or_default();
            let alive = self
                .entity_world
                .world
                .get::<Health>(raider)
                .map(|h| !h.is_dead())
                .unwrap_or(false);
            let no_action_time = self
                .entity_world
                .world
                .get::<MobAi>(raider)
                .map(|a| a.no_action_time)
                .unwrap_or(0);
            if !alive || !st.can_join_raid {
                continue;
            }
            match st.raid {
                None => {
                    if self.game_time % 20 == 0 {
                        let pos = self.entity_world.world.get::<Position>(raider).copied();
                        if let Some(pos) = pos {
                            let bp = [pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32];
                            if let Some(rid) = self.get_raid_at(bp) {
                                // MC `Raids.canJoinRaid` — alive (already
                                // checked), canJoinRaid, noActionTime <= 2400.
                                if no_action_time <= MAX_NO_ACTION_TIME {
                                    joins.push((rid, raider));
                                }
                            }
                        }
                    }
                }
                Some(rid) => {
                    if self.raids.raids.get(&rid).map(|r| r.is_stopped()).unwrap_or(true) {
                        clear_raid.push(raider);
                        continue;
                    }
                    let target = self
                        .entity_world
                        .world
                        .get::<MobAi>(raider)
                        .and_then(|a| a.target);
                    if let Some(target) = target {
                        let ttype = self.entity_world.world.get::<EntityType>(target).copied();
                        if ttype == Some(EntityType::Player) || ttype == Some(EntityType::IronGolem)
                        {
                            resets.push(raider);
                        }
                    }
                }
            }
        }
        for raider in clear_raid {
            if let Some(st) = self.entity_world.world.get_mut::<RaiderState>(raider) {
                st.raid = None;
            }
        }
        for (rid, raider) in joins {
            if let Some(mut raid) = self.raids.raids.remove(&rid) {
                raid.join_raid(
                    &mut self.entity_world.world,
                    rid,
                    raid.groups_spawned,
                    raider,
                    None,
                    true,
                );
                self.raids.raids.insert(rid, raid);
            }
        }
        for raider in resets {
            if let Some(ai) = self.entity_world.world.get_mut::<MobAi>(raider) {
                ai.no_action_time = 0;
            }
        }
    }

    /// MC `Villager` village-social tick — gossip decay (`Villager.tick` →
    /// `maybeDecayGossip`, Villager.java:283-287), gossip pairing
    /// (`TradeWithVillager.tick` → `Villager.gossip`, Villager.java:876-883),
    /// bed claiming + sleep (`SleepInBed`/`WakeUp` brain behaviors) and the
    /// iron-golem spawn path (`Villager.spawnGolemIfNeeded` +
    /// `GolemSensor`). Runs after `tick_raider_ai`; velocity writes are
    /// consumed by the movement phase later in the tick.
    pub fn tick_villagers(&mut self) {
        use metavox_entity::{move_toward, Velocity, VillagerMemory};

        let game_time = self.game_time as i64;
        let rest_active = self.day_time >= 22000.0 || self.day_time < 100.0;

        let mut villagers: Vec<(Entity, Position, VillagerMemory, bool)> = self
            .entity_world
            .world
            .query2::<VillagerMemory, Position>()
            .map(|(e, (m, p))| {
                let alive = self
                    .entity_world
                    .world
                    .get::<Health>(e)
                    .map(|h| !h.is_dead())
                    .unwrap_or(false);
                (e, *p, m.clone(), alive)
            })
            .collect();
        if villagers.is_empty() {
            return;
        }

        // ── Dead villagers release their claims (MC `LivingEntity.tick`:
        // `isSleeping() && !isAlive()` → stopSleeping; brain POI release) ──
        for (e, _, mem, alive) in &mut villagers {
            if !*alive {
                if let Some(bed) = mem.home_bed.take() {
                    self.poi.release(bed);
                }
                if let Some(bed) = mem.sleeping_at.take() {
                    self.release_bed_occupancy(bed);
                }
                let _ = e;
            }
        }

        // ── GolemSensor (GolemSensor.java) ──
        // Every GOLEM_SCAN_RATE (200) ticks the sensor refreshes
        // GOLEM_DETECTED_RECENTLY from NEAREST_LIVING_ENTITIES (16-block
        // radius). The expiry-memory is stored as a set-time timestamp;
        // `wantsToSpawnGolem` treats it as expired after 599 ticks.
        if game_time % 200 == 0 {
            let golems: Vec<Position> = self
                .entity_world
                .world
                .query2::<EntityType, Position>()
                .filter(|(_, (t, _))| **t == EntityType::IronGolem)
                .map(|(_, (_, p))| *p)
                .collect();
            if !golems.is_empty() {
                for (_, p, mem, alive) in &mut villagers {
                    if !*alive {
                        continue;
                    }
                    if golems.iter().any(|g| {
                        (g.x - p.x).powi(2) + (g.y - p.y).powi(2) + (g.z - p.z).powi(2)
                            <= 256.0
                    }) {
                        mem.golem_detected_recently = Some(game_time);
                    }
                }
            }
        }

        // ── maybeDecayGossip (Villager.tick → Villager.java:885-894) ──
        for (_, _, mem, alive) in &mut villagers {
            if !*alive {
                continue;
            }
            if mem.last_gossip_decay_time == 0 {
                mem.last_gossip_decay_time = game_time;
            } else if game_time >= mem.last_gossip_decay_time + 24000 {
                mem.gossips.decay();
                mem.last_gossip_decay_time = game_time;
            }
        }

        // ── TradeWithVillager gossip (TradeWithVillager.java:44-49) ──
        // Villager pairs within distanceToSqr <= 5.0 run `Villager.gossip`
        // (Villager.java:876-883): both need a 1200-tick gap, then 10 gossip
        // entries transfer and the initiator tries to spawn an iron golem.
        let mut golem_attempts: Vec<(Entity, Position)> = Vec::new();
        for i in 0..villagers.len() {
            for j in (i + 1)..villagers.len() {
                let (ei, pi, ai) = (villagers[i].0, villagers[i].1, villagers[i].3);
                let (_, pj, aj) = (villagers[j].0, villagers[j].1, villagers[j].3);
                if !ai || !aj {
                    continue;
                }
                let dx = pi.x - pj.x;
                let dy = pi.y - pj.y;
                let dz = pi.z - pj.z;
                if dx * dx + dy * dy + dz * dz > 5.0 {
                    continue;
                }
                let (ti, tj) = (
                    villagers[i].2.last_gossip_time,
                    villagers[j].2.last_gossip_time,
                );
                let gate = |t: i64| game_time < t || game_time >= t + 1200;
                if gate(ti) && gate(tj) {
                    let src = villagers[j].2.gossips.clone();
                    villagers[i].2.gossips.transfer_from(
                        &src,
                        &mut |b: i32| self.level_random.next_int(b),
                        10,
                    );
                    villagers[i].2.last_gossip_time = game_time;
                    villagers[j].2.last_gossip_time = game_time;
                    // `spawnGolemIfNeeded(serverlevel, i, 5)` runs on the
                    // gossip initiator only (Villager.java:881).
                    golem_attempts.push((ei, pi));
                }
            }
        }

        // ── SleepInBed / WakeUp (SleepInBed.java, WakeUp.java) ──
        let mut pos_pins: Vec<(Entity, Position)> = Vec::new();
        let mut vel_zero: Vec<Entity> = Vec::new();
        let mut vel_writes: Vec<(Entity, Velocity)> = Vec::new();
        let mut bed_occupies: Vec<[i32; 3]> = Vec::new();
        for (e, pos, mem, alive) in &mut villagers {
            if !*alive {
                continue;
            }
            let bp = [pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32];

            // Claim a bed (MC `AcquirePoi` HOME memory): nearest unoccupied
            // home POI within 48 blocks.
            if mem.home_bed.is_none() && rest_active {
                if let Some(bed) = self.poi.take(|t| t == PoiType::Home, bp, 48, |_| true) {
                    mem.home_bed = Some(bed);
                }
            }

            if let Some(bed) = mem.sleeping_at {
                // canStillUse: REST activity + feet above bed_y+0.4 +
                // closerToCenterThan(1.14). Failing wakes the villager
                // (MC `WakeUp` stops the REST activity → SleepInBed.stop →
                // `stopSleeping` → LAST_WOKEN = gameTime).
                let bed_ok = rest_active
                    && pos.y > bed[1] as f64 + 0.4
                    && closer_to_center_sq(pos, bed) <= 1.14 * 1.14;
                if !bed_ok {
                    self.release_bed_occupancy(bed);
                    mem.sleeping_at = None;
                    mem.last_woken = Some(game_time);
                } else {
                    // LivingEntity.startSleeping setPosToBed: pinned on the
                    // bed center at 0.6875 height, zero velocity.
                    pos_pins.push((
                        *e,
                        Position::new(
                            bed[0] as f64 + 0.5,
                            bed[1] as f64 + 0.6875,
                            bed[2] as f64 + 0.5,
                        ),
                    ));
                    vel_zero.push(*e);
                }
            } else if rest_active {
                if let Some(bed) = mem.home_bed {
                    // checkExtraStartConditions: no LAST_WOKEN within the
                    // last 100 ticks; bed still a bed, unoccupied, within
                    // 2.0 of the block center.
                    let last_woken_ok = match mem.last_woken {
                        Some(t) => {
                            let dt = game_time - t;
                            !(dt > 0 && dt < 100)
                        }
                        None => true,
                    };
                    if last_woken_ok {
                        let st = {
                            let sw = self.shared_world.read().unwrap();
                            sw.world.block_at(bed[0], bed[1], bed[2])
                        };
                        let is_bed = (150..=165).contains(&st.block_id.0);
                        if !is_bed {
                            // The claimed bed is gone — release the POI
                            // ticket and re-claim on a later tick.
                            self.poi.release(bed);
                            mem.home_bed = None;
                        } else {
                            // OCCUPIED (bit 3): raw 0 = occupied, 1 = free.
                            let occupied = (st.state_data & (1 << 3)) == 0;
                            if !occupied {
                                let close = closer_to_center_sq(pos, bed) <= 4.0;
                                if close {
                                    // startSleeping: OCCUPIED = true,
                                    // LAST_SLEPT = gameTime, pinned position.
                                    bed_occupies.push(bed);
                                    mem.sleeping_at = Some(bed);
                                    mem.last_slept = Some(game_time);
                                    pos_pins.push((
                                        *e,
                                        Position::new(
                                            bed[0] as f64 + 0.5,
                                            bed[1] as f64 + 0.6875,
                                            bed[2] as f64 + 0.5,
                                        ),
                                    ));
                                    vel_zero.push(*e);
                                } else {
                                    // MC `SetWalkTargetFromMemory(Home,
                                    // 1.0F, 3)`: walk toward the bed at
                                    // movement speed.
                                    let speed = self
                                        .entity_world
                                        .world
                                        .get::<metavox_entity::MobProperties>(*e)
                                        .map(|p| p.speed)
                                        .unwrap_or(0.5);
                                    vel_writes.push((
                                        *e,
                                        move_toward(
                                            pos,
                                            (
                                                bed[0] as f64 + 0.5,
                                                bed[1] as f64 + 0.5,
                                                bed[2] as f64 + 0.5,
                                            ),
                                            speed,
                                        ),
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
        for (e, pos) in pos_pins {
            self.entity_world.world.insert(e, pos);
        }
        for e in vel_zero {
            self.entity_world.world.insert(e, Velocity::default());
        }
        for (e, vel) in vel_writes {
            self.entity_world.world.insert(e, vel);
        }
        for bed in bed_occupies {
            self.occupy_bed(bed);
        }

        // ── spawnGolemIfNeeded (Villager.java:896-910) ──
        // ≥ 5 villagers (within the 10-block inflated box, incl. the
        // initiator) that `wantsToSpawnGolem` → trySpawnMob(IRON_GOLEM,
        // MOB_SUMMONED, pos, 10, 8, 6, LEGACY_IRON_GOLEM) → success marks
        // every in-box villager with GOLEM_DETECTED_RECENTLY.
        for (initiator, ipos) in golem_attempts {
            let wants = |mem: &VillagerMemory| -> bool {
                let slept_ok = match mem.last_slept {
                    Some(t) => game_time - t < 24000,
                    None => false,
                };
                if !slept_ok {
                    return false;
                }
                match mem.golem_detected_recently {
                    Some(g) => game_time >= g + 599,
                    None => true,
                }
            };
            let initiator_wants = villagers
                .iter()
                .any(|(e, _, m, _)| *e == initiator && wants(m));
            if !initiator_wants {
                continue;
            }
            let nearby: Vec<usize> = villagers
                .iter()
                .enumerate()
                .filter(|(_, (_, p, _, alive))| {
                    *alive
                        && (p.x - ipos.x).abs() <= 10.0
                        && (p.y - ipos.y).abs() <= 10.0
                        && (p.z - ipos.z).abs() <= 10.0
                })
                .map(|(i, _)| i)
                .collect();
            let wanters = nearby
                .iter()
                .copied()
                .filter(|&i| wants(&villagers[i].2))
                .take(5)
                .count();
            if wanters < 5 {
                continue;
            }
            let bp = [
                ipos.x.floor() as i32,
                ipos.y.floor() as i32,
                ipos.z.floor() as i32,
            ];
            if self.try_spawn_iron_golem(bp) {
                for &i in &nearby {
                    villagers[i].2.golem_detected_recently = Some(game_time);
                }
            }
        }
        for (e, mem) in villagers.into_iter().map(|(e, _, m, _)| (e, m)) {
            self.entity_world.world.insert(e, mem);
        }
    }

    /// MC `LivingEntity.startSleeping` / `stopSleeping` bed-state write:
    /// OCCUPIED (bit 3) raw 0 = occupied, 1 = free.
    fn occupy_bed(&mut self, bed: [i32; 3]) {
        let mut sw = self.shared_world.write().unwrap();
        let mut st = sw.world.block_at(bed[0], bed[1], bed[2]);
        if (150..=165).contains(&st.block_id.0) {
            st.state_data &= !(1 << 3);
            sw.set_block(bed[0], bed[1], bed[2], st);
            self.net_block_changes.push((bed, 0));
        }
    }

    fn release_bed_occupancy(&mut self, bed: [i32; 3]) {
        let mut sw = self.shared_world.write().unwrap();
        let mut st = sw.world.block_at(bed[0], bed[1], bed[2]);
        if (150..=165).contains(&st.block_id.0) {
            st.state_data |= 1 << 3;
            sw.set_block(bed[0], bed[1], bed[2], st);
            self.net_block_changes.push((bed, 0));
        }
    }

    /// MC `SpawnUtil.trySpawnMob(IRON_GOLEM, MOB_SUMMONED, level, pos, 10,
    /// 8, 6, LEGACY_IRON_GOLEM, false)` — 10 attempts with x/z offsets
    /// `randomBetweenInclusive(-8, 8)` and a y+6 start sweeping 13 blocks
    /// downward; the LEGACY_IRON_GOLEM strategy excludes glass/pane/leaves/
    /// cactus/ice/tnt/cobweb/conduit/glowstone/beacon/sea_lantern ground
    /// blocks and needs air/liquid above a solid ground.
    fn try_spawn_iron_golem(&mut self, bp: [i32; 3]) -> bool {
        use metavox_core::behavior::BlockBehavior;
        for _ in 0..10 {
            let ox = self.level_random.next_int(17) - 8;
            let oz = self.level_random.next_int(17) - 8;
            let mut y = bp[1] + 6;
            let mut bstate = {
                let sw = self.shared_world.read().unwrap();
                sw.world.block_at(bp[0] + ox, y, bp[2] + oz)
            };
            let mut spawn: Option<[i32; 3]> = None;
            for _ in 0..13 {
                y -= 1;
                let above = bstate;
                let cur = {
                    let sw = self.shared_world.read().unwrap();
                    sw.world.block_at(bp[0] + ox, y, bp[2] + oz)
                };
                let gid = cur.block_id.0;
                let beh = self.block_behaviors.get(gid);
                // Blocks not registered in metavox (cobweb, conduit,
                // glowstone, beacon, sea_lantern, frosted_ice, tinted_glass)
                // can't occur, so the registered-proxy set suffices.
                let excluded = beh.is_pane()
                    || beh.is_glass()
                    || beh.is_leaves()
                    || beh.is_cactus()
                    || beh.is_ice()
                    || gid == 98; // tnt
                let above_ok = above.is_air()
                    || above.block_id.0 == blocks::WATER.0
                    || above.block_id.0 == blocks::LAVA.0;
                let ground_ok =
                    Self::is_solid_full(gid) || gid == blocks::POWDER_SNOW.0;
                if !excluded && above_ok && ground_ok {
                    // `moveToPossibleSpawnPosition` moves back UP on success.
                    spawn = Some([bp[0] + ox, y + 1, bp[2] + oz]);
                    break;
                }
                bstate = cur;
            }
            if let Some(sp) = spawn {
                if self
                    .spawn_mob(
                        EntityType::IronGolem,
                        Position::new(
                            sp[0] as f64 + 0.5,
                            sp[1] as f64,
                            sp[2] as f64 + 0.5,
                        ),
                        0.0,
                        ZombieSpawnMode::Natural,
                    )
                    .is_some()
                {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn num_groups_by_difficulty() {
        assert_eq!(Raid::get_num_groups(Difficulty::Peaceful), 0);
        assert_eq!(Raid::get_num_groups(Difficulty::Easy), 3);
        assert_eq!(Raid::get_num_groups(Difficulty::Normal), 5);
        assert_eq!(Raid::get_num_groups(Difficulty::Hard), 7);
    }

    #[test]
    fn wave_table_matches_vanilla() {
        let raid = Raid::new([0, 0, 0], Difficulty::Normal);
        // Tables from Raid.java:876-888: VINDICATOR {0,0,2,0,1,4,2,5},
        // EVOKER {0,0,0,0,0,1,1,2}, PILLAGER {0,4,3,3,4,4,4,2},
        // WITCH {0,0,0,0,3,0,0,1}, RAVAGER {0,0,0,1,0,1,0,2},
        // indexed by the 1-based wave number.
        assert_eq!(raid.get_default_num_spawns(RaiderType::Vindicator, 1, false), 0);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Vindicator, 2, false), 2);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Vindicator, 3, false), 0);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Vindicator, 5, false), 4);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Vindicator, 7, false), 5);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Pillager, 1, false), 4);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Pillager, 2, false), 3);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Pillager, 3, false), 3);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Pillager, 4, false), 4);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Witch, 4, false), 3);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Witch, 5, false), 0);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Witch, 7, false), 1);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Ravager, 3, false), 1);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Ravager, 4, false), 0);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Ravager, 5, false), 1);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Ravager, 7, false), 2);
        // Bonus wave uses the numGroups column (index 5 for Normal).
        assert_eq!(raid.get_default_num_spawns(RaiderType::Evoker, 6, true), 1);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Vindicator, 6, true), 4);
        assert_eq!(raid.get_default_num_spawns(RaiderType::Ravager, 6, true), 1);
    }

    #[test]
    fn leader_eligibility() {
        assert!(RaiderType::Vindicator.can_be_leader());
        assert!(RaiderType::Evoker.can_be_leader());
        assert!(RaiderType::Pillager.can_be_leader());
        assert!(!RaiderType::Witch.can_be_leader());
        assert!(!RaiderType::Ravager.can_be_leader());
    }

    #[test]
    fn wave_progression() {
        // Peaceful raids never spawn groups.
        let mut raid = Raid::new([0, 0, 0], Difficulty::Peaceful);
        assert_eq!(raid.num_groups, 0);
        assert!(raid.has_more_waves() == false || raid.groups_spawned < raid.num_groups);
        assert!(raid.is_final_wave()); // 0 == 0
        assert!(!raid.should_spawn_bonus_group());
        // Hard raid has 7 groups.
        let raid = Raid::new([0, 0, 0], Difficulty::Hard);
        assert_eq!(raid.num_groups, 7);
        assert!(!raid.is_final_wave());
        assert!(!raid.has_bonus_wave()); // omen level 0
    }

    #[test]
    fn omen_absorb_clamps() {
        let mut raid = Raid::new([0, 0, 0], Difficulty::Normal);
        // No RaidOmen effect → nothing absorbed.
        let mut world = World::default();
        let e = world.spawn((Position::new(0.0, 0.0, 0.0),));
        assert!(!raid.absorb_raid_omen(&world, e));
        world.insert(e, ActiveEffects::default());
        assert!(!raid.absorb_raid_omen(&world, e));
        // Omen amplifier 3 → level 4.
        world.insert(
            e,
            ActiveEffects {
                effects: vec![EffectInstance::new(EffectType::RaidOmen, 600, 3)],
            },
        );
        assert!(raid.absorb_raid_omen(&world, e));
        assert_eq!(raid.raid_omen_level, 4);
        // Absorbing again clamps at 5.
        assert!(raid.absorb_raid_omen(&world, e));
        assert_eq!(raid.raid_omen_level, 5);
    }

    #[test]
    fn raid_status_flags() {
        let mut raid = Raid::new([0, 0, 0], Difficulty::Normal);
        assert!(raid.is_active());
        assert!(!raid.is_over());
        assert!(!raid.is_started());
        assert!(!raid.is_between_waves());
        raid.stop();
        assert!(!raid.is_active());
        assert!(raid.is_stopped());
        assert!(raid.players.is_empty());
    }
}
