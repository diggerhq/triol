/* Tirol N03: run loops, timers, threads, locks, notifications and operation queues.
 *
 * Plain C11 + POSIX threads. This is the engine under NSRunLoop, NSTimer, NSThread,
 * NSLock/NSRecursiveLock/NSCondition/NSConditionLock, NSNotificationCenter,
 * NSOperation/NSOperationQueue and the performSelector family. The Objective-C
 * surface is a thin later layer over N02 (objc_msgSend a SEL to an IMP, then call
 * in here with trl_invocation). Dates are seconds on a monotonic clock
 * (trl_now()); N02's NSDate maps onto it.
 *
 * Thread safety: every function may be called from any thread unless noted.
 */
#ifndef TIROL_TRL_H
#define TIROL_TRL_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- objects (provided by N02; defaults are no-ops) ---------------------- */

typedef struct trl_object_hooks {
    void *(*retain)(void *obj);
    void (*release)(void *obj);
} trl_object_hooks;

/* Install before any other call. NULL hooks mean objects are not refcounted. */
void trl_set_object_hooks(const trl_object_hooks *hooks);

/* A bound message: imp(target, arg). `name` is the selector name, for matching in
 * cancelPreviousPerformRequests and for diagnostics. */
typedef void (*trl_imp)(void *target, void *arg);
typedef struct trl_invocation {
    void *target;
    trl_imp imp;
    const char *name;
    void *arg;
} trl_invocation;

/* ---- time ---------------------------------------------------------------- */

double trl_now(void);                 /* seconds, monotonic */
#define TRL_DISTANT_FUTURE 1.0e12      /* like +[NSDate distantFuture] */

/* ---- run loop modes ------------------------------------------------------ */

extern const char *const TRL_DEFAULT_MODE;   /* "kCFRunLoopDefaultMode" == NSDefaultRunLoopMode */
extern const char *const TRL_COMMON_MODES;   /* "kCFRunLoopCommonModes" == NSRunLoopCommonModes */
extern const char *const TRL_TRACKING_MODE;  /* "NSEventTrackingRunLoopMode" */
extern const char *const TRL_MODAL_MODE;     /* "NSModalPanelRunLoopMode" */

#define TRL_MAX_MODES 8          /* modes one timer or request may name */
#define TRL_MAX_MODE_NAME 63

/* ---- run loop ------------------------------------------------------------ */

typedef struct trl_runloop trl_runloop;

/* Call once from the process's main thread before anything else (libSystem
 * initialiser in the guest). Returns false if called twice. */
bool trl_init_main_thread(void);
bool trl_is_main_thread(void);

trl_runloop *trl_runloop_current(void);   /* created on demand, like CFRunLoopGetCurrent */
trl_runloop *trl_runloop_main(void);

/* CFRunLoopRunInMode result codes (same numeric values as CF). */
enum {
    TRL_RUN_FINISHED = 1,       /* mode has no sources or timers */
    TRL_RUN_STOPPED = 2,        /* trl_runloop_stop */
    TRL_RUN_TIMED_OUT = 3,
    TRL_RUN_HANDLED_SOURCE = 4, /* only with return_after_source */
};
/* Must be called on the run loop's own thread. */
int trl_runloop_run_in_mode(trl_runloop *rl, const char *mode, double seconds, bool return_after_source);
/* -[NSRunLoop runMode:beforeDate:]: false if the mode is empty (nothing run). */
bool trl_runloop_run_mode_before(trl_runloop *rl, const char *mode, double limit_date);
/* -[NSRunLoop runUntilDate:] */
void trl_runloop_run_until(trl_runloop *rl, double limit_date);
/* -[NSRunLoop run] */
void trl_runloop_run(trl_runloop *rl);
void trl_runloop_stop(trl_runloop *rl);
void trl_runloop_wakeup(trl_runloop *rl);
/* The mode the loop is running in, or NULL (NSRunLoop.currentMode). Thread of rl only. */
const char *trl_runloop_current_mode(trl_runloop *rl);
/* CFRunLoopAddCommonMode. The common set initially holds only the default mode;
 * AppKit adds tracking and modal modes on the main loop, Foundation does not. */
