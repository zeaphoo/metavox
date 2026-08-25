//! Entity rendering — textured, animated Minecraft box models.
//!
//! Replaces the old colored-cube placeholder. Each mob is rendered from its
//! baked `ModelPart` hierarchy (`crate::model`), posed per frame from the
//! entity's `WalkAnim` state, exactly like `LivingEntityRenderer` walks the
//! `PoseStack`. Uses the `entityCutoutNoCull` equivalent (no backface culling,
//! alpha cutout in the shader).

use std::collections::HashMap;

use glam::Mat4;

use crate::mesh::Vertex;
use crate::model::{self, AnimState, BakedModel, ModelKind};
use crate::models;
use metavox_entity::EntityType;

/// White tint (mobs are not tinted); per-face shading is applied in the model.
const WHITE: u32 = u32::from_le_bytes([255, 255, 255, 255]);
/// Red tint for hurt overlay — approximates MC's OverlayTexture row 3 (red, alpha ~70%).
const RED_TINT: u32 = u32::from_le_bytes([255, 160, 160, 255]);
/// Dark gray-brown tint for the flat-color elytra wings (MC elytra texture).
const DARK_WING_TINT: u32 = u32::from_le_bytes([70, 62, 55, 255]);

/// Flat-color shader for the render-layer overlay pass (MC `EyesLayer`,
/// `EnergySwirlLayer`, `CrackinessLayer`, `HumanoidArmorLayer`
/// approximation, `CapeLayer`). The vertex color is the full fragment
/// color — no texture bind — and the pass applies the same linear fog as
/// `entity.wgsl`. Kept inline so the pass needs no new shader file.
const FLAT_OVERLAY_WGSL: &str = r#"
struct CameraUniform {
    view_proj: mat4x4<f32>,
    position: vec4<f32>,
    fog_color: vec4<f32>,
    fog_params: vec4<f32>,
};
@group(0) @binding(0)
var<uniform> camera: CameraUniform;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) texcoord: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) normal: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) world_pos: vec3<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(in.position, 1.0);
    out.color = in.color;
    out.world_pos = in.position;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let dist = length(in.world_pos - camera.position.xyz);
    let fog_start = camera.fog_params.x;
    let fog_end = camera.fog_params.y;
    let fog_factor = clamp((dist - fog_start) / (fog_end - fog_start), 0.0, 1.0);
    let final_color = mix(in.color.rgb, camera.fog_color.rgb, fog_factor);
    return vec4<f32>(final_color, in.color.a);
}
"#;

