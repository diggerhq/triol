/* L06: threads, attributes, keys, QoS, introspection and cancellation.
 * Apache-2.0, original code. Darwin facts: facts/darwin-pthread.json.
 *
 * Memory for a thread is one anonymous mapping:
 *   [guard page][stack, grows down][pthread_t region, 16 KiB]
 * The stack top is the pthread_t, as on Darwin. K01 points the new thread's TPIDRRO_EL0
 * at pthread_t + 224 (the TSD) and writes its thread port into TSD slot 3.
 *
 * Joinable exit: the exiting thread publishes its result, opens t->gate and unmaps
 * guard + stack in bsdthread_terminate; the joiner unmaps the pthread_t region.
 * Detached exit: the thread unmaps the whole mapping in bsdthread_terminate. */
#include "internal.h"

static struct l06_thread main_thread;
static struct l06_thread *all_threads; /* guarded by list_lock */
static u32 list_lock;
static u32 threaded;
static u32 main_pp;
static pthread_introspection_hook_t hook;

/* Dynamic keys are TSD slots [256, 512): every slot a key can name lies inside the first
 * 512 words, which is what the TSD contract promises of the launch TSD (docs/decisions.md)
 * and what Go's tlsinit scans. Darwin allows 512 keys; Tirol v0 allows 256 (README). */
#define KEYS_ALLOC_END 512
static u32 key_used[KEYS_ALLOC_END - TSD_KEYS_FIRST];
static void (*key_dtor[KEYS_ALLOC_END - TSD_KEYS_FIRST])(void *);

static struct l06_thread *me(void) { return (struct l06_thread *)l06_tsd()[TSD_SELF]; }

static void introspect(unsigned ev, struct l06_thread *t, void *addr, u64 size) {
  pthread_introspection_hook_t h = __atomic_load_n(&hook, __ATOMIC_ACQUIRE);
  if (h) h(ev, (pthread_t)t, addr, size);
}

static int listed(struct l06_thread *t) {
  int found = 0;
  l06_lock(&list_lock);
  for (struct l06_thread *p = all_threads; p; p = p->next)
    if (p == t) found = 1;
  l06_unlock(&list_lock);
  return found && t->sig == SIG_THREAD;
}

static void unlist(struct l06_thread *t) {
  l06_lock(&list_lock);
  for (struct l06_thread **pp = &all_threads; *pp; pp = &(*pp)->next)
    if (*pp == t) {
      *pp = t->next;
      break;
    }
  l06_unlock(&list_lock);
}

/* ---- QoS encoding (pthread_priority_t) ------------------------------------------ */

static u32 qos_to_tq(u32 c) {
  switch (c) {
  case QOS_CLASS_USER_INTERACTIVE: return 6;
  case QOS_CLASS_USER_INITIATED: return 5;
  case QOS_CLASS_DEFAULT: return 4;
  case QOS_CLASS_UTILITY: return 3;
  case QOS_CLASS_BACKGROUND: return 2;
  case 0x05: return 1; /* QOS_CLASS_MAINTENANCE */
  default: return 0;
  }
}

static u32 tq_to_qos(u32 tq) {
  switch (tq) {
  case 6: return QOS_CLASS_USER_INTERACTIVE;
  case 5: return QOS_CLASS_USER_INITIATED;
  case 4: return QOS_CLASS_DEFAULT;
  case 3: return QOS_CLASS_UTILITY;
  case 2: return QOS_CLASS_BACKGROUND;
  case 1: return 0x05;
  default: return QOS_CLASS_UNSPECIFIED;
  }
}

static u32 pp_encode(u32 cls, int relpri) {
  u32 tq = qos_to_tq(cls);
  if (!tq) return 0;
  return (1u << (tq - 1 + PP_QOS_SHIFT)) | ((u32)(relpri - 1) & PP_REL_MASK);
}

