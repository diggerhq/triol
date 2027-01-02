/* Tirol N08: NSDistributedNotificationCenter and the distnoted router. Apache-2.0.
 *
 * Protocol (tfi_msg, wire v0) on one channel per center to TFI_DISTNOTED_SERVICE:
 *   center -> distnoted  register(int token, name|nil, object|nil)
 *                        unregister(int token)
 *                        post(name, object|nil, userInfo|nil, bool immediate)
 *                        sync(int) with a reply: all earlier requests are done
 *   distnoted -> center  deliver([NSNumber token...], name, object|nil, userInfo|nil,
 *                                bool immediate)
 * distnoted matches a post against every registration of every center, the poster's
 * own included, and sends one deliver per center that has a match, in post order.
 * The center applies suspension and hands each delivery to the main run loop.
 */
#include "tfi_internal.h"

#include <stdlib.h>
#include <string.h>

/* ---- helpers -------------------------------------------------------------- */

static tfi_val *str_or_nil(const char *s) { return s ? tfi_string(s) : tfi_nil(); }

static const char *val_str(const tfi_val *v) {
    return v && v->kind == TFI_V_STRING ? v->u.str.s : NULL;
}

static bool send_msg(void *ch, uint8_t kind, uint64_t seq, const char *sel, bool wants,
                     size_t argc, tfi_val **args) {
    tfi_msg m = {kind, seq, (char *)sel, wants, argc, args};
    tfi_data wire;
    bool ok = tfi_msg_encode(&m, &wire);
    for (size_t i = 0; i < argc; i++) tfi_val_free(args[i]);
    if (!ok) return false;
    int e = tfi_xpc()->send(ch, wire.bytes, wire.len);
    tfi_data_free(&wire);
    return e == 0;
}

/* ---- client ----------------------------------------------------------------- */

typedef struct observer {
    struct observer *next;
    unsigned long token;
    char *name, *object;
    int suspension;
    tfi_dnote_fn fn;
    void *ctx;
} observer;

typedef struct note {
    struct note *next;
    tfi_dnc *center;
    unsigned long token;
    char *name, *object;
    tfi_val *user_info;
} note;

struct tfi_dnc {
    pthread_mutex_t mu;
    pthread_cond_t cv;
    void *ch;
    unsigned long next_token;
    observer *obs;
    bool suspended;
    note *held, **held_tail;
    uint64_t next_seq, acked;
};

static void note_free(note *n) {
    free(n->name);
    free(n->object);
    tfi_val_free(n->user_info);
    free(n);
}

/* Main thread: the observer may have been removed since the note was queued. */
static void deliver_main(void *arg) {
    note *n = arg;
    tfi_dnc *c = n->center;
    pthread_mutex_lock(&c->mu);
    observer *o = c->obs;
    while (o && o->token != n->token) o = o->next;
    tfi_dnote_fn fn = o ? o->fn : NULL;
    void *ctx = o ? o->ctx : NULL;
    pthread_mutex_unlock(&c->mu);
    if (fn) {
        tfi_dnote d = {n->name, n->object, n->user_info};
        fn(ctx, &d);
    }
    note_free(n);
}

static note *note_new(tfi_dnc *c, unsigned long token, const char *name, const char *object,
                      const tfi_val *ui) {
    note *n = tfi_xcalloc(1, sizeof *n);
    n->center = c;
    n->token = token;
    n->name = tfi_xstrdup(name);
    n->object = object ? tfi_xstrdup(object) : NULL;
    n->user_info = ui && ui->kind != TFI_V_NIL ? tfi_val_copy(ui) : NULL;
    return n;
}

