// STUB for B05 (kernel/tasks/): first EL0 entry of a task. Replaced by B05's task entry.
// Original code, Apache-2.0. Test harness only.
//
// b05_enter_el0(pc, sp, x0, spsr): load the C05 entry state (README "Entry state") and
// eret. Every general register other than x0 is zero, x18 included; SP_EL0 = sp;
// ELR_EL1 = pc; SPSR_EL1 = spsr (EL0t). FP/SIMD registers are left as reset/zero: the
// kernel never writes them (it is built with -mgeneral-regs-only).
        .text
        .globl  b05_enter_el0
        .p2align 2
b05_enter_el0:
        msr     ELR_EL1, x0
        msr     SP_EL0, x1
        msr     SPSR_EL1, x3
        mov     x0, x2
        mov     x1, #0
        mov     x2, #0
        mov     x3, #0
        mov     x4, #0
        mov     x5, #0
        mov     x6, #0
        mov     x7, #0
        mov     x8, #0
        mov     x9, #0
        mov     x10, #0
        mov     x11, #0
        mov     x12, #0
        mov     x13, #0
        mov     x14, #0
        mov     x15, #0
        mov     x16, #0
        mov     x17, #0
        mov     x18, #0
        mov     x19, #0
        mov     x20, #0
        mov     x21, #0
        mov     x22, #0
        mov     x23, #0
        mov     x24, #0
        mov     x25, #0
        mov     x26, #0
        mov     x27, #0
        mov     x28, #0
        mov     x29, #0
        mov     x30, #0
        isb
        eret
