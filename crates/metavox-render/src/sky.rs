//! Sky background pipelines.
//!
//! - `SkyPipeline`: fullscreen triangle with the sky/fog color.
//! - `CelestialRenderer`: ports MC 1.21.11 `SkyRenderer` — sun, moon (8
//!   phases), 1500 seeded stars, sunrise/sunset fan, and the dark void disc.

/// MC `SkyRenderer.SUN_SIZE` / `MOON_SIZE` / heights / disc radius.
pub const SUN_SIZE: f32 = 30.0;
pub const MOON_SIZE: f32 = 20.0;
const CELESTIAL_HEIGHT: f32 = 100.0;
const SKY_DISC_RADIUS: f32 = 512.0;
const STAR_COUNT: u32 = 1500;
const SUNRISE_STEPS: u32 = 16;

/// Per-frame inputs for the celestial pass (MC `SkyRenderState`).
#[derive(Clone, Copy, Debug)]
pub struct CelestialState {
    /// Sun angle in radians (MC `SUN_ANGLE` track).
    pub sun_angle: f64,
    /// 0..1 from the `STAR_BRIGHTNESS` track.
    pub star_brightness: f64,
    /// Moon phase index 0..8 (MC `MoonPhase`, FULL_MOON first).
    pub moon_phase: u32,
    /// MC `rainBrightness` = 1 - rain level (dims sun/moon).
    pub rain_brightness: f32,
    /// `SUNRISE_SUNSET_COLOR` track sample (RGBA 0..1).
    pub sunrise_color: [f32; 4],
    /// Camera eye height — dark disc renders when below `horizon_height`.
    pub eye_y: f32,
    /// MC `getHorizonHeight` (0.0 in 1.21+).
    pub horizon_height: f32,
}

pub struct SkyPipeline {
    pipeline: wgpu::RenderPipeline,
}

impl SkyPipeline {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky_shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/sky.wgsl"
            ))),
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky_layout"),
            bind_group_layouts: &[camera_bgl],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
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

        Self { pipeline }
    }

    pub fn draw<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>, camera_bg: &'a wgpu::BindGroup) {
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        render_pass.draw(0..3, 0..1);
    }
}

// ---------------------------------------------------------------------------
// Celestial objects (sun / moon / stars / sunrise fan / dark disc)
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkyVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

impl SkyVertex {
    pub const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<SkyVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![
            0 => Float32x3,
            1 => Float32x2,
            2 => Float32x4,
        ],
    };

    pub fn colored(pos: [f32; 3], color: [f32; 4]) -> Self {
        Self { pos, uv: [0.0; 2], color }
    }
}

/// GPU-side per-draw transform (uniform buffer).
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct SkyTransform {
    model: [[f32; 4]; 4],
    tint: [f32; 4],
    /// x = 1.0 → textured, 0.0 → vertex color only.
    flags: [f32; 4],
    pad0: [f32; 4],
    pad1: [f32; 4],
}

pub struct CelestialRenderer {
    pipeline: wgpu::RenderPipeline,
    transform_bgl: wgpu::BindGroupLayout,
    transform_bg: wgpu::BindGroup,
    transform_buf: wgpu::Buffer,

    stars_buf: wgpu::Buffer,
    star_count: u32,
    sunrise_buf: wgpu::Buffer,
    dark_disc_buf: wgpu::Buffer,
    sun_buf: Option<wgpu::Buffer>,
    moon_buf: Option<wgpu::Buffer>,
}

