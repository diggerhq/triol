/* Tirol N03-1: run loop observers and perform blocks.
 *
 * The CFRunLoopObserver and CFRunLoopPerformBlock pieces AppKit's display and
 * layout cycle need, over N03's run loop (trl.h). No mach ports: port and mach
 * sources stay with R02. Plain C11 + POSIX threads; the block entry points need
 * clang -fblocks and a blocks runtime (libBlocksRuntime until L09 lands).
 *
 * Thread safety: every function may be called from any thread. Callouts run on
 * the run loop's thread with no lock held, so they may add, remove, invalidate,
 * queue blocks or run the loop again (nested runs).
 */
#ifndef TIROL_TRLO_H
#define TIROL_TRLO_H

#include "trl.h"

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* CFRunLoopActivity, same bit values as CF. */
typedef uint32_t trlo_activity;
enum {
    TRLO_ENTRY = 1u << 0,
    TRLO_BEFORE_TIMERS = 1u << 1,
    TRLO_BEFORE_SOURCES = 1u << 2,
    TRLO_BEFORE_WAITING = 1u << 5,
    TRLO_AFTER_WAITING = 1u << 6,
    TRLO_EXIT = 1u << 7,
    TRLO_ALL_ACTIVITIES = 0x0FFFFFFFu,
};

/* Stable name for one activity bit ("entry", "beforeTimers", ...), "?" otherwise. */
const char *trlo_activity_name(trlo_activity a);

/* ---- observers (CFRunLoopObserver) ------------------------------------------ */

typedef struct trlo_observer trlo_observer;
typedef void (*trlo_observer_fn)(trlo_observer *o, trlo_activity activity, void *ctx);

/* CFRunLoopObserverCreate. Lower `order` fires first; equal orders fire in the
 * order they were added. A non-repeating observer is invalidated after its first
 * callout. Retained once for the caller. */
trlo_observer *trlo_observer_create(trlo_activity activities, bool repeats, long order, trlo_observer_fn fn, void *ctx);
#ifdef __BLOCKS__
/* CFRunLoopObserverCreateWithHandler. The block is copied. */
trlo_observer *trlo_observer_create_with_handler(trlo_activity activities, bool repeats, long order,
                                                 void (^handler)(trlo_observer *o, trlo_activity activity));
#endif
trlo_observer *trlo_observer_retain(trlo_observer *o);
void trlo_observer_release(trlo_observer *o);

/* CFRunLoopObserverInvalidate: removed from its loop and every mode, never called
 * again, also later in a callout sequence already in progress. */
void trlo_observer_invalidate(trlo_observer *o);
bool trlo_observer_is_valid(const trlo_observer *o);
trlo_activity trlo_observer_activities(const trlo_observer *o);
bool trlo_observer_repeats(const trlo_observer *o);
long trlo_observer_order(const trlo_observer *o);
void *trlo_observer_context(const trlo_observer *o);

/* CFRunLoopAddObserver. `mode` may be TRL_COMMON_MODES. An observer belongs to one
 * run loop: adding it to a second loop, adding an invalid one, or adding it twice
 * to the same mode is refused (false); CF ignores these silently. */
bool trlo_add_observer(trl_runloop *rl, trlo_observer *o, const char *mode);
/* CFRunLoopRemoveObserver. Removing the last mode does not invalidate it. */
void trlo_remove_observer(trl_runloop *rl, trlo_observer *o, const char *mode);
/* CFRunLoopContainsObserver. A common-mode observer is contained in every mode
 * currently in the loop's common set. */
bool trlo_contains_observer(trl_runloop *rl, trlo_observer *o, const char *mode);

/* ---- perform blocks (CFRunLoopPerformBlock) --------------------------------- */

/* `modes` is a NULL-terminated list; an entry TRL_COMMON_MODES means the loop's
 * common set, now or later. NULL means { TRL_DEFAULT_MODE }. The item runs once,
 * on rl's thread, the next time rl runs in one of the modes, in FIFO order among
 * items for that mode. As on CF, queuing does not wake the loop: call
 * trl_runloop_wakeup(rl) when it may be asleep. False if a mode name is too long
 * or there are more than TRL_MAX_MODES. */
bool trlo_perform_fn(trl_runloop *rl, const char *const *modes, void (*fn)(void *ctx), void *ctx);
#ifdef __BLOCKS__
bool trlo_perform_block(trl_runloop *rl, const char *const *modes, void (^block)(void));
#endif

#ifdef __cplusplus
}
#endif
#endif
