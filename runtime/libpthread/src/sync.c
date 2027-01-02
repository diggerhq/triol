/* L06: os_unfair_lock, mutexes, once and condition variables. Apache-2.0, original code.
 *
 * Every wait is a K01 ulock: UL_UNFAIR_LOCK on a lock word holding the owner's thread
 * port (bit 0 set = no waiters, cleared by a waiter before it sleeps), and
 * UL_COMPARE_AND_WAIT on once-state and condition sequence words. Apple's mutexes and
 * condition variables may use psynch calls instead; K01 serves only ulocks, and the
 * object bytes a program sees (size, static initializer, signature) are Darwin's. */
#include "internal.h"

/* ---- os_unfair_lock (libplatform) ---------------------------------------------- */

void l06_lock(u32 *l) {
  u32 me = self_port();
  if (!(me & 1)) l06_unsupported(U_INTERNAL); /* port names have bit 0 set */
  for (;;) {
    u32 cur = 0;
    if (cas(l, &cur, me)) return;
    if (cur & 1) {
      /* Mark "has waiters" before sleeping. */
      if (!__atomic_compare_exchange_n(l, &cur, cur & ~1u, 0, __ATOMIC_RELAXED, __ATOMIC_RELAXED))
        continue;
      cur &= ~1u;
    }
    int r = l06_ulock_wait(UL_UNFAIR_LOCK, l, cur);
    if (r < 0 && r != -EINTR) l06_unsupported(U_INTERNAL);
    /* Woken: take the lock marked "maybe waiters". */
    me &= ~1u;
  }
}

void l06_unlock(u32 *l) {
  u32 old = __atomic_exchange_n(l, 0, __ATOMIC_RELEASE);
  if (old == 0) l06_unsupported(U_INTERNAL);
  if (!(old & 1)) l06_ulock_wake(UL_UNFAIR_LOCK, l);
}

EXPORT void os_unfair_lock_lock(os_unfair_lock_t l) { l06_lock(&l->_os_unfair_lock_opaque); }
EXPORT void os_unfair_lock_unlock(os_unfair_lock_t l) { l06_unlock(&l->_os_unfair_lock_opaque); }
EXPORT int os_unfair_lock_trylock(os_unfair_lock_t l) {
  u32 cur = 0;
  return cas(&l->_os_unfair_lock_opaque, &cur, self_port());
}

/* ---- mutex --------------------------------------------------------------------- */

/* A statically initialized mutex becomes 'MUTX' on first use. Racing first users
 * store the same type and at most one CAS wins; both then see 'MUTX'. */
static int mutex_ready(struct l06_mutex *m) {
  u64 s = (u64)__atomic_load_n(&m->sig, __ATOMIC_ACQUIRE);
  if (s == SIG_MUTEX) return 0;
  u32 type;
  if (s == LIB_MUTEX_SIG_init || s == _PTHREAD_FIRSTFIT_MUTEX_SIG_init) type = PTHREAD_MUTEX_NORMAL;
  else if (s == _PTHREAD_ERRORCHECK_MUTEX_SIG_init) type = PTHREAD_MUTEX_ERRORCHECK;
  else if (s == _PTHREAD_RECURSIVE_MUTEX_SIG_init) type = PTHREAD_MUTEX_RECURSIVE;
  else return EINVAL;
  __atomic_store_n(&m->type, type, __ATOMIC_RELAXED);
  long expect = (long)s;
  __atomic_compare_exchange_n(&m->sig, &expect, (long)SIG_MUTEX, 0, __ATOMIC_RELEASE,
                              __ATOMIC_ACQUIRE);
  return 0;
}

static int owned_by_me(struct l06_mutex *m) {
  return (__atomic_load_n(&m->lock, __ATOMIC_RELAXED) | 1u) == self_port();
}

