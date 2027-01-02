// Q06 EL0 program, copied into each task's code page (position independent).
// Every routine ends with `svc #0` (step done). `svc #0x5` is the STUB IOKit call
// (IOConnectCallScalarMethod stand-in until K07): x0 = selector, x1..x6 scalars.

.section .rodata.q06_user, "a"
.balign 16
.global q06_user_start, q06_user_end, q06_store, q06_load, q06_call, q06_fill, q06_hash
q06_user_start:

// STORE: str w1, [x0]
q06_store:
    str     w1, [x0]
    svc     #0

// LOAD: w1 = [x0]
q06_load:
    ldr     w1, [x0]
    svc     #0

// CALL: IOSurfaceRoot selector x0, scalars x1..x6 -> x0 = IOReturn, x1..x4 = outputs
q06_call:
    svc     #0x5
    svc     #0

// FILL: x0 = addr, x1 = length (multiple of 4, > 0), w2 = seed.
// Each word is the next value of w2 = w2 * 1103515245 + 12345.
q06_fill:
    movz    w5, #0x4e6d
    movk    w5, #0x41c6, lsl #16
    movz    w6, #0x3039
1:  madd    w2, w2, w5, w6
    str     w2, [x0], #4
    subs    x1, x1, #4
    b.ne    1b
    svc     #0

// HASH: x0 = addr, x1 = length (multiple of 4, > 0) -> x2 = FNV-1a-64 over 32-bit words.
q06_hash:
    movz    x2, #0x2325
    movk    x2, #0x8422, lsl #16
    movk    x2, #0x9ce4, lsl #32
    movk    x2, #0xcbf2, lsl #48
    movz    x4, #0x01b3
    movk    x4, #0x0100, lsl #32
2:  ldr     w3, [x0], #4
    eor     x2, x2, x3
    mul     x2, x2, x4
    subs    x1, x1, #4
    b.ne    2b
    svc     #0

q06_user_end:
