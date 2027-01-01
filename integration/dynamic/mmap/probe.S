// x0 is the L05-6 case number. Run the same image for every control.
.globl _start
_start:
    mov x19, x0
    mov x0, #0
    mov x1, #16385
    mov x2, #3
    mov x3, #0x1002
    cmp x19, #2
    b.ne 1f
    mov x3, #2
1:  cmp x19, #3
    b.ne 2f
    mov x3, #0x1012
2:  mov x4, #-1
    mov x5, #0
    mov x16, #197
    svc #0x80
    b.cs error
    cmp x19, #2
    b.hs bad
    mov x20, x0
    // A range crossing the lower boundary must leave both pages intact.
    sub x0, x20, #4, lsl #12
    mov x1, #32768
    mov x16, #73
    svc #0x80
    b.cc bad
    cmp x0, #22
    b.ne bad
    strb wzr, [x20]
    add x21, x20, #4, lsl #12
    ldrb w8, [x21]
    cbnz w8, bad
    mov w8, #65
    strb w8, [x21]
    ldrb w9, [x21]
    cmp w9, w8
    b.ne bad
    mov x0, x21
    mov x1, #1
    mov x2, #1
    mov x16, #74
    svc #0x80
    b.cs bad
    // Exercise a kernel copy from the same F02 mapping.
    mov x0, #1
    mov x1, x21
    mov x2, #1
    mov x16, #4
    svc #0x80
    b.cs bad
    cmp x0, #1
    b.ne bad
    cbz x19, unmap
    strb wzr, [x21]
    b bad
unmap:
    mov x0, x21
    mov x1, #1
    mov x16, #73
    svc #0x80
    b.cs bad
    mov x0, x21
    mov x1, #1
    mov x2, #1
    mov x16, #74
    svc #0x80
    b.cc bad
    cmp x0, #12
    b.ne bad
    // Leave page one live for exit teardown.
    mov x0, #37
    b exit
error:
    cmp x19, #2
    b.lo bad
exit:
    mov x16, #1
    svc #0x80
bad:
    brk #1
