// Darwin arm64: x1:x0 dividend and quotient, x3:x2 nonzero divisor.
// Consume one dividend bit per round, filling vacated bits with the quotient.
// x5:x4 is the remainder. Its shift fits because the processed prefix
// before each round has at most 127 bits.
.text
.p2align 2
.globl ___udivti3
___udivti3:
    mov x4, xzr
    mov x5, xzr
    mov w8, #128
Lbit:
    adds x0, x0, x0
    adcs x1, x1, x1
    adcs x4, x4, x4
    adc x5, x5, x5
    subs x6, x4, x2
    sbcs x7, x5, x3
    // No borrow means the divisor fits once.
    csel x4, x6, x4, cs
    csel x5, x7, x5, cs
    adc x0, x0, xzr
    subs w8, w8, #1
    b.ne Lbit
    ret
