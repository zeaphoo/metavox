//! Particle system — billboard quads with MC physics.
//!
//! Mirrors `net.minecraft.client.particle.Particle` tick logic:
//! gravity `yd -= 0.04 * gravity`, air friction `*= 0.98`,
//! ground friction `*= 0.7`, lifetime-based removal.

use crate::mesh::Vertex;

const MAX_PARTICLES: usize = 4096;

/// MC `getQuadSize(partialTick)` behavior per particle class.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SizeMode {
    Constant,
    /// BaseAshSmokeParticle / CritParticle / HeartParticle / NoteParticle /
    /// DustParticleBase / FallingDustParticle:
    /// `quadSize * clamp(age/lifetime * 32, 0, 1)`.
    GrowIn,
    /// FlameParticle: `quadSize * (1 - f*f * 0.5)`.
    FlameShrink,
    /// PortalParticle: `quadSize * (1 - (1 - f)^2)` — ramps 0 → quadSize.
    PortalRamp,
    /// LavaParticle: `quadSize * (1 - f*f)` — shrinks to 0.
    LavaShrink,
}

/// MC `SimpleAnimatedParticle.tick` / `CampfireSmokeParticle.tick` alpha
/// behavior.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaFade {
    None,
    /// SimpleAnimatedParticle: after half life,
    /// `alpha = 1 - (age - lifetime/2) / lifetime`.
    AfterHalf,
    /// CampfireSmokeParticle: from `lifetime - 60` on, `alpha -= 0.015`.
    Campfire,
}

/// MC parametric-path particles that replace physics with a position curve:
/// `PortalParticle.tick` and `FlyTowardsPositionParticle.tick` (ENCHANT).
#[derive(Clone, Copy, Debug)]
pub enum FlyPath {
    /// start pos — `x = xStart + xd * (1 - t + 2t^2)`, `y += (1 - t)`.
    Portal([f32; 3]),
    /// start pos — `x = xStart + xd * (1 - t)`, `y -= t^4 * 1.2`.
    Enchant([f32; 3]),
}

/// MC `DripParticle` hang → fall → land chain. `fall_uv: Some` marks the
/// hang stage (spawns the falling particle on expiry); `None` marks the
/// falling stage (spawns the land particle on the ground).
#[derive(Clone, Copy, Debug)]
pub struct DripChain {
    pub fall_uv: Option<[f32; 4]>,
    pub land_uv: [f32; 4],
    pub land_color: [f32; 3],
    /// CoolingDripHangParticle / lava colors (orange land tint).
    pub lava: bool,
}

pub struct Particle {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub age: u32,
    pub lifetime: u32,
    pub size: f32,
    pub size_mode: SizeMode,
    pub color: [f32; 4],
    /// Per-tick RGB multipliers (MC CritParticle: g*0.96, b*0.9).
    pub color_decay: [f32; 3],
    pub gravity: f32,
    /// WaterDropParticle subtracts gravity directly instead of ×0.04.
    pub direct_gravity: bool,
    pub friction: f32,
    /// UV region in the atlas (u0, v0, u1, v1).
    pub uv: [f32; 4],
    /// Sprite-by-age frames (MC `setSpriteFromAge`, smoke generic_0..7).
    pub uv_frames: Option<Vec<[f32; 4]>>,
    /// MC `HugeExplosionSeedParticle` (EXPLOSION_EMITTER): invisible, spawns
    /// 6 EXPLOSION flashes per tick around the center. `None` for regular
    /// particles; when set the particle never renders and has no physics.
    pub emitter_frames: Option<Vec<[f32; 4]>>,
    pub on_ground: bool,
    /// Render as a vertical quad (world-up) instead of camera-facing billboard.
    pub vertical: bool,
    /// WaterDropParticle: 50% chance to die on landing.
    pub kill_on_ground: bool,
    /// Pre-rolled MC `random.nextFloat()` for the on-ground death check.
    pub kill_roll: f32,
    /// Parametric position path (PortalParticle / EnchantParticle); when set,
    /// gravity/friction/movement are replaced by the MC curve math.
    pub fly_path: Option<FlyPath>,
    /// Per-tick `yd += boost` before moving (BubbleParticle +0.002).
    pub yd_boost: f32,
    /// WaterCurrentDownParticle: xz spiral drift (`angle = (age-1) * 0.08`).
    pub spiral: bool,
    /// FallingDustParticle: clamp `yd` to -0.14.
    pub clamp_vel_y: bool,
    /// MC SimpleAnimatedParticle / CampfireSmokeParticle alpha behavior.
    pub alpha_fade: AlphaFade,
    /// EndRodParticle `setFadeColor`: per-tick RGB lerp by 0.2 after half life.
    pub fade_color: Option<[f32; 3]>,
    /// DustColorTransitionParticle: per-tick from→to lerp by age/(lifetime+1).
    pub color_lerp: Option<([f32; 3], [f32; 3])>,
    /// DripParticle hang → fall → land chain params (see [`DripChain`]).
    pub drip_chain: Option<DripChain>,
    /// LavaParticle: spawns SMOKE particles while alive (frames + roll).
    pub lava_smoke: Option<Vec<[f32; 4]>>,
}

#[derive(Clone)]
pub enum ParticleKind {
    /// MC `TerrainParticle` (block break/dig).
    BlockBreak { uv: [f32; 4] },
    /// MC `BaseAshSmokeParticle` via `SmokeParticle` (generic_0..7 frames).
    /// Velocity is the passed value verbatim — the constructor zeroes the
    /// base motion then adds `xd/yd/zd` (MC explosion debris).
    Smoke { frames: Vec<[f32; 4]>, vel: Option<[f32; 3]> },
    /// MC `FlameParticle` (`RisingParticle`).
    Flame { uv: [f32; 4] },
    /// MC `CritParticle`.
    Crit { uv: [f32; 4] },
    /// MC `HeartParticle`.
    Heart { uv: [f32; 4] },
    /// MC `WaterDropParticle` (rain splash).
    Splash { uv: [f32; 4] },
    /// LevelRenderer rain streaks (not an MC Particle; vertical quads).
    Rain { uv: [f32; 4] },
    /// MC `HugeExplosionParticle` (EXPLOSION): a single no-motion flash.
    /// `size` is the fixed quad size, `2.0 * (1.0 - d3 * 0.5)` where d3 is
    /// the x-velocity parameter (1.0 for a direct packet spawn, age/lifetime
    /// for emitter flashes).
    Explosion { frames: Vec<[f32; 4]>, size: f32 },
    /// MC `HugeExplosionSeedParticle` (EXPLOSION_EMITTER): invisible, spawns
    /// 6 EXPLOSION flashes per tick at ±4 offsets around the center for 8
    /// ticks; flash size shrinks 2.0 → 1.125 as age/lifetime goes 0 → 7/8.
    ExplosionEmitter { frames: Vec<[f32; 4]> },
    /// MC `ExplodeParticle` (POOF explosion debris): passed velocity plus
    /// ±0.05 jitter, gravity −0.1, friction 0.9, gray 0.7–1.0,
    /// quad `0.1 * (r1*r2*6 + 1)`, lifetime `16/(r*0.8+0.2) + 2`.
    Poof { frames: Vec<[f32; 4]>, vel: [f32; 3] },
    /// MC `DustParticle` (DUST): no gravity, velocity ×0.1, friction 0.96,
    /// quad `base * 0.75 * scale`, lifetime `max(1, (int)(8/(r*0.8+0.2)) * scale)`,
    /// color channels `(r*0.2+0.8) * c * (r*0.4+0.6)`.
    Dust { frames: Vec<[f32; 4]>, color: [f32; 3], scale: f32 },
    /// MC `DustColorTransitionParticle`: like Dust, but the color lerps
    /// `from → to` by `age/(lifetime+1)` each tick.
    DustColorTransition { frames: Vec<[f32; 4]>, from: [f32; 3], to: [f32; 3], scale: f32 },
    /// MC `PortalParticle`: parametric path from the spawn point with
    /// velocity verbatim, quad `0.1*(r*0.2+0.5)`, purple `(f*0.9, f*0.3, f)`,
    /// lifetime `(int)(r*10)+40`, quad size ramps `1-(1-t)^2`.
    Portal { frames: Vec<[f32; 4]>, vel: [f32; 3] },
    /// MC `LavaParticle`: rising lava blobs — velocity ×0.8 then
    /// `yd = r*0.4+0.05`, gravity 0.75, friction 0.999, quad
    /// `base * (r*2+0.2)`, lifetime `16/(r*0.8+0.2)`, size `1-t^2`;
    /// emits SMOKE particles while alive.
    Lava { uv: [f32; 4], smoke_frames: Vec<[f32; 4]> },
    /// MC `LargeSmokeParticle`: `SmokeParticle` with size multiplier 2.5.
    LargeSmoke { frames: Vec<[f32; 4]> },
    /// MC `CampfireSmokeParticle`: slow rise (`yd += r/500`), gravity 3e-6,
    /// quad ×3, alpha fade −0.015 after lifetime−60, xz jitter ±r/5000.
    CampfireSmoke { frames: Vec<[f32; 4]>, signal: bool },
    /// MC `NoteParticle`: jumps (`yd += 0.2`, vel ×0.01), friction 0.66,
    /// quad ×1.5, lifetime 6; color from the pitch (`sin` of pitch fractions).
    Note { uv: [f32; 4], pitch: f32 },
    /// MC `SuspendedTownParticle` HAPPY_VILLAGER: vel ×0.02, friction 0.99,
    /// quad `base*(r*0.6+0.5)`, lifetime `20/(r*0.8+0.2)`, white glint.
    HappyVillager { uv: [f32; 4] },
    /// MC `HeartParticle` ANGRY_VILLAGER: vel ×0.01 + `yd 0.1`, friction
    /// 0.86, quad ×1.5, lifetime 16, white, spawns at y + 0.5.
    AngryVillager { uv: [f32; 4] },
    /// MC `TotemParticle`: vel verbatim, gravity 1.25, friction 0.6, quad
    /// ×0.75, lifetime `60+r*12`, alpha fades after half life, brown/gold.
    Totem { frames: Vec<[f32; 4]> },
    /// MC `AttackSweepParticle` (SWEEP_ATTACK): static 4-tick flash,
    /// quad `1.0 - size_param*0.5`, gray `r*0.6+0.4`, 8 sweep frames.
    SweepAttack { frames: Vec<[f32; 4]>, size: f32 },
    /// MC `EndRodParticle`: vel verbatim, gravity 0.0125, friction 0.91,
    /// quad ×0.75, lifetime `60+r*12`, fades to pale yellow after half life.
    EndRod { frames: Vec<[f32; 4]> },
    /// MC `BubbleParticle`: vel `d*0.2 + ±0.02 jitter`, `yd += 0.002`/tick,
    /// friction 0.85, quad `base*(r*0.6+0.2)`, lifetime `8/(r*0.8+0.2)`.
    Bubble { uv: [f32; 4] },
    /// MC `SquidInkParticle`: vel verbatim, gravity 0, friction 0.92,
    /// fixed quad 0.5, black, lifetime `6/(r*0.8+0.2)`, fades after half.
    SquidInk { frames: Vec<[f32; 4]> },
    /// MC `DripParticle` DRIPPING_WATER hang stage: gravity 0.0012 (direct),
    /// friction 0.0196, lifetime 40, blue; spawns FALLING_WATER on expiry.
    DrippingWater { uv: [f32; 4], fall_uv: [f32; 4], land_uv: [f32; 4], land_color: [f32; 3] },
    /// MC `DripParticle` FALLING_WATER: gravity 0.06 (direct), friction
    /// 0.98, lifetime `64/(r*0.8+0.2)`, blue; spawns the land particle.
    FallingWater { uv: [f32; 4], land_uv: [f32; 4], land_color: [f32; 3] },
    /// MC `DripParticle` DRIPPING_LAVA (`CoolingDripHangParticle`): like the
    /// water hang, but the color ramps with remaining lifetime and the land
    /// tint is lava orange.
    DrippingLava { uv: [f32; 4], fall_uv: [f32; 4], land_uv: [f32; 4], land_color: [f32; 3] },
    /// MC `DripParticle` FALLING_LAVA: like FALLING_WATER, orange tint.
    FallingLava { uv: [f32; 4], land_uv: [f32; 4], land_color: [f32; 3] },
    /// MC `DripParticle` `DripLandParticle` (LANDING_*): gravity 0.06
    /// (direct), friction 0.98, lifetime `16/(r*0.8+0.2)`.
    DripLand { uv: [f32; 4], color: [f32; 3] },
    /// MC `FallingDustParticle`: gravity −0.003/tick (direct, yd clamped to
    /// −0.14), quad ×0.675, lifetime `max(1, (int)(32/(r*0.8+0.2)) * 0.9)`.
    FallingDust { frames: Vec<[f32; 4]> },
    /// MC `BubbleColumnUpParticle`: gravity −0.125 (rises), friction 0.85,
    /// vel `d*0.2 + ±0.02 jitter`, lifetime `40/(r*0.8+0.2)`.
    BubbleColumnUp { uv: [f32; 4] },
    /// MC `WaterCurrentDownParticle`: fixed `(0, -0.05, 0)` velocity, xz
    /// spiral `+= 0.6*cos/sin(angle)` then ×0.07, angle += 0.08/tick,
    /// lifetime `r*60+30`.
    CurrentDown { uv: [f32; 4] },
    /// MC `WakeParticle` (FISHING): velocity verbatim, gravity 0, friction
    /// 0.98, lifetime `8/(r*0.8+0.2)`, splash frames by age.
    Fishing { frames: Vec<[f32; 4]>, vel: [f32; 3] },
    /// MC `FireworkParticles.SparkParticle`: vel verbatim, gravity 0.1,
    /// friction 0.91, quad ×0.75, lifetime `48+r*12`, alpha 0.99, fades.
    Firework { frames: Vec<[f32; 4]> },
    /// MC `SpellParticle` ENTITY_EFFECT (`MobEffectProvider`): swirl
    /// velocity from `(0.5-r, d4, 0.5-r)`, gravity −0.1, friction 0.96,
    /// quad ×0.75, lifetime `8/(r*0.8+0.2)`.
    EntityEffect { frames: Vec<[f32; 4]>, color: [f32; 3] },
    /// MC `SpellParticle.InstantProvider` (INSTANT_EFFECT): same as above
    /// with the spell sprite set.
    InstantEffect { frames: Vec<[f32; 4]>, color: [f32; 3] },
    /// MC `FlyTowardsPositionParticle` (ENCHANT): parametric path toward the
    /// spawn point with a `t^4 * 1.2` droop, quad `0.1*(r*0.5+0.2)`,
    /// lifetime `r*10+30`, pale color `(0.9f, 0.9f, f)`.
    Enchant { frames: Vec<[f32; 4]> },
    /// MC `SpellParticle.WitchProvider` (WITCH): like instant effect,
    /// purple `(f, 0, f)` with `f = r*0.5+0.35`.
    Witch { frames: Vec<[f32; 4]> },
}

