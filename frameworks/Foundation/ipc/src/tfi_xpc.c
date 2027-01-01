/* Tirol N08: NSXPCInterface, NSXPCConnection, NSXPCListener. Original code, Apache-2.0.
 *
 * Every message is a tfi_msg (wire v0) carried whole by one tfi_xpc_ops channel
 * (one xpc_connection_t in L14). The receiving side decodes and checks every object
 * against the interface's class sets before any user code sees it: an incoming
 * invocation that fails is dropped; a reply that fails ends the call with
 * NSXPCConnectionReplyInvalid (4101) and the reply block never runs.
 *
 * Lifetime: a resumed connection holds a "live" reference on itself until it is
 * invalidated (or, for an accepted connection, until the peer goes away). The
 * channel recv callback touches the connection only before it calls user code, so a
 * user callback may drop the last reference. ops->close waits for a recv in flight
 * on another thread, so the final release never races a recv.
 */
#include "tfi_internal.h"

#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- drop diagnostics --------------------------------------------------------- */

static atomic_ulong drops;
static pthread_mutex_t drop_mu = PTHREAD_MUTEX_INITIALIZER;
static char drop_why[256];

void tfi_xpc_note_drop(const char *why) {
    pthread_mutex_lock(&drop_mu);
    snprintf(drop_why, sizeof drop_why, "%s", why);
    pthread_mutex_unlock(&drop_mu);
    atomic_fetch_add(&drops, 1);
}

unsigned long tfi_xpc_dropped(void) { return atomic_load(&drops); }

void tfi_xpc_last_drop(char *buf, size_t len) {
    pthread_mutex_lock(&drop_mu);
    snprintf(buf, len, "%s", drop_why);
    pthread_mutex_unlock(&drop_mu);
}

/* ---- NSXPCInterface ----------------------------------------------------------- */

#define MAX_METHODS 32

typedef struct method {
    char *sel;
    size_t nargs, nreply;
    bool has_reply;
    tfi_arg_decl args[TFI_MAX_ARGS], reply[TFI_MAX_ARGS];
    tfi_classes arg_classes[TFI_MAX_ARGS], reply_classes[TFI_MAX_ARGS];
} method;

struct tfi_interface {
    char *protocol;
    pthread_mutex_t mu;
    size_t n;
    method m[MAX_METHODS];
};

tfi_interface *tfi_interface_create(const char *protocol) {
    tfi_interface *i = tfi_xcalloc(1, sizeof *i);
    i->protocol = tfi_xstrdup(protocol ? protocol : "");
    pthread_mutex_init(&i->mu, NULL);
    return i;
}

void tfi_interface_free(tfi_interface *i) {
    if (!i) return;
    for (size_t k = 0; k < i->n; k++) free(i->m[k].sel);
    pthread_mutex_destroy(&i->mu);
    free(i->protocol);
    free(i);
}

const char *tfi_interface_protocol(const tfi_interface *i) { return i->protocol; }

static bool is_collection(const char *cls) {
    return strcmp(cls, "NSArray") == 0 || strcmp(cls, "NSDictionary") == 0;
}

/* The default set for an object slot: its declared class, and for a collection also
 * the property-list classes it may hold (see README "unknowns"). */
static bool default_classes(const tfi_arg_decl *d, tfi_classes *out) {
    memset(out, 0, sizeof *out);
    if (d->type != '@') return d->type == 'B' || d->type == 'q' || d->type == 'd';
    if (!d->cls || !*d->cls) return false;
    if (is_collection(d->cls))
        *out = tfi_classes_of(d->cls, "NSArray", "NSDictionary", "NSString", "NSNumber",
                              "NSData", "NSDate", NULL);
    else
        *out = tfi_classes_of(d->cls, NULL);
    return true;
}

static method *find(const tfi_interface *i, const char *sel) {
    for (size_t k = 0; k < i->n; k++)
        if (strcmp(i->m[k].sel, sel) == 0) return (method *)&i->m[k];
    return NULL;
}

