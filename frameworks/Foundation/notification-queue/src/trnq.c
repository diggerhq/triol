/* NSNotificationQueue core. See include/trnq.h for the contract.
 *
 * Each queue keeps two FIFO lists (ASAP, idle) under one mutex. Every entry
 * gets a sequence number; a checkpoint posts only entries queued before it
 * started, so notifications enqueued by observers during a drain wait for the
 * next checkpoint and a drain always ends. Posting happens without the lock,
 * one entry at a time, so an observer may enqueue, dequeue or coalesce away an
 * entry that this same drain has not reached yet, and that removal holds.
 *
 * Fault builds for negative controls (tests only):
 *   TRNQ_FAULT_SENDER_AS_NAME  a sender-only mask compares names instead
 *   TRNQ_FAULT_IDLE_FIRST      idle entries post before ASAP ones
 */
#define _GNU_SOURCE
#include "trnq.h"

#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef struct entry {
    struct entry *next;
    uint64_t seq;
    char *name;
    void *object;
    void *user_info;
    size_t nmodes;
    char modes[TRNQ_MAX_MODES][TRNQ_MAX_MODE_NAME + 1];
} entry;

typedef struct list {
    entry *head, *tail;
} list;

struct trnq_queue {
    pthread_mutex_t mu;
    void *center;
    trnq_post_fn post;
    void *rl;             /* run loop of the creating thread, or NULL */
    bool observing;
    uint64_t next_seq;
    size_t count;
    list asap, idle;
};

static trnq_runloop_ops g_ops;
static bool g_have_ops;
static trnq_object_hooks g_hooks;
static void *g_center;
static trnq_post_fn g_post;

void trnq_set_runloop_ops(const trnq_runloop_ops *ops) {
    if (ops) {
        g_ops = *ops;
        g_have_ops = true;
    } else {
        memset(&g_ops, 0, sizeof g_ops);
        g_have_ops = false;
    }
}

void trnq_set_object_hooks(const trnq_object_hooks *hooks) {
    if (hooks) g_hooks = *hooks;
    else memset(&g_hooks, 0, sizeof g_hooks);
}

void trnq_set_default_center(void *center, trnq_post_fn post) {
    g_center = center;
    g_post = post;
}

static void obj_retain(void *o) {
    if (o && g_hooks.retain) g_hooks.retain(o);
}
static void obj_release(void *o) {
    if (o && g_hooks.release) g_hooks.release(o);
}

static void entry_free(entry *e) {
    obj_release(e->object);
    obj_release(e->user_info);
    free(e->name);
    free(e);
}

trnq_queue *trnq_queue_create(void *center, trnq_post_fn post) {
    if (!post) return NULL;
    trnq_queue *q = calloc(1, sizeof *q);
    if (!q) return NULL;
    pthread_mutex_init(&q->mu, NULL);
    q->center = center;
    q->post = post;
    q->rl = (g_have_ops && g_ops.current) ? g_ops.current() : NULL;
    return q;
}

static void list_free(list *l) {
    for (entry *e = l->head, *n; e; e = n) {
        n = e->next;
        entry_free(e);
    }
    l->head = l->tail = NULL;
}

void trnq_queue_destroy(trnq_queue *q) {
    if (!q) return;
    if (q->observing && g_ops.remove_observer) g_ops.remove_observer(q->rl, q);
    list_free(&q->asap);
    list_free(&q->idle);
    pthread_mutex_destroy(&q->mu);
    free(q);
}

/* ---- per-thread default queue -------------------------------------------- */

static pthread_key_t g_key;
static pthread_once_t g_key_once = PTHREAD_ONCE_INIT;
static void key_dtor(void *p) { trnq_queue_destroy(p); }
static void make_key(void) {
    if (pthread_key_create(&g_key, key_dtor) != 0) abort();
}

trnq_queue *trnq_queue_default(void) {
    pthread_once(&g_key_once, make_key);
    trnq_queue *q = pthread_getspecific(g_key);
    if (q || !g_post) return q;
    q = trnq_queue_create(g_center, g_post);
    if (q && pthread_setspecific(g_key, q) != 0) {
        trnq_queue_destroy(q);
        q = NULL;
    }
    return q;
}

/* ---- matching ------------------------------------------------------------ */

static bool coalesce_match(const entry *e, const char *name, void *object, unsigned mask) {
#ifdef TRNQ_FAULT_SENDER_AS_NAME
    if (mask == TRNQ_COALESCE_ON_SENDER) mask = TRNQ_COALESCE_ON_NAME;
#endif
    if (mask == TRNQ_NO_COALESCING) return false;
    if ((mask & TRNQ_COALESCE_ON_NAME) && strcmp(e->name, name) != 0) return false;
    if ((mask & TRNQ_COALESCE_ON_SENDER) && e->object != object) return false;
    return true;
}

