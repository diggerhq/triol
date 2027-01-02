/* L06-1 libsystem_platform: os_unfair_lock, OSAtomic, OSSpinLock and os_once.
 * Apache-2.0, original code, written from the public headers' documented behaviour
 * (os/lock.h, libkern/OSAtomic*.h, os/once_private.h names) and the Darwin TSD
 * decision in docs/decisions.md.
 *
 * Owner identity. A lock word holds its owner's 32-bit id with bit 0 set while there
 * are no waiters; a waiter clears bit 0 before it sleeps in a UL_UNFAIR_LOCK ulock, so
 * the unlocker knows to wake it. This is the same word format L06 (#211) uses, so a
 * lock taken by one library can be released by the other. The id is the thread's
 * Mach port in TSD slot 3 (L06 fills it for every thread it makes). Before libpthread
 * has run (TPIDRRO_EL0 zero, or slot 3 still zero) there is only the initial thread,
 * and it uses INITIAL_OWNER. A slot 3 value with bit 0 clear cannot be told apart from
 * "has waiters" and traps.
 *
 * Misuse traps (brk #0x6101 with the reason in x0): unlocking a lock this thread does
 * not hold, locking one it already holds, a failed owner assertion, re-entering an
 * os_once from its own initializer. Darwin crashes the process in the same cases. */
#include "platform.h"

#define INITIAL_OWNER 0xfffffff1u
#define TSD_MACH_THREAD_SELF 3
#define EINTR 4

typedef struct { u32 opaque; } os_unfair_lock;

HIDDEN u32 l06_1_owner(void) {
  u64 tsd = l06_1_tsd();
  if (tsd) {
    u32 port = (u32)((volatile u64 *)tsd)[TSD_MACH_THREAD_SELF];
    if (port) {
      if (!(port & 1)) l06_1_trap(TRAP_NO_OWNER_ID);
      return port;
    }
  }
  return INITIAL_OWNER;
}

static int cas32(u32 *p, u32 *expect, u32 v, int success) {
  return __atomic_compare_exchange_n(p, expect, v, 0, success, __ATOMIC_RELAXED);
}

static void unfair_lock(u32 *w) {
  u32 me = l06_1_owner();
  u32 want = me;
  for (;;) {
    u32 cur = 0;
    if (cas32(w, &cur, want, __ATOMIC_ACQUIRE)) return;
    if ((cur | 1) == me) l06_1_trap(TRAP_RECURSIVE_LOCK);
    if (cur & 1) {
      /* Mark "has waiters" before sleeping; retry if the word moved. */
      if (!cas32(w, &cur, cur & ~1u, __ATOMIC_RELAXED)) continue;
      cur &= ~1u;
    }
    int r = l06_1_ulock_wait(UL_UNFAIR_LOCK | ULF_NO_ERRNO, w, cur, 0);
    if (r < 0 && r != -EINTR) l06_1_trap(TRAP_ULOCK);
    /* Other threads may still wait: keep their mark when we take the lock. */
    want = me & ~1u;
  }
}

static void unfair_unlock(u32 *w) {
  u32 me = l06_1_owner();
  u32 cur = __atomic_load_n(w, __ATOMIC_RELAXED);
  for (;;) {
#ifndef L06_1_MUTANT_UNLOCK_ANY_OWNER
    if (cur == 0) l06_1_trap(TRAP_UNLOCK_UNLOCKED);
    if ((cur | 1) != me) l06_1_trap(TRAP_UNLOCK_NOT_OWNER);
#endif
    if (cas32(w, &cur, 0, __ATOMIC_RELEASE)) break;
  }
  if (!(cur & 1)) l06_1_ulock_wake(UL_UNFAIR_LOCK | ULF_NO_ERRNO, w, 0);
}