EXPORT int pthread_mutex_init(pthread_mutex_t *pm, const pthread_mutexattr_t *pa) {
  struct l06_mutex *m = (struct l06_mutex *)pm;
  const struct l06_mutexattr *a = (const struct l06_mutexattr *)pa;
  u32 type = PTHREAD_MUTEX_NORMAL;
  if (a) {
    if (a->sig != SIG_MUTEX_ATTR) return EINVAL;
    type = a->type;
  }
  for (u32 i = 0; i < sizeof(m->rest); i++) m->rest[i] = 0;
  m->lock = 0;
  m->count = 0;
  m->type = type;
  __atomic_store_n(&m->sig, (long)SIG_MUTEX, __ATOMIC_RELEASE);
  return 0;
}

EXPORT int pthread_mutex_destroy(pthread_mutex_t *pm) {
  struct l06_mutex *m = (struct l06_mutex *)pm;
  int r = mutex_ready(m);
  if (r) return r;
  if (m->lock) return EBUSY;
  m->sig = 0;
  return 0;
}

EXPORT int pthread_mutex_lock(pthread_mutex_t *pm) {
  struct l06_mutex *m = (struct l06_mutex *)pm;
  int r = mutex_ready(m);
  if (r) return r;
  if (m->type != PTHREAD_MUTEX_NORMAL && owned_by_me(m)) {
    if (m->type == PTHREAD_MUTEX_ERRORCHECK) return EDEADLK;
    if (m->count == 0xffffffffu) return EAGAIN;
    m->count++;
    return 0;
  }
  l06_lock(&m->lock);
  m->count = 1;
  return 0;
}

EXPORT int pthread_mutex_trylock(pthread_mutex_t *pm) {
  struct l06_mutex *m = (struct l06_mutex *)pm;
  int r = mutex_ready(m);
  if (r) return r;
  if (m->type == PTHREAD_MUTEX_RECURSIVE && owned_by_me(m)) {
    if (m->count == 0xffffffffu) return EAGAIN;
    m->count++;
    return 0;
  }
  u32 cur = 0;
  if (!cas(&m->lock, &cur, self_port())) return EBUSY;
  m->count = 1;
  return 0;
}

EXPORT int pthread_mutex_unlock(pthread_mutex_t *pm) {
  struct l06_mutex *m = (struct l06_mutex *)pm;
  int r = mutex_ready(m);
  if (r) return r;
  if (m->type != PTHREAD_MUTEX_NORMAL) {
    if (!owned_by_me(m)) return EPERM;
    if (--m->count) return 0;
  } else if (!__atomic_load_n(&m->lock, __ATOMIC_RELAXED)) {
    return EPERM;
  }
  l06_unlock(&m->lock);
  return 0;
}

EXPORT int pthread_mutexattr_init(pthread_mutexattr_t *pa) {
  struct l06_mutexattr *a = (struct l06_mutexattr *)pa;
  a->sig = SIG_MUTEX_ATTR;
  a->type = PTHREAD_MUTEX_DEFAULT;
  a->pad = 0;
  return 0;
}
EXPORT int pthread_mutexattr_destroy(pthread_mutexattr_t *pa) {
  struct l06_mutexattr *a = (struct l06_mutexattr *)pa;
  if (a->sig != SIG_MUTEX_ATTR) return EINVAL;
  a->sig = 0;
  return 0;
}
EXPORT int pthread_mutexattr_settype(pthread_mutexattr_t *pa, int type) {
  struct l06_mutexattr *a = (struct l06_mutexattr *)pa;
  if (a->sig != SIG_MUTEX_ATTR || type < 0 || type > PTHREAD_MUTEX_RECURSIVE) return EINVAL;
  a->type = (u32)type;
  return 0;
}
EXPORT int pthread_mutexattr_gettype(const pthread_mutexattr_t *pa, int *type) {
  const struct l06_mutexattr *a = (const struct l06_mutexattr *)pa;
  if (a->sig != SIG_MUTEX_ATTR) return EINVAL;
  *type = (int)a->type;
  return 0;
}

/* ---- once ---------------------------------------------------------------------- */

enum { ONCE_NEW = 0, ONCE_RUNNING = 1, ONCE_WAITERS = 2, ONCE_DONE = 3 };

