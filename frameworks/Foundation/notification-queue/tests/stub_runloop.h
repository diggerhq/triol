/* STUB (test configuration only): a deterministic per-thread run loop that
 * stands in for N03's engine plus N03-1's observers until they land. A pass
 * walks entry, beforeTimers, [timer callout], beforeSources, [source callout],
 * beforeWaiting, afterWaiting, exit and calls registered observers at each. */
#ifndef STUB_RUNLOOP_H
#define STUB_RUNLOOP_H
#include "trnq.h"

typedef void (*stub_callout)(void *ctx);
const trnq_runloop_ops *stub_rl_ops(void);
void stub_rl_add_common(const char *mode);
/* Runs one pass of the calling thread's loop in mode (nesting allowed). */
void stub_rl_pass(const char *mode, stub_callout timer, stub_callout source, void *ctx);
/* Name of the activity being observed right now, or "now" outside observers. */
const char *stub_rl_activity(void);
unsigned stub_rl_wakeups(void);
size_t stub_rl_observers(void);
#endif
