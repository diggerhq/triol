// QEMU's single-vCPU bare-metal ELF path supplies a zero-offset physical map.
.section .text.boot, "ax"
.global _start
.type _start, %function
_start:
    msr     daifset, #0xf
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
    // A mismatched EL is diagnosed by boot() before reading EL1 registers.
    b       probe
    .ltorg
.size _start, . - _start

// No interrupt or exception is expected during the single-core SPCR probe.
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
    b       probe_fault
