//! End portal / end gateway block-entity rendering — MC
//! `TheEndPortalRenderer` / `TheEndGatewayRenderer` + `BeaconRenderer` beam.
//!
//! The portal block itself is invisible (empty model, `RenderShape.INVISIBLE`);
//! the visuals come from these block-entity renderers: a translucent-looking
//! cube of animated `end_portal.png` layers (projected UVs, MC `end_portal`
//! shader) plus, for gateways, the spawning/cooldown beam of two crossed
//! strips + a glow tube (MC `BeaconRenderer.submitBeaconBeam`).

use metavox_asset::texture::ImageData;

/// Per-cube render input: block position, kind (1 = end portal, 2 = end
/// gateway) and the six face flags (S, N, E, W, D, U).
pub struct PortalCube {
    pub pos: [f64; 3],
    pub kind: u8,
    pub faces: [bool; 6],
}

/// Per-beam render input: gateway block position, beam height in blocks (MC
/// `EndGatewayRenderState.height`), the sin-scaled spawn/cooldown progress
/// (MC `scale`), the beam ARGB color, and `floorMod(gameTime, 40) + partial`
/// (MC `animationTime`).
pub struct GatewayBeam {
    pub pos: [f64; 3],
    pub height: i32,
    pub scale: f32,
    pub color_argb: u32,
    pub anim_time: f32,
}

/// Cube vertices: position only (the shader derives the projected UVs).
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CubeVertex {
    position: [f32; 3],
}

/// Beam vertices: position + RGBA color + UV (MC `DefaultVertexFormat.BLOCK`
/// minus the unused light/normal).
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BeamVertex {
    position: [f32; 3],
    color: u32,
    texcoord: [f32; 2],
}

/// Uniforms for the portal shader: `game_time` is the MC `GameTime` day
/// fraction `((gameTime % 24000) + partialTick) / 24000`; `layers` is the
/// `PORTAL_LAYERS` shader define (15 end portal, 16 end gateway); `colors` is
/// the MC `rendertype_end_portal.fsh` COLORS array (dynamic indexing of a
/// uniform array is legal in WGSL, a const array is not).
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PortalParams {
    game_time: f32,
    layers: u32,
    _pad: [u32; 2],
    colors: [[f32; 4]; 16],
}

/// MC `AbstractEndPortalRenderer` face offsets. End portal: 0.375..0.75;
/// end gateway: full block.
const PORTAL_DOWN: f32 = 0.375;
const PORTAL_UP: f32 = 0.75;
const GATEWAY_DOWN: f32 = 0.0;
const GATEWAY_UP: f32 = 1.0;

/// Beam half-widths (MC `BeaconRenderer.submitBeaconBeam` gateway call).
const SOLID_RADIUS: f32 = 0.15;
const GLOW_RADIUS: f32 = 0.175;

/// GPU resources for the end portal cube + gateway beams.
pub struct PortalEffectPipeline {
    portal_pipeline: wgpu::RenderPipeline,
    portal_bgl: wgpu::BindGroupLayout,
    portal_bg: wgpu::BindGroup,
    params_buffer: wgpu::Buffer,
    cube_buffer: wgpu::Buffer,
    cube_capacity: usize,
    cube_count: u32,
    cube_pending: Option<Vec<CubeVertex>>,

    beam_solid: wgpu::RenderPipeline,
    beam_glow: wgpu::RenderPipeline,
    beam_bgl: wgpu::BindGroupLayout,
    beam_bg: wgpu::BindGroup,
    beam_buffer: wgpu::Buffer,
    beam_capacity: usize,
    beam_solid_count: u32,
    beam_glow_count: u32,
    beam_pending: Option<Vec<BeamVertex>>,
}

