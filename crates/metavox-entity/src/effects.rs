//! Status effects — mirrors MC `MobEffect` / `MobEffectInstance` /
//! `LivingEntity` effect handling (1.21.11).
//!
//! The full vanilla effect set is implemented (MC `MobEffects` bootstrap):
//! per-effect category, color, attribute modifiers, tick scheduling
//! (`shouldApplyEffectTickThisTick`) and tick application
//! (`applyEffectTick`), plus the `MobEffectInstance.update` combine rules
//! with hidden-effect merging and the `tickServer` downgrade cycle.

use metavox_core::component::ModifierOperation;

// ---------------------------------------------------------------------------
// Effect category — MC `MobEffectCategory`
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectCategory {
    Beneficial,
    Harmful,
    Neutral,
}

// ---------------------------------------------------------------------------
// EffectType — MC `MobEffects` registry (complete 1.21.11 set)
// ---------------------------------------------------------------------------

/// Effect categories — maps to the MC `MobEffects` built-in registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectType {
    Speed,
    Slowness,
    Haste,
    MiningFatigue,
    Strength,
    InstantHealth,
    InstantDamage,
    JumpBoost,
    Nausea,
    Regeneration,
    Resistance,
    FireResistance,
    WaterBreathing,
    Invisibility,
    Blindness,
    NightVision,
    Hunger,
    Weakness,
    Poison,
    Wither,
    HealthBoost,
    Absorption,
    Saturation,
    Glowing,
    Levitation,
    Luck,
    Unluck,
    SlowFalling,
    ConduitPower,
    DolphinsGrace,
    BadOmen,
    HeroOfTheVillage,
    Darkness,
    TrialOmen,
    RaidOmen,
    WindCharged,
    Weaving,
    Oozing,
    Infested,
    BreathOfTheNautilus,
}

impl EffectType {
    /// All effects in MC registry order (MC `MobEffects` static init order).
    pub const ALL: [EffectType; 40] = [
        EffectType::Speed,
        EffectType::Slowness,
        EffectType::Haste,
        EffectType::MiningFatigue,
        EffectType::Strength,
        EffectType::InstantHealth,
        EffectType::InstantDamage,
        EffectType::JumpBoost,
        EffectType::Nausea,
        EffectType::Regeneration,
        EffectType::Resistance,
        EffectType::FireResistance,
        EffectType::WaterBreathing,
        EffectType::Invisibility,
        EffectType::Blindness,
        EffectType::NightVision,
        EffectType::Hunger,
        EffectType::Weakness,
        EffectType::Poison,
        EffectType::Wither,
        EffectType::HealthBoost,
        EffectType::Absorption,
        EffectType::Saturation,
        EffectType::Glowing,
        EffectType::Levitation,
        EffectType::Luck,
        EffectType::Unluck,
        EffectType::SlowFalling,
        EffectType::ConduitPower,
        EffectType::DolphinsGrace,
        EffectType::BadOmen,
        EffectType::HeroOfTheVillage,
        EffectType::Darkness,
        EffectType::TrialOmen,
        EffectType::RaidOmen,
        EffectType::WindCharged,
        EffectType::Weaving,
        EffectType::Oozing,
        EffectType::Infested,
        EffectType::BreathOfTheNautilus,
    ];

    /// Registry id (`BuiltInRegistries.MOB_EFFECT` key).
    pub fn id(self) -> &'static str {
        match self {
            EffectType::Speed => "minecraft:speed",
            EffectType::Slowness => "minecraft:slowness",
            EffectType::Haste => "minecraft:haste",
            EffectType::MiningFatigue => "minecraft:mining_fatigue",
            EffectType::Strength => "minecraft:strength",
            EffectType::InstantHealth => "minecraft:instant_health",
            EffectType::InstantDamage => "minecraft:instant_damage",
            EffectType::JumpBoost => "minecraft:jump_boost",
            EffectType::Nausea => "minecraft:nausea",
            EffectType::Regeneration => "minecraft:regeneration",
            EffectType::Resistance => "minecraft:resistance",
            EffectType::FireResistance => "minecraft:fire_resistance",
            EffectType::WaterBreathing => "minecraft:water_breathing",
            EffectType::Invisibility => "minecraft:invisibility",
            EffectType::Blindness => "minecraft:blindness",
            EffectType::NightVision => "minecraft:night_vision",
            EffectType::Hunger => "minecraft:hunger",
            EffectType::Weakness => "minecraft:weakness",
            EffectType::Poison => "minecraft:poison",
            EffectType::Wither => "minecraft:wither",
            EffectType::HealthBoost => "minecraft:health_boost",
            EffectType::Absorption => "minecraft:absorption",
            EffectType::Saturation => "minecraft:saturation",
            EffectType::Glowing => "minecraft:glowing",
            EffectType::Levitation => "minecraft:levitation",
            EffectType::Luck => "minecraft:luck",
            EffectType::Unluck => "minecraft:unluck",
            EffectType::SlowFalling => "minecraft:slow_falling",
            EffectType::ConduitPower => "minecraft:conduit_power",
            EffectType::DolphinsGrace => "minecraft:dolphins_grace",
            EffectType::BadOmen => "minecraft:bad_omen",
            EffectType::HeroOfTheVillage => "minecraft:hero_of_the_village",
            EffectType::Darkness => "minecraft:darkness",
            EffectType::TrialOmen => "minecraft:trial_omen",
            EffectType::RaidOmen => "minecraft:raid_omen",
            EffectType::WindCharged => "minecraft:wind_charged",
            EffectType::Weaving => "minecraft:weaving",
            EffectType::Oozing => "minecraft:oozing",
            EffectType::Infested => "minecraft:infested",
            EffectType::BreathOfTheNautilus => "minecraft:breath_of_the_nautilus",
        }
    }

    pub fn from_id(id: &str) -> Option<EffectType> {
        Self::ALL.iter().copied().find(|e| e.id() == id)
    }

    /// MC `MobEffect.getCategory`.
    pub fn category(self) -> EffectCategory {
        use EffectCategory::*;
        match self {
            EffectType::Speed
            | EffectType::Haste
            | EffectType::Strength
            | EffectType::InstantHealth
            | EffectType::JumpBoost
            | EffectType::Regeneration
            | EffectType::Resistance
            | EffectType::FireResistance
            | EffectType::WaterBreathing
            | EffectType::Invisibility
            | EffectType::NightVision
            | EffectType::HealthBoost
            | EffectType::Absorption
            | EffectType::Saturation
            | EffectType::Luck
            | EffectType::SlowFalling
            | EffectType::ConduitPower
            | EffectType::DolphinsGrace
            | EffectType::HeroOfTheVillage
            | EffectType::BreathOfTheNautilus => Beneficial,
            EffectType::Glowing
            | EffectType::BadOmen
            | EffectType::TrialOmen
            | EffectType::RaidOmen => Neutral,
            _ => Harmful,
        }
    }

    pub fn is_beneficial(self) -> bool {
        self.category() == EffectCategory::Beneficial
    }

    /// MC `MobEffect.getColor` (RGB, exact values from the `MobEffects`
    /// constructors).
    pub fn color(self) -> u32 {
        match self {
            EffectType::Speed => 3402751,
            EffectType::Slowness => 9154528,
            EffectType::Haste => 14270531,
            EffectType::MiningFatigue => 4866583,
            EffectType::Strength => 16762624,
            EffectType::InstantHealth => 16262179,
            EffectType::InstantDamage => 11101546,
            EffectType::JumpBoost => 16646020,
            EffectType::Nausea => 5578058,
            EffectType::Regeneration => 13458603,
            EffectType::Resistance => 9520880,
            EffectType::FireResistance => 16750848,
            EffectType::WaterBreathing => 10017472,
            EffectType::Invisibility => 16185078,
            EffectType::Blindness => 2039587,
            EffectType::NightVision => 12779366,
            EffectType::Hunger => 5797459,
            EffectType::Weakness => 4738376,
            EffectType::Poison => 8889187,
            EffectType::Wither => 7561558,
            EffectType::HealthBoost => 16284963,
            EffectType::Absorption => 2445989,
            EffectType::Saturation => 16262179,
            EffectType::Glowing => 9740385,
            EffectType::Levitation => 13565951,
            EffectType::Luck => 5882118,
            EffectType::Unluck => 12624973,
            EffectType::SlowFalling => 15978425,
            EffectType::ConduitPower => 1950417,
            EffectType::DolphinsGrace => 8954814,
            EffectType::BadOmen => 745784,
            EffectType::HeroOfTheVillage => 4521796,
            EffectType::Darkness => 2696993,
            EffectType::TrialOmen => 1484454,
            EffectType::RaidOmen => 14565464,
            EffectType::WindCharged => 12438015,
            EffectType::Weaving => 7891290,
            EffectType::Oozing => 10092451,
            EffectType::Infested => 9214860,
            EffectType::BreathOfTheNautilus => 65518,
        }
    }

    /// MC `MobEffect.isInstantenous` (`InstantenousMobEffect`).
    pub fn is_instantenous(self) -> bool {
        matches!(
            self,
            EffectType::InstantHealth | EffectType::InstantDamage | EffectType::Saturation
        )
    }
}

