/* Test stand-in for the N03 run loop: one thread, a list of sources, each
 * polled in turn until a stop predicate holds. Original Tirol test code. */
#ifndef N07_RUNLOOP_H
#define N07_RUNLOOP_H

typedef int (*rl_source_fn)(void *ctx, int timeout_ms); /* >0: still busy */

void rl_add_source(rl_source_fn fn, void *ctx);
void rl_remove_all(void);
/* Runs until every source reports idle or `seconds` pass. 0 idle, -1 timeout. */
int rl_run(double seconds);

#endif
