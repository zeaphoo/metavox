//! Mob AI system — simplified goal/behavior framework.
//!
//! Mirrors MC's `GoalSelector` + `Mob` AI system with basic goals:
//! - Wander: random movement
//! - LookAtPlayer: face nearby player
//! - FleeFromPlayer: run away from player
//! - MeleeAttack: move toward and attack target
//!
//! # Engine goal → MC goal class map
//!
//! The engine implements MC's goal catalog as either `GoalType` entries in
//! `MobAi.active_goals` or as direct tick branches in
//! `SimState::tick_mob_ai` (marked with the MC class in a comment). Map:
//!
//! | Engine goal / branch | MC class (1.21.11) |
//! |---|---|
//! | `GoalType::Wander` | `RandomStrollGoal` / `RandomSwimmingGoal` (water mobs) |
//! | `GoalType::LookAtPlayer` | `LookAtPlayerGoal` |
//! | `GoalType::FleeFromPlayer` | `AvoidEntityGoal` / `RabbitAvoidEntityGoal` |
//! | `GoalType::MeleeAttack` | `MeleeAttackGoal` |
//! | `GoalType::Float` | `FloatGoal` |
//! | `GoalType::Panic` | `PanicGoal` / `AnimalPanic` (brain mobs) |
//! | `GoalType::Tempt` | `TemptGoal` / `FollowTemptation` |
//! | `GoalType::FollowParent` | `FollowParentGoal` / `BabyFollowAdult` |
//! | `GoalType::FollowOwner` | `FollowOwnerGoal` |
//! | `GoalType::SitWhenOrdered` | `SitWhenOrderedToGoal` |
//! | wander fallback re-rolls non-water targets | `WaterAvoidingRandomStrollGoal` |
//! | `random_look_time` branch | `RandomLookAroundGoal` |
//! | panic escape branch (hurt/fire) | `PanicGoal` (`DefaultRandomPos(5,4)`) |
//! | EatBlockGoal branch (sheep regrow) | `EatBlockGoal` |
//! | turtle sand scan (`nearest_sand_block`) | `MoveToBlockGoal` (`TurtleLayEggGoal`) |
//! | zombie door battering | `BreakDoorGoal` |
//! | flee-sun shade branch | `FleeSunGoal` / `RestrictSunGoal` |
//! | goat ram state machine | `PrepareRamNearestTarget` + `RamTarget` |
//! | fox stalk/pounce branches | `StalkPreyGoal` + `FoxPounceGoal` + `FaceplantGoal` |
//! | enderman stare/teleport branch | `EndermanLookForPlayerGoal` + `EndermanFreezeWhenLookedAt` |
//! | snow golem ranged branch | `RangedAttackGoal` |
//! | spider light-gate branch | `SpiderTargetGoal` + `SpiderAttackGoal` + `LeapAtTargetGoal` |
//! | slime hop machine | `SlimeMoveControl` + `SlimeRandomDirectionGoal` + `SlimeKeepOnJumpingGoal` |
//! | `navigation_step` (new) | `PathNavigation` subclasses (see `NavigationType`) |
//! | `look_updates` slow turn (new) | `LookControl` (`yMaxRotSpeed` 10°/tick) |
//! | body_rot movement lerp (`movement.rs`) | `BodyRotationControl` |
//!
//! Unimplemented MC goals (deferred, no engine equivalent): `MoveThroughVillageGoal`,
//! `MoveTowardsRestrictionGoal` (partially — see `MoveTowardsRestrictionGoal` note
//! in the doc), `InteractGoal`, `OfferFlowerGoal`, `GolemRandomStrollInVillageGoal`,
//! `RaidGardenGoal`, `OwnerHurtByTargetGoal`/`OwnerHurtTargetGoal`,
//! `ResetUniversalAngerTargetGoal`, `MoveBackToVillageGoal`.

use crate::{Entity, Position, Velocity};
use crate::effects::PotionKind;

/// AI goal priority (lower = higher priority).
pub type GoalPriority = i32;

/// AI goal types.
#[derive(Debug, Clone, PartialEq)]
pub enum GoalType {
    /// Wander randomly.
    Wander,
    /// Look at nearby player.
    LookAtPlayer,
    /// Flee from player within range.
    FleeFromPlayer,
    /// Melee attack target.
    MeleeAttack,
    /// Float in water.
    Float,
    /// Panic when hurt.
    Panic,
    /// Follow a player holding the mob's food (MC `TemptGoal`).
    Tempt,
    /// Baby animal follows its nearest adult parent (MC `FollowParentGoal`).
    FollowParent,
    /// Tamed animal follows its owner, teleporting if far away
    /// (MC `FollowOwnerGoal`).
    FollowOwner,
    /// Tamed animal sits when ordered to (MC `SitWhenOrderedToGoal`).
    SitWhenOrdered,
}

/// MC `PathNavigation` subclass per mob (`Mob.createNavigation`). The engine
/// has no block-level pathfinding (the heightmap is the only collision
/// model), so the type selects the steering behavior applied to goal
/// velocity in `SimState::navigation_step` (metavox-app):
/// - `Ground` — `GroundPathNavigation`: walk, auto-jump 1-block steps,
///   optionally avoid drops (`avoid_drops`).
/// - `Flying` — `FlyingPathNavigation`: direct 3D steering, no gravity.
/// - `Water` — `WaterBoundPathNavigation`: swim toward the target.
/// - `Amphibious` — `AmphibiousPathNavigation`: water steering in water,
///   ground steering on land.
/// - `WallClimb` — `WallClimberNavigation`: ground steering plus a climb
///   impulse when the terrain ahead is too high to step (spiders).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NavigationType {
    #[default]
    Ground,
    Flying,
    Water,
    Amphibious,
    WallClimb,
}

/// MC `Mob.createNavigation` subclass per entity type. Matches the
/// navigation class each MC mob registers in its constructor:
/// - `FlyingPathNavigation`: `Bat`, `Bee`, `Ghast`, `Phantom`, `Vex`,
///   `Parrot` (`Parrot.createNavigation` returns `FlyingPathNavigation`),
///   `HappyGhast`.
/// - `WaterBoundPathNavigation`: fish (`AbstractFish`), `Squid`/
///   `GlowSquid`, `Guardian`/`ElderGuardian`, `Dolphin`, `Tadpole`,
///   `Nautilus`.
/// - `AmphibiousPathNavigation`: `Axolotl`, `Turtle`.
/// - `WallClimberNavigation`: `Spider`, `CaveSpider`.
/// - everything else: `GroundPathNavigation`.
pub fn navigation_for(t: crate::EntityType) -> NavigationType {
    use crate::EntityType;
    match t {
        EntityType::Bat
        | EntityType::Bee
        | EntityType::Ghast
        | EntityType::Phantom
        | EntityType::Vex
        | EntityType::Parrot
        | EntityType::HappyGhast => NavigationType::Flying,
        EntityType::Cod
        | EntityType::Salmon
        | EntityType::TropicalFish
        | EntityType::Pufferfish
        | EntityType::Squid
        | EntityType::GlowSquid
        | EntityType::Guardian
        | EntityType::ElderGuardian
        | EntityType::Dolphin
        | EntityType::Tadpole
        | EntityType::Nautilus => NavigationType::Water,
        EntityType::Axolotl | EntityType::Turtle => NavigationType::Amphibious,
        EntityType::Spider | EntityType::CaveSpider => NavigationType::WallClimb,
        _ => NavigationType::Ground,
    }
}

/// An active AI goal with its state.
#[derive(Debug, Clone)]
pub struct ActiveGoal {
    pub goal_type: GoalType,
    pub priority: GoalPriority,
    /// Target entity (for LookAtPlayer, FleeFromPlayer, MeleeAttack).
    pub target: Option<Entity>,
    /// Target position (for Wander, MeleeAttack).
    pub target_pos: Option<(f64, f64, f64)>,
    /// Ticks remaining for this goal.
    pub duration: i32,
}

