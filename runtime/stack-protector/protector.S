// Link into C04's libSystem. The launcher seeds this word before EL0 entry.
.data
.p2align 3
.globl ___stack_chk_guard
___stack_chk_guard:
    .quad 0

.text
.p2align 2
.globl ___stack_chk_fail
___stack_chk_fail:
    mov w0, #127
    mov x16, #1
    svc #0x80
    brk #0xc42
    b ___stack_chk_fail
