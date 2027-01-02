/* N03-1 unit checks: observers and perform blocks over N03's patched engine. */
#define _GNU_SOURCE
#include "trlo_engine.h"

#include <Block.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int g_pass, g_fail;
#define CHECK(cond) do { if (cond) g_pass++; else { g_fail++; fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); } } while (0)

static const char *const TRACKING_ONLY[] = {"NSEventTrackingRunLoopMode", NULL};
static const char *const COMMON_ONLY[] = {"kCFRunLoopCommonModes", NULL};

/* A recorder: appends short tokens to a log. */
static char g_log[4096];
static void logf_(const char *s) {
    strncat(g_log, s, sizeof g_log - strlen(g_log) - 1);
    strncat(g_log, " ", sizeof g_log - strlen(g_log) - 1);
}
static void log_reset(void) { g_log[0] = 0; }

static void rec_obs(trlo_observer *o, trlo_activity a, void *ctx) {
    (void)o;
    char b[64];
    snprintf(b, sizeof b, "%s:%s", (const char *)ctx, trlo_activity_name(a));
    logf_(b);
}
static void rec_fn(void *ctx) { logf_((const char *)ctx); }
static void noop_timer(trl_timer *t, void *c) { (void)t; (void)c; }
static void noop_thread(void *a) { (void)a; }

/* A loop that stays non-empty: a far timer in default and tracking. */
static trl_timer *keep_alive(trl_runloop *rl) {
    trl_timer *t = trl_timer_create(TRL_DISTANT_FUTURE, 0, false, noop_timer, NULL);
    trl_runloop_add_timer(rl, t, TRL_COMMON_MODES);
    return t;
}

static void test_constants(void) {
    CHECK(TRLO_ENTRY == 1 && TRLO_BEFORE_TIMERS == 2 && TRLO_BEFORE_SOURCES == 4);
    CHECK(TRLO_BEFORE_WAITING == 32 && TRLO_AFTER_WAITING == 64 && TRLO_EXIT == 128);
    CHECK(TRLO_ALL_ACTIVITIES == 0x0FFFFFFFu);
    CHECK(strcmp(trlo_activity_name(TRLO_BEFORE_WAITING), "beforeWaiting") == 0);
    CHECK(strcmp(trlo_activity_name(3), "?") == 0);
}

static void test_membership(trl_runloop *rl) {
    trlo_observer *o = trlo_observer_create(TRLO_ENTRY, true, 7, rec_obs, "m");
    CHECK(trlo_observer_is_valid(o) && trlo_observer_repeats(o) && trlo_observer_order(o) == 7);
    CHECK(trlo_observer_activities(o) == TRLO_ENTRY && strcmp(trlo_observer_context(o), "m") == 0);
    CHECK(trlo_add_observer(rl, o, TRL_DEFAULT_MODE));
    CHECK(!trlo_add_observer(rl, o, TRL_DEFAULT_MODE));               /* twice */
    CHECK(trlo_contains_observer(rl, o, TRL_DEFAULT_MODE));
    CHECK(!trlo_contains_observer(rl, o, TRL_TRACKING_MODE));
    CHECK(trlo_add_observer(rl, o, TRL_COMMON_MODES));
    CHECK(trlo_contains_observer(rl, o, TRL_COMMON_MODES));
    CHECK(!trlo_contains_observer(rl, o, TRL_TRACKING_MODE));         /* tracking not common yet */
    CHECK(!trlo_contains_observer(rl, o, TRL_MODAL_MODE));
    trlo_remove_observer(rl, o, TRL_DEFAULT_MODE);
    CHECK(trlo_contains_observer(rl, o, TRL_DEFAULT_MODE));           /* still via common */
    trlo_remove_observer(rl, o, TRL_COMMON_MODES);
    CHECK(!trlo_contains_observer(rl, o, TRL_DEFAULT_MODE));
    CHECK(trlo_observer_is_valid(o));                                  /* removal does not invalidate */

    /* A second loop is refused. */
    trl_runloop *other = NULL;
    trl_thread *th = NULL;
    th = trl_thread_create(noop_thread, NULL);   /* never started: just its loop */
    other = trl_thread_runloop(th);
    CHECK(other && other != rl);
    if (other) CHECK(!trlo_add_observer(other, o, TRL_DEFAULT_MODE));

    trlo_observer_invalidate(o);
    CHECK(!trlo_observer_is_valid(o));
    CHECK(!trlo_add_observer(rl, o, TRL_DEFAULT_MODE));               /* invalid */
    CHECK(!trlo_add_observer(rl, NULL, TRL_DEFAULT_MODE));
    trlo_observer_release(o);
    trl_thread_release(th);
}

