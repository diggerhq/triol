// Test only. Find the compiler's saved word above the buffer, below
// the caller's frame record. Trap on unexpected frame layout.
.text
.globl _damage
_damage:
    add x0, x0, #32
1:  cmp x0, x29
    b.hs 2f
    ldr x9, [x0], #8
    cmp x9, x1
    b.ne 1b
    eor x9, x9, #1
    stur x9, [x0, #-8]
    ret
2:  brk #42
