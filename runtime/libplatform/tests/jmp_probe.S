/* L06-1 host vectors: register probe for setjmp/longjmp. Apache-2.0, original code.
 * int jmp_probe(void *buf, u64 out[19], int (*set)(void *, int), void (*jump)(void *, int),
 *               int val, int arg)
 * Loads known values into x19-x28 and d8-d15, calls set(buf, arg) from this frame, which
 * stays live until after the jump (so sigsetjmp is called directly, never through a
 * wrapper whose frame would be dead by the time of the jump). On the first return it
 * clobbers all of them and calls jump(buf, val). On the second return it stores the
 * return value and the registers into out (the second return is reported even when
 * the value is 0, so a broken longjmp cannot loop): out[0] value, out[1..10] x19-x28,
 * out[11..18] d8-d15. Everything the probe needs after the jump lives on its stack,
 * so a wrong sp or fp shows up as a crash or garbage. Returns 0. */
    .text
    .globl jmp_probe
    .p2align 2
jmp_probe:
    stp     x29, x30, [sp, #-16]!
    mov     x29, sp
    sub     sp, sp, #192
    stp     x19, x20, [sp, #48]
    stp     x21, x22, [sp, #64]
    stp     x23, x24, [sp, #80]
    stp     x25, x26, [sp, #96]
    stp     x27, x28, [sp, #112]
    stp     d8, d9, [sp, #128]
    stp     d10, d11, [sp, #144]
    stp     d12, d13, [sp, #160]
    stp     d14, d15, [sp, #176]
    stp     x0, x1, [sp, #0]
    stp     x2, x3, [sp, #16]
    str     w4, [sp, #32]
    str     w5, [sp, #36]
    str     xzr, [sp, #40]      /* returns from set so far */
    movz    x19, #0x1919
    movk    x19, #0xa019, lsl #48
    add     x20, x19, #1
    add     x21, x19, #2
    add     x22, x19, #3
    add     x23, x19, #4
    add     x24, x19, #5
    add     x25, x19, #6
    add     x26, x19, #7
    add     x27, x19, #8
    add     x28, x19, #9
    add     x9, x19, #0x100
    fmov    d8, x9
    add     x9, x9, #1
    fmov    d9, x9
    add     x9, x9, #1
    fmov    d10, x9
    add     x9, x9, #1
    fmov    d11, x9
    add     x9, x9, #1
    fmov    d12, x9
    add     x9, x9, #1
    fmov    d13, x9
    add     x9, x9, #1
    fmov    d14, x9
    add     x9, x9, #1
    fmov    d15, x9
    ldr     x0, [sp, #0]
    ldr     w1, [sp, #36]
    ldr     x9, [sp, #16]
    blr     x9
    ldr     x9, [sp, #40]       /* memory survives the jump */
    add     x9, x9, #1
    str     x9, [sp, #40]
    cmp     x9, #1
    b.ne    1f                  /* second return: report, whatever the value */
    cbnz    w0, 1f
    mov     x19, #0
    mov     x20, #0
    mov     x21, #0
    mov     x22, #0
    mov     x23, #0
    mov     x24, #0
    mov     x25, #0
    mov     x26, #0
    mov     x27, #0
    mov     x28, #0
    movi    d8, #0
    movi    d9, #0
    movi    d10, #0
    movi    d11, #0
    movi    d12, #0
    movi    d13, #0
    movi    d14, #0
    movi    d15, #0
    ldr     x0, [sp, #0]
    ldr     w1, [sp, #32]
    ldr     x9, [sp, #24]
    blr     x9
    brk     #1                  /* jump returned */
1:  ldr     x9, [sp, #8]
    sxtw    x0, w0
    str     x0, [x9, #0]
    stp     x19, x20, [x9, #8]
    stp     x21, x22, [x9, #24]
    stp     x23, x24, [x9, #40]
    stp     x25, x26, [x9, #56]
    stp     x27, x28, [x9, #72]
    stp     d8, d9, [x9, #88]
    stp     d10, d11, [x9, #104]
    stp     d12, d13, [x9, #120]
    stp     d14, d15, [x9, #136]
    ldp     x19, x20, [sp, #48]
    ldp     x21, x22, [sp, #64]
    ldp     x23, x24, [sp, #80]
    ldp     x25, x26, [sp, #96]
    ldp     x27, x28, [sp, #112]
    ldp     d8, d9, [sp, #128]
    ldp     d10, d11, [sp, #144]
    ldp     d12, d13, [sp, #160]
    ldp     d14, d15, [sp, #176]
    mov     w0, #0
    mov     sp, x29
    ldp     x29, x30, [sp], #16
    ret

    .globl _start
    .p2align 2
_start:
    mov     x0, sp
    bl      cstart
    brk     #2
