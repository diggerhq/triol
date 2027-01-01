/* L04-1 stub of L06's per-thread TSD (test configuration only). Apache-2.0, original code.
 *
 * STUB: L06 (runtime/libpthread, PR #211) is not on main. This header models only what
 * libsystem_kernel relies on, from docs/decisions.md (2027-01-01 Darwin TSD layout row):
 *   TPIDRRO_EL0 -> TSD, an array of at least 512 64-bit words (F08-4's launch TSD size);
 *   slot 0 = pthread_t (the launcher may seed it with the TSD base first);
 *   slot 1 = int * to the thread's errno, the thread's own err_no word, set by libpthread;
 *   slot 2 = MIG reply port (a value, owned by mach_msg.c).
 * The err_no word lives in the thread structure, outside the TSD, as with a real
 * pthread_t, so a store into slot 1 and a store through slot 1 land in different words.
 * Replace with L06's header once it lands. */
#ifndef L04_L06_TSD_STUB_H
#define L04_L06_TSD_STUB_H
#define STUB_TSD_WORDS 512
#define STUB_TSD_SELF 0
#define STUB_TSD_ERRNO 1
#define STUB_TSD_MIG_REPLY 2

struct stub_thread {
  u64 sig;          /* marker, checked for stray writes */
  i32 err_no;       /* what slot 1 points at */
  i32 guard;        /* must never change */
  u64 tsd[STUB_TSD_WORDS] __attribute__((aligned(16)));
};

/* What libpthread does for a new thread: self in slot 0, &err_no in slot 1. */
static inline void stub_thread_init(struct stub_thread *t, u64 sig) {
  for (u64 i = 0; i < STUB_TSD_WORDS; i++) t->tsd[i] = 0;
  t->sig = sig;
  t->err_no = 0;
  t->guard = 0x6a6a6a6a;
  t->tsd[STUB_TSD_SELF] = (u64)t;
  t->tsd[STUB_TSD_ERRNO] = (u64)&t->err_no;
}

/* What a launcher does before libpthread runs: slot 0 seeded with the TSD base, slot 1 NULL. */
static inline void stub_launch_tsd_init(struct stub_thread *t, u64 sig) {
  stub_thread_init(t, sig);
  t->tsd[STUB_TSD_SELF] = (u64)t->tsd;
  t->tsd[STUB_TSD_ERRNO] = 0;
}
#endif
