//! Bare-metal FP/SIMD control and state moves (aarch64 only).
//!
//! Unsafe rationale:
//! - Ownership: `save` writes through an exclusive `&mut FpState`, `restore`
//!   reads a shared one; the type guarantees 16-byte alignment and 528 bytes,
//!   which is all the `stp`/`ldp q` sequence in `fpsimd.S` touches.
//! - Exceptions: all routines must run at EL1. `save`/`restore` need
//!   CPACR_EL1.FPEN != 0b00 (or they trap at EL1); `set_fpen` ends with an ISB
//!   so the next instruction sees the new setting.
//! - Concurrency: single vCPU with interrupts masked in the trap path (contract
//!   v0). Kernel Rust is softfloat and never touches V/FPCR/FPSR, so between a
//!   trap and its `eret` the FP/SIMD file holds exactly what EL0 left there;
//!   `preserve` makes that explicit and survives trap code that does use it.

use crate::{FpState, Fpen};
use core::arch::global_asm;

#[cfg(not(feature = "break-v13"))]
global_asm!(include_str!("fpsimd.S"));
#[cfg(feature = "break-v13")]
global_asm!(".set TIROL_FPSIMD_BREAK_V13, 1", include_str!("fpsimd.S"));

unsafe extern "C" {
    fn tirol_fpsimd_save(dst: *mut FpState);
    fn tirol_fpsimd_restore(src: *const FpState);
    fn tirol_fpsimd_set_fpen(fpen: u64);
    fn tirol_fpsimd_get_fpen() -> u64;
}

/// Let EL0 (and EL1) execute FP/SIMD without trapping: CPACR_EL1.FPEN = 0b11.
///
/// # Safety
/// Must run at EL1.
pub unsafe fn enable_el0() {
    // SAFETY: forwarded EL1 requirement.
    unsafe { set_fpen(Fpen::None) }
}

/// # Safety
/// Must run at EL1. With `TrapAll`, later `save`/`restore` calls trap at EL1.
pub unsafe fn set_fpen(fpen: Fpen) {
    // SAFETY: EL1 system register write + ISB, no memory effects.
    unsafe { tirol_fpsimd_set_fpen(fpen as u64) }
}

/// # Safety
/// Must run at EL1.
pub unsafe fn fpen() -> Fpen {
    // SAFETY: EL1 system register read.
    Fpen::from_cpacr(unsafe { tirol_fpsimd_get_fpen() } << crate::CPACR_FPEN_SHIFT)
}

/// Copy the live FP/SIMD file (the task that last ran at EL0) into `dst`.
///
/// # Safety
/// EL1 with FPEN != 0b00.
pub unsafe fn save(dst: &mut FpState) {
    // SAFETY: see module rationale; dst is exclusive, aligned, 528 bytes.
    unsafe { tirol_fpsimd_save(dst) }
}

/// Load `src` into the live FP/SIMD file before returning to EL0.
///
/// # Safety
/// EL1 with FPEN != 0b00.
pub unsafe fn restore(src: &FpState) {
    // SAFETY: see module rationale; src is aligned, 528 bytes.
    unsafe { tirol_fpsimd_restore(src) }
}

/// Trap-path wrapper for one task: save the task's FP/SIMD state into `task`,
/// run `handler` (which may inspect or edit `task`, and may itself use or
/// clobber FP/SIMD registers), then load `task` back before the caller erets.
///
/// Call it at the top of every supervisor callback that can return to the same
/// EL0 task (`user_svc`, `user_fault`). F03 instead saves into the outgoing
/// thread and restores the incoming one.
///
/// # Safety
/// EL1 with FPEN != 0b00, called from the trap path before the task's `eret`.
pub unsafe fn preserve<R>(task: &mut FpState, handler: impl FnOnce(&mut FpState) -> R) -> R {
    // SAFETY: forwarded requirements.
    unsafe { save(task) };
    let r = handler(task);
    // SAFETY: forwarded requirements.
    unsafe { restore(task) };
    r
}

/// Prepare a new task: enable EL0 access and load `FpState::INITIAL` so no
/// kernel or previous-task value leaks into the task's first instruction.
///
/// # Safety
/// Must run at EL1, before entering the task.
pub unsafe fn start_task(task: &mut FpState) {
    *task = FpState::INITIAL;
    // SAFETY: forwarded EL1 requirement; FPEN is 0b11 before the restore.
    unsafe {
        enable_el0();
        restore(task);
    }
}
