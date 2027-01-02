// SPDX-License-Identifier: Apache-2.0
#include "internal.h"
#include "rwlock.h"

#define RW_SIG 0x52574C4B
#define ATTR_SIG 0x52574C41
#define ENOTSUP 45
#ifdef MUTANT_SIGNATURE
#define STATIC_SIG (_PTHREAD_RWLOCK_SIG_init ^ 1)
#else
#define STATIC_SIG _PTHREAD_RWLOCK_SIG_init
#endif

_Static_assert(sizeof(pthread_rwlockattr_t) == 24, "arm64 rwlockattr");
_Static_assert(__builtin_offsetof(pthread_rwlock_t, __opaque) == 8, "aligned state");

EXPORT int pthread_rwlockattr_init(pthread_rwlockattr_t *a) {
  if (!a) return EINVAL;
  a->shared = PTHREAD_PROCESS_PRIVATE;
  a->sig = ATTR_SIG;
  return 0;
}

EXPORT int pthread_rwlockattr_destroy(pthread_rwlockattr_t *a) {
  if (!a || a->sig != ATTR_SIG) return EINVAL;
  a->sig = 0;
  return 0;
}

EXPORT int pthread_rwlockattr_setpshared(pthread_rwlockattr_t *a, int value) {
  if (!a || a->sig != ATTR_SIG ||
      (value != PTHREAD_PROCESS_PRIVATE && value != PTHREAD_PROCESS_SHARED)) return EINVAL;
  a->shared = value;
  return 0;
}

EXPORT int pthread_rwlockattr_getpshared(const pthread_rwlockattr_t *a, int *value) {
  if (!a || a->sig != ATTR_SIG || !value) return EINVAL;
  *value = a->shared;
  return 0;
}

/* One atomic word: zero, twice the reader count, or an odd K01 writer
 * port. Publishing the owner together with exclusivity avoids an owner race. */
typedef u32 state_t __attribute__((may_alias));
static state_t *state(pthread_rwlock_t *l) {
  return (state_t *)l->__opaque;
}

static int valid(pthread_rwlock_t *l) {
  if (!l) return 0;
  long sig = __atomic_load_n(&l->__sig, __ATOMIC_ACQUIRE);
  if (sig != STATIC_SIG) return sig == RW_SIG;
  /* Static bodies already contain zero. Never reset a racing user's state. */
  return __atomic_compare_exchange_n(&l->__sig, &sig, RW_SIG, 0,
                                     __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE) || sig == RW_SIG;
}

EXPORT int pthread_rwlock_init(pthread_rwlock_t *l, const pthread_rwlockattr_t *a) {
  if (!l || (a && a->sig != ATTR_SIG)) return EINVAL;
  if (a && a->shared != PTHREAD_PROCESS_PRIVATE) return ENOTSUP;
  store_rel(state(l), 0);
  __atomic_store_n(&l->__sig, RW_SIG, __ATOMIC_RELEASE);
  return 0;
}

EXPORT int pthread_rwlock_destroy(pthread_rwlock_t *l) {
  if (!valid(l)) return EINVAL;
  if (load_acq(state(l))) return EBUSY;
  __atomic_store_n(&l->__sig, 0, __ATOMIC_RELEASE);
  return 0;
}

static int take(pthread_rwlock_t *l, int writer, int attempt) {
  if (!valid(l)) return EINVAL;
  state_t *word = state(l);
  u32 me = self_port();
  if (!(me & 1)) l06_unsupported(U_INTERNAL);
  for (;;) {
    u32 cur = load_acq(word);
    int busy = writer ? cur != 0 : (cur & 1);
#ifdef MUTANT_READER
    if (!writer && !attempt && busy) return 0;
#endif
    if (!busy) {
      if (!writer && cur == 0xfffffffeu) return EAGAIN;
      if (cas(word, &cur, writer ? me : cur + 2)) return 0;
      continue;
    }
    if (attempt) return EBUSY;
    if (cur == me) return EDEADLK;
    /* K01 compares and parks atomically. A racing unlock either changes
     * the comparison or wakes us. Always recheck after a wake or EINTR. */
    int rc = l06_ulock_wait(UL_COMPARE_AND_WAIT, word, cur);
    if (rc < 0 && rc != -EINTR) return -rc;
  }
}

EXPORT int pthread_rwlock_rdlock(pthread_rwlock_t *l) { return take(l, 0, 0); }
EXPORT int pthread_rwlock_wrlock(pthread_rwlock_t *l) { return take(l, 1, 0); }
EXPORT int pthread_rwlock_tryrdlock(pthread_rwlock_t *l) { return take(l, 0, 1); }
EXPORT int pthread_rwlock_trywrlock(pthread_rwlock_t *l) { return take(l, 1, 1); }

EXPORT int pthread_rwlock_unlock(pthread_rwlock_t *l) {
  if (!valid(l)) return EINVAL;
  state_t *word = state(l);
  u32 cur = load_acq(word);
  for (;;) {
    if (!cur || ((cur & 1) && cur != self_port())) return EPERM;
    u32 next = (cur & 1) ? 0 : cur - 2;
    if (__atomic_compare_exchange_n(word, &cur, next, 0, __ATOMIC_RELEASE, __ATOMIC_RELAXED)) {
      if (!next) l06_ulock_wake(UL_COMPARE_AND_WAIT | ULF_WAKE_ALL, word);
      return 0;
    }
  }
}
