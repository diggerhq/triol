/* NSRunLoop / CFRunLoop engine: modes, timers and perform requests.
 *
 * One pass of trl_runloop_run_in_mode, in the order CF services them:
 *   1. perform requests ("version 0 sources") queued before the pass, FIFO;
 *   2. the main dispatch queue, only on the main loop and only in a common mode;
 *   3. timers in the mode whose fire date has passed, by fire date, each once;
 * then return (source handled / stopped / timed out / mode empty) or sleep until
 * the next timer in this mode, the limit, or a wakeup. Timers and requests not in
 * the running mode stay pending until a run in one of their modes.
 */
#define _GNU_SOURCE
#include "rl_internal.h"

#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

const char *const TRL_DEFAULT_MODE = "kCFRunLoopDefaultMode";
const char *const TRL_COMMON_MODES = "kCFRunLoopCommonModes";
const char *const TRL_TRACKING_MODE = "NSEventTrackingRunLoopMode";
const char *const TRL_MODAL_MODE = "NSModalPanelRunLoopMode";

/* ---- small helpers -------------------------------------------------------- */

static trl_object_hooks g_hooks;

void trl_set_object_hooks(const trl_object_hooks *hooks) {
    if (hooks) g_hooks = *hooks;
    else memset(&g_hooks, 0, sizeof g_hooks);
}
void *rl_retain(void *obj) { return (obj && g_hooks.retain) ? g_hooks.retain(obj) : obj; }
void rl_release(void *obj) { if (obj && g_hooks.release) g_hooks.release(obj); }

double trl_now(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec * 1e-9;
}

void rl_abstime(double date, struct timespec *ts) {
    if (date > 1.0e9) date = 1.0e9; /* far enough; keeps tv_sec in range */
    if (date < 0) date = 0;
    ts->tv_sec = (time_t)date;
    long ns = (long)((date - (double)ts->tv_sec) * 1e9);
    if (ns < 0) ns = 0;
    if (ns > 999999999L) ns = 999999999L;
    ts->tv_nsec = ns;
}

void rl_cond_init_monotonic(pthread_cond_t *cv) {
    pthread_condattr_t a;
    pthread_condattr_init(&a);
    pthread_condattr_setclock(&a, CLOCK_MONOTONIC);
    pthread_cond_init(cv, &a);
    pthread_condattr_destroy(&a);
}

bool rl_modeset_add(rl_modeset *s, const char *mode) {
    if (!mode) return false;
    if (strcmp(mode, TRL_COMMON_MODES) == 0) { s->common = true; return true; }
    if (strlen(mode) > TRL_MAX_MODE_NAME) return false;
    for (int i = 0; i < s->n; i++) if (strcmp(s->names[i], mode) == 0) return true;
    if (s->n >= TRL_MAX_MODES) return false;
    strcpy(s->names[s->n++], mode);
    return true;
}
bool rl_modeset_has(const rl_modeset *s, const char *mode) {
    for (int i = 0; i < s->n; i++) if (strcmp(s->names[i], mode) == 0) return true;
    return false;
}
bool rl_modeset_from(rl_modeset *s, const char *const *list, const char *dflt) {
    memset(s, 0, sizeof *s);
    if (!list) return rl_modeset_add(s, dflt);
    bool ok = true;
    for (; *list; list++) ok = rl_modeset_add(s, *list) && ok;
    return ok && (s->n > 0 || s->common);
}

/* ---- structures ----------------------------------------------------------- */

struct trl_timer {
    atomic_int refs;
    double fire;
    double interval;
    bool repeats;
    atomic_bool valid;
    trl_timer_fn fn;
    void *ctx;
    void (*ctx_free)(void *ctx);      /* perform requests own their invocation */
    bool is_perform;
    _Atomic(trl_runloop *) rl;         /* set once by add_timer */
    rl_modeset modes;                  /* guarded by rl->mu */
    uint64_t seq;                      /* tie-break for equal fire dates */
    uint64_t fired_pass;               /* pass id, to fire at most once per pass */
    struct trl_timer *next;            /* in rl->timers, guarded by rl->mu */
};

