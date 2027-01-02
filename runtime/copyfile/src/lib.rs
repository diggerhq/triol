//! L13: copyfile(3), removefile(3) and ditto-style tree helpers for Tirol's libSystem.
//!
//! Original Rust, `no_std` with `alloc`. Every file-system call goes through [`sys::Sys`], the
//! slice of libSystem these routines need; the `k05` feature implements it over K05's
//! `tirol-vfs-darwin` so the host tests run against Tirol's own Darwin semantics.
//!
//! Entry points or options Tirol does not implement return [`sys::Error::Unsupported`] with a
//! name matching `[0-9a-z_]{1,32}` and call [`sys::Sys::unsupported`], which a guest routes to a
//! `T0 UNSUPPORTED <launch> <what>` record. They never report success.

#![no_std]
extern crate alloc;

pub mod appledouble;
pub mod copy;
pub mod ditto;
pub mod flags;
pub mod remove;
pub mod sys;

#[cfg(feature = "k05")]
pub mod k05;

pub use copy::{copyfile, fcopyfile, State};
pub use remove::{removefile, RemoveState};
pub use sys::{Error, Result, Sys};