/// CPU-side particle simulation — GPU-free so the MC tick math is
/// unit-testable. Owned by [`ParticleEngine`].
pub struct ParticleSim {
    pub particles: Vec<Particle>,
    /// Simple LCG for deterministic randomness (mirrors MC's Random).
    rng_state: u64,
}

impl ParticleSim {
    pub fn new() -> Self {
        Self {
            particles: Vec::with_capacity(256),
            rng_state: 12345,
        }
    }
}

pub struct ParticleEngine {
    pub sim: ParticleSim,
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: Option<wgpu::Buffer>,
    index_buffer: Option<wgpu::Buffer>,
    vertex_capacity: usize,
    index_capacity: usize,
    index_count: u32,
}

impl ParticleEngine {
    pub fn new(
        device: &wgpu::Device,
        config_format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
        atlas_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("particle"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/particle.wgsl"
            ))),
        });

        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("particle_layout"),
                bind_group_layouts: &[camera_bgl, atlas_bgl],
                push_constant_ranges: &[],
            });

        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("particle_pipeline"),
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
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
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
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        Self {
            sim: ParticleSim::new(),
            pipeline,
            vertex_buffer: None,
            index_buffer: None,
            vertex_capacity: 0,
            index_capacity: 0,
            index_count: 0,
        }
    }

    pub fn spawn(&mut self, kind: ParticleKind, pos: [f32; 3], count: u32) {
        self.sim.spawn(kind, pos, count);
    }

    /// Advance all particles one tick — delegates to [`ParticleSim::tick`].
    pub fn tick(&mut self, ground_fn: &dyn Fn(f32, f32) -> f32) {
        self.sim.tick(ground_fn);
    }

    /// Build billboard quads and upload to GPU.
    pub fn update_buffers(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera_right: [f32; 3],
        camera_up: [f32; 3],
    ) {
        if self.sim.particles.is_empty() {
            self.index_count = 0;
            return;
        }

        let mut vertices: Vec<Vertex> = Vec::with_capacity(self.sim.particles.len() * 4);
        let mut indices: Vec<u32> = Vec::with_capacity(self.sim.particles.len() * 6);

        for p in &self.sim.particles {
            // MC `NoRenderParticle` (HugeExplosionSeedParticle): never drawn.
            if p.emitter_frames.is_some() {
                continue;
            }
            let color = [
                (p.color[0] * 255.0) as u8,
                (p.color[1] * 255.0) as u8,
                (p.color[2] * 255.0) as u8,
                (p.color[3] * 255.0) as u8,
            ];
            let packed = u32::from_le_bytes(color);

            // MC getQuadSize(partialTick): grow-in clamp or flame shrink.
            let f = p.age as f32 / p.lifetime.max(1) as f32;
            let scale = match p.size_mode {
                SizeMode::Constant => 1.0,
                SizeMode::GrowIn => (f * 32.0).clamp(0.0, 1.0),
                SizeMode::FlameShrink => 1.0 - f * f * 0.5,
                // MC PortalParticle: `1 - (1 - f1)^2` with f1 = age/lifetime.
                SizeMode::PortalRamp => {
                    let f1 = 1.0 - f;
                    1.0 - f1 * f1
                }
                // MC LavaParticle: `1 - f1*f1`.
                SizeMode::LavaShrink => 1.0 - f * f,
            };
            let half = p.size * scale * 0.5;

            // MC setSpriteFromAge: frames[(age * n) / lifetime].
            let uv = match &p.uv_frames {
                Some(frames) if !frames.is_empty() => frames[((p.age as usize * frames.len())
                    / p.lifetime.max(1) as usize)
                    .min(frames.len() - 1)],
                _ => p.uv,
            };

            let (r, u) = if p.vertical {
                // Vertical streak: narrow horizontally, tall vertically.
                let hw = half * 0.2;
                let hh = half * 3.0;
                (
                    [camera_right[0] * hw, camera_right[1] * hw, camera_right[2] * hw],
                    [0.0_f32, hh, 0.0_f32],
                )
            } else {
                (
                    [camera_right[0] * half, camera_right[1] * half, camera_right[2] * half],
                    [camera_up[0] * half, camera_up[1] * half, camera_up[2] * half],
                )
            };

            let base = vertices.len() as u32;
            // 4 corners: pos - r - u, pos + r - u, pos + r + u, pos - r + u
            let corners = [
                [p.pos[0] - r[0] - u[0], p.pos[1] - r[1] - u[1], p.pos[2] - r[2] - u[2]],
                [p.pos[0] + r[0] - u[0], p.pos[1] + r[1] - u[1], p.pos[2] + r[2] - u[2]],
                [p.pos[0] + r[0] + u[0], p.pos[1] + r[1] + u[1], p.pos[2] + r[2] + u[2]],
                [p.pos[0] - r[0] + u[0], p.pos[1] - r[1] + u[1], p.pos[2] - r[2] + u[2]],
            ];
            let uvs = [
                [uv[0], uv[3]],
                [uv[2], uv[3]],
                [uv[2], uv[1]],
                [uv[0], uv[1]],
            ];

            for i in 0..4 {
                vertices.push(Vertex {
                    position: corners[i],
                    texcoord: uvs[i],
                    color: packed,
                    normal: 0,
                    lightmap: 0,
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }

        if vertices.len() > self.vertex_capacity {
            self.vertex_capacity = vertices.len().next_power_of_two();
            self.vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particle_vtx"),
                size: (self.vertex_capacity * std::mem::size_of::<Vertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if indices.len() > self.index_capacity {
            self.index_capacity = indices.len().next_power_of_two();
            self.index_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particle_idx"),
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
}

impl ParticleSim {
    fn next_float(&mut self) -> f32 {
        // MC LCG: seed = seed * 2862933555777941757 + 3037000493
        self.rng_state = self.rng_state
            .wrapping_mul(2862933555777941757)
            .wrapping_add(3037000493);
        ((self.rng_state >> 33) as f32) / (u32::MAX as f32)
    }

    /// MC 6-arg `Particle` constructor velocity: motion + random spread,
    /// normalized then scaled by `(r+r+1)*0.15*0.4`, with `yd += 0.1`.
    fn base_velocity(&mut self) -> [f32; 3] {
        self.base_velocity_with(0.0, 0.0, 0.0)
    }

    /// The same constructor math starting from explicit components
    /// (MC `SpellParticle` passes `(0.5 - r, d4, 0.5 - r)`).
    fn base_velocity_with(&mut self, vx0: f32, vy0: f32, vz0: f32) -> [f32; 3] {
        let mut vx = vx0 + (self.next_float() * 2.0 - 1.0) * 0.4;
        let mut vy = vy0 + (self.next_float() * 2.0 - 1.0) * 0.4;
        let mut vz = vz0 + (self.next_float() * 2.0 - 1.0) * 0.4;
        let d6 = (self.next_float() + self.next_float() + 1.0) * 0.15;
        let mag = (vx * vx + vy * vy + vz * vz).sqrt().max(0.0001);
        vx = vx / mag * d6 * 0.4;
        vy = vy / mag * d6 * 0.4 + 0.1;
        vz = vz / mag * d6 * 0.4;
        [vx, vy, vz]
    }

    /// Spawn particles at a position, replicating the matching MC
    /// particle provider's constructor math.
    pub fn spawn(&mut self, kind: ParticleKind, pos: [f32; 3], count: u32) {
        for _ in 0..count {
            if self.particles.len() >= MAX_PARTICLES {
                break;
            }

            // MC SingleQuadParticle: quadSize = 0.1 * (r*0.5 + 0.5) * 2.
            let base_quad = 0.1 * (self.next_float() * 0.5 + 0.5) * 2.0;

            let p = match &kind {
                ParticleKind::BlockBreak { uv } => {
                    // TerrainParticle: gravity 1, 0.6 tint, quad/2, 4x4 sub UV.
                    let vel = self.base_velocity();
                    let uo = self.next_float() * 3.0;
                    let vo = self.next_float() * 3.0;
                    let du = (uv[2] - uv[0]) / 4.0;
                    let dv = (uv[3] - uv[1]) / 4.0;
                    let sub_uv = [
                        uv[0] + uo.floor() * du,
                        uv[1] + vo.floor() * dv,
                        uv[0] + (uo.floor() + 1.0) * du,
                        uv[1] + (vo.floor() + 1.0) * dv,
                    ];
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime: (4.0 / (self.next_float() * 0.9 + 0.1)) as u32,
                        size: base_quad / 2.0,
                        size_mode: SizeMode::Constant,
                        color: [0.6, 0.6, 0.6, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 1.0,
                        direct_gravity: false,
                        friction: 0.98,
                        uv: sub_uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Smoke { frames, vel } => {
                    // BaseAshSmokeParticle: vel = passed velocity verbatim
                    // (base motion zeroed then += d3/d4/d5), gravity -0.1,
                    // gray rand*0.3, quad*0.75, lifetime 8/(r*0.8+0.2).
                    let vel = vel.unwrap_or([0.0; 3]);
                    let c = self.next_float() * 0.3;
                    let lifetime =
                        ((8.0 / (self.next_float() * 0.8 + 0.2)) as u32).max(1);
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size: base_quad * 0.75,
                        size_mode: SizeMode::GrowIn,
                        color: [c, c, c, 1.0],
                        color_decay: [1.0; 3],
                        gravity: -0.1,
                        direct_gravity: false,
                        friction: 0.96,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Flame { uv } => {
                    // RisingParticle: vel = vel*0.01, friction 0.96,
                    // pos jitter ±0.05, lifetime 8/(r*0.8+0.2)+4.
                    let mut vel = self.base_velocity();
                    vel[0] *= 0.01;
                    vel[1] *= 0.01;
                    vel[2] *= 0.01;
                    let jitter = [
                        (self.next_float() - self.next_float()) * 0.05,
                        (self.next_float() - self.next_float()) * 0.05,
                        (self.next_float() - self.next_float()) * 0.05,
                    ];
                    Particle {
                        pos: [pos[0] + jitter[0], pos[1] + jitter[1], pos[2] + jitter[2]],
                        vel,
                        age: 0,
                        lifetime: (8.0 / (self.next_float() * 0.8 + 0.2)) as u32 + 4,
                        size: base_quad,
                        size_mode: SizeMode::FlameShrink,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 0.96,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Crit { uv } => {
                    // CritParticle: vel = base*0.1, friction 0.7, gravity 0.5,
                    // gray rand*0.3+0.6, quad*0.75, lifetime 6/(r*0.8+0.6).
                    let mut vel = self.base_velocity();
                    vel[0] *= 0.1;
                    vel[1] *= 0.1;
                    vel[2] *= 0.1;
                    let c = self.next_float() * 0.3 + 0.6;
                    let lifetime = ((6.0 / (self.next_float() * 0.8 + 0.6)) as u32).max(1);
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size: base_quad * 0.75,
                        size_mode: SizeMode::GrowIn,
                        color: [c, c, c, 1.0],
                        color_decay: [1.0, 0.96, 0.9],
                        gravity: 0.5,
                        direct_gravity: false,
                        friction: 0.7,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Heart { uv } => {
                    // HeartParticle: vel *= 0.01, yd += 0.1, friction 0.86,
                    // quad*1.5, lifetime 16.
                    let mut vel = self.base_velocity();
                    vel[0] *= 0.01;
                    vel[1] = vel[1] * 0.01 + 0.1;
                    vel[2] *= 0.01;
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime: 16,
                        size: base_quad * 1.5,
                        size_mode: SizeMode::GrowIn,
                        color: [1.0, 0.2, 0.3, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 0.86,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Splash { uv } => {
                    // WaterDropParticle: xd/zd *= 0.3, yd = r*0.2+0.1,
                    // direct gravity 0.06, lifetime 8/(r*0.8+0.2).
                    let mut vel = self.base_velocity();
                    vel[0] *= 0.3;
                    vel[1] = self.next_float() * 0.2 + 0.1;
                    vel[2] *= 0.3;
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime: (8.0 / (self.next_float() * 0.8 + 0.2)) as u32,
                        size: 0.01_f32.max(base_quad * 0.1),
                        size_mode: SizeMode::Constant,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.06,
                        direct_gravity: true,
                        friction: 0.98,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: true,
                        kill_roll: self.next_float(),
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Rain { uv } => {
                    // LevelRenderer rain streaks: fall straight down.
                    let lt = 12 + (self.next_float() * 8.0) as u32;
                    Particle {
                        pos,
                        vel: [
                            (self.next_float() - 0.5) * 0.01,
                            -(0.5 + self.next_float() * 0.2),
                            (self.next_float() - 0.5) * 0.01,
                        ],
                        age: 0,
                        lifetime: lt,
                        size: 0.5,
                        size_mode: SizeMode::Constant,
                        color: [1.0, 1.0, 1.0, 0.5],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 1.0,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: true,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Explosion { frames, size } => {
                    // HugeExplosionParticle: no motion, gray rand*0.6+0.4,
                    // lifetime 6+nextInt(4), fixed quad size, sprite by age.
                    let c = self.next_float() * 0.6 + 0.4;
                    let lifetime = (6 + (self.next_float() * 4.0) as u32).max(1);
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime,
                        size: *size,
                        size_mode: SizeMode::Constant,
                        color: [c, c, c, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 1.0,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::ExplosionEmitter { frames } => {
                    // HugeExplosionSeedParticle: invisible, 8-tick lifetime;
                    // `emitter_frames` triggers the per-tick flash spawns in
                    // `tick` (6 flashes at ±4 offsets, size 2.0*(1-d3*0.5)).
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime: 8,
                        size: 0.0,
                        size_mode: SizeMode::Constant,
                        color: [1.0; 4],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 1.0,
                        uv,
                        uv_frames: None,
                        emitter_frames: Some(frames.clone()),
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Poof { frames, vel } => {
                    // ExplodeParticle: passed velocity + ±0.05 jitter,
                    // gravity -0.1, friction 0.9, gray rand*0.3+0.7,
                    // quad 0.1*(r1*r2*6+1), lifetime 16/(r*0.8+0.2)+2.
                    let v = [
                        vel[0] + (self.next_float() * 2.0 - 1.0) * 0.05,
                        vel[1] + (self.next_float() * 2.0 - 1.0) * 0.05,
                        vel[2] + (self.next_float() * 2.0 - 1.0) * 0.05,
                    ];
                    let c = self.next_float() * 0.3 + 0.7;
                    let size = 0.1 * (self.next_float() * self.next_float() * 6.0 + 1.0);
                    let lifetime =
                        (16.0 / (self.next_float() * 0.8 + 0.2)) as u32 + 2;
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel: v,
                        age: 0,
                        lifetime,
                        size,
                        size_mode: SizeMode::Constant,
                        color: [c, c, c, 1.0],
                        color_decay: [1.0; 3],
                        gravity: -0.1,
                        direct_gravity: false,
                        friction: 0.9,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Dust { frames, color, scale } => {
                    // DustParticleBase: vel *= 0.1, friction 0.96, quad
                    // base*0.75*scale, lifetime max(1, (int)(8/(r*0.8+0.2)) *
                    // scale), per-channel (r*0.2+0.8)*c*(r*0.4+0.6).
                    let mut vel = self.base_velocity();
                    vel[0] *= 0.1;
                    vel[1] *= 0.1;
                    vel[2] *= 0.1;
                    let f = self.next_float() * 0.4 + 0.6;
                    let c = [
                        (self.next_float() * 0.2 + 0.8) * color[0] * f,
                        (self.next_float() * 0.2 + 0.8) * color[1] * f,
                        (self.next_float() * 0.2 + 0.8) * color[2] * f,
                    ];
                    let lifetime = (((8.0 / (self.next_float() * 0.8 + 0.2)) as f32
                        * scale) as u32)
                        .max(1);
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size: base_quad * 0.75 * scale,
                        size_mode: SizeMode::GrowIn,
                        color: [c[0], c[1], c[2], 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 0.96,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::DustColorTransition { frames, from, to, scale } => {
                    // DustColorTransitionParticle: like Dust, but stores the
                    // randomized endpoints and lerps them each tick.
                    let mut vel = self.base_velocity();
                    vel[0] *= 0.1;
                    vel[1] *= 0.1;
                    vel[2] *= 0.1;
                    let f = self.next_float() * 0.4 + 0.6;
                    let mut fc = |c: f32| (self.next_float() * 0.2 + 0.8) * c * f;
                    let from_c = [fc(from[0]), fc(from[1]), fc(from[2])];
                    let to_c = [fc(to[0]), fc(to[1]), fc(to[2])];
                    let lifetime = (((8.0 / (self.next_float() * 0.8 + 0.2)) as f32
                        * scale) as u32)
                        .max(1);
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size: base_quad * 0.75 * scale,
                        size_mode: SizeMode::GrowIn,
                        color: [from_c[0], from_c[1], from_c[2], 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 0.96,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: Some((from_c, to_c)),
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Portal { frames, vel } => {
                    // PortalParticle: velocity verbatim along a parametric
                    // path from the spawn point, quad 0.1*(r*0.2+0.5),
                    // purple (f*0.9, f*0.3, f), lifetime (int)(r*10)+40,
                    // quad size ramps 1-(1-t)^2.
                    let f = self.next_float() * 0.6 + 0.4;
                    let size = 0.1 * (self.next_float() * 0.2 + 0.5);
                    let lifetime = (self.next_float() * 10.0) as u32 + 40;
                    let uv = if frames.is_empty() {
                        [0.0, 0.0, 1.0, 1.0]
                    } else {
                        frames[(self.next_float() * frames.len() as f32) as usize
                            % frames.len()]
                    };
                    Particle {
                        pos,
                        vel: *vel,
                        age: 0,
                        lifetime,
                        size,
                        size_mode: SizeMode::PortalRamp,
                        color: [f * 0.9, f * 0.3, f, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 1.0,
                        uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: Some(FlyPath::Portal(pos)),
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Lava { uv, smoke_frames } => {
                    // LavaParticle: base velocity ×0.8 then yd = r*0.4+0.05,
                    // gravity 0.75, friction 0.999, quad base*(r*2+0.2),
                    // lifetime 16/(r*0.8+0.2), size 1-t^2; emits SMOKE.
                    let mut vel = self.base_velocity();
                    vel[0] *= 0.8;
                    vel[1] *= 0.8;
                    vel[2] *= 0.8;
                    vel[1] = self.next_float() * 0.4 + 0.05;
                    let size = base_quad * (self.next_float() * 2.0 + 0.2);
                    let lifetime = (16.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size,
                        size_mode: SizeMode::LavaShrink,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.75,
                        direct_gravity: false,
                        friction: 0.999,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: Some(smoke_frames.clone()),
                    }
                }
                ParticleKind::LargeSmoke { frames } => {
                    // SmokeParticle(2.5): base velocity ×0.1 (passed velocity
                    // 0), gray r*0.3, quad base*0.75*2.5,
                    // lifetime max(1, (int)(8/(r*0.8+0.2)) * 2.5).
                    let mut vel = self.base_velocity();
                    vel[0] *= 0.1;
                    vel[1] *= 0.1;
                    vel[2] *= 0.1;
                    let c = self.next_float() * 0.3;
                    let lifetime =
                        (((8.0 / (self.next_float() * 0.8 + 0.2)) as f32 * 2.5) as u32).max(1);
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size: base_quad * 0.75 * 2.5,
                        size_mode: SizeMode::GrowIn,
                        color: [c, c, c, 1.0],
                        color_decay: [1.0; 3],
                        gravity: -0.1,
                        direct_gravity: false,
                        friction: 0.96,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::CampfireSmoke { frames, signal } => {
                    // CampfireSmokeParticle: no base motion, yd = r/500,
                    // quad ×3, lifetime r*50 + (280 signal | 80 cosy),
                    // gravity 3e-6, alpha 0.95/0.9, alpha fade from
                    // lifetime-60, per-tick xz jitter ±r/5000.
                    let vel = [0.0, self.next_float() / 500.0, 0.0];
                    let lifetime = (self.next_float() * 50.0) as u32 + if *signal { 280 } else { 80 };
                    let alpha = if *signal { 0.95 } else { 0.9 };
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size: base_quad * 3.0,
                        size_mode: SizeMode::Constant,
                        color: [1.0, 1.0, 1.0, alpha],
                        color_decay: [1.0; 3],
                        gravity: 3e-6,
                        direct_gravity: false,
                        friction: 1.0,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::Campfire,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Note { uv, pitch } => {
                    // NoteParticle: base velocity ×0.01 then yd += 0.2,
                    // friction 0.66, quad ×1.5, lifetime 6, spawns at
                    // y + 0.5; color from the pitch's phase sines.
                    let mut vel = self.base_velocity();
                    vel[0] *= 0.01;
                    vel[1] = vel[1] * 0.01 + 0.2;
                    vel[2] *= 0.01;
                    let tau = std::f32::consts::TAU;
                    let r_col = (0.65 * (pitch * tau).sin() + 0.35).max(0.0);
                    let g_col = (0.65 * ((pitch + 1.0 / 3.0) * tau).sin() + 0.35).max(0.0);
                    let b_col = (0.65 * ((pitch + 2.0 / 3.0) * tau).sin() + 0.35).max(0.0);
                    Particle {
                        pos: [pos[0], pos[1] + 0.5, pos[2]],
                        vel,
                        age: 0,
                        lifetime: 6,
                        size: base_quad * 1.5,
                        size_mode: SizeMode::GrowIn,
                        color: [r_col, g_col, b_col, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 0.66,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::HappyVillager { uv } => {
                    // SuspendedTownParticle (HAPPY_VILLAGER): base velocity
                    // ×0.02, friction 0.99, quad base*(r*0.6+0.5), lifetime
                    // 20/(r*0.8+0.2), white.
                    let mut vel = self.base_velocity();
                    vel[0] *= 0.02;
                    vel[1] *= 0.02;
                    vel[2] *= 0.02;
                    let size = base_quad * (self.next_float() * 0.6 + 0.5);
                    let lifetime = (20.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size,
                        size_mode: SizeMode::Constant,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 0.99,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::AngryVillager { uv } => {
                    // HeartParticle (ANGRY_VILLAGER): base velocity ×0.01,
                    // yd += 0.1, friction 0.86, quad ×1.5, lifetime 16,
                    // white, spawns at y + 0.5.
                    let mut vel = self.base_velocity();
                    vel[0] *= 0.01;
                    vel[1] = vel[1] * 0.01 + 0.1;
                    vel[2] *= 0.01;
                    Particle {
                        pos: [pos[0], pos[1] + 0.5, pos[2]],
                        vel,
                        age: 0,
                        lifetime: 16,
                        size: base_quad * 1.5,
                        size_mode: SizeMode::GrowIn,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 0.86,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Totem { frames } => {
                    // TotemParticle (SimpleAnimatedParticle): vel verbatim,
                    // gravity 1.25, friction 0.6, quad ×0.75, lifetime
                    // 60+r*12, alpha fades after half life, 25% gold else
                    // brown tint.
                    let lifetime = 60 + (self.next_float() * 12.0) as u32;
                    let (r, g, b) = if (self.next_float() * 4.0) as u32 == 0 {
                        (
                            0.6 + self.next_float() * 0.2,
                            0.6 + self.next_float() * 0.3,
                            self.next_float() * 0.2,
                        )
                    } else {
                        (
                            0.1 + self.next_float() * 0.2,
                            0.4 + self.next_float() * 0.3,
                            self.next_float() * 0.2,
                        )
                    };
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime,
                        size: base_quad * 0.75,
                        size_mode: SizeMode::Constant,
                        color: [r, g, b, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 1.25,
                        direct_gravity: false,
                        friction: 0.6,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::AfterHalf,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::SweepAttack { frames, size } => {
                    // AttackSweepParticle: static 4-tick flash, quad
                    // 1.0 - size_param*0.5, gray r*0.6+0.4, 8 sweep frames.
                    let c = self.next_float() * 0.6 + 0.4;
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime: 4,
                        size: *size,
                        size_mode: SizeMode::Constant,
                        color: [c, c, c, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 1.0,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::EndRod { frames } => {
                    // EndRodParticle (SimpleAnimatedParticle): vel verbatim,
                    // gravity 0.0125, friction 0.91, quad ×0.75, lifetime
                    // 60+r*12, fades to pale yellow (0xF2DEC9) after half.
                    let lifetime = 60 + (self.next_float() * 12.0) as u32;
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime,
                        size: base_quad * 0.75,
                        size_mode: SizeMode::Constant,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0125,
                        direct_gravity: false,
                        friction: 0.91,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::AfterHalf,
                        fade_color: Some([0.949, 0.871, 0.788]),
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Bubble { uv } => {
                    // BubbleParticle: vel = d*0.2 + ±0.02 jitter (d = 0),
                    // yd += 0.002/tick, friction 0.85, quad
                    // base*(r*0.6+0.2), lifetime 8/(r*0.8+0.2).
                    let vel = [
                        (self.next_float() * 2.0 - 1.0) * 0.02,
                        (self.next_float() * 2.0 - 1.0) * 0.02,
                        (self.next_float() * 2.0 - 1.0) * 0.02,
                    ];
                    let size = base_quad * (self.next_float() * 0.6 + 0.2);
                    let lifetime = (8.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size,
                        size_mode: SizeMode::Constant,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 0.85,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.002,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::SquidInk { frames } => {
                    // SquidInkParticle: vel verbatim, gravity 0, friction
                    // 0.92, fixed quad 0.5, black, lifetime 6/(r*0.8+0.2),
                    // alpha fades after half life. (MC's air-sink check is
                    // skipped — the sim has no fluid query.)
                    let lifetime = (6.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime,
                        size: 0.5,
                        size_mode: SizeMode::Constant,
                        color: [0.0, 0.0, 0.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 0.92,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::AfterHalf,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::DrippingWater { uv, fall_uv, land_uv, land_color } => {
                    // DripParticle `DripHangParticle` (DRIPPING_WATER):
                    // gravity 0.0012 (direct), friction 0.0196 (0.02*0.98),
                    // lifetime 40, blue; spawns FALLING_WATER on expiry.
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime: 40,
                        size: base_quad,
                        size_mode: SizeMode::Constant,
                        color: [0.2, 0.3, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0012,
                        direct_gravity: true,
                        friction: 0.0196,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: Some(DripChain {
                            fall_uv: Some(*fall_uv),
                            land_uv: *land_uv,
                            land_color: *land_color,
                            lava: false,
                        }),
                        lava_smoke: None,
                    }
                }
                ParticleKind::FallingWater { uv, land_uv, land_color } => {
                    // DripParticle `FallAndLandParticle` (FALLING_WATER):
                    // gravity 0.06 (direct), friction 0.98, lifetime
                    // 64/(r*0.8+0.2), blue; spawns the land particle.
                    let lifetime = (64.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime,
                        size: base_quad,
                        size_mode: SizeMode::Constant,
                        color: [0.2, 0.3, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.06,
                        direct_gravity: true,
                        friction: 0.98,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: Some(DripChain {
                            fall_uv: None,
                            land_uv: *land_uv,
                            land_color: *land_color,
                            lava: false,
                        }),
                        lava_smoke: None,
                    }
                }
                ParticleKind::DrippingLava { uv, fall_uv, land_uv, land_color } => {
                    // DripParticle `CoolingDripHangParticle` (DRIPPING_LAVA):
                    // like the water hang, but the color ramps from the
                    // remaining lifetime each tick (r=1, g=16/(56-rem),
                    // b=4/(48-rem)) and the land tint is lava orange.
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime: 40,
                        size: base_quad,
                        size_mode: SizeMode::Constant,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0012,
                        direct_gravity: true,
                        friction: 0.0196,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: Some(DripChain {
                            fall_uv: Some(*fall_uv),
                            land_uv: *land_uv,
                            land_color: *land_color,
                            lava: true,
                        }),
                        lava_smoke: None,
                    }
                }
                ParticleKind::FallingLava { uv, land_uv, land_color } => {
                    // DripParticle `FallAndLandParticle` (FALLING_LAVA):
                    // like FALLING_WATER with the lava orange tint.
                    let lifetime = (64.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime,
                        size: base_quad,
                        size_mode: SizeMode::Constant,
                        color: [1.0, 0.2857143, 0.083333336, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.06,
                        direct_gravity: true,
                        friction: 0.98,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: Some(DripChain {
                            fall_uv: None,
                            land_uv: *land_uv,
                            land_color: *land_color,
                            lava: true,
                        }),
                        lava_smoke: None,
                    }
                }
                ParticleKind::DripLand { uv, color } => {
                    // DripParticle `DripLandParticle` (LANDING_*): gravity
                    // 0.06 (direct), friction 0.98, lifetime
                    // 16/(r*0.8+0.2).
                    let lifetime = (16.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime,
                        size: base_quad,
                        size_mode: SizeMode::Constant,
                        color: [color[0], color[1], color[2], 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.06,
                        direct_gravity: true,
                        friction: 0.98,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::FallingDust { frames } => {
                    // FallingDustParticle: base velocity, quad ×0.675,
                    // lifetime max(1, (int)(32/(r*0.8+0.2)) * 0.9), gravity
                    // −0.003/tick (direct) with yd clamped to −0.14.
                    let vel = self.base_velocity();
                    let lifetime = (((32.0 / (self.next_float() * 0.8 + 0.2)) as f32 * 0.9)
                        as u32)
                        .max(1);
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size: base_quad * 0.675,
                        size_mode: SizeMode::GrowIn,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.003,
                        direct_gravity: true,
                        friction: 1.0,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: true,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::BubbleColumnUp { uv } => {
                    // BubbleColumnUpParticle: vel = d*0.2 + ±0.02 jitter,
                    // gravity −0.125 (rises), friction 0.85, quad
                    // base*(r*0.6+0.2), lifetime 40/(r*0.8+0.2).
                    let vel = [
                        (self.next_float() * 2.0 - 1.0) * 0.02,
                        (self.next_float() * 2.0 - 1.0) * 0.02,
                        (self.next_float() * 2.0 - 1.0) * 0.02,
                    ];
                    let size = base_quad * (self.next_float() * 0.6 + 0.2);
                    let lifetime = (40.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size,
                        size_mode: SizeMode::Constant,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: -0.125,
                        direct_gravity: false,
                        friction: 0.85,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::CurrentDown { uv } => {
                    // WaterCurrentDownParticle: fixed (0, -0.05, 0) velocity,
                    // gravity 0.002, quad base*(r*0.6+0.2), lifetime r*60+30,
                    // xz spiral `+= 0.6*cos/sin(angle)` then ×0.07.
                    let size = base_quad * (self.next_float() * 0.6 + 0.2);
                    let lifetime = (self.next_float() * 60.0) as u32 + 30;
                    Particle {
                        pos,
                        vel: [0.0, -0.05, 0.0],
                        age: 0,
                        lifetime,
                        size,
                        size_mode: SizeMode::Constant,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.002,
                        direct_gravity: false,
                        friction: 1.0,
                        uv: *uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: true,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Fishing { frames, vel } => {
                    // WakeParticle (FISHING): velocity verbatim, gravity 0,
                    // friction 0.98, lifetime 8/(r*0.8+0.2), splash frames.
                    let lifetime = (8.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel: *vel,
                        age: 0,
                        lifetime,
                        size: base_quad,
                        size_mode: SizeMode::Constant,
                        color: [1.0, 1.0, 1.0, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 0.98,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Firework { frames } => {
                    // FireworkParticles.SparkParticle: vel verbatim, gravity
                    // 0.1, friction 0.91, quad ×0.75, lifetime 48+r*12,
                    // alpha 0.99, fades after half life.
                    let lifetime = 48 + (self.next_float() * 12.0) as u32;
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime,
                        size: base_quad * 0.75,
                        size_mode: SizeMode::Constant,
                        color: [1.0, 1.0, 1.0, 0.99],
                        color_decay: [1.0; 3],
                        gravity: 0.1,
                        direct_gravity: false,
                        friction: 0.91,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::AfterHalf,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::EntityEffect { frames, color } => {
                    // SpellParticle (ENTITY_EFFECT, MobEffectProvider):
                    // velocity from (0.5-r, d4, 0.5-r), yd *= 0.2, x/z *= 0.1
                    // (passed x/z velocity 0), gravity -0.1, friction 0.96,
                    // quad ×0.75, lifetime 8/(r*0.8+0.2).
                    let vx0 = 0.5 - self.next_float();
                    let vz0 = 0.5 - self.next_float();
                    let mut vel = self.base_velocity_with(vx0, 0.0, vz0);
                    vel[1] *= 0.2;
                    vel[0] *= 0.1;
                    vel[2] *= 0.1;
                    let lifetime = (8.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size: base_quad * 0.75,
                        size_mode: SizeMode::Constant,
                        color: [color[0], color[1], color[2], 1.0],
                        color_decay: [1.0; 3],
                        gravity: -0.1,
                        direct_gravity: false,
                        friction: 0.96,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::InstantEffect { frames, color } => {
                    // SpellParticle.InstantProvider (INSTANT_EFFECT): same
                    // physics as ENTITY_EFFECT with the spell sprite set.
                    let vx0 = 0.5 - self.next_float();
                    let vz0 = 0.5 - self.next_float();
                    let mut vel = self.base_velocity_with(vx0, 0.0, vz0);
                    vel[1] *= 0.2;
                    vel[0] *= 0.1;
                    vel[2] *= 0.1;
                    let lifetime = (8.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size: base_quad * 0.75,
                        size_mode: SizeMode::Constant,
                        color: [color[0], color[1], color[2], 1.0],
                        color_decay: [1.0; 3],
                        gravity: -0.1,
                        direct_gravity: false,
                        friction: 0.96,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Enchant { frames } => {
                    // FlyTowardsPositionParticle (ENCHANT): parametric path
                    // from the spawn point with a t^4*1.2 droop, quad
                    // 0.1*(r*0.5+0.2), lifetime r*10+30, pale (0.9f, 0.9f, f).
                    let size = 0.1 * (self.next_float() * 0.5 + 0.2);
                    let f = self.next_float() * 0.6 + 0.4;
                    let lifetime = (self.next_float() * 10.0) as u32 + 30;
                    let uv = if frames.is_empty() {
                        [0.0, 0.0, 1.0, 1.0]
                    } else {
                        frames[(self.next_float() * frames.len() as f32) as usize
                            % frames.len()]
                    };
                    Particle {
                        pos,
                        vel: [0.0; 3],
                        age: 0,
                        lifetime,
                        size,
                        size_mode: SizeMode::Constant,
                        color: [0.9 * f, 0.9 * f, f, 1.0],
                        color_decay: [1.0; 3],
                        gravity: 0.0,
                        direct_gravity: false,
                        friction: 1.0,
                        uv,
                        uv_frames: None,
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: Some(FlyPath::Enchant(pos)),
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
                ParticleKind::Witch { frames } => {
                    // SpellParticle.WitchProvider (WITCH): like the instant
                    // effect, purple (f, 0, f) with f = r*0.5+0.35.
                    let vx0 = 0.5 - self.next_float();
                    let vz0 = 0.5 - self.next_float();
                    let mut vel = self.base_velocity_with(vx0, 0.0, vz0);
                    vel[1] *= 0.2;
                    vel[0] *= 0.1;
                    vel[2] *= 0.1;
                    let lifetime = (8.0 / (self.next_float() * 0.8 + 0.2)) as u32;
                    let f = self.next_float() * 0.5 + 0.35;
                    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    Particle {
                        pos,
                        vel,
                        age: 0,
                        lifetime,
                        size: base_quad * 0.75,
                        size_mode: SizeMode::Constant,
                        color: [f, 0.0, f, 1.0],
                        color_decay: [1.0; 3],
                        gravity: -0.1,
                        direct_gravity: false,
                        friction: 0.96,
                        uv,
                        uv_frames: Some(frames.clone()),
                        emitter_frames: None,
                        on_ground: false,
                        vertical: false,
                        kill_on_ground: false,
                        kill_roll: 1.0,
                        fly_path: None,
                        yd_boost: 0.0,
                        spiral: false,
                        clamp_vel_y: false,
                        alpha_fade: AlphaFade::None,
                        fade_color: None,
                        color_lerp: None,
                        drip_chain: None,
                        lava_smoke: None,
                    }
                }
            };

            self.particles.push(p);
        }
    }

    /// Advance all particles one tick — MC `Particle.tick`. `ground_fn`
    /// returns ground Y at (x, z).
    pub fn tick(&mut self, ground_fn: &dyn Fn(f32, f32) -> f32) {
        // MC `HugeExplosionSeedParticle.tick`: each tick (before aging) the
        // emitter spawns 6 EXPLOSION flashes at ±4 random offsets, with the
        // flash's size parameter d3 = age/lifetime (pre-increment age).
        // Collected up front because the `retain_mut` pass forbids pushes.
        let mut emitter_spawns: Vec<([f32; 3], f32, Vec<[f32; 4]>)> = Vec::new();
        // MC custom ticks that spawn successors mid-tick: LavaParticle SMOKE
        // and the DripParticle hang → fall → land chain. Constructed eagerly
        // (with the tick RNG) and pushed after the `retain_mut` pass.
        let mut deferred: Vec<Particle> = Vec::new();
        let mut rng_state = self.rng_state;
        for p in self.particles.iter() {
            if let Some(frames) = &p.emitter_frames {
                let d3 = p.age as f32 / p.lifetime.max(1) as f32;
                let size = 2.0 * (1.0 - d3 * 0.5);
                for _ in 0..6 {
                    let jx = (lcg_next(&mut rng_state) - lcg_next(&mut rng_state)) * 4.0;
                    let jy = (lcg_next(&mut rng_state) - lcg_next(&mut rng_state)) * 4.0;
                    let jz = (lcg_next(&mut rng_state) - lcg_next(&mut rng_state)) * 4.0;
                    emitter_spawns.push((
                        [p.pos[0] + jx, p.pos[1] + jy, p.pos[2] + jz],
                        size,
                        frames.clone(),
                    ));
                }
            }
        }

        self.particles.retain_mut(|p| {
            p.age += 1;

            // MC `DripParticle.preMoveUpdate`: the hang stage ramps its color
            // (CoolingDripHangParticle) from the remaining lifetime and, when
            // the lifetime runs out, spawns the falling particle in its
            // place with the hang's (≈0) velocity.
            if let Some(chain) = p.drip_chain {
                if chain.lava && chain.fall_uv.is_some() {
                    let rem = p.lifetime.saturating_sub(p.age - 1) as f32;
                    p.color[0] = 1.0;
                    p.color[1] = 16.0 / (40.0 - rem + 16.0);
                    p.color[2] = 4.0 / (40.0 - rem + 8.0);
                }
                if p.age >= p.lifetime {
                    if let Some(fall_uv) = chain.fall_uv {
                        deferred.push(drip_fall_particle(p.pos, fall_uv, chain, &mut rng_state));
                    }
                    return false;
                }
            }
            if p.age >= p.lifetime {
                return false;
            }

            // MC `PortalParticle.tick` / `FlyTowardsPositionParticle.tick`:
            // parametric position paths replace gravity/movement entirely.
            if let Some(path) = p.fly_path {
                let t = p.age as f32 / p.lifetime.max(1) as f32;
                match path {
                    // Portal: f = 1 - t + 2t^2, y += (1 - t).
                    FlyPath::Portal(start) => {
                        let f = 1.0 - t + t * t * 2.0;
                        p.pos[0] = start[0] + p.vel[0] * f;
                        p.pos[1] = start[1] + p.vel[1] * f + (1.0 - t);
                        p.pos[2] = start[2] + p.vel[2] * f;
                    }
                    // Enchant: f = 1 - t, y -= t^4 * 1.2.
                    FlyPath::Enchant(start) => {
                        let f = 1.0 - t;
                        let droop = t * t * t * t * 1.2;
                        p.pos[0] = start[0] + p.vel[0] * f;
                        p.pos[1] = start[1] + p.vel[1] * f - droop;
                        p.pos[2] = start[2] + p.vel[2] * f;
                    }
                }
                return true;
            }

            // CampfireSmokeParticle: random xz jitter ±r/5000 before moving.
            if p.alpha_fade == AlphaFade::Campfire {
                let jx = lcg_next(&mut rng_state) / 5000.0
                    * if lcg_next(&mut rng_state) < 0.5 { 1.0 } else { -1.0 };
                let jz = lcg_next(&mut rng_state) / 5000.0
                    * if lcg_next(&mut rng_state) < 0.5 { 1.0 } else { -1.0 };
                p.vel[0] += jx;
                p.vel[2] += jz;
            }

            // Gravity: base `yd -= 0.04 * gravity`; WaterDropParticle /
            // DripParticle / FallingDustParticle override tick and subtract
            // gravity directly.
            if p.direct_gravity {
                p.vel[1] -= p.gravity;
            } else {
                p.vel[1] -= 0.04 * p.gravity;
            }

            // BubbleParticle: `yd += 0.002` before moving.
            p.vel[1] += p.yd_boost;

            // WaterCurrentDownParticle: xz spiral `+= 0.6*cos/sin(angle)`
            // then ×0.07 (the xz "friction"); angle advances 0.08/tick.
            if p.spiral {
                let angle = (p.age - 1) as f32 * 0.08;
                p.vel[0] += 0.6 * angle.cos();
                p.vel[2] += 0.6 * angle.sin();
                p.vel[0] *= 0.07;
                p.vel[2] *= 0.07;
            }

            // FallingDustParticle: `yd = max(yd, -0.14)`.
            if p.clamp_vel_y {
                p.vel[1] = p.vel[1].max(-0.14);
            }

            // Move.
            p.pos[0] += p.vel[0];
            p.pos[1] += p.vel[1];
            p.pos[2] += p.vel[2];

            // Ground collision.
            let ground_y = ground_fn(p.pos[0], p.pos[2]);
            if p.pos[1] <= ground_y + 0.01 {
                p.pos[1] = ground_y + 0.01;
                p.vel[1] = 0.0;
                p.on_ground = true;
                // MC `FallAndLandParticle.postMoveUpdate`: landing spawns the
                // land particle (SPLASH / LANDING_LAVA) and removes the drip.
                if let Some(chain) = p.drip_chain {
                    if chain.fall_uv.is_none() {
                        deferred.push(drip_land_particle(
                            p.pos,
                            chain.land_uv,
                            chain.land_color,
                            &mut rng_state,
                        ));
                        return false;
                    }
                }
                // WaterDropParticle: 50% chance to die on landing.
                if p.kill_on_ground && p.kill_roll < 0.5 {
                    return false;
                }
            }

            // Air friction.
            p.vel[0] *= p.friction;
            p.vel[1] *= p.friction;
            p.vel[2] *= p.friction;

            // Ground friction (MC: xd/zd *= 0.7 whenever onGround).
            if p.on_ground {
                p.vel[0] *= 0.7;
                p.vel[2] *= 0.7;
            }

            // MC `LavaParticle.tick`: after the base tick, spawns SMOKE at
            // the current position with the lava's velocity while
            // `random.nextFloat() > age/lifetime`.
            if let Some(frames) = &p.lava_smoke {
                let f = p.age as f32 / p.lifetime.max(1) as f32;
                if lcg_next(&mut rng_state) > f {
                    deferred.push(lava_smoke_particle(p.pos, p.vel, frames, &mut rng_state));
                }
            }

            // Per-tick color decay (MC CritParticle: g*0.96, b*0.9).
            p.color[0] *= p.color_decay[0];
            p.color[1] *= p.color_decay[1];
            p.color[2] *= p.color_decay[2];

            // MC `SimpleAnimatedParticle.tick`: alpha fades after half life;
            // CampfireSmokeParticle fades −0.015 from lifetime−60 on.
            match p.alpha_fade {
                AlphaFade::AfterHalf => {
                    if p.age > p.lifetime / 2 {
                        p.color[3] = 1.0
                            - (p.age as f32 - (p.lifetime / 2) as f32)
                                / p.lifetime.max(1) as f32;
                    }
                }
                AlphaFade::Campfire => {
                    if p.age >= p.lifetime.saturating_sub(60) && p.color[3] > 0.01 {
                        p.color[3] -= 0.015;
                    }
                }
                AlphaFade::None => {}
            }
            // MC `SimpleAnimatedParticle` fade color: RGB lerps 20%/tick.
            if let Some(fc) = p.fade_color {
                if p.age > p.lifetime / 2 {
                    p.color[0] += (fc[0] - p.color[0]) * 0.2;
                    p.color[1] += (fc[1] - p.color[1]) * 0.2;
                    p.color[2] += (fc[2] - p.color[2]) * 0.2;
                }
            }
            // MC `DustColorTransitionParticle`: color lerps from → to by
            // age/(lifetime + 1).
            if let Some((from, to)) = p.color_lerp {
                let t = p.age as f32 / (p.lifetime as f32 + 1.0);
                p.color[0] = from[0] + (to[0] - from[0]) * t;
                p.color[1] = from[1] + (to[1] - from[1]) * t;
                p.color[2] = from[2] + (to[2] - from[2]) * t;
            }

            true
        });
        self.rng_state = rng_state;

        // Successors spawned mid-tick (lava smoke, drip falls/lands).
        for p in deferred {
            if self.particles.len() >= MAX_PARTICLES {
                break;
            }
            self.particles.push(p);
        }

        // HugeExplosionParticle flashes from the emitters: no motion, gray
        // rand*0.6+0.4, lifetime 6+nextInt(4), fixed quad size.
        for (pos, size, frames) in emitter_spawns {
            if self.particles.len() >= MAX_PARTICLES {
                break;
            }
            let c = lcg_next(&mut self.rng_state) * 0.6 + 0.4;
            let lifetime = (6 + (lcg_next(&mut self.rng_state) * 4.0) as u32).max(1);
            let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
            self.particles.push(Particle {
                pos,
                vel: [0.0; 3],
                age: 0,
                lifetime,
                size,
                size_mode: SizeMode::Constant,
                color: [c, c, c, 1.0],
                color_decay: [1.0; 3],
                gravity: 0.0,
                direct_gravity: false,
                friction: 1.0,
                uv,
                uv_frames: Some(frames),
                emitter_frames: None,
                on_ground: false,
                vertical: false,
                kill_on_ground: false,
                kill_roll: 1.0,
                fly_path: None,
                yd_boost: 0.0,
                spiral: false,
                clamp_vel_y: false,
                alpha_fade: AlphaFade::None,
                fade_color: None,
                color_lerp: None,
                drip_chain: None,
                lava_smoke: None,
            });
        }
    }

}

/// MC `SmokeParticle` (BaseAshSmokeParticle) spawned by `LavaParticle.tick`:
/// base velocity ×0.1 plus the lava's velocity, gray r*0.3, quad base*0.75,
/// lifetime max(1, (int)(8/(r*0.8+0.2))).
fn lava_smoke_particle(
    pos: [f32; 3],
    vel: [f32; 3],
    frames: &[[f32; 4]],
    rng: &mut u64,
) -> Particle {
    let mut vx = (lcg_next(rng) * 2.0 - 1.0) * 0.4;
    let mut vy = (lcg_next(rng) * 2.0 - 1.0) * 0.4;
    let mut vz = (lcg_next(rng) * 2.0 - 1.0) * 0.4;
    let d6 = (lcg_next(rng) + lcg_next(rng) + 1.0) * 0.15;
    let mag = (vx * vx + vy * vy + vz * vz).sqrt().max(0.0001);
    vx = vx / mag * d6 * 0.4;
    vy = vy / mag * d6 * 0.4 + 0.1;
    vz = vz / mag * d6 * 0.4;
    let vel = [vx * 0.1 + vel[0], vy * 0.1 + vel[1], vz * 0.1 + vel[2]];
    let c = lcg_next(rng) * 0.3;
    let lifetime = ((8.0 / (lcg_next(rng) * 0.8 + 0.2)) as u32).max(1);
    let base_quad = 0.1 * (lcg_next(rng) * 0.5 + 0.5) * 2.0;
    let uv = frames.first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
    Particle {
        pos,
        vel,
        age: 0,
        lifetime,
        size: base_quad * 0.75,
        size_mode: SizeMode::GrowIn,
        color: [c, c, c, 1.0],
        color_decay: [1.0; 3],
        gravity: -0.1,
        direct_gravity: false,
        friction: 0.96,
        uv,
        uv_frames: Some(frames.to_vec()),
        emitter_frames: None,
        on_ground: false,
        vertical: false,
        kill_on_ground: false,
        kill_roll: 1.0,
        fly_path: None,
        yd_boost: 0.0,
        spiral: false,
        clamp_vel_y: false,
        alpha_fade: AlphaFade::None,
        fade_color: None,
        color_lerp: None,
        drip_chain: None,
        lava_smoke: None,
    }
}

/// MC `DripParticle.FallAndLandParticle` spawned when the hang stage
/// expires: gravity 0.06 (direct), friction 0.98, lifetime
/// `64/(r*0.8+0.2)`, blue or lava-orange tint.
fn drip_fall_particle(pos: [f32; 3], uv: [f32; 4], chain: DripChain, rng: &mut u64) -> Particle {
    let lifetime = (64.0 / (lcg_next(rng) * 0.8 + 0.2)) as u32;
    let base_quad = 0.1 * (lcg_next(rng) * 0.5 + 0.5) * 2.0;
    let color = if chain.lava {
        [1.0, 0.2857143, 0.083333336]
    } else {
        [0.2, 0.3, 1.0]
    };
    Particle {
        pos,
        vel: [0.0; 3],
        age: 0,
        lifetime,
        size: base_quad,
        size_mode: SizeMode::Constant,
        color: [color[0], color[1], color[2], 1.0],
        color_decay: [1.0; 3],
        gravity: 0.06,
        direct_gravity: true,
        friction: 0.98,
        uv,
        uv_frames: None,
        emitter_frames: None,
        on_ground: false,
        vertical: false,
        kill_on_ground: false,
        kill_roll: 1.0,
        fly_path: None,
        yd_boost: 0.0,
        spiral: false,
        clamp_vel_y: false,
        alpha_fade: AlphaFade::None,
        fade_color: None,
        color_lerp: None,
        drip_chain: Some(DripChain {
            fall_uv: None,
            land_uv: chain.land_uv,
            land_color: chain.land_color,
            lava: chain.lava,
        }),
        lava_smoke: None,
    }
}

/// MC `DripParticle.DripLandParticle` spawned when a falling drip hits the
/// ground: gravity 0.06 (direct), friction 0.98, lifetime `16/(r*0.8+0.2)`.
fn drip_land_particle(
    pos: [f32; 3],
    uv: [f32; 4],
    color: [f32; 3],
    rng: &mut u64,
) -> Particle {
    let lifetime = (16.0 / (lcg_next(rng) * 0.8 + 0.2)) as u32;
    let base_quad = 0.1 * (lcg_next(rng) * 0.5 + 0.5) * 2.0;
    Particle {
        pos,
        vel: [0.0; 3],
        age: 0,
        lifetime,
        size: base_quad,
        size_mode: SizeMode::Constant,
        color: [color[0], color[1], color[2], 1.0],
        color_decay: [1.0; 3],
        gravity: 0.06,
        direct_gravity: true,
        friction: 0.98,
        uv,
        uv_frames: None,
        emitter_frames: None,
        on_ground: false,
        vertical: false,
        kill_on_ground: false,
        kill_roll: 1.0,
        fly_path: None,
        yd_boost: 0.0,
        spiral: false,
        clamp_vel_y: false,
        alpha_fade: AlphaFade::None,
        fade_color: None,
        color_lerp: None,
        drip_chain: None,
        lava_smoke: None,
    }
}

/// MC `RandomSource.nextFloat()` — the same LCG `ParticleSim::next_float`
/// uses, callable while the particle list is borrowed.
fn lcg_next(state: &mut u64) -> f32 {
    *state = state.wrapping_mul(2862933555777941757).wrapping_add(3037000493);
    ((*state >> 33) as f32) / (u32::MAX as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_ground(_x: f32, _z: f32) -> f32 {
        -1000.0
    }

    fn flat_ground(_x: f32, _z: f32) -> f32 {
        0.0
    }

    #[test]
    fn terrain_particle_matches_mc_defaults() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::BlockBreak { uv: [0.0, 0.0, 0.25, 0.25] }, [0.0, 10.0, 0.0], 64);
        assert_eq!(sim.particles.len(), 64);
        for p in &sim.particles {
            assert!((p.gravity - 1.0).abs() < 1e-6);
            assert!((p.friction - 0.98).abs() < 1e-6);
            // lifetime = (int)(4.0 / (r*0.9 + 0.1)) ∈ [4, 40]
            assert!(p.lifetime >= 4 && p.lifetime <= 40, "lifetime {}", p.lifetime);
            // quadSize = base(0.1..0.2) / 2
            assert!(p.size >= 0.05 - 1e-6 && p.size <= 0.1 + 1e-6);
            assert!((p.color[0] - 0.6).abs() < 1e-6);
        }
    }

    #[test]
    fn particles_removed_at_lifetime() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::Heart { uv: [0.0, 0.0, 1.0, 1.0] }, [0.0, 10.0, 0.0], 8);
        assert_eq!(sim.particles.len(), 8);
        for p in &sim.particles {
            assert_eq!(p.lifetime, 16); // HeartParticle fixed lifetime
        }
        for _ in 0..16 {
            sim.tick(&no_ground);
        }
        assert!(sim.particles.is_empty());
    }

    #[test]
    fn gravity_and_friction_per_mc_tick() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::BlockBreak { uv: [0.0, 0.0, 0.25, 0.25] }, [0.0, 100.0, 0.0], 1);
        let vy0 = sim.particles[0].vel[1];
        sim.tick(&no_ground);
        // yd = (yd - 0.04 * gravity) * friction
        let expected = (vy0 - 0.04) * 0.98;
        assert!((sim.particles[0].vel[1] - expected).abs() < 1e-5);
    }

    #[test]
    fn water_drop_uses_direct_gravity() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::Splash { uv: [0.0, 0.0, 1.0, 1.0] }, [0.0, 100.0, 0.0], 1);
        let vy0 = sim.particles[0].vel[1];
        sim.tick(&no_ground);
        // yd = (yd - 0.06) * 0.98  (WaterDropParticle.tick overrides)
        let expected = (vy0 - 0.06) * 0.98;
        assert!((sim.particles[0].vel[1] - expected).abs() < 1e-5);
    }

    #[test]
    fn smoke_rises_with_negative_gravity() {
        let mut sim = ParticleSim::new();
        sim.spawn(
            ParticleKind::Smoke { frames: vec![[0.0, 0.0, 1.0, 1.0]], vel: None },
            [0.0, 5.0, 0.0],
            16,
        );
        for _ in 0..5 {
            sim.tick(&no_ground);
        }
        // gravity -0.1 → yd gains 0.004/tick; all particles stay above start
        for p in &sim.particles {
            assert!(p.pos[1] > 4.9, "smoke y {}", p.pos[1]);
        }
    }

    #[test]
    fn smoke_uses_passed_velocity_verbatim() {
        let mut sim = ParticleSim::new();
        sim.spawn(
            ParticleKind::Smoke { frames: vec![[0.0, 0.0, 1.0, 1.0]], vel: Some([2.0, -3.0, 0.5]) },
            [0.0, 100.0, 0.0],
            1,
        );
        let p = &sim.particles[0];
        assert!((p.vel[0] - 2.0).abs() < 1e-6);
        assert!((p.vel[1] + 3.0).abs() < 1e-6);
        assert!((p.vel[2] - 0.5).abs() < 1e-6);
        assert!((p.gravity + 0.1).abs() < 1e-6);
        assert!((p.friction - 0.96).abs() < 1e-6);
    }

    #[test]
    fn explosion_flash_is_static_gray_flash() {
        let mut sim = ParticleSim::new();
        sim.spawn(
            ParticleKind::Explosion { frames: vec![[0.0, 0.0, 0.25, 0.25]; 2], size: 1.0 },
            [10.0, 20.0, 30.0],
            32,
        );
        assert_eq!(sim.particles.len(), 32);
        for p in &sim.particles {
            assert!(p.lifetime >= 6 && p.lifetime <= 9, "lifetime {}", p.lifetime);
            assert!((p.size - 1.0).abs() < 1e-6);
            assert_eq!(p.size_mode, SizeMode::Constant);
            assert_eq!(p.vel, [0.0; 3]);
            assert_eq!(p.gravity, 0.0);
            assert_eq!(p.friction, 1.0);
            let c = p.color[0];
            assert!(c >= 0.4 - 1e-6 && c <= 1.0 + 1e-6, "gray {}", c);
        }
        let pos0 = sim.particles[0].pos;
        sim.tick(&no_ground);
        // No motion: the flash must not move.
        assert!((sim.particles[0].pos[0] - pos0[0]).abs() < 1e-6);
        assert!((sim.particles[0].pos[1] - pos0[1]).abs() < 1e-6);
    }

    #[test]
    fn explosion_emitter_spawns_flashes_then_dies() {
        let mut sim = ParticleSim::new();
        let frames = vec![[0.0, 0.0, 0.25, 0.25]; 4];
        sim.spawn(ParticleKind::ExplosionEmitter { frames: frames.clone() }, [0.0, 0.0, 0.0], 1);
        // The emitter lives exactly 8 ticks, spawning 6 flashes per tick.
        // d3 = age/8 (pre-increment) → size 2.0 on tick 0, 1.125 on tick 7.
        let mut first_sizes: Vec<f32> = Vec::new();
        let mut last_sizes: Vec<f32> = Vec::new();
        for t in 0..8 {
            sim.tick(&no_ground);
            let fresh: Vec<f32> = sim
                .particles
                .iter()
                .filter(|p| p.emitter_frames.is_none() && p.age == 0)
                .map(|p| p.size)
                .collect();
            assert_eq!(fresh.len(), 6, "fresh flashes after tick {}", t);
            if t == 0 {
                first_sizes = fresh.clone();
            }
            if t == 7 {
                last_sizes = fresh.clone();
            }
        }
        assert!(sim.particles.iter().all(|p| p.emitter_frames.is_none()));
        assert!(first_sizes.iter().all(|s| (*s - 2.0).abs() < 1e-6));
        assert!(last_sizes.iter().all(|s| (*s - 1.125).abs() < 1e-6));
        // Survivors keep sizes within the 2.0 → 1.125 envelope.
        assert!(sim
            .particles
            .iter()
            .all(|p| (1.125 - 1e-6) <= p.size && p.size <= 2.0 + 1e-6));
        // Flash offsets: |jitter| < 4 per axis (r1 - r2 ∈ (-1, 1)).
        for p in &sim.particles {
            assert!(p.pos[0].abs() < 4.0 + 1e-6 && p.pos[1].abs() < 4.0 + 1e-6 && p.pos[2].abs() < 4.0 + 1e-6);
        }
    }

    #[test]
    fn poof_matches_explode_particle() {
        let mut sim = ParticleSim::new();
        sim.spawn(
            ParticleKind::Poof { frames: vec![[0.0, 0.0, 1.0, 1.0]], vel: [1.0, 2.0, 3.0] },
            [0.0, 10.0, 0.0],
            64,
        );
        for p in &sim.particles {
            // velocity = passed + jitter within ±0.05
            assert!((p.vel[0] - 1.0).abs() <= 0.05 + 1e-6);
            assert!((p.vel[1] - 2.0).abs() <= 0.05 + 1e-6);
            assert!((p.vel[2] - 3.0).abs() <= 0.05 + 1e-6);
            assert!((p.gravity + 0.1).abs() < 1e-6);
            assert!((p.friction - 0.9).abs() < 1e-6);
            // quadSize = 0.1 * (r1*r2*6 + 1) ∈ [0.1, 0.7]
            assert!(p.size >= 0.1 - 1e-6 && p.size <= 0.7 + 1e-6, "size {}", p.size);
            // lifetime = (int)(16/(r*0.8+0.2)) + 2 ∈ [18, 82]
            assert!(p.lifetime >= 18 && p.lifetime <= 82, "lifetime {}", p.lifetime);
            let c = p.color[0];
            assert!(c >= 0.7 - 1e-6 && c <= 1.0 + 1e-6, "gray {}", c);
            assert_eq!(p.size_mode, SizeMode::Constant);
        }
    }

    #[test]
    fn crit_color_decays_each_tick() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::Crit { uv: [0.0, 0.0, 1.0, 1.0] }, [0.0, 100.0, 0.0], 1);
        let g0 = sim.particles[0].color[1];
        let b0 = sim.particles[0].color[2];
        sim.tick(&no_ground);
        assert!((sim.particles[0].color[1] - g0 * 0.96).abs() < 1e-6);
        assert!((sim.particles[0].color[2] - b0 * 0.9).abs() < 1e-6);
    }

    #[test]
    fn ground_collision_rests_particle_with_ground_friction() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::BlockBreak { uv: [0.0, 0.0, 0.25, 0.25] }, [0.0, 0.2, 0.0], 1);
        sim.particles[0].vel = [0.1, -0.5, 0.1];
        sim.tick(&flat_ground);
        let p = &sim.particles[0];
        assert!(p.on_ground);
        assert!((p.pos[1] - 0.01).abs() < 1e-6);
        // x/z: (0.1) * friction 0.98 * ground 0.7
        assert!((p.vel[0] - 0.1 * 0.98 * 0.7).abs() < 1e-6);
    }

    #[test]
    fn flame_lifetime_is_rising_particle_formula() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::Flame { uv: [0.0, 0.0, 1.0, 1.0] }, [0.0, 5.0, 0.0], 64);
        for p in &sim.particles {
            // 8/(r*0.8+0.2) ∈ [8,40], +4 → [12, 44]
            assert!(p.lifetime >= 12 && p.lifetime <= 44, "lifetime {}", p.lifetime);
            assert!((p.friction - 0.96).abs() < 1e-6);
            assert_eq!(p.size_mode, SizeMode::FlameShrink);
        }
    }

    #[test]
    fn max_particle_cap() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::Heart { uv: [0.0, 0.0, 1.0, 1.0] }, [0.0, 5.0, 0.0], MAX_PARTICLES as u32 + 100);
        assert_eq!(sim.particles.len(), MAX_PARTICLES);
    }

    #[test]
    fn dust_matches_mc_physics() {
        let mut sim = ParticleSim::new();
        let frames = vec![[0.0, 0.0, 0.125, 0.125]; 8];
        sim.spawn(ParticleKind::Dust { frames, color: [1.0, 0.0, 0.0], scale: 1.0 }, [0.0, 10.0, 0.0], 32);
        assert_eq!(sim.particles.len(), 32);
        for p in &sim.particles {
            assert!((p.friction - 0.96).abs() < 1e-6);
            assert_eq!(p.gravity, 0.0);
            assert_eq!(p.size_mode, SizeMode::GrowIn);
            // quad = base(0.1..0.2) * 0.75 * 1.0
            assert!(p.size >= 0.075 - 1e-6 && p.size <= 0.15 + 1e-6, "size {}", p.size);
            // lifetime = max(1, (int)(8/(r*0.8+0.2)) * 1.0) ∈ [1, 40]
            assert!(p.lifetime >= 1 && p.lifetime <= 40, "lifetime {}", p.lifetime);
            // red only (green component ~0)
            assert!(p.color[1] < 1e-6);
            assert!(p.color[0] >= 0.0 && p.color[0] <= 1.0);
        }
        let p = &sim.particles[0];
        // velocity scaled by 0.1: |v| small
        assert!(p.vel[0].abs() < 0.15 && p.vel[1].abs() < 0.15 && p.vel[2].abs() < 0.15);
    }

    #[test]
    fn portal_follows_parametric_path() {
        let mut sim = ParticleSim::new();
        let frames = vec![[0.0, 0.0, 0.125, 0.125]; 8];
        sim.spawn(ParticleKind::Portal { frames, vel: [0.0, 0.5, 0.0] }, [0.0, 10.0, 0.0], 1);
        let p0 = &sim.particles[0];
        assert!(p0.lifetime >= 40 && p0.lifetime <= 50, "lifetime {}", p0.lifetime);
        assert_eq!(p0.size_mode, SizeMode::PortalRamp);
        let lt = p0.lifetime;
        let start = p0.pos;
        sim.tick(&no_ground);
        let p = &sim.particles[0];
        // t = 1/lt: f = 1 - t + 2t^2, y = start.y + 0.5*f + (1-t)
        let t = 1.0 / lt as f32;
        let f = 1.0 - t + t * t * 2.0;
        assert!((p.pos[0] - start[0]).abs() < 1e-5);
        assert!((p.pos[1] - (start[1] + 0.5 * f + (1.0 - t))).abs() < 1e-5);
        assert!((p.pos[2] - start[2]).abs() < 1e-5);
        // no gravity/friction: velocity untouched by physics
        assert!((p.vel[1] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn bubble_rises_with_boost() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::Bubble { uv: [0.0, 0.0, 1.0, 1.0] }, [0.0, 10.0, 0.0], 1);
        let vy0 = sim.particles[0].vel[1];
        let y0 = sim.particles[0].pos[1];
        sim.tick(&no_ground);
        // yd = (yd + 0.002) * 0.85; gravity 0
        let expected = (vy0 + 0.002) * 0.85;
        assert!((sim.particles[0].vel[1] - expected).abs() < 1e-6);
        // pos += (yd + boost) before friction applies.
        assert!((sim.particles[0].pos[1] - y0 - (vy0 + 0.002)).abs() < 1e-6);
        assert!((sim.particles[0].friction - 0.85).abs() < 1e-6);
        // lifetime 8/(r*0.8+0.2) ∈ [8, 40]
        assert!(sim.particles[0].lifetime >= 8 && sim.particles[0].lifetime <= 40);
    }

    #[test]
    fn drip_hang_spawns_fall_then_land() {
        let mut sim = ParticleSim::new();
        sim.spawn(
            ParticleKind::DrippingWater {
                uv: [0.0, 0.0, 0.25, 0.25],
                fall_uv: [0.25, 0.0, 0.5, 0.25],
                land_uv: [0.5, 0.0, 0.75, 0.25],
                land_color: [0.2, 0.3, 1.0],
            },
            [0.0, 0.5, 0.0],
            1,
        );
        // Hang: lifetime 40, gravity 0.0012 direct, friction 0.0196.
        assert_eq!(sim.particles[0].lifetime, 40);
        assert!(sim.particles[0].direct_gravity);
        assert!((sim.particles[0].gravity - 0.0012).abs() < 1e-6);
        assert!((sim.particles[0].friction - 0.0196).abs() < 1e-6);
        // 40 ticks: the hang expires and spawns the falling particle.
        for _ in 0..40 {
            sim.tick(&flat_ground);
        }
        assert_eq!(sim.particles.len(), 1, "hang must spawn exactly one fall");
        let fall = &sim.particles[0];
        assert_eq!(fall.uv, [0.25, 0.0, 0.5, 0.25]);
        assert!(fall.drip_chain.is_some() && fall.drip_chain.unwrap().fall_uv.is_none());
        // Fall from y=0.5 with gravity 0.06/tick lands within ~5 ticks.
        for _ in 0..6 {
            sim.tick(&flat_ground);
        }
        assert_eq!(sim.particles.len(), 1, "fall must spawn exactly one land");
        let land = &sim.particles[0];
        assert_eq!(land.uv, [0.5, 0.0, 0.75, 0.25]);
        assert!(land.drip_chain.is_none());
        // Land tint is the water blue.
        assert!((land.color[0] - 0.2).abs() < 1e-6);
        // Land lifetime 16/(r*0.8+0.2) ∈ [16, 80].
        assert!(land.lifetime >= 16 && land.lifetime <= 80);
    }

    #[test]
    fn lava_hang_ramps_color_and_lava_smoke_spawns() {
        let mut sim = ParticleSim::new();
        sim.spawn(
            ParticleKind::DrippingLava {
                uv: [0.0, 0.0, 0.25, 0.25],
                fall_uv: [0.25, 0.0, 0.5, 0.25],
                land_uv: [0.5, 0.0, 0.75, 0.25],
                land_color: [1.0, 0.2857143, 0.083333336],
            },
            [0.0, 20.0, 0.0],
            1,
        );
        sim.tick(&no_ground);
        // First tick: rem = 40 → g = 16/16 = 1, b = 4/8 = 0.5.
        assert!((sim.particles[0].color[0] - 1.0).abs() < 1e-6);
        assert!((sim.particles[0].color[1] - 1.0).abs() < 1e-6);
        assert!((sim.particles[0].color[2] - 0.5).abs() < 1e-6);

        // LavaParticle emits SMOKE while `r > age/lifetime`.
        sim.spawn(
            ParticleKind::Lava { uv: [0.0, 0.0, 1.0, 1.0], smoke_frames: vec![[0.0, 0.0, 1.0, 1.0]] },
            [0.0, 20.0, 0.0],
            1,
        );
        let lava = &sim.particles[1];
        assert!((lava.gravity - 0.75).abs() < 1e-6);
        assert!((lava.friction - 0.999).abs() < 1e-6);
        assert_eq!(lava.size_mode, SizeMode::LavaShrink);
        let mut smoke_seen = false;
        for _ in 0..8 {
            sim.tick(&no_ground);
            // Smoke particles (gravity -0.1) may appear after lava ticks.
            smoke_seen = smoke_seen
                || sim.particles.iter().any(|p| (p.gravity + 0.1).abs() < 1e-6);
        }
        assert!(smoke_seen, "lava should emit smoke within 8 ticks");
    }

    #[test]
    fn note_color_matches_pitch() {
        let mut sim = ParticleSim::new();
        let tau = std::f32::consts::TAU;
        // pitch 0.25 → r = sin(π/2) = 1 → 1.0; g = sin((0.25+1/3)τ)*0.65+0.35
        let pitch = 0.25;
        sim.spawn(ParticleKind::Note { uv: [0.0, 0.0, 1.0, 1.0], pitch }, [0.0, 10.0, 0.0], 1);
        let p = &sim.particles[0];
        let expect_r = (0.65 * (pitch * tau).sin() + 0.35).max(0.0);
        let expect_g = (0.65 * ((pitch + 1.0 / 3.0) * tau).sin() + 0.35).max(0.0);
        let expect_b = (0.65 * ((pitch + 2.0 / 3.0) * tau).sin() + 0.35).max(0.0);
        assert!((p.color[0] - expect_r).abs() < 1e-6);
        assert!((p.color[1] - expect_g).abs() < 1e-6);
        assert!((p.color[2] - expect_b).abs() < 1e-6);
        assert_eq!(p.lifetime, 6);
        assert_eq!(p.pos[1], 10.5); // spawned at y + 0.5
        assert!((p.friction - 0.66).abs() < 1e-6);
        // yd = base_vel*0.01 + 0.2 → rises
        assert!(p.vel[1] > 0.2 - 1e-6);
    }

    #[test]
    fn enchant_follows_droop_curve() {
        let mut sim = ParticleSim::new();
        let frames = vec![[0.0, 0.0, 1.0, 1.0]];
        sim.spawn(ParticleKind::Enchant { frames }, [0.0, 10.0, 0.0], 1);
        let p = &sim.particles[0];
        assert!(p.lifetime >= 30 && p.lifetime <= 40, "lifetime {}", p.lifetime);
        let lt = p.lifetime;
        // After half the life, the y droop t^4*1.2 is visible.
        for _ in 0..(lt / 2) {
            sim.tick(&no_ground);
        }
        let p = &sim.particles[0];
        let t = p.age as f32 / lt as f32;
        let expect_y = 10.0 - t * t * t * t * 1.2;
        assert!((p.pos[1] - expect_y).abs() < 1e-5, "y {} vs {}", p.pos[1], expect_y);
    }

    #[test]
    fn simple_animated_fades_after_half_life() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::Firework { frames: vec![[0.0, 0.0, 1.0, 1.0]] }, [0.0, 10.0, 0.0], 1);
        let p = &sim.particles[0];
        assert!(p.lifetime >= 48 && p.lifetime <= 59);
        assert!((p.gravity - 0.1).abs() < 1e-6);
        assert!((p.friction - 0.91).abs() < 1e-6);
        let lt = p.lifetime;
        for _ in 0..(lt / 2 + 1) {
            sim.tick(&no_ground);
        }
        assert!(sim.particles[0].color[3] < 1.0 - 1e-6);
    }

    #[test]
    fn current_down_spirals_downward() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::CurrentDown { uv: [0.0, 0.0, 1.0, 1.0] }, [0.0, 20.0, 0.0], 1);
        let p = &sim.particles[0];
        assert_eq!(p.vel, [0.0, -0.05, 0.0]);
        assert!(p.lifetime >= 30 && p.lifetime <= 89);
        let mut max_drift = 0.0f32;
        for _ in 0..30 {
            sim.tick(&no_ground);
            let p = &sim.particles[0];
            max_drift = max_drift.max(p.pos[0].abs()).max(p.pos[2].abs());
            assert!(p.pos[1] < 20.0);
        }
        // xz drift stays bounded by the 0.07-scaled spiral (|v| ≤ 0.6*0.07).
        assert!(max_drift < 30.0 * 0.05, "drift {}", max_drift);
    }

    #[test]
    fn falling_dust_clamps_velocity() {
        let mut sim = ParticleSim::new();
        sim.spawn(ParticleKind::FallingDust { frames: vec![[0.0, 0.0, 1.0, 1.0]] }, [0.0, 100.0, 0.0], 1);
        let p = &sim.particles[0];
        // lifetime = max(1, (int)(32/(r*0.8+0.2)) * 0.9) ∈ [1, 144]
        assert!(p.lifetime >= 1 && p.lifetime <= 144);
        assert_eq!(p.size_mode, SizeMode::GrowIn);
        let lt = p.lifetime;
        let vy0 = p.vel[1];
        for _ in 0..(lt - 1) {
            sim.tick(&no_ground);
        }
        // yd = max(vy0 - 0.003*t, -0.14) after t ticks.
        let expect = (vy0 - 0.003 * (lt - 1) as f32).max(-0.14);
        assert!((sim.particles[0].vel[1] - expect).abs() < 1e-6);
        // A sufficiently long fall always hits the -0.14 clamp.
        if vy0 - 0.003 * (lt - 1) as f32 <= -0.14 {
            assert!((sim.particles[0].vel[1] - (-0.14)).abs() < 1e-6);
        }
    }

    #[test]
    fn campfire_smoke_fades_and_dies_long() {
        let mut sim = ParticleSim::new();
        sim.spawn(
            ParticleKind::CampfireSmoke { frames: vec![[0.0, 0.0, 1.0, 1.0]; 12], signal: false },
            [0.0, 10.0, 0.0],
            1,
        );
        let p = &sim.particles[0];
        assert!(p.lifetime >= 80 && p.lifetime <= 129, "lifetime {}", p.lifetime);
        assert!((p.color[3] - 0.9).abs() < 1e-6);
        let lt = p.lifetime;
        // Before the fade window the alpha stays 0.9.
        for _ in 0..(lt.saturating_sub(61)) {
            sim.tick(&no_ground);
        }
        assert!((sim.particles[0].color[3] - 0.9).abs() < 1e-6);
        // In the fade window it drops by 0.015/tick.
        let a0 = sim.particles[0].color[3];
        sim.tick(&no_ground);
        assert!((sim.particles[0].color[3] - (a0 - 0.015)).abs() < 1e-6);
    }

    #[test]
    fn sweep_attack_is_static_four_tick_flash() {
        let mut sim = ParticleSim::new();
        sim.spawn(
            ParticleKind::SweepAttack { frames: vec![[0.0, 0.0, 0.125, 0.125]; 8], size: 1.0 },
            [0.0, 10.0, 0.0],
            1,
        );
        let p = &sim.particles[0];
        assert_eq!(p.lifetime, 4);
        assert_eq!(p.size, 1.0);
        let pos0 = p.pos;
        sim.tick(&no_ground);
        assert_eq!(sim.particles[0].pos, pos0);
        for _ in 0..4 {
            sim.tick(&no_ground);
        }
        assert!(sim.particles.is_empty());
    }

    #[test]
    fn dust_color_transition_lerps_each_tick() {
        let mut sim = ParticleSim::new();
        let frames = vec![[0.0, 0.0, 0.125, 0.125]; 8];
        sim.spawn(
            ParticleKind::DustColorTransition { frames, from: [1.0, 0.0, 0.0], to: [0.0, 0.0, 1.0], scale: 1.0 },
            [0.0, 10.0, 0.0],
            1,
        );
        let p = &sim.particles[0];
        let (from_c, to_c) = p.color_lerp.unwrap();
        sim.tick(&no_ground);
        let p = &sim.particles[0];
        let t = p.age as f32 / (p.lifetime as f32 + 1.0);
        // from red (green 0) → to blue (green 0): green stays 0.
        assert!((p.color[1]).abs() < 1e-6);
        let expect_r = from_c[0] * (1.0 - t) + to_c[0] * t;
        let expect_b = from_c[2] * (1.0 - t) + to_c[2] * t;
        assert!((p.color[0] - expect_r).abs() < 1e-5, "r {} vs {}", p.color[0], expect_r);
        assert!((p.color[2] - expect_b).abs() < 1e-5, "b {} vs {}", p.color[2], expect_b);
    }
}