/// Approximate the MC entity render layers on top of the textured body.
/// MC renders each layer as a separate pass with its own texture/shader
/// mode (additive eyes and charge swirl, armor texture boxes, crack
/// textures); the engine approximates all of them with alpha-blended
/// flat-color boxes on the matching model part (`BakedModel::part_pose`
/// gives the part's world matrix + part-local box). Layers without a data
/// path (cape) stay dormant — see each block.
fn render_layers(
    snap: &crate::snapshot::EntitySnapshot,
    model: &BakedModel,
    poses: &HashMap<&'static str, model::PartPose>,
    mat: &Mat4,
    out: &mut Vec<Vertex>,
    idx: &mut Vec<u32>,
) {
    use metavox_entity::EntityType::*;
    // Texcoords are ignored by the overlay shader; push_flat_box needs a uv.
    let uv_unused = (0.0, 0.0, 1.0, 1.0);

    // MC `EyesLayer`: endermen, spiders, cave spiders, phantoms and wardens
    // get a full-bright white overlay on the head (the eyes texture pass
    // with additive blending). The engine's entity atlas has no eyes
    // textures, so the overlay is the whole head part inflated by 0.02,
    // flat white — full-bright by construction (the overlay pass samples
    // no lightmap). Phantoms use the slime mesh ("cube"), so the lookup
    // falls back head → cube → root.
    if matches!(snap.entity_type, Enderman | Spider | CaveSpider | Phantom | Warden) {
        if let Some((pm, center, half)) = ["head", "cube", "root"]
            .iter()
            .find_map(|n| model.part_pose(poses, mat, n))
        {
            push_flat_box(
                &(pm * Mat4::from_translation(glam::Vec3::from(center))),
                [half[0] + 0.02, half[1] + 0.02, half[2] + 0.02],
                uv_unused,
                WHITE,
                crate::lightmap::FULL_BRIGHT,
                out,
                idx,
            );
        }
    }

    // MC `EnergySwirlLayer`: the charged creeper renders its model again
    // with the swirl texture in additive blend, flashing. Approximation: a
    // translucent blue box on the body part with a slow alpha pulse driven
    // by the entity age.
    if snap.creeper_powered && snap.entity_type == Creeper {
        if let Some((pm, center, half)) = model.part_pose(poses, mat, "body") {
            let pulse = 90.0 + (snap.age_ticks * 0.35).sin() * 40.0;
            let col = u32::from_le_bytes([110, 150, 255, pulse as u8]);
            push_flat_box(
                &(pm * Mat4::from_translation(glam::Vec3::from(center))),
                [half[0] + 0.02, half[1] + 0.02, half[2] + 0.02],
                uv_unused,
                col,
                crate::lightmap::FULL_BRIGHT,
                out,
                idx,
            );
        }
    }

    // MC `CrackinessLayer`: iron golems and turtles show cracks as their
    // health drops. Five crack stages at health ratios 0.96/0.8/0.6/0.4/0.2
    // (MC `IronGolemCrackiness`/turtle use similar health thresholds).
    // Approximation: `stage` dark vertical strips spread across the body
    // width.
    if matches!(snap.entity_type, IronGolem | Turtle) {
        let stage = crack_stage(snap.health, snap.max_health);
        if stage > 0 {
            if let Some((pm, center, half)) = model.part_pose(poses, mat, "body") {
                let dark = u32::from_le_bytes([40, 40, 40, 220]);
                for i in 0..stage {
                    let frac = if stage == 1 {
                        0.0
                    } else {
                        -0.8 + 1.6 * i as f32 / (stage - 1) as f32
                    };
                    let pos = [center[0] + frac * half[0] * 1.4, center[1], center[2]];
                    push_flat_box(
                        &(pm * Mat4::from_translation(glam::Vec3::from(pos))),
                        [0.04, half[1] * 0.85, half[2] * 0.9],
                        uv_unused,
                        dark,
                        crate::lightmap::FULL_BRIGHT,
                        out,
                        idx,
                    );
                }
            }
        }
    }

    // MC `HumanoidArmorLayer`: the player's armor overlays per slot
    // (0=feet, 1=legs, 2=chest, 3=head). The engine has no armor textures
    // in the entity atlas, so each worn slot draws a flat box in the armor
    // material's color over the matching part. Mobs have no equipment
    // (movement.rs sends an empty `armor` vec for non-players), so this
    // runs for players only.
    if snap.is_player && !snap.armor.is_empty() {
        // Helmet over the head.
        if snap.armor.get(3).is_some() {
            if let Some((pm, center, half)) = model.part_pose(poses, mat, "head") {
                let col = armor_color(&snap.armor[3]);
                push_flat_box(
                    &(pm * Mat4::from_translation(glam::Vec3::from(center))),
                    [half[0] + 0.03, half[1] + 0.03, half[2] + 0.03],
                    uv_unused,
                    col,
                    crate::lightmap::FULL_BRIGHT,
                    out,
                    idx,
                );
            }
        }
        // Chestplate over the body.
        if snap.armor.get(2).is_some() {
            if let Some((pm, center, half)) = model.part_pose(poses, mat, "body") {
                let col = armor_color(&snap.armor[2]);
                push_flat_box(
                    &(pm * Mat4::from_translation(glam::Vec3::from(center))),
                    [half[0] + 0.02, half[1] + 0.02, half[2] + 0.02],
                    uv_unused,
                    col,
                    crate::lightmap::FULL_BRIGHT,
                    out,
                    idx,
                );
            }
        }
        // Leggings (slot 1) cover the full legs; boots (slot 0) only the
        // lower half of each leg.
        for slot in [1usize, 0] {
            if snap.armor.get(slot).is_none() {
                continue;
            }
            let col = armor_color(&snap.armor[slot]);
            for leg in ["right_leg", "left_leg"] {
                if let Some((pm, center, half)) = model.part_pose(poses, mat, leg) {
                    let (c, h) = if slot == 1 {
                        (
                            center,
                            [half[0] + 0.02, half[1] + 0.02, half[2] + 0.02],
                        )
                    } else {
                        (
                            [center[0], center[1] - half[1] * 0.5, center[2]],
                            [half[0] + 0.02, half[1] * 0.5 + 0.02, half[2] + 0.02],
                        )
                    };
                    push_flat_box(
                        &(pm * Mat4::from_translation(glam::Vec3::from(c))),
                        h,
                        uv_unused,
                        col,
                        crate::lightmap::FULL_BRIGHT,
                        out,
                        idx,
                    );
                }
            }
        }
    }

    // MC `CapeLayer`: a cape quad behind the shoulders when the player has
    // a cape and the chest slot isn't elytra. The snapshot `cape` flag is
    // always false (capes come from the player's skin — the engine has no
    // cape data path), so this stays dormant until skins land.
    if snap.cape && snap.is_player && !snap.elytra {
        push_flat_box(
            &(*mat * Mat4::from_translation(glam::Vec3::new(0.0, 0.7, -0.48))),
            [0.26, 0.8, 0.02],
            uv_unused,
            u32::from_le_bytes([180, 40, 40, 255]),
            crate::lightmap::FULL_BRIGHT,
            out,
            idx,
        );
    }
}

/// MC `CrackinessLayer` stage: number of health-ratio thresholds passed
/// (0.96/0.8/0.6/0.4/0.2) — 0..5 cracks.
fn crack_stage(health: f32, max_health: f32) -> usize {
    if max_health <= 0.0 {
        return 0;
    }
    let r = health / max_health;
    [0.96, 0.8, 0.6, 0.4, 0.2].iter().filter(|&&t| r < t).count()
}

/// Flat approximation of an armor item's material color (MC armor textures
/// tint each material differently).
fn armor_color(item: &metavox_core::item::ItemId) -> u32 {
    let n = item.0.as_str();
    let (r, g, b) = if n.contains("leather") {
        (163, 100, 61)
    } else if n.contains("iron") {
        (190, 190, 190)
    } else if n.contains("gold") {
        (225, 190, 70)
    } else if n.contains("diamond") {
        (90, 215, 220)
    } else if n.contains("netherite") {
        (80, 74, 70)
    } else if n.contains("chainmail") {
        (120, 120, 125)
    } else if n.contains("turtle") {
        (70, 130, 90)
    } else {
        (150, 150, 150)
    };
    u32::from_le_bytes([r, g, b, 255])
}

