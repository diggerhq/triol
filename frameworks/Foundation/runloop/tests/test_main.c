/* N03 unit checks. Each group has positive cases and at least one case that
 * fails if the behaviour it guards is missing (noted "neg:"). */
#define _GNU_SOURCE
#include "trl.h"
#include "stub_core.h"
#include "stub_dispatch.h"

#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static int g_checks, g_fail;
#define CHECK(c) do { g_checks++; if (!(c)) { g_fail++; fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)

static const char *const TRACKING_ONLY[] = {"NSEventTrackingRunLoopMode", NULL};
static const char *const DEFAULT_ONLY[] = {"kCFRunLoopDefaultMode", NULL};

static void count_timer(trl_timer *t, void *ctx) { (void)t; (*(atomic_int *)ctx)++; }

/* ---- modes ---------------------------------------------------------------- */

static void test_modes(void) {
    trl_runloop *rl = trl_runloop_current();
    atomic_int n = 0;
    trl_timer *t = trl_timer_create(trl_now(), 0, false, count_timer, &n);
    CHECK(trl_runloop_add_timer(rl, t, TRL_TRACKING_MODE));
    /* neg: a tracking-mode timer must not fire in the default mode (main loop
     * default mode is never empty: it services the main queue) */
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0.03, false);
    CHECK(n == 0);
    CHECK(trl_timer_is_valid(t));
    CHECK(trl_runloop_run_in_mode(rl, TRL_TRACKING_MODE, 0.5, false) == TRL_RUN_FINISHED);
    CHECK(n == 1);
    CHECK(!trl_timer_is_valid(t));
    trl_timer_release(t);

    /* empty mode and the common pseudo-mode */
    CHECK(trl_runloop_run_in_mode(rl, "TirolEmptyMode", 1.0, false) == TRL_RUN_FINISHED);
    CHECK(trl_runloop_run_in_mode(rl, TRL_COMMON_MODES, 1.0, false) == TRL_RUN_FINISHED);
    CHECK(!trl_runloop_run_mode_before(rl, "TirolEmptyMode", trl_now() + 1));

    /* common modes: default only, until a mode is added */
    CHECK(trl_runloop_mode_is_common(rl, TRL_DEFAULT_MODE));
    CHECK(!trl_runloop_mode_is_common(rl, TRL_TRACKING_MODE));
    n = 0;
    t = trl_timer_create(trl_now(), 0.01, true, count_timer, &n);
    CHECK(trl_runloop_add_timer(rl, t, TRL_COMMON_MODES));
    trl_runloop_add_timer(rl, t, "TirolOther");
    trl_runloop_run_in_mode(rl, TRL_TRACKING_MODE, 0.03, false);
    CHECK(n == 0); /* neg: common-mode timer must not fire in a non-common mode */
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0.035, false);
    CHECK(n >= 2);
    int before = n;
    trl_runloop_add_common_mode(rl, "TirolCustom");
    trl_runloop_run_in_mode(rl, "TirolCustom", 0.035, false);
    CHECK(n >= before + 2);
    trl_timer_invalidate(t);
    trl_timer_release(t);

    /* a timer belongs to one loop */
    trl_timer *t2 = trl_timer_create(trl_now() + 10, 0, false, count_timer, &n);
    CHECK(trl_runloop_add_timer(rl, t2, TRL_DEFAULT_MODE));
    trl_thread *other = trl_thread_main(); /* same loop: fine */
    CHECK(trl_runloop_add_timer(trl_thread_runloop(other), t2, TRL_MODAL_MODE));
    trl_timer_invalidate(t2);
    trl_timer_release(t2);
}

/* ---- timers --------------------------------------------------------------- */

typedef struct { int fires; double at[8]; } fire_log;
static void log_timer(trl_timer *t, void *ctx) {
    (void)t;
    fire_log *l = ctx;
    if (l->fires < 8) l->at[l->fires] = trl_now();
    l->fires++;
}
static void self_invalidate(trl_timer *t, void *ctx) {
    (*(atomic_int *)ctx)++;
    trl_timer_invalidate(t);
}

