/* L06 libpthread internals. Apache-2.0, original code.
 * Numbers are Darwin interface facts (facts/darwin-pthread.json); the layout of
 * struct l06_thread beyond the fixed ABI fields (sig at 0, cleanup stack at 8,
 * TSD at 224, total 8192 bytes) is Tirol's own. */
#ifndef L06_INTERNAL_H
#define L06_INTERNAL_H

#include "l06_pthread.h"

typedef unsigned char u8;
typedef unsigned int u32;
typedef int i32;
typedef unsigned long u64;
typedef long i64;

#define EXPORT __attribute__((visibility("default")))
#define HIDDEN __attribute__((visibility("hidden")))

/* errno (xnu bsd/sys/errno.h) */
#define EPERM 1
#define ESRCH 3
#define EINTR 4
#define EDEADLK 11
#define ENOMEM 12
#define EBUSY 16
#define EINVAL 22
#define EAGAIN 35
#define ENOENT 2
#define EOWNERDEAD 105

/* Internal signatures (libpthread-539 src/types_internal.h). The static-initializer
 * values come from l06_pthread.h, unless the negative control overrides one. */
#define SIG_THREAD 0x54485244   /* 'THRD' */
#define SIG_ATTR 0x54484441     /* 'THDA' */
#define SIG_MUTEX 0x4D555458    /* 'MUTX' */
#define SIG_MUTEX_ATTR 0x4D545841 /* 'MTXA' */
#define SIG_COND_ULOCK 0x434F4E46 /* 'CONF' */
#define SIG_COND_ATTR 0x434E4441  /* 'CNDA' */
#define SIG_ONCE 0x4F4E4345     /* 'ONCE' */
#ifdef L06_MUTANT_MUTEX_SIG
/* NEGATIVE CONTROL ONLY: the library's idea of the static mutex signature is wrong. */
#define LIB_MUTEX_SIG_init 0x32AAABA6
#else
#define LIB_MUTEX_SIG_init _PTHREAD_MUTEX_SIG_init
#endif

/* TSD slots (libpthread-539 private/pthread/tsd_private.h). */
#define TSD_SELF 0
#define TSD_ERRNO 1 /* L04's errno word lives here (value, not pointer); untouched */
#define TSD_MIG_REPLY 2
#define TSD_MACH_THREAD_SELF 3
#define TSD_QOS 4
#define TSD_RETURN_TO_KERNEL 5
#define TSD_STATIC_FIRST 10   /* pthread_key_init_np range [10, 256) */
#define TSD_KEYS_FIRST 256    /* pthread_key_create range [256, 768) */
#define TSD_KEYS_END 768
#define TSD_OFFSET 224

/* Calls (xnu syscalls.master, osfmk mach_traps; recorded by L04 and K01). */
#define SYS_EXIT 1
#define SYS_MUNMAP 73
#define SYS_MMAP 197
#define SYS_BSDTHREAD_CREATE 360
#define SYS_BSDTHREAD_TERMINATE 361
#define SYS_BSDTHREAD_REGISTER 366
#define SYS_THREAD_SELFID 372
#define SYS_ULOCK_WAIT 515
#define SYS_ULOCK_WAKE 516
#define MACH_THREAD_SELF_TRAP (-27)
#define MACH_SWTCH_PRI (-59)

#define UL_COMPARE_AND_WAIT 1
#define UL_UNFAIR_LOCK 2
#define ULF_WAKE_ALL 0x100
#define ULF_NO_ERRNO 0x01000000

#define PTHREAD_START_CUSTOM 0x01000000
#define PTHREAD_START_QOSCLASS 0x08000000
#define PTHREAD_START_QOSCLASS_MASK 0x00ffffff
#define PTHREAD_FEATURE_REQUIRED (0x02 | 0x04 | 0x08 | 0x10 | 0x40000000)

#define PROT_RW 3
#define MAP_PRIVATE_ANON 0x1002

#define PAGE 0x4000ul
#define DEFAULT_STACK (512ul * 1024)
#define GUARD PAGE
#define MAIN_STACK_SIZE (8ul << 20) /* macOS default stack rlimit */
#define DEFAULT_PRIORITY 31       /* BASEPRI_DEFAULT */

/* pthread_priority_t (xnu/libpthread qos_private). */
#define PP_QOS_SHIFT 8
#define PP_QOS_MASK 0x003fff00u
#define PP_REL_MASK 0x000000ffu

/* Unsupported entry point ids, rendered by the guest kernel as T0 UNSUPPORTED. */
#define U_PTHREAD_KILL 1
#define U_PTHREAD_SIGMASK 2
#define U_COND_TIMEDWAIT 3
#define U_COND_TIMEDWAIT_REL 4
#define U_ATFORK 7
#define U_WQTHREAD 8
#define U_MAIN_EXIT 9
#define U_TSD_BASE_ZERO 10
#define U_KERNEL_FEATURES 11
#define U_INTERNAL 12