/* Unlinks the matching entries of l onto *out; returns how many. Lock held. */
static size_t list_take_matching(list *l, const char *name, void *object, unsigned mask, entry **out) {
    size_t n = 0;
    entry *prev = NULL;
    for (entry *e = l->head, *nx; e; e = nx) {
        nx = e->next;
        if (coalesce_match(e, name, object, mask)) {
            if (prev) prev->next = nx;
            else l->head = nx;
            if (l->tail == e) l->tail = prev;
            e->next = *out;
            *out = e;
            n++;
        } else {
            prev = e;
        }
    }
    return n;
}

static size_t take_all_matching(trnq_queue *q, const char *name, void *object, unsigned mask, entry **out) {
    size_t n = list_take_matching(&q->asap, name, object, mask, out);
    n += list_take_matching(&q->idle, name, object, mask, out);
    q->count -= n;
    return n;
}

static void free_chain(entry *e) {
    for (entry *n; e; e = n) {
        n = e->next;
        entry_free(e);
    }
}

/* Whether an entry listed for `modes` may post while the loop runs `mode`.
 * A NULL mode (loop not running) counts as the default mode. */
static bool modes_match(void *rl, size_t nmodes, const char (*modes)[TRNQ_MAX_MODE_NAME + 1], const char *mode) {
    if (!mode) mode = TRNQ_DEFAULT_MODE;
    for (size_t i = 0; i < nmodes; i++) {
        if (strcmp(modes[i], mode) == 0) return true;
        if (strcmp(modes[i], TRNQ_COMMON_MODES) == 0) {
            if (strcmp(mode, TRNQ_DEFAULT_MODE) == 0) return true;
            if (g_ops.mode_is_common && g_ops.mode_is_common(rl, mode)) return true;
        }
    }
    return false;
}

static const char *queue_mode(trnq_queue *q) {
    return (q->rl && g_ops.current_mode) ? g_ops.current_mode(q->rl) : NULL;
}

static void observer_cb(void *rl, unsigned activity, void *ctx) {
    (void)rl;
    trnq_queue_checkpoint(ctx, activity);
}

/* ---- enqueue / dequeue --------------------------------------------------- */

bool trnq_enqueue(trnq_queue *q, const char *name, void *object, void *user_info,
                  int posting_style, unsigned coalesce_mask, const char *const *modes) {
    if (!q || !name) return false;
    if (posting_style != TRNQ_POST_NOW && posting_style != TRNQ_POST_ASAP && posting_style != TRNQ_POST_WHEN_IDLE)
        return false;
    if (coalesce_mask & ~(unsigned)(TRNQ_COALESCE_ON_NAME | TRNQ_COALESCE_ON_SENDER)) return false;
    size_t name_len = strnlen(name, TRNQ_MAX_NAME + 1);
    if (name_len > TRNQ_MAX_NAME) return false;

    entry *e = calloc(1, sizeof *e);
    if (!e) return false;
    if (!modes) {
        memcpy(e->modes[0], TRNQ_DEFAULT_MODE, sizeof TRNQ_DEFAULT_MODE);
        e->nmodes = 1;
    } else {
        for (; modes[e->nmodes]; e->nmodes++) {
            size_t ml = strnlen(modes[e->nmodes], TRNQ_MAX_MODE_NAME + 1);
            if (e->nmodes == TRNQ_MAX_MODES || ml == 0 || ml > TRNQ_MAX_MODE_NAME) {
                free(e);
                return false;
            }
            memcpy(e->modes[e->nmodes], modes[e->nmodes], ml + 1);
        }
        if (e->nmodes == 0) { /* an entry that could never post */
            free(e);
            return false;
        }
    }
    if (!(e->name = malloc(name_len + 1))) {
        free(e);
        return false;
    }
    memcpy(e->name, name, name_len + 1);

    list *target = posting_style == TRNQ_POST_ASAP ? &q->asap : posting_style == TRNQ_POST_WHEN_IDLE ? &q->idle : NULL;
    entry *dropped = NULL;
    pthread_mutex_lock(&q->mu);
    /* Installed on first use, under the lock; add_observer must not call back. */
    if (target && !q->observing) {
        if (!q->rl || !g_ops.add_observer || !g_ops.add_observer(q->rl, TRNQ_ASAP_ACTIVITIES, observer_cb, q)) {
            pthread_mutex_unlock(&q->mu);
            free(e->name);
            free(e);
            return false;
        }
        q->observing = true;
    }
    if (target && q->count >= TRNQ_MAX_PENDING) {
        /* Coalescing may make room; count what it would free first. */
        size_t would = 0;
        if (coalesce_mask)
            for (int k = 0; k < 2; k++)
                for (entry *x = (k ? q->idle : q->asap).head; x; x = x->next)
                    would += coalesce_match(x, e->name, object, coalesce_mask);
        if (q->count - would >= TRNQ_MAX_PENDING) {
            pthread_mutex_unlock(&q->mu);
            free(e->name);
            free(e);
            return false;
        }
    }
    take_all_matching(q, e->name, object, coalesce_mask, &dropped);
    if (target) {
        obj_retain(object);
        obj_retain(user_info);
        e->object = object;
        e->user_info = user_info;
        e->seq = q->next_seq++;
        if (target->tail) target->tail->next = e;
        else target->head = e;
        target->tail = e;
        q->count++;
    }
    pthread_mutex_unlock(&q->mu);
    free_chain(dropped);

    if (target) {
        if (g_ops.wakeup) g_ops.wakeup(q->rl);
        return true;
    }
    /* PostNow */
    bool post = modes_match(q->rl, e->nmodes, (const char (*)[TRNQ_MAX_MODE_NAME + 1])e->modes, queue_mode(q));
    if (post) q->post(q->center, e->name, object, user_info);
    free(e->name);
    free(e);
    return true;
}