static void test_timers(void) {
    trl_runloop *rl = trl_runloop_current();
    /* missed fires coalesce: one fire, next on the original grid after now */
    fire_log l = {0};
    double start = trl_now();
    trl_timer *t = trl_timer_create(start + 0.02, 0.02, true, log_timer, &l);
    trl_runloop_add_timer(rl, t, TRL_DEFAULT_MODE);
    trl_thread_sleep_for(0.075);           /* misses fires at .02 .04 .06 */
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0.0, false);
    CHECK(l.fires == 1);                   /* neg: a catch-up burst would give 3 */
    double next = trl_timer_fire_date(t);
    CHECK(next > trl_now() - 0.001);
    double k = (next - (start + 0.02)) / 0.02;
    CHECK(k > 2.9 && (k - (double)(long)(k + 0.5)) < 1e-6 && (k - (double)(long)(k + 0.5)) > -1e-6);
    trl_timer_invalidate(t);
    trl_timer_release(t);

    /* invalidate inside the callback: fires once */
    atomic_int n = 0;
    t = trl_timer_create(trl_now(), 0.005, true, self_invalidate, &n);
    trl_runloop_add_timer(rl, t, TRL_DEFAULT_MODE);
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0.05, false);
    CHECK(n == 1);
    trl_timer_release(t);

    /* set fire date into the future postpones; -fire runs now without rescheduling */
    n = 0;
    t = trl_timer_create(trl_now(), 0, false, count_timer, &n);
    trl_runloop_add_timer(rl, t, TRL_DEFAULT_MODE);
    trl_timer_set_fire_date(t, trl_now() + 100);
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0.02, false);
    CHECK(n == 0);
    trl_timer_fire(t);
    CHECK(n == 1 && !trl_timer_is_valid(t));
    trl_timer_release(t);

    /* equal fire dates fire in insertion order; earlier date first */
    fire_log a = {0}, b = {0}, c = {0};
    double d = trl_now();
    trl_timer *ta = trl_timer_create(d + 0.002, 0, false, log_timer, &a);
    trl_timer *tb = trl_timer_create(d + 0.001, 0, false, log_timer, &b);
    trl_timer *tc = trl_timer_create(d + 0.002, 0, false, log_timer, &c);
    trl_runloop_add_timer(rl, ta, TRL_DEFAULT_MODE);
    trl_runloop_add_timer(rl, tb, TRL_DEFAULT_MODE);
    trl_runloop_add_timer(rl, tc, TRL_DEFAULT_MODE);
    trl_thread_sleep_for(0.005);
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0, false);
    CHECK(a.fires == 1 && b.fires == 1 && c.fires == 1);
    CHECK(b.at[0] <= a.at[0] && a.at[0] <= c.at[0]);
    trl_timer_release(ta); trl_timer_release(tb); trl_timer_release(tc);

    /* scheduled timer: current loop, default mode */
    n = 0;
    trl_timer_scheduled(0.001, false, count_timer, &n);
    trl_runloop_run_in_mode(rl, TRL_TRACKING_MODE, 0.01, false);
    CHECK(n == 0);
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0.02, false);
    CHECK(n == 1);
}

/* ---- performSelector ------------------------------------------------------ */

static atomic_int g_hits;
static trl_thread *g_hit_thread;
static void hit(void *target, void *arg) {
    (void)target; (void)arg;
    g_hits++;
    g_hit_thread = trl_thread_current();
}

typedef struct { atomic_bool quit; } worker_ctl;
static void keepalive(trl_timer *t, void *ctx) { (void)t; (void)ctx; }
static worker_ctl *g_worker; /* not an object: passed out of band, since targets are retained */
static void quit_imp(void *target, void *arg) { (void)target; (void)arg; atomic_store(&g_worker->quit, true); }
static void worker_loop(void *p) {
    worker_ctl *w = p;
    trl_runloop *rl = trl_runloop_current();
    trl_timer *t = trl_timer_create(TRL_DISTANT_FUTURE, 0, false, keepalive, NULL);
    trl_runloop_add_timer(rl, t, TRL_DEFAULT_MODE);
    while (!atomic_load(&w->quit)) trl_runloop_run_mode_before(rl, TRL_DEFAULT_MODE, TRL_DISTANT_FUTURE);
    trl_timer_invalidate(t);
    trl_timer_release(t);
}