/* Flags in l06_thread.flags */
#define TF_DETACHED 1u
#define TF_EXITED 2u
#define TF_JOINED 4u
#define TF_USERSTACK 8u /* stack from pthread_attr_setstack: map holds only t */

struct l06_thread {
  long sig;                                   /* 0x00 */
  struct __darwin_pthread_handler_rec *cleanup; /* 0x08: SDK cleanup macros */
  u32 lock;                                   /* 0x10 os_unfair_lock word */
  u32 flags;                                  /* 0x14 */
  u32 gate;                                   /* 0x18 0 running, 1 exited */
  u32 cancel_state;                           /* 0x1c ENABLE bit 0, DEFERRED bit 1 */
  u32 cancel_pending;                         /* 0x20 */
  u32 kport;                                  /* 0x24 */
  void *retval;                               /* 0x28 */
  u64 map_base, map_size, stack_size;         /* 0x30..0x48 */
  u64 thread_id;                              /* 0x48 */
  u64 *tsdp;                                  /* 0x50 this thread's TSD base */
  struct l06_thread *next;                    /* 0x58 all-threads list */
  void *(*fun)(void *);                       /* 0x60 */
  void *arg;                                  /* 0x68 */
  u64 guard;                                  /* 0x70 guard bytes below the stack */
  u64 stack_lo;                               /* 0x78 lowest stack address */
  int policy, prio;                           /* 0x80 sched policy and priority */
  char name[64];                              /* 0x88 including NUL */
  u8 pad[TSD_OFFSET - 0x88 - 64];
  u64 tsd[TSD_KEYS_END];                      /* 0xe0 */
  u8 tail[8192 - TSD_OFFSET - TSD_KEYS_END * 8];
};
_Static_assert(__builtin_offsetof(struct l06_thread, tsd) == TSD_OFFSET, "tsd at 224");
_Static_assert(sizeof(struct l06_thread) == sizeof(struct _opaque_pthread_t), "pthread_t 8192");
_Static_assert(sizeof(pthread_mutex_t) == 64 && sizeof(pthread_cond_t) == 48 &&
               sizeof(pthread_once_t) == 16 && sizeof(pthread_attr_t) == 64 &&
               sizeof(pthread_mutexattr_t) == 16 && sizeof(pthread_rwlock_t) == 200,
               "SDK sizes");

struct l06_attr {
  long sig;
  u32 detached, qos_set;
  u64 stacksize;
  u32 pp, prio;      /* prio: sched_param.sched_priority */
  u64 guardsize;     /* bytes, page multiple */
  u64 stackaddr;     /* 0 = library-allocated stack, else the stack's top */
  u8 rest[64 - 48];
};
_Static_assert(sizeof(struct l06_attr) == sizeof(pthread_attr_t), "attr size");

struct l06_mutex {
  long sig;
  u32 lock;  /* os_unfair_lock word: owner port, bit 0 = no waiters */
  u32 type;
  u32 count; /* recursion depth */
  u8 rest[64 - 20];
};
_Static_assert(sizeof(struct l06_mutex) == sizeof(pthread_mutex_t), "mutex size");

struct l06_mutexattr { long sig; u32 type, pad; };
struct l06_cond { long sig; u32 seq, pad; u8 rest[32]; };
struct l06_once { long sig; u32 state, pad; };

/* sys.c */
HIDDEN u64 l06_sys(i64 nr, u64 a0, u64 a1, u64 a2, u64 a3, u64 a4, u64 a5, int *err);
HIDDEN u64 l06_mach(i64 nr, u64 a0);
HIDDEN void l06_unsupported(u64 id) __attribute__((noreturn));
HIDDEN u64 *l06_tsd(void);
HIDDEN int l06_ulock_wait(u32 op, void *addr, u32 value);
HIDDEN void l06_ulock_wake(u32 op, void *addr);

/* sync.c */
HIDDEN void l06_lock(u32 *l);
HIDDEN void l06_unlock(u32 *l);

/* pthread.c */
HIDDEN void l06_testcancel_self(void);

static inline u32 load_acq(u32 *p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
static inline void store_rel(u32 *p, u32 v) { __atomic_store_n(p, v, __ATOMIC_RELEASE); }
static inline int cas(u32 *p, u32 *expect, u32 v) {
  return __atomic_compare_exchange_n(p, expect, v, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED);
}
static inline u32 self_port(void) { return (u32)l06_tsd()[TSD_MACH_THREAD_SELF]; }

#endif