/// Mob AI state.
#[derive(Debug, Clone, Default)]
pub struct MobAi {
    /// Currently active goals (sorted by priority).
    pub active_goals: Vec<ActiveGoal>,
    /// Ticks since last goal update.
    pub tick_count: i32,
    /// Random seed for wander.
    pub wander_seed: u64,
    /// Current attack target (MC `Mob.target`).
    pub target: Option<Entity>,
    /// MC `LivingEntity.lastDamageSource` — the damage source of the most
    /// recent hurt (cleared on death), read by brain behaviors such as
    /// `Axolotl.onStopAttacking` (player-killed-target regen check).
    pub last_damage_source: Option<crate::combat::DamageSource>,
    /// Ticks until the next melee/ranged attack (MC `attackInterval = 20`).
    pub attack_cooldown: i32,
    /// Ticks until the target is re-evaluated (MC retarget every 10 ticks).
    pub retarget_timer: i32,
    /// Idle counter (MC `Mob.noActionTime`) — after 600 ticks a mob in the
    /// 32..despawn-distance ring rolls a 1/800 chance to despawn each tick.
    pub no_action_time: i32,
    /// MC `TemptGoal.calmDown` — ticks before the mob can be tempted again
    /// after it stops following (set to 100 on `stop`).
    pub calm_down: i32,
    /// MC `FollowParentGoal` / `FollowOwnerGoal` `timeToRecalcPath` — the
    /// goal re-issues its `moveTo` every 10 ticks.
    pub time_to_recalc_path: i32,
    /// MC `EndermanLookForPlayerGoal.teleportTime` — ticks since the last
    /// teleport-towards-player while the target is beyond 16 blocks.
    pub teleport_time: i32,
    /// MC `RandomLookAroundGoal` — remaining ticks of the current idle look
    /// (0 = not looking around) and the yaw it turns toward.
    pub random_look_time: i32,
    pub random_look_yaw: f32,
    /// MC `Slime.SlimeMoveControl.jumpDelay` — ticks until the next hop.
    pub slime_jump_delay: i32,
    /// MC `Slime.SlimeRandomDirectionGoal.chosenDegrees` — idle hop heading.
    pub slime_direction: f32,
    /// MC `SlimeRandomDirectionGoal.nextRandomizeTime` — ticks until the
    /// idle heading is re-rolled (40 + nextInt(60)).
    pub slime_direction_timer: i32,
    /// MC `Bat.isResting` — a resting bat hangs motionless and only wakes
    /// when a player comes within 4 blocks (or its ceiling is removed).
    pub bat_resting: bool,
    /// MC `Bat.targetPosition` — the block a flying bat steers toward.
    pub bat_target: Option<[i32; 3]>,
    /// MC `Squid.movementVector` — the squid's current jet swim impulse.
    pub squid_movement: [f32; 3],
    /// MC `SquidFleeGoal.fleeTicks` — ticks spent fleeing after being hurt.
    pub squid_flee_ticks: i32,
    /// MC `GhastMoveControl.wanted*` — the ghast's current wander point
    /// chosen by `RandomFloatAroundGoal`.
    pub ghast_target: Option<[f64; 3]>,
    /// MC `GhastMoveControl.floatDuration` — ticks until the next drift
    /// impulse toward `ghast_target`.
    pub ghast_float: i32,
    /// MC `GhastShootFireballGoal.chargeTime` — counts up while the target
    /// is visible, fires at 20, resets to -40 after firing.
    pub ghast_charge: i32,
    /// MC `BlazeAttackGoal.attackStep` — volley step (1 = wind-up, 2-4 fire).
    pub blaze_attack_step: i32,
    /// MC `BlazeAttackGoal.attackTime` — ticks until the next attack step /
    /// melee swing.
    pub blaze_attack_time: i32,
    /// MC `BlazeAttackGoal.lastSeen` — ticks since the target was last in
    /// line of sight (the blaze stops chasing after 5).
    pub blaze_last_seen: i32,
    /// MC `Blaze.allowedHeightOffset` — how far above its eye the target may
    /// be before the blaze rises toward it.
    pub blaze_height_offset: f32,
    /// MC `Blaze.nextHeightOffsetChangeTick` — re-roll countdown (100 ticks).
    pub blaze_height_timer: i32,
    /// MC `Phantom.attackPhase` — 0 = CIRCLE, 1 = SWOOP.
    pub phantom_phase: i32,
    /// MC `PhantomAttackStrategyGoal.nextSweepTick` — ticks until the next
    /// swoop while circling.
    pub phantom_sweep_timer: i32,
    /// MC `Phantom.anchorPoint` — the point the circle orbit is centred on.
    pub phantom_anchor: Option<[i32; 3]>,
    /// MC `PhantomCircleAroundAnchorGoal` orbit parameters.
    pub phantom_angle: f32,
    pub phantom_distance: f32,
    pub phantom_height: f32,
    pub phantom_clockwise: f32,
    /// MC `PhantomMoveControl.speed` — ramps toward 1.8 aligned / 0.2 turning.
    pub phantom_speed: f32,
    /// MC `Fox.crouchAmount` — stalk crouch ramp 0..3 (`+0.2`/tick while
    /// crouching); at 3.0 the fox is fully crouched and may pounce.
    pub fox_crouch: f32,
    /// MC `Fox` FLAG_POUNCING — the fox is mid-leap at prey.
    pub fox_pouncing: bool,
    /// MC `Fox` FLAG_FACEPLANTED + `FaceplantGoal.countdown` (40 ticks of
    /// standing still after nose-diving into snow).
    pub fox_faceplant: i32,
    /// MC `GuardianAttackGoal.attackTime` — beam wind-up/lock counter
    /// (`-100` = no beam; starts at -10, locks on at 0, fires at 80).
    pub guardian_beam: i32,
    /// MC `RAM_COOLDOWN_TICKS` — ticks until the goat may ram again
    /// (`-1` = not rolled yet; normal Uniform(600,6000), screaming
    /// Uniform(100,300)).
    pub goat_ram_cooldown: i32,
    /// MC `PrepareRamNearestTarget` head-lower countdown (20 ticks of
    /// standing still at the ram start position before charging).
    pub goat_ram_prepare: i32,
    /// MC `RamCandidate.startPosition` — the spot the goat walks to
    /// before lowering its head (`None` = no ram in progress).
    pub goat_ram_start: Option<[f64; 3]>,
    /// MC `RamCandidate.targetPosition` — the target's block at candidate
    /// time; if the target's block changes the ram position is re-chosen.
    pub goat_ram_target_block: Option<[i32; 3]>,
    /// Elapsed ticks in the current ram phase (walk ≤160 =
    /// `PrepareRamNearestTarget.TIME_OUT_DURATION`, charge ≤200 =
    /// `RamTarget.TIME_OUT_DURATION`).
    pub goat_ram_timer: i32,
    /// MC ram charge target point (`RamTarget` ram point: block center
    /// pushed to the target-facing edge, +0.5 per axis sign).
    pub goat_ram_point: Option<[f64; 3]>,
    /// MC `RamTarget.ramDirection` — normalized horizontal charge
    /// direction fixed at charge start.
    pub goat_ram_dir: [f32; 2],
    /// MC `LONG_JUMP_COOLDOWN_TICKS` — ticks until the next long jump
    /// (Uniform(600,1200)).
    pub goat_jump_cooldown: i32,
    /// MC `OcelotAttackGoal.attackTime` — melee cooldown (20 ticks) shared
    /// by the cat and ocelot stalk-and-sprint attack goal.
    pub ocelot_attack_time: i32,
    /// MC `Turtle.homePos` — the beach block the turtle hatched/spawned on
    /// (`finalizeSpawn` sets it to the spawn block).
    pub turtle_home: Option<[i32; 3]>,
    /// MC `Turtle.goingHome` flag (set by `TurtleGoHomeGoal.start`).
    pub turtle_going_home: bool,
    /// MC `TurtleGoHomeGoal.closeToHomeTryTicks` + give-up counter
    /// (`GIVE_UP_TICKS` 600 while within 16 of home).
    pub turtle_home_timer: i32,
    /// MC `TurtleGoToWaterGoal` give-up counter (`GIVE_UP_TICKS` 1200).
    pub turtle_to_water_timer: i32,
    /// MC `Turtle.travelPos` — the open-ocean point `TurtleTravelGoal`
    /// swims toward (`±512` xz / `±4` y roll).
    pub turtle_travel_pos: Option<[f64; 3]>,
    /// Cached `TurtleGoToWaterGoal` destination block (re-scanned every
    /// 160 ticks per `shouldRecalculatePath`).
    pub turtle_water_target: Option<[i32; 3]>,
    /// MC `Turtle.hasEgg` — set by `TurtleBreedGoal.breed`, cleared when
    /// `TurtleLayEggGoal` places the egg.
    pub turtle_has_egg: bool,
    /// MC `TurtleLayEggGoal.layingDigging` — mid-dig pose flag.
    pub turtle_laying: bool,
    /// MC `TurtleLayEggGoal` `layEggCounter` — 0..=200, then the egg block
    /// is placed and the counter resets to 0.
    pub turtle_lay_counter: i32,
    /// MC `TurtleLayEggGoal` block-position target — the sand block found
    /// within 16 blocks of home (`EggPos`).
    pub turtle_egg_target: Option<[i32; 3]>,
    /// MC `MoveToBlockGoal.nextStartTick` for `TurtleLayEggGoal` — ticks
    /// until the sand target is re-scanned (200+nextInt(200)).
    pub turtle_lay_rescan: i32,
    /// MC `Panda` FLAG_SIT — sitting pose (eating bamboo, thunder-scared
    /// worried pandas, or fed via interact).
    pub panda_sit: bool,
    /// MC `Panda` FLAG_ON_BACK — lazy-panda lie-on-back pose
    /// (`PandaLieOnBackGoal`).
    pub panda_on_back: bool,
    /// MC `Panda` EAT_COUNTER — 0 = not eating; counts up while
    /// sitting-eating, finishes past 80 at 1/20 per tick (`handleEating`).
    pub panda_eat_counter: i32,
    /// MC `Panda` UNHAPPY_COUNTER — 32-tick can't-breed sulk
    /// (`PandaBreedGoal`).
    pub panda_unhappy: i32,
    /// MC `Panda` FLAG_SNEEZE + SNEEZE_COUNTER — 0 = not sneezing; the
    /// counter runs 1..=20 then `afterSneeze` (`PandaSneezeGoal`).
    pub panda_sneeze_counter: i32,
    /// MC `Panda.rollCounter` — 0 = not rolling; the roll runs 1..=32
    /// ticks (`PandaRollGoal` + `handleRoll`).
    pub panda_roll_counter: i32,
    /// MC `Panda.rollDelta` — horizontal velocity locked at roll start.
    pub panda_roll_delta: [f64; 2],
    /// MC `Panda.didBite` — non-aggressive pandas bite once per target
    /// (`doHurtTarget`), then `PandaHurtByTargetGoal` drops it.
    pub panda_did_bite: bool,
    /// MC `Panda.gotBamboo` — feeding bamboo mid-fight drops the target.
    pub panda_got_bamboo: bool,
    /// MC `PandaLieOnBackGoal.cooldown` — ticks until the panda may lie
    /// on its back again (200 after getting up).
    pub panda_back_cooldown: i32,
    /// MC `ParrotWanderGoal` flight destination (a tree-canopy spot, or a
    /// landward point when in water); `None` = perched/idle.
    pub parrot_fly_target: Option<[f64; 3]>,
    /// Elapsed ticks flying toward `parrot_fly_target` (give-up timer).
    pub parrot_fly_timer: i32,
    /// MC `Dolphin.getGotFish`: player-fed fish flag for treasure navigation.
    pub dolphin_got_fish: bool,
    /// MC `Dolphin.getMoistnessLevel` (2400 → 0 when dry, dries out at 0).
    pub dolphin_moistness: i32,
    /// MC `DolphinSwimToTreasureGoal.tick`: target position for treasure
    /// navigation (ocean-ruin / shipwreck approximation).
    pub dolphin_treasure_target: Option<[f64; 3]>,
    /// MC `Llama.getStrength` (1–5), set at spawn / bred.
    pub llama_strength: i32,
    /// MC `Llama.didSpit` — cleared after `HurtByTargetGoal.canContinueToUse`
    /// returns false (one revenge spit then disengage).
    pub llama_did_spit: bool,
    /// MC `Llama.caravanHead` — the llama this one follows in a caravan chain.
    pub llama_caravan_head: Option<u64>,
    /// MC `Llama.caravanTail` — the llama following this one.
    pub llama_caravan_tail: Option<u64>,
    /// MC `RangedAttackGoal(1.25, 40, 20.0)` cooldown between spit attacks.
    pub llama_spit_cooldown: i32,
    /// MC `Hoglin.timeInOverworld` — ticks spent in the Overworld dimension.
    /// Reaches 300 → conversion to Zoglin.
    pub hoglin_time_in_overworld: i32,
    /// MC `Hoglin.cannotBeHunted` — set via commands / `PersistenceRequired`.
    pub hoglin_cannot_be_hunted: bool,
    /// MC `AbstractHorse.eatingCounter` — counts 0..=50 while eating grass;
    /// cleared when reaching 50 or when the horse stops eating.
    pub horse_eating_timer: i32,
    /// MC `Strider.isSuffocating` — true when not in lava (the strider
    /// shivers and loses movement speed via `SUFFOCATING_MODIFIER` -0.34×).
    pub strider_suffocating: bool,
    /// MC `Bee.hasNectar()` flag — set true when pollination completes.
    pub bee_has_nectar: bool,
    /// MC `Bee.hasStung()` flag — set true after a successful sting hit;
    /// once true the bee enters the 1200-tick death countdown and can no
    /// longer attack.
    pub bee_has_stung: bool,
    /// MC `Bee.timeSinceSting` — counts up from 0 post-sting; at 1200 the
    /// bee dies (`STING_DEATH_COUNTDOWN`).
    pub bee_sting_death_timer: i32,
    /// Hover wander target (like `bat_target` for Bat).
    pub bee_wander_target: Option<[i32; 3]>,
    /// MC `Bee.underWaterTicks` (Bee.java:379-387) — 20 ticks underwater
    /// before the bee takes 1.0 drown damage (`customServerAiStep`).
    pub bee_underwater_ticks: i32,
    /// MC `BeePollinateGoal` state: 0 = idle, 1 = flying to flower,
    /// 2 = pollinating (hovering at the flower).
    pub bee_pollinating_state: u8,
    /// MC `BeePollinateGoal.successfulPollinatingTicks` — > 400 completes
    /// pollination and sets `hasNectar` on stop.
    pub bee_pollinate_ticks: i32,
    /// MC `Bee.savedFlowerPos` — the flower being pollinated.
    pub bee_flower_pos: Option<[i32; 3]>,
    /// MC `Bee.remainingCooldownBeforeLocatingNewFlower` — 20-60 after a
    /// failed search, 200 after a completed pollination.
    pub bee_flower_cooldown: i32,
    /// MC `Endermite.limitedLifespan` — counts up from spawn; despawns at 2400
    /// ticks (2 minutes), matching MC `MAX_LIFETIME`.
    pub endermite_lifetime: i32,
    /// MC `Silverfish.WakeUpFriendsGoal` — ticks until nearby infested block is
    /// broken to spawn an ally (0 = idle, >0 = counting down).
    pub silverfish_call_help: i32,
    /// MC `Axolotl.PLAY_DEAD_TICKS` — remaining play-dead ticks (0 = active).
    pub axolotl_playing_dead: i32,
    /// MC `Mob.ambientSoundTime` — ticks until next ambient sound (0 = play next tick).
    pub ambient_sound_time: i32,
    /// MC `Shulker` peek amount 0..100 (0=closed, 100=fully open for attack).
    pub shulker_peek: u8,
    /// MC `ShulkerAttackGoal.attackTime` — ticks until next shot.
    pub shulker_attack_timer: i32,
    /// MC `ShulkerPeekGoal.peekTime` — remaining idle peek ticks.
    pub shulker_idle_peek: i32,
    /// MC `Shulker.DATA_ATTACH_FACE_ID` — the `Direction` ordinal (0..=5)
    /// the shulker is attached to. MC's `DEFAULT_ATTACH_FACE` is DOWN (0).
    pub shulker_attach_face: u8,
    /// MC `Shulker.currentPeekAmount` — the lerped 0..1 shell openness that
    /// eases ±0.05/tick toward `shulker_peek / 100` (`updatePeekAmount`).
    pub shulker_peek_amount: f32,
    /// MC `Vex` FLAG_IS_CHARGING — the vex is mid charge-attack dash.
    pub vex_is_charging: bool,
    /// MC `Vex.hasLimitedLife` — true for evoker-summoned vexes.
    pub vex_has_limited_life: bool,
    /// MC `Vex.limitedLifeTicks` — countdown; at 0 resets to 20 and takes
    /// 1.0 starve damage.
    pub vex_limited_life_ticks: i32,
    /// MC `Vex.boundOrigin` — the block the vex wanders around; `None` uses
    /// the current position (`BlockPosOption`).
    pub vex_bound_origin: Option<[i32; 3]>,
    /// MC `VexRandomMoveGoal` one-shot wander destination; `None` = idle.
    pub vex_wander_target: Option<[f64; 3]>,
    /// MC `PhantomSweepAttackGoal.catSearchTick` — the phantom re-scans for
    /// cats every 20 ticks while swooping; a cat within 16 blocks scares it
    /// back to CIRCLE with the target dropped.
    pub phantom_cat_scan: i32,
    /// MC `BreezeShoot` burst state (approximation of the BREEZE_SHOOT
    /// memory cycle): shots remaining in the current burst (3 per burst).
    pub breeze_burst: i32,
    /// Ticks until the next Breeze burst re-arms (120 rest between bursts).
    pub breeze_rest: i32,
    /// MC `Shoot.SHOOT_INITIAL_DELAY_TICKS` charge countdown (15) — the
    /// breeze stands still while > 0 charging a wind charge.
    pub breeze_charge: i32,
    /// MC `Shoot.SHOOT_RECOVER_DELAY_TICKS` (4) — brief recover pause after
    /// firing before the next charge starts.
    pub breeze_recover: i32,
    /// MC `LongJump` jump countdown — when 0 the breeze leaps at the target.
    pub breeze_jump_timer: i32,
    /// MC `Warden` IS_EMERGING — dormant until the player comes within 16
    /// blocks, then the 134-tick emerge animation runs (no movement).
    pub warden_dormant: bool,
    /// MC `WardenAi.EMERGE_DURATION` (134) countdown while emerging.
    pub warden_emerge_ticks: i32,
    /// MC `Warden.angerManagement` anger level 0..150 (CALM < 40,
    /// AGITATED < 80, ANGRY >= 80). Damage taken +20, proximity +1/tick.
    pub warden_anger: i32,
    /// MC `TryToSniff` SNIFF_COOLDOWN (100) — at 0 the warden starts a
    /// sniff cycle when it has no target.
    pub warden_sniff_cooldown: i32,
    /// MC `Sniffing` SNIFFING_DURATION (84) — remaining sniff ticks (>0
    /// stands still sniffing).
    pub warden_sniff_ticks: i32,
    /// MC `SonicBoom` behavior duration countdown (60); the boom fires at
    /// tick 34 (`TICKS_BEFORE_PLAYING_SOUND`).
    pub warden_sonic_ticks: i32,
    /// MC `SonicBoom.COOLDOWN` (40) — ticks until the next sonic boom.
    pub warden_sonic_cooldown: i32,
    /// MC `Warden.DARKNESS_INTERVAL` (120) — ticks until the next
    /// DARKNESS(260) application to players within 20 blocks while angry.
    pub warden_darkness_timer: i32,
    /// MC `EnderDragon.phaseManager` phase: 0 = HOVERING, 1 = STRAFE_PLAYER,
    /// 2 = CHARGE_PLAYER, 3 = SITTING_FLAMING, 4 = DYING (engine subset).
    pub dragon_phase: i32,
    /// Per-phase countdown (fireball interval, charge duration, breath ticks).
    pub dragon_phase_timer: i32,
    /// Hover orbit centre (the end island at 100,48,0 — MC's portal circle).
    pub dragon_anchor: Option<[f64; 3]>,
    /// Current orbit angle around `dragon_anchor` (radians).
    pub dragon_angle: f64,
    /// MC `DragonStrafePlayerPhase.fireballCharge` — counts to 5 then fires.
    pub dragon_fireball_charge: i32,
    /// MC `WitherBoss.invulnerableTicks` (220 on spawn); at 0 the spawn
    /// explosion (power 7) fires.
    pub wither_invuln_ticks: i32,
    /// MC `WitherBoss.nextHeadUpdate` for the two side heads: ticks until
    /// each side head shoots a skull (10 + nextInt(10), or 40 + nextInt(20)
    /// after a successful shot).
    pub wither_head_timers: [i32; 2],
    /// MC `WitherBoss.destroyBlocksTick` — 20-tick countdown after being
    /// hurt, then blocks in the wither's box are destroyed (mobGriefing).
    pub wither_destroy_timer: i32,
    /// Dash state: > 0 = dashing at the target (task-scope approximation of
    /// the below-half-health aggression; MC has no dash goal).
    pub wither_dash_ticks: i32,
    /// Dash cooldown — ticks until the next dash can start.
    pub wither_dash_cooldown: i32,
    /// MC `AllayStrollGoal` (RandomStrollGoal speed 1.0) — current wander
    /// destination; `None` = idle.
    pub allay_wander_target: Option<[i32; 3]>,
    /// MC `Piglin.timeInOverworld` — ticks spent in the Overworld dimension.
    /// Reaches 300 → conversion to ZombifiedPiglin (Piglin.CONVERSION_TIME).
    pub piglin_time_in_overworld: i32,
    /// MC `PiglinAi.ADMIRE_DURATION` countdown — while > 0 the piglin is
    /// admiring a gold ingot in its offhand (119 ticks) and cannot target.
    pub piglin_admiring_ticks: i32,
    /// MC `PiglinAi.HIT_BY_PLAYER_MEMORY_TIMEOUT` countdown — while > 0 the
    /// piglin ignores line-of-sight when targeting its anger target (ANGRY_AT).
    pub piglin_anger_ticks: i32,
    /// MC `Piglin` adult 50% spawn roll — the piglin spawned with a crossbow.
    pub piglin_uses_crossbow: bool,
    /// MC `PiglinAi.BABY_FLEE_DURATION` countdown — while > 0 a baby piglin
    /// flees from the player that hit it (100 ticks), mirroring AVOID_TARGET.
    pub piglin_avoid_ticks: i32,
    /// MC `PiglinAi.HIT_BY_PLAYER_MEMORY_TIMEOUT` for ADMIRING_DISABLED —
    /// while > 0 the piglin cannot admire gold (400 ticks after being hit).
    pub piglin_admiring_disabled_ticks: i32,
    /// MC `PiglinAi.HUNTED_RECENTLY` countdown — while > 0 the piglin cannot
    /// start hunting hoglins (set 600–2400 ticks at spawn).
    pub piglin_hunted_recently_ticks: i32,
    /// MC `Illusioner.MirrorSpellGoal.nextAttackTickCount` — ticks until the
    /// next mirror-spell cast (interval 340).
    pub illusioner_mirror_timer: i32,
    /// MC `Illusioner.BlindnessSpellGoal.nextAttackTickCount` — ticks until
    /// the next blindness-spell cast (interval 180).
    pub illusioner_blindness_timer: i32,
    /// Pending spell queued while `illusioner_casting_ticks > 0`:
    /// 0 = none, 1 = mirror (INVISIBILITY 1200), 2 = blindness (BLINDNESS 400).
    pub illusioner_pending_spell: u8,
    /// MC `SpellcasterIllager.SpellcasterCastingSpellGoal` — remaining ticks
    /// the illusioner is locked mid-cast (move + look frozen), 20 ticks.
    pub illusioner_casting_ticks: i32,
    /// MC `Illusioner.BlindnessSpellGoal` last-cast target id — blindness is
    /// only re-cast when the target changes.
    pub illusioner_last_target_id: u64,
    /// MC `Zombie.canBreakDoors` — rolled at `finalizeSpawn`
    /// (`nextFloat() < specialMultiplier * 0.1F`; leader zombies force true);
    /// drives `BreakDoorGoal` registration (priority 1, HARD difficulty only).
    pub zombie_can_break_doors: bool,
    /// MC `BreakDoorGoal.breakTime` — ticks spent battering the current door;
    /// the door is removed at `getDoorBreakTime()` (240).
    pub zombie_door_break_time: i32,
    /// MC `BreakDoorGoal.doorPos` — the wooden door block being broken
    /// (`None` = not battering a door).
    pub zombie_door_pos: Option<[i32; 3]>,
    /// MC `Drowned` main-hand trident (`populateDefaultEquipmentSlots`
    /// 10% roll → 10/16 trident); gates `DrownedTridentAttackGoal`.
    pub drowned_has_trident: bool,
    /// MC `Zombie.inWaterTime` — ticks the zombie's eyes have been in
    /// water; resets to -1 on dry ticks, triggers the 300-tick
    /// under-water conversion at 600.
    pub zombie_in_water_time: i32,
    /// MC `Zombie.conversionTime` — -1 = not converting; otherwise
    /// counts down and converts to Drowned at 0.
    pub zombie_conversion_time: i32,
    /// MC `RangedAttackGoal.attackTime` — trident throw countdown for the
    /// `DrownedTridentAttackGoal` (interval 40). -1 = goal stopped.
    pub drowned_trident_time: i32,
    /// MC `RangedAttackGoal.seeTime` — consecutive LOS ticks; ≥ 5 the
    /// drowned stands still to throw.
    pub drowned_see_time: i32,
    /// MC `ZombifiedPiglin.populateDefaultEquipmentSlots` — main hand is a
    /// golden spear 5% (`random.nextInt(20) == 0`), else a golden sword;
    /// gates `SpearUseGoal` (priority 1).
    pub zombified_piglin_has_spear: bool,
    /// MC `ZombifiedPiglin.ticksUntilNextAlert` — countdown between
    /// `alertOthers()` group-anger spreads (`ALERT_INTERVAL` 4-6 s).
    pub piglin_alert_ticks: i32,
    /// Whether the piglin had a target last tick — `setTarget` samples the
    /// first alert interval only when acquiring a target from null.
    pub piglin_target_prev: bool,
    /// Whether the angry +0.05 `SPEED_MODIFIER_ATTACKING` (adult) is
    /// currently applied to the entity's `MobProperties.speed`.
    pub piglin_speed_boosted: bool,
    /// MC `EnderMan.targetChangeTime` — `tickCount` at the last `setTarget`;
    /// the daylight de-aggro (`customServerAiStep`) needs
    /// `tickCount >= targetChangeTime + 600` (`MIN_DEAGGRESSION_TIME`).
    pub enderman_target_change_time: i32,
    /// MC `GoalSelector` running state of `EndermanTakeBlockGoal`
    /// (priority 11). `GoalSelector.tick` (1.21.11) starts a non-running
    /// goal when its `canUse()` rolls, then ticks every running goal each
    /// tick; these goals don't override `canContinueToUse` (default true),
    /// so once started they keep acting every tick until the mob dies.
    pub enderman_take_active: bool,
    /// MC running state of `EndermanLeaveBlockGoal` (priority 10).
    pub enderman_leave_active: bool,
    /// MC `SpearUseGoal.SpearUseState` — 0 = not engaged (approach),
    /// 1 = winding up the kinetic spear (`engageTime`), 2 = fleeing.
    pub spear_state: i32,
    /// MC `SpearUseState.engageTime` — windup countdown
    /// (`getKineticWeaponUseDuration()` = reducedTickDelay(289) = 144).
    pub spear_engage_time: i32,
    /// MC `SpearUseState.fleeingTime` — flee countdown (done at 100).
    pub spear_flee_time: i32,
    /// MC `SpearUseState.awayPos` — the flee destination.
    pub spear_away_pos: Option<[f64; 3]>,
    /// MC `KineticWeapon.contactCooldownTicks` — per-victim stab cooldown
    /// (10 ticks) while the spear is being swung.
    pub spear_contact_cooldown: i32,
    /// MC `RangedAttackGoal.seeTime` — consecutive line-of-sight ticks toward
    /// the target; the witch holds position only after 5 (`Witch` goal 2
    /// `RangedAttackGoal(1.0, 60, 10.0)`).
    pub witch_see_time: i32,
    /// MC `Witch.isDrinkingPotion` — the witch is mid-drink; the
    /// `SPEED_MODIFIER_DRINKING` (−0.25 ADD_VALUE on the 0.25 movement-speed
    /// base) zeroes her speed and `performRangedAttack` no-ops.
    pub witch_drinking: bool,
    /// MC `Witch.usingTime` — counts down from the potion use duration (32);
    /// the drink's effects apply when it reaches 0.
    pub witch_using_time: i32,
    /// The potion being drunk (`Witch.aiStep` picks it before the drink so
    /// the effects apply on completion).
    pub witch_drink: Option<PotionKind>,
    /// MC `RangedAttackGoal.attackTime` — starts at −1 (goal start), is armed
    /// to `attackInterval` (60) on the first tick, counts down to 0 to fire.
    pub witch_attack_time: i32,
    /// MC `SpellcasterIllager.spellCastingTickCount` — remaining ticks of the
    /// current spell. > 0 locks movement (`SpellcasterCastingSpellGoal`,
    /// priority 1, MOVE+LOOK) and blocks every `SpellcasterUseSpellGoal`
    /// (`canUse` = `!isCastingSpell()`). Counted in `customServerAiStep` on
    /// every server tick regardless of target.
    pub evoker_casting_ticks: i32,
    /// MC `SpellcasterUseSpellGoal.attackWarmupDelay` — the spell's
    /// `performSpellCasting` fires when this reaches 0 (`adjustedTickDelay` =
    /// `reducedTickDelay` = `ceil(i/2)` on the server: 10 for summon/fangs,
    /// 20 for wololo). Only decremented while the goal runs.
    pub evoker_warmup_ticks: i32,
    /// The queued evoker spell: 0 = none, 1 = summon vex, 2 = fangs,
    /// 3 = wololo (`SpellcasterIllager.IllagerSpell` id).
    pub evoker_pending_spell: u8,
    /// MC `SpellcasterUseSpellGoal.nextAttackTickCount` countdowns — each
    /// spell re-arms its own interval on start (summon 340, attack 100,
    /// wololo 140). Counted down every tick, like MC's absolute tick count.
    pub evoker_summon_timer: i32,
    /// MC `EvokerAttackSpellGoal` interval countdown (getCastingInterval 100).
    pub evoker_attack_timer: i32,
    /// MC `EvokerWololoSpellGoal` interval countdown (getCastingInterval 140).
    pub evoker_wololo_timer: i32,
    /// MC `Evoker.wololoTarget` — the blue sheep being recolored; the wololo
    /// goal's `canContinueToUse` keeps it running while this survives.
    pub evoker_wololo_target: Option<Entity>,
    /// MC `RandomStrollGoal(0.6)` wander destination — the evoker never
    /// chases (its spell goals carry no MOVE flag), it only strolls.
    pub evoker_stroll_target: Option<[i32; 3]>,
    /// MC `Ravager.attackTick` — remaining ticks of the attack animation
    /// (ATTACK_DURATION = 10). Counted down in `aiStep`; also sets
    /// `isImmobile` while > 0.
    pub ravager_attack_tick: i32,
    /// MC `Ravager.stunnedTick` — remaining ticks of the stun after a blocked
    /// attack (STUN_DURATION = 40). While > 0 the ravager cannot move, loses
    /// line of sight, and slowly recovers (`isStunned`).
    pub ravager_stunned_tick: i32,
    /// MC `Ravager.roarTick` — remaining ticks of the roar animation
    /// (ROAR_DURATION = 20); the roar's damage+knockback fires at `roarTick
    /// == 10` via `roar()`, then `playSound`/`damageEnemies`.
    pub ravager_roar_tick: i32,
    /// MC `Ravager.speed` — the lerped movement speed (`Mth.lerp(0.1,
    /// current, target != null ? 0.35 : 0.3)`), used by `MeleeAttackGoal`.
    /// Initialized to 0.3.
    pub ravager_speed: f32,
    /// MC `PatrollingMonster.patrolLeader` — true when this mob is the leader
    /// of a patrol (only set on the patrol's leader via `setPatrolLeader`).
    pub patrol_leader: bool,
    /// MC `PatrollingMonster.patrolling` — whether this mob is in a patrol
    /// (governs `removeWhenFarAway = !patrolling || d0 > 16384`).
    pub patrolling: bool,
    /// MC `PatrollingMonster.patrolTarget` — the current patrol waypoint
    /// (`setPatrolTarget`), `None` when not patrolling.
    pub patrol_target: Option<[i32; 3]>,
    /// MC `Goat.DATA_HAS_LEFT_HORN` — false once the horn is dropped by a
    /// ram against a `#snaps_goat_horn` block (`dropHorn` clears one at a
    /// time; babies are born without horns).
    pub goat_has_left_horn: bool,
    /// MC `Goat.DATA_HAS_RIGHT_HORN`.
    pub goat_has_right_horn: bool,
    /// MC `ShootTongue.State` — 0 = DONE, 1 = MOVE_TO_TARGET,
    /// 2 = CATCH_ANIMATION, 3 = EAT_ANIMATION.
    pub frog_tongue_state: u8,
    /// MC `ShootTongue.eatAnimationTimer` — shared catch/eat countdown.
    pub frog_tongue_timer: i32,
    /// MC `ShootTongue.calculatePathCounter` — walk-target re-issue every
    /// 10 ticks while moving toward the tongue target.
    pub frog_tongue_path_timer: i32,
    /// MC `Frog.tongueTarget` — the entity currently being eaten (entity id).
    pub frog_tongue_target: Option<Entity>,
    /// MC `Frog` IS_PREGNANT memory — set by `spawnChildFromBreeding`;
    /// cleared when `TryLaySpawnOnWaterNearLand` places the frogspawn block.
    pub frog_pregnant: bool,
    /// MC `Creaking.CAN_MOVE` — false while a player is looking at it
    /// (`checkCanMove`); the creaking is frozen when false.
    pub creaking_can_move: bool,
    /// MC `Creaking.IS_ACTIVE` — set when a player's stare activates the
    /// creaking (first direct stare within 12 blocks); gates `StartAttacking`.
    pub creaking_active: bool,
    /// MC `Creaking.IS_TEARING_DOWN` — true once `tearDown` begins (death
    /// effects + CREAKING_TWITCH sound); no more damage can be dealt.
    pub creaking_tearing_down: bool,
    /// MC `Creaking.HOME_POS` — the creaking heart block position this
    /// creaking is bound to (`setTransient`); `None` = heartless.
    pub creaking_home: Option<[i32; 3]>,
    /// MC `Creaking.attackAnimationRemainingTicks` — 15-tick attack wind-up
    /// (`doHurtTarget`); while > 0 the creaking is immobile and swings.
    pub creaking_attack_anim: i32,
    /// MC `Creaking.invulnerabilityAnimationRemainingTicks` — 8-tick invuln
    /// flash after a heart-absorbed hit (`creakingHurt`).
    pub creaking_invuln_anim: i32,
    /// MC `Creaking.playerIsStuckInYou` — consecutive ticks a player's eye is
    /// inside the creaking's bounding box; `> 4` frees it from its heart.
    pub creaking_stuck_counter: i32,
    /// MC `Sniffer.DATA_STATE` — `Sniffer.State` id (0 IDLING, 1 FEELING_HAPPY,
    /// 2 SCENTING, 3 SNIFFING, 4 SEARCHING, 5 DIGGING, 6 RISING).
    pub sniffer_state: u8,
    /// MC `SnifferAi` SNIFFER_SNIFFING_TARGET memory — the diggable block the
    /// sniffer walks to before digging; its presence with WALK_TARGET selects
    /// the SNIFF activity. `None` = no target.
    pub sniffer_sniffing_target: Option<[i32; 3]>,
    /// MC `SnifferAi` WALK_TARGET memory — where the sniffer is currently
    /// walking (the sniffing target at 1.25F during SEARCHING, or a stroll /
    /// look-derived target during IDLE).
    pub sniffer_walk_target: Option<[i32; 3]>,
    /// MC `SnifferAi` SNIFFER_DIGGING memory — true while the DIG activity
    /// (Digging + FinishedDigging) is selected.
    pub sniffer_digging: bool,
    /// MC `SnifferAi` SNIFFER_HAPPY memory — true between a completed dig and
    /// the IDLE FeelingHappy behavior.
    pub sniffer_happy: bool,
    /// MC `SnifferAi` SNIFF_COOLDOWN — remaining ticks before the sniffer can
    /// sniff again (9600 after a timed-out dig).
    pub sniffer_sniff_cooldown: i32,
    /// MC `Sniffer.DATA_DROP_SEED_AT_TICK` — the entity tick count the digging
    /// seed drop fires at (`tickCount + 120`); -1 = none pending.
    pub sniffer_drop_seed_at_tick: i32,
    /// MC `Sniffer` SNIFFER_EXPLORED_POSITIONS memory — dig positions that no
    /// longer yield seeds, capped at 20 (newest first).
    pub sniffer_explored: Vec<[i32; 3]>,
    /// Remaining ticks of the current SnifferAi behavior (Digging 160-180,
    /// FinishedDigging 40, FeelingHappy 40-100, Scenting 40-80, Sniffing
    /// 40-80, Searching 600, RunOne slots); `<= 0` = finished.
    pub sniffer_behavior_duration: i32,
    /// MC `RunOne` pick in the IDLE activity: 0 scenting, 1 sniffing,
    /// 2 set-entity-look, 3 stroll, 4 set-walk-target-from-look, 5 do-nothing.
    pub sniffer_runone_choice: i32,
    /// MC `RandomStroll` wander destination while the stroll slot runs.
    pub sniffer_stroll_target: Option<[i32; 3]>,
    /// MC `Camel.LAST_POSE_CHANGE_TICK` — negative while sitting (the pose
    /// last changed at -gameTime), positive while standing; `getPoseTime() =
    /// gameTime - |lastPoseChange|` and `isInPoseTransition()` =
    /// poseTime < (sitting ? 40 : 52).
    pub camel_last_pose_change: i64,
    /// MC `Camel.dashCooldown` — 55 after a dash, counted down every tick;
    /// 0 = ready (drives the +0.1 sprint bonus in `getRiddenSpeed`).
    pub camel_dash_cooldown: i32,
    /// MC `Camel.DASH` — true while dashing; cleared in `Camel.tick` once
    /// dashCooldown < 50 and grounded / in liquid / a passenger.
    pub camel_dashing: bool,
    /// Remaining ticks of the current CamelAi IDLE RunOne slot.
    pub camel_behavior_duration: i32,
    /// MC `RunOne` pick in the IDLE activity: 0 stroll, 1 look-walk, 2 sit,
    /// 3 do-nothing.
    pub camel_runone_choice: i32,
    /// MC `RandomStroll` wander destination for the camel's stroll slot.
    pub camel_stroll_target: Option<[i32; 3]>,
    // ── Armadillo (MC Armadillo.java / ArmadilloAi.java) ─────────────────
    /// `ARMADILLO_STATE` entity-data ordinal: 0 = IDLE, 1 = ROLLING,
    /// 2 = SCARED, 3 = UNROLLING.
    pub armadillo_state: u8,
    /// `inStateTicks` — ticks since the state last changed; `Armadillo.tick`
    /// increments it and `onSyncedDataUpdated` resets it on `switchToState`
    /// (Armadillo.java:109-116, 154-166).
    pub armadillo_state_ticks: i32,
    /// `DANGER_DETECTED_RECENTLY` memory expiry game tick (0 = absent).
    pub armadillo_danger_until: i64,
    /// `ArmadilloBallUp.nextPeekTimer` — ticks until the next peek.
    pub armadillo_next_peek: i32,
    /// `ArmadilloBallUp.dangerWasAround` — whether the danger memory was
    /// fresh (remaining > 75) last tick.
    pub armadillo_danger_was_around: bool,
    /// `scuteTime` — ticks until the next ARMADILLO_SHED drop.
    pub armadillo_scute_time: i32,
    /// Remaining ticks of the current IDLE RunOne slot.
    pub armadillo_behavior_duration: i32,
    /// MC `RunOne` pick in the IDLE activity: 0 stroll, 1 look-walk,
    /// 2 do-nothing.
    pub armadillo_runone_choice: i32,
    /// MC `RandomStroll` wander destination for the armadillo's stroll slot.
    pub armadillo_stroll_target: Option<[i32; 3]>,
    // ── Happy Ghast (MC HappyGhast.java / HappyGhastAi.java) ──────────────
    /// MC `HappyGhast.serverStillTimeout` — set to 10 when a passenger
    /// dismounts; while > 0 (only after tickCount > 60) the mob cannot be
    /// controlled again (`getControllingPassenger` returns null).
    pub happy_ghast_still_ticks: i32,
    /// MC `BabyFollowAdultGoal` — the id of the adult this baby follows
    /// (re-selected every 10 ticks within 3..16 blocks).
    pub happy_ghast_follow_adult: Option<u64>,
    /// MC `Mob.createNavigation` type — selects the steering behavior applied
    /// to goal velocity in `SimState::navigation_step` (see `NavigationType`
    /// and `navigation_for`).
    pub navigation: NavigationType,
    /// MC `MobNavigation.avoidDamagingBlocks`-equivalent: when `true`, ground
    /// steering refuses destinations whose ground drops more than one block
    /// below the current stand (MC `GroundPathNavigation` only steps onto
    /// nodes within `MobNavigation.getMaxDrop` / `isStableDestination`).
    pub avoid_drops: bool,
    /// MC `JumpControl`-equivalent: ticks remaining before the next auto-jump
    /// (ground navigation jumps over 1-block steps; `JumpControl.tick`
    /// schedules a jump every `jumpDuration` = 10 ticks while the mob may
    /// jump, `Mob.jumpFromGround`).
    pub jump_cooldown: i32,
    /// MC `MoveTowardsRestrictionGoal` — home point the mob returns to when
    /// idle and farther than `restriction_radius` (MC `Mob.setRestrict`,
    /// `getRestrictRadius` default 32). Registered by Blaze, Guardian and
    /// ElderGuardian (priority 3-4, above wander). `None` = unrestricted.
    pub restriction: Option<[f64; 3]>,
    pub restriction_radius: f64,
}

