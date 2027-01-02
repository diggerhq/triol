//! Tirol launchd: PID 1's bootstrap server, job loader and `launchctl` subset.
//!
//! Original Rust modelled on launchd-842.92.1 (Apache-2.0), which is pinned as a
//! reference in `third_party/launchd-842` (see README.md for the differences).
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod job;
pub mod launchctl;
pub mod launchd;
pub mod plist;
