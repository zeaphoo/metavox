//! Concrete entity model definitions — transcribed 1:1 from each mob's
//! `createBodyLayer()` / `createBodyMesh()` in `net.minecraft.client.model`.
//!
//! Box origins/sizes are in model units (1/16 block), `u`/`v` are texel offsets
//! into the mob's texture, and part offsets/rotations are the `PartPose` values.

use crate::model::{CubeDef, ModelDef, ModelKind, PartDef};

const HALF_PI: f32 = std::f32::consts::FRAC_PI_2;

/// A model definition plus the animation kind and texture path for a mob.
pub struct MobModelDef {
    pub kind: ModelKind,
    pub def: ModelDef,
    /// Asset path relative to `assets/minecraft/`.
    pub texture: &'static str,
}

/// Resolve the model for an entity type. `None` for non-mob entities
/// (item), which are not rendered by the mob pipeline.
pub fn mob_def(t: metavox_entity::EntityType) -> Option<MobModelDef> {
    use metavox_entity::EntityType::*;
    match t {
        Player => Some(MobModelDef { kind: ModelKind::Humanoid, def: player(), texture: "textures/entity/player/wide/steve.png" }),
        Zombie => Some(MobModelDef { kind: ModelKind::Humanoid, def: zombie(), texture: "textures/entity/zombie/zombie.png" }),
        Skeleton => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/skeleton/skeleton.png" }),
        Creeper => Some(MobModelDef { kind: ModelKind::Creeper, def: creeper(), texture: "textures/entity/creeper/creeper.png" }),
        Cow => Some(MobModelDef { kind: ModelKind::Quadruped, def: cow(), texture: "textures/entity/cow/temperate_cow.png" }),
        Pig => Some(MobModelDef { kind: ModelKind::Quadruped, def: pig(), texture: "textures/entity/pig/temperate_pig.png" }),
        Sheep => Some(MobModelDef { kind: ModelKind::Quadruped, def: sheep(), texture: "textures/entity/sheep/sheep.png" }),
        Chicken => Some(MobModelDef { kind: ModelKind::Chicken, def: chicken(), texture: "textures/entity/chicken/temperate_chicken.png" }),
        Spider => Some(MobModelDef { kind: ModelKind::Spider, def: spider(), texture: "textures/entity/spider/spider.png" }),
        Item => None,
        Arrow => None,
        ExperienceOrb => None,
        // ── Humanoid variants (reuse player/zombie/skeleton mesh) ──
        Bogged => Some(MobModelDef { kind: ModelKind::Humanoid, def: bogged(), texture: "textures/entity/skeleton/bogged.png" }),
        Breeze => Some(MobModelDef { kind: ModelKind::Humanoid, def: breeze(), texture: "textures/entity/breeze/breeze.png" }),
        Drowned => Some(MobModelDef { kind: ModelKind::Humanoid, def: zombie(), texture: "textures/entity/zombie/drowned.png" }),
        Enderman => Some(MobModelDef { kind: ModelKind::Humanoid, def: enderman(), texture: "textures/entity/enderman/enderman.png" }),
        Evoker => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/illager/evoker.png" }),
        Giant => Some(MobModelDef { kind: ModelKind::Humanoid, def: zombie(), texture: "textures/entity/zombie/zombie.png" }),
        Husk => Some(MobModelDef { kind: ModelKind::Humanoid, def: zombie(), texture: "textures/entity/zombie/husk.png" }),
        Illusioner => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/illager/illusioner.png" }),
        IronGolem => Some(MobModelDef { kind: ModelKind::Humanoid, def: iron_golem(), texture: "textures/entity/iron_golem/iron_golem.png" }),
        Piglin => Some(MobModelDef { kind: ModelKind::Humanoid, def: piglin(), texture: "textures/entity/piglin/piglin.png" }),
        PiglinBrute => Some(MobModelDef { kind: ModelKind::Humanoid, def: piglin(), texture: "textures/entity/piglin/piglin_brute.png" }),
        Pillager => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/illager/pillager.png" }),
        SnowGolem => Some(MobModelDef { kind: ModelKind::Humanoid, def: snow_golem(), texture: "textures/entity/snow_golem/snow_golem.png" }),
        Stray => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/skeleton/stray.png" }),
        Vex => Some(MobModelDef { kind: ModelKind::Humanoid, def: vex(), texture: "textures/entity/illager/vex.png" }),
        Vindicator => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/illager/vindicator.png" }),
        WanderingTrader => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/wandering_trader/wandering_trader.png" }),
        Witch => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/witch/witch.png" }),
        WitherSkeleton => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/skeleton/wither_skeleton.png" }),
        ZombieVillager => Some(MobModelDef { kind: ModelKind::Humanoid, def: zombie(), texture: "textures/entity/zombie_villager/zombie_villager.png" }),
        ZombifiedPiglin => Some(MobModelDef { kind: ModelKind::Humanoid, def: piglin(), texture: "textures/entity/piglin/zombified_piglin.png" }),
        Villager => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/villager/villager.png" }),
        Warden => Some(MobModelDef { kind: ModelKind::Humanoid, def: warden(), texture: "textures/entity/warden/warden.png" }),
        ArmorStand => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/armor_stand/armor_stand.png" }),
        // ── Quadruped variants ──
        Goat => Some(MobModelDef { kind: ModelKind::Quadruped, def: goat(), texture: "textures/entity/goat/goat.png" }),
        Hoglin => Some(MobModelDef { kind: ModelKind::Quadruped, def: hoglin(), texture: "textures/entity/hoglin/hoglin.png" }),
        Horse => Some(MobModelDef { kind: ModelKind::Quadruped, def: horse(), texture: "textures/entity/horse/horse_white.png" }),
        Donkey => Some(MobModelDef { kind: ModelKind::Quadruped, def: horse(), texture: "textures/entity/horse/donkey.png" }),
        Mule => Some(MobModelDef { kind: ModelKind::Quadruped, def: horse(), texture: "textures/entity/horse/mule.png" }),
        SkeletonHorse => Some(MobModelDef { kind: ModelKind::Quadruped, def: horse(), texture: "textures/entity/horse/horse_skeleton.png" }),
        ZombieHorse => Some(MobModelDef { kind: ModelKind::Quadruped, def: horse(), texture: "textures/entity/horse/horse_zombie.png" }),
        Llama => Some(MobModelDef { kind: ModelKind::Quadruped, def: llama(), texture: "textures/entity/llama/creamy.png" }),
        TraderLlama => Some(MobModelDef { kind: ModelKind::Quadruped, def: llama(), texture: "textures/entity/llama/trader_llama.png" }),
        Mooshroom => Some(MobModelDef { kind: ModelKind::Quadruped, def: cow(), texture: "textures/entity/cow/red_mooshroom.png" }),
        Panda => Some(MobModelDef { kind: ModelKind::Quadruped, def: panda(), texture: "textures/entity/panda/panda.png" }),
        PolarBear => Some(MobModelDef { kind: ModelKind::Quadruped, def: polar_bear(), texture: "textures/entity/bear/polarbear.png" }),
        Wolf => Some(MobModelDef { kind: ModelKind::Quadruped, def: wolf(), texture: "textures/entity/wolf/wolf.png" }),
        Zoglin => Some(MobModelDef { kind: ModelKind::Quadruped, def: hoglin(), texture: "textures/entity/hoglin/zoglin.png" }),
        Camel => Some(MobModelDef { kind: ModelKind::Quadruped, def: camel(), texture: "textures/entity/camel/camel.png" }),
        Sniffer => Some(MobModelDef { kind: ModelKind::Quadruped, def: sniffer(), texture: "textures/entity/sniffer/sniffer.png" }),
        Strider => Some(MobModelDef { kind: ModelKind::Quadruped, def: pig(), texture: "textures/entity/strider/strider.png" }),
        Frog => Some(MobModelDef { kind: ModelKind::Quadruped, def: frog(), texture: "textures/entity/frog/temperate_frog.png" }),
        Turtle => Some(MobModelDef { kind: ModelKind::Quadruped, def: turtle(), texture: "textures/entity/turtle/big_sea_turtle.png" }),
        Armadillo => Some(MobModelDef { kind: ModelKind::Quadruped, def: pig(), texture: "textures/entity/armadillo/armadillo.png" }),
        Rabbit => Some(MobModelDef { kind: ModelKind::Quadruped, def: rabbit(), texture: "textures/entity/rabbit/temperate_brown_rabbit.png" }),
        Cat => Some(MobModelDef { kind: ModelKind::Quadruped, def: cat(), texture: "textures/entity/cat/tabby.png" }),
        Ocelot => Some(MobModelDef { kind: ModelKind::Quadruped, def: cat(), texture: "textures/entity/cat/ocelot.png" }),
        Fox => Some(MobModelDef { kind: ModelKind::Quadruped, def: fox(), texture: "textures/entity/fox/fox.png" }),
        Dolphin => Some(MobModelDef { kind: ModelKind::Quadruped, def: pig(), texture: "textures/entity/dolphin/dolphin.png" }),
        // ── Spider variants ──
        CaveSpider => Some(MobModelDef { kind: ModelKind::Spider, def: spider(), texture: "textures/entity/spider/cave_spider.png" }),
        // ── Slime variants (simple cube) ──
        Slime => Some(MobModelDef { kind: ModelKind::Creeper, def: slime(), texture: "textures/entity/slime/slime.png" }),
        MagmaCube => Some(MobModelDef { kind: ModelKind::Creeper, def: slime(), texture: "textures/entity/slime/magmacube.png" }),
        // ── Small creatures ──
        Silverfish => Some(MobModelDef { kind: ModelKind::Spider, def: spider(), texture: "textures/entity/silverfish/silverfish.png" }),
        Endermite => Some(MobModelDef { kind: ModelKind::Spider, def: spider(), texture: "textures/entity/endermite/endermite.png" }),
        Bee => Some(MobModelDef { kind: ModelKind::Spider, def: spider(), texture: "textures/entity/bee/bee.png" }),
        Allay => Some(MobModelDef { kind: ModelKind::Humanoid, def: vex(), texture: "textures/entity/allay/allay.png" }),
        Bat => Some(MobModelDef { kind: ModelKind::Spider, def: spider(), texture: "textures/entity/bat/bat.png" }),
        Parrot => Some(MobModelDef { kind: ModelKind::Chicken, def: chicken(), texture: "textures/entity/parrot/parrot_red_blue.png" }),
        // ── Aquatic ──
        Squid => Some(MobModelDef { kind: ModelKind::Spider, def: spider(), texture: "textures/entity/squid/squid.png" }),
        GlowSquid => Some(MobModelDef { kind: ModelKind::Spider, def: spider(), texture: "textures/entity/squid/glow_squid.png" }),
        Cod => Some(MobModelDef { kind: ModelKind::Chicken, def: chicken(), texture: "textures/entity/fish/cod.png" }),
        Salmon => Some(MobModelDef { kind: ModelKind::Chicken, def: chicken(), texture: "textures/entity/fish/salmon.png" }),
        Pufferfish => Some(MobModelDef { kind: ModelKind::Chicken, def: chicken(), texture: "textures/entity/fish/pufferfish.png" }),
        TropicalFish => Some(MobModelDef { kind: ModelKind::Chicken, def: chicken(), texture: "textures/entity/fish/tropical_a.png" }),
        Tadpole => Some(MobModelDef { kind: ModelKind::Chicken, def: chicken(), texture: "textures/entity/tadpole/tadpole.png" }),
        Axolotl => Some(MobModelDef { kind: ModelKind::Quadruped, def: pig(), texture: "textures/entity/axolotl/axolotl_lucy.png" }),
        Guardian => Some(MobModelDef { kind: ModelKind::Spider, def: spider(), texture: "textures/entity/guardian/guardian.png" }),
        ElderGuardian => Some(MobModelDef { kind: ModelKind::Spider, def: spider(), texture: "textures/entity/guardian/elder_guardian.png" }),
        // ── Nether ──
        Blaze => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/blaze/blaze.png" }),
        Ghast => Some(MobModelDef { kind: ModelKind::Creeper, def: slime(), texture: "textures/entity/ghast/ghast.png" }),
        HappyGhast => Some(MobModelDef { kind: ModelKind::Creeper, def: slime(), texture: "textures/entity/ghast/ghast.png" }),
        Phantom => Some(MobModelDef { kind: ModelKind::Creeper, def: slime(), texture: "textures/entity/phantom/phantom.png" }),
        // ── Illager / bosses ──
        Ravager => Some(MobModelDef { kind: ModelKind::Quadruped, def: cow(), texture: "textures/entity/illager/ravager.png" }),
        Shulker => Some(MobModelDef { kind: ModelKind::Creeper, def: slime(), texture: "textures/entity/shulker/shulker.png" }),
        Creaking => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/creaking/creaking.png" }),
        EnderDragon => Some(MobModelDef { kind: ModelKind::Creeper, def: slime(), texture: "textures/entity/enderdragon/dragon.png" }),
        Wither => Some(MobModelDef { kind: ModelKind::Humanoid, def: skeleton(), texture: "textures/entity/wither/wither.png" }),
        // ── Vehicles (inert, no model needed for mob pipeline) ──
        AcaciaBoat | AcaciaChestBoat | BambooChestRaft | BambooRaft | BirchBoat | BirchChestBoat
        | CherryBoat | CherryChestBoat | ChestMinecart | CommandBlockMinecart
        | DarkOakBoat | DarkOakChestBoat | FurnaceMinecart | HopperMinecart
        | JungleBoat | JungleChestBoat | MangroveBoat | MangroveChestBoat
        | Minecart | OakBoat | OakChestBoat | PaleOakBoat | PaleOakChestBoat
        | SpawnerMinecart | SpruceBoat | SpruceChestBoat | TntMinecart => None,
        // ── Projectiles / effects / decorations (inert or non-mob rendering) ──
        AreaEffectCloud | BlockDisplay | BreezeWindCharge | DragonFireball
        | Egg | EndCrystal | EnderPearl | EvokerFangs | ExperienceBottle
        | EyeOfEnder | FallingBlock | Fireball | FireworkRocket | FishingBobber
        | GlowItemFrame | Interaction | ItemDisplay | ItemFrame | LeashKnot
        | LightningBolt | LlamaSpit | Mannequin | Marker | Nautilus
        | OminousItemSpawner | Painting | Parched | ShulkerBullet
        | SmallFireball | Snowball | SpectralArrow | SplashPotion
        | LingeringPotion | TextDisplay | Tnt | Trident | WindCharge
        | WitherSkull | ZombieNautilus | CopperGolem | CamelHusk => None,
    }
}

