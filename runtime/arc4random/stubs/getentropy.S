// STUB (K10-1): C04's protected libSystem has no _getentropy yet; L04 generates the
// real BSD 500 stub in libsystem_kernel. Same raw convention as C04's libsystem.S:
// svc #0x80, x16 = 500, carry set with a positive errno on failure.
.text
.p2align 2
.globl _getentropy
_getentropy:
    mov x16, #500
    svc #0x80
    b.cs 1f
    ret
1:  stp x0, x30, [sp, #-16]!
    bl ___error
    ldp x9, x30, [sp], #16
    str w9, [x0]
    mov w0, #-1
    ret
