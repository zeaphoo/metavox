//! First-person hand/item rendering — MC `ItemInHandRenderer` equivalent.
//!
//! Renders the player arms (empty-hand `renderPlayerArm` chain) and held
//! items (vanilla `firstperson_*` display transform plus the swing, eat,
//! bow, block, trident, crossbow and brush use animations) with the exact
//! pose-stack math of `ItemInHandRenderer.renderArmWithItem`.

use glam::{Mat4, Vec3};

use crate::model::BakedPart;

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct HandUniform {
    mvp: [[f32; 4]; 4],
    /// mode.x = 1.0 → flat vertex color (map frame/decoration quads).
    mode: [f32; 4],
}

/// MC `renderMapHand` — the arm pose for the two-handed map grip.
pub fn map_hand_arm_transform(right: bool) -> Mat4 {
    let f = if right { 1.0 } else { -1.0 };
    rot_y(92.0) * rot_x(45.0) * rot_z(f * -41.0) * trans(f * 0.3, -1.1, 0.45)
}

/// MC `renderTwoHandedMap` — both hands hold the map in front of the face.
pub fn two_handed_map_transform(pitch_deg: f32, equip: f32, swing: f32) -> Mat4 {
    let f2 = swing.clamp(0.0, 1.0);
    let f3 = f2.sqrt();
    let f4 = -0.2 * (f2 * PI).sin();
    let f5 = -0.4 * (f3 * PI).sin();
    let mut m = trans(0.0, -f4 / 2.0, f5);
    // MC `calculateMapTilt(xRot)`; metavox pitch is up-positive = -xRot.
    let mut f6 = (1.0 + pitch_deg / 45.0 + 0.1).clamp(0.0, 1.0);
    f6 = -(f6 * PI).cos() * 0.5 + 0.5;
    m *= trans(
        0.0,
        0.04 + equip.clamp(0.0, 1.0) * -1.2 + f6 * -0.5,
        -0.72,
    );
    m *= rot_x(f6 * -85.0);
    let f7 = (f3 * PI).sin();
    m *= rot_x(f7 * 20.0);
    m *= Mat4::from_scale(Vec3::splat(2.0));
    m
}

/// MC `renderOneHandedMap` shared prefix: `translate(f2*0.125, -0.125, 0)`.
pub fn one_handed_map_prefix(right: bool) -> Mat4 {
    let f2 = if right { 1.0 } else { -1.0 };
    trans(f2 * 0.125, -0.125, 0.0)
}

/// MC `renderOneHandedMap` — the map held flat in one hand.
pub fn one_handed_map_transform(equip: f32, swing: f32, right: bool) -> Mat4 {
    let f2 = if right { 1.0 } else { -1.0 };
    let mut m = one_handed_map_prefix(right);
    m *= trans(f2 * 0.51, -0.08 + equip.clamp(0.0, 1.0) * -1.2, -0.75);
    let f1 = swing.clamp(0.0, 1.0);
    let f3 = f1.sqrt();
    let f4 = (f3 * PI).sin();
    let f5 = -0.5 * f4;
    let f6 = 0.4 * (f3 * 2.0 * PI).sin();
    let f7 = -0.3 * (f1 * PI).sin();
    m *= trans(f2 * f5, f6 - 0.3 * f4, f7);
    m *= rot_x(f4 * -45.0);
    m *= rot_y(f2 * f4 * -30.0);
    m
}

/// MC `renderOneHandedMap` arm branch: the holding arm under a one-handed
/// map (prefix, ±10° roll, `renderPlayerArm` chain with the hand pivot).
#[allow(clippy::too_many_arguments)]
pub fn one_handed_map_arm_pose(
    tilt_x_deg: f32,
    tilt_y_deg: f32,
    equip: f32,
    swing: f32,
    right: bool,
) -> Mat4 {
    let f2 = if right { 1.0 } else { -1.0 };
    let tilt = rot_x(tilt_x_deg) * rot_y(tilt_y_deg);
    tilt * one_handed_map_prefix(right)
        * rot_z(f2 * 10.0)
        * arm_transform(equip, swing, right)
        * trans(
            if right { -5.0 / 16.0 } else { 5.0 / 16.0 },
            2.0 / 16.0,
            0.0,
        )
        * Mat4::from_rotation_z(if right { 0.1 } else { -0.1 })
}

