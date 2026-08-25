//! Mob despawn / persistence rules — transcribed exactly from MC 1.21.11
//! `net.minecraft.world.entity.Mob.checkDespawn`, `removeWhenFarAway`,
//! `requiresCustomPersistence`, `isPersistenceRequired` /
//! `setPersistenceRequired`, `noActionTime` (incremented in
//! `Mob.serverAiStep`) and the per-category distances from
//! `net.minecraft.world.entity.MobCategory`.
//!
//! ## MC `Mob.checkDespawn` (1.21.11)
//!
//! ```java
//! if (this.level().getDifficulty() == Difficulty.PEACEFUL && !this.getType().isAllowedInPeaceful()) {
//!     this.discard();
//! } else if (!this.isPersistenceRequired() && !this.requiresCustomPersistence()) {
//!     Player player = this.level().getNearestPlayer(this, -1.0D);
//!     if (player != null) {
//!         double d0 = player.distanceToSqr(this);
//!         int i = this.getType().getCategory().getDespawnDistance();
//!         int j = i * i;
//!         if (d0 > (double) j && this.removeWhenFarAway(d0)) {
//!             this.discard();
//!         }
//!         int k = this.getType().getCategory().getNoDespawnDistance();
//!         int l = k * k;
//!         if (this.noActionTime > 600 && this.random.nextInt(800) == 0 && d0 > (double) l && this.removeWhenFarAway(d0)) {
//!             this.discard();
//!         } else if (d0 < (double) l) {
//!             this.noActionTime = 0;
//!         }
//!     }
//! } else {
//!     this.noActionTime = 0;
//! }
//! ```
//!
//! Notes on 1.21.11 specifics:
//! - There is no `checkDespawnDelay` and no `DespawnReason` in this version;
//!   `ServerLevel` calls `checkDespawn()` once per tick per mob.
//! - `Mob.requiresCustomPersistence()` returns `this.isPassenger()`
//!   (riding mobs never idle-despawn).
//! - `Mob.removeWhenFarAway(double)` returns `true` by default; subclasses
//!   override it. The closure argument below models exactly that virtual
//!   call and receives the squared distance `d0` like MC does.
//! - The 1/800 random roll only happens when `noActionTime > 600` (MC
//!   short-circuits `&&`), and the roll is drawn *before* the
//!   `d0 > noDespawnDistance²` and `removeWhenFarAway` checks — so a drawn
//!   roll is consumed even when those later checks fail. Tests below pin
//!   this exact ordering with a counting RNG.
//!
//! The RNG is injected via the [`JavaRandom`] trait; [`JavaRandomLcg`] is a
//! bit-exact reimplementation of `java.util.Random` so despawn odds are
//! deterministic and identical to MC.

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// MobCategory — MC `MobCategory` (despawn distances)
// ---------------------------------------------------------------------------

/// Mirror of MC `MobCategory` (1.21.11). Constructor data from the enum:
/// `(name, maxInstancesPerChunk, isFriendly, isPersistent, despawnDistance)`;
/// `noDespawnDistance` is a fixed field = 32 for every category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobCategory {
    Monster,
    Creature,
    Ambient,
    Axolotls,
    UndergroundWaterCreature,
    WaterCreature,
    WaterAmbient,
    Misc,
}