impl CelestialRenderer {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
        atlas_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky_objects_shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/sky_objects.wgsl"
            ))),
        });

        let transform_bgl =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("sky_transform_bgl"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let transform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sky_transform_uniform"),
            size: std::mem::size_of::<SkyTransform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let transform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky_transform_bg"),
            layout: &transform_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: transform_buf.as_entire_binding(),
            }],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky_objects_layout"),
            bind_group_layouts: &[camera_bgl, &transform_bgl, atlas_bgl],
            push_constant_ranges: &[],
        });

        // MC sky objects are drawn with alpha blending on top of the sky
        // disc, no depth write (they sit behind everything).
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky_objects_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[SkyVertex::LAYOUT],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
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

        let (star_verts, star_count) = build_stars();
        let stars_buf = upload(device, &star_verts, "stars_buffer");
        let sunrise_verts = build_sunrise_fan();
        let sunrise_buf = upload(device, &sunrise_verts, "sunrise_fan_buffer");
        let disc_verts = build_sky_disc(-16.0);
        let dark_disc_buf = upload(device, &disc_verts, "dark_disc_buffer");

        Self {
            pipeline,
            transform_bgl,
            transform_bg,
            transform_buf,
            stars_buf,
            star_count,
            sunrise_buf,
            dark_disc_buf,
            sun_buf: None,
            moon_buf: None,
        }
    }

    /// Build the sun quad and 8 moon phase quads once atlas UVs are known.
    /// `moon_region` is the atlas region of `moon_phases.png` (64×32, 4×2 grid).
    pub fn set_celestial_uvs(
        &mut self,
        device: &wgpu::Device,
        sun_uv: [f32; 4],
        moon_region: [f32; 4],
    ) {
        let sun_verts = build_sun_quad(sun_uv);
        self.sun_buf = Some(upload(device, &sun_verts, "sun_quad_buffer"));
        let moon_verts = build_moon_phases(moon_region);
        self.moon_buf = Some(upload(device, &moon_verts, "moon_phases_buffer"));
    }

    /// MC `LevelRenderer.addSkyPass` ordering: sky disc (clear color here),
    /// sunrise fan, sun, moon, stars, dark disc.
    pub fn draw<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        queue: &wgpu::Queue,
        camera_bg: &'a wgpu::BindGroup,
        atlas_bg: &'a wgpu::BindGroup,
        state: &CelestialState,
    ) {
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        render_pass.set_bind_group(2, atlas_bg, &[]);

        use glam::Mat4;
        let deg90 = std::f32::consts::FRAC_PI_2;

        // ── Sunrise/sunset fan (MC renderSunriseAndSunset) ──
        let alpha = state.sunrise_color[3];
        if alpha > 0.001 {
            let flip = if (state.sun_angle as f32).sin() < 0.0 { 180.0f32 } else { 0.0 };
            let model = Mat4::from_rotation_x(deg90)
                * Mat4::from_rotation_z((flip + 90.0).to_radians())
                * Mat4::from_scale(glam::Vec3::new(1.0, 1.0, alpha));
            self.set_transform(queue, model, state.sunrise_color, 0.0);
            render_pass.set_bind_group(1, &self.transform_bg, &[]);
            render_pass.set_vertex_buffer(0, self.sunrise_buf.slice(..));
            render_pass.draw(0..(SUNRISE_STEPS * 3), 0..1);
        }

        let base = Mat4::from_rotation_y((-90.0f32).to_radians());
        let rb = state.rain_brightness;

        // ── Sun (MC renderSun) ──
        if let Some(sun) = &self.sun_buf {
            let model = base
                * Mat4::from_rotation_x(state.sun_angle as f32)
                * Mat4::from_translation(glam::Vec3::new(0.0, CELESTIAL_HEIGHT, 0.0))
                * Mat4::from_scale(glam::Vec3::new(SUN_SIZE, 1.0, SUN_SIZE));
            self.set_transform(queue, model, [1.0, 1.0, 1.0, rb], 1.0);
            render_pass.set_bind_group(1, &self.transform_bg, &[]);
            render_pass.set_vertex_buffer(0, sun.slice(..));
            render_pass.draw(0..6, 0..1);
        }

        // ── Moon (MC renderMoon) — angle = sun angle + π ──
        if let Some(moon) = &self.moon_buf {
            let moon_angle = state.sun_angle as f32 + std::f32::consts::PI;
            let model = base
                * Mat4::from_rotation_x(moon_angle)
                * Mat4::from_translation(glam::Vec3::new(0.0, CELESTIAL_HEIGHT, 0.0))
                * Mat4::from_scale(glam::Vec3::new(MOON_SIZE, 1.0, MOON_SIZE));
            self.set_transform(queue, model, [1.0, 1.0, 1.0, rb], 1.0);
            render_pass.set_bind_group(1, &self.transform_bg, &[]);
            render_pass.set_vertex_buffer(0, moon.slice(..));
            let phase = (state.moon_phase % 8) as u32;
            render_pass.draw((phase * 6)..(phase * 6 + 6), 0..1);
        }

        // ── Stars (MC renderStars) ──
        let b = state.star_brightness as f32;
        if b > 0.0 {
            let model = base * Mat4::from_rotation_x(state.sun_angle as f32);
            self.set_transform(queue, model, [b, b, b, b], 0.0);
            render_pass.set_bind_group(1, &self.transform_bg, &[]);
            render_pass.set_vertex_buffer(0, self.stars_buf.slice(..));
            render_pass.draw(0..self.star_count, 0..1);
        }

        // ── Dark void disc (MC renderDarkDisc) ──
        if state.eye_y - state.horizon_height < 0.0 {
            let model = Mat4::from_translation(glam::Vec3::new(0.0, 12.0, 0.0));
            self.set_transform(queue, model, [0.0, 0.0, 0.0, 1.0], 0.0);
            render_pass.set_bind_group(1, &self.transform_bg, &[]);
            render_pass.set_vertex_buffer(0, self.dark_disc_buf.slice(..));
            render_pass.draw(0..24, 0..1);
        }
    }

    fn set_transform(&self, queue: &wgpu::Queue, model: glam::Mat4, tint: [f32; 4], textured: f32) {
        let t = SkyTransform {
            model: model.to_cols_array_2d(),
            tint,
            flags: [textured, 0.0, 0.0, 0.0],
            pad0: [0.0; 4],
            pad1: [0.0; 4],
        };
        queue.write_buffer(&self.transform_buf, 0, bytemuck::bytes_of(&t));
    }
}

