//! Combat damage pipeline — maps to MC `LivingEntity.hurtServer` /
//! `actuallyHurt`, `CombatRules`, `Player.hurtServer` difficulty scaling and
//! the `damage_type` tags (1.21.11).

use crate::{Entity, Health, OnGround, Position, Velocity, World};

/// Difficulty — mirrors MC `Difficulty`. Used for player damage scaling
/// (`Player.hurtServer`) and `DifficultyInstance.calculateDifficulty`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Peaceful,
    Easy,
    Normal,
    Hard,
}

impl Difficulty {
    /// MC `Difficulty.getId()` — peaceful 0, easy 1, normal 2, hard 3.
    pub fn id(self) -> i32 {
        match self {
            Difficulty::Peaceful => 0,
            Difficulty::Easy => 1,
            Difficulty::Normal => 2,
            Difficulty::Hard => 3,
        }
    }
}

/// Damage source categories — maps to MC `DamageTypes`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DamageSource {
    Player { attacker: Entity },
    Mob { attacker: Entity },
    Arrow { attacker: Option<Entity> },
    /// MC `minecraft:fireball` / `minecraft:small_fireball` hits
    /// (`LargeFireball.onHitEntity` / `SmallFireball.onHitEntity` use
    /// `damageSources().fireball(projectile, owner)`). Not in
    /// `#bypasses_armor`, not in `#no_knockback`, in `#is_fire`, and
    /// `scaling: when_caused_by_living_non_player`.
    Fireball { attacker: Option<Entity> },
    /// MC `minecraft:wither_skull` hits (`WitherSkull.onHitEntity` →
    /// `damageSources().witherSkull(this, owner)`). Not in `#bypasses_armor`,
    /// not in `#no_knockback`, not in `#is_fire`, and
    /// `scaling: when_caused_by_living_non_player`.
    WitherSkull { attacker: Option<Entity> },
    Explosion,
    Fall,
    Drown,
    Lava,
    Fire,
    InWall,
    Cactus,
    /// y < -64 (`minecraft:out_of_world`).
    Void,
    /// Outside the world border (`minecraft:out_of_border`). Player-only
    /// (MC `LivingEntity.baseTick`), no tags, no exhaustion.
    OutsideBorder,
    Starve,
    /// MC `minecraft:magic` / `minecraft:indirect_magic` hits. The optional
    /// attacker is the indirect causing entity (e.g. the witch behind a
    /// `ThrownSplashPotion`); `None` covers effect ticks (poison/wither) and
    /// lightning, which use `damageSources().magic()` with no causing entity.
    Magic { attacker: Option<Entity> },
    Generic,
    /// Dolphins out of water (`minecraft:dry_out`).
    DryOut,
    /// Falling block (anvil, etc.).
    FallingBlock { source: Option<Entity> },
}

impl DamageSource {
    /// MC `damage_type/bypasses_armor` tag. Armor points do not reduce these.
    /// (`on_fire` bypasses armor; `lava`/`in_fire`/`cactus` do not.)
    pub fn bypasses_armor(self) -> bool {
        matches!(
            self,
            DamageSource::Fire
                | DamageSource::InWall
                | DamageSource::Drown
                | DamageSource::Fall
                | DamageSource::Starve
                | DamageSource::Void
                | DamageSource::Magic { .. }
                | DamageSource::Generic
        )
    }

    /// MC `DamageTypeTags.BYPASSES_COOLDOWN` — these ignore the damage cooldown gate.
    pub fn bypasses_cooldown(self) -> bool {
        matches!(
            self,
            DamageSource::Fall
                | DamageSource::Drown
                | DamageSource::Lava
                | DamageSource::Fire
                | DamageSource::InWall
                | DamageSource::Cactus
                | DamageSource::Void
                | DamageSource::Starve
        )
    }

    /// MC `damage_type/no_knockback` tag.
    pub fn no_knockback(self) -> bool {
        matches!(
            self,
            DamageSource::Explosion
                | DamageSource::Fall
                | DamageSource::Drown
                | DamageSource::Lava
                | DamageSource::Fire
                | DamageSource::InWall
                | DamageSource::Cactus
                | DamageSource::Void
                | DamageSource::Starve
                | DamageSource::Magic { .. }
                | DamageSource::Generic
                | DamageSource::DryOut
        )
    }

    /// MC `damage_type/is_fire` tag (in_fire/lava/on_fire/...).
    pub fn is_fire(self) -> bool {
        matches!(self, DamageSource::Fire | DamageSource::Lava | DamageSource::Fireball { .. })
    }

