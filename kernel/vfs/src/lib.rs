//! Tirol F01: local file and descriptor semantics.
//!
//! A small in-memory filesystem with Darwin-shaped results: byte-accurate reads and writes,
//! open file descriptions shared by `dup`, lowest-free descriptors, `struct stat` bytes for
//! arm64, seek, rename, links and the errno each path error gives on the reference Mac.
//! `no_std`, no allocation, no unsafe code, no host access.
#![no_std]
#![forbid(unsafe_code)]

pub mod consts;
pub mod errno;
pub mod stat;
mod vfs;

pub use errno::{Errno, Error, Result};
pub use stat::{Stat, STAT_SIZE};
pub use vfs::{Kind, NodeId, Proc, Slot, Vfs, ROOT, ROOT_INO};
