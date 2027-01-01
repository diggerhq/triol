/* NSNotificationCenter: synchronous posting in registration order.
 *
 * A post snapshots the matching observers under the centre's lock and then
 * delivers without it, so observers may add, remove or post re-entrantly.
 * An observer removed by an earlier observer of the same post is still called
 * for that post (the snapshot); whether Darwin skips it is an open unknown.
 * Block observers with a queue: if the queue is the current queue the block runs
 * inline, otherwise the post adds an operation and waits for it.
 */
#define _GNU_SOURCE
#include "rl_internal.h"

#include <stdlib.h>
#include <string.h>

typedef struct obs {
    void *observer;           /* NULL for block observers */
    trl_note_imp imp;
    trl_note_block block;
    void *ctx;
    char *name;               /* NULL: any */
    void *object;             /* NULL: any */
    trl_opqueue *queue;
    struct obs *next;
} obs;

struct trl_center {
    pthread_mutex_t mu;
    obs *head, *tail;
};

static trl_center *g_default;
static pthread_once_t g_default_once = PTHREAD_ONCE_INIT;

trl_center *trl_center_create(void) {
    trl_center *c = calloc(1, sizeof *c);
    if (!c) abort();
    pthread_mutex_init(&c->mu, NULL);
    return c;
}

static void make_default(void) { g_default = trl_center_create(); }
trl_center *trl_center_default(void) {
    pthread_once(&g_default_once, make_default);
    return g_default;
}

static void obs_free(obs *o) {
    free(o->name);
    free(o);
}

void trl_center_destroy(trl_center *c) {
    if (!c || c == g_default) return;
    for (obs *o = c->head, *n; o; o = n) { n = o->next; obs_free(o); }
    pthread_mutex_destroy(&c->mu);
    free(c);
}

static obs *append(trl_center *c, obs *o) {
    pthread_mutex_lock(&c->mu);
    if (c->tail) c->tail->next = o;
    else c->head = o;
    c->tail = o;
    pthread_mutex_unlock(&c->mu);
    return o;
}

static obs *obs_new(const char *name, void *object) {
    obs *o = calloc(1, sizeof *o);
    if (!o) abort();
    if (name && !(o->name = strdup(name))) abort();
    o->object = object;
    return o;
}

void trl_center_add_observer(trl_center *c, void *observer, trl_note_imp imp, const char *name, void *object) {
    if (!c || !observer || !imp) return;
    obs *o = obs_new(name, object);
    o->observer = observer;
    o->imp = imp;
    append(c, o);
}

void *trl_center_add_block(trl_center *c, const char *name, void *object, trl_opqueue *queue, trl_note_block fn, void *ctx) {
    if (!c || !fn) return NULL;
    obs *o = obs_new(name, object);
    o->block = fn;
    o->ctx = ctx;
    o->queue = queue;
    o->observer = o; /* the token */
    return append(c, o);
}

void trl_center_remove_observer(trl_center *c, void *observer, const char *name, void *object) {
    if (!c || !observer) return;
    pthread_mutex_lock(&c->mu);
    obs *prev = NULL;
    for (obs *o = c->head; o;) {
        obs *n = o->next;
        bool hit = o->observer == observer &&
                   (!name || (o->name && strcmp(o->name, name) == 0)) &&
                   (!object || o->object == object);
        if (hit) {
            if (prev) prev->next = n;
            else c->head = n;
            if (c->tail == o) c->tail = prev;
            obs_free(o);
        } else {
            prev = o;
        }
        o = n;
    }
    pthread_mutex_unlock(&c->mu);
}

typedef struct delivery {
    void *observer;
    trl_note_imp imp;
    trl_note_block block;
    void *ctx;
    trl_opqueue *queue;
} delivery;

typedef struct queued_note {
    const delivery *d;
    const trl_notification *n;
} queued_note;

static void run_queued(trl_operation *op, void *p) {
    (void)op;
    queued_note *q = p;
    q->d->block(q->n, q->d->ctx);
}

void trl_center_post(trl_center *c, const char *name, void *object, void *user_info) {
    if (!c || !name) return;
    trl_notification note = {name, object, user_info};
    rl_retain(object);
    rl_retain(user_info);

    pthread_mutex_lock(&c->mu);
    size_t n = 0;
    for (obs *o = c->head; o; o = o->next) n++;
    delivery *ds = calloc(n ? n : 1, sizeof *ds);
    if (!ds) abort();
    size_t k = 0;
    for (obs *o = c->head; o; o = o->next) {
        if (o->name && strcmp(o->name, name) != 0) continue;
        if (o->object && o->object != object) continue;
        ds[k++] = (delivery){o->observer, o->imp, o->block, o->ctx, o->queue};
    }
    pthread_mutex_unlock(&c->mu);

    for (size_t i = 0; i < k; i++) {
        delivery *d = &ds[i];
        if (d->imp) {
            d->imp(d->observer, &note);
        } else if (!d->queue || d->queue == trl_opqueue_current()) {
            d->block(&note, d->ctx);
        } else {
            queued_note qn = {d, &note};
            trl_operation *op = trl_operation_create(run_queued, &qn);
            if (trl_opqueue_add(d->queue, op)) trl_operation_wait(op);
            trl_operation_release(op);
        }
    }
    free(ds);
    rl_release(object);
    rl_release(user_info);
}