    /// Whether `Player.hurtServer` scales this with difficulty. MC
    /// `DamageSource.scalesWithDifficulty` returns true when the damage type
    /// scales `WHEN_CAUSED_BY_LIVING_NON_PLAYER` *and* the causing entity is a
    /// living non-player (`causingEntity instanceof LivingEntity &&
    /// !(causingEntity instanceof Player)`). Effect ticks and lightning use
    /// `magic()` with no causing entity, so they never scale.
    pub fn scales_with_difficulty(self) -> bool {
        matches!(
            self,
            DamageSource::Player { .. }
                | DamageSource::Mob { .. }
                | DamageSource::Arrow { attacker: Some(_) }
                | DamageSource::Fireball { attacker: Some(_) }
                | DamageSource::WitherSkull { attacker: Some(_) }
                | DamageSource::Magic { attacker: Some(_) }
                | DamageSource::Explosion
                | DamageSource::Lava
                | DamageSource::Fire
                | DamageSource::Cactus
                | DamageSource::Drown
        )
    }

    /// MC `DamageSource.exhaustion` — hunger exhaustion added when a player is hurt.
    pub fn exhaustion(self) -> f32 {
        match self {
            DamageSource::Player { .. } | DamageSource::Mob { .. } | DamageSource::Arrow { .. } => 0.1,
            DamageSource::Fireball { .. } | DamageSource::WitherSkull { .. } => 0.1, // fireball.json / wither_skull.json exhaustion
            DamageSource::Explosion => 0.1,
            DamageSource::Drown => 0.01,
            DamageSource::DryOut => 0.1,
            _ => 0.0,
        }
    }

    /// The entity responsible for the damage, if any.
    pub fn attacker(self) -> Option<Entity> {
        match self {
            DamageSource::Player { attacker } | DamageSource::Mob { attacker } => Some(attacker),
            DamageSource::Arrow { attacker }
            | DamageSource::Fireball { attacker }
            | DamageSource::WitherSkull { attacker }
            | DamageSource::Magic { attacker } => attacker,
            DamageSource::FallingBlock { source } => source,
            _ => None,
        }
    }
}

/// MC `CombatRules.getDamageAfterAbsorb` — armor reduction.
///
/// `f4 = 2 + toughness/4; f5 = clamp(armor - damage/f4, armor*0.2, 20);
/// damage *= 1 - f5/25`.
pub fn damage_after_armor(damage: f32, armor: f32, toughness: f32) -> f32 {
    let f4 = 2.0 + toughness / 4.0;
    let f5 = (armor - damage / f4).clamp(armor * 0.2, 20.0);
    damage * (1.0 - f5 / 25.0)
}

/// MC `CombatRules.getDamageAfterMagicAbsorb` — enchantment protection (EPF).
/// `epf = clamp(epf, 0, 20); damage *= 1 - epf/25`.
pub fn damage_after_magic(damage: f32, epf: f32) -> f32 {
    let f2 = epf.clamp(0.0, 20.0);
    damage * (1.0 - f2 / 25.0)
}

/// MC Resistance effect factor (`getDamageAfterMagicAbsorb`):
/// `i = (amp+1)*5; damage *= (25 - i)/25`.
pub fn resistance_factor(amplifier: i32) -> f32 {
    let i = (amplifier + 1) * 5;
    ((25 - i) as f32 / 25.0).max(0.0)
}

/// MC `Player.hurtServer` difficulty scaling.
pub fn difficulty_scale(damage: f32, difficulty: Difficulty) -> f32 {
    match difficulty {
        Difficulty::Peaceful => 0.0,
        Difficulty::Easy => (damage / 2.0 + 1.0).min(damage),
        Difficulty::Normal => damage,
        Difficulty::Hard => damage * 3.0 / 2.0,
    }
}

/// Outcome of [`apply_damage`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageOutcome {
    /// Health actually removed (after all reductions).
    pub dealt: f32,
    /// Whether the entity died from this hit.
    pub killed: bool,
    /// Whether the hit was fully suppressed by the damage cooldown gate.
    pub ignored: bool,
}

