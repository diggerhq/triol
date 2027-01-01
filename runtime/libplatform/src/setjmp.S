/* L06-1 libsystem_platform: _setjmp/_longjmp, setjmp/longjmp, sigsetjmp/siglongjmp.
 * Apache-2.0, original code, from the AAPCS64 callee-saved set (x19-x29, lr, sp, the
 * low 64 bits of v8-v15) and Darwin's public jmp_buf size (_JBLEN 48 ints = 192 bytes;
 * sigjmp_buf 196). The layout inside the buffer is Tirol's own (Darwin's is private
 * and mangles fp/lr/sp; this one does not):
 *
 *   0 x19 x20 | 16 x21 x22 | 32 x23 x24 | 48 x25 x26 | 64 x27 x28 | 80 fp lr
 *   96 sp     | 112 d8 d9  | 128 d10 d11 | 144 d12 d13 | 160 d14 d15
 *   176 saved signal mask (u32) | 180 1 if the mask was saved (u32) | 184-191 unused
 *
 * setjmp and sigsetjmp(env, nonzero) save the mask with sigprocmask(SIG_BLOCK, NULL,
 * &mask); longjmp/siglongjmp restore it with SIG_SETMASK when the flag is set. The
 * underscore forms never make a system call. A longjmp value of 0 returns 1. */
#include "asm.h"
#define SIG_BLOCK 1
#define SIG_SETMASK 3
    .text

    GLOBAL(_setjmp)
    .p2align 2
SYM(_setjmp):
    str     wzr, [x0, #180]
    b       Lsave

    GLOBAL(setjmp)
    .p2align 2
SYM(setjmp):
    stp     x0, x30, [sp, #-16]!
    add     x2, x0, #176
    mov     x1, #0
    mov     w0, #SIG_BLOCK
    bl      SYM(l06_1_sigprocmask)
    ldp     x0, x30, [sp], #16
    mov     w1, #1
    str     w1, [x0, #180]
Lsave:
    stp     x19, x20, [x0, #0]
    stp     x21, x22, [x0, #16]
    stp     x23, x24, [x0, #32]
    stp     x25, x26, [x0, #48]
    stp     x27, x28, [x0, #64]
    stp     x29, x30, [x0, #80]
    mov     x1, sp
    str     x1, [x0, #96]
    stp     d8, d9, [x0, #112]
    stp     d10, d11, [x0, #128]
    stp     d12, d13, [x0, #144]
    stp     d14, d15, [x0, #160]
    mov     x0, #0
    ret

    GLOBAL(sigsetjmp)
    .p2align 2
SYM(sigsetjmp):
    cbz     w1, SYM(_setjmp)
    b       SYM(setjmp)

    GLOBAL(_longjmp)
    .p2align 2
SYM(_longjmp):
    ldp     x19, x20, [x0, #0]
    ldp     x21, x22, [x0, #16]
    ldp     x23, x24, [x0, #32]
    ldp     x25, x26, [x0, #48]
    ldp     x27, x28, [x0, #64]
    ldp     x29, x30, [x0, #80]
    ldr     x2, [x0, #96]
    mov     sp, x2
    ldp     d8, d9, [x0, #112]
    ldp     d10, d11, [x0, #128]
    ldp     d12, d13, [x0, #144]
    ldp     d14, d15, [x0, #160]
    cmp     w1, #0
#ifdef L06_1_MUTANT_LONGJMP_ZERO
    mov     w0, w1              /* mutant: a value of 0 comes back as 0 */
#else
    csinc   w0, w1, wzr, ne
#endif
    ret

    GLOBAL(longjmp)
    .p2align 2
SYM(longjmp):
    ldr     w2, [x0, #180]
    cbz     w2, SYM(_longjmp)
    stp     x0, x1, [sp, #-16]!
    add     x1, x0, #176
    mov     x2, #0
    mov     w0, #SIG_SETMASK
    bl      SYM(l06_1_sigprocmask)
    ldp     x0, x1, [sp], #16
    b       SYM(_longjmp)

    GLOBAL(siglongjmp)
    .p2align 2
SYM(siglongjmp):
    b       SYM(longjmp)