static void client_deliver(tfi_dnc *c, tfi_msg *m) {
    if (m->argc != 5 || m->args[0]->kind != TFI_V_ARRAY || !val_str(m->args[1]) ||
        m->args[4]->kind != TFI_V_BOOL) {
        tfi_xpc_note_drop("distnoted: malformed deliver");
        return;
    }
    const char *name = val_str(m->args[1]);
    const char *object = val_str(m->args[2]);
    const tfi_val *ui = m->args[3]->kind == TFI_V_DICT ? m->args[3] : NULL;
    bool immediate = m->args[4]->u.b;
    const tfi_val *tokens = m->args[0];
    note *now = NULL, **now_tail = &now;
    pthread_mutex_lock(&c->mu);
    for (size_t i = 0; i < tokens->u.arr.n; i++) {
        const tfi_val *t = tokens->u.arr.items[i];
        if (t->kind != TFI_V_NUMBER_INT) continue;
        observer *o = c->obs;
        while (o && o->token != (unsigned long)t->u.i) o = o->next;
        if (!o) continue;
        note *n = note_new(c, o->token, name, object, ui);
        if (!c->suspended || immediate || o->suspension == TFI_SUSPEND_DELIVER_IMMEDIATELY) {
            *now_tail = n;
            now_tail = &n->next;
        } else if (o->suspension == TFI_SUSPEND_DROP) {
            note_free(n);
        } else {
            if (o->suspension == TFI_SUSPEND_COALESCE) {
                /* Keep one per observer and name: the newest, in the old one's place. */
                for (note *h = c->held; h; h = h->next)
                    if (h->token == n->token && strcmp(h->name, n->name) == 0) {
                        free(h->object);
                        tfi_val_free(h->user_info);
                        h->object = n->object;
                        h->user_info = n->user_info;
                        n->object = NULL;
                        n->user_info = NULL;
                        note_free(n);
                        n = NULL;
                        break;
                    }
            }
            if (n) {
                *c->held_tail = n;
                c->held_tail = &n->next;
            }
        }
    }
    pthread_mutex_unlock(&c->mu);
    while (now) {
        note *n = now;
        now = n->next;
        n->next = NULL;
        tfi_perform_main(deliver_main, n);
    }
}

static void client_recv(void *ctx, const uint8_t *b, size_t len) {
    tfi_dnc *c = ctx;
    if (!b) {
        pthread_mutex_lock(&c->mu);
        c->acked = UINT64_MAX;   /* wake sync waiters: distnoted is gone */
        pthread_cond_broadcast(&c->cv);
        pthread_mutex_unlock(&c->mu);
        return;
    }
    tfi_msg m;
    if (!tfi_msg_decode(b, len, &m)) {
        tfi_xpc_note_drop("distnoted: malformed message");
        return;
    }
    if (m.kind == TFI_MSG_INVOKE && strcmp(m.sel, "deliver") == 0) {
        client_deliver(c, &m);
    } else if (m.kind == TFI_MSG_REPLY) {
        pthread_mutex_lock(&c->mu);
        if (m.seq > c->acked) c->acked = m.seq;
        pthread_cond_broadcast(&c->cv);
        pthread_mutex_unlock(&c->mu);
    }
    tfi_msg_clear(&m);
}

tfi_dnc *tfi_dnc_open(void) {
    tfi_dnc *c = tfi_xcalloc(1, sizeof *c);
    pthread_mutex_init(&c->mu, NULL);
    pthread_cond_init(&c->cv, NULL);
    c->held_tail = &c->held;
    c->next_token = 1;
    c->next_seq = 1;
    long err = 0;
    c->ch = tfi_xpc()->connect(TFI_DISTNOTED_SERVICE, client_recv, c, &err);
    if (!c->ch) {
        pthread_cond_destroy(&c->cv);
        pthread_mutex_destroy(&c->mu);
        free(c);
        return NULL;
    }
    return c;
}

void tfi_dnc_close(tfi_dnc *c) {
    if (!c) return;
    tfi_xpc()->close(c->ch);
    while (c->obs) {
        observer *o = c->obs;
        c->obs = o->next;
        free(o->name);
        free(o->object);
        free(o);
    }
    while (c->held) {
        note *n = c->held;
        c->held = n->next;
        note_free(n);
    }
    pthread_cond_destroy(&c->cv);
    pthread_mutex_destroy(&c->mu);
    free(c);
}

static pthread_mutex_t default_mu = PTHREAD_MUTEX_INITIALIZER;
static tfi_dnc *default_center;

tfi_dnc *tfi_dnc_default(void) {
    pthread_mutex_lock(&default_mu);
    if (!default_center) default_center = tfi_dnc_open();
    tfi_dnc *c = default_center;
    pthread_mutex_unlock(&default_mu);
    return c;
}

void tfi_dnc_reset(void) {
    pthread_mutex_lock(&default_mu);
    tfi_dnc *c = default_center;
    default_center = NULL;
    pthread_mutex_unlock(&default_mu);
    tfi_dnc_close(c);
}

