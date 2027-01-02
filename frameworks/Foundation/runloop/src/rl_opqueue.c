/* NSOperation / NSBlockOperation / NSOperationQueue.
 *
 * One process-wide mutex guards all operation and queue state: dependencies
 * cross queues, and finishing one operation may make operations in any queue
 * ready. Non-main queues run each operation on its own detached thread, up to
 * maxConcurrentOperationCount at once (default: 64). The main queue is serial
 * and runs through the main dispatch queue (R02), so its operations run only
 * while the main run loop runs in a common mode.
 */
#define _GNU_SOURCE
#include "rl_internal.h"

#include <stdlib.h>
#include <string.h>

#define OQ_DEFAULT_WIDTH 64

enum { OP_PENDING, OP_EXECUTING, OP_FINISHED };

struct trl_operation {
    int refs;                 /* guarded by g_mu */
    trl_op_fn fn;
    void *ctx;
    trl_op_fn done_fn;
    void *done_ctx;
    trl_operation **deps;
    size_t ndeps, capdeps;
    int priority;
    bool cancelled;
    int state;
    trl_opqueue *queue;
    uint64_t seq;
};

struct trl_opqueue {
    char name[64];
    long max;
    bool suspended;
    bool is_main;
    trl_operation **ops;      /* retained; pending or executing */
    size_t nops, capops;
    long running;
    trl_opqueue *next_q;
};

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cv = PTHREAD_COND_INITIALIZER;
static trl_opqueue *g_queues;
static trl_opqueue *g_main_q;
static uint64_t g_seq;
static _Thread_local trl_opqueue *tl_queue;

static void pump_all(void);

/* ---- operations ----------------------------------------------------------- */

trl_operation *trl_operation_create(trl_op_fn fn, void *ctx) {
    trl_operation *op = calloc(1, sizeof *op);
    if (!op) abort();
    op->refs = 1;
    op->fn = fn;
    op->ctx = ctx;
    return op;
}

trl_operation *trl_operation_retain(trl_operation *op) {
    pthread_mutex_lock(&g_mu);
    op->refs++;
    pthread_mutex_unlock(&g_mu);
    return op;
}

static void op_release_locked(trl_operation *op);
static void op_release_locked(trl_operation *op) {
    if (--op->refs) return;
    for (size_t i = 0; i < op->ndeps; i++) op_release_locked(op->deps[i]);
    free(op->deps);
    free(op);
}

void trl_operation_release(trl_operation *op) {
    if (!op) return;
    pthread_mutex_lock(&g_mu);
    op_release_locked(op);
    pthread_mutex_unlock(&g_mu);
}

static bool depends_on(const trl_operation *op, const trl_operation *target) {
    if (op == target) return true;
    for (size_t i = 0; i < op->ndeps; i++) if (depends_on(op->deps[i], target)) return true;
    return false;
}

bool trl_operation_add_dependency(trl_operation *op, trl_operation *dep) {
    if (!op || !dep) return false;
    pthread_mutex_lock(&g_mu);
    bool ok = op->state == OP_PENDING && !depends_on(dep, op);
    for (size_t i = 0; ok && i < op->ndeps; i++) if (op->deps[i] == dep) { pthread_mutex_unlock(&g_mu); return true; }
    if (ok) {
        if (op->ndeps == op->capdeps) {
            size_t cap = op->capdeps ? op->capdeps * 2 : 4;
            trl_operation **n = realloc(op->deps, cap * sizeof *n);
            if (!n) abort();
            op->deps = n;
            op->capdeps = cap;
        }
        op->deps[op->ndeps++] = dep;
        dep->refs++;
    }
    pthread_mutex_unlock(&g_mu);
    return ok;
}

void trl_operation_set_priority(trl_operation *op, int p) {
    /* NSOperation snaps arbitrary values to the nearest lower named level. */
    int v = p >= 8 ? 8 : p >= 4 ? 4 : p >= 0 ? 0 : p >= -4 ? -4 : -8;
    pthread_mutex_lock(&g_mu);
    op->priority = v;
    pthread_mutex_unlock(&g_mu);
}
int trl_operation_priority(const trl_operation *op) {
    pthread_mutex_lock(&g_mu);
    int v = op->priority;
    pthread_mutex_unlock(&g_mu);
    return v;
}

void trl_operation_set_completion(trl_operation *op, trl_op_fn fn, void *ctx) {
    pthread_mutex_lock(&g_mu);
    op->done_fn = fn;
    op->done_ctx = ctx;
    pthread_mutex_unlock(&g_mu);
}

/* Caller holds g_mu. A cancelled operation is ready regardless of its
 * dependencies, so the queue can start and retire it. */