/// Full held-map pose: the `renderHandsWithItems` view-lag tilt plus the
/// two-handed or one-handed map chain (MC `renderArmWithItem` MAP_ID branch).
#[allow(clippy::too_many_arguments)]
pub fn map_pose(
    tilt_x_deg: f32,
    tilt_y_deg: f32,
    pitch_deg: f32,
    equip: f32,
    swing: f32,
    two_handed: bool,
    right: bool,
) -> Mat4 {
    let tilt = rot_x(tilt_x_deg) * rot_y(tilt_y_deg);
    if two_handed {
        tilt * two_handed_map_transform(pitch_deg, equip, swing)
    } else {
        tilt * one_handed_map_transform(equip, swing, right)
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct HandVertex {
    position: [f32; 3],
    texcoord: [f32; 2],
    color: [f32; 4],
}

/// MC `ItemUseAnimation` cases handled for the first-person view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandUseAnim {
    None,
    /// EAT / DRINK — `applyEatTransform`.
    Eat,
    /// BLOCK — shield skips the transform, other items get the sword block pose.
    Block,
    Bow,
    /// TRIDENT case (spear charge).
    Trident,
    Crossbow,
    Brush,
}

/// One held item: atlas UV and whether it renders as a block cube.
#[derive(Debug, Clone, Copy)]
pub struct HeldItemInfo {
    pub uv: [f32; 4],
    pub is_block: bool,
}

/// Everything the hand pass needs for one frame (MC `renderHandsWithItems`
/// inputs: attack anim, pitch, equip heights, use state).
#[derive(Debug, Clone)]
pub struct HandFrame {
    /// Camera pitch in degrees (drives the held-map `calculateMapTilt`).
    pub pitch_deg: f32,
    /// MC `renderHandsWithItems`: `(viewXRot - xBob) * 0.1` tilt.
    pub tilt_x_deg: f32,
    /// MC `renderHandsWithItems`: `(viewYRot - yBob) * 0.1` tilt.
    pub tilt_y_deg: f32,
    /// Main-hand attack progress [0,1] (MC `getAttackAnim`).
    pub swing_main: f32,
    /// Off-hand attack progress.
    pub swing_off: f32,
    /// Main-hand equip height term: MC `swapAnimationScale * (1 - lerp(oH, H))`.
    pub equip_main: f32,
    pub equip_off: f32,
    pub held_main: Option<HeldItemInfo>,
    pub held_off: Option<HeldItemInfo>,
    /// Active use animation on the main hand.
    pub use_anim: HandUseAnim,
    /// MC `getUseItemRemainingTicks - partialTick + 1`.
    pub use_ticks_left: f32,
    /// MC `getUseItemDuration`.
    pub use_duration: f32,
    /// Whether the item being used is a shield (BLOCK skips its transform).
    pub use_is_shield: bool,
    /// Render the off hand (MC `evaluateWhichHandsToRender`).
    pub render_off: bool,
    /// Render the bare main arm — MC `renderArmWithItem` only renders the
    /// player arm when the main-hand item is empty.
    pub render_main_arm: bool,
}

const PI: f32 = std::f32::consts::PI;

fn rot_x(deg: f32) -> Mat4 {
    Mat4::from_rotation_x(deg.to_radians())
}
fn rot_y(deg: f32) -> Mat4 {
    Mat4::from_rotation_y(deg.to_radians())
}
fn rot_z(deg: f32) -> Mat4 {
    Mat4::from_rotation_z(deg.to_radians())
}
fn trans(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// MC `applyItemArmTransform`: `translate(i*0.56, -0.52 + h*-0.6, -0.72)`.
pub fn item_arm_transform(h: f32, right: bool) -> Mat4 {
    let i = if right { 1.0 } else { -1.0 };
    trans(i * 0.56, -0.52 + h * -0.6, -0.72)
}

/// MC `swingArm` + `applyItemArmAttackTransform` (post-multiplied onto `m`).
pub fn swing_item_transform(m: Mat4, f: f32, right: bool) -> Mat4 {
    let i = if right { 1.0 } else { -1.0 };
    let sqrt_f = f.sqrt();
    let f1 = -0.4 * (sqrt_f * PI).sin();
    let f2 = 0.2 * (sqrt_f * 2.0 * PI).sin();
    let f3 = -0.2 * (f * PI).sin();
    let mut m = m * trans(i * f1, f2, f3);
    let s1 = (f * f * PI).sin();
    m *= rot_y(i * (45.0 + s1 * -20.0));
    let s2 = (sqrt_f * PI).sin();
    m *= rot_z(i * s2 * -20.0);
    m *= rot_x(s2 * -80.0);
    m *= rot_y(i * -45.0);
    m
}

/// MC `applyEatTransform`. `ticks_left` = remaining - partial + 1.
pub fn eat_transform(m: Mat4, ticks_left: f32, duration: f32, right: bool) -> Mat4 {
    let f2 = ticks_left / duration.max(1.0);
    let mut m = m;
    if f2 < 0.8 {
        let jiggle = ((ticks_left / 4.0 * PI).cos() * 0.1).abs();
        m *= trans(0.0, jiggle, 0.0);
    }
    let f3 = 1.0 - f2.clamp(0.0, 1.0).powf(27.0);
    let i = if right { 1.0 } else { -1.0 };
    m *= trans(f3 * 0.6 * i, f3 * -0.5, f3 * 0.0);
    m *= rot_y(i * f3 * 90.0);
    m *= rot_x(f3 * 10.0);
    m *= rot_z(i * f3 * 30.0);
    m
}

/// MC BOW/TRIDENT/CROSSBOW charge follow-up (shake + push + scale + yaw).
pub fn charge_push_transform(m: Mat4, elapsed: f32, charge01: f32, right: bool, z_push: f32) -> Mat4 {
    let k = if right { 1.0 } else { -1.0 };
    let mut m = m;
    if charge01 > 0.1 {
        let f6 = ((elapsed - 0.1) * 1.3).sin();
        let f7 = charge01 - 0.1;
        let f8 = f6 * f7;
        m *= trans(f8 * 0.0, f8 * 0.004, f8 * 0.0);
    }
    m *= trans(charge01 * 0.0, charge01 * 0.0, charge01 * z_push);
    m *= Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 + charge01 * 0.2));
    // Axis.YN.rotationDegrees(k * 45) == rotY(-k*45)
    m *= rot_y(-k * 45.0);
    m
}

/// MC BOW case pose (after the base `applyItemArmTransform`).
pub fn bow_transform(m: Mat4, elapsed: f32, right: bool) -> Mat4 {
    let k = if right { 1.0 } else { -1.0 };
    let mut m = m * trans(k * -0.2785682, 0.18344387, 0.15731531);
    m *= rot_x(-13.935);
    m *= rot_y(k * 35.3);
    m *= rot_z(k * -9.785);
    let mut f5 = elapsed / 20.0;
    f5 = (f5 * f5 + f5 * 2.0) / 3.0;
    if f5 > 1.0 {
        f5 = 1.0;
    }
    charge_push_transform(m, elapsed, f5, right, 0.04)
}

/// MC TRIDENT case pose (after the base `applyItemArmTransform`).
pub fn trident_transform(m: Mat4, elapsed: f32, right: bool) -> Mat4 {
    let k = if right { 1.0 } else { -1.0 };
    let mut m = m * trans(k * -0.5, 0.7, 0.1);
    m *= rot_x(-55.0);
    m *= rot_y(k * 35.3);
    m *= rot_z(k * -9.785);
    let mut f5 = elapsed / 10.0;
    if f5 > 1.0 {
        f5 = 1.0;
    }
    let m = charge_push_transform(m, elapsed, f5, right, 0.2);
    m
}

/// MC CROSSBOW pulling pose (after the base `applyItemArmTransform`).
pub fn crossbow_transform(m: Mat4, elapsed: f32, charge_duration: f32, right: bool) -> Mat4 {
    let j = if right { 1.0 } else { -1.0 };
    let mut m = m * trans(j * -0.4785682, -0.094387, 0.05731531);
    m *= rot_x(-11.935);
    m *= rot_y(j * 65.3);
    m *= rot_z(j * -9.785);
    let mut f5 = elapsed / charge_duration.max(1.0);
    if f5 > 1.0 {
        f5 = 1.0;
    }
    charge_push_transform(m, elapsed, f5, right, 0.04)
}