/// Push one axis-aligned (in `mat` space) textured box into the vertex
/// buffers. Used for the elytra wings — a flat box scaled by `half`.
fn push_flat_box(
    mat: &Mat4,
    half: [f32; 3],
    uv: (f32, f32, f32, f32),
    color: u32,
    lightmap: u32,
    out: &mut Vec<Vertex>,
    idx: &mut Vec<u32>,
) {
    const CORNERS: [[f32; 3]; 8] = [
        [-1.0, -1.0, -1.0],
        [1.0, -1.0, -1.0],
        [1.0, 1.0, -1.0],
        [-1.0, 1.0, -1.0],
        [-1.0, -1.0, 1.0],
        [1.0, -1.0, 1.0],
        [1.0, 1.0, 1.0],
        [-1.0, 1.0, 1.0],
    ];
    // Six faces, each as a quad of corner indices (+X, -X, +Y, -Y, +Z, -Z).
    const FACES: [[usize; 4]; 6] = [
        [0, 1, 2, 3],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [0, 3, 7, 4],
        [1, 2, 6, 5],
    ];
    let mut base = out.len() as u32;
    for quad in FACES {
        for (i, ci) in quad.iter().enumerate() {
            let c = CORNERS[*ci];
            let p = mat.transform_point3(glam::Vec3::new(
                c[0] * half[0],
                c[1] * half[1],
                c[2] * half[2],
            ));
            // Map the quad corner onto the atlas region (flip v so the
            // texture is upright).
            let (u, v) = match i {
                0 => (uv.0, uv.1),
                1 => (uv.2, uv.1),
                2 => (uv.2, uv.3),
                _ => (uv.0, uv.3),
            };
            out.push(Vertex {
                position: [p.x, p.y, p.z],
                texcoord: [u, v],
                color,
                normal: 0,
                lightmap,
            });
        }
        idx.push(base);
        idx.push(base + 1);
        idx.push(base + 2);
        idx.push(base);
        idx.push(base + 2);
        idx.push(base + 3);
        base += 4;
    }
}

/// Per-mob render scale — mirrors each renderer's `scale()` override (most
/// are 1.0; MC `AvatarRenderer.scale()` shrinks the player to 0.9375).
fn mob_scale(t: EntityType) -> f32 {
    if t == EntityType::Player {
        0.9375
    } else {
        1.0
    }
}

/// GPU resources for rendering entities.
pub struct EntityPipeline {
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: Option<wgpu::Buffer>,
    index_buffer: Option<wgpu::Buffer>,
    vertex_capacity: usize,
    index_capacity: usize,
    index_count: u32,

    // Separate buffers for item entities (drawn with block atlas).
    item_vertex_buffer: Option<wgpu::Buffer>,
    item_index_buffer: Option<wgpu::Buffer>,
    item_vertex_capacity: usize,
    item_index_capacity: usize,
    item_index_count: u32,

    // MC render-layer overlays (EyesLayer, EnergySwirlLayer,
    // CrackinessLayer, HumanoidArmorLayer, CapeLayer): flat-color boxes
    // drawn with the overlay pipeline after the textured body.
    overlay_pipeline: wgpu::RenderPipeline,
    overlay_vertex_buffer: Option<wgpu::Buffer>,
    overlay_index_buffer: Option<wgpu::Buffer>,
    overlay_vertex_capacity: usize,
    overlay_index_capacity: usize,
    overlay_index_count: u32,

    /// Baked models keyed by entity type.
    models: HashMap<EntityType, (ModelKind, BakedModel)>,
    /// Atlas UV region per entity type.
    uvs: HashMap<EntityType, (f32, f32, f32, f32)>,
}

