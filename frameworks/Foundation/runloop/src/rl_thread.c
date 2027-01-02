/* NSThread, the NSLock family, performSelector:onThread: and unsupported traps. */
#define _GNU_SOURCE
#include "rl_internal.h"

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

enum { TH_NEW, TH_EXECUTING, TH_FINISHED };

struct trl_thread {
    atomic_int refs;
    pthread_mutex_t mu;
    pthread_cond_t cv;
    trl_thread_fn fn;
    void *arg;
    char name[64];
    atomic_bool cancelled;
    int state;             /* guarded by mu */
    bool is_main;
    bool adopted;          /* a pthread not started by trl_thread_start */
    trl_runloop *rl;       /* lazily created, guarded by mu */
};

trl_runloop *rl_runloop_new(trl_thread *owner, bool is_main);

static _Thread_local trl_thread *tl_thread;
static trl_thread *g_main;
static pthread_mutex_t g_main_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_key_t g_adopt_key;
static pthread_once_t g_adopt_once = PTHREAD_ONCE_INIT;

static trl_thread *thread_new(trl_thread_fn fn, void *arg) {
    trl_thread *t = calloc(1, sizeof *t);
    if (!t) abort();
    atomic_init(&t->refs, 1);
    atomic_init(&t->cancelled, false);
    pthread_mutex_init(&t->mu, NULL);
    rl_cond_init_monotonic(&t->cv);
    t->fn = fn;
    t->arg = arg;
    return t;
}

trl_thread *trl_thread_retain(trl_thread *t) { if (t) atomic_fetch_add(&t->refs, 1); return t; }
void trl_thread_release(trl_thread *t) {
    if (!t || atomic_fetch_sub(&t->refs, 1) != 1) return;
    if (t->rl) rl_runloop_free(t->rl);
    pthread_mutex_destroy(&t->mu);
    pthread_cond_destroy(&t->cv);
    free(t);
}

static void mark_finished(trl_thread *t) {
    pthread_mutex_lock(&t->mu);
    t->state = TH_FINISHED;
    trl_runloop *rl = t->rl;
    pthread_cond_broadcast(&t->cv);
    pthread_mutex_unlock(&t->mu);
    if (rl) rl_runloop_thread_exit(rl);
}

/* Adopted (foreign) threads: finished and released at pthread exit. */
static void adopt_dtor(void *p) {
    trl_thread *t = p;
    mark_finished(t);
    trl_thread_release(t);
}
static void adopt_key_init(void) { pthread_key_create(&g_adopt_key, adopt_dtor); }

bool trl_init_main_thread(void) {
    pthread_mutex_lock(&g_main_mu);
    if (g_main) { pthread_mutex_unlock(&g_main_mu); return false; }
    trl_thread *t = tl_thread;
    if (!t) { t = thread_new(NULL, NULL); tl_thread = t; }
    t->is_main = true;
    t->state = TH_EXECUTING;
    strcpy(t->name, "main");
    g_main = t;
    pthread_mutex_unlock(&g_main_mu);
    return true;
}

trl_thread *rl_thread_current_or_adopt(void);
trl_thread *rl_thread_current_or_adopt(void) {
    if (tl_thread) return tl_thread;
    pthread_once(&g_adopt_once, adopt_key_init);
    trl_thread *t = thread_new(NULL, NULL);
    t->adopted = true;
    t->state = TH_EXECUTING;
    tl_thread = t;
    pthread_setspecific(g_adopt_key, t);
    return t;
}

bool trl_is_main_thread(void) { return tl_thread && tl_thread == g_main; }
trl_thread *trl_thread_current(void) { return rl_thread_current_or_adopt(); }
trl_thread *trl_thread_main(void) { return g_main; }

trl_runloop *rl_runloop_of(trl_thread *t) {
    pthread_mutex_lock(&t->mu);
    if (!t->rl) t->rl = rl_runloop_new(t, t->is_main);
    trl_runloop *rl = t->rl;
    pthread_mutex_unlock(&t->mu);
    return rl;
}
trl_runloop *trl_thread_runloop(trl_thread *t) { return rl_runloop_of(t); }

trl_thread *trl_thread_create(trl_thread_fn fn, void *arg) { return fn ? thread_new(fn, arg) : NULL; }

static void *thread_main(void *p) {
    trl_thread *t = p;
    tl_thread = t;
    t->fn(t->arg);
    mark_finished(t);
    tl_thread = NULL;
    trl_thread_release(t); /* the running thread's reference */
    return NULL;
}

