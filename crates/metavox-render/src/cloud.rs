//! Cloud rendering — ports MC 1.21.11 `CloudRenderer` + the
//! `rendertype_clouds` shaders.
//!
//! The CPU mesh builder reproduces exactly what the MC GPU vertex shader
//! decodes from the face bytes: per-face corner table, face shading
//! (bottom 0.7 / top 1.0 / N-S 0.8 / W-E 0.9), reversed winding for inside
//! faces, and the diamond cell scan with neighbor face culling.

use crate::sky::SkyVertex;

/// MC `CloudRenderer.CELL_SIZE_IN_BLOCKS` / cell height / movement speed.
const CELL_XZ: f32 = 12.0;
const CELL_Y: f32 = 4.0;
/// MC `BLOCKS_PER_SECOND / 20` = 0.6/20 = 0.03 blocks per tick.
const BLOCKS_PER_TICK: f64 = 0.03;
/// MC `d1 = vec3.z + 3.96`.
const CLOUD_Z_OFFSET: f64 = 3.96;
/// MC overworld `CLOUD_HEIGHT` default.
pub const CLOUD_HEIGHT: f32 = 192.33;
/// MC default `cloudRange` option = 128 chunks.
const CLOUD_RANGE_BLOCKS: i32 = 128 * 16;
/// MC `AtmosphericFogEnvironment`: min(cloudRange*16, CLOUD_FOG_END_DISTANCE).
pub const CLOUD_FOG_END: f32 = 2048.0;

