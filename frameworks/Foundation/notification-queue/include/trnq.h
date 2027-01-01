/* Tirol N03-2: the C core under NSNotificationQueue.
 *
 * Plain C11 + POSIX threads. A queue holds notifications for later posting to a
 * notification centre: PostNow posts at once, PostASAP at the next run-loop
 * checkpoint of the queue's thread, PostWhenIdle when that run loop is about to
 * wait. Enqueueing can coalesce (drop queued notifications with the same name
 * and/or sender) and dequeue_matching removes queued notifications explicitly.
 *
 * The queue never touches a run loop directly. It goes through trnq_runloop_ops
 * (below), which N03's engine provides once N03-1's observers land; host tests
 * install a stub. Posting goes through a trnq_post_fn so any centre (N03's
 * trl_center_post behind a one-line adapter) can sit behind it.
 *
 * Constants use the Foundation numeric values (NSPostingStyle,
 * NSNotificationCoalescing). Names compare by string, senders by identity.
 */
#ifndef TIROL_TRNQ_H
#define TIROL_TRNQ_H

#include <stdbool.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/* NSPostingStyle */
enum { TRNQ_POST_WHEN_IDLE = 1, TRNQ_POST_ASAP = 2, TRNQ_POST_NOW = 3 };
/* NSNotificationCoalescing (a mask) */
enum { TRNQ_NO_COALESCING = 0, TRNQ_COALESCE_ON_NAME = 1, TRNQ_COALESCE_ON_SENDER = 2 };

/* CFRunLoopActivity bits the queue reacts to (same values as CF). */
enum {
    TRNQ_ACT_ENTRY = 1u << 0,
    TRNQ_ACT_BEFORE_TIMERS = 1u << 1,
    TRNQ_ACT_BEFORE_SOURCES = 1u << 2,
    TRNQ_ACT_BEFORE_WAITING = 1u << 5,
    TRNQ_ACT_AFTER_WAITING = 1u << 6,
    TRNQ_ACT_EXIT = 1u << 7,
};
/* ASAP notifications post at any of these; idle ones only at BEFORE_WAITING,
 * and always after the ASAP ones of the same checkpoint. */
#define TRNQ_ASAP_ACTIVITIES (TRNQ_ACT_BEFORE_TIMERS | TRNQ_ACT_BEFORE_SOURCES | TRNQ_ACT_BEFORE_WAITING | TRNQ_ACT_AFTER_WAITING | TRNQ_ACT_EXIT)

/* Fixed limits. Exceeding one is reported (false), never truncated. */
#define TRNQ_MAX_PENDING 4096    /* queued notifications per queue */
#define TRNQ_MAX_MODES 8         /* modes one notification may name */
#define TRNQ_MAX_MODE_NAME 63
#define TRNQ_MAX_NAME 1023       /* bytes of a notification name */

#define TRNQ_DEFAULT_MODE "kCFRunLoopDefaultMode"
#define TRNQ_COMMON_MODES "kCFRunLoopCommonModes"

/* ---- what the queue needs from the run loop (N03 + N03-1) ---------------- */

typedef void (*trnq_observer_fn)(void *runloop, unsigned activity, void *ctx);
typedef struct trnq_runloop_ops {
    /* The calling thread's run loop, created on demand (CFRunLoopGetCurrent). */
    void *(*current)(void);
    /* The mode rl is running in, or NULL when it is not running. */
    const char *(*current_mode)(void *rl);
    /* Whether mode is in rl's common-mode set. May be NULL: no common modes
     * besides the default mode. */
    bool (*mode_is_common)(void *rl, const char *mode);
    /* Call fn(rl, activity, ctx) for every activity in the mask, in every mode
     * rl runs in, until remove_observer(rl, ctx). False if it cannot. Must
     * not call fn before returning. */
    bool (*add_observer)(void *rl, unsigned activities, trnq_observer_fn fn, void *ctx);
    void (*remove_observer)(void *rl, void *ctx);
    /* CFRunLoopWakeUp. May be NULL. */
    void (*wakeup)(void *rl);
} trnq_runloop_ops;

/* Install once, before any queue is created. */
void trnq_set_runloop_ops(const trnq_runloop_ops *ops);

/* ---- objects and centres ------------------------------------------------- */

/* N02 retain/release for sender and user info; NULL hooks: not refcounted. */
typedef struct trnq_object_hooks {
    void *(*retain)(void *obj);
    void (*release)(void *obj);
} trnq_object_hooks;
void trnq_set_object_hooks(const trnq_object_hooks *hooks);

/* -[NSNotificationCenter postNotificationName:object:userInfo:] on `center`. */
typedef void (*trnq_post_fn)(void *center, const char *name, void *object, void *user_info);

/* The centre +defaultQueue posts to (NSNotificationCenter.defaultCenter). */
void trnq_set_default_center(void *center, trnq_post_fn post);

/* ---- queues -------------------------------------------------------------- */

typedef struct trnq_queue trnq_queue;

/* -initWithNotificationCenter:. The queue belongs to the calling thread's run
 * loop: ASAP and idle notifications post there and only there. */
trnq_queue *trnq_queue_create(void *center, trnq_post_fn post);
/* Drops (and releases) anything still queued. Call on the queue's thread. */
void trnq_queue_destroy(trnq_queue *q);
/* +[NSNotificationQueue defaultQueue]: one per thread, posting to the default
 * centre, created on demand and destroyed (pending entries dropped) when the
 * thread exits. NULL if no default centre was set. */
trnq_queue *trnq_queue_default(void);

/* -enqueueNotification:postingStyle:coalesceMask:forModes:.
 * modes: NULL-terminated list, or NULL for the default mode alone; an entry may
 * be TRNQ_COMMON_MODES, which matches whatever modes are common at post time.
 * Coalescing first removes queued notifications (ASAP and idle alike) that
 * match on the masked fields, then queues the new one at the tail.
 * PostNow then posts at once if the queue's run loop is not running or runs in
 * one of `modes`; otherwise the notification is dropped (the behaviour of both
 * open implementations; see README unknowns).
 * Returns false (nothing changed) for a NULL name, a bad style, too many or too
 * long modes or names, a full queue, or a run-loop observer that could not be
 * installed. */
bool trnq_enqueue(trnq_queue *q, const char *name, void *object, void *user_info,
                  int posting_style, unsigned coalesce_mask, const char *const *modes);
/* -enqueueNotification:postingStyle: (coalesce on name and sender, default mode). */
bool trnq_enqueue_style(trnq_queue *q, const char *name, void *object, void *user_info, int posting_style);

/* -dequeueNotificationsMatching:coalesceMask:. Removes the queued notifications
 * that match (name, object) on every field in mask; mask 0 removes nothing.
 * Returns the number removed. */
size_t trnq_dequeue_matching(trnq_queue *q, const char *name, void *object, unsigned coalesce_mask);

/* Queued notification counts (ASAP, idle), for tests and diagnostics. */
size_t trnq_queue_pending(trnq_queue *q, int posting_style);

/* The run-loop observer body: what N03-1's observer calls. Exposed so an engine
 * that drives queues itself can call it directly; `activity` is one bit. */
void trnq_queue_checkpoint(trnq_queue *q, unsigned activity);

#ifdef __cplusplus
}
#endif
#endif
