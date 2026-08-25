//! Mesh types — vertex format, buffers, builder.
//!
//! Maps to `com.mojang.blaze3d.vertex.BufferBuilder` / `Tesselator`.

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

/// A single vertex with position, UV, packed color, lightmap coord, and normal.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub texcoord: [f32; 2],
    /// RGBA packed into u32 (8 bits per channel).
    pub color: u32,
    /// Packed normal + AO in u32 (unused for now, set to 0).
    pub normal: u32,
    /// Lightmap coordinate packed as `block << 4 | sky << 20` (MC UV2).
    pub lightmap: u32,
}

impl Vertex {
    pub const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![
            0 => Float32x3,  // position
            1 => Float32x2,  // texcoord
            2 => Unorm8x4,   // color
            3 => Uint32,     // packed normal
            4 => Uint32,     // lightmap coord
        ],
    };
}

/// A GPU-resident mesh with vertex and index buffers.
pub struct Mesh {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
    /// Allocated vertex capacity (elements). When a recompile fits, the same
    /// buffer objects are re-written instead of replaced (MC keeps one VBO per
    /// `RenderSection` and calls `VertexBuffer.upload` into it).
    vertex_capacity: usize,
    /// Allocated index capacity (elements).
    index_capacity: usize,
}

/// Builder for constructing meshes on the CPU before uploading to GPU.
pub struct MeshBuilder {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshBuilder {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    pub fn with_capacity(vertex_count: usize, index_count: usize) -> Self {
        Self {
            vertices: Vec::with_capacity(vertex_count),
            indices: Vec::with_capacity(index_count),
        }
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
    }

    /// Upload the builder's data to the GPU.
    pub fn upload(&self, device: &wgpu::Device, label: &str) -> Mesh {
        self.upload_reuse(device, None, label, None)
    }

    /// Upload the builder's data to the GPU, reusing the old mesh's buffer
    /// objects when they are large enough (MC `VertexBuffer.upload` into the
    /// section's persistent VBO). `queue` is only used on the reuse path;
    /// pass `None` to always allocate fresh.
    pub fn upload_reuse(
        &self,
        device: &wgpu::Device,
        queue: Option<&wgpu::Queue>,
        label: &str,
        old: Option<Mesh>,
    ) -> Mesh {
        if let (Some(old), Some(queue)) = (old, queue) {
            if self.vertices.len() <= old.vertex_capacity
                && self.indices.len() <= old.index_capacity
            {
                if !self.vertices.is_empty() {
                    queue.write_buffer(
                        &old.vertex_buffer,
                        0,
                        bytemuck::cast_slice(&self.vertices),
                    );
                }
                if !self.indices.is_empty() {
                    queue.write_buffer(&old.index_buffer, 0, bytemuck::cast_slice(&self.indices));
                }
                return Mesh {
                    vertex_buffer: old.vertex_buffer,
                    index_buffer: old.index_buffer,
                    index_count: self.indices.len() as u32,
                    vertex_capacity: old.vertex_capacity,
                    index_capacity: old.index_capacity,
                };
            }
        }

        // First upload: create an empty COPY_DST buffer and write via the
        // queue's staging ring (`queue.write_buffer`). wgpu's
        // `create_buffer_init` maps the buffer on creation, which on a
        // discrete GPU allocates a per-buffer staging copy — several × slower
        // and it does NOT add COPY_DST (so the reuse path below would fail).
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("{}_vtx", label)),
            size: ((self.vertices.len() as u64 * std::mem::size_of::<Vertex>() as u64)
                .max(4)),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if let Some(queue) = queue {
            if !self.vertices.is_empty() {
                queue.write_buffer(&vertex_buffer, 0, bytemuck::cast_slice(&self.vertices));
            }
        } else {
            // No queue (headless/test): fall back to the mapped path.
            let v = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&format!("{}_vtx", label)),
                contents: bytemuck::cast_slice(&self.vertices),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
            return Mesh {
                vertex_buffer: v,
                index_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(&format!("{}_idx", label)),
                    contents: bytemuck::cast_slice(&self.indices),
                    usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                }),
                index_count: self.indices.len() as u32,
                vertex_capacity: self.vertices.len().max(1),
                index_capacity: self.indices.len().max(1),
            };
        }

        let index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("{}_idx", label)),
            size: (self.indices.len() as u64 * std::mem::size_of::<u32>() as u64).max(4),
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if !self.indices.is_empty() {
            queue.expect("queue present when vertices were written").write_buffer(
                &index_buffer,
                0,
                bytemuck::cast_slice(&self.indices),
            );
        }

        Mesh {
            vertex_buffer,
            index_buffer,
            index_count: self.indices.len() as u32,
            vertex_capacity: self.vertices.len().max(1),
            index_capacity: self.indices.len().max(1),
        }
    }
}

impl Default for MeshBuilder {
    fn default() -> Self {
        Self::new()
    }
}
