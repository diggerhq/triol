/* R02: Tirol libdispatch internals. Apache-2.0, original code.
 *
 * Design (README "Design"): every queue is a FIFO of continuations with a width.
 * Serial queues run one item at a time (every item is exclusive); concurrent queues
 * run any number of non-barrier items, and a barrier waits for them to drain. Runnable
 * items go to one of six root (global) queues; a root push asks the kernel for a
 * workqueue thread through libpthread's workqueue SPI (K01 workq_kernreturn
 * QUEUE_REQTHREADS). All blocking goes through ulock_wait/ulock_wake (K01). */
#ifndef R02_INTERNAL_H
#define R02_INTERNAL_H

#include <dispatch/dispatch.h>

typedef unsigned long u64;
typedef long i64;
typedef unsigned int u32;
typedef int i32;

#define EXPORT __attribute__((visibility("default")))
#define HIDDEN __attribute__((visibility("hidden")))
#define unlikely(x) __builtin_expect(!!(x), 0)

/* ---- kernel interface (recorded in vectors/interfaces.json) ---- */
#define SYS_ULOCK_WAIT 515
#define SYS_ULOCK_WAKE 516
#define UL_COMPARE_AND_WAIT 1
#define UL_COMPARE_AND_WAIT64 5
#define ULF_WAKE_ALL 0x100
#define ULF_NO_ERRNO 0x01000000
#define ENOENT 2
#define EINTR 4
#define EFAULT 14

/* Darwin TSD slot libdispatch owns for the current queue (__PTK_LIBDISPATCH_KEY0). */
#define TSD_DISPATCH_QUEUE 20
/* KERN_OPERATION_TIMED_OUT: what a timed-out wait returns. */
#define DISPATCH_TIMEOUT_RESULT 49

/* ---- libpthread workqueue SPI (Darwin pthread/workqueue_private.h names) ---- */
typedef unsigned long pthread_priority_t;
typedef void (*pthread_workqueue_function2_t)(pthread_priority_t priority);
extern int _pthread_workqueue_init(pthread_workqueue_function2_t func, int offset, int flags);
extern int _pthread_workqueue_addthreads(int numthreads, pthread_priority_t priority);

/* ---- libsystem_malloc / libsystem_blocks ---- */
extern void *malloc(unsigned long n);
extern void *calloc(unsigned long count, unsigned long n);
extern void free(void *p);
extern void *_Block_copy(const void *block);
extern void _Block_release(const void *block);

/* ---- syscalls, traps (sys.c) ---- */
HIDDEN u64 r02_sys(i64 nr, u64 a0, u64 a1, u64 a2, u64 a3, int *err);
/* 0, or a negative errno. */
HIDDEN int r02_ulock_wait(u32 op, void *addr, u64 value);
HIDDEN void r02_ulock_wake(u32 op, void *addr, int all);
HIDDEN u64 *r02_tsd(void);

/* Ids passed in x16 with brk #0x5202 (unsupported) and brk #0x5203 (client crash);
 * qemu/src/main.rs maps them back to names. Keep both lists in step. */
enum {
  U_DISPATCH_AFTER = 1,
  U_DISPATCH_TIME,
  U_TIMED_WAIT,
  U_SOURCE,
  U_SET_TARGET_QUEUE,
  U_QUEUE_ATTR,
  U_GLOBAL_QUEUE_FLAGS,
  U_MAIN_SYNC_FROM_MAIN,
  U_KERNEL,
};
enum {
  C_OVER_RELEASE = 1,
  C_GROUP_LEAVE,
  C_OVER_RESUME,
  C_RELEASE_SUSPENDED,
  C_SEMA_IN_USE,
  C_DISPATCH_MAIN_THREAD,
  C_NO_MEMORY,
  C_RELEASE_GLOBAL,
  C_SYNC_DEADLOCK,
  C_ASSERT_QUEUE,
  C_TIMER_HANDLER,
};
HIDDEN __attribute__((noreturn)) void r02_unsupported(u64 id);
HIDDEN __attribute__((noreturn)) void r02_crash(u64 id);