/// Apply damage to an entity following the MC `hurtServer` / `actuallyHurt`
/// pipeline. Armor/toughness/knockback-resistance are supplied by the caller
/// (summed from equipped items). `source_pos` is the attacker's xz used for
/// knockback direction.
pub fn apply_damage(
    world: &mut World,
    entity: Entity,
    mut amount: f32,
    source: DamageSource,
    armor: f32,
    toughness: f32,
    knockback_resistance: f32,
    source_pos: Option<(f64, f64)>,
) -> DamageOutcome {
    // Dead entities take no further damage.
    if world.get::<Health>(entity).map(|h| h.is_dead()).unwrap_or(true) {
        return DamageOutcome { dealt: 0.0, killed: false, ignored: true };
    }

    if amount < 0.0 {
        amount = 0.0;
    }
    if !amount.is_finite() {
        amount = f32::MAX;
    }

    // Damage cooldown gate (MC: invulnerableTime > 10 && !BYPASSES_COOLDOWN).
    // MC `LivingEntity.hurtServer` stores `lastHurt = f` — the NEW incoming
    // amount, unchanged by the gate — in both branches, so keep it before the
    // gate subtracts the old `lastHurt` from the amount actually dealt.
    let last_hurt_value = amount;
    let mut full_hit = true;
    {
        let h = world.get::<Health>(entity).unwrap();
        if h.invulnerable_time as f32 > 10.0 && !source.bypasses_cooldown() {
            if amount <= h.last_hurt {
                return DamageOutcome { dealt: 0.0, killed: false, ignored: true };
            }
            amount -= h.last_hurt;
            full_hit = false;
        }
    }

    // actuallyHurt: armor → magic → absorption → setHealth.
    let mut dealt = amount;
    if !source.bypasses_armor() {
        dealt = damage_after_armor(dealt, armor, toughness);
    }
    // (Enchantment protection / Resistance applied by caller via damage_after_magic
    // once effects exist; currently epf = 0.)

    let killed;
    {
        let h = world.get_mut::<Health>(entity).unwrap();
        if full_hit {
            h.last_hurt = last_hurt_value;
            h.invulnerable_time = 20;
            h.hurt_duration = 10;
            h.hurt_time = 10;
        } else {
            // MC `LivingEntity.hurtServer` partial-hit branch (LivingEntity
            // .java:1285-1287): `this.actuallyHurt(level, source,
            // f - this.lastHurt); this.lastHurt = f;` — `lastHurt` is
            // REPLACED with the new incoming amount `f`, never accumulated
            // (the old code summed `f + lastHurt`, and the pre-fix task
            // audit also flagged the accumulation).
            h.last_hurt = last_hurt_value;
        }

        // Absorption shield absorbs before health.
        let absorbed = dealt.min(h.absorption);
        h.absorption -= absorbed;
        dealt -= absorbed;

        if dealt > 0.0 {
            h.current = (h.current - dealt).max(0.0);
            if !full_hit {
                h.hurt_time = 10;
            }
        }
        killed = h.is_dead();
    }

    // Knockback (MC: only on a full hit, non-no_knockback sources).
    if full_hit && !source.no_knockback() && dealt > 0.0 {
        if let Some((sx, sz)) = source_pos {
            let (tx, tz, on_ground) = {
                let p = world.get::<Position>(entity).copied().unwrap_or(Position::new(0.0, 0.0, 0.0));
                let og = world.get::<OnGround>(entity).copied().unwrap_or(OnGround(false)).0;
                (p.x, p.z, og)
            };
            knockback(world, entity, 0.4, sx - tx, sz - tz, knockback_resistance, on_ground);
        }
    }

    DamageOutcome { dealt, killed, ignored: false }
}

