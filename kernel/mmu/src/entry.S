// B01 harness entry, MMU switch and exception vectors.
// Before the MMU is on, code runs at PA; adrp/add yield physical addresses.

.macro adr_l reg, sym
    adrp    \reg, \sym
    add     \reg, \reg, :lo12:\sym
.endm

.section .text.boot, "ax"
.global _start
.type _start, %function
_start:
    msr     daifset, #0xf
    adr_l   x0, __stack_top
    mov     sp, x0
    adr_l   x0, vectors
    msr     vbar_el1, x0
    isb
    mrs     x0, CurrentEL
    cmp     x0, #4
    b.ne    2f
    adr_l   x0, __bss_start
    adr_l   x1, __bss_end
1:  cmp     x0, x1
    b.hs    2f
    stp     xzr, xzr, [x0], #16
    b       1b
2:  b       boot_early            // Rust, MMU off, never returns

// mmu_on(ttbr0, ttbr1, tcr, mair, sctlr, lo, hi): invalidate the data cache
// over [lo, hi) (written with caches off), program the translation registers,
// switch on, then continue at the linked (TTBR1) address. Does not return.
.global mmu_on
.type mmu_on, %function
mmu_on:
    mrs     x9, ctr_el0
    ubfx    x9, x9, #16, #4       // DminLine: log2(words)
    mov     x10, #4
    lsl     x10, x10, x9          // line size in bytes
    sub     x11, x10, #1
    bic     x5, x5, x11
3:  cmp     x5, x6
    b.hs    4f
    dc      ivac, x5
    add     x5, x5, x10
    b       3b
4:  dsb     sy
    msr     mair_el1, x3
    msr     tcr_el1, x2
    msr     ttbr0_el1, x0
    msr     ttbr1_el1, x1
    isb
    tlbi    vmalle1
    ic      iallu
    dsb     nsh
    isb
    msr     sctlr_el1, x4
    isb
    ldr     x9, =high_entry
    br      x9
    .ltorg

.text
high_entry:
    ldr     x0, =__stack_top
    mov     sp, x0
    ldr     x0, =vectors
    msr     vbar_el1, x0
    isb
    b       kmain
    .ltorg

// enter_user(run: *mut Run): run holds pc, sp, x0, esr, far, elr, x1.
// Drops to EL0t with DAIF masked and returns when EL0 takes any synchronous
// exception (normally svc #0), recording the syndrome.
.global enter_user
.type enter_user, %function
enter_user:
    stp     x29, x30, [sp, #-96]!
    stp     x19, x20, [sp, #16]
    stp     x21, x22, [sp, #32]
    stp     x23, x24, [sp, #48]
    stp     x25, x26, [sp, #64]
    stp     x27, x28, [sp, #80]
    adr_l   x9, user_ctx
    mov     x10, sp
    stp     x10, x0, [x9]
    ldp     x1, x2, [x0]
    ldr     x3, [x0, #16]
    msr     elr_el1, x1
    msr     sp_el0, x2
    mov     x4, #0x3c0            // EL0t, DAIF masked
    msr     spsr_el1, x4
    mov     x0, x3
    .irp r, 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30
    mov     x\r, xzr
    .endr
    eret

el0_sync:
    adr_l   x9, user_ctx
    ldp     x10, x11, [x9]
    mrs     x12, esr_el1
    str     x12, [x11, #24]
    mrs     x12, far_el1
    str     x12, [x11, #32]
    mrs     x12, elr_el1
    str     x12, [x11, #40]
    str     x1, [x11, #48]
    mov     sp, x10
    ldp     x19, x20, [sp, #16]
    ldp     x21, x22, [sp, #32]
    ldp     x23, x24, [sp, #48]
    ldp     x25, x26, [sp, #64]
    ldp     x27, x28, [sp, #80]
    ldp     x29, x30, [sp], #96
    ret

// Anything else: before the MMU, report without Rust; after, let Rust report.
el1_fault:
    mrs     x0, esr_el1
    mrs     x1, far_el1
    mrs     x2, elr_el1
    mrs     x3, sctlr_el1
    tbz     x3, #0, early_fault
    b       kernel_fault
early_fault:
    mov     x4, #0x09000000
    adr     x5, early_msg
5:  ldrb    w6, [x5], #1
    cbz     w6, 6f
    str     w6, [x4]
    b       5b
6:  wfe
    b       6b
early_msg:
    .asciz "TIROL FAIL EARLY_EXCEPTION\n"

.balign 2048
vectors:
    // Current EL with SP_EL0, current EL with SP_ELx.
    .rept 8
    b       el1_fault
    .balign 128
    .endr
    // Lower EL, AArch64: synchronous, then IRQ/FIQ/SError.
    b       el0_sync
    .balign 128
    .rept 7
    b       el1_fault
    .balign 128
    .endr

.section .bss.user_ctx, "aw", %nobits
.balign 16
user_ctx:
    .skip 16
