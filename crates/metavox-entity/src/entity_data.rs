//! MC 1.21.11 entity shared-data / dimensions / pose foundation.
//!
//! This module mirrors, with exact behavioral parity:
//!
//! - `net/minecraft/world/entity/Pose.java` — the 18-value pose enum.
//! - `net/minecraft/world/entity/EntityDimensions.java` — the dimensions record
//!   (`width`, `height`, `eyeHeight`, `fixed`). Note: in 1.21.11 the record
//!   also carries `EntityAttachments`; attachment points are not part of this
//!   foundation file. There is **no** `scale` field and **no**
//!   `withScaleKeepingHeight` in this version — scaling is a method that
//!   returns a new record.
//! - `net/minecraft/world/entity/EntityType.java` — every static
//!   `.sized(w, h)`, `.eyeHeight(e)` and `.spawnDimensionsScale(s)`
//!   registration (157 entity types), keyed by registry id strings such as
//!   `"minecraft:player"`.
//! - `net/minecraft/world/entity/Entity.java` — the shared flags byte
//!   (`DATA_SHARED_FLAGS_ID`, `getSharedFlag` / `setSharedFlag`) and the base
//!   `SynchedEntityData` defined in `Entity.makeSynchedData`
//!   (lines 326–334 of Entity.java).
//! - `net/minecraft/world/entity/LivingEntity.java` — the living flags byte
//!   (`DATA_LIVING_ENTITY_FLAGS`, `LIVING_ENTITY_FLAG_*`) and the
//!   `defineSynchedData` additions (lines 320–328 of LivingEntity.java).
//!
//! ## MC-source facts that may surprise
//!
//! - `Pose` has **no** `getDimensions`; dimensions come from `EntityType`.
//! - Bit 2 (0x04) of the shared flags byte is unused in 1.21.11 (the old
//!   riding flag). `FLAG_SHIFT_KEY_DOWN` is bit 1, `FLAG_SPRINTING` is bit 3.
//! - `Entity.isCrouching()` checks `hasPose(Pose.CROUCHING)`, **not** the
//!   shift-key flag. The flag-based accessor is `isDiscrete()` /
//!   `isShiftKeyDown()`. Both are provided with MC semantics.
//! - In 1.21.11 `portalCooldown` is a plain `Entity` field
//!   (`private int portalCooldown;` → initial value `0`), *not* synched data.
//!   It is set to `getDimensionChangingDelay()` (300 for non-server-player
//!   entities) only after a dimension change. It is included here for
//!   completeness with the same default.
//! - `LivingEntity.defineSynchedData` in 1.21.11 syncs an effect *particle
//!   list* (`DATA_EFFECT_PARTICLES`, `List<ParticleOptions>`, default empty)
//!   — the old `DATA_EFFECT_COLOR_ID` int is gone. There is also no absorbed
//!   bee-sting count and no last-hurt-mob id in this version.
//! - Entities registered without `.eyeHeight(...)` get the default eye height
//!   `height * 0.85F` (`EntityDimensions.defaultEyeHeight`).
//! - Only `slime` and `magma_cube` use `.spawnDimensionsScale(4.0F)`; their
//!   spawn AABB is 4x the registered size (MC `EntityType.getSpawnAABB`).

use serde::{Deserialize, Serialize};

// =============================================================================
// Pose — net/minecraft/world/entity/Pose.java
// =============================================================================

/// Mirror of `net.minecraft.world.entity.Pose` (1.21.11).
///
/// 18 constants in MC declaration order. MC `id()` values equal the ordinal
/// (0..18). `Pose` carries no dimensions in MC — those live on `EntityType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Pose {
    #[serde(rename = "standing")]
    Standing,
    #[serde(rename = "fall_flying")]
    FallFlying,
    #[serde(rename = "sleeping")]
    Sleeping,
    #[serde(rename = "swimming")]
    Swimming,
    #[serde(rename = "spin_attack")]
    SpinAttack,
    #[serde(rename = "crouching")]
    Crouching,
    #[serde(rename = "long_jumping")]
    LongJumping,
    #[serde(rename = "dying")]
    Dying,
    #[serde(rename = "croaking")]
    Croaking,
    #[serde(rename = "using_tongue")]
    UsingTongue,
    #[serde(rename = "sitting")]
    Sitting,
    #[serde(rename = "roaring")]
    Roaring,
    #[serde(rename = "sniffing")]
    Sniffing,
    #[serde(rename = "emerging")]
    Emerging,
    #[serde(rename = "digging")]
    Digging,
    #[serde(rename = "sliding")]
    Sliding,
    #[serde(rename = "shooting")]
    Shooting,
    #[serde(rename = "inhaling")]
    Inhaling,
}

impl Pose {
    /// All poses in MC declaration order (`Pose.values()`).
    pub const ALL: [Pose; 18] = [
        Pose::Standing,
        Pose::FallFlying,
        Pose::Sleeping,
        Pose::Swimming,
        Pose::SpinAttack,
        Pose::Crouching,
        Pose::LongJumping,
        Pose::Dying,
        Pose::Croaking,
        Pose::UsingTongue,
        Pose::Sitting,
        Pose::Roaring,
        Pose::Sniffing,
        Pose::Emerging,
        Pose::Digging,
        Pose::Sliding,
        Pose::Shooting,
        Pose::Inhaling,
    ];

    /// MC `Pose.id()`. Equal to the ordinal in 1.21.11.
    pub const fn id(self) -> u8 {
        self as u8
    }

    /// MC `Pose.getSerializedName()`.
    pub const fn serial_name(self) -> &'static str {
        match self {
            Pose::Standing => "standing",
            Pose::FallFlying => "fall_flying",
            Pose::Sleeping => "sleeping",
            Pose::Swimming => "swimming",
            Pose::SpinAttack => "spin_attack",
            Pose::Crouching => "crouching",
            Pose::LongJumping => "long_jumping",
            Pose::Dying => "dying",
            Pose::Croaking => "croaking",
            Pose::UsingTongue => "using_tongue",
            Pose::Sitting => "sitting",
            Pose::Roaring => "roaring",
            Pose::Sniffing => "sniffing",
            Pose::Emerging => "emerging",
            Pose::Digging => "digging",
            Pose::Sliding => "sliding",
            Pose::Shooting => "shooting",
            Pose::Inhaling => "inhaling",
        }
    }

    /// Parse a `Pose` from its MC serialized name.
    pub fn from_serial_name(name: &str) -> Option<Pose> {
        Self::ALL.iter().copied().find(|p| p.serial_name() == name)
    }

    /// MC `Pose.BY_ID` lookup with `ByIdMap.OutOfBoundsStrategy.ZERO`:
    /// any out-of-range id maps to `Pose::Standing`.
    pub fn by_id(id: i32) -> Pose {
        Self::ALL
            .get(id as usize)
            .copied()
            .unwrap_or(Pose::Standing)
    }
}

// =============================================================================
// EntityDimensions — net/minecraft/world/entity/EntityDimensions.java
// =============================================================================

/// Mirror of the `EntityDimensions` record from 1.21.11.
///
/// MC record components: `(float width, float height, float eyeHeight,
/// EntityAttachments attachments, boolean fixed)`. Attachments are out of
/// scope for this foundation module.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EntityDimensions {
    pub width: f32,
    pub height: f32,
    pub eye_height: f32,
    pub fixed: bool,
}

impl EntityDimensions {
    /// MC `EntityDimensions.defaultEyeHeight`: `height * 0.85F`.
    pub const DEFAULT_EYE_HEIGHT_FACTOR: f32 = 0.85;

    /// MC private constructor `(float width, float height, boolean fixed)`:
    /// eye height defaults to `height * 0.85F`.
    #[inline]
    const fn new(width: f32, height: f32, fixed: bool) -> Self {
        Self {
            width,
            height,
            eye_height: height * Self::DEFAULT_EYE_HEIGHT_FACTOR,
            fixed,
        }
    }

    /// MC `EntityDimensions.scalable(float, float)` (`fixed = false`).
    #[inline]
    pub const fn scalable(width: f32, height: f32) -> Self {
        Self::new(width, height, false)
    }

    /// MC `EntityDimensions.fixed(float, float)` (`fixed = true`).
    #[inline]
    pub const fn fixed(width: f32, height: f32) -> Self {
        Self::new(width, height, true)
    }