EXPORT void os_unfair_lock_lock(os_unfair_lock *l) { unfair_lock(&l->opaque); }
EXPORT void os_unfair_lock_lock_with_options(os_unfair_lock *l, u32 options) {
  (void)options; /* options tune spinning and adaptive waits; the lock is the same */
  unfair_lock(&l->opaque);
}
EXPORT void os_unfair_lock_unlock(os_unfair_lock *l) { unfair_unlock(&l->opaque); }
EXPORT _Bool os_unfair_lock_trylock(os_unfair_lock *l) {
  u32 cur = 0;
  return cas32(&l->opaque, &cur, l06_1_owner(), __ATOMIC_ACQUIRE);
}
EXPORT void os_unfair_lock_assert_owner(const os_unfair_lock *l) {
  if ((__atomic_load_n(&l->opaque, __ATOMIC_RELAXED) | 1) != l06_1_owner())
    l06_1_trap(TRAP_ASSERT_OWNER);
}
EXPORT void os_unfair_lock_assert_not_owner(const os_unfair_lock *l) {
  if ((__atomic_load_n(&l->opaque, __ATOMIC_RELAXED) | 1) == l06_1_owner())
    l06_1_trap(TRAP_ASSERT_NOT_OWNER);
}

/* ---- os_once ------------------------------------------------------------------ */
/* State: 0 never run, the runner's owner id while running, ~0 done. Callers that find
 * it running yield until it is done (no ulock: initializers are short and rare). */

#define ONCE_DONE (~0l)

EXPORT void _os_once(long *pred, void *ctxt, void (*fn)(void *)) {
  long cur = __atomic_load_n(pred, __ATOMIC_ACQUIRE);
  if (cur == ONCE_DONE) return;
  long me = (long)l06_1_owner();
  cur = 0;
  if (__atomic_compare_exchange_n(pred, &cur, me, 0, __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE)) {
    fn(ctxt);
    __atomic_store_n(pred, ONCE_DONE, __ATOMIC_RELEASE);
    return;
  }
  if (cur == me) l06_1_trap(TRAP_ONCE_RECURSIVE);
  while (__atomic_load_n(pred, __ATOMIC_ACQUIRE) != ONCE_DONE) l06_1_yield();
}

/* ---- OSSpinLock and spin_lock ------------------------------------------------- */

static _Bool spin_try(i32 *l) {
  i32 cur = 0;
  return __atomic_compare_exchange_n(l, &cur, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED);
}
static void spin_acquire(i32 *l) {
  while (!spin_try(l)) l06_1_yield();
}
static void spin_release(i32 *l) { __atomic_store_n(l, 0, __ATOMIC_RELEASE); }

EXPORT _Bool OSSpinLockTry(i32 *l) { return spin_try(l); }
EXPORT void OSSpinLockLock(i32 *l) { spin_acquire(l); }
EXPORT void OSSpinLockUnlock(i32 *l) { spin_release(l); }
EXPORT int spin_lock_try(i32 *l) { return spin_try(l); }
EXPORT void spin_lock(i32 *l) { spin_acquire(l); }
EXPORT void spin_unlock(i32 *l) { spin_release(l); }
EXPORT int _spin_lock_try(i32 *l) { return spin_try(l); }
EXPORT void _spin_lock(i32 *l) { spin_acquire(l); }
EXPORT void _spin_unlock(i32 *l) { spin_release(l); }

/* ---- OSAtomic ------------------------------------------------------------------ */
/* Arithmetic and logic return the new value; the ...Orig forms return the old one.
 * Plain forms are relaxed, Barrier forms sequentially consistent. */

#define R __ATOMIC_RELAXED
#define B __ATOMIC_SEQ_CST

#define ARITH(T, bits, suffix, order)                                                  \
  EXPORT T OSAtomicAdd##bits##suffix(T amount, volatile T *v) {                        \
    return __atomic_add_fetch(v, amount, order);                                       \
  }                                                                                    \
  EXPORT T OSAtomicIncrement##bits##suffix(volatile T *v) { return __atomic_add_fetch(v, 1, order); } \
  EXPORT T OSAtomicDecrement##bits##suffix(volatile T *v) { return __atomic_sub_fetch(v, 1, order); }
ARITH(i32, 32, , R)
ARITH(i32, 32, Barrier, B)
ARITH(i64, 64, , R)
ARITH(i64, 64, Barrier, B)

#define LOGIC(op, fetch_new, fetch_old, suffix, order)                                  \
  EXPORT i32 OSAtomic##op##32##suffix(u32 mask, volatile u32 *v) {                     \
    return (i32)fetch_new(v, mask, order);                                             \
  }                                                                                    \
  EXPORT i32 OSAtomic##op##32Orig##suffix(u32 mask, volatile u32 *v) {                 \
    return (i32)fetch_old(v, mask, order);                                             \
  }