typedef struct rl_waiter {
    bool done;
} rl_waiter;

typedef struct rl_request {
    trl_invocation inv;
    rl_modeset modes;
    uint64_t seq;
    rl_waiter *waiter;
    struct rl_request *next;
} rl_request;

#define RL_MAX_DEPTH 16

struct trl_runloop {
    pthread_mutex_t mu;
    pthread_cond_t cv;
    trl_thread *owner;      /* weak: the thread owns the loop */
    bool is_main;
    rl_modeset common;      /* .common unused */
    trl_timer *timers;
    rl_request *requests, *requests_tail;
    uint64_t seq;
    uint64_t pass;
    bool stop;
    bool wake;
    bool exited;
    int depth;
    const char *mode_stack[RL_MAX_DEPTH];
};

static pthread_mutex_t g_wait_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_wait_cv = PTHREAD_COND_INITIALIZER;

static size_t (*g_main_drain)(void);
void (*rl_main_async)(void (*fn)(void *), void *ctx);

void trl_set_main_queue_drain(size_t (*drain)(void)) { g_main_drain = drain; }
void trl_set_main_queue_async(void (*async)(void (*fn)(void *), void *ctx)) { rl_main_async = async; }

/* Defined in rl_thread.c. */
trl_thread *rl_thread_current_or_adopt(void);
bool rl_thread_is_main_obj(const trl_thread *t);

trl_runloop *rl_runloop_new(trl_thread *owner, bool is_main);
trl_runloop *rl_runloop_new(trl_thread *owner, bool is_main) {
    trl_runloop *rl = calloc(1, sizeof *rl);
    if (!rl) abort();
    pthread_mutex_init(&rl->mu, NULL);
    rl_cond_init_monotonic(&rl->cv);
    rl->owner = owner;
    rl->is_main = is_main;
    rl_modeset_add(&rl->common, TRL_DEFAULT_MODE);
    return rl;
}

static void timer_free(trl_timer *t) {
    if (t->ctx_free) t->ctx_free(t->ctx);
    free(t);
}

void rl_runloop_free(trl_runloop *rl) {
    rl_runloop_thread_exit(rl);
    pthread_mutex_lock(&rl->mu);
    trl_timer *t = rl->timers;
    rl->timers = NULL;
    pthread_mutex_unlock(&rl->mu);
    while (t) {
        trl_timer *n = t->next;
        atomic_store(&t->valid, false);
        trl_timer_release(t);
        t = n;
    }
    pthread_mutex_destroy(&rl->mu);
    pthread_cond_destroy(&rl->cv);
    free(rl);
}

trl_runloop *trl_runloop_current(void) { return rl_runloop_of(rl_thread_current_or_adopt()); }
trl_runloop *trl_runloop_main(void) {
    trl_thread *m = trl_thread_main();
    return m ? rl_runloop_of(m) : NULL;
}

/* ---- membership ----------------------------------------------------------- */

static bool in_mode(const trl_runloop *rl, const rl_modeset *s, const char *mode) {
    if (rl_modeset_has(s, mode)) return true;
    return s->common && rl_modeset_has(&rl->common, mode);
}

static bool timer_in_mode(const trl_runloop *rl, const trl_timer *t, const char *mode) {
#ifdef TRL_FAULT_IGNORE_MODES
    /* Negative-control build: fires timers in every mode. check.sh proves the
     * grader catches this. Never enable in a product build. */
    (void)rl; (void)t; (void)mode;
    return true;
#else
    return in_mode(rl, &t->modes, mode);
#endif
}

static bool mode_services_main_queue(const trl_runloop *rl, const char *mode) {
    return rl->is_main && g_main_drain && rl_modeset_has(&rl->common, mode);
}

/* Caller holds rl->mu. */
static bool mode_is_empty(const trl_runloop *rl, const char *mode) {
    if (mode_services_main_queue(rl, mode)) return false;
    for (const trl_timer *t = rl->timers; t; t = t->next)
        if (atomic_load(&t->valid) && timer_in_mode(rl, t, mode)) return false;
    for (const rl_request *r = rl->requests; r; r = r->next)
        if (in_mode(rl, &r->modes, mode)) return false;
    return true;
}

