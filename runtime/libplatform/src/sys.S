/* L06-1 libsystem_platform: the system interface. Apache-2.0, original code.
 * Raw Darwin calls (A02/L04 facts: svc #0x80, number in x16, carry set on error with
 * a positive errno in x0). Numbers from runtime/libsystem_kernel/facts/xnu-l04.json:
 * sigprocmask 48, ulock_wait 515, ulock_wake 516. The image imports nothing, so these
 * do not go through libsystem_kernel. The host vectors replace this file with
 * tests/sys_fake.c. */
#include "asm.h"
    .text

    GLOBAL(l06_1_tsd)
    HIDE(l06_1_tsd)
    .p2align 2
SYM(l06_1_tsd):
    mrs     x0, tpidrro_el0
    ret

/* void l06_1_sigprocmask(int how, const u32 *set, u32 *old): errors are ignored
 * (setjmp has no way to report one; the only failure is a bad pointer). */
    GLOBAL(l06_1_sigprocmask)
    HIDE(l06_1_sigprocmask)
    .p2align 2
SYM(l06_1_sigprocmask):
    mov     x16, #48
    svc     #0x80
    ret

/* int l06_1_ulock_wait(op, addr, value, timeout) and l06_1_ulock_wake(op, addr, wake):
 * return the result, or minus the errno when carry is set (ULF_NO_ERRNO style). */
    GLOBAL(l06_1_ulock_wait)
    HIDE(l06_1_ulock_wait)
    .p2align 2
SYM(l06_1_ulock_wait):
    mov     x16, #515
    svc     #0x80
    b.lo    1f
    neg     w0, w0
1:  ret

    GLOBAL(l06_1_ulock_wake)
    HIDE(l06_1_ulock_wake)
    .p2align 2
SYM(l06_1_ulock_wake):
    mov     x16, #516
    svc     #0x80
    b.lo    1f
    neg     w0, w0
1:  ret

    GLOBAL(l06_1_yield)
    HIDE(l06_1_yield)
    .p2align 2
SYM(l06_1_yield):
    yield
    ret

/* Misuse of a lock or once: stop here, reason in x0. */
    GLOBAL(l06_1_trap)
    HIDE(l06_1_trap)
    .p2align 2
SYM(l06_1_trap):
    brk     #0x6101
    b       SYM(l06_1_trap)
