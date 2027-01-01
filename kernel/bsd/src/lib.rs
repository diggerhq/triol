//! Tirol B02: the first three Darwin BSD calls (exit 1, write 4, getpid 20) behind a
//! typed trap decoder. `no_std`, no unsafe code, no allocation.
//!
//! Layers, each usable alone:
//! - [`frame`]: the A07 v0 trap frame (34 u64 words) and the carry flag.
//! - [`decode`]: ESR_EL1 + frame -> [`decode::Request`]. No syscall logic.
//! - [`task`]: typed task state (PID, run state, descriptor table).
//! - [`calls`]: executes a request against a task, a user address space and output sinks.
//! - [`serial`]: the T0 serial sink (`DATA` / `EXIT` / `UNSUPPORTED` records).
#![no_std]
#![forbid(unsafe_code)]

pub mod calls;
pub mod decode;
pub mod frame;
pub mod serial;
pub mod task;

pub use calls::{dispatch, handle_svc, Outcome, Output, Panic};
pub use decode::{decode, Request, Trap, Unsupported};
pub use frame::{Diagnostics, TrapFrame};
pub use task::{Descriptor, Pid, RunState, Stream, Task};

/// Darwin errno values (A02 facts `errno.*`, XNU `bsd/sys/errno.h`). Not Linux numbers.
pub mod errno {
    pub const EBADF: u64 = 9;
    pub const EFAULT: u64 = 14;
    pub const EINVAL: u64 = 22;
    pub const ENOSYS: u64 = 78;
}

/// BSD call numbers used by v0 (A02 facts `bsd.nr.*`, `syn.*`).
pub mod nr {
    pub const EXIT: u64 = 1;
    pub const WRITE: u64 = 4;
    pub const GETPID: u64 = 20;
    /// `x16 == 0`: indirect syscall (number in x0). Not supported in v0.
    pub const INDIRECT: u64 = 0;
    /// Low 32 bits of x16 equal to this select the machdep (platform) call.
    pub const MACHDEP: u64 = 0x8000_0000;
}
