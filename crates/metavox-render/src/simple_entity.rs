//! Flat-color rendering for entities that have no textured model in the
//! engine: projectiles (arrows, fireballs, tridents, potions...), vehicles
//! (boats, minecarts), armor stands, item frames/paintings, leash knots and
//! a few misc entities. MC renders each of these with a dedicated renderer
//! (`ArrowRenderer`, `BoatRenderer`, `MinecartRenderer`,
//! `ArmorStandRenderer`, `ItemFrameRenderer`...); the engine has no model
//! assets for them, so this pass draws per-type colored boxes as a visible
//! stand-in (approximation — see the GAP notes for Phase 3.4).

use glam::Mat4;

use crate::mesh::Vertex;
use crate::snapshot::EntitySnapshot;
use metavox_entity::EntityType;

/// Per-type (box half-extents xyz, y offset) + flat color.
struct SimpleShape {
    half: [f32; 3],
    y_off: f32,
    color: [f32; 4],
}

/// MC `EntityType` → shape. Colors approximate the vanilla entity textures.
fn shape_for(t: EntityType) -> Option<SimpleShape> {
    use EntityType::*;
    let s = |hx: f32, hy: f32, hz: f32, yo: f32, c: [f32; 4]| SimpleShape { half: [hx, hy, hz], y_off: yo, color: c };
    match t {
        // ── Projectiles ──
        // MC `ArrowRenderer` — a thin 0.5-long shaft; a stretched box reads
        // as an arrow shaft. Spectral arrows glow cyan in MC.
        Arrow => Some(s(0.03, 0.03, 0.25, 0.0, [0.55, 0.45, 0.35, 1.0])),
        SpectralArrow => Some(s(0.03, 0.03, 0.25, 0.0, [0.4, 1.0, 1.0, 1.0])),
        // MC `TridentRenderer` — long thin weapon.
        Trident => Some(s(0.03, 0.03, 0.5, 0.0, [0.55, 0.6, 0.65, 1.0])),
        // Fireballs are ~0.31 radius spheres; cube stand-in.
        Fireball | WitherSkull | DragonFireball => Some(s(0.31, 0.31, 0.31, 0.0, [1.0, 0.7, 0.2, 1.0])),
        SmallFireball => Some(s(0.16, 0.16, 0.16, 0.0, [1.0, 0.85, 0.4, 1.0])),
        WindCharge | BreezeWindCharge => Some(s(0.15, 0.15, 0.15, 0.0, [0.7, 0.9, 1.0, 1.0])),
        Snowball => Some(s(0.1, 0.1, 0.1, 0.0, [0.95, 0.97, 1.0, 1.0])),
        Egg => Some(s(0.1, 0.1, 0.1, 0.0, [0.9, 0.85, 0.7, 1.0])),
        EnderPearl => Some(s(0.12, 0.12, 0.12, 0.0, [0.1, 0.6, 0.35, 1.0])),
        ExperienceBottle => Some(s(0.1, 0.14, 0.1, 0.0, [0.6, 0.9, 0.4, 1.0])),
        SplashPotion | LingeringPotion => Some(s(0.09, 0.12, 0.09, 0.0, [0.9, 0.4, 0.3, 1.0])),
        LlamaSpit => Some(s(0.09, 0.09, 0.09, 0.0, [0.9, 0.9, 0.9, 1.0])),
        ShulkerBullet => Some(s(0.16, 0.16, 0.16, 0.0, [0.7, 0.3, 0.7, 1.0])),
        // MC `FishingHookRenderer` — tiny hook bobber.
        FishingBobber => Some(s(0.05, 0.05, 0.05, 0.0, [0.9, 0.2, 0.2, 1.0])),
        // ── Vehicles ──
        // MC `BoatRenderer` — the hull; chest boats get a brown chest tint.
        OakBoat | SpruceBoat | BirchBoat | JungleBoat | AcaciaBoat | DarkOakBoat
        | MangroveBoat | CherryBoat | BambooRaft | PaleOakBoat => {
            Some(s(0.65, 0.18, 0.9, 0.0, [0.6, 0.42, 0.24, 1.0]))
        }
        OakChestBoat | SpruceChestBoat | BirchChestBoat | JungleChestBoat
        | AcaciaChestBoat | DarkOakChestBoat | MangroveChestBoat | CherryChestBoat
        | BambooChestRaft | PaleOakChestBoat => {
            Some(s(0.65, 0.18, 0.9, 0.0, [0.6, 0.42, 0.24, 1.0]))
        }
        // MC `MinecartRenderer` — cart box + wheels are one cube here.
        Minecart | ChestMinecart | FurnaceMinecart | HopperMinecart
        | TntMinecart | CommandBlockMinecart | SpawnerMinecart => {
            Some(s(0.45, 0.24, 0.45, 0.12, [0.55, 0.55, 0.58, 1.0]))
        }
        // ── Decorations ──
        // MC `ItemFrameRenderer` — a 0.75×0.75 flat frame on the wall; the
        // held item is not modeled (the frame snapshot carries no item).
        ItemFrame | GlowItemFrame => Some(s(0.375, 0.375, 0.03, 0.0, [0.6, 0.45, 0.28, 1.0])),
        // MC `PaintingRenderer` — flat canvas quad.
        Painting => Some(s(0.5, 0.5, 0.03, 0.0, [0.85, 0.8, 0.7, 1.0])),
        // MC `LeashKnotRenderer` — small knot.
        LeashKnot => Some(s(0.12, 0.12, 0.12, 0.0, [0.5, 0.45, 0.4, 1.0])),
        // MC `ArmorStandRenderer` — a humanoid post (body + arms); a stick
        // figure stands in for the full model.
        ArmorStand | Mannequin => Some(s(0.15, 0.95, 0.15, 0.0, [0.8, 0.78, 0.72, 1.0])),
        // MC `EndCrystalRenderer` — the crystal cube + base.
        EndCrystal => Some(s(0.45, 0.45, 0.45, 0.5, [0.9, 0.95, 1.0, 1.0])),
        // MC `EvokerFangsRenderer` — jaw wedge; a flat slab stands in.
        EvokerFangs => Some(s(0.25, 0.1, 0.25, 0.05, [0.6, 0.6, 0.6, 1.0])),
        // MC `ExperienceOrbRenderer` — glowing orb.
        ExperienceOrb => Some(s(0.15, 0.15, 0.15, 0.0, [0.6, 0.9, 0.3, 1.0])),
        // MC `TntRenderer` — TNT block entity model.
        Tnt => Some(s(0.49, 0.49, 0.49, 0.0, [0.85, 0.3, 0.3, 1.0])),
        // MC `EyeOfEnderRenderer` — purple pearl.
        EyeOfEnder => Some(s(0.13, 0.13, 0.13, 0.0, [0.3, 0.2, 0.5, 1.0])),
        // MC `FireworkRocketEntity` — rocket stick.
        FireworkRocket => Some(s(0.05, 0.3, 0.05, 0.0, [0.7, 0.4, 0.3, 1.0])),
        _ => None,
    }
}

