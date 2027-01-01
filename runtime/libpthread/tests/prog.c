/* L06 positive program. Apache-2.0, original code.
 *
 * Meant to build unchanged on a Mac (clang prog.c, linking libSystem) and for the
 * Tirol guest (against include/l06_pthread.h and tests/crt.c). It prints only lines
 * that should be identical on both, so its output is the reference profile a Mac run
 * is graded against (README "Mac reference"). Uses static mutex, once and condition
 * initializers, keys, QoS, introspection, cancellation, join and detach.
 * Exit status 0 when every check passed. */
#ifdef __APPLE__
#include <pthread.h>
#include <pthread/introspection.h>
#include <pthread/qos.h>
#include <os/lock.h>
#include <sched.h>
#include <unistd.h>
#else
#include "l06_pthread.h"
long write(int, const void *, unsigned long);
#endif

#define EINVAL 22
#define EDEADLK 11
#define EPERM 1
#define EBUSY 16

#define WORKERS 8
#define ITERS 50

/* ---- output ----------------------------------------------------------------------- */

static char line[160];
static int len, fails;

static void s(const char *p) {
  while (*p && len < (int)sizeof line - 1) line[len++] = *p++;
}
static void x(unsigned long v) {
  char b[17];
  int n = 0;
  do b[n++] = "0123456789abcdef"[v & 15], v >>= 4;
  while (v);
  while (n) line[len++] = b[--n];
}
static void d(long v) {
  char b[21];
  int n = 0;
  unsigned long u = v < 0 ? -(unsigned long)v : (unsigned long)v;
  if (v < 0) line[len++] = '-';
  do b[n++] = (char)('0' + u % 10), u /= 10;
  while (u);
  while (n) line[len++] = b[--n];
}
static void end(void) {
  line[len++] = '\n';
  write(1, line, (unsigned long)len);
  len = 0;
}
static void check(int ok, const char *what) {
  if (ok) return;
  fails++;
  s("FAIL ");
  s(what);
  end();
}

static void **tsd(void) {
  unsigned long v;
  __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(v));
  return (void **)(v & ~7ul);
}

/* ---- shared state ------------------------------------------------------------------- */

static pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER;
static pthread_mutex_t rm = PTHREAD_RECURSIVE_MUTEX_INITIALIZER;
static pthread_mutex_t em = PTHREAD_ERRORCHECK_MUTEX_INITIALIZER;
static pthread_cond_t cv = PTHREAD_COND_INITIALIZER;
static pthread_once_t once = PTHREAD_ONCE_INIT;
static os_unfair_lock ul = OS_UNFAIR_LOCK_INIT;
static pthread_key_t key;

static unsigned long counter, ucounter, rcount, arrived;
static unsigned once_runs, dtor_runs;
static unsigned long dtor_sum;
static unsigned bad[WORKERS];
static qos_class_t qos[WORKERS];
static int relpri[WORKERS];
static volatile unsigned events[5];

static void hook_fn(unsigned int ev, pthread_t t, void *addr, unsigned long size) {
  (void)t, (void)addr, (void)size;
  if (ev < 5) __atomic_fetch_add(&events[ev], 1, __ATOMIC_RELAXED);
}

static void once_fn(void) {
  /* A yield inside the once body lets others pile up behind it. */
  sched_yield();
  once_runs++;
}

static void dtor(void *v) {
  __atomic_fetch_add(&dtor_runs, 1, __ATOMIC_RELAXED);
  __atomic_fetch_add(&dtor_sum, (unsigned long)v, __ATOMIC_RELAXED);
}

static void *worker(void *arg) {
  unsigned long i = (unsigned long)arg;
  unsigned b = 0;
  if (pthread_once(&once, once_fn)) b |= 1;
  if (once_runs != 1) b |= 2;
  if (pthread_setspecific(key, (void *)(0xa000 + i))) b |= 4;
  if (pthread_getspecific(key) != (void *)(0xa000 + i)) b |= 8;
  /* Darwin TSD contract: slot 0 is pthread_self, a key is a slot (Go's tlsinit). */
  if (tsd()[0] != (void *)pthread_self()) b |= 16;
  if (tsd()[key] != (void *)(0xa000 + i)) b |= 32;
  qos[i] = qos_class_self();
  if (pthread_get_qos_class_np(pthread_self(), &qos[i], &relpri[i])) b |= 64;
  if (pthread_main_np()) b |= 128;

  for (int n = 0; n < ITERS; n++) {
    if (pthread_mutex_lock(&m)) b |= 256;
    unsigned long c = counter;
    sched_yield();
    counter = c + 1;
    if (pthread_mutex_unlock(&m)) b |= 256;

    os_unfair_lock_lock(&ul);
    c = ucounter;
    sched_yield();
    ucounter = c + 1;
    os_unfair_lock_unlock(&ul);

    if (pthread_mutex_lock(&rm) || pthread_mutex_lock(&rm)) b |= 512;
    rcount++;
    if (pthread_mutex_unlock(&rm) || pthread_mutex_unlock(&rm)) b |= 512;
  }

  /* A barrier on the static condition variable. */
  pthread_mutex_lock(&m);
  if (++arrived == WORKERS) pthread_cond_broadcast(&cv);
  while (arrived < WORKERS)
    if (pthread_cond_wait(&cv, &m)) {
      b |= 1024;
      sched_yield();
    }
  pthread_mutex_unlock(&m);

  bad[i] = b;
  return (void *)(i * i);
}

