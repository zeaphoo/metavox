//! Per-mob sound events — MC 1.21.11 `Mob` subclass `getAmbientSound()` /
//! `getHurtSound(DamageSource)` / `getDeathSound()` / `getStepSound()` (and
//! `playStepSound` overrides), `getSwimSound()` / `getSwimSplashSound()`
//! overrides, and notable special sounds, transcribed 1:1 from the decompiled
//! client sources.
//!
//! Ported sources:
//! - `net/minecraft/world/entity/Mob.java` — `getAmbientSound()` returns
//!   `null` by default.
//! - `net/minecraft/world/entity/LivingEntity.java` —
//!   `getHurtSound(DamageSource)` = `SoundEvents.GENERIC_HURT`,
//!   `getDeathSound()` = `SoundEvents.GENERIC_DEATH` (the fallback for
//!   non-`Monster` living types such as the Ender Dragon's death, the
//!   Mannequin and the Player's hurt default).
//! - `net/minecraft/world/entity/monster/Monster.java` — overrides
//!   `getHurtSound` = `HOSTILE_HURT`, `getDeathSound` = `HOSTILE_DEATH`,
//!   `getSwimSound` = `HOSTILE_SWIM`, `getSwimSplashSound` =
//!   `HOSTILE_SPLASH`. Every `Monster` subclass that does not re-override
//!   therefore resolves to the `entity.hostile.*` events (this includes the
//!   Giant, which has **no** sound overrides at all).
//! - `net/minecraft/world/entity/Entity.java` — baseline
//!   `getSwimSound` = `GENERIC_SWIM`, `getSwimSplashSound` =
//!   `GENERIC_SPLASH`. Unrecorded (`None`) `swim`/`splash` fields mean "no
//!   class-chain override; the `entity.generic.*` baseline applies".
//! - `net/minecraft/sounds/SoundEvents.java` — the exact registered
//!   `minecraft:` identifiers stored here.
//! - `data/minecraft/wolf_sound_variant/*.json` — the wolf `SoundVariant`
//!   datapack registry ([`WOLF_SOUND_VARIANT_TABLE`]).
//!
//! ## Coverage
//!
//! One row per entry of [`crate::all_mob_defs`] (the 92 keys of
//! `DefaultAttributes.SUPPLIERS`): every naturally spawning `Mob` subclass
//! plus the Armor Stand, the Mannequin and the Player. Non-`Mob` living
//! types keep whatever their superclass defines (ArmorStand:
//! `ARMOR_STAND_HIT`/`ARMOR_STAND_BREAK`; Mannequin: the `LivingEntity`
//! generics; Player: `Player.getHurtSound` returns the damage type's
//! `DamageEffects.sound()` — the `"hurt"` effect default is
//! `entity.player.hurt`).
//!
//! ## MC-source facts that may surprise
//!
//! - In 1.21.11 the **Creeper has a death sound**
//!   (`entity.creeper.death`); old-version behaviour of `getDeathSound`
//!   returning null is gone. The fuse "hiss" is
//!   `SoundEvents.CREEPER_PRIMED` (played by `Creeper.setIgnited` / swell
//!   logic), recorded under [`MobSounds::extra`] as `"primed"`.
//! - The Ender Man's ambient event is played reversed and pitch-shifted by
//!   the sound definition (`sounds.json`), not by code — the event name is
//!   plain `entity.enderman.ambient` (plus `entity.enderman.scream` when
//!   `isCreepy()`).
//! - Villager ambient is **profession-independent**
//!   (`Villager.getAmbientSound` consults only sleeping/trading state).
//! - Guardians and Elder Guardians split all three of ambient/hurt/death on
//!   `isInWater()` (land variants recorded in the `*_alt` fields); Drowned
//!   split on `isInWater()` the other way (water variants in `*_alt`);
//!   Nautiluses split on `isUnderWater()` and additionally have a full
//!   `entity.baby_nautilus.*` set ([`MobSounds::extra`]).
//! - Slime / Magma Cube hurt & death depend on `isTiny()`; their squish and
//!   jump sounds are in [`MobSounds::extra`].
//! - Wolf sounds come from the `wolf_sound_variant` datapack registry:
//!   `Wolf.getAmbientSound` picks growl (angry) / whine (tamed, low health)
//!   / pant / ambient from the active variant, and `Wolf.getHurtSound`
//!   returns `item.wolf_armor.damage` when armor absorbs the hit — the only
//!   non-`entity.` event in this table.
//! - Hoglin and Piglin ambient sounds are brain-activity driven
//!   (`HoglinAi.getSoundForCurrentActivity`, `PiglinAi.getSoundForCurrentActivity`)
//!   and return null client-side; the full activity set is in
//!   [`MobSounds::extra`].
//! - Step sounds exist only where the class overrides `getStepSound`
//!   (zombie family, skeleton family) or `playStepSound` (armadillo, camel,
//!   camel husk, frog, goat, hoglin, copper golem via its oxidation level).
//!   All other mobs step on the block's `SoundType`.
//! - No entry has a null death sound in 1.21.11 — [`MobSounds::death`] is
//!   still `Option` because the Java signature is `@Nullable`.

use crate::EntityType;

/// Prepend the `minecraft:` namespace at compile time
/// (`SoundEvents` identifiers are registered with the default namespace).
macro_rules! s {
    ($id:literal) => {
        concat!("minecraft:", $id)
    };
}

/// One row of the per-mob sound table — the exact return values of the
/// mob class's sound methods as registered in MC 1.21.11 `SoundEvents`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MobSounds {
    /// `getAmbientSound()` primary return; `None` = the method returns null
    /// (Mob default, Bee, Tadpole, golems, ...).
    pub ambient: Option<&'static str>,
    /// Conditional alternate ambient: `(MC condition expression, sound)`.
    pub ambient_alt: Option<(&'static str, &'static str)>,
    /// `getHurtSound(DamageSource)` primary return. Never null for the
    /// concrete mobs in this table (resolved through the class chain:
    /// `Monster` → `entity.hostile.hurt`, `LivingEntity` →
    /// `entity.generic.hurt`).
    pub hurt: &'static str,
    /// Conditional alternate hurt: `(MC condition expression, sound)`.
    pub hurt_alt: Option<(&'static str, &'static str)>,
    /// `getDeathSound()`; `None` = returns null (no concrete 1.21.11 mob
    /// does, but the Java signature is `@Nullable`).
    pub death: Option<&'static str>,
    /// Conditional alternate death: `(MC condition expression, sound)`.
    pub death_alt: Option<(&'static str, &'static str)>,
    /// `getStepSound()` / `playStepSound` override, if any.
    pub step: Option<&'static str>,
    /// `getSwimSound()` override resolved through the class chain; `None` =
    /// the `Entity` baseline `entity.generic.swim`.
    pub swim: Option<&'static str>,
    /// `getSwimSplashSound()` override resolved through the class chain;
    /// `None` = the `Entity` baseline `entity.generic.splash`.
    pub splash: Option<&'static str>,
    /// Notable additional sounds `(label, event)`: squish/jump (slimes),
    /// primed (creeper), activity ambients (hoglin/piglin), trade/sleep/
    /// screech, baby-nautilus set, wolf growl/pant/whine, etc.
    pub extra: &'static [(&'static str, &'static str)],
}

/// Default-fill base: every entry starts from this and overrides only the
/// fields the class defines. `hurt` defaults to the empty string because it
/// is non-optional — every concrete entry supplies it.
const BASE: MobSounds = MobSounds {
    ambient: None,
    ambient_alt: None,
    hurt: "",
    hurt_alt: None,
    death: None,
    death_alt: None,
    step: None,
    swim: None,
    splash: None,
    extra: &[],
};

/// Default-fill all fields; entries supply only what the class defines.
///
/// Expands to a functional record update over [`BASE`], so an entry can
/// name each field at most once and unspecified fields keep the defaults.
macro_rules! snd {
    ($($fields:tt)*) => {
        MobSounds {
            $($fields)*
            ..BASE
        }
    };
}