static bool ready_locked(const trl_operation *op) {
    if (op->state != OP_PENDING) return false;
    if (op->cancelled) return true;
    for (size_t i = 0; i < op->ndeps; i++) if (op->deps[i]->state != OP_FINISHED) return false;
    return true;
}

void trl_operation_cancel(trl_operation *op) {
    pthread_mutex_lock(&g_mu);
    if (op->state != OP_FINISHED) op->cancelled = true;
    pthread_mutex_unlock(&g_mu);
    pump_all();
}

#define OP_GETTER(fnname, expr)                  \
    bool fnname(const trl_operation *op) {       \
        pthread_mutex_lock(&g_mu);               \
        bool v = (expr);                         \
        pthread_mutex_unlock(&g_mu);             \
        return v;                                \
    }
OP_GETTER(trl_operation_is_cancelled, op->cancelled)
OP_GETTER(trl_operation_is_ready, ready_locked(op))
OP_GETTER(trl_operation_is_executing, op->state == OP_EXECUTING)
OP_GETTER(trl_operation_is_finished, op->state == OP_FINISHED)

void trl_operation_wait(trl_operation *op) {
    pthread_mutex_lock(&g_mu);
    while (op->state != OP_FINISHED) pthread_cond_wait(&g_cv, &g_mu);
    pthread_mutex_unlock(&g_mu);
}

/* Runs op on the calling thread. op->state is already OP_EXECUTING. */
static void run_op(trl_operation *op, trl_opqueue *q) {
    trl_opqueue *saved = tl_queue;
    tl_queue = q;
    pthread_mutex_lock(&g_mu);
    bool cancelled = op->cancelled;
    pthread_mutex_unlock(&g_mu);
    if (!cancelled && op->fn) op->fn(op, op->ctx);
    tl_queue = saved;

    pthread_mutex_lock(&g_mu);
    op->state = OP_FINISHED;
    trl_op_fn done = op->done_fn;
    void *done_ctx = op->done_ctx;
    if (q) {
        q->running--;
        for (size_t i = 0; i < q->nops; i++) {
            if (q->ops[i] == op) {
                memmove(&q->ops[i], &q->ops[i + 1], (q->nops - i - 1) * sizeof *q->ops);
                q->nops--;
                op->refs--; /* the queue's reference; the caller still holds one */
                break;
            }
        }
    }
    pthread_cond_broadcast(&g_cv);
    pthread_mutex_unlock(&g_mu);
    if (done) done(op, done_ctx);
    pump_all();
}

bool trl_operation_start(trl_operation *op) {
    pthread_mutex_lock(&g_mu);
    bool ok = op->queue == NULL && ready_locked(op);
    if (ok) { op->state = OP_EXECUTING; op->refs++; }
    pthread_mutex_unlock(&g_mu);
    if (!ok) return false;
    run_op(op, NULL);
    trl_operation_release(op);
    return true;
}

/* ---- queues --------------------------------------------------------------- */

trl_opqueue *trl_opqueue_create(const char *name) {
    trl_opqueue *q = calloc(1, sizeof *q);
    if (!q) abort();
    if (name) strncpy(q->name, name, sizeof q->name - 1);
    q->max = TRL_OP_DEFAULT_MAX_CONCURRENT;
    pthread_mutex_lock(&g_mu);
    q->next_q = g_queues;
    g_queues = q;
    pthread_mutex_unlock(&g_mu);
    return q;
}

trl_opqueue *trl_opqueue_main(void) {
    if (!rl_main_async) trl_unsupported("main_operation_queue");
    pthread_mutex_lock(&g_mu);
    trl_opqueue *q = g_main_q;
    pthread_mutex_unlock(&g_mu);
    if (q) return q;
    q = trl_opqueue_create("NSOperationQueue Main Queue");
    pthread_mutex_lock(&g_mu);
    if (g_main_q) {
        /* lost a race: leave the spare registered but unused */
        q = g_main_q;
    } else {
        q->is_main = true;
        q->max = 1;
        g_main_q = q;
    }
    pthread_mutex_unlock(&g_mu);
    return q;
}

trl_opqueue *trl_opqueue_current(void) {
    if (tl_queue) return tl_queue;
    /* NSOperationQueue.currentQueue is the main queue on the main thread. */
    if (trl_is_main_thread() && rl_main_async) return trl_opqueue_main();
    return NULL;
}

void trl_opqueue_destroy(trl_opqueue *q) {
    if (!q || q == g_main_q) return;
    trl_opqueue_wait_all(q);
    pthread_mutex_lock(&g_mu);
    for (trl_opqueue **p = &g_queues; *p; p = &(*p)->next_q)
        if (*p == q) { *p = q->next_q; break; }
    pthread_mutex_unlock(&g_mu);
    free(q->ops);
    free(q);
}