static volatile int cleanup_ran, cancel_started;
static void cleanup(void *p) { *(volatile int *)p = 1; }

static void *cancellee(void *arg) {
  (void)arg;
  pthread_cleanup_push(cleanup, (void *)&cleanup_ran);
  cancel_started = 1;
  for (;;) {
    pthread_testcancel();
    sched_yield();
  }
  pthread_cleanup_pop(0);
  return 0;
}

static pthread_mutex_t dm = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t dcv = PTHREAD_COND_INITIALIZER;
static int detached_ran;

static void *detached(void *arg) {
  pthread_mutex_lock(&dm);
  detached_ran = (int)(unsigned long)arg;
  pthread_cond_signal(&dcv);
  pthread_mutex_unlock(&dm);
  return 0;
}


/* ---- stack, scheduling and port queries -------------------------------------------- */

#define USTACK 65536
static char ustack[USTACK] __attribute__((aligned(16384)));
static volatile int ustack_ok, guard_ok;

/* Calls ___chkstk_darwin for n bytes and reports whether x9..x11 survived. */
#ifdef __APPLE__
#define CHKSTK "____chkstk_darwin" /* Mach-O adds the C underscore to ___chkstk_darwin */
#else
#define CHKSTK "___chkstk_darwin"
#endif
static int chkstk(unsigned long n) {
  unsigned long a = n, b = 0x1111, c = 0x2222;
  __asm__ volatile("mov x9, %0\n\tmov x10, %1\n\tmov x11, %2\n\tbl " CHKSTK "\n\t"
                   "mov %0, x9\n\tmov %1, x10\n\tmov %2, x11"
                   : "+r"(a), "+r"(b), "+r"(c)
                   :
                   : "x9", "x10", "x11", "x30", "memory", "cc");
  return a == n && b == 0x1111 && c == 0x2222;
}

static void *on_user_stack(void *arg) {
  (void)arg;
  char here;
  pthread_t me = pthread_self();
  unsigned long top = (unsigned long)ustack + USTACK;
  ustack_ok = (unsigned long)&here > (unsigned long)ustack && (unsigned long)&here < top &&
              (unsigned long)pthread_get_stackaddr_np(me) == top &&
              pthread_get_stacksize_np(me) == USTACK &&
              pthread_from_mach_thread_np(pthread_mach_thread_np(me)) == me && chkstk(32768);
  return 0;
}

static void *guarded(void *arg) {
  (void)arg;
  char here;
  pthread_t me = pthread_self();
  unsigned long top = (unsigned long)pthread_get_stackaddr_np(me);
  guard_ok = pthread_get_stacksize_np(me) == 131072 && (unsigned long)&here < top &&
             (unsigned long)&here > top - 131072 && chkstk(65536);
  return 0;
}

