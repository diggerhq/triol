// Entered by AZ02's UEFI stub: EL1, MMU and caches off, DAIF masked, x0 = the
// boot-info block. x19 keeps x0 across stack setup and BSS clearing (the
// kernel/boot hook AZ02 proposes). The vector table differs from A01's: a data
// abort raised by the one probe load below resumes at probe_fixup, so an
// absent device named by a firmware table is a named error, not a hang.
.section .text.boot, "ax"
.global _start
.type _start, %function
_start:
    msr     daifset, #0xf
    mov     x19, x0
    ldr     x0, =__stack_top
    mov     sp, x0
    mrs     x0, CurrentEL
    cmp     x0, #4
    b.ne    2f
    adr     x0, vectors
    msr     vbar_el1, x0
    isb
    ldr     x0, =__bss_start
    ldr     x1, =__bss_end
1:
    cmp     x0, x1
    b.hs    2f
    stp     xzr, xzr, [x0], #16
    b       1b
2:
    mov     x0, x19
    b       boot
    .ltorg
.size _start, . - _start

// u64 probe_read32(u64 addr): the 32-bit value, or u64::MAX when the load
// takes a synchronous data abort (no device at addr).
.text
.global probe_read32
.type probe_read32, %function
probe_read32:
    mov     x1, x0
probe_insn:
    ldr     w0, [x1]
    ret
probe_fixup:
    mov     x0, #-1
    ret
.size probe_read32, . - probe_read32

.balign 2048
vectors:
    // Current EL with SP0: unexpected.
    .rept 4
    b       unexpected_exception
    .balign 128
    .endr
    // Current EL with SPx, synchronous: the probe fixup or a fatal fault.
    b       sync_spx
    .balign 128
    .rept 11
    b       unexpected_exception
    .balign 128
    .endr

// Uses only x9/x10, which probe_read32's callers treat as clobbered.
sync_spx:
    mrs     x9, elr_el1
    adr     x10, probe_insn
    cmp     x9, x10
    b.ne    unexpected_exception
    mrs     x9, esr_el1
    lsr     x9, x9, #26
    cmp     x9, #0x25           // data abort taken without a change in EL
    b.ne    unexpected_exception
    adr     x10, probe_fixup
    msr     elr_el1, x10
    eret

unexpected_exception:
    msr     daifset, #0xf
    mrs     x0, esr_el1
    mrs     x1, elr_el1
    mrs     x2, far_el1
    ldr     x3, =__stack_top
    mov     sp, x3
    b       boot_fault
    .ltorg