/// MC BLOCK case pose for non-shield items (after the base transform).
pub fn block_transform(m: Mat4, right: bool) -> Mat4 {
    let k = if right { 1.0 } else { -1.0 };
    let mut m = m * trans(k * -0.14142136, 0.08, 0.14142136);
    m *= rot_x(-102.25);
    m *= rot_y(k * 13.365);
    m *= rot_z(k * 78.05);
    m
}

/// MC `applyBrushTransform` for the right/left arm.
pub fn brush_transform(m: Mat4, ticks_left_int: i32, partial: f32, right: bool) -> Mat4 {
    let f1 = (ticks_left_int % 10) as f32;
    let f2 = f1 - partial + 1.0;
    let f3 = 1.0 - f2 / 10.0;
    let f8 = -15.0 + 75.0 * (f3 * 2.0 * PI).cos();
    let mut m = m;
    if !right {
        m *= trans(0.1, 0.83, 0.35);
        m *= rot_x(-80.0);
        m *= rot_y(-90.0);
        m *= rot_x(f8);
        m *= trans(-0.3, 0.22, 0.35);
    } else {
        m *= trans(-0.25, 0.22, 0.35);
        m *= rot_x(-80.0);
        m *= rot_y(90.0);
        m *= rot_x(f8);
    }
    m
}

/// Vanilla item model display transform for first-person hands
/// (item_model.json `display.firstperson_righthand/lefthand`):
/// translate(±1.13, 3.2, 1.13)/16, rotationXYZ(0, ∓90, ±25), scale 0.68,
/// then the model-centering `translate(-0.5)` and 1/16 px→block scale.
pub fn first_person_item_transform(right: bool) -> Mat4 {
    let (ry, rz) = if right { (-90.0, 25.0) } else { (90.0, -25.0) };
    let mut m = trans(1.13 / 16.0, 3.2 / 16.0, 1.13 / 16.0);
    // Quaternionf.rotationXYZ(x, y, z) — Z applied first to the vector.
    m *= rot_x(0.0) * rot_y(ry) * rot_z(rz);
    m *= Mat4::from_scale(Vec3::splat(0.68));
    m *= trans(-0.5, -0.5, -0.5);
    m *= Mat4::from_scale(Vec3::splat(1.0 / 16.0));
    m
}

/// MC `renderPlayerArm` transform chain (empty hand / arm under an item).
pub fn arm_transform(equip: f32, swing: f32, right: bool) -> Mat4 {
    let f = equip.clamp(0.0, 1.0);
    let f1 = swing.clamp(0.0, 1.0);
    let f2 = if right { 1.0 } else { -1.0 };
    let f3 = f1.sqrt();
    let f4 = -0.3 * (f3 * PI).sin();
    let f5 = 0.4 * (f3 * 2.0 * PI).sin();
    let f6 = -0.4 * (f1 * PI).sin();

    let mut m = trans(f2 * (f4 + 0.64000005), f5 + -0.6 + f * -0.6, f6 + -0.71999997);
    m *= rot_y(f2 * 45.0);
    let f7 = (f1 * f1 * PI).sin();
    let f8 = (f3 * PI).sin();
    m *= rot_y(f2 * f8 * 70.0);
    m *= rot_z(f2 * f7 * -20.0);
    m *= trans(f2 * -1.0, 3.6, 3.5);
    m *= rot_z(f2 * 120.0);
    m *= rot_x(200.0);
    m *= rot_y(f2 * -135.0);
    m *= trans(f2 * 5.6, 0.0, 0.0);
    m
}

/// Dynamic-offset uniform ring: each draw gets its own slot because
/// `queue.write_buffer` lands immediately, before the recorded render
/// pass executes — sharing one slot would make the last write win for
/// every draw in the frame.
struct UniformRing {
    buffer: wgpu::Buffer,
    stride: u32,
    slots: u32,
    next: u32,
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
}

impl UniformRing {
    fn new(device: &wgpu::Device) -> Self {
        let align = device.limits().min_uniform_buffer_offset_alignment as usize;
        let stride = ((std::mem::size_of::<HandUniform>() + align - 1) / align * align) as u32;
        let slots = 256u32;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hand_uniform"),
            size: (stride as u64) * (slots as u64),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hand_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                // fs_main reads u_hand.mode.x for the flat-color map quads.
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hand_bg"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: std::num::NonZeroU64::new(stride as u64),
                }),
            }],
        });
        Self { buffer, stride, slots, next: 0, layout, bind_group }
    }

    fn reset(&mut self) {
        self.next = 0;
    }

    /// Write one MVP/mode uniform into the next ring slot and return its
    /// dynamic bind offset.
    fn alloc(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, mvp: Mat4, mode: [f32; 4]) -> u32 {
        if self.next >= self.slots {
            self.slots *= 2;
            self.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("hand_uniform"),
                size: (self.stride as u64) * (self.slots as u64),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("hand_bg"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.buffer,
                        offset: 0,
                        size: std::num::NonZeroU64::new(self.stride as u64),
                    }),
                }],
            });
        }
        let off = self.next * self.stride;
        self.next += 1;
        let uniform = HandUniform { mvp: mvp.to_cols_array_2d(), mode };
        queue.write_buffer(&self.buffer, off as u64, bytemuck::bytes_of(&uniform));
        off
    }
}

pub struct HandPipeline {
    pipeline: wgpu::RenderPipeline,
    right_arm_buffer: wgpu::Buffer,
    right_arm_index: wgpu::Buffer,
    right_arm_count: u32,
    left_arm_buffer: wgpu::Buffer,
    left_arm_index: wgpu::Buffer,
    left_arm_count: u32,
    item_buffer: Option<wgpu::Buffer>,
    item_index: Option<wgpu::Buffer>,
    item_capacity: usize,
    map_quads: Option<MapQuads>,
    uniform_ring: UniformRing,
}