unsigned long tfi_dnc_add_observer(tfi_dnc *c, const char *name, const char *object,
                                   int suspension, tfi_dnote_fn fn, void *ctx) {
    if (!c || !fn || suspension < TFI_SUSPEND_DROP || suspension > TFI_SUSPEND_DELIVER_IMMEDIATELY) {
        tfi_fail(TFI_EXC_INVALID_ARGUMENT, "invalid observer");
        return 0;
    }
    observer *o = tfi_xcalloc(1, sizeof *o);
    o->name = name ? tfi_xstrdup(name) : NULL;
    o->object = object ? tfi_xstrdup(object) : NULL;
    o->suspension = suspension;
    o->fn = fn;
    o->ctx = ctx;
    pthread_mutex_lock(&c->mu);
    o->token = c->next_token++;
    o->next = c->obs;
    c->obs = o;
    tfi_val *args[3] = {tfi_int((int64_t)o->token), str_or_nil(name), str_or_nil(object)};
    send_msg(c->ch, TFI_MSG_INVOKE, c->next_seq++, "register", false, 3, args);
    unsigned long token = o->token;
    pthread_mutex_unlock(&c->mu);
    return token;
}

void tfi_dnc_remove_observer(tfi_dnc *c, unsigned long token) {
    if (!c) return;
    pthread_mutex_lock(&c->mu);
    observer **op = &c->obs;
    while (*op && (*op)->token != token) op = &(*op)->next;
    observer *o = *op;
    if (o) {
        *op = o->next;
        tfi_val *args[1] = {tfi_int((int64_t)token)};
        send_msg(c->ch, TFI_MSG_INVOKE, c->next_seq++, "unregister", false, 1, args);
        /* Held notes for it are dropped. */
        note **np = &c->held;
        while (*np) {
            if ((*np)->token == token) {
                note *n = *np;
                *np = n->next;
                note_free(n);
            } else {
                np = &(*np)->next;
            }
        }
        c->held_tail = &c->held;
        while (*c->held_tail) c->held_tail = &(*c->held_tail)->next;
    }
    pthread_mutex_unlock(&c->mu);
    if (o) {
        free(o->name);
        free(o->object);
        free(o);
    }
}

tfi_status tfi_dnc_post(tfi_dnc *c, const char *name, const char *object,
                        const tfi_val *user_info, bool deliver_immediately) {
    if (!c) return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "no distributed notification center");
    if (!name) return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "notification name is nil");
    if (user_info && (user_info->kind != TFI_V_DICT || !tfi_val_is_plist(user_info)))
        return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "userInfo is not a property list dictionary");
    tfi_val *args[4] = {tfi_string(name), str_or_nil(object),
                        user_info ? tfi_val_copy(user_info) : tfi_nil(), tfi_bool(deliver_immediately)};
    pthread_mutex_lock(&c->mu);
    bool ok = send_msg(c->ch, TFI_MSG_INVOKE, c->next_seq++, "post", false, 4, args);
    pthread_mutex_unlock(&c->mu);
    if (!ok) return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "notification could not be sent");
    return TFI_OK;
}

void tfi_dnc_set_suspended(tfi_dnc *c, bool suspended) {
    if (!c) return;
    pthread_mutex_lock(&c->mu);
    c->suspended = suspended;
    note *flush = NULL;
    if (!suspended) {
        flush = c->held;
        c->held = NULL;
        c->held_tail = &c->held;
    }
    pthread_mutex_unlock(&c->mu);
    while (flush) {
        note *n = flush;
        flush = n->next;
        n->next = NULL;
        tfi_perform_main(deliver_main, n);
    }
}

void tfi_dnc_sync(tfi_dnc *c) {
    if (!c) return;
    pthread_mutex_lock(&c->mu);
    uint64_t seq = c->next_seq++;
    tfi_val *args[1] = {tfi_int(0)};
    if (send_msg(c->ch, TFI_MSG_INVOKE, seq, "sync", true, 1, args))
        while (c->acked < seq) pthread_cond_wait(&c->cv, &c->mu);
    pthread_mutex_unlock(&c->mu);
}

/* ---- distnoted ------------------------------------------------------------------ */

typedef struct reg {
    struct reg *next;
    int64_t token;
    char *name, *object;
} reg;

typedef struct client {
    struct client *next;
    void *ch;
    reg *regs;
} client;

static pthread_mutex_t d_mu = PTHREAD_MUTEX_INITIALIZER;
static client *clients;
static bool d_running;

static void regs_free(reg *r) {
    while (r) {
        reg *n = r->next;
        free(r->name);
        free(r->object);
        free(r);
        r = n;
    }
}

static bool matches(const reg *r, const char *name, const char *object) {
    return (!r->name || strcmp(r->name, name) == 0) && (!r->object || (object && strcmp(r->object, object) == 0));
}