void trl_runloop_add_common_mode(trl_runloop *rl, const char *mode) {
    if (!rl || !mode || strcmp(mode, TRL_COMMON_MODES) == 0) return;
    pthread_mutex_lock(&rl->mu);
    rl_modeset_add(&rl->common, mode);
    rl->wake = true;
    pthread_cond_broadcast(&rl->cv);
    pthread_mutex_unlock(&rl->mu);
}

bool trl_runloop_mode_is_common(trl_runloop *rl, const char *mode) {
    pthread_mutex_lock(&rl->mu);
    bool r = rl_modeset_has(&rl->common, mode);
    pthread_mutex_unlock(&rl->mu);
    return r;
}

const char *trl_runloop_current_mode(trl_runloop *rl) {
    return rl->depth ? rl->mode_stack[rl->depth - 1] : NULL;
}

void trl_runloop_wakeup(trl_runloop *rl) {
    if (!rl) return;
    pthread_mutex_lock(&rl->mu);
    rl->wake = true;
    pthread_cond_broadcast(&rl->cv);
    pthread_mutex_unlock(&rl->mu);
}

void trl_runloop_stop(trl_runloop *rl) {
    if (!rl) return;
    pthread_mutex_lock(&rl->mu);
    rl->stop = true;
    rl->wake = true;
    pthread_cond_broadcast(&rl->cv);
    pthread_mutex_unlock(&rl->mu);
}

/* ---- timers --------------------------------------------------------------- */

static trl_timer *timer_new(double fire, double interval, bool repeats, trl_timer_fn fn, void *ctx) {
    trl_timer *t = calloc(1, sizeof *t);
    if (!t) abort();
    atomic_init(&t->refs, 1);
    atomic_init(&t->valid, true);
    atomic_init(&t->rl, NULL);
    t->fire = fire;
    if (repeats && !(interval > 0)) interval = 0.0001;
    t->interval = repeats ? interval : 0;
    t->repeats = repeats;
    t->fn = fn;
    t->ctx = ctx;
    return t;
}

trl_timer *trl_timer_create(double fire_date, double interval, bool repeats, trl_timer_fn fn, void *ctx) {
    return timer_new(fire_date, interval, repeats, fn, ctx);
}
trl_timer *trl_timer_retain(trl_timer *t) { if (t) atomic_fetch_add(&t->refs, 1); return t; }
void trl_timer_release(trl_timer *t) {
    if (t && atomic_fetch_sub(&t->refs, 1) == 1) timer_free(t);
}
bool trl_timer_is_valid(const trl_timer *t) { return atomic_load(&t->valid); }
void *trl_timer_user_info(const trl_timer *t) { return t->ctx; }

double trl_timer_fire_date(const trl_timer *t) {
    trl_runloop *rl = atomic_load(&((trl_timer *)t)->rl);
    if (!rl) return t->fire;
    pthread_mutex_lock(&rl->mu);
    double f = t->fire;
    pthread_mutex_unlock(&rl->mu);
    return f;
}

void trl_timer_set_fire_date(trl_timer *t, double date) {
    trl_runloop *rl = atomic_load(&t->rl);
    if (!rl) { t->fire = date; return; }
    pthread_mutex_lock(&rl->mu);
    t->fire = date;
    rl->wake = true;
    pthread_cond_broadcast(&rl->cv);
    pthread_mutex_unlock(&rl->mu);
}

bool trl_runloop_add_timer(trl_runloop *rl, trl_timer *t, const char *mode) {
    if (!rl || !t || !mode || !atomic_load(&t->valid)) return false;
    trl_runloop *expect = NULL;
    if (!atomic_compare_exchange_strong(&t->rl, &expect, rl) && expect != rl) return false;
    pthread_mutex_lock(&rl->mu);
    bool listed = false;
    for (trl_timer *i = rl->timers; i; i = i->next) if (i == t) listed = true;
    bool ok = rl_modeset_add(&t->modes, mode);
    if (ok && !listed) {
        trl_timer_retain(t);
        t->seq = ++rl->seq;
        t->next = rl->timers;
        rl->timers = t;
    }
    rl->wake = true;
    pthread_cond_broadcast(&rl->cv);
    pthread_mutex_unlock(&rl->mu);
    return ok;
}