static void pp_decode(u32 pp, qos_class_t *cls, int *relpri) {
  u32 bits = (pp & PP_QOS_MASK) >> PP_QOS_SHIFT;
  u32 tq = bits ? 32 - (u32)__builtin_clz(bits) : 0;
  if (cls) *cls = tq_to_qos(tq);
  if (relpri) *relpri = tq ? (int)(signed char)(pp & PP_REL_MASK) + 1 : 0;
}

static int qos_valid(u32 cls, int relpri) {
  return qos_to_tq(cls) != 0 && relpri <= 0 && relpri >= QOS_MIN_RELATIVE_PRIORITY;
}

/* ---- init ------------------------------------------------------------------------ */

__attribute__((noreturn)) void _pthread_start(struct l06_thread *self, u32 kport,
                                              void *(*fun)(void *), void *arg, void *stack,
                                              u32 flags);
__attribute__((noreturn)) void _pthread_wqthread(void) { l06_unsupported(U_WQTHREAD); }

struct reg {
  u64 version, dispatch_queue_offset, main_qos;
  u32 tsd_offset, return_to_kernel_offset, mach_thread_self_offset;
  u32 stack_addr_hint_lo, stack_addr_hint_hi, mutex_default_policy, joinable_offset_bits,
      wq_quantum;
};
_Static_assert(sizeof(struct reg) == 56, "registration size");

/* Stands in for libSystem_initializer's call; the guest's start code makes it before
 * main (README "Stubs"). Adopts the launch TSD as the main thread's. */
EXPORT void __pthread_init(void) {
  u64 *tsd = l06_tsd();
  if (!tsd) l06_unsupported(U_TSD_BASE_ZERO);
  struct l06_thread *t = &main_thread;
  t->sig = SIG_THREAD;
  t->tsdp = tsd;
  t->flags = TF_DETACHED; /* the main thread is never joined */
  t->cancel_state = PTHREAD_CANCEL_ENABLE | PTHREAD_CANCEL_DEFERRED;
  tsd[TSD_SELF] = (u64)t;
  if (!tsd[TSD_MACH_THREAD_SELF]) tsd[TSD_MACH_THREAD_SELF] = (u32)l06_mach(MACH_THREAD_SELF_TRAP, 0);
  t->kport = (u32)tsd[TSD_MACH_THREAD_SELF];
  t->thread_id = l06_sys(SYS_THREAD_SELFID, 0, 0, 0, 0, 0, 0, 0);
  /* No launch arguments describe the main stack here (no dyld): report the page above
   * the current sp as its top and the macOS default 8 MiB rlimit as its size. */
  u64 sp;
  __asm__ volatile("mov %0, sp" : "=r"(sp));
  t->stack_size = MAIN_STACK_SIZE;
  t->stack_lo = ((sp + PAGE - 1) & ~(PAGE - 1)) - MAIN_STACK_SIZE;
  t->policy = SCHED_OTHER;
  t->prio = DEFAULT_PRIORITY;
  all_threads = t;

  struct reg r;
  r.version = sizeof r;
  r.dispatch_queue_offset = 20 * 8; /* __PTK_LIBDISPATCH_KEY0 */
  r.main_qos = 0;
  r.tsd_offset = TSD_OFFSET;
  r.return_to_kernel_offset = TSD_RETURN_TO_KERNEL * 8;
  r.mach_thread_self_offset = TSD_MACH_THREAD_SELF * 8;
  r.stack_addr_hint_lo = r.stack_addr_hint_hi = 0;
  r.mutex_default_policy = 0;
  r.joinable_offset_bits = 0;
  r.wq_quantum = 0;
  int e;
  u64 features = l06_sys(SYS_BSDTHREAD_REGISTER, (u64)_pthread_start, (u64)_pthread_wqthread,
                         sizeof(struct l06_thread), (u64)&r, sizeof r, 20 * 8, &e);
  if (e || (features & PTHREAD_FEATURE_REQUIRED) != PTHREAD_FEATURE_REQUIRED ||
      r.tsd_offset != TSD_OFFSET)
    l06_unsupported(U_KERNEL_FEATURES);
  main_pp = (u32)r.main_qos;
  tsd[TSD_QOS] = main_pp;
}

