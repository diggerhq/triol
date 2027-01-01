//! F07: event queues and asynchronous I/O for Tirol.
//!
//! `abi` is the public Darwin surface (kqueue, kevent, poll: numbers,
//! constants, wire layouts). `events` is the kernel-internal hub that
//! implements it over a file layer ([`events::Files`]) and a scheduler the
//! caller drives (block/wake by [`events::WaitId`]). See README.md for what
//! is public behavior and what is an internal convention.
#![no_std]

pub mod abi;
pub mod events;
#[cfg(any(test, feature = "std"))]
pub mod trace;