fn upload(device: &wgpu::Device, verts: &[SkyVertex], label: &str) -> wgpu::Buffer {
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: (verts.len() * std::mem::size_of::<SkyVertex>()) as u64,
        usage: wgpu::BufferUsages::VERTEX,
        mapped_at_creation: true,
    });
    buf.slice(..)
        .get_mapped_range_mut()
        .copy_from_slice(bytemuck::cast_slice(verts));
    buf.unmap();
    buf
}

/// MC `SkyRenderer.buildStars` — 1500 stars with `RandomSource.create(10842L)`.
/// Rejected stars still consume RNG draws, so the stream matches exactly.
fn build_stars() -> (Vec<SkyVertex>, u32) {
    use metavox_entity::JavaRandomLcg;
    let mut rng = JavaRandomLcg::new(10842);
    let mut verts = Vec::with_capacity(STAR_COUNT as usize * 6);

    for _ in 0..STAR_COUNT {
        let f1 = rng.next_float() * 2.0 - 1.0;
        let f2 = rng.next_float() * 2.0 - 1.0;
        let f3 = rng.next_float() * 2.0 - 1.0;
        let f4 = 0.15 + rng.next_float() * 0.1;
        let len_sq = f1 * f1 + f2 * f2 + f3 * f3;
        if len_sq <= 0.01 || len_sq >= 1.0 {
            continue;
        }
        let inv = 100.0 / len_sq.sqrt();
        let center = glam::Vec3::new(f1 * inv, f2 * inv, f3 * inv);
        let roll = rng.next_double() * std::f64::consts::TAU;

        // MC: `new Matrix3f().rotateTowards(dir.negate(), +Y).rotateZ(-roll)`
        // then `corner.mul(m).add(center)` (row-vector = transpose in glam).
        let m = rotate_towards(-center, glam::Vec3::Y) * glam::Mat3::from_rotation_z(-(roll as f32));
        let mt = m.transpose();
        let corners = [
            glam::Vec3::new(f4, -f4, 0.0),
            glam::Vec3::new(f4, f4, 0.0),
            glam::Vec3::new(-f4, f4, 0.0),
            glam::Vec3::new(-f4, -f4, 0.0),
        ];
        // Quad → two triangles (MC sequential quad indices 0,1,2 / 0,2,3).
        let p: Vec<glam::Vec3> = corners.iter().map(|c| mt * *c + center).collect();
        for i in [0usize, 1, 2, 0, 2, 3] {
            verts.push(SkyVertex::colored(p[i].into(), [1.0, 1.0, 1.0, 1.0]));
        }
    }
    let count = verts.len() as u32;
    (verts, count)
}

/// JOML `Matrix3f.rotateTowards(from, to)` — rotation mapping `from` onto `to`.
fn rotate_towards(from: glam::Vec3, to: glam::Vec3) -> glam::Mat3 {
    let f = from.normalize();
    let t = to.normalize();
    let dot = f.dot(t).clamp(-1.0, 1.0);
    if dot > 1.0 - 1e-6 {
        return glam::Mat3::IDENTITY;
    }
    if dot < -(1.0 - 1e-6) {
        // 180° around an arbitrary perpendicular axis.
        let axis = if f.x.abs() < 0.9 {
            f.cross(glam::Vec3::X)
        } else {
            f.cross(glam::Vec3::Y)
        };
        return glam::Mat3::from_axis_angle(axis.normalize(), std::f32::consts::PI);
    }
    let axis = f.cross(t).normalize();
    glam::Mat3::from_axis_angle(axis, dot.acos())
}

/// MC `SkyRenderer.buildSunriseFan` — center + 16 rim vertices, fan of 16
/// triangles. Center white alpha 1, rim white alpha 0; tint supplies color.
fn build_sunrise_fan() -> Vec<SkyVertex> {
    let center = [0.0f32, CELESTIAL_HEIGHT, 0.0];
    let mut rim = Vec::with_capacity((SUNRISE_STEPS + 1) as usize);
    for l in 0..=SUNRISE_STEPS {
        let f = l as f32 * std::f32::consts::TAU / SUNRISE_STEPS as f32;
        let s = f.sin();
        let c = f.cos();
        rim.push([s * 120.0, c * 120.0, -c * 40.0]);
    }
    let mut verts = Vec::with_capacity(SUNRISE_STEPS as usize * 3);
    for i in 0..SUNRISE_STEPS as usize {
        verts.push(SkyVertex::colored(center, [1.0, 1.0, 1.0, 1.0]));
        verts.push(SkyVertex::colored(rim[i], [1.0, 1.0, 1.0, 0.0]));
        verts.push(SkyVertex::colored(rim[i + 1], [1.0, 1.0, 1.0, 0.0]));
    }
    verts
}

