//! LAN multiplayer networking — mirrors MC's `net.minecraft.network`.
//!
//! Submodules:
//! - [`protocol`]: connection phases + packet enums (MC packet semantics).
//! - [`codec`]: length-prefixed binary framing over a byte stream.
//! - [`transport`]: server-side TCP listener + per-connection phase machine.

pub mod codec;
pub mod lan;
pub mod protocol;
pub mod transport;