static void test_perform(void) {
    trl_runloop *rl = trl_runloop_current();
    sc_obj target = {1, 0, "target"};
    sc_obj arg = {1, 0, "arg"};

    /* afterDelay retains target and argument until performed */
    g_hits = 0;
    trl_perform_after_delay((trl_invocation){&target, hit, "hit:", &arg}, 0.01, NULL);
    CHECK(sc_refs(&target) == 2 && sc_refs(&arg) == 2);
    trl_runloop_run_in_mode(rl, TRL_TRACKING_MODE, 0.03, false);
    CHECK(g_hits == 0); /* neg: default-mode request in tracking mode */
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0.05, true);
    CHECK(g_hits == 1);
    CHECK(sc_refs(&target) == 1 && sc_refs(&arg) == 1);

    /* inModes: */
    g_hits = 0;
    trl_perform_after_delay((trl_invocation){&target, hit, "hit:", NULL}, 0, TRACKING_ONLY);
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0.01, false);
    CHECK(g_hits == 0);
    trl_runloop_run_in_mode(rl, TRL_TRACKING_MODE, 0.01, false);
    CHECK(g_hits == 1);

    /* cancelPreviousPerformRequests: by selector+arg, then by target */
    g_hits = 0;
    trl_perform_after_delay((trl_invocation){&target, hit, "hit:", &arg}, 0.005, NULL);
    trl_perform_after_delay((trl_invocation){&target, hit, "other:", &arg}, 0.005, NULL);
    trl_perform_after_delay((trl_invocation){&target, hit, "hit:", NULL}, 0.005, NULL);
    trl_cancel_previous_perform_requests(&target, "hit:", &arg);
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0.03, false);
    CHECK(g_hits == 2);
    g_hits = 0;
    trl_perform_after_delay((trl_invocation){&target, hit, "hit:", &arg}, 0.005, NULL);
    trl_perform_after_delay((trl_invocation){&target, hit, "other:", NULL}, 0.005, NULL);
    trl_cancel_previous_perform_requests(&target, NULL, NULL);
    CHECK(sc_refs(&target) == 1 && sc_refs(&arg) == 1);
    trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 0.03, false);
    CHECK(g_hits == 0);

    /* onThread waitUntilDone: runs on the worker, caller blocks until done */
    worker_ctl w;
    atomic_init(&w.quit, false);
    trl_thread *th = trl_thread_create(worker_loop, &w);
    trl_thread_set_name(th, "n03-worker");
    CHECK(strcmp(trl_thread_name(th), "n03-worker") == 0);
    CHECK(trl_thread_start(th));
    CHECK(!trl_thread_start(th));
    g_hits = 0;
    g_hit_thread = NULL;
    CHECK(trl_perform_on_thread(th, (trl_invocation){&target, hit, "hit:", NULL}, true, NULL));
    CHECK(g_hits == 1 && g_hit_thread == th);
    CHECK(sc_refs(&target) == 1);
    /* same thread + wait: immediate */
    g_hits = 0;
    CHECK(trl_perform_on_thread(trl_thread_current(), (trl_invocation){&target, hit, "hit:", NULL}, true, NULL));
    CHECK(g_hits == 1);
    /* same thread, no wait: queued until the loop runs a matching mode */
    g_hits = 0;
    CHECK(trl_perform_on_thread(trl_thread_current(), (trl_invocation){&target, hit, "hit:", NULL}, false, DEFAULT_ONLY));
    CHECK(g_hits == 0);
    CHECK(trl_runloop_run_in_mode(rl, TRL_TRACKING_MODE, 0.01, true) != TRL_RUN_HANDLED_SOURCE);
    CHECK(g_hits == 0);
    CHECK(trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 1.0, true) == TRL_RUN_HANDLED_SOURCE);
    CHECK(g_hits == 1);
    g_worker = &w;
    trl_perform_on_thread(th, (trl_invocation){NULL, quit_imp, "quit", NULL}, false, NULL);
    trl_thread_join_finished(th);
    CHECK(trl_thread_is_finished(th) && !trl_thread_is_executing(th));
    /* finished thread: request dropped */
    CHECK(!trl_perform_on_thread(th, (trl_invocation){&target, hit, "hit:", NULL}, true, NULL));
    CHECK(sc_refs(&target) == 1);
    trl_thread_release(th);
}

/* ---- stop / wakeup / main queue ------------------------------------------- */

static void stopper(void *p) {
    trl_thread_sleep_for(0.02);
    trl_runloop_stop(p);
}
static void note_main(void *ctx) { (*(atomic_int *)ctx)++; }