    /// MC `EntityDimensions.withEyeHeight(float)`.
    #[inline]
    pub const fn with_eye_height(self, eye_height: f32) -> Self {
        Self { eye_height, ..self }
    }

    /// MC `EntityDimensions.scale(float)` → `scale(f, f)`.
    #[inline]
    pub fn scale(&self, scale: f32) -> Self {
        self.with_scale(scale, scale)
    }

    /// MC `EntityDimensions.scale(float, float)`.
    ///
    /// Fixed dimensions are never scaled; scaling by exactly (1, 1) returns
    /// an unchanged value. Width scales by the first factor, height and eye
    /// height by the second. A scaled result is always non-fixed.
    pub fn with_scale(&self, width_scale: f32, height_scale: f32) -> Self {
        if !self.fixed && (width_scale != 1.0 || height_scale != 1.0) {
            Self {
                width: self.width * width_scale,
                height: self.height * height_scale,
                eye_height: self.eye_height * height_scale,
                fixed: false,
            }
        } else {
            *self
        }
    }

    /// MC `EntityDimensions.makeBoundingBox(double, double, double)`.
    ///
    /// Returns the AABB as `(min, max)` corner pairs `[x, y, z]`. The box is
    /// centered on `x`/`z` with half the width, and extends upward from `y`
    /// by the full height.
    pub fn make_bounding_box(&self, pos: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        // MC computes the extents in f32 first (`float f = this.width / 2.0F`)
        // and widens to double only when constructing the AABB.
        let half = f64::from(self.width / 2.0);
        let height = f64::from(self.height);
        (
            [pos[0] - half, pos[1], pos[2] - half],
            [pos[0] + half, pos[1] + height, pos[2] + half],
        )
    }

    /// True when `eye_height` is the MC default `height * 0.85F`
    /// (i.e. the type was registered without `.eyeHeight(...)`).
    pub fn has_default_eye_height(&self) -> bool {
        (self.eye_height - self.height * Self::DEFAULT_EYE_HEIGHT_FACTOR).abs() < 1e-6
    }
}

// =============================================================================
// EntityTypeDimensions — the EntityType.java registration table
// =============================================================================

/// Per-entity-type dimension registration from `EntityType.java`:
/// the `.sized(...).eyeHeight(...)` dimensions plus `spawnDimensionsScale`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EntityTypeDimensions {
    pub dimensions: EntityDimensions,
    /// MC `EntityType.Builder.spawnDimensionsScale` (default `1.0F`); used by
    /// `EntityType.getSpawnAABB`. Only slime and magma_cube register `4.0F`.
    pub spawn_dimensions_scale: f32,
}

impl EntityTypeDimensions {
    const fn sized(width: f32, height: f32) -> Self {
        Self {
            dimensions: EntityDimensions::scalable(width, height),
            spawn_dimensions_scale: 1.0,
        }
    }

    const fn sized_eye(width: f32, height: f32, eye_height: f32) -> Self {
        Self {
            dimensions: EntityDimensions::scalable(width, height).with_eye_height(eye_height),
            spawn_dimensions_scale: 1.0,
        }
    }

    const fn sized_eye_spawn_scale(
        width: f32,
        height: f32,
        eye_height: f32,
        spawn_dimensions_scale: f32,
    ) -> Self {
        Self {
            dimensions: EntityDimensions::scalable(width, height).with_eye_height(eye_height),
            spawn_dimensions_scale,
        }
    }

    /// MC `EntityType.getSpawnAABB(double, double, double)`:
    /// `spawnDimensionsScale * width / 2` half-extent and
    /// `spawnDimensionsScale * height` height.
    pub fn make_spawn_bounding_box(&self, pos: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        // MC getSpawnAABB computes everything in f32 before widening.
        let half = f64::from(self.spawn_dimensions_scale * self.dimensions.width / 2.0);
        let height = f64::from(self.spawn_dimensions_scale * self.dimensions.height);
        (
            [pos[0] - half, pos[1], pos[2] - half],
            [pos[0] + half, pos[1] + height, pos[2] + half],
        )
    }
}

