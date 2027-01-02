//! Tirol U19: ServiceManagement.
//!
//! `SMAppService` (mainApp, loginItem, agent, daemon: register, unregister, status) and the
//! legacy `SMLoginItemSetEnabled`, backed by launchd jobs (Y01) and bundle lookup (Y04)
//! through the small interfaces in [`iface`]. Registrations live in a versioned store on the
//! guest file system and are replayed into launchd at boot and login, so they survive a
//! session restart. Any other ServiceManagement symbol traps as
//! `T0 UNSUPPORTED <launch> sm_<name>`.
//!
//! `no_std` + `alloc`, no unsafe code.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod iface;
pub mod plist;
pub mod sm;
pub mod store;
pub mod symbols;

pub use iface::{Bundle, Bundles, Domain, Fs, JobSpec, LaunchdError, LaunchdJobs, Trap};
pub use sm::{Replay, Service, ServiceManagement, SmError, Status, DB_PATH};
