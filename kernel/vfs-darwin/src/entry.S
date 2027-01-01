// K05 harness entry (copied from drivers/virtio/src/entry.S, F09): EL1, MMU and caches off, single vCPU, interrupts masked.
.section .text.boot, "ax"
.global _start
.type _start, %function
_start:
    msr     daifset, #0xf
    ldr     x0, =__stack_top
    mov     sp, x0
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
    b       harness_main
    .ltorg
.size _start, . - _start

// No exception is expected: report the syndrome and stop.
.balign 2048
vectors:
    .rept 16
    b       unexpected
    .space  124
    .endr
unexpected:
    msr     daifset, #0xf
    ldr     x0, =__stack_top
    mov     sp, x0
    mrs     x0, esr_el1
    mrs     x1, elr_el1
    mrs     x2, far_el1
    b       harness_exception
