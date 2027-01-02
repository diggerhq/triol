/* R02: the raw calls libdispatch makes. Apache-2.0, original code.
 *
 * On Darwin these go through libsystem_kernel (__ulock_wait, __ulock_wake). Tirol has
 * no dyld yet, so the library makes them itself with the A02 convention: svc #0x80,
 * x16 = number, carry set = failure with a positive errno in x0. */
#include "internal.h"

u64 r02_sys(i64 nr, u64 a0, u64 a1, u64 a2, u64 a3, int *err) {
  register u64 x0 __asm__("x0") = a0;
  register u64 x1 __asm__("x1") = a1;
  register u64 x2 __asm__("x2") = a2;
  register u64 x3 __asm__("x3") = a3;
  register i64 x16 __asm__("x16") = nr;
  u64 nzcv;
  __asm__ volatile("svc #0x80\n\tmrs %[f], nzcv"
                   : "+r"(x0), "+r"(x1), "+r"(x2), "+r"(x3), [f] "=r"(nzcv)
                   : "r"(x16)
                   : "memory", "cc", "x4", "x5", "x6", "x7", "x8", "x9", "x10", "x11", "x12",
                     "x13", "x14", "x15", "x17");
  int c = (nzcv >> 29) & 1;
  if (err) *err = c ? (int)x0 : 0;
  return x0;
}

int r02_ulock_wait(u32 op, void *addr, u64 value) {
  /* timeout 0 = none (K01 refuses timed waits until F03 has timeouts). */
  return (int)r02_sys(SYS_ULOCK_WAIT, op | ULF_NO_ERRNO, (u64)addr, value, 0, 0);
}

void r02_ulock_wake(u32 op, void *addr, int all) {
  int r = (int)r02_sys(SYS_ULOCK_WAKE, op | ULF_NO_ERRNO | (all ? ULF_WAKE_ALL : 0), (u64)addr, 0,
                       0, 0);
  if (r != 0 && r != -ENOENT) r02_unsupported(U_KERNEL);
}

u64 *r02_tsd(void) {
  u64 v;
  __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(v));
  return (u64 *)(v & ~7ul); /* low bits may carry a CPU number on Apple silicon */
}

void r02_unsupported(u64 id) {
  register u64 x16 __asm__("x16") = id;
  for (;;) __asm__ volatile("brk #0x5202" : : "r"(x16) : "memory");
}

void r02_crash(u64 id) {
  register u64 x16 __asm__("x16") = id;
  for (;;) __asm__ volatile("brk #0x5203" : : "r"(x16) : "memory");
}

void r02_lock(u32 *l) {
  u32 z = 0;
  if (CAS(l, &z, 1)) return;
  /* Contended: mark 2 and sleep while it stays 2. */
  while (XCHG(l, 2) != 0) {
    int r = r02_ulock_wait(UL_COMPARE_AND_WAIT, l, 2);
    if (r < 0 && r != -EINTR && r != -EFAULT) r02_unsupported(U_KERNEL);
  }
}

void r02_unlock(u32 *l) {
  if (XCHG(l, 0) == 2) r02_ulock_wake(UL_COMPARE_AND_WAIT, l, 0);
}
