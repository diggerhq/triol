//! Tirol desktop shell (ticket X03).
//!
//! `no_std` + `alloc`, so the same core runs in the guest harness and in host
//! tests. The shell owns the desktop chrome: a launcher rail on the left, a
//! global menu bar host on top, an app switcher overlay, a file panel and a
//! notifications area. Apps and their windows live behind [`host::WindowHost`],
//! the narrow interface the shell needs from the compositor (X01). The shell
//! keeps its own view of which apps run; the host is the ground truth, and the
//! grader (`check.py`) compares the two.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod apps;
pub mod draw;
pub mod host;
pub mod input;
pub mod launcher;
pub mod layout;
pub mod records;
pub mod shell;

pub use shell::Shell;