/* ---- attributes ------------------------------------------------------------------ */

#define ATTR(p) ((struct l06_attr *)(p))

EXPORT int pthread_attr_init(pthread_attr_t *pa) {
  struct l06_attr *a = ATTR(pa);
  for (u32 i = 0; i < sizeof a->rest; i++) a->rest[i] = 0;
  a->sig = SIG_ATTR;
  a->detached = 0;
  a->qos_set = 0;
  a->stacksize = DEFAULT_STACK;
  a->pp = pp_encode(QOS_CLASS_DEFAULT, 0);
  a->prio = DEFAULT_PRIORITY;
  a->guardsize = GUARD;
  a->stackaddr = 0;
  return 0;
}
EXPORT int pthread_attr_destroy(pthread_attr_t *pa) {
  if (ATTR(pa)->sig != SIG_ATTR) return EINVAL;
  ATTR(pa)->sig = 0;
  return 0;
}
EXPORT int pthread_attr_setdetachstate(pthread_attr_t *pa, int s) {
  struct l06_attr *a = ATTR(pa);
  if (a->sig != SIG_ATTR) return EINVAL;
  if (s != PTHREAD_CREATE_JOINABLE && s != PTHREAD_CREATE_DETACHED) return EINVAL;
  a->detached = s == PTHREAD_CREATE_DETACHED;
  return 0;
}
EXPORT int pthread_attr_getdetachstate(const pthread_attr_t *pa, int *s) {
  const struct l06_attr *a = (const struct l06_attr *)pa;
  if (a->sig != SIG_ATTR) return EINVAL;
  *s = a->detached ? PTHREAD_CREATE_DETACHED : PTHREAD_CREATE_JOINABLE;
  return 0;
}
EXPORT int pthread_attr_setstacksize(pthread_attr_t *pa, l06_size_t n) {
  struct l06_attr *a = ATTR(pa);
  if (a->sig != SIG_ATTR || n < PTHREAD_STACK_MIN || (n & (PAGE - 1))) return EINVAL;
  a->stacksize = n;
  return 0;
}
EXPORT int pthread_attr_setstack(pthread_attr_t *pa, void *addr, l06_size_t n) {
  struct l06_attr *a = ATTR(pa);
  if (a->sig != SIG_ATTR || ((u64)addr & (PAGE - 1)) || (n & (PAGE - 1)) || n < PTHREAD_STACK_MIN)
    return EINVAL;
  a->stackaddr = (u64)addr + n;
  a->stacksize = n;
  return 0;
}
EXPORT int pthread_attr_setguardsize(pthread_attr_t *pa, l06_size_t n) {
  struct l06_attr *a = ATTR(pa);
  if (n % 0x1000 == 0) n = (n + PAGE - 1) & ~(PAGE - 1); /* macOS rounds 4K multiples */
  if (a->sig != SIG_ATTR || (n & (PAGE - 1))) return EINVAL;
  a->guardsize = n;
  return 0;
}
EXPORT int pthread_attr_setschedparam(pthread_attr_t *pa, const struct sched_param *p) {
  struct l06_attr *a = ATTR(pa);
  if (a->sig != SIG_ATTR) return EINVAL;
  a->prio = (u32)p->sched_priority;
  return 0;
}
EXPORT int pthread_attr_getschedparam(const pthread_attr_t *pa, struct sched_param *p) {
  const struct l06_attr *a = (const struct l06_attr *)pa;
  if (a->sig != SIG_ATTR) return EINVAL;
  p->sched_priority = (int)a->prio;
  for (u32 i = 0; i < sizeof p->__opaque; i++) p->__opaque[i] = 0;
  return 0;
}
EXPORT int pthread_attr_getstacksize(const pthread_attr_t *pa, l06_size_t *n) {
  const struct l06_attr *a = (const struct l06_attr *)pa;
  if (a->sig != SIG_ATTR) return EINVAL;
  *n = a->stacksize;
  return 0;
}
EXPORT int pthread_attr_set_qos_class_np(pthread_attr_t *pa, qos_class_t c, int rel) {
  struct l06_attr *a = ATTR(pa);
  if (a->sig != SIG_ATTR || !qos_valid(c, rel)) return EINVAL;
  a->pp = pp_encode(c, rel);
  a->qos_set = 1;
  return 0;
}
EXPORT int pthread_attr_get_qos_class_np(pthread_attr_t *pa, qos_class_t *c, int *rel) {
  struct l06_attr *a = ATTR(pa);
  if (a->sig != SIG_ATTR) return EINVAL;
  pp_decode(a->pp, c, rel);
  return 0;
}

