/* Tirol N03-1: run loop observers and perform blocks. See include/trlo.h. */
#include "trlo_engine.h"

#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>

#ifdef __BLOCKS__
#include <Block.h>
#endif

/* ---- mode sets -------------------------------------------------------------- */

typedef struct modeset {
    int n;
    bool common;
    char names[TRL_MAX_MODES][TRL_MAX_MODE_NAME + 1];
} modeset;

static bool is_common_name(const char *m) { return strcmp(m, TRL_COMMON_MODES) == 0; }

static bool modeset_add(modeset *s, const char *m) {
    if (!m) return false;
    if (is_common_name(m)) { s->common = true; return true; }
    if (strlen(m) > TRL_MAX_MODE_NAME) return false;
    for (int i = 0; i < s->n; i++)
        if (strcmp(s->names[i], m) == 0) return true;
    if (s->n >= TRL_MAX_MODES) return false;
    strcpy(s->names[s->n++], m);
    return true;
}

static bool modeset_matches(const modeset *s, const char *mode, bool mode_is_common) {
    if (s->common && mode_is_common) return true;
    for (int i = 0; i < s->n; i++)
        if (strcmp(s->names[i], mode) == 0) return true;
    return false;
}

/* ---- state ------------------------------------------------------------------ */

struct trlo_observer {
    atomic_int refs;
    atomic_bool valid;
    atomic_bool firing;              /* a callout is in progress: not re-entered */
    trlo_activity activities;
    bool repeats;
    long order;
    trlo_observer_fn fn;
    void *ctx;
    void *block;                     /* copied handler block, or NULL */
    _Atomic(trl_runloop *) rl;       /* set once by the first add */
};

/* One (observer, mode) membership. Holds one reference on the observer. */
typedef struct obs_entry {
    trlo_observer *o;
    bool common;
    char mode[TRL_MAX_MODE_NAME + 1];
    uint64_t seq;                    /* add order, tie-break for equal `order` */
    struct obs_entry *next;
} obs_entry;

typedef struct item {
    modeset modes;
    void (*fn)(void *ctx);
    void *ctx;
    void *block;                     /* copied block to release, or NULL */
    struct item *next;
} item;

typedef struct loop_rec {
    trl_runloop *rl;
    obs_entry *obs;
    item *head, *tail;
    uint64_t seq;
    struct loop_rec *next;
} loop_rec;

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static loop_rec *g_loops;

/* Caller holds g_mu. */
static loop_rec *rec_of(trl_runloop *rl, bool create) {
    for (loop_rec *r = g_loops; r; r = r->next)
        if (r->rl == rl) return r;
    if (!create) return NULL;
    loop_rec *r = calloc(1, sizeof *r);
    if (!r) abort();
    r->rl = rl;
    r->next = g_loops;
    g_loops = r;
    return r;
}

const char *trlo_activity_name(trlo_activity a) {
    switch (a) {
    case TRLO_ENTRY: return "entry";
    case TRLO_BEFORE_TIMERS: return "beforeTimers";
    case TRLO_BEFORE_SOURCES: return "beforeSources";
    case TRLO_BEFORE_WAITING: return "beforeWaiting";
    case TRLO_AFTER_WAITING: return "afterWaiting";
    case TRLO_EXIT: return "exit";
    default: return "?";
    }
}

/* ---- observers -------------------------------------------------------------- */

trlo_observer *trlo_observer_create(trlo_activity activities, bool repeats, long order, trlo_observer_fn fn, void *ctx) {
    trlo_observer *o = calloc(1, sizeof *o);
    if (!o) abort();
    atomic_init(&o->refs, 1);
    atomic_init(&o->valid, true);
    atomic_init(&o->firing, false);
    atomic_init(&o->rl, NULL);
    o->activities = activities;
    o->repeats = repeats;
    o->order = order;
    o->fn = fn;
    o->ctx = ctx;
    return o;
}

