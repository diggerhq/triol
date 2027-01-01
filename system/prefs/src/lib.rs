//! Tirol Y02: the preferences daemon (a cfprefsd equivalent) and its client half.
//!
//! - `plist`: property-list values and an original `bplist00` codec (the on-disk format).
//! - `domain`: preference domains (application or any-application, current or any user,
//!   current or any host), their file paths and the CFPreferences search list.
//! - `store`: the daemon core: authoritative domain dictionaries, key-level writes applied
//!   in arrival order with per-domain generations, synchronize (merge, atomic write),
//!   observers. Managed (forced) preferences are off.
//! - `proto`: the Tirol v0 Mach message protocol between clients and the daemon.
//! - `server`: serving `proto` over any `tirol_mig::Mach` (guest traps, or F04's trap
//!   layer in host tests).
//! - `client`: what CoreFoundation's CFPreferences calls (R03 links this): per-domain
//!   caches, writes, synchronize, change notifications.
//!
//! `no_std` + `alloc`, `forbid(unsafe_code)`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod client;
pub mod domain;
pub mod fs;
pub mod plist;
pub mod proto;
pub mod server;
pub mod store;

pub use domain::{Domain, Host, User};
pub use plist::Value;
