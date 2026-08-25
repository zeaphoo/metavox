//! Camera uniforms — view and projection matrices.
//!
//! Maps to `net.minecraft.client.Camera` / `GameRenderer` matrix management.

use glam::Mat4;
use metavox_core::math::Vec3f;

/// Uniform buffer data uploaded to the GPU each frame.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    pub position: [f32; 4],
    pub fog_color: [f32; 4],
    /// x = fog start, y = fog end, zw = padding
    pub fog_params: [f32; 4],
}

/// Camera state on the CPU side.
pub struct Camera {
    pub position: Vec3f,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub fov: f32,
    pub aspect: f32,

    /// Orientation used to build the view matrix. Normally tracks `yaw`/`pitch`
    /// (the true look direction, also used for movement), but third-person-front
    /// overrides it to face back toward the player without touching `yaw`/`pitch`.
    view_yaw: f32,
    view_pitch: f32,

    /// MC GameRenderer nausea/portal warp, applied between projection and
    /// view (`Proj * effect * View`). Identity when no effect is active.
    screen_effect: Mat4,

    /// MC `bobHurt`/`bobView` applied in camera space between projection
    /// and view (`Proj * effect * offset * View`); the hand pass receives
    /// the same matrix so the hands stay fixed while the world bobs.
    view_offset: Mat4,

    uniform: CameraUniform,
    buffer: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    pub bind_group_layout: wgpu::BindGroupLayout,

    dirty: bool,
}

impl Camera {
    pub fn new(device: &wgpu::Device, aspect: f32) -> Self {
        let position = Vec3f::new(8.0, 24.0, -24.0);
        let yaw = 0.0f32;
        let pitch = -20.0f32;
        let fov = 70.0f32;

        let bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("camera_bgl"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera_uniform"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera_bg"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });

        let mut camera = Self {
            position,
            yaw,
            pitch,
            roll: 0.0,
            fov,
            aspect,
            view_yaw: yaw,
            view_pitch: pitch,
            screen_effect: Mat4::IDENTITY,
            view_offset: Mat4::IDENTITY,
            uniform: CameraUniform {
                view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                position: [0.0; 4],
                fog_color: [0.4, 0.6, 1.0, 1.0],
                fog_params: [0.0, 1000.0, 0.0, 0.0],
            },
            buffer,
            bind_group,
            bind_group_layout,
            dirty: true,
        };
        camera.update_uniform();
        camera
    }

    /// MC GameRenderer screen warp (nausea/portal) applied to the
    /// projection. Pass `Mat4::IDENTITY` to clear.
    pub fn set_screen_effect(&mut self, m: Mat4) {
        self.screen_effect = m;
        self.dirty = true;
    }

    /// MC `bobHurt`/`bobView` camera-space transform (identity to clear).
    pub fn set_view_offset(&mut self, m: Mat4) {
        if self.view_offset != m {
            self.view_offset = m;
            self.dirty = true;
        }
    }

    /// Set fog parameters (marks uniform dirty for next flush).
    pub fn set_fog(&mut self, color: [f32; 4], start: f32, end: f32) {
        self.uniform.fog_color = color;
        self.uniform.fog_params = [start, end, 0.0, 0.0];
        self.dirty = true;
    }

    /// Force uniform re-upload on next flush (call after direct position/roll changes).
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    // ── Input ──────────────────────────────────────────────────────

    /// Rotate the camera by the given yaw/pitch deltas (in degrees).
    pub fn rotate(&mut self, dyaw: f32, dpitch: f32) {
        const SENSITIVITY: f32 = 0.15;
        self.yaw = (self.yaw + dyaw * SENSITIVITY) % 360.0;
        self.pitch = (self.pitch + dpitch * SENSITIVITY).clamp(-89.0, 89.0);
        self.view_yaw = self.yaw;
        self.view_pitch = self.pitch;
        self.dirty = true;
    }

    /// Override the rendered view orientation without changing the true look
    /// direction (`yaw`/`pitch`) used for movement. MC's third-person-front camera
    /// faces back toward the player while movement still follows the player yaw.
    pub fn set_view_orientation(&mut self, yaw: f32, pitch: f32) {
        self.view_yaw = yaw;
        self.view_pitch = pitch;
        self.dirty = true;
    }

    /// Move the camera relative to its current orientation.
    pub fn move_relative(&mut self, forward: f32, right: f32, up: f32) {
        let fwd = self.forward();
        let rgt = fwd.cross(Vec3f::Y).normalize();
        self.position += fwd * forward + rgt * right + Vec3f::Y * up;
        self.dirty = true;
    }

    // ── GPU upload ─────────────────────────────────────────────────

    /// Upload the uniform to the GPU if it has changed.
    pub fn flush(&mut self, queue: &wgpu::Queue) {
        if self.dirty {
            self.update_uniform();
            queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&self.uniform));
            self.dirty = false;
        }
    }

    pub fn update_aspect(&mut self, queue: &wgpu::Queue, aspect: f32) {
        self.aspect = aspect;
        self.update_uniform();
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&self.uniform));
        self.dirty = false;
    }

    // ── Internal ───────────────────────────────────────────────────

    fn update_uniform(&mut self) {
        let fwd = self.view_forward();
        let up = if self.roll.abs() > 0.001 {
            let roll_rad = self.roll.to_radians();
            let right = fwd.cross(Vec3f::Y).normalize();
            Vec3f::Y * roll_rad.cos() + right * roll_rad.sin()
        } else {
            Vec3f::Y
        };
        let view = Mat4::look_at_rh(self.position, self.position + fwd, up);
        let proj = Mat4::perspective_rh(self.fov.to_radians(), self.aspect, 0.1, 1000.0);
        self.uniform.view_proj =
            (proj * self.screen_effect * self.view_offset * view).to_cols_array_2d();
        self.uniform.position = [self.position.x, self.position.y, self.position.z, 1.0];
    }

    pub fn forward(&self) -> Vec3f {
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let (sp, cp) = self.pitch.to_radians().sin_cos();
        Vec3f::new(-sy * cp, sp, cy * cp)
    }

    /// Forward vector for the rendered view (may differ from `forward()` in
    /// third-person-front).
    fn view_forward(&self) -> Vec3f {
        let (sy, cy) = self.view_yaw.to_radians().sin_cos();
        let (sp, cp) = self.view_pitch.to_radians().sin_cos();
        Vec3f::new(-sy * cp, sp, cy * cp)
    }

    /// The current view-projection matrix (as last uploaded to the GPU).
    pub fn view_proj(&self) -> Mat4 {
        Mat4::from_cols_array_2d(&self.uniform.view_proj)
    }
}
