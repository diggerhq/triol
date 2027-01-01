/* L06: the public Darwin arm64 pthread ABI as Tirol implements it. Apache-2.0, original.
 *
 * Sizes, signatures and constants are interface facts recorded in
 * facts/darwin-pthread.json (read from Apple libpthread-539, APSL-2.0, under
 * docs/decisions.md rows 5 and 16; no header text is copied). The shapes below
 * must equal the macOS SDK's so that a Mac-built program's static initializers
 * and stack-allocated objects have the same bytes here; tools/run.py checks the
 * numbers against the facts file.
 *
 * tests/prog.c includes this header off Apple and <pthread.h> on a Mac. */
#ifndef L06_PTHREAD_H
#define L06_PTHREAD_H

typedef unsigned long l06_size_t;

struct __darwin_pthread_handler_rec {
  void (*__routine)(void *);
  void *__arg;
  struct __darwin_pthread_handler_rec *__next;
};

typedef struct _opaque_pthread_t {
  long __sig;
  struct __darwin_pthread_handler_rec *__cleanup_stack;
  char __opaque[8176];
} *pthread_t;

typedef struct { long __sig; char __opaque[56]; } pthread_attr_t;
typedef struct { long __sig; char __opaque[56]; } pthread_mutex_t;
typedef struct { long __sig; char __opaque[8]; } pthread_mutexattr_t;
typedef struct { long __sig; char __opaque[40]; } pthread_cond_t;
typedef struct { long __sig; char __opaque[8]; } pthread_condattr_t;
typedef struct { long __sig; char __opaque[8]; } pthread_once_t;
typedef struct { long __sig; char __opaque[192]; } pthread_rwlock_t;
typedef unsigned long pthread_key_t;
typedef struct { unsigned int _os_unfair_lock_opaque; } os_unfair_lock, *os_unfair_lock_t;

#define _PTHREAD_MUTEX_SIG_init 0x32AAABA7
#define _PTHREAD_ERRORCHECK_MUTEX_SIG_init 0x32AAABA1
#define _PTHREAD_RECURSIVE_MUTEX_SIG_init 0x32AAABA2
#define _PTHREAD_FIRSTFIT_MUTEX_SIG_init 0x32AAABA3
#define _PTHREAD_COND_SIG_init 0x3CB0B1BB
#define _PTHREAD_ONCE_SIG_init 0x30B1BCBA
#define _PTHREAD_RWLOCK_SIG_init 0x2DA8B3B4

#define PTHREAD_MUTEX_INITIALIZER {_PTHREAD_MUTEX_SIG_init, {0}}
#define PTHREAD_ERRORCHECK_MUTEX_INITIALIZER {_PTHREAD_ERRORCHECK_MUTEX_SIG_init, {0}}
#define PTHREAD_RECURSIVE_MUTEX_INITIALIZER {_PTHREAD_RECURSIVE_MUTEX_SIG_init, {0}}
#define PTHREAD_FIRSTFIT_MUTEX_INITIALIZER {_PTHREAD_FIRSTFIT_MUTEX_SIG_init, {0}}
#define PTHREAD_COND_INITIALIZER {_PTHREAD_COND_SIG_init, {0}}
#define PTHREAD_ONCE_INIT {_PTHREAD_ONCE_SIG_init, {0}}
#define PTHREAD_RWLOCK_INITIALIZER {_PTHREAD_RWLOCK_SIG_init, {0}}
#define OS_UNFAIR_LOCK_INIT {0}

#define PTHREAD_CREATE_JOINABLE 1
#define PTHREAD_CREATE_DETACHED 2
#define PTHREAD_CANCEL_ENABLE 0x01
#define PTHREAD_CANCEL_DISABLE 0x00
#define PTHREAD_CANCEL_DEFERRED 0x02
#define PTHREAD_CANCEL_ASYNCHRONOUS 0x00
#define PTHREAD_CANCELED ((void *)1)
#define PTHREAD_MUTEX_NORMAL 0
#define PTHREAD_MUTEX_ERRORCHECK 1
#define PTHREAD_MUTEX_RECURSIVE 2
#define PTHREAD_MUTEX_DEFAULT PTHREAD_MUTEX_NORMAL
#define PTHREAD_STACK_MIN 16384
#define PTHREAD_KEYS_MAX 512
#define PTHREAD_DESTRUCTOR_ITERATIONS 4
#define SCHED_OTHER 1
#define SCHED_FIFO 4
#define SCHED_RR 2
struct sched_param { int sched_priority; char __opaque[4]; };

typedef unsigned int qos_class_t;
#define QOS_CLASS_USER_INTERACTIVE 0x21
#define QOS_CLASS_USER_INITIATED 0x19
#define QOS_CLASS_DEFAULT 0x15
#define QOS_CLASS_UTILITY 0x11
#define QOS_CLASS_BACKGROUND 0x09
#define QOS_CLASS_UNSPECIFIED 0x00
#define QOS_MIN_RELATIVE_PRIORITY (-15)

enum {
  PTHREAD_INTROSPECTION_THREAD_CREATE = 1,
  PTHREAD_INTROSPECTION_THREAD_START,
  PTHREAD_INTROSPECTION_THREAD_TERMINATE,
  PTHREAD_INTROSPECTION_THREAD_DESTROY,
};
typedef void (*pthread_introspection_hook_t)(unsigned int event, pthread_t thread, void *addr,
                                             l06_size_t size);