/* ---- ulock mutex: 0 free, 1 held, 2 held with waiters ---- */
HIDDEN void r02_lock(u32 *l);
HIDDEN void r02_unlock(u32 *l);

/* ---- objects ---- */
enum { K_QUEUE = 1, K_GROUP, K_SEMA, K_TIMER };
#define OBJ_STATIC (1u << 31) /* global and main queues: refcount ignored */

struct dispatch_object_s {
  u32 kind;
  i32 ref;
  void *ctxt;
  dispatch_function_t finalizer;
};

/* A continuation: one submitted function call. */
enum {
  DC_BARRIER = 1,  /* exclusive on its queue */
  DC_SYNC = 2,     /* a dispatch_sync waiter: woken, runs on the caller's thread */
  DC_ON_DRAINER = 4, /* sync to the main queue: runs on the main thread, then wakes */
  DC_GROUP = 8,    /* leave `group` after running */
};
struct dc {
  struct dc *next;
  dispatch_function_t fn;
  void *ctxt;
  struct dispatch_queue_s *q; /* custom/main queue it belongs to, or 0 on a root */
  struct dispatch_group_s *group;
  u32 flags;
  u32 event; /* DC_SYNC / DC_ON_DRAINER: set to 1 when the waiter may go on */
};

struct specific {
  struct specific *next;
  const void *key;
  void *ctxt;
  dispatch_function_t destructor;
};

enum { Q_ROOT = 1, Q_MAIN, Q_SERIAL, Q_CONCURRENT };
#define NROOTS 6

struct dispatch_queue_s {
  struct dispatch_object_s o;
  u32 qkind;
  u32 lock;
  const char *label;
  struct dc *head, *tail;
  u32 running;         /* non-barrier items handed out */
  u32 exclusive;       /* a barrier (or serial item) is handed out */
  u32 suspend;
  u32 event;           /* Q_MAIN: bumped on every push (dispatch_main waits on it) */
  u32 root;            /* index of the root queue it drains on */
  struct specific *specific;
};

struct dispatch_group_s {
  struct dispatch_object_s o;
  i64 count;
  u32 gen;
  u32 lock;
  struct dc *notify_head, *notify_tail;
};

struct dispatch_semaphore_s {
  struct dispatch_object_s o;
  i64 value;
  i64 orig;
  u32 signals;
};

struct dispatch_source_s {
  struct dispatch_object_s o;
  dispatch_queue_t target;
  dispatch_time_t start;
  dispatch_function_t handler;
  u32 active;
};

HIDDEN void r02_timer_activate(dispatch_source_t source);

struct dispatch_queue_attr_s {
  u32 concurrent;
};

HIDDEN extern struct dispatch_queue_s r02_roots[NROOTS];
HIDDEN void *r02_alloc(unsigned long n);
HIDDEN struct dc *r02_dc(dispatch_function_t fn, void *ctxt, u32 flags);
HIDDEN void r02_queue_push(struct dispatch_queue_s *q, struct dc *dc);
HIDDEN void r02_queue_dispose(struct dispatch_queue_s *q);
HIDDEN void r02_group_dispose(struct dispatch_group_s *g);
HIDDEN void r02_sema_dispose(struct dispatch_semaphore_s *s);
HIDDEN struct dispatch_queue_s *r02_current(void);
HIDDEN void r02_set_current(struct dispatch_queue_s *q);
HIDDEN void r02_init(void);

#define LOAD(p) __atomic_load_n((p), __ATOMIC_SEQ_CST)
#define STORE(p, v) __atomic_store_n((p), (v), __ATOMIC_SEQ_CST)
#define ADD(p, v) __atomic_add_fetch((p), (v), __ATOMIC_SEQ_CST)
#define SUB(p, v) __atomic_sub_fetch((p), (v), __ATOMIC_SEQ_CST)
#define CAS(p, e, d) __atomic_compare_exchange_n((p), (e), (d), 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)
#define XCHG(p, v) __atomic_exchange_n((p), (v), __ATOMIC_SEQ_CST)

#endif
