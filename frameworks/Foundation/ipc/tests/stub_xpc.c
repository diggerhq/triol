/* TEST STUB for L14 (runtime/xpc): an in-process tfi_xpc_ops. Not product code.
 *
 * A connection is a pair of sides; each side has a queue and its own delivery
 * thread, so recv calls for one side are serial and run off the sender's thread as on
 * an XPC connection queue. close() on one side makes the other side's recv see NULL
 * after the messages already queued. close() waits for an in-flight recv on another
 * thread, and may be called from that side's own recv. Apache-2.0.
 */
#include "stub.h"

#include <errno.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>

typedef struct qmsg {
    struct qmsg *next;
    uint8_t *b;   /* NULL = peer gone */
    size_t n;
} qmsg;

typedef struct pair pair;
typedef struct side {
    pair *p;
    int idx;
    pthread_cond_t cv;
    qmsg *head, **tail;
    tfi_recv_fn recv;
    void *ctx;
    bool closed, exited, gone_delivered;
    pthread_t thread;
} side;

struct pair {
    pthread_mutex_t mu;
    int refs;   /* two owners + two threads */
    side s[2];
};

static void pair_unref_locked(pair *p) {
    /* caller holds p->mu and unlocks it */
    if (--p->refs == 0) {
        pthread_mutex_unlock(&p->mu);
        for (int i = 0; i < 2; i++) {
            qmsg *m = p->s[i].head;
            while (m) {
                qmsg *n = m->next;
                free(m->b);
                free(m);
                m = n;
            }
            pthread_cond_destroy(&p->s[i].cv);
        }
        pthread_mutex_destroy(&p->mu);
        free(p);
        return;
    }
    pthread_mutex_unlock(&p->mu);
}

static void *deliver(void *arg) {
    side *s = arg;
    pair *p = s->p;
    pthread_mutex_lock(&p->mu);
    for (;;) {
        while (!s->closed && (!s->recv || !s->head || s->gone_delivered)) pthread_cond_wait(&s->cv, &p->mu);
        if (s->closed) break;
        qmsg *m = s->head;
        s->head = m->next;
        if (!s->head) s->tail = &s->head;
        if (!m->b) s->gone_delivered = true;
        tfi_recv_fn fn = s->recv;
        void *ctx = s->ctx;
        pthread_mutex_unlock(&p->mu);
        fn(ctx, m->b, m->n);
        free(m->b);
        free(m);
        pthread_mutex_lock(&p->mu);
    }
    s->exited = true;
    pthread_cond_broadcast(&s->cv);
    pair_unref_locked(p);
    return NULL;
}

static int push_locked(side *to, const uint8_t *b, size_t n) {
    qmsg *m = calloc(1, sizeof *m);
    if (!m) return ENOMEM;
    if (b) {
        m->b = malloc(n ? n : 1);
        if (!m->b) {
            free(m);
            return ENOMEM;
        }
        memcpy(m->b, b, n);
        m->n = n;
    }
    *to->tail = m;
    to->tail = &m->next;
    pthread_cond_broadcast(&to->cv);
    return 0;
}

static pair *pair_new(void) {
    pair *p = calloc(1, sizeof *p);
    pthread_mutex_init(&p->mu, NULL);
    p->refs = 4;
    for (int i = 0; i < 2; i++) {
        side *s = &p->s[i];
        s->p = p;
        s->idx = i;
        s->tail = &s->head;
        pthread_cond_init(&s->cv, NULL);
    }
    for (int i = 0; i < 2; i++) {
        pthread_attr_t at;
        pthread_attr_init(&at);
        pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
        pthread_create(&p->s[i].thread, &at, deliver, &p->s[i]);
        pthread_attr_destroy(&at);
    }
    return p;
}

/* ---- listeners -------------------------------------------------------------- */