/// MC corner table (rendertype_clouds.vsh `vertices`), indexed by
/// direction 0..6 (DOWN, UP, NORTH, SOUTH, WEST, EAST) × 4 quad vertices.
const FACE_VERTS: [[f32; 3]; 24] = [
    // Bottom face
    [1.0, 0.0, 0.0],
    [1.0, 0.0, 1.0],
    [0.0, 0.0, 1.0],
    [0.0, 0.0, 0.0],
    // Top face
    [0.0, 1.0, 0.0],
    [0.0, 1.0, 1.0],
    [1.0, 1.0, 1.0],
    [1.0, 1.0, 0.0],
    // North face
    [0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [1.0, 1.0, 0.0],
    [1.0, 0.0, 0.0],
    // South face
    [1.0, 0.0, 1.0],
    [1.0, 1.0, 1.0],
    [0.0, 1.0, 1.0],
    [0.0, 0.0, 1.0],
    // West face
    [0.0, 0.0, 1.0],
    [0.0, 1.0, 1.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0],
    // East face
    [1.0, 0.0, 0.0],
    [1.0, 1.0, 0.0],
    [1.0, 1.0, 1.0],
    [1.0, 0.0, 1.0],
];

/// MC `faceColors` table.
const FACE_COLORS: [[f32; 3]; 6] = [
    [0.7, 0.7, 0.7], // bottom
    [1.0, 1.0, 1.0], // top
    [0.8, 0.8, 0.8], // north
    [0.8, 0.8, 0.8], // south
    [0.9, 0.9, 0.9], // west
    [0.9, 0.9, 0.9], // east
];

const DOWN: usize = 0;
const UP: usize = 1;
const NORTH: usize = 2;
const SOUTH: usize = 3;
const WEST: usize = 4;
const EAST: usize = 5;

/// Packed occupancy grid from `clouds.png` (MC `CloudRenderer.prepare`).
pub struct CloudGrid {
    cells: Vec<u64>,
    pub width: i32,
    pub height: i32,
}

impl CloudGrid {
    /// MC `prepare()`: a pixel is empty when `alpha < 10`; otherwise the
    /// emptiness of the 4 neighbors is packed into the low bits.
    pub fn from_rgba(data: &[u8], width: i32, height: i32) -> Self {
        let empty = |x: i32, z: i32| -> bool {
            let px = ((z.rem_euclid(height) * width + x.rem_euclid(width)) * 4 + 3) as usize;
            data[px] < 10
        };
        let mut cells = vec![0u64; (width * height) as usize];
        for z in 0..height {
            for x in 0..width {
                if empty(x, z) {
                    continue;
                }
                // MC packs `getPixel(l, floorMod(k-1, j))` etc. — note the
                // x-coordinates are modded by the *height* in MC too; the
                // texture is square so the result is identical.
                let north = empty(x, z - 1);
                let east = empty(x + 1, z);
                let south = empty(x, z + 1);
                let west = empty(x - 1, z);
                let mut v = 1u64 << 4; // non-empty sentinel in the color slot
                if north {
                    v |= 1 << 3;
                }
                if east {
                    v |= 1 << 2;
                }
                if south {
                    v |= 1 << 1;
                }
                if west {
                    v |= 1;
                }
                cells[(z * width + x) as usize] = v;
            }
        }
        Self { cells, width, height }
    }

    fn cell(&self, x: i32, z: i32) -> u64 {
        self.cells[(z.rem_euclid(self.height) * self.width + x.rem_euclid(self.width)) as usize]
    }
}

fn north_empty(c: u64) -> bool {
    (c >> 3) & 1 != 0
}
fn east_empty(c: u64) -> bool {
    (c >> 2) & 1 != 0
}
fn south_empty(c: u64) -> bool {
    (c >> 1) & 1 != 0
}
fn west_empty(c: u64) -> bool {
    c & 1 != 0
}

/// MC `CloudRenderer.RelativeCameraPos`.
#[derive(Clone, Copy, PartialEq)]
enum RelativeCameraPos {
    AboveClouds,
    InsideClouds,
    BelowClouds,
}

/// Per-frame inputs (MC `render` parameters + level state).
#[derive(Clone, Copy, Debug)]
pub struct CloudState {
    /// Timeline-multiplied overworld cloud color (RGBA).
    pub color: [f32; 4],
    /// MC `CLOUD_HEIGHT` (192.33 in the overworld).
    pub height: f32,
    /// Camera position.
    pub camera: [f64; 3],
    /// Total level game time in ticks (MC `level.getGameTime()`).
    pub game_time: i64,
    /// Partial tick for smooth scrolling.
    pub partial_tick: f32,
    /// FANCY = extruded cells, FAST = flat bottom quads.
    pub fancy: bool,
}

/// GPU-side per-draw transform uniform (same layout as sky::SkyTransform).
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct CloudTransform {
    model: [[f32; 4]; 4],
    tint: [f32; 4],
    flags: [f32; 4],
    pad0: [f32; 4],
    pad1: [f32; 4],
}

pub struct CloudRenderer {
    pipeline: wgpu::RenderPipeline,
    transform_bgl: wgpu::BindGroupLayout,
    transform_bg: wgpu::BindGroup,
    transform_buf: wgpu::Buffer,

    grid: Option<CloudGrid>,
    mesh_buf: Option<wgpu::Buffer>,
    vertex_count: u32,
    prev_cell_x: i32,
    prev_cell_z: i32,
    prev_rel: Option<RelativeCameraPos>,
    prev_fancy: Option<bool>,
    /// MC `CloudOffset` = (-f5, f2, -f6) applied as the model translation.
    offset: [f32; 3],
    color: [f32; 4],
}

impl CloudRenderer {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
        atlas_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cloud_shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/sky_objects.wgsl"
            ))),
        });

        let transform_bgl =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("cloud_transform_bgl"),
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
            label: Some("cloud_transform_uniform"),
            size: std::mem::size_of::<CloudTransform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let transform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cloud_transform_bg"),
            layout: &transform_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: transform_buf.as_entire_binding(),
            }],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cloud_layout"),
            bind_group_layouts: &[camera_bgl, &transform_bgl, atlas_bgl],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cloud_pipeline"),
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
                // MC extruded cells emit reversed-winding inside faces, so
                // backface culling picks exterior vs interior automatically.
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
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

        Self {
            pipeline,
            transform_bgl,
            transform_bg,
            transform_buf,
            grid: None,
            mesh_buf: None,
            vertex_count: 0,
            prev_cell_x: i32::MIN,
            prev_cell_z: i32::MIN,
            prev_rel: None,
            prev_fancy: None,
            offset: [0.0; 3],
            color: [1.0; 4],
        }
    }

    pub fn set_grid(&mut self, grid: CloudGrid) {
        self.grid = Some(grid);
        self.prev_cell_x = i32::MIN;
    }

    /// MC `CloudRenderer.render` — advance the scroll, rebuild the mesh when
    /// the camera crosses a cell boundary, store the per-frame offset.
    pub fn update(&mut self, device: &wgpu::Device, state: &CloudState) {
        let Some(grid) = &self.grid else { return };

        let cam_y = state.camera[1] as f32;
        let f2 = state.height - cam_y;
        let f3 = f2 + 4.0;
        let rel = if f3 < 0.0 {
            RelativeCameraPos::AboveClouds
        } else if f2 > 0.0 {
            RelativeCameraPos::BelowClouds
        } else {
            RelativeCameraPos::InsideClouds
        };

        // MC: f4 = gameTime % (width * 400) + partialTick; +0.03 blocks/tick.
        let f4 = (state.game_time % (grid.width as i64 * 400)) as f64 + state.partial_tick as f64;
        let mut d0 = state.camera[0] + f4 * BLOCKS_PER_TICK;
        let mut d1 = state.camera[2] + CLOUD_Z_OFFSET;
        let d2 = grid.width as f64 * CELL_XZ as f64;
        let d3 = grid.height as f64 * CELL_XZ as f64;
        d0 -= (d0 / d2).floor() * d2;
        d1 -= (d1 / d3).floor() * d3;
        let cell_x = (d0 / CELL_XZ as f64).floor() as i32;
        let cell_z = (d1 / CELL_XZ as f64).floor() as i32;
        let f5 = (d0 - cell_x as f64 * CELL_XZ as f64) as f32;
        let f6 = (d1 - cell_z as f64 * CELL_XZ as f64) as f32;

        self.offset = [-f5, f2, -f6];
        self.color = state.color;

        if cell_x != self.prev_cell_x
            || cell_z != self.prev_cell_z
            || Some(rel) != self.prev_rel
            || Some(state.fancy) != self.prev_fancy
        {
            self.prev_cell_x = cell_x;
            self.prev_cell_z = cell_z;
            self.prev_rel = Some(rel);
            self.prev_fancy = Some(state.fancy);
            let radius = (CLOUD_RANGE_BLOCKS as f32 / CELL_XZ).ceil() as i32;
            let verts = build_mesh(grid, rel, cell_x, cell_z, state.fancy, radius);
            self.vertex_count = verts.len() as u32;
            if verts.is_empty() {
                self.mesh_buf = None;
            } else {
                let buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("cloud_mesh_buffer"),
                    size: (verts.len() * std::mem::size_of::<SkyVertex>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX,
                    mapped_at_creation: true,
                });
                buf.slice(..)
                    .get_mapped_range_mut()
                    .copy_from_slice(bytemuck::cast_slice(&verts));
                buf.unmap();
                self.mesh_buf = Some(buf);
            }
        }
    }

    pub fn draw<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        queue: &wgpu::Queue,
        camera_bg: &'a wgpu::BindGroup,
        atlas_bg: &'a wgpu::BindGroup,
    ) {
        let Some(buf) = &self.mesh_buf else { return };
        if self.vertex_count == 0 || self.color[3] <= 0.0 {
            return;
        }

        let mut model = [[0.0f32; 4]; 4];
        model[0][0] = 1.0;
        model[1][1] = 1.0;
        model[2][2] = 1.0;
        model[3][0] = self.offset[0];
        model[3][1] = self.offset[1];
        model[3][2] = self.offset[2];
        model[3][3] = 1.0;
        let t = CloudTransform {
            model,
            tint: self.color,
            flags: [0.0, 1.0, CLOUD_FOG_END, 0.0],
            pad0: [0.0; 4],
            pad1: [0.0; 4],
        };
        queue.write_buffer(&self.transform_buf, 0, bytemuck::bytes_of(&t));

        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, camera_bg, &[]);
        render_pass.set_bind_group(1, &self.transform_bg, &[]);
        render_pass.set_bind_group(2, atlas_bg, &[]);
        render_pass.set_vertex_buffer(0, buf.slice(..));
        render_pass.draw(0..self.vertex_count, 0..1);
    }
}