static void test_order_repeat_invalidate(trl_runloop *rl) {
    trl_timer *k = keep_alive(rl);
    trlo_observer *p = trlo_observer_create(TRLO_BEFORE_TIMERS, true, 3, rec_obs, "p");
    trlo_observer *q = trlo_observer_create(TRLO_BEFORE_TIMERS, true, -2, rec_obs, "q");
    trlo_observer *r1 = trlo_observer_create(TRLO_BEFORE_TIMERS, true, 3, rec_obs, "r");   /* ties p: after it */
    trlo_observer *once = trlo_observer_create(TRLO_BEFORE_TIMERS, false, 0, rec_obs, "once");
    trlo_observer *both = trlo_observer_create(TRLO_BEFORE_TIMERS, true, 10, rec_obs, "both");
    trlo_add_observer(rl, p, TRL_DEFAULT_MODE);
    trlo_add_observer(rl, q, TRL_DEFAULT_MODE);
    trlo_add_observer(rl, r1, TRL_DEFAULT_MODE);
    trlo_add_observer(rl, once, TRL_DEFAULT_MODE);
    trlo_add_observer(rl, both, TRL_DEFAULT_MODE);
    trlo_add_observer(rl, both, TRL_COMMON_MODES);   /* in default twice: fires once */
    log_reset();
    CHECK(trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false) == TRL_RUN_TIMED_OUT);
    CHECK(strcmp(g_log, "q:beforeTimers once:beforeTimers p:beforeTimers r:beforeTimers both:beforeTimers ") == 0);
    CHECK(!trlo_observer_is_valid(once));
    CHECK(!trlo_contains_observer(rl, once, TRL_DEFAULT_MODE));
    log_reset();
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false);
    CHECK(strcmp(g_log, "q:beforeTimers p:beforeTimers r:beforeTimers both:beforeTimers ") == 0);
    /* poll runs never notify beforeWaiting/afterWaiting */
    trlo_observer *w = trlo_observer_create(TRLO_BEFORE_WAITING | TRLO_AFTER_WAITING, true, 0, rec_obs, "w");
    trlo_add_observer(rl, w, TRL_DEFAULT_MODE);
    log_reset();
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false);
    CHECK(strstr(g_log, "w:") == NULL);
    trlo_observer *all[] = {p, q, r1, once, both, w};
    for (size_t i = 0; i < 6; i++) { trlo_observer_invalidate(all[i]); trlo_observer_release(all[i]); }
    trl_timer_invalidate(k);
    trl_timer_release(k);
}

/* An observer invalidated by an earlier callout of the same sequence is skipped. */
static trlo_observer *g_victim;
static void killer(trlo_observer *o, trlo_activity a, void *ctx) {
    rec_obs(o, a, ctx);
    trlo_observer_invalidate(g_victim);
}
static void test_invalidate_mid_sequence(trl_runloop *rl) {
    trl_timer *k = keep_alive(rl);
    trlo_observer *kl = trlo_observer_create(TRLO_BEFORE_SOURCES, true, 0, killer, "killer");
    g_victim = trlo_observer_create(TRLO_BEFORE_SOURCES, true, 1, rec_obs, "victim");
    trlo_add_observer(rl, kl, TRL_DEFAULT_MODE);
    trlo_add_observer(rl, g_victim, TRL_DEFAULT_MODE);
    trlo_observer_release(g_victim);   /* only the loop holds it now; invalidate frees it */
    log_reset();
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false);
    CHECK(strcmp(g_log, "killer:beforeSources ") == 0);
    trlo_observer_invalidate(kl);
    trlo_observer_release(kl);
    trl_timer_invalidate(k);
    trl_timer_release(k);
}

