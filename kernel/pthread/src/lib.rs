//! Tirol K01: the pthread kernel interface of Darwin arm64.
//!
//! - [`abi`]: call numbers, flags and layouts, with their sources.
//! - [`env`]: what K01 needs from the scheduler (F03), ports (F04) and the
//!   address space (A06/B01), as traits.
//! - [`process`]: per-process state and the calls: `bsdthread_register`,
//!   `bsdthread_create`, `bsdthread_terminate`, `thread_selfid`, TSD base in
//!   TPIDRRO_EL0, `ulock_wait`/`ulock_wait2`/`ulock_wake`, `workq_open`,
//!   `workq_kernreturn` with a first thread-request policy. Unserved pthread
//!   neighbours return ENOSYS and report UNSUPPORTED.
//! - [`stubs`]: stand-ins for F03 and F04 until they merge.
//! - `model` (feature `std`): a seeded single-vCPU host model that runs
//!   small multi-threaded user programs against the real calls.
#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod abi;
pub mod env;
pub mod process;
pub mod stubs;

#[cfg(any(test, feature = "std"))]
pub mod model;

#[cfg(test)]
mod tests;
