//! K07: a minimal IOKit for Tirol. A fixed IORegistry (platform expert, display, HID,
//! GPU and audio nodes), the registry and matching routines of the `iokit` MIG
//! subsystem, and one user client (display mode). No Apple kexts, no Apple classes.
//!
//! - [`registry`]: the device tree and its properties.
//! - [`osser`]: OSSerializeBinary reader and writer.
//! - [`matching`]: matching dictionaries.
//! - [`server`]: the kernel-object server for IOKit names.
//! - [`userclient`]: user-client types and selectors.
//! - [`client`]: request builders and reply readers, the guest-side counterpart (what
//!   IOKitLib would send), used by tests and the QEMU harness.
#![no_std]
#![forbid(unsafe_code)]

pub mod client;
pub mod matching;
pub mod osser;
pub mod registry;
pub mod server;
pub mod userclient;
pub mod what;
pub mod wire;

pub use server::{Env, Handled, SendErr, Server};
pub use what::What;