impl MobAi {
    pub fn new(wander_seed: u64) -> Self {
        MobAi {
            active_goals: Vec::new(),
            tick_count: 0,
            wander_seed,
            target: None,
            last_damage_source: None,
            attack_cooldown: 0,
            retarget_timer: 0,
            no_action_time: 0,
            calm_down: 0,
            time_to_recalc_path: 0,
            teleport_time: 0,
            random_look_time: 0,
            random_look_yaw: 0.0,
            slime_jump_delay: 0,
            slime_direction: 0.0,
            slime_direction_timer: 0,
            bat_resting: false,
            bat_target: None,
            squid_movement: [0.0; 3],
            squid_flee_ticks: 0,
            ghast_target: None,
            ghast_float: 0,
            ghast_charge: 0,
            blaze_attack_step: 0,
            blaze_attack_time: 0,
            blaze_last_seen: 0,
            blaze_height_offset: 0.5,
            blaze_height_timer: 0,
            phantom_phase: 0,
            phantom_sweep_timer: 10,
            phantom_anchor: None,
            phantom_angle: 0.0,
            phantom_distance: 0.0,
            phantom_height: 0.0,
            phantom_clockwise: 1.0,
            phantom_speed: 0.1,
            fox_crouch: 0.0,
            fox_pouncing: false,
            fox_faceplant: 0,
            guardian_beam: -100,
            goat_ram_cooldown: -1,
            goat_ram_prepare: 0,
            goat_ram_start: None,
            goat_ram_target_block: None,
            goat_ram_timer: 0,
            goat_ram_point: None,
            goat_ram_dir: [0.0, 0.0],
            goat_jump_cooldown: 600,
            ocelot_attack_time: 0,
            turtle_home: None,
            turtle_going_home: false,
            turtle_home_timer: 0,
            turtle_to_water_timer: 0,
            turtle_travel_pos: None,
            turtle_water_target: None,
            turtle_has_egg: false,
            turtle_laying: false,
            turtle_lay_counter: 0,
            turtle_egg_target: None,
            turtle_lay_rescan: 0,
            panda_sit: false,
            panda_on_back: false,
            panda_eat_counter: 0,
            panda_unhappy: 0,
            panda_sneeze_counter: 0,
            panda_roll_counter: 0,
            panda_roll_delta: [0.0, 0.0],
            panda_did_bite: false,
            panda_got_bamboo: false,
            panda_back_cooldown: 0,
            parrot_fly_target: None,
            parrot_fly_timer: 0,
            dolphin_got_fish: false,
            dolphin_moistness: 2400,
            dolphin_treasure_target: None,
            llama_strength: 1,
            llama_did_spit: false,
            llama_caravan_head: None,
            llama_caravan_tail: None,
            llama_spit_cooldown: 0,
            hoglin_time_in_overworld: 0,
            hoglin_cannot_be_hunted: false,
            horse_eating_timer: 0,
            strider_suffocating: false,
            bee_has_nectar: false,
            bee_has_stung: false,
            bee_sting_death_timer: 0,
            bee_wander_target: None,
            bee_underwater_ticks: 0,
            bee_pollinating_state: 0,
            bee_pollinate_ticks: 0,
            bee_flower_pos: None,
            bee_flower_cooldown: 0,
            endermite_lifetime: 0,
            silverfish_call_help: 0,
            axolotl_playing_dead: 0,
            ambient_sound_time: 0,
            shulker_peek: 0,
            shulker_attack_timer: 20,
            shulker_idle_peek: 0,
            shulker_attach_face: 0, // MC `DEFAULT_ATTACH_FACE` = DOWN
            shulker_peek_amount: 0.0,
            vex_is_charging: false,
            vex_has_limited_life: false,
            vex_limited_life_ticks: 0,
            vex_bound_origin: None,
            vex_wander_target: None,
            phantom_cat_scan: 0,
            breeze_burst: 0,
            breeze_rest: 0,
            breeze_charge: 0,
            breeze_recover: 0,
            breeze_jump_timer: 0,
            warden_dormant: true,
            warden_emerge_ticks: 0,
            warden_anger: 0,
            warden_sniff_cooldown: 100,
            warden_sniff_ticks: 0,
            warden_sonic_ticks: 0,
            warden_sonic_cooldown: 0,
            warden_darkness_timer: 120,
            dragon_phase: 0,
            dragon_phase_timer: 0,
            dragon_anchor: None,
            dragon_angle: 0.0,
            dragon_fireball_charge: 0,
            wither_invuln_ticks: 0,
            wither_head_timers: [0, 0],
            wither_destroy_timer: 0,
            wither_dash_ticks: 0,
            wither_dash_cooldown: 0,
            allay_wander_target: None,
            piglin_time_in_overworld: 0,
            piglin_admiring_ticks: 0,
            piglin_anger_ticks: 0,
            piglin_uses_crossbow: false,
            piglin_avoid_ticks: 0,
            piglin_admiring_disabled_ticks: 0,
            piglin_hunted_recently_ticks: 0,
            illusioner_mirror_timer: 0,
            illusioner_blindness_timer: 0,
            illusioner_pending_spell: 0,
            illusioner_casting_ticks: 0,
            illusioner_last_target_id: 0,
            zombie_can_break_doors: false,
            zombie_door_break_time: 0,
            zombie_door_pos: None,
            drowned_has_trident: false,
            zombie_in_water_time: 0,
            zombie_conversion_time: -1,
            drowned_trident_time: -1,
            drowned_see_time: 0,
            zombified_piglin_has_spear: false,
            piglin_alert_ticks: 0,
            piglin_target_prev: false,
            piglin_speed_boosted: false,
            enderman_target_change_time: 0,
            enderman_take_active: false,
            enderman_leave_active: false,
            spear_state: 0,
            spear_engage_time: 0,
            spear_flee_time: 0,
            spear_away_pos: None,
            spear_contact_cooldown: 0,
            witch_see_time: 0,
            witch_drinking: false,
            witch_using_time: 0,
            witch_drink: None,
            witch_attack_time: -1,
            evoker_casting_ticks: 0,
            evoker_warmup_ticks: 0,
            evoker_pending_spell: 0,
            evoker_summon_timer: 0,
            evoker_attack_timer: 0,
            evoker_wololo_timer: 0,
            evoker_wololo_target: None,
            evoker_stroll_target: None,
            ravager_attack_tick: 0,
            ravager_stunned_tick: 0,
            ravager_roar_tick: 0,
            ravager_speed: 0.3,
            patrol_leader: false,
            patrolling: false,
            patrol_target: None,
            goat_has_left_horn: true,
            goat_has_right_horn: true,
            frog_tongue_state: 0,
            frog_tongue_timer: 0,
            frog_tongue_path_timer: 0,
            frog_tongue_target: None,
            frog_pregnant: false,
            creaking_can_move: true,
            creaking_active: false,
            creaking_tearing_down: false,
            creaking_home: None,
            creaking_attack_anim: 0,
            creaking_invuln_anim: 0,
            creaking_stuck_counter: 0,
            sniffer_state: 0,
            sniffer_sniffing_target: None,
            sniffer_walk_target: None,
            sniffer_digging: false,
            sniffer_happy: false,
            sniffer_sniff_cooldown: 0,
            sniffer_drop_seed_at_tick: -1,
            sniffer_explored: Vec::new(),
            sniffer_behavior_duration: -1,
            sniffer_runone_choice: -1,
            sniffer_stroll_target: None,
            camel_last_pose_change: 0,
            camel_dash_cooldown: 0,
            camel_dashing: false,
            camel_behavior_duration: -1,
            camel_runone_choice: -1,
            camel_stroll_target: None,
            armadillo_state: 0,
            armadillo_state_ticks: 0,
            armadillo_danger_until: 0,
            armadillo_next_peek: 0,
            armadillo_danger_was_around: false,
            // MC `Armadillo` constructor: `scuteTime = pickNextScuteDropTime()`
            // = `nextInt(6000) + 6000` — rolled from the spawn seed here.
            armadillo_scute_time: 6000 + (wander_seed % 6000) as i32,
            armadillo_behavior_duration: -1,
            armadillo_runone_choice: -1,
            armadillo_stroll_target: None,
            happy_ghast_still_ticks: 0,
            happy_ghast_follow_adult: None,
            navigation: NavigationType::Ground,
            avoid_drops: false,
            jump_cooldown: 0,
            restriction: None,
            restriction_radius: 32.0,
        }
    }