#define MAX_LISTENERS 16
static pthread_mutex_t reg_mu = PTHREAD_MUTEX_INITIALIZER;
static struct {
    char name[128];
    tfi_accept_fn accept;
    void *lctx;
} listeners[MAX_LISTENERS];
static int stats_connects, stats_refused;

static void *s_connect(const char *service, tfi_recv_fn recv, void *ctx, long *err) {
    pthread_mutex_lock(&reg_mu);
    int i = 0;
    while (i < MAX_LISTENERS && (!listeners[i].accept || strcmp(listeners[i].name, service))) i++;
    if (i == MAX_LISTENERS) {
        stats_refused++;
        pthread_mutex_unlock(&reg_mu);
        if (err) *err = TFI_XPC_INVALID;
        return NULL;
    }
    stats_connects++;
    pair *p = pair_new();
    side *c = &p->s[0];
    pthread_mutex_lock(&p->mu);
    c->recv = recv;
    c->ctx = ctx;
    pthread_mutex_unlock(&p->mu);
    listeners[i].accept(listeners[i].lctx, &p->s[1]);
    pthread_mutex_unlock(&reg_mu);
    return c;
}

static int s_listen(const char *service, tfi_accept_fn accept, void *lctx) {
    pthread_mutex_lock(&reg_mu);
    int free_slot = -1;
    for (int i = 0; i < MAX_LISTENERS; i++) {
        if (listeners[i].accept && strcmp(listeners[i].name, service) == 0) {
            pthread_mutex_unlock(&reg_mu);
            return EEXIST;
        }
        if (!listeners[i].accept && free_slot < 0) free_slot = i;
    }
    if (free_slot < 0 || strlen(service) >= sizeof listeners[0].name) {
        pthread_mutex_unlock(&reg_mu);
        return ENOSPC;
    }
    strcpy(listeners[free_slot].name, service);
    listeners[free_slot].accept = accept;
    listeners[free_slot].lctx = lctx;
    pthread_mutex_unlock(&reg_mu);
    return 0;
}

static void s_unlisten(const char *service) {
    pthread_mutex_lock(&reg_mu);
    for (int i = 0; i < MAX_LISTENERS; i++)
        if (listeners[i].accept && strcmp(listeners[i].name, service) == 0) listeners[i].accept = NULL;
    pthread_mutex_unlock(&reg_mu);
}

static void s_bind(void *ch, tfi_recv_fn recv, void *ctx) {
    side *s = ch;
    pthread_mutex_lock(&s->p->mu);
    s->recv = recv;
    s->ctx = ctx;
    pthread_cond_broadcast(&s->cv);
    pthread_mutex_unlock(&s->p->mu);
}

static int s_send(void *ch, const uint8_t *b, size_t n) {
    side *s = ch;
    pair *p = s->p;
    pthread_mutex_lock(&p->mu);
    side *peer = &p->s[1 - s->idx];
    int e = s->closed || peer->closed || s->gone_delivered ? EPIPE : push_locked(peer, b, n);
    pthread_mutex_unlock(&p->mu);
    return e;
}

static void s_close(void *ch) {
    side *s = ch;
    pair *p = s->p;
    pthread_mutex_lock(&p->mu);
    if (s->closed) {
        pthread_mutex_unlock(&p->mu);
        return;
    }
    s->closed = true;
    pthread_cond_broadcast(&s->cv);
    side *peer = &p->s[1 - s->idx];
    if (!peer->closed) push_locked(peer, NULL, 0);
    if (!pthread_equal(pthread_self(), s->thread))
        while (!s->exited) pthread_cond_wait(&s->cv, &p->mu);
    pair_unref_locked(p);
}

static const tfi_xpc_ops ops = {s_connect, s_listen, s_unlisten, s_bind, s_send, s_close};

const tfi_xpc_ops *stub_xpc_ops(void) { return &ops; }
int stub_xpc_refused(void) {
    pthread_mutex_lock(&reg_mu);
    int n = stats_refused;
    pthread_mutex_unlock(&reg_mu);
    return n;
}