static void test_stop_and_main_queue(void) {
    trl_runloop *rl = trl_runloop_current();
    trl_thread *s = trl_thread_create(stopper, rl);
    trl_thread_start(s);
    double t0 = trl_now();
    CHECK(trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 5.0, false) == TRL_RUN_STOPPED);
    CHECK(trl_now() - t0 < 2.0);
    trl_thread_join_finished(s);
    trl_thread_release(s);
    /* a stop with no run in progress stops the next run at once */
    trl_runloop_stop(rl);
    CHECK(trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 5.0, false) == TRL_RUN_STOPPED);

    /* main dispatch queue: drained in common modes only */
    atomic_int n = 0;
    sd_main_async(note_main, &n);
    trl_timer *keep = trl_timer_create(TRL_DISTANT_FUTURE, 0, false, keepalive, NULL);
    trl_runloop_add_timer(rl, keep, TRL_TRACKING_MODE);
    trl_runloop_run_in_mode(rl, TRL_TRACKING_MODE, 0.02, false);
    CHECK(n == 0); /* neg: tracking is not common in a Foundation-only process */
    CHECK(trl_runloop_run_in_mode(rl, TRL_DEFAULT_MODE, 1.0, true) == TRL_RUN_HANDLED_SOURCE);
    CHECK(n == 1);
    trl_timer_invalidate(keep);
    trl_timer_release(keep);
}

/* ---- locks ---------------------------------------------------------------- */

typedef struct { trl_lock *l; trl_rlock *r; trl_clock *c; atomic_int res; } lock_ctx;
static void try_other(void *p) {
    lock_ctx *x = p;
    int r = 0;
    if (!trl_lock_try(x->l)) r |= 1;
    if (!trl_lock_before(x->l, trl_now() + 0.02)) r |= 2;
    if (!trl_rlock_try(x->r)) r |= 4;
    x->res = r;
}
static void clock_peer(void *p) {
    lock_ctx *x = p;
    trl_clock_lock_when(x->c, 1);
    trl_clock_unlock_with(x->c, 2);
}

static void test_locks(void) {
    lock_ctx x = {trl_lock_create(), trl_rlock_create(), trl_clock_create(0), 0};
    CHECK(trl_lock_try(x.l));
    CHECK(!trl_lock_try(x.l)); /* neg: NSLock is not recursive */
    trl_rlock_lock(x.r);
    CHECK(trl_rlock_try(x.r)); /* recursive on the owner */
    trl_thread *t = trl_thread_create(try_other, &x);
    trl_thread_start(t);
    trl_thread_join_finished(t);
    trl_thread_release(t);
    CHECK(x.res == 7);
    trl_lock_unlock(x.l);
    trl_rlock_unlock(x.r);
    trl_rlock_unlock(x.r);
    t = trl_thread_create(try_other, &x);
    trl_thread_start(t);
    trl_thread_join_finished(t);
    trl_thread_release(t);
    CHECK(x.res == 2 || x.res == 0); /* try succeeded; the timed lock then times out on its own hold */

    /* NSConditionLock handoff */
    trl_thread *p = trl_thread_create(clock_peer, &x);
    trl_thread_start(p);
    CHECK(!trl_clock_try_when(x.c, 2));
    CHECK(!trl_clock_lock_when_before(x.c, 2, trl_now() + 0.02));
    trl_clock_lock(x.c);
    trl_clock_unlock_with(x.c, 1);
    trl_clock_lock_when(x.c, 2);
    CHECK(trl_clock_condition(x.c) == 2);
    trl_clock_unlock(x.c);
    trl_thread_join_finished(p);
    trl_thread_release(p);

    /* NSCondition timeout */
    trl_cond *c = trl_cond_create();
    trl_cond_lock(c);
    double t0 = trl_now();
    CHECK(!trl_cond_wait_until(c, t0 + 0.02));
    CHECK(trl_now() - t0 >= 0.015);
    trl_cond_unlock(c);
    trl_cond_destroy(c);
    trl_lock_destroy(x.l);
    trl_rlock_destroy(x.r);
    trl_clock_destroy(x.c);
}

/* ---- operations ----------------------------------------------------------- */

static pthread_mutex_t g_seq_mu = PTHREAD_MUTEX_INITIALIZER;
static char g_seq[64];
static void seq_op(trl_operation *op, void *ctx) {
    (void)op;
    pthread_mutex_lock(&g_seq_mu);
    strncat(g_seq, ctx, sizeof g_seq - strlen(g_seq) - 1);
    pthread_mutex_unlock(&g_seq_mu);
}
static atomic_int g_completions;
static void completion(trl_operation *op, void *ctx) { (void)op; (void)ctx; g_completions++; }
static trl_opqueue *g_seen_queue;
static void record_queue(trl_operation *op, void *ctx) { (void)op; (void)ctx; g_seen_queue = trl_opqueue_current(); }

