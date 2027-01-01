// Darwin arm64: the first variadic argument is on the caller's stack.
// L04's fixed-argument ___open instead takes mode in w2.
.text
.p2align 2
.globl _open
_open:
    mov w2, wzr
    tbz w1, #9, ___open  // O_CREAT
    ldr w2, [sp]
.globl ___open
___open:
    mov x16, #5
    b Lcall

.globl _read
_read:
    mov x16, #3
    b Lcall

#ifndef OMIT_CLOSE
.globl _close
_close:
    mov x16, #6
#endif
Lcall:
    svc #0x80
    b.cs Lerror
    ret
Lerror:
    stp x0, x30, [sp, #-16]!
    bl ___error
    ldp x9, x30, [sp], #16
    str w9, [x0]
    mov x0, #-1
    ret
