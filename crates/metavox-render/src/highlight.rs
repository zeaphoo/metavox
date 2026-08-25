//! Block highlight — wireframe outline for the targeted block.
//!
//! Maps to Minecraft's block selection outline rendering.

use crate::mesh::Vertex;

/// GPU resources for rendering the block selection highlight.
pub struct HighlightPipeline {
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    vertex_count: u32,
    dirty: bool,
    pending_verts: Option<Vec<Vertex>>,
}

impl HighlightPipeline {
    pub fn new(
        device: &wgpu::Device,
        config_format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("highlight"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/highlight.wgsl"
            ))),
        });

        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("highlight_layout"),
                bind_group_layouts: &[camera_bgl],
                push_constant_ranges: &[],
            });

        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("highlight_pipeline"),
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
                    topology: wgpu::PrimitiveTopology::LineList,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: -1,
                        slope_scale: -1.0,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        // Empty placeholder buffer
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("highlight_vtx"),
            size: 24 * std::mem::size_of::<Vertex>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            vertex_buffer,
            vertex_count: 0,
            dirty: false,
            pending_verts: None,
        }
    }

    /// Set the highlighted block position. Pass `None` to hide the highlight.
    pub fn set_target(&mut self, block_pos: Option<[i32; 3]>) {
        self.dirty = block_pos.is_some();
        // Position is baked into vertices lazily in upload()
        if let Some(pos) = block_pos {
            self.build_wireframe(pos);
        } else {
            self.vertex_count = 0;
        }
    }

    /// Build wireframe vertices for a block at the given position.
    /// The cube is slightly expanded to avoid z-fighting with block faces.
    fn build_wireframe(&mut self, pos: [i32; 3]) {
        let s = 0.002f32; // slight expansion
        let x0 = pos[0] as f32 - s;
        let y0 = pos[1] as f32 - s;
        let z0 = pos[2] as f32 - s;
        let x1 = pos[0] as f32 + 1.0 + s;
        let y1 = pos[1] as f32 + 1.0 + s;
        let z1 = pos[2] as f32 + 1.0 + s;

        let black = u32::from_le_bytes([0, 0, 0, 255]);
        let zero_uv = [0.0f32, 0.0f32];

        // 12 edges, each with 2 vertices = 24 vertices
        let edges: [[[f32; 3]; 2]; 12] = [
            // Bottom face
            [[x0, y0, z0], [x1, y0, z0]],
            [[x1, y0, z0], [x1, y0, z1]],
            [[x1, y0, z1], [x0, y0, z1]],
            [[x0, y0, z1], [x0, y0, z0]],
            // Top face
            [[x0, y1, z0], [x1, y1, z0]],
            [[x1, y1, z0], [x1, y1, z1]],
            [[x1, y1, z1], [x0, y1, z1]],
            [[x0, y1, z1], [x0, y1, z0]],
            // Vertical edges
            [[x0, y0, z0], [x0, y1, z0]],
            [[x1, y0, z0], [x1, y1, z0]],
            [[x1, y0, z1], [x1, y1, z1]],
            [[x0, y0, z1], [x0, y1, z1]],
        ];

        let mut verts = Vec::with_capacity(24);
        for [a, b] in edges {
            verts.push(Vertex { position: a, texcoord: zero_uv, color: black, normal: 0, lightmap: crate::lightmap::FULL_BRIGHT });
            verts.push(Vertex { position: b, texcoord: zero_uv, color: black, normal: 0, lightmap: crate::lightmap::FULL_BRIGHT });
        }

        self.vertex_count = verts.len() as u32;
        // We can't store the Vec directly (no self-referential), so mark dirty
        // and upload in a separate step. For now, we'll upload immediately
        // in the upload method below.
        self.pending_verts = Some(verts);
    }

    /// Upload pending wireframe vertices to the GPU.
    pub fn upload(&mut self, queue: &wgpu::Queue) {
        if let Some(verts) = self.pending_verts.take() {
            if verts.len() as u64 * std::mem::size_of::<Vertex>() as u64 > self.vertex_buffer.size() {
                // Re-allocate if needed (shouldn't happen since 24 verts is fixed)
                return;
            }
            queue.write_buffer(&self.vertex_buffer, 0, bytemuck::cast_slice(&verts));
        }
    }

    /// Draw the highlight wireframe.
    pub fn draw<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>, camera_bg: &'a wgpu::BindGroup) {
        if self.vertex_count == 0 {
            return;
        }
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        render_pass.draw(0..self.vertex_count, 0..1);
    }
}