impl HandPipeline {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        atlas_bgl: &wgpu::BindGroupLayout,
        entity_atlas_bg: &wgpu::BindGroup,
        player_uv: Option<[f32; 4]>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hand.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/hand.wgsl").into()),
        });

        let uniform_ring = UniformRing::new(device);

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hand_pl"),
            bind_group_layouts: &[&uniform_ring.layout, atlas_bgl],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hand_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<HandVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                        wgpu::VertexAttribute {
                            offset: 12,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 20,
                            shader_location: 2,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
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

        // Bake the player model arms so per-face UVs and box proportions
        // match the third-person model exactly.
        let (rv, ri) = Self::build_arm_geometry(player_uv, "right_arm");
        let (lv, li) = Self::build_arm_geometry(player_uv, "left_arm");

        use wgpu::util::DeviceExt;
        let right_arm_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hand_vtx_r"),
            contents: bytemuck::cast_slice(&rv),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let right_arm_index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hand_idx_r"),
            contents: bytemuck::cast_slice(&ri),
            usage: wgpu::BufferUsages::INDEX,
        });
        let left_arm_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hand_vtx_l"),
            contents: bytemuck::cast_slice(&lv),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let left_arm_index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hand_idx_l"),
            contents: bytemuck::cast_slice(&li),
            usage: wgpu::BufferUsages::INDEX,
        });

        let _ = entity_atlas_bg;

        Self {
            pipeline,
            right_arm_buffer,
            right_arm_index,
            right_arm_count: ri.len() as u32,
            left_arm_buffer,
            left_arm_index,
            left_arm_count: li.len() as u32,
            item_buffer: None,
            item_index: None,
            item_capacity: 0,
            map_quads: None,
            uniform_ring,
        }
    }

    /// Bake one player-model arm part (positions relative to the shoulder
    /// pivot, in block units) with UVs remapped into the player's atlas region.
    fn build_arm_geometry(
        player_uv: Option<[f32; 4]>,
        part_name: &str,
    ) -> (Vec<HandVertex>, Vec<u32>) {
        let [au0, av0, au1, av1] = player_uv.unwrap_or([0.0, 0.0, 1.0, 1.0]);

        let def = crate::models::mob_def(metavox_entity::EntityType::Player)
            .map(|m| m.def.bake());
        let arm = def.as_ref().and_then(|m| find_part(&m.root, part_name));

        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        if let Some(arm) = arm {
            for quad in &arm.quads {
                let shade = face_shade(quad.normal);
                let base = vertices.len() as u32;
                for i in 0..4 {
                    let uv = quad.uvs[i];
                    vertices.push(HandVertex {
                        position: quad.positions[i],
                        texcoord: [au0 + uv[0] * (au1 - au0), av0 + uv[1] * (av1 - av0)],
                        color: [shade, shade, shade, 1.0],
                    });
                }
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }

        (vertices, indices)
    }

    /// MC generated item model geometry: block items render as a full cube,
    /// flat items as an extruded sprite (front/back quads at z 7.5/8.5 px).
    fn build_item_geometry(uv: [f32; 4], is_block: bool) -> (Vec<HandVertex>, Vec<u32>) {
        let [u0, v0, u1, v1] = uv;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        let mut push_quad = |corners: [[f32; 3]; 4], shade: f32| {
            let base = vertices.len() as u32;
            let quad_uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
            for i in 0..4 {
                vertices.push(HandVertex {
                    position: corners[i],
                    texcoord: quad_uv[i],
                    color: [shade, shade, shade, 1.0],
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        };

        if is_block {
            // Unit cube in px (0..16), all faces use the particle icon.
            let (a, b) = (0.0f32, 16.0f32);
            let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
                // +Y (top), -Y (bottom), +Z (south), -Z (north), +X (east), -X (west)
                (
                    [[a, b, b], [b, b, b], [b, b, a], [a, b, a]],
                    [0.0, 1.0, 0.0],
                ),
                (
                    [[a, a, a], [b, a, a], [b, a, b], [a, a, b]],
                    [0.0, -1.0, 0.0],
                ),
                (
                    [[a, a, b], [b, a, b], [b, b, b], [a, b, b]],
                    [0.0, 0.0, 1.0],
                ),
                (
                    [[b, a, a], [a, a, a], [a, b, a], [b, b, a]],
                    [0.0, 0.0, -1.0],
                ),
                (
                    [[b, a, b], [b, a, a], [b, b, a], [b, b, b]],
                    [1.0, 0.0, 0.0],
                ),
                (
                    [[a, a, a], [a, a, b], [a, b, b], [a, b, a]],
                    [-1.0, 0.0, 0.0],
                ),
            ];
            for (corners, normal) in faces {
                push_quad(corners, face_shade(normal));
            }
        } else {
            // Extruded sprite (MC ItemLayerModel: front z=7.5, back z=8.5).
            let shade = 1.0;
            push_quad(
                [[0.0, 0.0, 7.5], [16.0, 0.0, 7.5], [16.0, 16.0, 7.5], [0.0, 16.0, 7.5]],
                shade,
            );
            push_quad(
                [[16.0, 0.0, 8.5], [0.0, 0.0, 8.5], [0.0, 16.0, 8.5], [16.0, 16.0, 8.5]],
                shade,
            );
        }

        (vertices, indices)
    }

    /// Render both hands (arms + held items + use animations) for one frame.
    /// `proj` is the projection matrix only (no view); `entity_atlas_bg`
    /// binds the player skin, `block_atlas_bg` the block/item atlas.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        queue: &wgpu::Queue,
        proj: Mat4,
        frame: &HandFrame,
        entity_atlas_bg: &wgpu::BindGroup,
        block_atlas_bg: &wgpu::BindGroup,
        device: &wgpu::Device,
    ) {
        // MC renderHandsWithItems: hands lag the smoothed view orientation
        // by 10% — XP tilt applied before YP.
        let tilt = rot_x(frame.tilt_x_deg) * rot_y(frame.tilt_y_deg);
        self.uniform_ring.reset();

        // ── Main-hand arm ─────────────────────────────────────────────
        // MC renderArmWithItem: the bare player arm renders only when the
        // main-hand item is empty.
        if frame.render_main_arm {
            // MC `AvatarRenderer.renderHand`: `renderPlayerArm` works in
            // block units, then `ModelPart.translateAndRotate` adds
            // offset/16 (pivot -5,2,0 px) and rotates — zRot = 0.1 rad.
            // Cube vertices are already baked in block units (SCALE_FACTOR
            // 16), so no extra scale here.
            let m = tilt
                * arm_transform(frame.equip_main, frame.swing_main, true)
                * trans(-5.0 / 16.0, 2.0 / 16.0, 0.0)
                * Mat4::from_rotation_z(0.1);
            draw_mesh(
                render_pass,
                queue,
                device,
                &mut self.uniform_ring,
                &self.pipeline,
                proj,
                m,
                &self.right_arm_buffer,
                &self.right_arm_index,
                self.right_arm_count,
                entity_atlas_bg,
                [0.0; 4],
            );
        }

        // ── Main-hand item ────────────────────────────────────────────
        if let Some(held) = frame.held_main {
            let mut m = tilt;
            // MC renderArmWithItem use branch / idle branch.
            match frame.use_anim {
                HandUseAnim::None => {
                    m *= item_arm_transform(frame.equip_main, true);
                    m = swing_item_transform(m, frame.swing_main, true);
                }
                HandUseAnim::Eat => {
                    // EAT/DRINK have customArmTransform: no base before the
                    // eat transform, but applyItemArmTransform after it.
                    m = eat_transform(m, frame.use_ticks_left, frame.use_duration, true);
                    m *= item_arm_transform(frame.equip_main, true);
                }
                HandUseAnim::Block => {
                    m *= item_arm_transform(frame.equip_main, true);
                    if !frame.use_is_shield {
                        m = block_transform(m, true);
                    }
                }
                HandUseAnim::Bow => {
                    m *= item_arm_transform(frame.equip_main, true);
                    let elapsed = frame.use_duration - frame.use_ticks_left;
                    m = bow_transform(m, elapsed, true);
                }
                HandUseAnim::Trident => {
                    m *= item_arm_transform(frame.equip_main, true);
                    let elapsed = frame.use_duration - frame.use_ticks_left;
                    m = trident_transform(m, elapsed, true);
                }
                HandUseAnim::Crossbow => {
                    m *= item_arm_transform(frame.equip_main, true);
                    let elapsed = frame.use_duration - frame.use_ticks_left;
                    // MC charge duration for an unenchanted crossbow is 25.
                    m = crossbow_transform(m, elapsed, 25.0, true);
                }
                HandUseAnim::Brush => {
                    m *= item_arm_transform(frame.equip_main, true);
                    // partial = 0 at snapshot tick granularity.
                    m = brush_transform(m, frame.use_ticks_left.ceil() as i32, 0.0, true);
                }
            }
            m *= first_person_item_transform(true);
            self.draw_item(render_pass, queue, device, proj, m, held, block_atlas_bg);
        }

        // ── Off hand ──────────────────────────────────────────────────
        // MC renderArmWithItem: an off-hand item renders the item model
        // only (no arm), and an empty off hand renders nothing — the left
        // arm appears solely through the map paths.
        if frame.render_off {
            if let Some(held) = frame.held_off {
                let mut m = tilt;
                m *= item_arm_transform(frame.equip_off, false);
                m = swing_item_transform(m, frame.swing_off, false);
                m *= first_person_item_transform(false);
                self.draw_item(render_pass, queue, device, proj, m, held, block_atlas_bg);
            }
        }
    }

    fn draw_item(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        queue: &wgpu::Queue,
        device: &wgpu::Device,
        proj: Mat4,
        model: Mat4,
        held: HeldItemInfo,
        atlas_bg: &wgpu::BindGroup,
    ) {
        let (vertices, indices) = Self::build_item_geometry(held.uv, held.is_block);
        if vertices.is_empty() {
            return;
        }
        let needed = vertices.len().max(64);
        if self.item_capacity < needed {
            self.item_capacity = needed.next_power_of_two();
            self.item_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("hand_item_vtx"),
                size: (self.item_capacity * std::mem::size_of::<HandVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.item_index = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("hand_item_idx"),
                size: (self.item_capacity * std::mem::size_of::<u32>()) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let (Some(vb), Some(ib)) = (self.item_buffer.as_ref(), self.item_index.as_ref()) else {
            return;
        };
        queue.write_buffer(vb, 0, bytemuck::cast_slice(&vertices));
        queue.write_buffer(ib, 0, bytemuck::cast_slice(&indices));
        draw_mesh(
            render_pass,
            queue,
            device,
            &mut self.uniform_ring,
            &self.pipeline,
            proj,
            model,
            vb,
            ib,
            indices.len() as u32,
            atlas_bg,
            [0.0; 4],
        );
    }
}

/// Map quad geometry in the `renderMap` local frame. Vertices are in the
/// 1/128-px units of `ItemInHandRenderer.renderMap` (the pose chain scales
/// them into block space); z offsets follow MC MAP_Z_OFFSET (-0.01 blocks =
/// -1.28 px) and DECORATION_Z_OFFSET (-0.02 blocks = -2.56 px).
struct MapQuads {
    frame: (wgpu::Buffer, wgpu::Buffer, u32),
    pixels: (wgpu::Buffer, wgpu::Buffer, u32),
    decoration: (wgpu::Buffer, wgpu::Buffer, u32),
}

fn build_map_quads(device: &wgpu::Device) -> MapQuads {
    use wgpu::util::DeviceExt;
    let quad = |corners: [[f32; 3]; 4], uvs: [[f32; 2]; 4], color: [f32; 4]| {
        let vertices: Vec<HandVertex> = corners
            .iter()
            .zip(uvs)
            .map(|(p, uv)| HandVertex {
                position: *p,
                texcoord: uv,
                color,
            })
            .collect();
        let indices = vec![0u32, 1, 2, 0, 2, 3];
        (
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("map_vtx"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("map_idx"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            }),
            indices.len() as u32,
        )
    };
    // MC map_background.png parchment tone (the texture itself is unmodeled;
    // the frame quad renders flat with this color).
    let parchment = [0.82, 0.74, 0.6, 1.0];
    let white = [1.0, 1.0, 1.0, 1.0];
    // MC renderMap background quad: -7..135 px, full UVs.
    let frame = quad(
        [
            [-7.0, 135.0, 0.0],
            [135.0, 135.0, 0.0],
            [135.0, -7.0, 0.0],
            [-7.0, -7.0, 0.0],
        ],
        [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        parchment,
    );
    // MapRenderer.render map quad: 0..128 px at MAP_Z_OFFSET.
    let pixels = quad(
        [
            [0.0, 128.0, -1.28],
            [128.0, 128.0, -1.28],
            [128.0, 0.0, -1.28],
            [0.0, 0.0, -1.28],
        ],
        [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        white,
    );
    // MapRenderer decoration quad: ±1 at DECORATION_Z_OFFSET (-2.56 px).
    let decoration = quad(
        [
            [-1.0, 1.0, -2.56],
            [1.0, 1.0, -2.56],
            [1.0, -1.0, -2.56],
            [-1.0, -1.0, -2.56],
        ],
        [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        white,
    );
    MapQuads { frame, pixels, decoration }
}

impl HandPipeline {
    /// MC `renderMap`'s px→block chain, shared by all map quads.
    fn map_frame() -> Mat4 {
        rot_y(180.0)
            * rot_z(180.0)
            * Mat4::from_scale(Vec3::splat(0.38))
            * trans(-0.5, -0.5, 0.0)
            * Mat4::from_scale(Vec3::splat(1.0 / 128.0))
    }

    /// Draw the held map (MC `ItemInHandRenderer.renderMap` + `MapRenderer`).
    /// `pose` is the map-hand pose (tilt already included). `map_bg` is the
    /// dynamic 128×128 map texture; when absent only the parchment frame is
    /// drawn (MC MAP_BACKGROUND fallback). `arrows` are (x, y, rot) PLAYER
    /// decorations in map-px / 1/16-turns.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_held_map(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        queue: &wgpu::Queue,
        device: &wgpu::Device,
        proj: Mat4,
        pose: Mat4,
        map_bg: Option<&wgpu::BindGroup>,
        arrows: &[(f32, f32, f32)],
        entity_atlas_bg: &wgpu::BindGroup,
        two_handed: bool,
        // One-handed map holding arm pose + side (MC `renderOneHandedMap`
        // arm branch); None for the two-handed grip, which draws its own
        // arms.
        arm_pose: Option<(Mat4, bool)>,
    ) {
        if self.map_quads.is_none() {
            self.map_quads = Some(build_map_quads(device));
        }
        let Some(q) = self.map_quads.as_ref() else { return };
        let frame_m = pose * Self::map_frame();

        if let Some((arm_m, right)) = arm_pose {
            let (arm_vb, arm_ib, arm_count) = if right {
                (
                    &self.right_arm_buffer,
                    &self.right_arm_index,
                    self.right_arm_count,
                )
            } else {
                (
                    &self.left_arm_buffer,
                    &self.left_arm_index,
                    self.left_arm_count,
                )
            };
            draw_mesh(
                render_pass,
                queue,
                device,
                &mut self.uniform_ring,
                &self.pipeline,
                proj,
                arm_m,
                arm_vb,
                arm_ib,
                arm_count,
                entity_atlas_bg,
                [0.0; 4],
            );
        }

        // Parchment frame — the map_background.png texture is unmodeled,
        // flat parchment color approximation.
        let (vb, ib, ic) = &q.frame;
        let mvp = proj * frame_m;
        let off = self.uniform_ring.alloc(device, queue, mvp, [1.0, 0.0, 0.0, 0.0]);
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, &self.uniform_ring.bind_group, &[off]);
        render_pass.set_bind_group(1, entity_atlas_bg, &[]);
        render_pass.set_vertex_buffer(0, vb.slice(..));
        render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..*ic, 0, 0..1);

        if let Some(bg) = map_bg {
            let (vb, ib, ic) = &q.pixels;
            let off = self.uniform_ring.alloc(device, queue, mvp, [0.0; 4]);
            render_pass.set_bind_group(0, &self.uniform_ring.bind_group, &[off]);
            render_pass.set_bind_group(1, bg, &[]);
            render_pass.set_vertex_buffer(0, vb.slice(..));
            render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..*ic, 0, 0..1);

            for (x, y, rot) in arrows {
                // MC MapRenderer: translate(x/2+64, y/2+64) * rotZ(rot*360/16)
                // * scale(4,4,3) * translate(-0.125, 0.125). The decoration
                // sprites (map_decorations atlas) are unmodeled — a flat
                // white 8×8 quad stands in for the marker.
                let m = frame_m
                    * trans(x / 2.0 + 64.0, y / 2.0 + 64.0, 0.0)
                    * rot_z(rot * 360.0 / 16.0)
                    * Mat4::from_scale(Vec3::new(4.0, 4.0, 3.0))
                    * trans(-0.125, 0.125, 0.0);
                let (vb, ib, ic) = &q.decoration;
                let off = self.uniform_ring.alloc(device, queue, proj * m, [1.0, 0.0, 0.0, 0.0]);
                render_pass.set_bind_group(0, &self.uniform_ring.bind_group, &[off]);
                render_pass.set_vertex_buffer(0, vb.slice(..));
                render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..*ic, 0, 0..1);
            }
        }
        if two_handed {
            // MC renderTwoHandedMap: rotY(90) then renderMapHand per arm.
            for right in [true, false] {
                let m = pose
                    * rot_y(90.0)
                    * map_hand_arm_transform(right)
                    * trans(if right { -5.0 / 16.0 } else { 5.0 / 16.0 }, 2.0 / 16.0, 0.0)
                    * Mat4::from_rotation_z(if right { 0.1 } else { -0.1 });
                let (arm_vb, arm_ib, arm_count) = if right {
                    (
                        &self.right_arm_buffer,
                        &self.right_arm_index,
                        self.right_arm_count,
                    )
                } else {
                    (
                        &self.left_arm_buffer,
                        &self.left_arm_index,
                        self.left_arm_count,
                    )
                };
                draw_mesh(
                    render_pass,
                    queue,
                    device,
                    &mut self.uniform_ring,
                    &self.pipeline,
                    proj,
                    m,
                    arm_vb,
                    arm_ib,
                    arm_count,
                    entity_atlas_bg,
                    [0.0; 4],
                );
            }
        }
    }
}

fn find_part<'a>(part: &'a crate::model::BakedPart, name: &str) -> Option<&'a BakedPart> {
    if part.name == name {
        return Some(part);
    }
    for child in &part.children {
        if let Some(p) = find_part(child, name) {
            return Some(p);
        }
    }
    None
}

