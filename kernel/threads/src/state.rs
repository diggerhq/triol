//! Per-thread CPU state saved across a context switch.
//!
//! Integer state is the A07 trap frame (contract v0). The FP/SIMD block and
//! the TLS registers are F03's own layout, fixed here and asserted below so the
//! assembly in `arch` and these types cannot drift apart.

use core::mem::{align_of, offset_of, size_of};
use tirol_traps::TrapFrame;

/// V0..V31 (128 bits each), then FPCR and FPSR. 528 bytes, 16-aligned.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FpState {
    pub v: [u128; 32],
    pub fpcr: u64,
    pub fpsr: u64,
}

pub const FP_OFF_FPCR: usize = 512;
pub const FP_OFF_FPSR: usize = 520;
pub const FP_SIZE: usize = 528;

/// EL0 thread pointers. Darwin arm64 user code reads its thread pointer from
/// TPIDRRO_EL0 (read-only at EL0); TPIDR_EL0 is user-writable. Both are per
/// thread and both are switched.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TlsState {
    pub tpidr_el0: u64,
    pub tpidrro_el0: u64,
}

pub const TLS_OFF_TPIDR: usize = 0;
pub const TLS_OFF_TPIDRRO: usize = 8;

/// Everything a suspended user thread needs to resume.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadContext {
    pub frame: TrapFrame,
    pub fp: FpState,
    pub tls: TlsState,
}

pub const CTX_OFF_FRAME: usize = 0;
pub const CTX_OFF_FP: usize = 272;
pub const CTX_OFF_TLS: usize = 800;
pub const CTX_SIZE: usize = 816;

const _: () = {
    assert!(size_of::<FpState>() == FP_SIZE && align_of::<FpState>() == 16);
    assert!(offset_of!(FpState, fpcr) == FP_OFF_FPCR);
    assert!(offset_of!(FpState, fpsr) == FP_OFF_FPSR);
    assert!(offset_of!(TlsState, tpidr_el0) == TLS_OFF_TPIDR);
    assert!(offset_of!(TlsState, tpidrro_el0) == TLS_OFF_TPIDRRO);
    assert!(offset_of!(ThreadContext, frame) == CTX_OFF_FRAME);
    assert!(offset_of!(ThreadContext, fp) == CTX_OFF_FP);
    assert!(offset_of!(ThreadContext, tls) == CTX_OFF_TLS);
    assert!(size_of::<ThreadContext>() == CTX_SIZE && align_of::<ThreadContext>() == 16);
};

impl FpState {
    /// Architectural reset-like state for a new thread: all zero, default
    /// rounding, no flags.
    pub const ZERO: Self = Self {
        v: [0; 32],
        fpcr: 0,
        fpsr: 0,
    };
}

impl ThreadContext {
    /// A new EL0 thread at `pc` with stack `sp`. The SPSR comes from the trap
    /// layer (kernel-owned, contract v0); FP state is zero.
    pub fn new_user(pc: u64, sp: u64, tls: TlsState) -> Self {
        Self {
            frame: TrapFrame::new_user(pc, sp),
            fp: FpState::ZERO,
            tls,
        }
    }

    /// The first thread of a launched task: the launcher's entry frame taken
    /// as is (B05 `Task::frame`), FP/SIMD zero, TLS zero until user space
    /// sets its thread pointer.
    pub fn from_entry(frame: TrapFrame) -> Self {
        Self {
            frame,
            fp: FpState::ZERO,
            tls: TlsState::default(),
        }
    }
}
