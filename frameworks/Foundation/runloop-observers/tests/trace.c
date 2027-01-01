/* N03-1 frozen trace: observers in two modes (and the common set), a timer, a
 * perform block queued from another thread, and a nested tracking-mode run, on
 * the main run loop of N03's engine with engine/hooks.patch.
 *
 * Output, one line per event:
 *   EV <who> <what> [late=0|1] run=<mode the main loop runs, or -> allowed=<modes>
 * `allowed` is where the observer or block was added (common = the common set,
 * here {default, tracking}). tests/grade.py compares the lines with
 * tests/expected/trace.txt and checks each line's run mode against allowed.
 *
 * `late` on beforeWaiting lines says whether the event that ends the coming
 * sleep has already happened: the timer T1's fire date in the default-mode run,
 * the helper thread's wakeup in the tracking run. It must be 0: beforeWaiting
 * comes before the sleep. Unit U = N03_1_SCALE (default 1) seconds / 5.
 *
 * Program (see tests/expected/trace.txt for the hand-derived order):
 *   observers  A default, all activities, order 0; on its 2nd beforeSources it
 *              invalidates E
 *              C common, beforeWaiting, order -10 (block handler)
 *              D default, beforeWaiting, order 5, non-repeating
 *              E default, beforeSources, order 1
 *              B tracking, entry|beforeWaiting|afterWaiting|exit, order 0
 *   blocks     K0 default and K4 tracking, queued before the run
 *   timer T1   default, fires at 1 U: queues K1 (tracking), starts helper H,
 *              runs the loop in tracking mode (nested)
 *   timer T2   tracking, far future: keeps tracking mode non-empty
 *   helper H   waits for B's beforeWaiting, queues K2 (default) and K3
 *              (tracking), then wakes the loop
 *   K3 stops the nested run; K2 runs after it, in default mode, and stops the
 *   outer run. A wakeup posted before the run makes the first sleep return at once.
 * stderr: `wake_latency_us <n>`, from H's wakeup to K3 running; a latency over
 * the bound (N03_1_WAKE_BOUND_MS, default 50) is also a trace line.
 */
#define _GNU_SOURCE
#include "trlo.h"

#include <Block.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static double U = 0.2;
static double g_wake_bound = 0.050;
static trl_runloop *g_rl;
static double g_t1_date;
static atomic_bool g_h_woke;
static double g_h_wake_at;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cv = PTHREAD_COND_INITIALIZER;
static bool g_bw_seen;
static trlo_observer *g_e;
static int g_a_before_sources;

static const char *short_mode(const char *m) {
    if (!m) return "-";
    if (strcmp(m, TRL_DEFAULT_MODE) == 0) return "default";
    if (strcmp(m, TRL_TRACKING_MODE) == 0) return "tracking";
    return m;
}

static const char *run_mode(void) {
    return trl_is_main_thread() ? short_mode(trl_runloop_current_mode(g_rl)) : "-";
}

static void ev(const char *who, const char *what, const char *allowed) {
    printf("EV %s%s%s run=%s allowed=%s\n", who, what[0] ? " " : "", what, run_mode(), allowed);
    fflush(stdout);
}

/* Has the event that ends the coming sleep already happened? */
static int late(void) {
    const char *m = run_mode();
    if (strcmp(m, "tracking") == 0) return atomic_load(&g_h_woke);
    return trl_now() >= g_t1_date;
}

static void ev_obs(const char *who, trlo_activity a, const char *allowed) {
    char what[64];
    if (a == TRLO_BEFORE_WAITING) snprintf(what, sizeof what, "%s late=%d", trlo_activity_name(a), late());
    else snprintf(what, sizeof what, "%s", trlo_activity_name(a));
    ev(who, what, allowed);
}

/* ---- observers ------------------------------------------------------------- */

static void obs_a(trlo_observer *o, trlo_activity a, void *ctx) {
    (void)o; (void)ctx;
    ev_obs("A", a, "default");
    if (a == TRLO_BEFORE_SOURCES && ++g_a_before_sources == 2) {
        trlo_observer_invalidate(g_e);
        ev("A", "invalidates E", "default");
    }
}
static void obs_d(trlo_observer *o, trlo_activity a, void *ctx) { (void)o; (void)ctx; ev_obs("D", a, "default"); }
static void obs_e(trlo_observer *o, trlo_activity a, void *ctx) { (void)o; (void)ctx; ev_obs("E", a, "default"); }
static void obs_b(trlo_observer *o, trlo_activity a, void *ctx) {
    (void)o; (void)ctx;
    ev_obs("B", a, "tracking");
    if (a == TRLO_BEFORE_WAITING) {
        pthread_mutex_lock(&g_mu);
        g_bw_seen = true;
        pthread_cond_broadcast(&g_cv);
        pthread_mutex_unlock(&g_mu);
    }
}

/* ---- helper thread ----------------------------------------------------------- */

static const char *const DEFAULT_ONLY[] = {"kCFRunLoopDefaultMode", NULL};
static const char *const TRACKING_ONLY[] = {"NSEventTrackingRunLoopMode", NULL};