// ---------------------------------------------------------------------------
// Attribute modifiers — MC `MobEffect.AttributeTemplate`
// ---------------------------------------------------------------------------

/// One attribute modifier contributed by an effect at a given amplifier.
/// Mirrors `MobEffect.AttributeTemplate.create` (`amount * (amplifier + 1)`).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectAttributeModifier {
    /// Registry id of the attribute (e.g. `minecraft:movement_speed`).
    pub attribute: &'static str,
    /// Modifier id (e.g. `minecraft:effect.speed`).
    pub id: &'static str,
    /// Final amount = base * (amplifier + 1).
    pub amount: f64,
    pub operation: ModifierOperation,
}

/// MC `MobEffects` attribute-modifier registration (base amounts), folded
/// through `AttributeTemplate.create(amplifier)` = `amount * (amplifier + 1)`.
pub fn attribute_modifiers(effect: EffectType, amplifier: i32) -> Vec<EffectAttributeModifier> {
    use ModifierOperation as Op;
    let scale = (amplifier + 1) as f64;
    let mk = |attribute: &'static str, id: &'static str, base: f64, operation: Op| {
        EffectAttributeModifier { attribute, id, amount: base * scale, operation }
    };
    match effect {
        EffectType::Speed => vec![mk("minecraft:movement_speed", "minecraft:effect.speed", 0.2, Op::AddMultipliedTotal)],
        EffectType::Slowness => vec![mk("minecraft:movement_speed", "minecraft:effect.slowness", -0.15, Op::AddMultipliedTotal)],
        EffectType::Haste => vec![mk("minecraft:attack_speed", "minecraft:effect.haste", 0.1, Op::AddMultipliedTotal)],
        EffectType::MiningFatigue => vec![mk("minecraft:attack_speed", "minecraft:effect.mining_fatigue", -0.1, Op::AddMultipliedTotal)],
        EffectType::Strength => vec![mk("minecraft:attack_damage", "minecraft:effect.strength", 3.0, Op::AddValue)],
        EffectType::Weakness => vec![mk("minecraft:attack_damage", "minecraft:effect.weakness", -4.0, Op::AddValue)],
        EffectType::JumpBoost => vec![mk("minecraft:safe_fall_distance", "minecraft:effect.jump_boost", 1.0, Op::AddValue)],
        EffectType::Invisibility => vec![mk("minecraft:waypoint_transmit_range", "minecraft:effect.waypoint_transmit_range_hide", -1.0, Op::AddMultipliedTotal)],
        EffectType::HealthBoost => vec![mk("minecraft:max_health", "minecraft:effect.health_boost", 4.0, Op::AddValue)],
        EffectType::Absorption => vec![mk("minecraft:max_absorption", "minecraft:effect.absorption", 4.0, Op::AddValue)],
        EffectType::Luck => vec![mk("minecraft:luck", "minecraft:effect.luck", 1.0, Op::AddValue)],
        EffectType::Unluck => vec![mk("minecraft:luck", "minecraft:effect.unluck", -1.0, Op::AddValue)],
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// EffectInstance — MC `MobEffectInstance`
// ---------------------------------------------------------------------------

/// MC `MobEffectInstance.MAX_AMPLIFIER`.
pub const MAX_AMPLIFIER: i32 = 255;
/// MC `MobEffectInstance.INFINITE_DURATION`.
pub const INFINITE_DURATION: i32 = -1;

/// A single active effect instance — mirrors MC `MobEffectInstance`,
/// including the hidden-effect chain used by `update` merging.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectInstance {
    pub effect: EffectType,
    /// Ticks remaining; decreases each tick and the effect expires at 0.
    /// `-1` is the infinite-duration sentinel (MC `INFINITE_DURATION`).
    pub duration: i32,
    /// 0-based amplifier (MC `amplifier`, clamped to `0..=255`).
    pub amplifier: i32,
    pub ambient: bool,
    /// MC `visible` (particles); defaults to true.
    pub visible: bool,
    /// MC `showIcon`; defaults to `visible` unless set explicitly.
    pub show_icon: bool,
    /// MC `hiddenEffect` — a superseded instance kept alive underneath.
    pub hidden_effect: Option<Box<EffectInstance>>,
    /// MC `BlendState.factor` — smoothed effect strength for fog blending.
    pub blend_factor: f32,
    /// MC `BlendState.factorPreviousFrame`.
    pub blend_factor_prev: f32,
}

impl EffectInstance {
    pub fn new(effect: EffectType, duration: i32, amplifier: i32) -> Self {
        let mut inst = Self {
            effect,
            duration,
            amplifier: amplifier.clamp(0, MAX_AMPLIFIER),
            ambient: false,
            visible: true,
            show_icon: true,
            hidden_effect: None,
            blend_factor: 0.0,
            blend_factor_prev: 0.0,
        };
        inst.set_immediate_blend();
        inst
    }

    /// MC 7-arg constructor (ambient / visible / showIcon / hiddenEffect).
    pub fn with_flags(
        effect: EffectType,
        duration: i32,
        amplifier: i32,
        ambient: bool,
        visible: bool,
        show_icon: bool,
    ) -> Self {
        let mut inst = Self {
            effect,
            duration,
            amplifier: amplifier.clamp(0, MAX_AMPLIFIER),
            ambient,
            visible,
            show_icon,
            hidden_effect: None,
            blend_factor: 0.0,
            blend_factor_prev: 0.0,
        };
        inst.set_immediate_blend();
        inst
    }

    /// MC copy constructor — copies details (not the hidden chain).
    pub fn copy_details(other: &EffectInstance) -> Self {
        let mut inst = Self {
            effect: other.effect,
            duration: other.duration,
            amplifier: other.amplifier,
            ambient: other.ambient,
            visible: other.visible,
            show_icon: other.show_icon,
            hidden_effect: None,
            blend_factor: 0.0,
            blend_factor_prev: 0.0,
        };
        inst.set_immediate_blend();
        inst
    }

    pub fn is_infinite_duration(&self) -> bool {
        self.duration == INFINITE_DURATION
    }

    /// MC `endsWithin`.
    pub fn ends_within(&self, ticks: i32) -> bool {
        !self.is_infinite_duration() && self.duration <= ticks
    }

    /// MC `MobEffect` blend durations `(in, out, out_advance)` from
    /// `MobEffects` registration: Darkness 22/22/22, Nausea 150/20/60,
    /// everything else 0 (instant).
    pub fn blend_durations(effect: EffectType) -> (i32, i32, i32) {
        match effect {
            EffectType::Darkness => (22, 22, 22),
            EffectType::Nausea => (150, 20, 60),
            _ => (0, 0, 0),
        }
    }

    /// MC `BlendState.setImmediate` — factor jumps to 1/0 on creation.
    pub fn set_immediate_blend(&mut self) {
        let (_, _, advance) = Self::blend_durations(self.effect);
        let has = !self.ends_within(advance);
        let v = if has { 1.0 } else { 0.0 };
        self.blend_factor = v;
        self.blend_factor_prev = v;
    }

    /// MC `BlendState.tick` — move the factor toward 1 (active) or 0
    /// (ending) at `1 / blendDuration` per tick.
    pub fn tick_blend(&mut self) {
        self.blend_factor_prev = self.blend_factor;
        let (in_ticks, out_ticks, advance) = Self::blend_durations(self.effect);
        let has = !self.ends_within(advance);
        let target = if has { 1.0 } else { 0.0 };
        if self.blend_factor != target {
            let ticks = if has { in_ticks } else { out_ticks };
            if ticks == 0 {
                self.blend_factor = target;
            } else {
                let step = 1.0 / ticks as f32;
                self.blend_factor += (target - self.blend_factor).clamp(-step, step);
            }
        }
    }

    /// MC `BlendState.getFactor` — interpolate between ticks.
    pub fn blend_factor_at(&self, partial: f32) -> f32 {
        self.blend_factor_prev + (self.blend_factor - self.blend_factor_prev) * partial
    }

    /// MC `isShorterDurationThan`.
    fn is_shorter_duration_than(&self, other: &EffectInstance) -> bool {
        !self.is_infinite_duration()
            && (self.duration < other.duration || other.is_infinite_duration())
    }

    /// MC `MobEffectInstance.update` — merge a re-applied instance into this
    /// one. Returns true if anything changed (MC then re-syncs attributes).
    pub fn update(&mut self, other: &EffectInstance) -> bool {
        let mut changed = false;

        if other.amplifier > self.amplifier {
            if other.is_shorter_duration_than(self) {
                // Higher amplifier but shorter duration: keep the old
                // instance underneath so it resurfaces when this one ends.
                let mut hidden = EffectInstance::copy_details(self);
                hidden.hidden_effect = self.hidden_effect.take();
                self.hidden_effect = Some(Box::new(hidden));
            }
            self.amplifier = other.amplifier;
            self.duration = other.duration;
            changed = true;
        } else if self.is_shorter_duration_than(other) {
            if other.amplifier == self.amplifier {
                self.duration = other.duration;
                changed = true;
            } else if let Some(hidden) = self.hidden_effect.as_mut() {
                hidden.update(other);
            } else {
                self.hidden_effect = Some(Box::new(EffectInstance::copy_details(other)));
            }
        }

        if (!other.ambient && self.ambient) || changed {
            self.ambient = other.ambient;
            changed = true;
        }
        if other.visible != self.visible {
            self.visible = other.visible;
            changed = true;
        }
        if other.show_icon != self.show_icon {
            self.show_icon = other.show_icon;
            changed = true;
        }
        changed
    }

    /// MC `withScaledDuration` (POTION_DURATION_SCALE).
    pub fn with_scaled_duration(&self, scale: f32) -> EffectInstance {
        let mut out = self.clone();
        if !self.is_infinite_duration() && self.duration != 0 {
            out.duration = ((self.duration as f32 * scale).floor() as i32).max(1);
        }
        out
    }

    fn has_remaining_duration(&self) -> bool {
        self.is_infinite_duration() || self.duration > 0
    }

    /// MC `tickDownDuration` — hidden effects tick down in parallel.
    fn tick_down_duration(&mut self) {
        if let Some(hidden) = self.hidden_effect.as_mut() {
            hidden.tick_down_duration();
        }
        if !self.is_infinite_duration() && self.duration != 0 {
            self.duration -= 1;
        }
    }

    /// MC `downgradeToHiddenEffect` — when the outer instance expires, the
    /// hidden one takes over. Returns true if a downgrade happened.
    fn downgrade_to_hidden_effect(&mut self) -> bool {
        if self.duration == 0 {
            if let Some(hidden) = self.hidden_effect.as_mut() {
                let promoted = EffectInstance::copy_details(hidden);
                self.effect = promoted.effect;
                self.duration = promoted.duration;
                self.amplifier = promoted.amplifier;
                self.ambient = promoted.ambient;
                self.visible = promoted.visible;
                self.show_icon = promoted.show_icon;
                self.hidden_effect = hidden.hidden_effect.take();
                return true;
            }
        }
        false
    }

    /// MC `MobEffectInstance.tickServer`. Applies this tick's effect logic,
    /// counts down duration, and handles the hidden-effect downgrade.
    /// Returns false when the effect must be removed.
    pub fn tick_server(&mut self, env: &EffectEnv, outcome: &mut TickOutcome) -> bool {
        if !self.has_remaining_duration() {
            return false;
        }
        let i = if self.is_infinite_duration() { env.tick_count } else { self.duration };
        if should_apply_effect_tick_this_tick(self.effect, i, self.amplifier)
            && !apply_effect_tick(self.effect, env, self.amplifier, outcome)
        {
            return false;
        }
        self.tick_down_duration();
        self.downgrade_to_hidden_effect();
        // MC `tickServer` calls `blendState.tick(this)` after the duration
        // ticks down each server tick.
        self.tick_blend();
        self.has_remaining_duration()
    }
}

// ---------------------------------------------------------------------------
// Tick scheduling + application — MC `MobEffect` subclasses
// ---------------------------------------------------------------------------

/// Snapshot of the affected entity that effect application needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectEnv {
    pub health: f32,
    pub max_health: f32,
    pub absorption: f32,
    /// Players are subject to Hunger exhaustion and Saturation food gain.
    pub is_player: bool,
    /// MC `isInvertedHealAndHarm` (undead tag).
    pub inverted_heal_and_harm: bool,
    /// Entity tick count — used as the "duration" of infinite effects.
    pub tick_count: i32,
}