    /// Update AI for one tick.
    pub fn tick(&mut self, _dt: f64) {
        self.tick_count += 1;

        // Decrement goal durations.
        for goal in &mut self.active_goals {
            goal.duration -= 1;
        }

        // Remove expired goals.
        self.active_goals.retain(|g| g.duration > 0);
    }

    // ── Camel pose (MC `Camel` LAST_POSE_CHANGE_TICK semantics) ─────────────

    /// MC `Camel.getPoseTime()` = `gameTime - |lastPoseChange|`.
    pub fn camel_pose_time(&self, game_time: i64) -> i64 {
        game_time - self.camel_last_pose_change.abs()
    }

    /// MC `Camel.isCamelSitting()` = `lastPoseChange < 0`.
    pub fn is_camel_sitting(&self) -> bool {
        self.camel_last_pose_change < 0
    }

    /// MC `Camel.isInPoseTransition()` =
    /// `poseTime < (sitting ? 40 : 52)`.
    pub fn is_camel_in_transition(&self, game_time: i64) -> bool {
        let sitting = self.is_camel_sitting();
        self.camel_pose_time(game_time) < if sitting { 40 } else { 52 }
    }

    /// MC `Camel.refuseToMove()` = sitting || inPoseTransition.
    pub fn camel_refuse_to_move(&self, game_time: i64) -> bool {
        self.is_camel_sitting() || self.is_camel_in_transition(game_time)
    }