/// The full table — one row per [`crate::all_mob_defs`] key, in the same
/// (`EntityType` registration) order.
static MOB_SOUNDS: &[(EntityType, MobSounds)] = &[
    // ── CREATURE / passive mobs ─────────────────────────────────────────
    // Allay.getAmbientSound: hasItemInSlot(MAINHAND) ? with_item : without_item.
    (
        EntityType::Allay,
        snd! {
            ambient: Some(s!("entity.allay.ambient_without_item")),
            ambient_alt: Some(("hasItemInSlot(EquipmentSlot.MAINHAND)", s!("entity.allay.ambient_with_item"))),
            hurt: s!("entity.allay.hurt"),
            death: Some(s!("entity.allay.death")),
        },
    ),
    // Armadillo.getAmbientSound: isScared() ? null : ARMADILLO_AMBIENT.
    // getHurtSound: isScared() ? ARMADILLO_HURT_REDUCED : ARMADILLO_HURT.
    // playStepSound -> ARMADILLO_STEP.
    (
        EntityType::Armadillo,
        snd! {
            ambient: Some(s!("entity.armadillo.ambient")),
            hurt: s!("entity.armadillo.hurt"),
            hurt_alt: Some(("isScared()", s!("entity.armadillo.hurt_reduced"))),
            death: Some(s!("entity.armadillo.death")),
            step: Some(s!("entity.armadillo.step")),
        },
    ),
    // ArmorStand (LivingEntity, not a Mob): getHurtSound -> ARMOR_STAND_HIT,
    // getDeathSound -> ARMOR_STAND_BREAK, no ambient.
    (
        EntityType::ArmorStand,
        snd! {
            hurt: s!("entity.armor_stand.hit"),
            death: Some(s!("entity.armor_stand.break")),
        },
    ),
    // Axolotl.getAmbientSound: isInWater() ? IDLE_WATER : IDLE_AIR.
    // getSwimSound -> AXOLOTL_SWIM, getSwimSplashSound -> AXOLOTL_SPLASH.
    (
        EntityType::Axolotl,
        snd! {
            ambient: Some(s!("entity.axolotl.idle_water")),
            ambient_alt: Some(("!isInWater()", s!("entity.axolotl.idle_air"))),
            hurt: s!("entity.axolotl.hurt"),
            death: Some(s!("entity.axolotl.death")),
            swim: Some(s!("entity.axolotl.swim")),
            splash: Some(s!("entity.axolotl.splash")),
        },
    ),
    // Bat.getAmbientSound: isResting() && random.nextInt(4) != 0 ? null : BAT_AMBIENT.
    (
        EntityType::Bat,
        snd! {
            ambient: Some(s!("entity.bat.ambient")),
            hurt: s!("entity.bat.hurt"),
            death: Some(s!("entity.bat.death")),
        },
    ),
    // Bee.getAmbientSound returns null (buzzing is not an ambient event).
    (
        EntityType::Bee,
        snd! {
            hurt: s!("entity.bee.hurt"),
            death: Some(s!("entity.bee.death")),
        },
    ),
    // Blaze: plain trio. Monster chain -> hostile swim/splash.
    (
        EntityType::Blaze,
        snd! {
            ambient: Some(s!("entity.blaze.ambient")),
            hurt: s!("entity.blaze.hurt"),
            death: Some(s!("entity.blaze.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Bogged: trio + getStepSound -> BOGGED_STEP.
    (
        EntityType::Bogged,
        snd! {
            ambient: Some(s!("entity.bogged.ambient")),
            hurt: s!("entity.bogged.hurt"),
            death: Some(s!("entity.bogged.death")),
            step: Some(s!("entity.bogged.step")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Breeze.getAmbientSound: onGround() ? IDLE_GROUND : IDLE_AIR.
    (
        EntityType::Breeze,
        snd! {
            ambient: Some(s!("entity.breeze.idle_ground")),
            ambient_alt: Some(("!onGround()", s!("entity.breeze.idle_air"))),
            hurt: s!("entity.breeze.hurt"),
            death: Some(s!("entity.breeze.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Camel: trio. playStepSound: CAMEL_STEP, or CAMEL_STEP_SAND on
    // minecraft:camel_sand_step_sound_blocks.
    (
        EntityType::Camel,
        snd! {
            ambient: Some(s!("entity.camel.ambient")),
            hurt: s!("entity.camel.hurt"),
            death: Some(s!("entity.camel.death")),
            step: Some(s!("entity.camel.step")),
            extra: &[("step_sand", s!("entity.camel.step_sand"))],
        },
    ),
    // CamelHusk: trio. playStepSound: CAMEL_HUSK_STEP / CAMEL_HUSK_STEP_SAND.
    (
        EntityType::CamelHusk,
        snd! {
            ambient: Some(s!("entity.camel_husk.ambient")),
            hurt: s!("entity.camel_husk.hurt"),
            death: Some(s!("entity.camel_husk.death")),
            step: Some(s!("entity.camel_husk.step")),
            extra: &[("step_sand", s!("entity.camel_husk.step_sand"))],
        },
    ),
    // Cat.getAmbientSound: !isTame() -> CAT_STRAY_AMBIENT; tame ->
    // isInLove() ? CAT_PURR : (random.nextInt(4) == 0 ? CAT_PURREOW : CAT_AMBIENT).
    (
        EntityType::Cat,
        snd! {
            ambient: Some(s!("entity.cat.ambient")),
            ambient_alt: Some(("!isTame()", s!("entity.cat.stray_ambient"))),
            hurt: s!("entity.cat.hurt"),
            death: Some(s!("entity.cat.death")),
            extra: &[
                ("purr", s!("entity.cat.purr")),
                ("purreow", s!("entity.cat.purreow")),
            ],
        },
    ),
    // CaveSpider: no overrides — inherits Spider's sounds.
    (
        EntityType::CaveSpider,
        snd! {
            ambient: Some(s!("entity.spider.ambient")),
            hurt: s!("entity.spider.hurt"),
            death: Some(s!("entity.spider.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Chicken: plain trio.
    (
        EntityType::Chicken,
        snd! {
            ambient: Some(s!("entity.chicken.ambient")),
            hurt: s!("entity.chicken.hurt"),
            death: Some(s!("entity.chicken.death")),
        },
    ),
    // Cod: trio. AbstractFish.getSwimSound -> FISH_SWIM.
    (
        EntityType::Cod,
        snd! {
            ambient: Some(s!("entity.cod.ambient")),
            hurt: s!("entity.cod.hurt"),
            death: Some(s!("entity.cod.death")),
            swim: Some(s!("entity.fish.swim")),
        },
    ),
    // CopperGolem (AbstractGolem ambient = null). getHurtSound /
    // getDeathSound / playStepSound resolve through
    // CopperGolemOxidationLevels.getOxidationLevel(getWeatherState()):
    // unaffected/exposed -> entity.copper_golem.*, weathered ->
    // entity.copper_golem_weathered.*, oxidized ->
    // entity.copper_golem_oxidized.* (the head-spin sounds are part of the
    // same oxidation-level records).
    (
        EntityType::CopperGolem,
        snd! {
            hurt: s!("entity.copper_golem.hurt"),
            death: Some(s!("entity.copper_golem.death")),
            step: Some(s!("entity.copper_golem.step")),
            extra: &[
                ("weathered_hurt", s!("entity.copper_golem_weathered.hurt")),
                ("weathered_death", s!("entity.copper_golem_weathered.death")),
                ("weathered_step", s!("entity.copper_golem_weathered.step")),
                ("oxidized_hurt", s!("entity.copper_golem_oxidized.hurt")),
                ("oxidized_death", s!("entity.copper_golem_oxidized.death")),
                ("oxidized_step", s!("entity.copper_golem_oxidized.step")),
                ("spin", s!("entity.copper_golem.spin")),
                ("weathered_spin", s!("entity.copper_golem_weathered.spin")),
                ("oxidized_spin", s!("entity.copper_golem_oxidized.spin")),
            ],
        },
    ),
    // AbstractCow: trio (also used by MushroomCow). playStepSound plays the
    // cow-specific COW_STEP? no — AbstractCow.playStepSound uses the block
    // SoundType; only the trio is defined.
    (
        EntityType::Cow,
        snd! {
            ambient: Some(s!("entity.cow.ambient")),
            hurt: s!("entity.cow.hurt"),
            death: Some(s!("entity.cow.death")),
        },
    ),
    // Creaking.getAmbientSound: isActive() ? null : CREAKING_AMBIENT.
    // getHurtSound: isHeartBound() ? CREAKING_SWAY : super (= Monster
    // HOSTILE_HURT). getDeathSound -> CREAKING_DEATH.
    (
        EntityType::Creaking,
        snd! {
            ambient: Some(s!("entity.creaking.ambient")),
            hurt: s!("entity.hostile.hurt"),
            hurt_alt: Some(("isHeartBound()", s!("entity.creaking.sway"))),
            death: Some(s!("entity.creaking.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Creeper: no ambient override. getHurtSound -> CREEPER_HURT,
    // getDeathSound -> CREEPER_DEATH (1.21.11; not null anymore). The fuse
    // hiss is CREEPER_PRIMED (setIgnited/swell), recorded as extra "primed".
    (
        EntityType::Creeper,
        snd! {
            hurt: s!("entity.creeper.hurt"),
            death: Some(s!("entity.creeper.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
            extra: &[("primed", s!("entity.creeper.primed"))],
        },
    ),
    // Dolphin.getAmbientSound: isInWater() ? AMBIENT_WATER : AMBIENT.
    // getSwimSound -> DOLPHIN_SWIM, getSwimSplashSound -> DOLPHIN_SPLASH.
    (
        EntityType::Dolphin,
        snd! {
            ambient: Some(s!("entity.dolphin.ambient_water")),
            ambient_alt: Some(("!isInWater()", s!("entity.dolphin.ambient"))),
            hurt: s!("entity.dolphin.hurt"),
            death: Some(s!("entity.dolphin.death")),
            swim: Some(s!("entity.dolphin.swim")),
            splash: Some(s!("entity.dolphin.splash")),
        },
    ),
    // Donkey: trio + getAngrySound -> DONKEY_ANGRY.
    (
        EntityType::Donkey,
        snd! {
            ambient: Some(s!("entity.donkey.ambient")),
            hurt: s!("entity.donkey.hurt"),
            death: Some(s!("entity.donkey.death")),
            extra: &[("angry", s!("entity.donkey.angry"))],
        },
    ),
    // Drowned: all three split on isInWater() (water variants), plus
    // getStepSound -> DROWNED_STEP and getSwimSound -> DROWNED_SWIM.
    (
        EntityType::Drowned,
        snd! {
            ambient: Some(s!("entity.drowned.ambient")),
            ambient_alt: Some(("isInWater()", s!("entity.drowned.ambient_water"))),
            hurt: s!("entity.drowned.hurt"),
            hurt_alt: Some(("isInWater()", s!("entity.drowned.hurt_water"))),
            death: Some(s!("entity.drowned.death")),
            death_alt: Some(("isInWater()", s!("entity.drowned.death_water"))),
            step: Some(s!("entity.drowned.step")),
            swim: Some(s!("entity.drowned.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // ElderGuardian: all three split on isInWater() (land variants).
    (
        EntityType::ElderGuardian,
        snd! {
            ambient: Some(s!("entity.elder_guardian.ambient")),
            ambient_alt: Some(("!isInWater()", s!("entity.elder_guardian.ambient_land"))),
            hurt: s!("entity.elder_guardian.hurt"),
            hurt_alt: Some(("!isInWater()", s!("entity.elder_guardian.hurt_land"))),
            death: Some(s!("entity.elder_guardian.death")),
            death_alt: Some(("!isInWater()", s!("entity.elder_guardian.death_land"))),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // EnderMan.getAmbientSound: isCreepy() ? ENDERMAN_SCREAM : ENDERMAN_AMBIENT.
    // (The ambient event is defined reversed/pitch-shifted in sounds.json —
    // the event name itself is unchanged.)
    (
        EntityType::Enderman,
        snd! {
            ambient: Some(s!("entity.enderman.ambient")),
            ambient_alt: Some(("isCreepy()", s!("entity.enderman.scream"))),
            hurt: s!("entity.enderman.hurt"),
            death: Some(s!("entity.enderman.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Endermite: plain trio.
    (
        EntityType::Endermite,
        snd! {
            ambient: Some(s!("entity.endermite.ambient")),
            hurt: s!("entity.endermite.hurt"),
            death: Some(s!("entity.endermite.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // EnderDragon (extends Mob, not Monster): getAmbientSound ->
    // ENDER_DRAGON_AMBIENT, getHurtSound -> ENDER_DRAGON_HURT, no
    // getDeathSound override -> LivingEntity default GENERIC_DEATH.
    (
        EntityType::EnderDragon,
        snd! {
            ambient: Some(s!("entity.ender_dragon.ambient")),
            hurt: s!("entity.ender_dragon.hurt"),
            death: Some(s!("entity.generic.death")),
        },
    ),
    // Evoker: plain trio.
    (
        EntityType::Evoker,
        snd! {
            ambient: Some(s!("entity.evoker.ambient")),
            hurt: s!("entity.evoker.hurt"),
            death: Some(s!("entity.evoker.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Fox.getAmbientSound: isSleeping() -> FOX_SLEEP; else at night, 10%
    // chance and no player within 16 blocks -> FOX_SCREECH; else FOX_AMBIENT.
    (
        EntityType::Fox,
        snd! {
            ambient: Some(s!("entity.fox.ambient")),
            hurt: s!("entity.fox.hurt"),
            death: Some(s!("entity.fox.death")),
            extra: &[
                ("sleep", s!("entity.fox.sleep")),
                ("screech", s!("entity.fox.screech")),
            ],
        },
    ),
    // Frog: trio. playStepSound -> FROG_STEP.
    (
        EntityType::Frog,
        snd! {
            ambient: Some(s!("entity.frog.ambient")),
            hurt: s!("entity.frog.hurt"),
            death: Some(s!("entity.frog.death")),
            step: Some(s!("entity.frog.step")),
        },
    ),
    // Ghast: plain trio.
    (
        EntityType::Ghast,
        snd! {
            ambient: Some(s!("entity.ghast.ambient")),
            hurt: s!("entity.ghast.hurt"),
            death: Some(s!("entity.ghast.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // HappyGhast: isBaby() switches all three to the GHASTLING events.
    (
        EntityType::HappyGhast,
        snd! {
            ambient: Some(s!("entity.happy_ghast.ambient")),
            ambient_alt: Some(("isBaby()", s!("entity.ghastling.ambient"))),
            hurt: s!("entity.happy_ghast.hurt"),
            hurt_alt: Some(("isBaby()", s!("entity.ghastling.hurt"))),
            death: Some(s!("entity.happy_ghast.death")),
            death_alt: Some(("isBaby()", s!("entity.ghastling.death"))),
        },
    ),
    // Giant: no sound overrides at all — plain Monster chain resolution.
    (
        EntityType::Giant,
        snd! {
            hurt: s!("entity.hostile.hurt"),
            death: Some(s!("entity.hostile.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // GlowSquid: trio + getSquirtSound -> GLOW_SQUID_SQUIRT.
    (
        EntityType::GlowSquid,
        snd! {
            ambient: Some(s!("entity.glow_squid.ambient")),
            hurt: s!("entity.glow_squid.hurt"),
            death: Some(s!("entity.glow_squid.death")),
            extra: &[("squirt", s!("entity.glow_squid.squirt"))],
        },
    ),
    // Goat: isScreamingGoat() switches all three to GOAT_SCREAMING_*.
    // playStepSound -> GOAT_STEP.
    (
        EntityType::Goat,
        snd! {
            ambient: Some(s!("entity.goat.ambient")),
            ambient_alt: Some(("isScreamingGoat()", s!("entity.goat.screaming.ambient"))),
            hurt: s!("entity.goat.hurt"),
            hurt_alt: Some(("isScreamingGoat()", s!("entity.goat.screaming.hurt"))),
            death: Some(s!("entity.goat.death")),
            death_alt: Some(("isScreamingGoat()", s!("entity.goat.screaming.death"))),
            step: Some(s!("entity.goat.step")),
        },
    ),
    // Guardian: all three split on isInWater() (land variants).
    (
        EntityType::Guardian,
        snd! {
            ambient: Some(s!("entity.guardian.ambient")),
            ambient_alt: Some(("!isInWater()", s!("entity.guardian.ambient_land"))),
            hurt: s!("entity.guardian.hurt"),
            hurt_alt: Some(("!isInWater()", s!("entity.guardian.hurt_land"))),
            death: Some(s!("entity.guardian.death")),
            death_alt: Some(("!isInWater()", s!("entity.guardian.death_land"))),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Hoglin.getAmbientSound (server-side only):
    // HoglinAi.getSoundForCurrentActivity — FIGHT -> HOGLIN_ANGRY,
    // AVOID / converting / near repellent -> HOGLIN_RETREAT, else
    // HOGLIN_AMBIENT. playStepSound -> HOGLIN_STEP; getSwimSound /
    // getSwimSplashSound explicitly re-return the Monster HOSTILE values.
    (
        EntityType::Hoglin,
        snd! {
            ambient: Some(s!("entity.hoglin.ambient")),
            hurt: s!("entity.hoglin.hurt"),
            death: Some(s!("entity.hoglin.death")),
            step: Some(s!("entity.hoglin.step")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
            extra: &[
                ("angry", s!("entity.hoglin.angry")),
                ("retreat", s!("entity.hoglin.retreat")),
            ],
        },
    ),
    // Horse: trio + getAngrySound -> HORSE_ANGRY.
    (
        EntityType::Horse,
        snd! {
            ambient: Some(s!("entity.horse.ambient")),
            hurt: s!("entity.horse.hurt"),
            death: Some(s!("entity.horse.death")),
            extra: &[("angry", s!("entity.horse.angry"))],
        },
    ),
    // Husk: trio + getStepSound -> HUSK_STEP.
    (
        EntityType::Husk,
        snd! {
            ambient: Some(s!("entity.husk.ambient")),
            hurt: s!("entity.husk.hurt"),
            death: Some(s!("entity.husk.death")),
            step: Some(s!("entity.husk.step")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Illusioner: plain trio.
    (
        EntityType::Illusioner,
        snd! {
            ambient: Some(s!("entity.illusioner.ambient")),
            hurt: s!("entity.illusioner.hurt"),
            death: Some(s!("entity.illusioner.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // IronGolem: AbstractGolem.getAmbientSound = null; hurt/death overridden.
    (
        EntityType::IronGolem,
        snd! {
            hurt: s!("entity.iron_golem.hurt"),
            death: Some(s!("entity.iron_golem.death")),
        },
    ),
    // Llama: trio + getAngrySound -> LLAMA_ANGRY (TraderLlama inherits).
    (
        EntityType::Llama,
        snd! {
            ambient: Some(s!("entity.llama.ambient")),
            hurt: s!("entity.llama.hurt"),
            death: Some(s!("entity.llama.death")),
            extra: &[("angry", s!("entity.llama.angry"))],
        },
    ),
    // MagmaCube: hurt/death depend on isTiny(); getSquishSound /
    // getJumpSound are size-independent (squish small variant included).
    (
        EntityType::MagmaCube,
        snd! {
            hurt: s!("entity.magma_cube.hurt"),
            hurt_alt: Some(("isTiny()", s!("entity.magma_cube.hurt_small"))),
            death: Some(s!("entity.magma_cube.death")),
            death_alt: Some(("isTiny()", s!("entity.magma_cube.death_small"))),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
            extra: &[
                ("squish", s!("entity.magma_cube.squish")),
                ("squish_small", s!("entity.magma_cube.squish_small")),
                ("jump", s!("entity.magma_cube.jump")),
            ],
        },
    ),
    // Mannequin (Avatar extends LivingEntity): zero sound overrides —
    // LivingEntity generics resolve.
    (
        EntityType::Mannequin,
        snd! {
            hurt: s!("entity.generic.hurt"),
            death: Some(s!("entity.generic.death")),
        },
    ),
    // Mooshroom: no overrides — inherits AbstractCow (cow) sounds.
    (
        EntityType::Mooshroom,
        snd! {
            ambient: Some(s!("entity.cow.ambient")),
            hurt: s!("entity.cow.hurt"),
            death: Some(s!("entity.cow.death")),
        },
    ),
    // Mule: trio + getAngrySound -> MULE_ANGRY.
    (
        EntityType::Mule,
        snd! {
            ambient: Some(s!("entity.mule.ambient")),
            hurt: s!("entity.mule.hurt"),
            death: Some(s!("entity.mule.death")),
            extra: &[("angry", s!("entity.mule.angry"))],
        },
    ),
    // Nautilus: adult sounds split on isUnderWater() (land variants);
    // isBaby() switches the entire set to BABY_NAUTILUS_*. getSwimSound:
    // isBaby() ? BABY_NAUTILUS_SWIM : NAUTILUS_SWIM.
    (
        EntityType::Nautilus,
        snd! {
            ambient: Some(s!("entity.nautilus.ambient")),
            ambient_alt: Some(("!isUnderWater()", s!("entity.nautilus.ambient_land"))),
            hurt: s!("entity.nautilus.hurt"),
            hurt_alt: Some(("!isUnderWater()", s!("entity.nautilus.hurt_land"))),
            death: Some(s!("entity.nautilus.death")),
            death_alt: Some(("!isUnderWater()", s!("entity.nautilus.death_land"))),
            swim: Some(s!("entity.nautilus.swim")),
            extra: &[
                ("baby_ambient", s!("entity.baby_nautilus.ambient")),
                ("baby_ambient_land", s!("entity.baby_nautilus.ambient_land")),
                ("baby_hurt", s!("entity.baby_nautilus.hurt")),
                ("baby_hurt_land", s!("entity.baby_nautilus.hurt_land")),
                ("baby_death", s!("entity.baby_nautilus.death")),
                ("baby_death_land", s!("entity.baby_nautilus.death_land")),
                ("baby_swim", s!("entity.baby_nautilus.swim")),
            ],
        },
    ),
    // Ocelot: plain trio.
    (
        EntityType::Ocelot,
        snd! {
            ambient: Some(s!("entity.ocelot.ambient")),
            hurt: s!("entity.ocelot.hurt"),
            death: Some(s!("entity.ocelot.death")),
        },
    ),
    // Panda.getAmbientSound: isAggressive() ? PANDA_AGGRESSIVE_AMBIENT :
    // isWorried() ? PANDA_WORRIED_AMBIENT : PANDA_AMBIENT.
    (
        EntityType::Panda,
        snd! {
            ambient: Some(s!("entity.panda.ambient")),
            hurt: s!("entity.panda.hurt"),
            death: Some(s!("entity.panda.death")),
            extra: &[
                ("aggressive_ambient", s!("entity.panda.aggressive_ambient")),
                ("worried_ambient", s!("entity.panda.worried_ambient")),
            ],
        },
    ),
    // Parched: trio + getStepSound -> PARCHED_STEP.
    (
        EntityType::Parched,
        snd! {
            ambient: Some(s!("entity.parched.ambient")),
            hurt: s!("entity.parched.hurt"),
            death: Some(s!("entity.parched.death")),
            step: Some(s!("entity.parched.step")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Parrot.getAmbientSound: normally PARROT_AMBIENT; rarely (1/1000,
    // non-peaceful) imitates a random mob from Parrot.MOB_SOUND_MAP.
    (
        EntityType::Parrot,
        snd! {
            ambient: Some(s!("entity.parrot.ambient")),
            hurt: s!("entity.parrot.hurt"),
            death: Some(s!("entity.parrot.death")),
        },
    ),
    // Phantom: plain trio.
    (
        EntityType::Phantom,
        snd! {
            ambient: Some(s!("entity.phantom.ambient")),
            hurt: s!("entity.phantom.hurt"),
            death: Some(s!("entity.phantom.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Pig: plain trio.
    (
        EntityType::Pig,
        snd! {
            ambient: Some(s!("entity.pig.ambient")),
            hurt: s!("entity.pig.hurt"),
            death: Some(s!("entity.pig.death")),
        },
    ),
    // Piglin.getAmbientSound (server-side only):
    // PiglinAi.getSoundForCurrentActivity — FIGHT -> PIGLIN_ANGRY,
    // converting / AVOID-near-target / near repellent -> PIGLIN_RETREAT,
    // ADMIRE_ITEM -> PIGLIN_ADMIRING_ITEM, CELEBRATE -> PIGLIN_CELEBRATE,
    // player holding loved item -> PIGLIN_JEALOUS, else PIGLIN_AMBIENT.
    (
        EntityType::Piglin,
        snd! {
            ambient: Some(s!("entity.piglin.ambient")),
            hurt: s!("entity.piglin.hurt"),
            death: Some(s!("entity.piglin.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
            extra: &[
                ("angry", s!("entity.piglin.angry")),
                ("retreat", s!("entity.piglin.retreat")),
                ("admiring_item", s!("entity.piglin.admiring_item")),
                ("celebrate", s!("entity.piglin.celebrate")),
                ("jealous", s!("entity.piglin.jealous")),
            ],
        },
    ),
    // PiglinBrute: plain trio.
    (
        EntityType::PiglinBrute,
        snd! {
            ambient: Some(s!("entity.piglin_brute.ambient")),
            hurt: s!("entity.piglin_brute.hurt"),
            death: Some(s!("entity.piglin_brute.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Pillager: plain trio.
    (
        EntityType::Pillager,
        snd! {
            ambient: Some(s!("entity.pillager.ambient")),
            hurt: s!("entity.pillager.hurt"),
            death: Some(s!("entity.pillager.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // PolarBear.getAmbientSound: isBaby() ? AMBIENT_BABY : AMBIENT.
    (
        EntityType::PolarBear,
        snd! {
            ambient: Some(s!("entity.polar_bear.ambient")),
            ambient_alt: Some(("isBaby()", s!("entity.polar_bear.ambient_baby"))),
            hurt: s!("entity.polar_bear.hurt"),
            death: Some(s!("entity.polar_bear.death")),
        },
    ),
    // Pufferfish: no ambient override (AbstractFish defines none);
    // hurt/death overridden. getSwimSound -> FISH_SWIM.
    (
        EntityType::Pufferfish,
        snd! {
            hurt: s!("entity.puffer_fish.hurt"),
            death: Some(s!("entity.puffer_fish.death")),
            swim: Some(s!("entity.fish.swim")),
        },
    ),
    // Rabbit: plain trio.
    (
        EntityType::Rabbit,
        snd! {
            ambient: Some(s!("entity.rabbit.ambient")),
            hurt: s!("entity.rabbit.hurt"),
            death: Some(s!("entity.rabbit.death")),
        },
    ),
    // Ravager: plain trio.
    (
        EntityType::Ravager,
        snd! {
            ambient: Some(s!("entity.ravager.ambient")),
            hurt: s!("entity.ravager.hurt"),
            death: Some(s!("entity.ravager.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Salmon: trio. getSwimSound -> FISH_SWIM.
    (
        EntityType::Salmon,
        snd! {
            ambient: Some(s!("entity.salmon.ambient")),
            hurt: s!("entity.salmon.hurt"),
            death: Some(s!("entity.salmon.death")),
            swim: Some(s!("entity.fish.swim")),
        },
    ),
    // Sheep: plain trio.
    (
        EntityType::Sheep,
        snd! {
            ambient: Some(s!("entity.sheep.ambient")),
            hurt: s!("entity.sheep.hurt"),
            death: Some(s!("entity.sheep.death")),
        },
    ),
    // Shulker: ambient/death plain; getHurtSound: isClosed() ?
    // SHULKER_HURT_CLOSED : SHULKER_HURT.
    (
        EntityType::Shulker,
        snd! {
            ambient: Some(s!("entity.shulker.ambient")),
            hurt: s!("entity.shulker.hurt"),
            hurt_alt: Some(("isClosed()", s!("entity.shulker.hurt_closed"))),
            death: Some(s!("entity.shulker.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Silverfish: plain trio.
    (
        EntityType::Silverfish,
        snd! {
            ambient: Some(s!("entity.silverfish.ambient")),
            hurt: s!("entity.silverfish.hurt"),
            death: Some(s!("entity.silverfish.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Skeleton: trio + getStepSound -> SKELETON_STEP.
    (
        EntityType::Skeleton,
        snd! {
            ambient: Some(s!("entity.skeleton.ambient")),
            hurt: s!("entity.skeleton.hurt"),
            death: Some(s!("entity.skeleton.death")),
            step: Some(s!("entity.skeleton.step")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // SkeletonHorse: ambient switches to AMBIENT_WATER while the eyes are
    // in water. getSwimSound: !onGround -> SKELETON_HORSE_SWIM; onGround
    // unridden -> STEP_WATER; ridden -> STEP_WATER / GALLOP_WATER by the
    // gallop counter.
    (
        EntityType::SkeletonHorse,
        snd! {
            ambient: Some(s!("entity.skeleton_horse.ambient")),
            ambient_alt: Some(("isEyeInFluid(WATER)", s!("entity.skeleton_horse.ambient_water"))),
            hurt: s!("entity.skeleton_horse.hurt"),
            death: Some(s!("entity.skeleton_horse.death")),
            swim: Some(s!("entity.skeleton_horse.swim")),
            extra: &[
                ("step_water", s!("entity.skeleton_horse.step_water")),
                ("gallop_water", s!("entity.skeleton_horse.gallop_water")),
            ],
        },
    ),
    // Slime: no ambient. hurt/death depend on isTiny(); getSquishSound and
    // getJumpSound are tiny-dependent; SLIME_ATTACK plays on attack.
    (
        EntityType::Slime,
        snd! {
            hurt: s!("entity.slime.hurt"),
            hurt_alt: Some(("isTiny()", s!("entity.slime.hurt_small"))),
            death: Some(s!("entity.slime.death")),
            death_alt: Some(("isTiny()", s!("entity.slime.death_small"))),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
            extra: &[
                ("squish", s!("entity.slime.squish")),
                ("squish_small", s!("entity.slime.squish_small")),
                ("jump", s!("entity.slime.jump")),
                ("jump_small", s!("entity.slime.jump_small")),
                ("attack", s!("entity.slime.attack")),
            ],
        },
    ),
    // Sniffer.getAmbientSound: DIGGING/SEARCHING state ? null : SNIFFER_IDLE.
    (
        EntityType::Sniffer,
        snd! {
            ambient: Some(s!("entity.sniffer.idle")),
            hurt: s!("entity.sniffer.hurt"),
            death: Some(s!("entity.sniffer.death")),
        },
    ),
    // SnowGolem: overrides all three of AbstractGolem's nulls.
    (
        EntityType::SnowGolem,
        snd! {
            ambient: Some(s!("entity.snow_golem.ambient")),
            hurt: s!("entity.snow_golem.hurt"),
            death: Some(s!("entity.snow_golem.death")),
        },
    ),
    // Spider: plain trio (CaveSpider inherits these).
    (
        EntityType::Spider,
        snd! {
            ambient: Some(s!("entity.spider.ambient")),
            hurt: s!("entity.spider.hurt"),
            death: Some(s!("entity.spider.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Squid: trio + getSquirtSound -> SQUID_SQUIRT.
    (
        EntityType::Squid,
        snd! {
            ambient: Some(s!("entity.squid.ambient")),
            hurt: s!("entity.squid.hurt"),
            death: Some(s!("entity.squid.death")),
            extra: &[("squirt", s!("entity.squid.squirt"))],
        },
    ),
    // Stray: trio + getStepSound -> STRAY_STEP.
    (
        EntityType::Stray,
        snd! {
            ambient: Some(s!("entity.stray.ambient")),
            hurt: s!("entity.stray.hurt"),
            death: Some(s!("entity.stray.death")),
            step: Some(s!("entity.stray.step")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Strider.getAmbientSound: isPanicking() || isBeingTempted() ? null :
    // STRIDER_AMBIENT.
    (
        EntityType::Strider,
        snd! {
            ambient: Some(s!("entity.strider.ambient")),
            hurt: s!("entity.strider.hurt"),
            death: Some(s!("entity.strider.death")),
        },
    ),
    // Tadpole.getAmbientSound returns null.
    (
        EntityType::Tadpole,
        snd! {
            hurt: s!("entity.tadpole.hurt"),
            death: Some(s!("entity.tadpole.death")),
        },
    ),
    // TraderLlama: no overrides — inherits Llama's sounds.
    (
        EntityType::TraderLlama,
        snd! {
            ambient: Some(s!("entity.llama.ambient")),
            hurt: s!("entity.llama.hurt"),
            death: Some(s!("entity.llama.death")),
            extra: &[("angry", s!("entity.llama.angry"))],
        },
    ),
    // TropicalFish: trio. getSwimSound -> FISH_SWIM.
    (
        EntityType::TropicalFish,
        snd! {
            ambient: Some(s!("entity.tropical_fish.ambient")),
            hurt: s!("entity.tropical_fish.hurt"),
            death: Some(s!("entity.tropical_fish.death")),
            swim: Some(s!("entity.fish.swim")),
        },
    ),
    // Turtle.getAmbientSound: !isInWater() && onGround() && !isBaby() ?
    // TURTLE_AMBIENT_LAND : super (null). hurt/death: isBaby() baby
    // variants. getSwimSound -> TURTLE_SWIM.
    (
        EntityType::Turtle,
        snd! {
            ambient_alt: Some(("!isInWater() && onGround() && !isBaby()", s!("entity.turtle.ambient_land"))),
            hurt: s!("entity.turtle.hurt"),
            hurt_alt: Some(("isBaby()", s!("entity.turtle.hurt_baby"))),
            death: Some(s!("entity.turtle.death")),
            death_alt: Some(("isBaby()", s!("entity.turtle.death_baby"))),
            swim: Some(s!("entity.turtle.swim")),
        },
    ),
    // Vex: plain trio.
    (
        EntityType::Vex,
        snd! {
            ambient: Some(s!("entity.vex.ambient")),
            hurt: s!("entity.vex.hurt"),
            death: Some(s!("entity.vex.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Villager.getAmbientSound (profession-independent): isSleeping() ?
    // null : isTrading() ? VILLAGER_TRADE : VILLAGER_AMBIENT.
    (
        EntityType::Villager,
        snd! {
            ambient: Some(s!("entity.villager.ambient")),
            ambient_alt: Some(("isTrading()", s!("entity.villager.trade"))),
            hurt: s!("entity.villager.hurt"),
            death: Some(s!("entity.villager.death")),
        },
    ),
    // Vindicator: plain trio.
    (
        EntityType::Vindicator,
        snd! {
            ambient: Some(s!("entity.vindicator.ambient")),
            hurt: s!("entity.vindicator.hurt"),
            death: Some(s!("entity.vindicator.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // WanderingTrader.getAmbientSound: isTrading() ? TRADE : AMBIENT.
    (
        EntityType::WanderingTrader,
        snd! {
            ambient: Some(s!("entity.wandering_trader.ambient")),
            ambient_alt: Some(("isTrading()", s!("entity.wandering_trader.trade"))),
            hurt: s!("entity.wandering_trader.hurt"),
            death: Some(s!("entity.wandering_trader.death")),
        },
    ),
    // Warden.getAmbientSound: null while roaring or digging/emerging, else
    // AngerLevel.getAmbientSound: CALM -> WARDEN_AMBIENT, AGITATED (>=40)
    // -> WARDEN_AGITATED, ANGRY (>=80) -> WARDEN_ANGRY.
    (
        EntityType::Warden,
        snd! {
            ambient: Some(s!("entity.warden.ambient")),
            hurt: s!("entity.warden.hurt"),
            death: Some(s!("entity.warden.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
            extra: &[
                ("agitated", s!("entity.warden.agitated")),
                ("angry", s!("entity.warden.angry")),
            ],
        },
    ),
    // Witch: plain trio.
    (
        EntityType::Witch,
        snd! {
            ambient: Some(s!("entity.witch.ambient")),
            hurt: s!("entity.witch.hurt"),
            death: Some(s!("entity.witch.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // WitherBoss: plain trio.
    (
        EntityType::Wither,
        snd! {
            ambient: Some(s!("entity.wither.ambient")),
            hurt: s!("entity.wither.hurt"),
            death: Some(s!("entity.wither.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // WitherSkeleton: trio + getStepSound -> WITHER_SKELETON_STEP.
    (
        EntityType::WitherSkeleton,
        snd! {
            ambient: Some(s!("entity.wither_skeleton.ambient")),
            hurt: s!("entity.wither_skeleton.hurt"),
            death: Some(s!("entity.wither_skeleton.death")),
            step: Some(s!("entity.wither_skeleton.step")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Wolf: sounds come from the active wolf_sound_variant datapack entry
    // (default `classic` — WolfSoundVariants.CLASSIC fallback):
    // getAmbientSound: isAngry() ? variant.growl : rand(3)==0 ?
    // (tamed && health < 20 ? variant.whine : variant.pant) : variant.ambient;
    // getHurtSound: canArmorAbsorb(source) ? WOLF_ARMOR_DAMAGE : variant.hurt;
    // getDeathSound: variant.death. The primary fields hold the classic
    // variant; the full registry is [`WOLF_SOUND_VARIANT_TABLE`].
    (
        EntityType::Wolf,
        snd! {
            ambient: Some(s!("entity.wolf.ambient")),
            hurt: s!("entity.wolf.hurt"),
            death: Some(s!("entity.wolf.death")),
            extra: &[
                ("growl", s!("entity.wolf.growl")),
                ("pant", s!("entity.wolf.pant")),
                ("whine", s!("entity.wolf.whine")),
                ("armor_damage", "minecraft:item.wolf_armor.damage"),
            ],
        },
    ),
    // Zoglin.getAmbientSound (server-side only): hasMemoryValue(ATTACK_TARGET)
    // ? ZOGLIN_ANGRY : ZOGLIN_AMBIENT.
    (
        EntityType::Zoglin,
        snd! {
            ambient: Some(s!("entity.zoglin.ambient")),
            ambient_alt: Some(("brain.hasMemoryValue(MemoryModuleType.ATTACK_TARGET)", s!("entity.zoglin.angry"))),
            hurt: s!("entity.zoglin.hurt"),
            death: Some(s!("entity.zoglin.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Zombie: trio + getStepSound -> ZOMBIE_STEP.
    (
        EntityType::Zombie,
        snd! {
            ambient: Some(s!("entity.zombie.ambient")),
            hurt: s!("entity.zombie.hurt"),
            death: Some(s!("entity.zombie.death")),
            step: Some(s!("entity.zombie.step")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // ZombieHorse: trio + getAngrySound -> ZOMBIE_HORSE_ANGRY.
    (
        EntityType::ZombieHorse,
        snd! {
            ambient: Some(s!("entity.zombie_horse.ambient")),
            hurt: s!("entity.zombie_horse.hurt"),
            death: Some(s!("entity.zombie_horse.death")),
            extra: &[("angry", s!("entity.zombie_horse.angry"))],
        },
    ),
    // ZombieNautilus: all three split on isUnderWater() (land variants).
    // getSwimSound -> ZOMBIE_NAUTILUS_SWIM.
    (
        EntityType::ZombieNautilus,
        snd! {
            ambient: Some(s!("entity.zombie_nautilus.ambient")),
            ambient_alt: Some(("!isUnderWater()", s!("entity.zombie_nautilus.ambient_land"))),
            hurt: s!("entity.zombie_nautilus.hurt"),
            hurt_alt: Some(("!isUnderWater()", s!("entity.zombie_nautilus.hurt_land"))),
            death: Some(s!("entity.zombie_nautilus.death")),
            death_alt: Some(("!isUnderWater()", s!("entity.zombie_nautilus.death_land"))),
            swim: Some(s!("entity.zombie_nautilus.swim")),
        },
    ),
    // ZombieVillager: trio + getStepSound -> ZOMBIE_VILLAGER_STEP.
    (
        EntityType::ZombieVillager,
        snd! {
            ambient: Some(s!("entity.zombie_villager.ambient")),
            hurt: s!("entity.zombie_villager.hurt"),
            death: Some(s!("entity.zombie_villager.death")),
            step: Some(s!("entity.zombie_villager.step")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // ZombifiedPiglin.getAmbientSound: isAngry() ? ANGRY : AMBIENT.
    (
        EntityType::ZombifiedPiglin,
        snd! {
            ambient: Some(s!("entity.zombified_piglin.ambient")),
            ambient_alt: Some(("isAngry()", s!("entity.zombified_piglin.angry"))),
            hurt: s!("entity.zombified_piglin.hurt"),
            death: Some(s!("entity.zombified_piglin.death")),
            swim: Some(s!("entity.hostile.swim")),
            splash: Some(s!("entity.hostile.splash")),
        },
    ),
    // Player (not a Mob subclass): getAmbientSound does not exist on
    // LivingEntity; getHurtSound returns the damage type's
    // DamageEffects.sound() (default "hurt" effect -> PLAYER_HURT);
    // getDeathSound -> PLAYER_DEATH; getSwimSound -> PLAYER_SWIM;
    // getSwimSplashSound -> PLAYER_SPLASH.
    (
        EntityType::Player,
        snd! {
            hurt: s!("entity.player.hurt"),
            death: Some(s!("entity.player.death")),
            swim: Some(s!("entity.player.swim")),
            splash: Some(s!("entity.player.splash")),
            extra: &[
                ("hurt_drown", s!("entity.player.hurt_drown")),
                ("hurt_on_fire", s!("entity.player.hurt_on_fire")),
                ("hurt_sweet_berry_bush", s!("entity.player.hurt_sweet_berry_bush")),
                ("hurt_freeze", s!("entity.player.hurt_freeze")),
            ],
        },
    ),
];

/// Number of rows in the per-mob sound table (== [`crate::MOB_DEF_COUNT`]).
pub const MOB_SOUNDS_COUNT: usize = MOB_SOUNDS.len();

/// Look up the sound events of a living entity type. Non-living types
/// (boats, minecarts, projectiles, items, displays, ...) return `None`.
pub fn mob_sounds(t: EntityType) -> Option<&'static MobSounds> {
    MOB_SOUNDS.iter().find(|(ty, _)| *ty == t).map(|(_, snd)| snd)
}

/// All `(EntityType, MobSounds)` rows, in `EntityType` registration order
/// (same order as [`crate::all_mob_defs`]).
pub fn all_mob_sounds() -> &'static [(EntityType, MobSounds)] {
    MOB_SOUNDS
}

/// One entry of the MC `wolf_sound_variant` datapack registry — the record
/// decoded by `WolfSoundVariant` (ambient/death/growl/hurt/pant/whine), as
/// shipped in `data/minecraft/wolf_sound_variant/<id>.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WolfSoundVariant {
    /// Registry id (`Registries.WOLF_SOUND_VARIANT`), e.g. `"minecraft:classic"`.
    pub id: &'static str,
    pub ambient: &'static str,
    pub death: &'static str,
    pub growl: &'static str,
    pub hurt: &'static str,
    pub pant: &'static str,
    pub whine: &'static str,
}

/// MC `WolfSoundVariants.bootstrap` registration order: classic, puglin,
/// sad, angry, grumpy, big, cute — exactly the JSON payloads under
/// `data/minecraft/wolf_sound_variant/`.
pub const WOLF_SOUND_VARIANT_TABLE: &[WolfSoundVariant] = &[
    WolfSoundVariant {
        id: "minecraft:classic",
        ambient: "minecraft:entity.wolf.ambient",
        death: "minecraft:entity.wolf.death",
        growl: "minecraft:entity.wolf.growl",
        hurt: "minecraft:entity.wolf.hurt",
        pant: "minecraft:entity.wolf.pant",
        whine: "minecraft:entity.wolf.whine",
    },
    WolfSoundVariant {
        id: "minecraft:puglin",
        ambient: "minecraft:entity.wolf_puglin.ambient",
        death: "minecraft:entity.wolf_puglin.death",
        growl: "minecraft:entity.wolf_puglin.growl",
        hurt: "minecraft:entity.wolf_puglin.hurt",
        pant: "minecraft:entity.wolf_puglin.pant",
        whine: "minecraft:entity.wolf_puglin.whine",
    },
    WolfSoundVariant {
        id: "minecraft:sad",
        ambient: "minecraft:entity.wolf_sad.ambient",
        death: "minecraft:entity.wolf_sad.death",
        growl: "minecraft:entity.wolf_sad.growl",
        hurt: "minecraft:entity.wolf_sad.hurt",
        pant: "minecraft:entity.wolf_sad.pant",
        whine: "minecraft:entity.wolf_sad.whine",
    },
    WolfSoundVariant {
        id: "minecraft:angry",
        ambient: "minecraft:entity.wolf_angry.ambient",
        death: "minecraft:entity.wolf_angry.death",
        growl: "minecraft:entity.wolf_angry.growl",
        hurt: "minecraft:entity.wolf_angry.hurt",
        pant: "minecraft:entity.wolf_angry.pant",
        whine: "minecraft:entity.wolf_angry.whine",
    },
    WolfSoundVariant {
        id: "minecraft:grumpy",
        ambient: "minecraft:entity.wolf_grumpy.ambient",
        death: "minecraft:entity.wolf_grumpy.death",
        growl: "minecraft:entity.wolf_grumpy.growl",
        hurt: "minecraft:entity.wolf_grumpy.hurt",
        pant: "minecraft:entity.wolf_grumpy.pant",
        whine: "minecraft:entity.wolf_grumpy.whine",
    },
    WolfSoundVariant {
        id: "minecraft:big",
        ambient: "minecraft:entity.wolf_big.ambient",
        death: "minecraft:entity.wolf_big.death",
        growl: "minecraft:entity.wolf_big.growl",
        hurt: "minecraft:entity.wolf_big.hurt",
        pant: "minecraft:entity.wolf_big.pant",
        whine: "minecraft:entity.wolf_big.whine",
    },
    WolfSoundVariant {
        id: "minecraft:cute",
        ambient: "minecraft:entity.wolf_cute.ambient",
        death: "minecraft:entity.wolf_cute.death",
        growl: "minecraft:entity.wolf_cute.growl",
        hurt: "minecraft:entity.wolf_cute.hurt",
        pant: "minecraft:entity.wolf_cute.pant",
        whine: "minecraft:entity.wolf_cute.whine",
    },
];

/// The wolf sound variant used when none is set — `Wolf.defineSynchedData`
/// falls back to `WolfSoundVariants.CLASSIC`.
pub const WOLF_DEFAULT_SOUND_VARIANT: &str = "minecraft:classic";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EntityType as T;

    /// The only non-`entity.` event in the table — Wolf armor absorbing a
    /// hit (`Wolf.getHurtSound` -> `SoundEvents.WOLF_ARMOR_DAMAGE` =
    /// `item.wolf_armor.damage`).
    const NON_ENTITY_EVENTS: [&str; 1] = ["minecraft:item.wolf_armor.damage"];

    #[test]
    fn table_is_bijective_with_mob_defs() {
        let defs = crate::all_mob_defs();
        assert_eq!(MOB_SOUNDS_COUNT, defs.len());
        assert_eq!(MOB_SOUNDS_COUNT, 92);
        // Same key set, same order, no duplicates.
        for ((ty_s, _), (ty_d, _)) in MOB_SOUNDS.iter().zip(defs.iter()) {
            assert_eq!(ty_s, ty_d, "order/key mismatch {ty_s:?} vs {ty_d:?}");
        }
        for (ty, _) in defs {
            assert!(mob_sounds(*ty).is_some(), "missing sound entry {ty:?}");
        }
        for (i, (a, _)) in MOB_SOUNDS.iter().enumerate() {
            for (b, _) in &MOB_SOUNDS[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn non_living_types_have_no_sounds() {
        for ty in [
            T::OakBoat, T::Minecart, T::Item, T::Arrow, T::Tnt, T::ExperienceOrb,
            T::FishingBobber, T::Painting, T::LightningBolt, T::Marker, T::WitherSkull,
        ] {
            assert!(mob_sounds(ty).is_none(), "{ty:?} should have no MobSounds");
        }
    }

    #[test]
    fn zombie_sounds() {
        let s = mob_sounds(T::Zombie).unwrap();
        assert_eq!(s.ambient, Some("minecraft:entity.zombie.ambient"));
        assert_eq!(s.hurt, "minecraft:entity.zombie.hurt");
        assert_eq!(s.death, Some("minecraft:entity.zombie.death"));
        assert_eq!(s.step, Some("minecraft:entity.zombie.step"));
        assert_eq!(s.swim, Some("minecraft:entity.hostile.swim"));
        assert_eq!(s.splash, Some("minecraft:entity.hostile.splash"));
    }

    #[test]
    fn skeleton_family_sounds() {
        let s = mob_sounds(T::Skeleton).unwrap();
        assert_eq!(s.ambient, Some("minecraft:entity.skeleton.ambient"));
        assert_eq!(s.hurt, "minecraft:entity.skeleton.hurt");
        assert_eq!(s.death, Some("minecraft:entity.skeleton.death"));
        assert_eq!(s.step, Some("minecraft:entity.skeleton.step"));
        assert_eq!(
            mob_sounds(T::WitherSkeleton).unwrap().step,
            Some("minecraft:entity.wither_skeleton.step")
        );
        assert_eq!(
            mob_sounds(T::Bogged).unwrap().step,
            Some("minecraft:entity.bogged.step")
        );
        assert_eq!(
            mob_sounds(T::Parched).unwrap().step,
            Some("minecraft:entity.parched.step")
        );
    }

    #[test]
    fn creeper_death_sound_exists_in_1_21_11() {
        // Verified in Creeper.java: getDeathSound returns CREEPER_DEATH
        // (the old null behaviour is gone). The fuse hiss is CREEPER_PRIMED.
        let s = mob_sounds(T::Creeper).unwrap();
        assert_eq!(s.ambient, None);
        assert_eq!(s.hurt, "minecraft:entity.creeper.hurt");
        assert_eq!(s.death, Some("minecraft:entity.creeper.death"));
        assert!(s.extra.contains(&("primed", "minecraft:entity.creeper.primed")));
    }

    #[test]
    fn slime_and_magma_cube_sounds() {
        let s = mob_sounds(T::Slime).unwrap();
        assert_eq!(s.ambient, None); // Slime defines no ambient sound
        assert_eq!(s.hurt, "minecraft:entity.slime.hurt");
        assert_eq!(s.hurt_alt, Some(("isTiny()", "minecraft:entity.slime.hurt_small")));
        assert_eq!(s.death, Some("minecraft:entity.slime.death"));
        assert_eq!(s.death_alt, Some(("isTiny()", "minecraft:entity.slime.death_small")));
        assert!(s.extra.contains(&("squish", "minecraft:entity.slime.squish")));
        assert!(s.extra.contains(&("squish_small", "minecraft:entity.slime.squish_small")));
        assert!(s.extra.contains(&("jump", "minecraft:entity.slime.jump")));
        assert!(s.extra.contains(&("jump_small", "minecraft:entity.slime.jump_small")));
        assert!(s.extra.contains(&("attack", "minecraft:entity.slime.attack")));
        let m = mob_sounds(T::MagmaCube).unwrap();
        assert_eq!(m.hurt_alt, Some(("isTiny()", "minecraft:entity.magma_cube.hurt_small")));
        assert_eq!(m.death_alt, Some(("isTiny()", "minecraft:entity.magma_cube.death_small")));
        assert!(m.extra.contains(&("squish", "minecraft:entity.magma_cube.squish")));
        assert!(m.extra.contains(&("jump", "minecraft:entity.magma_cube.jump")));
    }

    #[test]
    fn enderman_sounds() {
        let s = mob_sounds(T::Enderman).unwrap();
        assert_eq!(s.ambient, Some("minecraft:entity.enderman.ambient"));
        assert_eq!(s.ambient_alt, Some(("isCreepy()", "minecraft:entity.enderman.scream")));
        assert_eq!(s.hurt, "minecraft:entity.enderman.hurt");
        assert_eq!(s.death, Some("minecraft:entity.enderman.death"));
    }

    #[test]
    fn guardian_wet_dry_sounds() {
        for ty in [T::Guardian, T::ElderGuardian] {
            let s = mob_sounds(ty).unwrap();
            let mob = if ty == T::Guardian { "guardian" } else { "elder_guardian" };
            let ambient = format!("minecraft:entity.{mob}.ambient");
            let death = format!("minecraft:entity.{mob}.death");
            assert_eq!(s.ambient, Some(ambient.as_str()));
            assert_eq!(s.ambient_alt.unwrap().0, "!isInWater()");
            assert_eq!(s.ambient_alt.unwrap().1, format!("minecraft:entity.{mob}.ambient_land"));
            assert_eq!(s.hurt, format!("minecraft:entity.{mob}.hurt"));
            assert_eq!(s.hurt_alt.unwrap().1, format!("minecraft:entity.{mob}.hurt_land"));
            assert_eq!(s.death, Some(death.as_str()));
            assert_eq!(s.death_alt.unwrap().1, format!("minecraft:entity.{mob}.death_land"));
        }
        // Drowned split the other way: water variants on isInWater().
        let d = mob_sounds(T::Drowned).unwrap();
        assert_eq!(d.ambient_alt, Some(("isInWater()", "minecraft:entity.drowned.ambient_water")));
        assert_eq!(d.hurt_alt, Some(("isInWater()", "minecraft:entity.drowned.hurt_water")));
        assert_eq!(d.death_alt, Some(("isInWater()", "minecraft:entity.drowned.death_water")));
        assert_eq!(d.swim, Some("minecraft:entity.drowned.swim"));
    }

    #[test]
    fn wolf_sounds_and_variant_table() {
        let s = mob_sounds(T::Wolf).unwrap();
        assert_eq!(s.ambient, Some("minecraft:entity.wolf.ambient")); // ambient is set
        assert_eq!(s.hurt, "minecraft:entity.wolf.hurt");
        assert_eq!(s.death, Some("minecraft:entity.wolf.death"));
        assert!(s.extra.contains(&("growl", "minecraft:entity.wolf.growl")));
        assert!(s.extra.contains(&("pant", "minecraft:entity.wolf.pant")));
        assert!(s.extra.contains(&("whine", "minecraft:entity.wolf.whine")));
        assert!(s.extra.contains(&("armor_damage", "minecraft:item.wolf_armor.damage")));
        // Datapack registry transcription (data/minecraft/wolf_sound_variant).
        assert_eq!(WOLF_SOUND_VARIANT_TABLE.len(), 7);
        assert_eq!(WOLF_SOUND_VARIANT_TABLE[0].id, WOLF_DEFAULT_SOUND_VARIANT);
        assert_eq!(WOLF_SOUND_VARIANT_TABLE[0].id, "minecraft:classic");
        for (i, suffix) in ["", "_puglin", "_sad", "_angry", "_grumpy", "_big", "_cute"]
            .iter()
            .enumerate()
        {
            let v = &WOLF_SOUND_VARIANT_TABLE[i];
            // WolfSoundVariants.SoundSet soundEventSuffix naming.
            assert_eq!(v.ambient, format!("minecraft:entity.wolf{suffix}.ambient"));
            assert_eq!(v.death, format!("minecraft:entity.wolf{suffix}.death"));
            assert_eq!(v.growl, format!("minecraft:entity.wolf{suffix}.growl"));
            assert_eq!(v.hurt, format!("minecraft:entity.wolf{suffix}.hurt"));
            assert_eq!(v.pant, format!("minecraft:entity.wolf{suffix}.pant"));
            assert_eq!(v.whine, format!("minecraft:entity.wolf{suffix}.whine"));
        }
    }

    #[test]
    fn cat_and_ocelot_sounds() {
        let c = mob_sounds(T::Cat).unwrap();
        assert_eq!(c.ambient, Some("minecraft:entity.cat.ambient"));
        assert_eq!(c.ambient_alt, Some(("!isTame()", "minecraft:entity.cat.stray_ambient")));
        assert_eq!(c.hurt, "minecraft:entity.cat.hurt");
        assert_eq!(c.death, Some("minecraft:entity.cat.death"));
        assert!(c.extra.contains(&("purr", "minecraft:entity.cat.purr")));
        assert!(c.extra.contains(&("purreow", "minecraft:entity.cat.purreow")));
        let o = mob_sounds(T::Ocelot).unwrap();
        assert_eq!(o.ambient, Some("minecraft:entity.ocelot.ambient"));
        assert_eq!(o.hurt, "minecraft:entity.ocelot.hurt");
        assert_eq!(o.death, Some("minecraft:entity.ocelot.death"));
    }

    #[test]
    fn villager_sounds_are_profession_independent() {
        let v = mob_sounds(T::Villager).unwrap();
        assert_eq!(v.ambient, Some("minecraft:entity.villager.ambient"));
        assert_eq!(v.ambient_alt, Some(("isTrading()", "minecraft:entity.villager.trade")));
        assert_eq!(v.hurt, "minecraft:entity.villager.hurt");
        assert_eq!(v.death, Some("minecraft:entity.villager.death"));
        let w = mob_sounds(T::WanderingTrader).unwrap();
        assert_eq!(
            w.ambient_alt,
            Some(("isTrading()", "minecraft:entity.wandering_trader.trade"))
        );
    }

    #[test]
    fn ghast_family_sounds() {
        let g = mob_sounds(T::Ghast).unwrap();
        assert_eq!(g.ambient, Some("minecraft:entity.ghast.ambient"));
        assert_eq!(g.hurt, "minecraft:entity.ghast.hurt");
        assert_eq!(g.death, Some("minecraft:entity.ghast.death"));
        let h = mob_sounds(T::HappyGhast).unwrap();
        assert_eq!(h.ambient_alt, Some(("isBaby()", "minecraft:entity.ghastling.ambient")));
        assert_eq!(h.hurt_alt, Some(("isBaby()", "minecraft:entity.ghastling.hurt")));
        assert_eq!(h.death_alt, Some(("isBaby()", "minecraft:entity.ghastling.death")));
    }

    #[test]
    fn wither_and_dragon_sounds() {
        let w = mob_sounds(T::Wither).unwrap();
        assert_eq!(w.ambient, Some("minecraft:entity.wither.ambient"));
        assert_eq!(w.hurt, "minecraft:entity.wither.hurt");
        assert_eq!(w.death, Some("minecraft:entity.wither.death"));
        // EnderDragon extends Mob (not Monster): no getDeathSound override
        // -> LivingEntity GENERIC_DEATH.
        let d = mob_sounds(T::EnderDragon).unwrap();
        assert_eq!(d.ambient, Some("minecraft:entity.ender_dragon.ambient"));
        assert_eq!(d.hurt, "minecraft:entity.ender_dragon.hurt");
        assert_eq!(d.death, Some("minecraft:entity.generic.death"));
        // Giant has no overrides at all -> plain Monster chain.
        let g = mob_sounds(T::Giant).unwrap();
        assert_eq!(g.ambient, None);
        assert_eq!(g.hurt, "minecraft:entity.hostile.hurt");
        assert_eq!(g.death, Some("minecraft:entity.hostile.death"));
    }

    #[test]
    fn player_sounds() {
        let p = mob_sounds(T::Player).unwrap();
        assert_eq!(p.ambient, None); // LivingEntity has no ambient sound hook
        assert_eq!(p.hurt, "minecraft:entity.player.hurt"); // DamageEffects.HURT default
        assert_eq!(p.death, Some("minecraft:entity.player.death"));
        assert_eq!(p.swim, Some("minecraft:entity.player.swim"));
        assert_eq!(p.splash, Some("minecraft:entity.player.splash"));
        assert!(p.extra.contains(&("hurt_drown", "minecraft:entity.player.hurt_drown")));
        assert!(p.extra.contains(&("hurt_freeze", "minecraft:entity.player.hurt_freeze")));
    }

    #[test]
    fn special_non_mob_entries() {
        let a = mob_sounds(T::ArmorStand).unwrap();
        assert_eq!(a.ambient, None);
        assert_eq!(a.hurt, "minecraft:entity.armor_stand.hit");
        assert_eq!(a.death, Some("minecraft:entity.armor_stand.break"));
        let m = mob_sounds(T::Mannequin).unwrap();
        assert_eq!(m.hurt, "minecraft:entity.generic.hurt");
        assert_eq!(m.death, Some("minecraft:entity.generic.death"));
        let i = mob_sounds(T::IronGolem).unwrap();
        assert_eq!(i.ambient, None); // AbstractGolem.getAmbientSound = null
        assert_eq!(i.hurt, "minecraft:entity.iron_golem.hurt");
        assert_eq!(i.death, Some("minecraft:entity.iron_golem.death"));
        let s = mob_sounds(T::SnowGolem).unwrap();
        assert_eq!(s.ambient, Some("minecraft:entity.snow_golem.ambient"));
    }

    #[test]
    fn nautilus_wet_dry_and_baby_sounds() {
        let n = mob_sounds(T::Nautilus).unwrap();
        assert_eq!(n.ambient_alt, Some(("!isUnderWater()", "minecraft:entity.nautilus.ambient_land")));
        assert_eq!(n.hurt_alt, Some(("!isUnderWater()", "minecraft:entity.nautilus.hurt_land")));
        assert_eq!(n.death_alt, Some(("!isUnderWater()", "minecraft:entity.nautilus.death_land")));
        assert_eq!(n.swim, Some("minecraft:entity.nautilus.swim"));
        assert!(n.extra.contains(&("baby_ambient", "minecraft:entity.baby_nautilus.ambient")));
        assert!(n.extra.contains(&("baby_swim", "minecraft:entity.baby_nautilus.swim")));
        let z = mob_sounds(T::ZombieNautilus).unwrap();
        assert_eq!(
            z.ambient_alt,
            Some(("!isUnderWater()", "minecraft:entity.zombie_nautilus.ambient_land"))
        );
        assert_eq!(z.swim, Some("minecraft:entity.zombie_nautilus.swim"));
    }

    #[test]
    fn copper_golem_oxidation_sounds() {
        let c = mob_sounds(T::CopperGolem).unwrap();
        assert_eq!(c.ambient, None); // AbstractGolem
        assert_eq!(c.hurt, "minecraft:entity.copper_golem.hurt");
        assert_eq!(c.death, Some("minecraft:entity.copper_golem.death"));
        assert_eq!(c.step, Some("minecraft:entity.copper_golem.step"));
        assert!(c.extra.contains(&("weathered_hurt", "minecraft:entity.copper_golem_weathered.hurt")));
        assert!(c.extra.contains(&("oxidized_death", "minecraft:entity.copper_golem_oxidized.death")));
        assert!(c.extra.contains(&("oxidized_spin", "minecraft:entity.copper_golem_oxidized.spin")));
    }

    #[test]
    fn no_entry_has_a_null_death_sound_in_1_21_11() {
        // Verified against every Mob subclass: in 1.21.11 all of them return
        // a death sound (the Creeper got one; AbstractGolem's null is always
        // overridden by the concrete golems).
        for (ty, s) in MOB_SOUNDS {
            assert!(s.death.is_some(), "{ty:?} unexpectedly has death = None");
        }
    }

    #[test]
    fn sound_name_format() {
        // Every recorded event is a namespaced `entity.*` event, except the
        // documented wolf-armor hit sound (`item.wolf_armor.damage`).
        for (ty, s) in MOB_SOUNDS {
            let mut all: Vec<&str> = Vec::new();
            all.extend(s.ambient);
            all.extend(s.ambient_alt.map(|(_, v)| v));
            all.push(s.hurt);
            all.extend(s.hurt_alt.map(|(_, v)| v));
            all.extend(s.death);
            all.extend(s.death_alt.map(|(_, v)| v));
            all.extend(s.step);
            all.extend(s.swim);
            all.extend(s.splash);
            all.extend(s.extra.iter().map(|(_, v)| *v));
            for ev in all {
                assert!(
                    ev.starts_with("minecraft:entity.") || NON_ENTITY_EVENTS.contains(&ev),
                    "{ty:?}: unexpected event name {ev}"
                );
            }
            // The snd! default-fill must never leak through.
            assert!(!s.hurt.is_empty(), "{ty:?} has no hurt sound");
        }
        for v in WOLF_SOUND_VARIANT_TABLE {
            for ev in [v.ambient, v.death, v.growl, v.hurt, v.pant, v.whine] {
                assert!(ev.starts_with("minecraft:entity.wolf"), "{v:?}: {ev}");
            }
        }
    }

    #[test]
    fn monster_swim_splash_resolution() {
        // Monster overrides Entity: every Monster subclass resolves
        // swim/splash to entity.hostile.* unless re-overridden (Drowned swim).
        for ty in [
            T::Blaze, T::Creeper, T::Ghast, T::Giant, T::Phantom, T::Slime, T::Spider,
            T::Witch, T::Wither, T::Zombie,
        ] {
            let s = mob_sounds(ty).unwrap();
            assert_eq!(s.swim, Some("minecraft:entity.hostile.swim"), "{ty:?}");
            assert_eq!(s.splash, Some("minecraft:entity.hostile.splash"), "{ty:?}");
        }
        // Non-monster baseline: no class-chain override recorded.
        for ty in [T::Cow, T::Pig, T::Wolf, T::Mannequin] {
            let s = mob_sounds(ty).unwrap();
            assert_eq!(s.swim, None, "{ty:?}");
            assert_eq!(s.splash, None, "{ty:?}");
        }
        // Overrides.
        assert_eq!(mob_sounds(T::Dolphin).unwrap().splash, Some("minecraft:entity.dolphin.splash"));
        assert_eq!(mob_sounds(T::Axolotl).unwrap().splash, Some("minecraft:entity.axolotl.splash"));
        assert_eq!(mob_sounds(T::Cod).unwrap().swim, Some("minecraft:entity.fish.swim"));
        assert_eq!(mob_sounds(T::Turtle).unwrap().swim, Some("minecraft:entity.turtle.swim"));
    }
}
