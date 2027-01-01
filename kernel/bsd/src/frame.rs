//! A07 v0 trap frame: `repr(C)`, 34 u64 words: x0..x30, sp_el0, elr_el1, spsr_el1.
//! ESR_EL1 and FAR_EL1 travel separately as [`Diagnostics`].
//!
//! Until the coordinator publishes shared types this is a local copy of the contract
//! shape; the offset constants below are asserted in tests and must match A07's assembly.

/// Number of u64 words in the frame.
pub const WORDS: usize = 34;
pub const SP_EL0: usize = 31;
pub const ELR_EL1: usize = 32;
pub const SPSR_EL1: usize = 33;
/// PSTATE.C (SPSR bit 29), A02 fact `bsd.err.cf_bit`.
pub const SPSR_C: u64 = 1 << 29;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrapFrame {
    pub w: [u64; WORDS],
}

/// Exception syndrome and fault address, saved apart from the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Diagnostics {
    pub esr: u64,
    pub far: u64,
}

impl Default for TrapFrame {
    fn default() -> Self {
        TrapFrame { w: [0; WORDS] }
    }
}

impl TrapFrame {
    /// General register x`n` (n <= 30).
    pub fn x(&self, n: usize) -> u64 {
        assert!(n <= 30);
        self.w[n]
    }
    pub fn set_x(&mut self, n: usize, v: u64) {
        assert!(n <= 30);
        self.w[n] = v;
    }
    pub fn pc(&self) -> u64 {
        self.w[ELR_EL1]
    }
    pub fn spsr(&self) -> u64 {
        self.w[SPSR_EL1]
    }
    pub fn carry(&self) -> bool {
        self.w[SPSR_EL1] & SPSR_C != 0
    }

    /// Success: C clear, x0 = value, x1 = 0 (A02 `bsd.err.carry_clear`, `bsd.ok.result`).
    /// The PC is not touched: ELR_EL1 already holds the instruction after the SVC.
    pub fn set_ok(&mut self, value: u64) {
        self.w[SPSR_EL1] &= !SPSR_C;
        self.w[0] = value;
        self.w[1] = 0;
    }

    /// Failure: C set, x0 = positive errno, x1 = 0 (A02 `bsd.err.carry_set`).
    /// Never -1: that is the C library's convention, not the kernel's.
    pub fn set_err(&mut self, errno: u64) {
        self.w[SPSR_EL1] |= SPSR_C;
        self.w[0] = errno;
        self.w[1] = 0;
    }
}
