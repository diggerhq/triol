/* L06: the few raw calls libpthread makes. Apache-2.0, original code.
 *
 * Darwin's libpthread reaches the kernel through libsystem_kernel (L04). Tirol has no
 * dyld yet (no binds can be resolved when these bytes are loaded raw), so this dylib
 * makes its own calls with the same convention L04 generates (A02 facts): svc #0x80,
 * x16 = number (negative for Mach traps), carry set = failure with positive errno in
 * x0. See README "Stubs". */
#include "internal.h"

u64 l06_sys(i64 nr, u64 a0, u64 a1, u64 a2, u64 a3, u64 a4, u64 a5, int *err) {
  register u64 x0 __asm__("x0") = a0;
  register u64 x1 __asm__("x1") = a1;
  register u64 x2 __asm__("x2") = a2;
  register u64 x3 __asm__("x3") = a3;
  register u64 x4 __asm__("x4") = a4;
  register u64 x5 __asm__("x5") = a5;
  register i64 x16 __asm__("x16") = nr;
  u64 nzcv;
  __asm__ volatile("svc #0x80\n\tmrs %[f], nzcv"
                   : "+r"(x0), "+r"(x1), "+r"(x2), "+r"(x3), "+r"(x4), "+r"(x5), [f] "=r"(nzcv)
                   : "r"(x16)
                   : "memory", "cc");
  int c = (nzcv >> 29) & 1;
  if (err) *err = c ? (int)x0 : 0;
  return x0;
}

u64 l06_mach(i64 nr, u64 a0) { return l06_sys(nr, a0, 0, 0, 0, 0, 0, 0); }

void l06_unsupported(u64 id) {
  register u64 x16 __asm__("x16") = id;
  for (;;) __asm__ volatile("brk #0x4c06" : : "r"(x16) : "memory");
}

u64 *l06_tsd(void) {
  u64 v;
  __asm__("mrs %0, tpidrro_el0" : "=r"(v));
  /* On Apple silicon the low 3 bits carry the CPU number. */
  return (u64 *)(v & ~7ul);
}

/* Returns 0 or a negative errno (ULF_NO_ERRNO). */
int l06_ulock_wait(u32 op, void *addr, u32 value) {
  return (int)l06_sys(SYS_ULOCK_WAIT, op | ULF_NO_ERRNO, (u64)addr, value, 0, 0, 0, 0);
}

void l06_ulock_wake(u32 op, void *addr) {
  int r = (int)l06_sys(SYS_ULOCK_WAKE, op | ULF_NO_ERRNO, (u64)addr, 0, 0, 0, 0, 0);
  if (r != 0 && r != -ENOENT) l06_unsupported(U_INTERNAL);
}

/* Clang may turn zeroing loops into memset calls; keep them inside this image (no dyld
 * binds). The volatile store stops the loop being turned back into a call. */
void *memset(void *d, int c, unsigned long n) {
  volatile unsigned char *p = d;
  while (n--) *p++ = (unsigned char)c;
  return d;
}

/* ___chkstk_darwin (arm64 convention: x9 = bytes the caller is about to allocate below sp).
 * Touches one word in every page from sp down to sp - x9 so a guard page faults here, in
 * order, rather than being skipped. Preserves every register; only memory below sp and the
 * flags change. */
__asm__(".globl ____chkstk_darwin\n"
        ".p2align 2\n"
        "____chkstk_darwin:\n"
        "  stp x10, x11, [sp, #-16]!\n"
        "  add x10, sp, #16\n"           /* caller's sp */
        "  sub x11, x10, x9\n"           /* lowest address to be used */
        "1:\n"
        "  sub x10, x10, #0x4000\n"
        "  cmp x10, x11\n"
        "  b.lo 2f\n"
        "  ldr xzr, [x10]\n"
        "  b 1b\n"
        "2:\n"
        "  ldr xzr, [x11]\n"
        "  ldp x10, x11, [sp], #16\n"
        "  ret\n");