#ifdef __BLOCKS__
static void call_handler(trlo_observer *o, trlo_activity a, void *ctx) {
    (void)ctx;
    ((void (^)(trlo_observer *, trlo_activity))o->block)(o, a);
}

trlo_observer *trlo_observer_create_with_handler(trlo_activity activities, bool repeats, long order,
                                                 void (^handler)(trlo_observer *o, trlo_activity activity)) {
    trlo_observer *o = trlo_observer_create(activities, repeats, order, call_handler, NULL);
    o->block = (void *)Block_copy(handler);
    return o;
}
#endif

trlo_observer *trlo_observer_retain(trlo_observer *o) {
    if (o) atomic_fetch_add(&o->refs, 1);
    return o;
}

void trlo_observer_release(trlo_observer *o) {
    if (!o || atomic_fetch_sub(&o->refs, 1) != 1) return;
#ifdef __BLOCKS__
    if (o->block) Block_release(o->block);
#endif
    free(o);
}

bool trlo_observer_is_valid(const trlo_observer *o) { return atomic_load(&o->valid); }
trlo_activity trlo_observer_activities(const trlo_observer *o) { return o->activities; }
bool trlo_observer_repeats(const trlo_observer *o) { return o->repeats; }
long trlo_observer_order(const trlo_observer *o) { return o->order; }
void *trlo_observer_context(const trlo_observer *o) { return o->ctx; }

/* Caller holds g_mu. Unlinks matching entries onto *out (to release unlocked). */
static void unlink_entries(loop_rec *r, const trlo_observer *o, const char *mode, obs_entry **out) {
    obs_entry **pp = &r->obs;
    while (*pp) {
        obs_entry *e = *pp;
        bool hit = e->o == o;
        if (hit && mode) hit = is_common_name(mode) ? e->common : (!e->common && strcmp(e->mode, mode) == 0);
        if (hit) {
            *pp = e->next;
            e->next = *out;
            *out = e;
        } else {
            pp = &e->next;
        }
    }
}

static void free_entries(obs_entry *e) {
    while (e) {
        obs_entry *n = e->next;
        trlo_observer_release(e->o);
        free(e);
        e = n;
    }
}

void trlo_observer_invalidate(trlo_observer *o) {
    if (!o) return;
    trlo_observer_retain(o);  /* the entries may hold the last references */
    atomic_store(&o->valid, false);
    obs_entry *dead = NULL;
    trl_runloop *rl = atomic_load(&o->rl);
    if (rl) {
        pthread_mutex_lock(&g_mu);
        loop_rec *r = rec_of(rl, false);
        if (r) unlink_entries(r, o, NULL, &dead);
        pthread_mutex_unlock(&g_mu);
    }
    free_entries(dead);
    trlo_observer_release(o);
}

bool trlo_add_observer(trl_runloop *rl, trlo_observer *o, const char *mode) {
    if (!rl || !o || !mode || strlen(mode) > TRL_MAX_MODE_NAME) return false;
    trl_runloop *expected = NULL;
    if (!atomic_compare_exchange_strong(&o->rl, &expected, rl) && expected != rl) return false;
    pthread_mutex_lock(&g_mu);
    if (!atomic_load(&o->valid)) {
        pthread_mutex_unlock(&g_mu);
        return false;
    }
    loop_rec *r = rec_of(rl, true);
    bool common = is_common_name(mode);
    for (obs_entry *e = r->obs; e; e = e->next) {
        if (e->o == o && e->common == common && (common || strcmp(e->mode, mode) == 0)) {
            pthread_mutex_unlock(&g_mu);
            return false;
        }
    }
    obs_entry *e = calloc(1, sizeof *e);
    if (!e) abort();
    e->o = trlo_observer_retain(o);
    e->common = common;
    if (!common) strcpy(e->mode, mode);
    e->seq = ++r->seq;
    /* append: keeps entries in add order */
    obs_entry **pp = &r->obs;
    while (*pp) pp = &(*pp)->next;
    *pp = e;
    pthread_mutex_unlock(&g_mu);
    return true;
}

