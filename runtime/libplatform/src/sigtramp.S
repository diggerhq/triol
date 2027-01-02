/* L06-1 libsystem_platform: the signal trampoline. Apache-2.0, original code.
 * Entry registers as the XNU arm64 sendsig convention states them (public interface
 * fact): x0 handler, x1 infostyle, x2 signal, x3 siginfo_t *, x4 ucontext *, x5 token.
 * Call handler(signal, siginfo, ucontext) (a one-argument handler ignores the rest),
 * then __sigreturn(ucontext, infostyle, token), BSD 184 through libsystem_kernel. If
 * sigreturn ever returns, trap. Not yet exercised by a Tirol kernel (see README). */
#include "asm.h"
    .text
    GLOBAL(l06_1_sigtramp)
    HIDE(l06_1_sigtramp)
    .p2align 2
SYM(l06_1_sigtramp):
    mov     x19, x1             /* callee-saved: survive the handler */
    mov     x20, x4
    mov     x21, x5
    mov     x16, x0
    mov     w0, w2
    mov     x1, x3
    mov     x2, x4
    blr     x16
    mov     x0, x20
    mov     w1, w19
    mov     x2, x21
    bl      SYM(__sigreturn)
    mov     w0, #10             /* TRAP_SIGRETURN */
    bl      SYM(l06_1_trap)