bool tfi_interface_add_method(tfi_interface *i, const char *sel, size_t nargs,
                              const tfi_arg_decl *args, bool has_reply, size_t nreply,
                              const tfi_arg_decl *reply) {
    if (!sel || nargs > TFI_MAX_ARGS || nreply > TFI_MAX_ARGS || (!has_reply && nreply)) return false;
    pthread_mutex_lock(&i->mu);
    bool ok = i->n < MAX_METHODS && !find(i, sel);
    method m = {0};
    for (size_t k = 0; ok && k < nargs; k++) {
        m.args[k] = args[k];
        ok = default_classes(&args[k], &m.arg_classes[k]);
    }
    for (size_t k = 0; ok && k < nreply; k++) {
        m.reply[k] = reply[k];
        ok = default_classes(&reply[k], &m.reply_classes[k]);
    }
    if (ok) {
        m.sel = tfi_xstrdup(sel);
        m.nargs = nargs;
        m.has_reply = has_reply;
        m.nreply = nreply;
        i->m[i->n++] = m;
    }
    pthread_mutex_unlock(&i->mu);
    return ok;
}

static tfi_status slot(const tfi_interface *i, const char *sel, size_t index, bool of_reply,
                       method **mo) {
    method *m = find(i, sel);
    if (!m) return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "selector %s is not in protocol %s", sel, i->protocol);
    size_t n = of_reply ? m->nreply : m->nargs;
    if ((of_reply && !m->has_reply) || index >= n)
        return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "argument index %zu out of range for %s", index, sel);
    if ((of_reply ? m->reply : m->args)[index].type != '@')
        return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "argument %zu of %s is not an object", index, sel);
    *mo = m;
    return TFI_OK;
}

tfi_status tfi_interface_set_classes(tfi_interface *i, const char *sel, size_t index,
                                     bool of_reply, const tfi_classes *classes) {
    pthread_mutex_lock(&i->mu);
    method *m;
    tfi_status s = slot(i, sel, index, of_reply, &m);
    if (!s) (of_reply ? m->reply_classes : m->arg_classes)[index] = *classes;
    pthread_mutex_unlock(&i->mu);
    return s;
}

tfi_status tfi_interface_classes(const tfi_interface *i, const char *sel, size_t index,
                                 bool of_reply, tfi_classes *out) {
    pthread_mutex_lock((pthread_mutex_t *)&i->mu);
    method *m;
    tfi_status s = slot(i, sel, index, of_reply, &m);
    if (!s) *out = (of_reply ? m->reply_classes : m->arg_classes)[index];
    pthread_mutex_unlock((pthread_mutex_t *)&i->mu);
    return s;
}

/* Check n values against slots. Snapshot the method under the interface lock. */
static bool check_values(tfi_interface *i, const char *sel, bool of_reply, tfi_val *const *v,
                         size_t n, char *why, size_t wl) {
    pthread_mutex_lock(&i->mu);
    method *mp = find(i, sel);
    method m = mp ? *mp : (method){0};
    pthread_mutex_unlock(&i->mu);
    if (!mp) {
        snprintf(why, wl, "selector %s is not in protocol %s", sel, i->protocol);
        return false;
    }
    size_t want = of_reply ? m.nreply : m.nargs;
    if (n != want) {
        snprintf(why, wl, "%s: %zu %s, expected %zu", sel, n, of_reply ? "reply values" : "arguments", want);
        return false;
    }
    for (size_t k = 0; k < n; k++) {
        const tfi_arg_decl *d = &(of_reply ? m.reply : m.args)[k];
        tfi_kind kind = v[k]->kind;
        bool type_ok = d->type == 'B' ? kind == TFI_V_BOOL
                       : d->type == 'q' ? kind == TFI_V_INT
                       : d->type == 'd' ? kind == TFI_V_DOUBLE
                                        : kind == TFI_V_NIL || kind > TFI_V_DOUBLE;
        if (!type_ok) {
            snprintf(why, wl, "%s: argument %zu has the wrong type", sel, k);
            return false;
        }
#ifdef TFI_MUTANT_NO_REPLY_CHECK
        /* check.sh builds this mutant to prove the negative control can fail. */
        if (of_reply) continue;
#endif
        if (d->type == '@') {
            char inner[200];
            if (!tfi_secure_check(v[k], &(of_reply ? m.reply_classes : m.arg_classes)[k], inner, sizeof inner)) {
                snprintf(why, wl, "%s %s %zu: %s", sel, of_reply ? "reply argument" : "argument", k, inner);
                return false;
            }
        }
    }
    return true;
}

