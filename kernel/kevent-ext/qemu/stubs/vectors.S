// STUB for K04's QEMU harness: copied from F07 kernel/events/qemu/stubs/vectors.S
// (itself copied from F03 kernel/threads/stubs/vectors.S at
// 3616d7e902bb3d54cd2109e40c1b3755c75b588d, PR #31, symbols f03_ -> f07_).
// Adapted: symbols renamed f07_ -> k04_; nothing else changed.
// Replaced by: F03's vectors (or A07/B03's IRQ-capable entry) once merged.
// -------------------------------------------------------------------------
// STUB (F03). Exception vectors that also take IRQs from EL0.
// Replaces: A07 kernel/traps entry.S + B03 integration/el0, which today
// classify every IRQ as Unsupported, so no timer can preempt EL0.
// Same 34-word frame as contract v0 (A07 row): x0..x30, sp_el0, elr_el1,
// spsr_el1. Original code; Arm DDI 0487 vector layout (D1.3).
//
// k04_trap(frame, kind, esr) may rewrite the whole frame (that is how a
// context switch happens) and returns; the frame is then restored and erets.
// kind: 0 kernel-origin exception (never returns), 1 EL0 sync, 2 EL0 IRQ,
// 3 other EL0 (FIQ, SError, AArch32).

.set F_CTX, 288
.set F_SP_EL0, 248
.set F_ELR, 256
.set F_KIND, 272
.set F_ESR, 280

.section .text.k04_vectors, "ax"
.macro F03_SLOT index, kind
.org k04_vectors + \index * 0x80
    sub     sp, sp, #F_CTX
    stp     x0, x1, [sp, #0]
    mov     x0, #\kind
    b       k04_entry
.endm

.balign 2048
.globl k04_vectors
k04_vectors:
    F03_SLOT 0, 0
    F03_SLOT 1, 0
    F03_SLOT 2, 0
    F03_SLOT 3, 0
    F03_SLOT 4, 0
    F03_SLOT 5, 0
    F03_SLOT 6, 0
    F03_SLOT 7, 0
    F03_SLOT 8, 1
    F03_SLOT 9, 2
    F03_SLOT 10, 3
    F03_SLOT 11, 3
    F03_SLOT 12, 3
    F03_SLOT 13, 3
    F03_SLOT 14, 3
    F03_SLOT 15, 3
.org k04_vectors + 2048

k04_entry:
    str     x0, [sp, #F_KIND]
    stp     x2, x3, [sp, #16]
    stp     x4, x5, [sp, #32]
    stp     x6, x7, [sp, #48]
    stp     x8, x9, [sp, #64]
    stp     x10, x11, [sp, #80]
    stp     x12, x13, [sp, #96]
    stp     x14, x15, [sp, #112]
    stp     x16, x17, [sp, #128]
    stp     x18, x19, [sp, #144]
    stp     x20, x21, [sp, #160]
    stp     x22, x23, [sp, #176]
    stp     x24, x25, [sp, #192]
    stp     x26, x27, [sp, #208]
    stp     x28, x29, [sp, #224]
    mrs     x0, sp_el0
    stp     x30, x0, [sp, #240]
    mrs     x0, elr_el1
    mrs     x1, spsr_el1
    stp     x0, x1, [sp, #F_ELR]
    mrs     x2, esr_el1
    str     x2, [sp, #F_ESR]
    ldr     x1, [sp, #F_KIND]
    mov     x0, sp
    bl      k04_trap
k04_restore:
    ldp     x0, x1, [sp, #F_ELR]
    msr     elr_el1, x0
    msr     spsr_el1, x1
    ldr     x0, [sp, #F_SP_EL0]
    msr     sp_el0, x0
    ldp     x2, x3, [sp, #16]
    ldp     x4, x5, [sp, #32]
    ldp     x6, x7, [sp, #48]
    ldp     x8, x9, [sp, #64]
    ldp     x10, x11, [sp, #80]
    ldp     x12, x13, [sp, #96]
    ldp     x14, x15, [sp, #112]
    ldp     x16, x17, [sp, #128]
    ldp     x18, x19, [sp, #144]
    ldp     x20, x21, [sp, #160]
    ldp     x22, x23, [sp, #176]
    ldp     x24, x25, [sp, #192]
    ldp     x26, x27, [sp, #208]
    ldp     x28, x29, [sp, #224]
    ldr     x30, [sp, #240]
    ldp     x0, x1, [sp, #0]
    add     sp, sp, #F_CTX
    eret
    dsb     nsh
    isb

// k04_launch(frame) -> !: enter EL0 the first time with a frame built in Rust.
.globl k04_launch
k04_launch:
    sub     sp, sp, #F_CTX
    mov     x1, sp
    mov     x2, #(272 / 8)
1:  ldr     x3, [x0], #8
    str     x3, [x1], #8
    subs    x2, x2, #1
    b.ne    1b
    b       k04_restore
