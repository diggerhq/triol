// C05 fixture executable: LC_MAIN entry shim and trap probes (original, Apache-2.0).
        .text
// Entry from the startup: record the state main is called with, then tail-call cmain
// with x0..x3 untouched so cmain returns straight to the startup.
        .globl  _main
        .p2align 2
_main:
        adrp    x9, _entry_state@PAGE
        add     x9, x9, _entry_state@PAGEOFF
        mov     x10, sp
        stp     x10, x18, [x9, #0]
        stp     x29, x30, [x9, #16]
        mrs     x10, fpcr
        mrs     x11, fpsr
        stp     x10, x11, [x9, #32]
        b       _cmain

// u64 trap_probe(void): fill v0..v31 and x18 with patterns, call getpid through the raw
// trap, and count how many of them changed. Returns the count (0 = preserved).
        .globl  _trap_probe
        .p2align 2
_trap_probe:
        stp     x29, x30, [sp, #-32]!
        stp     x18, x19, [sp, #16]
        .irp    n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
        mov     x9, v\n\().d[0]
        mov     x10, v\n\().d[1]
        movz    x11, #((\n + 0x41) * 0x101)
        movk    x11, #((\n + 0x41) * 0x101), lsl #16
        movk    x11, #((\n + 0x41) * 0x101), lsl #32
        movk    x11, #((\n + 0x41) * 0x101), lsl #48
        cmp     x9, x11
        cinc    x0, x0, ne
        cmp     x10, x11
        cinc    x0, x0, ne
        .endr
        movz    x18, #0x1805
        movk    x18, #0xc05c, lsl #48
        mov     x16, #20
        svc     #0x80
        mov     x0, #0
        movz    x9, #0x1805
        movk    x9, #0xc05c, lsl #48
        cmp     x18, x9
        cinc    x0, x0, ne
        .irp    n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
        mov     x9, v\n\().d[0]
        mov     x10, v\n\().d[1]
        movz    x11, #((\n + 0x41) * 0x101)
        movk    x11, #((\n + 0x41) * 0x101), lsl #16
        movk    x11, #((\n + 0x41) * 0x101), lsl #32
        movk    x11, #((\n + 0x41) * 0x101), lsl #48
        cmp     x9, x11
        cinc    x0, x0, ne
        cmp     x10, x11
        cinc    x0, x0, ne
        .endr
        ldp     x18, x19, [sp, #16]
        ldp     x29, x30, [sp], #32
        ret
