// K03 probe kernel (copied from kernel/machvm K02) entry and MMU switch (adapted from integration/raw, B06). Before the MMU is on, code runs at PA and
// adrp/add yield physical addresses. After kmain starts, A07's vectors
// (kernel/traps) handle every exception; the early vectors here only report.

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
    adr_l   x0, k02_early_vectors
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

// mmu_on(ttbr0, ttbr1, tcr, mair, sctlr, lo, hi): invalidate the data cache over
// [lo, hi) (written with caches off), program translation, switch on, continue at
// the linked (TTBR1) address. Does not return.
.global mmu_on
.type mmu_on, %function
mmu_on:
    mrs     x9, ctr_el0
    ubfx    x9, x9, #16, #4
    mov     x10, #4
    lsl     x10, x10, x9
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
    ldr     x9, =k02_high_entry
    br      x9
    .ltorg

.text
k02_high_entry:
    ldr     x0, =__stack_top
    mov     sp, x0
    ldr     x0, =k02_early_vectors
    msr     vbar_el1, x0
    isb
    b       kmain
    .ltorg

// Any exception before kmain installs A07's vectors: report on the PL011 and stop.
k02_early_fault:
    mrs     x3, sctlr_el1
    mov     x4, #0x09000000
    tbz     x3, #0, 5f
    ldr     x4, =0xFFFF800009000000
5:  adr     x5, k02_early_msg
6:  ldrb    w6, [x5], #1
    cbz     w6, 7f
    str     w6, [x4]
    b       6b
7:  wfe
    b       7b
    .ltorg
k02_early_msg:
    .asciz "TIROL FAIL EARLY_EXCEPTION\n"

.balign 2048
k02_early_vectors:
    .rept 16
    b       k02_early_fault
    .balign 128
    .endr