impl EntityPipeline {
    pub fn new(
        device: &wgpu::Device,
        config_format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
        atlas_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("entity"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/entity.wgsl"
            ))),
        });

        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("entity_layout"),
                bind_group_layouts: &[camera_bgl, atlas_bgl],
                push_constant_ranges: &[],
            });

        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("entity_pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_main",
                    buffers: &[Vertex::LAYOUT],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: "fs_main",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    // MC renders entities with entityCutoutNoCull — no culling.
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        let overlay_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("entity_overlay"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(FLAT_OVERLAY_WGSL)),
        });
        let overlay_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("entity_overlay_layout"),
            bind_group_layouts: &[camera_bgl],
            push_constant_ranges: &[],
        });
        // Flat-color overlay: vertex color is the fragment color; alpha
        // blending lets the translucent charge swirl composite over the
        // textured body. Depth test LessEqual with no depth write (the
        // overlays are inflated ~0.02 over the body, so they win the test).
        let overlay_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("entity_overlay_pipeline"),
                layout: Some(&overlay_layout),
                vertex: wgpu::VertexState {
                    module: &overlay_shader,
                    entry_point: "vs_main",
                    buffers: &[Vertex::LAYOUT],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &overlay_shader,
                    entry_point: "fs_main",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config_format,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::SrcAlpha,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::SrcAlpha,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        // Bake every mob model once.
        let mut baked = HashMap::new();
        for t in [
            EntityType::Player,
            EntityType::Cow,
            EntityType::Pig,
            EntityType::Sheep,
            EntityType::Chicken,
            EntityType::Zombie,
            EntityType::Skeleton,
            EntityType::Spider,
            EntityType::Creeper,
        ] {
            if let Some(def) = models::mob_def(t) {
                baked.insert(t, (def.kind, def.def.bake()));
            }
        }

        // Simple cube for item entities (rendered at 0.25 scale with bob/spin).
        let item_def = crate::model::ModelDef {
            root: {
                let mut root = crate::model::PartDef::root();
                root.cubes.push(crate::model::CubeDef::new(0, 0, [-8.0, -8.0, -8.0], [16.0, 16.0, 16.0]));
                root
            },
            tex_w: 64,
            tex_h: 64,
        };
        baked.insert(EntityType::Item, (ModelKind::Humanoid, item_def.bake()));

        Self {
            pipeline,
            vertex_buffer: None,
            index_buffer: None,
            vertex_capacity: 0,
            index_capacity: 0,
            index_count: 0,
            item_vertex_buffer: None,
            item_index_buffer: None,
            item_vertex_capacity: 0,
            item_index_capacity: 0,
            item_index_count: 0,
            overlay_pipeline,
            overlay_vertex_buffer: None,
            overlay_index_buffer: None,
            overlay_vertex_capacity: 0,
            overlay_index_capacity: 0,
            overlay_index_count: 0,
            models: baked,
            uvs: HashMap::new(),
        }
    }

    /// Set the per-mob atlas UV regions (called when the entity atlas is built).
    pub fn set_uvs(&mut self, uvs: HashMap<EntityType, (f32, f32, f32, f32)>) {
        self.uvs = uvs;
    }

    /// Update entity vertices from render snapshots. `light_fn` maps a world
    /// position to a packed lightmap uv2 (same layout as chunk vertices).
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        snaps: &[crate::snapshot::EntitySnapshot],
        alpha: f64,
        third_person: bool,
        light_fn: &dyn Fn(f32, f32, f32) -> u32,
    ) {
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut item_vertices: Vec<Vertex> = Vec::new();
        let mut item_indices: Vec<u32> = Vec::new();
        // MC render-layer overlays (eyes/charge/cracks/armor/cape).
        let mut overlay_vertices: Vec<Vertex> = Vec::new();
        let mut overlay_indices: Vec<u32> = Vec::new();

        for snap in snaps {
            // Skip player in first person (camera is at player's eyes).
            if snap.entity_type == EntityType::Player && !third_person {
                continue;
            }
            let Some((kind, model)) = self.models.get(&snap.entity_type) else {
                continue;
            };

            // Skip entities that finished their death animation.
            if snap.death_time >= 20.0 {
                continue;
            }

            let anim_state = AnimState {
                walk_pos: snap.walk_pos,
                walk_speed: snap.walk_speed,
                attack_time: snap.attack_time,
                head_yaw_deg: 0.0,
                head_pitch_deg: 0.0,
                flap: 0.0,
                flap_speed: 0.0,
                hurt_time: snap.hurt_time,
                death_time: snap.death_time,
                age_ticks: snap.age_ticks,
                crouching: snap.crouching,
                swim_amount: snap.swim_amount,
            };

            let poses = model::compute_pose(*kind, &anim_state);
            let pos = snap.lerped_pos(alpha);
            // MC lights entities from the block at their eye position; sample
            // at the torso center instead (good enough for the lightmap).
            let lightmap = light_fn(pos[0] as f32, pos[1] as f32 + 0.5, pos[2] as f32);

            // Item entities: bob + spin, rendered with block atlas.
            if snap.entity_type == EntityType::Item {
                let uv = (snap.item_block_uv[0], snap.item_block_uv[1], snap.item_block_uv[2], snap.item_block_uv[3]);
                let age = snap.item_age;
                let bob = (age / 10.0 + snap.item_bob).sin() * 0.1 + 0.1;
                let spin = age / 20.0 + snap.item_bob;
                let mat = glam::Mat4::from_translation(glam::Vec3::new(
                    pos[0] as f32,
                    pos[1] as f32 + bob,
                    pos[2] as f32,
                )) * glam::Mat4::from_rotation_y(spin)
                    * glam::Mat4::from_scale(glam::Vec3::splat(0.25));
                model.collect(&poses, &mat, uv, WHITE, lightmap, &mut item_vertices, &mut item_indices);
                continue;
            }

            // Mobs use their entity atlas entry.
            let uv = match self.uvs.get(&snap.entity_type) {
                Some(&uv) => uv,
                None => continue,
            };

            // Creeper swell: scale up + white flash. Baby mobs render at
            // `MobDef.baby_scale` (MC `LivingEntity.getScale`).
            let mut scale = mob_scale(snap.entity_type) * snap.scale();
            let mut color = if snap.hurt_time > 0.0 { RED_TINT } else { WHITE };
            if snap.entity_type == EntityType::Creeper {
                if snap.swell > 0.0 {
                    scale *= 1.0 + snap.swell * 0.5;
                    let flash = (snap.swell * 255.0) as u8;
                    color = u32::from_le_bytes([255, 255 - (255 - flash) / 2, 255 - (255 - flash) / 2, 255]);
                }
            }

            let mut mat = if let Some(facing) = snap.sleeping {
                // MC `LivingEntityRenderer.submit` + `setupRotations` sleeping
                // branch: translate(−step·(eyeHeight−0.1)) · S · YP(sleepDir) ·
                // ZP(90) · YP(270) on top of the standard flip.
                let f3: f32 = match facing {
                    0 => 270.0, // NORTH
                    1 => 90.0,  // SOUTH
                    2 => 0.0,   // WEST
                    _ => 180.0, // EAST
                };
                let (sx, sz): (i32, i32) = match facing {
                    0 => (0, -1),
                    1 => (0, 1),
                    2 => (-1, 0),
                    _ => (1, 0),
                };
                Mat4::from_translation(glam::Vec3::new(
                    pos[0] as f32 - sx as f32 * 1.52,
                    pos[1] as f32,
                    pos[2] as f32 - sz as f32 * 1.52,
                ))
                    * Mat4::from_scale(glam::Vec3::splat(scale))
                    * Mat4::from_rotation_y(270.0_f32.to_radians())
                    * Mat4::from_rotation_z(90.0_f32.to_radians())
                    * Mat4::from_rotation_y(f3.to_radians())
                    * Mat4::from_scale(glam::Vec3::new(-1.0, -1.0, 1.0))
                    * Mat4::from_translation(glam::Vec3::new(0.0, -1.501, 0.0))
            } else {
                model::entity_matrix(
                    [pos[0] as f32, pos[1] as f32, pos[2] as f32],
                    scale,
                    snap.body_rot,
                )
            };

            // Death fall-over: MC formula sqrt(clamp((deathTime-1)/20*1.6, 0, 1)) * 90°.
            if snap.death_time > 0.0 {
                let progress = (((snap.death_time - 1.0) / 20.0 * 1.6).max(0.0)).sqrt().min(1.0);
                let death_rot = progress * std::f32::consts::FRAC_PI_2;
                mat = mat * glam::Mat4::from_rotation_z(death_rot);
            }

            model.collect(&poses, &mat, uv, color, lightmap, &mut vertices, &mut indices);

            // Elytra wings (MC `ElytraLayer`): two flat boxes behind the
            // shoulders when the chest slot holds `minecraft:elytra`. The
            // elytra texture is not in the entity atlas, so the wings are a
            // dark-tinted flat-color approximation of the vanilla model.
            // `elytra_flying` (falling fast — `isFallFlying` proxy) pitches
            // the wings with the glide pose.
            if snap.elytra && snap.entity_type == EntityType::Player {
                let mut wing_mat = mat;
                if snap.elytra_flying {
                    wing_mat = wing_mat * glam::Mat4::from_rotation_x(-1.2);
                }
                // Left wing (mirrored by the entity matrix flip).
                for side in [-1.0f32, 1.0] {
                    let wing = wing_mat
                        * glam::Mat4::from_translation(glam::Vec3::new(side * 0.6, 0.7, -0.45))
                        * glam::Mat4::from_rotation_y(side * 0.25);
                    push_flat_box(
                        &wing,
                        [0.32, 0.03, 0.9],
                        uv,
                        DARK_WING_TINT,
                        lightmap,
                        &mut vertices,
                        &mut indices,
                    );
                }
            }

            // MC render layers (EyesLayer, EnergySwirlLayer,
            // CrackinessLayer, HumanoidArmorLayer, CapeLayer) — flat-color
            // overlays submitted after the textured body.
            render_layers(snap, model, &poses, &mat, &mut overlay_vertices, &mut overlay_indices);
        }

        if indices.is_empty() {
            self.index_count = 0;
            self.overlay_index_count = 0;
            return;
        }

        // Grow buffers as needed.
        if vertices.len() > self.vertex_capacity {
            self.vertex_capacity = vertices.len().next_power_of_two();
            self.vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("entity_vtx"),
                size: (self.vertex_capacity * std::mem::size_of::<Vertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if indices.len() > self.index_capacity {
            self.index_capacity = indices.len().next_power_of_two();
            self.index_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("entity_idx"),
                size: (self.index_capacity * 4) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }

        if let Some(vb) = &self.vertex_buffer {
            queue.write_buffer(vb, 0, bytemuck::cast_slice(&vertices));
        }
        if let Some(ib) = &self.index_buffer {
            queue.write_buffer(ib, 0, bytemuck::cast_slice(&indices));
        }
        self.index_count = indices.len() as u32;

        // Upload item buffers (drawn separately with block atlas).
        if item_indices.is_empty() {
            self.item_index_count = 0;
        } else {
            if item_vertices.len() > self.item_vertex_capacity {
                self.item_vertex_capacity = item_vertices.len().next_power_of_two();
                self.item_vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("item_vtx"),
                    size: (self.item_vertex_capacity * std::mem::size_of::<Vertex>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            if item_indices.len() > self.item_index_capacity {
                self.item_index_capacity = item_indices.len().next_power_of_two();
                self.item_index_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("item_idx"),
                    size: (self.item_index_capacity * 4) as u64,
                    usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            if let Some(vb) = &self.item_vertex_buffer {
                queue.write_buffer(vb, 0, bytemuck::cast_slice(&item_vertices));
            }
            if let Some(ib) = &self.item_index_buffer {
                queue.write_buffer(ib, 0, bytemuck::cast_slice(&item_indices));
            }
            self.item_index_count = item_indices.len() as u32;
        }

        // Upload overlay buffers (MC render layers — drawn with the
        // flat-color overlay pipeline).
        if overlay_indices.is_empty() {
            self.overlay_index_count = 0;
        } else {
            if overlay_vertices.len() > self.overlay_vertex_capacity {
                self.overlay_vertex_capacity = overlay_vertices.len().next_power_of_two();
                self.overlay_vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("overlay_vtx"),
                    size: (self.overlay_vertex_capacity * std::mem::size_of::<Vertex>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            if overlay_indices.len() > self.overlay_index_capacity {
                self.overlay_index_capacity = overlay_indices.len().next_power_of_two();
                self.overlay_index_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("overlay_idx"),
                    size: (self.overlay_index_capacity * 4) as u64,
                    usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            if let Some(vb) = &self.overlay_vertex_buffer {
                queue.write_buffer(vb, 0, bytemuck::cast_slice(&overlay_vertices));
            }
            if let Some(ib) = &self.overlay_index_buffer {
                queue.write_buffer(ib, 0, bytemuck::cast_slice(&overlay_indices));
            }
            self.overlay_index_count = overlay_indices.len() as u32;
        }
    }

    /// Draw all entities.
    pub fn draw<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        camera_bg: &'a wgpu::BindGroup,
        atlas_bg: Option<&'a wgpu::BindGroup>,
    ) {
        if self.index_count == 0 {
            return;
        }
        let (Some(vb), Some(ib), Some(atlas_bg)) =
            (&self.vertex_buffer, &self.index_buffer, atlas_bg)
        else {
            return;
        };
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        render_pass.set_bind_group(1, atlas_bg, &[]);
        render_pass.set_vertex_buffer(0, vb.slice(..));
        render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..self.index_count, 0, 0..1);
    }

    /// Draw item entities with the block atlas.
    pub fn draw_items<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        camera_bg: &'a wgpu::BindGroup,
        block_atlas_bg: Option<&'a wgpu::BindGroup>,
    ) {
        if self.item_index_count == 0 {
            return;
        }
        let (Some(vb), Some(ib), Some(atlas_bg)) =
            (&self.item_vertex_buffer, &self.item_index_buffer, block_atlas_bg)
        else {
            return;
        };
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        render_pass.set_bind_group(1, atlas_bg, &[]);
        render_pass.set_vertex_buffer(0, vb.slice(..));
        render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..self.item_index_count, 0, 0..1);
    }

    /// Draw the render-layer overlays (MC `EyesLayer`, `EnergySwirlLayer`,
    /// `CrackinessLayer`, `HumanoidArmorLayer`, `CapeLayer`): flat-color
    /// boxes with the overlay pipeline (camera bind group only).
    pub fn draw_overlays<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        camera_bg: &'a wgpu::BindGroup,
    ) {
        if self.overlay_index_count == 0 {
            return;
        }
        let (Some(vb), Some(ib)) = (&self.overlay_vertex_buffer, &self.overlay_index_buffer)
        else {
            return;
        };
        render_pass.set_pipeline(&self.overlay_pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        render_pass.set_vertex_buffer(0, vb.slice(..));
        render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..self.overlay_index_count, 0, 0..1);
    }
}

// ── Sign text (MC `SignRenderer.renderSignText`) ──────────────────────────

/// One sign to draw text on: block position (the block's min corner),
/// board yaw in degrees (MC `ROTATION × 22.5°`, 0 = facing south), whether
/// the board hangs (oak_hanging_sign) or stands (oak_sign), and the sign's
/// 4 text lines. Collected client-side from the snapshot's `sign_texts` +
/// the block state at each position.
pub struct SignInstance {
    pub pos: [f32; 3],
    pub yaw_deg: f32,
    pub hanging: bool,
    pub lines: [String; 4],
}

/// GPU resources for the sign text pass (MC `SignRenderer.renderSignText`):
/// per-frame glyph quads drawn on the sign board's front face, sampled from
/// the font glyph atlas (`assets/minecraft/textures/font/ascii.png`, see
/// [`crate::texture::GlyphSheet`]). Mirrors the block-highlight's dynamic
/// per-frame draw path.
pub struct SignTextPipeline {
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: Option<wgpu::Buffer>,
    index_buffer: Option<wgpu::Buffer>,
    vertex_capacity: usize,
    index_capacity: usize,
    index_count: u32,
}

impl SignTextPipeline {
    pub fn new(
        device: &wgpu::Device,
        config_format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
        atlas_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        // Reuses the entity shader (`../shaders/entity.wgsl`): texture
        // sample + alpha cutout (isolates the white glyph ink on the
        // transparent sheet) + linear fog, with the glyph atlas as the
        // texture bind group — same layout as the mob pipeline.
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sign_text"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/entity.wgsl"
            ))),
        });
        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("sign_text_layout"),
                bind_group_layouts: &[camera_bgl, atlas_bgl],
                push_constant_ranges: &[],
            });
        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("sign_text_pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_main",
                    buffers: &[Vertex::LAYOUT],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: "fs_main",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });
        Self {
            pipeline,
            vertex_buffer: None,
            index_buffer: None,
            vertex_capacity: 0,
            index_capacity: 0,
            index_count: 0,
        }
    }

    /// Rebuild the glyph-quad geometry for the given signs and upload it.
    ///
    /// Layout math (mirrors MC `AbstractSignRenderer` 1.21.11):
    /// - `translateSignText` scales by `0.015625 × textRenderScale` where
    ///   `textRenderScale = 0.6666667` (`SignRenderer`), so one font pixel
    ///   is `1/96` of a block.
    /// - The default font advances 6 px per char and cells are 8×8 px →
    ///   advance 0.0625, glyph cell 0.0833 blocks.
    /// - Lines sit at `y = i*10 − 20` px relative to the board center
    ///   (`i * textLineHeight − 4*textLineHeight/2`, line height 10), i.e.
    ///   0.1042 blocks apart.
    /// - The engine's synthetic boards (`state_models.rs`) are 14×10×2 px
    ///   with the front face at z = 9/16 = 0.5625 (ROTATION 0 faces south,
    ///   matching MC `Direction.fromYRot(0)`); MC's `TEXT_OFFSET.z` 0.0467
    ///   vs the board front 0.0417 puts the text ~0.005 in front → z =
    ///   0.5675. Board centers: standing y 1..11 px → 0.375; hanging
    ///   y 3..13 px → 0.5.
    /// - The board (and text) rotate by `yaw` around the block center
    ///   (0.5, 0.5, 0.5) — the synthetic models' pivot.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        signs: &[SignInstance],
        char_uvs: &[[f32; 4]; 256],
    ) {
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();

        let px = 0.015625 * 0.6666667; // font pixel → block (1/96)
        let advance = 6.0 * px; // MC default font advance
        let glyph = 8.0 * px; // glyph cell
        let z = 0.5625 + 0.005; // text plane, in front of the board face

        for sign in signs {
            let bcy = if sign.hanging { 0.5 } else { 0.375 };
            let yaw = sign.yaw_deg.to_radians();
            let (sin, cos) = yaw.sin_cos();
            let cx = sign.pos[0] + 0.5;
            let cz = sign.pos[2] + 0.5;
            let rz = z - cz; // text-plane offset from the rotation pivot
            for (li, line) in sign.lines.iter().enumerate().take(4) {
                let width = line.chars().count() as f32 * advance;
                let ly = sign.pos[1] + bcy + (li as f32 * 10.0 - 20.0) * px;
                for (ci, ch) in line.chars().enumerate() {
                    let g = (ch as u32) as usize;
                    let g = if g < 256 { g } else { 63 }; // '?' for non-ascii
                    let (u0, v0, u1, v1) = (
                        char_uvs[g][0], char_uvs[g][1], char_uvs[g][2], char_uvs[g][3],
                    );
                    // Char center offset from the pivot, x-centered on the
                    // line; corners are ±glyph/2 around it.
                    let rx0 = ci as f32 * advance - width / 2.0 - glyph / 2.0;
                    let rx1 = rx0 + glyph;
                    let h = glyph / 2.0;
                    // (dx, dy, u, v) for the 4 quad corners; +y is up in
                    // world space and v0 is the glyph cell's top row, so the
                    // glyph reads upright on the board.
                    let corners = [
                        (rx0, ly + h, u0, v0),
                        (rx1, ly + h, u1, v0),
                        (rx1, ly - h, u1, v1),
                        (rx0, ly - h, u0, v1),
                    ];
                    let base = vertices.len() as u32;
                    for (dx, dy, u, v) in corners {
                        let wx = cx + dx * cos - rz * sin;
                        let wz = cz + dx * sin + rz * cos;
                        vertices.push(Vertex {
                            position: [wx, dy, wz],
                            texcoord: [u, v],
                            color: WHITE,
                            normal: 0,
                            lightmap: crate::lightmap::FULL_BRIGHT,
                        });
                    }
                    indices.extend_from_slice(&[
                        base, base + 1, base + 2, base, base + 2, base + 3,
                    ]);
                }
            }
        }

        if indices.is_empty() {
            self.index_count = 0;
            return;
        }
        if vertices.len() > self.vertex_capacity {
            self.vertex_capacity = vertices.len().next_power_of_two();
            self.vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sign_text_vtx"),
                size: (self.vertex_capacity * std::mem::size_of::<Vertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if indices.len() > self.index_capacity {
            self.index_capacity = indices.len().next_power_of_two();
            self.index_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sign_text_idx"),
                size: (self.index_capacity * 4) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(vb) = &self.vertex_buffer {
            queue.write_buffer(vb, 0, bytemuck::cast_slice(&vertices));
        }
        if let Some(ib) = &self.index_buffer {
            queue.write_buffer(ib, 0, bytemuck::cast_slice(&indices));
        }
        self.index_count = indices.len() as u32;
    }

    /// Draw the sign text with the glyph atlas as the texture bind group.
    pub fn draw<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        camera_bg: &'a wgpu::BindGroup,
        glyph_atlas_bg: &'a wgpu::BindGroup,
    ) {
        if self.index_count == 0 {
            return;
        }
        let (Some(vb), Some(ib)) = (&self.vertex_buffer, &self.index_buffer) else {
            return;
        };
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        render_pass.set_bind_group(1, glyph_atlas_bg, &[]);
        render_pass.set_vertex_buffer(0, vb.slice(..));
        render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..self.index_count, 0, 0..1);
    }
}

