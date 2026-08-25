//! metavox-render: wgpu-based rendering engine.
//!
//! Maps to `com.mojang.blaze3d` + `net.minecraft.client.renderer`.

pub mod border;
pub mod camera;
pub mod chunk;
pub mod cloud;
pub mod context;
pub mod entity;
pub mod fog;
pub mod frustum;
pub mod hand;
pub mod heightmap;
pub mod highlight;
pub mod lightmap;
pub mod map_tex;
pub mod mesh;
pub mod model;
pub mod models;
pub mod occlusion;
pub mod overlay;
pub mod particle;
pub mod pipeline;
pub mod portal_effect;
pub mod raycast;
pub mod screen_effect;
pub mod shadow;
pub mod shared;
pub mod simple_entity;
pub mod sky;
pub mod snapshot;
pub mod state_models;
pub mod texture;

use std::sync::Arc;

use context::GpuContext;
use texture::GpuAtlas;
use winit::window::Window;

pub struct Renderer {
    pub gpu: GpuContext,
    pub camera: camera::Camera,
    pub atlas: Option<GpuAtlas>,
    pub highlight: highlight::HighlightPipeline,
    pub border: border::BorderPipeline,
    pub portal: portal_effect::PortalEffectPipeline,
    pub sky: sky::SkyPipeline,
    pub celestial: sky::CelestialRenderer,
    pub clouds: cloud::CloudRenderer,
    pub entity: entity::EntityPipeline,
    /// Flat-color stand-ins for projectiles/vehicles/decorations (see
    /// `simple_entity`).
    pub simple_entity: simple_entity::SimpleEntityPipeline,
    pub shadow: shadow::ShadowPipeline,
    pub particle: particle::ParticleEngine,
    pub lightmap: lightmap::LightmapTexture,
    pub overlay: overlay::OverlayPipeline,
    pub screen_effect: screen_effect::ScreenEffectPipeline,
    pub hand: Option<hand::HandPipeline>,
    /// Dynamic texture for the held filled map (MC `MapTextureManager`).
    pub map_tex: Option<map_tex::MapTexGpu>,

    depth_texture: wgpu::Texture,
    pub depth_view: wgpu::TextureView,

    /// Shared atlas bind group layout — created once and reused everywhere.
    pub atlas_bgl: wgpu::BindGroupLayout,

    /// Atlas for mob textures (separate from the block atlas).
    entity_atlas: Option<GpuAtlas>,

    block_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    #[allow(dead_code)]
    pipeline_layout: wgpu::PipelineLayout,
}

