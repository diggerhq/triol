//! Tirol guest compositor (ticket X01).
//!
//! `no_std` + `alloc` so the same core runs in the Tirol guest and in host
//! tests. The `host` feature adds a Linux adapter (Unix socket, SCM_RIGHTS,
//! mmap) used by `tirol-compositor-host` to drive the core with a real
//! libwayland client.
#![cfg_attr(not(any(test, feature = "host")), no_std)]

extern crate alloc;

pub mod fb;
pub mod region;
pub mod scene;
pub mod script;
pub mod server;
pub mod wire;

#[cfg(feature = "host")]
pub mod host;

#[cfg(test)]
mod testutil;