impl EffectEnv {
    pub fn new(health: f32, max_health: f32) -> Self {
        Self {
            health,
            max_health,
            absorption: 0.0,
            is_player: false,
            inverted_heal_and_harm: false,
            tick_count: 0,
        }
    }
}

/// Accumulated results of one tick of effect application. The caller applies
/// these to the entity (mirrors `LivingEntity.heal` / `hurtServer` /
/// `causeFoodExhaustion` / `FoodData.eat` side effects).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TickOutcome {
    pub heal: f32,
    /// MC `damageSources().magic()` (Poison, instant-harm on normal mobs).
    pub magic_damage: f32,
    /// MC `damageSources().wither()`.
    pub wither_damage: f32,
    /// MC `Player.causeFoodExhaustion` (Hunger effect).
    pub exhaustion: f32,
    /// MC `FoodData.eat(nutrition, saturationMod)` (Saturation effect).
    pub food: Option<(i32, f32)>,
    /// Instant-effect heal (HealOrHarm `applyInstantenousEffect`).
    pub instant_heal: f32,
    /// Instant-effect magic damage (HealOrHarm `applyInstantenousEffect`).
    pub instant_magic_damage: f32,
}

/// MC `MobEffect.shouldApplyEffectTickThisTick(duration, amplifier)`.
///
/// Java semantics note: `base >> amplifier` masks the shift to 5 bits; this
/// is replicated with `wrapping_shl`-style masking so large amplifiers
/// collapse to "apply every tick" exactly like vanilla.
pub fn should_apply_effect_tick_this_tick(effect: EffectType, duration: i32, amplifier: i32) -> bool {
    fn interval_gate(base: i32, duration: i32, amplifier: i32) -> bool {
        let k = base >> (amplifier & 31);
        if k > 0 { duration % k == 0 } else { true }
    }
    match effect {
        // InstantenousMobEffect: `duration >= 1`
        e if e.is_instantenous() => duration >= 1,
        EffectType::Regeneration => interval_gate(50, duration, amplifier),
        EffectType::Poison => interval_gate(25, duration, amplifier),
        EffectType::Wither => interval_gate(40, duration, amplifier),
        // HungerMobEffect / AbsorptionMobEffect / BadOmenMobEffect: always
        EffectType::Hunger | EffectType::Absorption | EffectType::BadOmen => true,
        // RaidOmenMobEffect: `duration == 1`
        EffectType::RaidOmen => duration == 1,
        // Base MobEffect: false (pure flag / attribute effects)
        _ => false,
    }
}