/* ---- NSXPCConnection ---------------------------------------------------------- */

typedef struct pending {
    struct pending *next;
    uint64_t seq;
    char *sel;
    bool has_reply;
    tfi_reply_fn reply;
    tfi_err_fn err;
    void *ctx;
    bool sync, done;
} pending;

typedef enum { C_NEW, C_ACTIVE, C_INVALID } conn_state;

struct tfi_conn {
    atomic_int refs;
    pthread_mutex_t mu;
    pthread_cond_t cv;
    conn_state state;
    bool peer;              /* accepted by a listener */
    char *service;
    void *ch;               /* NULL while not connected */
    tfi_interface *remote, *exported;
    void *self;
    tfi_method_impl impl;
    void (*interrupted)(void *), (*invalidated)(void *);
    void *hctx;
    uint64_t next_seq;
    pending *pend;
};

struct tfi_reply {
    tfi_conn *conn;
    uint64_t seq;
    atomic_bool sent;
};

static tfi_conn *conn_new(const char *service) {
    tfi_conn *c = tfi_xcalloc(1, sizeof *c);
    atomic_init(&c->refs, 1);
    pthread_mutex_init(&c->mu, NULL);
    pthread_cond_init(&c->cv, NULL);
    c->service = tfi_xstrdup(service ? service : "");
    c->next_seq = 1;
    return c;
}

tfi_conn *tfi_conn_create(const char *service) { return conn_new(service); }

tfi_conn *tfi_conn_retain(tfi_conn *c) {
    if (c) atomic_fetch_add(&c->refs, 1);
    return c;
}

void tfi_conn_release(tfi_conn *c) {
    if (!c || atomic_fetch_sub(&c->refs, 1) != 1) return;
    if (c->ch) tfi_xpc()->close(c->ch);
    while (c->pend) {
        pending *p = c->pend;
        c->pend = p->next;
        free(p->sel);
        free(p);
    }
    pthread_cond_destroy(&c->cv);
    pthread_mutex_destroy(&c->mu);
    free(c->service);
    free(c);
}

void tfi_conn_set_remote_interface(tfi_conn *c, tfi_interface *i) {
    pthread_mutex_lock(&c->mu);
    c->remote = i;
    pthread_mutex_unlock(&c->mu);
}

void tfi_conn_set_exported(tfi_conn *c, tfi_interface *i, void *self, tfi_method_impl impl) {
    pthread_mutex_lock(&c->mu);
    c->exported = i;
    c->self = self;
    c->impl = impl;
    pthread_mutex_unlock(&c->mu);
}

void tfi_conn_set_handlers(tfi_conn *c, void (*interrupted)(void *), void (*invalidated)(void *), void *ctx) {
    pthread_mutex_lock(&c->mu);
    c->interrupted = interrupted;
    c->invalidated = invalidated;
    c->hctx = ctx;
    pthread_mutex_unlock(&c->mu);
}

bool tfi_conn_is_valid(tfi_conn *c) {
    pthread_mutex_lock(&c->mu);
    bool v = c->state != C_INVALID;
    pthread_mutex_unlock(&c->mu);
    return v;
}

static void conn_recv(void *ctx, const uint8_t *b, size_t n);

/* Detach all pending calls (caller holds mu). */
static pending *take_pending(tfi_conn *c) {
    pending *p = c->pend;
    c->pend = NULL;
    return p;
}

/* Fail calls with code; wakes sync waiters. Runs without c->mu held. */
static void fail_pending(tfi_conn *c, pending *p, long code) {
    while (p) {
        pending *next = p->next;
        if (p->err) p->err(p->ctx, (tfi_error){TFI_COCOA_DOMAIN, code});
        if (p->sync) {
            pthread_mutex_lock(&c->mu);
            p->done = true;
            pthread_cond_broadcast(&c->cv);
            pthread_mutex_unlock(&c->mu);
            /* The sync caller frees it. */
        } else {
            free(p->sel);
            free(p);
        }
        p = next;
    }
}

