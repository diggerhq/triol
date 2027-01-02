/* L01 test harness, EL0 system-call shim (test configuration only). Apache-2.0.
 * Implements the driver's ctl() on Darwin arm64 calls (svc #0x80, number in x16):
 * threads are bsdthread_register / bsdthread_create (PTHREAD_START_CUSTOM) /
 * bsdthread_terminate and joins are ulock_wait / ulock_wake, all served by K01.
 * It stands in for libpthread, which no merged component provides yet. */
#include "common.h"

#define SYS_EXIT 1
#define SYS_WRITE 4
#define SYS_BSDTHREAD_CREATE 360
#define SYS_BSDTHREAD_TERMINATE 361
#define SYS_BSDTHREAD_REGISTER 366
#define SYS_ULOCK_WAIT 515
#define SYS_ULOCK_WAKE 516
#define SYS_SWTCH_PRI (-59l) /* Mach trap; the harness kernel takes it as a yield */
#define PTHREAD_START_CUSTOM 0x01000000ul
#define PTHREAD_START_TSD_BASE_SET 0x10000000ul
#define UL_COMPARE_AND_WAIT 1ul
#define ULF_WAKE_ALL 0x100ul
#define PTHSIZE 0x1000ul
#define TSD_OFF 0xe0ul /* TSD_SLOTS words fit after it in one pthread_t */
#define MTS_SLOT 3     /* _PTHREAD_TSD_SLOT_MACH_THREAD_SELF */
#define REG_SIZE 56ul  /* struct _pthread_registration_data */

_Static_assert(TSD_OFF + TSD_SLOTS * 8 <= PTHSIZE, "TSD inside pthread_t");

static u64 sys(i64 nr, u64 a0, u64 a1, u64 a2, u64 a3, u64 a4, u64 *carry) {
  register u64 x0 __asm__("x0") = a0;
  register u64 x1 __asm__("x1") = a1;
  register u64 x2 __asm__("x2") = a2;
  register u64 x3 __asm__("x3") = a3;
  register u64 x4 __asm__("x4") = a4;
  register u64 x5 __asm__("x5") = 0;
  register i64 x16 __asm__("x16") = nr;
  u64 nzcv;
  __asm__ volatile("svc #0x80\n\tmrs %[f], nzcv"
                   : "+r"(x0), "+r"(x1), [f] "=r"(nzcv)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(x16)
                   : "cc", "memory");
  if (carry) *carry = (nzcv >> 29) & 1;
  return x0;
}
#define SYS(nr, a, b, c, d, e) sys((nr), (u64)(a), (u64)(b), (u64)(c), (u64)(d), (u64)(e), 0)

static u8 pth[MAX_THREADS][PTHSIZE] __attribute__((aligned(16)));
static u8 stacks[MAX_THREADS][16384] __attribute__((aligned(16)));
static struct {
  u64 entry, arg, shared;
} rec[MAX_THREADS];
static volatile u32 gate[MAX_THREADS];
static u64 nspawned, registered, starts, bad_starts;

static u64 tpidrro(void) {
  u64 t;
  __asm__ volatile("mrs %0, TPIDRRO_EL0" : "=r"(t));
  return t;
}

/* The registered thread start: _pthread_start(self, kport, fun, arg, stack, flags). */
static void __attribute__((noreturn)) thread_start(u64 me, u64 kport, u64 fun, u64 i, u64 stack,
                                                   u64 flags) {
  (void)stack;
  u64 *tsd = (u64 *)tpidrro();
  /* Port slot first: a later create that shares this pthread_t (negative control)
   * marks it shared before K01 overwrites the slot. */
  int port_ok = __atomic_load_n(&tsd[MTS_SLOT], __ATOMIC_ACQUIRE) == kport ||
                __atomic_load_n(&rec[i].shared, __ATOMIC_ACQUIRE);
  int good = (flags & PTHREAD_START_TSD_BASE_SET) && (u64)tsd == me + TSD_OFF &&
             fun == rec[i].entry && port_ok;
  __atomic_fetch_add(&starts, 1, __ATOMIC_RELAXED);
  if (!good) __atomic_fetch_add(&bad_starts, 1, __ATOMIC_RELAXED);
  ((void (*)(u64))fun)(rec[i].arg);
  __atomic_store_n(&gate[i], 1, __ATOMIC_RELEASE);
  SYS(SYS_ULOCK_WAKE, UL_COMPARE_AND_WAIT | ULF_WAKE_ALL, &gate[i], 0, 0, 0);
  SYS(SYS_BSDTHREAD_TERMINATE, 0, 0, kport, 0, 0);
  for (;;) SYS(SYS_EXIT, 80, 0, 0, 0, 0);
}

