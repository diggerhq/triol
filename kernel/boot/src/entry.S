// QEMU's single-vCPU bare-metal ELF path supplies a zero-offset physical map.
// AZ02's UEFI stub enters here too, with x0 = its boot-info block (A01-1).
// x0 is kept in x19 until boot(x0) decides whether to trust it.
.section .text.boot, "ax"
.global _start
.type _start, %function
_start:
    msr     daifset, #0xf
    mov     x19, x0
    ldr     x1, =__stack_top
    mov     sp, x1
    mrs     x1, CurrentEL
    cmp     x1, #4
    b.ne    2f
    adr     x1, vectors
    msr     vbar_el1, x1
    isb
    ldr     x1, =__bss_start
    ldr     x2, =__bss_end
1:
    cmp     x1, x2
    b.hs    2f
    stp     xzr, xzr, [x1], #16
    b       1b
2:
    // A mismatched EL is diagnosed by boot() before reading EL1 registers.
    mov     x0, x19
    b       boot
    .ltorg
.size _start, . - _start

// No interrupt or exception is expected during the single-core boot probe.
.balign 2048
vectors:
    .rept 16
    b       unexpected_exception
    .space  124
    .endr

unexpected_exception:
    msr     daifset, #0xf
    ldr     x0, =__stack_top
    mov     sp, x0
    b       boot_fault