trl_timer *trl_timer_scheduled(double interval, bool repeats, trl_timer_fn fn, void *ctx) {
    trl_timer *t = timer_new(trl_now() + (interval > 0 ? interval : 0), interval, repeats, fn, ctx);
    trl_runloop_add_timer(trl_runloop_current(), t, TRL_DEFAULT_MODE);
    trl_timer_release(t); /* the run loop keeps it, as with +scheduledTimer... */
    return t;
}

/* Caller holds rl->mu. Returns true if t was listed (list reference dropped by caller). */
static bool unlink_timer(trl_runloop *rl, trl_timer *t) {
    for (trl_timer **p = &rl->timers; *p; p = &(*p)->next) {
        if (*p == t) { *p = t->next; t->next = NULL; return true; }
    }
    return false;
}

void trl_timer_invalidate(trl_timer *t) {
    if (!t) return;
    atomic_store(&t->valid, false);
    trl_runloop *rl = atomic_load(&t->rl);
    if (!rl) return;
    pthread_mutex_lock(&rl->mu);
    bool listed = unlink_timer(rl, t);
    pthread_mutex_unlock(&rl->mu);
    if (listed) trl_timer_release(t);
}

void trl_timer_fire(trl_timer *t) {
    if (!t || !atomic_load(&t->valid)) return;
    trl_timer_retain(t);
    t->fn(t, t->ctx);
    if (!t->repeats) trl_timer_invalidate(t);
    trl_timer_release(t);
}

/* ---- performSelector:afterDelay: ------------------------------------------ */

typedef struct rl_delayed {
    trl_invocation inv;
} rl_delayed;

static void delayed_fire(trl_timer *t, void *ctx) {
    (void)t;
    rl_delayed *d = ctx;
    d->inv.imp(d->inv.target, d->inv.arg);
}
static void delayed_free(void *ctx) {
    rl_delayed *d = ctx;
    rl_release(d->inv.target);
    rl_release(d->inv.arg);
    free(d);
}

void trl_perform_after_delay(trl_invocation inv, double delay, const char *const *modes) {
    rl_modeset ms;
    if (!inv.imp || !rl_modeset_from(&ms, modes, TRL_DEFAULT_MODE)) return;
    rl_delayed *d = malloc(sizeof *d);
    if (!d) abort();
    d->inv = inv;
    rl_retain(inv.target);
    rl_retain(inv.arg);
    trl_timer *t = timer_new(trl_now() + (delay > 0 ? delay : 0), 0, false, delayed_fire, d);
    t->ctx_free = delayed_free;
    t->is_perform = true;
    trl_runloop *rl = trl_runloop_current();
    bool ok = true;
    if (ms.common) ok = trl_runloop_add_timer(rl, t, TRL_COMMON_MODES);
    for (int i = 0; ok && i < ms.n; i++) ok = trl_runloop_add_timer(rl, t, ms.names[i]);
    trl_timer_release(t);
}

void trl_cancel_previous_perform_requests(void *target, const char *name, void *arg) {
    trl_runloop *rl = trl_runloop_current();
    for (;;) {
        trl_timer *hit = NULL;
        pthread_mutex_lock(&rl->mu);
        for (trl_timer *t = rl->timers; t; t = t->next) {
            if (!t->is_perform || !atomic_load(&t->valid)) continue;
            rl_delayed *d = t->ctx;
            if (d->inv.target != target) continue;
            if (name && (!d->inv.name || strcmp(d->inv.name, name) != 0 || d->inv.arg != arg)) continue;
            hit = trl_timer_retain(t);
            break;
        }
        pthread_mutex_unlock(&rl->mu);
        if (!hit) return;
        trl_timer_invalidate(hit);
        trl_timer_release(hit);
    }
}

/* ---- perform requests (onThread / onMainThread) ---------------------------- */

