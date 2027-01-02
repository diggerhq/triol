/* N03 mixed trace: timers in two modes, performSelector variants, operations
 * with a cross-queue dependency, the main queue and notifications, on the main
 * run loop. tests/mac/rl_trace.m is the same program for a reference Mac.
 *
 * Output: one line per event,
 *   EV <name> run=<mode the main loop is running, or -> allowed=<modes or any>
 * `allowed` lists the modes the event was scheduled in (common = the common set).
 * tests/grade.py compares the event order with tests/expected/rl_trace.txt and
 * checks every main-thread event against its allowed modes.
 *
 * Time unit U = 10 ms * N03_SCALE. Schedule (t in U, from setup end):
 *   A default 5 | B tracking 10 | C common repeating 6, invalidated on its 3rd
 *   fire | D default 15 | delayed perform default 27 | cancelled perform 28
 *   phase 1: default until 8; phase 2: tracking until 20; phase 3: default until 32
 */
#define _GNU_SOURCE
#include "trl.h"
#include "stub_core.h"
#include "stub_dispatch.h"

#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static double U = 0.01;
static pthread_mutex_t out_mu = PTHREAD_MUTEX_INITIALIZER;
static trl_opqueue *g_q;
static trl_center *g_center;
static sc_obj g_target = {1, 0, "target"};     /* N02 stand-in receiver */
static sc_obj g_other = {1, 0, "other"};

static const char *short_mode(const char *m) {
    if (!m) return "-";
    if (strcmp(m, TRL_DEFAULT_MODE) == 0) return "default";
    if (strcmp(m, TRL_TRACKING_MODE) == 0) return "tracking";
    return m;
}

static void ev(const char *name, const char *allowed) {
    const char *run = "-";
    if (trl_is_main_thread()) run = short_mode(trl_runloop_current_mode(trl_runloop_main()));
    pthread_mutex_lock(&out_mu);
    printf("EV %s run=%s allowed=%s\n", name, run, allowed);
    fflush(stdout);
    pthread_mutex_unlock(&out_mu);
}

/* ---- worker thread with its own loop -------------------------------------- */

static atomic_bool worker_quit;
static void noop_timer(trl_timer *t, void *c) { (void)t; (void)c; }
static void worker_main(void *arg) {
    (void)arg;
    trl_runloop *rl = trl_runloop_current();
    trl_timer *keep = trl_timer_create(TRL_DISTANT_FUTURE, 0, false, noop_timer, NULL);
    trl_runloop_add_timer(rl, keep, TRL_DEFAULT_MODE);
    while (!atomic_load(&worker_quit)) trl_runloop_run_mode_before(rl, TRL_DEFAULT_MODE, TRL_DISTANT_FUTURE);
    trl_timer_invalidate(keep);
    trl_timer_release(keep);
}
static void ping(void *t, void *a) { (void)t; (void)a; ev("ping", "any"); }
static void quit(void *t, void *a) { (void)t; (void)a; atomic_store(&worker_quit, true); }

/* ---- main-thread events --------------------------------------------------- */

static void timer_a(trl_timer *t, void *c) { (void)t; (void)c; ev("timerA", "default"); }

static void mainop2(trl_operation *op, void *c) { (void)op; (void)c; ev("mainop2", "common"); }
static void timer_b(trl_timer *t, void *c) {
    (void)t; (void)c;
    ev("timerB", "tracking");
    trl_opqueue_add_fn(trl_opqueue_main(), mainop2, NULL);
}

static int c_fires;
static void timer_c(trl_timer *t, void *c) {
    (void)c;
    char name[16];
    snprintf(name, sizeof name, "timerC%d", ++c_fires);
    ev(name, "common");
    if (c_fires == 3) trl_timer_invalidate(t);
}

static void timer_d(trl_timer *t, void *c) {
    (void)t; (void)c;
    ev("timerD", "default");
    trl_center_post(g_center, "Tick", NULL, NULL);
}

static void note_main(void *observer, const trl_notification *n) { (void)observer; (void)n; ev("note-main", "any"); }
static void note_queue(const trl_notification *n, void *c) {
    (void)n; (void)c;
    ev(trl_opqueue_current() == g_q ? "note-queue" : "note-queue-WRONG-QUEUE", "any");
}

static void delayed(void *t, void *a) { (void)t; (void)a; ev("delayed", "default"); }
static void cancelled(void *t, void *a) { (void)t; (void)a; ev("cancelled-SHOULD-NOT-RUN", "default"); }
static void perf_tracking(void *t, void *a) { (void)t; (void)a; ev("perf-tracking", "tracking"); }

