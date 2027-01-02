// SPDX-License-Identifier: Apache-2.0
// Fixed-register Darling _os_cpu_number fallback on a K10 uniprocessor.
// No Linux number is ever sent to Darwin's syscall dispatcher.
.text
.p2align 2
.globl ___linux_syscall
___linux_syscall:
    cmp w0, #168
    b.ne Lrefuse
    cbz x1, Lrefuse
    tst x1, #3
    b.ne Lrefuse
    orr x8, x2, x3
    orr x8, x8, x4
    orr x8, x8, x5
    orr x8, x8, x6
    cbnz x8, Lrefuse

    // kernel/commpage/src/layout.rs: RW_BASE, ACTIVE_CPUS, LOGICAL_CPUS.
    mov x8, #0xfffffc000
    ldrb w9, [x8, #0x34]
    cmp w9, #1
    b.ne Lrefuse
    ldrb w9, [x8, #0x36]
    cmp w9, #1
    b.ne Lrefuse
    str wzr, [x1]
    mov w0, #0
    ret
Lrefuse:
    b _tirol_linux_refusal