void rl_runloop_enqueue_perform(trl_runloop *rl, trl_invocation inv, const rl_modeset *modes, bool wait) {
    rl_request *r = calloc(1, sizeof *r);
    if (!r) abort();
    rl_waiter w = {false};
    r->inv = inv;
    r->modes = *modes;
    rl_retain(inv.target);
    rl_retain(inv.arg);
    if (wait) r->waiter = &w;
    pthread_mutex_lock(&rl->mu);
    if (rl->exited) {
        pthread_mutex_unlock(&rl->mu);
        rl_release(inv.target);
        rl_release(inv.arg);
        free(r);
        return;
    }
    r->seq = ++rl->seq;
    if (rl->requests_tail) rl->requests_tail->next = r;
    else rl->requests = r;
    rl->requests_tail = r;
    rl->wake = true;
    pthread_cond_broadcast(&rl->cv);
    pthread_mutex_unlock(&rl->mu);
    if (!wait) return;
    pthread_mutex_lock(&g_wait_mu);
    while (!w.done) pthread_cond_wait(&g_wait_cv, &g_wait_mu);
    pthread_mutex_unlock(&g_wait_mu);
}

static void finish_request(rl_request *r) {
    rl_release(r->inv.target);
    rl_release(r->inv.arg);
    if (r->waiter) {
        pthread_mutex_lock(&g_wait_mu);
        r->waiter->done = true;
        pthread_cond_broadcast(&g_wait_cv);
        pthread_mutex_unlock(&g_wait_mu);
    }
    free(r);
}

void rl_runloop_thread_exit(trl_runloop *rl) {
    pthread_mutex_lock(&rl->mu);
    rl->exited = true;
    rl_request *r = rl->requests;
    rl->requests = rl->requests_tail = NULL;
    pthread_mutex_unlock(&rl->mu);
    while (r) {
        rl_request *n = r->next;
        finish_request(r);
        r = n;
    }
}

/* Caller holds rl->mu. Removes the oldest request in mode with seq <= limit. */
static rl_request *take_request(trl_runloop *rl, const char *mode, uint64_t limit) {
    rl_request *prev = NULL;
    for (rl_request *r = rl->requests; r; prev = r, r = r->next) {
        if (r->seq > limit || !in_mode(rl, &r->modes, mode)) continue;
        if (prev) prev->next = r->next;
        else rl->requests = r->next;
        if (rl->requests_tail == r) rl->requests_tail = prev;
        r->next = NULL;
        return r;
    }
    return NULL;
}

/* ---- the loop ------------------------------------------------------------- */

/* Caller holds rl->mu. Earliest due timer in mode not yet fired this pass. */
static trl_timer *next_due_timer(trl_runloop *rl, const char *mode, double now) {
    trl_timer *best = NULL;
    for (trl_timer *t = rl->timers; t; t = t->next) {
        if (!atomic_load(&t->valid) || t->fired_pass == rl->pass || t->fire > now) continue;
        if (!timer_in_mode(rl, t, mode)) continue;
        if (!best || t->fire < best->fire || (t->fire == best->fire && t->seq < best->seq)) best = t;
    }
    return best;
}

static double next_timer_date(trl_runloop *rl, const char *mode) {
    double d = TRL_DISTANT_FUTURE;
    for (trl_timer *t = rl->timers; t; t = t->next)
        if (atomic_load(&t->valid) && timer_in_mode(rl, t, mode) && t->fire < d) d = t->fire;
    return d;
}

