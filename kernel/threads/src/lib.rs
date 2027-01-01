//! Tirol F03: thread state and a single-vCPU scheduler.
//!
//! - [`state`]: the per-thread CPU context the kernel saves on a switch: the
//!   A07 [`TrapFrame`](tirol_traps::TrapFrame), FP/SIMD registers and the two
//!   EL0 thread-pointer registers (TLS).
//! - [`sched`]: target-independent policy: fixed thread table with
//!   generation-checked ids, FIFO run queue, timer preemption, address-keyed
//!   wait/wake with an atomic value check, park permits, join, detach,
//!   deferred cancellation, thread exit and whole-process teardown with a
//!   resource ledger.
//! - [`user`]: the ulock compare done through a user-memory reader (A06
//!   `copy_in` in a task), so a bad address faults instead of reading
//!   kernel memory.
//! - `explore` (feature `std`, host only): a deterministic schedule explorer
//!   that runs small thread programs against [`sched::Scheduler`] under every
//!   timer-preemption placement up to a bound.
//! - `arch` (bare-metal only): FP/SIMD and TLS save/restore.
#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod sched;
pub mod state;
pub mod user;

#[cfg(any(test, feature = "std"))]
pub mod explore;

#[cfg(all(target_arch = "aarch64", target_os = "none"))]
pub mod arch;

#[cfg(test)]
mod tests;