/// Simple directional face shading matching `model::shade` brightness range.
fn face_shade(normal: [f32; 3]) -> f32 {
    let light = Vec3::new(0.3, 1.0, 0.2).normalize();
    let ndl = Vec3::from(normal).dot(light).max(0.0);
    0.65 + 0.35 * ndl
}

#[allow(clippy::too_many_arguments)]
fn draw_mesh(
    render_pass: &mut wgpu::RenderPass<'_>,
    queue: &wgpu::Queue,
    device: &wgpu::Device,
    ring: &mut UniformRing,
    pipeline: &wgpu::RenderPipeline,
    proj: Mat4,
    model: Mat4,
    vertex_buffer: &wgpu::Buffer,
    index_buffer: &wgpu::Buffer,
    index_count: u32,
    atlas_bg: &wgpu::BindGroup,
    mode: [f32; 4],
) {
    if index_count == 0 {
        return;
    }
    let off = ring.alloc(device, queue, proj * model, mode);
    render_pass.set_pipeline(pipeline);
    render_pass.set_bind_group(0, &ring.bind_group, &[off]);
    render_pass.set_bind_group(1, atlas_bg, &[]);
    render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
    render_pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
    render_pass.draw_indexed(0..index_count, 0, 0..1);
}

#[cfg(test)]
mod tests {
    #[test]
    fn arm_chain_lands_in_front_of_camera() {
        // Idle right arm under the MC chain (block units, pivot offset +
        // zRot 0.1 rad) must sit in front of the near plane (z < -0.05).
        let m = arm_transform(0.0, 0.0, true)
            * trans(-5.0 / 16.0, 2.0 / 16.0, 0.0)
            * Mat4::from_rotation_z(0.1);
        // Arm cube corners in px relative to the pivot (4×12×4 box).
        let mut any_visible = false;
        for x in [-3.0, 1.0] {
            for y in [-2.0, 10.0] {
                for z in [-2.0, 2.0] {
                    // Geometry is baked in block units.
                    let p = m.transform_point3(Vec3::new(x / 16.0, y / 16.0, z / 16.0));
                    if p.z < -0.05 && p.y < 0.0 {
                        any_visible = true;
                    }
                }
            }
        }
        assert!(any_visible, "idle arm must sit inside the view frustum");
    }

