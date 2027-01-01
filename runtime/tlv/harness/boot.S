// L01 test harness (test configuration only): EL1 entry for the K01 harness kernel
// (k01/, Rust) and the EL0 register-checking TLV call wrapper. Original code, Apache-2.0.
        .section .text.boot, "ax"
        .globl _start
_start:
        msr     daifset, #0xf
        ldr     x0, =__el1_stack_top
        mov     sp, x0
        ldr     x0, =__bss_start
        ldr     x1, =__bss_end
1:      cmp     x0, x1
        b.hs    2f
        str     xzr, [x0], #8
        b       1b
2:      bl      tlv_kmain
        b       power_off

        .globl power_off
power_off:
        movz    w0, #0x0008
        movk    w0, #0x8400, lsl #16        // PSCI SYSTEM_OFF
        hvc     #0
3:      wfe
        b       3b
        .ltorg

        .text
// void *call_tlv_checked(desc, u64 *bad)   (EL0)
// Calls the descriptor's thunk the way compiled code does (ldr thunk; blr) with sentinels
// in x1-x15, x18-x29 and q0-q31. Afterwards *bad gets bit n for each xN that changed
// (n = 1..15, 18..29) and bit 32+n for each qN that changed.
// Returns the thunk's x0.
        .globl call_tlv_checked
call_tlv_checked:
        stp     x29, x30, [sp, #-192]!
        stp     d8, d9, [sp, #128]          // callee-saved: the pattern below overwrites them
        stp     d10, d11, [sp, #144]
        stp     d12, d13, [sp, #160]
        stp     d14, d15, [sp, #176]
        stp     x19, x20, [sp, #16]
        stp     x21, x22, [sp, #32]
        stp     x23, x24, [sp, #48]
        stp     x25, x26, [sp, #64]
        stp     x27, x28, [sp, #80]
        stp     x1, x18, [sp, #96]
        str     x0, [sp, #112]
        .irp    n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
        movz    x16, #(0xa500 + \n)
        movk    x16, #0x7171, lsl #48
        dup     v\n\().2d, x16
        .endr
        .irp    n, 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,18,19,20,21,22,23,24,25,26,27,28,29
        movz    x\n, #(0x5a00 + \n)
        movk    x\n, #0x1717, lsl #48
        .endr
        ldr     x0, [sp, #112]
        ldr     x16, [x0]
        blr     x16
        mov     x16, #0
        .irp    n, 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,18,19,20,21,22,23,24,25,26,27,28,29
        movz    x17, #(0x5a00 + \n)
        movk    x17, #0x1717, lsl #48
        cmp     x\n, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #\n
        .endr
        .irp    n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
        movz    x17, #(0xa500 + \n)
        movk    x17, #0x7171, lsl #48
        mov     x1, v\n\().d[0]
        cmp     x1, x17
        mov     x1, v\n\().d[1]
        ccmp    x1, x17, #0, eq
        cset    x17, ne
        orr     x16, x16, x17, lsl #(32 + \n)
        .endr
        ldp     x1, x18, [sp, #96]
        str     x16, [x1]
        ldp     x19, x20, [sp, #16]
        ldp     x21, x22, [sp, #32]
        ldp     x23, x24, [sp, #48]
        ldp     x25, x26, [sp, #64]
        ldp     x27, x28, [sp, #80]
        ldp     d8, d9, [sp, #128]
        ldp     d10, d11, [sp, #144]
        ldp     d12, d13, [sp, #160]
        ldp     d14, d15, [sp, #176]
        ldp     x29, x30, [sp], #192
        ret
