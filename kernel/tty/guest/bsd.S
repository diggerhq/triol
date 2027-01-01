// Three-argument subset. Collapse errno to -1, fork child to 0.
.text
.globl _bsd
.p2align 2
_bsd:
    mov x16, x3
    svc #0x80
    b.cs 1f
    cmp x16, #2
    b.ne 2f
    cbz x1, 2f
    mov x0, #0
2:  ret
1:  mov x0, #-1
    ret