    /// Add a goal if no higher-priority goal is active.
    pub fn add_goal(&mut self, goal: ActiveGoal) {
        // Check if a higher-priority goal is already active.
        let has_higher_priority = self
            .active_goals
            .iter()
            .any(|g| g.priority < goal.priority);

        if !has_higher_priority {
            self.active_goals.push(goal);
            // Sort by priority.
            self.active_goals.sort_by_key(|g| g.priority);
        }
    }

    /// Remove all goals of a specific type.
    pub fn remove_goal(&mut self, goal_type: &GoalType) {
        self.active_goals.retain(|g| &g.goal_type != goal_type);
    }

    /// Check if a goal type is active.
    pub fn has_goal(&self, goal_type: &GoalType) -> bool {
        self.active_goals.iter().any(|g| &g.goal_type == goal_type)
    }

    /// Get the highest-priority active goal.
    pub fn current_goal(&self) -> Option<&ActiveGoal> {
        self.active_goals.first()
    }
}

/// Mob type properties.
#[derive(Debug, Clone, PartialEq)]
pub struct MobProperties {
    /// Movement speed (blocks/tick).
    pub speed: f64,
    /// Max health.
    pub max_health: f32,
    /// Attack damage.
    pub attack_damage: f32,
    /// Attack range (blocks).
    pub attack_range: f64,
    /// Whether this mob is hostile.
    pub is_hostile: bool,
    /// Whether this mob is passive.
    pub is_passive: bool,
    /// Whether this mob can swim.
    pub can_swim: bool,
    /// Whether this mob burns in sunlight.
    pub burns_in_sunlight: bool,
    /// Despawn distance (blocks).
    pub despawn_distance: f64,
    /// Armor points (MC `Attributes.ARMOR`, e.g. zombie = 2).
    pub armor: f32,
    /// Target acquisition range (MC `Attributes.FOLLOW_RANGE`).
    pub follow_range: f64,
}