/* Open the channel for a client connection (caller holds mu). Returns error code. */
static long connect_locked(tfi_conn *c) {
    long err = 0;
    c->ch = tfi_xpc()->connect(c->service, conn_recv, c, &err);
    return c->ch ? 0 : (err ? err : TFI_XPC_INVALID);
}

static void invalidate(tfi_conn *c, bool close_channel) {
    pthread_mutex_lock(&c->mu);
    if (c->state == C_INVALID) {
        pthread_mutex_unlock(&c->mu);
        return;
    }
    bool had_live = c->state == C_ACTIVE;
    c->state = C_INVALID;
    void *ch = c->ch;
    c->ch = NULL;
    pending *p = take_pending(c);
    void (*fn)(void *) = c->invalidated;
    void *hctx = c->hctx;
    pthread_mutex_unlock(&c->mu);
    if (ch && close_channel) tfi_xpc()->close(ch);
    fail_pending(c, p, TFI_XPC_INVALID);
    if (fn) fn(hctx);
    if (had_live) tfi_conn_release(c);   /* may free c: last thing */
}

void tfi_conn_invalidate(tfi_conn *c) { invalidate(c, true); }

void tfi_conn_resume(tfi_conn *c) {
    pthread_mutex_lock(&c->mu);
    if (c->state != C_NEW) {
        pthread_mutex_unlock(&c->mu);
        return;
    }
    c->state = C_ACTIVE;
    tfi_conn_retain(c);   /* live reference */
    long err = c->peer ? 0 : connect_locked(c);
    pthread_mutex_unlock(&c->mu);
    if (err) invalidate(c, false);
}

tfi_status tfi_conn_call(tfi_conn *c, const char *sel, size_t nargs, tfi_val *const *args,
                         tfi_reply_fn reply, tfi_err_fn err, void *ctx, bool sync) {
    pthread_mutex_lock(&c->mu);
    tfi_interface *ri = c->remote;
    pthread_mutex_unlock(&c->mu);
    if (!ri) return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "connection has no remote object interface");
    pthread_mutex_lock(&ri->mu);
    method *m = find(ri, sel);
    bool has_reply = m && m->has_reply;
    bool known = m != NULL;
    size_t want = m ? m->nargs : 0;
    tfi_arg_decl decl[TFI_MAX_ARGS];
    if (m) memcpy(decl, m->args, sizeof decl);
    pthread_mutex_unlock(&ri->mu);
    if (!known)
        return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "selector %s is not in protocol %s", sel, ri->protocol);
    if (nargs != want) return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "%s takes %zu arguments", sel, want);
    for (size_t k = 0; k < nargs; k++) {
        tfi_kind kind = args[k] ? args[k]->kind : TFI_V_NIL;
        char t = decl[k].type;
        bool ok = t == 'B' ? kind == TFI_V_BOOL
                  : t == 'q' ? kind == TFI_V_INT
                  : t == 'd' ? kind == TFI_V_DOUBLE
                             : kind == TFI_V_NIL || kind > TFI_V_DOUBLE;
        if (!ok) return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "%s: argument %zu has the wrong type", sel, k);
    }

    pending *p = tfi_xcalloc(1, sizeof *p);
    p->sel = tfi_xstrdup(sel);
    p->has_reply = has_reply;
    p->reply = reply;
    p->err = err;
    p->ctx = ctx;
    p->sync = sync;

    pthread_mutex_lock(&c->mu);
    long code = 0;
    if (c->state != C_ACTIVE) code = TFI_XPC_INVALID;
    else if (!c->ch && !c->peer) code = connect_locked(c);   /* reconnect after interruption */
    else if (!c->ch) code = TFI_XPC_INVALID;
    if (code) {
        pthread_mutex_unlock(&c->mu);
        if (err) err(ctx, (tfi_error){TFI_COCOA_DOMAIN, code});
        free(p->sel);
        free(p);
        return TFI_OK;
    }
    p->seq = c->next_seq++;
    tfi_val **vals = tfi_xcalloc(nargs, sizeof *vals);
    for (size_t k = 0; k < nargs; k++) vals[k] = args[k] ? tfi_val_copy(args[k]) : tfi_nil();
    tfi_msg msg = {TFI_MSG_INVOKE, p->seq, (char *)sel, has_reply, nargs, vals};
    tfi_data wire;
    bool enc_ok = tfi_msg_encode(&msg, &wire);
    for (size_t k = 0; k < nargs; k++) tfi_val_free(vals[k]);
    free(vals);
    if (!enc_ok) {
        pthread_mutex_unlock(&c->mu);
        free(p->sel);
        free(p);
        return tfi_fail(TFI_EXC_INVALID_ARGUMENT, "%s: arguments cannot be encoded", sel);
    }
    /* Track before sending: the reply may arrive before send returns. Calls without a
     * reply block are tracked too so an interruption reaches their error handler. */
    p->next = c->pend;
    c->pend = p;
    int se = tfi_xpc()->send(c->ch, wire.bytes, wire.len);
    tfi_data_free(&wire);
    if (se != 0) {
        /* Treat as interruption; recv(NULL) follows from the channel. */
    }
    if (!has_reply && !sync) {
        /* Fire-and-forget: nothing will answer; drop the record. */
        pending **pp = &c->pend;
        while (*pp && *pp != p) pp = &(*pp)->next;
        if (*pp) {
            *pp = p->next;
            free(p->sel);
            free(p);
        }
        pthread_mutex_unlock(&c->mu);
        return TFI_OK;
    }
    if (!has_reply && sync) {
        /* A sync proxy on a void method returns once the message is sent. */
        pending **pp = &c->pend;
        while (*pp && *pp != p) pp = &(*pp)->next;
        if (*pp) *pp = p->next;
        pthread_mutex_unlock(&c->mu);
        free(p->sel);
        free(p);
        return TFI_OK;
    }
    if (sync) {
        while (!p->done) pthread_cond_wait(&c->cv, &c->mu);
        pthread_mutex_unlock(&c->mu);
        free(p->sel);
        free(p);
        return TFI_OK;
    }
    pthread_mutex_unlock(&c->mu);
    return TFI_OK;
}