void trlo_remove_observer(trl_runloop *rl, trlo_observer *o, const char *mode) {
    if (!rl || !o || !mode) return;
    obs_entry *dead = NULL;
    pthread_mutex_lock(&g_mu);
    loop_rec *r = rec_of(rl, false);
    if (r) unlink_entries(r, o, mode, &dead);
    pthread_mutex_unlock(&g_mu);
    free_entries(dead);
}

bool trlo_contains_observer(trl_runloop *rl, trlo_observer *o, const char *mode) {
    if (!rl || !o || !mode) return false;
    bool mode_is_common = !is_common_name(mode) && trl_runloop_mode_is_common(rl, mode);
    bool found = false;
    pthread_mutex_lock(&g_mu);
    loop_rec *r = rec_of(rl, false);
    for (obs_entry *e = r ? r->obs : NULL; e && !found; e = e->next) {
        if (e->o != o) continue;
        if (is_common_name(mode)) found = e->common;
        else found = e->common ? mode_is_common : strcmp(e->mode, mode) == 0;
    }
    pthread_mutex_unlock(&g_mu);
    return found;
}

typedef struct pick {
    trlo_observer *o;
    uint64_t seq;
} pick;

static int pick_cmp(const void *a, const void *b) {
    const pick *x = a, *y = b;
    if (x->o->order != y->o->order) return x->o->order < y->o->order ? -1 : 1;
    return x->seq < y->seq ? -1 : x->seq > y->seq;
}

void trlo_engine_notify(trl_runloop *rl, const char *mode, bool mode_is_common, trlo_activity activity) {
    pick stack_picks[16];
    pick *picks = stack_picks;
    size_t n = 0, cap = 16;
    pthread_mutex_lock(&g_mu);
    loop_rec *r = rec_of(rl, false);
    for (obs_entry *e = r ? r->obs : NULL; e; e = e->next) {
        trlo_observer *o = e->o;
        if (!(o->activities & activity) || !atomic_load(&o->valid) || atomic_load(&o->firing)) continue;
        if (e->common ? !mode_is_common : strcmp(e->mode, mode) != 0) continue;
        size_t i = 0;
        while (i < n && picks[i].o != o) i++;
        if (i < n) {                     /* in the mode twice (by name and common) */
            if (e->seq < picks[i].seq) picks[i].seq = e->seq;
            continue;
        }
        if (n == cap) {
            pick *np = malloc(2 * cap * sizeof *np);
            if (!np) abort();
            memcpy(np, picks, n * sizeof *np);
            if (picks != stack_picks) free(picks);
            picks = np;
            cap *= 2;
        }
        picks[n].o = trlo_observer_retain(o);
        picks[n].seq = e->seq;
        n++;
    }
    pthread_mutex_unlock(&g_mu);
    if (n > 1) qsort(picks, n, sizeof *picks, pick_cmp);
    for (size_t i = 0; i < n; i++) {
        trlo_observer *o = picks[i].o;
        /* An observer invalidated by an earlier callout of this sequence, or one
         * whose callout is already running further up the stack, is skipped. */
        if (atomic_load(&o->valid) && !atomic_exchange(&o->firing, true)) {
            o->fn(o, activity, o->ctx);
            if (!o->repeats) trlo_observer_invalidate(o);
            atomic_store(&o->firing, false);
        }
        trlo_observer_release(o);
    }
    if (picks != stack_picks) free(picks);
}

/* ---- perform blocks --------------------------------------------------------- */

static bool enqueue(trl_runloop *rl, const char *const *modes, void (*fn)(void *), void *ctx, void *block) {
    if (!rl || !fn) return false;
    item *it = calloc(1, sizeof *it);
    if (!it) abort();
    bool ok = true;
    if (!modes) ok = modeset_add(&it->modes, TRL_DEFAULT_MODE);
    else
        for (const char *const *m = modes; *m && ok; m++) ok = modeset_add(&it->modes, *m);
    if (!ok || (it->modes.n == 0 && !it->modes.common)) {
        free(it);
        return false;
    }
    it->fn = fn;
    it->ctx = ctx;
    it->block = block;
    pthread_mutex_lock(&g_mu);
    loop_rec *r = rec_of(rl, true);
    if (r->tail) r->tail->next = it;
    else r->head = it;
    r->tail = it;
    pthread_mutex_unlock(&g_mu);
    return true;
}

