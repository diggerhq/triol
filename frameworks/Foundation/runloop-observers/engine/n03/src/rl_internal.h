/* Internal state shared by the N03 sources. Not installed. */
#ifndef TIROL_RL_INTERNAL_H
#define TIROL_RL_INTERNAL_H

#include "trl.h"

#include <pthread.h>
#include <stdatomic.h>

/* A set of mode names. `common` stands for TRL_COMMON_MODES: the item is in
 * whatever modes are in its run loop's common set, now or later. */
typedef struct rl_modeset {
    int n;
    bool common;
    char names[TRL_MAX_MODES][TRL_MAX_MODE_NAME + 1];
} rl_modeset;

/* Returns false if the set is full or a name is too long. */
bool rl_modeset_add(rl_modeset *s, const char *mode);
bool rl_modeset_has(const rl_modeset *s, const char *mode);
/* Build from a NULL-terminated list, or `dflt` when list is NULL. */
bool rl_modeset_from(rl_modeset *s, const char *const *list, const char *dflt);

/* Object hooks (N02). */
void *rl_retain(void *obj);
void rl_release(void *obj);

/* Lazily created run loop of a thread. Never NULL. */
trl_runloop *rl_runloop_of(trl_thread *t);
void rl_runloop_free(trl_runloop *rl);
/* Called on thread exit: drops queued perform requests and wakes waiters. */
void rl_runloop_thread_exit(trl_runloop *rl);
/* Queue a perform request (perform_on_thread). `wait` blocks until done or dropped. */
void rl_runloop_enqueue_perform(trl_runloop *rl, trl_invocation inv, const rl_modeset *modes, bool wait);

/* Absolute timespec for pthread_cond_timedwait on CLOCK_MONOTONIC. */
struct timespec;
void rl_abstime(double date, struct timespec *ts);
void rl_cond_init_monotonic(pthread_cond_t *cv);

/* Set by trl_set_main_queue_async. */
extern void (*rl_main_async)(void (*fn)(void *), void *ctx);

#endif