bool tfi_reply_send(tfi_reply *r, size_t n, tfi_val *const *vals) {
    if (!r || atomic_exchange(&r->sent, true)) {
        for (size_t k = 0; k < n; k++) tfi_val_free(vals[k]);
        return false;
    }
    tfi_conn *c = r->conn;
    tfi_msg msg = {TFI_MSG_REPLY, r->seq, NULL, false, n, (tfi_val **)vals};
    tfi_data wire;
    bool ok = tfi_msg_encode(&msg, &wire);
    for (size_t k = 0; k < n; k++) tfi_val_free(vals[k]);
    if (ok) {
        pthread_mutex_lock(&c->mu);
        if (c->ch && c->state == C_ACTIVE) tfi_xpc()->send(c->ch, wire.bytes, wire.len);
        pthread_mutex_unlock(&c->mu);
        tfi_data_free(&wire);
    }
    tfi_conn_release(c);
    free(r);
    return ok;
}

static void handle_invoke(tfi_conn *c, tfi_msg *m) {
    pthread_mutex_lock(&c->mu);
    tfi_interface *ei = c->exported;
    void *self = c->self;
    tfi_method_impl impl = c->impl;
    pthread_mutex_unlock(&c->mu);
    char why[256];
    if (!ei || !impl) {
        snprintf(why, sizeof why, "received %s but no object is exported", m->sel);
        tfi_xpc_note_drop(why);
        return;
    }
    pthread_mutex_lock(&ei->mu);
    method *mm = find(ei, m->sel);
    bool has_reply = mm && mm->has_reply;
    pthread_mutex_unlock(&ei->mu);
    if (!check_values(ei, m->sel, false, m->args, m->argc, why, sizeof why)) {
        tfi_xpc_note_drop(why);
        return;
    }
    if (has_reply != m->wants_reply) {
        snprintf(why, sizeof why, "%s: reply block mismatch", m->sel);
        tfi_xpc_note_drop(why);
        return;
    }
    tfi_reply *r = NULL;
    if (has_reply) {
        r = tfi_xcalloc(1, sizeof *r);
        r->conn = tfi_conn_retain(c);
        r->seq = m->seq;
        atomic_init(&r->sent, false);
    }
    impl(self, m->sel, m->args, m->argc, r);
}