bool trl_thread_start(trl_thread *t) {
    pthread_mutex_lock(&t->mu);
    if (t->state != TH_NEW || t->adopted || t->is_main) { pthread_mutex_unlock(&t->mu); return false; }
    t->state = TH_EXECUTING;
    pthread_mutex_unlock(&t->mu);
    /* Create the loop before the thread runs so perform requests sent right
     * after -start are queued, not dropped. */
    rl_runloop_of(t);
    trl_thread_retain(t);
    pthread_t pt;
    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
    int e = pthread_create(&pt, &a, thread_main, t);
    pthread_attr_destroy(&a);
    if (e) {
        mark_finished(t);
        trl_thread_release(t);
        return false;
    }
    return true;
}

void trl_thread_set_name(trl_thread *t, const char *name) {
    pthread_mutex_lock(&t->mu);
    snprintf(t->name, sizeof t->name, "%s", name ? name : "");
    pthread_mutex_unlock(&t->mu);
}
const char *trl_thread_name(const trl_thread *t) { return t->name; }
void trl_thread_cancel(trl_thread *t) { atomic_store(&t->cancelled, true); }
bool trl_thread_is_cancelled(const trl_thread *t) { return atomic_load(&t->cancelled); }

static int state_of(const trl_thread *t) {
    pthread_mutex_lock((pthread_mutex_t *)&t->mu);
    int s = t->state;
    pthread_mutex_unlock((pthread_mutex_t *)&t->mu);
    return s;
}
bool trl_thread_is_executing(const trl_thread *t) { return state_of(t) == TH_EXECUTING; }
bool trl_thread_is_finished(const trl_thread *t) { return state_of(t) == TH_FINISHED; }
bool trl_thread_is_main(const trl_thread *t) { return t->is_main; }

void trl_thread_join_finished(trl_thread *t) {
    pthread_mutex_lock(&t->mu);
    while (t->state != TH_FINISHED) pthread_cond_wait(&t->cv, &t->mu);
    pthread_mutex_unlock(&t->mu);
}

void trl_thread_sleep_until(double date) {
    for (;;) {
        double d = date - trl_now();
        if (d <= 0) return;
        struct timespec ts = {(time_t)d, (long)((d - (double)(time_t)d) * 1e9)};
        nanosleep(&ts, NULL);
    }
}
void trl_thread_sleep_for(double seconds) { trl_thread_sleep_until(trl_now() + seconds); }

/* ---- performSelector:onThread: -------------------------------------------- */

bool trl_perform_on_thread(trl_thread *thread, trl_invocation inv, bool wait, const char *const *modes) {
    rl_modeset ms;
    if (!thread || !inv.imp || !rl_modeset_from(&ms, modes, TRL_COMMON_MODES)) return false;
    if (trl_thread_is_finished(thread)) return false;
    if (wait && thread == rl_thread_current_or_adopt()) {
        inv.imp(inv.target, inv.arg);
        return true;
    }
    rl_runloop_enqueue_perform(rl_runloop_of(thread), inv, &ms, wait);
    return true;
}

bool trl_perform_on_main_thread(trl_invocation inv, bool wait, const char *const *modes) {
    if (!g_main) trl_unsupported("perform_without_main_thread");
    return trl_perform_on_thread(g_main, inv, wait, modes);
}

/* ---- locks ---------------------------------------------------------------- */

/* NSLock: non-recursive, lockBeforeDate:. Built on a mutex + condition so a
 * timed acquire works without pthread_mutex_timedlock (absent on Darwin). */
struct trl_lock {
    pthread_mutex_t mu;
    pthread_cond_t cv;
    bool held;
};

