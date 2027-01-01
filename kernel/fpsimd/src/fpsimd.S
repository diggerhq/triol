// Tirol B08: FP/SIMD state for EL0 tasks. Original code (Apache-2.0).
// Standalone GNU/LLVM assembly, usable from Rust (global_asm!, see arch.rs)
// and from C test kernels (clang -c fpsimd.S, header include/tirol_fpsimd.h).
//
// State layout (struct FpState / struct tirol_fp_state, 528 bytes, 16-aligned):
//   +0    V0..V31, 16 bytes each, little-endian 128-bit
//   +512  FPCR (u64)
//   +520  FPSR (u64)
// Calling convention: AAPCS64; each routine touches only x0-x2 and the FP/SIMD
// file it is meant to move. None of them uses the stack.

    .arch_extension fp
    .arch_extension simd

    .globl  tirol_fpsimd_off_fpcr
    .set    tirol_fpsimd_off_fpcr, 512
    .globl  tirol_fpsimd_off_fpsr
    .set    tirol_fpsimd_off_fpsr, 520
    .globl  tirol_fpsimd_state_size
    .set    tirol_fpsimd_state_size, 528

    .section .text.tirol_fpsimd, "ax"
    .balign 16

// void tirol_fpsimd_save(struct tirol_fp_state *dst)
    .globl  tirol_fpsimd_save
    .type   tirol_fpsimd_save, %function
tirol_fpsimd_save:
    stp     q0, q1, [x0, #0]
    stp     q2, q3, [x0, #32]
    stp     q4, q5, [x0, #64]
    stp     q6, q7, [x0, #96]
    stp     q8, q9, [x0, #128]
    stp     q10, q11, [x0, #160]
    stp     q12, q13, [x0, #192]
    stp     q14, q15, [x0, #224]
    stp     q16, q17, [x0, #256]
    stp     q18, q19, [x0, #288]
    stp     q20, q21, [x0, #320]
    stp     q22, q23, [x0, #352]
    stp     q24, q25, [x0, #384]
    stp     q26, q27, [x0, #416]
    stp     q28, q29, [x0, #448]
    stp     q30, q31, [x0, #480]
    mrs     x1, fpcr
    mrs     x2, fpsr
    str     x1, [x0, #512]           // ldp/stp x reach only 504
    str     x2, [x0, #520]
    ret
    .size   tirol_fpsimd_save, . - tirol_fpsimd_save

// void tirol_fpsimd_restore(const struct tirol_fp_state *src)
    .globl  tirol_fpsimd_restore
    .type   tirol_fpsimd_restore, %function
tirol_fpsimd_restore:
    ldp     q0, q1, [x0, #0]
    ldp     q2, q3, [x0, #32]
    ldp     q4, q5, [x0, #64]
    ldp     q6, q7, [x0, #96]
    ldp     q8, q9, [x0, #128]
    ldp     q10, q11, [x0, #160]
.ifdef TIROL_FPSIMD_BREAK_V13
    ldr     q12, [x0, #192]          // negative control: V13 not restored
.else
    ldp     q12, q13, [x0, #192]
.endif
    ldp     q14, q15, [x0, #224]
    ldp     q16, q17, [x0, #256]
    ldp     q18, q19, [x0, #288]
    ldp     q20, q21, [x0, #320]
    ldp     q22, q23, [x0, #352]
    ldp     q24, q25, [x0, #384]
    ldp     q26, q27, [x0, #416]
    ldp     q28, q29, [x0, #448]
    ldp     q30, q31, [x0, #480]
    ldr     x1, [x0, #512]
    ldr     x2, [x0, #520]
    msr     fpcr, x1
    msr     fpsr, x2
    ret
    .size   tirol_fpsimd_restore, . - tirol_fpsimd_restore

// void tirol_fpsimd_set_fpen(uint64_t fpen)   EL1 only; fpen in 0..=3
// CPACR_EL1.FPEN (bits 21:20): 0b11 = no trap at EL0 or EL1, 0b01 = EL0 traps.
    .globl  tirol_fpsimd_set_fpen
    .type   tirol_fpsimd_set_fpen, %function
tirol_fpsimd_set_fpen:
    and     x0, x0, #3
    mrs     x1, cpacr_el1
    bic     x1, x1, #(3 << 20)
    orr     x1, x1, x0, lsl #20
    msr     cpacr_el1, x1
    isb
    ret
    .size   tirol_fpsimd_set_fpen, . - tirol_fpsimd_set_fpen

// void tirol_fpsimd_enable_el0(void)   EL1 only; FPEN = 0b11
    .globl  tirol_fpsimd_enable_el0
    .type   tirol_fpsimd_enable_el0, %function
tirol_fpsimd_enable_el0:
    mov     x0, #3
    b       tirol_fpsimd_set_fpen
    .size   tirol_fpsimd_enable_el0, . - tirol_fpsimd_enable_el0

// uint64_t tirol_fpsimd_get_fpen(void)   EL1 only
    .globl  tirol_fpsimd_get_fpen
    .type   tirol_fpsimd_get_fpen, %function
tirol_fpsimd_get_fpen:
    mrs     x0, cpacr_el1
    ubfx    x0, x0, #20, #2
    ret
    .size   tirol_fpsimd_get_fpen, . - tirol_fpsimd_get_fpen

    .text