static void *helper(void *arg) {
    (void)arg;
    /* Wait for B's beforeWaiting; a build that notifies after the wait never
     * signals before the sleep, so give up after 10 U and go on. */
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    double dl = (double)ts.tv_sec + ts.tv_nsec / 1e9 + 10 * U;
    ts.tv_sec = (time_t)dl;
    ts.tv_nsec = (long)((dl - (double)ts.tv_sec) * 1e9);
    pthread_mutex_lock(&g_mu);
    while (!g_bw_seen)
        if (pthread_cond_timedwait(&g_cv, &g_mu, &ts) != 0) break;
    pthread_mutex_unlock(&g_mu);

    trlo_perform_block(g_rl, DEFAULT_ONLY, ^{
        ev("K2", "", "default");
        trl_runloop_stop(g_rl);
    });
    trlo_perform_block(g_rl, TRACKING_ONLY, ^{
        double lat = trl_now() - g_h_wake_at;
        fprintf(stderr, "wake_latency_us %.0f\n", lat * 1e6);
        if (lat > g_wake_bound) ev("K3", "wake latency over bound", "tracking");
        ev("K3", "", "tracking");
        trl_runloop_stop(g_rl);
    });
    g_h_wake_at = trl_now();
    atomic_store(&g_h_woke, true);
    trl_runloop_wakeup(g_rl);
    return NULL;
}

/* ---- timers ------------------------------------------------------------------ */

static void timer_t1(trl_timer *t, void *ctx) {
    (void)t; (void)ctx;
    ev("T1", "", "default");
    trlo_perform_block(g_rl, TRACKING_ONLY, ^{ ev("K1", "", "tracking"); });
    pthread_t h;
    if (pthread_create(&h, NULL, helper, NULL) != 0) abort();
    int r = trl_runloop_run_in_mode(g_rl, TRL_TRACKING_MODE, 100 * U, false);
    pthread_join(h, NULL);
    char what[32];
    snprintf(what, sizeof what, "nested=%d", r);
    ev("T1", what, "default");
}
static void timer_noop(trl_timer *t, void *ctx) { (void)t; (void)ctx; }

int main(void) {
    const char *s = getenv("N03_1_SCALE");
    if (s && atof(s) > 0) U *= atof(s);
    const char *b = getenv("N03_1_WAKE_BOUND_MS");
    if (b && atof(b) > 0) g_wake_bound = atof(b) / 1000.0;
    if (!trl_init_main_thread()) return 2;
    g_rl = trl_runloop_main();
    trl_runloop_add_common_mode(g_rl, TRL_TRACKING_MODE);

    trlo_observer *a = trlo_observer_create(TRLO_ALL_ACTIVITIES, true, 0, obs_a, NULL);
    trlo_observer *c = trlo_observer_create_with_handler(TRLO_BEFORE_WAITING, true, -10, ^(trlo_observer *o, trlo_activity act) {
        (void)o;
        ev_obs("C", act, "common");
    });
    trlo_observer *d = trlo_observer_create(TRLO_BEFORE_WAITING, false, 5, obs_d, NULL);
    g_e = trlo_observer_create(TRLO_BEFORE_SOURCES, true, 1, obs_e, NULL);
    trlo_observer *bo = trlo_observer_create(TRLO_ENTRY | TRLO_BEFORE_WAITING | TRLO_AFTER_WAITING | TRLO_EXIT, true, 0, obs_b, NULL);
    /* added out of order on purpose: firing order comes from `order` */
    if (!trlo_add_observer(g_rl, d, TRL_DEFAULT_MODE) || !trlo_add_observer(g_rl, g_e, TRL_DEFAULT_MODE) ||
        !trlo_add_observer(g_rl, a, TRL_DEFAULT_MODE) || !trlo_add_observer(g_rl, c, TRL_COMMON_MODES) ||
        !trlo_add_observer(g_rl, bo, TRL_TRACKING_MODE))
        return 3;

    trlo_perform_block(g_rl, NULL, ^{ ev("K0", "", "default"); });
    trlo_perform_block(g_rl, TRACKING_ONLY, ^{ ev("K4", "", "tracking"); });
    trl_timer *t2 = trl_timer_create(TRL_DISTANT_FUTURE, 0, false, timer_noop, NULL);
    trl_runloop_add_timer(g_rl, t2, TRL_TRACKING_MODE);
    g_t1_date = trl_now() + U;
    trl_timer *t1 = trl_timer_create(g_t1_date, 0, false, timer_t1, NULL);
    trl_runloop_add_timer(g_rl, t1, TRL_DEFAULT_MODE);
    trl_runloop_wakeup(g_rl);

    int r = trl_runloop_run_in_mode(g_rl, TRL_DEFAULT_MODE, 100 * U, false);
    char what[32];
    snprintf(what, sizeof what, "result=%d", r);
    ev("outer", what, "any");

    trl_timer_invalidate(t2);
    trl_timer_release(t2);
    trl_timer_release(t1);
    trlo_observer *all[] = {a, c, d, g_e, bo};
    for (size_t i = 0; i < sizeof all / sizeof *all; i++) {
        trlo_observer_invalidate(all[i]);
        trlo_observer_release(all[i]);
    }
    return 0;
}