trl_lock *trl_lock_create(void) {
    trl_lock *l = calloc(1, sizeof *l);
    if (!l) abort();
    pthread_mutex_init(&l->mu, NULL);
    rl_cond_init_monotonic(&l->cv);
    return l;
}
void trl_lock_destroy(trl_lock *l) {
    if (!l) return;
    pthread_mutex_destroy(&l->mu);
    pthread_cond_destroy(&l->cv);
    free(l);
}
bool trl_lock_before(trl_lock *l, double limit) {
    struct timespec ts;
    rl_abstime(limit, &ts);
    pthread_mutex_lock(&l->mu);
    while (l->held) {
        if (limit < TRL_DISTANT_FUTURE && pthread_cond_timedwait(&l->cv, &l->mu, &ts) == ETIMEDOUT && l->held) {
            pthread_mutex_unlock(&l->mu);
            return false;
        }
        if (limit >= TRL_DISTANT_FUTURE) pthread_cond_wait(&l->cv, &l->mu);
    }
    l->held = true;
    pthread_mutex_unlock(&l->mu);
    return true;
}
void trl_lock_lock(trl_lock *l) { trl_lock_before(l, TRL_DISTANT_FUTURE); }
bool trl_lock_try(trl_lock *l) {
    pthread_mutex_lock(&l->mu);
    bool ok = !l->held;
    if (ok) l->held = true;
    pthread_mutex_unlock(&l->mu);
    return ok;
}
void trl_lock_unlock(trl_lock *l) {
    pthread_mutex_lock(&l->mu);
    l->held = false;
    pthread_cond_signal(&l->cv);
    pthread_mutex_unlock(&l->mu);
}

/* NSRecursiveLock */
struct trl_rlock {
    pthread_mutex_t mu;
    pthread_cond_t cv;
    trl_thread *owner;
    long count;
};

trl_rlock *trl_rlock_create(void) {
    trl_rlock *l = calloc(1, sizeof *l);
    if (!l) abort();
    pthread_mutex_init(&l->mu, NULL);
    rl_cond_init_monotonic(&l->cv);
    return l;
}
void trl_rlock_destroy(trl_rlock *l) {
    if (!l) return;
    pthread_mutex_destroy(&l->mu);
    pthread_cond_destroy(&l->cv);
    free(l);
}
bool trl_rlock_before(trl_rlock *l, double limit) {
    trl_thread *me = rl_thread_current_or_adopt();
    struct timespec ts;
    rl_abstime(limit, &ts);
    pthread_mutex_lock(&l->mu);
    while (l->count && l->owner != me) {
        if (limit >= TRL_DISTANT_FUTURE) pthread_cond_wait(&l->cv, &l->mu);
        else if (pthread_cond_timedwait(&l->cv, &l->mu, &ts) == ETIMEDOUT && l->count && l->owner != me) {
            pthread_mutex_unlock(&l->mu);
            return false;
        }
    }
    l->owner = me;
    l->count++;
    pthread_mutex_unlock(&l->mu);
    return true;
}
void trl_rlock_lock(trl_rlock *l) { trl_rlock_before(l, TRL_DISTANT_FUTURE); }
bool trl_rlock_try(trl_rlock *l) {
    trl_thread *me = rl_thread_current_or_adopt();
    pthread_mutex_lock(&l->mu);
    bool ok = !l->count || l->owner == me;
    if (ok) { l->owner = me; l->count++; }
    pthread_mutex_unlock(&l->mu);
    return ok;
}
void trl_rlock_unlock(trl_rlock *l) {
    trl_thread *me = rl_thread_current_or_adopt();
    pthread_mutex_lock(&l->mu);
    if (l->count && l->owner == me && --l->count == 0) {
        l->owner = NULL;
        pthread_cond_signal(&l->cv);
    }
    pthread_mutex_unlock(&l->mu);
}

/* NSCondition: a mutex and a condition variable. */
struct trl_cond {
    pthread_mutex_t mu;
    pthread_cond_t cv;
};

trl_cond *trl_cond_create(void) {
    trl_cond *c = calloc(1, sizeof *c);
    if (!c) abort();
    pthread_mutex_init(&c->mu, NULL);
    rl_cond_init_monotonic(&c->cv);
    return c;
}
void trl_cond_destroy(trl_cond *c) {
    if (!c) return;
    pthread_mutex_destroy(&c->mu);
    pthread_cond_destroy(&c->cv);
    free(c);
}
void trl_cond_lock(trl_cond *c) { pthread_mutex_lock(&c->mu); }
void trl_cond_unlock(trl_cond *c) { pthread_mutex_unlock(&c->mu); }
void trl_cond_wait(trl_cond *c) { pthread_cond_wait(&c->cv, &c->mu); }
bool trl_cond_wait_until(trl_cond *c, double limit) {
    struct timespec ts;
    rl_abstime(limit, &ts);
    return pthread_cond_timedwait(&c->cv, &c->mu, &ts) != ETIMEDOUT;
}
void trl_cond_signal(trl_cond *c) { pthread_cond_signal(&c->cv); }
void trl_cond_broadcast(trl_cond *c) { pthread_cond_broadcast(&c->cv); }