/// MC `SkyRenderer.buildSkyDisc` triangle fan (center + 8 rim vertices at
/// 45° steps) converted to a triangle list. Used only for the dark disc.
fn build_sky_disc(y: f32) -> Vec<SkyVertex> {
    let sign = if y >= 0.0 { 1.0 } else { -1.0 };
    let r = sign * SKY_DISC_RADIUS;
    let center = [0.0f32, y, 0.0];
    let mut rim = Vec::with_capacity(9);
    let mut deg = -180.0f32;
    while deg <= 180.0 {
        let rad = deg.to_radians();
        rim.push([r * rad.cos(), y, SKY_DISC_RADIUS * rad.sin()]);
        deg += 45.0;
    }
    let mut verts = Vec::with_capacity(8 * 3);
    for i in 0..8 {
        verts.push(SkyVertex::colored(center, [1.0, 1.0, 1.0, 1.0]));
        verts.push(SkyVertex::colored(rim[i], [1.0, 1.0, 1.0, 1.0]));
        verts.push(SkyVertex::colored(rim[i + 1], [1.0, 1.0, 1.0, 1.0]));
    }
    verts
}

/// MC `buildSunQuad` — unit quad in the XZ plane, atlas UVs.
fn build_sun_quad(uv: [f32; 4]) -> Vec<SkyVertex> {
    let [u0, v0, u1, v1] = uv;
    quad_verts([
        ([-1.0, 0.0, -1.0], [u0, v0]),
        ([1.0, 0.0, -1.0], [u1, v0]),
        ([1.0, 0.0, 1.0], [u1, v1]),
        ([-1.0, 0.0, 1.0], [u0, v1]),
    ])
}

/// MC `buildMoonPhases` — 8 phase quads; UVs mirrored (u1v1, u0v1, u0v0, u1v0).
/// `region` covers moon_phases.png (4 cols × 2 rows).
fn build_moon_phases(region: [f32; 4]) -> Vec<SkyVertex> {
    let [ru0, rv0, ru1, rv1] = region;
    let cw = (ru1 - ru0) / 4.0;
    let ch = (rv1 - rv0) / 2.0;
    let mut verts = Vec::with_capacity(8 * 6);
    for p in 0..8u32 {
        let col = (p % 4) as f32;
        let row = (p / 4) as f32;
        let u0 = ru0 + col * cw;
        let u1 = u0 + cw;
        let v0 = rv0 + row * ch;
        let v1 = v0 + ch;
        verts.extend(quad_verts([
            ([-1.0, 0.0, -1.0], [u1, v1]),
            ([1.0, 0.0, -1.0], [u0, v1]),
            ([1.0, 0.0, 1.0], [u0, v0]),
            ([-1.0, 0.0, 1.0], [u1, v0]),
        ]));
    }
    verts
}

fn quad_verts(corners: [([f32; 3], [f32; 2]); 4]) -> Vec<SkyVertex> {
    let order = [0usize, 1, 2, 0, 2, 3];
    order
        .iter()
        .map(|&i| SkyVertex {
            pos: corners[i].0,
            uv: corners[i].1,
            color: [1.0, 1.0, 1.0, 1.0],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_count_within_bounds() {
        let (verts, count) = build_stars();
        // MC accepts a candidate when 0.01 < len² < 1 — ~52% of the unit
        // cube's volume — so most of the 1500 draws are rejected.
        assert!(count >= 400 * 6 && count <= 1500 * 6);
        assert_eq!(verts.len(), count as usize);
        // All stars sit on the radius-100 sphere (±0.3 for quad extent).
        for v in &verts {
            let r = (v.pos[0] * v.pos[0] + v.pos[1] * v.pos[1] + v.pos[2] * v.pos[2]).sqrt();
            assert!((99.5..=100.5).contains(&r), "star off sphere: {r}");
        }
    }

    #[test]
    fn moon_phases_vertex_layout() {
        let verts = build_moon_phases([0.0, 0.0, 1.0, 1.0]);
        assert_eq!(verts.len(), 8 * 6);
        // Phase 0 first corner uses mirrored UV (u1, v1) of the first cell.
        assert!((verts[0].uv[0] - 0.25).abs() < 1e-6);
        assert!((verts[0].uv[1] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn dark_disc_below_camera() {
        let verts = build_sky_disc(-16.0);
        assert_eq!(verts.len(), 24);
        assert!(verts.iter().all(|v| v.pos[1] == -16.0));
    }
}
