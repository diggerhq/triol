/* Tirol N03-1: what the run loop engine (N03) calls.
 *
 * Call notify and do_blocks with no engine lock held: they call out to user code
 * that may re-enter the engine. mode_has_blocks never calls out and may be called
 * under the engine's loop lock (this module's lock nests inside it). `mode_is_common` is whether `mode` is in rl's
 * common set at the time of the call (the engine knows it without this module
 * taking the engine's lock).
 *
 * Where a run calls them (engine/hooks.patch wires this into N03's loop):
 *
 *   run_in_mode(mode):
 *     if mode is empty (engine sources, timers, trlo_engine_mode_has_blocks) -> Finished
 *     notify(ENTRY)
 *     loop:
 *       notify(BEFORE_TIMERS); notify(BEFORE_SOURCES)
 *       do_blocks
 *       sources (perform requests); if one ran: do_blocks
 *       if no source ran and the run is not a poll:
 *         notify(BEFORE_WAITING); sleep until timer, limit, wakeup or stop; notify(AFTER_WAITING)
 *       main queue, due timers
 *       do_blocks
 *       exit checks (handled source, timed out, stopped, empty)
 *     notify(EXIT)
 */
#ifndef TIROL_TRLO_ENGINE_H
#define TIROL_TRLO_ENGINE_H

#include "trlo.h"

#ifdef __cplusplus
extern "C" {
#endif

/* Fire the observers of rl in `mode` that watch `activity` (one bit), by order. */
void trlo_engine_notify(trl_runloop *rl, const char *mode, bool mode_is_common, trlo_activity activity);

/* Run the queued items for `mode` that were queued before this call, FIFO. Items
 * for other modes keep their place. Returns whether any ran. */
bool trlo_engine_do_blocks(trl_runloop *rl, const char *mode, bool mode_is_common);

/* Whether an item is queued for `mode`: a queued item keeps a mode from being
 * empty, as on CF. Observers do not. */
bool trlo_engine_mode_has_blocks(trl_runloop *rl, const char *mode, bool mode_is_common);

/* The engine frees rl: its observers are invalidated, as CF does when a loop is
 * deallocated, and queued items are dropped without running. */
void trlo_engine_runloop_freed(trl_runloop *rl);

#ifdef __cplusplus
}
#endif
#endif