/// HealOrHarm base amounts with MC's Java int-shift overflow semantics
/// (`4 << amplifier` / `6 << amplifier`, masked shift).
pub fn heal_or_harm_amounts(amplifier: i32) -> (i32, i32) {
    let shift = (amplifier & 31) as u32;
    (4i32.wrapping_shl(shift), 6i32.wrapping_shl(shift))
}

/// MC `MobEffect.applyEffectTick` per subclass. Returns false to remove the
/// effect immediately (MC `LivingEntity.tickEffects` drops it).
///
/// `env.health` here is the health at the start of this tick; callers that
/// apply damage from other sources first should pass the updated value.
pub fn apply_effect_tick(
    effect: EffectType,
    env: &EffectEnv,
    amplifier: i32,
    outcome: &mut TickOutcome,
) -> bool {
    match effect {
        // RegenerationMobEffect: heal 1 every interval if below max.
        EffectType::Regeneration => {
            if env.health < env.max_health {
                outcome.heal += 1.0;
            }
            true
        }
        // PoisonMobEffect: 1 damage, never below half a heart (1 HP).
        EffectType::Poison => {
            if env.health > 1.0 {
                outcome.magic_damage += 1.0;
            }
            true
        }
        // WitherMobEffect: unconditional 1 damage.
        EffectType::Wither => {
            outcome.wither_damage += 1.0;
            true
        }
        // HungerMobEffect: players only.
        EffectType::Hunger => {
            if env.is_player {
                outcome.exhaustion += 0.005 * (amplifier + 1) as f32;
            }
            true
        }
        // SaturationMobEffect (instantenous): FoodData.eat(amp+1, 1.0).
        EffectType::Saturation => {
            if env.is_player {
                let (n, s) = outcome.food.unwrap_or((0, 0.0));
                outcome.food = Some((n + amplifier + 1, s.max(1.0)));
            }
            true
        }
        // HealOrHarmMobEffect.applyEffectTick (direct tick path). MC clamps
        // the heal with Math.max(4<<amp, 0) but passes (6<<amp) through raw.
        EffectType::InstantHealth => {
            let (heal, harm) = heal_or_harm_amounts(amplifier);
            if env.inverted_heal_and_harm {
                outcome.magic_damage += harm as f32;
            } else {
                outcome.heal += heal.max(0) as f32;
            }
            true
        }
        EffectType::InstantDamage => {
            let (heal, harm) = heal_or_harm_amounts(amplifier);
            if env.inverted_heal_and_harm {
                outcome.heal += heal.max(0) as f32;
            } else {
                outcome.magic_damage += harm as f32;
            }
            true
        }
        // AbsorptionMobEffect: stays only while absorption remains.
        EffectType::Absorption => env.absorption > 0.0,
        // BadOmenMobEffect: village/raid conversion (needs the raid system;
        // scheduling is exact, conversion is a no-op returning true).
        EffectType::BadOmen => true,
        // RaidOmenMobEffect: raid creation (needs the raid system).
        EffectType::RaidOmen => true,
        // Base MobEffect.applyEffectTick: no-op, keep the effect.
        _ => true,
    }
}