/* A callout that runs the loop again is not re-entered in the nested run. */
static int g_reentry_calls, g_reentry_nested_entries;
static trlo_observer *g_watch;
static void reenter(trlo_observer *o, trlo_activity a, void *ctx) {
    (void)o; (void)ctx;
    g_reentry_calls++;
    if (a == TRLO_BEFORE_SOURCES && g_reentry_calls < 50)
        trl_runloop_run_in_mode(trl_runloop_current(), TRL_DEFAULT_MODE, 0, false);
}
static void watch(trlo_observer *o, trlo_activity a, void *ctx) {
    (void)o; (void)ctx;
    if (a == TRLO_ENTRY) g_reentry_nested_entries++;
}
static void test_no_reentry(trl_runloop *rl) {
    trl_timer *k = keep_alive(rl);
    trlo_observer *re = trlo_observer_create(TRLO_ALL_ACTIVITIES, true, 0, reenter, NULL);
    g_watch = trlo_observer_create(TRLO_ENTRY, true, 0, watch, NULL);
    trlo_add_observer(rl, re, TRL_DEFAULT_MODE);
    trlo_add_observer(rl, g_watch, TRL_DEFAULT_MODE);
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false);
    /* outer: entry, beforeTimers, beforeSources (nested run: none), exit */
    CHECK(g_reentry_calls == 4);
    CHECK(g_reentry_nested_entries == 2);   /* the other observer sees both runs */
    trlo_observer_invalidate(re); trlo_observer_release(re);
    trlo_observer_invalidate(g_watch); trlo_observer_release(g_watch);
    trl_timer_invalidate(k);
    trl_timer_release(k);
}

static void test_block_modes(trl_runloop *rl) {
    trl_timer *k = keep_alive(rl);
    const char *const two[] = {"kCFRunLoopDefaultMode", "NSModalPanelRunLoopMode", NULL};
    const char *const many[] = {"a", "b", "c", "d", "e", "f", "g", "h", "i", NULL};
    char longname[TRL_MAX_MODE_NAME + 2];
    memset(longname, 'x', sizeof longname - 1);
    longname[sizeof longname - 1] = 0;
    const char *const toolong[] = {longname, NULL};
    CHECK(!trlo_perform_fn(rl, many, rec_fn, "x"));
    CHECK(!trlo_perform_fn(rl, toolong, rec_fn, "x"));
    CHECK(!trlo_perform_fn(rl, (const char *const[]){NULL}, rec_fn, "x"));
    CHECK(!trlo_perform_fn(NULL, NULL, rec_fn, "x"));

    CHECK(trlo_perform_fn(rl, TRACKING_ONLY, rec_fn, "t1"));
    CHECK(trlo_perform_fn(rl, NULL, rec_fn, "d1"));
    CHECK(trlo_perform_fn(rl, TRACKING_ONLY, rec_fn, "t2"));
    CHECK(trlo_perform_fn(rl, COMMON_ONLY, rec_fn, "c1"));
    CHECK(trlo_perform_fn(rl, two, rec_fn, "m1"));
    CHECK(trlo_engine_mode_has_blocks(rl, TRL_TRACKING_MODE, false));
    log_reset();
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false);
    CHECK(strcmp(g_log, "d1 c1 m1 ") == 0);
    log_reset();
    trl_runloop_run_in_mode(rl, TRL_TRACKING_MODE, 0, false);   /* tracking not common here */
    CHECK(strcmp(g_log, "t1 t2 ") == 0);
    CHECK(!trlo_engine_mode_has_blocks(rl, TRL_TRACKING_MODE, false));

    /* common items follow the common set, also a mode made common later */
    CHECK(trlo_perform_fn(rl, COMMON_ONLY, rec_fn, "c2"));
    log_reset();
    trl_runloop_run_in_mode(rl, TRL_MODAL_MODE, 0, false);
    CHECK(g_log[0] == 0);
    trl_runloop_add_common_mode(rl, TRL_MODAL_MODE);
    trl_runloop_run_in_mode(rl, TRL_MODAL_MODE, 0, false);
    CHECK(strcmp(g_log, "c2 ") == 0);
    trl_timer_invalidate(k);
    trl_timer_release(k);
}