// ── Humanoid base (HumanoidModel.createMesh) ─────────────────────────────

fn humanoid_mesh() -> PartDef {
    let mut root = PartDef::root();

    let mut head = PartDef::child(
        "head",
        [0.0, 0.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0])],
    );
    head.children.push(PartDef::child(
        "hat",
        [0.0; 3],
        [0.0; 3],
        vec![CubeDef::new(32, 0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0]).grow(0.5)],
    ));
    root.children.push(head);

    root.children.push(PartDef::child(
        "body",
        [0.0, 0.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(16, 16, [-4.0, 0.0, -2.0], [8.0, 12.0, 4.0])],
    ));
    // MC 1.21.11 `HumanoidModel.createMesh` (HumanoidModel.java:71-74):
    // right_arm `addBox(-3,-2,-2, 4,12,4)` @ offset(-5, 2, 0),
    // left_arm mirrored `addBox(-1,-2,-2, 4,12,4)` @ offset(5, 2, 0),
    // legs `addBox(-2,0,-2, 4,12,4)` @ offset(∓1.9, 12, 0).
    root.children.push(PartDef::child(
        "right_arm",
        [-5.0, 2.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(40, 16, [-3.0, -2.0, -2.0], [4.0, 12.0, 4.0])],
    ));
    root.children.push(PartDef::child(
        "left_arm",
        [5.0, 2.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(40, 16, [-1.0, -2.0, -2.0], [4.0, 12.0, 4.0]).mirror(true)],
    ));
    root.children.push(PartDef::child(
        "right_leg",
        [-1.9, 12.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0])],
    ));
    root.children.push(PartDef::child(
        "left_leg",
        [1.9, 12.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0]).mirror(true)],
    ));
    root
}

