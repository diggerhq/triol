//! Tirol's notification and pasteboard daemons (Y03): `notifyd` (libnotify's server),
//! `distnoted` (the distributed notification center) and `pboard` (the pasteboard
//! server), each a Mach service checked in with launchd.
//!
//! Original Rust, `no_std` with `alloc`, no unsafe code. Each server is a state machine
//! driven by `serve_one`, which receives one request on its service port through the
//! `Host` (F04 Mach traps in the guest and in host tests), answers it and delivers any
//! notifications. See README.md for the wire formats and the divergences from macOS.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod client;
pub mod distnoted;
pub mod host;
pub mod mig;
pub mod notifyd;
pub mod pboard;
pub mod wire;