/// MC `buildMesh` — diamond scan around the camera cell.
fn build_mesh(
    grid: &CloudGrid,
    rel: RelativeCameraPos,
    cam_cell_x: i32,
    cam_cell_z: i32,
    fancy: bool,
    radius: i32,
) -> Vec<SkyVertex> {
    let mut verts = Vec::new();
    for ring in 0..=2 * radius {
        for k1 in -ring..=ring {
            let l1 = ring - k1.abs();
            if l1 >= 0 && l1 <= radius && k1 * k1 + l1 * l1 <= radius * radius {
                if l1 != 0 {
                    try_build_cell(&mut verts, grid, rel, cam_cell_x, cam_cell_z, fancy, k1, -l1);
                }
                try_build_cell(&mut verts, grid, rel, cam_cell_x, cam_cell_z, fancy, k1, l1);
            }
        }
    }
    verts
}

/// MC `tryBuildCell` — wrap into the grid, skip empty cells.
fn try_build_cell(
    verts: &mut Vec<SkyVertex>,
    grid: &CloudGrid,
    rel: RelativeCameraPos,
    cam_cell_x: i32,
    cam_cell_z: i32,
    fancy: bool,
    dx: i32,
    dz: i32,
) {
    let cell = grid.cell(cam_cell_x + dx, cam_cell_z + dz);
    if cell == 0 {
        return;
    }
    if fancy {
        build_extruded_cell(verts, rel, dx, dz, cell);
    } else {
        // MC `buildFlatCell`: single DOWN face flagged USE_TOP_COLOR.
        encode_face(verts, dx, dz, DOWN, false, true);
    }
}