impl MobCategory {
    /// MC `MobCategory.getSerializedName()`.
    pub fn name(self) -> &'static str {
        match self {
            MobCategory::Monster => "monster",
            MobCategory::Creature => "creature",
            MobCategory::Ambient => "ambient",
            MobCategory::Axolotls => "axolotls",
            MobCategory::UndergroundWaterCreature => "underground_water_creature",
            MobCategory::WaterCreature => "water_creature",
            MobCategory::WaterAmbient => "water_ambient",
            MobCategory::Misc => "misc",
        }
    }

    /// MC `MobCategory.getMaxInstancesPerChunk()`.
    pub fn max_instances_per_chunk(self) -> i32 {
        match self {
            MobCategory::Monster => 70,
            MobCategory::Creature => 10,
            MobCategory::Ambient => 15,
            MobCategory::Axolotls => 5,
            MobCategory::UndergroundWaterCreature => 5,
            MobCategory::WaterCreature => 5,
            MobCategory::WaterAmbient => 20,
            MobCategory::Misc => -1,
        }
    }

    /// MC `MobCategory.isFriendly()`.
    pub fn is_friendly(self) -> bool {
        !matches!(self, MobCategory::Monster)
    }

    /// MC `MobCategory.isPersistent()` (spawn-cap persistence flag; unrelated
    /// to `Mob.persistenceRequired`).
    pub fn is_persistent(self) -> bool {
        matches!(self, MobCategory::Creature | MobCategory::Misc)
    }

    /// MC `MobCategory.getDespawnDistance()` — 64 for `water_ambient`, 128
    /// for everything else.
    pub fn despawn_distance(self) -> i32 {
        match self {
            MobCategory::WaterAmbient => 64,
            _ => 128,
        }
    }

    /// MC `MobCategory.getNoDespawnDistance()` — always 32 (hard-coded field).
    pub fn no_despawn_distance(self) -> i32 {
        32
    }
}

// ---------------------------------------------------------------------------
// Despawn constants — from Mob.checkDespawn
// ---------------------------------------------------------------------------

/// MC `Mob.checkDespawn`: `this.noActionTime > 600`. The counter itself has
/// no named constant in MC; 600 is the literal used in the gate (30 s of
/// inactivity before the random roll starts).
pub const NO_ACTION_TIME_LIMIT: i32 = 600;

/// MC `Mob.checkDespawn`: `this.random.nextInt(800) == 0` — a 1/800 per-tick
/// idle despawn roll once the mob has been inactive for > 600 ticks and sits
/// outside the no-despawn radius.
pub const RANDOM_DESPAWN_CHANCE_BOUND: i32 = 800;

/// Default squared despawn distance for the standard categories
/// (128² = 16384). Provided for callers comparing raw squared distances.
pub const DEFAULT_DESPAWN_DISTANCE_SQ: f64 = 128.0 * 128.0;
/// Default squared no-despawn distance (32² = 1024).
pub const DEFAULT_NO_DESPAWN_DISTANCE_SQ: f64 = 32.0 * 32.0;

// ---------------------------------------------------------------------------
// Java RNG parity
// ---------------------------------------------------------------------------

/// The random surface `checkDespawn` needs: MC `RandomSource.nextInt(int)`
/// (Java `java.util.Random` semantics).
pub trait JavaRandom {
    /// MC/Java `nextInt(bound)` — uniform in `0..bound`.
    #[track_caller]
    fn next_int(&mut self, bound: i32) -> i32;
}

/// Bit-exact reimplementation of `java.util.Random` (the LCG MC uses):
///
/// ```java
/// seed = (seed ^ 0x5DEECE66DL) & ((1L << 48) - 1);
/// next(bits): seed = (seed * 0x5DEECE66DL + 0xBL) & ((1L << 48) - 1);
///             return (int)(seed >>> (48 - bits));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JavaRandomLcg {
    seed: u64,
}

impl JavaRandomLcg {
    const MULTIPLIER: u64 = 0x5DEE_CE66_D;
    const ADDEND: u64 = 0xB;
    const MASK: u64 = (1 << 48) - 1;

    /// Java `new Random(seed)`.
    pub fn new(seed: i64) -> Self {
        let mut rng = JavaRandomLcg { seed: 0 };
        rng.set_seed(seed);
        rng
    }

    /// Java `setSeed` — `(seed ^ MULTIPLIER) & MASK`.
    pub fn set_seed(&mut self, seed: i64) {
        self.seed = ((seed as u64) ^ Self::MULTIPLIER) & Self::MASK;
    }

    /// The raw internal LCG state (post-XOR). Lets another bit-exact
    /// `java.util.Random` implementation continue this stream (e.g. the
    /// metavox-core enchant RNG bridging into `enchant_item`).
    pub fn current_seed(&self) -> u64 {
        self.seed
    }

