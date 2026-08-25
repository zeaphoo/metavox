//! Entity shadow rendering — flat circle quads projected onto the ground.
//!
//! Mirrors MC's `ShadowFeatureRenderer`: a radial-gradient circle projected
//! below each entity, with alpha fading by height above ground and distance
//! from camera.

use crate::mesh::Vertex;

const SHADOW_SEGMENTS: usize = 16;

pub struct ShadowPipeline {
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: Option<wgpu::Buffer>,
    index_buffer: Option<wgpu::Buffer>,
    vertex_capacity: usize,
    index_capacity: usize,
    index_count: u32,
}

impl ShadowPipeline {
    pub fn new(
        device: &wgpu::Device,
        config_format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/shadow.wgsl"
            ))),
        });

        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow_layout"),
                bind_group_layouts: &[camera_bgl],
                push_constant_ranges: &[],
            });

        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("shadow_pipeline"),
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
            pipeline,
            vertex_buffer: None,
            index_buffer: None,
            vertex_capacity: 0,
            index_capacity: 0,
            index_count: 0,
        }
    }

    /// Build shadow quads for all entities from render snapshots.
    /// `ground_fn` returns the ground Y for a given (x, z) world position.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        snaps: &[crate::snapshot::EntitySnapshot],
        alpha: f64,
        camera_pos: [f32; 3],
        ground_fn: &dyn Fn(f64, f64) -> f64,
    ) {
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();

        for snap in snaps {
            // Skip player entity shadow (camera is at player).
            if snap.is_player {
                continue;
            }

            let pos = snap.lerped_pos(alpha);
            let ground_y = ground_fn(pos[0], pos[2]);
            let height_diff = (pos[1] - ground_y) as f32;

            // Alpha fades with height (MC: strength = 1 - dist/4).
            let height_alpha = ((1.0 - height_diff / 4.0).max(0.0) * 0.4).min(1.0);
            if height_alpha < 0.01 {
                continue;
            }

            // Distance fade (MC: 1 - distSq/256).
            let dx = pos[0] as f32 - camera_pos[0];
            let dy = pos[1] as f32 - camera_pos[1];
            let dz = pos[2] as f32 - camera_pos[2];
            let dist_sq = dx * dx + dy * dy + dz * dz;
            let dist_alpha = (1.0 - dist_sq / 256.0).max(0.0);
            let final_alpha = height_alpha * dist_alpha;
            if final_alpha < 0.01 {
                continue;
            }

            let radius = 0.4_f32; // entity half-width
            let y = ground_y as f32 + 0.01; // slight offset to avoid z-fighting
            let cx = pos[0] as f32;
            let cz = pos[2] as f32;

            // Pack color: black with computed alpha.
            let a_byte = (final_alpha * 255.0) as u8;
            let color = u32::from_le_bytes([0, 0, 0, a_byte]);

            // Circle fan: center + SHADOW_SEGMENTS perimeter vertices.
            let base = vertices.len() as u32;
            vertices.push(Vertex {
                position: [cx, y, cz],
                texcoord: [0.0; 2],
                color,
                normal: 0,
                lightmap: 0,
            });
            for i in 0..=SHADOW_SEGMENTS {
                let angle = (i as f32 / SHADOW_SEGMENTS as f32) * std::f32::consts::TAU;
                vertices.push(Vertex {
                    position: [cx + angle.cos() * radius, y, cz + angle.sin() * radius],
                    texcoord: [0.0; 2],
                    color,
                    normal: 0,
                    lightmap: 0,
                });
            }
            // Triangle fan indices.
            for i in 0..SHADOW_SEGMENTS as u32 {
                indices.extend_from_slice(&[base, base + 1 + i, base + 2 + i]);
            }
        }

        if indices.is_empty() {
            self.index_count = 0;
            return;
        }

        if vertices.len() > self.vertex_capacity {
            self.vertex_capacity = vertices.len().next_power_of_two();
            self.vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shadow_vtx"),
                size: (self.vertex_capacity * std::mem::size_of::<Vertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if indices.len() > self.index_capacity {
            self.index_capacity = indices.len().next_power_of_two();
            self.index_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shadow_idx"),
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