/// MC `buildExtrudedCell` — exterior faces culled by camera position and
/// neighbor occupancy; cells near the camera also get all 6 inside faces.
fn build_extruded_cell(
    verts: &mut Vec<SkyVertex>,
    rel: RelativeCameraPos,
    dx: i32,
    dz: i32,
    cell: u64,
) {
    if rel != RelativeCameraPos::BelowClouds {
        encode_face(verts, dx, dz, UP, false, false);
    }
    if rel != RelativeCameraPos::AboveClouds {
        encode_face(verts, dx, dz, DOWN, false, false);
    }
    if north_empty(cell) && dz > 0 {
        encode_face(verts, dx, dz, NORTH, false, false);
    }
    if south_empty(cell) && dz < 0 {
        encode_face(verts, dx, dz, SOUTH, false, false);
    }
    if west_empty(cell) && dx > 0 {
        encode_face(verts, dx, dz, WEST, false, false);
    }
    if east_empty(cell) && dx < 0 {
        encode_face(verts, dx, dz, EAST, false, false);
    }
    if dx.abs() <= 1 && dz.abs() <= 1 {
        for dir in [DOWN, UP, NORTH, SOUTH, WEST, EAST] {
            encode_face(verts, dx, dz, dir, true, false);
        }
    }
}

