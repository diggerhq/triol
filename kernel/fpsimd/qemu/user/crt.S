// EL0 entry for the B08 user program: call main, exit with its result
// through the Darwin BSD exit call (x16 = 1, svc #0x80). Original, Apache-2.0.
    .section .text.start, "ax"
    .globl  _start
_start:
    bl      main
    mov     x16, #1
    svc     #0x80
    udf     #1
