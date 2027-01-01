//! K05: Darwin file-system semantics layered on F01's VFS (`tirol-vfs`).
//!
//! Original code; Darwin behaviour is modelled from public interface descriptions and
//! short observed facts only (A11). See README.md for the claim boundary and stubs.
#![cfg_attr(not(test), no_std)]

pub mod attr;
pub mod err;
pub mod fold;
pub mod fs;
pub mod fuse;
pub mod layout;
pub mod nfd;
pub mod run;
pub mod script;
pub mod share;
pub mod statfs;
pub mod virtiofs;
pub mod xattr;

pub use err::{Errno, Error, Result};
pub use fs::{Case, DProc, DarwinFs, PathBuf, VolInfo};
