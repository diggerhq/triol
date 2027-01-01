// L02 guest dyld: entry, raw BSD calls and call trampolines. Original code, Apache-2.0.
// Entered at EL0 with x0 = handoff page (TDH0), sp = argument block (argc first),
// every other general register zero. Calls use the A02 convention: x16 = selector,
// svc #0x80, carry set = failure with a positive errno in x0.
        .text
        .globl  __dyld_start
        .p2align 2
__dyld_start:
        mov     x29, #0
        mov     x30, #0
        mov     x1, sp
        tst     x1, #0xf
        b.ne    1f
        bl      _dyld_main              // (handoff, block); never returns
1:      mov     x0, #109
        mov     x16, #1
        svc     #0x80
        brk     #0xd02

// long dyld_sys(long nr, long a0..a5): x0 = result, or -errno when carry is set.
        .globl  _dyld_sys
        .private_extern _dyld_sys
        .p2align 2
_dyld_sys:
        mov     x16, x0
        mov     x0, x1
        mov     x1, x2
        mov     x2, x3
        mov     x3, x4
        mov     x4, x5
        mov     x5, x6
        svc     #0x80
        b.cc    2f
        neg     x0, x0
2:      ret

// int dyld_call_main(int argc, char **argv, char **envp, char **apple, u64 pc)
        .globl  _dyld_call_main
        .private_extern _dyld_call_main
        .p2align 2
_dyld_call_main:
        stp     x29, x30, [sp, #-16]!
        mov     x29, sp
        blr     x4
        ldp     x29, x30, [sp], #16
        ret

// u64 dyld_call_resolver(u64 pc): a resolver returns the implementation in x0.
        .globl  _dyld_call_resolver
        .private_extern _dyld_call_resolver
        .p2align 2
_dyld_call_resolver:
        stp     x29, x30, [sp, #-16]!
        mov     x29, sp
        blr     x0
        ldp     x29, x30, [sp], #16
        ret

// Lazy binding. A classic __stub_helper entry pushes {lazy bind offset, &__dyld_private}
// and branches here. Every argument register (x0-x8, q0-q7) is preserved across the bind,
// then control goes to the bound target as if the stub had jumped there directly.
        .globl  dyld_stub_binder
        .p2align 2
dyld_stub_binder:
        // stp x16, x17 in the helper: [sp] = lazy bind offset, [sp+8] = &__dyld_private
        ldp     x16, x17, [sp]
        stp     x29, x30, [sp, #-16]!
        mov     x29, sp
        sub     sp, sp, #208
        stp     x0, x1, [sp, #0]
        stp     x2, x3, [sp, #16]
        stp     x4, x5, [sp, #32]
        stp     x6, x7, [sp, #48]
        str     x8, [sp, #64]
        stp     q0, q1, [sp, #80]
        stp     q2, q3, [sp, #112]
        stp     q4, q5, [sp, #144]
        stp     q6, q7, [sp, #176]
        mov     x0, x17                 // image cache word (&__dyld_private)
        mov     x1, x16                 // lazy bind info offset
        bl      _dyld_lazy_bind         // returns the target
        mov     x16, x0
        ldp     x0, x1, [sp, #0]
        ldp     x2, x3, [sp, #16]
        ldp     x4, x5, [sp, #32]
        ldp     x6, x7, [sp, #48]
        ldr     x8, [sp, #64]
        ldp     q0, q1, [sp, #80]
        ldp     q2, q3, [sp, #112]
        ldp     q4, q5, [sp, #144]
        ldp     q6, q7, [sp, #176]
        add     sp, sp, #208
        ldp     x29, x30, [sp], #16
        add     sp, sp, #16             // pop the helper's two words
        br      x16