/// MC `encodeFace` + the vertex-shader decode: expands one face quad into 6
/// vertices positioned relative to the camera cell (offset applied as the
/// model translation). Inside faces use reversed winding (`3 - quadVertex`).
fn encode_face(
    verts: &mut Vec<SkyVertex>,
    dx: i32,
    dz: i32,
    dir: usize,
    inside: bool,
    use_top_color: bool,
) {
    let c = FACE_COLORS[if use_top_color { UP } else { dir }];
    let base = dir * 4;
    let corners: [SkyVertex; 4] = std::array::from_fn(|qv| {
        let idx = base + if inside { 3 - qv } else { qv };
        let fv = FACE_VERTS[idx];
        SkyVertex::colored(
            [
                fv[0] * CELL_XZ + dx as f32 * CELL_XZ,
                fv[1] * CELL_Y,
                fv[2] * CELL_XZ + dz as f32 * CELL_XZ,
            ],
            [c[0], c[1], c[2], 1.0],
        )
    });
    // MC sequential quad indices: 0,1,2 / 0,2,3.
    for i in [0usize, 1, 2, 0, 2, 3] {
        verts.push(corners[i]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_grid() -> CloudGrid {
        // 4×4 grid: solid 2×2 block at (0..2, 0..2).
        let mut data = vec![0u8; 4 * 4 * 4];
        for z in 0..2 {
            for x in 0..2 {
                data[(z * 4 + x) * 4 + 3] = 255;
            }
        }
        CloudGrid::from_rgba(&data, 4, 4)
    }

    #[test]
    fn grid_packs_neighbor_flags() {
        let g = test_grid();
        let c00 = g.cell(0, 0);
        assert!(c00 != 0);
        // (0,0): north (z-1 wraps to row 3, empty) and west (wraps, empty).
        assert!(north_empty(c00));
        assert!(west_empty(c00));
        assert!(!south_empty(c00)); // (0,1) occupied
        assert!(!east_empty(c00)); // (1,0) occupied
        let c11 = g.cell(1, 1);
        assert!(!north_empty(c11) && !west_empty(c11));
        assert!(south_empty(c11) && east_empty(c11));
        assert_eq!(g.cell(3, 3), 0);
    }

    #[test]
    fn flat_mode_emits_one_face_per_cell() {
        let g = test_grid();
        let verts = build_mesh(
            &g,
            RelativeCameraPos::BelowClouds,
            0,
            0,
            false,
            2,
        );
        // 4 occupied cells (camera at origin, cells wrap) × 6 vertices.
        assert_eq!(verts.len(), 4 * 6);
        // All flat faces sit at y = 0 with top color.
        assert!(verts.iter().all(|v| v.pos[1] == 0.0));
        assert!(verts.iter().all(|v| v.color[0] == 1.0));
    }

    #[test]
    fn extruded_inside_faces_only_near_camera() {
        let g = test_grid();
        let fancy = build_mesh(&g, RelativeCameraPos::InsideClouds, 0, 0, true, 2);
        let flat = build_mesh(&g, RelativeCameraPos::InsideClouds, 0, 0, false, 2);
        assert!(fancy.len() > flat.len());
        // Inside clouds: every cell emits a DOWN face (y=0) and no UP face
        // would be wrong — inside gets both exterior bottom + inside faces.
        assert!(fancy.iter().any(|v| v.pos[1] == CELL_Y));
        assert!(fancy.iter().any(|v| v.pos[1] == 0.0));
    }

    #[test]
    fn above_clouds_hides_bottom_face() {
        let g = test_grid();
        let above = build_mesh(&g, RelativeCameraPos::AboveClouds, 0, 0, true, 2);
        // From above: exterior DOWN faces are skipped, but cells within
        // |dx|<=1 && |dz|<=1 still get inside DOWN faces at y=0.
        // Cell (2,2) is outside the inside-face radius → only UP faces.
        // Verify some vertices sit at the cloud top.
        assert!(above.iter().any(|v| v.pos[1] == CELL_Y));
    }
}
