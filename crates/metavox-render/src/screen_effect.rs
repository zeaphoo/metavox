//! Screen-space effect overlays — MC `ScreenEffectRenderer` + `Gui` overlays.
//!
//! Covers the textured fullscreen effects MC draws after the hand pass:
//! - view-blocking block texture (`renderTex`, gray 0.1 tint)
//! - underwater overlay (`renderWater`, 4x tiled, yaw/pitch offset)
//! - fire overlay (`renderFire`, two ±10°-rotated quads at ±0.24 x)
//! - nausea tint (`renderConfusionOverlay`), vignette, pumpkin blur.

use metavox_asset::texture::ImageData;

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct EffectVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

/// One screen-space quad in NDC (y up), matching MC pose-stack vertices.
#[derive(Debug, Clone, Copy)]
pub struct ScreenQuad {
    /// Corners in MC vertex order: (-1,-1), (1,-1), (1,1), (-1,1).
    pub corners: [[f32; 2]; 4],
    pub uvs: [[f32; 2]; 4],
    pub color: [f32; 4],
}

impl ScreenQuad {
    /// Fullscreen quad. MC blits with U horizontally flipped relative to
    /// the corner order (see `renderTex` / `renderWater`).
    pub fn fullscreen(uv: [f32; 4], color: [f32; 4]) -> Self {
        let [u0, v0, u1, v1] = uv;
        Self {
            corners: [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]],
            uvs: [[u1, v1], [u0, v1], [u0, v0], [u1, v0]],
            color,
        }
    }

    /// Fullscreen quad with raw per-corner UVs (MC `renderWater` 4x tiling).
    pub fn fullscreen_raw(uvs: [[f32; 2]; 4], color: [f32; 4]) -> Self {
        Self {
            corners: [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]],
            uvs,
            color,
        }
    }

    /// GUI-style blit (MC `GuiGraphics.blit`): no U flip, NDC y-up maps the
    /// texture's bottom row (v1) to the screen bottom.
    pub fn blit(uv: [f32; 4], color: [f32; 4]) -> Self {
        let [u0, v0, u1, v1] = uv;
        Self {
            corners: [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]],
            uvs: [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
            color,
        }
    }
}

/// MC `renderWater` — underwater.png tiled 4x, offset by `-yaw/64`,
/// `pitch/64`, tinted by the local brightness.
pub fn water_quad(yaw_deg: f32, pitch_deg: f32, brightness: f32) -> ScreenQuad {
    let off_u = -yaw_deg / 64.0;
    let off_v = pitch_deg / 64.0;
    ScreenQuad::fullscreen_raw(
        [
            [4.0 + off_u, 4.0 + off_v],
            [0.0 + off_u, 4.0 + off_v],
            [0.0 + off_u, 0.0 + off_v],
            [4.0 + off_u, 0.0 + off_v],
        ],
        [brightness, brightness, brightness, 0.1],
    )
}

/// MC `renderFire` — two quads translated `-(i*2-1)*0.24, -0.3`, rotated
/// `(i*2-1)*10°` around Y, alpha 0.9.
pub fn fire_quads(uv: [f32; 4]) -> [ScreenQuad; 2] {
    let [u0, v0, u1, v1] = uv;
    let mut out = [
        ScreenQuad {
            corners: [[0.0; 2]; 4],
            uvs: [[u1, v1], [u0, v1], [u0, v0], [u1, v0]],
            color: [1.0, 1.0, 1.0, 0.9],
        },
        ScreenQuad {
            corners: [[0.0; 2]; 4],
            uvs: [[u1, v1], [u0, v1], [u0, v0], [u1, v0]],
            color: [1.0, 1.0, 1.0, 0.9],
        },
    ];
    for i in 0..2usize {
        let sign = (i as f32) * 2.0 - 1.0; // -1 then +1
        let tx = -sign * 0.24;
        let ty = -0.3;
        let theta = sign * 10.0_f32.to_radians();
        let (s, c) = theta.sin_cos();
        let corners = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]];
        for (j, [cx, cy]) in corners.iter().enumerate() {
            let z = -0.5_f32;
            // rotateY then translate (MC poseStack order)
            let x = cx * c + z * s + tx;
            let y = cy + ty;
            out[i].corners[j] = [x, y];
        }
    }
    out
}

