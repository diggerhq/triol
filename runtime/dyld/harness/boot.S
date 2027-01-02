// L02 test harness (from C05's, runtime/start/harness) kernel: EL1 entry, vectors, trap frame. Original code, Apache-2.0.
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

// Trap frame: x0..x30 at [sp + 8*n], then ELR, SPSR, SP_EL0 (34 words, 272 bytes).
.macro ENTRY_TRAP kind
        .p2align 7
        sub     sp, sp, #272
        stp     x0, x1, [sp, #0]
        mov     x0, #\kind
        b       trap_common
.endm

        .text
        .p2align 11
vectors:
        ENTRY_TRAP 0    // current EL, SP0: sync
        ENTRY_TRAP 1
        ENTRY_TRAP 2
        ENTRY_TRAP 3
        ENTRY_TRAP 4    // current EL, SPx: sync
        ENTRY_TRAP 5
        ENTRY_TRAP 6
        ENTRY_TRAP 7
        ENTRY_TRAP 8    // lower EL, AArch64: sync
        ENTRY_TRAP 9
        ENTRY_TRAP 10
        ENTRY_TRAP 11
        ENTRY_TRAP 12   // lower EL, AArch32
        ENTRY_TRAP 13
        ENTRY_TRAP 14
        ENTRY_TRAP 15

trap_common:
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
        mrs     x2, ELR_EL1
        mrs     x3, SPSR_EL1
        stp     x30, x2, [sp, #240]
        mrs     x2, SP_EL0
        stp     x3, x2, [sp, #256]
        mov     x1, sp
        // x0 = kind, x1 = frame; the saved x0 is already at [sp]
        bl      trap
        ldp     x3, x2, [sp, #256]
        msr     SPSR_EL1, x3
        msr     SP_EL0, x2
        ldp     x30, x2, [sp, #240]
        msr     ELR_EL1, x2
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
        add     sp, sp, #272
        eret