impl MobProperties {
    /// Cow properties.
    pub fn cow() -> Self {
        MobProperties {
            speed: 0.2,
            max_health: 10.0,
            attack_damage: 0.0,
            attack_range: 0.0,
            is_hostile: false,
            is_passive: true,
            can_swim: true,
            burns_in_sunlight: false,
            despawn_distance: 128.0,
            armor: 0.0,
            follow_range: 16.0,
        }
    }

    /// Pig properties.
    pub fn pig() -> Self {
        MobProperties {
            speed: 0.25,
            max_health: 10.0,
            attack_damage: 0.0,
            attack_range: 0.0,
            is_hostile: false,
            is_passive: true,
            can_swim: true,
            burns_in_sunlight: false,
            despawn_distance: 128.0,
            armor: 0.0,
            follow_range: 16.0,
        }
    }

    /// Sheep properties.
    pub fn sheep() -> Self {
        MobProperties {
            speed: 0.23,
            max_health: 8.0,
            attack_damage: 0.0,
            attack_range: 0.0,
            is_hostile: false,
            is_passive: true,
            can_swim: true,
            burns_in_sunlight: false,
            despawn_distance: 128.0,
            armor: 0.0,
            follow_range: 16.0,
        }
    }

    /// Chicken properties.
    pub fn chicken() -> Self {
        MobProperties {
            speed: 0.25,
            max_health: 4.0,
            attack_damage: 0.0,
            attack_range: 0.0,
            is_hostile: false,
            is_passive: true,
            can_swim: true,
            burns_in_sunlight: false,
            despawn_distance: 128.0,
            armor: 0.0,
            follow_range: 16.0,
        }
    }

    /// Zombie properties.
    pub fn zombie() -> Self {
        MobProperties {
            speed: 0.23,
            max_health: 20.0,
            attack_damage: 3.0,
            attack_range: 1.5,
            is_hostile: true,
            is_passive: false,
            can_swim: true,
            burns_in_sunlight: true,
            despawn_distance: 128.0,
            armor: 2.0,
            follow_range: 35.0,
        }
    }

    /// Skeleton properties.
    pub fn skeleton() -> Self {
        MobProperties {
            speed: 0.25,
            max_health: 20.0,
            attack_damage: 2.0,
            attack_range: 15.0, // Ranged attack
            is_hostile: true,
            is_passive: false,
            can_swim: true,
            burns_in_sunlight: true,
            despawn_distance: 128.0,
            armor: 0.0,
            follow_range: 16.0,
        }
    }

    /// Spider properties.
    pub fn spider() -> Self {
        MobProperties {
            speed: 0.3,
            max_health: 16.0,
            attack_damage: 2.0,
            attack_range: 1.5,
            is_hostile: true,
            is_passive: false,
            can_swim: true,
            burns_in_sunlight: false,
            despawn_distance: 128.0,
            armor: 0.0,
            follow_range: 16.0,
        }
    }

    /// Creeper properties.
    pub fn creeper() -> Self {
        MobProperties {
            speed: 0.25,
            max_health: 20.0,
            attack_damage: 0.0, // Explodes instead
            attack_range: 3.0,  // Explosion radius
            is_hostile: true,
            is_passive: false,
            can_swim: true,
            burns_in_sunlight: false,
            despawn_distance: 128.0,
            armor: 0.0,
            follow_range: 16.0,
        }
    }

    /// Vex properties (MC MaxHealth=14.0, AttackDamage=4.0).
    pub fn vex() -> Self {
        MobProperties {
            speed: 0.25,
            max_health: 14.0,
            attack_damage: 4.0,
            attack_range: 1.5,
            is_hostile: true,
            is_passive: false,
            can_swim: false,
            burns_in_sunlight: false,
            despawn_distance: 128.0,
            armor: 0.0,
            follow_range: 16.0,
        }
    }
}

/// Calculate wander target position.
/// Returns a random position within `radius` blocks of the current position.
pub fn calculate_wander_target(
    pos: &Position,
    radius: f64,
    seed: u64,
) -> (f64, f64, f64) {
    // Simple deterministic pseudo-random based on seed and position.
    let hash = seed
        .wrapping_add((pos.x * 1000.0) as u64)
        .wrapping_mul(31)
        .wrapping_add((pos.z * 1000.0) as u64);

    let angle = (hash % 360) as f64 * std::f64::consts::PI / 180.0;
    let dist = ((hash >> 16) % 100) as f64 / 100.0 * radius;

    (
        pos.x + angle.cos() * dist,
        pos.y,
        pos.z + angle.sin() * dist,
    )
}

/// MC `Slime.getJumpDelay` (`random.nextInt(20) + 10`) with the two MC
/// overrides: `MagmaCube.getJumpDelay` multiplies by 4, and
/// `Slime.SlimeMoveControl.tick` divides the result by 3 while aggressive
/// (i.e. while `SlimeAttackGoal` is running). `roll` is the nextInt(20) draw.
pub fn slime_jump_delay(roll: i32, aggressive: bool, magma_cube: bool) -> i32 {
    let mut delay = roll + 10;
    if magma_cube {
        delay *= 4;
    }
    if aggressive {
        delay /= 3;
    }
    delay
}