EXPORT int pthread_condattr_init(pthread_condattr_t *a) {
  a->__sig = SIG_COND_ATTR;
  for (u32 i = 0; i < sizeof a->__opaque; i++) a->__opaque[i] = 0;
  return 0;
}
EXPORT int pthread_condattr_destroy(pthread_condattr_t *a) {
  if (a->__sig != SIG_COND_ATTR) return EINVAL;
  a->__sig = 0;
  return 0;
}

/* ---- create / start / exit / join / detach --------------------------------------- */

static u64 mmap_anon(u64 len, int *e) {
  return l06_sys(SYS_MMAP, 0, len, PROT_RW, MAP_PRIVATE_ANON, (u64)-1, 0, e);
}

#define REGION (((sizeof(struct l06_thread)) + PAGE - 1) & ~(PAGE - 1))

EXPORT int pthread_create(pthread_t *out, const pthread_attr_t *pa, void *(*fun)(void *),
                          void *arg) {
  const struct l06_attr *a = (const struct l06_attr *)pa;
  struct l06_attr def;
  if (!a) {
    pthread_attr_init((pthread_attr_t *)&def);
    a = &def;
  } else if (a->sig != SIG_ATTR) {
    return EINVAL;
  }
  if (!main_thread.sig) l06_unsupported(U_INTERNAL); /* __pthread_init never ran */
  u64 stack = a->stacksize, guard = a->stackaddr ? 0 : a->guardsize;
  u64 len = a->stackaddr ? REGION : guard + stack + REGION;
  int e;
  u64 base = mmap_anon(len, &e);
  if (e) return EAGAIN;
  /* Map: [guard][stack][t] or, with a caller's stack, [t] alone. */
  struct l06_thread *t = (struct l06_thread *)(base + len - REGION);
  u64 top = a->stackaddr ? a->stackaddr : (u64)t;
  /* Fresh anonymous memory is zero; only non-zero fields are set. */
  t->sig = SIG_THREAD;
  t->flags = (a->detached ? TF_DETACHED : 0) | (a->stackaddr ? TF_USERSTACK : 0);
  t->guard = guard;
  t->stack_lo = top - stack;
  t->policy = SCHED_OTHER;
  t->prio = (int)a->prio;
  t->cancel_state = PTHREAD_CANCEL_ENABLE | PTHREAD_CANCEL_DEFERRED;
  t->map_base = base;
  t->map_size = len;
  t->stack_size = stack;
  t->tsdp = t->tsd;
  t->fun = fun;
  t->arg = arg;
  t->tsd[TSD_SELF] = (u64)t;
  t->tsd[TSD_QOS] = a->pp;

  l06_lock(&list_lock);
  t->next = all_threads;
  all_threads = t;
  l06_unlock(&list_lock);
  store_rel(&threaded, 1);
  *out = (pthread_t)t;
  introspect(PTHREAD_INTROSPECTION_THREAD_CREATE, t, t, sizeof *t);

  u32 flags = PTHREAD_START_CUSTOM | PTHREAD_START_QOSCLASS | (a->pp & PTHREAD_START_QOSCLASS_MASK);
  l06_sys(SYS_BSDTHREAD_CREATE, (u64)fun, (u64)arg, top, (u64)t, flags, 0, &e);
  if (e) {
    unlist(t);
    introspect(PTHREAD_INTROSPECTION_THREAD_DESTROY, t, t, sizeof *t);
    l06_sys(SYS_MUNMAP, base, len, 0, 0, 0, 0, 0);
    return EAGAIN;
  }
  return 0;
}