int main(void) {
  s("L06 pthread v0");
  end();

  /* Static initializer bytes, as a Mac program's data section holds them. */
  s("static sigs mutex=");
  x((unsigned long)m.__sig);
  s(" recursive=");
  x((unsigned long)rm.__sig);
  s(" errorcheck=");
  x((unsigned long)em.__sig);
  s(" cond=");
  x((unsigned long)cv.__sig);
  s(" once=");
  x((unsigned long)once.__sig);
  end();
  s("sizes pthread=");
  d((long)sizeof(struct _opaque_pthread_t));
  s(" attr=");
  d((long)sizeof(pthread_attr_t));
  s(" mutex=");
  d((long)sizeof(pthread_mutex_t));
  s(" cond=");
  d((long)sizeof(pthread_cond_t));
  s(" once=");
  d((long)sizeof(pthread_once_t));
  s(" rwlock=");
  d((long)sizeof(pthread_rwlock_t));
  end();

  check(pthread_main_np() == 1, "main_np");
  check(tsd()[0] == (void *)pthread_self(), "main tsd slot0");
  check(pthread_mach_thread_np(pthread_self()) == (unsigned)(unsigned long)tsd()[3], "main tsd slot3");
  s("main qos_main=");
  x(qos_class_main());
  s(" qos_self=");
  x(qos_class_self());
  end();

  check(pthread_key_create(&key, dtor) == 0, "key_create");
  check(pthread_getspecific(key) == 0, "key fresh");
  check(pthread_introspection_hook_install(hook_fn) == 0, "hook first");

  /* QoS attributes. */
  pthread_attr_t qa;
  qos_class_t c;
  int rp;
  pthread_attr_init(&qa);
  check(pthread_attr_set_qos_class_np(&qa, 0x42, 0) == EINVAL, "qos bad class");
  check(pthread_attr_set_qos_class_np(&qa, QOS_CLASS_UTILITY, -16) == EINVAL, "qos bad relpri");
  check(pthread_attr_set_qos_class_np(&qa, QOS_CLASS_UTILITY, 1) == EINVAL, "qos positive relpri");
  check(pthread_attr_set_qos_class_np(&qa, QOS_CLASS_USER_INITIATED, -2) == 0, "qos set");
  check(pthread_attr_get_qos_class_np(&qa, &c, &rp) == 0 && c == QOS_CLASS_USER_INITIATED && rp == -2,
        "qos get");

  pthread_t w[WORKERS];
  for (unsigned long i = 0; i < WORKERS; i++)
    check(pthread_create(&w[i], i < 4 ? &qa : 0, worker, (void *)i) == 0, "create");
  check(pthread_is_threaded_np() == 1, "is_threaded");
  unsigned long sum = 0;
  for (int i = 0; i < WORKERS; i++) {
    void *r;
    check(pthread_join(w[i], &r) == 0, "join");
    sum += (unsigned long)r;
  }
  pthread_attr_destroy(&qa);

  s("workers counter=");
  d((long)counter);
  s(" unfair=");
  d((long)ucounter);
  s(" recursive=");
  d((long)rcount);
  s(" once_runs=");
  d(once_runs);
  s(" joined_sum=");
  d((long)sum);
  end();
  s("workers bad=");
  for (int i = 0; i < WORKERS; i++) {
    x(bad[i]);
    s(i + 1 < WORKERS ? "," : "");
  }
  end();
  s("workers qos=");
  for (int i = 0; i < WORKERS; i++) {
    x(qos[i]);
    s("/");
    d(relpri[i]);
    s(i + 1 < WORKERS ? "," : "");
  }
  end();
  s("destructors runs=");
  d(dtor_runs);
  s(" sum=");
  x(dtor_sum);
  end();

  /* QoS of the calling thread. */
  check(pthread_set_qos_class_self_np(QOS_CLASS_UTILITY, -5) == 0, "qos set self");
  check(pthread_get_qos_class_np(pthread_self(), &c, &rp) == 0, "qos get self");
  s("main after set_self qos_self=");
  x(qos_class_self());
  s(" get=");
  x(c);
  s("/");
  d(rp);
  end();

  /* Mutex types and error returns. */
  check(pthread_mutex_lock(&em) == 0, "em lock");
  check(pthread_mutex_lock(&em) == EDEADLK, "em relock EDEADLK");
  check(pthread_mutex_unlock(&em) == 0, "em unlock");
  check(pthread_mutex_unlock(&em) == EPERM, "em unlock EPERM");
  check(pthread_mutex_lock(&m) == 0 && pthread_mutex_trylock(&m) == EBUSY, "trylock EBUSY");
  check(pthread_mutex_unlock(&m) == 0, "m unlock");
  pthread_mutex_t bogus = {0x1234, {0}};
  check(pthread_mutex_lock(&bogus) == EINVAL, "bogus sig EINVAL");
  pthread_mutexattr_t ma;
  pthread_mutex_t dyn;
  int ty = -1;
  check(pthread_mutexattr_init(&ma) == 0 && pthread_mutexattr_settype(&ma, PTHREAD_MUTEX_RECURSIVE) == 0 &&
            pthread_mutexattr_gettype(&ma, &ty) == 0 && ty == PTHREAD_MUTEX_RECURSIVE,
        "mutexattr");
  check(pthread_mutex_init(&dyn, &ma) == 0, "mutex_init");
  check(pthread_mutex_lock(&dyn) == 0 && pthread_mutex_trylock(&dyn) == 0, "dyn recursive");
  check(pthread_mutex_unlock(&dyn) == 0 && pthread_mutex_unlock(&dyn) == 0, "dyn unlock");
  check(pthread_mutex_destroy(&dyn) == 0 && pthread_mutexattr_destroy(&ma) == 0, "destroy");
  s("mutex checks done");
  end();

  /* Cancellation at a cancellation point, with an SDK cleanup handler. */
  pthread_t ct;
  void *cr = 0;
  check(pthread_create(&ct, 0, cancellee, 0) == 0, "create cancellee");
  while (!cancel_started) sched_yield();
  check(pthread_cancel(ct) == 0, "cancel");
  check(pthread_join(ct, &cr) == 0, "join cancelled");
  s("cancel result_is_canceled=");
  d(cr == PTHREAD_CANCELED);
  s(" cleanup_ran=");
  d(cleanup_ran);
  end();

  /* Introspection: 10 threads so far, all joined. */
  check(pthread_introspection_hook_install(0) == hook_fn, "hook uninstall");
  s("introspection create=");
  d(events[1]);
  s(" start=");
  d(events[2]);
  s(" terminate=");
  d(events[3]);
  s(" destroy=");
  d(events[4]);
  end();

  /* A detached thread; the guest checks its memory is gone at the end. */
  pthread_attr_t da;
  pthread_t dt;
  int ds = 0;
  pthread_attr_init(&da);
  check(pthread_attr_setdetachstate(&da, PTHREAD_CREATE_DETACHED) == 0 &&
            pthread_attr_getdetachstate(&da, &ds) == 0 && ds == PTHREAD_CREATE_DETACHED,
        "detachstate");
  pthread_mutex_lock(&dm);
  check(pthread_create(&dt, &da, detached, (void *)7) == 0, "create detached");
  while (!detached_ran)
    if (pthread_cond_wait(&dcv, &dm)) {
      check(0, "detached wait");
      sched_yield();
    }
  pthread_mutex_unlock(&dm);
  pthread_attr_destroy(&da);
  s("detached ran=");
  d(detached_ran);
  end();

  /* Scheduling parameters, caller-provided and guarded stacks, port lookup, names. */
  struct sched_param sp;
  pthread_attr_t sa;
  int pol = 0;
  pthread_attr_init(&sa);
  check(pthread_attr_getschedparam(&sa, &sp) == 0, "attr getschedparam");
  s("sched attr_prio=");
  d(sp.sched_priority);
  check(pthread_getschedparam(pthread_self(), &pol, &sp) == 0, "getschedparam");
  s(" main=");
  d(pol);
  s("/");
  d(sp.sched_priority);
  check(pthread_setschedparam(pthread_self(), 99, &sp) == EINVAL, "setschedparam bad policy");
  sp.sched_priority = 31;
  check(pthread_setschedparam(pthread_self(), SCHED_OTHER, &sp) == 0, "setschedparam");
  sp.sched_priority = 20;
  check(pthread_attr_setschedparam(&sa, &sp) == 0 && pthread_attr_getschedparam(&sa, &sp) == 0 &&
            sp.sched_priority == 20,
        "attr setschedparam");
  end();
  pthread_attr_destroy(&sa);

  pthread_t ut;
  pthread_attr_init(&sa);
  check(pthread_attr_setstack(&sa, ustack + 1, USTACK) == EINVAL, "setstack misaligned");
  check(pthread_attr_setstack(&sa, ustack, 4096) == EINVAL, "setstack small");
  check(pthread_attr_setstack(&sa, ustack, USTACK) == 0, "setstack");
  check(pthread_create(&ut, &sa, on_user_stack, 0) == 0 && pthread_join(ut, 0) == 0, "user stack thread");
  pthread_attr_destroy(&sa);
  pthread_attr_init(&sa);
  check(pthread_attr_setguardsize(&sa, 0x2001) == EINVAL, "guardsize odd");
  check(pthread_attr_setguardsize(&sa, 0x8000) == 0 && pthread_attr_setstacksize(&sa, 131072) == 0,
        "guardsize");
  check(pthread_create(&ut, &sa, guarded, 0) == 0 && pthread_join(ut, 0) == 0, "guarded thread");
  pthread_attr_destroy(&sa);
  char name[16] = {'x', 0};
  char here;
  pthread_t self = pthread_self();
  check(pthread_getname_np(self, name, sizeof name) == 0 && name[0] == 0, "getname");
  check(pthread_from_mach_thread_np(pthread_mach_thread_np(self)) == self, "from_mach_thread");
  check((unsigned long)pthread_get_stackaddr_np(self) > (unsigned long)&here, "main stackaddr");
  check(chkstk(40000), "main chkstk");
  s("stacks user=");
  d(ustack_ok);
  s(" guarded=");
  d(guard_ok);
  s(" main_size=");
  d((long)pthread_get_stacksize_np(self));
  end();

  check(pthread_key_delete(key) == 0, "key_delete");
  s("done fails=");
  d(fails);
  end();
  return fails != 0;
}
