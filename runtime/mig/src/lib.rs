//! Tirol F05: Mach RPC (MIG) codec and services.
//!
//! `wire` pins the interface facts; `codec` is a bounded MIG request/reply codec;
//! `bootstrap` is the first service (name check-in and look-up); `port` runs a server
//! over any `Mach` implementation (the guest's traps, or F04's trap layer in host tests).
//! `no_std`, `forbid(unsafe_code)`, no allocation, fixed tables.
#![no_std]
#![forbid(unsafe_code)]

pub mod bootstrap;
pub mod codec;
pub mod port;
pub mod wire;

pub use bootstrap::Server;
pub use codec::{Carried, Outcome, Request};
pub use port::Mach;
