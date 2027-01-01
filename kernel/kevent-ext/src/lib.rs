//! K04: the kqueue surface libdispatch uses, for Tirol.
//!
//! `abi` is the public Darwin surface (`kevent64`, `kevent_qos`,
//! `kevent_id`, their flags and wire layouts). `engine` is the
//! kernel-internal event engine: descriptor, workq and workloop kqueues with
//! READ/WRITE, TIMER, USER and MACHPORT knotes, over F07's [`Files`] and a
//! [`Ports`] view of F04. `calls` decodes the three calls from user memory.
//! See README.md and SEMANTICS.md.
//!
//! [`Files`]: engine::Files
//! [`Ports`]: engine::Ports
#![no_std]
#![forbid(unsafe_code)]

pub mod abi;
pub mod calls;
pub mod engine;
#[cfg(any(test, feature = "std"))]
pub mod trace;