bool trnq_enqueue_style(trnq_queue *q, const char *name, void *object, void *user_info, int posting_style) {
    return trnq_enqueue(q, name, object, user_info, posting_style,
                        TRNQ_COALESCE_ON_NAME | TRNQ_COALESCE_ON_SENDER, NULL);
}

size_t trnq_dequeue_matching(trnq_queue *q, const char *name, void *object, unsigned coalesce_mask) {
    if (!q || !name) return 0;
    coalesce_mask &= TRNQ_COALESCE_ON_NAME | TRNQ_COALESCE_ON_SENDER;
    entry *dropped = NULL;
    pthread_mutex_lock(&q->mu);
    size_t n = take_all_matching(q, name, object, coalesce_mask, &dropped);
    pthread_mutex_unlock(&q->mu);
    free_chain(dropped);
    return n;
}

size_t trnq_queue_pending(trnq_queue *q, int posting_style) {
    if (!q) return 0;
    const list *l = posting_style == TRNQ_POST_ASAP ? &q->asap : posting_style == TRNQ_POST_WHEN_IDLE ? &q->idle : NULL;
    if (!l) return 0;
    size_t n = 0;
    pthread_mutex_lock(&q->mu);
    for (entry *e = l->head; e; e = e->next) n++;
    pthread_mutex_unlock(&q->mu);
    return n;
}

/* ---- posting --------------------------------------------------------------- */

/* Posts, in FIFO order, the entries of l queued before `limit` whose modes
 * include `mode`; the rest stay queued. One entry per lock round. */
static void drain(trnq_queue *q, list *l, uint64_t limit, const char *mode) {
    for (;;) {
        pthread_mutex_lock(&q->mu);
        entry *prev = NULL, *e = l->head;
        for (; e; prev = e, e = e->next)
            if (e->seq < limit && modes_match(q->rl, e->nmodes, (const char (*)[TRNQ_MAX_MODE_NAME + 1])e->modes, mode))
                break;
        if (e) {
            if (prev) prev->next = e->next;
            else l->head = e->next;
            if (l->tail == e) l->tail = prev;
            q->count--;
        }
        pthread_mutex_unlock(&q->mu);
        if (!e) return;
        q->post(q->center, e->name, e->object, e->user_info);
        entry_free(e);
    }
}

void trnq_queue_checkpoint(trnq_queue *q, unsigned activity) {
    if (!q) return;
    const char *mode = queue_mode(q);
    pthread_mutex_lock(&q->mu);
    uint64_t limit = q->next_seq;
    pthread_mutex_unlock(&q->mu);
#ifdef TRNQ_FAULT_IDLE_FIRST
    if (activity == TRNQ_ACT_BEFORE_WAITING) drain(q, &q->idle, limit, mode);
    if (activity & TRNQ_ASAP_ACTIVITIES) drain(q, &q->asap, limit, mode);
#else
    if (activity & TRNQ_ASAP_ACTIVITIES) drain(q, &q->asap, limit, mode);
    if (activity == TRNQ_ACT_BEFORE_WAITING) drain(q, &q->idle, limit, mode);
#endif
}