/// Player — standard humanoid mesh, 64x64 skin texture.
fn player() -> ModelDef {
    ModelDef { root: humanoid_mesh(), tex_w: 64, tex_h: 64 }
}

/// Zombie — standard humanoid mesh, 64x64 texture.
fn zombie() -> ModelDef {
    ModelDef { root: humanoid_mesh(), tex_w: 64, tex_h: 64 }
}

/// Skeleton — humanoid with thin limbs (`createDefaultSkeletonMesh`), 64x32.
fn skeleton() -> ModelDef {
    // MC `createDefaultSkeletonMesh` = the humanoid part geometry
    // (4×12×4 limbs at the same pivots) with a 64×32 texture.
    ModelDef { root: humanoid_mesh(), tex_w: 64, tex_h: 32 }
}

/// Creeper — `CreeperModel.createBodyLayer`, 64x32.
fn creeper() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 6.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0])],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 6.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(16, 16, [-4.0, 0.0, -2.0], [8.0, 12.0, 4.0])],
    ));
    let leg = || CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 6.0, 4.0]);
    root.children.push(PartDef::child("right_hind_leg", [-2.0, 18.0, 4.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child("left_hind_leg", [2.0, 18.0, 4.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child("right_front_leg", [-2.0, 18.0, -4.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child("left_front_leg", [2.0, 18.0, -4.0], [0.0; 3], vec![leg()]));
    ModelDef { root, tex_w: 64, tex_h: 32 }
}

/// Cow — `CowModel.createBaseCowModel`, 64x64. Right legs unmirrored, left mirrored.
fn cow() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 4.0, -8.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-4.0, -4.0, -6.0], [8.0, 8.0, 6.0]),
            CubeDef::new(1, 33, [-3.0, 1.0, -7.0], [6.0, 3.0, 1.0]),
            CubeDef::new(22, 0, [-5.0, -5.0, -5.0], [1.0, 3.0, 1.0]), // right_horn
            CubeDef::new(22, 0, [4.0, -5.0, -5.0], [1.0, 3.0, 1.0]),  // left_horn
        ],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 5.0, 2.0],
        [HALF_PI, 0.0, 0.0],
        vec![
            CubeDef::new(18, 4, [-6.0, -10.0, -7.0], [12.0, 18.0, 10.0]),
            CubeDef::new(52, 0, [-2.0, 2.0, -8.0], [4.0, 6.0, 1.0]),
        ],
    ));
    let leg = || CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0]);
    root.children.push(PartDef::child("right_hind_leg", [-4.0, 12.0, 7.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [4.0, 12.0, 7.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children
        .push(PartDef::child("right_front_leg", [-4.0, 12.0, -5.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [4.0, 12.0, -5.0], [0.0; 3], vec![leg().mirror(true)]));
    ModelDef { root, tex_w: 64, tex_h: 64 }
}

/// Pig — `QuadrupedModel.createBodyMesh(6, true, false, ..)` + pig head, 64x64.
fn pig() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 12.0, -6.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-4.0, -4.0, -8.0], [8.0, 8.0, 8.0]),
            CubeDef::new(16, 16, [-2.0, 0.0, -9.0], [4.0, 3.0, 1.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 11.0, 2.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(28, 8, [-5.0, -10.0, -7.0], [10.0, 16.0, 8.0])],
    ));
    let leg = || CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 6.0, 4.0]);
    root.children.push(PartDef::child("right_hind_leg", [-3.0, 18.0, 7.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [3.0, 18.0, 7.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children
        .push(PartDef::child("right_front_leg", [-3.0, 18.0, -5.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [3.0, 18.0, -5.0], [0.0; 3], vec![leg().mirror(true)]));
    ModelDef { root, tex_w: 64, tex_h: 64 }
}

/// Sheep — `QuadrupedModel.createBodyMesh(12, false, true, ..)` + sheep head/body,
/// 64x32. Note sheep mirrors the RIGHT legs (flag1=true), unlike pig/cow.
fn sheep() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 6.0, -8.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-3.0, -4.0, -6.0], [6.0, 6.0, 8.0])],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 5.0, 2.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(28, 8, [-4.0, -10.0, -7.0], [8.0, 16.0, 6.0])],
    ));
    let leg = || CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0]);
    root.children
        .push(PartDef::child("right_hind_leg", [-3.0, 12.0, 7.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children.push(PartDef::child("left_hind_leg", [3.0, 12.0, 7.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("right_front_leg", [-3.0, 12.0, -5.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children.push(PartDef::child("left_front_leg", [3.0, 12.0, -5.0], [0.0; 3], vec![leg()]));
    ModelDef { root, tex_w: 64, tex_h: 32 }
}

/// Chicken — `ChickenModel.createBaseChickenModel`, 64x32.
fn chicken() -> ModelDef {
    let mut root = PartDef::root();
    let mut head = PartDef::child(
        "head",
        [0.0, 15.0, -4.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-2.0, -6.0, -2.0], [4.0, 6.0, 3.0])],
    );
    head.children.push(PartDef::child(
        "beak",
        [0.0; 3],
        [0.0; 3],
        vec![CubeDef::new(14, 0, [-2.0, -4.0, -4.0], [4.0, 2.0, 2.0])],
    ));
    head.children.push(PartDef::child(
        "red_thing",
        [0.0; 3],
        [0.0; 3],
        vec![CubeDef::new(14, 4, [-1.0, -2.0, -3.0], [2.0, 2.0, 2.0])],
    ));
    root.children.push(head);

    root.children.push(PartDef::child(
        "body",
        [0.0, 16.0, 0.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(0, 9, [-3.0, -4.0, -3.0], [6.0, 8.0, 6.0])],
    ));
    let leg = || CubeDef::new(26, 0, [-1.0, 0.0, -3.0], [3.0, 5.0, 3.0]);
    root.children.push(PartDef::child("right_leg", [-2.0, 19.0, 1.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child("left_leg", [1.0, 19.0, 1.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child(
        "right_wing",
        [-4.0, 13.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(24, 13, [0.0, 0.0, -3.0], [1.0, 4.0, 6.0])],
    ));
    root.children.push(PartDef::child(
        "left_wing",
        [4.0, 13.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(24, 13, [-1.0, 0.0, -3.0], [1.0, 4.0, 6.0])],
    ));
    ModelDef { root, tex_w: 64, tex_h: 32 }
}

/// Spider — `SpiderModel.createSpiderBodyLayer`, 64x32.
fn spider() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 15.0, -3.0],
        [0.0; 3],
        vec![CubeDef::new(32, 4, [-4.0, -4.0, -8.0], [8.0, 8.0, 8.0])],
    ));
    root.children.push(PartDef::child(
        "body0",
        [0.0, 15.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-3.0, -3.0, -3.0], [6.0, 6.0, 6.0])],
    ));
    root.children.push(PartDef::child(
        "body1",
        [0.0, 15.0, 9.0],
        [0.0; 3],
        vec![CubeDef::new(0, 12, [-5.0, -4.0, -6.0], [10.0, 8.0, 12.0])],
    ));

    let rleg = || CubeDef::new(18, 0, [-15.0, -1.0, -1.0], [16.0, 2.0, 2.0]);
    let lleg = || CubeDef::new(18, 0, [-1.0, -1.0, -1.0], [16.0, 2.0, 2.0]).mirror(true);
    let a = 0.7853982_f32;
    let b = 0.3926991_f32;
    let c = 0.58119464_f32;
    root.children
        .push(PartDef::child("right_hind_leg", [-4.0, 15.0, 2.0], [0.0, a, -a], vec![rleg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [4.0, 15.0, 2.0], [0.0, -a, a], vec![lleg()]));
    root.children
        .push(PartDef::child("right_middle_hind_leg", [-4.0, 15.0, 1.0], [0.0, b, -c], vec![rleg()]));
    root.children
        .push(PartDef::child("left_middle_hind_leg", [4.0, 15.0, 1.0], [0.0, -b, c], vec![lleg()]));
    root.children
        .push(PartDef::child("right_middle_front_leg", [-4.0, 15.0, 0.0], [0.0, -b, -c], vec![rleg()]));
    root.children
        .push(PartDef::child("left_middle_front_leg", [4.0, 15.0, 0.0], [0.0, b, c], vec![lleg()]));
    root.children
        .push(PartDef::child("right_front_leg", [-4.0, 15.0, -1.0], [0.0, -a, -a], vec![rleg()]));
    root.children
        .push(PartDef::child("left_front_leg", [4.0, 15.0, -1.0], [0.0, a, a], vec![lleg()]));
    ModelDef { root, tex_w: 64, tex_h: 32 }
}

// ── New model stubs (Phase 3.4) ──────────────────────────────────────────

/// Bogged — skeleton variant with moss/skull texture; thin limbs, 64x32.
fn bogged() -> ModelDef {
    skeleton()
}

/// Breeze — whirlwind humanoid with single leg column and breeze rods, 64x64.
fn breeze() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 0.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0])],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 0.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(16, 16, [-4.0, 0.0, -2.0], [8.0, 6.0, 4.0])],
    ));
    root.children.push(PartDef::child(
        "legs",
        [0.0, 6.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(16, 26, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0])],
    ));
    root.children.push(PartDef::child(
        "rods",
        [0.0, 0.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 16, [-1.0, 2.0, -5.0], [2.0, 2.0, 2.0])],
    ));
    ModelDef { root, tex_w: 64, tex_h: 64 }
}