/// MC `HealOrHarmMobEffect.applyInstantenousEffect` /
/// `SaturationMobEffect` — the one-shot path used when drinking/splashing.
/// `strength` is the splash proximity factor (1.0 when drinking).
pub fn apply_instant_effect(
    effect: EffectType,
    amplifier: i32,
    strength: f64,
    env: &EffectEnv,
    outcome: &mut TickOutcome,
) {
    match effect {
        EffectType::InstantHealth | EffectType::InstantDamage => {
            let is_harm = effect == EffectType::InstantDamage;
            let (heal_base, harm_base) = heal_or_harm_amounts(amplifier);
            if is_harm == env.inverted_heal_and_harm {
                let amount = (strength * heal_base as f64 + 0.5) as i32;
                outcome.instant_heal += amount as f32;
            } else {
                let amount = (strength * harm_base as f64 + 0.5) as i32;
                outcome.instant_magic_damage += amount as f32;
            }
        }
        EffectType::Saturation => {
            if env.is_player {
                let (n, s) = outcome.food.unwrap_or((0, 0.0));
                outcome.food = Some((n + amplifier + 1, s.max(1.0)));
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// World-side triggers for kill/hurt hooks (WindCharged/Weaving/Oozing/Infested)
// ---------------------------------------------------------------------------

/// MC `MobEffect.onMobRemoved` with `RemovalReason.KILLED` — world-mutating
/// consequences the server layer must carry out.
#[derive(Clone, Debug, PartialEq)]
pub enum DeathEffect {
    /// WindChargedMobEffect: wind-burst explosion at the entity center.
    WindBurst,
    /// WeavingMobEffect: up to `max_cobwebs` cobwebs in a radius of 1.
    SpawnCobwebs { max_cobwebs: i32 },
    /// OozingMobEffect: size-2 slimes (count before entity-cramming clamp).
    SpawnSlimes { count: i32, size: i32 },
}

/// MC `InfestedMobEffect.onMobHurt` parameters; the caller rolls the chance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InfestedTrigger {
    pub chance: f32,
    pub min_count: i32,
    pub max_count: i32,
}

// ---------------------------------------------------------------------------
// ActiveEffects — MC `LivingEntity.activeEffects`
// ---------------------------------------------------------------------------

/// Result of [`ActiveEffects::add`] (MC `LivingEntity.addEffect`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AddOutcome {
    /// True when a brand-new effect was inserted (`onEffectAdded`).
    pub added: bool,
    /// True when an existing effect was changed by `update`.
    pub updated: bool,
    /// AbsorptionMobEffect.onEffectStarted: set absorption to
    /// `max(current, value)` on the entity.
    pub set_absorption_max: Option<f32>,
}

/// All active effects on an entity — mirrors MC `LivingEntity.activeEffects`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActiveEffects {
    pub effects: Vec<EffectInstance>,
}

impl ActiveEffects {
    pub fn new() -> Self {
        Self::default()
    }

    /// MC `LivingEntity.addEffect`: insert, or merge via
    /// `MobEffectInstance.update`. Returns what happened (attribute refresh /
    /// absorption start) so the caller can react.
    pub fn add(&mut self, inst: EffectInstance) -> AddOutcome {
        let mut out = AddOutcome::default();
        if let Some(existing) = self.effects.iter_mut().find(|e| e.effect == inst.effect) {
            out.updated = existing.update(&inst);
        } else {
            self.effects.push(inst.clone());
            out.added = true;
        }
        // MobEffectInstance.onEffectStarted — Absorption sets the amount.
        if inst.effect == EffectType::Absorption {
            out.set_absorption_max = Some(4.0 * (inst.amplifier + 1) as f32);
        }
        out
    }

    /// MC `LivingEntity.forceAddEffect` — unconditional replace.
    pub fn force_add(&mut self, inst: EffectInstance) {
        if let Some(existing) = self.effects.iter_mut().find(|e| e.effect == inst.effect) {
            *existing = inst;
        } else {
            self.effects.push(inst);
        }
    }

    /// MC `LivingEntity.removeEffect`. Returns the removed instance.
    pub fn remove(&mut self, effect: EffectType) -> Option<EffectInstance> {
        if let Some(idx) = self.effects.iter().position(|e| e.effect == effect) {
            Some(self.effects.remove(idx))
        } else {
            None
        }
    }

    /// MC `LivingEntity.removeAllEffects`.
    pub fn remove_all(&mut self) -> Vec<EffectInstance> {
        std::mem::take(&mut self.effects)
    }

    pub fn get(&self, effect: EffectType) -> Option<&EffectInstance> {
        self.effects.iter().find(|e| e.effect == effect)
    }

    pub fn has(&self, effect: EffectType) -> bool {
        self.effects.iter().any(|e| e.effect == effect)
    }

    pub fn amplifier(&self, effect: EffectType) -> Option<i32> {
        self.get(effect).map(|e| e.amplifier)
    }

    pub fn is_empty(&self) -> bool {
        self.effects.is_empty()
    }

    /// MC `LivingEntity.tickEffects` (server side): tick every instance,
    /// remove expired/refused ones. Returns the accumulated application
    /// results for the caller to apply to Health/FoodData.
    pub fn tick(&mut self, env: &EffectEnv) -> TickOutcome {
        let mut outcome = TickOutcome::default();
        let mut health = env.health;
        let mut i = 0;
        while i < self.effects.len() {
            // Feed sequential health changes (MC applies each effect's
            // heal/hurt immediately via heal/hurtServer).
            let mut step_env = *env;
            step_env.health = health;
            let before = outcome.clone();
            let keep = self.effects[i].tick_server(&step_env, &mut outcome);
            health += outcome.heal - before.heal;
            health -= (outcome.magic_damage - before.magic_damage)
                + (outcome.wither_damage - before.wither_damage);
            if !keep {
                self.effects.remove(i);
            } else {
                i += 1;
            }
        }
        outcome
    }

    /// MC `MobEffect.onMobRemoved(KILLED)` consequences for this mob.
    pub fn death_effects(&self) -> Vec<DeathEffect> {
        let mut out = Vec::new();
        if self.has(EffectType::WindCharged) {
            out.push(DeathEffect::WindBurst);
        }
        if self.has(EffectType::Weaving) {
            // Mth.randomBetweenInclusive(random, 2, 3) — the caller rolls.
            out.push(DeathEffect::SpawnCobwebs { max_cobwebs: 3 });
        }
        if self.has(EffectType::Oozing) {
            out.push(DeathEffect::SpawnSlimes { count: 2, size: 2 });
        }
        out
    }

    /// MC `InfestedMobEffect.onMobHurt` — silverfish spawn chance on hurt.
    pub fn infested_on_hurt(&self) -> Option<InfestedTrigger> {
        self.has(EffectType::Infested).then_some(InfestedTrigger {
            chance: 0.1,
            min_count: 1,
            max_count: 2,
        })
    }

    // ── Derived values used by movement / combat ─────────────────────

    /// MC movement speed multiplier from Speed / Slowness
    /// (`MobEffect` attribute modifiers: +20%/level, -15%/level,
    /// `ADD_MULTIPLIED_TOTAL`).
    pub fn speed_multiplier(&self) -> f32 {
        let mut mult = 1.0;
        if let Some(amp) = self.amplifier(EffectType::Speed) {
            mult *= 1.0 + 0.2 * (amp + 1) as f32;
        }
        if let Some(amp) = self.amplifier(EffectType::Slowness) {
            mult *= (1.0 - 0.15 * (amp + 1) as f32).max(0.0);
        }
        mult
    }

    /// MC attack-speed multiplier from Haste / MiningFatigue
    /// (+10%/level, -10%/level, `ADD_MULTIPLIED_TOTAL`).
    pub fn attack_speed_multiplier(&self) -> f32 {
        let mut add = 0.0;
        if let Some(amp) = self.amplifier(EffectType::Haste) {
            add += 0.1 * (amp + 1) as f32;
        }
        if let Some(amp) = self.amplifier(EffectType::MiningFatigue) {
            add -= 0.1 * (amp + 1) as f32;
        }
        (1.0 + add).max(0.0)
    }

    /// MC melee attack damage modifier from Strength / Weakness
    /// (`+3*(amp+1)` / `-4*(amp+1)`, `ADD_VALUE`).
    pub fn attack_modifier(&self) -> f32 {
        let mut add = 0.0;
        if let Some(amp) = self.amplifier(EffectType::Strength) {
            add += 3.0 * (amp + 1) as f32;
        }
        if let Some(amp) = self.amplifier(EffectType::Weakness) {
            add -= 4.0 * (amp + 1) as f32;
        }
        add
    }

    /// MC luck modifier (`Attributes.LUCK` ADD_VALUE ±1/level).
    pub fn luck_modifier(&self) -> f32 {
        let mut add = 0.0;
        if let Some(amp) = self.amplifier(EffectType::Luck) {
            add += (amp + 1) as f32;
        }
        if let Some(amp) = self.amplifier(EffectType::Unluck) {
            add -= (amp + 1) as f32;
        }
        add
    }

    /// MC `LivingEntity.getJumpBoostPower` — `0.1 * (amp + 1)`.
    pub fn jump_boost_power(&self) -> f32 {
        match self.amplifier(EffectType::JumpBoost) {
            Some(amp) => 0.1 * (amp + 1) as f32,
            None => 0.0,
        }
    }

    /// MC `travelInAir` levitation branch: the delta added to vertical
    /// motion is `(0.05 * (amp + 1) - vy) * 0.2`.
    pub fn levitation_y_delta(&self, vy: f64) -> Option<f64> {
        self.amplifier(EffectType::Levitation)
            .map(|amp| (0.05 * (amp + 1) as f64 - vy) * 0.2)
    }

    /// MC `getEffectiveGravity` — slow falling clamps gravity to 0.01 while
    /// descending.
    pub fn effective_gravity(&self, gravity: f64, descending: bool) -> f64 {
        if descending && self.has(EffectType::SlowFalling) {
            gravity.min(0.01)
        } else {
            gravity
        }
    }

    /// MC `travel`: slow falling / levitation reset fall distance.
    pub fn resets_fall_distance(&self) -> bool {
        self.has(EffectType::SlowFalling) || self.has(EffectType::Levitation)
    }

    /// MC `canGlide` — levitation prevents elytra flight.
    pub fn blocks_glide(&self) -> bool {
        self.has(EffectType::Levitation)
    }

    /// MC `MobEffectUtil.hasWaterBreathing`.
    pub fn has_water_breathing(&self) -> bool {
        self.has(EffectType::WaterBreathing)
            || self.has(EffectType::ConduitPower)
            || self.has(EffectType::BreathOfTheNautilus)
    }

    /// MC `MobEffectUtil.shouldEffectsRefillAirsupply`.
    pub fn should_refill_air_supply(&self) -> bool {
        !self.has(EffectType::BreathOfTheNautilus)
            || self.has(EffectType::WaterBreathing)
            || self.has(EffectType::ConduitPower)
    }

    /// MC `MobEffectUtil.getDigSpeedAmplification` (Haste + ConduitPower).
    pub fn dig_speed_amplification(&self) -> i32 {
        let haste = self.amplifier(EffectType::Haste).unwrap_or(-1);
        let conduit = self.amplifier(EffectType::ConduitPower).unwrap_or(-1);
        haste.max(conduit).max(-1)
    }

    /// MC `MobEffectUtil.hasDigSpeed`.
    pub fn has_dig_speed(&self) -> bool {
        self.has(EffectType::Haste) || self.has(EffectType::ConduitPower)
    }

    /// MC invisibility flag (`updateInvisibilityStatus`).
    pub fn is_invisible(&self) -> bool {
        self.has(EffectType::Invisibility)
    }
}

// ---------------------------------------------------------------------------
// PotionKind — MC `Potions` registry subset used by thrown splash potions
// ---------------------------------------------------------------------------

/// The potions a Witch throws (`Witch.performRangedAttack`) and drinks
/// (`Witch.aiStep`). Mirrors the base `Potions` definitions exactly
/// (1.21.11): each carries the `MobEffectInstance` list from `Potions.java`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PotionKind {
    /// `POTION_HARMING` = InstantDamage 1 / 0 (HealOrHarmMobEffect base).
    Harming,
    /// `POTION_SLOWNESS` = Slowness 1800 (0:30).
    Slowness,
    /// `POTION_POISON` = Poison 900 (0:45).
    Poison,
    /// `POTION_WEAKNESS` = Weakness 1800 (0:30).
    Weakness,
    /// `POTION_HEALING` = InstantHealth 1 / 0.
    Healing,
    /// `POTION_REGENERATION` = Regeneration 900 (0:45).
    Regeneration,
    /// `POTION_SWIFTNESS` = Speed 3600 (3:00).
    Swiftness,
    /// `POTION_FIRE_RESISTANCE` = FireResistance 3600 (3:00).
    FireResistance,
    /// `POTION_WATER_BREATHING` = WaterBreathing 3600 (3:00).
    WaterBreathing,
}