/// MC `Bat.customServerAiStep` flight steering: nudge each velocity component
/// 10% toward `signum(delta) * (0.5, 0.7, 0.5)` every tick, where `delta` is
/// `target + (0.5, 0.1, 0.5) - position`.
pub fn bat_steer(vel: (f64, f64, f64), delta: (f64, f64, f64)) -> (f64, f64, f64) {
    (
        vel.0 + (delta.0.signum() * 0.5 - vel.0) * 0.1,
        vel.1 + (delta.1.signum() * 0.7 - vel.1) * 0.1,
        vel.2 + (delta.2.signum() * 0.5 - vel.2) * 0.1,
    )
}

/// MC `Ghast.GhastMoveControl.tick`: every few ticks the ghast adds an
/// impulse of `FLYING_SPEED * 5/3` (0.06 × 5/3 = 0.1) in the normalized
/// direction of its wander target.
pub fn ghast_impulse(vel: (f64, f64, f64), delta: (f64, f64, f64)) -> (f64, f64, f64) {
    let len = (delta.0 * delta.0 + delta.1 * delta.1 + delta.2 * delta.2).sqrt();
    if len < 1e-8 {
        return vel;
    }
    let s = 0.1 / len;
    (
        vel.0 + delta.0 * s,
        vel.1 + delta.1 * s,
        vel.2 + delta.2 * s,
    )
}

/// MC `AbstractHurtingProjectile.applyInertia`: a fireball accelerates along
/// its current heading (`accelerationPower` 0.1) and keeps 95% of its speed
/// each tick (`getInertia`), converging to 1.9 blocks/tick.
pub fn fireball_accelerate(vel: (f64, f64, f64)) -> (f64, f64, f64) {
    let len = (vel.0 * vel.0 + vel.1 * vel.1 + vel.2 * vel.2).sqrt();
    if len < 1e-8 {
        return vel;
    }
    let nx = vel.0 / len;
    let ny = vel.1 / len;
    let nz = vel.2 / len;
    (
        (vel.0 + nx * 0.1) * 0.95,
        (vel.1 + ny * 0.1) * 0.95,
        (vel.2 + nz * 0.1) * 0.95,
    )
}

/// MC `PhantomMoveControl.tick` (simplified): steer the velocity 20% of the
/// way toward `speed` along the direction to `target` each tick — MC lerps
/// `deltaMovement` by 0.2 toward the move-control vector.
pub fn phantom_steer(
    vel: (f64, f64, f64),
    pos: (f64, f64, f64),
    target: (f64, f64, f64),
    speed: f64,
) -> (f64, f64, f64) {
    let dx = target.0 - pos.0;
    let dy = target.1 - pos.1;
    let dz = target.2 - pos.2;
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    if len < 1e-6 {
        return vel;
    }
    let wx = dx / len * speed;
    let wy = dy / len * speed;
    let wz = dz / len * speed;
    (
        vel.0 + (wx - vel.0) * 0.2,
        vel.1 + (wy - vel.1) * 0.2,
        vel.2 + (wz - vel.2) * 0.2,
    )
}

/// MC `PhantomMoveControl` speed ramp: approach 1.8 by `0.005 * (1.8/speed)`
/// when the heading is within 3° of the target direction, otherwise approach
/// 0.2 by 0.025 (`Mth.approach` in both cases).
pub fn phantom_speed_ramp(vel: (f64, f64, f64), delta: (f64, f64, f64), speed: f64) -> f64 {
    let vlen = (vel.0 * vel.0 + vel.1 * vel.1 + vel.2 * vel.2).sqrt();
    let dlen = (delta.0 * delta.0 + delta.1 * delta.1 + delta.2 * delta.2).sqrt();
    let aligned = if vlen < 1e-6 || dlen < 1e-6 {
        false
    } else {
        let dot = (vel.0 * delta.0 + vel.1 * delta.1 + vel.2 * delta.2) / (vlen * dlen);
        dot > 0.998_629_5 // cos(3°)
    };
    if aligned {
        let step = 0.005 * (1.8 / speed.max(1e-6));
        (speed + step).min(1.8)
    } else if speed > 0.2 {
        (speed - 0.025).max(0.2)
    } else {
        (speed + 0.025).min(0.2)
    }
}

/// Calculate movement velocity toward a target position.
pub fn move_toward(
    pos: &Position,
    target: (f64, f64, f64),
    speed: f64,
) -> Velocity {
    let dx = target.0 - pos.x;
    let dz = target.2 - pos.z;
    let dist = (dx * dx + dz * dz).sqrt();

    if dist < 0.01 {
        return Velocity::default();
    }

    Velocity {
        x: (dx / dist) * speed,
        y: 0.0,
        z: (dz / dist) * speed,
    }
}

/// Calculate movement velocity away from a target position (flee).
pub fn flee_from(
    pos: &Position,
    target: (f64, f64, f64),
    speed: f64,
) -> Velocity {
    let dx = pos.x - target.0;
    let dz = pos.z - target.2;
    let dist = (dx * dx + dz * dz).sqrt();

    if dist < 0.01 {
        // Pick a random direction if too close.
        return Velocity {
            x: speed,
            y: 0.0,
            z: 0.0,
        };
    }

    Velocity {
        x: (dx / dist) * speed,
        y: 0.0,
        z: (dz / dist) * speed,
    }
}

/// MC `Mth.rotateTowards` (Mth.java) — rotates `angle` toward `target` by at
/// most `max_step` degrees, taking the shortest wrap-around. Drives the
/// `LookControl` turn rate (default `yMaxRotSpeed` 10.0°/tick) and
/// `BodyRotationControl` (`rotateTowards(yBodyRot, yRot, 0.5)`).
pub fn rotate_towards(angle: f32, target: f32, max_step: f32) -> f32 {
    let diff = (target - angle).rem_euclid(360.0);
    let diff = if diff > 180.0 { diff - 360.0 } else { diff };
    angle + diff.clamp(-max_step, max_step)
}

/// Direction yaw toward a point in the engine's `body_rot` convention
/// (degrees, 0 = facing +Z/south): `(-atan2(dx, dz))` in degrees.
pub fn yaw_towards(x: f64, z: f64, tx: f64, tz: f64) -> f32 {
    ((-(tx - x)).atan2(tz - z) as f32).to_degrees()
}

/// MC `LivingEntity.isLookingAtMe(entity, d0, true, false, eyeY)` — the
/// angular stare test used by `EnderMan.isBeingStaredBy`. `view` is the
/// observer's normalized view vector (`getViewVector(1)`), `eye` the observer
/// eye position and `target` the watched entity's eye position. Returns true
/// when the view direction is within `1.0 - scale / distance` dot-product of
/// the target direction (MC scales the tolerance by distance when `flag`).
pub fn is_looking_at(
    view: (f64, f64, f64),
    eye: (f64, f64, f64),
    target: (f64, f64, f64),
    scale: f64,
) -> bool {
    let dx = target.0 - eye.0;
    let dy = target.1 - eye.1;
    let dz = target.2 - eye.2;
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    if dist < 1e-9 {
        return true;
    }
    let dot = (view.0 * dx + view.1 * dy + view.2 * dz) / dist;
    dot > 1.0 - scale / dist
}

/// Check if a position is within range of a target.
pub fn is_within_range(
    pos: &Position,
    target: (f64, f64, f64),
    range: f64,
) -> bool {
    let dx = pos.x - target.0;
    let dy = pos.y - target.1;
    let dz = pos.z - target.2;
    let dist_sq = dx * dx + dy * dy + dz * dz;
    dist_sq <= range * range
}