/* Caller holds d_mu: sends under it so deliveries keep post order across clients. */
static void route(tfi_msg *m) {
    const char *name = val_str(m->args[0]);
    const char *object = val_str(m->args[1]);
    for (client *cl = clients; cl; cl = cl->next) {
        size_t n = 0;
        for (reg *r = cl->regs; r; r = r->next) n += matches(r, name, object);
        if (!n) continue;
        tfi_val **toks = tfi_xcalloc(n, sizeof *toks);
        size_t k = 0;
        /* Registration order: regs is newest-first, so fill from the back. */
        for (reg *r = cl->regs; r; r = r->next)
            if (matches(r, name, object)) toks[n - 1 - k++] = tfi_number_int(r->token);
        tfi_val *args[5] = {tfi_array(n, toks), tfi_string(name), tfi_val_copy(m->args[1]),
                            tfi_val_copy(m->args[2]), tfi_val_copy(m->args[3])};
        free(toks);
        send_msg(cl->ch, TFI_MSG_INVOKE, 0, "deliver", false, 5, args);
    }
}

static void d_recv(void *ctx, const uint8_t *b, size_t len) {
    client *me = ctx;
    if (!b) {
        pthread_mutex_lock(&d_mu);
        client **cp = &clients;
        while (*cp && *cp != me) cp = &(*cp)->next;
        bool mine = *cp != NULL;
        if (mine) *cp = me->next;
        pthread_mutex_unlock(&d_mu);
        if (!mine) return;   /* tfi_distnoted_stop owns it */
        tfi_xpc()->close(me->ch);
        regs_free(me->regs);
        free(me);
        return;
    }
    tfi_msg m;
    if (!tfi_msg_decode(b, len, &m) || m.kind != TFI_MSG_INVOKE) {
        tfi_xpc_note_drop("distnoted: malformed request");
        tfi_msg_clear(&m);
        return;
    }
    pthread_mutex_lock(&d_mu);
    if (strcmp(m.sel, "register") == 0 && m.argc == 3 && m.args[0]->kind == TFI_V_INT) {
        reg *r = tfi_xcalloc(1, sizeof *r);
        r->token = m.args[0]->u.i;
        r->name = val_str(m.args[1]) ? tfi_xstrdup(val_str(m.args[1])) : NULL;
        r->object = val_str(m.args[2]) ? tfi_xstrdup(val_str(m.args[2])) : NULL;
        r->next = me->regs;
        me->regs = r;
    } else if (strcmp(m.sel, "unregister") == 0 && m.argc == 1 && m.args[0]->kind == TFI_V_INT) {
        reg **rp = &me->regs;
        while (*rp && (*rp)->token != m.args[0]->u.i) rp = &(*rp)->next;
        if (*rp) {
            reg *r = *rp;
            *rp = r->next;
            r->next = NULL;
            regs_free(r);
        }
    } else if (strcmp(m.sel, "post") == 0 && m.argc == 4 && val_str(m.args[0]) &&
               (m.args[1]->kind == TFI_V_NIL || val_str(m.args[1])) &&
               (m.args[2]->kind == TFI_V_NIL || (m.args[2]->kind == TFI_V_DICT && tfi_val_is_plist(m.args[2]))) &&
               m.args[3]->kind == TFI_V_BOOL) {
        route(&m);
    } else if (strcmp(m.sel, "sync") == 0 && m.wants_reply) {
        send_msg(me->ch, TFI_MSG_REPLY, m.seq, NULL, false, 0, NULL);
    } else {
        tfi_xpc_note_drop("distnoted: bad request");
    }
    pthread_mutex_unlock(&d_mu);
    tfi_msg_clear(&m);
}

static void d_accept(void *lctx, void *ch) {
    (void)lctx;
    client *cl = tfi_xcalloc(1, sizeof *cl);
    cl->ch = ch;
    pthread_mutex_lock(&d_mu);
    cl->next = clients;
    clients = cl;
    pthread_mutex_unlock(&d_mu);
    tfi_xpc()->bind(ch, d_recv, cl);
}

bool tfi_distnoted_start(void) {
    pthread_mutex_lock(&d_mu);
    bool was = d_running;
    d_running = true;
    pthread_mutex_unlock(&d_mu);
    if (was) return true;
    if (tfi_xpc()->listen(TFI_DISTNOTED_SERVICE, d_accept, NULL) != 0) {
        d_running = false;
        return false;
    }
    return true;
}

void tfi_distnoted_stop(void) {
    pthread_mutex_lock(&d_mu);
    bool was = d_running;
    d_running = false;
    client *all = clients;
    clients = NULL;
    pthread_mutex_unlock(&d_mu);
    if (!was) return;
    tfi_xpc()->unlisten(TFI_DISTNOTED_SERVICE);
    while (all) {
        client *n = all->next;
        tfi_xpc()->close(all->ch);
        regs_free(all->regs);
        free(all);
        all = n;
    }
}