/* NSConditionLock */
struct trl_clock {
    pthread_mutex_t mu;
    pthread_cond_t cv;
    bool held;
    long condition;
};

trl_clock *trl_clock_create(long condition) {
    trl_clock *l = calloc(1, sizeof *l);
    if (!l) abort();
    pthread_mutex_init(&l->mu, NULL);
    rl_cond_init_monotonic(&l->cv);
    l->condition = condition;
    return l;
}
void trl_clock_destroy(trl_clock *l) {
    if (!l) return;
    pthread_mutex_destroy(&l->mu);
    pthread_cond_destroy(&l->cv);
    free(l);
}
long trl_clock_condition(trl_clock *l) {
    pthread_mutex_lock(&l->mu);
    long c = l->condition;
    pthread_mutex_unlock(&l->mu);
    return c;
}
static bool clock_acquire(trl_clock *l, bool any, long cond, double limit) {
    struct timespec ts;
    rl_abstime(limit, &ts);
    pthread_mutex_lock(&l->mu);
    while (l->held || (!any && l->condition != cond)) {
        if (limit <= 0) { pthread_mutex_unlock(&l->mu); return false; }  /* try */
        if (limit >= TRL_DISTANT_FUTURE) pthread_cond_wait(&l->cv, &l->mu);
        else if (pthread_cond_timedwait(&l->cv, &l->mu, &ts) == ETIMEDOUT &&
                 (l->held || (!any && l->condition != cond))) {
            pthread_mutex_unlock(&l->mu);
            return false;
        }
    }
    l->held = true;
    pthread_mutex_unlock(&l->mu);
    return true;
}
void trl_clock_lock(trl_clock *l) { clock_acquire(l, true, 0, TRL_DISTANT_FUTURE); }
bool trl_clock_try(trl_clock *l) { return clock_acquire(l, true, 0, 0); }
void trl_clock_lock_when(trl_clock *l, long c) { clock_acquire(l, false, c, TRL_DISTANT_FUTURE); }
bool trl_clock_lock_when_before(trl_clock *l, long c, double limit) { return clock_acquire(l, false, c, limit); }
bool trl_clock_try_when(trl_clock *l, long c) { return clock_acquire(l, false, c, 0); }
void trl_clock_unlock(trl_clock *l) {
    pthread_mutex_lock(&l->mu);
    l->held = false;
    pthread_cond_broadcast(&l->cv);
    pthread_mutex_unlock(&l->mu);
}
void trl_clock_unlock_with(trl_clock *l, long c) {
    pthread_mutex_lock(&l->mu);
    l->held = false;
    l->condition = c;
    pthread_cond_broadcast(&l->cv);
    pthread_mutex_unlock(&l->mu);
}

/* ---- traps ---------------------------------------------------------------- */

_Noreturn void trl_unsupported(const char *what) {
    char buf[96];
    int n = snprintf(buf, sizeof buf, "T0 UNSUPPORTED 0 rl_%.29s\n", what ? what : "unknown");
    if (n > 0) {
        ssize_t w = write(2, buf, (size_t)(n < (int)sizeof buf ? n : (int)sizeof buf - 1));
        (void)w;
    }
    abort();
}

void trl_runloop_add_port(trl_runloop *rl, void *port, const char *mode) { (void)rl; (void)port; (void)mode; trl_unsupported("add_port"); }
void trl_runloop_add_observer(trl_runloop *rl, void *o, const char *mode) { (void)rl; (void)o; (void)mode; trl_unsupported("add_observer"); }
void trl_runloop_perform_block(trl_runloop *rl, const char *mode, void (*fn)(void *), void *ctx) { (void)rl; (void)mode; (void)fn; (void)ctx; trl_unsupported("perform_block"); }
void trl_notification_queue_enqueue(const trl_notification *n, int style) { (void)n; (void)style; trl_unsupported("notification_queue"); }
trl_center *trl_center_distributed(void) { trl_unsupported("distributed_center"); }
void trl_thread_set_stack_size(trl_thread *t, size_t bytes) { (void)t; (void)bytes; trl_unsupported("thread_stack_size"); }
void trl_operation_set_qos(trl_operation *op, int qos) { (void)op; (void)qos; trl_unsupported("operation_qos"); }
