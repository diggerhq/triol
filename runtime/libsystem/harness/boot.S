// C04 test harness (test configuration only): EL1 entry, vectors, EL0 entry and
// a register-checking call wrapper. Original code, Apache-2.0.
        .section .text.boot, "ax"
        .globl _start
_start:
        ldr     x0, =__el1_stack_top
        mov     sp, x0
        ldr     x0, =__bss_start
        ldr     x1, =__bss_end
1:      cmp     x0, x1
        b.hs    2f
        str     xzr, [x0], #8
        b       1b
2:      ldr     x0, =vectors
        msr     VBAR_EL1, x0
        isb
        bl      kmain
        b       power_off

        .globl power_off
power_off:
        movz    w0, #0x0008
        movk    w0, #0x8400, lsl #16        // PSCI SYSTEM_OFF
        hvc     #0
3:      wfe
        b       3b

// run_el0(entry, sp_el0): enter EL0t at entry with interrupts masked; returns
// when the EL1 handler calls el0_done().
        .text
        .globl run_el0
run_el0:
        ldr     x9, =saved_el1
        stp     x19, x20, [x9, #0]
        stp     x21, x22, [x9, #16]
        stp     x23, x24, [x9, #32]
        stp     x25, x26, [x9, #48]
        stp     x27, x28, [x9, #64]
        stp     x29, x30, [x9, #80]
        mov     x10, sp
        str     x10, [x9, #96]
        msr     SP_EL0, x1
        msr     ELR_EL1, x0
        mov     x10, #0x3c0                 // EL0t, DAIF masked, NZCV clear
        msr     SPSR_EL1, x10
        mov     x0, #0
        mov     x1, #0
        isb
        eret

        .globl el0_done
el0_done:
        ldr     x9, =saved_el1
        ldp     x19, x20, [x9, #0]
        ldp     x21, x22, [x9, #16]
        ldp     x23, x24, [x9, #32]
        ldp     x25, x26, [x9, #48]
        ldp     x27, x28, [x9, #64]
        ldp     x29, x30, [x9, #80]
        ldr     x10, [x9, #96]
        mov     sp, x10
        ret

// Frame: x0..x30, sp_el0, elr_el1, spsr_el1 (34 words, A07 order) + esr, far.
        .macro  SAVE_AND_CALL handler
        sub     sp, sp, #(36 * 8)
        stp     x0, x1, [sp, #0]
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
        mrs     x9, SP_EL0
        stp     x30, x9, [sp, #240]
        mrs     x9, ELR_EL1
        mrs     x10, SPSR_EL1
        stp     x9, x10, [sp, #256]
        mrs     x9, ESR_EL1
        mrs     x10, FAR_EL1
        stp     x9, x10, [sp, #272]
        mov     x0, sp
        bl      \handler
        ldp     x9, x10, [sp, #256]
        msr     ELR_EL1, x9
        msr     SPSR_EL1, x10
        ldp     x30, x9, [sp, #240]
        msr     SP_EL0, x9
        ldp     x0, x1, [sp, #0]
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
        add     sp, sp, #(36 * 8)
        eret
        .endm

        .macro  BAD n
        .p2align 7
        mov     x0, #\n
        mrs     x1, ESR_EL1
        mrs     x2, ELR_EL1
        b       bad_vector
        .endm

        .p2align 11
vectors:
        BAD 0
        BAD 1
        BAD 2
        BAD 3
        BAD 4
        BAD 5
        BAD 6
        BAD 7
        .p2align 7
        b       lower_sync
        BAD 9
        BAD 10
        BAD 11
        BAD 12
        BAD 13
        BAD 14
        BAD 15

lower_sync:
        SAVE_AND_CALL handle_lower_sync

// u64 call_checked(fn, a0, a1, a2, u64 *flags)   (EL0)
// Calls fn(a0, a1, a2) with sentinels in x18..x29 and C=1 on entry. Afterwards sets
// *flags bit n for each callee-saved register x19..x29 (bit n-19) that changed,
// bit 11 for x18, bit 12 for SP. Returns fn's x0.
        .globl call_checked
call_checked:
        stp     x29, x30, [sp, #-112]!
        stp     x19, x20, [sp, #16]
        stp     x21, x22, [sp, #32]
        stp     x23, x24, [sp, #48]
        stp     x25, x26, [sp, #64]
        stp     x27, x28, [sp, #80]
        stp     x4, x18, [sp, #96]
        mov     x17, x0
        mov     x0, x1
        mov     x1, x2
        mov     x2, x3
        movz    x19, #0x1919
        movz    x20, #0x2020
        movz    x21, #0x2121
        movz    x22, #0x2222
        movz    x23, #0x2323
        movz    x24, #0x2424
        movz    x25, #0x2525
        movz    x26, #0x2626
        movz    x27, #0x2727
        movz    x28, #0x2828
        movz    x29, #0x2929
        movz    x18, #0x1818
        mov     x15, sp
        mov     x16, #(1 << 29)
        msr     NZCV, x16                   // stale carry before the call
        blr     x17
        mov     x16, #0
        movz    x17, #0x1919
        cmp     x19, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #0
        movz    x17, #0x2020
        cmp     x20, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #1
        movz    x17, #0x2121
        cmp     x21, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #2
        movz    x17, #0x2222
        cmp     x22, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #3
        movz    x17, #0x2323
        cmp     x23, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #4
        movz    x17, #0x2424
        cmp     x24, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #5
        movz    x17, #0x2525
        cmp     x25, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #6
        movz    x17, #0x2626
        cmp     x26, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #7
        movz    x17, #0x2727
        cmp     x27, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #8
        movz    x17, #0x2828
        cmp     x28, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #9
        movz    x17, #0x2929
        cmp     x29, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #10
        movz    x17, #0x1818
        cmp     x18, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #11
        mov     x17, sp
        cmp     x15, x17
        cset    x17, ne
        orr     x16, x16, x17, lsl #12
        ldp     x4, x18, [sp, #96]
        str     x16, [x4]
        ldp     x19, x20, [sp, #16]
        ldp     x21, x22, [sp, #32]
        ldp     x23, x24, [sp, #48]
        ldp     x25, x26, [sp, #64]
        ldp     x27, x28, [sp, #80]
        ldp     x29, x30, [sp, #-0 + 0]
        add     sp, sp, #112
        ret

// u64 ctl(op, a0, a1): harness control call, svc #0x7e (never used by the library).
        .globl ctl
ctl:
        mov     x16, x0
        mov     x0, x1
        mov     x1, x2
        svc     #0x7e
        ret

        .data
        .p2align 4
saved_el1:
        .space  112
