//! L02-2: dyld image search paths.
//!
//! A pure resolver that L02's guest dyld consumes. Given a read-only image store (files and
//! symlinks), a profile and the process environment, it decides which file each load path names:
//! `@executable_path`, `@loader_path`, `@rpath` (the LC_RPATH stack from the requesting image back
//! to the main executable), the `DYLD_*` variables the profile allows, framework and
//! versioned-framework lookup, and install-name compatibility-version checks. Failures use dyld's
//! error classes (`Library not loaded` with its tried list, `no LC_RPATH's found`,
//! `Incompatible library version`).
//!
//! The library never touches a host file system and never maps memory. No `unsafe`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod image;
pub mod macho;
pub mod path;
pub mod resolve;
pub mod store;
pub mod version;

pub use image::{Dep, DepKind, FileKind, ImageInfo};
pub use resolve::{launch, Error, Link, Loaded, Origin, Profile, Reason, Session, Settings, Tried};
pub use store::{Entry, MemStore, Node, Store};
pub use version::Version;