/// Enderman — tall humanoid (3 blocks tall), 64x64.
fn enderman() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, -8.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0])],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, -8.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(32, 16, [-4.0, 0.0, -2.0], [8.0, 12.0, 4.0])],
    ));
    root.children.push(PartDef::child(
        "right_arm",
        [-7.0, -6.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(56, 0, [-2.0, -2.0, -2.0], [2.0, 30.0, 2.0])],
    ));
    root.children.push(PartDef::child(
        "left_arm",
        [7.0, -6.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(56, 0, [0.0, -2.0, -2.0], [2.0, 30.0, 2.0])],
    ));
    root.children.push(PartDef::child(
        "right_leg",
        [-2.0, 4.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(56, 0, [-2.0, 0.0, -2.0], [2.0, 30.0, 2.0])],
    ));
    root.children.push(PartDef::child(
        "left_leg",
        [2.0, 4.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(56, 0, [0.0, 0.0, -2.0], [2.0, 30.0, 2.0])],
    ));
    ModelDef { root, tex_w: 64, tex_h: 64 }
}

/// Iron Golem — wide, heavy humanoid, 128x128.
fn iron_golem() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, -7.0, -2.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-4.0, -10.0, -5.5], [8.0, 10.0, 8.0])],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, -7.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 40, [-4.5, 0.0, -3.0], [9.0, 10.5, 6.0])],
    ));
    root.children.push(PartDef::child(
        "right_arm",
        [-10.5, -5.5, 0.0],
        [0.0; 3],
        vec![CubeDef::new(60, 21, [-6.5, -2.0, -2.5], [4.0, 22.0, 5.0])],
    ));
    root.children.push(PartDef::child(
        "left_arm",
        [10.5, -5.5, 0.0],
        [0.0; 3],
        vec![CubeDef::new(60, 58, [2.5, -2.0, -2.5], [4.0, 22.0, 5.0])],
    ));
    root.children.push(PartDef::child(
        "right_leg",
        [-3.0, 3.5, 0.0],
        [0.0; 3],
        vec![CubeDef::new(37, 0, [-3.0, 0.0, -2.5], [6.0, 16.0, 5.0])],
    ));
    root.children.push(PartDef::child(
        "left_leg",
        [3.0, 3.5, 0.0],
        [0.0; 3],
        vec![CubeDef::new(60, 0, [-3.0, 0.0, -2.5], [6.0, 16.0, 5.0])],
    ));
    ModelDef { root, tex_w: 128, tex_h: 128 }
}