static void handle_reply(tfi_conn *c, tfi_msg *m) {
    pthread_mutex_lock(&c->mu);
    pending **pp = &c->pend;
    while (*pp && (*pp)->seq != m->seq) pp = &(*pp)->next;
    pending *p = *pp;
    if (p) *pp = p->next;
    tfi_interface *ri = c->remote;
    pthread_mutex_unlock(&c->mu);
    if (!p) {
        tfi_xpc_note_drop("reply for an unknown call");
        return;
    }
    char why[256];
    bool ok = ri && p->has_reply && check_values(ri, p->sel, true, m->args, m->argc, why, sizeof why);
    if (!ok) {
        if (!ri || !p->has_reply) snprintf(why, sizeof why, "%s: unexpected reply", p->sel);
        char line[640];
        snprintf(line, sizeof line, "Exception caught during decoding of reply to message '%s': %s", p->sel, why);
        tfi_xpc_note_drop(line);
        if (p->err) p->err(p->ctx, (tfi_error){TFI_COCOA_DOMAIN, TFI_XPC_REPLY_INVALID});
    } else if (p->reply) {
        p->reply(p->ctx, m->args, m->argc);
    }
    if (p->sync) {
        pthread_mutex_lock(&c->mu);
        p->done = true;
        pthread_cond_broadcast(&c->cv);
        pthread_mutex_unlock(&c->mu);
    } else {
        free(p->sel);
        free(p);
    }
}

static void conn_recv(void *ctx, const uint8_t *b, size_t n) {
    tfi_conn *c = ctx;
    if (!b) {
        pthread_mutex_lock(&c->mu);
        void *ch = c->ch;
        c->ch = NULL;
        bool peer = c->peer;
        pending *p = take_pending(c);
        void (*intr)(void *) = c->interrupted;
        void *hctx = c->hctx;
        bool active = c->state == C_ACTIVE;
        pthread_mutex_unlock(&c->mu);
        if (!active) return;
        /* The channel is dead; release its resources (self-close is allowed). */
        if (ch) tfi_xpc()->close(ch);
        if (peer) {
            /* An accepted connection whose client left is invalid for good. */
            fail_pending(c, p, TFI_XPC_INVALID);
            invalidate(c, false);
            return;
        }
        fail_pending(c, p, TFI_XPC_INTERRUPTED);
        if (intr) intr(hctx);
        return;
    }
    tfi_msg m;
    if (!tfi_msg_decode(b, n, &m)) {
        tfi_xpc_note_drop("malformed message");
        return;
    }
    tfi_conn_retain(c);
    if (m.kind == TFI_MSG_INVOKE) handle_invoke(c, &m);
    else handle_reply(c, &m);
    tfi_msg_clear(&m);
    tfi_conn_release(c);
}

/* ---- NSXPCListener ------------------------------------------------------------ */

struct tfi_listener {
    char *service;
    tfi_accept_conn_fn accept;
    void *ctx;
    bool listening;
};

tfi_listener *tfi_listener_create(const char *service, tfi_accept_conn_fn accept, void *ctx) {
    tfi_listener *l = tfi_xcalloc(1, sizeof *l);
    l->service = tfi_xstrdup(service);
    l->accept = accept;
    l->ctx = ctx;
    return l;
}

static void on_accept(void *lctx, void *ch) {
    tfi_listener *l = lctx;
    tfi_conn *c = conn_new(l->service);
    c->peer = true;
    if (!l->accept(l->ctx, c)) {
        tfi_xpc()->close(ch);
        tfi_conn_release(c);
        return;
    }
    pthread_mutex_lock(&c->mu);
    c->ch = ch;
    pthread_mutex_unlock(&c->mu);
    tfi_conn_resume(c);          /* takes the live reference */
    tfi_xpc()->bind(ch, conn_recv, c);
    tfi_conn_release(c);         /* the accept callback's reference */
}

void tfi_listener_resume(tfi_listener *l) {
    if (l->listening) return;
    l->listening = tfi_xpc()->listen(l->service, on_accept, l) == 0;
}

void tfi_listener_invalidate(tfi_listener *l) {
    if (!l) return;
    if (l->listening) tfi_xpc()->unlisten(l->service);
    free(l->service);
    free(l);
}