void trl_runloop_add_common_mode(trl_runloop *rl, const char *mode);
bool trl_runloop_mode_is_common(trl_runloop *rl, const char *mode);

/* Main-queue integration (R02). The main run loop calls `drain` once per pass,
 * only while running in a common mode, the way CF services the main dispatch
 * queue port. drain returns the number of blocks it ran. The queue calls
 * trl_runloop_wakeup(trl_runloop_main()) after enqueueing. */
void trl_set_main_queue_drain(size_t (*drain)(void));
/* dispatch_async_f(dispatch_get_main_queue(), ctx, fn), used by the main
 * operation queue. Without it, trl_opqueue_main() traps. */
void trl_set_main_queue_async(void (*async)(void (*fn)(void *), void *ctx));

/* ---- timers -------------------------------------------------------------- */

typedef struct trl_timer trl_timer;
typedef void (*trl_timer_fn)(trl_timer *t, void *ctx);

/* +[NSTimer timerWithTimeInterval:...]: not scheduled. interval <= 0 is treated
 * as 0.1 ms for repeating timers, as NSTimer does. Retained once for the caller. */
trl_timer *trl_timer_create(double fire_date, double interval, bool repeats, trl_timer_fn fn, void *ctx);
trl_timer *trl_timer_retain(trl_timer *t);
void trl_timer_release(trl_timer *t);
/* -[NSRunLoop addTimer:forMode:]. A timer belongs to one run loop; adding it to a
 * second one is refused (false). The mode may be TRL_COMMON_MODES. */
bool trl_runloop_add_timer(trl_runloop *rl, trl_timer *t, const char *mode);
/* +[NSTimer scheduledTimerWithTimeInterval:...]: current loop, default mode. */
trl_timer *trl_timer_scheduled(double interval, bool repeats, trl_timer_fn fn, void *ctx);
void trl_timer_invalidate(trl_timer *t);
bool trl_timer_is_valid(const trl_timer *t);
double trl_timer_fire_date(const trl_timer *t);
void trl_timer_set_fire_date(trl_timer *t, double date);
void trl_timer_fire(trl_timer *t);   /* -fire: runs now, does not reschedule */
void *trl_timer_user_info(const trl_timer *t);

/* ---- performSelector family ---------------------------------------------- */

/* Modes list: NULL-terminated array of mode names, or NULL for the variant's
 * default (afterDelay: default mode; onThread/onMainThread: common modes). */

/* -performSelector:withObject:afterDelay:[inModes:] on the current run loop. */
void trl_perform_after_delay(trl_invocation inv, double delay, const char *const *modes);
/* +cancelPreviousPerformRequestsWithTarget:[selector:object:]. name NULL means any
 * selector and arg; otherwise name and arg must both match. Current loop only. */
void trl_cancel_previous_perform_requests(void *target, const char *name, void *arg);

typedef struct trl_thread trl_thread;
/* -performSelector:onThread:withObject:waitUntilDone:[modes:]. If wait is true and
 * thread is the current thread, runs immediately. Returns false when the target
 * thread has finished (the request is dropped, as on Darwin). */
bool trl_perform_on_thread(trl_thread *thread, trl_invocation inv, bool wait, const char *const *modes);
bool trl_perform_on_main_thread(trl_invocation inv, bool wait, const char *const *modes);

/* ---- NSThread ------------------------------------------------------------ */