/* The registered thread entry (K01 x0..x5). TSD slots 0, 3 and 4 are already set. */
void _pthread_start(struct l06_thread *self, u32 kport, void *(*fun)(void *), void *arg,
                    void *stack, u32 flags) {
  (void)stack;
  (void)flags;
  self->kport = kport;
  self->thread_id = l06_sys(SYS_THREAD_SELFID, 0, 0, 0, 0, 0, 0, 0);
  introspect(PTHREAD_INTROSPECTION_THREAD_START, self, (void *)self->stack_lo,
             self->stack_size);
  pthread_exit(fun(arg));
}

static void run_destructors(struct l06_thread *t) {
  for (int round = 0; round < PTHREAD_DESTRUCTOR_ITERATIONS; round++) {
    int any = 0;
    for (u32 i = 0; i < KEYS_ALLOC_END - TSD_KEYS_FIRST; i++) {
      void (*d)(void *) = key_dtor[i];
      void *v = (void *)t->tsdp[TSD_KEYS_FIRST + i];
      if (!load_acq(&key_used[i]) || !d || !v) continue;
      t->tsdp[TSD_KEYS_FIRST + i] = 0;
      d(v);
      any = 1;
    }
    if (!any) break;
  }
}

EXPORT void pthread_exit(void *value) {
  struct l06_thread *t = me();
  if (t == &main_thread) l06_unsupported(U_MAIN_EXIT);
  /* Cleanup handlers pushed with the SDK macros. */
  struct __darwin_pthread_handler_rec *h;
  while ((h = t->cleanup)) {
    t->cleanup = h->__next;
    h->__routine(h->__arg);
  }
  run_destructors(t);
  introspect(PTHREAD_INTROSPECTION_THREAD_TERMINATE, t, (void *)t->stack_lo,
             t->stack_size);

  u64 base = t->map_base, len = t->map_size;
  u64 stack_end = t->flags & TF_USERSTACK ? 0 : t->guard + t->stack_size;
  u32 kport = t->kport;
  l06_lock(&t->lock);
  t->retval = value;
  t->flags |= TF_EXITED;
  u32 detached = t->flags & TF_DETACHED;
  l06_unlock(&t->lock);
  if (detached) {
    unlist(t);
    introspect(PTHREAD_INTROSPECTION_THREAD_DESTROY, t, t, sizeof *t);
  } else {
    /* After the gate opens the joiner may unmap t: no more touches of t or the TSD. */
    len = stack_end; /* 0: a caller's stack stays mapped; K01 then unmaps nothing */
    if (!len) base = 0;
    store_rel(&t->gate, 1);
    l06_ulock_wake(UL_COMPARE_AND_WAIT | ULF_WAKE_ALL, &t->gate);
  }
  l06_sys(SYS_BSDTHREAD_TERMINATE, base, len, kport, 0, 0, 0, 0);
  l06_unsupported(U_INTERNAL); /* terminate never returns */
}

/* Wait for an exited joinable thread and free what is left of it. */
static void *reap(struct l06_thread *t, int cancellable) {
  while (!load_acq(&t->gate)) {
    if (cancellable) l06_testcancel_self();
    int r = l06_ulock_wait(UL_COMPARE_AND_WAIT, &t->gate, 0);
    if (r < 0 && r != -EINTR) l06_unsupported(U_INTERNAL);
  }
  void *v = t->retval;
  u64 region = (u64)t; /* t starts the last REGION bytes of its map */
  unlist(t);
  introspect(PTHREAD_INTROSPECTION_THREAD_DESTROY, t, t, sizeof *t);
  l06_sys(SYS_MUNMAP, region, REGION, 0, 0, 0, 0, 0);
  return v;
}