/// One dynamic animated block to draw (MC `LevelRenderer` piston animation
/// + door swing overlay): a box of `size` at `pos` (block min corner),
/// rotated `yaw_deg` around the vertical axis through `pivot` (world coords;
/// the door's hinge edge), textured with the block atlas `uv` rect and
/// tinted `color`. Pistons use a full 1³ cube with yaw 0 — the instance is
/// generic so the same pipeline serves both the piston lerp (translation)
/// and the door/trapdoor swing (rotation about the hinge).
pub struct AnimBlockInstance {
    /// Block min corner in world units.
    pub pos: [f32; 3],
    /// Box size in block units (1 = full cube; door/trapdoor panels are
    /// 3/16 thick).
    pub size: [f32; 3],
    /// Rotation about the X axis through `pivot`, degrees (trapdoor swing:
    /// the slab rotates about the hinge edge opposite FACING).
    pub pitch_deg: f32,
    /// Rotation about the Z axis through `pivot`, degrees (trapdoor swing
    /// for west/east facings, whose hinge line runs along Z).
    pub roll_deg: f32,
    /// Rotation about the Y axis through `pivot`, degrees (door swing).
    pub yaw_deg: f32,
    /// Rotation pivot in world coords — the hinge edge for doors /
    /// trapdoors.
    pub pivot: [f32; 3],
    /// Atlas UV rect [u0, v0, u1, v1] for the block's texture.
    pub uv: [f32; 4],
    /// Tint (RGBA, little-endian u32) multiplied with the texture sample.
    pub color: u32,
}