static void wq_start(void) { SYS(SYS_EXIT, 81, 0, 0, 0, 0); }

static int do_register(void) {
  static u64 reg[REG_SIZE / 8];
  reg[0] = REG_SIZE;                                    /* version */
  ((u32 *)reg)[24 / 4] = (u32)TSD_OFF;                  /* tsd_offset */
  ((u32 *)reg)[32 / 4] = MTS_SLOT * 8;                  /* mach_thread_self_offset */
  u64 c = 1;
  sys(SYS_BSDTHREAD_REGISTER, (u64)thread_start, (u64)wq_start, PTHSIZE, (u64)reg, REG_SIZE, &c);
  return !c;
}

static u64 spawn(u64 entry, u64 arg, i64 share) {
  if (!registered) registered = do_register();
  u64 i = ++nspawned; /* slots are never reused within a run */
  if (!registered || i >= MAX_THREADS) return (u64)-1;
  int shared = share > 0 && (u64)share < i;
  rec[i].entry = entry;
  rec[i].arg = arg;
  rec[i].shared = (u64)shared;
  if (shared) __atomic_store_n(&rec[share].shared, 1, __ATOMIC_RELEASE);
  gate[i] = 0;
  u8 *p = pth[shared ? share : (i64)i];
  if (!shared)
    for (u64 k = 0; k < PTHSIZE; k++) p[k] = 0;
  u64 c = 1;
  u64 r = sys(SYS_BSDTHREAD_CREATE, entry, i, (u64)(stacks[i] + sizeof stacks[i]), (u64)p,
              PTHREAD_START_CUSTOM, &c);
  return c || r != (u64)p ? (u64)-1 : i;
}

static void join(u64 i) {
  while (!__atomic_load_n(&gate[i], __ATOMIC_ACQUIRE))
    SYS(SYS_ULOCK_WAIT, UL_COMPARE_AND_WAIT, &gate[i], 0, 0, 0);
}

u64 ctl(u64 op, u64 a0, u64 a1, u64 a2) {
  switch (op) {
  case CTL_PRINT: {
    static char b[200];
    u64 n = 0;
    for (; n < a1 && n < sizeof b - 1; n++) b[n] = ((const char *)a0)[n];
    b[n++] = '\n';
    return SYS(SYS_WRITE, 1, b, n, 0, 0);
  }
  case CTL_SPAWN:
    return spawn(a0, a1, (i64)a2);
  case CTL_YIELD:
    return SYS(SYS_SWTCH_PRI, 0, 0, 0, 0, 0);
  case CTL_JOIN:
    join(a0);
    return 0;
  case CTL_TICKS: {
    register u64 x0 __asm__("x0") = 0;
    register u64 x16 __asm__("x16") = CTL_TICKS;
    __asm__ volatile("svc #0x7e" : "+r"(x0) : "r"(x16) : "memory");
    return x0;
  }
  case CTL_END:
    for (;;) SYS(SYS_EXIT, a0, 0, 0, 0, 0);
  case CTL_STARTS:
    *(u64 *)a0 = bad_starts;
    return starts;
  case CTL_SYSCALL:
    return SYS((i64)a0, a1, a2, 0, 0, 0);
  }
  return (u64)-1;
}
