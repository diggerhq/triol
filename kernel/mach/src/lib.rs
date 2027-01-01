//! Tirol F04: Mach ports and IPC.
//!
//! Per-task port name spaces with send, receive, send-once and dead names; ports with
//! bounded queues; `mach_msg` transfer of header and descriptor rights; and the five
//! traps that reach them. `no_std`, `forbid(unsafe_code)`, no allocation, fixed tables.
#![no_std]
#![forbid(unsafe_code)]

pub mod abi;
pub mod ipc;
pub mod msg;
pub mod trap;

pub use ipc::{Ipc, MsgErr, Right, TaskId, MAX_KMSGS, MAX_NAMES, MAX_PORTS, MAX_TASKS};
pub use trap::Trap;

/// Requests outside the v0 model. The kernel reports these as
/// `T0 UNSUPPORTED <launch> <what>`; `what` matches `[0-9a-z_]{1,32}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsup {
    /// Mach trap index with no handler (`mach_<n>`).
    Trap(u32),
    /// x16 is not a sign-extended negative 32-bit value (`mach_nr`).
    Selector,
    /// Message sent to a kernel object port; needs F05 (`mach_kobject_msg`).
    KobjectMsg,
    /// mach_msg option bits outside SEND, RCV and their TIMEOUTs (`mach_msg_option`).
    MsgOption,
    /// A voucher right in the header (`mach_voucher`); vouchers are kernel objects.
    Voucher,
}

impl core::fmt::Display for Unsup {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Unsup::Trap(n) => write!(f, "mach_{n}"),
            Unsup::Selector => f.write_str("mach_nr"),
            Unsup::KobjectMsg => f.write_str("mach_kobject_msg"),
            Unsup::MsgOption => f.write_str("mach_msg_option"),
            Unsup::Voucher => f.write_str("mach_voucher"),
        }
    }
}