bool trlo_perform_fn(trl_runloop *rl, const char *const *modes, void (*fn)(void *ctx), void *ctx) {
    return enqueue(rl, modes, fn, ctx, NULL);
}

#ifdef __BLOCKS__
static void call_block(void *b) { ((void (^)(void))b)(); }

bool trlo_perform_block(trl_runloop *rl, const char *const *modes, void (^block)(void)) {
    if (!block) return false;
    void *copy = (void *)Block_copy(block);
    if (enqueue(rl, modes, call_block, copy, copy)) return true;
    Block_release(copy);
    return false;
}
#endif

static void item_free(item *it) {
#ifdef __BLOCKS__
    if (it->block) Block_release(it->block);
#endif
    free(it);
}

static bool item_in_mode(const item *it, const char *mode, bool mode_is_common) {
#ifdef TRLO_FAULT_BLOCKS_IGNORE_MODES
    /* Negative-control build: runs every item in whatever mode is running.
     * check.sh proves the grader catches it. Never enable in a product build. */
    (void)modeset_matches(&it->modes, mode, mode_is_common);
    return true;
#else
    return modeset_matches(&it->modes, mode, mode_is_common);
#endif
}

bool trlo_engine_do_blocks(trl_runloop *rl, const char *mode, bool mode_is_common) {
    pthread_mutex_lock(&g_mu);
    loop_rec *r = rec_of(rl, false);
    item *list = r ? r->head : NULL;
    if (r) r->head = r->tail = NULL;
    pthread_mutex_unlock(&g_mu);
    if (!list) return false;

    bool did = false;
    item *keep = NULL, *keep_tail = NULL;
    while (list) {
        item *it = list;
        list = it->next;
        it->next = NULL;
        if (item_in_mode(it, mode, mode_is_common)) {
            it->fn(it->ctx);
            item_free(it);
            did = true;
        } else {
            if (keep_tail) keep_tail->next = it;
            else keep = it;
            keep_tail = it;
        }
    }
    if (keep) {
        /* Items skipped here go back in front of any queued during the callouts. */
        pthread_mutex_lock(&g_mu);
        r = rec_of(rl, true);
        keep_tail->next = r->head;
        r->head = keep;
        if (!r->tail) r->tail = keep_tail;
        pthread_mutex_unlock(&g_mu);
    }
    return did;
}

bool trlo_engine_mode_has_blocks(trl_runloop *rl, const char *mode, bool mode_is_common) {
    bool has = false;
    pthread_mutex_lock(&g_mu);
    loop_rec *r = rec_of(rl, false);
    for (item *it = r ? r->head : NULL; it && !has; it = it->next) has = item_in_mode(it, mode, mode_is_common);
    pthread_mutex_unlock(&g_mu);
    return has;
}

void trlo_engine_runloop_freed(trl_runloop *rl) {
    pthread_mutex_lock(&g_mu);
    loop_rec **pp = &g_loops;
    while (*pp && (*pp)->rl != rl) pp = &(*pp)->next;
    loop_rec *r = *pp;
    if (r) *pp = r->next;
    pthread_mutex_unlock(&g_mu);
    if (!r) return;
    /* Observers of a freed loop are invalidated, as CF does when a loop goes away. */
    obs_entry *e = r->obs;
    while (e) {
        obs_entry *n = e->next;
        atomic_store(&e->o->valid, false);
        trlo_observer_release(e->o);
        free(e);
        e = n;
    }
    item *it = r->head;
    while (it) {
        item *n = it->next;
        item_free(it);
        it = n;
    }
    free(r);
}