    #[test]
    fn arm_geometry_non_empty() {
        let (v, i) = HandPipeline::build_arm_geometry(None, "right_arm");
        assert!(!v.is_empty(), "right_arm quads must exist");
        assert!(!i.is_empty());
        assert_eq!(v.len() * 6 / 4, i.len());
        let (v2, _) = HandPipeline::build_arm_geometry(None, "left_arm");
        assert!(!v2.is_empty(), "left_arm quads must exist");
    }

    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn translation(m: Mat4) -> Vec3 {
        m.transform_point3(Vec3::ZERO)
    }

    #[test]
    fn item_arm_transform_matches_mc() {
        // translate(i*0.56, -0.52 + h*-0.6, -0.72)
        let t = translation(item_arm_transform(0.0, true));
        assert!(approx(t.x, 0.56) && approx(t.y, -0.52) && approx(t.z, -0.72));
        let t = translation(item_arm_transform(0.5, false));
        assert!(approx(t.x, -0.56) && approx(t.y, -0.52 - 0.3));
    }

    #[test]
    fn swing_item_positions_match_mc() {
        // f=0.5 right hand: translate(1*f1, f2, f3)
        let f = 0.5f32;
        let sf = f.sqrt();
        let f1 = -0.4 * (sf * PI).sin();
        let f2 = 0.2 * (sf * 2.0 * PI).sin();
        let f3 = -0.2 * (f * PI).sin();
        let m = swing_item_transform(Mat4::IDENTITY, f, true);
        let t = translation(m);
        assert!(approx(t.x, f1) && approx(t.y, f2) && approx(t.z, f3));
    }