/// MC `VexMoveControl.tick`: steer velocity toward the wanted position at
/// `speed * 0.05 / distance`. When within the bounding box size (0.5 blocks),
/// scale velocity ×0.5 and wait.
pub fn vex_steer(
    vel: (f64, f64, f64),
    pos: (f64, f64, f64),
    target: (f64, f64, f64),
    speed: f64,
) -> (f64, f64, f64) {
    let dx = target.0 - pos.0;
    let dy = target.1 - pos.1;
    let dz = target.2 - pos.2;
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    if len < 0.5 {
        // Within bounding-box size: slow down and stop.
        return (vel.0 * 0.5, vel.1 * 0.5, vel.2 * 0.5);
    }
    (
        vel.0 + dx / len * speed * 0.05,
        vel.1 + dy / len * speed * 0.05,
        vel.2 + dz / len * speed * 0.05,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mob_ai_add_goal() {
        let mut ai = MobAi::new(42);

        ai.add_goal(ActiveGoal {
            goal_type: GoalType::Wander,
            priority: 5,
            target: None,
            target_pos: Some((10.0, 64.0, 10.0)),
            duration: 100,
        });

        assert!(ai.has_goal(&GoalType::Wander));
        assert_eq!(ai.current_goal().unwrap().goal_type, GoalType::Wander);
    }

    #[test]
    fn passive_goal_state_defaults() {
        let ai = MobAi::new(1);
        // MC TemptGoal.calmDown and timeToRecalcPath start at 0.
        assert_eq!(ai.calm_down, 0);
        assert_eq!(ai.time_to_recalc_path, 0);
        // MC EndermanLookForPlayerGoal.teleportTime starts at 0.
        assert_eq!(ai.teleport_time, 0);
        // MC RandomLookAroundGoal idle state starts inactive.
        assert_eq!(ai.random_look_time, 0);
        assert_eq!(ai.random_look_yaw, 0.0);
        // MC SlimeMoveControl.jumpDelay / SlimeRandomDirectionGoal start at 0.
        assert_eq!(ai.slime_jump_delay, 0);
        assert_eq!(ai.slime_direction, 0.0);
        assert_eq!(ai.slime_direction_timer, 0);
        // MC Bat spawns resting (overridden at spawn); squid swim vector idle.
        assert!(!ai.bat_resting);
        assert_eq!(ai.bat_target, None);
        assert_eq!(ai.squid_movement, [0.0; 3]);
        assert_eq!(ai.squid_flee_ticks, 0);
        // MC Ghast starts with no wander point and an idle charge timer.
        assert_eq!(ai.ghast_target, None);
        assert_eq!(ai.ghast_float, 0);
        assert_eq!(ai.ghast_charge, 0);
        // MC Blaze attack goal starts idle; height offset begins at 0.5.
        assert_eq!(ai.blaze_attack_step, 0);
        assert_eq!(ai.blaze_attack_time, 0);
        assert_eq!(ai.blaze_last_seen, 0);
        assert!((ai.blaze_height_offset - 0.5).abs() < 1e-6);
        assert_eq!(ai.blaze_height_timer, 0);
        // MC Phantom starts in CIRCLE with the MoveControl initial speed.
        assert_eq!(ai.phantom_phase, 0);
        assert_eq!(ai.phantom_sweep_timer, 10);
        assert_eq!(ai.phantom_anchor, None);
        assert!((ai.phantom_speed - 0.1).abs() < 1e-6);
    }

    #[test]
    fn slime_jump_delay_matches_mc() {
        // MC `Slime.getJumpDelay` = nextInt(20) + 10; MagmaCube ×4;
        // SlimeMoveControl divides by 3 while aggressive (targeting).
        assert_eq!(slime_jump_delay(0, false, false), 10);
        assert_eq!(slime_jump_delay(19, false, false), 29);
        assert_eq!(slime_jump_delay(19, true, false), 29 / 3);
        assert_eq!(slime_jump_delay(0, false, true), 40);
        assert_eq!(slime_jump_delay(19, true, true), 29 * 4 / 3);
    }

    #[test]
    fn bat_steer_matches_mc() {
        // MC `Bat.customServerAiStep`: each component moves 10% toward
        // signum(delta) * (0.5, 0.7, 0.5).
        // Target above/right/forward from a stationary bat.
        let (x, y, z) = bat_steer((0.0, 0.0, 0.0), (2.0, 3.0, 4.0));
        assert!((x - 0.05).abs() < 1e-9); // (1*0.5 - 0)*0.1
        assert!((y - 0.07).abs() < 1e-9); // (1*0.7 - 0)*0.1
        assert!((z - 0.05).abs() < 1e-9);
        // Steering toward a negative delta pushes velocity negative.
        let (x, _, z) = bat_steer((0.0, 0.0, 0.0), (-1.0, 0.0, -1.0));
        assert!((x + 0.05).abs() < 1e-9);
        assert!((z + 0.05).abs() < 1e-9);
        // A bat already at the target speed converges (stays at ±0.5/0.7).
        let (x, y, z) = bat_steer((0.5, 0.7, 0.5), (1.0, 1.0, 1.0));
        assert!((x - 0.5).abs() < 1e-9);
        assert!((y - 0.7).abs() < 1e-9);
        assert!((z - 0.5).abs() < 1e-9);
    }

    #[test]
    fn ghast_impulse_matches_mc() {
        // MC GhastMoveControl adds normalized(delta) * FLYING_SPEED*5/3 = 0.1.
        let (x, y, z) = ghast_impulse((0.0, 0.0, 0.0), (3.0, 0.0, 4.0));
        assert!((x - 0.06).abs() < 1e-9); // 3/5 * 0.1
        assert!((y - 0.0).abs() < 1e-9);
        assert!((z - 0.08).abs() < 1e-9); // 4/5 * 0.1
        // Impulses accumulate on existing drift.
        let (x, _, _) = ghast_impulse((0.1, 0.0, 0.0), (1.0, 0.0, 0.0));
        assert!((x - 0.2).abs() < 1e-9);
        // A zero delta adds nothing.
        let v = ghast_impulse((0.05, -0.02, 0.1), (0.0, 0.0, 0.0));
        assert_eq!(v, (0.05, -0.02, 0.1));
    }

    #[test]
    fn fireball_accelerate_matches_mc() {
        // MC applyInertia: v = (v + normalize(v)*0.1) * 0.95.
        let (x, y, z) = fireball_accelerate((0.1, 0.0, 0.0));
        assert!((x - (0.1 + 0.1) * 0.95).abs() < 1e-9);
        assert!((y - 0.0).abs() < 1e-9);
        assert!((z - 0.0).abs() < 1e-9);
        // Converges toward the 1.9 blocks/tick steady-state speed.
        let mut v = (0.1, 0.0, 0.0);
        for _ in 0..200 {
            v = fireball_accelerate(v);
        }
        let speed = (v.0 * v.0 + v.1 * v.1 + v.2 * v.2).sqrt();
        assert!((speed - 1.9).abs() < 1e-3);
        // A stationary fireball stays put (normalize guards zero).
        assert_eq!(fireball_accelerate((0.0, 0.0, 0.0)), (0.0, 0.0, 0.0));
    }

    #[test]
    fn phantom_steer_matches_mc() {
        // MC lerps deltaMovement 20% toward speed*direction each tick.
        let (x, y, z) = phantom_steer((0.0, 0.0, 0.0), (0.0, 0.0, 0.0), (10.0, 0.0, 0.0), 1.8);
        assert!((x - 0.36).abs() < 1e-9); // 1.8 * 0.2
        assert!((y - 0.0).abs() < 1e-9);
        assert!((z - 0.0).abs() < 1e-9);
        // An already-aligned phantom at full speed stays put.
        let v = phantom_steer((1.8, 0.0, 0.0), (0.0, 0.0, 0.0), (5.0, 0.0, 0.0), 1.8);
        assert!((v.0 - 1.8).abs() < 1e-9);
        // At the target point the motion is unchanged.
        let v = phantom_steer((0.3, -0.1, 0.2), (1.0, 2.0, 3.0), (1.0, 2.0, 3.0), 1.0);
        assert_eq!(v, (0.3, -0.1, 0.2));
    }

    #[test]
    fn phantom_speed_ramp_matches_mc() {
        // Aligned (velocity within 3° of delta): approach 1.8 by 0.005*(1.8/s).
        let s = phantom_speed_ramp((1.0, 0.0, 0.0), (10.0, 0.0, 0.0), 0.1);
        assert!((s - (0.1 + 0.005 * (1.8 / 0.1))).abs() < 1e-9);
        // Turning (>3° off): decay toward 0.2 by 0.025.
        let s = phantom_speed_ramp((0.0, 0.0, 1.0), (10.0, 0.0, 0.0), 1.0);
        assert!((s - 0.975).abs() < 1e-9);
        // Below 0.2 while turning it climbs back toward 0.2.
        let s = phantom_speed_ramp((0.0, 0.0, 1.0), (10.0, 0.0, 0.0), 0.1);
        assert!((s - 0.125).abs() < 1e-9);
        // Aligned ramp saturates at 1.8.
        let s = phantom_speed_ramp((1.0, 0.0, 0.0), (10.0, 0.0, 0.0), 1.8);
        assert!((s - 1.8).abs() < 1e-9);
    }

    #[test]
    fn stare_detection_matches_mc_tolerance() {
        // MC `isLookingAtMe`: dot > 1.0 - 0.025 / distance.
        let view = (0.0, 0.0, 1.0); // looking straight down +z
        let eye = (0.0, 0.0, 0.0);

        // Dead-on stare always passes.
        assert!(is_looking_at(view, eye, (0.0, 0.0, 10.0), 0.025));

        // 4° offset at 10 blocks: cos(4°) ≈ 0.99756 > 1 - 0.025/10 = 0.9975.
        let off4 = 4.0f64.to_radians();
        assert!(is_looking_at(
            view,
            eye,
            (10.0 * off4.sin(), 0.0, 10.0 * off4.cos()),
            0.025
        ));
        // 5° offset at 10 blocks: cos(5°) ≈ 0.99619 < 0.9975 — too far off.
        let off5 = 5.0f64.to_radians();
        assert!(!is_looking_at(
            view,
            eye,
            (10.0 * off5.sin(), 0.0, 10.0 * off5.cos()),
            0.025
        ));

        // Closer targets tolerate a wider angle: 4° at 2 blocks passes
        // (threshold 1 - 0.025/2 = 0.9875), 10° does not (cos 10° ≈ 0.9848).
        assert!(is_looking_at(
            view,
            eye,
            (2.0 * off4.sin(), 0.0, 2.0 * off4.cos()),
            0.025
        ));
        let off10 = 10.0f64.to_radians();
        assert!(!is_looking_at(
            view,
            eye,
            (2.0 * off10.sin(), 0.0, 2.0 * off10.cos()),
            0.025
        ));

        // Far targets tighten: 1° at 50 blocks passes (threshold 0.9995),
        // 2° does not (cos 2° ≈ 0.99939).
        let off1 = 1.0f64.to_radians();
        assert!(is_looking_at(
            view,
            eye,
            (50.0 * off1.sin(), 0.0, 50.0 * off1.cos()),
            0.025
        ));
        let off2 = 2.0f64.to_radians();
        assert!(!is_looking_at(
            view,
            eye,
            (50.0 * off2.sin(), 0.0, 50.0 * off2.cos()),
            0.025
        ));
    }

    #[test]
    fn passive_goal_variants_are_trackable() {
        let mut ai = MobAi::new(7);
        ai.add_goal(ActiveGoal {
            goal_type: GoalType::Tempt,
            priority: 3,
            target: None,
            target_pos: None,
            duration: 20,
        });
        assert!(ai.has_goal(&GoalType::Tempt));
        ai.remove_goal(&GoalType::Tempt);
        assert!(!ai.has_goal(&GoalType::Tempt));
        // Remaining variants exist for the MC goal chain.
        let _ = GoalType::FollowParent;
        let _ = GoalType::FollowOwner;
        let _ = GoalType::SitWhenOrdered;
    }

    #[test]
    fn test_mob_ai_priority() {
        let mut ai = MobAi::new(42);

        // Add low-priority goal first.
        ai.add_goal(ActiveGoal {
            goal_type: GoalType::Wander,
            priority: 5,
            target: None,
            target_pos: None,
            duration: 100,
        });

        // Add high-priority goal.
        ai.add_goal(ActiveGoal {
            goal_type: GoalType::FleeFromPlayer,
            priority: 1,
            target: None,
            target_pos: None,
            duration: 50,
        });

        // High-priority goal should be current.
        assert_eq!(ai.current_goal().unwrap().goal_type, GoalType::FleeFromPlayer);

        // Low-priority goal should not be added (higher priority already active).
        ai.add_goal(ActiveGoal {
            goal_type: GoalType::LookAtPlayer,
            priority: 3,
            target: None,
            target_pos: None,
            duration: 50,
        });

        // LookAtPlayer should not be added since FleeFromPlayer (priority 1) is active.
        assert!(!ai.has_goal(&GoalType::LookAtPlayer));
    }

    #[test]
    fn test_mob_ai_goal_expiry() {
        let mut ai = MobAi::new(42);

        ai.add_goal(ActiveGoal {
            goal_type: GoalType::Wander,
            priority: 5,
            target: None,
            target_pos: None,
            duration: 2,
        });

        assert!(ai.has_goal(&GoalType::Wander));

        ai.tick(1.0 / 20.0);
        assert!(ai.has_goal(&GoalType::Wander));

        ai.tick(1.0 / 20.0);
        assert!(!ai.has_goal(&GoalType::Wander));
    }

    #[test]
    fn test_move_toward() {
        let pos = Position::new(0.0, 64.0, 0.0);
        let target = (10.0, 64.0, 0.0);

        let vel = move_toward(&pos, target, 0.2);

        assert!((vel.x - 0.2).abs() < 1e-6);
        assert!(vel.z.abs() < 1e-6);
    }

    #[test]
    fn test_flee_from() {
        let pos = Position::new(0.0, 64.0, 0.0);
        let target = (10.0, 64.0, 0.0);

        let vel = flee_from(&pos, target, 0.3);

        assert!((vel.x + 0.3).abs() < 1e-6);
        assert!(vel.z.abs() < 1e-6);
    }

    #[test]
    fn test_is_within_range() {
        let pos = Position::new(0.0, 64.0, 0.0);

        assert!(is_within_range(&pos, (5.0, 64.0, 0.0), 10.0));
        assert!(!is_within_range(&pos, (15.0, 64.0, 0.0), 10.0));
    }

    #[test]
    fn test_mob_properties() {
        let cow = MobProperties::cow();
        assert!(!cow.is_hostile);
        assert!(cow.is_passive);
        assert_eq!(cow.max_health, 10.0);

        let zombie = MobProperties::zombie();
        assert!(zombie.is_hostile);
        assert!(!zombie.is_passive);
        assert!(zombie.burns_in_sunlight);
        assert_eq!(zombie.max_health, 20.0);
    }

    #[test]
    fn test_calculate_wander_target() {
        let pos = Position::new(0.0, 64.0, 0.0);
        let target = calculate_wander_target(&pos, 10.0, 42);

        // Target should be within radius.
        let dx = target.0 - pos.x;
        let dz = target.2 - pos.z;
        let dist = (dx * dx + dz * dz).sqrt();
        assert!(dist <= 10.0, "wander target should be within radius");
    }
}
