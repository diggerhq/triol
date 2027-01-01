//! Tirol IOSurface (Q06): shared pixel buffers for CoreAnimation and Metal.
//!
//! A surface is a K02 named memory entry plus its layout (planes, rows, pixel format), a
//! global id, a lock state and a seed. Every task that holds the surface has one shared
//! mapping of the entry, so a store in one task is the same byte in every other. Another
//! task reaches a surface by id (only when the surface is global) or through a Mach send
//! right to the surface's port (F04). `client` is the IOSurfaceRoot user-client selector
//! table the IOKit layer (K07) calls.
//!
//! `no_std`, `forbid(unsafe_code)`, no allocation, fixed tables.
#![no_std]
#![forbid(unsafe_code)]

pub mod abi;
pub mod client;
pub mod format;
pub mod root;

pub use format::{Layout, Plane};
pub use root::{Caller, Fail, Ret, Root, Spec};

/// `what` in `T0 UNSUPPORTED <launch> <what>` must match `[0-9a-z_]{1,32}`.
pub fn valid_tag(what: &str) -> bool {
    !what.is_empty()
        && what.len() <= 32
        && what
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_')
}