/// Full per-entity-type dimensions table transcribed from the static
/// registrations in `EntityType.java` (1.21.11), in declaration order.
///
/// Keys are the unprefixed MC registry paths (e.g. `"player"` for
/// `"minecraft:player"`). Entries without an explicit eye height carry the
/// MC default `height * 0.85F`.
pub const ENTITY_TYPE_DIMENSIONS: &[(&str, EntityTypeDimensions)] = &[
    (
        "acacia_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    (
        "acacia_chest_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    ("allay", EntityTypeDimensions::sized_eye(0.35, 0.6, 0.36)),
    ("area_effect_cloud", EntityTypeDimensions::sized(6.0, 0.5)),
    (
        "armadillo",
        EntityTypeDimensions::sized_eye(0.7, 0.65, 0.26),
    ),
    (
        "armor_stand",
        EntityTypeDimensions::sized_eye(0.5, 1.975, 1.7775),
    ),
    ("arrow", EntityTypeDimensions::sized_eye(0.5, 0.5, 0.13)),
    (
        "axolotl",
        EntityTypeDimensions::sized_eye(0.75, 0.42, 0.2751),
    ),
    (
        "bamboo_chest_raft",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    (
        "bamboo_raft",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    ("bat", EntityTypeDimensions::sized_eye(0.5, 0.9, 0.45)),
    ("bee", EntityTypeDimensions::sized_eye(0.7, 0.6, 0.3)),
    (
        "birch_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    (
        "birch_chest_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    ("blaze", EntityTypeDimensions::sized(0.6, 1.8)),
    ("block_display", EntityTypeDimensions::sized(0.0, 0.0)),
    ("bogged", EntityTypeDimensions::sized_eye(0.6, 1.99, 1.74)),
    ("breeze", EntityTypeDimensions::sized_eye(0.6, 1.77, 1.3452)),
    (
        "breeze_wind_charge",
        EntityTypeDimensions::sized_eye(0.3125, 0.3125, 0.0),
    ),
    ("camel", EntityTypeDimensions::sized_eye(1.7, 2.375, 2.275)),
    (
        "camel_husk",
        EntityTypeDimensions::sized_eye(1.7, 2.375, 2.275),
    ),
    ("cat", EntityTypeDimensions::sized_eye(0.6, 0.7, 0.35)),
    (
        "cave_spider",
        EntityTypeDimensions::sized_eye(0.7, 0.5, 0.45),
    ),
    (
        "cherry_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    (
        "cherry_chest_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    ("chest_minecart", EntityTypeDimensions::sized(0.98, 0.7)),
    ("chicken", EntityTypeDimensions::sized_eye(0.4, 0.7, 0.644)),
    ("cod", EntityTypeDimensions::sized_eye(0.5, 0.3, 0.195)),
    (
        "copper_golem",
        EntityTypeDimensions::sized_eye(0.49, 0.98, 0.8125),
    ),
    (
        "command_block_minecart",
        EntityTypeDimensions::sized(0.98, 0.7),
    ),
    ("cow", EntityTypeDimensions::sized_eye(0.9, 1.4, 1.3)),
    ("creaking", EntityTypeDimensions::sized_eye(0.9, 2.7, 2.3)),
    ("creeper", EntityTypeDimensions::sized(0.6, 1.7)),
    (
        "dark_oak_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    (
        "dark_oak_chest_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    ("dolphin", EntityTypeDimensions::sized_eye(0.9, 0.6, 0.3)),
    (
        "donkey",
        EntityTypeDimensions::sized_eye(1.3964844, 1.5, 1.425),
    ),
    ("dragon_fireball", EntityTypeDimensions::sized(1.0, 1.0)),
    ("drowned", EntityTypeDimensions::sized_eye(0.6, 1.95, 1.74)),
    ("egg", EntityTypeDimensions::sized(0.25, 0.25)),
    (
        "elder_guardian",
        EntityTypeDimensions::sized_eye(1.9975, 1.9975, 0.99875),
    ),
    ("enderman", EntityTypeDimensions::sized_eye(0.6, 2.9, 2.55)),
    ("endermite", EntityTypeDimensions::sized_eye(0.4, 0.3, 0.13)),
    ("ender_dragon", EntityTypeDimensions::sized(16.0, 8.0)),
    ("ender_pearl", EntityTypeDimensions::sized(0.25, 0.25)),
    ("end_crystal", EntityTypeDimensions::sized(2.0, 2.0)),
    ("evoker", EntityTypeDimensions::sized(0.6, 1.95)),
    ("evoker_fangs", EntityTypeDimensions::sized(0.5, 0.8)),
    ("experience_bottle", EntityTypeDimensions::sized(0.25, 0.25)),
    ("experience_orb", EntityTypeDimensions::sized(0.5, 0.5)),
    ("eye_of_ender", EntityTypeDimensions::sized(0.25, 0.25)),
    ("falling_block", EntityTypeDimensions::sized(0.98, 0.98)),
    ("fireball", EntityTypeDimensions::sized(1.0, 1.0)),
    ("firework_rocket", EntityTypeDimensions::sized(0.25, 0.25)),
    ("fox", EntityTypeDimensions::sized_eye(0.6, 0.7, 0.4)),
    ("frog", EntityTypeDimensions::sized(0.5, 0.5)),
    ("furnace_minecart", EntityTypeDimensions::sized(0.98, 0.7)),
    ("ghast", EntityTypeDimensions::sized_eye(4.0, 4.0, 2.6)),
    (
        "happy_ghast",
        EntityTypeDimensions::sized_eye(4.0, 4.0, 2.6),
    ),
    ("giant", EntityTypeDimensions::sized_eye(3.6, 12.0, 10.44)),
    (
        "glow_item_frame",
        EntityTypeDimensions::sized_eye(0.5, 0.5, 0.0),
    ),
    ("glow_squid", EntityTypeDimensions::sized_eye(0.8, 0.8, 0.4)),
    ("goat", EntityTypeDimensions::sized(0.9, 1.3)),
    (
        "guardian",
        EntityTypeDimensions::sized_eye(0.85, 0.85, 0.425),
    ),
    ("hoglin", EntityTypeDimensions::sized(1.3964844, 1.4)),
    ("hopper_minecart", EntityTypeDimensions::sized(0.98, 0.7)),
    (
        "horse",
        EntityTypeDimensions::sized_eye(1.3964844, 1.6, 1.52),
    ),
    ("husk", EntityTypeDimensions::sized_eye(0.6, 1.95, 1.74)),
    ("illusioner", EntityTypeDimensions::sized(0.6, 1.95)),
    ("interaction", EntityTypeDimensions::sized(0.0, 0.0)),
    ("iron_golem", EntityTypeDimensions::sized(1.4, 2.7)),
    ("item", EntityTypeDimensions::sized_eye(0.25, 0.25, 0.2125)),
    ("item_display", EntityTypeDimensions::sized(0.0, 0.0)),
    ("item_frame", EntityTypeDimensions::sized_eye(0.5, 0.5, 0.0)),
    (
        "jungle_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    (
        "jungle_chest_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    (
        "leash_knot",
        EntityTypeDimensions::sized_eye(0.375, 0.5, 0.0625),
    ),
    ("lightning_bolt", EntityTypeDimensions::sized(0.0, 0.0)),
    ("llama", EntityTypeDimensions::sized_eye(0.9, 1.87, 1.7765)),
    ("llama_spit", EntityTypeDimensions::sized(0.25, 0.25)),
    (
        "magma_cube",
        EntityTypeDimensions::sized_eye_spawn_scale(0.52, 0.52, 0.325, 4.0),
    ),
    (
        "mangrove_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    (
        "mangrove_chest_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    ("mannequin", EntityTypeDimensions::sized_eye(0.6, 1.8, 1.62)),
    ("marker", EntityTypeDimensions::sized(0.0, 0.0)),
    ("minecart", EntityTypeDimensions::sized(0.98, 0.7)),
    ("mooshroom", EntityTypeDimensions::sized_eye(0.9, 1.4, 1.3)),
    (
        "mule",
        EntityTypeDimensions::sized_eye(1.3964844, 1.6, 1.52),
    ),
    (
        "nautilus",
        EntityTypeDimensions::sized_eye(0.875, 0.95, 0.2751),
    ),
    (
        "oak_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    (
        "oak_chest_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    ("ocelot", EntityTypeDimensions::sized(0.6, 0.7)),
    (
        "ominous_item_spawner",
        EntityTypeDimensions::sized(0.25, 0.25),
    ),
    ("painting", EntityTypeDimensions::sized(0.5, 0.5)),
    (
        "pale_oak_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    (
        "pale_oak_chest_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    ("panda", EntityTypeDimensions::sized(1.3, 1.25)),
    ("parched", EntityTypeDimensions::sized_eye(0.6, 1.99, 1.74)),
    ("parrot", EntityTypeDimensions::sized_eye(0.5, 0.9, 0.54)),
    ("phantom", EntityTypeDimensions::sized_eye(0.9, 0.5, 0.175)),
    ("pig", EntityTypeDimensions::sized(0.9, 0.9)),
    ("piglin", EntityTypeDimensions::sized_eye(0.6, 1.95, 1.79)),
    (
        "piglin_brute",
        EntityTypeDimensions::sized_eye(0.6, 1.95, 1.79),
    ),
    ("pillager", EntityTypeDimensions::sized(0.6, 1.95)),
    ("polar_bear", EntityTypeDimensions::sized(1.4, 1.4)),
    ("splash_potion", EntityTypeDimensions::sized(0.25, 0.25)),
    ("lingering_potion", EntityTypeDimensions::sized(0.25, 0.25)),
    (
        "pufferfish",
        EntityTypeDimensions::sized_eye(0.7, 0.7, 0.455),
    ),
    ("rabbit", EntityTypeDimensions::sized(0.4, 0.5)),
    ("ravager", EntityTypeDimensions::sized(1.95, 2.2)),
    ("salmon", EntityTypeDimensions::sized_eye(0.7, 0.4, 0.26)),
    ("sheep", EntityTypeDimensions::sized_eye(0.9, 1.3, 1.235)),
    ("shulker", EntityTypeDimensions::sized_eye(1.0, 1.0, 0.5)),
    (
        "shulker_bullet",
        EntityTypeDimensions::sized(0.3125, 0.3125),
    ),
    (
        "silverfish",
        EntityTypeDimensions::sized_eye(0.4, 0.3, 0.13),
    ),
    ("skeleton", EntityTypeDimensions::sized_eye(0.6, 1.99, 1.74)),
    (
        "skeleton_horse",
        EntityTypeDimensions::sized_eye(1.3964844, 1.6, 1.52),
    ),
    (
        "slime",
        EntityTypeDimensions::sized_eye_spawn_scale(0.52, 0.52, 0.325, 4.0),
    ),
    (
        "small_fireball",
        EntityTypeDimensions::sized(0.3125, 0.3125),
    ),
    ("sniffer", EntityTypeDimensions::sized_eye(1.9, 1.75, 1.05)),
    ("snowball", EntityTypeDimensions::sized(0.25, 0.25)),
    ("snow_golem", EntityTypeDimensions::sized_eye(0.7, 1.9, 1.7)),
    ("spawner_minecart", EntityTypeDimensions::sized(0.98, 0.7)),
    (
        "spectral_arrow",
        EntityTypeDimensions::sized_eye(0.5, 0.5, 0.13),
    ),
    ("spider", EntityTypeDimensions::sized_eye(1.4, 0.9, 0.65)),
    (
        "spruce_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    (
        "spruce_chest_boat",
        EntityTypeDimensions::sized_eye(1.375, 0.5625, 0.5625),
    ),
    ("squid", EntityTypeDimensions::sized_eye(0.8, 0.8, 0.4)),
    ("stray", EntityTypeDimensions::sized_eye(0.6, 1.99, 1.74)),
    ("strider", EntityTypeDimensions::sized(0.9, 1.7)),
    (
        "tadpole",
        EntityTypeDimensions::sized_eye(0.4, 0.3, 0.19500001),
    ),
    ("text_display", EntityTypeDimensions::sized(0.0, 0.0)),
    ("tnt", EntityTypeDimensions::sized_eye(0.98, 0.98, 0.15)),
    ("tnt_minecart", EntityTypeDimensions::sized(0.98, 0.7)),
    (
        "trader_llama",
        EntityTypeDimensions::sized_eye(0.9, 1.87, 1.7765),
    ),
    ("trident", EntityTypeDimensions::sized_eye(0.5, 0.5, 0.13)),
    (
        "tropical_fish",
        EntityTypeDimensions::sized_eye(0.5, 0.4, 0.26),
    ),
    ("turtle", EntityTypeDimensions::sized(1.2, 0.4)),
    ("vex", EntityTypeDimensions::sized_eye(0.4, 0.8, 0.51875)),
    ("villager", EntityTypeDimensions::sized_eye(0.6, 1.95, 1.62)),
    ("vindicator", EntityTypeDimensions::sized(0.6, 1.95)),
    (
        "wandering_trader",
        EntityTypeDimensions::sized_eye(0.6, 1.95, 1.62),
    ),
    ("warden", EntityTypeDimensions::sized(0.9, 2.9)),
    (
        "wind_charge",
        EntityTypeDimensions::sized_eye(0.3125, 0.3125, 0.0),
    ),
    ("witch", EntityTypeDimensions::sized_eye(0.6, 1.95, 1.62)),
    ("wither", EntityTypeDimensions::sized(0.9, 3.5)),
    (
        "wither_skeleton",
        EntityTypeDimensions::sized_eye(0.7, 2.4, 2.1),
    ),
    ("wither_skull", EntityTypeDimensions::sized(0.3125, 0.3125)),
    ("wolf", EntityTypeDimensions::sized_eye(0.6, 0.85, 0.68)),
    ("zoglin", EntityTypeDimensions::sized(1.3964844, 1.4)),
    ("zombie", EntityTypeDimensions::sized_eye(0.6, 1.95, 1.74)),
    (
        "zombie_horse",
        EntityTypeDimensions::sized_eye(1.3964844, 1.6, 1.52),
    ),
    (
        "zombie_nautilus",
        EntityTypeDimensions::sized_eye(0.875, 0.95, 0.2751),
    ),
    (
        "zombie_villager",
        EntityTypeDimensions::sized_eye(0.6, 1.95, 1.74),
    ),
    (
        "zombified_piglin",
        EntityTypeDimensions::sized_eye(0.6, 1.95, 1.79),
    ),
    ("player", EntityTypeDimensions::sized_eye(0.6, 1.8, 1.62)),
    ("fishing_bobber", EntityTypeDimensions::sized(0.25, 0.25)),
];

/// MC `EntityType.Builder` default dimensions: `scalable(0.6F, 1.8F)`.
pub const DEFAULT_ENTITY_DIMENSIONS: EntityDimensions = EntityDimensions::scalable(0.6, 1.8);

/// Look up the full registration entry for an entity type. Accepts both bare
/// MC registry paths (`"player"`) and namespaced ids (`"minecraft:player"`).
pub fn entity_type_dimensions_for(type_id: &str) -> Option<&'static EntityTypeDimensions> {
    let path = type_id.strip_prefix("minecraft:").unwrap_or(type_id);
    ENTITY_TYPE_DIMENSIONS
        .iter()
        .find(|(name, _)| *name == path)
        .map(|(_, entry)| entry)
}

/// MC `EntityType.getDimensions()` for a registry id.
/// Accepts `"player"` or `"minecraft:player"`; `None` for unknown types.
pub fn dimensions_for(type_id: &str) -> Option<EntityDimensions> {
    entity_type_dimensions_for(type_id).map(|entry| entry.dimensions)
}

/// MC `EntityType.getSpawnAABB(x, y, z)` for a registry id.
pub fn spawn_bounding_box_for(type_id: &str, pos: [f64; 3]) -> Option<([f64; 3], [f64; 3])> {
    entity_type_dimensions_for(type_id).map(|entry| entry.make_spawn_bounding_box(pos))
}

// =============================================================================
// EntityFlags — Entity.java DATA_SHARED_FLAGS_ID byte
// =============================================================================

/// The shared entity flags byte (`Entity.DATA_SHARED_FLAGS_ID`), with
/// `Entity.getSharedFlag` / `Entity.setSharedFlag` bit semantics.
///
/// MC bit indices (`Entity.java` lines 248–254). Bit 2 (0x04) is unused in
/// 1.21.11 — it was the old riding flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EntityFlags(pub u8);

impl EntityFlags {
    // Bit indices, exactly as named in Entity.java.
    /// Entity.java `FLAG_ONFIRE`.
    pub const FLAG_ON_FIRE: u32 = 0;
    /// Entity.java `FLAG_SHIFT_KEY_DOWN` (bit 1; MC calls this "crouching"
    /// key state — note `Entity.isCrouching()` itself checks the pose).
    pub const FLAG_SHIFT_KEY_DOWN: u32 = 1;
    /// Entity.java `FLAG_SPRINTING` (bit 3; bit 2 is unused).
    pub const FLAG_SPRINTING: u32 = 3;
    /// Entity.java `FLAG_SWIMMING`.
    pub const FLAG_SWIMMING: u32 = 4;
    /// Entity.java `FLAG_INVISIBLE`.
    pub const FLAG_INVISIBLE: u32 = 5;
    /// Entity.java `FLAG_GLOWING`.
    pub const FLAG_GLOWING: u32 = 6;
    /// Entity.java `FLAG_FALL_FLYING`.
    pub const FLAG_FALL_FLYING: u32 = 7;

    // Bit masks.
    pub const ON_FIRE_MASK: u8 = 0x01;
    pub const SHIFT_KEY_DOWN_MASK: u8 = 0x02;
    pub const SPRINTING_MASK: u8 = 0x08;
    pub const SWIMMING_MASK: u8 = 0x10;
    pub const INVISIBLE_MASK: u8 = 0x20;
    pub const GLOWING_MASK: u8 = 0x40;
    pub const FALL_FLYING_MASK: u8 = 0x80;

    /// MC `Entity.getSharedFlag(int)`: `(byte & (1 << i)) != 0`.
    #[inline]
    pub fn get_shared_flag(&self, bit: u32) -> bool {
        (self.0 & (1u8 << bit)) != 0
    }

    /// MC `Entity.setSharedFlag(int, boolean)`: set or clear a single bit,
    /// leaving all others untouched.
    #[inline]
    pub fn set_shared_flag(&mut self, bit: u32, value: bool) {
        if value {
            self.0 |= 1u8 << bit;
        } else {
            self.0 &= !(1u8 << bit);
        }
    }

    /// MC `Entity.isOnFire()`.
    #[inline]
    pub fn is_on_fire(&self) -> bool {
        self.get_shared_flag(Self::FLAG_ON_FIRE)
    }

    /// Set bit 0 directly. MC's `setSharedFlagOnFire` additionally ORs with
    /// the non-synched `hasVisualFire` entity state; pass that in explicitly.
    #[inline]
    pub fn set_shared_flag_on_fire(&mut self, on_fire: bool, has_visual_fire: bool) {
        self.set_shared_flag(Self::FLAG_ON_FIRE, on_fire || has_visual_fire);
    }

    /// MC `Entity.isShiftKeyDown()` / `isDiscrete()` (flag-based).
    #[inline]
    pub fn is_shift_key_down(&self) -> bool {
        self.get_shared_flag(Self::FLAG_SHIFT_KEY_DOWN)
    }

    /// MC alias `Entity.isDiscrete()` — identical to `isShiftKeyDown`.
    #[inline]
    pub fn is_discrete(&self) -> bool {
        self.is_shift_key_down()
    }

    #[inline]
    pub fn set_shift_key_down(&mut self, value: bool) {
        self.set_shared_flag(Self::FLAG_SHIFT_KEY_DOWN, value);
    }

    /// MC `Entity.isSprinting()`.
    #[inline]
    pub fn is_sprinting(&self) -> bool {
        self.get_shared_flag(Self::FLAG_SPRINTING)
    }

    /// MC `Entity.setSprinting(boolean)`.
    #[inline]
    pub fn set_sprinting(&mut self, value: bool) {
        self.set_shared_flag(Self::FLAG_SPRINTING, value);
    }

    /// MC `Entity.isSwimming()`.
    #[inline]
    pub fn is_swimming(&self) -> bool {
        self.get_shared_flag(Self::FLAG_SWIMMING)
    }

    /// MC `Entity.setSwimming(boolean)`.
    #[inline]
    pub fn set_swimming(&mut self, value: bool) {
        self.set_shared_flag(Self::FLAG_SWIMMING, value);
    }

    /// MC `Entity.isInvisible()`.
    #[inline]
    pub fn is_invisible(&self) -> bool {
        self.get_shared_flag(Self::FLAG_INVISIBLE)
    }

    #[inline]
    pub fn set_invisible(&mut self, value: bool) {
        self.set_shared_flag(Self::FLAG_INVISIBLE, value);
    }

    /// MC glowing flag (`Entity.setGlowingTag` writes bit 6).
    #[inline]
    pub fn is_glowing(&self) -> bool {
        self.get_shared_flag(Self::FLAG_GLOWING)
    }

    #[inline]
    pub fn set_glowing(&mut self, value: bool) {
        self.set_shared_flag(Self::FLAG_GLOWING, value);
    }

    /// MC `LivingEntity.isFallFlying()` (`getSharedFlag(FLAG_FALL_FLYING)`).
    #[inline]
    pub fn is_fall_flying(&self) -> bool {
        self.get_shared_flag(Self::FLAG_FALL_FLYING)
    }

    #[inline]
    pub fn set_fall_flying(&mut self, value: bool) {
        self.set_shared_flag(Self::FLAG_FALL_FLYING, value);
    }
}

// =============================================================================
// LivingEntityFlags — LivingEntity.java DATA_LIVING_ENTITY_FLAGS byte
// =============================================================================

/// The living-entity flags byte (`LivingEntity.DATA_LIVING_ENTITY_FLAGS`).
///
/// MC constants (LivingEntity.java lines 181–183) are *masks*, not bit
/// indices. There is no baby flag here — baby state is a separate synched
/// boolean on `AgeableMob` (`DATA_BABY_ID`) in 1.21.11.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LivingEntityFlags(pub u8);

impl LivingEntityFlags {
    /// `LIVING_ENTITY_FLAG_IS_USING`.
    pub const FLAG_IS_USING: u8 = 1;
    /// `LIVING_ENTITY_FLAG_OFF_HAND`.
    pub const FLAG_OFF_HAND: u8 = 2;
    /// `LIVING_ENTITY_FLAG_SPIN_ATTACK`.
    pub const FLAG_SPIN_ATTACK: u8 = 4;

    /// MC `LivingEntity.isUsingItem()`: `(byte & 1) > 0`.
    #[inline]
    pub fn is_using_item(&self) -> bool {
        (self.0 & Self::FLAG_IS_USING) > 0
    }

    #[inline]
    pub fn set_using_item(&mut self, value: bool) {
        if value {
            self.0 |= Self::FLAG_IS_USING;
        } else {
            self.0 &= !Self::FLAG_IS_USING;
        }
    }

    /// MC off-hand component of `LivingEntity.getUsedItemHand()`:
    /// `(byte & 2) > 0` ⇒ off hand, else main hand.
    #[inline]
    pub fn is_used_item_off_hand(&self) -> bool {
        (self.0 & Self::FLAG_OFF_HAND) > 0
    }

    #[inline]
    pub fn set_used_item_off_hand(&mut self, value: bool) {
        if value {
            self.0 |= Self::FLAG_OFF_HAND;
        } else {
            self.0 &= !Self::FLAG_OFF_HAND;
        }
    }

    /// MC `LivingEntity.isAutoSpinAttack()`: `(byte & 4) != 0`.
    #[inline]
    pub fn is_auto_spin_attack(&self) -> bool {
        (self.0 & Self::FLAG_SPIN_ATTACK) != 0
    }

    #[inline]
    pub fn set_auto_spin_attack(&mut self, value: bool) {
        if value {
            self.0 |= Self::FLAG_SPIN_ATTACK;
        } else {
            self.0 &= !Self::FLAG_SPIN_ATTACK;
        }
    }
}

// =============================================================================
// SharedData — Entity + LivingEntity synched data defaults
// =============================================================================

/// MC `Entity.getMaxAirSupply()` — constant 300.
pub const MAX_AIR_SUPPLY: i32 = 300;

/// MC `Entity.getDimensionChangingDelay()` for non-server-player entities:
/// the portal cooldown applied after a dimension change.
pub const PORTAL_COOLDOWN_AFTER_TELEPORT: i32 = 300;

/// The base synched-data set defined by `Entity.makeSynchedData`
/// (Entity.java) plus `LivingEntity.defineSynchedData` (LivingEntity.java),
/// with exact MC default values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedData {
    // ---- Entity.java synched data (makeSynchedData) ----
    /// `DATA_SHARED_FLAGS_ID` — default `(byte) 0`.
    pub flags: EntityFlags,
    /// `DATA_AIR_SUPPLY_ID` — default `getMaxAirSupply()` = 300.
    pub air_supply: i32,
    /// `DATA_CUSTOM_NAME` — default `Optional.empty()`.
    pub custom_name: Option<String>,
    /// `DATA_CUSTOM_NAME_VISIBLE` — default `false`.
    pub custom_name_visible: bool,
    /// `DATA_SILENT` — default `false`.
    pub silent: bool,
    /// `DATA_NO_GRAVITY` — default `false`.
    pub no_gravity: bool,
    /// `DATA_POSE` — default `Pose.STANDING`.
    pub pose: Pose,
    /// `DATA_TICKS_FROZEN` — default `0`.
    pub ticks_frozen: i32,
    /// Plain `Entity` field `portalCooldown` (not synched in 1.21.11) —
    /// default `0`; MC sets it to `PORTAL_COOLDOWN_AFTER_TELEPORT` after a
    /// dimension change.
    pub portal_cooldown: i32,

    // ---- LivingEntity.java synched data (defineSynchedData) ----
    /// `DATA_LIVING_ENTITY_FLAGS` — default `(byte) 0`.
    pub living_flags: LivingEntityFlags,
    /// `DATA_HEALTH_ID` — default `1.0F`.
    pub health: f32,
    /// `DATA_EFFECT_PARTICLES` — default `List.of()` (particle ids; replaces
    /// the pre-1.21.9 effect-color int).
    pub effect_particles: Vec<String>,
    /// `DATA_EFFECT_AMBIENCE_ID` — default `false`.
    pub effect_ambience: bool,
    /// `DATA_ARROW_COUNT_ID` — default `0`.
    pub arrow_count: i32,
    /// `DATA_STINGER_COUNT_ID` — default `0`.
    pub stinger_count: i32,
    /// `SLEEPING_POS_ID` — default `Optional.empty()`.
    pub sleeping_pos: Option<[i32; 3]>,
}

impl SharedData {
    /// All synched data at their exact MC `define` defaults.
    pub fn new_default() -> Self {
        Self {
            flags: EntityFlags(0),
            air_supply: MAX_AIR_SUPPLY,
            custom_name: None,
            custom_name_visible: false,
            silent: false,
            no_gravity: false,
            pose: Pose::Standing,
            ticks_frozen: 0,
            portal_cooldown: 0,
            living_flags: LivingEntityFlags(0),
            health: 1.0,
            effect_particles: Vec::new(),
            effect_ambience: false,
            arrow_count: 0,
            stinger_count: 0,
            sleeping_pos: None,
        }
    }

    // ---- Entity flag accessors (delegate to EntityFlags with MC names) ----

    /// MC `Entity.isOnFire()`.
    #[inline]
    pub fn is_on_fire(&self) -> bool {
        self.flags.is_on_fire()
    }

    /// MC `Entity.setSharedFlagOnFire(boolean)` semantics: the bit is set to
    /// `flag || hasVisualFire` (visual fire is non-synched entity state).
    #[inline]
    pub fn set_shared_flag_on_fire(&mut self, on_fire: bool, has_visual_fire: bool) {
        self.flags.set_shared_flag_on_fire(on_fire, has_visual_fire);
    }

    /// MC `Entity.isShiftKeyDown()` (bit 1 of the shared flags).
    #[inline]
    pub fn is_shift_key_down(&self) -> bool {
        self.flags.is_shift_key_down()
    }

    /// MC `Entity.isDiscrete()` — identical to `isShiftKeyDown` in MC.
    #[inline]
    pub fn is_discrete(&self) -> bool {
        self.flags.is_discrete()
    }

    #[inline]
    pub fn set_shift_key_down(&mut self, value: bool) {
        self.flags.set_shift_key_down(value);
    }

    /// MC `Entity.isCrouching()` — **pose-based** in MC
    /// (`hasPose(Pose.CROUCHING)`), not the shift-key flag.
    #[inline]
    pub fn is_crouching(&self) -> bool {
        self.has_pose(Pose::Crouching)
    }

    /// MC `Entity.isSprinting()`.
    #[inline]
    pub fn is_sprinting(&self) -> bool {
        self.flags.is_sprinting()
    }

    /// MC `Entity.setSprinting(boolean)`.
    #[inline]
    pub fn set_sprinting(&mut self, value: bool) {
        self.flags.set_sprinting(value);
    }

    /// MC `Entity.isSwimming()`.
    #[inline]
    pub fn is_swimming(&self) -> bool {
        self.flags.is_swimming()
    }

    /// MC `Entity.setSwimming(boolean)`.
    #[inline]
    pub fn set_swimming(&mut self, value: bool) {
        self.flags.set_swimming(value);
    }

    /// MC `Entity.isVisuallySwimming()` — pose-based.
    #[inline]
    pub fn is_visually_swimming(&self) -> bool {
        self.has_pose(Pose::Swimming)
    }

    /// MC `Entity.isInvisible()`.
    #[inline]
    pub fn is_invisible(&self) -> bool {
        self.flags.is_invisible()
    }

    #[inline]
    pub fn set_invisible(&mut self, value: bool) {
        self.flags.set_invisible(value);
    }

    /// MC glowing shared flag.
    #[inline]
    pub fn is_glowing(&self) -> bool {
        self.flags.is_glowing()
    }

    #[inline]
    pub fn set_glowing(&mut self, value: bool) {
        self.flags.set_glowing(value);
    }

    /// MC `LivingEntity.isFallFlying()` (shared flag bit 7).
    #[inline]
    pub fn is_fall_flying(&self) -> bool {
        self.flags.is_fall_flying()
    }

    #[inline]
    pub fn set_fall_flying(&mut self, value: bool) {
        self.flags.set_fall_flying(value);
    }

    // ---- Entity synched-data accessors ----

    /// MC `Entity.getPose()`.
    #[inline]
    pub fn get_pose(&self) -> Pose {
        self.pose
    }

    /// MC `Entity.setPose(Pose)`.
    #[inline]
    pub fn set_pose(&mut self, pose: Pose) {
        self.pose = pose;
    }

    /// MC `Entity.hasPose(Pose)`.
    #[inline]
    pub fn has_pose(&self, pose: Pose) -> bool {
        self.pose == pose
    }

    /// MC `Entity.getAirSupply()`.
    #[inline]
    pub fn get_air_supply(&self) -> i32 {
        self.air_supply
    }

    /// MC `Entity.setAirSupply(int)` — no clamping in MC.
    #[inline]
    pub fn set_air_supply(&mut self, air_supply: i32) {
        self.air_supply = air_supply;
    }

    /// MC `Entity.getMaxAirSupply()` — constant 300.
    #[inline]
    pub fn get_max_air_supply(&self) -> i32 {
        MAX_AIR_SUPPLY
    }

    /// MC `Entity.getTicksFrozen()`.
    #[inline]
    pub fn get_ticks_frozen(&self) -> i32 {
        self.ticks_frozen
    }

    /// MC `Entity.setTicksFrozen(int)`.
    #[inline]
    pub fn set_ticks_frozen(&mut self, ticks: i32) {
        self.ticks_frozen = ticks;
    }

    /// MC `Entity.getPortalCooldown()` — returns the plain field.
    #[inline]
    pub fn get_portal_cooldown(&self) -> i32 {
        self.portal_cooldown
    }

    /// MC `Entity.setPortalCooldown(int)`.
    #[inline]
    pub fn set_portal_cooldown(&mut self, cooldown: i32) {
        self.portal_cooldown = cooldown;
    }

    /// MC `Entity.getCustomName()`.
    #[inline]
    pub fn get_custom_name(&self) -> Option<&str> {
        self.custom_name.as_deref()
    }

    /// MC `Entity.setCustomName(Component)` (None = null).
    #[inline]
    pub fn set_custom_name(&mut self, name: Option<String>) {
        self.custom_name = name;
    }

    /// MC `Entity.hasCustomName()`.
    #[inline]
    pub fn has_custom_name(&self) -> bool {
        self.custom_name.is_some()
    }

    /// MC `Entity.isCustomNameVisible()`.
    #[inline]
    pub fn is_custom_name_visible(&self) -> bool {
        self.custom_name_visible
    }

    /// MC `Entity.setCustomNameVisible(boolean)`.
    #[inline]
    pub fn set_custom_name_visible(&mut self, visible: bool) {
        self.custom_name_visible = visible;
    }

    /// MC `Entity.isSilent()`.
    #[inline]
    pub fn is_silent(&self) -> bool {
        self.silent
    }

    /// MC `Entity.setSilent(boolean)`.
    #[inline]
    pub fn set_silent(&mut self, silent: bool) {
        self.silent = silent;
    }

    /// MC `Entity.isNoGravity()`.
    #[inline]
    pub fn is_no_gravity(&self) -> bool {
        self.no_gravity
    }

    /// MC `Entity.setNoGravity(boolean)`.
    #[inline]
    pub fn set_no_gravity(&mut self, no_gravity: bool) {
        self.no_gravity = no_gravity;
    }

    // ---- LivingEntity synched-data accessors ----

    /// MC `LivingEntity.isUsingItem()` (living flag mask 1).
    #[inline]
    pub fn is_using_item(&self) -> bool {
        self.living_flags.is_using_item()
    }

    /// MC `LivingEntity.isAutoSpinAttack()` (living flag mask 4).
    #[inline]
    pub fn is_auto_spin_attack(&self) -> bool {
        self.living_flags.is_auto_spin_attack()
    }

    /// MC `LivingEntity.getHealth()`.
    #[inline]
    pub fn get_health(&self) -> f32 {
        self.health
    }

    /// MC `LivingEntity.setHealth(float)` — MC clamps to
    /// `[0, getMaxHealth()]`; without attribute context this stores the raw
    /// value (callers holding max-health should clamp themselves).
    #[inline]
    pub fn set_health(&mut self, health: f32) {
        self.health = health;
    }

    /// MC `LivingEntity.getArrowCount()`.
    #[inline]
    pub fn get_arrow_count(&self) -> i32 {
        self.arrow_count
    }

    /// MC `LivingEntity.setArrowCount(int)`.
    #[inline]
    pub fn set_arrow_count(&mut self, count: i32) {
        self.arrow_count = count;
    }

    /// MC `LivingEntity.getStingerCount()`.
    #[inline]
    pub fn get_stinger_count(&self) -> i32 {
        self.stinger_count
    }

    /// MC `LivingEntity.setStingerCount(int)`.
    #[inline]
    pub fn set_stinger_count(&mut self, count: i32) {
        self.stinger_count = count;
    }

    /// MC `LivingEntity.getSleepingPos()`.
    #[inline]
    pub fn get_sleeping_pos(&self) -> Option<[i32; 3]> {
        self.sleeping_pos
    }

    /// MC `LivingEntity.setSleepingPos(BlockPos)`.
    #[inline]
    pub fn set_sleeping_pos(&mut self, pos: Option<[i32; 3]>) {
        self.sleeping_pos = pos;
    }

    /// MC `LivingEntity.isSleeping()`: sleeping pos present.
    #[inline]
    pub fn is_sleeping(&self) -> bool {
        self.sleeping_pos.is_some()
    }
}

impl Default for SharedData {
    fn default() -> Self {
        Self::new_default()
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-6
    }

    // ---- Pose ----

    #[test]
    fn pose_count_and_order_match_mc() {
        assert_eq!(Pose::ALL.len(), 18);
        let expected = [
            (0, "standing"),
            (1, "fall_flying"),
            (2, "sleeping"),
            (3, "swimming"),
            (4, "spin_attack"),
            (5, "crouching"),
            (6, "long_jumping"),
            (7, "dying"),
            (8, "croaking"),
            (9, "using_tongue"),
            (10, "sitting"),
            (11, "roaring"),
            (12, "sniffing"),
            (13, "emerging"),
            (14, "digging"),
            (15, "sliding"),
            (16, "shooting"),
            (17, "inhaling"),
        ];
        for (i, (id, name)) in expected.iter().enumerate() {
            assert_eq!(Pose::ALL[i].id() as usize, i, "ordinal mismatch for {name}");
            assert_eq!(Pose::ALL[i].id(), *id as u8, "id mismatch for {name}");
            assert_eq!(Pose::ALL[i].serial_name(), *name);
            assert_eq!(Pose::by_id(*id), Pose::ALL[i]);
            assert_eq!(Pose::from_serial_name(name), Some(Pose::ALL[i]));
        }
    }

    #[test]
    fn pose_by_id_out_of_range_maps_to_standing() {
        // MC ByIdMap.OutOfBoundsStrategy.ZERO
        assert_eq!(Pose::by_id(18), Pose::Standing);
        assert_eq!(Pose::by_id(999), Pose::Standing);
        assert_eq!(Pose::by_id(-1), Pose::Standing);
    }

    // ---- EntityDimensions ----

    #[test]
    fn dimensions_default_eye_height_is_height_times_085() {
        let d = EntityDimensions::scalable(0.6, 1.7);
        assert!(approx(d.eye_height, 1.7 * 0.85));
        assert!(d.has_default_eye_height());
        assert!(!d.fixed);
        let f = EntityDimensions::fixed(2.0, 2.0);
        assert!(f.fixed);
    }

    #[test]
    fn dimensions_scale_semantics() {
        let d = EntityDimensions::scalable(0.6, 1.8).with_eye_height(1.62);
        let s = d.scale(2.0);
        assert!(approx(s.width, 1.2));
        assert!(approx(s.height, 3.6));
        assert!(approx(s.eye_height, 3.24));
        assert!(!s.fixed);

        // with_scale(width_scale, height_scale): eye height scales with height only
        let s2 = d.with_scale(3.0, 2.0);
        assert!(approx(s2.width, 1.8));
        assert!(approx(s2.height, 3.6));
        assert!(approx(s2.eye_height, 3.24));

        // fixed dimensions are never scaled
        let f = EntityDimensions::fixed(0.2, 0.2);
        assert_eq!(f.scale(4.0), f);

        // scaling by exactly (1, 1) is a no-op
        assert_eq!(d.with_scale(1.0, 1.0), d);
    }

    #[test]
    fn dimensions_make_bounding_box() {
        let d = EntityDimensions::scalable(0.6, 1.8);
        let (min, max) = d.make_bounding_box([0.5, 64.0, -0.5]);
        // MC: half = (double)(width / 2.0F), height widened from f32
        let half = f64::from(0.6f32 / 2.0);
        let height = f64::from(1.8f32);
        assert_eq!(min, [0.5 - half, 64.0, -0.5 - half]);
        assert_eq!(max, [0.5 + half, 64.0 + height, -0.5 + half]);
    }

    // ---- EntityTypeDimensions table ----

    fn entry(id: &str) -> &'static EntityTypeDimensions {
        entity_type_dimensions_for(id).expect("missing entity type")
    }

    #[test]
    fn dimensions_table_has_all_157_mc_registrations() {
        assert_eq!(ENTITY_TYPE_DIMENSIONS.len(), 157);
        // no duplicate registry paths
        for (i, (name, _)) in ENTITY_TYPE_DIMENSIONS.iter().enumerate() {
            assert!(
                ENTITY_TYPE_DIMENSIONS[..i].iter().all(|(n, _)| n != name),
                "duplicate entry {name}"
            );
        }
    }

    #[test]
    fn dimensions_table_spot_checks() {
        // player: sized(0.6, 1.8).eyeHeight(1.62)
        let player = dimensions_for("minecraft:player").unwrap();
        assert_eq!(player.width, 0.6);
        assert_eq!(player.height, 1.8);
        assert_eq!(player.eye_height, 1.62);
        assert!(!player.fixed);

        // creeper: sized(0.6, 1.7) with no eyeHeight -> default eye 1.7*0.85
        let creeper = dimensions_for("creeper").unwrap();
        assert_eq!(creeper.width, 0.6);
        assert_eq!(creeper.height, 1.7);
        assert!(approx(creeper.eye_height, 1.7 * 0.85));

        // ender dragon: sized(16.0, 8.0)
        let dragon = dimensions_for("minecraft:ender_dragon").unwrap();
        assert_eq!(dragon.width, 16.0);
        assert_eq!(dragon.height, 8.0);

        // item: sized(0.25, 0.25).eyeHeight(0.2125)
        let item = dimensions_for("minecraft:item").unwrap();
        assert_eq!(item.width, 0.25);
        assert_eq!(item.height, 0.25);
        assert_eq!(item.eye_height, 0.2125);

        // armor stand: sized(0.5, 1.975).eyeHeight(1.7775)
        let stand = dimensions_for("minecraft:armor_stand").unwrap();
        assert_eq!(stand.width, 0.5);
        assert_eq!(stand.height, 1.975);
        assert_eq!(stand.eye_height, 1.7775);

        // tadpole keeps MC's odd literal
        let tadpole = dimensions_for("tadpole").unwrap();
        assert_eq!(tadpole.eye_height, 0.19500001);

        // unknown type
        assert_eq!(dimensions_for("minecraft:does_not_exist"), None);
        assert_eq!(dimensions_for("does_not_exist"), None);
    }

    #[test]
    fn slime_and_magma_cube_spawn_dimensions_scale_is_4() {
        for id in ["slime", "magma_cube"] {
            let e = entry(id);
            assert_eq!(e.dimensions.width, 0.52);
            assert_eq!(e.dimensions.height, 0.52);
            assert_eq!(e.dimensions.eye_height, 0.325);
            assert_eq!(e.spawn_dimensions_scale, 4.0);
            // MC EntityType.getSpawnAABB: 4x scale, computed in f32
            let (min, max) = e.make_spawn_bounding_box([0.0, 0.0, 0.0]);
            let half = f64::from(4.0f32 * 0.52 / 2.0);
            let height = f64::from(4.0f32 * 0.52);
            assert_eq!(min, [-half, 0.0, -half]);
            assert_eq!(max, [half, height, half]);
        }
        // everything else has scale 1.0
        for (name, e) in ENTITY_TYPE_DIMENSIONS {
            if *name != "slime" && *name != "magma_cube" {
                assert_eq!(e.spawn_dimensions_scale, 1.0, "unexpected scale for {name}");
            }
        }
    }

    #[test]
    fn default_eye_height_entries_match_mc_default() {
        // blaze has no eyeHeight registration -> 1.8 * 0.85 = 1.53
        let blaze = entry("blaze");
        assert!(approx(blaze.dimensions.eye_height, 1.53));
        assert!(blaze.dimensions.has_default_eye_height());
        // area_effect_cloud: 0.5 * 0.85 = 0.425
        assert!(approx(
            entry("area_effect_cloud").dimensions.eye_height,
            0.425
        ));
        // registered eye heights are not the default
        assert!(!entry("player").dimensions.has_default_eye_height());
    }

    // ---- EntityFlags ----

    #[test]
    fn entity_flags_bit_layout_matches_mc() {
        assert_eq!(EntityFlags::ON_FIRE_MASK, 0x01);
        assert_eq!(EntityFlags::SHIFT_KEY_DOWN_MASK, 0x02);
        assert_eq!(EntityFlags::SPRINTING_MASK, 0x08);
        assert_eq!(EntityFlags::SWIMMING_MASK, 0x10);
        assert_eq!(EntityFlags::INVISIBLE_MASK, 0x20);
        assert_eq!(EntityFlags::GLOWING_MASK, 0x40);
        assert_eq!(EntityFlags::FALL_FLYING_MASK, 0x80);
        // MC bit indices: onfire=0, shift=1, sprint=3, swim=4, invis=5, glow=6, fall=7
        assert_eq!(EntityFlags::FLAG_ON_FIRE, 0);
        assert_eq!(EntityFlags::FLAG_SHIFT_KEY_DOWN, 1);
        assert_eq!(EntityFlags::FLAG_SPRINTING, 3);
        assert_eq!(EntityFlags::FLAG_SWIMMING, 4);
        assert_eq!(EntityFlags::FLAG_INVISIBLE, 5);
        assert_eq!(EntityFlags::FLAG_GLOWING, 6);
        assert_eq!(EntityFlags::FLAG_FALL_FLYING, 7);
    }

    #[test]
    fn entity_flags_each_bit_sets_and_clears_independently() {
        let bits = [
            (EntityFlags::FLAG_ON_FIRE, 0x01u8),
            (EntityFlags::FLAG_SHIFT_KEY_DOWN, 0x02),
            (EntityFlags::FLAG_SPRINTING, 0x08),
            (EntityFlags::FLAG_SWIMMING, 0x10),
            (EntityFlags::FLAG_INVISIBLE, 0x20),
            (EntityFlags::FLAG_GLOWING, 0x40),
            (EntityFlags::FLAG_FALL_FLYING, 0x80),
        ];
        for &(bit, mask) in &bits {
            let mut f = EntityFlags(0);
            f.set_shared_flag(bit, true);
            assert_eq!(f.0, mask, "setting bit {bit} should yield mask {mask:#x}");
            assert!(f.get_shared_flag(bit));
            for &(other, _) in &bits {
                if other != bit {
                    assert!(!f.get_shared_flag(other), "bit {bit} leaked into {other}");
                }
            }
            f.set_shared_flag(bit, false);
            assert_eq!(f.0, 0);
            assert!(!f.get_shared_flag(bit));
        }
    }

    #[test]
    fn entity_flags_named_accessors() {
        let mut f = EntityFlags(0);
        assert!(!f.is_on_fire());
        assert!(!f.is_shift_key_down());
        assert!(!f.is_discrete());
        assert!(!f.is_sprinting());
        assert!(!f.is_swimming());
        assert!(!f.is_invisible());
        assert!(!f.is_glowing());
        assert!(!f.is_fall_flying());

        f.set_sprinting(true);
        f.set_swimming(true);
        assert_eq!(f.0, 0x18);
        assert!(f.is_sprinting() && f.is_swimming());
        f.set_sprinting(false);
        assert_eq!(f.0, 0x10);

        // MC setSharedFlagOnFire: bit = flag || hasVisualFire
        f.set_shared_flag_on_fire(false, true);
        assert!(f.is_on_fire());
        f.set_shared_flag_on_fire(false, false);
        assert!(!f.is_on_fire());

        // all bits at once
        let full = EntityFlags(0xFF);
        assert!(full.is_on_fire() && full.is_discrete() && full.is_sprinting());
        assert!(full.is_swimming() && full.is_invisible() && full.is_glowing());
        assert!(full.is_fall_flying());
    }

    // ---- LivingEntityFlags ----

    #[test]
    fn living_entity_flags_masks_and_accessors() {
        assert_eq!(LivingEntityFlags::FLAG_IS_USING, 1);
        assert_eq!(LivingEntityFlags::FLAG_OFF_HAND, 2);
        assert_eq!(LivingEntityFlags::FLAG_SPIN_ATTACK, 4);

        let mut f = LivingEntityFlags(0);
        assert!(!f.is_using_item());
        assert!(!f.is_used_item_off_hand());
        assert!(!f.is_auto_spin_attack());

        f.set_using_item(true);
        assert_eq!(f.0, 0b001);
        assert!(f.is_using_item());
        assert!(!f.is_auto_spin_attack());

        f.set_used_item_off_hand(true);
        assert_eq!(f.0, 0b011);
        assert!(f.is_used_item_off_hand());

        f.set_auto_spin_attack(true);
        assert_eq!(f.0, 0b111);
        assert!(f.is_auto_spin_attack());

        f.set_using_item(false);
        f.set_used_item_off_hand(false);
        f.set_auto_spin_attack(false);
        assert_eq!(f.0, 0);
    }

    // ---- SharedData ----

    #[test]
    fn shared_data_defaults_match_mc_define_synched_data() {
        let d = SharedData::new_default();
        assert_eq!(d.flags, EntityFlags(0));
        assert_eq!(d.air_supply, 300); // Entity.getMaxAirSupply()
        assert_eq!(d.get_max_air_supply(), MAX_AIR_SUPPLY);
        assert_eq!(d.custom_name, None);
        assert!(!d.custom_name_visible);
        assert!(!d.silent);
        assert!(!d.no_gravity);
        assert_eq!(d.pose, Pose::Standing);
        assert_eq!(d.ticks_frozen, 0);
        assert_eq!(d.portal_cooldown, 0); // plain field, default 0 in MC
        assert_eq!(d.living_flags, LivingEntityFlags(0));
        assert_eq!(d.health, 1.0); // LivingEntity DATA_HEALTH_ID default
        assert!(d.effect_particles.is_empty());
        assert!(!d.effect_ambience);
        assert_eq!(d.arrow_count, 0);
        assert_eq!(d.stinger_count, 0);
        assert_eq!(d.sleeping_pos, None);
        assert!(!d.is_sleeping());
        assert_eq!(d.get_pose(), Pose::Standing);
        assert!(!d.is_crouching());
        assert!(!d.is_discrete());
        assert_eq!(SharedData::default(), d);
    }

    #[test]
    fn shared_data_flag_accessors_mirror_mc() {
        let mut d = SharedData::new_default();

        // MC: isCrouching() is pose-based, isDiscrete() is the shift flag
        d.set_shift_key_down(true);
        assert!(d.is_discrete());
        assert!(d.is_shift_key_down());
        assert!(!d.is_crouching());
        d.set_pose(Pose::Crouching);
        assert!(d.is_crouching());

        d.set_sprinting(true);
        assert!(d.is_sprinting());
        d.set_swimming(true);
        assert!(d.is_swimming());
        assert!(!d.is_visually_swimming());
        d.set_pose(Pose::Swimming);
        assert!(d.is_visually_swimming());

        d.set_invisible(true);
        assert!(d.is_invisible());
        d.set_glowing(true);
        assert!(d.is_glowing());
        d.set_fall_flying(true);
        assert!(d.is_fall_flying());

        assert_eq!(d.flags.0, 0x02 | 0x08 | 0x10 | 0x20 | 0x40 | 0x80);

        d.set_shared_flag_on_fire(true, false);
        assert!(d.is_on_fire());

        // living flags
        assert!(!d.is_using_item());
        d.living_flags.set_using_item(true);
        assert!(d.is_using_item());
        d.living_flags.set_auto_spin_attack(true);
        assert!(d.is_auto_spin_attack());
    }

    #[test]
    fn shared_data_setters_and_getters() {
        let mut d = SharedData::new_default();
        d.set_air_supply(-20);
        assert_eq!(d.get_air_supply(), -20);
        d.set_ticks_frozen(140);
        assert_eq!(d.get_ticks_frozen(), 140);
        d.set_portal_cooldown(PORTAL_COOLDOWN_AFTER_TELEPORT);
        assert_eq!(d.get_portal_cooldown(), 300);
        d.set_custom_name(Some("Bob".to_string()));
        assert_eq!(d.get_custom_name(), Some("Bob"));
        assert!(d.has_custom_name());
        d.set_custom_name_visible(true);
        assert!(d.is_custom_name_visible());
        d.set_silent(true);
        assert!(d.is_silent());
        d.set_no_gravity(true);
        assert!(d.is_no_gravity());
        d.set_health(17.5);
        assert_eq!(d.get_health(), 17.5);
        d.set_arrow_count(3);
        assert_eq!(d.get_arrow_count(), 3);
        d.set_stinger_count(2);
        assert_eq!(d.get_stinger_count(), 2);
        d.set_sleeping_pos(Some([1, 2, 3]));
        assert_eq!(d.get_sleeping_pos(), Some([1, 2, 3]));
        assert!(d.is_sleeping());
    }

    // ---- serde ----

    /// Compile-time check that every public type in this module implements
    /// `Serialize` + `DeserializeOwned` (the crate only depends on `serde`,
    /// not on a format crate, so no runtime round trip here).
    #[test]
    fn serde_traits_implemented() {
        fn assert_serde<T: serde::Serialize + serde::de::DeserializeOwned>() {}
        assert_serde::<Pose>();
        assert_serde::<EntityDimensions>();
        assert_serde::<EntityTypeDimensions>();
        assert_serde::<EntityFlags>();
        assert_serde::<LivingEntityFlags>();
        assert_serde::<SharedData>();

        // serde uses the MC serialized names for Pose (via #[serde(rename)])
        assert_eq!(Pose::ALL.len(), 18);
        assert_eq!(Pose::Dying.serial_name(), "dying");
        assert_eq!(Pose::SpinAttack.serial_name(), "spin_attack");
    }
}
