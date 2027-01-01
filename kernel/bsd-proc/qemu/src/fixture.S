// Single shared test window at 0x44000000. First 16 bytes from A08.
// +16 pid, +20 status, +24 write fd, +32 read buffer, +48 path, +64 argv.
.text
.macro call nr
    mov x16, #\nr
    svc #0x80
    b.cs fail
.endm
.global parent
parent:
    mov x19, #0x44000000
    call 42
    mov x20, x0
    str x1, [x19, #24]
    add x0, x19, #16
    add x1, x19, #48
    mov x2, #0
    add x3, x19, #64
    mov x4, #0
    call 244
    cbnz x0, fail

    mov x0, #-1
    add x1, x19, #20
    mov x2, #0
    mov x3, #0
    call 7
    ldr w21, [x19, #16]
    cmp w0, w21
    b.ne fail
    ldr w22, [x19, #20]
    cmp w22, #768
    b.ne fail

    mov x0, x20
    add x1, x19, #32
    mov x2, #16
    call 3
    cmp x0, #16
    b.ne fail
    mov x0, #1
    add x1, x19, #32
    mov x2, #16
    call 4

    mov x0, x21
    mov x1, #0
    mov x16, #37
    svc #0x80
    b.cc fail
    cmp x0, #3
    b.ne fail
    mov x0, #-1
    mov x1, #0
    mov x2, #0
    mov x3, #0
    mov x16, #7
    svc #0x80
    b.cc fail
    cmp x0, #10
    b.ne fail
    mov x0, #0
    call 1
fail:
    brk #1

.global child
child:
    mov x19, #0x44000000
    ldr x0, [x19, #24]
    mov x1, x19
    mov x2, #16
    call 4
    cmp x0, #16
    b.ne fail
    mov x0, #3
    call 1
    b fail
