//! Saved CPU context (contract v0, A07 row) and separate exception diagnostics.
//!
//! The layout is fixed by `docs/contracts.md`: 34 little-endian u64 words in the
//! order x0..x30, sp_el0, elr_el1, spsr_el1. ESR_EL1 and FAR_EL1 are not part of
//! the frame; they live in [`ExceptionInfo`], which the entry path stores directly
//! after the frame on the kernel stack.

use core::mem::{align_of, offset_of, size_of};

/// Number of u64 words in [`TrapFrame`].
pub const FRAME_WORDS: usize = 34;
/// Byte size of [`TrapFrame`].
pub const FRAME_SIZE: usize = FRAME_WORDS * 8;
/// Byte offset of `x[n]` is `8 * n`.
pub const OFF_X0: usize = 0;
pub const OFF_X30: usize = 30 * 8;
pub const OFF_SP_EL0: usize = 31 * 8;
pub const OFF_ELR_EL1: usize = 32 * 8;
pub const OFF_SPSR_EL1: usize = 33 * 8;

/// Byte offsets inside [`ExceptionInfo`].
pub const INFO_OFF_ESR: usize = 0;
pub const INFO_OFF_FAR: usize = 8;
pub const INFO_OFF_VECTOR: usize = 16;
pub const INFO_OFF_SP_EL1: usize = 24;
pub const INFO_SIZE: usize = 32;

/// Byte offset of [`ExceptionInfo`] inside [`TrapContext`].
pub const CTX_OFF_INFO: usize = FRAME_SIZE;
/// Byte size of the block the entry path reserves on the kernel stack.
pub const CTX_SIZE: usize = FRAME_SIZE + INFO_SIZE;

/// SPSR_EL1.M[4:0] field. 0b00000 is EL0t in AArch64 state.
pub const SPSR_MODE_MASK: u64 = 0x1f;
/// SPSR_EL1 N, Z, C and V flags (bits 31..28). The only bits a supervisor may
/// change before resuming a user frame.
pub const SPSR_NZCV_MASK: u64 = 0xf000_0000;
/// SPSR_EL1.C, the carry flag the synthetic BSD convention uses for errors.
pub const SPSR_C: u64 = 1 << 29;
/// Initial SPSR for a new EL0 AArch64 thread: EL0t, flags clear, DAIF clear.
/// The kernel owns this value (contract v0, A04 row); user input never sets it.
pub const USER_SPSR: u64 = 0;

/// Saved general registers and return state of the interrupted context.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrapFrame {
    pub x: [u64; 31],
    pub sp_el0: u64,
    pub elr_el1: u64,
    pub spsr_el1: u64,
}

/// Exception diagnostics, kept apart from the register frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExceptionInfo {
    pub esr_el1: u64,
    pub far_el1: u64,
    /// Vector table slot 0..=15 (see [`crate::Vector`]).
    pub vector: u64,
    /// Stack pointer at the moment of the exception (SP_EL1 for kernel
    /// exceptions; for user exceptions the kernel stack top used by the entry).
    pub sp_el1: u64,
}

/// What the entry assembly builds on the kernel stack and hands to the dispatcher.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrapContext {
    pub frame: TrapFrame,
    pub info: ExceptionInfo,
}

impl TrapFrame {
    pub const fn zeroed() -> Self {
        Self {
            x: [0; 31],
            sp_el0: 0,
            elr_el1: 0,
            spsr_el1: 0,
        }
    }

    /// A fresh EL0 thread: all general registers zero, kernel-owned SPSR.
    pub const fn new_user(pc: u64, sp: u64) -> Self {
        Self {
            x: [0; 31],
            sp_el0: sp,
            elr_el1: pc,
            spsr_el1: USER_SPSR,
        }
    }

    /// The frame as the 34 words of the wire/contract order.
    pub fn words(&self) -> [u64; FRAME_WORDS] {
        let mut out = [0; FRAME_WORDS];
        out[..31].copy_from_slice(&self.x);
        out[31] = self.sp_el0;
        out[32] = self.elr_el1;
        out[33] = self.spsr_el1;
        out
    }

    /// True when eret with this SPSR lands in EL0t, AArch64 state.
    pub const fn targets_el0_a64(&self) -> bool {
        self.spsr_el1 & SPSR_MODE_MASK == 0
    }
}

// Rust side of the offset check. The assembly side receives the same constants
// through `global_asm!` operands and compares them to its own literals.
const _: () = {
    assert!(size_of::<TrapFrame>() == FRAME_SIZE);
    assert!(FRAME_SIZE == 272);
    assert!(align_of::<TrapFrame>() == 16);
    assert!(offset_of!(TrapFrame, x) == OFF_X0);
    assert!(offset_of!(TrapFrame, sp_el0) == OFF_SP_EL0);
    assert!(offset_of!(TrapFrame, elr_el1) == OFF_ELR_EL1);
    assert!(offset_of!(TrapFrame, spsr_el1) == OFF_SPSR_EL1);
    assert!(OFF_X30 + 8 == OFF_SP_EL0);
    assert!(size_of::<ExceptionInfo>() == INFO_SIZE);
    assert!(offset_of!(ExceptionInfo, esr_el1) == INFO_OFF_ESR);
    assert!(offset_of!(ExceptionInfo, far_el1) == INFO_OFF_FAR);
    assert!(offset_of!(ExceptionInfo, vector) == INFO_OFF_VECTOR);
    assert!(offset_of!(ExceptionInfo, sp_el1) == INFO_OFF_SP_EL1);
    assert!(size_of::<TrapContext>() == CTX_SIZE);
    assert!(offset_of!(TrapContext, info) == CTX_OFF_INFO);
    assert!(CTX_SIZE % 16 == 0);
    assert!(CTX_SIZE == 304);
};
