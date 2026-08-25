//! Vegetation / feature decoration, ported 1:1 from the Minecraft 1.21.11
//! `Feature`/`PlacementModifier`/`applyBiomeDecoration` pipeline.
//!
//! The single-chunk entry point is [`decorator::decorate_chunk`], which runs the
//! full decoration pass against a 3×3 region of base-terrain columns and returns
//! every block write the pass produces (in world coordinates). Writes may fall
//! outside the chunk itself (tree canopies and grass spread cross chunk
//! boundaries); the caller decides which writes to keep.
//!
//! The integrated worldgen entry point is
//! [`decorator::generate_decorated_column`], which produces a chunk's final
//! column by merging its own decoration with the overflow from its eight
//! neighbors' passes.

pub mod blocks;
pub mod carver;
pub mod data;
pub mod decorator;
pub mod features;
pub mod ore;
pub mod placement;
pub mod provider;
pub mod region;
pub mod tree;

pub use decorator::{decorate_chunk, decorate_from_base, decorate_own, decorate_region, generate_decorated_column};
pub use region::{DecorWrite, DecorationRegion, HeightmapKind};