/// GPU resources for the flat-color simple-entity pass.
pub struct SimpleEntityPipeline {
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: Option<wgpu::Buffer>,
    index_buffer: Option<wgpu::Buffer>,
    vertex_capacity: usize,
    index_capacity: usize,
    index_count: u32,
}

const CUBE_INDICES: [u32; 36] = [
    0, 1, 2, 0, 2, 3, // +X
    4, 5, 6, 4, 6, 7, // -X
    8, 9, 10, 8, 10, 11, // +Y
    12, 13, 14, 12, 14, 15, // -Y
    16, 17, 18, 16, 18, 19, // +Z
    20, 21, 22, 20, 22, 23, // -Z
];

impl SimpleEntityPipeline {
    pub fn new(
        device: &wgpu::Device,
        config_format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("simple_entity"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/simple_entity.wgsl"
            ))),
        });
        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("simple_entity_layout"),
                bind_group_layouts: &[camera_bgl],
                push_constant_ranges: &[],
            });
        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("simple_entity_pipeline"),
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

    /// Build the flat-color vertex list from render snapshots.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        snaps: &[EntitySnapshot],
        alpha: f64,
    ) {
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        for snap in snaps {
            if snap.entity_type == EntityType::Player {
                continue;
            }
            let Some(shape) = shape_for(snap.entity_type) else {
                continue;
            };
            let pos = snap.lerped_pos(alpha);
            // Orient elongated shapes along the body yaw (MC renderers orient
            // arrows/tridents by their yRot; the snapshot's body_rot carries
            // the projectile yaw from the server).
            let yaw = snap.body_rot.to_radians();
            let mat = Mat4::from_translation(glam::Vec3::new(
                pos[0] as f32,
                pos[1] as f32 + shape.y_off,
                pos[2] as f32,
            )) * Mat4::from_rotation_y(yaw);
            let color = u32::from_le_bytes([
                (shape.color[0] * 255.0) as u8,
                (shape.color[1] * 255.0) as u8,
                (shape.color[2] * 255.0) as u8,
                255,
            ]);
            let base = vertices.len() as u32;
            for c in CUBE_CORNERS {
                let p = mat.transform_point3(glam::Vec3::new(
                    c[0] * shape.half[0],
                    c[1] * shape.half[1],
                    c[2] * shape.half[2],
                ));
                vertices.push(Vertex {
                    position: [p.x, p.y, p.z],
                    texcoord: [0.0, 0.0],
                    color,
                    normal: 0,
                    lightmap: 0,
                });
            }
            for i in CUBE_INDICES {
                indices.push(base + i);
            }
        }

        if indices.is_empty() {
            self.index_count = 0;
            return;
        }
        if vertices.len() > self.vertex_capacity {
            self.vertex_capacity = vertices.len().next_power_of_two();
            self.vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("simple_entity_vtx"),
                size: (self.vertex_capacity * std::mem::size_of::<Vertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if indices.len() > self.index_capacity {
            self.index_capacity = indices.len().next_power_of_two();
            self.index_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("simple_entity_idx"),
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

    pub fn draw<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        camera_bg: &'a wgpu::BindGroup,
    ) {
        if self.index_count == 0 {
            return;
        }
        let (Some(vb), Some(ib)) = (&self.vertex_buffer, &self.index_buffer) else {
            return;
        };
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        render_pass.set_vertex_buffer(0, vb.slice(..));
        render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..self.index_count, 0, 0..1);
    }
}

/// Unit cube corner offsets (order matches `CUBE_INDICES` face winding).
const CUBE_CORNERS: [[f32; 3]; 24] = [
    // +X
    [1.0, -1.0, -1.0],
    [1.0, -1.0, 1.0],
    [1.0, 1.0, 1.0],
    [1.0, 1.0, -1.0],
    // -X
    [-1.0, -1.0, 1.0],
    [-1.0, -1.0, -1.0],
    [-1.0, 1.0, -1.0],
    [-1.0, 1.0, 1.0],
    // +Y
    [-1.0, 1.0, -1.0],
    [-1.0, 1.0, 1.0],
    [1.0, 1.0, 1.0],
    [1.0, 1.0, -1.0],
    // -Y
    [-1.0, -1.0, 1.0],
    [-1.0, -1.0, -1.0],
    [1.0, -1.0, -1.0],
    [1.0, -1.0, 1.0],
    // +Z
    [-1.0, -1.0, 1.0],
    [1.0, -1.0, 1.0],
    [1.0, 1.0, 1.0],
    [-1.0, 1.0, 1.0],
    // -Z
    [1.0, -1.0, -1.0],
    [-1.0, -1.0, -1.0],
    [-1.0, 1.0, -1.0],
    [1.0, 1.0, -1.0],
];