/// A GPU texture owned by the screen-effect pipeline (misc overlays).
pub struct ScreenEffectTexture {
    pub bind_group: wgpu::BindGroup,
    _texture: wgpu::Texture,
    _view: wgpu::TextureView,
    _sampler: wgpu::Sampler,
}

/// Blend modes matching the MC render pipelines for each overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    /// Standard alpha blending (BLOCK_SCREEN_EFFECT / FIRE_SCREEN_EFFECT / GUI).
    Alpha,
    /// Additive — MC GUI_NAUSEA_OVERLAY pipeline.
    Additive,
    /// dst * (1 - src) — MC VIGNETTE pipeline
    /// (BlendFunction(ZERO, ONE_MINUS_SRC_COLOR)).
    MultiplyInverse,
}

pub struct ScreenEffectPipeline {
    pipeline: wgpu::RenderPipeline,
    pipeline_additive: wgpu::RenderPipeline,
    pipeline_multiply_inv: wgpu::RenderPipeline,
    vertex_buffer: Option<wgpu::Buffer>,
    vertex_capacity: usize,
    vertex_count: u32,
}

impl ScreenEffectPipeline {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        tex_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("screen_effect.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/screen_effect.wgsl").into()),
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("screen_effect_pl"),
            bind_group_layouts: &[tex_bgl],
            push_constant_ranges: &[],
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<EffectVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 8,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 16,
                    shader_location: 2,
                },
            ],
        };

        let make = |blend: wgpu::BlendState, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_main",
                    buffers: &[vertex_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: "fs_main",
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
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
                    depth_compare: wgpu::CompareFunction::Always,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };

        let pipeline = make(wgpu::BlendState::ALPHA_BLENDING, "screen_effect_pipeline");
        let pipeline_additive = make(
            wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
            },
            "screen_effect_additive_pipeline",
        );
        let pipeline_multiply_inv = make(
            wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Zero,
                    dst_factor: wgpu::BlendFactor::OneMinusSrc,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Zero,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
            },
            "screen_effect_vignette_pipeline",
        );

        Self {
            pipeline,
            pipeline_additive,
            pipeline_multiply_inv,
            vertex_buffer: None,
            vertex_capacity: 0,
            vertex_count: 0,
        }
    }

    /// Upload a standalone overlay texture (misc/*.png) with a NEAREST
    /// sampler; `repeat` enables tiling (MC underwater 4x wrap).
    pub fn make_texture(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
        img: &ImageData,
        repeat: bool,
    ) -> ScreenEffectTexture {
        ScreenEffectTexture::new(device, queue, bgl, img, repeat)
    }
}

impl ScreenEffectTexture {
    /// Create a standalone overlay texture (misc/*.png); `repeat` enables
    /// tiling (MC underwater 4x wrap / world border wall wrap).
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
        img: &ImageData,
        repeat: bool,
    ) -> ScreenEffectTexture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("screen_effect_tex"),
            size: wgpu::Extent3d {
                width: img.width.max(1),
                height: img.height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &img.data,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(img.width * 4),
                rows_per_image: Some(img.height),
            },
            wgpu::Extent3d {
                width: img.width.max(1),
                height: img.height.max(1),
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mode = if repeat {
            wgpu::AddressMode::Repeat
        } else {
            wgpu::AddressMode::ClampToEdge
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("screen_effect_smp"),
            address_mode_u: mode,
            address_mode_v: mode,
            address_mode_w: mode,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen_effect_bg"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        ScreenEffectTexture {
            bind_group,
            _texture: texture,
            _view: view,
            _sampler: sampler,
        }
    }
}