impl Renderer {
    pub fn new(window: Arc<Window>) -> Result<Self, anyhow::Error> {
        let gpu = pollster::block_on(GpuContext::new(window))?;
        let aspect = gpu.config.width as f32 / gpu.config.height as f32;
        let camera = camera::Camera::new(&gpu.device, aspect);

        let (depth_texture, depth_view) =
            create_depth_buffer(&gpu.device, gpu.config.width, gpu.config.height);

        // Atlas bind group layout — created once, shared by pipeline and GpuAtlas
        let atlas_bgl = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("atlas_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(
                            wgpu::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                ],
            });

        // Lightmap bind group layout — same structure as atlas (texture + sampler).
        let lightmap_bgl = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("lightmap_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(
                            wgpu::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                ],
            });

        let pipeline_layout =
            gpu.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("main_layout"),
                    bind_group_layouts: &[&camera.bind_group_layout, &atlas_bgl, &lightmap_bgl],
                    push_constant_ranges: &[],
                });

        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("block_solid"),
                source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(
                    include_str!("../shaders/block_solid.wgsl"),
                )),
            });

        let highlight =
            highlight::HighlightPipeline::new(&gpu.device, gpu.config.format, &camera.bind_group_layout);
        let border = border::BorderPipeline::new(
            &gpu.device,
            gpu.config.format,
            &camera.bind_group_layout,
            &atlas_bgl,
        );

        let portal = portal_effect::PortalEffectPipeline::new(
            &gpu.device,
            gpu.config.format,
            &camera.bind_group_layout,
        );

        let sky = sky::SkyPipeline::new(&gpu.device, gpu.config.format, &camera.bind_group_layout);

        let celestial = sky::CelestialRenderer::new(
            &gpu.device,
            gpu.config.format,
            &camera.bind_group_layout,
            &atlas_bgl,
        );

        let clouds = cloud::CloudRenderer::new(
            &gpu.device,
            gpu.config.format,
            &camera.bind_group_layout,
            &atlas_bgl,
        );

        let entity = entity::EntityPipeline::new(&gpu.device, gpu.config.format, &camera.bind_group_layout, &atlas_bgl);

        let simple_entity = simple_entity::SimpleEntityPipeline::new(
            &gpu.device,
            gpu.config.format,
            &camera.bind_group_layout,
        );

        let shadow = shadow::ShadowPipeline::new(&gpu.device, gpu.config.format, &camera.bind_group_layout);

        let particle = particle::ParticleEngine::new(&gpu.device, gpu.config.format, &camera.bind_group_layout, &atlas_bgl);

        let block_pipeline =
            gpu.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("block_solid_pipeline"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: "vs_main",
                        buffers: &[mesh::Vertex::LAYOUT],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: "fs_main",
                        targets: &[Some(wgpu::ColorTargetState {
                            format: gpu.config.format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        cull_mode: Some(wgpu::Face::Back),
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

        let translucent_pipeline =
            gpu.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("block_translucent_pipeline"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: "vs_main",
                        buffers: &[mesh::Vertex::LAYOUT],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: "fs_main",
                        targets: &[Some(wgpu::ColorTargetState {
                            format: gpu.config.format,
                            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        // MC culls backfaces and emits explicit backward quads
                        // for liquids; double-sided would double-blend them.
                        cull_mode: Some(wgpu::Face::Back),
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

        let lightmap = lightmap::LightmapTexture::new(&gpu.device, &gpu.queue, &lightmap_bgl);

        let overlay = overlay::OverlayPipeline::new(&gpu.device, gpu.config.format);

        let screen_effect =
            screen_effect::ScreenEffectPipeline::new(&gpu.device, gpu.config.format, &atlas_bgl);

        Ok(Self {
            gpu,
            camera,
            atlas: None,
            highlight,
            border,
            portal,
            sky,
            celestial,
            clouds,
            entity,
            simple_entity,
            shadow,
            particle,
            lightmap,
            overlay,
            screen_effect,
            hand: None,
            map_tex: None,
            depth_texture,
            depth_view,
            atlas_bgl,
            entity_atlas: None,
            block_pipeline,
            translucent_pipeline,
            pipeline_layout,
        })
    }

    /// Set or replace the texture atlas.
    pub fn set_atlas(&mut self, atlas: metavox_asset::texture::SimpleAtlas) {
        let sun_uv = atlas
            .entries
            .get("textures/environment/sun.png")
            .map(|r| [r.u0, r.v0, r.u1, r.v1]);
        let moon_region = atlas
            .entries
            .get("textures/environment/moon_phases.png")
            .map(|r| [r.u0, r.v0, r.u1, r.v1]);
        if let (Some(sun), Some(moon)) = (sun_uv, moon_region) {
            self.celestial
                .set_celestial_uvs(&self.gpu.device, sun, moon);
        }
        // MC `CloudRenderer.prepare` reads clouds.png pixels directly.
        if let Some(r) = atlas.entries.get("textures/environment/clouds.png") {
            let x0 = (r.u0 * atlas.width as f32) as u32;
            let y0 = (r.v0 * atlas.height as f32) as u32;
            let x1 = (r.u1 * atlas.width as f32) as u32;
            let y1 = (r.v1 * atlas.height as f32) as u32;
            let w = x1 - x0;
            let h = y1 - y0;
            let mut px = vec![0u8; (w * h * 4) as usize];
            for row in 0..h {
                let src = (((y0 + row) * atlas.width + x0) * 4) as usize;
                let dst = (row * w * 4) as usize;
                px[dst..dst + (w * 4) as usize]
                    .copy_from_slice(&atlas.data[src..src + (w * 4) as usize]);
            }
            self.clouds
                .set_grid(cloud::CloudGrid::from_rgba(&px, w as i32, h as i32));
        }
        let gpu_atlas = GpuAtlas::new(&self.gpu.device, &self.gpu.queue, &atlas, &self.atlas_bgl);
        self.atlas = Some(gpu_atlas);
    }

    /// Set or replace the mob texture atlas and derive per-mob UV regions.
    pub fn set_entity_atlas(&mut self, atlas: metavox_asset::texture::SimpleAtlas) {
        let mut uvs = std::collections::HashMap::new();
        for t in [
            metavox_entity::EntityType::Player,
            metavox_entity::EntityType::Cow,
            metavox_entity::EntityType::Pig,
            metavox_entity::EntityType::Sheep,
            metavox_entity::EntityType::Chicken,
            metavox_entity::EntityType::Zombie,
            metavox_entity::EntityType::Skeleton,
            metavox_entity::EntityType::Spider,
            metavox_entity::EntityType::Creeper,
        ] {
            if let Some(def) = models::mob_def(t) {
                if let Some(r) = atlas.entries.get(def.texture) {
                    uvs.insert(t, (r.u0, r.v0, r.u1, r.v1));
                }
            }
        }
        self.entity.set_uvs(uvs);
        let gpu_atlas = GpuAtlas::new(&self.gpu.device, &self.gpu.queue, &atlas, &self.atlas_bgl);
        self.entity_atlas = Some(gpu_atlas);

        // Initialize hand pipeline now that entity atlas is available. The hand
        // needs the player texture's atlas region to sample the correct arm UVs.
        let player_uv = models::mob_def(metavox_entity::EntityType::Player)
            .and_then(|def| atlas.entries.get(def.texture))
            .map(|r| [r.u0, r.v0, r.u1, r.v1]);
        if let Some(ea) = &self.entity_atlas {
            self.hand = Some(hand::HandPipeline::new(
                &self.gpu.device,
                self.gpu.config.format,
                &self.atlas_bgl,
                &ea.bind_group,
                player_uv,
            ));
        }
    }

    pub fn begin_frame(&mut self) -> Result<Frame, anyhow::Error> {
        let output = self.gpu.surface.get_current_texture()?;
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render_encoder"),
            });

        Ok(Frame {
            output,
            view,
            encoder: Some(encoder),
        })
    }

    pub fn draw_mesh<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>, mesh: &'a mesh::Mesh) {
        self.begin_block_pass(render_pass);
        self.draw_mesh_fast(render_pass, mesh);
    }

    /// Set the block pipeline + shared bind groups once per pass (MC sets
    /// render-layer state once, then draws every section). Call before a
    /// batch of `draw_mesh_fast`.
    pub fn begin_block_pass<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        render_pass.set_pipeline(&self.block_pipeline);
        render_pass.set_bind_group(0, &self.camera.bind_group, &[]);
        if let Some(atlas) = &self.atlas {
            render_pass.set_bind_group(1, &atlas.bind_group, &[]);
        }
        render_pass.set_bind_group(2, &self.lightmap.bind_group, &[]);
    }

    /// Draw one section mesh with state already bound by `begin_block_pass`.
    pub fn draw_mesh_fast<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>, mesh: &'a mesh::Mesh) {
        render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
        render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..mesh.index_count, 0, 0..1);
    }

    /// Set the translucent pipeline + shared bind groups once per pass; pair
    /// with `draw_mesh_translucent_fast`.
    pub fn begin_translucent_pass<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        render_pass.set_pipeline(&self.translucent_pipeline);
        render_pass.set_bind_group(0, &self.camera.bind_group, &[]);
        if let Some(atlas) = &self.atlas {
            render_pass.set_bind_group(1, &atlas.bind_group, &[]);
        }
        render_pass.set_bind_group(2, &self.lightmap.bind_group, &[]);
    }

    pub fn draw_mesh_translucent<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>, mesh: &'a mesh::Mesh) {
        if mesh.index_count == 0 {
            return;
        }
        self.begin_translucent_pass(render_pass);
        self.draw_mesh_translucent_fast(render_pass, mesh);
    }

    /// Draw one translucent section mesh with state already bound by
    /// `begin_translucent_pass`.
    pub fn draw_mesh_translucent_fast<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>, mesh: &'a mesh::Mesh) {
        if mesh.index_count == 0 {
            return;
        }
        render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
        render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..mesh.index_count, 0, 0..1);
    }

    /// Flush the camera uniform to GPU if dirty.
    pub fn flush_camera(&mut self) {
        self.camera.flush(&self.gpu.queue);
    }

    /// Upload pending highlight vertex data and draw it.
    pub fn draw_highlight<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        self.highlight.draw(render_pass, &self.camera.bind_group);
    }

    /// Upload pending world border wall vertices and draw them.
    pub fn draw_border<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        self.border.draw(render_pass, &self.camera.bind_group);
    }

    /// Draw end portal frames and gateway beams (MC AbstractEndPortalRenderer /
    /// TheEndGatewayRenderer). Must be called after the block passes so the
    /// depth buffer resolves portal faces against surrounding geometry.
    pub fn draw_portal_effects<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        self.portal.draw(render_pass, &self.camera.bind_group);
    }

    /// Draw the sky background (fullscreen triangle with fog/sky color).
    pub fn draw_sky<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        self.sky.draw(render_pass, &self.camera.bind_group);
    }

    /// Draw sun, moon, stars, sunrise fan and dark disc (MC SkyRenderer).
    /// Skipped by the caller when inside lava/powder snow or blinded.
    pub fn draw_celestials<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        state: &sky::CelestialState,
    ) {
        let atlas_bg = match self.atlas.as_ref() {
            Some(a) => &a.bind_group,
            None => return,
        };
        self.celestial.draw(
            render_pass,
            &self.gpu.queue,
            &self.camera.bind_group,
            atlas_bg,
            state,
        );
    }

    /// Update cloud mesh/offsets (MC `CloudRenderer.render` bookkeeping).
    pub fn update_clouds(&mut self, state: &cloud::CloudState) {
        self.clouds.update(&self.gpu.device, state);
    }

    /// Draw clouds (MC clouds pass — after particles, before weather).
    pub fn draw_clouds<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        let Some(atlas_bg) = self.atlas.as_ref().map(|a| &a.bind_group) else {
            return;
        };
        self.clouds.draw(
            render_pass,
            &self.gpu.queue,
            &self.camera.bind_group,
            atlas_bg,
        );
    }

    /// Update entity vertices from render snapshots. `light_fn` maps a world
    /// position to a packed lightmap uv2 (entities sample world light instead
    /// of rendering full-bright at night).
    pub fn update_entities(
        &mut self,
        snaps: &[snapshot::EntitySnapshot],
        alpha: f64,
        third_person: bool,
        light_fn: &dyn Fn(f32, f32, f32) -> u32,
    ) {
        self.entity.update(&self.gpu.device, &self.gpu.queue, snaps, alpha, third_person, light_fn);
        // Flat-color projectiles/vehicles/decorations (Phase 3.4 stand-ins).
        self.simple_entity.update(&self.gpu.device, &self.gpu.queue, snaps, alpha);
    }

    /// Draw all entities.
    pub fn draw_entities<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        let atlas_bg = self.entity_atlas.as_ref().map(|a| &a.bind_group);
        self.entity.draw(render_pass, &self.camera.bind_group, atlas_bg);
        // Flat-color stand-ins drawn after the textured mobs (depth-tested).
        self.simple_entity.draw(render_pass, &self.camera.bind_group);
    }

    pub fn draw_items<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        let atlas_bg = self.atlas.as_ref().map(|a| &a.bind_group);
        self.entity.draw_items(render_pass, &self.camera.bind_group, atlas_bg);
    }

    /// Access the entity atlas bind group (for hand rendering).
    pub fn entity_atlas_bind_group(&self) -> Option<&wgpu::BindGroup> {
        self.entity_atlas.as_ref().map(|a| &a.bind_group)
    }

    /// Render first-person hands + held items (MC `renderHandsWithItems`).
    /// `view_extra` is the MC bobHurt/bobView camera-space transform applied
    /// between projection and the hand models.
    pub fn draw_hands(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        proj: glam::Mat4,
        view_extra: glam::Mat4,
        frame: &hand::HandFrame,
    ) {
        let Some(h) = self.hand.as_mut() else { return };
        let Some(ea_bg) = self.entity_atlas.as_ref().map(|a| &a.bind_group) else {
            return;
        };
        let Some(block_bg) = self.atlas.as_ref().map(|a| &a.bind_group) else {
            return;
        };
        h.draw(
            render_pass,
            &self.gpu.queue,
            proj * view_extra,
            frame,
            ea_bg,
            block_bg,
            &self.gpu.device,
        );
    }

    /// (Re)create or refresh the dynamic map texture for the held filled
    /// map. `colors` are the 128×128 packed map bytes (MC
    /// `MapTextureManager.MapInstance.updateTextureIfNeeded` — the texture
    /// is re-uploaded only when the map data changed).
    pub fn update_map_texture(&mut self, id: i32, colors: &[u8], dirty: bool) {
        if self.map_tex.as_ref().map(|t| t.id) != Some(id) {
            self.map_tex = Some(map_tex::MapTexGpu::new(
                &self.gpu.device,
                &self.atlas_bgl,
                id,
            ));
        }
        if !dirty {
            return;
        }
        let Some(tex) = self.map_tex.as_ref() else { return };
        // MC `MapColor.getColorFromPackedId` → ARGB → RGBA8.
        let mut rgba = Vec::with_capacity(colors.len() * 4);
        for &c in colors {
            let v = metavox_core::map_color::MapColor::color_from_packed_id(c as i32);
            rgba.push(((v >> 16) & 0xFF) as u8);
            rgba.push(((v >> 8) & 0xFF) as u8);
            rgba.push((v & 0xFF) as u8);
            rgba.push(((v >> 24) & 0xFF) as u8);
        }
        tex.upload(&self.gpu.queue, &rgba);
    }

    /// Draw the held filled map (MC `ItemInHandRenderer.renderMap` +
    /// `MapRenderer`). `pose` is the MC map-hand pose chain (tilt included);
    /// `arrows` are (x, y, rot) player-arrow decorations.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_held_map(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        proj: glam::Mat4,
        view_extra: glam::Mat4,
        pose: glam::Mat4,
        has_data: bool,
        arrows: &[(f32, f32, f32)],
        two_handed: bool,
        arm_pose: Option<(glam::Mat4, bool)>,
    ) {
        let Some(h) = self.hand.as_mut() else { return };
        let Some(ea_bg) = self.entity_atlas.as_ref().map(|a| &a.bind_group) else {
            return;
        };
        let map_bg = if has_data {
            self.map_tex.as_ref().map(|t| &t.bind_group)
        } else {
            None
        };
        h.draw_held_map(
            render_pass,
            &self.gpu.queue,
            &self.gpu.device,
            proj * view_extra,
            pose,
            map_bg,
            arrows,
            ea_bg,
            two_handed,
            arm_pose,
        );
    }

    /// Update shadow quads from render snapshots.
    pub fn update_shadows(&mut self, snaps: &[snapshot::EntitySnapshot], alpha: f64, ground_fn: &dyn Fn(f64, f64) -> f64) {
        let cam_pos = [
            self.camera.position.x as f32,
            self.camera.position.y as f32,
            self.camera.position.z as f32,
        ];
        self.shadow.update(&self.gpu.device, &self.gpu.queue, snaps, alpha, cam_pos, ground_fn);
    }

    /// Draw entity shadows.
    pub fn draw_shadows<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        self.shadow.draw(render_pass, &self.camera.bind_group);
    }

    /// Tick particles and rebuild billboard buffers.
    pub fn update_particles(&mut self, ground_fn: &dyn Fn(f32, f32) -> f32) {
        self.particle.tick(ground_fn);
        // Compute camera right/up for billboarding.
        let yaw = self.camera.yaw;
        let pitch = self.camera.pitch;
        let right = [
            yaw.cos(),
            0.0_f32,
            -yaw.sin(),
        ];
        let up = [
            pitch.sin() * yaw.sin(),
            pitch.cos(),
            pitch.sin() * yaw.cos(),
        ];
        self.particle.update_buffers(&self.gpu.device, &self.gpu.queue, right, up);
    }

    /// Draw particles.
    pub fn draw_particles<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        let atlas_bg = self.atlas.as_ref().map(|a| &a.bind_group);
        self.particle.draw(render_pass, &self.camera.bind_group, atlas_bg);
    }

    pub fn finish_frame(&self, frame: Frame) {
        if let Some(encoder) = frame.encoder {
            self.gpu.queue.submit(std::iter::once(encoder.finish()));
        }
        frame.output.present();
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.gpu.resize(width, height);
            (self.depth_texture, self.depth_view) =
                create_depth_buffer(&self.gpu.device, width, height);
            self.camera
                .update_aspect(&self.gpu.queue, width as f32 / height as f32);
        }
    }
}

fn create_depth_buffer(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

pub struct Frame {
    pub output: wgpu::SurfaceTexture,
    pub view: wgpu::TextureView,
    pub encoder: Option<wgpu::CommandEncoder>,
}