/// GPU resources for the animated-block pass (pistons + door/trapdoor
/// swings): per-frame box geometry built on the CPU and drawn through the
/// entity shader with the block atlas — the same dynamic path as the sign
/// text and the block highlight.
pub struct AnimBlockPipeline {
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: Option<wgpu::Buffer>,
    index_buffer: Option<wgpu::Buffer>,
    vertex_capacity: usize,
    index_capacity: usize,
    index_count: u32,
}

impl AnimBlockPipeline {
    pub fn new(
        device: &wgpu::Device,
        config_format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
        atlas_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        // Reuses the entity shader (`../shaders/entity.wgsl`): texture
        // sample + alpha cutout + linear fog, with the block atlas as the
        // texture bind group — same layout as the sign-text pipeline.
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("anim_block"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/entity.wgsl"
            ))),
        });
        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("anim_block_layout"),
                bind_group_layouts: &[camera_bgl, atlas_bgl],
                push_constant_ranges: &[],
            });
        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("anim_block_pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_main",
                    buffers: &[Vertex::LAYOUT],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: "fs_main",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });
        Self {
            pipeline,
            vertex_buffer: None,
            index_buffer: None,
            vertex_capacity: 0,
            index_capacity: 0,
            index_count: 0,
        }
    }

    /// Build box geometry for the given instances (6 faces × 4 corners,
    /// rotated about each instance's hinge pivot) and upload it.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        instances: &[AnimBlockInstance],
    ) {
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        // Six outward-facing quad faces; per-face UVs follow the corner
        // order (v0 at the top corner).
        let faces: [([usize; 4], [f32; 2]); 6] = [
            // +Y (up)
            ([0, 1, 2, 3], [0.0, 1.0]),
            // -Y (down)
            ([7, 6, 5, 4], [0.0, 1.0]),
            // +Z (south)
            ([4, 5, 1, 0], [0.0, 1.0]),
            // -Z (north)
            ([6, 7, 3, 2], [0.0, 1.0]),
            // +X (east)
            ([5, 6, 2, 1], [0.0, 1.0]),
            // -X (west)
            ([7, 4, 0, 3], [0.0, 1.0]),
        ];
        for inst in instances {
            let (sx, sy, sz) = (inst.size[0], inst.size[1], inst.size[2]);
            // Local box corners (block units from the min corner).
            let corners: [[f32; 3]; 8] = [
                [0.0, 0.0, 0.0],
                [sx, 0.0, 0.0],
                [sx, 0.0, sz],
                [0.0, 0.0, sz],
                [0.0, sy, 0.0],
                [sx, sy, 0.0],
                [sx, sy, sz],
                [0.0, sy, sz],
            ];
            let (yaw_sin, yaw_cos) = inst.yaw_deg.to_radians().sin_cos();
            let (pitch_sin, pitch_cos) = inst.pitch_deg.to_radians().sin_cos();
            let (roll_sin, roll_cos) = inst.roll_deg.to_radians().sin_cos();
            let (px, py, pz) = (inst.pivot[0], inst.pivot[1], inst.pivot[2]);
            let to_world = |c: [f32; 3]| -> [f32; 3] {
                // Roll (Z axis — west/east trapdoor hinge), then pitch
                // (X axis — north/south trapdoor hinge), then yaw (Y axis
                // — door hinge).
                let x0 = inst.pos[0] + c[0];
                let y0 = inst.pos[1] + c[1];
                let z0 = inst.pos[2] + c[2];
                let x1 = px + (x0 - px) * roll_cos - (y0 - py) * roll_sin;
                let y1 = py + (x0 - px) * roll_sin + (y0 - py) * roll_cos;
                let z1 = z0;
                let y2 = py + (y1 - py) * pitch_cos - (z1 - pz) * pitch_sin;
                let z2 = pz + (y1 - py) * pitch_sin + (z1 - pz) * pitch_cos;
                [
                    px + (x1 - px) * yaw_cos - (z2 - pz) * yaw_sin,
                    y2,
                    pz + (x1 - px) * yaw_sin + (z2 - pz) * yaw_cos,
                ]
            };
            let world: Vec<[f32; 3]> = corners.iter().map(|&c| to_world(c)).collect();
            let (u0, v0, u1, v1) = (inst.uv[0], inst.uv[1], inst.uv[2], inst.uv[3]);
            let base = vertices.len() as u32;
            for (quad, v_orient) in faces {
                for (i, &ci) in quad.iter().enumerate() {
                    let (u, v) = match i {
                        0 => (u0, v0),
                        1 => (u1, v0),
                        2 => (u1, v1),
                        _ => (u0, v1),
                    };
                    let _ = v_orient; // per-face v-flip is a no-op for the block rect
                    vertices.push(Vertex {
                        position: world[ci],
                        texcoord: [u, v],
                        color: inst.color,
                        normal: 0,
                        lightmap: crate::lightmap::FULL_BRIGHT,
                    });
                }
                let b = base + vertices.len() as u32 - 4;
                indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
            }
        }

        if indices.is_empty() {
            self.index_count = 0;
            return;
        }
        if vertices.len() > self.vertex_capacity {
            self.vertex_capacity = vertices.len().next_power_of_two();
            self.vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("anim_block_vtx"),
                size: (self.vertex_capacity * std::mem::size_of::<Vertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if indices.len() > self.index_capacity {
            self.index_capacity = indices.len().next_power_of_two();
            self.index_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("anim_block_idx"),
                size: (self.index_capacity * 4) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(vb) = &self.vertex_buffer {
            queue.write_buffer(vb, 0, bytemuck::cast_slice(&vertices));
        }
        if let Some(ib) = &self.index_buffer {
            queue.write_buffer(ib, 0, bytemuck::cast_slice(&indices));
        }
        self.index_count = indices.len() as u32;
    }

    /// Draw the animated blocks with the block atlas as the texture bind
    /// group.
    pub fn draw<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        camera_bg: &'a wgpu::BindGroup,
        atlas_bg: &'a wgpu::BindGroup,
    ) {
        if self.index_count == 0 {
            return;
        }
        let (Some(vb), Some(ib)) = (&self.vertex_buffer, &self.index_buffer) else {
            return;
        };
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        render_pass.set_bind_group(1, atlas_bg, &[]);
        render_pass.set_vertex_buffer(0, vb.slice(..));
        render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..self.index_count, 0, 0..1);
    }
}