EXPORT int pthread_once(pthread_once_t *po, void (*fn)(void)) {
  struct l06_once *o = (struct l06_once *)po;
  long s = __atomic_load_n(&o->sig, __ATOMIC_ACQUIRE);
  if (s == SIG_ONCE) return 0;
  if (s != _PTHREAD_ONCE_SIG_init) return EINVAL;
  u32 cur = ONCE_NEW;
  if (cas(&o->state, &cur, ONCE_RUNNING)) {
    fn();
    __atomic_store_n(&o->sig, (long)SIG_ONCE, __ATOMIC_RELEASE);
    if (__atomic_exchange_n(&o->state, ONCE_DONE, __ATOMIC_RELEASE) == ONCE_WAITERS)
      l06_ulock_wake(UL_COMPARE_AND_WAIT | ULF_WAKE_ALL, &o->state);
    return 0;
  }
  for (;;) {
    cur = load_acq(&o->state);
    if (cur == ONCE_DONE) return 0;
    if (cur == ONCE_RUNNING && !cas(&o->state, &cur, ONCE_WAITERS)) continue;
    int r = l06_ulock_wait(UL_COMPARE_AND_WAIT, &o->state, ONCE_WAITERS);
    if (r < 0 && r != -EINTR) l06_unsupported(U_INTERNAL);
  }
}

/* ---- condition variables ------------------------------------------------------- */

static int cond_ready(struct l06_cond *c) {
  long s = __atomic_load_n(&c->sig, __ATOMIC_ACQUIRE);
  if (s == SIG_COND_ULOCK) return 0;
  if (s != _PTHREAD_COND_SIG_init) return EINVAL;
  __atomic_compare_exchange_n(&c->sig, &s, (long)SIG_COND_ULOCK, 0, __ATOMIC_RELEASE,
                              __ATOMIC_ACQUIRE);
  return 0;
}

EXPORT int pthread_cond_init(pthread_cond_t *pc, const pthread_condattr_t *pa) {
  struct l06_cond *c = (struct l06_cond *)pc;
  if (pa && pa->__sig != SIG_COND_ATTR) return EINVAL;
  c->seq = 0;
  c->pad = 0;
  for (u32 i = 0; i < sizeof(c->rest); i++) c->rest[i] = 0;
  __atomic_store_n(&c->sig, (long)SIG_COND_ULOCK, __ATOMIC_RELEASE);
  return 0;
}

EXPORT int pthread_cond_destroy(pthread_cond_t *pc) {
  struct l06_cond *c = (struct l06_cond *)pc;
  int r = cond_ready(c);
  if (r) return r;
  c->sig = 0;
  return 0;
}

/* A cancellation point before sleeping and after re-taking the mutex. Wakeups may be
 * spurious, as POSIX allows; the kernel compares the sequence word and blocks in one
 * step, so a signal between the unlock and the wait is never lost. */
EXPORT int pthread_cond_wait(pthread_cond_t *pc, pthread_mutex_t *pm) {
  struct l06_cond *c = (struct l06_cond *)pc;
  int r = cond_ready(c);
  if (r) return r;
  l06_testcancel_self();
  u32 seq = load_acq(&c->seq);
  r = pthread_mutex_unlock(pm);
  if (r) return r;
  int w = l06_ulock_wait(UL_COMPARE_AND_WAIT, &c->seq, seq);
  if (w < 0 && w != -EINTR) l06_unsupported(U_INTERNAL);
  r = pthread_mutex_lock(pm);
  if (r) return r;
  l06_testcancel_self();
  return 0;
}

static int cond_wake(pthread_cond_t *pc, u32 all) {
  struct l06_cond *c = (struct l06_cond *)pc;
  int r = cond_ready(c);
  if (r) return r;
  __atomic_fetch_add(&c->seq, 1, __ATOMIC_RELEASE);
  l06_ulock_wake(UL_COMPARE_AND_WAIT | all, &c->seq);
  return 0;
}

EXPORT int pthread_cond_signal(pthread_cond_t *pc) { return cond_wake(pc, 0); }
EXPORT int pthread_cond_broadcast(pthread_cond_t *pc) { return cond_wake(pc, ULF_WAKE_ALL); }