    #[test]
    fn eat_transform_jiggle_and_raise() {
        // Early in eating (f2 >= 0.8): no jiggle, arm raised toward face by f3.
        let m = eat_transform(Mat4::IDENTITY, 30.0, 32.0, true);
        let f2 = 30.0f32 / 32.0;
        let f3 = 1.0 - f2.powf(27.0);
        let t = translation(m);
        assert!(approx(t.x, f3 * 0.6));
        assert!(approx(t.y, f3 * -0.5));
        // Late in eating (f2 < 0.8): jiggle adds |cos(tl/4*PI)|*0.1.
        let m = eat_transform(Mat4::IDENTITY, 8.0, 32.0, true);
        let f2 = 8.0f32 / 32.0;
        let jiggle = ((8.0 / 4.0 * PI).cos() * 0.1).abs();
        let f3 = 1.0 - f2.powf(27.0);
        let t = translation(m);
        assert!(approx(t.y, jiggle + f3 * -0.5));
    }

    #[test]
    fn bow_charge_curve_matches_mc() {
        // f5 = (f² + 2f)/3 with f = elapsed/20, clamped at 1.
        let elapsed = 10.0f32;
        let mut f5 = elapsed / 20.0;
        f5 = (f5 * f5 + f5 * 2.0) / 3.0;
        let m = bow_transform(Mat4::IDENTITY, elapsed, true);
        // The shake + z push are applied inside the rotated frame.
        let shake_y = ((elapsed - 0.1) * 1.3).sin() * (f5 - 0.1) * 0.004;
        let r = rot_x(-13.935) * rot_y(35.3) * rot_z(-9.785);
        let base = Vec3::new(-0.2785682, 0.18344387, 0.15731531);
        let expected = base + r.transform_vector3(Vec3::new(0.0, shake_y, f5 * 0.04));
        let t = translation(m);
        assert!(approx(t.x, expected.x));
        assert!(approx(t.y, expected.y));
        assert!(approx(t.z, expected.z));
    }