static const char *const TRACKING_ONLY[] = {"NSEventTrackingRunLoopMode", NULL};

static void mainop(trl_operation *op, void *c) { (void)op; (void)c; ev("mainop", "common"); }
static void op1(trl_operation *op, void *c) {
    (void)op; (void)c;
    ev("op1", "any");
    trl_perform_on_main_thread((trl_invocation){NULL, perf_tracking, "perfTracking", NULL}, false, TRACKING_ONLY);
}
static void op2(trl_operation *op, void *c) {
    (void)op; (void)c;
    ev("op2", "any");
    trl_opqueue_add_fn(trl_opqueue_main(), mainop, NULL);
}

static void run_mode_until(const char *mode, double limit) {
    trl_runloop *rl = trl_runloop_main();
    while (trl_now() < limit) {
        if (!trl_runloop_run_mode_before(rl, mode, limit)) {
            ev("mode-empty", "any");
            return;
        }
    }
}

int main(void) {
    const char *s = getenv("N03_SCALE");
    if (s && atof(s) > 0) U = 0.01 * atof(s);
    trl_init_main_thread();
    sc_install();
    sd_install();
    g_center = trl_center_default();
    g_q = trl_opqueue_create("trace");
    trl_runloop *rl = trl_runloop_main();

    /* setup: synchronous perform on a worker */
    trl_thread *w = trl_thread_create(worker_main, NULL);
    trl_thread_start(w);
    trl_perform_on_thread(w, (trl_invocation){NULL, ping, "ping", NULL}, true, NULL);
    ev("ping-done", "any");
    trl_perform_on_thread(w, (trl_invocation){NULL, quit, "quit", NULL}, false, NULL);

    trl_center_add_observer(g_center, &g_target, note_main, "Tick", NULL);
    trl_center_add_block(g_center, "Tick", NULL, g_q, note_queue, NULL);

    double t0 = trl_now();
    trl_timer *ta = trl_timer_create(t0 + 5 * U, 0, false, timer_a, NULL);
    trl_timer *tb = trl_timer_create(t0 + 10 * U, 0, false, timer_b, NULL);
    trl_timer *tc = trl_timer_create(t0 + 6 * U, 6 * U, true, timer_c, NULL);
    trl_timer *td = trl_timer_create(t0 + 15 * U, 0, false, timer_d, NULL);
    /* keeps the tracking mode non-empty for all of phase 2, as a real app's
     * event source would */
    trl_timer *keep = trl_timer_create(TRL_DISTANT_FUTURE, 0, false, noop_timer, NULL);
    trl_runloop_add_timer(rl, ta, TRL_DEFAULT_MODE);
    trl_runloop_add_timer(rl, tb, TRL_TRACKING_MODE);
    trl_runloop_add_timer(rl, tc, TRL_COMMON_MODES);
    trl_runloop_add_timer(rl, td, TRL_DEFAULT_MODE);
    trl_runloop_add_timer(rl, keep, TRL_TRACKING_MODE);
    trl_perform_after_delay((trl_invocation){&g_target, delayed, "delayed", NULL}, 27 * U - (trl_now() - t0), NULL);
    trl_perform_after_delay((trl_invocation){&g_other, cancelled, "cancelled", NULL}, 28 * U - (trl_now() - t0), NULL);
    trl_cancel_previous_perform_requests(&g_other, "cancelled", NULL);

    ev("phase-default", "any");
    trl_operation *o1 = trl_operation_create(op1, NULL);
    trl_operation *o2 = trl_operation_create(op2, NULL);
    trl_operation_add_dependency(o2, o1);
    trl_opqueue_add(g_q, o2);
    trl_opqueue_add(g_q, o1);
    run_mode_until(TRL_DEFAULT_MODE, t0 + 8 * U);
    ev("phase-tracking", "any");
    run_mode_until(TRL_TRACKING_MODE, t0 + 20 * U);
    ev("phase-default", "any");
    run_mode_until(TRL_DEFAULT_MODE, t0 + 32 * U);
    ev("end", "any");

    trl_thread_join_finished(w);
    trl_thread_release(w);
    trl_timer_invalidate(keep);
    trl_timer_invalidate(td);
    trl_timer_invalidate(tc);
    trl_timer_release(ta); trl_timer_release(tb); trl_timer_release(tc);
    trl_timer_release(td); trl_timer_release(keep);
    trl_operation_release(o1);
    trl_operation_release(o2);
    trl_opqueue_destroy(g_q);
    return 0;
}