int trl_runloop_run_in_mode(trl_runloop *rl, const char *mode, double seconds, bool return_after_source) {
    if (!rl || !mode || strcmp(mode, TRL_COMMON_MODES) == 0) return TRL_RUN_FINISHED;
    if (rl_runloop_of(rl_thread_current_or_adopt()) != rl) trl_unsupported("run_foreign_runloop");
    double deadline = trl_now() + (seconds > 0 ? (seconds < TRL_DISTANT_FUTURE ? seconds : TRL_DISTANT_FUTURE) : 0);

    pthread_mutex_lock(&rl->mu);
    if (rl->stop) {
        rl->stop = false;
        pthread_mutex_unlock(&rl->mu);
        return TRL_RUN_STOPPED;
    }
    if (mode_is_empty(rl, mode)) {
        pthread_mutex_unlock(&rl->mu);
        return TRL_RUN_FINISHED;
    }
    if (rl->depth >= RL_MAX_DEPTH) trl_unsupported("runloop_nesting_depth");
    rl->mode_stack[rl->depth++] = mode;

    int result = 0;
    while (!result) {
        bool handled = false;
        rl->pass++;

        /* 1. perform requests queued before this pass */
        uint64_t limit = rl->seq;
        rl_request *r;
        while ((r = take_request(rl, mode, limit))) {
            pthread_mutex_unlock(&rl->mu);
            r->inv.imp(r->inv.target, r->inv.arg);
            finish_request(r);
            pthread_mutex_lock(&rl->mu);
            handled = true;
        }

        /* 2. main dispatch queue */
        if (mode_services_main_queue(rl, mode)) {
            pthread_mutex_unlock(&rl->mu);
            size_t n = g_main_drain();
            pthread_mutex_lock(&rl->mu);
            if (n) handled = true;
        }

        /* 3. due timers, earliest first, each at most once per pass */
        double now = trl_now();
        trl_timer *t;
        while ((t = next_due_timer(rl, mode, now))) {
            t->fired_pass = rl->pass;
            trl_timer_retain(t);
            double fired_for = t->fire;
            pthread_mutex_unlock(&rl->mu);
            t->fn(t, t->ctx);
            pthread_mutex_lock(&rl->mu);
            if (atomic_load(&t->valid) && t->repeats && t->fire == fired_for) {
                /* Skip missed fires: next fire date strictly after now, on the
                 * original grid, the way CFRunLoopTimer reschedules. */
                double n2 = trl_now();
                double next = t->fire + t->interval;
                if (next <= n2) next = t->fire + t->interval * (double)((long long)((n2 - t->fire) / t->interval) + 1);
                t->fire = next;
            } else if (atomic_load(&t->valid) && !t->repeats && t->fire == fired_for) {
                atomic_store(&t->valid, false);
                if (unlink_timer(rl, t)) {
                    pthread_mutex_unlock(&rl->mu);
                    trl_timer_release(t);
                    pthread_mutex_lock(&rl->mu);
                }
            }
            pthread_mutex_unlock(&rl->mu);
            trl_timer_release(t);
            pthread_mutex_lock(&rl->mu);
        }

        if (return_after_source && handled) result = TRL_RUN_HANDLED_SOURCE;
        else if (rl->stop) { rl->stop = false; result = TRL_RUN_STOPPED; }
        else if (trl_now() >= deadline) result = TRL_RUN_TIMED_OUT;
        else if (mode_is_empty(rl, mode)) result = TRL_RUN_FINISHED;
        if (result || handled) continue;

        /* sleep until the next timer in this mode, the limit, or a wakeup */
        double until = next_timer_date(rl, mode);
        if (until > deadline) until = deadline;
        struct timespec ts;
        rl_abstime(until, &ts);
        while (!rl->wake && !rl->stop && trl_now() < until) {
            int e = pthread_cond_timedwait(&rl->cv, &rl->mu, &ts);
            if (e == ETIMEDOUT) break;
        }
        rl->wake = false;
    }
    rl->depth--;
    pthread_mutex_unlock(&rl->mu);
    return result;
}

bool trl_runloop_run_mode_before(trl_runloop *rl, const char *mode, double limit_date) {
    int r = trl_runloop_run_in_mode(rl, mode, limit_date - trl_now(), true);
    return r != TRL_RUN_FINISHED;
}

void trl_runloop_run_until(trl_runloop *rl, double limit_date) {
    while (trl_now() < limit_date && trl_runloop_run_mode_before(rl, TRL_DEFAULT_MODE, limit_date)) {
    }
}

void trl_runloop_run(trl_runloop *rl) {
    while (trl_runloop_run_mode_before(rl, TRL_DEFAULT_MODE, TRL_DISTANT_FUTURE)) {
    }
}