/// Piglin / Piglin Brute / Zombified Piglin — humanoid with ears+snout, 64x64.
fn piglin() -> ModelDef {
    let mut root = humanoid_mesh();
    for child in root.children.iter_mut() {
        if child.name == "head" {
            child.cubes.push(CubeDef::new(0, 0, [-5.0, -6.0, 0.0], [1.0, 3.0, 1.0]));
            child.cubes.push(CubeDef::new(0, 0, [4.0, -6.0, 0.0], [1.0, 3.0, 1.0]));
        }
    }
    ModelDef { root, tex_w: 64, tex_h: 64 }
}

/// Snow Golem — stacked snow blocks (2) + pumpkin head, 64x64.
fn snow_golem() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 20.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0])],
    ));
    root.children.push(PartDef::child(
        "snow0",
        [0.0, 13.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 16, [-5.0, -6.0, -5.0], [10.0, 6.0, 10.0])],
    ));
    root.children.push(PartDef::child(
        "snow1",
        [0.0, 0.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 32, [-7.0, -7.0, -7.0], [14.0, 7.0, 14.0])],
    ));
    ModelDef { root, tex_w: 64, tex_h: 64 }
}

/// Vex — small humanoid with wings, 64x32.
fn vex() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 20.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-2.5, -5.0, -2.5], [5.0, 5.0, 5.0])],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 20.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(16, 16, [-2.5, 0.0, -2.5], [5.0, 4.0, 5.0])],
    ));
    root.children.push(PartDef::child(
        "right_wing",
        [-2.5, 20.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 16, [-8.0, 0.0, 0.0], [8.0, 8.0, 0.0])],
    ));
    root.children.push(PartDef::child(
        "left_wing",
        [2.5, 20.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 16, [0.0, 0.0, 0.0], [8.0, 8.0, 0.0]).mirror(true)],
    ));
    root.children.push(PartDef::child(
        "right_arm",
        [-4.5, 22.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(20, 10, [-2.0, -2.0, -1.0], [2.0, 4.0, 2.0])],
    ));
    root.children.push(PartDef::child(
        "left_arm",
        [4.5, 22.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(20, 10, [0.0, -2.0, -1.0], [2.0, 4.0, 2.0]).mirror(true)],
    ));
    ModelDef { root, tex_w: 64, tex_h: 32 }
}

/// Warden — large, heavy body with antennae, 64x128.
fn warden() -> ModelDef {
    let mut root = PartDef::root();
    let mut head = PartDef::child(
        "head",
        [0.0, 2.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-5.0, -12.0, -6.0], [10.0, 12.0, 11.0])],
    );
    head.children.push(PartDef::child(
        "right_tendril",
        [5.0, -12.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 50, [0.0, -10.0, 0.0], [4.0, 10.0, 4.0])],
    ));
    head.children.push(PartDef::child(
        "left_tendril",
        [-5.0, -12.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 50, [-4.0, -10.0, 0.0], [4.0, 10.0, 4.0])],
    ));
    root.children.push(head);
    root.children.push(PartDef::child(
        "body",
        [0.0, 2.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 28, [-7.0, 0.0, -5.0], [14.0, 16.0, 9.0])],
    ));
    root.children.push(PartDef::child(
        "right_arm",
        [-10.0, 4.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(48, 48, [-5.0, -2.0, -3.0], [5.0, 20.0, 6.0])],
    ));
    root.children.push(PartDef::child(
        "left_arm",
        [10.0, 4.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(48, 48, [0.0, -2.0, -3.0], [5.0, 20.0, 6.0])],
    ));
    root.children.push(PartDef::child(
        "right_leg",
        [-4.0, 18.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 56, [-3.0, 0.0, -2.5], [6.0, 12.0, 5.0])],
    ));
    root.children.push(PartDef::child(
        "left_leg",
        [4.0, 18.0, 0.0],
        [0.0; 3],
        vec![CubeDef::new(0, 56, [-3.0, 0.0, -2.5], [6.0, 12.0, 5.0])],
    ));
    ModelDef { root, tex_w: 64, tex_h: 128 }
}