/* Items queued while blocks run wait for the next do_blocks. */
static void queue_more(void *ctx) {
    logf_("p");
    trlo_perform_fn((trl_runloop *)ctx, NULL, rec_fn, "q");
}
static void test_blocks_snapshot(trl_runloop *rl) {
    trlo_perform_fn(rl, NULL, queue_more, rl);
    trlo_perform_fn(rl, TRACKING_ONLY, rec_fn, "t");
    log_reset();
    CHECK(trlo_engine_do_blocks(rl, TRL_DEFAULT_MODE, true));
    CHECK(strcmp(g_log, "p ") == 0);
    CHECK(trlo_engine_do_blocks(rl, TRL_DEFAULT_MODE, true));
    CHECK(strcmp(g_log, "p q ") == 0);
    CHECK(!trlo_engine_do_blocks(rl, TRL_DEFAULT_MODE, true));
    CHECK(trlo_engine_do_blocks(rl, TRL_TRACKING_MODE, false));
    CHECK(strcmp(g_log, "p q t ") == 0);
}

/* A queued block keeps a mode alive; an empty mode runs no observers. */
static void test_empty_modes(trl_runloop *rl) {
    trlo_observer *o = trlo_observer_create(TRLO_ALL_ACTIVITIES, true, 0, rec_obs, "o");
    trlo_add_observer(rl, o, "EmptyMode");
    log_reset();
    CHECK(trl_runloop_run_in_mode(rl, "EmptyMode", 1.0, false) == TRL_RUN_FINISHED);
    CHECK(g_log[0] == 0);
    const char *const em[] = {"EmptyMode", NULL};
    trlo_perform_fn(rl, em, rec_fn, "b");
    double t0 = trl_now();
    CHECK(trl_runloop_run_in_mode(rl, "EmptyMode", 5.0, false) == TRL_RUN_FINISHED);
    CHECK(trl_now() - t0 < 1.0);    /* did not sleep out the limit */
    CHECK(strcmp(g_log, "o:entry o:beforeTimers o:beforeSources b o:exit ") == 0);
    trlo_observer_invalidate(o);
    trlo_observer_release(o);
}

/* Queuing does not wake a sleeping loop (as CF); trl_runloop_wakeup does.
 * A block is not a handled source (as CF), so it stops the loop itself. */
typedef struct { trl_runloop *rl; bool wake; double delay; } qarg;
static void blk_stop(void *c) { logf_("blk"); trl_runloop_stop((trl_runloop *)c); }
static void *queue_later(void *p) {
    qarg *a = p;
    usleep((useconds_t)(a->delay * 1e6));
    trlo_perform_fn(a->rl, NULL, blk_stop, a->rl);
    if (a->wake) trl_runloop_wakeup(a->rl);
    return NULL;
}
static void stop_timer(trl_timer *t, void *c) { (void)t; logf_("timer"); trl_runloop_stop((trl_runloop *)c); }
static void stop_fn(void *c) { trl_runloop_stop((trl_runloop *)c); }
static void test_wakeup(trl_runloop *rl, bool wake) {
    trl_timer *k = keep_alive(rl);
    trl_timer *t = trl_timer_create(trl_now() + 0.4, 0, false, stop_timer, rl);
    trl_runloop_add_timer(rl, t, TRL_DEFAULT_MODE);
    qarg a = {rl, wake, 0.05};
    pthread_t th;
    pthread_create(&th, NULL, queue_later, &a);
    log_reset();
    double t0 = trl_now();
    while (!strstr(g_log, "blk")) trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 2.0, true);
    double took = trl_now() - t0;
    pthread_join(th, NULL);
    if (wake) {
        CHECK(strcmp(g_log, "blk ") == 0);
        CHECK(took < 0.3);
    } else {
        CHECK(strcmp(g_log, "timer blk ") == 0);
        CHECK(took >= 0.39);
    }
    trl_timer_invalidate(t);
    trl_timer_release(t);
    trl_timer_invalidate(k);
    trl_timer_release(k);
    trl_runloop_stop(rl);                           /* consume any stale stop */
    trlo_perform_fn(rl, NULL, stop_fn, rl);
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false);
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false);
}

