//! World border forcefield wall — MC `WorldBorderRenderer`.
//!
//! Four vertical quads at the border rectangle's edges, clipped to the
//! camera's view distance, textured with `textures/misc/forcefield.png`
//! (scrolling diagonally every 3000 ms) and tinted with the border status
//! color (green growing, red shrinking, blue stationary).

use metavox_asset::texture::ImageData;

use crate::mesh::Vertex;
use crate::screen_effect::ScreenEffectTexture;

/// GPU resources for rendering the world border wall.
pub struct BorderPipeline {
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    vertex_count: u32,
    texture: Option<ScreenEffectTexture>,
    pending_verts: Option<Vec<Vertex>>,
}

impl BorderPipeline {
    pub fn new(
        device: &wgpu::Device,
        config_format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
        tex_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("border"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/border.wgsl"
            ))),
        });

        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("border_layout"),
                bind_group_layouts: &[camera_bgl, tex_bgl],
                push_constant_ranges: &[],
            });

        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("border_pipeline"),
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
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("border_vtx"),
            size: 64 * std::mem::size_of::<Vertex>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            vertex_buffer,
            vertex_count: 0,
            texture: None,
            pending_verts: None,
        }
    }

    /// Load the forcefield texture (repeat-wrapped, linear-filtered like MC).
    pub fn set_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
        img: &ImageData,
    ) {
        self.texture = Some(ScreenEffectTexture::new(device, queue, bgl, img, true));
    }

    /// MC `WorldBorderRenderer.extract` + `rebuildWorldBorderBuffer`.
    ///
    /// `cam` is the camera position; `d0` the wall influence distance
    /// (MC `effectiveRenderDistance * 16`); `depth_far` the vertical extent
    /// above/below the camera (MC `GameRenderer.getDepthFar()`); `tint` the
    /// status color rgb (0–1); `alpha` the wall opacity; `scroll` a 0–1
    /// diagonal texture offset (MC `(millis % 3000) / 3000`).
    ///
    /// Returns false when the camera is outside the border's influence area
    /// or too far from it (MC `extract` sets alpha 0 there).
    pub fn set_state(
        &mut self,
        min_x: f64,
        max_x: f64,
        min_z: f64,
        max_z: f64,
        cam: [f64; 3],
        d0: f64,
        depth_far: f32,
        tint: [f32; 3],
        alpha: f32,
        scroll: f32,
    ) -> bool {
        self.vertex_count = 0;
        self.pending_verts = None;
        if alpha <= 0.0 {
            return false;
        }
        if cam[0] < min_x - d0 || cam[0] > max_x + d0 || cam[2] < min_z - d0 || cam[2] > max_z + d0 {
            return false;
        }
        let near_edge = cam[0] >= max_x - d0
            || cam[0] <= min_x + d0
            || cam[2] >= max_z - d0
            || cam[2] <= min_z + d0;
        if !near_edge {
            return false;
        }

        // Visible extents of the walls, clipped to the border rectangle and
        // the camera's view distance (MC rebuildWorldBorderBuffer).
        let d7 = ((cam[2] - d0).floor()).max(min_z);
        let d8 = ((cam[2] + d0).ceil()).min(max_z);
        let d9 = ((cam[0] - d0).floor()).max(min_x);
        let d10 = ((cam[0] + d0).ceil()).min(max_x);
        if d7 >= d8 || d9 >= d10 {
            return false;
        }
        let f3 = ((d7.floor() as i64) & 1) as f32 * 0.5;
        let f4 = (d8 - d7) as f32 / 2.0;
        let f5 = ((d9.floor() as i64) & 1) as f32 * 0.5;
        let f6 = (d10 - d9) as f32 / 2.0;
        let y_bot = cam[1] - depth_far as f64;
        let y_top = cam[1] + depth_far as f64;
        let v_bot = -((cam[1] * 0.5).fract() as f32);
        let v_top = v_bot + depth_far;

        let color = u32::from_le_bytes([
            (tint[0].clamp(0.0, 1.0) * 255.0) as u8,
            (tint[1].clamp(0.0, 1.0) * 255.0) as u8,
            (tint[2].clamp(0.0, 1.0) * 255.0) as u8,
            (alpha.clamp(0.0, 1.0) * 255.0) as u8,
        ]);
        let lightmap = crate::lightmap::FULL_BRIGHT;

        // Four faces, each spanning the perpendicular axis' visible extent:
        // +Z at max_z, -X at min_x, -Z at min_z, +X at max_x (MC vertex
        // order, two triangles per quad).
        let mut verts: Vec<Vertex> = Vec::with_capacity(24);
        let quad = |verts: &mut Vec<Vertex>,
                        p0: [f32; 3],
                        p1: [f32; 3],
                        p2: [f32; 3],
                        p3: [f32; 3],
                        uvs: [[f32; 2]; 4]| {
            let v = [
                Vertex { position: p0, texcoord: uvs[0], color, normal: 0, lightmap },
                Vertex { position: p1, texcoord: uvs[1], color, normal: 0, lightmap },
                Vertex { position: p2, texcoord: uvs[2], color, normal: 0, lightmap },
                Vertex { position: p3, texcoord: uvs[3], color, normal: 0, lightmap },
            ];
            for i in [0usize, 1, 2, 0, 2, 3] {
                verts.push(v[i]);
            }
        };

        let (min_xf, max_xf) = (d9 as f32, d10 as f32);
        let (min_zf, max_zf) = (d7 as f32, d8 as f32);
        let (y0, y1) = (y_bot as f32, y_top as f32);

        // +Z face (world z = max_z): x from d9..d10, u = f5..f5+f6.
        quad(
            &mut verts,
            [min_xf, y0, max_z as f32],
            [max_xf, y0, max_z as f32],
            [max_xf, y1, max_z as f32],
            [min_xf, y1, max_z as f32],
            [[f5, v_top], [f5 + f6, v_top], [f5 + f6, v_bot], [f5, v_bot]],
        );
        // -X face (world x = min_x): z from d7..d8, u = f3..f3+f4.
        quad(
            &mut verts,
            [min_x as f32, y0, min_zf],
            [min_x as f32, y0, max_zf],
            [min_x as f32, y1, max_zf],
            [min_x as f32, y1, min_zf],
            [[f3, v_top], [f3 + f4, v_top], [f3 + f4, v_bot], [f3, v_bot]],
        );
        // -Z face (world z = min_z): x from d9..d10.
        quad(
            &mut verts,
            [max_xf, y0, min_z as f32],
            [min_xf, y0, min_z as f32],
            [min_xf, y1, min_z as f32],
            [max_xf, y1, min_z as f32],
            [[f5, v_top], [f5 + f6, v_top], [f5 + f6, v_bot], [f5, v_bot]],
        );
        // +X face (world x = max_x): z from d7..d8.
        quad(
            &mut verts,
            [max_x as f32, y0, max_zf],
            [max_x as f32, y0, min_zf],
            [max_x as f32, y1, min_zf],
            [max_x as f32, y1, max_zf],
            [[f3, v_top], [f3 + f4, v_top], [f3 + f4, v_bot], [f3, v_bot]],
        );

        // Diagonal scroll (MC texture matrix translation (f4, f4, 0)).
        for v in verts.iter_mut() {
            v.texcoord[0] += scroll;
            v.texcoord[1] += scroll;
        }

        self.vertex_count = verts.len() as u32;
        self.pending_verts = Some(verts);
        true
    }

    /// Upload pending wall vertices to the GPU.
    pub fn upload(&mut self, queue: &wgpu::Queue) {
        if let Some(verts) = self.pending_verts.take() {
            queue.write_buffer(&self.vertex_buffer, 0, bytemuck::cast_slice(&verts));
        }
    }

    /// Draw the world border wall (skipped when invisible or no texture).
    pub fn draw<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        camera_bg: &'a wgpu::BindGroup,
    ) {
        if self.vertex_count == 0 {
            return;
        }
        let Some(tex) = self.texture.as_ref() else {
            return;
        };
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        render_pass.set_bind_group(1, &tex.bind_group, &[]);
        render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        render_pass.draw(0..self.vertex_count, 0..1);
    }
}