impl PotionKind {
    /// The `MobEffectInstance` list from `Potions.java` for this potion.
    /// Witch uses only the base (un-lengthened) variants.
    pub fn effects(self) -> Vec<EffectInstance> {
        match self {
            PotionKind::Harming => vec![EffectInstance::new(EffectType::InstantDamage, 1, 0)],
            PotionKind::Slowness => vec![EffectInstance::new(EffectType::Slowness, 1800, 0)],
            PotionKind::Poison => vec![EffectInstance::new(EffectType::Poison, 900, 0)],
            PotionKind::Weakness => vec![EffectInstance::new(EffectType::Weakness, 1800, 0)],
            PotionKind::Healing => vec![EffectInstance::new(EffectType::InstantHealth, 1, 0)],
            PotionKind::Regeneration => {
                vec![EffectInstance::new(EffectType::Regeneration, 900, 0)]
            }
            PotionKind::Swiftness => vec![EffectInstance::new(EffectType::Speed, 3600, 0)],
            PotionKind::FireResistance => {
                vec![EffectInstance::new(EffectType::FireResistance, 3600, 0)]
            }
            PotionKind::WaterBreathing => {
                vec![EffectInstance::new(EffectType::WaterBreathing, 3600, 0)]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(health: f32, max: f32) -> EffectEnv {
        EffectEnv::new(health, max)
    }

    #[test]
    fn test_add_refresh() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Speed, 100, 0));
        // Equal amplifier, longer duration extends.
        fx.add(EffectInstance::new(EffectType::Speed, 200, 0));
        assert_eq!(fx.get(EffectType::Speed).unwrap().duration, 200);
        // Higher amplifier replaces.
        fx.add(EffectInstance::new(EffectType::Speed, 50, 1));
        let s = fx.get(EffectType::Speed).unwrap();
        assert_eq!(s.amplifier, 1);
        assert_eq!(s.duration, 50);
        assert_eq!(fx.effects.len(), 1);
    }

    #[test]
    fn test_speed_multiplier() {
        let mut fx = ActiveEffects::new();
        assert_eq!(fx.speed_multiplier(), 1.0);
        fx.add(EffectInstance::new(EffectType::Speed, 100, 0));
        assert!((fx.speed_multiplier() - 1.2).abs() < 1e-5);
        fx.add(EffectInstance::new(EffectType::Slowness, 100, 0));
        assert!((fx.speed_multiplier() - 1.2 * 0.85).abs() < 1e-5);
    }