    #[test]
    fn first_person_display_transform_scales_and_centers() {
        let m = first_person_item_transform(true);
        // A point at model px (8,8,8) (cube center) maps to
        // T(t) * R * S(0.68) * (0,0,0) + centering: center -> (0,0,0) then +t.
        let p = m.transform_point3(Vec3::new(8.0, 8.0, 8.0));
        assert!(approx(p.x, 1.13 / 16.0));
        assert!(approx(p.y, 3.2 / 16.0));
        assert!(approx(p.z, 1.13 / 16.0));
    }

    #[test]
    fn arm_transform_idle_right_hand() {
        let m = arm_transform(0.0, 0.0, true);
        // Chain ends with translate(5.6, 0, 0) in arm space; verify finite
        // and that the mirror produces the opposite x for the final translate.
        let t_r = translation(m);
        let t_l = translation(arm_transform(0.0, 0.0, false));
        assert!(t_r.x.is_finite() && t_r.y.is_finite() && t_r.z.is_finite());
        assert!(approx(t_r.x, -t_l.x));
    }

    #[test]
    fn block_transform_matches_mc() {
        let m = block_transform(Mat4::IDENTITY, true);
        let t = translation(m);
        assert!(approx(t.x, -0.14142136));
        assert!(approx(t.y, 0.08));
        assert!(approx(t.z, 0.14142136));
    }

    #[test]
    fn map_frame_transform_matches_mc() {
        // rotY(180) * rotZ(180) * scale(0.38) * translate(-0.5, -0.5, 0) * scale(1/128)
        let m = HandPipeline::map_frame();
        // Origin: translate(-0.5,-0.5,0) then scale(0.38) -> (-0.19,-0.19,0);
        // rotZ(180) -> (0.19,0.19,0); rotY(180) flips x: (-0.19, 0.19, 0)
        let t = translation(m);
        assert!(approx(t.x, -0.19));
        assert!(approx(t.y, 0.19));
        assert!(approx(t.z, 0.0));
        // 128 px corner: scale(1/128) -> (1,1,0); trans -> (0.5,0.5,0); scale
        // 0.38 -> (0.19,0.19,0); rotZ(180) -> (-0.19,-0.19,0); rotY(180) -> (0.19,-0.19,0)
        let p = m.transform_point3(Vec3::new(128.0, 128.0, 0.0));
        assert!(approx(p.x, 0.19));
        assert!(approx(p.y, -0.19));
        assert!(approx(p.z, 0.0));
    }

    #[test]
    fn two_handed_map_transform_matches_mc() {
        // Idle, no swing/equip: f3=0, f4=0, f5=0, f6=clamp(1-0/45+0.1)=1
        // translate(0, 0.04+0*1.2+1*-0.5, -0.72) * rotX(-85) * rotX(0) * scale(2)
        let m = two_handed_map_transform(0.0, 0.0, 0.0);
        let t = translation(m);
        assert!(approx(t.x, 0.0));
        assert!(approx(t.y, 0.04 - 0.5));
        assert!(approx(t.z, -0.72));
        // Scale(2) applied before rotX(-85): a point at (0,1,0) moves to
        // rotX(-85)*(0,2,0) = (0, 2*cos(-85), 2*sin(-85))... verify y/z via rotation.
        let c = (-85.0f32).to_radians().cos();
        let s = (-85.0f32).to_radians().sin();
        let p = m.transform_point3(Vec3::new(0.0, 1.0, 0.0));
        assert!(approx(p.x, 0.0));
        assert!(approx(p.y, 0.04 - 0.5 + 2.0 * c));
        assert!(approx(p.z, -0.72 + 2.0 * s));
    }

    #[test]
    fn one_handed_map_transform_matches_mc() {
        // Idle, no swing/equip: f2=1, f3=0, f4=0
        // trans(0.51, -0.08, -0.75) * trans(0.125, -0.125, 0)
        let m = one_handed_map_transform(0.0, 0.0, true);
        let t = translation(m);
        assert!(approx(t.x, 0.125 + 0.51));
        assert!(approx(t.y, -0.125 - 0.08));
        assert!(approx(t.z, -0.75));
        // Left hand mirrors x.
        let tl = translation(one_handed_map_transform(0.0, 0.0, false));
        assert!(approx(tl.x, -(0.125 + 0.51)));
        assert!(approx(tl.y, -0.125 - 0.08));
        assert!(approx(tl.z, -0.75));
    }

    #[test]
    fn map_hand_arm_transform_matches_mc() {
        // rotY(92) * rotX(45) * rotZ(f*-41) * translate(f*0.3, -1.1, 0.45), f=1
        let m = map_hand_arm_transform(true);
        let t = translation(m);
        let c = (-41.0f32).to_radians().cos();
        let s = (-41.0f32).to_radians().sin();
        let x = 0.3 * c - (-1.1) * s;
        let y = 0.3 * s + (-1.1) * c;
        let z = 0.45;
        let c45 = 45.0f32.to_radians().cos();
        let s45 = 45.0f32.to_radians().sin();
        let y1 = y * c45 - z * s45;
        let z1 = y * s45 + z * c45;
        let c92 = 92.0f32.to_radians().cos();
        let s92 = 92.0f32.to_radians().sin();
        let x2 = x * c92 + z1 * s92;
        let z2 = -x * s92 + z1 * c92;
        assert!(approx(t.x, x2));
        assert!(approx(t.y, y1));
        assert!(approx(t.z, z2));
        // Left arm: same rotY(92)/rotX(45), f=-1 flips the rotZ angle and the
        // x-translate (MC renderMapHand), NOT a mirror about the x=0 plane.
        let tl = translation(map_hand_arm_transform(false));
        let c2 = 41.0f32.to_radians().cos();
        let s2 = 41.0f32.to_radians().sin();
        let x = -0.3 * c2 - (-1.1) * s2;
        let y = -0.3 * s2 + (-1.1) * c2;
        let y1 = y * c45 - 0.45 * s45;
        let z1 = y * s45 + 0.45 * c45;
        let x2 = x * c92 + z1 * s92;
        let z2 = -x * s92 + z1 * c92;
        assert!(approx(tl.x, x2));
        assert!(approx(tl.y, y1));
        assert!(approx(tl.z, z2));
    }
}