static void test_operations(void) {
    trl_opqueue *q1 = trl_opqueue_create("q1");
    trl_opqueue *q2 = trl_opqueue_create("q2");

    /* dependency across queues */
    g_seq[0] = 0;
    trl_operation *a = trl_operation_create(seq_op, "a");
    trl_operation *b = trl_operation_create(seq_op, "b");
    CHECK(trl_operation_add_dependency(b, a));
    CHECK(!trl_operation_add_dependency(a, b)); /* neg: cycle refused */
    CHECK(!trl_operation_is_ready(b));
    trl_opqueue_set_suspended(q1, true);
    trl_opqueue_add(q2, b);
    trl_opqueue_add(q1, a);
    trl_thread_sleep_for(0.02);
    CHECK(!trl_operation_is_finished(b));
    CHECK(!trl_opqueue_add(q2, a)); /* already queued */
    trl_opqueue_set_suspended(q1, false);
    trl_operation_wait(b);
    CHECK(strcmp(g_seq, "ab") == 0);
    CHECK(trl_operation_is_finished(a));
    trl_operation_release(a);
    trl_operation_release(b);

    /* serial queue: priority first, then FIFO */
    g_seq[0] = 0;
    trl_opqueue_set_max_concurrent(q1, 1);
    trl_opqueue_set_suspended(q1, true);
    trl_operation *o[5];
    const char *names[5] = {"1", "2", "3", "4", "5"};
    int prio[5] = {TRL_OP_NORMAL, TRL_OP_LOW, TRL_OP_VERY_HIGH, TRL_OP_NORMAL, 6 /* snaps to HIGH */};
    for (int i = 0; i < 5; i++) {
        o[i] = trl_operation_create(seq_op, (void *)names[i]);
        trl_operation_set_priority(o[i], prio[i]);
        trl_opqueue_add(q1, o[i]);
    }
    CHECK(trl_operation_priority(o[4]) == TRL_OP_HIGH);
    CHECK(trl_opqueue_count(q1) == 5);
    trl_opqueue_set_suspended(q1, false);
    trl_opqueue_wait_all(q1);
    CHECK(strcmp(g_seq, "35142") == 0);
    for (int i = 0; i < 5; i++) trl_operation_release(o[i]);

    /* cancel before start: body skipped, still finishes, completion runs;
     * cancelled ops are ready despite unfinished dependencies */
    g_seq[0] = 0;
    g_completions = 0;
    trl_operation *gate = trl_operation_create(seq_op, "g");
    trl_operation *c = trl_operation_create(seq_op, "c");
    trl_operation_add_dependency(c, gate);
    trl_operation_set_completion(c, completion, NULL);
    trl_opqueue_add(q2, c);
    trl_operation_cancel(c);
    trl_operation_wait(c);
    CHECK(trl_operation_is_cancelled(c) && trl_operation_is_finished(c));
    CHECK(g_completions == 1 && g_seq[0] == 0);
    CHECK(trl_operation_start(gate));
    CHECK(strcmp(g_seq, "g") == 0);
    CHECK(!trl_operation_start(gate));
    trl_operation_release(gate);
    trl_operation_release(c);

    /* currentQueue inside an operation */
    g_seen_queue = NULL;
    CHECK(trl_opqueue_add_fn(q2, record_queue, NULL));
    trl_opqueue_wait_all(q2);
    CHECK(g_seen_queue == q2);

    /* main queue: runs only while the main loop runs a common mode */
    g_seq[0] = 0;
    trl_operation *m = trl_operation_create(seq_op, "m");
    trl_opqueue_add(trl_opqueue_main(), m);
    trl_thread_sleep_for(0.01);
    CHECK(!trl_operation_is_finished(m));
    trl_runloop_run_in_mode(trl_runloop_main(), TRL_DEFAULT_MODE, 1.0, true);
    CHECK(trl_operation_is_finished(m) && strcmp(g_seq, "m") == 0);
    trl_operation_release(m);
    CHECK(trl_opqueue_current() == trl_opqueue_main());

    trl_opqueue_destroy(q1);
    trl_opqueue_destroy(q2);
}

/* ---- notifications -------------------------------------------------------- */

static char g_notes[128];
static void note_obs(void *observer, const trl_notification *n) {
    char buf[48];
    snprintf(buf, sizeof buf, "%s:%s;", ((sc_obj *)observer)->label, n->name);
    strncat(g_notes, buf, sizeof g_notes - strlen(g_notes) - 1);
}
static void note_block(const trl_notification *n, void *ctx) {
    char buf[48];
    snprintf(buf, sizeof buf, "%s:%s@%s;", (const char *)ctx, n->name, trl_opqueue_current() ? "q" : "-");
    strncat(g_notes, buf, sizeof g_notes - strlen(g_notes) - 1);
    g_seen_queue = trl_opqueue_current();
}