    #[test]
    fn test_attack_modifier() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Strength, 100, 1));
        assert!((fx.attack_modifier() - 6.0).abs() < 1e-5);
        fx.add(EffectInstance::new(EffectType::Weakness, 100, 0));
        assert!((fx.attack_modifier() - 2.0).abs() < 1e-5);
    }

    #[test]
    fn test_effect_registry_roundtrip() {
        for e in EffectType::ALL {
            assert_eq!(EffectType::from_id(e.id()), Some(e), "{}", e.id());
        }
        assert_eq!(EffectType::ALL.len(), 40);
    }

    #[test]
    fn test_categories() {
        assert_eq!(EffectType::Speed.category(), EffectCategory::Beneficial);
        assert_eq!(EffectType::Poison.category(), EffectCategory::Harmful);
        assert_eq!(EffectType::Glowing.category(), EffectCategory::Neutral);
        assert_eq!(EffectType::BadOmen.category(), EffectCategory::Neutral);
        assert!(EffectType::InstantHealth.is_beneficial());
        assert!(!EffectType::InstantDamage.is_beneficial());
    }

    #[test]
    fn test_instantenous_flags() {
        assert!(EffectType::InstantHealth.is_instantenous());
        assert!(EffectType::InstantDamage.is_instantenous());
        assert!(EffectType::Saturation.is_instantenous());
        assert!(!EffectType::Regeneration.is_instantenous());
    }

    #[test]
    fn test_attribute_modifiers() {
        let mods = attribute_modifiers(EffectType::Speed, 1);
        assert_eq!(mods.len(), 1);
        assert!((mods[0].amount - 0.4).abs() < 1e-9);
        assert_eq!(mods[0].operation, ModifierOperation::AddMultipliedTotal);

        let mods = attribute_modifiers(EffectType::Strength, 0);
        assert!((mods[0].amount - 3.0).abs() < 1e-9);
        assert_eq!(mods[0].operation, ModifierOperation::AddValue);

        assert!(attribute_modifiers(EffectType::FireResistance, 0).is_empty());
    }

    // ── Tick scheduling (MC shouldApplyEffectTickThisTick) ───────────

    #[test]
    fn test_regeneration_interval() {
        // amp 0: every 50 ticks; MC gates on the *current* duration.
        assert!(should_apply_effect_tick_this_tick(EffectType::Regeneration, 50, 0));
        assert!(should_apply_effect_tick_this_tick(EffectType::Regeneration, 100, 0));
        assert!(!should_apply_effect_tick_this_tick(EffectType::Regeneration, 49, 0));
        // amp 1: every 25; amp 6+: 50>>6 == 0 -> every tick.
        assert!(should_apply_effect_tick_this_tick(EffectType::Regeneration, 25, 1));
        assert!(!should_apply_effect_tick_this_tick(EffectType::Regeneration, 24, 1));
        assert!(should_apply_effect_tick_this_tick(EffectType::Regeneration, 7, 6));
    }

    #[test]
    fn test_poison_interval() {
        assert!(should_apply_effect_tick_this_tick(EffectType::Poison, 25, 0));
        assert!(!should_apply_effect_tick_this_tick(EffectType::Poison, 26, 0));
        assert!(should_apply_effect_tick_this_tick(EffectType::Poison, 12, 1));
        assert!(!should_apply_effect_tick_this_tick(EffectType::Poison, 13, 1));
    }

    #[test]
    fn test_wither_interval() {
        assert!(should_apply_effect_tick_this_tick(EffectType::Wither, 40, 0));
        assert!(!should_apply_effect_tick_this_tick(EffectType::Wither, 39, 0));
        assert!(should_apply_effect_tick_this_tick(EffectType::Wither, 20, 1));
    }

    #[test]
    fn test_hunger_always_ticks() {
        assert!(should_apply_effect_tick_this_tick(EffectType::Hunger, 1234, 0));
    }

    // ── Tick application ──────────────────────────────────────────────

    #[test]
    fn test_regeneration_tick_heals_one() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Regeneration, 50, 0));
        let out = fx.tick(&env(10.0, 20.0));
        assert_eq!(out.heal, 1.0);
        assert_eq!(fx.get(EffectType::Regeneration).unwrap().duration, 49);
    }

    #[test]
    fn test_regeneration_not_at_full_health() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Regeneration, 50, 0));
        let out = fx.tick(&env(20.0, 20.0));
        assert_eq!(out.heal, 0.0);
    }

    #[test]
    fn test_regeneration_off_interval_no_heal() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Regeneration, 49, 0));
        let out = fx.tick(&env(10.0, 20.0));
        assert_eq!(out.heal, 0.0);
        assert_eq!(fx.get(EffectType::Regeneration).unwrap().duration, 48);
    }

    #[test]
    fn test_poison_floor_half_heart() {
        // Poison only damages above 1 HP.
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Poison, 25, 0));
        let out = fx.tick(&env(2.0, 20.0));
        assert_eq!(out.magic_damage, 1.0);

        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Poison, 25, 0));
        let out = fx.tick(&env(1.0, 20.0));
        assert_eq!(out.magic_damage, 0.0);
    }

    #[test]
    fn test_wither_unconditional_damage() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Wither, 40, 0));
        let out = fx.tick(&env(1.0, 20.0));
        assert_eq!(out.wither_damage, 1.0);
    }

    #[test]
    fn test_hunger_exhaustion_players_only() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Hunger, 100, 1));
        let mut e = env(20.0, 20.0);
        e.is_player = true;
        let out = fx.tick(&e);
        assert!((out.exhaustion - 0.01).abs() < 1e-6);
        // Non-player: no exhaustion.
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Hunger, 100, 1));
        let out = fx.tick(&env(20.0, 20.0));
        assert_eq!(out.exhaustion, 0.0);
    }

    #[test]
    fn test_saturation_feeds_players() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Saturation, 1, 1));
        let mut e = env(20.0, 20.0);
        e.is_player = true;
        let out = fx.tick(&e);
        assert_eq!(out.food, Some((2, 1.0)));
    }

    #[test]
    fn test_effect_expires_at_zero_duration() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Speed, 1, 0));
        fx.tick(&env(20.0, 20.0));
        assert!(!fx.has(EffectType::Speed));
    }

    #[test]
    fn test_infinite_duration_never_expires() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Speed, INFINITE_DURATION, 0));
        fx.tick(&env(20.0, 20.0));
        assert!(fx.has(EffectType::Speed));
        assert_eq!(fx.get(EffectType::Speed).unwrap().duration, INFINITE_DURATION);
    }

    // ── Instant application (drink/splash path) ───────────────────────

    #[test]
    fn test_instant_health_amounts() {
        let mut out = TickOutcome::default();
        apply_instant_effect(EffectType::InstantHealth, 0, 1.0, &env(10.0, 20.0), &mut out);
        assert_eq!(out.instant_heal, 4.0); // 4 << 0

        let mut out = TickOutcome::default();
        apply_instant_effect(EffectType::InstantHealth, 1, 1.0, &env(10.0, 20.0), &mut out);
        assert_eq!(out.instant_heal, 8.0); // 4 << 1

        let mut out = TickOutcome::default();
        apply_instant_effect(EffectType::InstantHealth, 3, 1.0, &env(10.0, 20.0), &mut out);
        assert_eq!(out.instant_heal, 32.0); // 4 << 3
    }

    #[test]
    fn test_instant_damage_amounts() {
        let mut out = TickOutcome::default();
        apply_instant_effect(EffectType::InstantDamage, 0, 1.0, &env(20.0, 20.0), &mut out);
        assert_eq!(out.instant_magic_damage, 6.0); // 6 << 0

        let mut out = TickOutcome::default();
        apply_instant_effect(EffectType::InstantDamage, 2, 1.0, &env(20.0, 20.0), &mut out);
        assert_eq!(out.instant_magic_damage, 24.0); // 6 << 2
    }

    #[test]
    fn test_instant_effects_on_undead_are_inverted() {
        let mut e = env(10.0, 20.0);
        e.inverted_heal_and_harm = true;
        let mut out = TickOutcome::default();
        apply_instant_effect(EffectType::InstantHealth, 0, 1.0, &e, &mut out);
        assert_eq!(out.instant_magic_damage, 6.0);
        assert_eq!(out.instant_heal, 0.0);

        let mut out = TickOutcome::default();
        apply_instant_effect(EffectType::InstantDamage, 0, 1.0, &e, &mut out);
        assert_eq!(out.instant_heal, 4.0);
    }

    #[test]
    fn test_instant_splash_strength_scaling() {
        // Splash potion half-strength: (0.5 * 4 + 0.5) = 2.
        let mut out = TickOutcome::default();
        apply_instant_effect(EffectType::InstantHealth, 0, 0.5, &env(10.0, 20.0), &mut out);
        assert_eq!(out.instant_heal, 2.0);
    }

    // ── MobEffectInstance.update combine semantics ────────────────────

    #[test]
    fn test_update_equal_amplifier_extends_duration() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Poison, 100, 0));
        let out = fx.add(EffectInstance::new(EffectType::Poison, 300, 0));
        assert!(out.updated);
        let p = fx.get(EffectType::Poison).unwrap();
        assert_eq!(p.duration, 300);
        assert!(p.hidden_effect.is_none());
    }

    #[test]
    fn test_update_shorter_duration_same_amplifier_keeps() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Poison, 300, 0));
        let out = fx.add(EffectInstance::new(EffectType::Poison, 100, 0));
        // Nothing changed -> MC addEffect returns false.
        assert!(!out.updated);
        assert_eq!(fx.get(EffectType::Poison).unwrap().duration, 300);
    }

    #[test]
    fn test_update_higher_amplifier_shorter_hides_old() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Speed, 1000, 0));
        fx.add(EffectInstance::new(EffectType::Speed, 100, 1));
        let s = fx.get(EffectType::Speed).unwrap();
        assert_eq!(s.amplifier, 1);
        assert_eq!(s.duration, 100);
        // Old weaker-but-longer instance preserved underneath.
        let hidden = s.hidden_effect.as_deref().expect("hidden effect");
        assert_eq!(hidden.amplifier, 0);
        assert_eq!(hidden.duration, 1000);
    }

    #[test]
    fn test_update_higher_amplifier_longer_no_hidden() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Speed, 100, 0));
        fx.add(EffectInstance::new(EffectType::Speed, 1000, 1));
        let s = fx.get(EffectType::Speed).unwrap();
        assert_eq!(s.amplifier, 1);
        assert_eq!(s.duration, 1000);
        assert!(s.hidden_effect.is_none());
    }

    #[test]
    fn test_update_lower_amplifier_longer_goes_hidden() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Speed, 100, 1));
        fx.add(EffectInstance::new(EffectType::Speed, 1000, 0));
        let s = fx.get(EffectType::Speed).unwrap();
        // Outer stays the strong short one.
        assert_eq!(s.amplifier, 1);
        assert_eq!(s.duration, 100);
        let hidden = s.hidden_effect.as_deref().expect("hidden effect");
        assert_eq!(hidden.amplifier, 0);
        assert_eq!(hidden.duration, 1000);
    }

    #[test]
    fn test_hidden_effect_resurfaces_when_outer_expires() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Speed, 2, 1));
        fx.add(EffectInstance::new(EffectType::Speed, 100, 0));
        // Tick twice: outer (duration 2) expires, hidden (100, ticking down
        // in parallel -> 98) takes over.
        fx.tick(&env(20.0, 20.0));
        fx.tick(&env(20.0, 20.0));
        let s = fx.get(EffectType::Speed).expect("effect resurfaced");
        assert_eq!(s.amplifier, 0);
        assert_eq!(s.duration, 98);
        assert!(s.hidden_effect.is_none());
    }

    #[test]
    fn test_update_ambient_flag_semantics() {
        // MC update(): ambient = other.ambient whenever
        // (!other.ambient && this.ambient) || already-changed.
        // 1) A non-ambient re-application demotes an ambient effect...
        let mut fx = ActiveEffects::new();
        let mut ambient = EffectInstance::new(EffectType::Speed, 100, 0);
        ambient.ambient = true;
        fx.add(ambient);
        assert!(fx.get(EffectType::Speed).unwrap().ambient);
        fx.add(EffectInstance::new(EffectType::Speed, 100, 0));
        assert!(!fx.get(EffectType::Speed).unwrap().ambient);

        // 2) ...but a purely-ambient re-application with no other change
        // cannot upgrade it back to ambient.
        let mut again = EffectInstance::new(EffectType::Speed, 100, 0);
        again.ambient = true;
        fx.add(again);
        assert!(!fx.get(EffectType::Speed).unwrap().ambient);

        // 3) When the duration actually extends, ambient syncs either way.
        let mut longer = EffectInstance::new(EffectType::Speed, 500, 0);
        longer.ambient = true;
        fx.add(longer);
        assert!(fx.get(EffectType::Speed).unwrap().ambient);
    }

    #[test]
    fn test_update_visible_and_show_icon_sync() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Speed, 100, 0));
        let mut hidden_particles = EffectInstance::new(EffectType::Speed, 200, 0);
        hidden_particles.visible = false;
        hidden_particles.show_icon = false;
        fx.add(hidden_particles);
        let s = fx.get(EffectType::Speed).unwrap();
        assert!(!s.visible);
        assert!(!s.show_icon);
    }

    #[test]
    fn test_amplifier_clamped() {
        let inst = EffectInstance::new(EffectType::Speed, 100, 999);
        assert_eq!(inst.amplifier, MAX_AMPLIFIER);
    }

    #[test]
    fn test_absorption_on_add_sets_amount() {
        let mut fx = ActiveEffects::new();
        let out = fx.add(EffectInstance::new(EffectType::Absorption, 100, 1));
        assert_eq!(out.set_absorption_max, Some(8.0)); // 4 * (1 + 1)
    }

    #[test]
    fn test_absorption_expires_when_absorption_gone() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Absorption, 100, 0));
        let mut e = env(20.0, 20.0);
        e.absorption = 4.0;
        fx.tick(&e);
        assert!(fx.has(EffectType::Absorption));
        e.absorption = 0.0;
        fx.tick(&e);
        assert!(!fx.has(EffectType::Absorption));
    }

    // ── Derived movement/combat helpers ───────────────────────────────

    #[test]
    fn test_levitation_delta() {
        let mut fx = ActiveEffects::new();
        assert_eq!(fx.levitation_y_delta(0.0), None);
        fx.add(EffectInstance::new(EffectType::Levitation, 100, 0));
        // (0.05 * 1 - 0.0) * 0.2 = 0.01
        assert!((fx.levitation_y_delta(0.0).unwrap() - 0.01).abs() < 1e-9);
        // amp 1: (0.1 - (-0.5)) * 0.2 = 0.12
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::Levitation, 100, 1));
        assert!((fx.levitation_y_delta(-0.5).unwrap() - 0.12).abs() < 1e-9);
    }

    #[test]
    fn test_slow_falling_gravity_clamp() {
        let mut fx = ActiveEffects::new();
        assert_eq!(fx.effective_gravity(0.08, true), 0.08);
        fx.add(EffectInstance::new(EffectType::SlowFalling, 100, 0));
        assert_eq!(fx.effective_gravity(0.08, true), 0.01);
        // Ascending: no clamp.
        assert_eq!(fx.effective_gravity(0.08, false), 0.08);
        assert!(fx.resets_fall_distance());
    }

    #[test]
    fn test_water_breathing_util() {
        let mut fx = ActiveEffects::new();
        assert!(!fx.has_water_breathing());
        fx.add(EffectInstance::new(EffectType::ConduitPower, 100, 0));
        assert!(fx.has_water_breathing());
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::BreathOfTheNautilus, 100, 0));
        assert!(fx.has_water_breathing());
        assert!(!fx.should_refill_air_supply());
    }

    #[test]
    fn test_dig_speed_amplification() {
        let mut fx = ActiveEffects::new();
        assert!(!fx.has_dig_speed());
        fx.add(EffectInstance::new(EffectType::Haste, 100, 1));
        fx.add(EffectInstance::new(EffectType::ConduitPower, 100, 0));
        assert_eq!(fx.dig_speed_amplification(), 1);
    }

    #[test]
    fn test_jump_boost_power() {
        let mut fx = ActiveEffects::new();
        assert_eq!(fx.jump_boost_power(), 0.0);
        fx.add(EffectInstance::new(EffectType::JumpBoost, 100, 1));
        assert!((fx.jump_boost_power() - 0.2).abs() < 1e-6);
    }

    #[test]
    fn test_death_and_hurt_triggers() {
        let mut fx = ActiveEffects::new();
        fx.add(EffectInstance::new(EffectType::WindCharged, 100, 0));
        fx.add(EffectInstance::new(EffectType::Weaving, 100, 0));
        fx.add(EffectInstance::new(EffectType::Oozing, 100, 0));
        let events = fx.death_effects();
        assert!(events.contains(&DeathEffect::WindBurst));
        assert!(events.contains(&DeathEffect::SpawnCobwebs { max_cobwebs: 3 }));
        assert!(events.contains(&DeathEffect::SpawnSlimes { count: 2, size: 2 }));

        let mut fx = ActiveEffects::new();
        assert_eq!(fx.infested_on_hurt(), None);
        fx.add(EffectInstance::new(EffectType::Infested, 100, 0));
        let trig = fx.infested_on_hurt().unwrap();
        assert!((trig.chance - 0.1).abs() < 1e-6);
        assert_eq!((trig.min_count, trig.max_count), (1, 2));
    }

    #[test]
    fn test_heal_harm_shift_overflow_semantics() {
        // MC Java int shifts: 4 << 28 == 2^30 (positive), 4 << 29 wraps to
        // i32::MIN -> Math.max(x, 0) collapses healing to 0 at amp >= 29.
        let (heal, _) = heal_or_harm_amounts(28);
        assert_eq!(heal, 1 << 30);
        let (heal, _) = heal_or_harm_amounts(29);
        assert!(heal < 0); // wraps like Java int shift
        // Large amplifiers must not panic (masked shift).
        let _ = heal_or_harm_amounts(255);
    }
}