typedef void (*trl_thread_fn)(void *arg);
trl_thread *trl_thread_create(trl_thread_fn fn, void *arg);  /* not started */
bool trl_thread_start(trl_thread *t);
trl_thread *trl_thread_current(void);
trl_thread *trl_thread_main(void);
trl_thread *trl_thread_retain(trl_thread *t);
void trl_thread_release(trl_thread *t);
void trl_thread_set_name(trl_thread *t, const char *name);
const char *trl_thread_name(const trl_thread *t);   /* valid until renamed */
void trl_thread_cancel(trl_thread *t);
bool trl_thread_is_cancelled(const trl_thread *t);
bool trl_thread_is_executing(const trl_thread *t);
bool trl_thread_is_finished(const trl_thread *t);
bool trl_thread_is_main(const trl_thread *t);
trl_runloop *trl_thread_runloop(trl_thread *t);
/* Test helper (not API): block until the thread finished. */
void trl_thread_join_finished(trl_thread *t);
void trl_thread_sleep_until(double date);
void trl_thread_sleep_for(double seconds);

/* ---- locks --------------------------------------------------------------- */

typedef struct trl_lock trl_lock;                /* NSLock */
trl_lock *trl_lock_create(void);
void trl_lock_destroy(trl_lock *l);
void trl_lock_lock(trl_lock *l);
bool trl_lock_try(trl_lock *l);
bool trl_lock_before(trl_lock *l, double limit_date);
void trl_lock_unlock(trl_lock *l);

typedef struct trl_rlock trl_rlock;              /* NSRecursiveLock */
trl_rlock *trl_rlock_create(void);
void trl_rlock_destroy(trl_rlock *l);
void trl_rlock_lock(trl_rlock *l);
bool trl_rlock_try(trl_rlock *l);
bool trl_rlock_before(trl_rlock *l, double limit_date);
void trl_rlock_unlock(trl_rlock *l);

typedef struct trl_cond trl_cond;                /* NSCondition */
trl_cond *trl_cond_create(void);
void trl_cond_destroy(trl_cond *c);
void trl_cond_lock(trl_cond *c);
void trl_cond_unlock(trl_cond *c);
void trl_cond_wait(trl_cond *c);
bool trl_cond_wait_until(trl_cond *c, double limit_date);
void trl_cond_signal(trl_cond *c);
void trl_cond_broadcast(trl_cond *c);

typedef struct trl_clock trl_clock;              /* NSConditionLock */
trl_clock *trl_clock_create(long condition);
void trl_clock_destroy(trl_clock *l);
long trl_clock_condition(trl_clock *l);
void trl_clock_lock(trl_clock *l);
bool trl_clock_try(trl_clock *l);
void trl_clock_lock_when(trl_clock *l, long condition);
bool trl_clock_lock_when_before(trl_clock *l, long condition, double limit_date);
bool trl_clock_try_when(trl_clock *l, long condition);
void trl_clock_unlock(trl_clock *l);
void trl_clock_unlock_with(trl_clock *l, long condition);

/* ---- operations ---------------------------------------------------------- */

typedef struct trl_operation trl_operation;
typedef struct trl_opqueue trl_opqueue;
typedef void (*trl_op_fn)(trl_operation *op, void *ctx);

enum { /* NSOperationQueuePriority */
    TRL_OP_VERY_LOW = -8, TRL_OP_LOW = -4, TRL_OP_NORMAL = 0, TRL_OP_HIGH = 4, TRL_OP_VERY_HIGH = 8,
};

/* NSBlockOperation with one block. Retained once for the caller. */
trl_operation *trl_operation_create(trl_op_fn fn, void *ctx);
trl_operation *trl_operation_retain(trl_operation *op);
void trl_operation_release(trl_operation *op);
/* Refused (false) once the operation is executing or finished, or would form a
 * cycle (NSOperation raises/deadlocks there; we refuse). */
bool trl_operation_add_dependency(trl_operation *op, trl_operation *dep);
void trl_operation_set_priority(trl_operation *op, int priority);  /* snapped like NSOperation */
int trl_operation_priority(const trl_operation *op);
void trl_operation_set_completion(trl_operation *op, trl_op_fn fn, void *ctx);
void trl_operation_cancel(trl_operation *op);
bool trl_operation_is_cancelled(const trl_operation *op);
bool trl_operation_is_ready(const trl_operation *op);
bool trl_operation_is_executing(const trl_operation *op);
bool trl_operation_is_finished(const trl_operation *op);
void trl_operation_wait(trl_operation *op);
/* -start outside a queue: runs on the calling thread. False if not ready. */
bool trl_operation_start(trl_operation *op);