    /// Java `next(int bits)`.
    pub fn next_bits(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(Self::MULTIPLIER).wrapping_add(Self::ADDEND))
            & Self::MASK;
        (self.seed >> (48 - bits)) as i32
    }

    /// Java `nextInt()` — `next(32)`.
    pub fn next_int_unbounded(&mut self) -> i32 {
        self.next_bits(32)
    }

    /// Java `nextFloat()` — `next(24) / 2^24`.
    pub fn next_float(&mut self) -> f32 {
        self.next_bits(24) as f32 / (1 << 24) as f32
    }

    /// Java `nextBoolean()` — `next(1) != 0`.
    pub fn next_boolean(&mut self) -> bool {
        self.next_bits(1) != 0
    }

    /// Java `nextDouble()` — `(((long)next(26) << 27) + next(27)) / 2^53`.
    pub fn next_double(&mut self) -> f64 {
        let hi = self.next_bits(26) as i64;
        let lo = self.next_bits(27) as i64;
        ((hi << 27) + lo) as f64 / (1i64 << 53) as f64
    }
}

impl JavaRandom for JavaRandomLcg {
    /// Java `nextInt(int bound)` with the exact rejection loop:
    ///
    /// ```java
    /// int bits, val;
    /// do {
    ///     bits = next(31);
    ///     val = bits % bound;
    /// } while (bits - val + (bound - 1) < 0);
    /// return val;
    /// ```
    ///
    /// (Power-of-two bounds use the fast path `(bound * next(31)) >> 31`.)
    #[track_caller]
    fn next_int(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "bound must be positive");
        if (bound & bound.wrapping_neg()) == bound {
            // Power of two.
            return ((bound as i64 * self.next_bits(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next_bits(31);
            let val = bits % bound;
            // Java int wrap-around semantics, replicated exactly.
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// DespawnState + tick
// ---------------------------------------------------------------------------

/// Per-mob despawn bookkeeping.
///
/// - `no_action_time` — MC `Mob.noActionTime`, incremented each tick by
///   `Mob.serverAiStep` while the mob runs server AI; reset to 0 by
///   `checkDespawn` in the near-player / persistent branches.
/// - `persistence_required` — MC `Mob.persistenceRequired` (set by
///   `setPersistenceRequired()`: named mobs, leashed mobs, interacted mobs,
///   ...).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DespawnState {
    pub no_action_time: i32,
    pub persistence_required: bool,
}

impl DespawnState {
    pub fn new() -> Self {
        Self::default()
    }

    /// MC `Mob.setPersistenceRequired()`.
    pub fn set_persistence_required(&mut self) {
        self.persistence_required = true;
    }

    /// MC `Mob.isPersistenceRequired()`.
    pub fn is_persistence_required(&self) -> bool {
        self.persistence_required
    }

    /// MC `Mob.serverAiStep` starts with `++this.noActionTime`.
    pub fn tick_no_action_time(&mut self) {
        self.no_action_time += 1;
    }
}

/// External facts `checkDespawn` reads from the level/entity each tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DespawnEnv {
    /// `level().getDifficulty() == Difficulty.PEACEFUL`.
    pub difficulty_peaceful: bool,
    /// `getType().isAllowedInPeaceful()` (builder `notInPeaceful()` clears
    /// it; defaults to true).
    pub allowed_in_peaceful: bool,
    /// `Mob.requiresCustomPersistence()` — in 1.21.11 this is exactly
    /// `this.isPassenger()`.
    pub requires_custom_persistence: bool,
    /// Spawn category, for the two distance gates.
    pub category: MobCategory,
    /// `getNearestPlayer(this, -1.0) != null`.
    pub has_nearest_player: bool,
    /// `player.distanceToSqr(this)` — squared distance to the nearest player.
    pub distance_to_nearest_player_sq: f64,
}

/// Result of one `checkDespawn` tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DespawnOutcome {
    /// MC `this.discard()` — remove the mob.
    Despawn,
    /// The mob survives this tick (possibly with `no_action_time` reset).
    Persist,
}

/// Pure mirror of MC `Mob.checkDespawn`. Mutates `state.no_action_time`
/// exactly where MC does (near-player reset and persistence reset), and
/// consumes the 1/800 roll from `random` only when MC's short-circuit order
/// reaches it (`noActionTime > 600` first, then the roll, then `d0 > l`,
/// then `remove_when_far_away(d0)`).
///
/// `remove_when_far_away` mirrors the virtual `Mob.removeWhenFarAway(d0)`
/// (default `true`); it receives the squared distance like MC.
pub fn tick_despawn(
    state: &mut DespawnState,
    env: &DespawnEnv,
    random: &mut impl JavaRandom,
    mut remove_when_far_away: impl FnMut(f64) -> bool,
) -> DespawnOutcome {
    // if (peaceful && !allowedInPeaceful) discard();
    if env.difficulty_peaceful && !env.allowed_in_peaceful {
        return DespawnOutcome::Despawn;
    }
    // else if (!isPersistenceRequired() && !requiresCustomPersistence())
    if !state.persistence_required && !env.requires_custom_persistence {
        if env.has_nearest_player {
            let d0 = env.distance_to_nearest_player_sq;
            let despawn_distance = env.category.despawn_distance();
            let despawn_sq = (despawn_distance * despawn_distance) as f64;
            if d0 > despawn_sq && remove_when_far_away(d0) {
                return DespawnOutcome::Despawn;
            }
            let no_despawn_distance = env.category.no_despawn_distance();
            let no_despawn_sq = (no_despawn_distance * no_despawn_distance) as f64;
            if state.no_action_time > NO_ACTION_TIME_LIMIT
                && random.next_int(RANDOM_DESPAWN_CHANCE_BOUND) == 0
                && d0 > no_despawn_sq
                && remove_when_far_away(d0)
            {
                return DespawnOutcome::Despawn;
            } else if d0 < no_despawn_sq {
                state.no_action_time = 0;
            }
        }
    } else {
        // Persistence (named/leashed/...) or riding mobs never idle-despawn;
        // MC resets their idle counter every tick.
        state.no_action_time = 0;
    }
    DespawnOutcome::Persist
}

/// Convenience for the default `Mob.removeWhenFarAway` (always true).
pub const fn default_remove_when_far_away(_distance_sq: f64) -> bool {
    true
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Counting RNG stub: returns values from a script and records calls.
    struct ScriptedRng {
        values: Vec<i32>,
        calls: usize,
    }

    impl ScriptedRng {
        fn new(values: Vec<i32>) -> Self {
            ScriptedRng { values, calls: 0 }
        }
    }

    impl JavaRandom for ScriptedRng {
        fn next_int(&mut self, _bound: i32) -> i32 {
            let v = self.values[self.calls % self.values.len()];
            self.calls += 1;
            v
        }
    }

    fn env(distance_sq: f64) -> DespawnEnv {
        DespawnEnv {
            difficulty_peaceful: false,
            allowed_in_peaceful: true,
            requires_custom_persistence: false,
            category: MobCategory::Monster,
            has_nearest_player: true,
            distance_to_nearest_player_sq: distance_sq,
        }
    }

    fn idle_state(no_action_time: i32) -> DespawnState {
        DespawnState {
            no_action_time,
            persistence_required: false,
        }
    }

    // ── Java RNG bit parity ───────────────────────────────────────────────

    #[test]
    fn lcg_matches_java_util_random_next_int_800() {
        // Reference values computed from java.util.Random(seed).nextInt(800).
        let mut rng = JavaRandomLcg::new(0);
        assert_eq!(rng.next_int(800), 560);
        assert_eq!(rng.next_int(800), 348);
        assert_eq!(rng.next_int(800), 29);

        let mut rng = JavaRandomLcg::new(42);
        for expected in [730, 763, 48, 84, 370] {
            assert_eq!(rng.next_int(800), expected);
        }

        let mut rng = JavaRandomLcg::new(12345);
        assert_eq!(rng.next_int(800), 651);
        assert_eq!(rng.next_int(800), 280);
        assert_eq!(rng.next_int(800), 241);
    }

    #[test]
    fn lcg_rejection_and_power_of_two_paths() {
        // Power-of-two fast path: nextInt(1024) = next(31) >> 21... just check
        // range + determinism against a second identical instance.
        let mut a = JavaRandomLcg::new(7);
        let mut b = JavaRandomLcg::new(7);
        for _ in 0..100 {
            let va = a.next_int(1024);
            let vb = b.next_int(1024);
            assert_eq!(va, vb);
            assert!((0..1024).contains(&va));
        }
    }

    #[test]
    fn lcg_next_double_matches_java() {
        // Java `new Random(0).nextDouble()` = 0.730967787376657.
        let mut rng = JavaRandomLcg::new(0);
        let d = rng.next_double();
        assert!((d - 0.730967787376657).abs() < 1e-15, "{d}");
        for _ in 0..1000 {
            let v = rng.next_double();
            assert!((0.0..1.0).contains(&v));
        }
    }

    // ── Category constants ────────────────────────────────────────────────

    #[test]
    fn category_distances_match_mob_category() {
        for category in [
            MobCategory::Monster,
            MobCategory::Creature,
            MobCategory::Ambient,
            MobCategory::Axolotls,
            MobCategory::UndergroundWaterCreature,
            MobCategory::WaterCreature,
            MobCategory::Misc,
        ] {
            assert_eq!(category.despawn_distance(), 128);
            assert_eq!(category.no_despawn_distance(), 32);
        }
        // MC: WATER_AMBIENT("water_ambient", 20, ..., 64).
        assert_eq!(MobCategory::WaterAmbient.despawn_distance(), 64);
        assert_eq!(MobCategory::WaterAmbient.no_despawn_distance(), 32);
        assert_eq!(MobCategory::Monster.max_instances_per_chunk(), 70);
        assert!(!MobCategory::Monster.is_friendly());
        assert!(MobCategory::Creature.is_friendly());
        assert!(MobCategory::Creature.is_persistent());
        assert!(!MobCategory::Monster.is_persistent());
        assert_eq!(MobCategory::Misc.max_instances_per_chunk(), -1);
    }

    // ── Peaceful branch ───────────────────────────────────────────────────

    #[test]
    fn peaceful_discards_mobs_not_allowed_in_peaceful() {
        let mut state = idle_state(0);
        let mut rng = ScriptedRng::new(vec![0]);
        let mut env = env(0.0);
        env.difficulty_peaceful = true;
        env.allowed_in_peaceful = false;
        // Even right next to the player, peaceful removes hostile mobs.
        assert_eq!(
            tick_despawn(&mut state, &env, &mut rng, default_remove_when_far_away),
            DespawnOutcome::Despawn
        );
    }

    #[test]
    fn peaceful_keeps_mobs_allowed_in_peaceful() {
        let mut state = idle_state(1000);
        let mut rng = ScriptedRng::new(vec![0]);
        let mut env = env(0.0);
        env.difficulty_peaceful = true;
        env.allowed_in_peaceful = true;
        env.distance_to_nearest_player_sq = 20_000.0; // far, but...
        // ...near check first: d0 here is far -> would despawn via distance.
        assert_eq!(
            tick_despawn(&mut state, &env, &mut rng, default_remove_when_far_away),
            DespawnOutcome::Despawn
        );
        // Close player -> survive.
        env.distance_to_nearest_player_sq = 100.0;
        state.no_action_time = 1000;
        assert_eq!(
            tick_despawn(&mut state, &env, &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
    }

    // ── Hard distance gate: > 128² ────────────────────────────────────────

    #[test]
    fn beyond_despawn_distance_discards() {
        let mut state = idle_state(0);
        let mut rng = ScriptedRng::new(vec![0]);
        // Strictly greater than 128² = 16384.
        assert_eq!(
            tick_despawn(&mut state, &env(16_384.000000001), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Despawn
        );
    }

    #[test]
    fn exactly_at_despawn_distance_boundary_persists() {
        // MC uses `d0 > j` (strict): exactly 128² survives the hard gate,
        // and with noActionTime 0 the idle roll is never drawn.
        let mut state = idle_state(0);
        let mut rng = ScriptedRng::new(vec![0]);
        assert_eq!(
            tick_despawn(&mut state, &env(16_384.0), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
        assert_eq!(rng.calls, 0); // roll not reached: noActionTime <= 600
    }

    #[test]
    fn water_ambient_uses_64_block_despawn_distance() {
        // 64² = 4096: just beyond -> despawn; at the boundary -> persist.
        let mut state = idle_state(0);
        let mut rng = ScriptedRng::new(vec![0]);
        let mut env = env(4096.5);
        env.category = MobCategory::WaterAmbient;
        assert_eq!(
            tick_despawn(&mut state, &env, &mut rng, default_remove_when_far_away),
            DespawnOutcome::Despawn
        );
        env.distance_to_nearest_player_sq = 4096.0;
        assert_eq!(
            tick_despawn(&mut state, &env, &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
    }

    #[test]
    fn remove_when_far_away_false_blocks_hard_despawn() {
        // Endermen/warden-style override: far away but refuses to despawn.
        let mut state = idle_state(0);
        let mut rng = ScriptedRng::new(vec![0]);
        assert_eq!(
            tick_despawn(&mut state, &env(20_000.0), &mut rng, |_d0| false),
            DespawnOutcome::Persist
        );
    }

    // ── No-despawn distance: < 32² resets the idle timer ──────────────────

    #[test]
    fn inside_no_despawn_distance_resets_idle_timer() {
        // MC: else if (d0 < l) this.noActionTime = 0; (l = 1024).
        let mut state = idle_state(5000);
        let mut rng = ScriptedRng::new(vec![0]);
        assert_eq!(
            tick_despawn(&mut state, &env(1023.99), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
        assert_eq!(state.no_action_time, 0);
        // Roll still drawn: noActionTime > 600 passes before the d0 > l gate.
        assert_eq!(rng.calls, 1);
    }

    #[test]
    fn idle_roll_is_consumed_before_distance_check() {
        // MC order: noActionTime > 600 && random.nextInt(800) == 0 && d0 > l.
        // With noActionTime > 600 the roll is drawn even when d0 < l (the
        // reset branch is the `else` of the roll condition).
        let mut state = idle_state(700);
        let mut rng = ScriptedRng::new(vec![1]);
        assert_eq!(
            tick_despawn(&mut state, &env(100.0), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
        assert_eq!(rng.calls, 1); // roll consumed
        assert_eq!(state.no_action_time, 0); // then the d0 < l reset ran

        // And when the roll hits 0 but d0 < l, MC still does NOT despawn
        // (the d0 > l gate fails) and still resets the timer via else-if.
        let mut state = idle_state(700);
        let mut rng = ScriptedRng::new(vec![0]);
        assert_eq!(
            tick_despawn(&mut state, &env(100.0), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
        assert_eq!(state.no_action_time, 0);
    }

    #[test]
    fn exactly_at_no_despawn_boundary_keeps_idle_timer() {
        // d0 == 32²: not `< l`, so no reset; noActionTime <= 600 so no roll.
        let mut state = idle_state(100);
        let mut rng = ScriptedRng::new(vec![0]);
        assert_eq!(
            tick_despawn(&mut state, &env(1024.0), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
        assert_eq!(state.no_action_time, 100);
        assert_eq!(rng.calls, 0);
    }

    // ── The 1/800 idle roll ───────────────────────────────────────────────

    #[test]
    fn idle_roll_despawns_on_zero() {
        // Middle band (32 < d <= 128), idle > 600 ticks, roll == 0.
        let mut state = idle_state(601);
        let mut rng = ScriptedRng::new(vec![0]);
        assert_eq!(
            tick_despawn(&mut state, &env(2000.0), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Despawn
        );
        assert_eq!(rng.calls, 1);
    }

    #[test]
    fn idle_roll_persists_on_nonzero() {
        let mut state = idle_state(601);
        let mut rng = ScriptedRng::new(vec![1]);
        assert_eq!(
            tick_despawn(&mut state, &env(2000.0), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
        // Middle band with d0 >= l: no reset.
        assert_eq!(state.no_action_time, 601);
    }

    #[test]
    fn idle_roll_requires_no_action_time_strictly_above_600() {
        // Exactly 600 -> short-circuit, no roll, no despawn.
        let mut state = idle_state(600);
        let mut rng = ScriptedRng::new(vec![0]);
        assert_eq!(
            tick_despawn(&mut state, &env(2000.0), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
        assert_eq!(rng.calls, 0);

        // 601 -> the roll is drawn (and here hits 0 -> despawn).
        let mut state = idle_state(601);
        let mut rng = ScriptedRng::new(vec![0]);
        assert_eq!(
            tick_despawn(&mut state, &env(2000.0), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Despawn
        );
        assert_eq!(rng.calls, 1);
    }

    #[test]
    fn seeded_lcg_roll_outcome() {
        // Seed 923: java.util.Random(923).nextInt(800) == 0 -> despawn.
        let mut state = idle_state(700);
        let mut rng = JavaRandomLcg::new(923);
        assert_eq!(
            tick_despawn(&mut state, &env(2000.0), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Despawn
        );

        // Seed 72: first roll is 799 -> persist.
        let mut state = idle_state(700);
        let mut rng = JavaRandomLcg::new(72);
        assert_eq!(
            tick_despawn(&mut state, &env(2000.0), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
    }

    #[test]
    fn idle_roll_probability_is_one_in_800() {
        // Over many fresh seeds, nextInt(800) == 0 at ~1/800 frequency and
        // every value lies in 0..800 (statistical check on the LCG parity).
        let trials = 80_000;
        let mut zeros = 0;
        for seed in 0..trials {
            let mut rng = JavaRandomLcg::new(seed);
            if rng.next_int(800) == 0 {
                zeros += 1;
            }
        }
        // Expected 100; allow generous bounds (binomial, p=1/800).
        assert!(zeros > 60 && zeros < 150, "zeros = {zeros}");
    }

    #[test]
    fn remove_when_far_away_receives_squared_distance() {
        // MC passes d0 to removeWhenFarAway in both gates.
        let mut state = idle_state(0);
        let mut rng = ScriptedRng::new(vec![0]);
        let mut seen = Vec::new();
        let mut record = |d0: f64| {
            seen.push(d0);
            true
        };
        let _ = tick_despawn(&mut state, &env(20_000.0), &mut rng, &mut record);
        assert_eq!(seen, vec![20_000.0]);
    }

    // ── Persistence flags ─────────────────────────────────────────────────

    #[test]
    fn persistence_required_never_despawns_and_resets_timer() {
        // Far away and idle: persistence still wins (MC else branch).
        let mut state = DespawnState {
            no_action_time: 99_999,
            persistence_required: true,
        };
        let mut rng = ScriptedRng::new(vec![0]);
        assert_eq!(
            tick_despawn(&mut state, &env(1_000_000.0), &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
        assert_eq!(state.no_action_time, 0);
        assert_eq!(rng.calls, 0);
    }

    #[test]
    fn requires_custom_persistence_is_is_passenger() {
        // Mob.requiresCustomPersistence() == isPassenger() in 1.21.11:
        // a riding mob never idle-despawns.
        let mut state = idle_state(99_999);
        let mut rng = ScriptedRng::new(vec![0]);
        let mut env = env(1_000_000.0);
        env.requires_custom_persistence = true;
        assert_eq!(
            tick_despawn(&mut state, &env, &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
        assert_eq!(state.no_action_time, 0);
    }

    #[test]
    fn no_nearest_player_never_despawns() {
        // getNearestPlayer == null -> MC skips all checks entirely.
        let mut state = idle_state(99_999);
        let mut rng = ScriptedRng::new(vec![0]);
        let mut env = env(0.0);
        env.has_nearest_player = false;
        assert_eq!(
            tick_despawn(&mut state, &env, &mut rng, default_remove_when_far_away),
            DespawnOutcome::Persist
        );
        assert_eq!(state.no_action_time, 99_999); // untouched
        assert_eq!(rng.calls, 0);
    }

    #[test]
    fn no_action_time_counter_increments_like_server_ai_step() {
        let mut state = DespawnState::new();
        assert_eq!(state.no_action_time, 0);
        state.tick_no_action_time();
        state.tick_no_action_time();
        assert_eq!(state.no_action_time, 2);
        state.set_persistence_required();
        assert!(state.is_persistence_required());
    }

    #[test]
    fn despawn_types_implement_serde() {
        // Compile-time proof of the serde derives (this crate has no serde
        // data-format dependency to round-trip with).
        fn assert_serde<T: serde::Serialize + serde::de::DeserializeOwned>() {}
        assert_serde::<DespawnState>();
        assert_serde::<MobCategory>();
    }
}
