//! B05: the task launcher. Turns a validated A05 [`SegmentPlan`] into a new owned A06
//! address space and a fresh A07 user frame for the v0 synthetic challenge convention.
//!
//! The launcher never trusts the plan alone: [`check`] re-validates every region against
//! the real window, granule, reserved pages and allocation budget before anything is
//! mapped. Any failure after the address space exists destroys it, so no frame or ASID
//! outlives a failed launch. It never touches page tables: the A06 [`HwSink`] and
//! [`PhysMem`] adapters (B01 in the guest, test doubles on the host) do.
#![no_std]
#![forbid(unsafe_code)]

mod backend;
mod check;
mod handles;
mod launch;

pub use backend::{Backend, A06, B01};
pub use check::{check, check_segments, Reject};
pub use handles::{Handle, Handles, HANDLES};
pub use launch::{launch, Exit, Task};

pub use tirol_image::{Segment, SegmentPlan};
pub use tirol_memory::{FrameSource, Granule, HwSink, Layout, PhysMem};
pub use tirol_traps::TrapFrame;

/// Bytes of the v0 synthetic challenge; x1 holds this value at entry.
pub const CHALLENGE_LEN: usize = 16;

/// Where the launcher puts what the file does not describe. Every address is a user VA.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    /// Half-open user window of the new address space.
    pub window: Layout,
    /// Initial SP: the exclusive top of the single stack page. Page aligned (so 16-byte
    /// aligned). The page below the stack page is a guard page and is never backed.
    pub stack_top: u64,
    /// Page holding the read-only challenge at its first byte; x0 points here.
    pub challenge_va: u64,
    /// Allocation budget in pages for the whole launch (segments, stack and challenge).
    pub max_pages: usize,
}

impl Config {
    /// v0 layout for 16 KiB pages: 47-bit window above the null page, stack and challenge
    /// at the top, far from the A04 fixture's text at 0x1_0000_0000.
    pub const V0: Config = Config {
        window: Layout {
            lo: 0x4000,
            hi: 1 << 47,
        },
        stack_top: 0x7fff_ffff_0000,
        challenge_va: 0x7fff_fff0_0000,
        max_pages: 64,
    };
}

/// Launch stage at which an A06 operation failed, for diagnostics and rollback tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Space,
    /// Mapping segment `n` (zeroed frames).
    Map(u8),
    /// Copying segment `n`'s file bytes into its private frames.
    Load(u8),
    Stack,
    Guard,
    Challenge,
    /// Setting segment `n` to its final initial protection.
    Protect(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The plan, image or configuration failed the launcher's own checks; nothing was allocated.
    Rejected(Reject),
    /// An A06 operation failed; every frame and the ASID were returned before this was reported.
    Memory {
        step: Step,
        err: tirol_memory::Error,
    },
    /// Rollback itself failed after `step`: resources may have leaked. Treat as fatal.
    Rollback {
        step: Step,
        err: tirol_memory::Error,
    },
}

pub type Result<T> = core::result::Result<T, Error>;
