// Darwin AArch64. Negative errno for BSD, plain result for Mach.
.text
.p2align 2
.globl _trap
_trap:
    mov x16, x7
    tbnz x7, #63, Lmach
    svc #0x80
    cneg x0, x0, cs
    ret
Lmach:
    svc #0x80
    ret

// Preserve context, infostyle and token across the C handler in saved
// registers. sigreturn restores the interrupted state including these.
.globl _trampoline
_trampoline:
    mov x19, x4
    mov x20, x1
    mov x21, x5
    mov x9, x0
    mov x0, x2
    mov x1, x3
    mov x2, x4
    blr x9
    mov x0, x19
    mov x1, x20
    mov x2, x21
    mov x16, #184
    svc #0x80
    brk #1