/// MC `LivingEntity.knockback(strength, dx, dz)`.
pub fn knockback(
    world: &mut World,
    entity: Entity,
    strength: f64,
    dx: f64,
    dz: f64,
    knockback_resistance: f32,
    on_ground: bool,
) {
    let strength = strength * (1.0 - knockback_resistance as f64);
    if strength <= 0.0 {
        return;
    }
    let len = (dx * dx + dz * dz).sqrt();
    if len < 1e-5 {
        return;
    }
    let nx = dx / len * strength;
    let nz = dz / len * strength;

    if let Some(v) = world.get_mut::<Velocity>(entity) {
        v.x = v.x / 2.0 - nx;
        v.z = v.z / 2.0 - nz;
        if on_ground {
            v.y = (v.y / 2.0 + strength).min(0.4);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_armor_reduction() {
        // armor 20, toughness 0, damage 10 → f5 = clamp(20-5, 4, 20) = 15 → 10*(1-15/25) = 4.
        assert!((damage_after_armor(10.0, 20.0, 0.0) - 4.0).abs() < 1e-5);
        // No armor → unchanged.
        assert!((damage_after_armor(10.0, 0.0, 0.0) - 10.0).abs() < 1e-5);
    }

    #[test]
    fn test_magic_reduction() {
        // EPF capped at 20 → 1 - 20/25 = 0.2.
        assert!((damage_after_magic(10.0, 20.0) - 2.0).abs() < 1e-5);
        assert!((damage_after_magic(10.0, 30.0) - 2.0).abs() < 1e-5);
    }

    #[test]
    fn test_resistance_factor() {
        assert!((resistance_factor(0) - 0.8).abs() < 1e-5);
        assert!((resistance_factor(3) - 0.2).abs() < 1e-5);
    }

    #[test]
    fn test_difficulty_scale() {
        assert_eq!(difficulty_scale(10.0, Difficulty::Peaceful), 0.0);
        assert!((difficulty_scale(10.0, Difficulty::Easy) - 6.0).abs() < 1e-5);
        assert!((difficulty_scale(10.0, Difficulty::Normal) - 10.0).abs() < 1e-5);
        assert!((difficulty_scale(10.0, Difficulty::Hard) - 15.0).abs() < 1e-5);
    }

    #[test]
    fn test_source_tags() {
        assert!(DamageSource::Fall.bypasses_armor());
        assert!(DamageSource::Fall.no_knockback());
        assert!(!DamageSource::Fall.scales_with_difficulty());

        let melee = DamageSource::Player { attacker: Entity::new(0, 0) };
        assert!(!melee.bypasses_armor());
        assert!(!melee.no_knockback());
        assert!(melee.scales_with_difficulty());

        assert!(DamageSource::Lava.is_fire());
        assert!(!DamageSource::Lava.bypasses_armor());
    }

    #[test]
    fn test_last_hurt_partial_hit_replaces() {
        // MC `LivingEntity.hurtServer` (LivingEntity.java:1285-1287): on a
        // partial hit (invulnerableTime > 10) `lastHurt` is REPLACED with the
        // new incoming amount `f` — never accumulated.
        let e = Entity::new(0, 0);
        let src = DamageSource::Mob { attacker: Entity::new(1, 0) };
        let mut world = World::new();
        world.insert(e, Health::new(20.0));

        // Full hit: last_hurt = 8, invulnerable_time = 20, hurt 20/10/10.
        let o = apply_damage(&mut world, e, 8.0, src, 0.0, 0.0, 0.0, Some((1.0, 0.0)));
        assert!(!o.ignored && !o.killed);
        let h = world.get::<Health>(e).unwrap();
        assert_eq!(h.last_hurt, 8.0);
        assert_eq!(h.invulnerable_time, 20);
        assert_eq!(h.hurt_duration, 10);
        assert_eq!(h.hurt_time, 10);
        assert_eq!(h.current, 12.0);

        // Partial hit while invulnerable: 10 > 8 → only 2 dealt, and
        // last_hurt becomes 10 (the old bug stored 8 + 10 = 18).
        let o = apply_damage(&mut world, e, 10.0, src, 0.0, 0.0, 0.0, Some((1.0, 0.0)));
        assert!(!o.ignored);
        assert!((o.dealt - 2.0).abs() < 1e-5);
        let h = world.get::<Health>(e).unwrap();
        assert_eq!(h.last_hurt, 10.0);
        assert_eq!(h.invulnerable_time, 20); // partial hit does not refresh it
        assert_eq!(h.current, 10.0);

        // 9 ≤ last_hurt 10 → fully ignored (with the old accumulated 18 this
        // hit would have wrongly gone through as a partial hit).
        let o = apply_damage(&mut world, e, 9.0, src, 0.0, 0.0, 0.0, Some((1.0, 0.0)));
        assert!(o.ignored);
        let h = world.get::<Health>(e).unwrap();
        assert_eq!(h.last_hurt, 10.0);
        assert_eq!(h.current, 10.0);

        // 12 > 10 → partial again: dealt 2, last_hurt replaced with 12.
        let o = apply_damage(&mut world, e, 12.0, src, 0.0, 0.0, 0.0, Some((1.0, 0.0)));
        assert!(!o.ignored);
        assert!((o.dealt - 2.0).abs() < 1e-5);
        let h = world.get::<Health>(e).unwrap();
        assert_eq!(h.last_hurt, 12.0);
        assert_eq!(h.current, 8.0);
    }
}