trl_opqueue *trl_opqueue_create(const char *name);
void trl_opqueue_destroy(trl_opqueue *q);    /* waits for its operations first */
trl_opqueue *trl_opqueue_main(void);         /* serial, runs via the main queue drain */
trl_opqueue *trl_opqueue_current(void);      /* queue running the current op, or NULL */
#define TRL_OP_DEFAULT_MAX_CONCURRENT (-1)
void trl_opqueue_set_max_concurrent(trl_opqueue *q, long n);
long trl_opqueue_max_concurrent(const trl_opqueue *q);
/* Refused (false) if op is already in a queue, executing or finished. */
bool trl_opqueue_add(trl_opqueue *q, trl_operation *op);
/* -addOperationWithBlock:. Returns nothing to hold: the op may already be gone. */
bool trl_opqueue_add_fn(trl_opqueue *q, trl_op_fn fn, void *ctx);
void trl_opqueue_set_suspended(trl_opqueue *q, bool suspended);
bool trl_opqueue_is_suspended(const trl_opqueue *q);
size_t trl_opqueue_count(const trl_opqueue *q);
void trl_opqueue_cancel_all(trl_opqueue *q);
void trl_opqueue_wait_all(trl_opqueue *q);

/* ---- notifications ------------------------------------------------------- */

typedef struct trl_notification {
    const char *name;
    void *object;
    void *user_info;
} trl_notification;
typedef struct trl_center trl_center;
typedef void (*trl_note_imp)(void *observer, const trl_notification *n);
typedef void (*trl_note_block)(const trl_notification *n, void *ctx);

trl_center *trl_center_default(void);
trl_center *trl_center_create(void);
void trl_center_destroy(trl_center *c);
/* -addObserver:selector:name:object:. NULL name / object match any. */
void trl_center_add_observer(trl_center *c, void *observer, trl_note_imp imp, const char *name, void *object);
/* -addObserverForName:object:queue:usingBlock:. queue NULL runs on the posting
 * thread; otherwise the post adds an operation to queue and waits for it.
 * Returns a token for trl_center_remove_observer. */
void *trl_center_add_block(trl_center *c, const char *name, void *object, trl_opqueue *queue, trl_note_block fn, void *ctx);
/* -removeObserver:[name:object:]. NULL name / object remove any. */
void trl_center_remove_observer(trl_center *c, void *observer, const char *name, void *object);
/* Synchronous delivery, in registration order. */
void trl_center_post(trl_center *c, const char *name, void *object, void *user_info);

/* ---- entry points outside this slice: each traps --------------------------- */

/* Each writes `T0 UNSUPPORTED 0 rl_<what>` on stderr and aborts. 0 stands for the
 * launch number, which only the kernel knows. */
_Noreturn void trl_unsupported(const char *what);
void trl_runloop_add_port(trl_runloop *rl, void *port, const char *mode);                 /* NSPort/NSMachPort */
void trl_runloop_add_observer(trl_runloop *rl, void *observer, const char *mode);         /* CFRunLoopObserver */
void trl_runloop_perform_block(trl_runloop *rl, const char *mode, void (*fn)(void *), void *ctx); /* CFRunLoopPerformBlock */
void trl_notification_queue_enqueue(const trl_notification *n, int posting_style);       /* NSNotificationQueue */
trl_center *trl_center_distributed(void);                                                 /* NSDistributedNotificationCenter */
void trl_thread_set_stack_size(trl_thread *t, size_t bytes);                              /* -[NSThread setStackSize:] */
void trl_operation_set_qos(trl_operation *op, int qos);                                   /* qualityOfService */

#ifdef __cplusplus
}
#endif
#endif
