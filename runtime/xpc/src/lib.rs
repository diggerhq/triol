//! Tirol's XPC layer (L14): the XPC object model, the `@XPC` v5 wire format, and
//! connections over Mach messages and the bootstrap server (F05, later Y01 launchd).
//!
//! Original code. The wire format and the connection protocol (check-in message carrying
//! a receive right and a send right, message ids, port grouping by disposition) follow
//! the pinned Darling libxpc import in `third_party/darling-libxpc` (GPL-3.0-or-later),
//! which is read as the reference, not translated. See README.md and PROVENANCE.json.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod codec;
pub mod conn;
pub mod msg;
pub mod object;
pub mod service;
pub mod unsupported;
pub mod wire;

pub use conn::{Connection, Event, Listener, XpcError};
pub use object::Object;
