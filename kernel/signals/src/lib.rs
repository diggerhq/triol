//! K03: BSD signals and Mach exceptions for Tirol (Darwin arm64 user ABI).
//!
//! `no_std`, no allocation, no unsafe code, no dependencies. The crate is a model the
//! kernel drives from its trap path:
//!
//! - [`proc::Proc`] holds one process's signal actions and each thread's mask, pending
//!   set and alternate stack; [`proc::Proc::deliver`] builds the Darwin signal frame
//!   (siginfo, ucontext, mcontext64) and [`proc::Proc::sigreturn`] takes it back.
//! - [`sys::syscall`] serves sigaction, sigprocmask, __pthread_sigmask, sigpending,
//!   sigaltstack, kill, __pthread_kill, setitimer(ITIMER_REAL), sigsuspend, sigreturn.
//! - [`exc`] keeps the thread, task and host exception port tables, triages an
//!   exception across them, encodes `(mach_)exception_raise` and decodes replies, serves
//!   the three `*_set_exception_ports` MIG requests and maps exceptions to signals.
//! - [`crash`] formats the crash-report record written to the log.
//!
//! Port rights and process lookup belong to F04 and F06; the kernel glue binds them
//! through [`env::Env`] and opaque port handles.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod abi;
pub mod crash;
pub mod env;
pub mod exc;
pub mod layout;
pub mod proc;
pub mod sys;

/// User registers as A07's trap frame carries them (x0..x30, SP_EL0, ELR_EL1, SPSR_EL1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Regs {
    pub x: [u64; 31],
    pub sp: u64,
    pub pc: u64,
    pub cpsr: u64,
}

/// NZCV bits user code may set; the C flag is the A02 syscall error flag.
pub const CPSR_NZCV: u64 = 0xf000_0000;
pub const CPSR_C: u64 = 1 << 29;

impl Regs {
    pub fn ok(&mut self, v: u64) {
        self.x[0] = v;
        self.cpsr &= !CPSR_C;
    }
    pub fn err(&mut self, errno: i32) {
        self.x[0] = errno as u64;
        self.cpsr |= CPSR_C;
    }
}

/// User memory as the kernel sees it for one task. `false` means the copy faulted
/// (EFAULT); nothing is partially promised.
pub trait UserMem {
    fn read(&mut self, va: u64, buf: &mut [u8]) -> bool;
    fn write(&mut self, va: u64, data: &[u8]) -> bool;
}