EXPORT int pthread_join(pthread_t th, void **out) {
  struct l06_thread *t = (struct l06_thread *)th;
  l06_testcancel_self();
  if (!listed(t)) return ESRCH;
  if (t == me()) return EDEADLK;
  l06_lock(&t->lock);
  int r = 0;
  if (t->flags & (TF_DETACHED | TF_JOINED)) r = EINVAL;
  else t->flags |= TF_JOINED;
  l06_unlock(&t->lock);
  if (r) return r;
  void *v = reap(t, 1);
  if (out) *out = v;
  return 0;
}

EXPORT int pthread_detach(pthread_t th) {
  struct l06_thread *t = (struct l06_thread *)th;
  if (!listed(t)) return ESRCH;
  l06_lock(&t->lock);
  int r = 0, exited = 0;
  if (t->flags & (TF_DETACHED | TF_JOINED)) r = EINVAL;
  else if (t->flags & TF_EXITED) exited = 1, t->flags |= TF_JOINED;
  else t->flags |= TF_DETACHED;
  l06_unlock(&t->lock);
  if (exited) reap(t, 0);
  return r;
}

EXPORT pthread_t pthread_self(void) { return (pthread_t)me(); }
EXPORT int pthread_equal(pthread_t a, pthread_t b) { return a == b; }
EXPORT int pthread_main_np(void) { return me() == &main_thread; }
EXPORT int pthread_is_threaded_np(void) { return (int)load_acq(&threaded); }

EXPORT int pthread_threadid_np(pthread_t th, unsigned long long *id) {
  struct l06_thread *t = th ? (struct l06_thread *)th : me();
  if (!id) return EINVAL;
  if (t != me() && !listed(t)) return ESRCH;
  /* A thread records its id when it starts. */
  while (!__atomic_load_n(&t->thread_id, __ATOMIC_ACQUIRE)) sched_yield();
  *id = t->thread_id;
  return 0;
}

EXPORT unsigned int pthread_mach_thread_np(pthread_t th) {
  struct l06_thread *t = (struct l06_thread *)th;
  return (unsigned int)t->tsdp[TSD_MACH_THREAD_SELF]; /* K01 writes it at create */
}

EXPORT int sched_yield(void) {
  l06_mach(MACH_SWTCH_PRI, 0);
  return 0;
}

/* ---- keys ---------------------------------------------------------------------- */

EXPORT int pthread_key_create(pthread_key_t *key, void (*d)(void *)) {
  for (u32 i = 0; i < KEYS_ALLOC_END - TSD_KEYS_FIRST; i++) {
    u32 z = 0;
    if (cas(&key_used[i], &z, 2)) {
      /* Slot values may be stale from a deleted key's destructor-less threads. */
      key_dtor[i] = d;
      store_rel(&key_used[i], 1);
      *key = TSD_KEYS_FIRST + i;
      return 0;
    }
  }
  return EAGAIN;
}

EXPORT int pthread_key_delete(pthread_key_t key) {
  if (key < TSD_KEYS_FIRST || key >= KEYS_ALLOC_END) return EINVAL;
  u32 i = (u32)(key - TSD_KEYS_FIRST);
  if (load_acq(&key_used[i]) != 1) return EINVAL;
  l06_lock(&list_lock);
  for (struct l06_thread *p = all_threads; p; p = p->next) p->tsdp[key] = 0;
  key_dtor[i] = 0;
  store_rel(&key_used[i], 0);
  l06_unlock(&list_lock);
  return 0;
}

EXPORT void *pthread_getspecific(pthread_key_t key) {
  if (key >= TSD_KEYS_END) return 0;
  return (void *)l06_tsd()[key];
}

EXPORT int pthread_setspecific(pthread_key_t key, const void *v) {
  if (key < TSD_KEYS_FIRST || key >= KEYS_ALLOC_END ||
      load_acq(&key_used[key - TSD_KEYS_FIRST]) != 1)
    return EINVAL;
  l06_tsd()[key] = (u64)v;
  return 0;
}

