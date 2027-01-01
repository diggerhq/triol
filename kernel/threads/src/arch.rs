//! Bare-metal FP/SIMD and TLS switching for EL0 threads.
//!
//! Unsafe rationale:
//! - The kernel is built for `aarch64-unknown-none-softfloat`, so kernel Rust
//!   code never touches V registers, FPCR or FPSR. The FP/SIMD file therefore
//!   always holds the state of the thread that last ran at EL0, and saving it
//!   at any point in the trap handler before the next `eret` is exact.
//! - TPIDR_EL0 and TPIDRRO_EL0 are only read by EL0; the kernel does not use
//!   them for itself.
//! - Called only from the trap handler with interrupts masked (single vCPU),
//!   so nothing can change these registers between save and restore.
//! - `save_fp`/`restore_fp` take exclusive/shared references to a 16-aligned
//!   `FpState` (type guarantees alignment for `stp`/`ldp q`).

use crate::state::{FpState, TlsState, FP_OFF_FPCR};
use core::arch::{asm, global_asm};

global_asm!(
    ".arch_extension fp",
    ".arch_extension simd",
    ".section .text.tirol_threads_fp, \"ax\"",
    ".balign 16",
    ".globl tirol_fp_save",
    "tirol_fp_save:",
    "    stp q0, q1, [x0, #0]",
    "    stp q2, q3, [x0, #32]",
    "    stp q4, q5, [x0, #64]",
    "    stp q6, q7, [x0, #96]",
    "    stp q8, q9, [x0, #128]",
    "    stp q10, q11, [x0, #160]",
    "    stp q12, q13, [x0, #192]",
    "    stp q14, q15, [x0, #224]",
    "    stp q16, q17, [x0, #256]",
    "    stp q18, q19, [x0, #288]",
    "    stp q20, q21, [x0, #320]",
    "    stp q22, q23, [x0, #352]",
    "    stp q24, q25, [x0, #384]",
    "    stp q26, q27, [x0, #416]",
    "    stp q28, q29, [x0, #448]",
    "    stp q30, q31, [x0, #480]",
    "    mrs x1, fpcr",
    "    mrs x2, fpsr",
    "    add x3, x0, #{fpcr}",
    "    stp x1, x2, [x3]",
    "    ret",
    ".globl tirol_fp_restore",
    "tirol_fp_restore:",
    "    ldp q0, q1, [x0, #0]",
    "    ldp q2, q3, [x0, #32]",
    "    ldp q4, q5, [x0, #64]",
    "    ldp q6, q7, [x0, #96]",
    "    ldp q8, q9, [x0, #128]",
    "    ldp q10, q11, [x0, #160]",
    "    ldp q12, q13, [x0, #192]",
    "    ldp q14, q15, [x0, #224]",
    "    ldp q16, q17, [x0, #256]",
    "    ldp q18, q19, [x0, #288]",
    "    ldp q20, q21, [x0, #320]",
    "    ldp q22, q23, [x0, #352]",
    "    ldp q24, q25, [x0, #384]",
    "    ldp q26, q27, [x0, #416]",
    "    ldp q28, q29, [x0, #448]",
    "    ldp q30, q31, [x0, #480]",
    "    add x3, x0, #{fpcr}",
    "    ldp x1, x2, [x3]",
    "    msr fpcr, x1",
    "    msr fpsr, x2",
    "    ret",
    fpcr = const FP_OFF_FPCR,
);

unsafe extern "C" {
    fn tirol_fp_save(dst: *mut FpState);
    fn tirol_fp_restore(src: *const FpState);
}

/// Let EL0 (and EL1) use FP/SIMD without trapping: CPACR_EL1.FPEN = 0b11.
///
/// # Safety
/// Must run at EL1.
pub unsafe fn enable_fp() {
    // SAFETY: EL1 system register write; no memory effects.
    unsafe {
        asm!(
            "mrs {t}, cpacr_el1",
            "orr {t}, {t}, #(3 << 20)",
            "msr cpacr_el1, {t}",
            "isb",
            t = out(reg) _,
            options(nostack)
        )
    }
}

/// Save the FP/SIMD file of the thread that last ran at EL0.
///
/// # Safety
/// FP access must be enabled at EL1 (`enable_fp`).
pub unsafe fn save_fp(dst: &mut FpState) {
    // SAFETY: dst is exclusive, 16-aligned and 528 bytes (layout asserted).
    unsafe { tirol_fp_save(dst) }
}

/// Load the FP/SIMD file of the thread about to run at EL0.
///
/// # Safety
/// FP access must be enabled at EL1 (`enable_fp`).
pub unsafe fn restore_fp(src: &FpState) {
    // SAFETY: src is 16-aligned and 528 bytes (layout asserted).
    unsafe { tirol_fp_restore(src) }
}

pub fn save_tls() -> TlsState {
    let (a, b): (u64, u64);
    // SAFETY: EL1 reads of EL0 thread registers, no side effects.
    unsafe {
        asm!("mrs {}, tpidr_el0", out(reg) a, options(nomem, nostack));
        asm!("mrs {}, tpidrro_el0", out(reg) b, options(nomem, nostack));
    }
    TlsState {
        tpidr_el0: a,
        tpidrro_el0: b,
    }
}

pub fn restore_tls(t: &TlsState) {
    // SAFETY: EL1 writes of EL0 thread registers; the kernel does not use them.
    unsafe {
        asm!("msr tpidr_el0, {}", in(reg) t.tpidr_el0, options(nomem, nostack));
        asm!("msr tpidrro_el0, {}", in(reg) t.tpidrro_el0, options(nomem, nostack));
    }
}