LOGIC(Or, __atomic_or_fetch, __atomic_fetch_or, , R)
LOGIC(Or, __atomic_or_fetch, __atomic_fetch_or, Barrier, B)
LOGIC(And, __atomic_and_fetch, __atomic_fetch_and, , R)
LOGIC(And, __atomic_and_fetch, __atomic_fetch_and, Barrier, B)
LOGIC(Xor, __atomic_xor_fetch, __atomic_fetch_xor, , R)
LOGIC(Xor, __atomic_xor_fetch, __atomic_fetch_xor, Barrier, B)

#define CAS(name, T, suffix, order)                                                    \
  EXPORT _Bool OSAtomicCompareAndSwap##name##suffix(T old, T new, T volatile *v) {    \
    return __atomic_compare_exchange_n(v, &old, new, 0, order, R);                     \
  }
CAS(32, i32, , R)
CAS(32, i32, Barrier, B)
CAS(Int, int, , R)
CAS(Int, int, Barrier, B)
CAS(64, i64, , R)
CAS(64, i64, Barrier, B)
CAS(Long, long, , R)
CAS(Long, long, Barrier, B)
CAS(Ptr, void *, , R)
CAS(Ptr, void *, Barrier, B)

/* Bit n of the byte string at addr, counting from the most significant bit of the
 * first byte (OSAtomicTestAndSet(3)). Returns the bit's previous value. */
static _Bool test_and(u32 n, volatile void *addr, int set, int order) {
  volatile u8 *byte = (volatile u8 *)addr + (n >> 3);
  u8 mask = (u8)(0x80u >> (n & 7));
  u8 old = set ? __atomic_fetch_or(byte, mask, order) : __atomic_fetch_and(byte, (u8)~mask, order);
  return (old & mask) != 0;
}
EXPORT _Bool OSAtomicTestAndSet(u32 n, volatile void *a) { return test_and(n, a, 1, R); }
EXPORT _Bool OSAtomicTestAndSetBarrier(u32 n, volatile void *a) { return test_and(n, a, 1, B); }
EXPORT _Bool OSAtomicTestAndClear(u32 n, volatile void *a) { return test_and(n, a, 0, R); }
EXPORT _Bool OSAtomicTestAndClearBarrier(u32 n, volatile void *a) { return test_and(n, a, 0, B); }

EXPORT void OSMemoryBarrier(void) { __atomic_thread_fence(B); }

/* ---- OSAtomicEnqueue / OSAtomicDequeue ------------------------------------------ */
/* OSQueueHead is 16 bytes, 16-aligned: the list head and a generation count. Both
 * move together in one 16-byte compare-and-swap, so a pop racing a pop-then-push of
 * the same element (ABA) fails its swap. Elements link through the pointer at
 * `offset` inside each element. LIFO, as documented. */

typedef struct {
  void *head;
  long gen;
} __attribute__((aligned(16))) queue_head;
typedef unsigned __int128 u128;

static u128 pack(void *head, long gen) { return (u128)(uptr)head | ((u128)(u64)gen << 64); }

EXPORT void OSAtomicEnqueue(queue_head *q, void *elem, size_t offset) {
  u128 *word = (u128 *)q;
  u128 cur = __atomic_load_n(word, __ATOMIC_RELAXED);
  for (;;) {
    void *head = (void *)(uptr)cur;
    *(void **)((u8 *)elem + offset) = head;
    if (__atomic_compare_exchange_n(word, &cur, pack(elem, (long)(u64)(cur >> 64) + 1), 0,
                                    __ATOMIC_RELEASE, __ATOMIC_RELAXED))
      return;
  }
}

EXPORT void *OSAtomicDequeue(queue_head *q, size_t offset) {
  u128 *word = (u128 *)q;
  u128 cur = __atomic_load_n(word, __ATOMIC_ACQUIRE);
  for (;;) {
    void *head = (void *)(uptr)cur;
    if (!head) return 0;
    void *next = *(void *volatile *)((u8 *)head + offset);
    if (__atomic_compare_exchange_n(word, &cur, pack(next, (long)(u64)(cur >> 64) + 1), 0,
                                    __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE))
      return head;
  }
}
