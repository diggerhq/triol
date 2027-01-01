// L01 test harness (test configuration only): EL1 entry, vectors with full GPR and
// FP/SIMD frames (so the kernel can switch threads), EL0 entry and a register-checking
// TLV call wrapper. Original code, Apache-2.0.
#define FRAME (102 * 8)   // x0-x30, sp_el0, elr, spsr, esr, far, q0-q31, fpcr, fpsr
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
2:      mov     x0, #(3 << 20)              // CPACR_EL1.FPEN: no FP/SIMD traps
        msr     CPACR_EL1, x0
        ldr     x0, =vectors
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

// run_el0(entry, arg): enter EL0t at entry with x0 = arg on the initial thread's stack,
// IRQs enabled at EL0; returns when the EL1 side calls el0_done().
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
        ldr     x10, =__el0_stack_top
        msr     SP_EL0, x10
        msr     ELR_EL1, x0
        mov     x10, #0x340
        msr     SPSR_EL1, x10
        mov     x0, x1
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

        .macro  SAVE_AND_CALL handler
        sub     sp, sp, #FRAME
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
        add     x9, sp, #288
        .irp    n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
        str     q\n, [x9], #16
        .endr
        mrs     x10, FPCR
        mrs     x11, FPSR
        stp     x10, x11, [x9]
        mov     x0, sp
        bl      \handler
        add     x9, sp, #288
        .irp    n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
        ldr     q\n, [x9], #16
        .endr
        ldp     x10, x11, [x9]
        msr     FPCR, x10
        msr     FPSR, x11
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
        add     sp, sp, #FRAME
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
        .p2align 7
        b       lower_irq
        BAD 10
        BAD 11
        BAD 12
        BAD 13
        BAD 14
        BAD 15

lower_sync:
        SAVE_AND_CALL handle_lower_sync
lower_irq:
        SAVE_AND_CALL handle_lower_irq

// void *call_tlv_checked(desc, u64 *bad)   (EL0)
// Calls the descriptor's thunk the way compiled code does (ldr thunk; blr) with sentinels
// in x1-x15, x18-x29 and q0-q31. Afterwards *bad gets bit n for each xN that changed
// (n = 1..15, 18..29) and bit 32+n for each qN that changed.
// Returns the thunk's x0.
        .globl call_tlv_checked
call_tlv_checked:
        stp     x29, x30, [sp, #-128]!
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
        ldp     x29, x30, [sp], #128
        ret

// u64 ctl(op, a0, a1, a2): harness control call, svc #0x7e (never used by the library).
        .globl ctl
ctl:
        mov     x16, x0
        mov     x0, x1
        mov     x1, x2
        mov     x2, x3
        svc     #0x7e
        ret

        .data
        .p2align 4
saved_el1:
        .space  112