/* Many threads queue blocks with wakeups while the loop runs: each runs once. */
#define STRESS_THREADS 4
#define STRESS_EACH 500
static atomic_int g_ran;
static void count_fn(void *c) { (void)c; atomic_fetch_add(&g_ran, 1); }
static void *stress(void *p) {
    trl_runloop *rl = p;
    for (int i = 0; i < STRESS_EACH; i++) {
        trlo_perform_fn(rl, (i & 1) ? COMMON_ONLY : NULL, count_fn, NULL);
        trl_runloop_wakeup(rl);
    }
    return NULL;
}
static void test_stress(trl_runloop *rl) {
    trl_timer *k = keep_alive(rl);
    pthread_t th[STRESS_THREADS];
    for (int i = 0; i < STRESS_THREADS; i++) pthread_create(&th[i], NULL, stress, rl);
    double dl = trl_now() + 20;
    while (atomic_load(&g_ran) < STRESS_THREADS * STRESS_EACH && trl_now() < dl)
        trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0.05, false);
    for (int i = 0; i < STRESS_THREADS; i++) pthread_join(th[i], NULL);
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false);
    CHECK(atomic_load(&g_ran) == STRESS_THREADS * STRESS_EACH);
    trl_timer_invalidate(k);
    trl_timer_release(k);
}

/* Blocks: handler observers and captured state. */
static void test_blocks_api(trl_runloop *rl) {
    trl_timer *k = keep_alive(rl);
    __block int seen = 0;
    __block trlo_activity last = 0;
    trlo_observer *o = trlo_observer_create_with_handler(TRLO_ENTRY | TRLO_EXIT, true, 0, ^(trlo_observer *ob, trlo_activity a) {
        (void)ob;
        seen++;
        last = a;
    });
    trlo_add_observer(rl, o, TRL_DEFAULT_MODE);
    int captured = 41;
    __block int got = 0;
    CHECK(trlo_perform_block(rl, NULL, ^{ got = captured + 1; }));
    CHECK(!trlo_perform_block(rl, NULL, NULL));
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false);
    CHECK(got == 42 && seen == 2 && last == TRLO_EXIT);
    trlo_observer_invalidate(o);
    trlo_observer_release(o);
    trl_timer_invalidate(k);
    trl_timer_release(k);
}

/* The trl.h entry points that trapped in N03 now forward here. */
static void test_trl_forwarders(trl_runloop *rl) {
    trl_timer *k = keep_alive(rl);
    trlo_observer *o = trlo_observer_create(TRLO_EXIT, true, 0, rec_obs, "fw");
    trl_runloop_add_observer(rl, o, TRL_DEFAULT_MODE);
    trl_runloop_perform_block(rl, TRL_DEFAULT_MODE, rec_fn, "pb");
    log_reset();
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false);
    CHECK(strcmp(g_log, "pb fw:exit ") == 0);
    trlo_observer_invalidate(o);
    trlo_observer_release(o);
    trl_timer_invalidate(k);
    trl_timer_release(k);
}

/* A thread's loop goes away: its observers are invalidated, its items dropped. */
static trlo_observer *g_thread_obs;
static atomic_bool g_dropped_ran;
static void mark_ran(void *c) { (void)c; atomic_store(&g_dropped_ran, true); }
static void thread_body(void *arg) {
    (void)arg;
    trl_runloop *rl = trl_runloop_current();
    trlo_add_observer(rl, g_thread_obs, TRL_DEFAULT_MODE);
    trlo_perform_block(rl, TRACKING_ONLY, ^{ mark_ran(NULL); });
}
static void test_loop_freed(void) {
    g_thread_obs = trlo_observer_create(TRLO_ENTRY, true, 0, rec_obs, "th");
    trl_thread *t = trl_thread_create(thread_body, NULL);
    trl_thread_start(t);
    trl_thread_join_finished(t);
    trl_thread_release(t);
    /* the engine frees a finished thread's loop with the thread object */
    for (int i = 0; i < 100 && trlo_observer_is_valid(g_thread_obs); i++) usleep(10000);
    CHECK(!trlo_observer_is_valid(g_thread_obs));
    CHECK(!atomic_load(&g_dropped_ran));
    trlo_observer_release(g_thread_obs);
}

int main(void) {
    if (!trl_init_main_thread()) return 2;
    trl_runloop *rl = trl_runloop_main();
    test_constants();
    test_membership(rl);
    test_order_repeat_invalidate(rl);
    test_invalidate_mid_sequence(rl);
    test_no_reentry(rl);
    test_block_modes(rl);
    test_blocks_snapshot(rl);
    test_empty_modes(rl);
    test_wakeup(rl, true);
    test_wakeup(rl, false);
    test_stress(rl);
    test_blocks_api(rl);
    test_trl_forwarders(rl);
    test_loop_freed();
    printf("%d/%d unit checks passed\n", g_pass, g_pass + g_fail);
    return g_fail ? 1 : 0;
}
