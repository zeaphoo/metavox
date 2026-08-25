//! Math type aliases. Uses glam under the hood.
//!
//! We alias glam types to keep the option of swapping later (e.g. nalgebra)
//! and to match Minecraft's coordinate conventions.

use glam::{DVec3, IVec3, Mat4, Quat, Vec2, Vec3, Vec4};

// --- Vectors ---
pub type Vec2f = Vec2;
pub type Vec3f = Vec3;
pub type Vec4f = Vec4;
pub type Vec3i = IVec3;
pub type Vec3d = DVec3;

// --- Matrix ---
pub type Mat4f = Mat4;

// --- Quaternion ---
pub type Quatf = Quat;

// --- Minecraft coordinate conventions ---
/// Y-up convention: +Y is up, +X is east, +Z is south
pub const UP: Vec3f = Vec3::Y;
pub const DOWN: Vec3f = Vec3::NEG_Y;
pub const NORTH: Vec3f = Vec3::NEG_Z;
pub const SOUTH: Vec3f = Vec3::Z;
pub const EAST: Vec3f = Vec3::X;
pub const WEST: Vec3f = Vec3::NEG_X;