/* The SDK's cleanup macros, which reach into pthread_t at byte 8. */
#define pthread_cleanup_push(func, val)                 \
  {                                                     \
    struct __darwin_pthread_handler_rec __handler;      \
    pthread_t __self = pthread_self();                  \
    __handler.__routine = func;                         \
    __handler.__arg = val;                              \
    __handler.__next = __self->__cleanup_stack;         \
    __self->__cleanup_stack = &__handler;
#define pthread_cleanup_pop(execute)                    \
    __self->__cleanup_stack = __handler.__next;         \
    if (execute) (__handler.__routine)(__handler.__arg); \
  }

int pthread_create(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *);
int pthread_join(pthread_t, void **);
int pthread_detach(pthread_t);
void pthread_exit(void *) __attribute__((noreturn));
pthread_t pthread_self(void);
int pthread_equal(pthread_t, pthread_t);
int pthread_main_np(void);
int pthread_is_threaded_np(void);
int pthread_threadid_np(pthread_t, unsigned long long *);
unsigned int pthread_mach_thread_np(pthread_t);
int sched_yield(void);

int pthread_attr_init(pthread_attr_t *);
int pthread_attr_destroy(pthread_attr_t *);
int pthread_attr_setdetachstate(pthread_attr_t *, int);
int pthread_attr_getdetachstate(const pthread_attr_t *, int *);
int pthread_attr_setstacksize(pthread_attr_t *, l06_size_t);
int pthread_attr_setstack(pthread_attr_t *, void *, l06_size_t);
int pthread_attr_setguardsize(pthread_attr_t *, l06_size_t);
int pthread_attr_setschedparam(pthread_attr_t *, const struct sched_param *);
int pthread_attr_getschedparam(const pthread_attr_t *, struct sched_param *);
int pthread_setschedparam(pthread_t, int, const struct sched_param *);
int pthread_getschedparam(pthread_t, int *, struct sched_param *);
pthread_t pthread_from_mach_thread_np(unsigned int);
void *pthread_get_stackaddr_np(pthread_t);
l06_size_t pthread_get_stacksize_np(pthread_t);
int pthread_getname_np(pthread_t, char *, l06_size_t);
int pthread_attr_getstacksize(const pthread_attr_t *, l06_size_t *);

int pthread_mutex_init(pthread_mutex_t *, const pthread_mutexattr_t *);
int pthread_mutex_destroy(pthread_mutex_t *);
int pthread_mutex_lock(pthread_mutex_t *);
int pthread_mutex_trylock(pthread_mutex_t *);
int pthread_mutex_unlock(pthread_mutex_t *);
int pthread_mutexattr_init(pthread_mutexattr_t *);
int pthread_mutexattr_destroy(pthread_mutexattr_t *);
int pthread_mutexattr_settype(pthread_mutexattr_t *, int);
int pthread_mutexattr_gettype(const pthread_mutexattr_t *, int *);

int pthread_cond_init(pthread_cond_t *, const pthread_condattr_t *);
int pthread_cond_destroy(pthread_cond_t *);
int pthread_cond_wait(pthread_cond_t *, pthread_mutex_t *);
int pthread_cond_signal(pthread_cond_t *);
int pthread_cond_broadcast(pthread_cond_t *);

int pthread_condattr_init(pthread_condattr_t *);
int pthread_condattr_destroy(pthread_condattr_t *);

int pthread_once(pthread_once_t *, void (*)(void));

int pthread_key_create(pthread_key_t *, void (*)(void *));
int pthread_key_delete(pthread_key_t);
void *pthread_getspecific(pthread_key_t);
int pthread_setspecific(pthread_key_t, const void *);

int pthread_attr_set_qos_class_np(pthread_attr_t *, qos_class_t, int);
int pthread_attr_get_qos_class_np(pthread_attr_t *, qos_class_t *, int *);
int pthread_set_qos_class_self_np(qos_class_t, int);
int pthread_get_qos_class_np(pthread_t, qos_class_t *, int *);
qos_class_t qos_class_self(void);
qos_class_t qos_class_main(void);

pthread_introspection_hook_t pthread_introspection_hook_install(pthread_introspection_hook_t);

int pthread_cancel(pthread_t);
void pthread_testcancel(void);
int pthread_setcancelstate(int, int *);
int pthread_setcanceltype(int, int *);

void os_unfair_lock_lock(os_unfair_lock_t);
int os_unfair_lock_trylock(os_unfair_lock_t); /* bool in the SDK; 0/1 here */
void os_unfair_lock_unlock(os_unfair_lock_t);

typedef struct { long sig; int shared; char reserved[12]; } pthread_rwlockattr_t;
#define PTHREAD_PROCESS_SHARED 1
#define PTHREAD_PROCESS_PRIVATE 2

int pthread_rwlockattr_init(pthread_rwlockattr_t *);
int pthread_rwlockattr_destroy(pthread_rwlockattr_t *);
int pthread_rwlockattr_setpshared(pthread_rwlockattr_t *, int);
int pthread_rwlockattr_getpshared(const pthread_rwlockattr_t *, int *);
int pthread_rwlock_init(pthread_rwlock_t *, const pthread_rwlockattr_t *);
int pthread_rwlock_destroy(pthread_rwlock_t *);
int pthread_rwlock_wrlock(pthread_rwlock_t *);
int pthread_rwlock_tryrdlock(pthread_rwlock_t *);
int pthread_rwlock_trywrlock(pthread_rwlock_t *);
int pthread_rwlock_unlock(pthread_rwlock_t *);
int pthread_setname_np(const char *);
int pthread_rwlock_rdlock(pthread_rwlock_t *);

/* Entry points that trap as unsupported (brk #0x4c06, x16 = id). */
int pthread_kill(pthread_t, int);

#endif
