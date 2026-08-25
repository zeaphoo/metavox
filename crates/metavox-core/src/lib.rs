//! metavox-core: Fundamental types and data structures shared across all crates.
//!
//! This crate provides the building blocks that map to Minecraft's world model:
//! - Math types (re-exported from glam)
//! - Block/Item identifiers
//! - Spatial primitives (AABB, Direction)
//!
//! No GPU or IO dependencies — pure data.

pub mod aabb;
pub mod advancement;
pub mod behavior;
pub mod block;
pub mod block_entity;
pub mod component;
pub mod direction;
pub mod enchant;
pub mod fire;
pub mod fuel;
pub mod fluid;
pub mod furnace;
pub mod item;
pub mod item_behavior;
pub mod item_beh_armor;
pub mod item_beh_bucket;
pub mod item_beh_combat;
pub mod item_beh_consumables;
pub mod item_beh_food;
pub mod item_beh_interact;
pub mod item_beh_spawn;
pub mod item_beh_tools;
pub mod item_beh_utility;
pub mod light;
pub mod map;
pub mod map_color;
pub mod math;
pub mod piston;
pub mod potion;
pub mod properties;
pub mod recipe;
pub mod redstone;
pub mod registry;
pub mod scoreboard;
pub mod state;
pub mod tags;
pub mod tick;
pub mod trading;
pub mod world_border;

// Re-export glam for convenience
pub use glam;