impl PortalEffectPipeline {
    pub fn new(
        device: &wgpu::Device,
        config_format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let portal_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("portal"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/portal.wgsl"
            ))),
        });
        let beam_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("beam"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/beam.wgsl"
            ))),
        });

        // Group 1: sky texture, portal texture, shared sampler, params uniform.
        let portal_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("portal_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let beam_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("beam_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let portal_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("portal_layout"),
            bind_group_layouts: &[camera_bgl, &portal_bgl],
            push_constant_ranges: &[],
        });
        let beam_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("beam_layout"),
            bind_group_layouts: &[camera_bgl, &beam_bgl],
            push_constant_ranges: &[],
        });

        let cube_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<CubeVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3],
        };
        let beam_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<BeamVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3,
                1 => Unorm8x4,
                2 => Float32x2,
            ],
        };

        // MC END_PORTAL pipeline: no blend, depth write, cull on. Culling is
        // skipped here (faces are pre-filtered by `facesToShow`); one quad per
        // face shows from both sides, matching MC's two-sided culled quads.
        let make_pipeline = |layout: &wgpu::PipelineLayout,
                             module: &wgpu::ShaderModule,
                             entry: &str,
                             vertex_layout: &wgpu::VertexBufferLayout,
                             blend: Option<wgpu::BlendState>,
                             depth_write: bool,
                             label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: entry,
                    buffers: &[vertex_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: "fs_main",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config_format,
                        blend,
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
                    depth_write_enabled: depth_write,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };

        let portal_pipeline = make_pipeline(
            &portal_layout,
            &portal_shader,
            "vs_main",
            &cube_vertex_layout,
            None,
            true,
            "portal_pipeline",
        );
        let beam_solid = make_pipeline(
            &beam_layout,
            &beam_shader,
            "vs_main",
            &beam_vertex_layout,
            None,
            true,
            "beam_solid",
        );
        let beam_glow = make_pipeline(
            &beam_layout,
            &beam_shader,
            "vs_main",
            &beam_vertex_layout,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
            "beam_glow",
        );

        let params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("portal_params"),
            size: std::mem::size_of::<PortalParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Placeholder resources for dummy bind groups (valid until set_textures
        // uploads the real textures): a 1x1 texture + sampler cover the texture
        // bindings, and the params buffer is already bound at binding 3.
        let dummy_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("portal_dummy_tex"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let dummy_view = dummy_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let dummy_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("portal_dummy_smp"),
            ..Default::default()
        });
        let portal_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("portal_bg_dummy"),
            layout: &portal_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&dummy_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&dummy_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&dummy_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        });
        let beam_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("beam_bg_dummy"),
            layout: &beam_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&dummy_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&dummy_sampler),
                },
            ],
        });

        let cube_capacity = 2048 * 36;
        let cube_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("portal_cube_vtx"),
            size: (cube_capacity * std::mem::size_of::<CubeVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let beam_capacity = 2048 * 36;
        let beam_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("portal_beam_vtx"),
            size: (beam_capacity * std::mem::size_of::<BeamVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            portal_pipeline,
            portal_bgl,
            portal_bg,
            params_buffer,
            cube_buffer,
            cube_capacity,
            cube_count: 0,
            cube_pending: None,
            beam_solid,
            beam_glow,
            beam_bgl,
            beam_bg,
            beam_buffer,
            beam_capacity,
            beam_solid_count: 0,
            beam_glow_count: 0,
            beam_pending: None,
        }
    }

    /// Upload the three portal textures (end_sky Sampler0, end_portal
    /// Sampler1, beam Sampler0) with MC's default sampler state (repeat wrap,
    /// nearest filtering).
    pub fn set_textures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sky_img: &ImageData,
        portal_img: &ImageData,
        beam_img: &ImageData,
    ) {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("portal_smp"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let sky_tex = Self::upload_texture(device, queue, "end_sky", sky_img);
        let portal_tex = Self::upload_texture(device, queue, "end_portal", portal_img);
        let sky_view = sky_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let portal_view = portal_tex.create_view(&wgpu::TextureViewDescriptor::default());

        self.portal_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("portal_bg"),
            layout: &self.portal_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&sky_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&portal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.params_buffer.as_entire_binding(),
                },
            ],
        });

        let beam_tex = Self::upload_texture(device, queue, "end_gateway_beam", beam_img);
        let beam_view = beam_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let beam_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("beam_smp"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        self.beam_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("beam_bg"),
            layout: &self.beam_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&beam_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&beam_sampler),
                },
            ],
        });
    }

    fn upload_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        img: &ImageData,
    ) -> wgpu::Texture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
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
        texture
    }

    /// Set the portal shader params: MC `GameTime` day fraction + layer count.
    pub fn set_params(&mut self, queue: &wgpu::Queue, game_time_day: f32, layers: u32) {
        // MC `rendertype_end_portal.fsh` COLORS.
        let colors: [[f32; 4]; 16] = [
            [0.022087, 0.098399, 0.110818, 1.0],
            [0.011892, 0.095924, 0.089485, 1.0],
            [0.027636, 0.101689, 0.100326, 1.0],
            [0.046564, 0.109883, 0.114838, 1.0],
            [0.064901, 0.117696, 0.097189, 1.0],
            [0.063761, 0.086895, 0.123646, 1.0],
            [0.084817, 0.111994, 0.166380, 1.0],
            [0.097489, 0.154120, 0.091064, 1.0],
            [0.106152, 0.131144, 0.195191, 1.0],
            [0.097721, 0.110188, 0.187229, 1.0],
            [0.133516, 0.138278, 0.148582, 1.0],
            [0.070006, 0.243332, 0.235792, 1.0],
            [0.196766, 0.142899, 0.214696, 1.0],
            [0.047281, 0.315338, 0.321970, 1.0],
            [0.204675, 0.390010, 0.302066, 1.0],
            [0.080955, 0.314821, 0.661491, 1.0],
        ];
        let params = PortalParams {
            game_time: game_time_day,
            layers,
            _pad: [0; 2],
            colors,
        };
        queue.write_buffer(&self.params_buffer, 0, bytemuck::bytes_of(&params));
    }

    /// Build the portal cube quads (MC `AbstractEndPortalRenderer.renderCube`).
    pub fn set_cubes(&mut self, cubes: &[PortalCube]) {
        let mut verts: Vec<CubeVertex> = Vec::with_capacity(cubes.len() * 36);
        for cube in cubes {
            let (down, up) = match cube.kind {
                2 => (GATEWAY_DOWN, GATEWAY_UP),
                _ => (PORTAL_DOWN, PORTAL_UP),
            };
            let ox = cube.pos[0] as f32;
            let oy = cube.pos[1] as f32;
            let oz = cube.pos[2] as f32;
            // Face order S, N, E, W, D, U with MC's corner order (renderFace).
            let faces: [[f32; 12]; 6] = [
                // SOUTH: z=1, y 0..1
                [0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0],
                // NORTH: z=0, y 1..0
                [0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                // EAST: x=1, y 1..0
                [1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0],
                // WEST: x=0, y 0..1
                [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0],
                // DOWN: y=down
                [0.0, down, 0.0, 1.0, down, 0.0, 1.0, down, 1.0, 0.0, down, 1.0],
                // UP: y=up
                [0.0, up, 1.0, 1.0, up, 1.0, 1.0, up, 0.0, 0.0, up, 0.0],
            ];
            for (f, visible) in cube.faces.iter().enumerate() {
                if !visible {
                    continue;
                }
                let c = faces[f];
                let corners = [
                    [c[0], c[1], c[2]],
                    [c[3], c[4], c[5]],
                    [c[6], c[7], c[8]],
                    [c[9], c[10], c[11]],
                ];
                for i in [0usize, 1, 2, 0, 2, 3] {
                    verts.push(CubeVertex {
                        position: [
                            ox + corners[i][0],
                            oy + corners[i][1],
                            oz + corners[i][2],
                        ],
                    });
                }
            }
        }
        self.cube_count = verts.len() as u32;
        self.cube_pending = Some(verts);
    }

    /// Build the gateway beam quads — MC `BeaconRenderer.submitBeaconBeam`
    /// with the gateway's fixed radii (0.15 solid L-strips, 0.175 glow tube).
    pub fn set_beams(&mut self, beams: &[GatewayBeam]) {
        let mut solid: Vec<BeamVertex> = Vec::with_capacity(beams.len() * 12);
        let mut glow: Vec<BeamVertex> = Vec::with_capacity(beams.len() * 24);
        for beam in beams {
            if beam.height <= 0 {
                continue;
            }
            let f1 = beam.anim_time;
            // MC: f4 = j < 0 ? f1 : -f1 with j = 2*height > 0 → -f1.
            let f4 = -f1;
            let f5 = (f4 * 0.2 - (f4 * 0.1).floor()).fract();
            let f14 = -1.0 + f5;
            // MC: f15 = j * f * (0.5 / f2) + f14, j = 2*height, f2 = 0.15.
            let f15 = beam.height as f32 * beam.scale / SOLID_RADIUS + f14;
            let bottom = -(beam.height as f32);
            let top = beam.height as f32;
            let ox = beam.pos[0] as f32 + 0.5;
            let oy = beam.pos[1] as f32;
            let oz = beam.pos[2] as f32 + 0.5;
            // MC: posestack.mulPose(Axis.YP.rotationDegrees(f1 * 2.25 - 45)).
            let theta = (f1 * 2.25 - 45.0).to_radians();
            let (s, c) = theta.sin_cos();
            let rotate = |x: f32, z: f32| [x * c + z * s, -x * s + z * c];

            let solid_color = Self::argb_to_rgba(beam.color_argb);
            let glow_color = Self::argb_to_rgba(0x20_000000 | (beam.color_argb & 0x00ffffff));

            // MC renderPart quads: u = 1 at (x0,z0), u = 0 at (x1,z1);
            // v = f15 at the top, f14 at the bottom.
            let quad = |verts: &mut Vec<BeamVertex>,
                        p0: [f32; 3],
                        p1: [f32; 3],
                        p2: [f32; 3],
                        p3: [f32; 3],
                        color: u32| {
                let v = [
                    BeamVertex { position: p0, color, texcoord: [1.0, f15] },
                    BeamVertex { position: p1, color, texcoord: [1.0, f14] },
                    BeamVertex { position: p2, color, texcoord: [0.0, f14] },
                    BeamVertex { position: p3, color, texcoord: [0.0, f15] },
                ];
                for i in [0usize, 1, 2, 0, 2, 3] {
                    verts.push(v[i]);
                }
            };
            let strip = |verts: &mut Vec<BeamVertex>,
                         x0: f32,
                         z0: f32,
                         x1: f32,
                         z1: f32,
                         color: u32| {
                let [rx0, rz0] = rotate(x0, z0);
                let [rx1, rz1] = rotate(x1, z1);
                quad(
                    verts,
                    [ox + rx0, oy + top, oz + rz0],
                    [ox + rx0, oy + bottom, oz + rz0],
                    [ox + rx1, oy + bottom, oz + rz1],
                    [ox + rx1, oy + top, oz + rz1],
                    color,
                );
            };
            // Solid: two strips forming the L (x+z=0.15 and z-x=0.15), both
            // with the full beam color.
            strip(&mut solid, 0.0, SOLID_RADIUS, SOLID_RADIUS, 0.0, solid_color);
            strip(&mut solid, -SOLID_RADIUS, 0.0, 0.0, SOLID_RADIUS, solid_color);
            // Glow: four faces of the square tube at ±GLOW_RADIUS, alpha 32.
            strip(&mut glow, -GLOW_RADIUS, -GLOW_RADIUS, GLOW_RADIUS, -GLOW_RADIUS, glow_color);
            strip(&mut glow, GLOW_RADIUS, GLOW_RADIUS, -GLOW_RADIUS, GLOW_RADIUS, glow_color);
            strip(&mut glow, GLOW_RADIUS, -GLOW_RADIUS, GLOW_RADIUS, GLOW_RADIUS, glow_color);
            strip(&mut glow, -GLOW_RADIUS, GLOW_RADIUS, -GLOW_RADIUS, -GLOW_RADIUS, glow_color);
        }
        self.beam_solid_count = solid.len() as u32;
        self.beam_glow_count = glow.len() as u32;
        solid.extend(glow);
        self.beam_pending = Some(solid);
    }

    /// MC `ARGB.color(alpha, rgb)` → engine RGBA u32 (little-endian bytes).
    fn argb_to_rgba(argb: u32) -> u32 {
        let a = ((argb >> 24) & 0xff) as u8;
        let r = ((argb >> 16) & 0xff) as u8;
        let g = ((argb >> 8) & 0xff) as u8;
        let b = (argb & 0xff) as u8;
        u32::from_le_bytes([r, g, b, a])
    }

    /// Upload pending cube/beam vertices to the GPU. The buffers are sized
    /// for 2048 cubes/beams (far beyond any plausible in-world count); the
    /// vertices are dropped (skipped) if that is ever exceeded.
    pub fn upload(&mut self, queue: &wgpu::Queue) {
        if let Some(verts) = self.cube_pending.take() {
            if verts.len() <= self.cube_capacity {
                queue.write_buffer(&self.cube_buffer, 0, bytemuck::cast_slice(&verts));
            }
        }
        if let Some(verts) = self.beam_pending.take() {
            if verts.len() <= self.beam_capacity {
                queue.write_buffer(&self.beam_buffer, 0, bytemuck::cast_slice(&verts));
            }
        }
    }

    /// Draw portal cubes and gateway beams (MC block-entity pass).
    pub fn draw<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        camera_bg: &'a wgpu::BindGroup,
    ) {
        if self.cube_count > 0 {
            render_pass.set_pipeline(&self.portal_pipeline);
            render_pass.set_bind_group(0, camera_bg, &[]);
            render_pass.set_bind_group(1, &self.portal_bg, &[]);
            render_pass.set_vertex_buffer(0, self.cube_buffer.slice(..));
            render_pass.draw(0..self.cube_count, 0..1);
        }
        if self.beam_solid_count > 0 {
            render_pass.set_pipeline(&self.beam_solid);
            render_pass.set_bind_group(0, camera_bg, &[]);
            render_pass.set_bind_group(1, &self.beam_bg, &[]);
            render_pass.set_vertex_buffer(0, self.beam_buffer.slice(..));
            render_pass.draw(0..self.beam_solid_count, 0..1);
        }
        if self.beam_glow_count > 0 {
            render_pass.set_pipeline(&self.beam_glow);
            render_pass.set_bind_group(0, camera_bg, &[]);
            render_pass.set_bind_group(1, &self.beam_bg, &[]);
            render_pass.set_vertex_buffer(0, self.beam_buffer.slice(..));
            render_pass.draw(
                self.beam_solid_count..(self.beam_solid_count + self.beam_glow_count),
                0..1,
            );
        }
    }
}