void trl_opqueue_set_max_concurrent(trl_opqueue *q, long n) {
    if (q->is_main) return;
    pthread_mutex_lock(&g_mu);
    q->max = n < 0 ? TRL_OP_DEFAULT_MAX_CONCURRENT : n;
    pthread_mutex_unlock(&g_mu);
    pump_all();
}
long trl_opqueue_max_concurrent(const trl_opqueue *q) {
    pthread_mutex_lock(&g_mu);
    long v = q->max;
    pthread_mutex_unlock(&g_mu);
    return v;
}

static void *op_thread(void *p) {
    trl_operation *op = p;
    run_op(op, op->queue);
    trl_operation_release(op);
    return NULL;
}

static void op_main(void *p) {
    trl_operation *op = p;
    run_op(op, op->queue);
    trl_operation_release(op);
}

typedef struct { trl_operation *op; bool main; } launch;

/* Caller holds g_mu. Picks ready ops of q up to its width; appends launches. */
static void pick(trl_opqueue *q, launch **out, size_t *n, size_t *cap) {
    if (q->suspended) return;
    long width = q->max < 0 ? OQ_DEFAULT_WIDTH : q->max;
    while (q->running < width) {
        trl_operation *best = NULL;
        for (size_t i = 0; i < q->nops; i++) {
            trl_operation *op = q->ops[i];
            if (!ready_locked(op)) continue;
            if (!best || op->priority > best->priority || (op->priority == best->priority && op->seq < best->seq)) best = op;
        }
        if (!best) return;
        best->state = OP_EXECUTING;
        best->refs++; /* the runner's reference */
        q->running++;
        if (*n == *cap) {
            *cap = *cap ? *cap * 2 : 8;
            launch *m = realloc(*out, *cap * sizeof *m);
            if (!m) abort();
            *out = m;
        }
        (*out)[(*n)++] = (launch){best, q->is_main};
    }
}

static void pump_all(void) {
    launch *l = NULL;
    size_t n = 0, cap = 0;
    pthread_mutex_lock(&g_mu);
    for (trl_opqueue *q = g_queues; q; q = q->next_q) pick(q, &l, &n, &cap);
    pthread_mutex_unlock(&g_mu);
    for (size_t i = 0; i < n; i++) {
        if (l[i].main) {
            rl_main_async(op_main, l[i].op);
            continue;
        }
        pthread_t t;
        pthread_attr_t a;
        pthread_attr_init(&a);
        pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
        if (pthread_create(&t, &a, op_thread, l[i].op) != 0) abort();
        pthread_attr_destroy(&a);
    }
    free(l);
}

bool trl_opqueue_add(trl_opqueue *q, trl_operation *op) {
    if (!q || !op) return false;
    pthread_mutex_lock(&g_mu);
    bool ok = op->queue == NULL && op->state == OP_PENDING;
    if (ok) {
        if (q->nops == q->capops) {
            size_t cap = q->capops ? q->capops * 2 : 8;
            trl_operation **m = realloc(q->ops, cap * sizeof *m);
            if (!m) abort();
            q->ops = m;
            q->capops = cap;
        }
        op->queue = q;
        op->seq = ++g_seq;
        op->refs++;
        q->ops[q->nops++] = op;
    }
    pthread_mutex_unlock(&g_mu);
    if (ok) pump_all();
    return ok;
}

bool trl_opqueue_add_fn(trl_opqueue *q, trl_op_fn fn, void *ctx) {
    trl_operation *op = trl_operation_create(fn, ctx);
    bool ok = trl_opqueue_add(q, op);
    trl_operation_release(op);
    return ok;
}

void trl_opqueue_set_suspended(trl_opqueue *q, bool s) {
    pthread_mutex_lock(&g_mu);
    q->suspended = s;
    pthread_mutex_unlock(&g_mu);
    if (!s) pump_all();
}
bool trl_opqueue_is_suspended(const trl_opqueue *q) {
    pthread_mutex_lock(&g_mu);
    bool v = q->suspended;
    pthread_mutex_unlock(&g_mu);
    return v;
}
size_t trl_opqueue_count(const trl_opqueue *q) {
    pthread_mutex_lock(&g_mu);
    size_t v = q->nops;
    pthread_mutex_unlock(&g_mu);
    return v;
}

void trl_opqueue_cancel_all(trl_opqueue *q) {
    pthread_mutex_lock(&g_mu);
    for (size_t i = 0; i < q->nops; i++) if (q->ops[i]->state != OP_FINISHED) q->ops[i]->cancelled = true;
    pthread_mutex_unlock(&g_mu);
    pump_all();
}

void trl_opqueue_wait_all(trl_opqueue *q) {
    pthread_mutex_lock(&g_mu);
    while (q->nops) pthread_cond_wait(&g_cv, &g_mu);
    pthread_mutex_unlock(&g_mu);
}
