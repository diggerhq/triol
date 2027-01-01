// L12 test harness (test configuration only). Original, Apache-2.0.
// void l12_call(u64 fn, const u64 in[5], u64 out[3])   (EL0)
// d0, d1, d2 = in[0..2], x0 = in[3], x1 = in[4]; calls fn; out = {d0, d1, x0} as bits.
// Float arguments and results use the low 32 bits of d0..d2 (s0..s2).
        .text
        .globl  l12_call
        .p2align 2
l12_call:
        stp     x29, x30, [sp, #-32]!
        mov     x29, sp
        str     x2, [sp, #16]
        mov     x9, x0
        ldr     d0, [x1]
        ldr     d1, [x1, #8]
        ldr     d2, [x1, #16]
        ldr     x0, [x1, #24]
        ldr     x1, [x1, #32]
        blr     x9
        ldr     x2, [sp, #16]
        str     d0, [x2]
        str     d1, [x2, #8]
        str     x0, [x2, #16]
        ldp     x29, x30, [sp], #32
        ret