impl ScreenEffectPipeline {
    /// Upload quads and draw them with the given MC-equivalent blend mode.
    pub fn draw(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        tex_bg: &wgpu::BindGroup,
        quads: &[ScreenQuad],
        blend: BlendMode,
    ) {
        if quads.is_empty() {
            return;
        }
        let mut vertices: Vec<EffectVertex> = Vec::with_capacity(quads.len() * 6);
        for q in quads {
            // MC quad order 0,1,2,3 → triangles (0,1,2) (0,2,3)
            for i in [0usize, 1, 2, 0, 2, 3] {
                vertices.push(EffectVertex {
                    pos: q.corners[i],
                    uv: q.uvs[i],
                    color: q.color,
                });
            }
        }

        if vertices.len() > self.vertex_capacity {
            self.vertex_capacity = vertices.len().next_power_of_two();
            self.vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("screen_effect_vtx"),
                size: (self.vertex_capacity * std::mem::size_of::<EffectVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let Some(vb) = &self.vertex_buffer else { return };
        queue.write_buffer(vb, 0, bytemuck::cast_slice(&vertices));
        self.vertex_count = vertices.len() as u32;

        render_pass.set_pipeline(match blend {
            BlendMode::Alpha => &self.pipeline,
            BlendMode::Additive => &self.pipeline_additive,
            BlendMode::MultiplyInverse => &self.pipeline_multiply_inv,
        });
        render_pass.set_bind_group(0, tex_bg, &[]);
        render_pass.set_vertex_buffer(0, vb.slice(..));
        render_pass.draw(0..self.vertex_count, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fire_quads_match_mc_transform() {
        let quads = fire_quads([0.0, 0.0, 0.1, 0.1]);
        // i=0: translate(+0.24, -0.3), rotate -10°
        let theta = (-10.0_f32).to_radians();
        let (s, c) = theta.sin_cos();
        // corner (-0.5,-0.5,z=-0.5): x = -0.5c + (-0.5)s + 0.24
        let expect_x = -0.5 * c + (-0.5) * s + 0.24;
        assert!((quads[0].corners[0][0] - expect_x).abs() < 1e-6);
        assert!((quads[0].corners[0][1] - (-0.8)).abs() < 1e-6);
        // i=1 mirrors: translate(-0.24, -0.3), rotate +10°
        let theta = 10.0_f32.to_radians();
        let (s, c) = theta.sin_cos();
        let expect_x = 0.5 * c + (-0.5) * s - 0.24;
        assert!((quads[1].corners[1][0] - expect_x).abs() < 1e-6);
        // alpha 0.9 both quads
        assert!((quads[0].color[3] - 0.9).abs() < 1e-6);
        assert!((quads[1].color[3] - 0.9).abs() < 1e-6);
    }

    #[test]
    fn water_quad_tiles_by_yaw_pitch() {
        let q = water_quad(64.0, -64.0, 1.0);
        // off_u = -yaw/64 = -1, off_v = pitch/64 = -1
        assert!((q.uvs[0][0] - 3.0).abs() < 1e-6); // 4 + (-1)
        assert!((q.uvs[0][1] - 3.0).abs() < 1e-6);
        assert!((q.uvs[2][0] - (-1.0)).abs() < 1e-6); // 0 + (-1)
        assert!((q.color[3] - 0.1).abs() < 1e-6);
    }

    #[test]
    fn block_view_quad_uses_gray_tint_and_flipped_u() {
        let q = ScreenQuad::fullscreen([0.0, 0.0, 0.25, 0.25], [0.1, 0.1, 0.1, 1.0]);
        // MC renderTex: corner (-1,-1) gets (u1, v1)
        assert!((q.uvs[0][0] - 0.25).abs() < 1e-6);
        assert!((q.uvs[2][0] - 0.0).abs() < 1e-6);
        assert!((q.color[0] - 0.1).abs() < 1e-6);
    }
}