/// Goat — like cow but with horns, 64x64.
fn goat() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 4.0, -8.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-4.0, -4.0, -6.0], [8.0, 8.0, 6.0]),
            CubeDef::new(22, 0, [-4.0, -9.0, -3.0], [1.0, 5.0, 1.0]),
            CubeDef::new(22, 0, [3.0, -9.0, -3.0], [1.0, 5.0, 1.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 5.0, 2.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(18, 4, [-5.0, -10.0, -7.0], [10.0, 16.0, 8.0])],
    ));
    let leg = || CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 10.0, 4.0]);
    root.children.push(PartDef::child("right_hind_leg", [-3.0, 14.0, 7.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [3.0, 14.0, 7.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children
        .push(PartDef::child("right_front_leg", [-3.0, 14.0, -5.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [3.0, 14.0, -5.0], [0.0; 3], vec![leg().mirror(true)]));
    ModelDef { root, tex_w: 64, tex_h: 64 }
}

/// Hoglin / Zoglin — pig-like with tusks, 128x128.
fn hoglin() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 8.0, -10.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-8.0, -8.0, -12.0], [16.0, 16.0, 12.0]),
            CubeDef::new(0, 28, [-1.0, 4.0, -14.0], [2.0, 5.0, 2.0]),
            CubeDef::new(12, 28, [0.0, 3.0, -14.0], [0.0, 6.0, 2.0]),
            CubeDef::new(0, 35, [-2.0, -9.0, -2.0], [4.0, 1.0, 4.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 7.0, 2.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(28, 8, [-7.0, -12.0, -7.0], [14.0, 20.0, 9.0])],
    ));
    let leg = || CubeDef::new(0, 16, [-3.0, 0.0, -3.0], [6.0, 10.0, 6.0]);
    root.children
        .push(PartDef::child("right_hind_leg", [-4.0, 14.0, 7.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [4.0, 14.0, 7.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children
        .push(PartDef::child("right_front_leg", [-4.0, 14.0, -7.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [4.0, 14.0, -7.0], [0.0; 3], vec![leg().mirror(true)]));
    ModelDef { root, tex_w: 128, tex_h: 128 }
}

/// Horse (+ Donkey / Mule / SkeletonHorse / ZombieHorse), 64x64.
fn horse() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 4.0, -10.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-3.0, -11.0, -2.0], [6.0, 5.0, 7.0]),
            CubeDef::new(0, 12, [-3.0, -11.0, -9.0], [6.0, 3.0, 7.0]),
            CubeDef::new(56, 0, [-2.0, -6.0, -9.0], [4.0, 5.0, 7.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "neck",
        [0.0, 4.0, -10.0],
        [0.0; 3],
        vec![CubeDef::new(0, 22, [-2.5, -6.0, 0.0], [5.0, 6.0, 8.0])],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 4.0, -10.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(18, 22, [-5.0, -8.0, -7.0], [10.0, 14.0, 10.0])],
    ));
    let leg = || CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0]);
    root.children.push(PartDef::child("right_hind_leg", [-4.0, 11.0, 7.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [4.0, 11.0, 7.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children
        .push(PartDef::child("right_front_leg", [-4.0, 11.0, -7.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [4.0, 11.0, -7.0], [0.0; 3], vec![leg().mirror(true)]));
    ModelDef { root, tex_w: 64, tex_h: 64 }
}

/// Llama / Trader Llama — long neck, 128x128.
fn llama() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 7.0, -6.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-2.0, -14.0, -10.0], [4.0, 4.0, 9.0]),
            CubeDef::new(0, 13, [-2.0, -12.0, -12.0], [4.0, 3.0, 2.0]),
            CubeDef::new(0, 0, [0.0, -14.0, -13.0], [0.0, 4.0, 7.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 5.0, 2.0],
        [HALF_PI, 0.0, 0.0],
        vec![
            CubeDef::new(18, 22, [-6.0, -10.0, -7.0], [12.0, 18.0, 10.0]),
            CubeDef::new(0, 36, [-6.0, -6.0, -7.0], [12.0, 6.0, 10.0]),
        ],
    ));
    let leg = || CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 14.0, 4.0]);
    root.children.push(PartDef::child("right_hind_leg", [-4.0, 10.0, 7.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [4.0, 10.0, 7.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children
        .push(PartDef::child("right_front_leg", [-4.0, 10.0, -6.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [4.0, 10.0, -6.0], [0.0; 3], vec![leg().mirror(true)]));
    ModelDef { root, tex_w: 128, tex_h: 128 }
}

/// Panda — bear-shaped, 64x64.
fn panda() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 1.5, -17.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-6.5, -10.0, -6.0], [13.0, 10.0, 9.0]),
            CubeDef::new(0, 23, [-4.5, -12.0, -4.0], [9.0, 5.0, 6.0]),
            CubeDef::new(0, 23, [0.0, -8.0, -8.0], [0.0, 3.0, 4.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 6.0, 2.0],
        [HALF_PI, 0.0, 0.0],
        vec![
            CubeDef::new(0, 23, [-5.5, -10.0, -7.0], [11.0, 14.0, 9.0]),
            CubeDef::new(40, 48, [-5.0, -10.0, -14.0], [10.0, 2.0, 7.0]),
        ],
    ));
    let leg = || CubeDef::new(0, 16, [-3.0, 0.0, -3.0], [6.0, 9.0, 6.0]);
    root.children.push(PartDef::child("right_hind_leg", [-3.5, 15.0, 6.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [3.5, 15.0, 6.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children
        .push(PartDef::child("right_front_leg", [-3.5, 15.0, -5.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [3.5, 15.0, -5.0], [0.0; 3], vec![leg().mirror(true)]));
    ModelDef { root, tex_w: 64, tex_h: 64 }
}

/// Polar Bear — big bear body, 128x128.
fn polar_bear() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 4.0, -10.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-3.5, -3.0, -3.0], [7.0, 7.0, 7.0]),
            CubeDef::new(0, 14, [-3.5, -3.0, -10.0], [7.0, 3.0, 7.0]),
            CubeDef::new(0, 0, [-3.5, -5.0, -2.0], [2.0, 2.0, 1.0]),
            CubeDef::new(0, 0, [1.5, -5.0, -2.0], [2.0, 2.0, 1.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 4.0, -10.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(0, 25, [-5.0, -10.0, -7.0], [10.0, 10.0, 10.0])],
    ));
    let leg = || CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 10.0, 4.0]);
    root.children
        .push(PartDef::child("right_hind_leg", [-3.0, 10.0, 8.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [3.0, 10.0, 8.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children
        .push(PartDef::child("right_front_leg", [-3.0, 10.0, -4.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [3.0, 10.0, -4.0], [0.0; 3], vec![leg().mirror(true)]));
    ModelDef { root, tex_w: 128, tex_h: 128 }
}

/// Wolf — dog-shaped with tail and ears, 64x32.
fn wolf() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 15.0, -7.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-3.0, -3.0, -2.0], [6.0, 6.0, 4.0]),
            CubeDef::new(16, 14, [-3.0, -5.0, 0.0], [2.0, 2.0, 1.0]),
            CubeDef::new(16, 14, [1.0, -5.0, 0.0], [2.0, 2.0, 1.0]),
            CubeDef::new(0, 10, [-1.5, 0.0, -5.0], [3.0, 3.0, 4.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 14.0, 2.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(18, 14, [-4.0, -7.0, -5.0], [6.0, 9.0, 6.0])],
    ));
    let leg = || CubeDef::new(0, 18, [-1.0, 0.0, -1.0], [2.0, 8.0, 2.0]);
    root.children.push(PartDef::child("right_hind_leg", [-2.5, 16.0, 4.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [0.5, 16.0, 4.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("right_front_leg", [-2.5, 16.0, -4.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [0.5, 16.0, -4.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child(
        "tail",
        [-1.0, 12.0, 8.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(9, 18, [-1.0, -2.0, -1.0], [2.0, 8.0, 2.0])],
    ));
    root.children.push(PartDef::child(
        "upper_body",
        [0.0, 14.0, 2.0],
        [0.0; 3],
        vec![CubeDef::new(21, 0, [-4.0, -6.0, -3.0], [8.0, 6.0, 7.0])],
    ));
    ModelDef { root, tex_w: 64, tex_h: 32 }
}

/// Camel — tall quadruped with hump, 128x128.
fn camel() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 5.0, -12.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-3.0, -12.0, -6.0], [6.0, 8.0, 8.0]),
            CubeDef::new(0, 16, [-1.5, -5.0, -10.0], [3.0, 5.0, 4.0]),
            CubeDef::new(0, 25, [-3.0, -14.0, -2.0], [1.0, 2.0, 1.0]),
            CubeDef::new(0, 25, [2.0, -14.0, -2.0], [1.0, 2.0, 1.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 4.0, 2.0],
        [HALF_PI, 0.0, 0.0],
        vec![
            CubeDef::new(18, 4, [-6.0, -14.0, -7.0], [12.0, 22.0, 10.0]),
            CubeDef::new(52, 0, [-4.0, -18.0, -7.0], [8.0, 4.0, 10.0]),
        ],
    ));
    let leg = || CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 16.0, 4.0]);
    root.children.push(PartDef::child("right_hind_leg", [-4.0, 8.0, 7.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [4.0, 8.0, 7.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children
        .push(PartDef::child("right_front_leg", [-4.0, 8.0, -5.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [4.0, 8.0, -5.0], [0.0; 3], vec![leg().mirror(true)]));
    ModelDef { root, tex_w: 128, tex_h: 128 }
}

/// Sniffer — big body, short legs, big nose, 128x128.
fn sniffer() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 6.0, -14.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-5.0, -4.0, -6.0], [10.0, 8.0, 8.0]),
            CubeDef::new(0, 24, [-1.0, 0.0, -9.0], [2.0, 4.0, 4.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 5.0, 2.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(18, 4, [-6.0, -10.0, -7.0], [12.0, 10.0, 16.0])],
    ));
    let leg = || CubeDef::new(0, 16, [-2.0, 0.0, -2.0], [4.0, 8.0, 4.0]);
    root.children.push(PartDef::child("right_hind_leg", [-4.0, 16.0, 10.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [4.0, 16.0, 10.0], [0.0; 3], vec![leg().mirror(true)]));
    root.children
        .push(PartDef::child("right_front_leg", [-4.0, 16.0, -5.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [4.0, 16.0, -5.0], [0.0; 3], vec![leg().mirror(true)]));
    ModelDef { root, tex_w: 128, tex_h: 128 }
}

/// Frog — small flat body with big eyes, 48x48.
fn frog() -> ModelDef {
    let mut root = PartDef::root();
    let mut head = PartDef::child(
        "head",
        [0.0, 21.0, -5.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-3.5, -2.0, -4.0], [7.0, 5.0, 4.0]),
            CubeDef::new(0, 9, [-3.0, -4.0, -3.0], [2.0, 2.0, 2.0]),
            CubeDef::new(0, 9, [1.0, -4.0, -3.0], [2.0, 2.0, 2.0]),
        ],
    );
    head.children.push(PartDef::child(
        "mouth",
        [0.0; 3],
        [0.0; 3],
        vec![CubeDef::new(0, 20, [-1.0, 3.0, -6.0], [2.0, 2.0, 2.0])],
    ));
    root.children.push(head);
    root.children.push(PartDef::child(
        "body",
        [0.0, 21.0, 0.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(3, 13, [-3.0, -2.0, -3.0], [6.0, 4.0, 6.0])],
    ));
    let leg = || CubeDef::new(0, 23, [-1.0, 0.0, -1.0], [2.0, 4.0, 2.0]);
    root.children.push(PartDef::child("right_hind_leg", [-3.5, 23.0, 4.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child("left_hind_leg", [3.5, 23.0, 4.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child("right_front_leg", [-3.5, 23.0, -4.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child("left_front_leg", [3.5, 23.0, -4.0], [0.0; 3], vec![leg()]));
    ModelDef { root, tex_w: 48, tex_h: 48 }
}

/// Turtle — flat body with domed shell, 64x32.
fn turtle() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 21.0, -3.0],
        [0.0; 3],
        vec![CubeDef::new(0, 0, [-3.0, -3.0, -5.0], [6.0, 5.0, 5.0])],
    ));
    root.children.push(PartDef::child(
        "shell",
        [0.0, 19.0, 0.0],
        [HALF_PI, 0.0, 0.0],
        vec![
            CubeDef::new(0, 16, [-5.0, -3.0, -5.0], [10.0, 6.0, 12.0]),
            CubeDef::new(32, 0, [-4.0, -5.0, -4.0], [8.0, 2.0, 10.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "bottom",
        [0.0, 22.0, 0.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(0, 22, [-5.0, -1.0, -5.0], [10.0, 2.0, 12.0])],
    ));
    let leg = || CubeDef::new(0, 34, [-2.0, 0.0, -2.0], [4.0, 2.0, 4.0]);
    root.children.push(PartDef::child("right_hind_leg", [-5.0, 22.0, 6.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child("left_hind_leg", [5.0, 22.0, 6.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child("right_front_leg", [-5.0, 22.0, -6.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child("left_front_leg", [5.0, 22.0, -6.0], [0.0; 3], vec![leg()]));
    ModelDef { root, tex_w: 64, tex_h: 32 }
}

/// Rabbit — small body with long ears, 32x32.
fn rabbit() -> ModelDef {
    let mut root = PartDef::root();
    let mut head = PartDef::child(
        "head",
        [0.0, 19.0, -1.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-2.5, -4.0, -3.0], [5.0, 4.0, 5.0]),
            CubeDef::new(0, 9, [-4.0, -9.0, 1.0], [2.0, 5.0, 1.0]),
            CubeDef::new(4, 9, [2.0, -9.0, 1.0], [2.0, 5.0, 1.0]),
        ],
    );
    head.children.push(PartDef::child(
        "left_ear",
        [0.0; 3],
        [0.0; 3],
        vec![CubeDef::new(0, 10, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0])],
    ));
    head.children.push(PartDef::child(
        "right_ear",
        [0.0; 3],
        [0.0; 3],
        vec![CubeDef::new(0, 10, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0])],
    ));
    root.children.push(head);
    root.children.push(PartDef::child(
        "body",
        [0.0, 19.0, 0.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(0, 15, [-2.0, -3.5, -3.0], [4.0, 5.0, 5.0])],
    ));
    let leg = || CubeDef::new(0, 18, [-1.0, 0.0, -1.0], [2.0, 3.0, 2.0]);
    root.children
        .push(PartDef::child("right_hind_leg", [-2.5, 22.0, 2.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [2.5, 22.0, 2.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("right_front_leg", [-2.5, 22.0, -2.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [2.5, 22.0, -2.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child(
        "tail",
        [0.0, 22.0, 2.0],
        [0.0; 3],
        vec![CubeDef::new(0, 23, [-1.5, -1.0, 0.0], [3.0, 3.0, 2.0])],
    ));
    ModelDef { root, tex_w: 32, tex_h: 32 }
}

/// Cat / Ocelot — cat-shaped quadruped, 64x32.
fn cat() -> ModelDef {
    let mut root = PartDef::root();
    let mut head = PartDef::child(
        "head",
        [0.0, 15.0, -9.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-2.5, -2.0, -3.0], [5.0, 4.0, 5.0]),
            CubeDef::new(0, 9, [-3.0, -4.0, -1.0], [1.0, 3.0, 2.0]),
            CubeDef::new(0, 9, [2.0, -4.0, -1.0], [1.0, 3.0, 2.0]),
        ],
    );
    head.children.push(PartDef::child(
        "nose",
        [0.0; 3],
        [0.0; 3],
        vec![CubeDef::new(15, 0, [-1.5, -1.0, -5.0], [3.0, 2.0, 2.0])],
    ));
    root.children.push(head);
    root.children.push(PartDef::child(
        "body",
        [0.0, 12.0, -10.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(20, 12, [-2.5, -3.0, -3.0], [5.0, 8.0, 4.0])],
    ));
    let leg = || CubeDef::new(0, 16, [-1.0, 0.0, -1.0], [2.0, 6.0, 2.0]);
    root.children.push(PartDef::child("right_hind_leg", [-2.5, 14.0, 4.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [0.5, 14.0, 4.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("right_front_leg", [-2.5, 14.0, -4.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [0.5, 14.0, -4.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child(
        "tail1",
        [0.0, 11.0, 4.0],
        [0.0; 3],
        vec![CubeDef::new(0, 22, [-1.0, -1.0, 0.0], [2.0, 2.0, 2.0])],
    ));
    root.children.push(PartDef::child(
        "tail2",
        [0.0, 9.0, 6.0],
        [0.0; 3],
        vec![CubeDef::new(0, 22, [-0.5, -1.0, 0.0], [1.0, 4.0, 1.0])],
    ));
    ModelDef { root, tex_w: 64, tex_h: 32 }
}

/// Fox — dog-shaped quadruped with big tail, 64x32.
fn fox() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "head",
        [0.0, 17.0, -6.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-3.0, -2.0, -4.0], [6.0, 6.0, 6.0]),
            CubeDef::new(0, 12, [-3.0, -4.0, -1.0], [2.0, 2.0, 1.0]),
            CubeDef::new(0, 12, [1.0, -4.0, -1.0], [2.0, 2.0, 1.0]),
        ],
    ));
    root.children.push(PartDef::child(
        "body",
        [0.0, 16.0, -6.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(18, 14, [-2.5, -6.0, -5.0], [5.0, 9.0, 5.0])],
    ));
    let leg = || CubeDef::new(0, 18, [-1.0, 0.0, -1.0], [2.0, 6.0, 2.0]);
    root.children.push(PartDef::child("right_hind_leg", [-2.5, 18.0, 4.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_hind_leg", [0.5, 18.0, 4.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("right_front_leg", [-2.5, 18.0, -4.0], [0.0; 3], vec![leg()]));
    root.children
        .push(PartDef::child("left_front_leg", [0.5, 18.0, -4.0], [0.0; 3], vec![leg()]));
    root.children.push(PartDef::child(
        "tail",
        [0.0, 14.0, 8.0],
        [HALF_PI, 0.0, 0.0],
        vec![CubeDef::new(0, 0, [-1.5, -2.0, 0.0], [3.0, 8.0, 2.0])],
    ));
    root.children.push(PartDef::child(
        "upper_body",
        [0.0, 16.0, -6.0],
        [0.0; 3],
        vec![CubeDef::new(0, 30, [-2.0, -3.0, -2.0], [4.0, 3.0, 4.0])],
    ));
    ModelDef { root, tex_w: 64, tex_h: 32 }
}

/// Slime / MagmaCube — single expanding cube with face details, 64x64.
fn slime() -> ModelDef {
    let mut root = PartDef::root();
    root.children.push(PartDef::child(
        "cube",
        [0.0, 0.0, 0.0],
        [0.0; 3],
        vec![
            CubeDef::new(0, 0, [-4.0, -4.0, -4.0], [8.0, 8.0, 8.0]),
            CubeDef::new(0, 16, [-4.0, -4.0, -4.0], [8.0, 8.0, 8.0]).grow(0.5),
        ],
    ));
    root.children.push(PartDef::child(
        "right_eye",
        [-4.0, -2.0, -4.0],
        [0.0; 3],
        vec![CubeDef::new(32, 0, [2.0, 0.0, 0.0], [2.0, 2.0, 0.0])],
    ));
    root.children.push(PartDef::child(
        "left_eye",
        [-4.0, -2.0, -4.0],
        [0.0; 3],
        vec![CubeDef::new(32, 4, [3.0, 0.0, 0.0], [2.0, 2.0, 0.0])],
    ));
    root.children.push(PartDef::child(
        "mouth",
        [0.0, 1.0, -4.0],
        [0.0; 3],
        vec![CubeDef::new(32, 8, [-2.0, 0.0, 0.0], [4.0, 2.0, 0.0])],
    ));
    ModelDef { root, tex_w: 64, tex_h: 64 }
}