static void test_notifications(void) {
    trl_center *c = trl_center_create();
    sc_obj o1 = {1, 0, "o1"}, o2 = {1, 0, "o2"}, sender = {1, 0, "s"}, other = {1, 0, "x"};
    trl_opqueue *q = trl_opqueue_create("notes");
    trl_center_add_observer(c, &o1, note_obs, "A", NULL);
    trl_center_add_observer(c, &o2, note_obs, NULL, &sender);
    void *tok = trl_center_add_block(c, "A", NULL, q, note_block, "b");
    g_notes[0] = 0;
    trl_center_post(c, "A", &sender, NULL);
    CHECK(strcmp(g_notes, "o1:A;o2:A;b:A@q;") == 0);
    CHECK(g_seen_queue == q);
    g_notes[0] = 0;
    trl_center_post(c, "B", &other, NULL); /* neg: nobody listens for B from x */
    CHECK(g_notes[0] == 0);
    trl_center_post(c, "B", &sender, NULL);
    CHECK(strcmp(g_notes, "o2:B;") == 0);
    trl_center_remove_observer(c, &o1, "A", NULL);
    trl_center_remove_observer(c, tok, NULL, NULL);
    g_notes[0] = 0;
    trl_center_post(c, "A", &sender, NULL);
    CHECK(strcmp(g_notes, "o2:A;") == 0);
    trl_center_remove_observer(c, &o2, NULL, NULL);
    g_notes[0] = 0;
    trl_center_post(c, "A", &sender, NULL);
    CHECK(g_notes[0] == 0);
    CHECK(sc_refs(&sender) == 1);
    CHECK(trl_center_default() == trl_center_default());
    trl_center_destroy(c);
    trl_opqueue_destroy(q);
}

/* ---- traps ---------------------------------------------------------------- */

static void trap_case(int which, const char *expect) {
    int fds[2];
    if (pipe(fds) != 0) { CHECK(0); return; }
    pid_t pid = fork();
    if (pid == 0) {
        dup2(fds[1], 2);
        close(fds[0]);
        switch (which) {
        case 0: trl_runloop_add_port(trl_runloop_current(), NULL, TRL_DEFAULT_MODE); break;
        case 1: trl_runloop_add_observer(trl_runloop_current(), NULL, TRL_DEFAULT_MODE); break;
        case 2: trl_runloop_perform_block(trl_runloop_current(), TRL_DEFAULT_MODE, NULL, NULL); break;
        case 3: trl_notification_queue_enqueue(NULL, 0); break;
        case 4: trl_center_distributed(); break;
        case 5: trl_thread_set_stack_size(trl_thread_current(), 1 << 20); break;
        case 6: trl_operation_set_qos(NULL, 0); break;
        }
        _exit(0);
    }
    close(fds[1]);
    char buf[128] = {0};
    ssize_t n = read(fds[0], buf, sizeof buf - 1);
    close(fds[0]);
    int st = 0;
    waitpid(pid, &st, 0);
    CHECK(n > 0 && strcmp(buf, expect) == 0);
    CHECK(WIFSIGNALED(st) && WTERMSIG(st) == SIGABRT);
}

static void test_traps(void) {
    trap_case(0, "T0 UNSUPPORTED 0 rl_add_port\n");
    trap_case(1, "T0 UNSUPPORTED 0 rl_add_observer\n");
    trap_case(2, "T0 UNSUPPORTED 0 rl_perform_block\n");
    trap_case(3, "T0 UNSUPPORTED 0 rl_notification_queue\n");
    trap_case(4, "T0 UNSUPPORTED 0 rl_distributed_center\n");
    trap_case(5, "T0 UNSUPPORTED 0 rl_thread_stack_size\n");
    trap_case(6, "T0 UNSUPPORTED 0 rl_operation_qos\n");
}

int main(void) {
    CHECK(trl_init_main_thread());
    CHECK(!trl_init_main_thread());
    CHECK(trl_is_main_thread() && trl_thread_is_main(trl_thread_current()));
    sc_install();
    sd_install();
    test_modes();
    test_timers();
    test_perform();
    test_stop_and_main_queue();
    test_locks();
    test_operations();
    test_notifications();
    test_traps();
    printf("%d/%d unit checks passed\n", g_checks - g_fail, g_checks);
    return g_fail ? 1 : 0;
}