/* ---- QoS --------------------------------------------------------------------------- */

EXPORT int pthread_set_qos_class_self_np(qos_class_t c, int rel) {
  if (!qos_valid(c, rel)) return EINVAL;
  /* Darwin also tells the kernel (bsdthread_ctl, which K01 leaves unsupported); one
   * vCPU with a FIFO run queue has nothing to apply it to. README "Stubs". */
  l06_tsd()[TSD_QOS] = pp_encode(c, rel);
  return 0;
}

EXPORT int pthread_get_qos_class_np(pthread_t th, qos_class_t *c, int *rel) {
  struct l06_thread *t = (struct l06_thread *)th;
  pp_decode((u32)t->tsdp[TSD_QOS], c, rel);
  return 0;
}

EXPORT qos_class_t qos_class_self(void) {
  qos_class_t c;
  pp_decode((u32)l06_tsd()[TSD_QOS], &c, 0);
  return c;
}

EXPORT qos_class_t qos_class_main(void) {
  qos_class_t c;
  pp_decode(main_pp, &c, 0);
  return c;
}

/* ---- introspection ----------------------------------------------------------------- */

EXPORT pthread_introspection_hook_t
pthread_introspection_hook_install(pthread_introspection_hook_t h) {
  return __atomic_exchange_n(&hook, h, __ATOMIC_ACQ_REL);
}

/* ---- cancellation (deferred, at cancellation points) --------------------------------- */

void l06_testcancel_self(void) {
  struct l06_thread *t = me();
  if ((t->cancel_state & PTHREAD_CANCEL_ENABLE) && load_acq(&t->cancel_pending))
    pthread_exit(PTHREAD_CANCELED);
}

EXPORT void pthread_testcancel(void) { l06_testcancel_self(); }

/* Darwin also calls __pthread_markcancel so blocked calls return EINTR; K01 leaves it
 * unsupported, so a thread blocked outside the library is not woken. README "Stubs". */
EXPORT int pthread_cancel(pthread_t th) {
  struct l06_thread *t = (struct l06_thread *)th;
  if (!listed(t)) return ESRCH;
  store_rel(&t->cancel_pending, 1);
  return 0;
}

EXPORT int pthread_setcancelstate(int s, int *old) {
  struct l06_thread *t = me();
  if (s != PTHREAD_CANCEL_ENABLE && s != PTHREAD_CANCEL_DISABLE) return EINVAL;
  if (old) *old = (int)(t->cancel_state & PTHREAD_CANCEL_ENABLE);
  t->cancel_state = (t->cancel_state & ~(u32)PTHREAD_CANCEL_ENABLE) | (u32)s;
  return 0;
}

EXPORT int pthread_setcanceltype(int ty, int *old) {
  struct l06_thread *t = me();
  if (ty != PTHREAD_CANCEL_DEFERRED && ty != PTHREAD_CANCEL_ASYNCHRONOUS) return EINVAL;
  if (old) *old = (int)(t->cancel_state & PTHREAD_CANCEL_DEFERRED);
  /* Asynchronous acts at cancellation points too, as on Darwin without markcancel. */
  t->cancel_state = (t->cancel_state & ~(u32)PTHREAD_CANCEL_DEFERRED) | (u32)ty;
  return 0;
}

/* ---- entry points that trap as T0 UNSUPPORTED -------------------------------------- */

EXPORT int pthread_kill(pthread_t t, int sig) { (void)t, (void)sig; l06_unsupported(U_PTHREAD_KILL); }
EXPORT int pthread_sigmask(int h, const void *s, void *o) { (void)h, (void)s, (void)o; l06_unsupported(U_PTHREAD_SIGMASK); }
EXPORT int pthread_cond_timedwait(pthread_cond_t *c, pthread_mutex_t *m, const void *ts) { (void)c, (void)m, (void)ts; l06_unsupported(U_COND_TIMEDWAIT); }
EXPORT int pthread_cond_timedwait_relative_np(pthread_cond_t *c, pthread_mutex_t *m, const void *ts) { (void)c, (void)m, (void)ts; l06_unsupported(U_COND_TIMEDWAIT_REL); }
EXPORT int pthread_rwlock_init(pthread_rwlock_t *l, const void *a) { (void)l, (void)a; l06_unsupported(U_RWLOCK); }
EXPORT int pthread_rwlock_destroy(pthread_rwlock_t *l) { (void)l; l06_unsupported(U_RWLOCK); }
EXPORT int pthread_rwlock_rdlock(pthread_rwlock_t *l) { (void)l; l06_unsupported(U_RWLOCK); }
EXPORT int pthread_rwlock_tryrdlock(pthread_rwlock_t *l) { (void)l; l06_unsupported(U_RWLOCK); }
EXPORT int pthread_rwlock_wrlock(pthread_rwlock_t *l) { (void)l; l06_unsupported(U_RWLOCK); }
EXPORT int pthread_rwlock_trywrlock(pthread_rwlock_t *l) { (void)l; l06_unsupported(U_RWLOCK); }
EXPORT int pthread_rwlock_unlock(pthread_rwlock_t *l) { (void)l; l06_unsupported(U_RWLOCK); }
EXPORT int pthread_setname_np(const char *n) { (void)n; l06_unsupported(U_SETNAME); }
EXPORT int pthread_atfork(void (*a)(void), void (*b)(void), void (*c)(void)) { (void)a, (void)b, (void)c; l06_unsupported(U_ATFORK); }

/* ---- scheduling parameters, stack and name queries ---------------------------------- */

/* Darwin hands the policy to the kernel (thread_policy); K01 has no such call, so the
 * values are only recorded and reported back (README "Stubs"). */
EXPORT int pthread_setschedparam(pthread_t th, int policy, const struct sched_param *p) {
  struct l06_thread *t = (struct l06_thread *)th;
  if (policy != SCHED_OTHER && policy != SCHED_FIFO && policy != SCHED_RR) return EINVAL;
  if (!listed(t)) return ESRCH;
  t->policy = policy;
  t->prio = p->sched_priority;
  return 0;
}
EXPORT int pthread_getschedparam(pthread_t th, int *policy, struct sched_param *p) {
  struct l06_thread *t = (struct l06_thread *)th;
  if (!listed(t)) return ESRCH;
  if (policy) *policy = t->policy;
  if (p) {
    p->sched_priority = t->prio;
    for (u32 i = 0; i < sizeof p->__opaque; i++) p->__opaque[i] = 0;
  }
  return 0;
}
EXPORT pthread_t pthread_from_mach_thread_np(unsigned int port) {
  struct l06_thread *found = 0;
  l06_lock(&list_lock);
  for (struct l06_thread *t = all_threads; t; t = t->next)
    if ((u32)t->tsdp[TSD_MACH_THREAD_SELF] == port && !(t->flags & TF_EXITED)) {
      found = t;
      break;
    }
  l06_unlock(&list_lock);
  return (pthread_t)found;
}
EXPORT void *pthread_get_stackaddr_np(pthread_t th) {
  struct l06_thread *t = (struct l06_thread *)th;
  return (void *)(t->stack_lo + t->stack_size);
}
EXPORT l06_size_t pthread_get_stacksize_np(pthread_t th) {
  struct l06_thread *t = (struct l06_thread *)th;
  if (!t) return ESRCH; /* as Darwin does */
  return t->stack_size;
}
/* Names are not kept (pthread_setname_np is unsupported): every name is empty. */
EXPORT int pthread_getname_np(pthread_t th, char *buf, l06_size_t len) {
  struct l06_thread *t = (struct l06_thread *)th;
  if (t != me() && !listed(t)) return ESRCH;
  if (len) buf[0] = 0;
  return 0;
}
